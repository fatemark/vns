use ggez::event::MouseButton;
use ggez::graphics::{DrawParam, Image};
use ggez::input::keyboard::KeyInput;
use ggez::{graphics, Context, GameResult};
use serde::{Deserialize, Serialize};

use crate::check_image_cache;
use crate::dialogue::CHARACTER_HEIGHTS;
use crate::image_cache::{alpha_mask, ImageCache};
use crate::{GameState, GameStateType, Shaders, UIChange};
use crevice::std140::AsStd140;
use ggez::graphics::Color;

use crate::locations::{
    get_default_location, get_location, write_gateways, GateWay, GatewayVisual, Location,
};
use crate::player::{CharacterActivation, Player};
use crate::quests::{check_active_quest, QuestItemInitiator};

#[derive(Clone, Serialize, Deserialize)]
pub struct Character {
    pub character_activation: CharacterActivation,
    pub position: Position,
}

#[derive(Clone, Serialize, Deserialize, Debug)]

pub struct Position {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

fn position_contains(position: &Position, x: f32, y: f32) -> bool {
    x >= position.x
        && x <= position.x + position.width
        && y >= position.y
        && y <= position.y + position.height
}

pub const ARROW_GATEWAY_IMAGE_PATH: &str = "/ui/gateway_arrow.png";
const DEV_ARROW_SIZE: f32 = 180.0;
const DEV_ARROW_ROTATION_STEP: f32 = 15.0;

fn inverse_rotated_point(position: &Position, rotation_degrees: f32, x: f32, y: f32) -> (f32, f32) {
    let center_x = position.x + position.width * 0.5;
    let center_y = position.y + position.height * 0.5;
    let dx = x - center_x;
    let dy = y - center_y;
    let angle = rotation_degrees.to_radians();
    let (sin, cos) = angle.sin_cos();
    (cos * dx + sin * dy, -sin * dx + cos * dy)
}

fn arrow_image_point(
    position: &Position,
    rotation_degrees: f32,
    image_size: (f32, f32),
    x: f32,
    y: f32,
) -> (f32, f32) {
    let (local_x, local_y) = inverse_rotated_point(position, rotation_degrees, x, y);
    (
        (local_x / position.width + 0.5) * image_size.0,
        (local_y / position.height + 0.5) * image_size.1,
    )
}

fn arrow_world_point(
    position: &Position,
    rotation_degrees: f32,
    image_size: (f32, f32),
    image_point: (f32, f32),
) -> (f32, f32) {
    let local_x = (image_point.0 / image_size.0 - 0.5) * position.width;
    let local_y = (image_point.1 / image_size.1 - 0.5) * position.height;
    let angle = rotation_degrees.to_radians();
    let (sin, cos) = angle.sin_cos();
    (
        position.x + position.width * 0.5 + cos * local_x - sin * local_y,
        position.y + position.height * 0.5 + sin * local_x + cos * local_y,
    )
}

// Corners of the rotated rectangle in world space, clockwise (screen y grows downward),
// starting from the unrotated top-left. Clockwise order is what Mesh::new_polygon requires.
fn rotated_position_corners(position: &Position, rotation_degrees: f32) -> [(f32, f32); 4] {
    let angle = rotation_degrees.to_radians();
    let (sin, cos) = angle.sin_cos();
    let center_x = position.x + position.width * 0.5;
    let center_y = position.y + position.height * 0.5;
    let half_width = position.width * 0.5;
    let half_height = position.height * 0.5;
    [
        (-half_width, -half_height),
        (half_width, -half_height),
        (half_width, half_height),
        (-half_width, half_height),
    ]
    .map(|(local_x, local_y)| {
        (
            center_x + cos * local_x - sin * local_y,
            center_y + sin * local_x + cos * local_y,
        )
    })
}

fn rotated_position_bounds(position: &Position, rotation_degrees: f32) -> Position {
    let angle = rotation_degrees.to_radians();
    let (sin, cos) = angle.sin_cos();
    let half_width = cos.abs() * position.width * 0.5 + sin.abs() * position.height * 0.5;
    let half_height = sin.abs() * position.width * 0.5 + cos.abs() * position.height * 0.5;
    let center_x = position.x + position.width * 0.5;
    let center_y = position.y + position.height * 0.5;
    Position {
        x: center_x - half_width,
        y: center_y - half_height,
        width: half_width * 2.0,
        height: half_height * 2.0,
    }
}

fn gateway_hit_with_foreground_priority(gateway_hit: bool, character_hovered: bool) -> bool {
    !character_hovered && gateway_hit
}

fn feet_anchored_y(position: &Position, scaled_height: f32) -> f32 {
    position.y + position.height - scaled_height
}

// Uniforms for the gateway hover glow shaders (outer_glow / outer_glow_night).
#[derive(AsStd140)]
struct GlowUniforms {
    time: f32,
}

// Uniforms for character_blend.wgsl. The four rect fields are read as one vec4 on the WGSL
// side (crevice packs consecutive f32s contiguously): the sprite's rectangle in background UV
// space, with a SIGNED width so mirrored sprites map correctly. Crevice pads the struct to
// std140 alignment itself, so the buffer is never smaller than the WGSL struct.
#[derive(AsStd140)]
struct CharacterBlendUniforms {
    rect_x: f32,
    rect_y: f32,
    rect_w: f32,
    rect_h: f32,
    tint_strength: f32,
    exposure_strength: f32,
}

// Soft radial-gradient disk (white, alpha falloff) used as the contact shadow under each
// character sprite; drawn tinted black and squashed into an ellipse at the feet.
fn build_contact_shadow_image(ctx: &mut Context) -> Image {
    const W: usize = 128;
    const H: usize = 64;
    let mut pixels = vec![0u8; W * H * 4];
    for y in 0..H {
        for x in 0..W {
            let nx = (x as f32 / (W - 1) as f32) * 2.0 - 1.0;
            let ny = (y as f32 / (H - 1) as f32) * 2.0 - 1.0;
            let t = (1.0 - (nx * nx + ny * ny).sqrt()).clamp(0.0, 1.0);
            // Smoothstep with a gamma lift: dense core, long soft tail.
            let alpha = (t * t * (3.0 - 2.0 * t)).powf(1.4);
            let i = (y * W + x) * 4;
            pixels[i] = 255;
            pixels[i + 1] = 255;
            pixels[i + 2] = 255;
            pixels[i + 3] = (alpha * 255.0) as u8;
        }
    }
    Image::from_pixels(
        ctx,
        &pixels,
        graphics::ImageFormat::Rgba8UnormSrgb,
        W as u32,
        H as u32,
    )
}

// Resource path of a gateway's hover overlay — which is also its pixel hit shape. Shared with
// the image loaders in main.rs so hit-testing and drawing always name the same file.
pub fn gateway_hover_image_path(
    building: &str,
    location_name: &str,
    gateway: &GateWay,
    art: &str,
) -> String {
    if gateway.visual.arrow_rotation_degrees().is_some() {
        return ARROW_GATEWAY_IMAGE_PATH.to_string();
    }
    let gateway_directory = crate::locations::gateway_directory(building, location_name, art);
    if gateway.leads_to_another_building(building) {
        format!(
            "/locations/{}/{}/{}/{}/{}.webp",
            building.to_lowercase(),
            location_name.to_lowercase(),
            gateway_directory,
            gateway.destination_building(building).to_lowercase(),
            gateway.gateway_id()
        )
    } else {
        format!(
            "/locations/{}/{}/{}/{}.webp",
            building.to_lowercase(),
            location_name.to_lowercase(),
            gateway_directory,
            gateway.gateway_id()
        )
    }
}

// Placement of one displayed character sprite, in game space (background pixel coordinates):
// screen = viewport_offset + game * viewport_scale. scale_x is negative when the sprite is
// mirrored; the general inverse (x - dest_x) / scale_x still maps back to image pixels.
struct CharacterSpriteLayout {
    path: String,
    dest_x: f32,
    dest_y: f32,
    scale_x: f32,
    scale_y: f32,
}

// Replicates the character draw layout (day/night asset choice, height normalization, left/right
// stacking, mirroring) so pixel hit-testing samples exactly where sprites are drawn. dims_for
// supplies image dimensions (from the image cache when drawing, from alpha masks when
// hit-testing); sprites with unknown dimensions are skipped without advancing the stack, which
// matches draw skipping sprites whose image failed to load.
fn character_sprite_layouts(
    character: &Character,
    art: &str,
    dims_for: &mut dyn FnMut(&str) -> Option<(f32, f32)>,
) -> Vec<CharacterSpriteLayout> {
    let mut layouts = Vec::new();
    let anchor_x = character.position.x;
    let mirror_group =
        crate::stage_positions::is_mirrored(character.character_activation.position.as_deref());
    let mut l_x_pos = character.position.x;
    let mut r_x_pos = character.position.x;

    for (i, (dc_char, outfit)) in character
        .character_activation
        .displayed_characters
        .iter()
        .enumerate()
    {
        let even = i % 2 == 0;

        let path = crate::game_config::outfit_sprite(dc_char, outfit, art);
        let Some((image_width, image_height)) = dims_for(&path) else {
            continue;
        };

        // Every member of a grouped activation keeps their own authored height. Using the
        // click target's height here made the entire cast render at that character's scale.
        let character_height = CHARACTER_HEIGHTS.height(dc_char);
        let tallest_height = CHARACTER_HEIGHTS.tallest;
        let character_image_height_real =
            character.position.height * (character_height / tallest_height);
        let image_scale = character_image_height_real / image_height;
        let scaled_width = image_width * image_scale;

        // Build outward from the click-target character. Every neighbor overlaps the preceding
        // part of the group slightly, including characters added on the left.
        if even && i != 0 {
            l_x_pos -= scaled_width * 0.7;
        }

        let x_pos = if even { l_x_pos } else { r_x_pos };
        // A stage slot describes the tallest character's full-height box. Scale shorter
        // characters as before, but place the scaled sprite upward from the slot's bottom so
        // every character in the slot keeps the same floor/feet position.
        let y_pos = feet_anchored_y(&character.position, character_image_height_real);

        // Push the right stack forward. Index 0 also pushes right stack so index 1 doesn't overlap.
        if i == 0 || !even {
            r_x_pos += scaled_width * 0.7;
        }

        let (mut sprite_scale_x, mut dest_x) = if !even {
            (-image_scale, x_pos + scaled_width)
        } else {
            (image_scale, x_pos)
        };

        // A mirrored stage slot flips the complete arrangement around its anchor. This makes a
        // solo sprite face left and keeps a multi-character group facing inward with its spatial
        // order reversed, rather than merely flipping each sprite in place.
        if mirror_group {
            sprite_scale_x = -sprite_scale_x;
            dest_x = 2.0 * anchor_x - dest_x;
        }

        layouts.push(CharacterSpriteLayout {
            path,
            dest_x,
            dest_y: y_pos,
            scale_x: sprite_scale_x,
            scale_y: image_scale,
        });
    }

    layouts
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum NavPillAction {
    Gateway(usize),
    Exit,
    ToggleDrawer,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum NavPillStyleKind {
    Normal,
    Exit,
    Sleep,
    Locked,
    Collapse,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum NavIconKind {
    Forward,
    Up,
    Down,
    Back,
    Compass,
    Sleep,
    Lock,
    Collapse,
    Close,
}

#[derive(Clone, Debug, Default)]
struct GatewayBadges {
    has_quest: bool,
    characters: Vec<(String, char, [f32; 4])>,
}

#[derive(Clone, Debug)]
struct NavPillLayout {
    action: NavPillAction,
    owner_id: String,
    label: String,
    kind: NavPillStyleKind,
    badges: GatewayBadges,
    rect: graphics::Rect,
}

fn classify_gateway_icon(dest_slug: &str, label: &str) -> NavIconKind {
    let s = dest_slug.to_ascii_lowercase();
    let l = label.to_ascii_lowercase();
    let has_any = |needles: &[&str]| needles.iter().any(|n| s.contains(n) || l.contains(n));
    if has_any(&[
        "upper",
        "crows_nest",
        "loft",
        "rooftop",
        "upstairs",
        "up to ",
        "tower",
    ]) {
        NavIconKind::Up
    } else if has_any(&[
        "lower",
        "cellar",
        "cargo",
        "downstairs",
        "down to ",
        "below-deck",
    ]) {
        NavIconKind::Down
    } else {
        NavIconKind::Forward
    }
}

fn is_gateway_currently_locked(player: &Player, gateway_id: &str) -> bool {
    let Some(dg) = player.disabled_gateways.iter().find(|dg| {
        dg.building == player.building
            && dg.location == player.location
            && dg.gateway == gateway_id
    }) else {
        return false;
    };
    if let Some((item_name, required_amount)) = &dg.unlockable_by_item {
        return !player
            .inventory
            .iter()
            .any(|i| &i.item == item_name && i.amount >= *required_amount as i32);
    }
    if dg.any_time_disabled {
        return true;
    }
    dg.time.is_some_and(|t| t == player.time)
}

fn split_location_breadcrumb(title: &str) -> (Option<&str>, &str) {
    if let Some((zone, room)) = title.split_once(" — ") {
        let z = zone.trim();
        let r = room.trim();
        if !z.is_empty() && !r.is_empty() {
            return (Some(z), r);
        }
    }
    if let Some((zone, room)) = title.split_once(" - ") {
        let z = zone.trim();
        let r = room.trim();
        if !z.is_empty() && !r.is_empty() {
            return (Some(z), r);
        }
    }
    (None, title.trim())
}

fn draw_four_point_star(
    ctx: &mut Context,
    canvas: &mut graphics::Canvas,
    center: [f32; 2],
    outer_r: f32,
    inner_r: f32,
    color: Color,
) -> GameResult {
    let [cx, cy] = center;
    let d = inner_r * std::f32::consts::FRAC_1_SQRT_2;
    let pts = [
        [cx, cy - outer_r],
        [cx + d, cy - d],
        [cx + outer_r, cy],
        [cx + d, cy + d],
        [cx, cy + outer_r],
        [cx - d, cy + d],
        [cx - outer_r, cy],
        [cx - d, cy - d],
    ];
    let mesh = graphics::Mesh::new_polygon(ctx, graphics::DrawMode::fill(), &pts, color)?;
    canvas.draw(&mesh, DrawParam::default());
    Ok(())
}

fn draw_nav_vector_icon(
    ctx: &mut Context,
    canvas: &mut graphics::Canvas,
    icon: NavIconKind,
    center: [f32; 2],
    radius: f32,
    color: Color,
) -> GameResult {
    let [cx, cy] = center;
    let stroke_w = (radius * 0.24).clamp(1.5, 2.4);
    let stroke = graphics::DrawMode::Stroke(
        graphics::StrokeOptions::default()
            .with_line_width(stroke_w)
            .with_line_cap(graphics::LineCap::Round)
            .with_line_join(graphics::LineJoin::Round),
    );
    match icon {
        NavIconKind::Compass => {
            let ring = graphics::Mesh::new_circle(
                ctx,
                graphics::DrawMode::stroke((stroke_w * 0.65).max(1.1)),
                [cx, cy],
                radius * 0.88,
                0.35,
                Color::new(color.r, color.g, color.b, color.a * 0.50),
            )?;
            canvas.draw(&ring, DrawParam::default());
            draw_four_point_star(ctx, canvas, [cx, cy], radius * 0.82, radius * 0.26, color)?;
        }
        NavIconKind::Forward => {
            let r = radius * 0.52;
            let poly = graphics::Mesh::new_polyline(
                ctx,
                stroke,
                &[[cx - r * 0.45, cy - r], [cx + r * 0.55, cy], [cx - r * 0.45, cy + r]],
                color,
            )?;
            canvas.draw(&poly, DrawParam::default());
        }
        NavIconKind::Up => {
            let r = radius * 0.54;
            let head = graphics::Mesh::new_polyline(
                ctx,
                stroke,
                &[
                    [cx - r * 0.85, cy + r * 0.15],
                    [cx, cy - r * 0.72],
                    [cx + r * 0.85, cy + r * 0.15],
                ],
                color,
            )?;
            let stem = graphics::Mesh::new_polyline(
                ctx,
                stroke,
                &[[cx, cy - r * 0.62], [cx, cy + r * 0.80]],
                color,
            )?;
            canvas.draw(&head, DrawParam::default());
            canvas.draw(&stem, DrawParam::default());
        }
        NavIconKind::Down => {
            let r = radius * 0.54;
            let head = graphics::Mesh::new_polyline(
                ctx,
                stroke,
                &[
                    [cx - r * 0.85, cy - r * 0.15],
                    [cx, cy + r * 0.72],
                    [cx + r * 0.85, cy - r * 0.15],
                ],
                color,
            )?;
            let stem = graphics::Mesh::new_polyline(
                ctx,
                stroke,
                &[[cx, cy - r * 0.80], [cx, cy + r * 0.62]],
                color,
            )?;
            canvas.draw(&head, DrawParam::default());
            canvas.draw(&stem, DrawParam::default());
        }
        NavIconKind::Back => {
            let r = radius * 0.58;
            let head = graphics::Mesh::new_polyline(
                ctx,
                stroke,
                &[
                    [cx - r * 0.12, cy - r * 0.75],
                    [cx - r * 0.85, cy],
                    [cx - r * 0.12, cy + r * 0.75],
                ],
                color,
            )?;
            let shaft = graphics::Mesh::new_polyline(
                ctx,
                stroke,
                &[[cx - r * 0.75, cy], [cx + r * 0.82, cy]],
                color,
            )?;
            canvas.draw(&head, DrawParam::default());
            canvas.draw(&shaft, DrawParam::default());
        }
        NavIconKind::Sleep => {
            // Exact paired-arc triangle strip for a concave crescent moon + tiny star dot.
            let r = radius * 0.72;
            const N: usize = 12;
            let mut outer = [[0.0_f32; 2]; N + 1];
            let mut inner = [[0.0_f32; 2]; N + 1];
            for i in 0..=N {
                let u = i as f32 / N as f32;
                let ao = 0.65 + u * 4.15;
                outer[i] = [cx + ao.cos() * r, cy + ao.sin() * r];
                let ai = 1.15 + u * 3.15;
                inner[i] = [
                    cx + r * 0.36 + ai.cos() * r * 0.74,
                    cy - r * 0.16 + ai.sin() * r * 0.74,
                ];
            }
            let mut tris: Vec<[f32; 2]> = Vec::with_capacity(N * 6);
            for i in 0..N {
                tris.push(outer[i]);
                tris.push(inner[i]);
                tris.push(outer[i + 1]);
                tris.push(inner[i]);
                tris.push(inner[i + 1]);
                tris.push(outer[i + 1]);
            }
            let mut mb = graphics::MeshBuilder::new();
            if mb.triangles(&tris, color).is_ok() {
                let data = mb.build();
                let moon = graphics::Mesh::from_data(ctx, data);
                canvas.draw(&moon, DrawParam::default());
            }
            let star = graphics::Mesh::new_circle(
                ctx,
                graphics::DrawMode::fill(),
                [cx + r * 0.56, cy - r * 0.48],
                (radius * 0.18).max(1.3),
                0.35,
                color,
            )?;
            canvas.draw(&star, DrawParam::default());
        }
        NavIconKind::Lock => {
            let bw = radius * 1.05;
            let bh = radius * 0.80;
            let body = graphics::Mesh::new_rounded_rectangle(
                ctx,
                graphics::DrawMode::fill(),
                graphics::Rect::new(cx - bw * 0.5, cy - bh * 0.15, bw, bh),
                2.0,
                color,
            )?;
            let shackle = graphics::Mesh::new_circle(
                ctx,
                graphics::DrawMode::stroke((stroke_w * 0.85).max(1.3)),
                [cx, cy - bh * 0.18],
                bw * 0.32,
                0.35,
                color,
            )?;
            canvas.draw(&shackle, DrawParam::default());
            canvas.draw(&body, DrawParam::default());
        }
        NavIconKind::Collapse => {
            let r = radius * 0.52;
            let chev = graphics::Mesh::new_polyline(
                ctx,
                stroke,
                &[[cx - r, cy - r * 0.38], [cx, cy + r * 0.52], [cx + r, cy - r * 0.38]],
                color,
            )?;
            canvas.draw(&chev, DrawParam::default());
        }
        NavIconKind::Close => {
            let r = radius * 0.46;
            let a = graphics::Mesh::new_polyline(
                ctx,
                stroke,
                &[[cx - r, cy - r], [cx + r, cy + r]],
                color,
            )?;
            let b = graphics::Mesh::new_polyline(
                ctx,
                stroke,
                &[[cx + r, cy - r], [cx - r, cy + r]],
                color,
            )?;
            canvas.draw(&a, DrawParam::default());
            canvas.draw(&b, DrawParam::default());
        }
    }
    Ok(())
}

fn draw_shadowed_text(
    canvas: &mut graphics::Canvas,
    text: &graphics::Text,
    dest: [f32; 2],
    color: Color,
    shadow_alpha: f32,
) {
    if shadow_alpha > 0.0 {
        canvas.draw(
            text,
            DrawParam::default()
                .dest([dest[0] + 0.8, dest[1] + 1.3])
                .color(Color::new(0.0, 0.0, 0.0, shadow_alpha * color.a)),
        );
    }
    canvas.draw(text, DrawParam::default().dest(dest).color(color));
}

fn normalize_character_color(raw: [f32; 4]) -> [f32; 4] {
    if raw[0] > 1.0 || raw[1] > 1.0 || raw[2] > 1.0 || raw[3] > 1.0 {
        [
            (raw[0] / 255.0).clamp(0.0, 1.0),
            (raw[1] / 255.0).clamp(0.0, 1.0),
            (raw[2] / 255.0).clamp(0.0, 1.0),
            1.0,
        ]
    } else {
        [raw[0], raw[1], raw[2], 1.0]
    }
}

fn build_building_room_graph(
    building: &str,
    art: &str,
) -> std::collections::HashMap<String, Vec<String>> {
    let mut graph: std::collections::HashMap<String, Vec<String>> =
        std::collections::HashMap::new();
    let dir = crate::paths::game_path(format!("locations/{}", building));
    let Ok(entries) = std::fs::read_dir(dir) else {
        return graph;
    };
    for entry in entries.flatten() {
        if !entry.file_type().is_ok_and(|ft| ft.is_dir()) {
            continue;
        }
        let Some(loc_name) = entry.file_name().to_str().map(str::to_string) else {
            continue;
        };
        let neighbors = crate::locations::get_gateways(building, &loc_name, art)
            .unwrap_or_default()
            .into_iter()
            .filter(|gw| {
                gw.leading_to_location != "sleep" && !gw.leads_to_another_building(building)
            })
            .map(|gw| gw.leading_to_location)
            .collect();
        graph.insert(loc_name.to_ascii_lowercase(), neighbors);
    }
    graph
}

fn compute_gateway_badges(
    player: &Player,
    location: &Location,
    art: &str,
) -> Vec<GatewayBadges> {
    let Some(gateways) = &location.gateways else {
        return Vec::new();
    };
    let config = crate::game_config::get();
    let nav = &config.presentation.world_menu.navigation;
    if !nav.show_quest_badges && !nav.show_character_badges {
        return vec![GatewayBadges::default(); gateways.len()];
    }
    let graph = if nav.propagate_badges {
        build_building_room_graph(&player.building, art)
    } else {
        std::collections::HashMap::new()
    };
    let current_lower = location.name.to_ascii_lowercase();
    let back_loc_lower = location
        .exit_location
        .as_deref()
        .map(str::to_ascii_lowercase);

    gateways
        .iter()
        .map(|gw| {
            if gw.leading_to_location == "sleep" {
                return GatewayBadges::default();
            }
            let dest_bldg = gw.destination_building(&player.building);
            let cross_building = gw.leads_to_another_building(&player.building);
            let is_back_route = !cross_building
                && back_loc_lower
                    .as_deref()
                    .is_some_and(|back| back == gw.leading_to_location.to_ascii_lowercase());

            let mut rooms = vec![gw.leading_to_location.clone()];
            if nav.propagate_badges && !cross_building && !is_back_route {
                let mut visited = std::collections::HashSet::new();
                visited.insert(current_lower.clone());
                visited.insert(gw.leading_to_location.to_ascii_lowercase());
                let mut queue = std::collections::VecDeque::new();
                queue.push_back(gw.leading_to_location.to_ascii_lowercase());
                while let Some(node) = queue.pop_front() {
                    if let Some(neighbors) = graph.get(&node) {
                        for next in neighbors {
                            let key = next.to_ascii_lowercase();
                            if visited.insert(key.clone()) {
                                rooms.push(next.clone());
                                queue.push_back(key);
                            }
                        }
                    }
                }
            }

            let has_quest = nav.show_quest_badges
                && rooms.iter().any(|room| {
                    !crate::quests::active_quests_at(player, dest_bldg, room, &player.time)
                        .is_empty()
                });

            let mut characters = Vec::new();
            if nav.show_character_badges {
                let mut seen_chars = std::collections::HashSet::new();
                for room in &rooms {
                    for act in
                        crate::locations::active_character_activations_at(player, dest_bldg, room)
                    {
                        for (cid, _) in &act.displayed_characters {
                            let key = cid.to_ascii_lowercase();
                            if !seen_chars.insert(key) {
                                continue;
                            }
                            if let Some(def) = config
                                .characters
                                .characters
                                .iter()
                                .find(|c| c.id.eq_ignore_ascii_case(cid))
                            {
                                let initial = def
                                    .display_name
                                    .chars()
                                    .find(|ch| ch.is_alphanumeric())
                                    .or_else(|| def.id.chars().next())
                                    .map(|ch| ch.to_ascii_uppercase())
                                    .unwrap_or('•');
                                characters.push((
                                    def.id.to_ascii_lowercase(),
                                    initial,
                                    normalize_character_color(def.color),
                                ));
                                if characters.len() >= 3 {
                                    break;
                                }
                            }
                        }
                        if characters.len() >= 3 {
                            break;
                        }
                    }
                    if characters.len() >= 3 {
                        break;
                    }
                }
            }
            GatewayBadges {
                has_quest,
                characters,
            }
        })
        .collect()
}

fn format_location_title(
    nav: &crate::game_config::WorldNavigationPresentation,
    building: &str,
    location: &str,
) -> String {
    let full_key = format!("{}/{}", building.to_ascii_lowercase(), location.to_ascii_lowercase());
    if let Some(named) = nav.location_names.get(&full_key) {
        return named.clone();
    }
    let bldg_label = nav
        .location_names
        .get(&building.to_ascii_lowercase())
        .cloned()
        .unwrap_or_else(|| crate::locations::humanize_slug(building));
    let loc_label = crate::locations::humanize_slug(location);
    if bldg_label.eq_ignore_ascii_case(&loc_label) {
        bldg_label
    } else {
        format!("{} — {}", bldg_label, loc_label)
    }
}

// Add these fields to WorldState
pub struct WorldState {
    current_location: Location,
    pub is_hovering: Option<String>,
    dev_mode: bool,
    should_transition_to_dialogue: bool,
    requested_interaction_character: Option<String>,
    should_reload_world: bool,
    gateway_hover_images: Vec<(Image, bool)>, // (image, is_hovering)
    // Dev-mode stage editing: the named viewport slots (see stage_positions.rs), which one the
    // arrow/WASD keys currently move, and the preview character/outfit shown on it.
    dev_slot_names: Vec<String>,
    dev_selected_slot: Option<usize>,
    dev_characters: Vec<String>,
    dev_character_index: usize,
    dev_outfits: Vec<String>,
    dev_outfit_index: usize,
    // Dev A/B switch (B key) for the character/background compositing pass.
    dev_blend_disabled: bool,
    selected_gateway_index: Option<usize>,
    is_hovering_gateway: bool,
    hover_gateway_index: Option<usize>,
    exit_hover: bool,
    gateway_badges: Vec<GatewayBadges>,
    nav_pills: Vec<NavPillLayout>,
    nav_dock_rect: Option<graphics::Rect>,
    hovered_nav_pill: Option<usize>,
    nav_collapsed: bool,
    nav_open_anim: f32,
    offsets: (f32, f32),
    sleep: bool,
    background_width: f32,
    background_height: f32,
    active_quest_initiator: Option<QuestItemInitiator>,
    dirty: bool,
    displayed_message: Option<String>,
    glow_shader: graphics::Shader,
    // Ambient-wrap compositing for character sprites (character_blend.wgsl) plus the shared
    // contact-shadow gradient drawn under their feet.
    blend_shader: graphics::Shader,
    shadow_image: Image,
    update_character_position: Option<Position>,
    // Art variant ("default", "night", ...) frozen at construction (mouse handlers have no
    // Player access); any flow that changes the time rebuilds the WorldState.
    art: &'static str,
    // Hover overlay path per gateway, index-aligned with gateway_hover_images. The overlay's
    // alpha mask is the gateway's pixel hit shape.
    gateway_hover_paths: Vec<String>,
}

// Update the new function
impl WorldState {
    pub fn new(
        ctx: &mut Context,
        player: &Player,
        gateway_hover_images: Vec<(Image, bool)>,
        offsets: (f32, f32),
        background_width: f32,
        background_height: f32,
    ) -> GameResult<WorldState> {
        let mut dev_mode = player.dev_mode;
        if player.dialogue_dev_mode {
            dev_mode = false;
        }

        let mut location = get_location(player);
        // get_location hands out viewport-fraction stage positions; convert them once into
        // background-pixel space, which is what drawing, hit-testing, and dev editing use.
        if let Some(characters) = &mut location.characters {
            for character in characters {
                character.position.x *= background_width;
                character.position.y *= background_height;
                character.position.width *= background_width;
                character.position.height *= background_height;
            }
        }
        let active_quest_initiator =
            check_active_quest(player, &player.building, &player.location, &player.time);
        log::trace!("active_quest_initiator: {:?}", active_quest_initiator);
        log::trace!("quests: {:?}", player.all_quests);

        let art = crate::game_config::art_variant(
            player.time,
            &player.building,
            &player.day_background_overrides,
        );

        // The default art uses a warm golden hover glow, every other variant the cool moonlit
        // one; the choice is frozen with the rest of the art at construction.
        let glow_shader = graphics::ShaderBuilder::new()
            .fragment_code(if art == "default" {
                include_str!("shaders/outer_glow.wgsl")
            } else {
                include_str!("shaders/outer_glow_night.wgsl")
            })
            .build(ctx)?;
        let blend_shader = graphics::ShaderBuilder::new()
            .fragment_code(include_str!("shaders/character_blend.wgsl"))
            .build(ctx)?;
        let shadow_image = build_contact_shadow_image(ctx);
        let gateway_hover_paths = location
            .gateways
            .as_ref()
            .map(|gateways| {
                gateways
                    .iter()
                    .map(|gateway| {
                        gateway_hover_image_path(&player.building, &location.name, gateway, art)
                    })
                    .collect()
            })
            .unwrap_or_default();
        let gateway_badges = compute_gateway_badges(player, &location, art);

        let rules = &crate::game_config::get().world_rules;
        let dev_slot_names = crate::stage_positions::names();
        let default_slot = crate::stage_positions::default_name();
        let dev_selected_slot = dev_slot_names
            .iter()
            .position(|name| name.eq_ignore_ascii_case(&default_slot))
            .or(if dev_slot_names.is_empty() {
                None
            } else {
                Some(0)
            });
        let dev_characters = dev_character_list();
        let dev_character_index = dev_characters
            .iter()
            .position(|name| name.eq_ignore_ascii_case(&rules.dev_preview_character))
            .unwrap_or(0);
        let dev_outfits = scan_outfits(
            dev_characters
                .get(dev_character_index)
                .map(String::as_str)
                .unwrap_or(&rules.dev_preview_character),
        );
        let dev_outfit_index = dev_outfits
            .iter()
            .position(|outfit| outfit.eq_ignore_ascii_case(&rules.dev_preview_outfit))
            .unwrap_or(0);

        let start_collapsed = matches!(
            crate::game_config::get()
                .presentation
                .world_menu
                .navigation
                .mode,
            crate::game_config::WorldNavigationMode::Drawer
                | crate::game_config::WorldNavigationMode::PreviewDrawer
        );

        Ok(WorldState {
            current_location: location,
            is_hovering: None,
            dev_mode,
            should_transition_to_dialogue: false,
            requested_interaction_character: None,
            should_reload_world: false,
            gateway_hover_images,
            dev_slot_names,
            dev_selected_slot,
            dev_characters,
            dev_character_index,
            dev_outfits,
            dev_outfit_index,
            dev_blend_disabled: false,
            selected_gateway_index: None,
            is_hovering_gateway: false,
            hover_gateway_index: None,
            exit_hover: false,
            gateway_badges,
            nav_pills: Vec::new(),
            nav_dock_rect: None,
            hovered_nav_pill: None,
            nav_collapsed: start_collapsed,
            nav_open_anim: if start_collapsed { 0.0 } else { 1.0 },
            offsets,
            sleep: false,
            background_width,
            background_height,
            active_quest_initiator,
            dirty: true,
            displayed_message: None,
            glow_shader,
            blend_shader,
            shadow_image,
            update_character_position: None,
            art,
            gateway_hover_paths,
        })
    }

    fn use_nav_bar(&self) -> bool {
        !self.dev_mode
            && crate::game_config::get()
                .presentation
                .world_menu
                .navigation
                .mode
                != crate::game_config::WorldNavigationMode::Gateways
    }

    fn activate_exit(&mut self, player: &mut Player) {
        if let Some(exit_location) = &self.current_location.exit_location {
            player.location = exit_location.clone();
        }
        if let Some(exit_building) = &self.current_location.exit_building {
            player.building = exit_building.clone();
        }
        self.should_reload_world = true;
    }

    fn activate_gateway(&mut self, gateway_index: usize, player: &mut Player) {
        let Some(gateways) = &self.current_location.gateways else {
            return;
        };
        let Some(gateway) = gateways.get(gateway_index) else {
            return;
        };
        let gateway_id = gateway.gateway_id();

        if let Some(disabled_gateway) = player.disabled_gateways.iter().find(|dg| {
            dg.building == player.building
                && dg.location == player.location
                && dg.gateway == gateway_id
        }) {
            if let Some((item_name, required_amount)) = &disabled_gateway.unlockable_by_item {
                if let Some(item) = player.inventory.iter().find(|i| &i.item == item_name) {
                    if item.amount >= *required_amount as i32 {
                        player.disabled_gateways.retain(|dg| {
                            !(dg.building == player.building
                                && dg.location == player.location
                                && dg.gateway == gateway_id)
                        });
                    } else {
                        self.displayed_message = Some(disabled_gateway.message.clone());
                        return;
                    }
                } else {
                    self.displayed_message = Some(disabled_gateway.message.clone());
                    return;
                }
            } else if disabled_gateway.any_time_disabled {
                self.displayed_message = Some(disabled_gateway.message.clone());
                return;
            } else if let Some(time) = disabled_gateway.time {
                if time == player.time {
                    self.displayed_message = Some(disabled_gateway.message.clone());
                    return;
                }
            }
        }

        if player.building == crate::game_config::get().world_rules.world_building
            && gateway.leading_to_building.is_none()
        {
            let (location, message) =
                get_default_location(&gateway.leading_to_location, &player.time);
            if let Some(message) = message {
                self.displayed_message = Some(message);
            } else if player.exit_lock {
                self.displayed_message =
                    Some(crate::game_config::get().tuning.exit_locked_message.clone());
            } else {
                player.building = gateway.leading_to_location.clone();
                player.location = location;
                self.should_reload_world = true;
            }
            return;
        }

        let new_location = gateway.leading_to_location.clone();
        if let Some(active_quest_initiator) = &self.active_quest_initiator {
            if active_quest_initiator.initiator == gateway_id {
                self.should_transition_to_dialogue = true;
                log::debug!(
                    "should_transition_to_dialogue by clicking gateway: {:?}",
                    gateway_id
                );
                return;
            }
        }

        if new_location == "sleep" && !gateway.leads_to_another_building(&player.building) {
            if player.time >= crate::game_config::get().tuning.sleep_earliest_time {
                self.sleep = true;
            } else {
                self.displayed_message = Some(
                    crate::game_config::get()
                        .tuning
                        .sleep_too_early_message
                        .clone(),
                );
            }
        } else {
            player.building = gateway.destination_building(&player.building).to_string();
            player.location = new_location;
            self.should_reload_world = true;
        }
    }

    fn draw_location_header_plaque(
        &self,
        ctx: &mut Context,
        canvas: &mut graphics::Canvas,
        image_cache: &mut ImageCache,
        glass: &crate::ui_draw::GlassBackdrop,
        player: &Player,
        viewport: graphics::Rect,
    ) -> GameResult {
        let config = crate::game_config::get();
        let nav = &config.presentation.world_menu.navigation;
        if !nav.show_location_title
            || matches!(
                nav.title_position,
                crate::game_config::WorldNavigationTitlePosition::InDock
                    | crate::game_config::WorldNavigationTitlePosition::Hidden
            )
        {
            return Ok(());
        }

        let (offset_x, offset_y, viewport_width, viewport_height) =
            (viewport.x, viewport.y, viewport.w, viewport.h);
        let font_name = nav
            .font
            .as_deref()
            .unwrap_or(&config.presentation.stats_font);
        let title_px = (viewport_height * nav.title_font_size_ratio).max(12.0);
        let full_title = format_location_title(nav, &player.building, &player.location);
        if full_title.is_empty() {
            return Ok(());
        }
        let (zone_opt, room_str) = split_location_breadcrumb(&full_title);

        let zone_measured = if let Some(zone) = zone_opt {
            let t = graphics::Text::new(
                graphics::TextFragment::new(zone)
                    .font(font_name)
                    .scale(title_px * 0.94),
            );
            let d = t.measure(ctx)?;
            Some((t, d))
        } else {
            None
        };
        let room_text = graphics::Text::new(
            graphics::TextFragment::new(room_str)
                .font(font_name)
                .scale(title_px),
        );
        let room_dims = room_text.measure(ctx)?;

        let time_info = if nav.show_time_badge {
            let is_night = player.time >= config.tuning.night_time;
            let raw_name = config
                .tuning
                .time_period_names
                .get(player.time as usize)
                .cloned()
                .unwrap_or_else(|| {
                    if is_night {
                        "Night".to_string()
                    } else {
                        "Day".to_string()
                    }
                });
            let t = graphics::Text::new(
                graphics::TextFragment::new(raw_name)
                    .font(font_name)
                    .scale((title_px * 0.84).max(11.0)),
            );
            let d = t.measure(ctx)?;
            Some((t, d, is_night))
        } else {
            None
        };

        let pad_left = (title_px * 0.78).max(13.0);
        let pad_y = (title_px * 0.42).max(6.5);
        let plaque_h = room_dims.y.max(title_px) + pad_y * 2.0;
        let chip_inset = 4.5_f32;
        let pad_right = if time_info.is_some() {
            chip_inset
        } else {
            pad_left
        };
        let emblem_r = (title_px * 0.36).clamp(4.5, 8.0);
        let sep_gap = (title_px * 0.52).max(8.0);

        let mut inner_w = emblem_r * 2.0 + title_px * 0.45 + room_dims.x;
        if let Some((_, zd)) = &zone_measured {
            inner_w += zd.x + sep_gap * 2.0 + 1.0;
        }
        let time_chip_w = time_info
            .as_ref()
            .map_or(0.0, |(_, td, _)| td.x + title_px * 1.52);
        if time_chip_w > 0.0 {
            inner_w += sep_gap + time_chip_w;
        }

        let plaque_w = inner_w + pad_left + pad_right;
        let plaque_y = offset_y + viewport_height * 0.016;
        let plaque_x = match nav.title_position {
            crate::game_config::WorldNavigationTitlePosition::TopLeft => {
                offset_x + viewport_width * 0.145
            }
            _ => offset_x + (viewport_width - plaque_w) * 0.5,
        };
        let plaque_rect = graphics::Rect::new(plaque_x, plaque_y, plaque_w, plaque_h);
        let plaque_radius = plaque_h * 0.5;

        crate::ui_draw::draw_soft_shadow(
            ctx,
            canvas,
            plaque_rect,
            plaque_radius,
            viewport_height * 0.005,
            viewport_height * 0.009,
            0.34,
        )?;

        let top_c = nav.dock_color;
        let mut header_glass = crate::ui_draw::GlassStyle::frosted(
            Color::new(
                (top_c[0] * 1.25).min(1.0),
                (top_c[1] * 1.25).min(1.0),
                (top_c[2] * 1.25).min(1.0),
                (top_c[3] * 0.92).clamp(0.35, 0.88),
            ),
            Color::new(top_c[0] * 0.80, top_c[1] * 0.80, top_c[2] * 0.85, (top_c[3] * 1.12).clamp(0.45, 0.92)),
        );
        header_glass.blur = nav.glass_blur;
        header_glass.refraction = nav.glass_refraction;
        header_glass.saturation = nav.glass_saturation;
        header_glass.sheen = nav.gloss;
        header_glass.border_color = Color::from(nav.dock_border_color);
        header_glass.border_width = nav.dock_border_width;

        crate::ui_draw::draw_glass_panel(
            ctx,
            canvas,
            image_cache,
            glass,
            plaque_rect,
            plaque_radius,
            &header_glass,
        )?;

        let cy = plaque_y + plaque_h * 0.5;
        let mut cx = plaque_x + pad_left;

        // Golden compass diamond emblem
        let gold = Color::from(nav.title_color);
        let emblem_halo = graphics::Mesh::new_circle(
            ctx,
            graphics::DrawMode::fill(),
            [cx + emblem_r, cy],
            emblem_r * 1.45,
            0.35,
            Color::new(gold.r, gold.g, gold.b, 0.16),
        )?;
        canvas.draw(&emblem_halo, DrawParam::default());
        draw_four_point_star(
            ctx,
            canvas,
            [cx + emblem_r, cy],
            emblem_r,
            emblem_r * 0.34,
            gold,
        )?;
        cx += emblem_r * 2.0 + title_px * 0.45;

        if let Some((zt, zd)) = &zone_measured {
            let zy = cy - zd.y * 0.5 - title_px * 0.04;
            draw_shadowed_text(canvas, zt, [cx, zy], gold, 0.65);
            cx += zd.x + sep_gap;

            let div_h = plaque_h * 0.42;
            let div = graphics::Mesh::new_rectangle(
                ctx,
                graphics::DrawMode::fill(),
                graphics::Rect::new(cx, cy - div_h * 0.5, 1.2, div_h),
                Color::new(1.0, 1.0, 1.0, 0.24),
            )?;
            canvas.draw(&div, DrawParam::default());
            cx += 1.0 + sep_gap;
        }

        let ry = cy - room_dims.y * 0.5 - title_px * 0.04;
        draw_shadowed_text(canvas, &room_text, [cx, ry], Color::from(nav.text_color), 0.65);
        cx += room_dims.x;

        if let Some((tt, td, is_night)) = &time_info {
            cx += sep_gap;
            let chip_h = (plaque_h - chip_inset * 2.0).max(td.y + 6.0);
            let chip_y = cy - chip_h * 0.5;
            let chip_rect = graphics::Rect::new(cx, chip_y, time_chip_w, chip_h);
            let (chip_fill, chip_accent) = if *is_night {
                (
                    Color::new(0.24, 0.20, 0.46, 0.48),
                    Color::new(0.84, 0.80, 1.0, 0.98),
                )
            } else {
                (
                    Color::new(0.42, 0.30, 0.10, 0.42),
                    Color::new(1.0, 0.86, 0.48, 0.98),
                )
            };
            let chip_bg = graphics::Mesh::new_rounded_rectangle(
                ctx,
                graphics::DrawMode::fill(),
                chip_rect,
                chip_h * 0.5,
                chip_fill,
            )?;
            let chip_rim = graphics::Mesh::new_rounded_rectangle(
                ctx,
                graphics::DrawMode::stroke(1.0),
                chip_rect,
                chip_h * 0.5,
                Color::new(chip_accent.r, chip_accent.g, chip_accent.b, 0.36),
            )?;
            canvas.draw(&chip_bg, DrawParam::default());
            canvas.draw(&chip_rim, DrawParam::default());

            let icon_r = (title_px * 0.30).clamp(3.8, 6.5);
            let icon_cx = cx + title_px * 0.52;
            if *is_night {
                draw_nav_vector_icon(ctx, canvas, NavIconKind::Sleep, [icon_cx, cy], icon_r * 1.25, chip_accent)?;
            } else {
                let sun = graphics::Mesh::new_circle(
                    ctx,
                    graphics::DrawMode::fill(),
                    [icon_cx, cy],
                    icon_r * 0.72,
                    0.35,
                    chip_accent,
                )?;
                let halo = graphics::Mesh::new_circle(
                    ctx,
                    graphics::DrawMode::stroke(1.1),
                    [icon_cx, cy],
                    icon_r * 1.15,
                    0.35,
                    Color::new(chip_accent.r, chip_accent.g, chip_accent.b, 0.52),
                )?;
                canvas.draw(&halo, DrawParam::default());
                canvas.draw(&sun, DrawParam::default());
            }
            let ty = cy - td.y * 0.5 - title_px * 0.04;
            draw_shadowed_text(
                canvas,
                tt,
                [cx + title_px * 1.02, ty],
                chip_accent,
                0.55,
            );
        }

        Ok(())
    }

    fn draw_navigation_bar(
        &mut self,
        ctx: &mut Context,
        canvas: &mut graphics::Canvas,
        image_cache: &mut ImageCache,
        glass: &crate::ui_draw::GlassBackdrop,
        player: &Player,
        viewport: graphics::Rect,
    ) -> GameResult {
        self.draw_location_header_plaque(ctx, canvas, image_cache, glass, player, viewport)?;

        let nav_mode = crate::game_config::get()
            .presentation
            .world_menu
            .navigation
            .mode;
        if matches!(
            nav_mode,
            crate::game_config::WorldNavigationMode::PreviewDrawer
                | crate::game_config::WorldNavigationMode::PreviewCards
        ) {
            return self.draw_preview_card_navigation(
                ctx,
                canvas,
                image_cache,
                glass,
                player,
                viewport,
            );
        }

        let (offset_x, offset_y, viewport_width, viewport_height) =
            (viewport.x, viewport.y, viewport.w, viewport.h);
        let config = crate::game_config::get();
        let nav = &config.presentation.world_menu.navigation;
        let humanize = config.presentation.world_menu.gateway_labels.humanize_fallback;
        let font_name = nav
            .font
            .as_deref()
            .unwrap_or(&config.presentation.stats_font);
        let font_px = (viewport_height * nav.font_size_ratio).max(12.0);
        let title_px = (viewport_height * nav.title_font_size_ratio).max(11.0);

        let gateways = self.current_location.gateways.as_deref().unwrap_or(&[]);
        let exit_target = self.current_location.exit.then(|| {
            (
                self.current_location
                    .exit_building
                    .as_deref()
                    .unwrap_or(&player.building),
                self.current_location.exit_location.as_deref().unwrap_or(""),
            )
        });
        let exit_is_overworld = exit_target.is_some_and(|(eb, el)| {
            eb.eq_ignore_ascii_case(&config.world_rules.world_building)
                && el.eq_ignore_ascii_case(&config.world_rules.world_location)
        });
        let exit_duplicated_by_gateway = nav.deduplicate_exit_gateway
            && exit_target.is_some_and(|(eb, el)| {
                gateways.iter().any(|gw| {
                    gw.destination_building(&player.building)
                        .eq_ignore_ascii_case(eb)
                        && gw.leading_to_location.eq_ignore_ascii_case(el)
                })
            });
        let include_exit = self.current_location.exit && !exit_duplicated_by_gateway;

        let exit_label = || -> String {
            if exit_is_overworld {
                nav.overworld_exit_label
                    .clone()
                    .unwrap_or_else(|| crate::ui_text::get("exit"))
            } else if let Some((eb, el)) = exit_target {
                let full_key = format!("{}/{}", eb.to_ascii_lowercase(), el.to_ascii_lowercase());
                let target_name = nav
                    .location_names
                    .get(&full_key)
                    .cloned()
                    .unwrap_or_else(|| crate::locations::humanize_slug(el));
                format!("{}{}", nav.back_prefix, target_name)
            } else {
                crate::ui_text::get("exit")
            }
        };

        struct PillSpec {
            action: NavPillAction,
            owner_id: String,
            label: String,
            counter: Option<usize>,
            kind: NavPillStyleKind,
            icon: NavIconKind,
            badges: GatewayBadges,
            is_trailing_group: bool,
            icon_only: bool,
        }

        let mut specs: Vec<PillSpec> = Vec::new();
        let can_collapse =
            nav.collapsible || nav.mode == crate::game_config::WorldNavigationMode::Drawer;

        if self.nav_collapsed && can_collapse {
            if !gateways.is_empty() {
                let mut combined = GatewayBadges::default();
                for b in &self.gateway_badges {
                    combined.has_quest |= b.has_quest;
                    for entry in &b.characters {
                        if combined.characters.len() < 3
                            && !combined.characters.iter().any(|(id, _, _)| id == &entry.0)
                        {
                            combined.characters.push(entry.clone());
                        }
                    }
                }
                specs.push(PillSpec {
                    action: NavPillAction::ToggleDrawer,
                    owner_id: "world:nav_drawer".to_string(),
                    label: nav.drawer_label.clone(),
                    counter: Some(gateways.len()),
                    kind: NavPillStyleKind::Normal,
                    icon: NavIconKind::Compass,
                    badges: combined,
                    is_trailing_group: false,
                    icon_only: false,
                });
            }
            if include_exit {
                specs.push(PillSpec {
                    action: NavPillAction::Exit,
                    owner_id: "world:exit".to_string(),
                    label: exit_label(),
                    counter: None,
                    kind: NavPillStyleKind::Exit,
                    icon: if exit_is_overworld {
                        NavIconKind::Compass
                    } else {
                        NavIconKind::Back
                    },
                    badges: GatewayBadges::default(),
                    is_trailing_group: true,
                    icon_only: false,
                });
            }
        } else {
            let mut trailing_specs: Vec<PillSpec> = Vec::new();
            for (i, gw) in gateways.iter().enumerate() {
                let label = gw.display_label(humanize);
                let is_sleep = gw.leading_to_location == "sleep"
                    && !gw.leads_to_another_building(&player.building);
                let is_back = !is_sleep
                    && exit_target.is_some_and(|(eb, el)| {
                        gw.destination_building(&player.building)
                            .eq_ignore_ascii_case(eb)
                            && gw.leading_to_location.eq_ignore_ascii_case(el)
                    });
                let locked = is_gateway_currently_locked(player, gw.gateway_id());
                let (kind, icon, trailing) = if is_sleep {
                    (NavPillStyleKind::Sleep, NavIconKind::Sleep, true)
                } else if is_back {
                    (NavPillStyleKind::Exit, NavIconKind::Back, true)
                } else if locked {
                    (NavPillStyleKind::Locked, NavIconKind::Lock, false)
                } else {
                    (
                        NavPillStyleKind::Normal,
                        classify_gateway_icon(&gw.leading_to_location, &label),
                        false,
                    )
                };
                let spec = PillSpec {
                    action: NavPillAction::Gateway(i),
                    owner_id: format!("gateway:{}", gw.gateway_id()),
                    label,
                    counter: None,
                    kind,
                    icon,
                    badges: self.gateway_badges.get(i).cloned().unwrap_or_default(),
                    is_trailing_group: trailing,
                    icon_only: false,
                };
                if trailing {
                    trailing_specs.push(spec);
                } else {
                    specs.push(spec);
                }
            }
            if include_exit {
                trailing_specs.push(PillSpec {
                    action: NavPillAction::Exit,
                    owner_id: "world:exit".to_string(),
                    label: exit_label(),
                    counter: None,
                    kind: NavPillStyleKind::Exit,
                    icon: if exit_is_overworld {
                        NavIconKind::Compass
                    } else {
                        NavIconKind::Back
                    },
                    badges: GatewayBadges::default(),
                    is_trailing_group: true,
                    icon_only: false,
                });
            }
            if can_collapse && (!specs.is_empty() || !trailing_specs.is_empty()) {
                trailing_specs.push(PillSpec {
                    action: NavPillAction::ToggleDrawer,
                    owner_id: "world:nav_drawer".to_string(),
                    label: String::new(),
                    counter: None,
                    kind: NavPillStyleKind::Collapse,
                    icon: if nav.mode == crate::game_config::WorldNavigationMode::Drawer {
                        NavIconKind::Close
                    } else {
                        NavIconKind::Collapse
                    },
                    badges: GatewayBadges::default(),
                    is_trailing_group: true,
                    icon_only: true,
                });
            }
            specs.extend(trailing_specs);
        }

        let show_in_dock_title = nav.show_location_title
            && nav.title_position == crate::game_config::WorldNavigationTitlePosition::InDock
            && !self.nav_collapsed;

        if specs.is_empty() && !show_in_dock_title {
            self.nav_pills.clear();
            self.nav_dock_rect = None;
            return Ok(());
        }

        let phone_safe_left = if nav.avoid_phone && crate::game_config::phone_enabled() {
            offset_x + viewport_width * 0.135
        } else {
            offset_x + viewport_width * 0.02
        };
        let right_limit = offset_x + viewport_width * 0.982;
        let available_w = (right_limit - phone_safe_left).max(200.0);
        let max_inner_w = ((viewport_width * nav.max_width_ratio).min(available_w)
            - nav.dock_padding_x * 2.0)
            .max(180.0);

        let jewel_r = (font_px * 0.42).clamp(6.5, 10.5);
        let jewel_step = jewel_r * 2.0 + 4.5;
        let icon_chip_r = (font_px * 0.56).clamp(8.5, 13.5);

        struct MeasuredPill {
            spec_index: usize,
            width: f32,
            text: Option<graphics::Text>,
            text_dims: ggez::mint::Vector2<f32>,
            counter_text: Option<(graphics::Text, ggez::mint::Vector2<f32>)>,
            badge_count: usize,
        }

        let mut measured = Vec::with_capacity(specs.len());
        let mut pill_h: f32 = (font_px + nav.pill_padding_y * 2.0).max(32.0);
        for (idx, spec) in specs.iter().enumerate() {
            if spec.icon_only {
                measured.push(MeasuredPill {
                    spec_index: idx,
                    width: pill_h,
                    text: None,
                    text_dims: ggez::mint::Vector2 { x: 0.0, y: 0.0 },
                    counter_text: None,
                    badge_count: 0,
                });
                continue;
            }
            let text = graphics::Text::new(
                graphics::TextFragment::new(spec.label.as_str())
                    .font(font_name)
                    .scale(font_px),
            );
            let dims = text.measure(ctx)?;
            let counter_measured = if let Some(n) = spec.counter {
                let ct = graphics::Text::new(
                    graphics::TextFragment::new(format!("{}", n))
                        .font(font_name)
                        .scale((font_px * 0.80).max(10.5)),
                );
                let cd = ct.measure(ctx)?;
                Some((ct, cd))
            } else {
                None
            };
            let badge_count =
                usize::from(spec.badges.has_quest) + spec.badges.characters.len();
            let icon_extra = if nav.show_icons {
                icon_chip_r * 2.0 + 7.5
            } else {
                0.0
            };
            let counter_extra = counter_measured
                .as_ref()
                .map_or(0.0, |(_, cd)| cd.x + 16.0);
            let badge_extra = if badge_count > 0 {
                badge_count as f32 * jewel_step + 4.0
            } else {
                0.0
            };
            let w = dims.x + nav.pill_padding_x * 2.0 + icon_extra + counter_extra + badge_extra;
            let h = (dims.y + nav.pill_padding_y * 2.0).max(icon_chip_r * 2.0 + 10.0);
            pill_h = pill_h.max(h);
            measured.push(MeasuredPill {
                spec_index: idx,
                width: w,
                text: Some(text),
                text_dims: dims,
                counter_text: counter_measured,
                badge_count,
            });
        }
        // Keep icon-only circular toggle pills strictly square (pill_h x pill_h).
        for item in &mut measured {
            if specs[item.spec_index].icon_only {
                item.width = pill_h;
            }
        }

        let divider_extra_gap = 12.0;
        let mut rows: Vec<Vec<usize>> = Vec::new();
        let mut row_widths: Vec<f32> = Vec::new();
        for (m_idx, item) in measured.iter().enumerate() {
            if let Some(last_w) = row_widths.last_mut() {
                let prev_idx = *rows.last().unwrap().last().unwrap();
                let crosses_group = !specs[measured[prev_idx].spec_index].is_trailing_group
                    && specs[item.spec_index].is_trailing_group
                    && !self.nav_collapsed;
                let gap = nav.pill_gap_x + if crosses_group { divider_extra_gap } else { 0.0 };
                if *last_w + gap + item.width <= max_inner_w {
                    *last_w += gap + item.width;
                    rows.last_mut().unwrap().push(m_idx);
                    continue;
                }
            }
            rows.push(vec![m_idx]);
            row_widths.push(item.width);
        }

        let title_info = if show_in_dock_title {
            let title_str = format_location_title(nav, &player.building, &player.location);
            let text = graphics::Text::new(
                graphics::TextFragment::new(title_str)
                    .font(font_name)
                    .scale(title_px),
            );
            let dims = text.measure(ctx)?;
            Some((text, dims))
        } else {
            None
        };

        let pills_max_w = row_widths.iter().copied().fold(0.0_f32, f32::max);
        let title_w = title_info.as_ref().map_or(0.0, |(_, d)| d.x + 12.0);
        let title_block_h = title_info.as_ref().map_or(0.0, |(_, d)| {
            d.y + if rows.is_empty() { 0.0 } else { 10.0 }
        });
        let rows_h = if rows.is_empty() {
            0.0
        } else {
            rows.len() as f32 * pill_h + (rows.len().saturating_sub(1)) as f32 * nav.pill_gap_y
        };

        let use_tray = nav.dock_style == crate::game_config::WorldNavigationDockStyle::Tray
            && !(self.nav_collapsed && specs.len() == 1);
        let pad_x = if use_tray { nav.dock_padding_x } else { 0.0 };
        let pad_y = if use_tray { nav.dock_padding_y } else { 0.0 };
        let dock_w = pills_max_w.max(title_w) + pad_x * 2.0;
        let dock_h = title_block_h + rows_h + pad_y * 2.0;

        // Smooth cubic ease animation when expanding from collapsed state.
        let t = self.nav_open_anim.clamp(0.0, 1.0);
        let ease = if self.nav_collapsed {
            1.0
        } else {
            1.0 - (1.0 - t).powi(3)
        };
        let anim_y_slide = if self.nav_collapsed {
            0.0
        } else {
            (1.0 - ease) * (viewport_height * 0.018)
        };

        let dock_x = if self.nav_collapsed
            && nav.drawer_anchor == crate::game_config::WorldNavigationDrawerAnchor::BottomRight
        {
            (right_limit - dock_w).max(phone_safe_left)
        } else {
            let centered = offset_x + (viewport_width - dock_w) * 0.5;
            if centered < phone_safe_left {
                let safe_center = phone_safe_left + (available_w - dock_w) * 0.5;
                safe_center.max(phone_safe_left).min(right_limit - dock_w)
            } else {
                centered
            }
        };
        let dock_y = offset_y + viewport_height
            - viewport_height * nav.bottom_margin_ratio
            - dock_h
            + anim_y_slide;
        let dock_rect = graphics::Rect::new(dock_x, dock_y, dock_w, dock_h);

        if use_tray {
            let dock_radius = if rows.len() <= 1 && title_info.is_none() {
                (dock_h * 0.5).min(nav.dock_corner_radius.max(dock_h * 0.5))
            } else {
                nav.dock_corner_radius.min(dock_h * 0.5).max(0.0)
            };
            crate::ui_draw::draw_soft_shadow(
                ctx,
                canvas,
                dock_rect,
                dock_radius,
                viewport_height * 0.008,
                viewport_height * 0.014,
                0.42 * ease,
            )?;
            let dc = nav.dock_color;
            let mut tray_glass = crate::ui_draw::GlassStyle::frosted(
                Color::new(
                    (dc[0] * 1.25).min(1.0),
                    (dc[1] * 1.25).min(1.0),
                    (dc[2] * 1.25).min(1.0),
                    (dc[3] * 0.90).clamp(0.20, 0.92),
                ),
                Color::new(
                    dc[0] * 0.78,
                    dc[1] * 0.78,
                    dc[2] * 0.84,
                    (dc[3] * 1.12).clamp(0.28, 0.95),
                ),
            );
            tray_glass.blur = nav.glass_blur;
            tray_glass.refraction = nav.glass_refraction;
            tray_glass.saturation = nav.glass_saturation;
            tray_glass.sheen = nav.gloss * 0.85;
            tray_glass.opacity = ease.clamp(0.25, 1.0);
            tray_glass.border_color = Color::from(nav.dock_border_color);
            tray_glass.border_width = nav.dock_border_width;
            crate::ui_draw::draw_glass_panel(
                ctx,
                canvas,
                image_cache,
                glass,
                dock_rect,
                dock_radius,
                &tray_glass,
            )?;
        }

        let mut cursor_y = dock_y + pad_y;
        if let Some((title_text, title_dims)) = &title_info {
            let tx = dock_x + (dock_w - title_dims.x) * 0.5;
            draw_shadowed_text(
                canvas,
                title_text,
                [tx, cursor_y],
                Color::from(nav.title_color),
                0.65,
            );
            cursor_y += title_block_h;
        }

        let mut new_layouts = Vec::with_capacity(measured.len());
        let pill_blur = if use_tray {
            nav.pill_glass_blur
        } else {
            nav.glass_blur
        };

        for (row_idx, row) in rows.iter().enumerate() {
            let rw = row_widths[row_idx];
            let mut px = dock_x + (dock_w - rw) * 0.5;
            let py_base = cursor_y + row_idx as f32 * (pill_h + nav.pill_gap_y);

            for (pos_in_row, &m_idx) in row.iter().enumerate() {
                let item = &measured[m_idx];
                let spec = &specs[item.spec_index];

                if pos_in_row > 0 {
                    let prev_spec = &specs[measured[row[pos_in_row - 1]].spec_index];
                    if !prev_spec.is_trailing_group && spec.is_trailing_group && !self.nav_collapsed
                    {
                        let div_x = px - nav.pill_gap_x * 0.5 + divider_extra_gap * 0.5 - 0.5;
                        let div_h = pill_h * 0.54;
                        let div = graphics::Mesh::new_rectangle(
                            ctx,
                            graphics::DrawMode::fill(),
                            graphics::Rect::new(
                                div_x - divider_extra_gap * 0.5,
                                py_base + (pill_h - div_h) * 0.5,
                                1.2,
                                div_h,
                            ),
                            Color::new(1.0, 1.0, 1.0, 0.20),
                        )?;
                        canvas.draw(&div, DrawParam::default());
                    }
                }

                let layout_idx = new_layouts.len();
                let is_hovered = self.hovered_nav_pill == Some(layout_idx);
                let hover_lift = if is_hovered { -2.0 } else { 0.0 };
                let py = py_base + hover_lift;
                let draw_rect = graphics::Rect::new(px, py, item.width, pill_h);
                // Keep hit-test rect stationary so hovering near the bottom edge never oscillates!
                let hit_rect = graphics::Rect::new(px, py_base, item.width, pill_h);

                let (base, hover, border) = match spec.kind {
                    NavPillStyleKind::Normal => (
                        nav.pill_color,
                        nav.pill_hover_color,
                        nav.pill_border_color,
                    ),
                    NavPillStyleKind::Exit => (
                        nav.exit_pill_color,
                        nav.exit_pill_hover_color,
                        nav.exit_border_color,
                    ),
                    NavPillStyleKind::Sleep => (
                        nav.sleep_pill_color,
                        nav.sleep_pill_hover_color,
                        nav.sleep_border_color,
                    ),
                    NavPillStyleKind::Locked => (
                        [0.14, 0.12, 0.12, 0.68],
                        [0.24, 0.18, 0.14, 0.82],
                        [0.78, 0.62, 0.44, 0.36],
                    ),
                    NavPillStyleKind::Collapse => (
                        [0.08, 0.11, 0.19, 0.58],
                        [0.22, 0.20, 0.16, 0.80],
                        [0.86, 0.88, 0.96, 0.24],
                    ),
                };

                let pr = nav.pill_corner_radius.min(pill_h * 0.5).min(item.width * 0.5).max(0.0);

                if !use_tray || is_hovered {
                    crate::ui_draw::draw_soft_shadow(
                        ctx,
                        canvas,
                        draw_rect,
                        pr,
                        if is_hovered { 4.5 } else { 3.5 },
                        if is_hovered { 7.0 } else { 5.0 },
                        if is_hovered { 0.34 } else { 0.30 },
                    )?;
                }
                if is_hovered {
                    let aura_col = match spec.kind {
                        NavPillStyleKind::Exit => Color::new(0.28, 0.78, 1.0, 0.16),
                        NavPillStyleKind::Sleep => Color::new(0.76, 0.56, 1.0, 0.18),
                        _ => Color::new(1.0, 0.80, 0.34, 0.16),
                    };
                    let aura_rect =
                        graphics::Rect::new(draw_rect.x - 2.5, draw_rect.y - 2.0, draw_rect.w + 5.0, draw_rect.h + 4.5);
                    let aura = graphics::Mesh::new_rounded_rectangle(
                        ctx,
                        graphics::DrawMode::fill(),
                        aura_rect,
                        (pr + 2.5).min(aura_rect.h * 0.5),
                        aura_col,
                    )?;
                    canvas.draw(&aura, DrawParam::default());
                }

                let fc = if is_hovered { hover } else { base };
                let bc = if is_hovered {
                    nav.pill_hover_border_color
                } else {
                    border
                };
                let mut pill_glass = crate::ui_draw::GlassStyle::frosted(
                    Color::new(
                        (fc[0] * 1.24).min(1.0),
                        (fc[1] * 1.24).min(1.0),
                        (fc[2] * 1.24).min(1.0),
                        (fc[3] * 0.90).clamp(0.18, 0.94),
                    ),
                    Color::new(
                        fc[0] * 0.78,
                        fc[1] * 0.78,
                        fc[2] * 0.84,
                        (fc[3] * 1.08).clamp(0.24, 0.96),
                    ),
                );
                pill_glass.blur = pill_blur;
                pill_glass.refraction = if use_tray {
                    nav.glass_refraction * 0.55
                } else {
                    nav.glass_refraction
                };
                pill_glass.saturation = nav.glass_saturation;
                pill_glass.bevel_light = if is_hovered { 0.48 } else { 0.28 };
                pill_glass.bevel_dark = 0.14;
                pill_glass.sheen = if is_hovered {
                    nav.gloss * 1.65
                } else {
                    nav.gloss
                };
                pill_glass.opacity = ease.clamp(0.25, 1.0);
                pill_glass.border_color = Color::from(bc);
                pill_glass.border_width = if is_hovered {
                    (nav.pill_border_width * 1.25).max(1.3)
                } else {
                    nav.pill_border_width
                };

                crate::ui_draw::draw_glass_panel(
                    ctx,
                    canvas,
                    image_cache,
                    glass,
                    draw_rect,
                    pr,
                    &pill_glass,
                )?;

                let cy = py + pill_h * 0.5;
                if spec.icon_only {
                    let icon_col = if is_hovered {
                        Color::from(nav.title_color)
                    } else {
                        Color::new(0.92, 0.93, 0.96, 0.88)
                    };
                    draw_nav_vector_icon(
                        ctx,
                        canvas,
                        spec.icon,
                        [px + item.width * 0.5, cy],
                        icon_chip_r * 0.78,
                        icon_col,
                    )?;
                } else {
                    let mut content_x = px + nav.pill_padding_x;

                    // Leading circular icon medallion
                    if nav.show_icons {
                        let icx = content_x + icon_chip_r;
                        let (chip_bg, icon_col) = match spec.kind {
                            NavPillStyleKind::Exit => (
                                Color::new(0.32, 0.78, 1.0, if is_hovered { 0.26 } else { 0.16 }),
                                if exit_is_overworld && spec.action == NavPillAction::Exit {
                                    Color::new(0.98, 0.88, 0.54, 1.0)
                                } else {
                                    Color::new(0.66, 0.90, 1.0, 0.98)
                                },
                            ),
                            NavPillStyleKind::Sleep => (
                                Color::new(0.76, 0.58, 1.0, if is_hovered { 0.28 } else { 0.17 }),
                                Color::new(0.92, 0.82, 1.0, 0.98),
                            ),
                            NavPillStyleKind::Locked => (
                                Color::new(0.90, 0.65, 0.38, 0.16),
                                Color::new(0.94, 0.74, 0.48, 0.94),
                            ),
                            _ => (
                                if is_hovered {
                                    Color::new(1.0, 0.84, 0.44, 0.24)
                                } else {
                                    Color::new(1.0, 1.0, 1.0, 0.10)
                                },
                                if is_hovered || spec.icon == NavIconKind::Compass {
                                    Color::from(nav.title_color)
                                } else {
                                    Color::new(0.94, 0.95, 0.98, 0.92)
                                },
                            ),
                        };
                        let chip = graphics::Mesh::new_circle(
                            ctx,
                            graphics::DrawMode::fill(),
                            [icx, cy],
                            icon_chip_r,
                            0.35,
                            chip_bg,
                        )?;
                        let chip_rim = graphics::Mesh::new_circle(
                            ctx,
                            graphics::DrawMode::stroke(0.9),
                            [icx, cy],
                            icon_chip_r,
                            0.35,
                            Color::new(icon_col.r, icon_col.g, icon_col.b, if is_hovered { 0.38 } else { 0.18 }),
                        )?;
                        canvas.draw(&chip, DrawParam::default());
                        canvas.draw(&chip_rim, DrawParam::default());

                        let nudge_x = if is_hovered && spec.icon == NavIconKind::Forward {
                            1.5
                        } else if is_hovered && spec.icon == NavIconKind::Back {
                            -1.5
                        } else {
                            0.0
                        };
                        draw_nav_vector_icon(
                            ctx,
                            canvas,
                            spec.icon,
                            [icx + nudge_x, cy],
                            icon_chip_r * 0.72,
                            icon_col,
                        )?;
                        content_x += icon_chip_r * 2.0 + 7.5;
                    }

                    // Optically centered pill label with subtle drop shadow
                    if let Some(text) = &item.text {
                        let ty = cy - item.text_dims.y * 0.5 - font_px * 0.05;
                        let text_col = if is_hovered {
                            Color::WHITE
                        } else if spec.kind == NavPillStyleKind::Locked {
                            Color::new(0.86, 0.82, 0.78, 0.88)
                        } else {
                            Color::from(nav.text_color)
                        };
                        draw_shadowed_text(canvas, text, [content_x, ty], text_col, 0.62);
                        content_x += item.text_dims.x;
                    }

                    // Optional room count pill on collapsed drawer trigger
                    if let Some((ct, cd)) = &item.counter_text {
                        content_x += 6.5;
                        let cw = cd.x + 11.0;
                        let ch = (cd.y + 4.0).max(font_px * 0.95);
                        let crect = graphics::Rect::new(content_x, cy - ch * 0.5, cw, ch);
                        let cbg = graphics::Mesh::new_rounded_rectangle(
                            ctx,
                            graphics::DrawMode::fill(),
                            crect,
                            ch * 0.5,
                            Color::new(1.0, 0.86, 0.48, 0.20),
                        )?;
                        canvas.draw(&cbg, DrawParam::default());
                        draw_shadowed_text(
                            canvas,
                            ct,
                            [content_x + 5.5, cy - cd.y * 0.5 - font_px * 0.04],
                            Color::from(nav.title_color),
                            0.5,
                        );
                        content_x += cw;
                    }

                    // Trailing Quest Star & Character Initial Jewel Orbs
                    if item.badge_count > 0 {
                        content_x += 7.0;
                        if spec.badges.has_quest {
                            let cx_j = content_x + jewel_r;
                            let qcol = Color::from(nav.quest_badge_color);
                            let halo = graphics::Mesh::new_circle(
                                ctx,
                                graphics::DrawMode::fill(),
                                [cx_j, cy],
                                jewel_r + 2.2,
                                0.35,
                                Color::new(qcol.r, qcol.g, qcol.b, 0.28),
                            )?;
                            let orb = graphics::Mesh::new_circle(
                                ctx,
                                graphics::DrawMode::fill(),
                                [cx_j, cy],
                                jewel_r,
                                0.35,
                                qcol,
                            )?;
                            let rim = graphics::Mesh::new_circle(
                                ctx,
                                graphics::DrawMode::stroke(1.1),
                                [cx_j, cy],
                                jewel_r,
                                0.35,
                                Color::new(1.0, 0.97, 0.86, 0.90),
                            )?;
                            canvas.draw(&halo, DrawParam::default());
                            canvas.draw(&orb, DrawParam::default());
                            canvas.draw(&rim, DrawParam::default());
                            draw_four_point_star(
                                ctx,
                                canvas,
                                [cx_j, cy],
                                jewel_r * 0.62,
                                jewel_r * 0.22,
                                Color::new(0.16, 0.09, 0.02, 0.95),
                            )?;
                            content_x += jewel_step;
                        }
                        for (_cid, initial, c_col) in &spec.badges.characters {
                            let cx_j = content_x + jewel_r;
                            let base_c = Color::from(*c_col);
                            let dark_c = Color::new(
                                base_c.r * 0.72,
                                base_c.g * 0.72,
                                base_c.b * 0.72,
                                0.96,
                            );
                            let halo = graphics::Mesh::new_circle(
                                ctx,
                                graphics::DrawMode::fill(),
                                [cx_j, cy],
                                jewel_r + 1.8,
                                0.35,
                                Color::new(base_c.r, base_c.g, base_c.b, 0.26),
                            )?;
                            let orb = graphics::Mesh::new_circle(
                                ctx,
                                graphics::DrawMode::fill(),
                                [cx_j, cy],
                                jewel_r,
                                0.35,
                                dark_c,
                            )?;
                            let rim = graphics::Mesh::new_circle(
                                ctx,
                                graphics::DrawMode::stroke(1.25),
                                [cx_j, cy],
                                jewel_r,
                                0.35,
                                Color::new(
                                    (base_c.r * 1.25).min(1.0),
                                    (base_c.g * 1.25).min(1.0),
                                    (base_c.b * 1.25).min(1.0),
                                    0.96,
                                ),
                            )?;
                            canvas.draw(&halo, DrawParam::default());
                            canvas.draw(&orb, DrawParam::default());
                            canvas.draw(&rim, DrawParam::default());

                            if nav.show_character_initials {
                                let it = graphics::Text::new(
                                    graphics::TextFragment::new(initial.to_string())
                                        .font(font_name)
                                        .scale((jewel_r * 1.28).max(9.5)),
                                );
                                if let Ok(idims) = it.measure(ctx) {
                                    draw_shadowed_text(
                                        canvas,
                                        &it,
                                        [
                                            cx_j - idims.x * 0.5,
                                            cy - idims.y * 0.5 - jewel_r * 0.06,
                                        ],
                                        Color::WHITE,
                                        0.75,
                                    );
                                }
                            }
                            content_x += jewel_step;
                        }
                    }
                }

                crate::interaction::register(spec.owner_id.clone(), hit_rect);
                new_layouts.push(NavPillLayout {
                    action: spec.action,
                    owner_id: spec.owner_id.clone(),
                    label: spec.label.clone(),
                    kind: spec.kind,
                    badges: spec.badges.clone(),
                    rect: hit_rect,
                });

                let next_extra = if pos_in_row + 1 < row.len() {
                    let next_spec = &specs[measured[row[pos_in_row + 1]].spec_index];
                    if !spec.is_trailing_group && next_spec.is_trailing_group && !self.nav_collapsed
                    {
                        divider_extra_gap
                    } else {
                        0.0
                    }
                } else {
                    0.0
                };
                px += item.width + nav.pill_gap_x + next_extra;
            }
        }

        let _ = new_layouts
            .first()
            .map(|p| (&p.owner_id, &p.label, p.kind, &p.badges));
        self.nav_pills = new_layouts;
        self.nav_dock_rect = if use_tray { Some(dock_rect) } else { None };
        Ok(())
    }

    fn draw_preview_card_navigation(
        &mut self,
        ctx: &mut Context,
        canvas: &mut graphics::Canvas,
        image_cache: &mut ImageCache,
        glass: &crate::ui_draw::GlassBackdrop,
        player: &Player,
        viewport: graphics::Rect,
    ) -> GameResult {
        let (offset_x, offset_y, viewport_width, viewport_height) =
            (viewport.x, viewport.y, viewport.w, viewport.h);
        let window_size = ctx.gfx.window().inner_size();
        let (win_w, win_h) = (window_size.width as f32, window_size.height as f32);

        let config = crate::game_config::get();
        let nav = &config.presentation.world_menu.navigation;
        let humanize = config.presentation.world_menu.gateway_labels.humanize_fallback;
        let font_name = nav
            .font
            .as_deref()
            .unwrap_or(&config.presentation.stats_font);
        let font_px = (viewport_height * nav.font_size_ratio).max(12.0);
        let title_px = (viewport_height * nav.title_font_size_ratio).max(12.0);

        let gateways = self.current_location.gateways.as_deref().unwrap_or(&[]);
        let exit_target = self.current_location.exit.then(|| {
            (
                self.current_location
                    .exit_building
                    .as_deref()
                    .unwrap_or(&player.building),
                self.current_location.exit_location.as_deref().unwrap_or(""),
            )
        });
        let exit_is_overworld = exit_target.is_some_and(|(eb, el)| {
            eb.eq_ignore_ascii_case(&config.world_rules.world_building)
                && el.eq_ignore_ascii_case(&config.world_rules.world_location)
        });
        let exit_duplicated_by_gateway = nav.deduplicate_exit_gateway
            && exit_target.is_some_and(|(eb, el)| {
                gateways.iter().any(|gw| {
                    gw.destination_building(&player.building)
                        .eq_ignore_ascii_case(eb)
                        && gw.leading_to_location.eq_ignore_ascii_case(el)
                })
            });
        let include_exit = self.current_location.exit && !exit_duplicated_by_gateway;

        let exit_label = || -> String {
            if exit_is_overworld {
                nav.overworld_exit_label
                    .clone()
                    .unwrap_or_else(|| crate::ui_text::get("exit"))
            } else if let Some((eb, el)) = exit_target {
                let full_key = format!("{}/{}", eb.to_ascii_lowercase(), el.to_ascii_lowercase());
                let target_name = nav
                    .location_names
                    .get(&full_key)
                    .cloned()
                    .unwrap_or_else(|| crate::locations::humanize_slug(el));
                format!("{}{}", nav.back_prefix, target_name)
            } else {
                crate::ui_text::get("exit")
            }
        };

        let overworld_bg = config
            .world_rules
            .overworld_settings
            .get("background")
            .and_then(|v| v.as_str())
            .map(str::to_string);

        struct CardSpec {
            action: NavPillAction,
            owner_id: String,
            label: String,
            tag: Option<&'static str>,
            kind: NavPillStyleKind,
            icon: NavIconKind,
            preview_path: String,
            badges: GatewayBadges,
        }

        let mut cards: Vec<CardSpec> = Vec::new();
        for (i, gw) in gateways.iter().enumerate() {
            let label = gw.display_label(humanize);
            let is_sleep = gw.leading_to_location == "sleep"
                && !gw.leads_to_another_building(&player.building);
            let is_back = !is_sleep
                && exit_target.is_some_and(|(eb, el)| {
                    gw.destination_building(&player.building)
                        .eq_ignore_ascii_case(eb)
                        && gw.leading_to_location.eq_ignore_ascii_case(el)
                });
            let locked = is_gateway_currently_locked(player, gw.gateway_id());
            let (kind, icon, tag) = if is_sleep {
                (NavPillStyleKind::Sleep, NavIconKind::Sleep, Some("Rest"))
            } else if is_back {
                (NavPillStyleKind::Exit, NavIconKind::Back, Some("Exit"))
            } else if locked {
                (NavPillStyleKind::Locked, NavIconKind::Lock, Some("Locked"))
            } else {
                let ic = classify_gateway_icon(&gw.leading_to_location, &label);
                let t = match ic {
                    NavIconKind::Up => Some("Upstairs"),
                    NavIconKind::Down => Some("Below"),
                    _ => None,
                };
                (NavPillStyleKind::Normal, ic, t)
            };
            let preview_path = if is_sleep {
                let night_candidate =
                    format!("/locations/{}/{}/night.webp", player.building, player.location);
                if crate::paths::game_path(&night_candidate).is_file() {
                    night_candidate
                } else {
                    crate::dialogue::location_background_path(
                        &player.location,
                        &player.building,
                        player.time,
                        &player.day_background_overrides,
                    )
                }
            } else {
                let dest_bldg = gw.destination_building(&player.building);
                crate::dialogue::location_background_path(
                    &gw.leading_to_location,
                    dest_bldg,
                    player.time,
                    &player.day_background_overrides,
                )
            };
            image_cache.request_thumbnail(&preview_path);
            cards.push(CardSpec {
                action: NavPillAction::Gateway(i),
                owner_id: format!("gateway:{}", gw.gateway_id()),
                label,
                tag,
                kind,
                icon,
                preview_path,
                badges: self.gateway_badges.get(i).cloned().unwrap_or_default(),
            });
        }

        if include_exit {
            let preview_path = if exit_is_overworld {
                overworld_bg.clone().unwrap_or_else(|| {
                    crate::dialogue::location_background_path(
                        &player.location,
                        &player.building,
                        player.time,
                        &player.day_background_overrides,
                    )
                })
            } else if let Some((eb, el)) = exit_target {
                crate::dialogue::location_background_path(
                    el,
                    eb,
                    player.time,
                    &player.day_background_overrides,
                )
            } else {
                crate::dialogue::location_background_path(
                    &player.location,
                    &player.building,
                    player.time,
                    &player.day_background_overrides,
                )
            };
            image_cache.request_thumbnail(&preview_path);
            cards.push(CardSpec {
                action: NavPillAction::Exit,
                owner_id: "world:exit".to_string(),
                label: exit_label(),
                tag: Some(if exit_is_overworld { "Sea Chart" } else { "Back" }),
                kind: NavPillStyleKind::Exit,
                icon: if exit_is_overworld {
                    NavIconKind::Compass
                } else {
                    NavIconKind::Back
                },
                preview_path,
                badges: GatewayBadges::default(),
            });
        }

        if cards.is_empty() {
            self.nav_pills.clear();
            self.nav_dock_rect = None;
            return Ok(());
        }

        let can_collapse = nav.collapsible
            || matches!(
                nav.mode,
                crate::game_config::WorldNavigationMode::Drawer
                    | crate::game_config::WorldNavigationMode::PreviewDrawer
            );

        let clamp_scissor = |r: graphics::Rect| -> graphics::Rect {
            let x0 = r.x.max(0.0).min(win_w);
            let y0 = r.y.max(0.0).min(win_h);
            let x1 = (r.x + r.w).max(x0).min(win_w);
            let y1 = (r.y + r.h).max(y0).min(win_h);
            graphics::Rect::new(x0, y0, (x1 - x0).max(1.0), (y1 - y0).max(1.0))
        };
        let viewport_scissor = clamp_scissor(viewport);

        let draw_cover_thumbnail = |ctx: &mut Context,
                                    canvas: &mut graphics::Canvas,
                                    cache: &mut ImageCache,
                                    path: &str,
                                    dest_rect: graphics::Rect,
                                    zoom: f32,
                                    tint: Color|
         -> GameResult {
            let _ = canvas.set_scissor_rect(clamp_scissor(dest_rect));
            if let Some(img) = cache.peek_or_request_thumbnail(path).cloned() {
                let iw = img.width().max(1) as f32;
                let ih = img.height().max(1) as f32;
                let base_scale = (dest_rect.w / iw).max(dest_rect.h / ih) * zoom;
                let dw = iw * base_scale;
                let dh = ih * base_scale;
                let dx = dest_rect.x + (dest_rect.w - dw) * 0.5;
                let dy = dest_rect.y + (dest_rect.h - dh) * 0.5;
                canvas.draw(
                    &img,
                    DrawParam::default()
                        .dest([dx, dy])
                        .scale([base_scale, base_scale])
                        .color(tint),
                );
            } else {
                let fill = graphics::Mesh::new_rectangle(
                    ctx,
                    graphics::DrawMode::fill(),
                    dest_rect,
                    Color::new(0.08, 0.11, 0.18, 1.0),
                )?;
                canvas.draw(&fill, DrawParam::default());
            }
            let _ = canvas.set_scissor_rect(viewport_scissor);
            Ok(())
        };

        // ---------------------------------------------------------------------
        // FOLDED-CLOSED STATE: Compact Stacked-Preview Trigger Card (+ Set Sail)
        // ---------------------------------------------------------------------
        if self.nav_collapsed && can_collapse {
            let room_card_count = gateways.len();
            let mut combined = GatewayBadges::default();
            for b in &self.gateway_badges {
                combined.has_quest |= b.has_quest;
                for entry in &b.characters {
                    if combined.characters.len() < 3
                        && !combined.characters.iter().any(|(id, _, _)| id == &entry.0)
                    {
                        combined.characters.push(entry.clone());
                    }
                }
            }

            let tab_h = (viewport_height * 0.056).clamp(46.0, 66.0);
            let thumb_h = (tab_h - 12.0).max(28.0);
            let thumb_w = (thumb_h * (16.0 / 9.0)).round();
            let title_text = graphics::Text::new(
                graphics::TextFragment::new(nav.drawer_label.as_str())
                    .font(font_name)
                    .scale(font_px * 1.02),
            );
            let title_dims = title_text.measure(ctx)?;
            let sub_str = if room_card_count == 1 {
                "1 destination".to_string()
            } else {
                format!("{} destinations", room_card_count.max(cards.len()))
            };
            let sub_text = graphics::Text::new(
                graphics::TextFragment::new(sub_str)
                    .font(font_name)
                    .scale((font_px * 0.74).max(10.5)),
            );
            let sub_dims = sub_text.measure(ctx)?;
            let text_col_w = title_dims.x.max(sub_dims.x);

            let avatar_r = (tab_h * 0.24).clamp(9.0, 14.0);
            let badge_count =
                usize::from(combined.has_quest) + combined.characters.len();
            let badge_w = if badge_count > 0 {
                badge_count as f32 * (avatar_r * 2.0 + 4.0) + 6.0
            } else {
                0.0
            };
            let chev_r = (tab_h * 0.22).clamp(9.0, 13.0);

            let has_room_trigger = !gateways.is_empty();
            let trigger_w = if has_room_trigger {
                12.0 + thumb_w + 12.0 + text_col_w + 12.0 + badge_w + chev_r * 2.0 + 12.0
            } else {
                0.0
            };

            let companion_exit = if include_exit && exit_is_overworld {
                cards.iter().find(|c| c.action == NavPillAction::Exit)
            } else {
                None
            };
            let exit_text_measured = if let Some(ec) = companion_exit {
                let et = graphics::Text::new(
                    graphics::TextFragment::new(ec.label.as_str())
                        .font(font_name)
                        .scale(font_px * 0.98),
                );
                let ed = et.measure(ctx)?;
                Some((et, ed))
            } else {
                None
            };
            let exit_card_w = exit_text_measured.as_ref().map_or(0.0, |(_, ed)| {
                10.0 + thumb_w * 0.88 + 10.0 + ed.x + 16.0
            });

            let gap = if has_room_trigger && exit_card_w > 0.0 {
                10.0
            } else {
                0.0
            };
            let total_w = trigger_w + gap + exit_card_w;
            let margin_x = viewport_width * 0.016;
            let base_y =
                offset_y + viewport_height - viewport_height * nav.bottom_margin_ratio - tab_h;
            let start_x = match nav.drawer_anchor {
                crate::game_config::WorldNavigationDrawerAnchor::BottomRight => {
                    offset_x + viewport_width - margin_x - total_w
                }
                crate::game_config::WorldNavigationDrawerAnchor::BottomCenter => {
                    offset_x + (viewport_width - total_w) * 0.5
                }
            };

            let mut new_layouts = Vec::new();
            let mut cur_x = start_x;

            if has_room_trigger {
                let layout_idx = new_layouts.len();
                let is_hovered = self.hovered_nav_pill == Some(layout_idx);
                let lift = if is_hovered { -2.5 } else { 0.0 };
                let rect = graphics::Rect::new(cur_x, base_y + lift, trigger_w, tab_h);
                let hit_rect = graphics::Rect::new(cur_x, base_y, trigger_w, tab_h);
                let rad = 14.0_f32.min(tab_h * 0.5);

                crate::ui_draw::draw_soft_shadow(
                    ctx,
                    canvas,
                    rect,
                    rad,
                    5.0,
                    9.0,
                    if is_hovered { 0.52 } else { 0.42 },
                )?;
                let mut gstyle = crate::ui_draw::GlassStyle::frosted(
                    if is_hovered {
                        Color::new(0.20, 0.16, 0.10, 0.88)
                    } else {
                        Color::new(0.06, 0.08, 0.14, 0.84)
                    },
                    if is_hovered {
                        Color::new(0.12, 0.10, 0.07, 0.94)
                    } else {
                        Color::new(0.04, 0.05, 0.10, 0.92)
                    },
                );
                gstyle.blur = nav.glass_blur;
                gstyle.refraction = nav.glass_refraction;
                gstyle.saturation = nav.glass_saturation;
                gstyle.border_color = if is_hovered {
                    Color::from(nav.pill_hover_border_color)
                } else {
                    Color::new(0.94, 0.80, 0.46, 0.55)
                };
                gstyle.border_width = if is_hovered { 1.8 } else { 1.3 };
                crate::ui_draw::draw_glass_panel(
                    ctx,
                    canvas,
                    image_cache,
                    glass,
                    rect,
                    rad,
                    &gstyle,
                )?;

                // Stacked miniature room thumbnail deck on the left
                let tx = rect.x + 12.0;
                let ty = rect.y + (tab_h - thumb_h) * 0.5;
                for back_off in [4.0_f32, 2.0_f32] {
                    let back_r = graphics::Rect::new(
                        tx + back_off,
                        ty - back_off * 0.55,
                        thumb_w - back_off * 0.5,
                        thumb_h,
                    );
                    let back_mesh = graphics::Mesh::new_rounded_rectangle(
                        ctx,
                        graphics::DrawMode::stroke(1.0),
                        back_r,
                        5.0,
                        Color::new(0.96, 0.82, 0.48, 0.34),
                    )?;
                    canvas.draw(&back_mesh, DrawParam::default());
                }
                let thumb_rect = graphics::Rect::new(tx, ty, thumb_w, thumb_h);
                if let Some(first_card) = cards.first() {
                    draw_cover_thumbnail(
                        ctx,
                        canvas,
                        image_cache,
                        &first_card.preview_path,
                        thumb_rect,
                        if is_hovered { 1.06 } else { 1.0 },
                        Color::WHITE,
                    )?;
                }
                let thumb_frame = graphics::Mesh::new_rounded_rectangle(
                    ctx,
                    graphics::DrawMode::stroke(1.3),
                    thumb_rect,
                    4.0,
                    Color::new(0.98, 0.84, 0.48, 0.82),
                )?;
                canvas.draw(&thumb_frame, DrawParam::default());

                // Label + room count
                let lx = tx + thumb_w + 13.0;
                let cy = rect.y + tab_h * 0.5;
                draw_shadowed_text(
                    canvas,
                    &title_text,
                    [lx, cy - title_dims.y - 0.5],
                    Color::from(nav.text_color),
                    0.75,
                );
                draw_shadowed_text(
                    canvas,
                    &sub_text,
                    [lx, cy + 1.5],
                    Color::from(nav.title_color),
                    0.7,
                );

                let mut bx = lx + text_col_w + 12.0;
                if combined.has_quest {
                    let qcol = Color::from(nav.quest_badge_color);
                    let qcx = bx + avatar_r;
                    let orb = graphics::Mesh::new_circle(
                        ctx,
                        graphics::DrawMode::fill(),
                        [qcx, cy],
                        avatar_r,
                        0.35,
                        qcol,
                    )?;
                    let rim = graphics::Mesh::new_circle(
                        ctx,
                        graphics::DrawMode::stroke(1.3),
                        [qcx, cy],
                        avatar_r,
                        0.35,
                        Color::WHITE,
                    )?;
                    canvas.draw(&orb, DrawParam::default());
                    canvas.draw(&rim, DrawParam::default());
                    draw_four_point_star(
                        ctx,
                        canvas,
                        [qcx, cy],
                        avatar_r * 0.62,
                        avatar_r * 0.22,
                        Color::new(0.14, 0.08, 0.02, 0.96),
                    )?;
                    bx += avatar_r * 2.0 + 4.0;
                }
                for (cid, initial, c_col) in &combined.characters {
                    let acx = bx + avatar_r;
                    Self::draw_character_badge_avatar(
                        ctx,
                        canvas,
                        image_cache,
                        font_name,
                        (cid, *initial, *c_col),
                        [acx, cy],
                        avatar_r,
                    )?;
                    bx += avatar_r * 2.0 + 4.0;
                }

                // Upward unfold chevron medallion on right
                let ccx = rect.x + rect.w - 12.0 - chev_r;
                let cchip = graphics::Mesh::new_circle(
                    ctx,
                    graphics::DrawMode::fill(),
                    [ccx, cy],
                    chev_r,
                    0.35,
                    Color::new(0.98, 0.84, 0.48, if is_hovered { 0.28 } else { 0.14 }),
                )?;
                canvas.draw(&cchip, DrawParam::default());
                let r = chev_r * 0.46;
                let up_chev = graphics::Mesh::new_polyline(
                    ctx,
                    graphics::DrawMode::Stroke(
                        graphics::StrokeOptions::default()
                            .with_line_width(2.0)
                            .with_line_cap(graphics::LineCap::Round)
                            .with_line_join(graphics::LineJoin::Round),
                    ),
                    &[[ccx - r, cy + r * 0.35], [ccx, cy - r * 0.50], [ccx + r, cy + r * 0.35]],
                    Color::from(nav.title_color),
                )?;
                canvas.draw(&up_chev, DrawParam::default());

                crate::interaction::register("world:nav_drawer", hit_rect);
                new_layouts.push(NavPillLayout {
                    action: NavPillAction::ToggleDrawer,
                    owner_id: "world:nav_drawer".to_string(),
                    label: nav.drawer_label.clone(),
                    kind: NavPillStyleKind::Normal,
                    badges: combined,
                    rect: hit_rect,
                });
                cur_x += trigger_w + gap;
            }

            if let (Some(ec), Some((et, ed))) = (companion_exit, &exit_text_measured) {
                let layout_idx = new_layouts.len();
                let is_hovered = self.hovered_nav_pill == Some(layout_idx);
                let lift = if is_hovered { -2.5 } else { 0.0 };
                let rect = graphics::Rect::new(cur_x, base_y + lift, exit_card_w, tab_h);
                let hit_rect = graphics::Rect::new(cur_x, base_y, exit_card_w, tab_h);
                let rad = 14.0_f32.min(tab_h * 0.5);

                crate::ui_draw::draw_soft_shadow(ctx, canvas, rect, rad, 5.0, 9.0, 0.42)?;
                let mut gstyle = crate::ui_draw::GlassStyle::frosted(
                    if is_hovered {
                        Color::new(0.10, 0.30, 0.46, 0.90)
                    } else {
                        Color::new(0.05, 0.17, 0.28, 0.86)
                    },
                    Color::new(0.04, 0.11, 0.20, 0.94),
                );
                gstyle.blur = nav.glass_blur;
                gstyle.refraction = nav.glass_refraction;
                gstyle.saturation = nav.glass_saturation;
                gstyle.border_color = if is_hovered {
                    Color::new(0.66, 0.92, 1.0, 0.95)
                } else {
                    Color::from(nav.exit_border_color)
                };
                gstyle.border_width = if is_hovered { 1.8 } else { 1.3 };
                crate::ui_draw::draw_glass_panel(
                    ctx,
                    canvas,
                    image_cache,
                    glass,
                    rect,
                    rad,
                    &gstyle,
                )?;

                let etw = thumb_w * 0.88;
                let tr = graphics::Rect::new(
                    rect.x + 10.0,
                    rect.y + (tab_h - thumb_h) * 0.5,
                    etw,
                    thumb_h,
                );
                draw_cover_thumbnail(
                    ctx,
                    canvas,
                    image_cache,
                    &ec.preview_path,
                    tr,
                    if is_hovered { 1.06 } else { 1.0 },
                    Color::WHITE,
                )?;
                let tf = graphics::Mesh::new_rounded_rectangle(
                    ctx,
                    graphics::DrawMode::stroke(1.2),
                    tr,
                    4.0,
                    Color::new(0.62, 0.88, 1.0, 0.78),
                )?;
                canvas.draw(&tf, DrawParam::default());

                draw_shadowed_text(
                    canvas,
                    et,
                    [
                        tr.x + etw + 10.0,
                        rect.y + (tab_h - ed.y) * 0.5 - font_px * 0.04,
                    ],
                    Color::WHITE,
                    0.75,
                );

                crate::interaction::register("world:exit", hit_rect);
                new_layouts.push(NavPillLayout {
                    action: NavPillAction::Exit,
                    owner_id: "world:exit".to_string(),
                    label: ec.label.clone(),
                    kind: NavPillStyleKind::Exit,
                    badges: GatewayBadges::default(),
                    rect: hit_rect,
                });
            }

            self.nav_pills = new_layouts;
            self.nav_dock_rect = None;
            return Ok(());
        }

        // ---------------------------------------------------------------------
        // FOLDED-OPEN STATE: Visual 16:9 Room Preview Gallery Tray
        // ---------------------------------------------------------------------
        let t = self.nav_open_anim.clamp(0.0, 1.0);
        let ease = 1.0 - (1.0 - t).powi(3);

        // Soft full-viewport backdrop vignette dimmer when unfolded as an overlay drawer
        if can_collapse {
            let scrim = graphics::Mesh::new_rectangle(
                ctx,
                graphics::DrawMode::fill(),
                viewport,
                Color::new(0.02, 0.03, 0.06, 0.50 * ease),
            )?;
            canvas.draw(&scrim, DrawParam::default());
        }

        let max_cols = nav.card_columns.clamp(1, 6);
        let total_cards = cards.len();
        let row_count = total_cards.div_ceil(max_cols).max(1);
        let cols_per_row = total_cards.div_ceil(row_count).max(1);

        let size_boost = if total_cards <= 2 {
            1.22
        } else if total_cards == 3 {
            1.12
        } else {
            1.0
        };
        let card_gap_x = (viewport_width * 0.009).clamp(12.0, 20.0);
        let card_gap_y = (viewport_height * 0.014).clamp(12.0, 20.0);
        let tray_pad_x = (viewport_width * 0.014).clamp(18.0, 30.0);
        let tray_pad_y = (viewport_height * 0.016).clamp(14.0, 24.0);

        let max_tray_inner_w = (viewport_width * 0.90 - tray_pad_x * 2.0).max(320.0);
        let ideal_card_w = viewport_width * nav.card_width_ratio * size_boost;
        let max_card_w_for_row =
            (max_tray_inner_w - (cols_per_row.saturating_sub(1) as f32) * card_gap_x)
                / cols_per_row as f32;
        let card_w = ideal_card_w.min(max_card_w_for_row).max(140.0);
        let card_h = (card_w * (9.0 / 16.0)).round();

        let header_h = (title_px * 1.9).max(34.0);
        let grid_w =
            cols_per_row as f32 * card_w + (cols_per_row.saturating_sub(1) as f32) * card_gap_x;
        let grid_h =
            row_count as f32 * card_h + (row_count.saturating_sub(1) as f32) * card_gap_y;

        let tray_w = grid_w + tray_pad_x * 2.0;
        let tray_h = header_h + 10.0 + grid_h + tray_pad_y * 2.0;
        let slide_y = (1.0 - ease) * (viewport_height * 0.045);
        let tray_x = offset_x + (viewport_width - tray_w) * 0.5;
        let tray_y = offset_y + viewport_height
            - viewport_height * nav.bottom_margin_ratio
            - tray_h
            + slide_y;
        let tray_rect = graphics::Rect::new(tray_x, tray_y, tray_w, tray_h);
        let tray_radius = nav.dock_corner_radius.clamp(8.0, 24.0);

        crate::ui_draw::draw_soft_shadow(
            ctx,
            canvas,
            tray_rect,
            tray_radius,
            viewport_height * 0.012,
            viewport_height * 0.020,
            0.58 * ease,
        )?;
        let mut tray_glass = crate::ui_draw::GlassStyle::frosted(
            Color::new(0.05, 0.07, 0.13, 0.86),
            Color::new(0.03, 0.04, 0.09, 0.94),
        );
        tray_glass.blur = nav.glass_blur.max(18.0);
        tray_glass.refraction = nav.glass_refraction;
        tray_glass.saturation = nav.glass_saturation;
        tray_glass.opacity = ease.clamp(0.25, 1.0);
        tray_glass.border_color = Color::new(0.95, 0.81, 0.48, 0.52);
        tray_glass.border_width = 1.4;
        crate::ui_draw::draw_glass_panel(
            ctx,
            canvas,
            image_cache,
            glass,
            tray_rect,
            tray_radius,
            &tray_glass,
        )?;

        // Drawer Header Row
        let h_cy = tray_y + tray_pad_y + header_h * 0.5;
        let mut hx = tray_x + tray_pad_x;
        let gold = Color::from(nav.title_color);
        draw_four_point_star(ctx, canvas, [hx + 7.0, h_cy], 7.0, 2.4, gold)?;
        hx += 22.0;

        let hdr_text = graphics::Text::new(
            graphics::TextFragment::new(nav.drawer_header_title.as_str())
                .font(font_name)
                .scale(title_px * 1.05),
        );
        let hdr_dims = hdr_text.measure(ctx)?;
        draw_shadowed_text(
            canvas,
            &hdr_text,
            [hx, h_cy - hdr_dims.y * 0.5 - 1.0],
            gold,
            0.75,
        );
        hx += hdr_dims.x + 12.0;

        let loc_sub = format_location_title(nav, &player.building, &player.location);
        if !loc_sub.is_empty() {
            let sep = graphics::Mesh::new_rectangle(
                ctx,
                graphics::DrawMode::fill(),
                graphics::Rect::new(hx, h_cy - title_px * 0.45, 1.2, title_px * 0.9),
                Color::new(1.0, 1.0, 1.0, 0.22),
            )?;
            canvas.draw(&sep, DrawParam::default());
            hx += 13.0;
            let sub_t = graphics::Text::new(
                graphics::TextFragment::new(loc_sub)
                    .font(font_name)
                    .scale(title_px * 0.90),
            );
            let sub_d = sub_t.measure(ctx)?;
            draw_shadowed_text(
                canvas,
                &sub_t,
                [hx, h_cy - sub_d.y * 0.5 - 1.0],
                Color::new(0.84, 0.82, 0.78, 0.92),
                0.65,
            );
        }

        // Subtle horizontal gold hairline under header
        let hline = graphics::Mesh::new_rectangle(
            ctx,
            graphics::DrawMode::fill(),
            graphics::Rect::new(
                tray_x + tray_pad_x,
                tray_y + tray_pad_y + header_h + 3.0,
                tray_w - tray_pad_x * 2.0,
                1.0,
            ),
            Color::new(0.95, 0.82, 0.50, 0.18),
        )?;
        canvas.draw(&hline, DrawParam::default());

        let mut new_layouts: Vec<NavPillLayout> = Vec::with_capacity(cards.len() + 1);

        // Close / Fold Down button on top-right of drawer header
        if can_collapse {
            let close_label = "Close";
            let ct = graphics::Text::new(
                graphics::TextFragment::new(close_label)
                    .font(font_name)
                    .scale((font_px * 0.86).max(11.5)),
            );
            let cd = ct.measure(ctx)?;
            let btn_h = (header_h * 0.86).max(28.0);
            let btn_w = cd.x + 36.0;
            let btn_x = tray_x + tray_w - tray_pad_x - btn_w;
            let btn_y = h_cy - btn_h * 0.5;
            let close_rect = graphics::Rect::new(btn_x, btn_y, btn_w, btn_h);
            let close_idx = new_layouts.len();
            let close_hovered = self.hovered_nav_pill == Some(close_idx);

            let cfill = graphics::Mesh::new_rounded_rectangle(
                ctx,
                graphics::DrawMode::fill(),
                close_rect,
                btn_h * 0.5,
                if close_hovered {
                    Color::new(0.28, 0.22, 0.13, 0.92)
                } else {
                    Color::new(0.11, 0.14, 0.22, 0.84)
                },
            )?;
            let crim = graphics::Mesh::new_rounded_rectangle(
                ctx,
                graphics::DrawMode::stroke(1.2),
                close_rect,
                btn_h * 0.5,
                if close_hovered {
                    Color::from(nav.pill_hover_border_color)
                } else {
                    Color::new(0.92, 0.82, 0.56, 0.36)
                },
            )?;
            canvas.draw(&cfill, DrawParam::default());
            canvas.draw(&crim, DrawParam::default());

            draw_shadowed_text(
                canvas,
                &ct,
                [btn_x + 13.0, h_cy - cd.y * 0.5 - 0.8],
                if close_hovered { gold } else { Color::WHITE },
                0.65,
            );
            draw_nav_vector_icon(
                ctx,
                canvas,
                NavIconKind::Collapse,
                [btn_x + btn_w - 13.0, h_cy],
                6.5,
                if close_hovered {
                    gold
                } else {
                    Color::new(0.88, 0.86, 0.82, 0.9)
                },
            )?;

            crate::interaction::register("world:nav_drawer", close_rect);
            new_layouts.push(NavPillLayout {
                action: NavPillAction::ToggleDrawer,
                owner_id: "world:nav_drawer".to_string(),
                label: close_label.to_string(),
                kind: NavPillStyleKind::Collapse,
                badges: GatewayBadges::default(),
                rect: close_rect,
            });
        }

        // Draw 16:9 Room Preview Cards Grid
        let grid_top = tray_y + tray_pad_y + header_h + 12.0;
        let card_rad = nav.card_corner_radius.clamp(4.0, 18.0);
        let label_px = (font_px * 0.94).max(12.5);
        let tag_px = (font_px * 0.72).max(10.0);
        let avatar_r = (card_h * 0.115).clamp(11.0, 16.0);

        let mut card_cursor = 0usize;
        for row_idx in 0..row_count {
            let remaining = total_cards - card_cursor;
            let rows_left = row_count - row_idx;
            let this_row_cols = remaining.div_ceil(rows_left);
            let this_row_w = this_row_cols as f32 * card_w
                + (this_row_cols.saturating_sub(1) as f32) * card_gap_x;
            let row_start_x = tray_x + (tray_w - this_row_w) * 0.5;
            let row_y = grid_top + row_idx as f32 * (card_h + card_gap_y);

            for col_idx in 0..this_row_cols {
                let card = &cards[card_cursor];
                card_cursor += 1;

                let cx_card = row_start_x + col_idx as f32 * (card_w + card_gap_x);
                let layout_idx = new_layouts.len();
                let is_hovered = self.hovered_nav_pill == Some(layout_idx);
                let lift = if is_hovered { -5.0 } else { 0.0 };
                let draw_rect = graphics::Rect::new(cx_card, row_y + lift, card_w, card_h);
                let hit_rect = graphics::Rect::new(cx_card, row_y, card_w, card_h);

                crate::ui_draw::draw_soft_shadow(
                    ctx,
                    canvas,
                    draw_rect,
                    card_rad,
                    if is_hovered { 8.0 } else { 5.0 },
                    if is_hovered { 12.0 } else { 7.0 },
                    if is_hovered { 0.56 } else { 0.40 },
                )?;
                if is_hovered {
                    let aura_col = match card.kind {
                        NavPillStyleKind::Exit => Color::new(0.32, 0.80, 1.0, 0.22),
                        NavPillStyleKind::Sleep => Color::new(0.76, 0.56, 1.0, 0.24),
                        _ => Color::new(1.0, 0.80, 0.34, 0.24),
                    };
                    let aura = graphics::Mesh::new_rounded_rectangle(
                        ctx,
                        graphics::DrawMode::fill(),
                        graphics::Rect::new(
                            draw_rect.x - 3.0,
                            draw_rect.y - 3.0,
                            draw_rect.w + 6.0,
                            draw_rect.h + 6.0,
                        ),
                        card_rad + 3.0,
                        aura_col,
                    )?;
                    canvas.draw(&aura, DrawParam::default());
                }

                // Live 16:9 Room Artwork Preview (zooms smoothly on hover!)
                let inset = 2.0;
                let inner_rect = graphics::Rect::new(
                    draw_rect.x + inset,
                    draw_rect.y + inset,
                    draw_rect.w - inset * 2.0,
                    draw_rect.h - inset * 2.0,
                );
                let img_tint = if card.kind == NavPillStyleKind::Locked {
                    Color::new(0.55, 0.52, 0.50, 1.0)
                } else if is_hovered {
                    Color::new(1.08, 1.06, 1.03, 1.0)
                } else {
                    Color::WHITE
                };
                draw_cover_thumbnail(
                    ctx,
                    canvas,
                    image_cache,
                    &card.preview_path,
                    inner_rect,
                    if is_hovered { 1.055 } else { 1.0 },
                    img_tint,
                )?;

                // Special mood glazes inside scissor rect
                let _ = canvas.set_scissor_rect(clamp_scissor(inner_rect));
                if card.kind == NavPillStyleKind::Sleep {
                    let glaze = graphics::Mesh::new_rectangle(
                        ctx,
                        graphics::DrawMode::fill(),
                        inner_rect,
                        Color::new(0.10, 0.06, 0.24, 0.34),
                    )?;
                    canvas.draw(&glaze, DrawParam::default());
                }

                // Smooth 4-band bottom dark vignette for razor-sharp room title contrast
                let grad_h = inner_rect.h * 0.50;
                let grad_top = inner_rect.y + inner_rect.h - grad_h;
                const BANDS: [(f32, f32, f32); 4] = [
                    (0.00, 0.28, 0.18),
                    (0.22, 0.30, 0.42),
                    (0.46, 0.30, 0.68),
                    (0.70, 0.30, 0.90),
                ];
                for (y_start, h_frac, alpha) in BANDS {
                    let band = graphics::Mesh::new_rectangle(
                        ctx,
                        graphics::DrawMode::fill(),
                        graphics::Rect::new(
                            inner_rect.x,
                            grad_top + grad_h * y_start,
                            inner_rect.w,
                            grad_h * h_frac + 1.0,
                        ),
                        Color::new(0.02, 0.03, 0.07, alpha),
                    )?;
                    canvas.draw(&band, DrawParam::default());
                }
                let _ = canvas.set_scissor_rect(viewport_scissor);

                // Top-left route tag pill (Upstairs / Below / Sea Chart / Rest / Locked)
                if let Some(tag_str) = card.tag {
                    let tt = graphics::Text::new(
                        graphics::TextFragment::new(tag_str)
                            .font(font_name)
                            .scale(tag_px),
                    );
                    let td = tt.measure(ctx)?;
                    let icon_sp = tag_px * 1.15;
                    let tw = td.x + icon_sp + 14.0;
                    let th = (td.y + 6.0).max(18.0);
                    let tx = draw_rect.x + 8.0;
                    let ty = draw_rect.y + 8.0;
                    let (tbg, tcol) = match card.kind {
                        NavPillStyleKind::Exit => (
                            Color::new(0.04, 0.18, 0.30, 0.88),
                            Color::new(0.64, 0.90, 1.0, 1.0),
                        ),
                        NavPillStyleKind::Sleep => (
                            Color::new(0.16, 0.10, 0.32, 0.88),
                            Color::new(0.90, 0.80, 1.0, 1.0),
                        ),
                        NavPillStyleKind::Locked => (
                            Color::new(0.20, 0.12, 0.08, 0.90),
                            Color::new(0.96, 0.72, 0.44, 1.0),
                        ),
                        _ => (
                            Color::new(0.05, 0.07, 0.13, 0.84),
                            Color::from(nav.title_color),
                        ),
                    };
                    let tag_rect = graphics::Rect::new(tx, ty, tw, th);
                    let tmesh = graphics::Mesh::new_rounded_rectangle(
                        ctx,
                        graphics::DrawMode::fill(),
                        tag_rect,
                        th * 0.5,
                        tbg,
                    )?;
                    let trim = graphics::Mesh::new_rounded_rectangle(
                        ctx,
                        graphics::DrawMode::stroke(1.0),
                        tag_rect,
                        th * 0.5,
                        Color::new(tcol.r, tcol.g, tcol.b, 0.45),
                    )?;
                    canvas.draw(&tmesh, DrawParam::default());
                    canvas.draw(&trim, DrawParam::default());
                    draw_nav_vector_icon(
                        ctx,
                        canvas,
                        card.icon,
                        [tx + 7.0 + tag_px * 0.38, ty + th * 0.5],
                        tag_px * 0.44,
                        tcol,
                    )?;
                    draw_shadowed_text(
                        canvas,
                        &tt,
                        [tx + 7.0 + icon_sp, ty + (th - td.y) * 0.5 - 0.6],
                        tcol,
                        0.7,
                    );
                }

                // Top-right Quest Ribbon & Character Portrait Medallions
                let mut rx = draw_rect.x + draw_rect.w - 8.0;
                let ry = draw_rect.y + 8.0 + avatar_r;
                for (cid, initial, c_col) in card.badges.characters.iter().rev() {
                    let acx = rx - avatar_r;
                    Self::draw_character_badge_avatar(
                        ctx,
                        canvas,
                        image_cache,
                        font_name,
                        (cid, *initial, *c_col),
                        [acx, ry],
                        avatar_r,
                    )?;
                    rx -= avatar_r * 2.0 + 4.5;
                }
                if card.badges.has_quest {
                    let qt = graphics::Text::new(
                        graphics::TextFragment::new("QUEST")
                            .font(font_name)
                            .scale((tag_px * 0.94).max(9.5)),
                    );
                    let qd = qt.measure(ctx)?;
                    let qw = qd.x + 22.0;
                    let qh = (avatar_r * 1.65).max(qd.y + 6.0);
                    let qrect = graphics::Rect::new(rx - qw, ry - qh * 0.5, qw, qh);
                    let qcol = Color::from(nav.quest_badge_color);
                    let qbg = graphics::Mesh::new_rounded_rectangle(
                        ctx,
                        graphics::DrawMode::fill(),
                        qrect,
                        qh * 0.5,
                        qcol,
                    )?;
                    let qrim = graphics::Mesh::new_rounded_rectangle(
                        ctx,
                        graphics::DrawMode::stroke(1.2),
                        qrect,
                        qh * 0.5,
                        Color::WHITE,
                    )?;
                    canvas.draw(&qbg, DrawParam::default());
                    canvas.draw(&qrim, DrawParam::default());
                    draw_four_point_star(
                        ctx,
                        canvas,
                        [qrect.x + 9.0, ry],
                        4.8,
                        1.7,
                        Color::new(0.14, 0.08, 0.02, 0.96),
                    )?;
                    canvas.draw(
                        &qt,
                        DrawParam::default()
                            .dest([qrect.x + 16.0, ry - qd.y * 0.5 - 0.5])
                            .color(Color::new(0.12, 0.06, 0.01, 1.0)),
                    );
                }

                // Bottom-left Room Title inside card
                let max_label_w = card_w - 22.0;
                let mut disp_label = card.label.clone();
                let mut lt = graphics::Text::new(
                    graphics::TextFragment::new(disp_label.as_str())
                        .font(font_name)
                        .scale(label_px),
                );
                let mut ld = lt.measure(ctx)?;
                if ld.x > max_label_w {
                    while disp_label.chars().count() > 4 {
                        disp_label.pop();
                        let cand = format!("{}…", disp_label.trim_end());
                        let ct = graphics::Text::new(
                            graphics::TextFragment::new(cand)
                                .font(font_name)
                                .scale(label_px),
                        );
                        let cd = ct.measure(ctx)?;
                        if cd.x <= max_label_w {
                            lt = ct;
                            ld = cd;
                            break;
                        }
                    }
                }
                let title_col = if is_hovered {
                    Color::new(1.0, 0.92, 0.68, 1.0)
                } else {
                    Color::from(nav.text_color)
                };
                draw_shadowed_text(
                    canvas,
                    &lt,
                    [draw_rect.x + 11.0, draw_rect.y + draw_rect.h - ld.y - 9.0],
                    title_col,
                    0.90,
                );

                // Crisp Outer Card Frame (antique gold / azure / violet, gleaming sunlit gold on hover)
                let (frame_col, frame_w) = if is_hovered {
                    (
                        match card.kind {
                            NavPillStyleKind::Exit => Color::new(0.58, 0.92, 1.0, 0.98),
                            NavPillStyleKind::Sleep => Color::new(0.90, 0.78, 1.0, 0.98),
                            _ => Color::new(1.0, 0.86, 0.46, 0.98),
                        },
                        2.4,
                    )
                } else {
                    (
                        match card.kind {
                            NavPillStyleKind::Exit => Color::new(0.46, 0.80, 0.98, 0.56),
                            NavPillStyleKind::Sleep => Color::new(0.80, 0.66, 0.98, 0.56),
                            NavPillStyleKind::Locked => Color::new(0.68, 0.54, 0.40, 0.45),
                            _ => Color::new(0.94, 0.80, 0.48, 0.42),
                        },
                        1.4,
                    )
                };
                let frame = graphics::Mesh::new_rounded_rectangle(
                    ctx,
                    graphics::DrawMode::stroke(frame_w),
                    draw_rect,
                    card_rad,
                    frame_col,
                )?;
                canvas.draw(&frame, DrawParam::default());

                crate::interaction::register(card.owner_id.clone(), hit_rect);
                new_layouts.push(NavPillLayout {
                    action: card.action,
                    owner_id: card.owner_id.clone(),
                    label: card.label.clone(),
                    kind: card.kind,
                    badges: card.badges.clone(),
                    rect: hit_rect,
                });
            }
        }

        self.nav_pills = new_layouts;
        self.nav_dock_rect = Some(tray_rect);
        Ok(())
    }

    fn draw_character_badge_avatar(
        ctx: &mut Context,
        canvas: &mut graphics::Canvas,
        image_cache: &mut ImageCache,
        font_name: &str,
        character: (&str, char, [f32; 4]),
        center: [f32; 2],
        radius: f32,
    ) -> GameResult {
        let (cid, initial, c_col) = character;
        let [cx, cy] = center;
        let base_c = Color::from(c_col);
        let dark_c = Color::new(base_c.r * 0.65, base_c.g * 0.65, base_c.b * 0.65, 0.96);

        let shadow = graphics::Mesh::new_circle(
            ctx,
            graphics::DrawMode::fill(),
            [cx, cy + 1.2],
            radius + 1.5,
            0.35,
            Color::new(0.0, 0.0, 0.0, 0.55),
        )?;
        let bg = graphics::Mesh::new_circle(
            ctx,
            graphics::DrawMode::fill(),
            [cx, cy],
            radius,
            0.35,
            dark_c,
        )?;
        canvas.draw(&shadow, DrawParam::default());
        canvas.draw(&bg, DrawParam::default());

        let small_icon_path = crate::game_config::asset(
            &crate::game_config::get()
                .presentation
                .assets
                .phone_small_icon_template,
            cid,
        );
        let mut drew_portrait = false;
        if crate::paths::game_path(&small_icon_path).is_file() {
            if let Ok(img) = check_image_cache(image_cache, ctx, &small_icon_path).cloned() {
                let d = (radius * 1.82).max(4.0);
                let sx = d / img.width().max(1) as f32;
                let sy = d / img.height().max(1) as f32;
                let s = sx.min(sy);
                let dw = img.width() as f32 * s;
                let dh = img.height() as f32 * s;
                canvas.draw(
                    &img,
                    DrawParam::default()
                        .dest([cx - dw * 0.5, cy - dh * 0.5])
                        .scale([s, s]),
                );
                drew_portrait = true;
            }
        }
        if !drew_portrait {
            let it = graphics::Text::new(
                graphics::TextFragment::new(initial.to_string())
                    .font(font_name)
                    .scale((radius * 1.25).max(9.5)),
            );
            if let Ok(idims) = it.measure(ctx) {
                draw_shadowed_text(
                    canvas,
                    &it,
                    [cx - idims.x * 0.5, cy - idims.y * 0.5 - radius * 0.05],
                    Color::WHITE,
                    0.8,
                );
            }
        }

        let rim = graphics::Mesh::new_circle(
            ctx,
            graphics::DrawMode::stroke(1.5),
            [cx, cy],
            radius,
            0.35,
            Color::new(
                (base_c.r * 1.25).min(1.0),
                (base_c.g * 1.25).min(1.0),
                (base_c.b * 1.25).min(1.0),
                0.98,
            ),
        )?;
        canvas.draw(&rim, DrawParam::default());
        Ok(())
    }

    // Add this helper method to handle character position updates
    // Screen-space rect of the exit button (matches the draw), or None when this location has no
    // exit. Used both to register the interaction owner and to hit-test clicks.
    fn exit_rect(&self, ctx: &Context) -> Option<graphics::Rect> {
        if !self.current_location.exit {
            return None;
        }
        let window_size = ctx.gfx.window().inner_size();
        let (viewport_width, viewport_height, offset_x, offset_y) =
            self.get_scaled_dimensions(window_size.width as f32, window_size.height as f32);
        Some(graphics::Rect::new(
            offset_x
                + (viewport_width
                    - crate::game_config::get()
                        .presentation
                        .world_menu
                        .exit_button_width)
                    / 2.0,
            offset_y + viewport_height
                - crate::game_config::get()
                    .presentation
                    .world_menu
                    .menu_height
                + 20.0,
            crate::game_config::get()
                .presentation
                .world_menu
                .exit_button_width,
            crate::game_config::get()
                .presentation
                .world_menu
                .exit_button_height,
        ))
    }

    // Pixel-accurate gateway hit. Location artwork is authored at background resolution, while
    // shared arrow artwork is transformed into the gateway's configured rectangle and rotated
    // around its center. Falls back to the corresponding rectangle while a mask is loading.
    fn gateway_hit(&self, index: usize, gateway: &GateWay, u: f32, v: f32) -> bool {
        let mask = self
            .gateway_hover_paths
            .get(index)
            .and_then(|path| alpha_mask(path));
        match gateway.visual.arrow_rotation_degrees() {
            Some(rotation) => {
                if gateway.position.width <= 0.0 || gateway.position.height <= 0.0 {
                    return false;
                }
                match mask {
                    Some(mask) => {
                        let point =
                            arrow_image_point(&gateway.position, rotation, mask.size(), u, v);
                        mask.opaque_at(point.0, point.1)
                    }
                    None => {
                        let (local_x, local_y) =
                            inverse_rotated_point(&gateway.position, rotation, u, v);
                        local_x.abs() <= gateway.position.width * 0.5
                            && local_y.abs() <= gateway.position.height * 0.5
                    }
                }
            }
            None => match mask {
                Some(mask) => mask.opaque_at(u, v),
                None => position_contains(&gateway.position, u, v),
            },
        }
    }

    // Screen-space transform of the background: (scale_x, scale_y, offset_x, offset_y). The
    // one definition of the mapping that hit-tests and dev tools share with draw.
    fn background_transform(&self, ctx: &Context) -> (f32, f32, f32, f32) {
        let window_size = ctx.gfx.window().inner_size();
        let (viewport_width, viewport_height, offset_x, offset_y) =
            self.get_scaled_dimensions(window_size.width as f32, window_size.height as f32);
        (
            viewport_width / self.background_width,
            viewport_height / self.background_height,
            offset_x,
            offset_y,
        )
    }

    // Gateway index under a screen point, using the same game-space→screen mapping as draw/hover.
    fn gateway_index_at(&self, ctx: &Context, x: f32, y: f32) -> Option<usize> {
        let (scale_x, scale_y, offset_x, offset_y) = self.background_transform(ctx);
        let u = (x - offset_x) / scale_x - self.offsets.0;
        let v = (y - offset_y) / scale_y - self.offsets.1;
        let gateways = self.current_location.gateways.as_ref()?;
        for (i, gateway) in gateways.iter().enumerate() {
            if self.gateway_hit(i, gateway, u, v) {
                return Some(i);
            }
        }
        None
    }

    // Pixel-accurate character hit: the point must land on an opaque pixel of one of the
    // character's displayed sprites, laid out exactly as draw lays them out. Falls back to the
    // configured position box while any sprite's mask is still loading, or when there is no
    // sprite to sample (spriteless interaction triggers stay box-clickable).
    fn character_hit(&self, character: &Character, u: f32, v: f32) -> bool {
        let mut missing_mask = false;
        let layouts =
            character_sprite_layouts(character, self.art, &mut |path| match alpha_mask(path) {
                Some(mask) => Some(mask.size()),
                None => {
                    missing_mask = true;
                    None
                }
            });
        if missing_mask || layouts.is_empty() {
            return position_contains(&character.position, u, v);
        }
        layouts.iter().any(|layout| {
            alpha_mask(&layout.path).is_some_and(|mask| {
                mask.opaque_at(
                    (u - layout.dest_x) / layout.scale_x,
                    (v - layout.dest_y) / layout.scale_y,
                )
            })
        })
    }

    // Character hit regions are foreground interaction owners. Character draw positions do not
    // use the pannable gateway offsets, so this mapping deliberately matches the character draw.
    fn character_name_at(&self, ctx: &Context, x: f32, y: f32) -> Option<String> {
        let (scale_x, scale_y, offset_x, offset_y) = self.background_transform(ctx);
        let adjusted_x = (x - offset_x) / scale_x;
        let adjusted_y = (y - offset_y) / scale_y;

        self.current_location
            .characters
            .as_ref()
            .and_then(|characters| {
                characters
                    .iter()
                    .find(|character| self.character_hit(character, adjusted_x, adjusted_y))
                    .map(|character| character.character_activation.character.clone())
            })
    }

    fn frac_to_bg(&self, position: &Position) -> Position {
        Position {
            x: position.x * self.background_width,
            y: position.y * self.background_height,
            width: position.width * self.background_width,
            height: position.height * self.background_height,
        }
    }

    fn dev_selected_slot_name(&self) -> Option<&str> {
        self.dev_selected_slot
            .and_then(|index| self.dev_slot_names.get(index))
            .map(String::as_str)
    }

    // Replace the room's characters with the dev preview character standing on the selected
    // stage slot, so slot edits are judged against a real sprite.
    fn refresh_dev_preview(&mut self, time: u8) {
        let Some(slot_name) = self.dev_selected_slot_name().map(str::to_string) else {
            return;
        };
        let Some(slot) = crate::stage_positions::get(&slot_name) else {
            return;
        };
        let character = self
            .dev_characters
            .get(self.dev_character_index)
            .cloned()
            .unwrap_or_else(|| {
                crate::game_config::get()
                    .world_rules
                    .dev_preview_character
                    .clone()
            });
        let outfit = self
            .dev_outfits
            .get(self.dev_outfit_index)
            .cloned()
            .unwrap_or_else(|| "default".to_string());
        self.current_location.characters = Some(vec![Character {
            character_activation: CharacterActivation {
                character: character.clone(),
                displayed_characters: vec![(character, outfit)],
                time,
                days: None,
                position: Some(slot_name),
            },
            position: self.frac_to_bg(&slot),
        }]);
        self.dirty = true;
    }

    fn update_position(&mut self, dx: f32, dy: f32, width: f32, height: f32) {
        if self.dev_mode {
            if let Some(gateway_index) = self.selected_gateway_index {
                if let Some(gateways) = &mut self.current_location.gateways {
                    if let Some(gateway) = gateways.get_mut(gateway_index) {
                        gateway.position.x += dx;
                        gateway.position.y += dy;
                        // Clamp so held resize keys can't collapse the rectangle into a
                        // negative-size state (invisible hitbox, mirrored arrow art).
                        gateway.position.width = (gateway.position.width + width).max(1.0);
                        gateway.position.height = (gateway.position.height + height).max(1.0);
                    }
                }
            } else if let Some(slot_name) = self.dev_selected_slot_name().map(str::to_string) {
                let background_width = self.background_width;
                let background_height = self.background_height;
                if let Some(character) = self
                    .current_location
                    .characters
                    .as_mut()
                    .and_then(|characters| characters.first_mut())
                {
                    character.position.x += dx;
                    character.position.y += dy;
                    character.position.width = (character.position.width + width).max(1.0);
                    character.position.height = (character.position.height + height).max(1.0);
                    crate::stage_positions::update(
                        &slot_name,
                        &Position {
                            x: character.position.x / background_width,
                            y: character.position.y / background_height,
                            width: character.position.width / background_width,
                            height: character.position.height / background_height,
                        },
                    );
                    self.update_character_position = Some(character.position.clone());
                }
            }
        }
    }

    fn add_dev_arrow(&mut self, ctx: &mut Context) -> GameResult {
        let existing_gateways = self.current_location.gateways.as_deref().unwrap_or(&[]);
        let mut suffix = 1;
        let id = loop {
            let candidate = format!("arrow_gateway_{}", suffix);
            if !existing_gateways
                .iter()
                .any(|gateway| gateway.gateway_id() == candidate)
            {
                break candidate;
            }
            suffix += 1;
        };

        let (scale_x, scale_y, offset_x, offset_y) = self.background_transform(ctx);
        let mouse = ctx.mouse.position();
        let center_x = (mouse.x - offset_x) / scale_x - self.offsets.0;
        let center_y = (mouse.y - offset_y) / scale_y - self.offsets.1;
        let x = (center_x - DEV_ARROW_SIZE * 0.5)
            .clamp(0.0, (self.background_width - DEV_ARROW_SIZE).max(0.0));
        let y = (center_y - DEV_ARROW_SIZE * 0.5)
            .clamp(0.0, (self.background_height - DEV_ARROW_SIZE).max(0.0));

        // Load through the cache's sync path so the arrow's alpha mask is stored and the new
        // gateway gets pixel-accurate hit-testing immediately, not only after a reload.
        let image = ImageCache::load_sync(ctx, ARROW_GATEWAY_IMAGE_PATH)?;
        let gateway = GateWay {
            id: Some(id.clone()),
            label: None,
            // A newly-authored gateway safely loops to the current location until its real
            // destination is filled in inside gateways_config.json.
            leading_to_location: self.current_location.name.clone(),
            leading_to_building: None,
            position: Position {
                x,
                y,
                width: DEV_ARROW_SIZE,
                height: DEV_ARROW_SIZE,
            },
            visual: GatewayVisual::Arrow {
                rotation_degrees: 0.0,
            },
            exit_building: String::new(),
        };
        let gateways = self.current_location.gateways.get_or_insert_with(Vec::new);
        gateways.push(gateway);
        self.gateway_hover_images.push((image, false));
        self.gateway_hover_paths
            .push(ARROW_GATEWAY_IMAGE_PATH.to_string());
        self.selected_gateway_index = Some(gateways.len() - 1);
        self.dev_selected_slot = None;
        self.dirty = true;
        log::info!(
            "Created arrow gateway '{}'; set leading_to_location in the location's gateways_config.json",
            id
        );
        Ok(())
    }

    fn rotate_selected_arrow(&mut self, delta_degrees: f32) {
        let Some(index) = self.selected_gateway_index else {
            return;
        };
        let Some(gateway) = self
            .current_location
            .gateways
            .as_mut()
            .and_then(|gateways| gateways.get_mut(index))
        else {
            return;
        };
        if let GatewayVisual::Arrow { rotation_degrees } = &mut gateway.visual {
            *rotation_degrees = (*rotation_degrees + delta_degrees).rem_euclid(360.0);
            self.dirty = true;
        }
    }

    fn delete_selected_arrow(&mut self) {
        let Some(index) = self.selected_gateway_index else {
            return;
        };
        let Some(gateways) = self.current_location.gateways.as_mut() else {
            return;
        };
        let Some(gateway) = gateways.get(index) else {
            return;
        };
        if gateway.visual.is_location_art() {
            log::info!(
                "Not deleting '{}': location-art gateways are re-discovered from their asset on reload; remove the artwork file instead",
                gateway.gateway_id()
            );
            return;
        }
        let removed = gateways.remove(index);
        // Hover images and paths are index-aligned with the gateway list; remove in lockstep.
        if index < self.gateway_hover_images.len() {
            self.gateway_hover_images.remove(index);
        }
        if index < self.gateway_hover_paths.len() {
            self.gateway_hover_paths.remove(index);
        }
        self.selected_gateway_index = None;
        self.dirty = true;
        log::info!(
            "Deleted arrow gateway '{}' (Ctrl+S to persist)",
            removed.gateway_id()
        );
    }

    fn save_positions(&self, player: &mut Player, sync_arrows_to_other_time: bool) {
        if self.dev_mode {
            if let Some(gateways) = &self.current_location.gateways {
                write_gateways(
                    &player.building,
                    &self.current_location.name,
                    player.time,
                    gateways,
                );
                if sync_arrows_to_other_time {
                    crate::locations::sync_arrow_gateways_to_other_time(
                        &player.building,
                        &self.current_location.name,
                        player.time,
                        gateways,
                    );
                }
            }
            crate::stage_positions::save_to_disk();
        }
    }
}

// Characters selectable as dev preview: everyone from the config whose sprite folder exists.
fn dev_character_list() -> Vec<String> {
    crate::game_config::get()
        .characters
        .characters
        .iter()
        .map(|character| character.id.to_lowercase())
        .filter(|id| crate::paths::game_path("characters").join(id).is_dir())
        .collect()
}

// Outfits available for a preview character: the day .webp sprites in its folder.
fn scan_outfits(character: &str) -> Vec<String> {
    let mut outfits: Vec<String> =
        std::fs::read_dir(crate::paths::game_path("characters").join(character.to_lowercase()))
            .map(|entries| {
                entries
                    .flatten()
                    .filter_map(|entry| {
                        let name = entry.file_name().to_str()?.to_string();
                        let outfit = name.strip_suffix(".webp")?;
                        if outfit.ends_with("_night") {
                            return None;
                        }
                        Some(outfit.to_string())
                    })
                    .collect()
            })
            .unwrap_or_default();
    outfits.sort();
    if outfits.is_empty() {
        outfits.push("default".to_string());
    }
    // Lead with the default outfit so cycling starts from the everyday look.
    if let Some(index) = outfits.iter().position(|outfit| outfit == "default") {
        outfits.swap(0, index);
    }
    outfits
}

impl GameState for WorldState {
    fn update(&mut self, ctx: &mut Context, player: &mut Player) -> GameResult {
        self.sleep = false;

        self.should_reload_world = false;

        if self.use_nav_bar() {
            let target = if self.nav_collapsed { 0.0 } else { 1.0 };
            if (self.nav_open_anim - target).abs() > 0.005 {
                let dt = ctx.time.delta().as_secs_f32().min(0.05);
                let step = dt * 9.5;
                if self.nav_open_anim < target {
                    self.nav_open_anim = (self.nav_open_anim + step).min(target);
                } else {
                    self.nav_open_anim = (self.nav_open_anim - step).max(target);
                }
                self.dirty = true;
            } else {
                self.nav_open_anim = target;
            }
        }

        use ggez::input::keyboard::KeyCode;

        if player.building == crate::game_config::get().world_rules.world_building {
            if (ctx.keyboard.is_key_pressed(KeyCode::W) && !self.dev_mode
                || ctx.keyboard.is_key_pressed(KeyCode::W)
                    && self.dev_mode
                    && ctx.keyboard.is_key_pressed(KeyCode::LControl))
                && self.offsets.1 <= -20.0
            {
                self.offsets.1 += 20.0;
                self.dirty = true;
            }
            if (ctx.keyboard.is_key_pressed(KeyCode::S) && !self.dev_mode
                || ctx.keyboard.is_key_pressed(KeyCode::S)
                    && self.dev_mode
                    && ctx.keyboard.is_key_pressed(KeyCode::LControl))
                && self.offsets.1 >= -2240.0
            {
                self.offsets.1 -= 20.0;
                self.dirty = true;
            }
            if (ctx.keyboard.is_key_pressed(KeyCode::A) && !self.dev_mode
                || ctx.keyboard.is_key_pressed(KeyCode::A)
                    && self.dev_mode
                    && ctx.keyboard.is_key_pressed(KeyCode::LControl))
                && self.offsets.0 <= -20.0
            {
                self.offsets.0 += 20.0;
                self.dirty = true;
            }
            if (ctx.keyboard.is_key_pressed(KeyCode::D) && !self.dev_mode
                || ctx.keyboard.is_key_pressed(KeyCode::D)
                    && self.dev_mode
                    && ctx.keyboard.is_key_pressed(KeyCode::LControl))
                && self.offsets.0 >= -3990.0
            {
                self.offsets.0 -= 20.0;
                self.dirty = true;
            }
        }

        // Add keyboard movement in dev mode
        if self.dev_mode {
            let move_speed = crate::game_config::get().tuning.world_move_speed;

            if ctx.keyboard.is_key_pressed(KeyCode::Escape) {
                self.dev_mode = false;
                // Restore the room's real activations instead of the dev preview character.
                if !player.dev_mode {
                    self.should_reload_world = true;
                }
            }

            if ctx.keyboard.is_key_pressed(KeyCode::Left) {
                self.update_position(-move_speed, 0.0, 0.0, 0.0);
            }
            if ctx.keyboard.is_key_pressed(KeyCode::Right) {
                self.update_position(move_speed, 0.0, 0.0, 0.0);
            }
            if ctx.keyboard.is_key_pressed(KeyCode::Up) {
                self.update_position(0.0, -move_speed, 0.0, 0.0);
            }
            if ctx.keyboard.is_key_pressed(KeyCode::Down) {
                self.update_position(0.0, move_speed, 0.0, 0.0);
            }
            if ctx.keyboard.is_key_pressed(KeyCode::W) {
                self.update_position(0.0, 0.0, 0.0, move_speed);
            }
            if ctx.keyboard.is_key_pressed(KeyCode::S)
                && !ctx.keyboard.is_key_pressed(KeyCode::LControl)
                && !ctx.keyboard.is_key_pressed(KeyCode::RControl)
            {
                self.update_position(0.0, 0.0, 0.0, -move_speed);
            }
            // A/D adjust width only (arrows move, W/S adjust height) so the rectangle's
            // origin stays put while resizing.
            if ctx.keyboard.is_key_pressed(KeyCode::A) {
                self.update_position(0.0, 0.0, -move_speed, 0.0);
            }
            if ctx.keyboard.is_key_pressed(KeyCode::D) {
                self.update_position(0.0, 0.0, move_speed, 0.0);
            }

            if ctx.keyboard.is_key_pressed(KeyCode::S)
                && (ctx.keyboard.is_key_pressed(KeyCode::LControl)
                    || ctx.keyboard.is_key_pressed(KeyCode::RControl))
            {
                // With Shift also held, mirror the arrow gateways into the other time-of-day's
                // config so shared cues (stairs, doors without art) aren't authored twice.
                let sync_arrows = ctx.keyboard.is_key_pressed(KeyCode::LShift)
                    || ctx.keyboard.is_key_pressed(KeyCode::RShift);
                self.save_positions(player, sync_arrows);
            }
        }

        if ctx.keyboard.is_key_pressed(KeyCode::D)
            && ctx.keyboard.is_key_pressed(KeyCode::LControl)
            && !self.dev_mode
        {
            self.dev_mode = true;
            self.refresh_dev_preview(player.time);
        }
        if ctx.keyboard.is_key_pressed(KeyCode::D)
            && ctx.keyboard.is_key_pressed(KeyCode::RControl)
            && self.dev_mode
        {
            self.dev_mode = false;
            if !player.dev_mode {
                self.should_reload_world = true;
            }
        }

        // The hover glow pulses on a time uniform, so keep redrawing while one is visible.
        if self.gateway_hover_images.iter().any(|(_, hover)| *hover) {
            self.dirty = true;
        }

        Ok(())
    }

    fn draw(
        &mut self,
        ctx: &mut Context,
        canvas: &mut graphics::Canvas,
        image_cache: &mut ImageCache,
        player: &mut Player,
        shaders: &Shaders,
    ) -> GameResult {
        self.dirty = false;

        let window_size = ctx.gfx.window().inner_size();
        let window_width = window_size.width as f32;
        let window_height = window_size.height as f32;

        // Calculate viewport dimensions and offsets
        let (viewport_width, viewport_height, offset_x, offset_y) =
            self.get_scaled_dimensions(window_width, window_height);

        // Draw background scaled to viewport (viewport dims are reused below, so this site
        // derives the scales directly instead of calling background_transform).
        let scale_x = viewport_width / self.background_width;
        let scale_y = viewport_height / self.background_height;

        // Register gateway owners in screen space so real clicks and dev-api clicks resolve to
        // the same gateway (the click handler hit-tests these coords, not stored hover state).
        // With pixel-accurate hits the box center can sit on transparent background, so when a
        // mask exists the synthesized click point is the art's anchor pixel instead.
        let nav_bar_active = self.use_nav_bar();
        if !nav_bar_active {
            if let Some(gateways) = &self.current_location.gateways {
                for (i, gateway) in gateways.iter().enumerate() {
                    let pos = &gateway.position;
                    let id = format!("gateway:{}", gateway.gateway_id());
                    let bounds = gateway
                        .visual
                        .arrow_rotation_degrees()
                        .map(|rotation| rotated_position_bounds(pos, rotation))
                        .unwrap_or_else(|| pos.clone());
                    let rect = graphics::Rect::new(
                        offset_x + (bounds.x + self.offsets.0) * scale_x,
                        offset_y + (bounds.y + self.offsets.1) * scale_y,
                        bounds.width * scale_x,
                        bounds.height * scale_y,
                    );
                    match self
                        .gateway_hover_paths
                        .get(i)
                        .and_then(|path| alpha_mask(path))
                    {
                        Some(mask) => {
                            let (ax, ay) = mask.anchor();
                            let (click_x, click_y) =
                                if let Some(rotation) = gateway.visual.arrow_rotation_degrees() {
                                    arrow_world_point(pos, rotation, mask.size(), (ax, ay))
                                } else {
                                    (ax, ay)
                                };
                            crate::interaction::register_with_click_point(
                                id,
                                rect,
                                (
                                    offset_x + (click_x + self.offsets.0) * scale_x,
                                    offset_y + (click_y + self.offsets.1) * scale_y,
                                ),
                            );
                        }
                        None => crate::interaction::register(id, rect),
                    }
                }
            }
        }
        // Registered after gateways because later owners win hit-testing, matching the visual
        // draw order where characters appear in front of the location and gateway artwork.
        // As with gateways, synthesized clicks aim at an opaque sprite pixel when masks exist.
        let art = self.art;
        if let Some(characters) = &self.current_location.characters {
            for character in characters {
                let pos = &character.position;
                let id = format!("character:{}", character.character_activation.character);
                let rect = graphics::Rect::new(
                    offset_x + pos.x * scale_x,
                    offset_y + pos.y * scale_y,
                    pos.width * scale_x,
                    pos.height * scale_y,
                );
                let layouts = character_sprite_layouts(character, art, &mut |path| {
                    alpha_mask(path).map(|mask| mask.size())
                });
                let click_point = layouts.first().and_then(|layout| {
                    alpha_mask(&layout.path).map(|mask| {
                        let (ax, ay) = mask.anchor();
                        (
                            offset_x + (layout.dest_x + ax * layout.scale_x) * scale_x,
                            offset_y + (layout.dest_y + ay * layout.scale_y) * scale_y,
                        )
                    })
                });
                match click_point {
                    Some(point) => crate::interaction::register_with_click_point(id, rect, point),
                    None => crate::interaction::register(id, rect),
                }
            }
        }
        if !nav_bar_active {
            if let Some(rect) = self.exit_rect(ctx) {
                crate::interaction::register("world:exit", rect);
            }
        }

        // Draw gateway hover images (spatial gateways mode or dev mode only).
        if !nav_bar_active {
            if let Some(gateways) = &self.current_location.gateways {
                // Rebuilt per frame: the glow pulses on the time uniform, and ggez 0.9.3's
                // ShaderParams::set_uniforms binds the whole arena, so fresh params per
                // draw are the established safe pattern (see draw_blurred_panel).
                let glow_params = if self.gateway_hover_images.iter().any(|(_, hover)| *hover) {
                    let uniforms = GlowUniforms {
                        time: ctx.time.time_since_start().as_secs_f32(),
                    };
                    Some(graphics::ShaderParamsBuilder::new(&uniforms).build(ctx))
                } else {
                    None
                };
                for (i, (hover_image, is_hovering)) in self.gateway_hover_images.iter().enumerate() {
                    let Some(gateway) = gateways.get(i) else {
                        continue;
                    };
                    if let Some(rotation) = gateway.visual.arrow_rotation_degrees() {
                        let pos = &gateway.position;
                        let draw_param = DrawParam::default()
                            .dest([
                                offset_x + (pos.x + pos.width * 0.5 + self.offsets.0) * scale_x,
                                offset_y + (pos.y + pos.height * 0.5 + self.offsets.1) * scale_y,
                            ])
                            .offset([0.5, 0.5])
                            .rotation(rotation.to_radians())
                            .scale([
                                pos.width * scale_x / hover_image.width() as f32,
                                pos.height * scale_y / hover_image.height() as f32,
                            ])
                            .color(Color::WHITE);
                        draw_image_with_outer_glow(
                            ctx,
                            canvas,
                            image_cache,
                            &OuterGlow {
                                shader: &self.glow_shader,
                                params: glow_params.as_ref(),
                            },
                            hover_image,
                            draw_param,
                            *is_hovering,
                        )?;
                    } else if *is_hovering {
                        draw_image_with_outer_glow(
                            ctx,
                            canvas,
                            image_cache,
                            &OuterGlow {
                                shader: &self.glow_shader,
                                params: glow_params.as_ref(),
                            },
                            hover_image,
                            DrawParam::default()
                                .scale([scale_x, scale_y])
                                .dest([
                                    offset_x + self.offsets.0 * scale_x,
                                    offset_y + self.offsets.1 * scale_y,
                                ])
                                .color(Color::WHITE),
                            true,
                        )?;
                    }
                }
            }
        }

        // When the shader-glass navigation bar is active, render the room background and
        // characters into a window-sized offscreen target so glass surfaces refract and frost-blur
        // the real scene (including character silhouettes) directly behind them.
        let mut nav_scene_capture = if nav_bar_active {
            let target = image_cache.acquire_render_target(
                ctx,
                window_size.width.max(1),
                window_size.height.max(1),
            );
            let mut sc = graphics::Canvas::from_image(
                ctx,
                target.clone(),
                Some(Color::new(0.0, 0.0, 0.0, 0.0)),
            );
            let bg_path = crate::dialogue::location_background_path(
                &self.current_location.name,
                &player.building,
                player.time,
                &player.day_background_overrides,
            );
            if let Ok(bg_img) = check_image_cache(image_cache, ctx, &bg_path).cloned() {
                sc.draw(
                    &bg_img,
                    DrawParam::default()
                        .scale([
                            viewport_width / bg_img.width() as f32,
                            viewport_height / bg_img.height() as f32,
                        ])
                        .dest([
                            offset_x + self.offsets.0 * scale_x,
                            offset_y + self.offsets.1 * scale_y,
                        ]),
                );
            } else if let Ok(fill) = graphics::Mesh::new_rectangle(
                ctx,
                graphics::DrawMode::fill(),
                graphics::Rect::new(offset_x, offset_y, viewport_width, viewport_height),
                Color::new(0.05, 0.06, 0.10, 1.0),
            ) {
                sc.draw(&fill, DrawParam::default());
            }
            Some((target, sc))
        } else {
            None
        };

        // Draw character images. Layout comes from character_sprite_layouts — the same function
        // the pixel hit-test samples through — so hover/click regions match the drawn sprites.
        // Sprites are composited against the location: a soft contact shadow grounds each one,
        // and character_blend.wgsl pulls their shadow tones toward the background's ambient
        // color (B in dev mode toggles both off for A/B comparison).
        if let Some(characters) = &self.current_location.characters {
            let char_canvas: &mut graphics::Canvas = match &mut nav_scene_capture {
                Some((_, sc)) => sc,
                None => canvas,
            };
            let blend = &crate::game_config::get().tuning.character_blend;
            let blend_shader_active = !self.dev_blend_disabled
                && (blend.tint_strength > 0.0 || blend.exposure_strength > 0.0);
            let background_image = if blend_shader_active {
                let background_path = crate::dialogue::location_background_path(
                    &self.current_location.name,
                    &player.building,
                    player.time,
                    &player.day_background_overrides,
                );
                check_image_cache(image_cache, ctx, &background_path)
                    .ok()
                    .cloned()
            } else {
                None
            };

            for character in characters {
                let is_hovered = self.is_hovering.is_some()
                    && &character.character_activation.character
                        == self.is_hovering.as_ref().unwrap();

                let layouts = character_sprite_layouts(character, art, &mut |path| {
                    check_image_cache(image_cache, ctx, path)
                        .ok()
                        .map(|image| (image.width() as f32, image.height() as f32))
                });
                let sprites: Vec<(&CharacterSpriteLayout, Image)> = layouts
                    .iter()
                    .filter_map(|layout| {
                        check_image_cache(image_cache, ctx, &layout.path)
                            .ok()
                            .cloned()
                            .map(|image| (layout, image))
                    })
                    .collect();

                // All shadows first so one sprite's shadow never darkens a neighbor's art.
                if blend.shadow_alpha > 0.0 && !self.dev_blend_disabled {
                    for (layout, image) in &sprites {
                        let sprite_width = image.width() as f32 * layout.scale_x.abs() * scale_x;
                        let sprite_height = image.height() as f32 * layout.scale_y * scale_y;
                        let center_x = offset_x
                            + (layout.dest_x + image.width() as f32 * layout.scale_x * 0.5)
                                * scale_x;
                        let foot_y = offset_y + layout.dest_y * scale_y + sprite_height;
                        let shadow_width = sprite_width * blend.shadow_width;
                        let shadow_height = shadow_width * 0.22;
                        char_canvas.draw(
                            &self.shadow_image,
                            DrawParam::default()
                                .scale([
                                    shadow_width / self.shadow_image.width() as f32,
                                    shadow_height / self.shadow_image.height() as f32,
                                ])
                                .dest([
                                    center_x - shadow_width * 0.5,
                                    foot_y - shadow_height * 0.55,
                                ])
                                .color(graphics::Color::new(0.0, 0.0, 0.0, blend.shadow_alpha)),
                        );
                    }
                }

                for (layout, image) in &sprites {
                    let draw_scale = [layout.scale_x * scale_x, layout.scale_y * scale_y];
                    let dest = [
                        offset_x + layout.dest_x * scale_x,
                        offset_y + layout.dest_y * scale_y,
                    ];
                    // Hover halo pass, identical to draw_image_with_optional_hover.
                    if is_hovered {
                        char_canvas.set_shader(&shaders.glow_shader);
                        char_canvas.draw(
                            image,
                            DrawParam::default()
                                .scale([
                                    draw_scale[0] + 5.0 / image.width() as f32,
                                    draw_scale[1] + 5.0 / image.height() as f32,
                                ])
                                .dest([dest[0] - 2.5, dest[1] - 2.5])
                                .color(Color::WHITE),
                        );
                        char_canvas.set_default_shader();
                    }
                    let color = if is_hovered {
                        Color::new(1.05, 1.05, 1.05, 1.0)
                    } else {
                        Color::WHITE
                    };
                    match &background_image {
                        Some(background) => {
                            let uniforms = CharacterBlendUniforms {
                                rect_x: layout.dest_x / self.background_width,
                                rect_y: layout.dest_y / self.background_height,
                                rect_w: image.width() as f32 * layout.scale_x
                                    / self.background_width,
                                rect_h: image.height() as f32 * layout.scale_y
                                    / self.background_height,
                                tint_strength: blend.tint_strength,
                                exposure_strength: blend.exposure_strength,
                            };
                            draw_character_with_blend(
                                ctx,
                                char_canvas,
                                image_cache,
                                &CharacterBlend {
                                    shader: &self.blend_shader,
                                    background,
                                    uniforms: &uniforms,
                                    color,
                                },
                                image,
                                draw_scale,
                                dest,
                            )?;
                        }
                        None => char_canvas.draw(
                            image,
                            DrawParam::default()
                                .scale(draw_scale)
                                .dest(dest)
                                .color(color),
                        ),
                    }
                }
            }
        }

        // Add debug visualization
        if self.dev_mode {
            // Every stage slot is drawn as an outline with its name; the selected one (which the
            // movement keys edit and the preview character stands on) is red. Outlines rather
            // than filled boxes so the character being positioned stays fully visible.
            for (i, name) in self.dev_slot_names.iter().enumerate() {
                let Some(slot) = crate::stage_positions::get(name) else {
                    continue;
                };
                let pos = self.frac_to_bg(&slot);
                let selected = self.dev_selected_slot == Some(i);
                let color = if selected {
                    graphics::Color::new(1.0, 0.25, 0.25, 0.9)
                } else {
                    graphics::Color::new(1.0, 1.0, 1.0, 0.5)
                };
                let rect = graphics::Mesh::new_rectangle(
                    ctx,
                    graphics::DrawMode::stroke((viewport_height * 0.003).max(2.0)),
                    graphics::Rect::new(
                        offset_x + pos.x * scale_x,
                        offset_y + pos.y * scale_y,
                        pos.width * scale_x,
                        pos.height * scale_y,
                    ),
                    color,
                )?;
                canvas.draw(&rect, DrawParam::default());
                let label = graphics::Text::new(
                    graphics::TextFragment::new(name.as_str()).scale(viewport_height * 0.03),
                );
                canvas.draw(
                    &label,
                    DrawParam::default()
                        .color(graphics::Color::WHITE)
                        .dest([offset_x + pos.x * scale_x + 6.0, offset_y + pos.y * scale_y]),
                );
            }
            // Current preview selection and the dev key map.
            let status = self
                .selected_gateway_index
                .and_then(|index| {
                    self.current_location
                        .gateways
                        .as_ref()
                        .and_then(|gateways| gateways.get(index))
                })
                .map(|gateway| {
                    let visual = gateway
                        .visual
                        .arrow_rotation_degrees()
                        .map(|rotation| format!("arrow {:.0}°", rotation))
                        .unwrap_or_else(|| "location art".to_string());
                    format!(
                        "gateway: {} | {}   (Q/E rotate, Del delete, arrows move, WASD resize, Ctrl+S save, +Shift sync day/night)",
                        gateway.gateway_id(),
                        visual,
                    )
                })
                .unwrap_or_else(|| {
                    format!(
                        "slot: {} | character: {} | outfit: {} | blend: {}   (G new arrow, Tab slot, N new slot, C character, O outfit, B blend, Ctrl+S save)",
                        self.dev_selected_slot_name().unwrap_or("-"),
                        self.dev_characters
                            .get(self.dev_character_index)
                            .map(String::as_str)
                            .unwrap_or("-"),
                        self.dev_outfits
                            .get(self.dev_outfit_index)
                            .map(String::as_str)
                            .unwrap_or("-"),
                        if self.dev_blend_disabled { "off" } else { "on" },
                    )
                });
            let status_text = graphics::Text::new(
                graphics::TextFragment::new(status).scale(viewport_height * 0.025),
            );
            canvas.draw(
                &status_text,
                DrawParam::default()
                    .color(graphics::Color::WHITE)
                    .dest([offset_x + 20.0, offset_y + 12.0]),
            );

            // Gateway debug visualization
            if let Some(gateways) = &self.current_location.gateways {
                for (i, gateway) in gateways.iter().enumerate() {
                    let pos = &gateway.position;
                    let selected = self.selected_gateway_index == Some(i);
                    let stroke = graphics::DrawMode::stroke(if selected { 5.0 } else { 2.0 });
                    let color = if selected {
                        graphics::Color::new(1.0, 0.8, 0.1, 0.95)
                    } else {
                        graphics::Color::new(0.0, 1.0, 0.0, 0.65)
                    };
                    // Arrows rotate around their center: outline the rotated rectangle the
                    // player actually interacts with, not the unrotated authoring box.
                    let outline = match gateway.visual.arrow_rotation_degrees() {
                        Some(rotation) => {
                            let corners = rotated_position_corners(pos, rotation).map(
                                |(world_x, world_y)| {
                                    [
                                        offset_x + (world_x + self.offsets.0) * scale_x,
                                        offset_y + (world_y + self.offsets.1) * scale_y,
                                    ]
                                },
                            );
                            graphics::Mesh::new_polygon(ctx, stroke, &corners, color)?
                        }
                        None => graphics::Mesh::new_rectangle(
                            ctx,
                            stroke,
                            graphics::Rect::new(
                                offset_x + (pos.x + self.offsets.0) * scale_x,
                                offset_y + (pos.y + self.offsets.1) * scale_y,
                                pos.width * scale_x,
                                pos.height * scale_y,
                            ),
                            color,
                        )?,
                    };
                    canvas.draw(&outline, DrawParam::default());
                }
            }

            // Display gateway name if one is selected
            if let Some(gateway_idx) = self.selected_gateway_index {
                if let Some(gateways) = &self.current_location.gateways {
                    if let Some(gateway) = gateways.get(gateway_idx) {
                        let gateway_text = graphics::Text::new(
                            graphics::TextFragment::new(&gateway.leading_to_location).scale(40.0),
                        );
                        let text_dims = gateway_text.measure(ctx)?;
                        canvas.draw(
                            &gateway_text,
                            DrawParam::default().color(graphics::Color::WHITE).dest([
                                offset_x + viewport_width - text_dims.x - 40.0,
                                offset_y + viewport_height - text_dims.y - 40.0,
                            ]),
                        );
                    }
                }
            }
        }

        if let Some((scene_img, scene_canvas)) = nav_scene_capture {
            scene_canvas.finish(ctx)?;
            canvas.draw(&scene_img, DrawParam::default().dest([0.0, 0.0]));
            let glass = crate::ui_draw::GlassBackdrop {
                shader: &shaders.glass_shader,
                image: &scene_img,
                resolution: (window_width, window_height),
            };
            self.draw_navigation_bar(
                ctx,
                canvas,
                image_cache,
                &glass,
                player,
                graphics::Rect::new(offset_x, offset_y, viewport_width, viewport_height),
            )?;
            return Ok(());
        }

        // Draw exit button if location has exit enabled
        if self.current_location.exit {
            // Draw black outline with thicker stroke
            let exit_button_outline = graphics::Mesh::new_rectangle(
                ctx,
                graphics::DrawMode::stroke(4.0), // Increased from 2.0
                graphics::Rect::new(
                    offset_x
                        + (viewport_width
                            - crate::game_config::get()
                                .presentation
                                .world_menu
                                .exit_button_width)
                            / 2.0,
                    offset_y + viewport_height
                        - crate::game_config::get()
                            .presentation
                            .world_menu
                            .menu_height
                        + 20.0,
                    crate::game_config::get()
                        .presentation
                        .world_menu
                        .exit_button_width,
                    crate::game_config::get()
                        .presentation
                        .world_menu
                        .exit_button_height,
                ),
                graphics::Color::BLACK,
            )?;
            canvas.draw(&exit_button_outline, DrawParam::default());

            // Draw red background
            let exit_button = graphics::Mesh::new_rectangle(
                ctx,
                graphics::DrawMode::fill(),
                graphics::Rect::new(
                    offset_x
                        + (viewport_width
                            - crate::game_config::get()
                                .presentation
                                .world_menu
                                .exit_button_width)
                            / 2.0,
                    offset_y + viewport_height
                        - crate::game_config::get()
                            .presentation
                            .world_menu
                            .menu_height
                        + 20.0,
                    crate::game_config::get()
                        .presentation
                        .world_menu
                        .exit_button_width,
                    crate::game_config::get()
                        .presentation
                        .world_menu
                        .exit_button_height,
                ),
                if self.exit_hover {
                    graphics::Color::new(1.0, 0.2, 0.2, 1.0)
                } else {
                    graphics::Color::new(0.8, 0.0, 0.0, 1.0)
                },
            )?;
            canvas.draw(&exit_button, DrawParam::default());

            let exit_text = graphics::Text::new(
                graphics::TextFragment::new(crate::ui_text::get("exit")).scale(30.0),
            ); // Increased font size
            let text_dims = exit_text.measure(ctx)?;
            canvas.draw(
                &exit_text,
                DrawParam::default().color(graphics::Color::WHITE).dest([
                    offset_x + viewport_width / 2.0 - (text_dims.x / 2.0),
                    offset_y + viewport_height
                        - crate::game_config::get()
                            .presentation
                            .world_menu
                            .menu_height
                        + 30.0, // Adjusted y position for larger text
                ]),
            );
        }

        // Customizable hovered-gateway tooltip (configured via presentation.json
        // `world_menu.gateway_labels`, with optional per-gateway `label` overrides).
        if !self.dev_mode {
            let config = crate::game_config::get();
            let style = &config.presentation.world_menu.gateway_labels;
            let allowed = style.enabled
                && (!style.overworld_only
                    || (player.building == config.world_rules.world_building
                        && player.location == config.world_rules.world_location));
            if allowed {
                if let Some(gateways) = &self.current_location.gateways {
                    if let Some((i, gateway)) = gateways.iter().enumerate().find(|(i, _)| {
                        self.gateway_hover_images
                            .get(*i)
                            .is_some_and(|(_, hovered)| *hovered)
                    }) {
                        let _ = i;
                        let label = gateway.display_label(style.humanize_fallback);
                        if !label.is_empty() {
                            let font_name = style
                                .font
                                .as_deref()
                                .unwrap_or(&config.presentation.stats_font);
                            let text = graphics::Text::new(
                                graphics::TextFragment::new(label)
                                    .font(font_name)
                                    .scale(viewport_height * style.font_size_ratio),
                            );
                            let dims = text.measure(ctx)?;
                            let box_w = dims.x + style.padding_x * 2.0;
                            let box_h = dims.y + style.padding_y * 2.0;
                            let margin = 14.0;
                            let (raw_x, raw_y) = match style.anchor {
                                crate::game_config::GatewayLabelAnchor::AboveGateway => {
                                    let gx = offset_x
                                        + (self.offsets.0
                                            + gateway.position.x
                                            + gateway.position.width * 0.5)
                                            * scale_x;
                                    let gy_top = offset_y
                                        + (self.offsets.1 + gateway.position.y) * scale_y;
                                    let gy_bottom = gy_top + gateway.position.height * scale_y;
                                    let y = if gy_top - box_h - 10.0 >= offset_y + margin {
                                        gy_top - box_h - 10.0
                                    } else {
                                        gy_bottom + 10.0
                                    };
                                    (gx - box_w * 0.5, y)
                                }
                                crate::game_config::GatewayLabelAnchor::BottomRight => (
                                    offset_x + viewport_width - box_w - 20.0,
                                    offset_y + viewport_height - box_h - 20.0,
                                ),
                                crate::game_config::GatewayLabelAnchor::BottomCenter => (
                                    offset_x + (viewport_width - box_w) * 0.5,
                                    offset_y
                                        + viewport_height
                                        - config.presentation.world_menu.menu_height
                                        - box_h
                                        - 10.0,
                                ),
                            };
                            let box_x = raw_x.clamp(
                                offset_x + margin,
                                (offset_x + viewport_width - box_w - margin).max(offset_x + margin),
                            );
                            let box_y = raw_y.clamp(
                                offset_y + margin,
                                (offset_y + viewport_height - box_h - margin)
                                    .max(offset_y + margin),
                            );
                            let rect = graphics::Rect::new(box_x, box_y, box_w, box_h);
                            let radius = style.corner_radius.min(box_h * 0.5).max(0.0);
                            if radius > 0.0 {
                                let bg = graphics::Mesh::new_rounded_rectangle(
                                    ctx,
                                    graphics::DrawMode::fill(),
                                    rect,
                                    radius,
                                    Color::from(style.background_color),
                                )?;
                                canvas.draw(&bg, DrawParam::default());
                                if style.border_width > 0.0 && style.border_color[3] > 0.0 {
                                    let border = graphics::Mesh::new_rounded_rectangle(
                                        ctx,
                                        graphics::DrawMode::stroke(style.border_width),
                                        rect,
                                        radius,
                                        Color::from(style.border_color),
                                    )?;
                                    canvas.draw(&border, DrawParam::default());
                                }
                            } else {
                                let bg = graphics::Mesh::new_rectangle(
                                    ctx,
                                    graphics::DrawMode::fill(),
                                    rect,
                                    Color::from(style.background_color),
                                )?;
                                canvas.draw(&bg, DrawParam::default());
                            }
                            canvas.draw(
                                &text,
                                DrawParam::default()
                                    .dest([box_x + style.padding_x, box_y + style.padding_y])
                                    .color(Color::from(style.text_color)),
                            );
                        }
                    }
                }
            }
        }

        Ok(())
    }

    fn mouse_button_down_event(
        &mut self,
        ctx: &mut Context,
        button: MouseButton,
        x: f32,
        y: f32,
        player: &mut Player,
    ) -> GameResult {
        if self.use_nav_bar() && button == MouseButton::Left {
            if let Some(pill) = self.nav_pills.iter().find(|p| p.rect.contains([x, y])) {
                match pill.action {
                    NavPillAction::ToggleDrawer => {
                        self.nav_collapsed = !self.nav_collapsed;
                        if !self.nav_collapsed {
                            self.nav_open_anim = 0.0;
                        }
                        self.hovered_nav_pill = None;
                        self.dirty = true;
                    }
                    NavPillAction::Exit => self.activate_exit(player),
                    NavPillAction::Gateway(index) => self.activate_gateway(index, player),
                }
                return Ok(());
            }
            if self.nav_dock_rect.is_some_and(|r| r.contains([x, y])) {
                return Ok(());
            }
            // Clicking outside an unfolded overlay drawer folds it back down cleanly.
            let nav_mode = crate::game_config::get()
                .presentation
                .world_menu
                .navigation
                .mode;
            if !self.nav_collapsed
                && matches!(
                    nav_mode,
                    crate::game_config::WorldNavigationMode::Drawer
                        | crate::game_config::WorldNavigationMode::PreviewDrawer
                )
            {
                self.nav_collapsed = true;
                self.hovered_nav_pill = None;
                self.dirty = true;
                return Ok(());
            }
            if let Some(character) = self.character_name_at(ctx, x, y) {
                player.active_dialogue = character.clone();
                self.requested_interaction_character = Some(character);
            }
            return Ok(());
        }

        // Resolve gateway/exit from the CLICK position (works for real and dev-api clicks alike;
        // the old path required prior hover motion which synthesized clicks don't produce).
        let clicked_character = self.character_name_at(ctx, x, y);
        let clicked_gateway = clicked_character
            .is_none()
            .then(|| self.gateway_index_at(ctx, x, y))
            .flatten();
        let clicked_exit = self.exit_rect(ctx).is_some_and(|r| r.contains([x, y]));

        if self.dev_mode && button == MouseButton::Left {
            let (scale_x, scale_y, offset_x, offset_y) = self.background_transform(ctx);

            let adjusted_mouse_x = (x - offset_x) / scale_x;
            let adjusted_mouse_y = (y - offset_y) / scale_y;

            // Check for stage slot selection
            for (i, name) in self.dev_slot_names.clone().iter().enumerate() {
                let Some(slot) = crate::stage_positions::get(name) else {
                    continue;
                };
                let pos = self.frac_to_bg(&slot);
                if adjusted_mouse_x >= pos.x
                    && adjusted_mouse_x <= pos.x + pos.width
                    && adjusted_mouse_y >= pos.y
                    && adjusted_mouse_y <= pos.y + pos.height
                {
                    self.dev_selected_slot = Some(i);
                    self.selected_gateway_index = None;
                    self.refresh_dev_preview(player.time);
                    return Ok(());
                }
            }

            // Check for gateway selection
            if let Some(index) = clicked_gateway {
                self.selected_gateway_index = Some(index);
                self.dev_selected_slot = None;
                log::debug!("selected gateway index: {}", index);
                return Ok(());
            }
            // Keep the configured rectangle as a dev-only fallback, which remains useful while
            // an image/mask is loading and for selecting mostly-transparent location artwork.
            if let Some(gateways) = &self.current_location.gateways {
                for (i, gateway) in gateways.iter().enumerate() {
                    let pos = &gateway.position;
                    let adjusted_pos_x = pos.x + self.offsets.0;
                    let adjusted_pos_y = pos.y + self.offsets.1;
                    let adjusted_width = pos.width;
                    let adjusted_height = pos.height;

                    if adjusted_mouse_x >= adjusted_pos_x
                        && adjusted_mouse_x <= adjusted_pos_x + adjusted_width
                        && adjusted_mouse_y >= adjusted_pos_y
                        && adjusted_mouse_y <= adjusted_pos_y + adjusted_height
                    {
                        self.selected_gateway_index = Some(i);
                        self.dev_selected_slot = None;
                        log::debug!("selected gateway index: {}", i);
                        return Ok(());
                    }
                }
            }

            self.selected_gateway_index = None;
        }

        // Handle exit button click
        if button == MouseButton::Left && self.current_location.exit && clicked_exit {
            self.activate_exit(player);
            return Ok(());
        }

        // Characters are drawn in the foreground and therefore own overlaps with gateways.
        if !self.dev_mode && button == MouseButton::Left {
            if let Some(character) = clicked_character {
                player.active_dialogue = character.clone();
                self.requested_interaction_character = Some(character);
                return Ok(());
            }
        }

        // handle gateway hover click
        if !self.dev_mode && button == MouseButton::Left {
            if let Some(hover_gateway_index) = clicked_gateway {
                self.activate_gateway(hover_gateway_index, player);
                return Ok(());
            }
        }

        // check clicks inside big phone
        // self.phone_state_config.in_phone = false;

        Ok(())
    }

    fn next_state(&self) -> Option<GameStateType> {
        if let Some(character) = &self.requested_interaction_character {
            Some(GameStateType::InteractionMenu {
                character: character.clone(),
            })
        } else if self.should_transition_to_dialogue {
            Some(GameStateType::Dialogue)
        } else if self.should_reload_world {
            Some(GameStateType::World)
        } else {
            None
        }
    }

    fn key_up_event(&mut self, _ctx: &mut Context, _input: KeyInput) -> GameResult {
        Ok(())
    }

    fn key_down_event(
        &mut self,
        ctx: &mut Context,
        input: KeyInput,
        repeated: bool,
        player: &mut Player,
    ) -> GameResult {
        use ggez::input::keyboard::KeyCode;
        if repeated {
            return Ok(());
        }
        // A/B the character/background compositing (ambient wrap + contact shadow). Available
        // in normal gameplay too, so the effect can be compared on real ambient/quest
        // characters without entering dev mode.
        if input.keycode == Some(KeyCode::B) {
            self.dev_blend_disabled = !self.dev_blend_disabled;
            self.dirty = true;
            log::trace!(
                "character blend {}",
                if self.dev_blend_disabled { "OFF" } else { "ON" }
            );
            return Ok(());
        }
        if !self.dev_mode {
            if self.use_nav_bar() {
                let nav = &crate::game_config::get().presentation.world_menu.navigation;
                let can_toggle = nav.collapsible
                    || matches!(
                        nav.mode,
                        crate::game_config::WorldNavigationMode::Drawer
                            | crate::game_config::WorldNavigationMode::PreviewDrawer
                    );
                if can_toggle {
                    if matches!(input.keycode, Some(KeyCode::Tab | KeyCode::M)) {
                        self.nav_collapsed = !self.nav_collapsed;
                        if !self.nav_collapsed {
                            self.nav_open_anim = 0.0;
                        }
                        self.hovered_nav_pill = None;
                        self.dirty = true;
                    } else if input.keycode == Some(KeyCode::Escape) && !self.nav_collapsed {
                        self.nav_collapsed = true;
                        self.hovered_nav_pill = None;
                        self.dirty = true;
                    }
                }
            }
            return Ok(());
        }
        match input.keycode {
            // Add a reusable arrow gateway at the mouse cursor. Its destination initially loops
            // to this location so the placeholder is safe until the authored JSON is updated.
            Some(KeyCode::G) => {
                self.add_dev_arrow(ctx)?;
            }
            Some(KeyCode::Q) => {
                self.rotate_selected_arrow(-DEV_ARROW_ROTATION_STEP);
            }
            Some(KeyCode::E) => {
                self.rotate_selected_arrow(DEV_ARROW_ROTATION_STEP);
            }
            // Remove the selected arrow gateway (arrows live only in the authored config, so
            // unlike location-art gateways they stay deleted after Ctrl+S).
            Some(KeyCode::Delete) | Some(KeyCode::Back) => {
                self.delete_selected_arrow();
            }
            // Cycle which stage slot the movement keys edit (and preview it).
            Some(KeyCode::Tab) => {
                if !self.dev_slot_names.is_empty() {
                    let next = self
                        .dev_selected_slot
                        .map_or(0, |index| (index + 1) % self.dev_slot_names.len());
                    self.dev_selected_slot = Some(next);
                    self.selected_gateway_index = None;
                    self.refresh_dev_preview(player.time);
                }
            }
            // Create a new stage slot, cloned from the selected one, and select it.
            Some(KeyCode::N) => {
                let template = self
                    .dev_selected_slot_name()
                    .map(str::to_string)
                    .unwrap_or_else(crate::stage_positions::default_name);
                let created = crate::stage_positions::create_from(&template);
                self.dev_slot_names = crate::stage_positions::names();
                self.dev_selected_slot =
                    self.dev_slot_names.iter().position(|name| name == &created);
                self.selected_gateway_index = None;
                self.refresh_dev_preview(player.time);
                log::info!(
                    "Created stage position '{}' (rename it in {})",
                    created,
                    crate::stage_positions::config_path().display()
                );
            }
            // Cycle the preview character / outfit.
            Some(KeyCode::C) => {
                if !self.dev_characters.is_empty() {
                    self.dev_character_index =
                        (self.dev_character_index + 1) % self.dev_characters.len();
                    self.dev_outfits = scan_outfits(&self.dev_characters[self.dev_character_index]);
                    self.dev_outfit_index = 0;
                    self.refresh_dev_preview(player.time);
                }
            }
            Some(KeyCode::O) => {
                if !self.dev_outfits.is_empty() {
                    self.dev_outfit_index = (self.dev_outfit_index + 1) % self.dev_outfits.len();
                    self.refresh_dev_preview(player.time);
                }
            }
            _ => {}
        }
        Ok(())
    }

    fn text_input_event(&mut self, _ctx: &mut Context, _character: char) -> GameResult {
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
        if self.use_nav_bar() {
            let hovered_pill = self
                .nav_pills
                .iter()
                .position(|pill| pill.rect.contains([x, y]));
            if hovered_pill != self.hovered_nav_pill {
                self.hovered_nav_pill = hovered_pill;
                self.dirty = true;
            }
            let in_dock = self.nav_dock_rect.is_some_and(|r| r.contains([x, y]));
            let hover_character = if in_dock {
                None
            } else {
                self.character_name_at(ctx, x, y)
            };
            if hover_character != self.is_hovering {
                self.is_hovering = hover_character;
                self.dirty = true;
            }
            return Ok(());
        }

        let window_size = ctx.gfx.window().inner_size();
        let (viewport_width, viewport_height, offset_x, offset_y) =
            self.get_scaled_dimensions(window_size.width as f32, window_size.height as f32);

        let scale_x = viewport_width / self.background_width;
        let scale_y = viewport_height / self.background_height;

        // Check if mouse is hovering over character position with scaling
        let hover_character = self.character_name_at(ctx, x, y);
        let character_has_hover_priority = hover_character.is_some();

        if hover_character != self.is_hovering {
            self.is_hovering = hover_character;
            self.dirty = true;
        }

        if let Some(gateways) = &self.current_location.gateways {
            // Use the event coordinates, not ctx.mouse.position(): they match for real
            // motion events, and synthesized ones (dev-api hover) only set the former.
            let adjusted_mouse_x = (x - offset_x - (self.offsets.0 * scale_x)) / (scale_x);
            let adjusted_mouse_y = (y - offset_y - (self.offsets.1 * scale_y)) / (scale_y);

            // Temp hover states
            let mut self_is_hovering_gateway = false;
            let mut self_hover_gateway_index = None;

            // Update hover state for each gateway
            for (i, gateway) in gateways.iter().enumerate() {
                let is_hovering = gateway_hit_with_foreground_priority(
                    self.gateway_hit(i, gateway, adjusted_mouse_x, adjusted_mouse_y),
                    character_has_hover_priority,
                );

                self.gateway_hover_images[i].1 = is_hovering;

                if is_hovering {
                    self_is_hovering_gateway = true;
                    self_hover_gateway_index = Some(i);
                }
            }

            if self_is_hovering_gateway != self.is_hovering_gateway {
                self.is_hovering_gateway = self_is_hovering_gateway;
                self.dirty = true;
            }
            if self_hover_gateway_index != self.hover_gateway_index {
                self.hover_gateway_index = self_hover_gateway_index;
                self.dirty = true;
            }
        }

        // handle exit button hover
        if self.current_location.exit {
            let exit_button_rect = graphics::Rect::new(
                offset_x
                    + (viewport_width
                        - crate::game_config::get()
                            .presentation
                            .world_menu
                            .exit_button_width)
                        / 2.0,
                offset_y + viewport_height
                    - crate::game_config::get()
                        .presentation
                        .world_menu
                        .menu_height
                    + 20.0,
                crate::game_config::get()
                    .presentation
                    .world_menu
                    .exit_button_width,
                crate::game_config::get()
                    .presentation
                    .world_menu
                    .exit_button_height,
            );

            if exit_button_rect.contains([x, y]) {
                if !self.exit_hover {
                    self.dirty = true;
                    self.exit_hover = true;
                }
            } else if self.exit_hover {
                self.dirty = true;
                self.exit_hover = false;
            }
        }

        Ok(())
    }

    fn traits(&self) -> crate::game_state::ScreenTraits {
        crate::game_state::ScreenTraits {
            shared_background: true,
            sharp_background: true,
            ..crate::game_state::ScreenTraits::NAVIGATION
        }
    }

    fn label(&self) -> String {
        "world".to_string()
    }

    fn dev_shortcuts(&self) -> Vec<String> {
        [
            "arrows: move selected character or gateway",
            "WASD: resize (A/D width, W/S height)",
            "G: add arrow gateway at cursor",
            "Q/E: rotate arrow, Del: delete arrow",
            "Ctrl+S: save positions",
            "Ctrl+Shift+S: save + sync arrows to the other art variants",
            "Esc: deselect",
        ]
        .into_iter()
        .map(String::from)
        .collect()
    }

    fn resume_state(&self) -> Option<GameStateType> {
        Some(GameStateType::World)
    }

    fn request_ui_change(&mut self) -> Option<UIChange> {
        Some(UIChange {
            display_message: self.displayed_message.take(),
            offsets: Some(self.offsets),
            sleep_time: Some(self.sleep),
            updated_location_building: None,
            //  movie_scenes_to_cache: None,
            play_movie_from_cache: None,
            stop_playing_movie: false,
            dirty: self.dirty,
            music_change: None,
            audio_commands: Vec::new(),
            new_character_position: self.update_character_position.take(),
        })
    }
}

// The outer-glow shader and its uniforms (present whenever something is hovered).
struct OuterGlow<'a> {
    shader: &'a graphics::Shader,
    params: Option<&'a graphics::ShaderParams<GlowUniforms>>,
}

fn draw_image_with_outer_glow(
    ctx: &mut Context,
    canvas: &mut graphics::Canvas,
    image_cache: &mut ImageCache,
    glow: &OuterGlow,
    image: &Image,
    draw_param: DrawParam,
    hover: bool,
) -> GameResult {
    let (glow_shader, glow_params) = (glow.shader, glow.params);
    if hover {
        // A shader-param bind group occupies group 3. ggez retains that group when
        // set_default_shader() is called, so using the custom shader on the main canvas would
        // make the next default-shader draw fail wgpu layout validation. Keep the group on a
        // one-purpose canvas, then composite its result onto the main canvas.
        let glow_target = image_cache.acquire_render_target(ctx, image.width(), image.height());
        let mut glow_canvas = graphics::Canvas::from_image(
            ctx,
            glow_target.clone(),
            Some(Color::new(0.0, 0.0, 0.0, 0.0)),
        );
        glow_canvas.set_blend_mode(graphics::BlendMode::REPLACE);
        glow_canvas.set_shader(glow_shader);
        glow_canvas
            .set_shader_params(glow_params.expect("hovered gateway must have outer-glow uniforms"));
        glow_canvas.draw(image, DrawParam::default().color(Color::WHITE));
        glow_canvas.finish(ctx)?;

        canvas.draw(&glow_target, draw_param);
    } else {
        canvas.draw(image, draw_param);
    }

    Ok(())
}

// Compositing a world sprite into its location: the blend shader, the background it samples,
// the blend uniforms, and the sprite's tint.
struct CharacterBlend<'a> {
    shader: &'a graphics::Shader,
    background: &'a Image,
    uniforms: &'a CharacterBlendUniforms,
    color: Color,
}

fn draw_character_with_blend(
    ctx: &mut Context,
    canvas: &mut graphics::Canvas,
    image_cache: &mut ImageCache,
    blend: &CharacterBlend,
    image: &Image,
    scale: [f32; 2],
    dest: [f32; 2],
) -> GameResult {
    let CharacterBlend {
        shader: blend_shader,
        background,
        uniforms,
        color,
    } = *blend;
    // As with the glow pass above, isolate group 3 from subsequent default-shader draws. REPLACE
    // preserves the shader's straight-alpha RGBA in the transparent target so compositing onto
    // the main canvas applies alpha exactly once.
    let blend_target = image_cache.acquire_render_target(ctx, image.width(), image.height());
    let params = graphics::ShaderParamsBuilder::new(uniforms)
        .images(&[background], &[graphics::Sampler::linear_clamp()], false)
        .build(ctx);
    let mut blend_canvas = graphics::Canvas::from_image(
        ctx,
        blend_target.clone(),
        Some(Color::new(0.0, 0.0, 0.0, 0.0)),
    );
    blend_canvas.set_blend_mode(graphics::BlendMode::REPLACE);
    blend_canvas.set_shader(blend_shader);
    blend_canvas.set_shader_params(&params);
    blend_canvas.draw(image, DrawParam::default().color(color));
    blend_canvas.finish(ctx)?;

    canvas.draw(&blend_target, DrawParam::default().scale(scale).dest(dest));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{
        arrow_image_point, arrow_world_point, character_sprite_layouts, feet_anchored_y,
        gateway_hit_with_foreground_priority, gateway_hover_image_path, rotated_position_bounds,
        rotated_position_corners, Character, CharacterActivation, GateWay, GatewayVisual, Position,
        ARROW_GATEWAY_IMAGE_PATH,
    };

    #[test]
    fn character_hover_suppresses_an_overlapping_gateway() {
        assert!(gateway_hit_with_foreground_priority(true, false));
        assert!(!gateway_hit_with_foreground_priority(true, true));
        assert!(!gateway_hit_with_foreground_priority(false, false));
    }

    #[test]
    fn location_title_prefers_configured_names_and_humanizes_fallbacks() {
        let mut nav = crate::game_config::WorldNavigationPresentation::default();
        nav.location_names
            .insert("cottage".to_string(), "Harbor Cottage".to_string());
        nav.location_names.insert(
            "cottage/guest_room".to_string(),
            "Harbor Cottage — Guest Bedroom".to_string(),
        );

        assert_eq!(
            super::format_location_title(&nav, "cottage", "guest_room"),
            "Harbor Cottage — Guest Bedroom"
        );
        assert_eq!(
            super::format_location_title(&nav, "cottage", "lower_hall"),
            "Harbor Cottage — Lower Hall"
        );
        assert_eq!(
            super::format_location_title(&nav, "north_lighthouse", "watch_room"),
            "North Lighthouse — Watch Room"
        );
    }

    #[test]
    fn character_badge_colors_accept_both_byte_and_unit_rgba() {
        let from_bytes = super::normalize_character_color([255.0, 128.0, 0.0, 255.0]);
        assert!((from_bytes[0] - 1.0).abs() < 1e-4);
        assert!((from_bytes[1] - 128.0 / 255.0).abs() < 1e-4);
        assert_eq!(from_bytes[2], 0.0);
        assert_eq!(from_bytes[3], 1.0);

        let from_unit = super::normalize_character_color([0.4, 0.6, 0.8, 1.0]);
        assert_eq!(from_unit, [0.4, 0.6, 0.8, 1.0]);
    }

    #[test]
    fn gateway_art_path_is_flat_for_same_building_routes() {
        let gateway = GateWay {
            leading_to_location: "hall".to_string(),
            ..GateWay::default()
        };

        assert_eq!(
            gateway_hover_image_path("cottage", "facade", &gateway, "default"),
            "/locations/cottage/facade/gateways/hall.webp"
        );
        assert_eq!(
            gateway_hover_image_path("cottage", "facade", &gateway, "night"),
            "/locations/cottage/facade/night_gateways/hall.webp"
        );
        // A location without a folder for the variant uses its default gateways.
        assert_eq!(
            gateway_hover_image_path("mina_home", "facade", &gateway, "night"),
            "/locations/mina_home/facade/gateways/hall.webp"
        );
    }

    #[test]
    fn gateway_art_path_includes_cross_building_destination() {
        let gateway = GateWay {
            id: Some("portal".to_string()),
            leading_to_location: "courtyard".to_string(),
            leading_to_building: Some("ardulin".to_string()),
            ..GateWay::default()
        };

        assert_eq!(
            gateway_hover_image_path("cottage", "den", &gateway, "default"),
            "/locations/cottage/den/gateways/ardulin/portal.webp"
        );
        assert_eq!(
            gateway_hover_image_path("cottage", "den", &gateway, "night"),
            "/locations/cottage/den/night_gateways/ardulin/portal.webp"
        );
    }

    #[test]
    fn arrow_gateway_uses_the_shared_asset_for_day_and_night() {
        let gateway = GateWay {
            leading_to_location: "second_floor".to_string(),
            visual: GatewayVisual::Arrow {
                rotation_degrees: 90.0,
            },
            ..GateWay::default()
        };

        assert_eq!(
            gateway_hover_image_path("mina_home", "hall", &gateway, "default"),
            ARROW_GATEWAY_IMAGE_PATH
        );
        assert_eq!(
            gateway_hover_image_path("mina_home", "hall", &gateway, "night"),
            ARROW_GATEWAY_IMAGE_PATH
        );
    }

    #[test]
    fn arrow_transform_round_trips_image_and_world_points() {
        let position = Position {
            x: 10.0,
            y: 20.0,
            width: 100.0,
            height: 50.0,
        };
        let image_size = (200.0, 100.0);
        let image_point = (175.0, 20.0);
        let world_point = arrow_world_point(&position, 37.0, image_size, image_point);
        let round_trip =
            arrow_image_point(&position, 37.0, image_size, world_point.0, world_point.1);

        assert!((round_trip.0 - image_point.0).abs() < 0.001);
        assert!((round_trip.1 - image_point.1).abs() < 0.001);
    }

    #[test]
    fn rotated_corners_stay_inside_the_rotated_bounds() {
        let position = Position {
            x: 10.0,
            y: 20.0,
            width: 100.0,
            height: 40.0,
        };
        let corners = rotated_position_corners(&position, 90.0);

        // A quarter turn clockwise sends the unrotated top-left corner to the top-right of
        // the swapped bounds (x 40..80, y -10..90, see the bounds test below).
        assert!((corners[0].0 - 80.0).abs() < 0.001);
        assert!((corners[0].1 - -10.0).abs() < 0.001);
        for (corner_x, corner_y) in corners {
            assert!((39.999..=80.001).contains(&corner_x));
            assert!((-10.001..=90.001).contains(&corner_y));
        }
    }

    #[test]
    fn quarter_turn_swaps_arrow_interaction_bounds() {
        let bounds = rotated_position_bounds(
            &Position {
                x: 10.0,
                y: 20.0,
                width: 100.0,
                height: 40.0,
            },
            90.0,
        );

        assert!((bounds.x - 40.0).abs() < 0.001);
        assert!((bounds.y - -10.0).abs() < 0.001);
        assert!((bounds.width - 40.0).abs() < 0.001);
        assert!((bounds.height - 100.0).abs() < 0.001);
    }

    #[test]
    fn different_character_heights_share_the_same_floor() {
        let slot = Position {
            x: 100.0,
            y: 200.0,
            width: 300.0,
            height: 800.0,
        };
        let tall_height = 800.0;
        let short_height = 600.0;

        let tall_bottom = feet_anchored_y(&slot, tall_height) + tall_height;
        let short_bottom = feet_anchored_y(&slot, short_height) + short_height;

        assert_eq!(tall_bottom, slot.y + slot.height);
        assert_eq!(short_bottom, slot.y + slot.height);
    }

    fn cast_at(position: &str) -> Character {
        Character {
            character_activation: CharacterActivation {
                character: "ava".to_string(),
                displayed_characters: vec![
                    ("ava".to_string(), "default".to_string()),
                    ("finn".to_string(), "default".to_string()),
                    ("mc".to_string(), "default".to_string()),
                ],
                time: 2,
                days: None,
                position: Some(position.to_string()),
            },
            position: Position {
                x: 1_000.0,
                y: 200.0,
                width: 300.0,
                height: 800.0,
            },
        }
    }

    #[test]
    fn normal_stage_slot_places_cast_center_out_and_facing_inward() {
        let layouts =
            character_sprite_layouts(&cast_at("center"), "default", &mut |_| Some((100.0, 200.0)));
        let centers: Vec<f32> = layouts
            .iter()
            .map(|layout| layout.dest_x + 50.0 * layout.scale_x)
            .collect();

        assert!(centers[2] < centers[0] && centers[0] < centers[1]);
        assert!(layouts[0].scale_x > 0.0);
        assert!(layouts[1].scale_x < 0.0);
        assert!(layouts[2].scale_x > 0.0);
    }

    #[test]
    fn grouped_characters_keep_their_individual_heights_and_shared_floor() {
        let cast = cast_at("center");
        let layouts = character_sprite_layouts(&cast, "default", &mut |_| Some((100.0, 200.0)));
        let slot_bottom = cast.position.y + cast.position.height;

        for (layout, character) in layouts
            .iter()
            .zip(cast.character_activation.displayed_characters.iter())
        {
            let expected_scale = cast.position.height
                * (crate::dialogue::CHARACTER_HEIGHTS.height(&character.0)
                    / crate::dialogue::CHARACTER_HEIGHTS.tallest)
                / 200.0;
            assert!((layout.scale_y - expected_scale).abs() < f32::EPSILON);
            assert!((layout.dest_y + 200.0 * layout.scale_y - slot_bottom).abs() < f32::EPSILON);
        }

        assert_ne!(layouts[0].scale_y, layouts[1].scale_y);
    }

    #[test]
    fn mirrored_stage_slot_flips_the_complete_cast_arrangement() {
        let layouts =
            character_sprite_layouts(&cast_at("right"), "default", &mut |_| Some((100.0, 200.0)));
        let centers: Vec<f32> = layouts
            .iter()
            .map(|layout| layout.dest_x + 50.0 * layout.scale_x)
            .collect();

        assert!(centers[1] < centers[0] && centers[0] < centers[2]);
        assert!(layouts[0].scale_x < 0.0);
        assert!(layouts[1].scale_x > 0.0);
        assert!(layouts[2].scale_x < 0.0);
    }

    #[test]
    fn breadcrumb_splitter_separates_zone_and_room_on_dash_delimiters() {
        assert_eq!(
            super::split_location_breadcrumb("Harbor Cottage — Den"),
            (Some("Harbor Cottage"), "Den")
        );
        assert_eq!(
            super::split_location_breadcrumb("Lighthouse - Lantern Room"),
            (Some("Lighthouse"), "Lantern Room")
        );
        assert_eq!(
            super::split_location_breadcrumb("Courtyard"),
            (None, "Courtyard")
        );
    }

    #[test]
    fn gateway_icon_classifier_detects_vertical_and_forward_routes() {
        assert_eq!(
            super::classify_gateway_icon("crows_nest", "Crow's Nest Lookout"),
            super::NavIconKind::Up
        );
        assert_eq!(
            super::classify_gateway_icon("bar_cellar", "Rum & Wine Cellar"),
            super::NavIconKind::Down
        );
        assert_eq!(
            super::classify_gateway_icon("tavern_bath", "Tavern Wooden Bathhouse"),
            super::NavIconKind::Forward
        );
    }
}
