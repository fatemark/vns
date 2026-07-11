use std::sync::{LazyLock, RwLock};

use serde::{Deserialize, Serialize};

const SETTINGS_PATH: &str = "settings.json";
const DEVELOPER_CONFIG_PATH: &str = "developer_config.json";

fn default_volume() -> f32 {
    0.0
}
fn default_true() -> bool {
    true
}

// Player-facing preferences, persisted to settings.json next to the executable's working dir
// (not part of any save file). Every field needs a serde default so old settings files keep
// loading as new fields are added.
#[derive(Clone, Serialize, Deserialize)]
pub struct GameSettings {
    #[serde(default = "default_volume")]
    pub volume: f32,
    // Skip button behavior: stop fast-forwarding when a choice menu is reached instead of
    // picking randomly, and/or when a dialogue line starts a movie scene.
    #[serde(default = "default_true")]
    pub skip_stops_at_choices: bool,
    #[serde(default)]
    pub skip_stops_at_movies: bool,
    #[serde(default)]
    pub fullscreen: bool,
}

// Development-only switches live separately from player-facing preferences. This file is read
// once at startup; restart the game after changing it.
#[derive(Clone, Serialize, Deserialize)]
pub struct DeveloperConfig {
    #[serde(default = "default_true")]
    pub use_dialogue_box_images: bool,
    #[serde(default)]
    pub dialogue: DialogueDeveloperConfig,
}

// Ratios are relative to the 16:9 dialogue viewport, so these values remain consistent at every
// window size. `logical_x_offset` is the one exception and uses the game's 4000-wide design
// coordinate system.
#[derive(Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct DialogueDeveloperConfig {
    pub dialogue_height_ratio: f32,
    pub logical_x_offset: f32,
    pub name_padding_left_ratio: f32,
    pub text_padding_left_ratio: f32,
    pub image_name_top_offset_ratio: f32,
    pub drawn_name_top_offset_ratio: f32,
    pub text_top_offset_ratio: f32,
    pub name_font_size_ratio: f32,
    pub text_font_size_ratio: f32,
    pub text_max_width_ratio: f32,
    pub name_stroke_size_ratio: f32,
    pub text_stroke_size_ratio: f32,
    pub name_color_alpha: u8,
    pub name_stroke_alpha: f32,
    pub name_font: String,
    pub text_font: String,
    pub thought_font: String,
    pub image_x_offset_ratio: f32,
    pub image_y_offset_ratio: f32,
    pub image_width_ratio: f32,
    pub image_height_ratio: f32,
    pub drawn_top_border_height_ratio: f32,
    pub drawn_background_alpha: u8,
    pub drawn_border_alpha: u8,
}

impl Default for DialogueDeveloperConfig {
    fn default() -> Self {
        Self {
            dialogue_height_ratio: 0.2,
            logical_x_offset: -30.0,
            name_padding_left_ratio: 0.08,
            text_padding_left_ratio: 0.08,
            image_name_top_offset_ratio: -0.3,
            drawn_name_top_offset_ratio: 0.0,
            text_top_offset_ratio: 0.26,
            name_font_size_ratio: 0.05,
            text_font_size_ratio: 0.04,
            text_max_width_ratio: 0.95,
            name_stroke_size_ratio: 0.05,
            text_stroke_size_ratio: 0.05,
            name_color_alpha: 100,
            name_stroke_alpha: 0.8,
            name_font: "acme-regular".to_string(),
            text_font: "acme-regular".to_string(),
            thought_font: "HostGroteskLightItalic".to_string(),
            image_x_offset_ratio: 0.0,
            image_y_offset_ratio: 0.0,
            image_width_ratio: 1.0,
            image_height_ratio: 1.0,
            drawn_top_border_height_ratio: 0.005,
            drawn_background_alpha: 175,
            drawn_border_alpha: 200,
        }
    }
}

impl Default for DeveloperConfig {
    fn default() -> Self {
        Self {
            use_dialogue_box_images: true,
            dialogue: DialogueDeveloperConfig::default(),
        }
    }
}

impl Default for GameSettings {
    fn default() -> Self {
        GameSettings {
            volume: default_volume(),
            skip_stops_at_choices: true,
            skip_stops_at_movies: false,
            fullscreen: false,
        }
    }
}

static SETTINGS: LazyLock<RwLock<GameSettings>> = LazyLock::new(|| RwLock::new(load_settings()));
static DEVELOPER_CONFIG: LazyLock<DeveloperConfig> = LazyLock::new(|| {
    std::fs::read_to_string(DEVELOPER_CONFIG_PATH)
        .ok()
        .and_then(|contents| serde_json::from_str(&contents).ok())
        .unwrap_or_default()
});

fn load_settings() -> GameSettings {
    match std::fs::read_to_string(SETTINGS_PATH) {
        Ok(contents) => serde_json::from_str(&contents).unwrap_or_default(),
        Err(_) => GameSettings::default(),
    }
}

pub fn settings() -> GameSettings {
    SETTINGS.read().unwrap().clone()
}

pub fn developer_config() -> &'static DeveloperConfig {
    &DEVELOPER_CONFIG
}

// Mutate settings through a closure, then persist to disk (atomic write: temp + rename).
pub fn update_settings(f: impl FnOnce(&mut GameSettings)) {
    let snapshot = {
        let mut guard = SETTINGS.write().unwrap();
        f(&mut guard);
        guard.clone()
    };
    let json = match serde_json::to_string_pretty(&snapshot) {
        Ok(json) => json,
        Err(err) => {
            eprintln!("failed to serialize settings: {}", err);
            return;
        }
    };
    let tmp_path = format!("{}.tmp", SETTINGS_PATH);
    if let Err(err) = std::fs::write(&tmp_path, &json).and_then(|_| std::fs::rename(&tmp_path, SETTINGS_PATH)) {
        eprintln!("failed to write settings: {}", err);
    }
}

#[cfg(test)]
mod tests {
    use super::DeveloperConfig;

    #[test]
    fn repository_developer_config_parses() {
        let config: DeveloperConfig =
            serde_json::from_str(include_str!("../developer_config.json")).unwrap();
        assert!(config.dialogue.name_font_size_ratio > 0.0);
        assert!(config.dialogue.text_font_size_ratio > 0.0);
        assert!(config.dialogue.image_width_ratio > 0.0);
        assert!(config.dialogue.image_height_ratio > 0.0);
    }
}
