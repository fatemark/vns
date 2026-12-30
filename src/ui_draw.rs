//! Shared drawing primitives: the shader bundle every screen draws with, the panel/glass styles,
//! and the stroked-text and image helpers the individual screens compose their UI from.

use ggez::graphics::{self, Color, DrawParam, Drawable, Image, ShaderParams};
use ggez::{Context, GameResult};

use crevice::std140::{AsStd140, Vec4 as Std140Vec4};

use crate::image_cache::ImageCache;
use crate::locations::Location;
use crate::movie::{movie_transform, MovieDisplayType, MovieViewport};
use crate::{game_config, world};

#[derive(AsStd140)]
pub(crate) struct BlurUniforms {
    pub(crate) blur_direction_x: f32,
    pub(crate) blur_direction_y: f32,
    pub(crate) resolution_x: f32,
    pub(crate) resolution_y: f32,
    pub(crate) blur_amount: f32,
}

// Group related controls into vec4s so the Rust and WGSL std140 layouts remain explicit and the
// derive does not have to evaluate offsets for a long list of individual scalar fields.
#[derive(AsStd140)]
pub(crate) struct GlassUniforms {
    pub(crate) resolution_rect: Std140Vec4,
    pub(crate) tint_top: Std140Vec4,
    pub(crate) tint_bottom: Std140Vec4,
    pub(crate) geometry: Std140Vec4,
    pub(crate) optics: Std140Vec4,
    pub(crate) bevel: Std140Vec4,
    pub(crate) border_color: Std140Vec4,
}

/// The 16:9 area the game is drawn into: its size and where it sits in the window.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Viewport {
    pub width: f32,
    pub height: f32,
    pub offset_x: f32,
    pub offset_y: f32,
}

impl Viewport {
    pub fn new(width: f32, height: f32, offset_x: f32, offset_y: f32) -> Self {
        Self {
            width,
            height,
            offset_x,
            offset_y,
        }
    }
}

pub struct Shaders {
    pub glow_shader: graphics::Shader,
    pub blur_shader: graphics::Shader,
    pub grayscale_shader: graphics::Shader,
    pub tile_night_shader: graphics::Shader,
    pub erosion_shader: graphics::Shader,
    pub glass_shader: graphics::Shader,
    pub(crate) shader_params: ShaderParams<BlurUniforms>,
    pub(crate) shader_params_second_pass: ShaderParams<BlurUniforms>,
}

// check if image is in cache, if not, add it
pub fn check_image_cache<'a>(
    image_cache: &'a mut ImageCache,
    ctx: &Context,
    path: &str,
) -> GameResult<&'a Image> {
    image_cache.get(ctx, path)
}

// Visual style for a raised UI panel. Composes a soft drop shadow, a base fill, a top gloss
// sheen, a border, and a thin inner highlight so panels read as lit-from-above instead of flat.
#[derive(Clone)]
pub struct PanelStyle {
    pub base_color: Color,
    pub border_color: Color,
    pub border_width: f32,
    // Strength of the white sheen over the top of the panel (0.0 = none, ~0.18 = glossy).
    pub gloss: f32,
    // Opacity of the drop shadow (0.0 = no shadow).
    pub shadow_alpha: f32,
    // How far the drop shadow extends down/right, in pixels (scale this for large panels).
    pub shadow_offset: f32,
    // Thin bright line just inside the border, the glossy "lip".
    pub highlight: bool,
}

// Optical controls for a backdrop-sampling glass panel. Clear and frosted glass use the same
// rendering path; the presets only change how strongly the backdrop is blurred and treated.
pub struct GlassStyle {
    pub tint_top: Color,
    pub tint_bottom: Color,
    pub blur: f32,
    pub refraction: f32,
    pub saturation: f32,
    pub grain: f32,
    pub bevel_light: f32,
    pub bevel_dark: f32,
    pub sheen: f32,
    // Final compositing opacity. Values below 1.0 make glass an optical overlay on an existing
    // colored control instead of replacing that control's complete background.
    pub opacity: f32,
    // Analytic SDF hairline border rendered directly in the glass shader.
    pub border_color: Color,
    pub border_width: f32,
}

impl GlassStyle {
    pub fn clear(tint_top: Color, tint_bottom: Color) -> Self {
        GlassStyle {
            tint_top,
            tint_bottom,
            blur: 0.75,
            refraction: 3.0,
            saturation: 1.0,
            grain: 0.001,
            bevel_light: 0.16,
            bevel_dark: 0.08,
            sheen: 0.025,
            opacity: 1.0,
            border_color: Color::new(1.0, 1.0, 1.0, 0.0),
            border_width: 0.0,
        }
    }

