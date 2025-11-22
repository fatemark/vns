use std::collections::HashMap;
use serde::{Serialize, Deserialize};

use crate::player::PlayerStats;
use crate::quests::{Quest, Item};
use crate::dialogue::Consequence;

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
        CharacterStats { character: "".to_string(), character_progress: 0, phone_number: false, color: [255.0, 255.0, 255.0, 1.0], working: None, quality: None, change_stats: CharacterChangeStats { love: 0, lust: 0, energy: 60, submissiveness: 0 } }
    }
}



pub fn get_all_characters() -> Vec<String> {
    vec![
        // mc family
        "Stella".to_string(),
        "Amy".to_string(), 
        "Rose".to_string(), 
        "Sarah".to_string(), // Their maid
        "Trudy".to_string(), // mc's grandma, Rose's mother
        "Grandma".to_string(), // mc's other grandma, his father's mother

        // amy's friends
        "Ashley".to_string(),
        "Tyffany".to_string(),

        // mc step family
        "Mina".to_string(), // daughter of mc's father and Trucy
        "Puck".to_string(), // daughter of Trucy and Bryan
        "Trucy".to_string(),
        "Bryan".to_string(), // Trucy's husband


        // susie family
        "Susie".to_string(),
        "Livia".to_string(), // Susie's adopted daughter
        "Kasmi".to_string(), // Susie's adopted son

        // students
        // lin family
        "Lin".to_string(),
        "Hana".to_string(), // Lin's siter, works for the mayor
        "Soo".to_string(), // Lin's mom
        "Kun".to_string(), // Lin's dad

        // lisa family
        "Lisa".to_string(),   // stuck up rich girl, bully
        "Casey".to_string(), // Lisa's older sister, Mina's friend
        "Ella".to_string(), // Their mom

        // isabel family
        "Isabel".to_string(),
        "Lola".to_string(), // Isabel's sister
        "Lila".to_string(), // Isabel's sister
        "Liselot".to_string(), // Isabel's mom
        "Charlotte".to_string(), // Isabel's other mom. They made children with sperm donors

        // esther family
        "Esther".to_string(),
        "Ruth".to_string(), // Esther's older sister
        "Leah".to_string(), // Their mom

        // melissa family
        "Melissa".to_string(),
        "Alondra".to_string(), // Melissa's older sister
        "Carmen".to_string(), // Their mom, police officer

        // Tom family
        "Tom".to_string(),

        // Luke family
        "Luke".to_string(),
        "Frank".to_string(), // Luke's brother
        "Naomi".to_string(), // Luke's mom, works for the mayor

        // kathy family
        "Kathy".to_string(),
        "Margaret".to_string(),
        "Thomas".to_string(),

        // Everly family
        "Everly".to_string(),
        "Stace".to_string(), // Everly's sister
        "Elly".to_string(), // Everly's mom
        "Evelyn".to_string(), // Everly's grandma

        // teachers
        "Sophia".to_string(), // Spanish teacher
        "Gwen".to_string(), // Arts and crafts teacher
        "Jada".to_string(), // Math teacher, very bad at math
        "Kira".to_string(),
        "Ada".to_string(), // Head of the school
        "Stephany".to_string(),
        "Janitor".to_string(),
        
        // hospital
        "Susan".to_string(), // doctor
        "Molly".to_string(), // nurse

        // City hall
        "Ava".to_string(), // Mayor
        "Debby".to_string(), // Police officer
        "Maddy".to_string(), // City hall intern

        


        // Ardulin
        // draconis
        // junior
        "Abigail".to_string(),
        "Alia".to_string(),
        "Bella".to_string(),
        "Dorian".to_string(),
        "Elanor".to_string(),
        "Elena".to_string(),
        "Elizabeth".to_string(),
        "Emi".to_string(),
        "Sophie".to_string(),
        // Senior
        "Ardo".to_string(),
        "Bellatrix".to_string(),
        "Circe".to_string(),
        "Efreia".to_string(),
        "Elayne".to_string(),
        "Karina".to_string(),
        "Layla".to_string(),
        "Lileia".to_string(),

        // leonis
        // junior
        "Joy".to_string(),
        // Senior
        "Arham".to_string(),
        "Elda".to_string(),
        "Kutsia".to_string(),

        // Serpentis
        // junior
        "Anika".to_string(),
        "Aria".to_string(),
        "Avery".to_string(),
        "Claire".to_string(),
        "Elfi".to_string(),
        "Elise".to_string(),
        "Emera".to_string(),
        // Senior
        "Alida".to_string(),
        "Beau".to_string(),
        "Elika".to_string(),
        "Eloise".to_string(),
        "Maron".to_string(),
        "Olga".to_string(),

        // Ursus
        // junior
        "Bell".to_string(),
        "Daphne".to_string(),
        "Delphine".to_string(),
        "Eldi".to_string(),
        "Elphin".to_string(),
        "Enna".to_string(),
        "Erika".to_string(),
        "Eva".to_string(),
        "Francine".to_string(),
        "Frieda".to_string(),
        "Georgia".to_string(),
        "Jackie".to_string(),
        "Josephine".to_string(),
        "Lilith".to_string(),
        "Maud".to_string(),
        "Peggy".to_string(),
        "Penelope".to_string(),
        "Phoebe".to_string(),
        "Tecla".to_string(),
        // Senior
        "Celine".to_string(),
        "Greta".to_string(),
        "Mary".to_string(),
        "Petra".to_string(),
        "Ron".to_string(),
        "Simone".to_string(),
        "Soriya".to_string(),
        "Tracy".to_string(),
        "Ninei".to_string(),


        // mall
        "Leslie".to_string(),


        
        
         ]
}



