use crate::image_cache::ImageCache;
use crate::player::Player;
use crate::{
    check_image_cache, draw_glass_panel, GameState, GameStateType, GlassBackdrop, GlassStyle,
    Shaders, UIChange,
};
use ggez::event::MouseButton;
use ggez::graphics::DrawParam;
use ggez::input::keyboard::KeyInput;
use ggez::{graphics, Context, GameResult};

use crate::constants::{background_height, background_width};

// Add these fields to WorldState
pub struct HomePageState {
    dirty: bool,
    hover_home_button: Option<i8>,
    transition_to_state: Option<GameStateType>,
}

// Update the new function
impl HomePageState {
    pub fn new(_ctx: &mut Context) -> GameResult<HomePageState> {
        Ok(HomePageState {
            dirty: true,
            hover_home_button: None,
            transition_to_state: None,
        })
    }
}

impl GameState for HomePageState {
    fn update(&mut self, _ctx: &mut Context, _player: &mut Player) -> GameResult {
        Ok(())
    }

    fn draw(
        &mut self,
        ctx: &mut Context,
        canvas: &mut graphics::Canvas,
        image_cache: &mut ImageCache,
        _player: &mut Player,
        shaders: &Shaders,
    ) -> GameResult {
        self.dirty = false;

        let window_size = ctx.gfx.window().inner_size();
        let window_width = window_size.width as f32;
        let window_height = window_size.height as f32;

        // Calculate viewport dimensions and offsets
        let (viewport_width, viewport_height, offset_x, offset_y) =
            self.get_scaled_dimensions(window_width, window_height);

        // Draw background scaled to viewport
        let scale_x = viewport_width / background_width();
        let scale_y = viewport_height / background_height();

        // Capture the backdrop into a window-sized image so the glass buttons can sample it.
        // Every layer is optional: a configured background image, otherwise the flat
        // background_color — unless videos are configured, whose frames (drawn to the window
        // before this state) must stay visible, so the capture stays transparent there.
        let presentation = &crate::game_config::get().presentation.homepage;
        let has_videos = presentation.videos_count > 0 && presentation.videos_path.is_some();

        let scene_img =
            image_cache.acquire_render_target(ctx, window_size.width, window_size.height);
        {
            let mut scene_canvas = graphics::Canvas::from_image(
                ctx,
                scene_img.clone(),
                Some(graphics::Color::new(0.0, 0.0, 0.0, 0.0)),
            );
            match &presentation.background {
                Some(background) => {
                    let home_page = check_image_cache(image_cache, ctx, background)?.clone();
                    let bg_scale = viewport_height / home_page.height() as f32;
                    scene_canvas.draw(
                        &home_page,
                        DrawParam::default()
                            .scale([bg_scale, bg_scale])
                            .dest([offset_x, offset_y])
                            .color([1.0, 1.0, 1.0, 1.0]),
                    );
                }
                None if !has_videos => {
                    scene_canvas.draw(
                        &graphics::Quad,
                        DrawParam::default()
                            .dest([offset_x, offset_y])
                            .scale([viewport_width, viewport_height])
                            .color(presentation.background_color),
                    );
                }
                None => {}
            }
            scene_canvas.finish(ctx)?;
        }

        // Blit the captured backdrop as the visible layer.
        canvas.draw(&scene_img, DrawParam::default().dest([0.0, 0.0]));

        // Optional drawn title, positioned in the same logical space as the buttons.
        if let Some(title) = &presentation.title {
            let text = graphics::Text::new(
                graphics::TextFragment::new(title.text.clone())
                    .font(title.font.clone())
                    .scale(title.size * scale_y),
            );
            let dimensions = text.measure(ctx)?;
            let dest = [
                offset_x + title.position[0] * scale_x - dimensions.x * 0.5,
                offset_y + title.position[1] * scale_y - dimensions.y * 0.5,
            ];
            if title.shadow {
                let shadow_offset = title.size * scale_y * 0.045;
                canvas.draw(
                    &text,
                    DrawParam::default()
                        .dest([dest[0] + shadow_offset, dest[1] + shadow_offset])
                        .color([0.0, 0.0, 0.0, 0.55]),
                );
            }
            canvas.draw(&text, DrawParam::default().dest(dest).color(title.color));
        }

        // Menu buttons: a configured button image, or the drawn glass look by default.
        // (`presentation.button` is a parsed-but-inert legacy field; see game_config.rs.)
        let button_image = match &presentation.button_image {
            Some(path) => Some(check_image_cache(image_cache, ctx, path)?.clone()),
            None => None,
        };
        let [button_x, button_y, button_width, button_height, button_step_y] =
            presentation.button_layout;
        for i in 0..presentation.buttons.len() {
            let hovered = self.hover_home_button == Some(i as i8);

            let rect = graphics::Rect::new(
                offset_x + button_x * scale_x,
                offset_y + button_y * scale_y + (i as f32 * button_step_y * scale_y),
                button_width * scale_x,
                button_height * scale_y,
            );
            crate::interaction::register(format!("home:button_{}", i), rect);

            match &button_image {
                Some(image) => {
                    let brightness = if hovered { 1.15 } else { 1.0 };
                    canvas.draw(
                        image,
                        DrawParam::default()
                            .dest([rect.x, rect.y])
                            .scale([
                                rect.w / image.width() as f32,
                                rect.h / image.height() as f32,
                            ])
                            .color([brightness, brightness, brightness, 1.0]),
                    );
                }
                None => {
                    crate::ui_draw::draw_soft_shadow(
                        ctx,
                        canvas,
                        rect,
                        presentation.corner_radius * scale_y,
                        5.0,
                        10.0,
                        if hovered { 0.48 } else { 0.34 },
                    )?;
                    let (tint_top, tint_bottom) = if hovered {
                        (
                            presentation
                                .button_hover_tint_top
                                .map(graphics::Color::from)
                                .unwrap_or_else(|| graphics::Color::new(1.0, 1.0, 1.0, 0.10)),
                            presentation
                                .button_hover_tint_bottom
                                .map(graphics::Color::from)
                                .unwrap_or_else(|| graphics::Color::new(0.85, 0.9, 1.0, 0.12)),
                        )
                    } else {
                        (
                            presentation
                                .button_tint_top
                                .map(graphics::Color::from)
                                .unwrap_or_else(|| graphics::Color::new(1.0, 1.0, 1.0, 0.045)),
                            presentation
                                .button_tint_bottom
                                .map(graphics::Color::from)
                                .unwrap_or_else(|| graphics::Color::new(0.72, 0.78, 0.95, 0.065)),
                        )
                    };
                    let mut glass_style = match presentation.button_blur {
                        Some(blur) if blur > 1.0 => {
                            let mut gs = GlassStyle::frosted(tint_top, tint_bottom);
                            gs.blur = blur;
                            gs
                        }
                        _ => GlassStyle::clear(tint_top, tint_bottom),
                    };
                    let border_opt = if hovered {
                        presentation
                            .button_hover_border_color
                            .or(presentation.button_border_color)
                    } else {
                        presentation.button_border_color
                    };
                    if let Some(bc) = border_opt {
                        glass_style.border_color = graphics::Color::from(bc);
                        glass_style.border_width = if hovered { 2.0 } else { 1.3 };
                    }
                    draw_glass_panel(
                        ctx,
                        canvas,
                        image_cache,
                        &GlassBackdrop {
                            shader: &shaders.glass_shader,
                            image: &scene_img,
                            resolution: (window_width, window_height),
                        },
                        rect,
                        presentation.corner_radius * scale_y,
                        &glass_style,
                    )?;
                }
            }

            let label = &crate::ui_text::get_or(
                &format!("home_button_{}", presentation.buttons[i].id),
                &presentation.buttons[i].label,
            );
            if !label.is_empty() {
                let text = graphics::Text::new(
                    graphics::TextFragment::new(label.clone())
                        .font(presentation.button_font.clone())
                        .scale(presentation.button_text_size * scale_y),
                );
                let dimensions = text.measure(ctx)?;
                let tx = rect.x + (rect.w - dimensions.x) * 0.5;
                let ty = rect.y + (rect.h - dimensions.y) * 0.5 - 1.0;
                canvas.draw(
                    &text,
                    DrawParam::default()
                        .dest([tx + 1.2, ty + 1.8])
                        .color([0.0, 0.0, 0.0, 0.65]),
                );
                let label_color = if hovered && presentation.button_hover_border_color.is_some() {
                    graphics::Color::new(1.0, 0.93, 0.72, 1.0)
                } else {
                    graphics::Color::from(presentation.button_text_color)
                };
                canvas.draw(&text, DrawParam::default().dest([tx, ty]).color(label_color));
            }
        }

        // Optional UI overlay (labels/frame) on top of everything.
        if let Some(overlay) = &presentation.overlay {
            let home_page_ui = check_image_cache(image_cache, ctx, overlay)?;
            canvas.draw(
                home_page_ui,
                DrawParam::default()
                    .scale([scale_x, scale_y])
                    .dest([offset_x, offset_y])
                    .color([1.0, 1.0, 1.0, 1.0]),
            );
        }

        Ok(())
    }