    pub fn frosted(tint_top: Color, tint_bottom: Color) -> Self {
        GlassStyle {
            tint_top,
            tint_bottom,
            blur: 12.0,
            refraction: 16.0,
            saturation: 1.18,
            grain: 0.012,
            bevel_light: 0.36,
            bevel_dark: 0.18,
            sheen: 0.05,
            opacity: 1.0,
            border_color: Color::new(1.0, 1.0, 1.0, 0.0),
            border_width: 0.0,
        }
    }
}

impl PanelStyle {
    // A glossy raised panel with sensible defaults; tweak fields after if needed.
    pub fn glossy(base_color: Color, border_color: Color) -> Self {
        PanelStyle {
            base_color,
            border_color,
            border_width: 4.0,
            gloss: 0.16,
            shadow_alpha: 0.32,
            shadow_offset: 6.0,
            highlight: true,
        }
    }
}

// Compact mobile-game resource bar: a transparent glass-like track, a colored capacity fill, a
// small upper shine, and a crisp black outline. Icon and value are drawn on top by the caller.
pub(crate) fn draw_resource_bar(
    ctx: &mut Context,
    canvas: &mut graphics::Canvas,
    rect: graphics::Rect,
    radius: f32,
    fill_color: Color,
    percentage: f32,
) -> GameResult {
    let outline_width = 3.0;
    // Stroke geometry is centered on `rect`, so only half of its width lies inside the bar. Match
    // that inner edge exactly; using the full width leaves a visible transparent seam.
    let inset = outline_width * 0.5;
    let inner_rect = graphics::Rect::new(
        rect.x + inset,
        rect.y + inset,
        (rect.w - inset * 2.0).max(0.0),
        (rect.h - inset * 2.0).max(0.0),
    );
    let inner_radius = (radius - inset)
        .max(0.0)
        .min(inner_rect.w * 0.5)
        .min(inner_rect.h * 0.5);

    let shadow = graphics::Mesh::new_rounded_rectangle(
        ctx,
        graphics::DrawMode::fill(),
        graphics::Rect::new(rect.x + 3.0, rect.y + 4.0, rect.w, rect.h),
        radius,
        Color::new(0.0, 0.0, 0.0, 0.48),
    )?;
    canvas.draw(&shadow, DrawParam::default());

    let track = graphics::Mesh::new_rounded_rectangle(
        ctx,
        graphics::DrawMode::fill(),
        inner_rect,
        inner_radius,
        Color::new(0.70, 0.78, 0.88, 0.14),
    )?;
    canvas.draw(&track, DrawParam::default());

    let track_shine = graphics::Mesh::new_rounded_rectangle(
        ctx,
        graphics::DrawMode::fill(),
        graphics::Rect::new(
            inner_rect.x,
            inner_rect.y,
            inner_rect.w,
            inner_rect.h * 0.38,
        ),
        inner_radius.min(inner_rect.h * 0.19),
        Color::new(1.0, 1.0, 1.0, 0.10),
    )?;
    canvas.draw(&track_shine, DrawParam::default());

    let inner_w = inner_rect.w;
    let inner_h = inner_rect.h;
    let fill_w = inner_w * percentage.clamp(0.0, 1.0);
    if fill_w > 0.0 && inner_h > 0.0 {
        let fill_rect = graphics::Rect::new(inner_rect.x, inner_rect.y, fill_w, inner_h);
        let fill_radius = (radius - inset)
            .max(0.0)
            .min(fill_w * 0.5)
            .min(inner_h * 0.5);
        let fill = graphics::Mesh::new_rounded_rectangle(
            ctx,
            graphics::DrawMode::fill(),
            fill_rect,
            fill_radius,
            fill_color,
        )?;
        canvas.draw(&fill, DrawParam::default());

        let shine_rect =
            graphics::Rect::new(fill_rect.x, fill_rect.y, fill_rect.w, fill_rect.h * 0.42);
        let shine = graphics::Mesh::new_rounded_rectangle(
            ctx,
            graphics::DrawMode::fill(),
            shine_rect,
            fill_radius.min(shine_rect.h * 0.5),
            Color::new(1.0, 1.0, 1.0, 0.22),
        )?;
        canvas.draw(&shine, DrawParam::default());
    }

    let outline = graphics::Mesh::new_rounded_rectangle(
        ctx,
        graphics::DrawMode::Stroke(
            graphics::StrokeOptions::default().with_line_width(outline_width),
        ),
        rect,
        radius,
        Color::BLACK,
    )?;
    canvas.draw(&outline, DrawParam::default());

    Ok(())
}

