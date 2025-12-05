use ggez::graphics::Vertex;
use serde::{Serialize, Deserialize};
use serde_json;
use bincode;
use std::collections::HashMap;
use std::default::Default;
use std::time::{SystemTime, UNIX_EPOCH};


use crate::player;
use crate::progress::{AllCharacterStats, make_default_progress, };
use crate::quests::{Quest, get_first_quest, AllProgress, Item};
use crate::phone_apps::messages::{Messages, Message, receive_message, send_message, make_message, make_simple_message_one_off_response};
use crate::locations::{DisabledGateway, initialize_disabled_gateways};
use crate::tilemapstate::PlayerOwnedTile;
use crate::dialogue::SavedDialogue;

#[derive(Clone, Serialize, Deserialize, Debug)]
pub struct PlayerStats {
    pub money: i64,
    pub elixer: i64,
    // pub health: i64,
    // pub energy: i64,
    // pub intelligence: i64,
    // pub strength: i64,
    // pub fame: i64,
    // pub loyalty: i64,
    // pub infamy: i64,
}


impl Default for PlayerStats {
    fn default() -> Self {
        PlayerStats {
            money: 0,
            elixer: 0,
            // health: 0,
            // energy: 0,
            // intelligence: 0,
            // strength: 0,
            // fame: 0,
            // loyalty: 0,
            // infamy: 0,
        }
    }
}

#[derive(Clone, Serialize, Deserialize)]
pub struct GameSave {
    pub player: Player,
    pub save_name: String,
    pub cached_dialogue_state: Option<SavedDialogue>,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Player {
    pub save: u64,
    pub names: HashMap<String, String>,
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
    pub phone_dev_mode: bool,
    pub dialogue_dev_mode: bool,
    pub day_of_the_week: u8,
    pub phone_state: PhoneState,
    pub character_activations: HashMap<(String, String), CharacterActivation>,
    pub disabled_gateways: Vec<DisabledGateway>,
    pub exit_lock: bool,
    pub day_background_overrides: Vec<String>,
    pub owned_tiles: HashMap<(i32, i32), PlayerOwnedTile>
}

impl Player {
    pub fn pay(&mut self, money_cost: i64, elixer_cost: i64) -> bool {
        if self.player_stats.money >= money_cost && self.player_stats.elixer >= elixer_cost {
            self.player_stats.elixer -= elixer_cost;
            self.player_stats.money -= money_cost;
            true
        } else {
            false
        }
    }

    pub fn receive_tile(&mut self, x: i32, y: i32, tile: PlayerOwnedTile) {
        self.owned_tiles.insert((x, y), tile);
    }

