//! `overworld_mode: "pin_map"` — the overworld as one picture with clickable pins.
//!
//! The simplest kind of map most visual novels use: a drawing of the town (or island, or
//! galaxy) and a marker for every place the player can go. Configured entirely in
//! world_rules.json:
//!
//! ```json
//! "overworld_mode": "pin_map",
//! "overworld_settings": {
//!   "background": "/maps/island.webp",
//!   "pins": [
//!     {"label": "Cottage", "building": "cottage", "x": 0.42, "y": 0.55},
//!     {"label": "Lighthouse", "building": "lighthouse", "location": "stairs",
//!      "x": 0.8, "y": 0.2, "requires": "var met_ava == 1"}
//!   ]
//! }
//! ```
//!
//! `x`/`y` are fractions of the picture. A pin enters `location` (default: the building's
//! entry location, world_rules.json `default_entry_location`), honours building closures, shows
//! a badge while a quest step waits in that building, and stays hidden while its `requires`
//! condition is false.

use ggez::graphics::{self, Color, DrawParam};
use ggez::input::keyboard::KeyInput;
use ggez::{event, Context, GameResult};
use serde::Deserialize;

use crate::image_cache::ImageCache;
use crate::player::Player;
use crate::script_ir::ConditionExpr;
use crate::{
    check_image_cache, draw_text_with_stroke, GameState, GameStateType, Shaders, StrokedText,
    UIChange,
};

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct PinMapSettings {
    pub background: String,
    pub pins: Vec<PinSettings>,
    // Optional image drawn for every pin (centered); without one a disc is drawn.
    #[serde(default)]
    pub pin_icon: Option<String>,
    // Pin size as a fraction of the viewport height.
    #[serde(default = "default_pin_size")]
    pub pin_size: f32,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct PinSettings {
    pub label: String,
    pub building: String,
    #[serde(default)]
    pub location: Option<String>,
    pub x: f32,
    pub y: f32,
    #[serde(default)]
    pub requires: Option<String>,
}

fn default_pin_size() -> f32 {
    0.045
}

fn parse_settings(settings: &serde_json::Value) -> Result<PinMapSettings, String> {
    serde_json::from_value(settings.clone()).map_err(|error| {
        format!(
            "world_rules.json: overworld_settings for pin_map: {}",
            error
        )
    })
}

fn parse_requirement(text: &str) -> Result<ConditionExpr, String> {
    let tokens = crate::script_text::tokenize_line(text)?;
    let parts: Vec<&str> = tokens.iter().map(String::as_str).collect();
    let (condition, end) = crate::script_ir::parse_condition_expr(&parts, 0)?;
    if end != parts.len() {
        return Err(format!("unexpected '{}' after the condition", parts[end]));
    }
    if condition.contains_chance() {
        return Err("a pin requirement cannot use chance: it is checked every frame".to_string());
    }
    Ok(condition)
}

pub(crate) fn validate_overworld(
    config: &crate::game_config::GameConfig,
    errors: &mut Vec<String>,
) {
    let settings = match parse_settings(&config.world_rules.overworld_settings) {
        Ok(settings) => settings,
        Err(error) => {
            errors.push(error);
            return;
        }
    };
    let asset_exists = |asset: &str| crate::paths::game_path(asset).is_file();
    if !asset_exists(&settings.background) {
        errors.push(format!(
            "world_rules.json: pin_map background does not exist: {}",
            settings.background
        ));
    }
    if let Some(icon) = &settings.pin_icon {
        if !asset_exists(icon) {
            errors.push(format!(
                "world_rules.json: pin_map pin_icon does not exist: {}",
                icon
            ));
        }
    }
    if settings.pins.is_empty() {
        errors.push("world_rules.json: pin_map needs at least one pin".into());
    }
    for pin in &settings.pins {
        let location = pin
            .location
            .clone()
            .unwrap_or_else(|| config.world_rules.default_entry_location.clone());
        if !crate::paths::game_path(format!("locations/{}/{}", pin.building, location)).is_dir() {
            errors.push(format!(
                "world_rules.json: pin '{}' leads to a location that does not exist: {}/{}",
                pin.label, pin.building, location
            ));
        }
        if !(0.0..=1.0).contains(&pin.x) || !(0.0..=1.0).contains(&pin.y) {
            errors.push(format!(
                "world_rules.json: pin '{}' x and y must be between 0 and 1",
                pin.label
            ));
        }
        if let Some(requires) = &pin.requires {
            if let Err(error) = parse_requirement(requires) {
                errors.push(format!(
                    "world_rules.json: pin '{}' requires: {}",
                    pin.label, error
                ));
            }
        }
    }
}

pub(crate) struct PinMapState {
    settings: PinMapSettings,
    requirements: Vec<Option<ConditionExpr>>,
    hovered: Option<usize>,
    // Pin index -> its on-screen rectangle, as drawn last frame.
    pin_rects: Vec<(usize, graphics::Rect)>,
    displayed_message: Option<String>,
    requested: Option<GameStateType>,
    dirty: bool,
}

impl PinMapState {
    pub(crate) fn new(_player: &Player, settings: &serde_json::Value) -> GameResult<Self> {
        let settings = parse_settings(settings).map_err(ggez::GameError::CustomError)?;
        let requirements = settings
            .pins
            .iter()
            .map(|pin| {
                pin.requires
                    .as_deref()
                    .map(parse_requirement)
                    .transpose()
                    .map_err(ggez::GameError::CustomError)
            })
            .collect::<GameResult<Vec<_>>>()?;
        Ok(Self {
            settings,
            requirements,
            hovered: None,
            pin_rects: Vec::new(),
            displayed_message: None,
            requested: None,
            dirty: true,
        })
    }

    fn visible(&self, index: usize, player: &Player) -> bool {
        self.requirements[index]
            .as_ref()
            .is_none_or(|condition| condition.eval(player))
    }

    fn pin_at(&self, x: f32, y: f32) -> Option<usize> {
        self.pin_rects
            .iter()
            .rev()
            .find(|(_, rect)| rect.contains([x, y]))
            .map(|(index, _)| *index)
    }

    fn enter(&mut self, index: usize, player: &mut Player) {
        let pin = &self.settings.pins[index];
        let (default_location, closed_message) =
            crate::locations::get_default_location(&pin.building, &player.time);
        if let Some(message) = closed_message {
            self.displayed_message = Some(message);
            return;
        }
        player.building = pin.building.clone();
        player.location = pin.location.clone().unwrap_or(default_location);
        self.requested = Some(GameStateType::World);
    }
}

impl GameState for PinMapState {
    fn update(&mut self, _ctx: &mut Context, _player: &mut Player) -> GameResult {
        Ok(())
    }

    fn draw(
        &mut self,
        ctx: &mut Context,
        canvas: &mut graphics::Canvas,
        image_cache: &mut ImageCache,
        player: &mut Player,
        _shaders: &Shaders,
    ) -> GameResult {
        let window = ctx.gfx.window().inner_size();
        let (width, height, offset_x, offset_y) =
            self.get_scaled_dimensions(window.width as f32, window.height as f32);

        let background = check_image_cache(image_cache, ctx, &self.settings.background)?.clone();
        canvas.draw(
            &background,
            DrawParam::default().dest([offset_x, offset_y]).scale([
                width / background.width() as f32,
                height / background.height() as f32,
            ]),
        );

        let quests = crate::quests::get_quests_for_map(player);
        let icon = match &self.settings.pin_icon {
            Some(path) => Some(check_image_cache(image_cache, ctx, path)?.clone()),
            None => None,
        };
        let font = crate::game_config::get().presentation.stats_font.clone();
        self.pin_rects.clear();
        for index in 0..self.settings.pins.len() {
            if !self.visible(index, player) {
                continue;
            }
            let pin = &self.settings.pins[index];
            let hovered = self.hovered == Some(index);
            let size = height * self.settings.pin_size * if hovered { 1.16 } else { 1.0 };
            let center = [offset_x + pin.x * width, offset_y + pin.y * height];
            let rect =
                graphics::Rect::new(center[0] - size / 2.0, center[1] - size / 2.0, size, size);
            if hovered {
                let halo = graphics::Mesh::new_circle(
                    ctx,
                    graphics::DrawMode::fill(),
                    center,
                    size * 0.62,
                    0.4,
                    Color::new(1.0, 0.84, 0.36, 0.28),
                )?;
                canvas.draw(&halo, DrawParam::default());
            }
            match &icon {
                Some(image) => canvas.draw(
                    image,
                    DrawParam::default()
                        .dest([rect.x, rect.y])
                        .scale([size / image.width() as f32, size / image.height() as f32]),
                ),
                None => {
                    let ring = graphics::Mesh::new_circle(
                        ctx,
                        graphics::DrawMode::fill(),
                        center,
                        size / 2.0,
                        0.5,
                        Color::new(0.06, 0.08, 0.14, 0.90),
                    )?;
                    let dot = graphics::Mesh::new_circle(
                        ctx,
                        graphics::DrawMode::fill(),
                        center,
                        size * 0.32,
                        0.5,
                        if hovered {
                            Color::new(1.0, 0.85, 0.4, 1.0)
                        } else {
                            Color::WHITE
                        },
                    )?;
                    canvas.draw(&ring, DrawParam::default());
                    canvas.draw(&dot, DrawParam::default());
                }
            }
            if quests.contains_key(&pin.building) {
                let qpos = [rect.x + size * 0.86, rect.y + size * 0.14];
                let qr = (size * 0.20).max(7.0);
                let halo = graphics::Mesh::new_circle(
                    ctx,
                    graphics::DrawMode::fill(),
                    qpos,
                    qr + 3.0,
                    0.4,
                    Color::new(1.0, 0.78, 0.18, 0.36),
                )?;
                let badge = graphics::Mesh::new_circle(
                    ctx,
                    graphics::DrawMode::fill(),
                    qpos,
                    qr,
                    0.4,
                    Color::new(1.0, 0.78, 0.18, 1.0),
                )?;
                let rim = graphics::Mesh::new_circle(
                    ctx,
                    graphics::DrawMode::stroke(1.4),
                    qpos,
                    qr,
                    0.4,
                    Color::WHITE,
                )?;
                canvas.draw(&halo, DrawParam::default());
                canvas.draw(&badge, DrawParam::default());
                canvas.draw(&rim, DrawParam::default());
                let sr = qr * 0.58;
                let sd = sr * 0.34 * std::f32::consts::FRAC_1_SQRT_2;
                let star = graphics::Mesh::new_polygon(
                    ctx,
                    graphics::DrawMode::fill(),
                    &[
                        [qpos[0], qpos[1] - sr],
                        [qpos[0] + sd, qpos[1] - sd],
                        [qpos[0] + sr, qpos[1]],
                        [qpos[0] + sd, qpos[1] + sd],
                        [qpos[0], qpos[1] + sr],
                        [qpos[0] - sd, qpos[1] + sd],
                        [qpos[0] - sr, qpos[1]],
                        [qpos[0] - sd, qpos[1] - sd],
                    ],
                    Color::new(0.16, 0.08, 0.02, 0.95),
                )?;
                canvas.draw(&star, DrawParam::default());
            }

            let text_size = (height * 0.021).max(13.0);
            let label_text = graphics::Text::new(
                graphics::TextFragment::new(pin.label.as_str())
                    .font(font.clone())
                    .scale(text_size),
            );
            let ldims = label_text.measure(ctx)?;
            let pad_x = 13.0;
            let pad_y = 5.5;
            let box_w = ldims.x + pad_x * 2.0;
            let box_h = ldims.y + pad_y * 2.0;
            let box_rect = graphics::Rect::new(
                center[0] - box_w * 0.5,
                rect.y + size + height * 0.004,
                box_w,
                box_h,
            );
            crate::ui_draw::draw_soft_shadow(ctx, canvas, box_rect, box_h * 0.5, 3.5, 6.0, 0.38)?;
            let plate = graphics::Mesh::new_rounded_rectangle(
                ctx,
                graphics::DrawMode::fill(),
                box_rect,
                box_h * 0.5,
                if hovered {
                    Color::new(0.16, 0.13, 0.08, 0.94)
                } else {
                    Color::new(0.05, 0.08, 0.14, 0.88)
                },
            )?;
            let plate_rim = graphics::Mesh::new_rounded_rectangle(
                ctx,
                graphics::DrawMode::stroke(if hovered { 1.8 } else { 1.2 }),
                box_rect,
                box_h * 0.5,
                if hovered {
                    Color::new(1.0, 0.86, 0.46, 0.96)
                } else {
                    Color::new(0.94, 0.80, 0.48, 0.55)
                },
            )?;
            canvas.draw(&plate, DrawParam::default());
            canvas.draw(&plate_rim, DrawParam::default());
            draw_text_with_stroke(
                canvas,
                &pin.label,
                StrokedText {
                    font: &font,
                    size: text_size,
                    stroke: 0.9,
                    fill: if hovered {
                        Color::new(1.0, 0.92, 0.68, 1.0)
                    } else {
                        Color::new(0.98, 0.96, 0.91, 1.0)
                    },
                    outline: Color::new(0.02, 0.03, 0.06, 0.9),
                },
                [box_rect.x + pad_x, box_rect.y + pad_y - 0.6],
            )?;
            let combined_hit = graphics::Rect::new(
                rect.x.min(box_rect.x),
                rect.y,
                rect.w.max(box_rect.w),
                (box_rect.y + box_rect.h) - rect.y,
            );
            crate::interaction::register(format!("pin:{}", index), combined_hit);
            self.pin_rects.push((index, combined_hit));
        }
        self.dirty = false;
        Ok(())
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

    fn mouse_button_down_event(
        &mut self,
        _ctx: &mut Context,
        button: event::MouseButton,
        x: f32,
        y: f32,
        player: &mut Player,
    ) -> GameResult {
        if button == event::MouseButton::Left {
            if let Some(index) = self.pin_at(x, y) {
                self.enter(index, player);
            }
        }
        Ok(())
    }

    fn mouse_motion_event(
        &mut self,
        _ctx: &mut Context,
        x: f32,
        y: f32,
        _dx: f32,
        _dy: f32,
    ) -> GameResult {
        let hovered = self.pin_at(x, y);
        if hovered != self.hovered {
            self.hovered = hovered;
            self.dirty = true;
        }
        Ok(())
    }

    fn text_input_event(&mut self, _ctx: &mut Context, _character: char) -> GameResult {
        Ok(())
    }

    fn next_state(&self) -> Option<GameStateType> {
        self.requested.clone()
    }

    fn traits(&self) -> crate::game_state::ScreenTraits {
        crate::game_state::ScreenTraits {
            automatic_music: true,
            location_ambience: false,
            ..crate::game_state::ScreenTraits::NAVIGATION
        }
    }

    fn label(&self) -> String {
        "pin_map".to_string()
    }

    fn resume_state(&self) -> Option<GameStateType> {
        Some(GameStateType::Overworld)
    }

    fn request_ui_change(&mut self) -> Option<UIChange> {
        Some(UIChange {
            display_message: self.displayed_message.take(),
            offsets: None,
            sleep_time: None,
            updated_location_building: None,
            play_movie_from_cache: None,
            stop_playing_movie: false,
            dirty: std::mem::take(&mut self.dirty),
            music_change: None,
            audio_commands: Vec::new(),
            new_character_position: None,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn settings() -> serde_json::Value {
        serde_json::json!({
            "background": "/scenes/island/sunrise.webp",
            "pins": [
                {"label": "Cottage", "building": "cottage", "x": 0.4, "y": 0.5},
                {"label": "Den", "building": "cottage", "location": "den", "x": 0.6, "y": 0.5,
                 "requires": "var lantern_lit == 1"}
            ]
        })
    }

    #[test]
    fn pins_enter_their_location_and_respect_requirements() {
        let mut player = crate::player::default_player();
        let mut map = PinMapState::new(&player, &settings()).unwrap();
        assert!(map.visible(0, &player));
        assert!(!map.visible(1, &player));
        player.script_variables.insert("lantern_lit".into(), 1);
        assert!(map.visible(1, &player));

        map.enter(0, &mut player);
        assert_eq!(player.building, "cottage");
        assert_eq!(
            player.location,
            crate::game_config::get().world_rules.default_entry_location
        );
        assert!(matches!(map.next_state(), Some(GameStateType::World)));
        map.enter(1, &mut player);
        assert_eq!(player.location, "den");
    }

    #[test]
    fn invalid_pin_settings_are_reported() {
        let mut config = crate::game_config::get().clone();
        config.world_rules.overworld_mode = "pin_map".into();
        config.world_rules.overworld_settings = serde_json::json!({
            "background": "/maps/missing.webp",
            "pins": [{"label": "Nowhere", "building": "atlantis", "x": 2.0, "y": 0.5,
                      "requires": "var"}]
        });
        let mut errors = Vec::new();
        validate_overworld(&config, &mut errors);
        let errors = errors.join("\n");
        assert!(errors.contains("background does not exist"));
        assert!(errors.contains("does not exist: atlantis/"));
        assert!(errors.contains("between 0 and 1"));
        assert!(errors.contains("requires:"));
    }
}