// Draw a composed, modern architectural rounded panel (diffused downward shadow, rich base fill,
// subtle top edge sheen without a harsh mid-panel seam, and a single crisp outer border).
pub fn draw_panel(
    ctx: &mut Context,
    canvas: &mut graphics::Canvas,
    rect: graphics::Rect,
    radius: f32,
    style: &PanelStyle,
) -> GameResult {
    let rad = radius.min(rect.h * 0.5).min(rect.w * 0.5).max(0.0);

    // 1. Diffused downward ambient shadow.
    if style.shadow_alpha > 0.0 {
        draw_soft_shadow(
            ctx,
            canvas,
            rect,
            rad,
            style.shadow_offset.max(3.0),
            (style.shadow_offset * 1.4).max(5.0),
            style.shadow_alpha,
        )?;
    }

    // 2. Base fill.
    let base = graphics::Mesh::new_rounded_rectangle(
        ctx,
        graphics::DrawMode::fill(),
        rect,
        rad,
        style.base_color,
    )?;
    canvas.draw(&base, DrawParam::default());

    // 3. Subtle top specular lip inside the border (no mid-panel horizontal band).
    if style.highlight && style.gloss > 0.0 && rect.w > 12.0 && rect.h > 12.0 {
        let lip_alpha = (style.gloss * 0.35).clamp(0.0, 0.08);
        let inset = style.border_width.min(2.2) + 0.5;
        let lip_w = (rect.w - rad * 1.6).max(4.0);
        let lip = graphics::Mesh::new_rectangle(
            ctx,
            graphics::DrawMode::fill(),
            graphics::Rect::new(rect.x + (rect.w - lip_w) * 0.5, rect.y + inset, lip_w, 1.0),
            Color::new(1.0, 0.96, 0.86, lip_alpha),
        )?;
        canvas.draw(&lip, DrawParam::default());
    }

    // 4. Single crisp outer border (no double inner outline).
    if style.border_width > 0.0 {
        let bw = style.border_width.min(2.2);
        let border = graphics::Mesh::new_rounded_rectangle(
            ctx,
            graphics::DrawMode::Stroke(graphics::StrokeOptions::default().with_line_width(bw)),
            rect,
            rad,
            style.border_color,
        )?;
        canvas.draw(&border, DrawParam::default());
    }

    Ok(())
}

// Draw a frosted-glass panel. `backdrop` must be a window-sized capture of everything behind the
// panel (texel == screen pixel); the glass shader samples it at each fragment's screen position,
// blurs and tints it, and masks the result to a rounded rectangle. `resolution` is the window size
// the backdrop was captured at. Build a fresh ShaderParams per call so callers holding only an
// immutable &Shaders can still use it.
/// What a glass panel refracts: the image behind it (drawn at window `resolution`) and the
/// glass shader.
#[derive(Clone, Copy)]
pub struct GlassBackdrop<'a> {
    pub shader: &'a graphics::Shader,
    pub image: &'a Image,
    pub resolution: (f32, f32),
}

pub fn draw_glass_panel(
    ctx: &mut Context,
    canvas: &mut graphics::Canvas,
    image_cache: &mut ImageCache,
    glass: &GlassBackdrop,
    rect: graphics::Rect,
    radius: f32,
    style: &GlassStyle,
) -> GameResult {
    let GlassBackdrop {
        shader: glass_shader,
        image: backdrop,
        resolution,
    } = *glass;
    let uniforms = GlassUniforms {
        resolution_rect: Std140Vec4 {
            x: resolution.0,
            y: resolution.1,
            z: rect.w,
            w: rect.h,
        },
        tint_top: Std140Vec4 {
            x: style.tint_top.r,
            y: style.tint_top.g,
            z: style.tint_top.b,
            w: style.tint_top.a,
        },
        tint_bottom: Std140Vec4 {
            x: style.tint_bottom.r,
            y: style.tint_bottom.g,
            z: style.tint_bottom.b,
            w: style.tint_bottom.a,
        },
        geometry: Std140Vec4 {
            x: radius,
            y: style.blur,
            z: rect.x,
            w: rect.y,
        },
        optics: Std140Vec4 {
            x: style.refraction,
            y: style.saturation,
            z: style.grain,
            w: style.sheen,
        },
        bevel: Std140Vec4 {
            x: style.bevel_light,
            y: style.bevel_dark,
            z: style.opacity,
            w: style.border_width,
        },
        border_color: Std140Vec4 {
            x: style.border_color.r,
            y: style.border_color.g,
            z: style.border_color.b,
            w: style.border_color.a,
        },
    };

    // Render the panel into its own offscreen image, NOT straight onto `canvas`. The glass shader
    // uses group(3) params, and ggez never unbinds params once set (set_default_shader only resets
    // the shader) — so drawing glass directly on `canvas` leaves the GlassUniforms bind group at
    // group 3, and the next default-shader draw (e.g. the menu video) trips a "bind group at index 3
    // incompatible" validation crash. Compositing an offscreen image back with the default shader
    // keeps the param state fully contained (same approach as draw_image_with_blur). The shader
    // re-derives true screen position from origin_x/origin_y, so backdrop sampling stays correct.
    // The target comes from the render-target pool: allocating a texture per panel per frame is
    // what made dragging UI feel laggy.
    let panel_w = rect.w.max(1.0).ceil() as u32;
    let panel_h = rect.h.max(1.0).ceil() as u32;
    let panel_img = image_cache.acquire_render_target(ctx, panel_w, panel_h);

    // Params are rebuilt per call: ggez 0.9.3's ShaderParams::set_uniforms binds the whole arena
    // buffer, so its dynamic offset overruns on the second update in a frame (validation crash).
    // A small bind-group build per panel is cheap next to the texture allocations the pool avoids.
    let params = graphics::ShaderParamsBuilder::new(&uniforms).build(ctx);
    {
        let mut panel_canvas = graphics::Canvas::from_image(
            ctx,
            panel_img.clone(),
            Some(Color::new(0.0, 0.0, 0.0, 0.0)),
        );
        panel_canvas.set_shader(glass_shader);
        panel_canvas.set_shader_params(&params);
        panel_canvas.draw(
            backdrop,
            DrawParam::default().dest([0.0, 0.0]).scale([
                rect.w / backdrop.width() as f32,
                rect.h / backdrop.height() as f32,
            ]),
        );
        panel_canvas.set_default_shader();
        panel_canvas.finish(ctx)?;
    }

    canvas.draw(&panel_img, DrawParam::default().dest([rect.x, rect.y]));

    Ok(())
}

