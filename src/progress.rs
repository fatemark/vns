use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};

use crate::reward::Consequence;

// Per-character progress, keyed by the character's (lowercase) id from characters.json. Look
// characters up through `find`/`find_mut`, which also accept an alias or the display name.
#[derive(Clone, Serialize, Deserialize, Debug, Default)]
pub struct AllCharacterStats {
    pub characters: HashMap<String, CharacterStats>,
}

#[derive(Clone, Serialize, Deserialize, Debug, Default)]
pub struct CharacterStats {
    // Display name, kept for the phone UI.
    pub character: String,
    pub character_progress: i32,
    pub phone_number: bool,
    pub color: [f32; 4],
    pub working: Option<String>,
    pub quality: Option<u8>,
    // Value of every stat declared in presentation.json `stats`, by stat id.
    #[serde(alias = "change_stats", default)]
    pub stats: BTreeMap<String, i32>,
}

impl CharacterStats {
    pub fn stat(&self, stat: &str) -> i32 {
        self.stats
            .get(&stat.to_ascii_lowercase())
            .copied()
            .unwrap_or_else(|| crate::game_config::stat_default(stat))
    }

    /// Adds `delta` to a stat, clamped to the stat's configured limits. Returns the applied
    /// change.
    pub fn change_stat(&mut self, stat: &str, delta: i32) -> i32 {
        let stat = stat.to_ascii_lowercase();
        let (min, max) = crate::game_config::stat_limits(&stat);
        let before = self.stat(&stat);
        let after = before.saturating_add(delta).clamp(min, max);
        self.stats.insert(stat, after);
        after - before
    }
}

impl AllCharacterStats {
    pub fn find(&self, who: &str) -> Option<&CharacterStats> {
        let key = self.key_for(who)?;
        self.characters.get(&key)
    }

    pub fn find_mut(&mut self, who: &str) -> Option<&mut CharacterStats> {
        let key = self.key_for(who)?;
        self.characters.get_mut(&key)
    }

    // The map key for an id, alias or display name.
    fn key_for(&self, who: &str) -> Option<String> {
        if let Some(id) = crate::game_config::character_id(who) {
            if self.characters.contains_key(&id) {
                return Some(id);
            }
        }
        self.characters
            .iter()
            .find(|(key, stats)| key.eq_ignore_ascii_case(who) || stats.character.eq_ignore_ascii_case(who))
            .map(|(key, _)| key.clone())
    }

    /// Characters whose phone number the player has, in characters.json order.
    pub fn contacts(&self) -> Vec<&CharacterStats> {
        crate::game_config::get()
            .characters
            .characters
            .iter()
            .filter_map(|definition| self.characters.get(&definition.id.to_ascii_lowercase()))
            .filter(|stats| stats.phone_number)
            .collect()
    }

    /// Adds characters and stats introduced to the configuration after a save was made, and
    /// clamps values to changed limits.
    pub fn reconcile_with_config(&mut self) {
        let defaults = make_default_progress();
        for (id, default) in defaults.characters {
            let entry = self.characters.entry(id).or_insert_with(|| default.clone());
            entry.character = default.character.clone();
            for (stat, value) in default.stats {
                entry.stats.entry(stat).or_insert(value);
            }
            let stats: Vec<String> = entry.stats.keys().cloned().collect();
            for stat in stats {
                let (min, max) = crate::game_config::stat_limits(&stat);
                if let Some(value) = entry.stats.get_mut(&stat) {
                    *value = (*value).clamp(min, max);
                }
            }
        }
    }
}

#[allow(dead_code)] // Public query helper retained for game-specific progress screens.
pub fn get_all_characters() -> Vec<String> {
    crate::game_config::get()
        .characters
        .characters
        .iter()
        .filter(|character| character.tracked)
        .map(|character| character.display_name.clone())
        .collect()
}

pub fn make_default_progress() -> AllCharacterStats {
    let config = crate::game_config::get();
    let characters = config
        .characters
        .characters
        .iter()
        .filter(|definition| definition.tracked)
        .map(|definition| {
            let configured = &definition.stats;
            let stats = config
                .presentation
                .stats
                .iter()
                .map(|stat| {
                    let id = stat.id.to_ascii_lowercase();
                    let value = configured
                        .values
                        .iter()
                        .find(|(key, _)| key.eq_ignore_ascii_case(&id))
                        .map(|(_, value)| *value)
                        .unwrap_or_else(|| crate::game_config::stat_default(&id));
                    let (min, max) = crate::game_config::stat_limits(&id);
                    (id, value.clamp(min, max))
                })
                .collect();
            (
                definition.id.to_ascii_lowercase(),
                CharacterStats {
                    character: definition.display_name.clone(),
                    character_progress: configured.progress,
                    phone_number: definition.initially_contactable,
                    color: definition.color,
                    working: configured.working.clone(),
                    quality: configured.quality,
                    stats,
                },
            )
        })
        .collect();
    AllCharacterStats { characters }
}

pub fn set_number_true(character: &str, all_character_stats: &mut AllCharacterStats) {
    if let Some(stats) = all_character_stats.find_mut(character) {
        stats.phone_number = true;
    }
}

pub fn check_color(character: &str, all_character_stats: &AllCharacterStats) -> [f32; 4] {
    all_character_stats
        .find(character)
        .map(|stats| stats.color)
        .unwrap_or([255.0, 255.0, 255.0, 1.0]) // Default white color if character not found
}

/// Applies resolved (already rolled) stat changes. Returns the change actually applied per
/// (character id, stat), after clamping to each stat's limits. Unknown characters or stats are
/// reported and skipped; the linter rejects them in scripts.
pub fn apply_consequences(
    all_character_stats: &mut AllCharacterStats,
    consequences: &[Consequence],
) -> Vec<((String, String), i32)> {
    let mut applied = Vec::new();
    for consequence in consequences {
        if !crate::game_config::is_stat(&consequence.stat) {
            log::warn!(
                "consequence references unknown stat '{}' for '{}'",
                consequence.stat,
                consequence.character
            );
            continue;
        }
        let Some(stats) = all_character_stats.find_mut(&consequence.character) else {
            log::warn!(
                "consequence references unknown character '{}'",
                consequence.character
            );
            continue;
        };
        let delta = stats.change_stat(&consequence.stat, consequence.change);
        let id = crate::game_config::character_id(&consequence.character)
            .unwrap_or_else(|| consequence.character.to_ascii_lowercase());
        applied.push(((id, consequence.stat.to_ascii_lowercase()), delta));
    }
    applied
}