    fn mouse_motion_event(
        &mut self,
        ctx: &mut Context,
        x: f32,
        y: f32,
        _dx: f32,
        _dy: f32,
    ) -> GameResult {
        let window_size = ctx.gfx.window().inner_size();
        let window_width = window_size.width as f32;
        let window_height = window_size.height as f32;

        // Calculate viewport dimensions and offsets
        let (viewport_width, viewport_height, offset_x, offset_y) =
            self.get_scaled_dimensions(window_width, window_height);

        let scale_x = viewport_width / background_width();
        let scale_y = viewport_height / background_height();

        //         offset_x + 80.0 * scale_x,
        //         offset_y + 410.0 * scale_y + (i as f32 * 305.0 * scale_y),
        //         1510.0 * scale_x,
        //         240.0 * scale_y

        let mut hovering_temp: Option<i8> = None;

        let presentation = &crate::game_config::get().presentation.homepage;
        let [button_x, button_y, button_width, button_height, button_step_y] =
            presentation.button_layout;
        if x >= offset_x + button_x * scale_x && x <= offset_x + (button_x + button_width) * scale_x
        {
            // Inside X bounds
            for i in 0..presentation.buttons.len() {
                let button_top =
                    offset_y + button_y * scale_y + (i as f32 * button_step_y * scale_y);
                let button_bottom = button_top + button_height * scale_y;
                if y >= button_top && y <= button_bottom {
                    // Inside Y bounds
                    hovering_temp = Some(i as i8);
                    break;
                }
            }
        }
        if self.hover_home_button != hovering_temp {
            self.hover_home_button = hovering_temp;
            self.dirty = true;
        }

        Ok(())
    }

