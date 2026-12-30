use std::collections::HashMap;
use std::sync::{LazyLock, RwLock};

use serde::{Deserialize, Serialize};

// Player preferences belong to the player, so they live in the user directory.
fn settings_path() -> std::path::PathBuf {
    crate::paths::user_path("settings.json")
}

// Dialogue layout tuning belongs to the game being tuned: `<game root>/developer_config.json`,
// which `--export-assets` ships so a packaged build draws exactly what was tuned. Older checkouts
// kept it in the working directory; that file is still read when the game has none, and the
// first save from the layout editor moves the tuning into the game.
pub(crate) fn developer_config_path() -> std::path::PathBuf {
    crate::paths::game_path("developer_config.json")
}

pub(crate) fn legacy_developer_config_path() -> Option<std::path::PathBuf> {
    let legacy = std::path::PathBuf::from("developer_config.json");
    (!developer_config_path().exists() && legacy.is_file()).then_some(legacy)
}

fn default_volume() -> f32 {
    1.0
}
fn default_true() -> bool {
    true
}
fn default_auto_advance_delay() -> f32 {
    2.0
}
fn default_text_scale() -> f32 {
    1.0
}
pub const TEXT_SCALE_MIN: f32 = 0.75;
pub const TEXT_SCALE_MAX: f32 = 1.5;

// Player-facing preferences, persisted to settings.json in the user directory (not part of any
// save file). Every field needs a serde default so old settings files keep
// loading as new fields are added.
#[derive(Clone, Serialize, Deserialize)]
pub struct GameSettings {
    #[serde(default = "default_volume")]
    pub master_volume: f32,
    // `volume` was the original music-only setting. Keep it as an alias so existing player
    // settings migrate without a one-time reset.
    #[serde(default = "default_volume", alias = "volume")]
    pub music_volume: f32,
    #[serde(default = "default_volume")]
    pub voice_volume: f32,
    #[serde(default = "default_volume")]
    pub sfx_volume: f32,
    // Skip button behavior: stop at choice menus and/or when a dialogue line starts a movie
    // scene. Skip always stops at choices for players; turning it off (a developer setting,
    // shown with --dev/--dialogue) picks a random option to sweep branches.
    #[serde(default = "default_true")]
    pub skip_stops_at_choices: bool,
    #[serde(default = "default_true")]
    pub skip_stops_at_movies: bool,
    // Stop fast-forwarding at the first line the player has never read, like Ren'Py's default
    // "skip seen text only". Seen lines persist across saves in seen_history.json.
    #[serde(default = "default_true")]
    pub skip_stops_at_unseen: bool,
    // Multiplier for dialogue text size (names and lines), 0.75..=1.5.
    #[serde(default = "default_text_scale")]
    pub text_scale: f32,
    // A `translations/<language>` folder of the game; None plays the game's own language.
    #[serde(default)]
    pub language: Option<String>,
    #[serde(default)]
    pub fullscreen: bool,
    // Auto-advance: move to the next dialogue line automatically once the text has fully
    // appeared and `auto_advance_delay_seconds` have passed. Stops at choices and name input.
    #[serde(default)]
    pub auto_advance: bool,
    #[serde(default = "default_auto_advance_delay")]
    pub auto_advance_delay_seconds: f32,
    // Typewriter text reveal speed in characters per second; 0 keeps the current instant
    // display. {pause=..}/{speed=..} text tags only matter when this is on.
    #[serde(default)]
    pub text_speed: f32,
}

// Development-only switches live separately from player-facing preferences. External edits are
// read at startup; the in-game dialogue layout editor updates this state and file live.
#[derive(Clone, Serialize, Deserialize)]
#[derive(Default)]
pub struct DeveloperConfig {
    #[serde(default)]
    pub drawn_dialogue: DrawnDialogueDeveloperConfig,
    #[serde(default)]
    pub custom_dialogue: CustomDialogueDeveloperConfig,
    // Layout overrides for named dialogue themes, keyed by theme name. The in-game layout
    // editor writes tuned values here, and the file ships with the game (`--export-assets`), so
    // tuned values apply in packaged builds too.
    #[serde(default)]
    pub theme_layouts: HashMap<String, DialogueLayoutConfig>,
}

