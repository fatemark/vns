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
    vec![
        // mc family
        "Stella".to_string(),
        "Amy".to_string(), 
        "Rose".to_string(), 

        // mc step family
        "Mina".to_string(), 
        "Trucy".to_string(),

        // students
        // lin family
        "Lin".to_string(),

        // lisa family
        "Lisa".to_string(),

        // isabel family
        "Isabel".to_string(),

        // esther family
        "Esther".to_string(),
        "Leah".to_string(),

        // melissa family
        "Melissa".to_string(),

        // kathy family
        "Kathy".to_string(),
        "Margaret".to_string(),
        "Thomas".to_string(),

        // teachers
        "Sophia".to_string(),
        "Gwen".to_string(),
        "Jada".to_string(),
        "Kira".to_string(),
        
        // hospital
        "Susan".to_string(),
        
        // others
        "Lola".to_string(),
        "Claire".to_string(),
        
         ]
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
    set_number_true("Amy", true, &mut progress);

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