    fn mouse_button_down_event(
        &mut self,
        ctx: &mut Context,
        button: MouseButton,
        x: f32,
        y: f32,
        _player: &mut Player,
    ) -> GameResult {
        // Dispatch from the click coordinates via the interaction registry rather than hover
        // state, so dev-api synthesized clicks (which don't move the real cursor) work too.
        if button == MouseButton::Left {
            let clicked_button = crate::interaction::hit_test(x, y).and_then(|id| {
                id.strip_prefix("home:button_")
                    .and_then(|n| n.parse::<i8>().ok())
            });
            if let Some(index) = clicked_button {
                let action = crate::game_config::get()
                    .presentation
                    .homepage
                    .buttons
                    .get(index as usize)
                    .map(|button| button.action.as_str())
                    .unwrap_or("none");
                match action {
                    "continue" => {
                        self.transition_to_state = Some(GameStateType::World);
                    }
                    "new_game" => {
                        self.transition_to_state = Some(GameStateType::NewGame);
                    }
                    "load" => {
                        self.transition_to_state =
                            Some(GameStateType::SaveLoadMenu { save_mode: false });
                    }
                    "quit" => {
                        ctx.request_quit();
                    }
                    _ => {
                        // Scenes / Patreon / Subscribestar are not wired up yet.
                    }
                }
            }
        }

        Ok(())
    }

    fn next_state(&self) -> Option<GameStateType> {
        if let Some(state) = &self.transition_to_state {
            return Some(state.clone());
        }
        None
    }

    fn key_up_event(&mut self, _ctx: &mut Context, _input: KeyInput) -> GameResult {
        Ok(())
    }

    fn key_down_event(
        &mut self,
        _ctx: &mut Context,
        _input: KeyInput,
        _repeated: bool,
        _player: &mut Player,
    ) -> GameResult {
        Ok(())
    }

    fn text_input_event(&mut self, _ctx: &mut Context, _character: char) -> GameResult {
        Ok(())
    }

    fn traits(&self) -> crate::game_state::ScreenTraits {
        crate::game_state::ScreenTraits {
            shared_background: true,
            automatic_music: true,
            title_screen: true,
            ..Default::default()
        }
    }

    fn label(&self) -> String {
        "homepage".to_string()
    }

    fn request_ui_change(&mut self) -> Option<UIChange> {
        Some(UIChange {
            display_message: None,
            offsets: None,
            sleep_time: None,
            updated_location_building: None,
            //movie_scenes_to_cache: None,
            play_movie_from_cache: None,
            stop_playing_movie: false,
            dirty: self.dirty,
            music_change: None,
            audio_commands: Vec::new(),
            new_character_position: None,
        })
    }
}
