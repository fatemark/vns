use ggez::event::MouseButton;
use ggez::graphics::Drawable;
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
        if let Some(rect) = self.exit_rect(ctx) {
            crate::interaction::register("world:exit", rect);
        }

        // Draw gateway hover images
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
                // Draw gateway names for city location in world building
                if !self.dev_mode
                    && player.building == crate::game_config::get().world_rules.world_building
                    && player.location == crate::game_config::get().world_rules.world_location
                {
                    for (i, gateway) in gateways.iter().enumerate() {
                        if self.gateway_hover_images[i].1 {
                            // If hovering over this gateway
                            // Create text with gateway name
                            let text = graphics::Text::new(
                                graphics::TextFragment::new(&gateway.leading_to_location)
                                    .scale(viewport_height * 0.04), // Scale text relative to viewport
                            );

                            // Position text in bottom right corner
                            let text_dims = text.dimensions(ctx).unwrap();
                            let text_x = offset_x + viewport_width - text_dims.w - 20.0;
                            let text_y = offset_y + viewport_height - text_dims.h - 20.0;

                            // Draw semi-transparent black background for text
                            let bg_padding = 10.0;
                            let bg = graphics::Mesh::new_rectangle(
                                ctx,
                                graphics::DrawMode::fill(),
                                graphics::Rect::new(
                                    text_x - bg_padding,
                                    text_y - bg_padding,
                                    text_dims.w + bg_padding * 2.0,
                                    text_dims.h + bg_padding * 2.0,
                                ),
                                graphics::Color::from_rgba(0, 0, 0, 180),
                            )?;
                            canvas.draw(&bg, DrawParam::default());

                            // Draw text
                            canvas.draw(
                                &text,
                                DrawParam::default()
                                    .dest([text_x, text_y])
                                    .color([1.0, 1.0, 1.0, 1.0]),
                            );
                        }
                    }
                }
            }
        }

        // Draw character images. Layout comes from character_sprite_layouts — the same function
        // the pixel hit-test samples through — so hover/click regions match the drawn sprites.
        // Sprites are composited against the location: a soft contact shadow grounds each one,
        // and character_blend.wgsl pulls their shadow tones toward the background's ambient
        // color (B in dev mode toggles both off for A/B comparison).
        if let Some(characters) = &self.current_location.characters {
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
                        canvas.draw(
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
                        canvas.set_shader(&shaders.glow_shader);
                        canvas.draw(
                            image,
                            DrawParam::default()
                                .scale([
                                    draw_scale[0] + 5.0 / image.width() as f32,
                                    draw_scale[1] + 5.0 / image.height() as f32,
                                ])
                                .dest([dest[0] - 2.5, dest[1] - 2.5])
                                .color(Color::WHITE),
                        );
                        canvas.set_default_shader();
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
                                canvas,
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
                        None => canvas.draw(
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
            if let Some(exit_location) = &self.current_location.exit_location {
                player.location = exit_location.clone();
            }
            if let Some(exit_building) = &self.current_location.exit_building {
                player.building = exit_building.clone();
            }
            self.should_reload_world = true;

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
        if !self.dev_mode && button == MouseButton::Left && clicked_gateway.is_some() {
            if let Some(gateways) = &self.current_location.gateways {
                if let Some(hover_gateway_index) = clicked_gateway {
                    let gateway = &gateways[hover_gateway_index];
                    let gateway_id = gateway.gateway_id();

                    // Check if gateway is disabled
                    if let Some(disabled_gateway) = player.disabled_gateways.iter().find(|dg| {
                        dg.building == player.building
                            && dg.location == player.location
                            && dg.gateway == gateway_id
                    }) {
                        // Check if gateway can be unlocked with item
                        if let Some((item_name, required_amount)) =
                            &disabled_gateway.unlockable_by_item
                        {
                            if let Some(item) =
                                player.inventory.iter().find(|i| &i.item == item_name)
                            {
                                if item.amount >= *required_amount as i32 {
                                    // Remove the disabled gateway if player has required items
                                    player.disabled_gateways.retain(|dg| {
                                        !(dg.building == player.building
                                            && dg.location == player.location
                                            && dg.gateway == gateway_id)
                                    });
                                } else {
                                    self.displayed_message = Some(disabled_gateway.message.clone());
                                    return Ok(());
                                }
                            } else {
                                self.displayed_message = Some(disabled_gateway.message.clone());
                                return Ok(());
                            }
                        } else if disabled_gateway.any_time_disabled {
                            self.displayed_message = Some(disabled_gateway.message.clone());
                            return Ok(());
                        } else if let Some(time) = disabled_gateway.time {
                            if time == player.time {
                                self.displayed_message = Some(disabled_gateway.message.clone());
                                return Ok(());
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
                            return Ok(());
                        } else if player.exit_lock {
                            self.displayed_message =
                                Some(crate::game_config::get().tuning.exit_locked_message.clone());
                            return Ok(());
                        } else {
                            player.building = gateway.leading_to_location.clone();
                            player.location = location;
                            self.should_reload_world = true;
                            return Ok(());
                        }
                    } else {
                        let new_location = gateway.leading_to_location.clone();
                        if let Some(active_quest_initiator) = &self.active_quest_initiator {
                            if active_quest_initiator.initiator == gateway_id {
                                self.should_transition_to_dialogue = true;
                                log::debug!(
                                    "should_transition_to_dialogue ny clicking gateway: {:?}",
                                    gateway_id
                                );
                                return Ok(());
                            }
                        }

                        if new_location == "sleep"
                            && !gateway.leads_to_another_building(&player.building)
                        {
                            if player.time >= crate::game_config::get().tuning.sleep_earliest_time {
                                // MainState advances the day when it sees `sleep` (once).
                                self.sleep = true;
                                return Ok(());
                            } else {
                                self.displayed_message = Some(
                                    crate::game_config::get()
                                        .tuning
                                        .sleep_too_early_message
                                        .clone(),
                                );
                                return Ok(());
                            }
                        } else {
                            player.building =
                                gateway.destination_building(&player.building).to_string();
                            player.location = new_location;
                            self.should_reload_world = true;
                            return Ok(());
                        }
                    }
                }
            }
            return Ok(());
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
}
