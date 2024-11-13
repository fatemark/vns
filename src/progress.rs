use std::collections::HashMap;
use serde::{Serialize, Deserialize};

#[derive(Debug, Clone)]

pub struct AllCharacterStats {
    characters: HashMap<String, CharacterStats>,
}

#[derive(Clone, Serialize, Deserialize, Debug)]
pub struct CharacterStats {
    progress: HashMap<String, i32>,
}

fn new_progress_columns() -> CharacterStats {
    let mut progress = HashMap::new();
    
    // Add default progress traits
    progress.insert("love".to_string(), 0);
    progress.insert("hate".to_string(), 0); 
    progress.insert("strength".to_string(), 0); 

    
    CharacterStats {
        progress
    }
}

fn new_all_characters() -> Vec<String> {
        let mut characters = Vec::new();
        
    // Add default progress traits
    characters.push("Sophia".to_string());
    characters.push("Isabel".to_string());
    characters
}


pub fn get_all_character_stats() -> Result<HashMap<String, CharacterStats>, Box<dyn std::error::Error>> {
    let mut all_character_stats = HashMap::new();
    let default_stats = new_progress_columns();
    
    // Get list of default characters
    let characters = new_all_characters();
    
    // Create default stats for each character
    for character in characters {
        all_character_stats.insert(character, default_stats.clone());
    }

    Ok(all_character_stats)
}


