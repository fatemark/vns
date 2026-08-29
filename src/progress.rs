use serde::{Deserialize, Serialize};
use std::collections::HashMap;

use crate::reward::Consequence;

#[derive(Clone, Serialize, Deserialize, Debug)]

pub struct AllCharacterStats {
    pub characters: HashMap<String, CharacterStats>,
}

#[derive(Clone, Serialize, Deserialize, Debug)]
pub struct CharacterStats {
    pub character: String,
    pub character_progress: i32,
    pub phone_number: bool,
    pub color: [f32; 4],
    pub working: Option<String>,
    pub quality: Option<u8>,
    pub change_stats: CharacterChangeStats,
}

#[derive(Clone, Serialize, Deserialize, Debug)]
pub struct CharacterChangeStats {
    pub love: i32,
    pub lust: i32,
    pub energy: i32,
    pub submissiveness: i32,
}

impl Default for CharacterStats {
    fn default() -> Self {
        CharacterStats {
            character: "".to_string(),
            character_progress: 0,
            phone_number: false,
            color: [255.0, 255.0, 255.0, 1.0],
            working: None,
            quality: None,
            change_stats: CharacterChangeStats {
                love: 0,
                lust: 0,
                energy: 60,
                submissiveness: 0,
            },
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
    let characters = crate::game_config::get()
        .characters
        .characters
        .iter()
        .filter(|definition| definition.tracked)
        .map(|definition| {
            let stats = &definition.stats;
            (
                definition.display_name.clone(),
                CharacterStats {
                    character: definition.display_name.clone(),
                    character_progress: stats.progress,
                    phone_number: definition.initially_contactable,
                    color: definition.color,
                    working: stats.working.clone(),
                    quality: stats.quality,
                    change_stats: CharacterChangeStats {
                        love: stats.love,
                        lust: stats.lust,
                        energy: stats.energy,
                        submissiveness: stats.submissiveness,
                    },
                },
            )
        })
        .collect();
    AllCharacterStats { characters }
}

pub fn set_number_true(character: &str, all_character_stats: &mut AllCharacterStats) {
    let character_lowercase = character.to_lowercase();
    if let Some((_, stats)) = all_character_stats
        .characters
        .iter_mut()
        .find(|(key, _)| key.to_lowercase() == character_lowercase)
    {
        stats.phone_number = true;
    }
}

#[allow(dead_code)] // Public mutation helper retained for game-specific progress effects.
pub fn set_color<'a>(
    character: &str,
    color: [f32; 4],
    all_character_stats: &'a mut AllCharacterStats,
) -> &'a AllCharacterStats {
    all_character_stats
        .characters
        .get_mut(character)
        .unwrap()
        .color = color;
    all_character_stats
}

pub fn check_color(character: &str, all_character_stats: &AllCharacterStats) -> [f32; 4] {
    let character_lowercase = character.to_lowercase();
    all_character_stats
        .characters
        .iter()
        .find(|(key, _)| key.to_lowercase() == character_lowercase)
        .map(|(_, stats)| stats.color)
        .unwrap_or([255.0, 255.0, 255.0, 1.0]) // Default white color if character not found
}

pub fn apply_consequences(
    all_character_stats: &mut AllCharacterStats,
    consequences: Vec<Consequence>,
) {
    // Group consequences by character and stat type
    let mut grouped_changes: HashMap<String, HashMap<String, i32>> = HashMap::new();

    // Combine consequences for each character by stat type
    for consequence in consequences {
        let stat_changes = grouped_changes
            .entry(consequence.character.clone())
            .or_default();

        let current_change = stat_changes.entry(consequence.stat.clone()).or_insert(0);
        *current_change += consequence.change;
    }

    // Apply combined changes to character stats
    for (character, stat_changes) in grouped_changes {
        // Case-insensitive character lookup
        let character_lowercase = character.to_lowercase();
        let existing_character = all_character_stats
            .characters
            .keys()
            .find(|key| key.to_lowercase() == character_lowercase)
            .cloned();

        // Dialogue scripts should never create schema entries through a typo. Character
        // registration belongs to game-data initialization, not consequence application.
        if existing_character.is_none() {
            eprintln!(
                "dialogue consequence references unknown character '{}'",
                character
            );
            continue;
        }

        // Now apply the changes to the character (use the existing key if found)
        let char_key = existing_character.unwrap();
        if let Some(character_stats) = all_character_stats.characters.get_mut(&char_key) {
            // Apply each stat change
            for (stat, change) in stat_changes {
                match stat.to_lowercase().as_str() {
                    "love" => {
                        character_stats.change_stats.love =
                            (character_stats.change_stats.love + change).clamp(0, 100);
                    }
                    "lust" => {
                        character_stats.change_stats.lust =
                            (character_stats.change_stats.lust + change).clamp(0, 100);
                    }
                    "submissiveness" => {
                        character_stats.change_stats.submissiveness =
                            (character_stats.change_stats.submissiveness + change).clamp(0, 100);
                    }
                    "energy" => {
                        character_stats.change_stats.energy =
                            (character_stats.change_stats.energy + change).clamp(0, 100);
                    }
                    _ => {
                        eprintln!(
                            "dialogue consequence references unknown stat '{}' for '{}'",
                            stat, character
                        );
                    }
                }
            }
        }
    }
}