/// Soft, radially diffused ambient shadow drawn beneath floating glass surfaces (centered X,
/// gentle downward Y offset, expanding spread so there is no hard diagonal staircase).
pub fn draw_soft_shadow(
    ctx: &mut Context,
    canvas: &mut graphics::Canvas,
    rect: graphics::Rect,
    radius: f32,
    y_offset: f32,
    spread: f32,
    total_alpha: f32,
) -> GameResult {
    if total_alpha <= 0.0 || rect.w <= 0.0 || rect.h <= 0.0 {
        return Ok(());
    }
    const STEPS: [(f32, f32); 4] = [(1.0, 0.16), (0.68, 0.22), (0.38, 0.28), (0.14, 0.34)];
    for (t, weight) in STEPS {
        let pad = spread * t;
        let sr = graphics::Rect::new(
            rect.x - pad,
            rect.y + y_offset * (0.45 + 0.55 * t) - pad * 0.55,
            rect.w + pad * 2.0,
            rect.h + pad * 1.6,
        );
        let rad = (radius + pad).min(sr.h * 0.5).min(sr.w * 0.5).max(0.0);
        let mesh = graphics::Mesh::new_rounded_rectangle(
            ctx,
            graphics::DrawMode::fill(),
            sr,
            rad,
            Color::new(0.0, 0.0, 0.0, (total_alpha * weight).clamp(0.0, 1.0)),
        )?;
        canvas.draw(&mesh, DrawParam::default());
    }
    Ok(())
}

pub(crate) fn transparent_placeholder_image(ctx: &mut Context) -> Image {
    // 1x1 transparent pixel so gateway index alignment is preserved when hover art is absent.
    Image::from_pixels(
        ctx,
        &[0, 0, 0, 0],
        graphics::ImageFormat::Rgba8UnormSrgb,
        1,
        1,
    )
}

pub(crate) fn get_gateway_hover_images(
    image_cache: &mut ImageCache,
    ctx: &mut Context,
    building: &str,
    location: &Location,
    time: &u8,
) -> GameResult<Vec<(Image, bool)>> {
    let gateway_hover_images = if let Some(gateways) = &location.gateways {
        let mut images = Vec::new();
        for gateway in gateways {
            let hover_path = world::gateway_hover_image_path(
                building,
                &location.name,
                gateway,
                game_config::time_period_art(*time),
            );
            // Missing hover art must not abort world entry (same philosophy as location BGs).
            // Keep a placeholder so gateway indices still line up for hit-testing / hover flags.
            match check_image_cache(image_cache, ctx, &hover_path) {
                Ok(image) => {
                    log::trace!("added image to cache: {:?}", hover_path);
                    images.push((image.clone(), false));
                }
                Err(error) => {
                    log::warn!(
                        "gateway hover missing (left gateway active): {} — {}",
                        hover_path,
                        error
                    );
                    images.push((transparent_placeholder_image(ctx), false));
                }
            }
        }
        images
    } else {
        Vec::new()
    };
    Ok(gateway_hover_images)
}