    pub fn get_tile_level(&self, x: i32, y: i32) -> Option<PlayerOwnedTile> {
        if let Some(tile) = self.owned_tiles.get(&(x, y)) {
            Some(tile.clone())
        } else {
            None
        }
    }
}


#[derive(Clone, Serialize, Deserialize)]
pub struct PhoneState {
    pub apps_inaccessable: HashMap<String, String>,
    pub messages: Messages,
    pub owned_backgrounds: Vec<String>,
    pub active_background: String,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct CharacterActivation {
    pub character: String,
    pub time: u8,
}

pub fn add_player_stats(player_stats: &mut PlayerStats, rewards: &PlayerStats) {
    player_stats.money += rewards.money;
    // player_stats.health += rewards.health;
    // player_stats.energy += rewards.energy;
    // player_stats.intelligence += rewards.intelligence;
    // player_stats.strength += rewards.strength;
    // player_stats.fame += rewards.fame;
    // player_stats.loyalty += rewards.loyalty;
    // player_stats.infamy += rewards.infamy;
}

pub fn add_player_items(player_items: &mut Vec<Item>, rewards: &Vec<Item>) {
    for reward in rewards {
        // Check if an item with the same name already exists
        if let Some(existing_item) = player_items.iter_mut().find(|item| item.item == reward.item) {
            // Item already exists, just add the amount
            existing_item.amount += reward.amount;
        } else {
            // Item doesn't exist, add it to inventory
            player_items.push(reward.clone());
        }
    }
}



pub fn get_default_phone_state() -> PhoneState {


    let mut messages: Messages = Messages { messages: HashMap::new() };

    receive_message(
        &mut messages, 
        "Amy".to_string(), 
        "Hey [mc], how's it going? I just wanted to check in on you. We all miss you. [mom] is so busy now. I don't think
        she can handle all this trouble much longer. I'm glad i'm not in her shoes. Banks really are the worst. I wish dad was still here to help 🥺".to_string(),
        None,
        None,
        None,
        Some(
            vec!(
            make_simple_message_one_off_response("It's been tough, but I'm managing. How are you holding up?", None, true, "Amy", "I'll never get over it, but life goes on 😪", None, false),
            make_simple_message_one_off_response("Don't worry, I'm your daddy now", None, true, "Amy", "WTF, [mc]? Do you know what you're saying? 💀" , None, false),
            make_simple_message_one_off_response("We'll get through this together, Amy", None, true, "Amy", "Love you ❤️", None, false),

        )),

        None
    );

    receive_message(
        &mut messages, 
        "Stella".to_string(), 
        "I cannot find my ps5 anywhere. Did you take it?".to_string(),
        None,
        None,
        None,
        None,
        None
    );

    receive_message(
        &mut messages, 
        "Stella".to_string(), 
        "Still haven't found it. I bet you took it. Or Amy did.".to_string(),
        None,
        None,
        None,
        None,
        None
    );

    receive_message(
        &mut messages, 
        "Stella".to_string(), 
        "I looked for it everywhere. Did you take it when you moved to California? 😡".to_string(),
        None,
        None,
        None,
        None,
        None
    );


    receive_message(
        &mut messages, 
        "Rose".to_string(), 
        "My dearest [mc], I hope this message finds you well. ~
        These past few months since your father's passing have been difficult for all of us. 
        I want you to know that letting you stay with Mina wasn't an easy decision, but with all these creditors and legal matters to deal with, I needed to ensure you had stability.  ~
        Your father was an extraordinary man, [mc]. The kind of man who could shoulder the weight of our entire family's future. 
        I see so much of him in you - that same quiet strength, that same wonderfully strong energy that seems to flow through your veins. 
        You need to learn to harness that energy, just as he did. I know this might sound strange, but you'll understand in time. ~
        [mc], no matter how strong a woman might be, and heaven knows I've had to be strong, every family needs a man who can stand tall and proud at its head. 
        It's the natural order of things. Your father understood this, and I believe you will too. You're his [son], after all. His only [son]. 
        I pray every day that you'll grow into the kind of man he was. The kind of man who can protect and lead his family. 
        Take care of Mina, and take care of yourself. Remember who you are. You are your father's [son]. With all my love, [mom]".to_string(),
        None,
        None,
        None,
        None,
        None
    );

    receive_message(
        &mut messages, 
        "Mina".to_string(), 
        "[mc], forgot to buy milk and i really want to make pancaks! Pretty please could you go by the store after school?".to_string(),
        None,
        None,
        None,
        None,
        None
    );

    send_message(
        &mut messages, 
        "Stella".to_string(), 
        "I didn't take it. I swear. I'm not even sure who took it. You're being annoying".to_string(),
        None,
        None,
        None,
        None,
        None
    );

    receive_message(
        &mut messages, 
        "Stella".to_string(), 
        "I'm sorry [mc]. I'm sure someone else took it. Miss you xxx ❤️".to_string(),
        None,
        None,
        None,
        None,
        None
    );

    receive_message(
        &mut messages, 
        "Trucy".to_string(), 
        "I hear you're staying with my daughter now, [mc]. You should come by some time.".to_string(),
        None,
        None,
        None,
        None,
        None
    );

    receive_message(
        &mut messages, 
        "Trucy".to_string(), 
        "Your father left me with such a big house. You're welcome to stay with us anytime.".to_string(),
        None,
        None,
        None,
        None,
        None
    );

    let mut apps_inaccessable: HashMap<String, String> = HashMap::new();
    apps_inaccessable.insert("bank".to_string(), "I should get a bank account".to_string());
    apps_inaccessable.insert("date_app".to_string(), "Xes doesn't have a Meat Market yet".to_string());
    apps_inaccessable.insert("slave_tok".to_string(), "I don't know how to sign up for Slave Tok".to_string());


    PhoneState {
        apps_inaccessable,
        messages,
        owned_backgrounds: vec!["stars".to_string()],
        active_background: "stars".to_string(),
    }
}




pub fn save_player(player: &Player, cached_dialogue_state: Option<SavedDialogue>) {
    let save: GameSave = GameSave {
        player: player.clone(),
        save_name: "default".to_string(),
        cached_dialogue_state,
    };
    let encoded: Vec<u8> = bincode::serialize(&save).unwrap();

    std::fs::write(format!("saves/{}.save", &player.save), encoded).unwrap();
}

pub fn read_player(save: Option<&u64>) -> GameSave {
    // If save is provided, try to read that specific save
    if let Some(save) = save {
        let file_content = match std::fs::read(format!("saves/{}.save", save)) {
            Ok(content) => content,
            Err(_) => return GameSave { player: default_player(), save_name: "default".to_string(), cached_dialogue_state: None },
        };

        // Deserialize the binary content
        match bincode::deserialize(&file_content) {
            Ok(save) => save,
            Err(_) => return GameSave { player: default_player(), save_name: "default".to_string(), cached_dialogue_state: None },
        }
    } else {
        // If no save provided, check for existing saves
        if let Ok(entries) = std::fs::read_dir("saves") {
            let mut highest_save: Option<u64> = None;
            
            // Find save with highest number
            for entry in entries {
                if let Ok(entry) = entry {
                    if let Some(filename) = entry.file_name().to_str() {
                        if filename.ends_with(".save") {
                            if let Some(save_num) = filename.trim_end_matches(".save").parse::<u64>().ok() {
                                highest_save = Some(highest_save.map_or(save_num, |current| current.max(save_num)));
                            }
                        }
                    }
                }
            }

            // If found a save, try to read it
            if let Some(save_num) = highest_save {
                if let Ok(content) = std::fs::read(format!("saves/{}.save", save_num)) {
                    if let Ok(player) = bincode::deserialize(&content) {
                        return player;
                    }
                }
            }
        }
        
        // If no saves found or couldn't read them, return default
        GameSave { player: default_player(), save_name: "default".to_string(), cached_dialogue_state: None }
    }
}

pub fn alter_player_names(player: &mut Player, character: &str, new_name: &str) {
    // Sanitize new_name: trim spaces and remove newlines
    let sanitized_name = new_name.trim().replace('\n', "").replace('\r', "");

    println!("Before alteration: {:?}", player.names);

    if let Some(name) = player.names.get_mut(character) {
        *name = sanitized_name.clone();
        println!("Altered name of {} to {}", character, sanitized_name);
    } else {
        println!("Character '{}' not found in names map!", character);
    }

    if character == "mc" {
        if let Some(name) = player.names.get_mut("mc_thoughts") {
            *name = format!("~{} thinking~", sanitized_name);
        }
        println!("Altered mc_thoughts for mc to {}", sanitized_name);
    }

    println!("Sanitized name: {}", sanitized_name);

    if character == "mom" {
        if sanitized_name.to_lowercase() != "mom" && sanitized_name.to_lowercase() != "mother" {
            step_names(player);
        } else {
            regular_names(player);
        }
    }

    println!("After alteration: {:?}", player.names);

}



fn default_player() -> Player {
    let mut default_player = Player {
        save: SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_secs() as u64,
        names: HashMap::new(),
        location: "sophia_classroom".to_string(),
        building: "school".to_string(),
        inventory: Vec::new(),
        player_stats: PlayerStats {
            money: 20000,
            elixer: 3000,
            // health: 9,
            // energy: 0,
            // intelligence: 0,
            // strength: 0,
            // fame: 0,
            // loyalty: 10,
            // infamy: 0,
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
        phone_dev_mode: false,
        dialogue_dev_mode: false,
        day_of_the_week: 0,
        phone_state: get_default_phone_state(),
        character_activations: HashMap::new(),
        disabled_gateways: Vec::new(),
        exit_lock: false,
        day_background_overrides: Vec::new(),
        owned_tiles: HashMap::new(),
    };
    initialize_disabled_gateways(&mut default_player);
    default_player.day_background_overrides.push("nightclub".to_string());

    regular_names(&mut default_player);



    default_player
}

fn step_names(player: &mut Player){
    alter_player_names(player, "son", "stepson");

    alter_player_names(player, "mother", "stepmother");
    alter_player_names(player, "mothers", "stepmothers");

    alter_player_names(player, "half-sister", "adopted sister");
    alter_player_names(player, "half-sisters", "adopted sisters");

    alter_player_names(player, "sister", "stepsister");
    alter_player_names(player, "sisters", "stepsisters");

    alter_player_names(player, "sis", "stepsis");

    alter_player_names(player, "father", "stepfather");
    alter_player_names(player, "dad", "stepdad");

    alter_player_names(player, "bro", "stepbro");
    alter_player_names(player, "brother", "stepbrother");

}


fn regular_names(player: &mut Player){
    let old_mc = player.names.get("mc").cloned().unwrap_or("?".to_string());
    let old_mc_thoughts = player.names.get("mc_thoughts").cloned().unwrap_or("~? thinking~".to_string());
    let old_mom = player.names.get("mom").cloned().unwrap_or("?".to_string());

    player.names.clear();
    player.names.insert("mc".to_string(), old_mc);
    player.names.insert("mc_thoughts".to_string(), old_mc_thoughts);
    player.names.insert("mom".to_string(), old_mom);




    player.names.insert("son".to_string(), "son".to_string());

    player.names.insert("mother".to_string(), "mother".to_string());
    player.names.insert("mothers".to_string(), "mothers".to_string());

    player.names.insert("half-sister".to_string(), "half-sister".to_string());
    player.names.insert("half-sisters".to_string(), "half-sisters".to_string());

    player.names.insert("sister".to_string(), "sister".to_string());
    player.names.insert("sisters".to_string(), "sisters".to_string());
    player.names.insert("sis".to_string(), "sis".to_string());

    player.names.insert("father".to_string(), "father".to_string());
    player.names.insert("dad".to_string(), "dad".to_string());

    player.names.insert("bro".to_string(), "bro".to_string());
    player.names.insert("brother".to_string(), "brother".to_string());

}