pub fn make_default_progress() -> AllCharacterStats {
    let all_characters = get_all_characters();
    let mut all_character_stats = HashMap::new();
    for character in all_characters {
        all_character_stats.insert(character.clone(), CharacterStats { character: character.clone(), ..Default::default()});
    }

    let mut progress = AllCharacterStats { characters: all_character_stats };

    // set default configuration


    set_color("Isabel", [86.0, 154.0, 245.0, 255.0], &mut progress);
    set_color("Melissa", [245.0, 86.0, 86.0, 255.0], &mut progress); // Red
    set_color("Esther", [186.0, 85.0, 211.0, 255.0], &mut progress); // Purple
    set_color("Leah", [147.0, 112.0, 219.0, 255.0], &mut progress); // Medium Purple
    set_color("Kathy", [255.0, 165.0, 0.0, 255.0], &mut progress); // Orange
    set_color("Margaret", [255.0, 140.0, 0.0, 255.0], &mut progress); // Dark Orange
    set_color("Thomas", [30.0, 144.0, 255.0, 255.0], &mut progress); // Dodger Blue
    set_color("Sophia", [50.0, 205.0, 50.0, 255.0], &mut progress); // Lime Green
    set_color("Gwen", [238.0, 130.0, 238.0, 255.0], &mut progress); // Violet
    set_color("Jada", [255.0, 215.0, 0.0, 255.0], &mut progress); // Gold
    set_color("Kira", [64.0, 224.0, 208.0, 255.0], &mut progress); // Turquoise
    set_color("Susan", [219.0, 112.0, 147.0, 255.0], &mut progress); // Pale Violet Red
    set_color("Lola", [255.0, 182.0, 193.0, 255.0], &mut progress); // Light Pink
    set_color("Claire", [135.0, 206.0, 235.0, 255.0], &mut progress); // Sky Blue
    
    // MC Family
    set_color("Stella", [255.0, 192.0, 203.0, 255.0], &mut progress); // Pink
    set_color("Amy", [255.0, 127.0, 80.0, 255.0], &mut progress); // Coral
    set_color("Rose", [255.0, 105.0, 180.0, 255.0], &mut progress); // Hot Pink
    set_color("Sarah", [176.0, 196.0, 222.0, 255.0], &mut progress); // Light Steel Blue
    set_color("Trudy", [221.0, 160.0, 221.0, 255.0], &mut progress); // Plum
    set_color("Grandma", [244.0, 164.0, 96.0, 255.0], &mut progress); // Sandy Brown

    // Amy's friends
    set_color("Ashley", [255.0, 127.0, 80.0, 255.0], &mut progress); // Coral
    set_color("Tyffany", [255.0, 105.0, 180.0, 255.0], &mut progress); // Hot Pink

    // Step Family
    set_color("Mina", [123.0, 104.0, 238.0, 255.0], &mut progress); // Medium Slate Blue
    set_color("Puck", [175.0, 238.0, 238.0, 255.0], &mut progress); // Pale Turquoise
    set_color("Trucy", [218.0, 112.0, 214.0, 255.0], &mut progress); // Orchid
    set_color("Bryan", [100.0, 149.0, 237.0, 255.0], &mut progress); // Cornflower Blue

    // Susie Family
    set_color("Susie", [255.0, 20.0, 147.0, 255.0], &mut progress); // Deep Pink
    set_color("Livia", [240.0, 128.0, 128.0, 255.0], &mut progress); // Light Coral
    set_color("Kasmi", [70.0, 130.0, 180.0, 255.0], &mut progress); // Steel Blue

    // Lin Family
    set_color("Lin", [216.0, 191.0, 216.0, 255.0], &mut progress); // Thistle
    set_color("Hana", [255.0, 160.0, 122.0, 255.0], &mut progress); // Light Salmon
    set_color("Soo", [173.0, 216.0, 230.0, 255.0], &mut progress); // Light Blue
    set_color("Kun", [144.0, 238.0, 144.0, 255.0], &mut progress); // Light Green

    // Lisa Family
    set_color("Lisa", [255.0, 110.0, 180.0, 255.0], &mut progress); // Hot Pink
    set_color("Casey", [135.0, 206.0, 250.0, 255.0], &mut progress); // Light Sky Blue
    set_color("Ella", [221.0, 160.0, 221.0, 255.0], &mut progress); // Plum

    // Isabel Family
    set_color("Lila", [240.0, 230.0, 140.0, 255.0], &mut progress); // Khaki
    set_color("Liselot", [176.0, 224.0, 230.0, 255.0], &mut progress); // Powder Blue
    set_color("Charlotte", [255.0, 218.0, 185.0, 255.0], &mut progress); // Peach Puff

    // Esther Family
    set_color("Ruth", [221.0, 160.0, 221.0, 255.0], &mut progress); // Plum

    // Melissa Family
    set_color("Alondra", [255.0, 99.0, 71.0, 255.0], &mut progress); // Tomato
    set_color("Carmen", [199.0, 21.0, 133.0, 255.0], &mut progress); // Medium Violet Red

    // Tom Family
    set_color("Tom", [100.0, 149.0, 237.0, 255.0], &mut progress); // Cornflower Blue

    // Everly Family
    set_color("Elly", [199.0, 21.0, 133.0, 255.0], &mut progress); // Medium Violet Red
    set_color("Evelyn", [106.0, 90.0, 205.0, 255.0], &mut progress); // Slate Blue
    set_color("Everly", [148.0, 0.0, 211.0, 255.0], &mut progress); // Dark Violet
    set_color("Stace", [148.0, 0.0, 211.0, 255.0], &mut progress); // Dark Violet

    // Luke Family
    set_color("Luke", [72.0, 209.0, 204.0, 255.0], &mut progress); // Medium Turquoise
    set_color("Frank", [106.0, 90.0, 205.0, 255.0], &mut progress); // Slate Blue
    set_color("Naomi", [218.0, 112.0, 214.0, 255.0], &mut progress); // Orchid

    // Teachers
    set_color("Ada", [95.0, 158.0, 160.0, 255.0], &mut progress); // Cadet Blue
    set_color("Stephany", [216.0, 191.0, 216.0, 255.0], &mut progress); // Thistle
    set_color("Janitor", [169.0, 169.0, 169.0, 255.0], &mut progress); // Dark Gray

    // Hospital
    set_color("Molly", [255.0, 192.0, 203.0, 255.0], &mut progress); // Pink

    // City Hall
    set_color("Ava", [218.0, 112.0, 214.0, 255.0], &mut progress); // Orchid
    set_color("Debby", [70.0, 130.0, 180.0, 255.0], &mut progress); // Steel Blue
    set_color("Maddy", [221.0, 160.0, 221.0, 255.0], &mut progress); // Plum

    // Ardulin - Draconis (Warm colors: reds, oranges, golds)
    // Junior
    set_color("Abigail", [255.0, 69.0, 0.0, 255.0], &mut progress); // Red-Orange
    set_color("Alia", [255.0, 140.0, 0.0, 255.0], &mut progress); // Dark Orange
    set_color("Bella", [255.0, 99.0, 71.0, 255.0], &mut progress); // Tomato
    set_color("Dorian", [233.0, 150.0, 122.0, 255.0], &mut progress); // Dark Salmon
    set_color("Elanor", [255.0, 127.0, 80.0, 255.0], &mut progress); // Coral
    set_color("Elena", [250.0, 128.0, 114.0, 255.0], &mut progress); // Salmon
    set_color("Elizabeth", [255.0, 160.0, 122.0, 255.0], &mut progress); // Light Salmon
    set_color("Emi", [255.0, 218.0, 185.0, 255.0], &mut progress); // Peach Puff
    set_color("Sophie", [255.0, 228.0, 181.0, 255.0], &mut progress); // Moccasin
    // Senior
    set_color("Ardo", [178.0, 34.0, 34.0, 255.0], &mut progress); // Firebrick
    set_color("Bellatrix", [220.0, 20.0, 60.0, 255.0], &mut progress); // Crimson
    set_color("Circe", [255.0, 215.0, 0.0, 255.0], &mut progress); // Gold
    set_color("Efreia", [184.0, 134.0, 11.0, 255.0], &mut progress); // Dark Goldenrod
    set_color("Elayne", [205.0, 92.0, 92.0, 255.0], &mut progress); // Indian Red
    set_color("Karina", [240.0, 128.0, 128.0, 255.0], &mut progress); // Light Coral
    set_color("Layla", [255.0, 160.0, 122.0, 255.0], &mut progress); // Light Salmon
    set_color("Lileia", [255.0, 165.0, 0.0, 255.0], &mut progress); // Orange

    // Ardulin - Leonis (Earth tones: browns, greens)
    // Junior
    set_color("Joy", [107.0, 142.0, 35.0, 255.0], &mut progress); // Olive Drab
    // Senior
    set_color("Arham", [85.0, 107.0, 47.0, 255.0], &mut progress); // Dark Olive Green
    set_color("Elda", [154.0, 205.0, 50.0, 255.0], &mut progress); // Yellow Green
    set_color("Kutsia", [128.0, 128.0, 0.0, 255.0], &mut progress); // Olive

    // Ardulin - Serpentis (Cool colors: blues, teals)
    // Junior
    set_color("Anika", [0.0, 191.0, 255.0, 255.0], &mut progress); // Deep Sky Blue
    set_color("Aria", [30.0, 144.0, 255.0, 255.0], &mut progress); // Dodger Blue
    set_color("Avery", [135.0, 206.0, 250.0, 255.0], &mut progress); // Light Sky Blue
    set_color("Claire", [176.0, 224.0, 230.0, 255.0], &mut progress); // Powder Blue
    set_color("Elfi", [173.0, 216.0, 230.0, 255.0], &mut progress); // Light Blue
    set_color("Elise", [0.0, 206.0, 209.0, 255.0], &mut progress); // Dark Turquoise
    set_color("Emera", [72.0, 209.0, 204.0, 255.0], &mut progress); // Medium Turquoise
    // Senior
    set_color("Alida", [0.0, 139.0, 139.0, 255.0], &mut progress); // Dark Cyan
    set_color("Beau", [95.0, 158.0, 160.0, 255.0], &mut progress); // Cadet Blue
    set_color("Elika", [70.0, 130.0, 180.0, 255.0], &mut progress); // Steel Blue
    set_color("Eloise", [100.0, 149.0, 237.0, 255.0], &mut progress); // Cornflower Blue
    set_color("Maron", [25.0, 25.0, 112.0, 255.0], &mut progress); // Midnight Blue
    set_color("Olga", [65.0, 105.0, 225.0, 255.0], &mut progress); // Royal Blue

    // Ardulin - Ursus (Purple and pink hues)
    // Junior
    set_color("Bell", [218.0, 112.0, 214.0, 255.0], &mut progress); // Orchid
    set_color("Daphne", [221.0, 160.0, 221.0, 255.0], &mut progress); // Plum
    set_color("Delphine", [238.0, 130.0, 238.0, 255.0], &mut progress); // Violet
    set_color("Eldi", [255.0, 0.0, 255.0, 255.0], &mut progress); // Magenta
    set_color("Elphin", [255.0, 20.0, 147.0, 255.0], &mut progress); // Deep Pink
    set_color("Enna", [199.0, 21.0, 133.0, 255.0], &mut progress); // Medium Violet Red
    set_color("Erika", [219.0, 112.0, 147.0, 255.0], &mut progress); // Pale Violet Red
    set_color("Eva", [255.0, 182.0, 193.0, 255.0], &mut progress); // Light Pink
    set_color("Francine", [255.0, 192.0, 203.0, 255.0], &mut progress); // Pink
    set_color("Frieda", [255.0, 105.0, 180.0, 255.0], &mut progress); // Hot Pink
    set_color("Georgia", [186.0, 85.0, 211.0, 255.0], &mut progress); // Medium Orchid
    set_color("Jackie", [147.0, 112.0, 219.0, 255.0], &mut progress); // Medium Purple
    set_color("Josephine", [153.0, 50.0, 204.0, 255.0], &mut progress); // Dark Orchid
    set_color("Lilith", [139.0, 0.0, 139.0, 255.0], &mut progress); // Dark Magenta
    set_color("Maud", [148.0, 0.0, 211.0, 255.0], &mut progress); // Dark Violet
    set_color("Peggy", [216.0, 191.0, 216.0, 255.0], &mut progress); // Thistle
    set_color("Penelope", [221.0, 160.0, 221.0, 255.0], &mut progress); // Plum
    set_color("Phoebe", [238.0, 130.0, 238.0, 255.0], &mut progress); // Violet
    set_color("Tecla", [218.0, 112.0, 214.0, 255.0], &mut progress); // Orchid
    // Senior
    set_color("Celine", [128.0, 0.0, 128.0, 255.0], &mut progress); // Purple
    set_color("Greta", [75.0, 0.0, 130.0, 255.0], &mut progress); // Indigo
    set_color("Mary", [106.0, 90.0, 205.0, 255.0], &mut progress); // Slate Blue
    set_color("Petra", [123.0, 104.0, 238.0, 255.0], &mut progress); // Medium Slate Blue
    set_color("Ron", [72.0, 61.0, 139.0, 255.0], &mut progress); // Dark Slate Blue
    set_color("Simone", [138.0, 43.0, 226.0, 255.0], &mut progress); // Blue Violet
    set_color("Soriya", [148.0, 0.0, 211.0, 255.0], &mut progress); // Dark Violet
    set_color("Tracy", [153.0, 50.0, 204.0, 255.0], &mut progress); // Dark Orchid
    set_color("Ninei", [148.0, 0.0, 211.0, 255.0], &mut progress); // Dark Violet

    // mall
    set_color("Leslie", [255.0, 127.0, 80.0, 255.0], &mut progress); // Coral

    set_number_true("Stella", &mut progress);
    set_number_true("Mina", &mut progress);
    set_number_true("Rose", &mut progress);
    set_number_true("Trucy", &mut progress);
    set_number_true("Lin", &mut progress);
    set_number_true("Susie", &mut progress);
    set_number_true("Amy", &mut progress);

    progress
}


