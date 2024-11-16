use ggez::graphics::Vertex;
use serde::{Serialize, Deserialize};
use serde_json;
use bincode;
use std::collections::HashMap;



use crate::progress::{AllCharacterStats, make_default_progress, };
use crate::quests::{Quest, get_all_quests};
use crate::phone_apps::messages::{Messages, Message, receive_message};

#[derive(Clone, Serialize, Deserialize, Debug)]
pub struct PlayerStats {
    pub money: i64,
    pub health: i64,
    pub energy: i64,
    pub intelligence: i64,
    pub strength: i64,
    pub fame: i64,
    pub loyalty: i64,
    pub infamy: i64,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Player {
    pub name: String,
    pub location: String,
    pub building: String,
    pub inventory: HashMap<String, i32>,
    pub player_stats: PlayerStats,
    pub time: u8, // 0 for morning, 1 for afternoon, 2 for evening, 3 for night
    pub active_dialogue: String,
    pub in_main_story: bool,
    pub in_dialogue: bool,
    pub in_quest_story_quest_id: Option<i32>,
    pub in_quest_story_progress: Option<i32>,
    pub main_story_progress: i32,
    pub character_stats: AllCharacterStats,
    pub all_quests: HashMap<String, Vec<Quest>>,
    pub dev_mode: bool,
    pub app_dev_mode: bool,
    pub phone_dev_mode: bool,
    pub day_of_the_week: u8,
    pub phone_background: String,
    pub phone_state: PhoneState,
}


#[derive(Clone, Serialize, Deserialize)]
pub struct PhoneState {
    pub phone_book: Vec<String>,
    pub bangstar_access: bool,
    pub messages: Messages,
}



pub fn get_default_phone_state() -> PhoneState {
    let phone_book = vec!["Stella".to_string(), "Mina".to_string(), "Rose".to_string(), "Trucy".to_string(), "Lin".to_string(), "Sophia".to_string(),  
    "Isabel".to_string(), "Susan".to_string()];

    let mut messages: Messages = Messages { messages: HashMap::new() };

    let initial_messages = receive_message(
        messages, 
        "Amy".to_string(), 
        "How's life?".to_string(), 
        "Hey [mc], how's it going? I just wanted to check in on you. We all miss you. Mom is so busy now. I don't think
        she can handle all this trouble much longer. I'm glad i'm not in her shoes. Banks really are the worst. I wish dad was still here to help 🥺".to_string()
    );


    PhoneState {
        phone_book: phone_book,
        bangstar_access: false,
        messages: initial_messages,
    }
}




pub fn save_player(player: &Player, save: &str) {
    let encoded: Vec<u8> = bincode::serialize(&player).unwrap();
    std::fs::write(format!("saves/{}.bin", save), encoded).unwrap();
}

pub fn read_player_json(save: &str) -> Player {


    // Read the binary file
    let file_content = match std::fs::read(format!("saves/{}.bin", save)) {
        Ok(content) => content,
        Err(_) => return default_player(),
    };

    // Deserialize the binary content
    match bincode::deserialize(&file_content) {
        Ok(player) => player,
        Err(_) => (default_player()),
    }
}

fn default_player() -> Player {
    let default_player = Player {
        name: "MC".to_string(),
        location: "school_main_hallway".to_string(),
        building: "school".to_string(),
        inventory: HashMap::new(),
        player_stats: PlayerStats {
            money: 101_000_000_000,
            health: 9,
            energy: 0,
            intelligence: 0,
            strength: 0,
            fame: 100,
            loyalty: 100,
            infamy: 0,
        },
        all_quests: get_all_quests(),
        time: 0,
        active_dialogue: "Lin".to_string(),
        in_dialogue: false,
        in_main_story: false,
        in_quest_story_quest_id: None,
        in_quest_story_progress: None,
        main_story_progress: 0,
        character_stats: make_default_progress(),
        dev_mode: false,
        app_dev_mode: false,
        phone_dev_mode: false,
        day_of_the_week: 0,
        phone_background: "Lin".to_string(),
        phone_state: get_default_phone_state(),
    };
    default_player
}