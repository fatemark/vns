use ggez::graphics::Vertex;
use serde::{Serialize, Deserialize};
use serde_json;
use bincode;
use std::collections::{HashMap, HashSet};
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
    pub max_money: i64,
    pub max_elixer: i64,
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
            max_money: DEFAULT_MAX_MONEY,
            max_elixer: DEFAULT_MAX_ELIXER,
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

pub const DEFAULT_MAX_MONEY: i64 = 100_000;
pub const DEFAULT_MAX_ELIXER: i64 = 10_000;

#[derive(Clone, Serialize, Deserialize)]
pub struct GameSave {
    pub player: Player,
    pub save_name: String,
    pub cached_dialogue_state: Option<SavedDialogue>,
    pub timestamp: u64,
    pub thumbnail_png: Option<Vec<u8>>,
}

// Byte-for-byte layout of save files written before the versioned header existed. Kept so old
// saves migrate instead of silently resetting the player to a fresh game.
#[derive(Deserialize)]
struct LegacyGameSave {
    player: PlayerV2,
    save_name: String,
    cached_dialogue_state: Option<LegacySavedDialogue>,
}

#[derive(Deserialize)]
struct GameSaveV2 {
    player: PlayerV2,
    save_name: String,
    cached_dialogue_state: Option<SavedDialogue>,
    timestamp: u64,
    thumbnail_png: Option<Vec<u8>>,
}

// Player layout used by headerless saves and version 2. Keeping it explicit lets the new resource
// capacities migrate without making bincode interpret the old PlayerStats as the new layout.
#[derive(Deserialize)]
struct PlayerStatsV2 {
    money: i64,
    elixer: i64,
}

#[derive(Deserialize)]
struct PlayerV2 {
    save: u64,
    names: HashMap<String, String>,
    location: String,
    building: String,
    inventory: Vec<Item>,
    player_stats: PlayerStatsV2,
    time: u8,
    active_dialogue: String,
    in_dialogue: bool,
    active_quest_id: Option<i32>,
    in_quest_story_progress: Option<i32>,
    main_story_progress: i32,
    character_stats: AllCharacterStats,
    all_quests: AllProgress,
    dev_mode: bool,
    phone_dev_mode: bool,
    dialogue_dev_mode: bool,
    day_of_the_week: u8,
    phone_state: PhoneState,
    character_activations: HashMap<(String, String), CharacterActivation>,
    disabled_gateways: Vec<DisabledGateway>,
    exit_lock: bool,
    day_background_overrides: Vec<String>,
    owned_tiles: HashMap<(i32, i32), PlayerOwnedTile>,
    known_characters: HashSet<String>,
}

impl From<PlayerV2> for Player {
    fn from(old: PlayerV2) -> Self {
        Player {
            save: old.save,
            names: old.names,
            location: old.location,
            building: old.building,
            inventory: old.inventory,
            player_stats: PlayerStats {
                money: old.player_stats.money,
                elixer: old.player_stats.elixer,
                ..PlayerStats::default()
            },
            time: old.time,
            active_dialogue: old.active_dialogue,
            in_dialogue: old.in_dialogue,
            active_quest_id: old.active_quest_id,
            in_quest_story_progress: old.in_quest_story_progress,
            main_story_progress: old.main_story_progress,
            character_stats: old.character_stats,
            all_quests: old.all_quests,
            dev_mode: old.dev_mode,
            phone_dev_mode: old.phone_dev_mode,
            dialogue_dev_mode: old.dialogue_dev_mode,
            day_of_the_week: old.day_of_the_week,
            phone_state: old.phone_state,
            character_activations: old.character_activations,
            disabled_gateways: old.disabled_gateways,
            exit_lock: old.exit_lock,
            day_background_overrides: old.day_background_overrides,
            owned_tiles: old.owned_tiles,
            known_characters: old.known_characters,
        }
    }
}

#[derive(Deserialize)]
struct LegacySavedDialogue {
    current_dialogue_index: usize,
    choices_history: Vec<(usize, usize)>,
    dialogue_file_path: String,
    saved_quest_item_id: Option<i32>,
    saved_quest_character: Option<String>,
}

// Versioned save container: magic + format version, then the bincode payload. Bincode is not
// self-describing, so without this header any change to GameSave would corrupt every existing
// save into a default player.
const SAVE_MAGIC: &[u8; 4] = b"SHSV";
const SAVE_VERSION: u32 = 3;

