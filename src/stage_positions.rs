use serde::{Deserialize, Serialize};
use std::sync::{OnceLock, RwLock};

use crate::world::Position;

// Named character stage positions, shared by every location. Coordinates are fractions of the
// viewport (0..1), so a position means the same screen spot regardless of the background image
// or its resolution. WorldState converts to background-pixel space at construction.
pub fn config_path() -> std::path::PathBuf {
    crate::paths::game_path("game/stage_positions.json")
}

#[derive(Clone, Serialize, Deserialize, Debug)]
pub struct StagePosition {
    pub name: String,
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    // Normal sprites face right; mirrored sprites face left. Defaults to normal so older
    // stage_positions.json files continue to load unchanged.
    #[serde(default)]
    pub mirrored: bool,
}

#[derive(Clone, Serialize, Deserialize, Debug)]
pub struct StagePositionsConfig {
    pub default: String,
    pub positions: Vec<StagePosition>,
}

impl StagePosition {
    pub fn as_position(&self) -> Position {
        Position {
            x: self.x,
            y: self.y,
            width: self.width,
            height: self.height,
        }
    }
}

// Mirrors the historic editor default [1200, 800, 1500, 900] on a 4000x2250 background, so the
// center slot looks identical to what per-location default_config.json files used to produce.
fn builtin_config() -> StagePositionsConfig {
    let slot = |name: &str, x: f32, mirrored: bool| StagePosition {
        name: name.to_string(),
        x,
        y: 0.3556,
        width: 0.375,
        height: 0.4,
        mirrored,
    };
    StagePositionsConfig {
        default: "center".to_string(),
        positions: vec![
            slot("left", 0.06, false),
            slot("center", 0.3, false),
            slot("right", 0.54, true),
        ],
    }
}

fn store() -> &'static RwLock<StagePositionsConfig> {
    static STORE: OnceLock<RwLock<StagePositionsConfig>> = OnceLock::new();
    STORE.get_or_init(|| {
        let config = match std::fs::read_to_string(config_path()) {
            Ok(content) => match serde_json::from_str::<StagePositionsConfig>(&content) {
                Ok(mut config) => {
                    if config.positions.is_empty() {
                        config = builtin_config();
                    }
                    config
                }
                Err(error) => {
                    log::warn!("Error parsing {}: {}", config_path().display(), error);
                    builtin_config()
                }
            },
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => builtin_config(),
            Err(error) => {
                log::warn!("Error reading {}: {}", config_path().display(), error);
                builtin_config()
            }
        };
        RwLock::new(config)
    })
}

pub fn names() -> Vec<String> {
    store()
        .read()
        .unwrap()
        .positions
        .iter()
        .map(|position| position.name.clone())
        .collect()
}

pub fn contains(name: &str) -> bool {
    store()
        .read()
        .unwrap()
        .positions
        .iter()
        .any(|position| position.name.eq_ignore_ascii_case(name))
}

pub fn default_name() -> String {
    store().read().unwrap().default.clone()
}

pub fn get(name: &str) -> Option<Position> {
    store()
        .read()
        .unwrap()
        .positions
        .iter()
        .find(|position| position.name.eq_ignore_ascii_case(name))
        .map(StagePosition::as_position)
}

pub fn is_mirrored(name: Option<&str>) -> bool {
    let config = store().read().unwrap();
    let wanted = name.unwrap_or(&config.default);
    config
        .positions
        .iter()
        .find(|position| position.name.eq_ignore_ascii_case(wanted))
        .or_else(|| {
            config
                .positions
                .iter()
                .find(|position| position.name.eq_ignore_ascii_case(&config.default))
        })
        .map(|position| position.mirrored)
        .unwrap_or(false)
}

/// Resolve a requested (or defaulted) position name to a concrete slot, guaranteeing that
/// independent activation groups never share a slot: when the wanted slot is already taken the
/// next free slot in config order (wrapping) is used instead. `used` carries the names already
/// handed out for the current room and is updated with the chosen slot.
pub fn resolve(requested: Option<&str>, used: &mut Vec<String>) -> (String, Position) {
    let config = store().read().unwrap();
    let fallback = builtin_config();
    let positions = if config.positions.is_empty() {
        &fallback.positions
    } else {
        &config.positions
    };
    let wanted = requested.unwrap_or(&config.default);
    let start = positions
        .iter()
        .position(|position| position.name.eq_ignore_ascii_case(wanted))
        .unwrap_or_else(|| {
            if requested.is_some() {
                log::warn!(
                    "Unknown stage position '{}', falling back to '{}'",
                    wanted, config.default
                );
            }
            positions
                .iter()
                .position(|position| position.name.eq_ignore_ascii_case(&config.default))
                .unwrap_or(0)
        });
    // Walk from the wanted slot until a free one shows up; a fully occupied room reuses the
    // wanted slot rather than hiding the character.
    let count = positions.len();
    let chosen = (0..count)
        .map(|offset| &positions[(start + offset) % count])
        .find(|position| {
            !used
                .iter()
                .any(|taken| taken.eq_ignore_ascii_case(&position.name))
        })
        .unwrap_or(&positions[start]);
    used.push(chosen.name.clone());
    (chosen.name.clone(), chosen.as_position())
}

pub fn update(name: &str, position: &Position) {
    let mut config = store().write().unwrap();
    if let Some(slot) = config
        .positions
        .iter_mut()
        .find(|slot| slot.name.eq_ignore_ascii_case(name))
    {
        slot.x = position.x;
        slot.y = position.y;
        slot.width = position.width;
        slot.height = position.height;
    }
}

/// Create a new position (dev mode), cloned from the given template slot. Returns its name.
pub fn create_from(template: &str) -> String {
    let mut config = store().write().unwrap();
    let base = config
        .positions
        .iter()
        .find(|slot| slot.name.eq_ignore_ascii_case(template))
        .cloned()
        .unwrap_or_else(|| builtin_config().positions[1].clone());
    let mut index = config.positions.len() + 1;
    let mut name = format!("position_{}", index);
    while config
        .positions
        .iter()
        .any(|slot| slot.name.eq_ignore_ascii_case(&name))
    {
        index += 1;
        name = format!("position_{}", index);
    }
    config.positions.push(StagePosition {
        name: name.clone(),
        // Nudge the copy so it is visibly a separate slot instead of a perfect overlap.
        x: (base.x + 0.05).min(0.95),
        ..base
    });
    name
}

pub fn save_to_disk() {
    let config = store().read().unwrap();
    if let Some(dir) = config_path().parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    match serde_json::to_string_pretty(&*config) {
        Ok(json) => {
            if let Err(error) = std::fs::write(config_path(), json + "\n") {
                log::warn!("Error writing {}: {}", config_path().display(), error);
            } else {
                log::info!("Saved stage positions to {}", config_path().display());
            }
        }
        Err(error) => log::warn!("Error serializing stage positions: {}", error),
    }
}