pub(crate) fn queue_gateway_hover_images(
    image_cache: &mut ImageCache,
    building: &str,
    location: &Location,
    time: &u8,
) -> GameResult<()> {
    if let Some(gateways) = &location.gateways {
        for gateway in gateways {
            let hover_path = world::gateway_hover_image_path(
                building,
                &location.name,
                gateway,
                game_config::time_period_art(*time),
            );
            image_cache.request(&hover_path);
        }
    }

    Ok(())
}

#[cfg_attr(not(test), allow(dead_code))]
pub(crate) fn calculate_movie_scale_and_position(
    frame_width: f32,
    frame_height: f32,
    viewport_width: f32,
    viewport_height: f32,
    offset_x: f32,
    offset_y: f32,
    display_type: &MovieDisplayType,
) -> (f32, f32, f32) {
    let (dest, scale) = movie_transform(
        frame_width,
        frame_height,
        MovieViewport::new(viewport_width, viewport_height, offset_x, offset_y),
        display_type,
    );
    (scale[0], dest[0], dest[1])
}

/// How a hoverable image looks: its tint at rest and while hovered, and how far the hover glow
/// reaches beyond it.
#[derive(Clone, Copy, Debug)]
pub(crate) struct HoverGlow {
    pub size: f32,
    pub base: graphics::Color,
    pub hover: graphics::Color,
}

pub(crate) fn draw_image_with_optional_hover(
    canvas: &mut graphics::Canvas,
    glow_shader: &graphics::Shader,
    image: &Image,
    scale: [f32; 2],
    dest: [f32; 2],
    hover: bool,
    glow: HoverGlow,
) {
    let ([scale_x, scale_y], [x_pos, y_pos]) = (scale, dest);
    let HoverGlow {
        size: outer_glow_size,
        base: base_color,
        hover: hover_color,
    } = glow;
    if hover {
        canvas.set_shader(glow_shader);
        // canvas.draw(image, DrawParam::default()
        //     .scale([scale_x * (1.0 + outer_glow_size), scale_y  * (1.0 + outer_glow_size)])
        //     .dest([x_pos - (outer_glow_size * 0.5) * image.width() as f32 * scale_x, y_pos - (outer_glow_size * 0.5) * image.height() as f32 * scale_y])
        //     .color([1.0, 1.0, 1.0, 1.0]));

        canvas.draw(
            image,
            DrawParam::default()
                .scale([
                    scale_x + (outer_glow_size / image.width() as f32),
                    scale_y + (outer_glow_size / image.height() as f32),
                ])
                .dest([x_pos - outer_glow_size * 0.5, y_pos - outer_glow_size * 0.5])
                .color(base_color),
        );

        canvas.set_default_shader();
    }

    canvas.draw(
        image,
        DrawParam::default()
            .scale([scale_x, scale_y])
            .dest([x_pos, y_pos]) // fixed: was scale_y
            .color(if hover { hover_color } else { base_color }),
    );
}

pub fn draw_image_in_grayscale(
    canvas: &mut graphics::Canvas,
    grayscale_shader: &graphics::Shader,
    image: &Image,
    scale_x: f32,
    scale_y: f32,
    x_pos: f32,
    y_pos: f32,
) -> GameResult {
    canvas.set_shader(grayscale_shader);
    // canvas.draw(image, DrawParam::default()
    //     .scale([scale_x * (1.0 + outer_glow_size), scale_y  * (1.0 + outer_glow_size)])
    //     .dest([x_pos - (outer_glow_size * 0.5) * image.width() as f32 * scale_x, y_pos - (outer_glow_size * 0.5) * image.height() as f32 * scale_y])
    //     .color([1.0, 1.0, 1.0, 1.0]));

    canvas.draw(
        image,
        DrawParam::default()
            .scale([scale_x, scale_y])
            .dest([x_pos, y_pos])
            .color([1.0, 1.0, 1.0, 1.0]),
    );

    canvas.set_default_shader();

    Ok(())
}