pub fn set_number_true<'a>(character: &str, all_character_stats: &'a mut AllCharacterStats) -> () {
    let character_lowercase = character.to_lowercase();
    all_character_stats.characters.iter_mut()
        .find(|(key, _)| key.to_lowercase() == character_lowercase)
        .map(|(_, stats)| stats.phone_number = true);
}


pub fn set_color<'a>(character: &str, color: [f32; 4], all_character_stats: &'a mut AllCharacterStats) -> &'a AllCharacterStats {
    all_character_stats.characters.get_mut(character).unwrap().color = color;
    all_character_stats
}

pub fn check_color(character: &str, all_character_stats: &AllCharacterStats) -> [f32; 4] {
    let character_lowercase = character.to_lowercase();
    all_character_stats.characters.iter()
        .find(|(key, _)| key.to_lowercase() == character_lowercase)
        .map(|(_, stats)| stats.color)
        .unwrap_or([255.0, 255.0, 255.0, 1.0]) // Default white color if character not found
}


pub fn apply_consequences(all_character_stats: &mut AllCharacterStats, consequences: Vec<Consequence>) {
    // Group consequences by character and stat type
    let mut grouped_changes: HashMap<String, HashMap<String, i32>> = HashMap::new();
    
    // Combine consequences for each character by stat type
    for consequence in consequences {
        let stat_changes = grouped_changes
            .entry(consequence.character.clone())
            .or_insert_with(HashMap::new);
        
        let current_change = stat_changes
            .entry(consequence.stat.clone())
            .or_insert(0);
        *current_change += consequence.change;
    }
    
    // Apply combined changes to character stats
    for (character, stat_changes) in grouped_changes {
        // Case-insensitive character lookup
        let character_lowercase = character.to_lowercase();
        let existing_character = all_character_stats.characters.keys()
            .find(|key| key.to_lowercase() == character_lowercase)
            .cloned();
        
        // If character doesn't exist with any case variant, create it
        if existing_character.is_none() {
            // Generate a random color
            let r = (rand::random::<f32>() * 255.0).min(255.0);
            let g = (rand::random::<f32>() * 255.0).min(255.0);
            let b = (rand::random::<f32>() * 255.0).min(255.0);
            
            let new_character_stats = CharacterStats {
                character: character.chars().next().map_or(String::new(), |c| c.to_uppercase().to_string() + &character[1..]),
                color: [r, g, b, 0.8], // Random color with 255.0 alpha
                ..Default::default()
            };
            
            all_character_stats.characters.insert(character.chars().next().map_or(String::new(), |c| c.to_uppercase().to_string() + &character[1..]), new_character_stats);
        }
        
        // Now apply the changes to the character (use the existing key if found)
        let char_key = existing_character.unwrap_or_else(|| character.chars().next().map_or(String::new(), |c| c.to_uppercase().to_string() + &character[1..]));
        if let Some(character_stats) = all_character_stats.characters.get_mut(&char_key) {
            // Apply each stat change
            for (stat, change) in stat_changes {
                match stat.to_lowercase().as_str() {
                    "love" => {
                        character_stats.change_stats.love = 
                            (character_stats.change_stats.love + change).clamp(0, 100);
                    },
                    "lust" => {
                        character_stats.change_stats.lust = 
                            (character_stats.change_stats.lust + change).clamp(0, 100);
                    },
                    "submissiveness" => {
                        character_stats.change_stats.submissiveness = 
                            (character_stats.change_stats.submissiveness + change).clamp(0, 100);
                    },
                    "energy" => {
                        character_stats.change_stats.energy = 
                            (character_stats.change_stats.energy + change).clamp(0, 100);
                    },
                    _ => {
                        // Unknown stat type - could log a warning here
                    }
                }
            }
        }
    }
}