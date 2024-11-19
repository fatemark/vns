use std::collections::HashMap;
use serde::{Serialize, Deserialize};

use crate::player::PlayerStats;
use crate::quests::{Quest, Item};

#[derive(Clone, Serialize, Deserialize, Debug)]

pub struct AllCharacterStats {
    pub characters: HashMap<String, CharacterStats>,
}

#[derive(Clone, Serialize, Deserialize, Debug)]
pub struct CharacterStats {
    pub character: String,
    pub character_progress: i32,
    pub love: i32,
    pub lust: i32,
    pub submissiveness: i32,
    pub phone_number: bool,
    pub quests: Vec<Quest>,
}



pub fn get_all_characters() -> Vec<String> {
    vec!["Stella".to_string(), "Mina".to_string(), "Rose".to_string(), "Trucy".to_string(), "Lin".to_string(), "Sophia".to_string(),  
    "Isabel".to_string(), "Susan".to_string(), "Kathy".to_string()]
}



pub fn make_default_progress() -> AllCharacterStats {
    let all_characters = get_all_characters();
    let mut all_character_stats = HashMap::new();
    for character in all_characters {
        all_character_stats.insert(character.clone(), CharacterStats { character: character.clone(), character_progress: 0, love: 0, lust: 0, submissiveness: 0, phone_number: false, quests: vec![] });
    }

    let mut progress = AllCharacterStats { characters: all_character_stats };

    // set default configuration
    set_number_true("Stella", true, &mut progress);
    set_number_true("Mina", true, &mut progress);
    set_number_true("Rose", true, &mut progress);
    set_number_true("Trucy", true, &mut progress);

    progress
}


pub fn set_number_true<'a>(character: &str, number: bool, all_character_stats: &'a mut AllCharacterStats) -> &'a AllCharacterStats {
    all_character_stats.characters.get_mut(character).unwrap().phone_number = number;
    all_character_stats
}

// pub fn get_new_quest(character: &str, quest_id: &str, quest_progress: i32, all_character_stats: &mut AllCharacterStats) -> &mut AllCharacterStats {
//     all_character_stats.characters.get_mut(character).unwrap().quests.push(Quest { quest_id: quest_id.to_string(), quest_progress: quest_progress });
//     all_character_stats
// }