pub(crate) fn draw_image_with_blur(
    ctx: &mut Context,
    canvas: &mut graphics::Canvas,
    shaders: &mut Shaders,
    image_cache: &mut ImageCache,
    image: &Image,
    scale: [f32; 2],
    dest: [f32; 2],
) -> GameResult {
    let blur_shader = &shaders.blur_shader;
    let params = &mut shaders.shader_params;
    let second_pass_params = &mut shaders.shader_params_second_pass;
    // The blur samples neighbouring texels of the image being blurred, so its step is one
    // texel of that image (not of the window).
    let (width, height) = (image.width() as f32, image.height() as f32);
    for (pass, direction) in [
        (&mut *params, (1.0, 0.0)),
        (&mut *second_pass_params, (0.0, 1.0)),
    ] {
        pass.set_uniforms(
            ctx,
            &BlurUniforms {
                blur_direction_x: direction.0,
                blur_direction_y: direction.1,
                resolution_x: width,
                resolution_y: height,
                blur_amount: 2.0,
            },
        );
    }
    // Pooled targets: this runs every dirty frame for dialogue backgrounds, and allocating two
    // background-sized textures per frame was a major source of input lag.
    let first_pass_image = image_cache.acquire_render_target(ctx, image.width(), image.height());
    let mut first_pass_canvas = graphics::Canvas::from_image(
        ctx,
        first_pass_image.clone(),
        Some(graphics::Color::new(0.0, 0.0, 0.0, 0.0)),
    );

    first_pass_canvas.set_shader(blur_shader);
    first_pass_canvas.set_shader_params(params);
    first_pass_canvas.draw(image, DrawParam::default().dest([0.0, 0.0]));
    first_pass_canvas.set_default_shader();
    first_pass_canvas.finish(ctx)?;

    // Second pass (vertical blur)
    let second_pass_image = image_cache.acquire_render_target(ctx, image.width(), image.height());
    let mut second_pass_canvas = graphics::Canvas::from_image(
        ctx,
        second_pass_image.clone(),
        Some(graphics::Color::new(0.0, 0.0, 0.0, 0.0)),
    );

    second_pass_canvas.set_shader(blur_shader);
    second_pass_canvas.set_shader_params(second_pass_params);
    second_pass_canvas.draw(&first_pass_image, DrawParam::default().dest([0.0, 0.0]));
    second_pass_canvas.set_default_shader();
    second_pass_canvas.finish(ctx)?;

    // Draw the final blurred image to the main canvas
    canvas.draw(
        &second_pass_image,
        DrawParam::default().scale(scale).dest(dest),
    );

    Ok(())
}

// Char-aware truncation with an ellipsis; slicing by bytes would panic on multi-byte text.
pub fn truncate_chars(text: &str, max_chars: usize) -> String {
    if text.chars().count() <= max_chars {
        text.to_string()
    } else {
        text.chars().take(max_chars).collect::<String>() + "..."
    }
}

// A filled circle with a white check mark, centered on (cx, cy). Used by the quest app to
// mark finished quests and steps.
pub fn draw_check_circle(
    ctx: &mut Context,
    canvas: &mut graphics::Canvas,
    cx: f32,
    cy: f32,
    radius: f32,
    color: Color,
) -> GameResult {
    let circle = graphics::Mesh::new_circle(
        ctx,
        graphics::DrawMode::fill(),
        [cx, cy],
        radius,
        0.5,
        color,
    )?;
    canvas.draw(&circle, DrawParam::default());

    let stroke = (radius * 0.22).max(1.5);
    let check = graphics::Mesh::new_polyline(
        ctx,
        graphics::DrawMode::Stroke(graphics::StrokeOptions::default().with_line_width(stroke)),
        &[
            [cx - radius * 0.45, cy + radius * 0.02],
            [cx - radius * 0.12, cy + radius * 0.38],
            [cx + radius * 0.48, cy - radius * 0.32],
        ],
        Color::WHITE,
    )?;
    canvas.draw(&check, DrawParam::default());
    Ok(())
}

/// Outlined text: the font and size, the outline thickness, and the fill and outline colors.
#[derive(Clone, Copy, Debug)]
pub struct StrokedText<'a> {
    pub font: &'a str,
    pub size: f32,
    pub stroke: f32,
    pub fill: graphics::Color,
    pub outline: graphics::Color,
}

impl<'a> StrokedText<'a> {
    /// An outline that scales with the font: 5% of its size.
    pub fn new(font: &'a str, size: f32, fill: graphics::Color, outline: graphics::Color) -> Self {
        Self {
            font,
            size,
            stroke: size * 0.05,
            fill,
            outline,
        }
    }

    fn text(&self, text: &str) -> graphics::Text {
        graphics::Text::new(
            graphics::TextFragment::new(text)
                .scale(self.size)
                .font(self.font),
        )
    }
}

// The outline is the text drawn eight times around its position, then the fill on top.
fn draw_outlined(
    canvas: &mut graphics::Canvas,
    text: &graphics::Text,
    style: &StrokedText,
    at: [f32; 2],
) {
    let stroke = style.stroke;
    let stroke_offsets = [
        (stroke, 0.0),
        (-stroke, 0.0),
        (0.0, stroke),
        (0.0, -stroke),
        (stroke, stroke),
        (-stroke, stroke),
        (stroke, -stroke),
        (-stroke, -stroke),
    ];
    for (dx, dy) in stroke_offsets {
        canvas.draw(
            text,
            DrawParam::default()
                .dest([at[0] + dx, at[1] + dy])
                .color(style.outline),
        );
    }
    canvas.draw(text, DrawParam::default().dest(at).color(style.fill));
}