pub struct SaveSummary {
    pub path: std::path::PathBuf,
    pub file_stem: String,
    pub save_name: String,
    pub timestamp: u64,
    pub thumbnail_png: Option<Vec<u8>>,
    pub location: String,
    pub building: String,
    pub in_dialogue: bool,
}

pub const QUICKSAVE_STEM: &str = "quicksave";

fn unix_now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

// Turn a player-typed save name into a safe file stem; collisions overwrite, which is exactly
// the "save under the same name replaces it" behavior the save menu promises.
pub fn sanitize_save_stem(name: &str) -> String {
    let stem: String = name
        .trim()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '_' })
        .take(40)
        .collect();
    if stem.is_empty() { "unnamed".to_string() } else { stem.to_lowercase() }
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
    pub owned_tiles: HashMap<(i32, i32), PlayerOwnedTile>,
    pub known_characters: HashSet<String>,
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

    pub fn concat_character_activations(&mut self, new_activations: HashMap<(String, String), CharacterActivation>) {
        for (key, activation) in new_activations {
            self.character_activations.insert(key, activation);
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
    pub displayed_characters: Vec<(String, String)>, // (character, outfit)
    pub time: u8,
    pub days: Option<Vec<u8>>,
}

pub fn add_player_stats(player_stats: &mut PlayerStats, rewards: &PlayerStats) {
    player_stats.money = (player_stats.money + rewards.money).clamp(0, player_stats.max_money.max(0));
    player_stats.elixer = (player_stats.elixer + rewards.elixer).clamp(0, player_stats.max_elixer.max(0));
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




fn default_game_save() -> GameSave {
    GameSave {
        player: default_player(),
        save_name: "default".to_string(),
        cached_dialogue_state: None,
        timestamp: 0,
        thumbnail_png: None,
    }
}

// Write a save to saves/<file_stem>.save with the versioned header.
pub fn write_game_save(file_stem: &str, save: &GameSave) {
    let payload: Vec<u8> = match bincode::serialize(save) {
        Ok(encoded) => encoded,
        Err(err) => {
            eprintln!("SAVE FAILED: could not serialize save: {}", err);
            return;
        }
    };
    let mut encoded = Vec::with_capacity(payload.len() + 8);
    encoded.extend_from_slice(SAVE_MAGIC);
    encoded.extend_from_slice(&SAVE_VERSION.to_le_bytes());
    encoded.extend_from_slice(&payload);

    let _ = std::fs::create_dir_all("saves");
    // Atomic write: a crash mid-write must never corrupt the existing save file.
    let final_path = format!("saves/{}.save", file_stem);
    let tmp_path = format!("{}.tmp", final_path);
    let result = std::fs::write(&tmp_path, encoded).and_then(|_| std::fs::rename(&tmp_path, &final_path));
    if let Err(err) = result {
        eprintln!("SAVE FAILED: could not write {}: {}", final_path, err);
    } else {
        println!("Saved game to {}", final_path);
    }
}

// Build and write a save in one step.
pub fn save_game(
    player: &Player,
    cached_dialogue_state: Option<SavedDialogue>,
    file_stem: &str,
    save_name: &str,
    thumbnail_png: Option<Vec<u8>>,
) {
    let save = GameSave {
        player: player.clone(),
        save_name: save_name.to_string(),
        cached_dialogue_state,
        timestamp: unix_now(),
        thumbnail_png,
    };
    write_game_save(file_stem, &save);
}

// Legacy-signature autosave used by code paths that have no thumbnail (phone save app, exits).
pub fn save_player(player: &Player, cached_dialogue_state: Option<SavedDialogue>) {
    let stem = player.save.to_string();
    save_game(player, cached_dialogue_state, &stem, "Autosave", None);
}

fn decode_game_save(bytes: &[u8]) -> Option<GameSave> {
    if bytes.len() > 8 && &bytes[0..4] == SAVE_MAGIC {
        let version = u32::from_le_bytes(bytes[4..8].try_into().ok()?);
        return match version {
            SAVE_VERSION => bincode::deserialize(&bytes[8..]).ok(),
            2 => {
                let old: GameSaveV2 = bincode::deserialize(&bytes[8..]).ok()?;
                Some(GameSave {
                    player: old.player.into(),
                    save_name: old.save_name,
                    cached_dialogue_state: old.cached_dialogue_state,
                    timestamp: old.timestamp,
                    thumbnail_png: old.thumbnail_png,
                })
            }
            _ => {
                eprintln!("save has unknown version {}", version);
                None
            }
        };
    }
    // Headerless file: a save from before the versioned format. Migrate it.
    let legacy: LegacyGameSave = bincode::deserialize(bytes).ok()?;
    Some(GameSave {
        player: legacy.player.into(),
        save_name: legacy.save_name,
        cached_dialogue_state: legacy.cached_dialogue_state.map(|old| {
            SavedDialogue::from_legacy(
                old.current_dialogue_index,
                old.choices_history,
                old.dialogue_file_path,
                old.saved_quest_item_id,
                old.saved_quest_character,
            )
        }),
        timestamp: 0,
        thumbnail_png: None,
    })
}

pub fn read_save_file(path: &std::path::Path) -> Option<GameSave> {
    let bytes = std::fs::read(path).ok()?;
    decode_game_save(&bytes)
}

pub fn read_quicksave() -> Option<GameSave> {
    read_save_file(std::path::Path::new(&format!("saves/{}.save", QUICKSAVE_STEM)))
}

fn save_file_paths() -> Vec<std::path::PathBuf> {
    let Ok(entries) = std::fs::read_dir("saves") else { return Vec::new() };
    entries
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| path.extension().and_then(|e| e.to_str()) == Some("save"))
        .collect()
}

// Every readable save, newest first. Timestamps of migrated legacy saves are 0, so those sort
// by file mtime instead.
pub fn list_saves() -> Vec<SaveSummary> {
    let mut summaries: Vec<(u64, SaveSummary)> = save_file_paths()
        .into_iter()
        .filter_map(|path| {
            let save = read_save_file(&path)?;
            let file_stem = path.file_stem()?.to_str()?.to_string();
            let mtime = std::fs::metadata(&path)
                .and_then(|m| m.modified())
                .ok()
                .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                .map(|d| d.as_secs())
                .unwrap_or(0);
            let sort_key = if save.timestamp > 0 { save.timestamp } else { mtime };
            let summary = SaveSummary {
                path: path.clone(),
                file_stem,
                save_name: save.save_name,
                timestamp: sort_key,
                thumbnail_png: save.thumbnail_png,
                location: save.player.location.clone(),
                building: save.player.building.clone(),
                in_dialogue: save.cached_dialogue_state.is_some(),
            };
            Some((sort_key, summary))
        })
        .collect();
    summaries.sort_by(|a, b| b.0.cmp(&a.0));
    summaries.into_iter().map(|(_, s)| s).collect()
}

// Delete a save selected from list_saves(). Keeping this next to the other save-file operations
// gives the menu one persistence API instead of making it manipulate save files directly.
pub fn delete_save(path: &std::path::Path) -> std::io::Result<()> {
    std::fs::remove_file(path)
}

// Specific save by legacy numeric id, or the most recent save of any kind (continue).
pub fn read_player(save: Option<&u64>) -> GameSave {
    if let Some(save) = save {
        let path = format!("saves/{}.save", save);
        return read_save_file(std::path::Path::new(&path)).unwrap_or_else(default_game_save);
    }
    list_saves()
        .first()
        .and_then(|summary| read_save_file(&summary.path))
        .unwrap_or_else(default_game_save)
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



pub(crate) fn default_player() -> Player {
    let known_characters: Vec<String> = vec![
        "amy".to_string(),
        "stella".to_string(),
        "rose".to_string(),
        "mina".to_string(),
        "trucy".to_string(),
        "sophia".to_string(),
        "isabel".to_string(),
        "melissa".to_string(),
        "tom".to_string(),
        "nar".to_string(),
        "lin".to_string(),
        "susie".to_string(),

    ];

    let mut default_player = Player {
        save: SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_secs() as u64,
        names: HashMap::new(),
        location: "sophia_classroom".to_string(),
        building: "school".to_string(),
        inventory: Vec::new(),
        player_stats: PlayerStats {
            money: 20000,
            elixer: 3000,
            max_money: DEFAULT_MAX_MONEY,
            max_elixer: DEFAULT_MAX_ELIXER,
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
        known_characters: known_characters.into_iter().collect(),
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
    let old_mom = player.names.get("mom").cloned().unwrap_or("?".to_string());

    player.names.clear();
    player.names.insert("mc".to_string(), old_mc);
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
