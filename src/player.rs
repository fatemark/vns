use ggez::graphics::Vertex;
use serde::{Serialize, Deserialize};
use serde_json;
use bincode;
use std::collections::HashMap;
use std::default::Default;
use std::time::{SystemTime, UNIX_EPOCH};


use crate::progress::{AllCharacterStats, make_default_progress, };
use crate::quests::{Quest, get_first_quest, AllProgress, Item};
use crate::phone_apps::messages::{Messages, Message, receive_message, send_message};
use crate::locations::{DisabledGateway, initialize_disabled_gateways};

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


impl Default for PlayerStats {
    fn default() -> Self {
        PlayerStats {
            money: 0,
            health: 0,
            energy: 0,
            intelligence: 0,
            strength: 0,
            fame: 0,
            loyalty: 0,
            infamy: 0,
        }
    }
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Player {
    pub save: u64,
    pub name: String,
    pub location: String,
    pub building: String,
    pub inventory: Vec<Item>,
    pub player_stats: PlayerStats,
    pub time: u8, // 0 for morning, 1 for afternoon, 2 for evening, 3 for night
    pub active_dialogue: String,
    pub in_dialogue: bool,
    pub active_quest_id: Option<i32>,
    pub in_quest_story_progress: Option<i32>,
    pub main_story_progress: i32,
    pub character_stats: AllCharacterStats,
    pub all_quests: AllProgress,
    pub dev_mode: bool,
    pub app_dev_mode: Option<String>,
    pub phone_dev_mode: bool,
    pub dialogue_dev_mode: bool,
    pub day_of_the_week: u8,
    pub phone_background: String,
    pub phone_state: PhoneState,
    pub zoom: f32,
    pub character_activations: HashMap<(String, String), CharacterActivation>,
    pub disabled_gateways: Vec<DisabledGateway>,
    pub exit_lock: bool,
}


#[derive(Clone, Serialize, Deserialize)]
pub struct PhoneState {
    pub phone_book: Vec<String>,
    pub bangstar_access: bool,
    pub messages: Messages,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct CharacterActivation {
    pub character: String,
    pub time: u8,
}

pub fn add_player_stats(player_stats: &mut PlayerStats, rewards: &PlayerStats) {
    player_stats.money += rewards.money;
    player_stats.health += rewards.health;
    player_stats.energy += rewards.energy;
    player_stats.intelligence += rewards.intelligence;
    player_stats.strength += rewards.strength;
    player_stats.fame += rewards.fame;
    player_stats.loyalty += rewards.loyalty;
    player_stats.infamy += rewards.infamy;
}


pub fn get_default_phone_state() -> PhoneState {
    let phone_book = vec!["Stella".to_string(), "Mina".to_string(), "Rose".to_string(), "Trucy".to_string(), "Lin".to_string(), "Sophia".to_string(),  
    "Isabel".to_string(), "Susan".to_string()];

    let mut messages: Messages = Messages { messages: HashMap::new() };

    let mut initial_messages = receive_message(
        messages, 
        "Amy".to_string(), 
        "Hey [mc], how's it going? I just wanted to check in on you. We all miss you. Mom is so busy now. I don't think
        she can handle all this trouble much longer. I'm glad i'm not in her shoes. Banks really are the worst. I wish dad was still here to help 🥺".to_string(),
        None
    );

    initial_messages = receive_message(
        initial_messages, 
        "Stella".to_string(), 
        "I cannot find my ps5 anywhere. Did you take it?".to_string(),
        None
    );

    initial_messages = receive_message(
        initial_messages, 
        "Stella".to_string(), 
        "Still haven't found it. I bet you took it. Or Amy did.".to_string(),
        None
    );

    initial_messages = receive_message(
        initial_messages, 
        "Stella".to_string(), 
        "I looked for it everywhere. Did you take it when you moved to California? 😡 \u{1F621}".to_string(),
        None
    );

    initial_messages = receive_message(
        initial_messages, 
        "Rose".to_string(), 
        "My dearest [mc], I hope this message finds you well. 
        These past few months since your father's passing have been difficult for all of us. 
        I want you to know that letting you stay with Mina wasn't an easy decision, but with all these creditors and legal matters to deal with, I needed to ensure you had stability. 
        Your father... he was an extraordinary man, [mc]. The kind of man who could shoulder the weight of our entire family's future. 
        I see so much of him in you - that same quiet strength, that same wonderfully strong energy that seems to flow through your veins. 
        You need to learn to harness that energy, just as he did. I know this might sound strange, but you'll understand in time. 
        [mc], no matter how strong a woman might be - and heaven knows I've had to be strong - every family needs a man who can stand tall and proud at its head. 
        It's the natural order of things. Your father understood this, and I believe you will too. You're his son, after all. His only son. 
        I pray every day that you'll grow into the kind of man he was. The kind of man who can protect and lead his family. 
        Take care of Mina, and take care of yourself. Remember who you are - you're your father's son. With all my love, Mom".to_string(),
        None
    );

    initial_messages = receive_message(
        initial_messages, 
        "Mina".to_string(), 
        "[mc], forgot to buy milk and i really want to make pancaks! Pretty please could you go by the store after school?".to_string(),
        None
    );

    initial_messages = receive_message(
        initial_messages, 
        "Susan".to_string(), 
        "Hi [mc], you didn't forget your appointment, did you?".to_string(),
        None
    );

    initial_messages = receive_message(
        initial_messages, 
        "Kathy".to_string(), 
        "Sorry [mc], I know it was a bit much. I hope I can make it up to you. Isabel gave me your number. Don't be mad at her please?".to_string(),
        None
    );




    initial_messages = receive_message(
        initial_messages, 
        "Isabel".to_string(), 
        "Hey [mc], I haven't seen you around school much lately. Are you okay?".to_string(),
        None
    );

    initial_messages = send_message(
        initial_messages, 
        "Stella".to_string(), 
        "I didn't take it. I swear. I'm not even sure who took it. You're being annoying".to_string(),
        None
    );

    initial_messages = receive_message(
        initial_messages, 
        "Stella".to_string(), 
        "I'm sorry [mc]. I'm sure someone else took it. Miss you xxx".to_string(),
        None
    );

    initial_messages = receive_message(
        initial_messages, 
        "Kathy".to_string(), 
        "Miss you xx".to_string(),
        Some("heart.png".to_string())
    );

    PhoneState {
        phone_book: phone_book,
        bangstar_access: false,
        messages: initial_messages,
    }
}




pub fn save_player(player: &Player) {
    let encoded: Vec<u8> = bincode::serialize(&player).unwrap();
    std::fs::write(format!("saves/{}.bin", &player.save), encoded).unwrap();
}

pub fn read_player(save: Option<&u64>) -> Player {
    // If save is provided, try to read that specific save
    if let Some(save) = save {
        let file_content = match std::fs::read(format!("saves/{}.bin", save)) {
            Ok(content) => content,
            Err(_) => return default_player(),
        };

        // Deserialize the binary content
        match bincode::deserialize(&file_content) {
            Ok(player) => player,
            Err(_) => default_player(),
        }
    } else {
        // If no save provided, check for existing saves
        if let Ok(entries) = std::fs::read_dir("saves") {
            let mut highest_save: Option<u64> = None;
            
            // Find save with highest number
            for entry in entries {
                if let Ok(entry) = entry {
                    if let Some(filename) = entry.file_name().to_str() {
                        if filename.ends_with(".bin") {
                            if let Some(save_num) = filename.trim_end_matches(".bin").parse::<u64>().ok() {
                                highest_save = Some(highest_save.map_or(save_num, |current| current.max(save_num)));
                            }
                        }
                    }
                }
            }

            // If found a save, try to read it
            if let Some(save_num) = highest_save {
                if let Ok(content) = std::fs::read(format!("saves/{}.bin", save_num)) {
                    if let Ok(player) = bincode::deserialize(&content) {
                        return player;
                    }
                }
            }
        }
        
        // If no saves found or couldn't read them, return default
        default_player()
    }
}



fn default_player() -> Player {
    let mut default_player = Player {
        save: SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_secs() as u64,
        name: "Kas".to_string(),
        location: "sophia_classroom".to_string(),
        building: "school".to_string(),
        inventory: Vec::new(),
        player_stats: PlayerStats {
            money: 0,
            health: 9,
            energy: 0,
            intelligence: 0,
            strength: 0,
            fame: 0,
            loyalty: 10,
            infamy: 0,
        },
        all_quests: get_first_quest(),
        time: 0,
        active_dialogue: "main".to_string(),
        in_dialogue: true,
        active_quest_id: None,
        in_quest_story_progress: None,
        main_story_progress: 0,
        character_stats: make_default_progress(),
        dev_mode: false,
        app_dev_mode: None,
        phone_dev_mode: false,
        dialogue_dev_mode: false,
        day_of_the_week: 0,
        phone_background: "Lin".to_string(),
        phone_state: get_default_phone_state(),
        zoom: 1.0,
        character_activations: HashMap::new(),
        disabled_gateways: Vec::new(),
        exit_lock: false,
    };
    initialize_disabled_gateways(&mut default_player);
    default_player
}