// Ratios are relative to the 16:9 dialogue viewport, so these values remain consistent at every
// window size. `logical_x_offset` is the one exception and uses the game's 4000-wide design
// coordinate system.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct DialogueLayoutConfig {
    pub dialogue_height_ratio: f32,
    pub logical_x_offset: f32,
    pub name_padding_left_ratio: f32,
    pub text_padding_left_ratio: f32,
    pub centered_text_x_offset_ratio: f32,
    pub name_top_offset_ratio: f32,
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
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct DrawnDialogueDeveloperConfig {
    #[serde(flatten)]
    pub layout: DialogueLayoutConfig,
    pub drawn_top_border_height_ratio: f32,
    pub drawn_background_alpha: u8,
    pub drawn_border_alpha: u8,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct CustomDialogueDeveloperConfig {
    #[serde(flatten)]
    pub layout: DialogueLayoutConfig,
    pub image_x_offset_ratio: f32,
    pub image_y_offset_ratio: f32,
    pub image_width_ratio: f32,
    pub image_height_ratio: f32,
    pub dialogue_box_alpha: f32,
}

impl DialogueLayoutConfig {
    pub(crate) fn original_custom_defaults() -> Self {
        Self {
            dialogue_height_ratio: 0.2,
            logical_x_offset: -30.0,
            name_padding_left_ratio: 0.08,
            text_padding_left_ratio: 0.08,
            centered_text_x_offset_ratio: 0.0,
            name_top_offset_ratio: -0.3,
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
        }
    }
}

impl Default for DialogueLayoutConfig {
    fn default() -> Self {
        // Preserve the values tuned in developer_config.json for the drawn rectangle.
        Self {
            dialogue_height_ratio: 0.2,
            logical_x_offset: -30.0,
            name_padding_left_ratio: 0.09249999,
            text_padding_left_ratio: 0.09249999,
            centered_text_x_offset_ratio: 0.0,
            name_top_offset_ratio: 0.0,
            text_top_offset_ratio: 0.07999993,
            name_font_size_ratio: 0.044,
            text_font_size_ratio: 0.04,
            text_max_width_ratio: 0.95,
            name_stroke_size_ratio: 0.05,
            text_stroke_size_ratio: 0.05,
            name_color_alpha: 100,
            name_stroke_alpha: 0.8,
            name_font: "acme-regular".to_string(),
            text_font: "acme-regular".to_string(),
            thought_font: "HostGroteskLightItalic".to_string(),
        }
    }
}

impl Default for DrawnDialogueDeveloperConfig {
    fn default() -> Self {
        Self {
            layout: DialogueLayoutConfig::default(),
            drawn_top_border_height_ratio: 0.005,
            drawn_background_alpha: 175,
            drawn_border_alpha: 200,
        }
    }
}

impl Default for CustomDialogueDeveloperConfig {
    fn default() -> Self {
        Self {
            layout: DialogueLayoutConfig::original_custom_defaults(),
            image_x_offset_ratio: 0.0,
            image_y_offset_ratio: 0.0,
            image_width_ratio: 1.0,
            image_height_ratio: 1.0,
            dialogue_box_alpha: 1.0,
        }
    }
}


impl Default for GameSettings {
    fn default() -> Self {
        GameSettings {
            master_volume: default_volume(),
            music_volume: default_volume(),
            voice_volume: default_volume(),
            sfx_volume: default_volume(),
            skip_stops_at_choices: true,
            skip_stops_at_movies: true,
            skip_stops_at_unseen: true,
            text_scale: default_text_scale(),
            language: None,
            fullscreen: false,
            auto_advance: false,
            auto_advance_delay_seconds: default_auto_advance_delay(),
            text_speed: 0.0,
        }
    }
}

static SETTINGS: LazyLock<RwLock<GameSettings>> = LazyLock::new(|| RwLock::new(load_settings()));
static DEVELOPER_CONFIG: LazyLock<RwLock<DeveloperConfig>> = LazyLock::new(|| {
    let path = legacy_developer_config_path().unwrap_or_else(developer_config_path);
    RwLock::new(
        std::fs::read_to_string(path)
            .ok()
            .and_then(|contents| serde_json::from_str(&contents).ok())
            .unwrap_or_default(),
    )
});

fn load_settings() -> GameSettings {
    match std::fs::read_to_string(settings_path()) {
        Ok(contents) => serde_json::from_str(&contents).unwrap_or_default(),
        Err(_) => GameSettings::default(),
    }
}

pub fn settings() -> GameSettings {
    SETTINGS.read().unwrap().clone()
}

pub fn developer_config() -> DeveloperConfig {
    DEVELOPER_CONFIG.read().unwrap().clone()
}

pub fn update_developer_config(f: impl FnOnce(&mut DeveloperConfig)) {
    let snapshot = {
        let mut guard = DEVELOPER_CONFIG.write().unwrap();
        f(&mut guard);
        guard.clone()
    };
    let json = match serde_json::to_string_pretty(&snapshot) {
        Ok(json) => json,
        Err(err) => {
            log::warn!("failed to serialize developer config: {}", err);
            return;
        }
    };
    let path = developer_config_path();
    let tmp_path = path.with_extension("json.tmp");
    if let Err(err) =
        std::fs::write(&tmp_path, &json).and_then(|_| std::fs::rename(&tmp_path, &path))
    {
        log::warn!("failed to write developer config: {}", err);
    }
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
            log::warn!("failed to serialize settings: {}", err);
            return;
        }
    };
    let path = settings_path();
    let tmp_path = path.with_extension("json.tmp");
    if let Err(err) =
        std::fs::write(&tmp_path, &json).and_then(|_| std::fs::rename(&tmp_path, &path))
    {
        log::warn!("failed to write settings: {}", err);
    }
}