/// Outlined text with its top-left corner at `at`.
pub fn draw_text_with_stroke(
    canvas: &mut graphics::Canvas,
    text: &str,
    style: StrokedText,
    at: [f32; 2],
) -> GameResult {
    draw_outlined(canvas, &style.text(text), &style, at);
    Ok(())
}

/// Outlined text whose top edge is centered on `at`.
pub fn draw_centralized_text_with_stroke(
    ctx: &Context,
    canvas: &mut graphics::Canvas,
    text: &str,
    style: StrokedText,
    at: [f32; 2],
) -> GameResult {
    let text = style.text(text);
    let width = text.dimensions(ctx).map(|rect| rect.w).unwrap_or(0.0);
    draw_outlined(canvas, &text, &style, [at[0] - width / 2.0, at[1]]);
    Ok(())
}

/// Outlined text whose left edge is centered vertically on `at`.
pub fn draw_vertically_centralized_text_with_stroke(
    ctx: &Context,
    canvas: &mut graphics::Canvas,
    text: &str,
    style: StrokedText,
    at: [f32; 2],
) -> GameResult {
    let text = style.text(text);
    let height = text.dimensions(ctx).map(|rect| rect.h).unwrap_or(0.0);
    draw_outlined(canvas, &text, &style, [at[0], at[1] - height / 2.0]);
    Ok(())
}

// fn draw_glass(
//     ctx: &mut Context,
//     canvas: &mut graphics::Canvas,
//     glass_shader: &graphics::Shader,
//     glass_params: &ShaderParams<GlassUniforms>,
//     mesh: &graphics::Mesh,
//     x_pos: f32,
//     y_pos: f32,
//     width: u32,
//     height: u32,
// ) -> GameResult {
//     let format = ctx.gfx.surface_format();

//     let glass_image = graphics::Image::new_canvas_image(ctx, format, width, height, 1);
//     let mut glass_canvas = graphics::Canvas::from_image(ctx, glass_image.clone(), Some(graphics::Color::new(0.0, 0.0, 0.0, 0.0)));

//     glass_canvas.set_shader(glass_shader);
//     glass_canvas.set_shader_params(glass_params);
//     glass_canvas.draw(
//         mesh,
//         DrawParam::default().dest([0.0, 0.0]),
//     );
//     glass_canvas.set_default_shader();
//     glass_canvas.finish(ctx)?;

//     canvas.draw(
//         &glass_image,
//         DrawParam::default()
//             .dest([x_pos, y_pos]),
//     );

//     Ok(())
// }

/// One button of [`draw_confirm_dialog`]: its interaction id, label, and whether it is the
/// destructive choice (drawn red).
pub struct ConfirmButton<'a> {
    pub id: &'a str,
    pub label: &'a str,
    pub danger: bool,
}

