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
    pub color: [f32; 4],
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
        all_character_stats.insert(character.clone(), CharacterStats { character: character.clone(), character_progress: 0, love: 0, lust: 0, submissiveness: 0, phone_number: false, quests: vec![], color: [255.0, 255.0, 255.0, 1.0] });
    }

    let mut progress = AllCharacterStats { characters: all_character_stats };

    // set default configuration
    set_number_true("Stella", true, &mut progress);
    set_number_true("Mina", true, &mut progress);
    set_number_true("Rose", true, &mut progress);
    set_number_true("Amy", true, &mut progress);

    set_color("Isabel", [86.0, 154.0, 245.0, 0.8], &mut progress);
    set_color("Melissa", [245.0, 86.0, 86.0, 0.8], &mut progress); // Red
    set_color("Esther", [186.0, 85.0, 211.0, 0.8], &mut progress); // Purple
    set_color("Leah", [147.0, 112.0, 219.0, 0.8], &mut progress); // Medium Purple
    set_color("Kathy", [255.0, 165.0, 0.0, 0.8], &mut progress); // Orange
    set_color("Margaret", [255.0, 140.0, 0.0, 0.8], &mut progress); // Dark Orange
    set_color("Thomas", [30.0, 144.0, 255.0, 0.8], &mut progress); // Dodger Blue
    set_color("Sophia", [50.0, 205.0, 50.0, 0.8], &mut progress); // Lime Green
    set_color("Gwen", [238.0, 130.0, 238.0, 0.8], &mut progress); // Violet
    set_color("Jada", [255.0, 215.0, 0.0, 0.8], &mut progress); // Gold
    set_color("Kira", [64.0, 224.0, 208.0, 0.8], &mut progress); // Turquoise
    set_color("Susan", [219.0, 112.0, 147.0, 0.8], &mut progress); // Pale Violet Red
    set_color("Lola", [255.0, 182.0, 193.0, 0.8], &mut progress); // Light Pink
    set_color("Claire", [135.0, 206.0, 235.0, 0.8], &mut progress); // Sky Blue
    
    progress
}


pub fn set_number_true<'a>(character: &str, number: bool, all_character_stats: &'a mut AllCharacterStats) -> &'a AllCharacterStats {
    all_character_stats.characters.get_mut(character).unwrap().phone_number = number;
    all_character_stats
}


pub fn set_color<'a>(character: &str, color: [f32; 4], all_character_stats: &'a mut AllCharacterStats) -> &'a AllCharacterStats {
    all_character_stats.characters.get_mut(character).unwrap().color = color;
    all_character_stats
}

// pub fn get_new_quest(character: &str, quest_id: &str, quest_progress: i32, all_character_stats: &mut AllCharacterStats) -> &mut AllCharacterStats {
//     all_character_stats.characters.get_mut(character).unwrap().quests.push(Quest { quest_id: quest_id.to_string(), quest_progress: quest_progress });
//     all_character_stats
// }