#[cfg(test)]
mod tests {
    use super::{DeveloperConfig, GameSettings};

    #[test]
    fn legacy_music_volume_migrates_to_the_music_bus() {
        let settings: GameSettings = serde_json::from_str(r#"{"volume":0.35}"#).unwrap();
        assert_eq!(settings.music_volume, 0.35);
        assert_eq!(settings.master_volume, 1.0);
        assert_eq!(settings.voice_volume, 1.0);
        assert_eq!(settings.sfx_volume, 1.0);
    }

    #[test]
    fn skip_stops_at_choices_and_unseen_text_by_default() {
        let defaults = GameSettings::default();
        let migrated: GameSettings = serde_json::from_str("{}").unwrap();

        for settings in [&defaults, &migrated] {
            assert!(settings.skip_stops_at_choices);
            assert!(settings.skip_stops_at_movies);
            assert!(settings.skip_stops_at_unseen);
            assert_eq!(settings.text_scale, 1.0);
        }
    }

    #[test]
    fn repository_developer_config_parses() {
        let config: DeveloperConfig =
            serde_json::from_str(include_str!("../developer_config.json")).unwrap();
        assert!(config.drawn_dialogue.layout.name_font_size_ratio > 0.0);
        assert!(config.custom_dialogue.layout.text_font_size_ratio > 0.0);
        assert!(config.custom_dialogue.image_width_ratio > 0.0);
        assert!(config.custom_dialogue.image_height_ratio > 0.0);
    }

    #[test]
    fn developer_config_without_theme_layouts_migrates_to_an_empty_map() {
        let config: DeveloperConfig = serde_json::from_str("{}").unwrap();
        assert!(config.theme_layouts.is_empty());

        let config: DeveloperConfig = serde_json::from_str(
            r#"{"theme_layouts":{"cinematic":{"text_font_size_ratio":0.05}}}"#,
        )
        .unwrap();
        assert_eq!(
            config.theme_layouts["cinematic"].text_font_size_ratio,
            0.05
        );
        // Unset fields inside an override fall back to the drawn-family defaults.
        assert_eq!(
            config.theme_layouts["cinematic"].name_font,
            super::DialogueLayoutConfig::default().name_font
        );
    }

    #[test]
    fn drawn_and_custom_dialogue_layouts_are_independent() {
        let mut config = DeveloperConfig::default();
        let custom_name_x = config.custom_dialogue.layout.name_padding_left_ratio;
        let custom_text_size = config.custom_dialogue.layout.text_font_size_ratio;

        config.drawn_dialogue.layout.name_padding_left_ratio += 0.25;
        config.drawn_dialogue.layout.text_font_size_ratio += 0.01;

        assert_eq!(
            config.custom_dialogue.layout.name_padding_left_ratio,
            custom_name_x
        );
        assert_eq!(
            config.custom_dialogue.layout.text_font_size_ratio,
            custom_text_size
        );
    }
}
