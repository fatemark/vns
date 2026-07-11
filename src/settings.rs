use std::sync::{LazyLock, RwLock};

use serde::{Deserialize, Serialize};

const SETTINGS_PATH: &str = "settings.json";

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

fn load_settings() -> GameSettings {
    match std::fs::read_to_string(SETTINGS_PATH) {
        Ok(contents) => serde_json::from_str(&contents).unwrap_or_default(),
        Err(_) => GameSettings::default(),
    }
}

pub fn settings() -> GameSettings {
    SETTINGS.read().unwrap().clone()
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
