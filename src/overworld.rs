//! The overworld: the screen a player returns to between buildings, picked by world_rules.json
//! `overworld_mode`.
//!
//! - `location` — the overworld is an ordinary location (`world_building`/`world_location`) with
//!   gateways, shown by the same screen as every room.
//! - `tilemap` — an isometric tile map (maps/<new_game.map>.json) with buildings and purchasable
//!   developments.
//! - `pin_map` — a picture with clickable pins, one per destination (see `pinmap.rs`).
//! - any id a game registers with [`register`] (through `Engine::overworld`).
//!
//! Each kind receives `world_rules.json` `overworld_settings` (free-form JSON it validates
//! itself), so a new kind of map never needs engine changes.

use std::sync::{Arc, LazyLock, RwLock};

use ggez::{Context, GameResult};

use crate::game_config::GameConfig;
use crate::image_cache::ImageCache;
use crate::player::Player;
use crate::GameState;

/// Builds the overworld screen for the current player from `overworld_settings`.
pub type OverworldFactory = fn(
    &mut Context,
    &mut ImageCache,
    &Player,
    &serde_json::Value,
) -> GameResult<Box<dyn GameState>>;

/// Checks `overworld_settings` (and anything else the kind needs) at startup.
pub(crate) type OverworldValidator = Arc<dyn Fn(&GameConfig, &mut Vec<String>) + Send + Sync>;

#[derive(Clone)]
pub(crate) struct OverworldKind {
    pub id: String,
    pub create: OverworldFactory,
    pub validate: OverworldValidator,
}

impl OverworldKind {
    /// A kind whose validation only needs its own `overworld_settings`, which is all a game's
    /// registered kind can see.
    pub(crate) fn with_settings_check(
        id: &str,
        create: OverworldFactory,
        check: fn(&serde_json::Value) -> Result<(), String>,
    ) -> Self {
        Self {
            id: id.to_string(),
            create,
            validate: Arc::new(move |config, errors| {
                if let Err(error) = check(&config.world_rules.overworld_settings) {
                    errors.push(format!("world_rules.json overworld_settings: {}", error));
                }
            }),
        }
    }
}

/// The mode where the overworld is a regular location rather than a screen of its own.
pub(crate) const LOCATION_MODE: &str = "location";

static KINDS: LazyLock<RwLock<Vec<OverworldKind>>> = LazyLock::new(|| {
    RwLock::new(vec![
        OverworldKind {
            id: "tilemap".to_string(),
            create: |ctx, image_cache, player, _settings| {
                crate::tilemapstate::prefetch_tile_images(image_cache);
                Ok(Box::new(crate::tilemapstate::TileMapState::new(ctx, player)?))
            },
            validate: Arc::new(crate::tilemapstate::validate_overworld),
        },
        OverworldKind {
            id: "pin_map".to_string(),
            create: |_ctx, _image_cache, player, settings| {
                Ok(Box::new(crate::pinmap::PinMapState::new(player, settings)?))
            },
            validate: Arc::new(crate::pinmap::validate_overworld),
        },
    ])
});

/// Adds (or replaces) an overworld kind. Call before the game starts.
pub(crate) fn register(kind: OverworldKind) {
    let mut kinds = KINDS.write().unwrap();
    kinds.retain(|existing| existing.id != kind.id);
    kinds.push(kind);
}

pub(crate) fn find(id: &str) -> Option<OverworldKind> {
    KINDS
        .read()
        .unwrap()
        .iter()
        .find(|kind| kind.id == id)
        .cloned()
}

pub(crate) fn known_ids() -> Vec<String> {
    let mut ids: Vec<String> = KINDS
        .read()
        .unwrap()
        .iter()
        .map(|kind| kind.id.clone())
        .collect();
    ids.push(LOCATION_MODE.to_string());
    ids
}

/// The configured overworld screen.
pub(crate) fn create(
    ctx: &mut Context,
    image_cache: &mut ImageCache,
    player: &Player,
) -> GameResult<Box<dyn GameState>> {
    let rules = &crate::game_config::get().world_rules;
    let kind = find(&rules.overworld_mode).ok_or_else(|| {
        ggez::GameError::CustomError(format!(
            "overworld mode '{}' is not registered",
            rules.overworld_mode
        ))
    })?;
    (kind.create)(ctx, image_cache, player, &rules.overworld_settings)
}

/// Startup validation of the configured mode and its settings.
pub(crate) fn validate(config: &GameConfig, errors: &mut Vec<String>) {
    let mode = &config.world_rules.overworld_mode;
    if mode == LOCATION_MODE {
        return;
    }
    match find(mode) {
        Some(kind) => (kind.validate)(config, errors),
        None => errors.push(format!(
            "world_rules.json: unknown overworld_mode '{}' (known: {})",
            mode,
            known_ids().join(", ")
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn never_created(
        _ctx: &mut Context,
        _image_cache: &mut ImageCache,
        _player: &Player,
        _settings: &serde_json::Value,
    ) -> GameResult<Box<dyn GameState>> {
        unreachable!("validation never builds the screen")
    }

    #[test]
    fn a_registered_kind_validates_its_own_settings() {
        register(OverworldKind::with_settings_check(
            "test_hex_map",
            never_created,
            |settings| match settings.get("size") {
                Some(_) => Ok(()),
                None => Err("size is required".to_string()),
            },
        ));
        assert!(known_ids().contains(&"test_hex_map".to_string()));

        let mut config = crate::game_config::get().clone();
        config.world_rules.overworld_mode = "test_hex_map".to_string();
        config.world_rules.overworld_settings = serde_json::json!({});
        let mut errors = Vec::new();
        validate(&config, &mut errors);
        assert_eq!(
            errors,
            vec!["world_rules.json overworld_settings: size is required".to_string()]
        );

        config.world_rules.overworld_settings = serde_json::json!({ "size": 12 });
        let mut errors = Vec::new();
        validate(&config, &mut errors);
        assert!(errors.is_empty(), "{:?}", errors);

        config.world_rules.overworld_mode = "no_such_map".to_string();
        let mut errors = Vec::new();
        validate(&config, &mut errors);
        assert!(errors[0].contains("unknown overworld_mode 'no_such_map'"));
    }
}