/// A modal question over the whole window: a shade that swallows clicks (registered as
/// `blocker_id`), a panel with a title and one detail line, and up to three buttons whose ids
/// are registered for hit-testing. Callers own the answer: they hit-test the ids.
pub fn draw_confirm_dialog(
    ctx: &mut Context,
    canvas: &mut graphics::Canvas,
    viewport: Viewport,
    blocker_id: &str,
    title: &str,
    detail: &str,
    buttons: &[ConfirmButton],
) -> GameResult {
    let window = ctx.gfx.window().inner_size();
    let blocker = graphics::Rect::new(0.0, 0.0, window.width as f32, window.height as f32);
    crate::interaction::register(blocker_id, blocker);
    let shade = graphics::Mesh::new_rectangle(
        ctx,
        graphics::DrawMode::fill(),
        blocker,
        Color::new(0.0, 0.0, 0.0, 0.7),
    )?;
    canvas.draw(&shade, DrawParam::default());

    let theme = &game_config::get().presentation.ui_theme;
    let scale = viewport.height / 1080.0;
    let dialog_w = 760.0 * scale;
    let dialog_h = 280.0 * scale;
    let dialog_rect = graphics::Rect::new(
        viewport.offset_x + (viewport.width - dialog_w) / 2.0,
        viewport.offset_y + (viewport.height - dialog_h) / 2.0,
        dialog_w,
        dialog_h,
    );
    let mut dlg_style = PanelStyle::glossy(
        Color::from(theme.panel_color),
        Color::from(theme.panel_border_color),
    );
    dlg_style.border_width = 1.6;
    draw_panel(ctx, canvas, dialog_rect, 18.0 * scale, &dlg_style)?;
    draw_centralized_text_with_stroke(
        ctx,
        canvas,
        title,
        StrokedText::new(
            "HostGroteskBold",
            40.0 * scale,
            Color::from(theme.accent_color),
            Color::BLACK,
        ),
        [
            dialog_rect.x + dialog_rect.w / 2.0,
            dialog_rect.y + 36.0 * scale,
        ],
    )?;
    draw_centralized_text_with_stroke(
        ctx,
        canvas,
        detail,
        StrokedText::new(
            "HostGroteskBoldLight",
            27.0 * scale,
            Color::from(theme.text_secondary),
            Color::BLACK,
        ),
        [
            dialog_rect.x + dialog_rect.w / 2.0,
            dialog_rect.y + 98.0 * scale,
        ],
    )?;

    let button_w = 240.0 * scale;
    let gap = 34.0 * scale;
    let count = buttons.len().max(1) as f32;
    let row_w = button_w * count + gap * (count - 1.0);
    let mut x = dialog_rect.x + (dialog_rect.w - row_w) / 2.0;
    for button in buttons {
        let rect = graphics::Rect::new(x, dialog_rect.y + 180.0 * scale, button_w, 60.0 * scale);
        crate::interaction::register(button.id, rect);
        let hovered = crate::interaction::is_hovered(button.id);
        let (base, hover, border) = if button.danger {
            let dc = theme.danger_color;
            (
                Color::from(dc),
                Color::new((dc[0] * 1.25).min(1.0), (dc[1] * 1.25).min(1.0), (dc[2] * 1.25).min(1.0), 1.0),
                Color::from(theme.danger_border_color),
            )
        } else {
            (
                Color::from(theme.card_color),
                Color::from(theme.card_hover_color),
                Color::from(if hovered {
                    theme.card_hover_border_color
                } else {
                    theme.card_border_color
                }),
            )
        };
        let mut bstyle = PanelStyle::glossy(if hovered { hover } else { base }, border);
        bstyle.border_width = 1.5;
        draw_panel(ctx, canvas, rect, 12.0 * scale, &bstyle)?;
        draw_centralized_text_with_stroke(
            ctx,
            canvas,
            button.label,
            StrokedText::new(
                "HostGroteskBold",
                30.0 * scale,
                Color::from(theme.text_primary),
                Color::BLACK,
            ),
            [rect.x + rect.w / 2.0, rect.y + 10.0 * scale],
        )?;
        x += button_w + gap;
    }
    Ok(())
}

#[cfg(test)]
mod movie_layout_tests {
    use super::calculate_movie_scale_and_position;
    use crate::main_state::embedded_movie_audio_for_video_boundary;
    use crate::movie::{MovieAudioTrack, MovieDisplayType, MoviePlaying};

    fn movie_with_audio(movie_audio: Option<MovieAudioTrack>) -> MoviePlaying {
        let mut movie = MoviePlaying::legacy(vec!["/movies/test.webm".to_string()], true);
        movie.set_audio(movie_audio);
        movie
    }

    #[test]
    fn fullscreen_movie_covers_and_centers_on_the_viewport() {
        let (scale, x, y) = calculate_movie_scale_and_position(
            1000.0,
            1000.0,
            1600.0,
            900.0,
            100.0,
            50.0,
            &MovieDisplayType::Fullscreen,
        );

        assert_eq!(scale, 1.6);
        assert_eq!(x, 100.0);
        assert_eq!(y, -300.0);
    }

    #[test]
    fn right_movie_remains_aligned_to_the_viewport_edge() {
        let (scale, x, y) = calculate_movie_scale_and_position(
            900.0,
            900.0,
            1600.0,
            900.0,
            100.0,
            50.0,
            &MovieDisplayType::Right,
        );

        assert_eq!(scale, 1.0);
        assert_eq!(x, 800.0);
        assert_eq!(y, 50.0);
    }

    #[test]
    fn external_movie_audio_is_not_restarted_at_video_loop_boundaries() {
        let looping = movie_with_audio(Some(MovieAudioTrack {
            path: "/sounds/effects/loop.wav".to_string(),
            looped: true,
        }));
        let one_shot = movie_with_audio(Some(MovieAudioTrack {
            path: "/sounds/effects/impact.wav".to_string(),
            looped: false,
        }));
        let embedded = movie_with_audio(None);

        assert_eq!(embedded_movie_audio_for_video_boundary(&looping, 0), None);
        assert_eq!(embedded_movie_audio_for_video_boundary(&one_shot, 0), None);
        assert_eq!(
            embedded_movie_audio_for_video_boundary(&embedded, 0),
            Some(("/movies/test.webm".to_string(), true))
        );
    }
}
