use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::default::Default;
use std::time::{SystemTime, UNIX_EPOCH};

use crate::dialogue::{SavedDialogue, SavedDialogueV3};
use crate::locations::DisabledGateway;
use crate::message_script::ContactMessageFlowState;
use crate::phone_apps::messages::{Message, Messages};
use crate::progress::{make_default_progress, AllCharacterStats};
use crate::quests::{get_first_quest, AllProgress, AllProgressV5, AllProgressV8, Item};
use crate::script_ir::ConditionExpr;
use crate::tilemapstate::PlayerOwnedTile;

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
            max_money: crate::game_config::get().new_game.max_money,
            max_elixer: crate::game_config::get().new_game.max_elixer,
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
    cached_dialogue_state: Option<SavedDialogueV3>,
    timestamp: u64,
    thumbnail_png: Option<Vec<u8>>,
}

// Save version 6 predates persistent scripted phone-message flows. Keep its exact Player layout
// because bincode fields are positional.
#[derive(Deserialize)]
#[cfg_attr(test, derive(Serialize))]
struct GameSaveV6 {
    player: PlayerV6,
    save_name: String,
    cached_dialogue_state: Option<SavedDialogue>,
    timestamp: u64,
    thumbnail_png: Option<Vec<u8>>,
}

// Save version 8 predates quest-step staging (AllProgress.step_staging) and named stage
// positions on presences. Keep the exact positional layout because bincode is positional.
#[derive(Deserialize)]
#[cfg_attr(test, derive(Serialize))]
struct GameSaveV8 {
    player: PlayerV8,
    save_name: String,
    cached_dialogue_state: Option<SavedDialogue>,
    timestamp: u64,
    thumbnail_png: Option<Vec<u8>>,
}

// Save version 9 predates the separation of replaceable common nouns from proper names.
// Keep its exact positional layout because bincode fields are positional.
#[derive(Deserialize)]
#[cfg_attr(test, derive(Serialize))]
struct GameSaveV9 {
    player: PlayerV9,
    save_name: String,
    cached_dialogue_state: Option<SavedDialogue>,
    timestamp: u64,
    thumbnail_png: Option<Vec<u8>>,
}

#[derive(Deserialize)]
#[cfg_attr(test, derive(Serialize))]
struct PlayerV9 {
    save: u64,
    names: HashMap<String, String>,
    location: String,
    building: String,
    inventory: Vec<Item>,
    player_stats: PlayerStats,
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
    character_presences: HashMap<String, CharacterPresence>,
    interaction_overrides: HashMap<String, InteractionOverride>,
    disabled_gateways: Vec<DisabledGateway>,
    exit_lock: bool,
    day_background_overrides: Vec<String>,
    owned_tiles: HashMap<(i32, i32), PlayerOwnedTile>,
    known_characters: HashSet<String>,
    script_variables: HashMap<String, i64>,
    bank_history: Vec<BankTransaction>,
    message_script_flows: HashMap<String, ContactMessageFlowState>,
}

impl From<PlayerV9> for Player {
    fn from(mut old: PlayerV9) -> Self {
        let words = take_legacy_words(&mut old.names);
        Self {
            save: old.save,
            names: old.names,
            words,
            location: old.location,
            building: old.building,
            inventory: old.inventory,
            player_stats: old.player_stats,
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
            character_presences: old.character_presences,
            interaction_overrides: old.interaction_overrides,
            disabled_gateways: old.disabled_gateways,
            exit_lock: old.exit_lock,
            day_background_overrides: old.day_background_overrides,
            owned_tiles: old.owned_tiles,
            known_characters: old.known_characters,
            script_variables: old.script_variables,
            bank_history: old.bank_history,
            message_script_flows: old.message_script_flows,
        }
    }
}

#[cfg(test)]
impl From<&Player> for PlayerV9 {
    fn from(player: &Player) -> Self {
        Self {
            save: player.save,
            names: player.names.clone(),
            location: player.location.clone(),
            building: player.building.clone(),
            inventory: player.inventory.clone(),
            player_stats: player.player_stats.clone(),
            time: player.time,
            active_dialogue: player.active_dialogue.clone(),
            in_dialogue: player.in_dialogue,
            active_quest_id: player.active_quest_id,
            in_quest_story_progress: player.in_quest_story_progress,
            main_story_progress: player.main_story_progress,
            character_stats: player.character_stats.clone(),
            all_quests: player.all_quests.clone(),
            dev_mode: player.dev_mode,
            phone_dev_mode: player.phone_dev_mode,
            dialogue_dev_mode: player.dialogue_dev_mode,
            day_of_the_week: player.day_of_the_week,
            phone_state: player.phone_state.clone(),
            character_activations: player.character_activations.clone(),
            character_presences: player.character_presences.clone(),
            interaction_overrides: player.interaction_overrides.clone(),
            disabled_gateways: player.disabled_gateways.clone(),
            exit_lock: player.exit_lock,
            day_background_overrides: player.day_background_overrides.clone(),
            owned_tiles: player.owned_tiles.clone(),
            known_characters: player.known_characters.clone(),
            script_variables: player.script_variables.clone(),
            bank_history: player.bank_history.clone(),
            message_script_flows: player.message_script_flows.clone(),
        }
    }
}

#[derive(Deserialize)]
#[cfg_attr(test, derive(Serialize))]
struct PlayerV8 {
    save: u64,
    names: HashMap<String, String>,
    location: String,
    building: String,
    inventory: Vec<Item>,
    player_stats: PlayerStats,
    time: u8,
    active_dialogue: String,
    in_dialogue: bool,
    active_quest_id: Option<i32>,
    in_quest_story_progress: Option<i32>,
    main_story_progress: i32,
    character_stats: AllCharacterStats,
    all_quests: AllProgressV8,
    dev_mode: bool,
    phone_dev_mode: bool,
    dialogue_dev_mode: bool,
    day_of_the_week: u8,
    phone_state: PhoneState,
    character_activations: HashMap<(String, String), CharacterActivation>,
    character_presences: HashMap<String, CharacterPresenceV8>,
    interaction_overrides: HashMap<String, InteractionOverride>,
    disabled_gateways: Vec<DisabledGateway>,
    exit_lock: bool,
    day_background_overrides: Vec<String>,
    owned_tiles: HashMap<(i32, i32), PlayerOwnedTile>,
    known_characters: HashSet<String>,
    script_variables: HashMap<String, i64>,
    bank_history: Vec<BankTransaction>,
    message_script_flows: HashMap<String, ContactMessageFlowState>,
}

// CharacterPresence before it carried a named stage position.
#[derive(Clone, Debug, Deserialize)]
#[cfg_attr(test, derive(Serialize))]
struct CharacterPresenceV8 {
    id: String,
    character: String,
    displayed_characters: Vec<(String, String)>,
    building: String,
    location: String,
    times: Vec<u8>,
    days: Option<Vec<u8>>,
    dialogue_id: Option<String>,
    priority: i32,
    condition: Option<ConditionExpr>,
}

impl From<CharacterPresenceV8> for CharacterPresence {
    fn from(old: CharacterPresenceV8) -> Self {
        CharacterPresence {
            id: old.id,
            character: old.character,
            displayed_characters: old.displayed_characters,
            building: old.building,
            location: old.location,
            times: old.times,
            days: old.days,
            dialogue_id: old.dialogue_id,
            priority: old.priority,
            condition: old.condition,
            position: None,
        }
    }
}

#[cfg(test)]
impl From<&CharacterPresence> for CharacterPresenceV8 {
    fn from(presence: &CharacterPresence) -> Self {
        Self {
            id: presence.id.clone(),
            character: presence.character.clone(),
            displayed_characters: presence.displayed_characters.clone(),
            building: presence.building.clone(),
            location: presence.location.clone(),
            times: presence.times.clone(),
            days: presence.days.clone(),
            dialogue_id: presence.dialogue_id.clone(),
            priority: presence.priority,
            condition: presence.condition.clone(),
        }
    }
}

impl From<PlayerV8> for Player {
    fn from(mut old: PlayerV8) -> Self {
        let words = take_legacy_words(&mut old.names);
        Player {
            save: old.save,
            names: old.names,
            words,
            location: old.location,
            building: old.building,
            inventory: old.inventory,
            player_stats: old.player_stats,
            time: old.time,
            active_dialogue: old.active_dialogue,
            in_dialogue: old.in_dialogue,
            active_quest_id: old.active_quest_id,
            in_quest_story_progress: old.in_quest_story_progress,
            main_story_progress: old.main_story_progress,
            character_stats: old.character_stats,
            all_quests: old.all_quests.into(),
            dev_mode: old.dev_mode,
            phone_dev_mode: old.phone_dev_mode,
            dialogue_dev_mode: old.dialogue_dev_mode,
            day_of_the_week: old.day_of_the_week,
            phone_state: old.phone_state,
            character_activations: old.character_activations,
            character_presences: old
                .character_presences
                .into_iter()
                .map(|(id, presence)| (id, presence.into()))
                .collect(),
            interaction_overrides: old.interaction_overrides,
            disabled_gateways: old.disabled_gateways,
            exit_lock: old.exit_lock,
            day_background_overrides: old.day_background_overrides,
            owned_tiles: old.owned_tiles,
            known_characters: old.known_characters,
            script_variables: old.script_variables,
            bank_history: old.bank_history,
            message_script_flows: old.message_script_flows,
        }
    }
}

#[cfg(test)]
impl From<&Player> for PlayerV8 {
    fn from(player: &Player) -> Self {
        Self {
            save: player.save,
            names: player.names.clone(),
            location: player.location.clone(),
            building: player.building.clone(),
            inventory: player.inventory.clone(),
            player_stats: player.player_stats.clone(),
            time: player.time,
            active_dialogue: player.active_dialogue.clone(),
            in_dialogue: player.in_dialogue,
            active_quest_id: player.active_quest_id,
            in_quest_story_progress: player.in_quest_story_progress,
            main_story_progress: player.main_story_progress,
            character_stats: player.character_stats.clone(),
            all_quests: AllProgressV8::from(&player.all_quests),
            dev_mode: player.dev_mode,
            phone_dev_mode: player.phone_dev_mode,
            dialogue_dev_mode: player.dialogue_dev_mode,
            day_of_the_week: player.day_of_the_week,
            phone_state: player.phone_state.clone(),
            character_activations: player.character_activations.clone(),
            character_presences: player
                .character_presences
                .iter()
                .map(|(id, presence)| (id.clone(), CharacterPresenceV8::from(presence)))
                .collect(),
            interaction_overrides: player.interaction_overrides.clone(),
            disabled_gateways: player.disabled_gateways.clone(),
            exit_lock: player.exit_lock,
            day_background_overrides: player.day_background_overrides.clone(),
            owned_tiles: player.owned_tiles.clone(),
            known_characters: player.known_characters.clone(),
            script_variables: player.script_variables.clone(),
            bank_history: player.bank_history.clone(),
            message_script_flows: player.message_script_flows.clone(),
        }
    }
}

// Save version 7 predates scheduled multi-presence records and scoped interaction overrides.
// Keep the exact positional layout because bincode does not carry field names.
#[derive(Deserialize)]
#[cfg_attr(test, derive(Serialize))]
struct GameSaveV7 {
    player: PlayerV7,
    save_name: String,
    cached_dialogue_state: Option<SavedDialogue>,
    timestamp: u64,
    thumbnail_png: Option<Vec<u8>>,
}

#[derive(Deserialize)]
#[cfg_attr(test, derive(Serialize))]
struct PlayerV7 {
    save: u64,
    names: HashMap<String, String>,
    location: String,
    building: String,
    inventory: Vec<Item>,
    player_stats: PlayerStats,
    time: u8,
    active_dialogue: String,
    in_dialogue: bool,
    active_quest_id: Option<i32>,
    in_quest_story_progress: Option<i32>,
    main_story_progress: i32,
    character_stats: AllCharacterStats,
    all_quests: AllProgressV8,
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
    script_variables: HashMap<String, i64>,
    bank_history: Vec<BankTransaction>,
    message_script_flows: HashMap<String, ContactMessageFlowState>,
}

impl From<PlayerV7> for Player {
    fn from(mut old: PlayerV7) -> Self {
        let words = take_legacy_words(&mut old.names);
        Player {
            save: old.save,
            names: old.names,
            words,
            location: old.location,
            building: old.building,
            inventory: old.inventory,
            player_stats: old.player_stats,
            time: old.time,
            active_dialogue: old.active_dialogue,
            in_dialogue: old.in_dialogue,
            active_quest_id: old.active_quest_id,
            in_quest_story_progress: old.in_quest_story_progress,
            main_story_progress: old.main_story_progress,
            character_stats: old.character_stats,
            all_quests: old.all_quests.into(),
            dev_mode: old.dev_mode,
            phone_dev_mode: old.phone_dev_mode,
            dialogue_dev_mode: old.dialogue_dev_mode,
            day_of_the_week: old.day_of_the_week,
            phone_state: old.phone_state,
            character_activations: old.character_activations,
            character_presences: HashMap::new(),
            interaction_overrides: HashMap::new(),
            disabled_gateways: old.disabled_gateways,
            exit_lock: old.exit_lock,
            day_background_overrides: old.day_background_overrides,
            owned_tiles: old.owned_tiles,
            known_characters: old.known_characters,
            script_variables: old.script_variables,
            bank_history: old.bank_history,
            message_script_flows: old.message_script_flows,
        }
    }
}

#[cfg(test)]
impl From<&Player> for PlayerV7 {
    fn from(player: &Player) -> Self {
        Self {
            save: player.save,
            names: player.names.clone(),
            location: player.location.clone(),
            building: player.building.clone(),
            inventory: player.inventory.clone(),
            player_stats: player.player_stats.clone(),
            time: player.time,
            active_dialogue: player.active_dialogue.clone(),
            in_dialogue: player.in_dialogue,
            active_quest_id: player.active_quest_id,
            in_quest_story_progress: player.in_quest_story_progress,
            main_story_progress: player.main_story_progress,
            character_stats: player.character_stats.clone(),
            all_quests: AllProgressV8::from(&player.all_quests),
            dev_mode: player.dev_mode,
            phone_dev_mode: player.phone_dev_mode,
            dialogue_dev_mode: player.dialogue_dev_mode,
            day_of_the_week: player.day_of_the_week,
            phone_state: player.phone_state.clone(),
            character_activations: player.character_activations.clone(),
            disabled_gateways: player.disabled_gateways.clone(),
            exit_lock: player.exit_lock,
            day_background_overrides: player.day_background_overrides.clone(),
            owned_tiles: player.owned_tiles.clone(),
            known_characters: player.known_characters.clone(),
            script_variables: player.script_variables.clone(),
            bank_history: player.bank_history.clone(),
            message_script_flows: player.message_script_flows.clone(),
        }
    }
}

#[derive(Deserialize)]
#[cfg_attr(test, derive(Serialize))]
struct PlayerV6 {
    save: u64,
    names: HashMap<String, String>,
    location: String,
    building: String,
    inventory: Vec<Item>,
    player_stats: PlayerStats,
    time: u8,
    active_dialogue: String,
    in_dialogue: bool,
    active_quest_id: Option<i32>,
    in_quest_story_progress: Option<i32>,
    main_story_progress: i32,
    character_stats: AllCharacterStats,
    all_quests: AllProgressV8,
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
    script_variables: HashMap<String, i64>,
    bank_history: Vec<BankTransaction>,
}

impl From<PlayerV6> for Player {
    fn from(mut old: PlayerV6) -> Self {
        let words = take_legacy_words(&mut old.names);
        Player {
            save: old.save,
            names: old.names,
            words,
            location: old.location,
            building: old.building,
            inventory: old.inventory,
            player_stats: old.player_stats,
            time: old.time,
            active_dialogue: old.active_dialogue,
            in_dialogue: old.in_dialogue,
            active_quest_id: old.active_quest_id,
            in_quest_story_progress: old.in_quest_story_progress,
            main_story_progress: old.main_story_progress,
            character_stats: old.character_stats,
            all_quests: old.all_quests.into(),
            dev_mode: old.dev_mode,
            phone_dev_mode: old.phone_dev_mode,
            dialogue_dev_mode: old.dialogue_dev_mode,
            day_of_the_week: old.day_of_the_week,
            phone_state: old.phone_state,
            character_activations: old.character_activations,
            character_presences: HashMap::new(),
            interaction_overrides: HashMap::new(),
            disabled_gateways: old.disabled_gateways,
            exit_lock: old.exit_lock,
            day_background_overrides: old.day_background_overrides,
            owned_tiles: old.owned_tiles,
            known_characters: old.known_characters,
            script_variables: old.script_variables,
            bank_history: old.bank_history,
            message_script_flows: HashMap::new(),
        }
    }
}

#[cfg(test)]
impl From<&Player> for PlayerV6 {
    fn from(player: &Player) -> Self {
        PlayerV6 {
            save: player.save,
            names: player.names.clone(),
            location: player.location.clone(),
            building: player.building.clone(),
            inventory: player.inventory.clone(),
            player_stats: player.player_stats.clone(),
            time: player.time,
            active_dialogue: player.active_dialogue.clone(),
            in_dialogue: player.in_dialogue,
            active_quest_id: player.active_quest_id,
            in_quest_story_progress: player.in_quest_story_progress,
            main_story_progress: player.main_story_progress,
            character_stats: player.character_stats.clone(),
            all_quests: AllProgressV8::from(&player.all_quests),
            dev_mode: player.dev_mode,
            phone_dev_mode: player.phone_dev_mode,
            dialogue_dev_mode: player.dialogue_dev_mode,
            day_of_the_week: player.day_of_the_week,
            phone_state: player.phone_state.clone(),
            character_activations: player.character_activations.clone(),
            disabled_gateways: player.disabled_gateways.clone(),
            exit_lock: player.exit_lock,
            day_background_overrides: player.day_background_overrides.clone(),
            owned_tiles: player.owned_tiles.clone(),
            known_characters: player.known_characters.clone(),
            script_variables: player.script_variables.clone(),
            bank_history: player.bank_history.clone(),
        }
    }
}

// Byte-for-byte layout of save version 5 (before quest activation conditions were stored beside
// quest progress). Player itself already had bank_history in this version.
#[derive(Deserialize)]
#[cfg_attr(test, derive(Serialize))]
struct GameSaveV5 {
    player: PlayerV5,
    save_name: String,
    cached_dialogue_state: Option<SavedDialogue>,
    timestamp: u64,
    thumbnail_png: Option<Vec<u8>>,
}

#[derive(Deserialize)]
#[cfg_attr(test, derive(Serialize))]
struct PlayerV5 {
    save: u64,
    names: HashMap<String, String>,
    location: String,
    building: String,
    inventory: Vec<Item>,
    player_stats: PlayerStats,
    time: u8,
    active_dialogue: String,
    in_dialogue: bool,
    active_quest_id: Option<i32>,
    in_quest_story_progress: Option<i32>,
    main_story_progress: i32,
    character_stats: AllCharacterStats,
    all_quests: AllProgressV5,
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
    script_variables: HashMap<String, i64>,
    bank_history: Vec<BankTransaction>,
}

impl From<PlayerV5> for Player {
    fn from(mut old: PlayerV5) -> Self {
        let words = take_legacy_words(&mut old.names);
        Player {
            save: old.save,
            names: old.names,
            words,
            location: old.location,
            building: old.building,
            inventory: old.inventory,
            player_stats: old.player_stats,
            time: old.time,
            active_dialogue: old.active_dialogue,
            in_dialogue: old.in_dialogue,
            active_quest_id: old.active_quest_id,
            in_quest_story_progress: old.in_quest_story_progress,
            main_story_progress: old.main_story_progress,
            character_stats: old.character_stats,
            all_quests: old.all_quests.into(),
            dev_mode: old.dev_mode,
            phone_dev_mode: old.phone_dev_mode,
            dialogue_dev_mode: old.dialogue_dev_mode,
            day_of_the_week: old.day_of_the_week,
            phone_state: old.phone_state,
            character_activations: old.character_activations,
            character_presences: HashMap::new(),
            interaction_overrides: HashMap::new(),
            disabled_gateways: old.disabled_gateways,
            exit_lock: old.exit_lock,
            day_background_overrides: old.day_background_overrides,
            owned_tiles: old.owned_tiles,
            known_characters: old.known_characters,
            script_variables: old.script_variables,
            bank_history: old.bank_history,
            message_script_flows: HashMap::new(),
        }
    }
}

// Byte-for-byte layout of save version 4 (before Player.bank_history existed). Saves are
// bincode, which is positional: a new Player field always needs a new save version plus one
// of these frozen layouts, `#[serde(default)]` alone cannot migrate them.
#[derive(Deserialize)]
#[cfg_attr(test, derive(Serialize))]
struct GameSaveV4 {
    player: PlayerV4,
    save_name: String,
    cached_dialogue_state: Option<SavedDialogue>,
    timestamp: u64,
    thumbnail_png: Option<Vec<u8>>,
}

#[derive(Deserialize)]
#[cfg_attr(test, derive(Serialize))]
struct PlayerV4 {
    save: u64,
    names: HashMap<String, String>,
    location: String,
    building: String,
    inventory: Vec<Item>,
    player_stats: PlayerStats,
    time: u8,
    active_dialogue: String,
    in_dialogue: bool,
    active_quest_id: Option<i32>,
    in_quest_story_progress: Option<i32>,
    main_story_progress: i32,
    character_stats: AllCharacterStats,
    all_quests: AllProgressV5,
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
    script_variables: HashMap<String, i64>,
}

impl From<PlayerV4> for Player {
    fn from(mut old: PlayerV4) -> Self {
        let words = take_legacy_words(&mut old.names);
        Player {
            save: old.save,
            names: old.names,
            words,
            location: old.location,
            building: old.building,
            inventory: old.inventory,
            player_stats: old.player_stats,
            time: old.time,
            active_dialogue: old.active_dialogue,
            in_dialogue: old.in_dialogue,
            active_quest_id: old.active_quest_id,
            in_quest_story_progress: old.in_quest_story_progress,
            main_story_progress: old.main_story_progress,
            character_stats: old.character_stats,
            all_quests: old.all_quests.into(),
            dev_mode: old.dev_mode,
            phone_dev_mode: old.phone_dev_mode,
            dialogue_dev_mode: old.dialogue_dev_mode,
            day_of_the_week: old.day_of_the_week,
            phone_state: old.phone_state,
            character_activations: old.character_activations,
            character_presences: HashMap::new(),
            interaction_overrides: HashMap::new(),
            disabled_gateways: old.disabled_gateways,
            exit_lock: old.exit_lock,
            day_background_overrides: old.day_background_overrides,
            owned_tiles: old.owned_tiles,
            known_characters: old.known_characters,
            script_variables: old.script_variables,
            bank_history: Vec::new(),
            message_script_flows: HashMap::new(),
        }
    }
}

// Byte-for-byte layout of save version 3 (before Player.script_variables and
// SavedDialogue.call_stack existed).
#[derive(Deserialize)]
struct GameSaveV3 {
    player: PlayerV3,
    save_name: String,
    cached_dialogue_state: Option<SavedDialogueV3>,
    timestamp: u64,
    thumbnail_png: Option<Vec<u8>>,
}

#[derive(Deserialize)]
struct PlayerV3 {
    save: u64,
    names: HashMap<String, String>,
    location: String,
    building: String,
    inventory: Vec<Item>,
    player_stats: PlayerStats,
    time: u8,
    active_dialogue: String,
    in_dialogue: bool,
    active_quest_id: Option<i32>,
    in_quest_story_progress: Option<i32>,
    main_story_progress: i32,
    character_stats: AllCharacterStats,
    all_quests: AllProgressV5,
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

impl From<PlayerV3> for Player {
    fn from(mut old: PlayerV3) -> Self {
        let words = take_legacy_words(&mut old.names);
        Player {
            save: old.save,
            names: old.names,
            words,
            location: old.location,
            building: old.building,
            inventory: old.inventory,
            player_stats: old.player_stats,
            time: old.time,
            active_dialogue: old.active_dialogue,
            in_dialogue: old.in_dialogue,
            active_quest_id: old.active_quest_id,
            in_quest_story_progress: old.in_quest_story_progress,
            main_story_progress: old.main_story_progress,
            character_stats: old.character_stats,
            all_quests: old.all_quests.into(),
            dev_mode: old.dev_mode,
            phone_dev_mode: old.phone_dev_mode,
            dialogue_dev_mode: old.dialogue_dev_mode,
            day_of_the_week: old.day_of_the_week,
            phone_state: old.phone_state,
            character_activations: old.character_activations,
            character_presences: HashMap::new(),
            interaction_overrides: HashMap::new(),
            disabled_gateways: old.disabled_gateways,
            exit_lock: old.exit_lock,
            day_background_overrides: old.day_background_overrides,
            owned_tiles: old.owned_tiles,
            known_characters: old.known_characters,
            script_variables: HashMap::new(),
            bank_history: Vec::new(),
            message_script_flows: HashMap::new(),
        }
    }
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
    all_quests: AllProgressV5,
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
    fn from(mut old: PlayerV2) -> Self {
        let words = take_legacy_words(&mut old.names);
        Player {
            save: old.save,
            names: old.names,
            words,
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
            all_quests: old.all_quests.into(),
            dev_mode: old.dev_mode,
            phone_dev_mode: old.phone_dev_mode,
            dialogue_dev_mode: old.dialogue_dev_mode,
            day_of_the_week: old.day_of_the_week,
            phone_state: old.phone_state,
            character_activations: old.character_activations,
            character_presences: HashMap::new(),
            interaction_overrides: HashMap::new(),
            disabled_gateways: old.disabled_gateways,
            exit_lock: old.exit_lock,
            day_background_overrides: old.day_background_overrides,
            owned_tiles: old.owned_tiles,
            known_characters: old.known_characters,
            script_variables: HashMap::new(),
            bank_history: Vec::new(),
            message_script_flows: HashMap::new(),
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
const SAVE_VERSION: u32 = 10;

const LEGACY_WORD_KEYS: &[&str] = &[
    "mom",
    "son",
    "mother",
    "mothers",
    "half-brother",
    "half-sister",
    "half-sisters",
    "sister",
    "sisters",
    "sis",
    "father",
    "dad",
    "bro",
    "brother",
];

fn take_legacy_words(names: &mut HashMap<String, String>) -> HashMap<String, String> {
    LEGACY_WORD_KEYS
        .iter()
        .map(|key| {
            (
                (*key).to_string(),
                names
                    .remove(*key)
                    .unwrap_or_else(|| if *key == "mom" { "?" } else { *key }.to_string()),
            )
        })
        .collect()
}

fn normalize_word_storage(player: &mut Player) {
    if !player.words.contains_key("mom") {
        let value = player
            .names
            .remove("mom")
            .unwrap_or_else(|| "?".to_string());
        player.words.insert("mom".to_string(), value);
    } else {
        player.names.remove("mom");
    }
}

pub struct SaveSummary {
    pub path: std::path::PathBuf,
    pub file_stem: String,
    pub save_name: String,
    pub timestamp: u64,
    pub thumbnail_png: Option<Vec<u8>>,
    pub location: String,
    pub building: String,
    #[allow(dead_code)] // Save-browser metadata retained for alternate front ends.
    pub in_dialogue: bool,
}

pub const QUICKSAVE_STEM: &str = "quicksave";

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct SaveSortKey {
    logical_seconds: u64,
    modified_nanos: u128,
    file_stem: String,
}

fn unix_now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

// Turn a player-typed save name into a safe file stem; collisions overwrite, which is exactly
// the "save under the same name replaces it" behavior the save menu promises.
pub fn sanitize_save_stem(name: &str) -> String {
    let stem: String = name
        .trim()
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .take(40)
        .collect();
    if stem.is_empty() {
        "unnamed".to_string()
    } else {
        stem.to_lowercase()
    }
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Player {
    pub save: u64,
    pub names: HashMap<String, String>,
    pub words: HashMap<String, String>,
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
    // New authored presence records use stable ids, allowing more than one independently
    // clickable character and more than one schedule at the same building/location. The old map
    // remains readable so existing saves and dialogue content continue to work.
    pub character_presences: HashMap<String, CharacterPresence>,
    // Dialogue-selected follow-ups scoped by BOTH building and location.
    pub interaction_overrides: HashMap<String, InteractionOverride>,
    pub disabled_gateways: Vec<DisabledGateway>,
    pub exit_lock: bool,
    pub day_background_overrides: Vec<String>,
    pub owned_tiles: HashMap<(i32, i32), PlayerOwnedTile>,
    pub known_characters: HashSet<String>,
    // General-purpose script variables written by the $set dialogue directive and read by
    // "$if var <name> ..." conditions. Unset names read as 0.
    pub script_variables: HashMap<String, i64>,
    // Money ledger shown by the phone's bank app, newest entry last. Added in save version 5;
    // older saves migrate through PlayerV4 with an empty ledger.
    pub bank_history: Vec<BankTransaction>,
    // Completed bubbles remain in phone_state.messages. Only resumable script anchors and
    // same-contact queues are stored here.
    pub message_script_flows: HashMap<String, ContactMessageFlowState>,
}

// One money change as the bank app displays it. `day`/`time` are the in-game moment the
// change happened.
#[derive(Clone, Serialize, Deserialize, Debug)]
pub struct BankTransaction {
    pub amount: i64,
    pub balance_after: i64,
    pub label: String,
    pub day: u8,
    pub time: u8,
}

// The bank app shows recent activity only; older entries fall off so saves stay small.
const BANK_HISTORY_LIMIT: usize = 40;

impl Player {
    pub fn pay(&mut self, money_cost: i64, elixer_cost: i64, label: &str) -> bool {
        if self.player_stats.money >= money_cost && self.player_stats.elixer >= elixer_cost {
            self.player_stats.elixer -= elixer_cost;
            self.player_stats.money -= money_cost;
            self.record_bank_transaction(-money_cost, label);
            true
        } else {
            false
        }
    }

    pub fn record_bank_transaction(&mut self, amount: i64, label: &str) {
        if amount == 0 {
            return;
        }
        self.bank_history.push(BankTransaction {
            amount,
            balance_after: self.player_stats.money,
            label: label.to_string(),
            day: self.day_of_the_week,
            time: self.time,
        });
        if self.bank_history.len() > BANK_HISTORY_LIMIT {
            let excess = self.bank_history.len() - BANK_HISTORY_LIMIT;
            self.bank_history.drain(0..excess);
        }
    }

    pub fn receive_tile(&mut self, x: i32, y: i32, tile: PlayerOwnedTile) {
        self.owned_tiles.insert((x, y), tile);
    }

    pub fn purchase_tile(
        &mut self,
        x: i32,
        y: i32,
        tile: PlayerOwnedTile,
        purchase_variable: Option<&str>,
    ) {
        self.receive_tile(x, y, tile);
        if let Some(variable) = purchase_variable {
            self.script_variables.insert(variable.to_lowercase(), 1);
        }
    }

    pub fn get_tile_level(&self, x: i32, y: i32) -> Option<PlayerOwnedTile> {
        self.owned_tiles.get(&(x, y)).cloned()
    }

    pub fn concat_character_activations(
        &mut self,
        new_activations: HashMap<(String, String), CharacterActivation>,
    ) {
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
    // Named stage position (see stage_positions.rs); None uses the configured default slot.
    // Runtime-only (filled from presences/quests when a room is resolved): skipped so the
    // legacy character_activations maps inside every frozen save layout keep their byte layout.
    #[serde(skip)]
    pub position: Option<String>,
}

#[derive(Clone, Serialize, Deserialize, Debug)]
pub struct CharacterPresence {
    pub id: String,
    pub character: String,
    pub displayed_characters: Vec<(String, String)>,
    pub building: String,
    pub location: String,
    pub times: Vec<u8>,
    pub days: Option<Vec<u8>>,
    pub dialogue_id: Option<String>,
    pub priority: i32,
    pub condition: Option<ConditionExpr>,
    #[serde(default)]
    pub position: Option<String>,
}

impl CharacterPresence {
    pub fn is_active(&self, player: &Player) -> bool {
        self.building.eq_ignore_ascii_case(&player.building)
            && self.location.eq_ignore_ascii_case(&player.location)
            && self.times.contains(&player.time)
            && self
                .days
                .as_ref()
                .is_none_or(|days| days.contains(&player.day_of_the_week))
            && self
                .condition
                .as_ref()
                .is_none_or(|condition| condition.eval(player))
    }

    pub fn as_activation(&self) -> CharacterActivation {
        CharacterActivation {
            character: self.character.clone(),
            displayed_characters: self.displayed_characters.clone(),
            time: self.times.first().copied().unwrap_or(0),
            days: self.days.clone(),
            position: self.position.clone(),
        }
    }
}

#[derive(Clone, Copy, Serialize, Deserialize, Debug, PartialEq, Eq)]
pub enum InteractionRepeat {
    Once,
    Persistent,
}

#[derive(Clone, Serialize, Deserialize, Debug)]
pub struct InteractionOverride {
    pub id: String,
    pub character: String,
    pub dialogue_id: String,
    pub label: String,
    pub building: String,
    pub location: String,
    pub priority: i32,
    pub repeat: InteractionRepeat,
    pub times: Option<Vec<u8>>,
    pub days: Option<Vec<u8>>,
    pub condition: Option<ConditionExpr>,
}

impl InteractionOverride {
    pub fn matches(&self, player: &Player, character: &str) -> bool {
        self.character.eq_ignore_ascii_case(character)
            && self.building.eq_ignore_ascii_case(&player.building)
            && self.location.eq_ignore_ascii_case(&player.location)
            && self
                .times
                .as_ref()
                .is_none_or(|times| times.contains(&player.time))
            && self
                .days
                .as_ref()
                .is_none_or(|days| days.contains(&player.day_of_the_week))
            && self
                .condition
                .as_ref()
                .is_none_or(|condition| condition.eval(player))
    }
}

pub fn add_player_stats(player_stats: &mut PlayerStats, rewards: &PlayerStats) {
    player_stats.money =
        (player_stats.money + rewards.money).clamp(0, player_stats.max_money.max(0));
    player_stats.elixer =
        (player_stats.elixer + rewards.elixer).clamp(0, player_stats.max_elixer.max(0));
    // player_stats.health += rewards.health;
    // player_stats.energy += rewards.energy;
    // player_stats.intelligence += rewards.intelligence;
    // player_stats.strength += rewards.strength;
    // player_stats.fame += rewards.fame;
    // player_stats.loyalty += rewards.loyalty;
    // player_stats.infamy += rewards.infamy;
}

pub fn add_player_items(player_items: &mut Vec<Item>, rewards: &[Item]) {
    for reward in rewards {
        // Check if an item with the same name already exists
        if let Some(existing_item) = player_items
            .iter_mut()
            .find(|item| item.item.eq_ignore_ascii_case(&reward.item))
        {
            existing_item.amount = (existing_item.amount + reward.amount).max(0);
        } else {
            // A loss cannot create a negative inventory entry.
            if reward.amount > 0 {
                player_items.push(reward.clone());
            }
        }
    }
    player_items.retain(|item| item.amount > 0);
}

pub fn get_default_phone_state() -> PhoneState {
    let definition = &crate::game_config::get().phone;
    let mut messages = Messages {
        messages: HashMap::new(),
    };
    for seed in &definition.initial_messages {
        let contact_name = crate::game_config::get()
            .characters
            .characters
            .iter()
            .find(|character| character.id.eq_ignore_ascii_case(&seed.contact))
            .map(|character| character.display_name.clone())
            .unwrap_or_else(|| seed.contact.clone());
        let timestamp = crate::phone_apps::messages::get_unix_time();
        let optional_mc_responses = if seed.responses.is_empty() {
            None
        } else {
            Some(
                seed.responses
                    .iter()
                    .map(|response| Message {
                        sender: "[mc]".to_string(),
                        message: response.text.clone(),
                        image: None,
                        optional_mc_responses: None,
                        character_responses: response.reply.as_ref().map(|reply| {
                            vec![Message {
                                sender: contact_name.clone(),
                                message: reply.clone(),
                                ..Message::default()
                            }]
                        }),
                        timestamp,
                        mc_sent_message: true,
                        ..Message::default()
                    })
                    .collect(),
            )
        };
        let message = Message {
            sender: if seed.sent_by_player {
                "[mc]".to_string()
            } else {
                contact_name.clone()
            },
            message: seed.text.clone(),
            image: seed.image.clone(),
            optional_mc_responses,
            timestamp,
            mc_sent_message: seed.sent_by_player,
            ..Message::default()
        };
        let thread = messages
            .messages
            .entry(contact_name)
            .or_default();
        thread.messages.push(message);
        thread.message_index = thread.messages.len().saturating_sub(1) as u32;
        thread.read = seed.sent_by_player;
    }
    PhoneState {
        apps_inaccessable: definition.locked_apps.clone(),
        messages,
        owned_backgrounds: definition.starting_wallpapers.clone(),
        active_background: definition.active_wallpaper.clone(),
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
    let result =
        std::fs::write(&tmp_path, encoded).and_then(|_| std::fs::rename(&tmp_path, &final_path));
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
#[allow(dead_code)]
pub fn save_player(player: &Player, cached_dialogue_state: Option<SavedDialogue>) {
    let stem = player.save.to_string();
    save_game(player, cached_dialogue_state, &stem, "Autosave", None);
}

fn decode_game_save(bytes: &[u8]) -> Option<GameSave> {
    if bytes.len() > 8 && &bytes[0..4] == SAVE_MAGIC {
        let version = u32::from_le_bytes(bytes[4..8].try_into().ok()?);
        let mut save = match version {
            SAVE_VERSION => bincode::deserialize(&bytes[8..]).ok(),
            9 => {
                let old: GameSaveV9 = bincode::deserialize(&bytes[8..]).ok()?;
                Some(GameSave {
                    player: old.player.into(),
                    save_name: old.save_name,
                    cached_dialogue_state: old.cached_dialogue_state,
                    timestamp: old.timestamp,
                    thumbnail_png: old.thumbnail_png,
                })
            }
            8 => {
                let old: GameSaveV8 = bincode::deserialize(&bytes[8..]).ok()?;
                Some(GameSave {
                    player: old.player.into(),
                    save_name: old.save_name,
                    cached_dialogue_state: old.cached_dialogue_state,
                    timestamp: old.timestamp,
                    thumbnail_png: old.thumbnail_png,
                })
            }
            6 => {
                let old: GameSaveV6 = bincode::deserialize(&bytes[8..]).ok()?;
                Some(GameSave {
                    player: old.player.into(),
                    save_name: old.save_name,
                    cached_dialogue_state: old.cached_dialogue_state,
                    timestamp: old.timestamp,
                    thumbnail_png: old.thumbnail_png,
                })
            }
            7 => {
                let old: GameSaveV7 = bincode::deserialize(&bytes[8..]).ok()?;
                Some(GameSave {
                    player: old.player.into(),
                    save_name: old.save_name,
                    cached_dialogue_state: old.cached_dialogue_state,
                    timestamp: old.timestamp,
                    thumbnail_png: old.thumbnail_png,
                })
            }
            5 => {
                let old: GameSaveV5 = bincode::deserialize(&bytes[8..]).ok()?;
                Some(GameSave {
                    player: old.player.into(),
                    save_name: old.save_name,
                    cached_dialogue_state: old.cached_dialogue_state,
                    timestamp: old.timestamp,
                    thumbnail_png: old.thumbnail_png,
                })
            }
            4 => {
                let old: GameSaveV4 = bincode::deserialize(&bytes[8..]).ok()?;
                Some(GameSave {
                    player: old.player.into(),
                    save_name: old.save_name,
                    cached_dialogue_state: old.cached_dialogue_state,
                    timestamp: old.timestamp,
                    thumbnail_png: old.thumbnail_png,
                })
            }
            3 => {
                let old: GameSaveV3 = bincode::deserialize(&bytes[8..]).ok()?;
                Some(GameSave {
                    player: old.player.into(),
                    save_name: old.save_name,
                    cached_dialogue_state: old.cached_dialogue_state.map(Into::into),
                    timestamp: old.timestamp,
                    thumbnail_png: old.thumbnail_png,
                })
            }
            2 => {
                let old: GameSaveV2 = bincode::deserialize(&bytes[8..]).ok()?;
                Some(GameSave {
                    player: old.player.into(),
                    save_name: old.save_name,
                    cached_dialogue_state: old.cached_dialogue_state.map(Into::into),
                    timestamp: old.timestamp,
                    thumbnail_png: old.thumbnail_png,
                })
            }
            _ => {
                eprintln!("save has unknown version {}", version);
                None
            }
        }?;
        normalize_word_storage(&mut save.player);
        save.player.phone_state.messages.normalize_contact_threads();
        crate::message_script::normalize_flow_contacts(&mut save.player.message_script_flows);
        return Some(save);
    }
    // Headerless file: a save from before the versioned format. Migrate it.
    let legacy: LegacyGameSave = bincode::deserialize(bytes).ok()?;
    let mut save = GameSave {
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
    };
    normalize_word_storage(&mut save.player);
    save.player.phone_state.messages.normalize_contact_threads();
    crate::message_script::normalize_flow_contacts(&mut save.player.message_script_flows);
    Some(save)
}

pub fn read_save_file(path: &std::path::Path) -> Option<GameSave> {
    let bytes = std::fs::read(path).ok()?;
    decode_game_save(&bytes)
}

#[allow(dead_code)] // Convenience API retained for alternate quick-load front ends.
pub fn read_quicksave() -> Option<GameSave> {
    read_save_file(std::path::Path::new(&format!(
        "saves/{}.save",
        QUICKSAVE_STEM
    )))
}

fn save_file_paths() -> Vec<std::path::PathBuf> {
    let Ok(entries) = std::fs::read_dir("saves") else {
        return Vec::new();
    };
    entries
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| path.extension().and_then(|e| e.to_str()) == Some("save"))
        .collect()
}

fn save_sort_key(
    save_timestamp: u64,
    modified: Option<SystemTime>,
    file_stem: &str,
) -> SaveSortKey {
    let modified_since_epoch = modified.and_then(|time| time.duration_since(UNIX_EPOCH).ok());
    let modified_seconds = modified_since_epoch
        .as_ref()
        .map(|duration| duration.as_secs())
        .unwrap_or(0);
    let modified_nanos = modified_since_epoch
        .map(|duration| duration.as_nanos())
        .unwrap_or(0);

    SaveSortKey {
        // Headerless legacy saves do not contain a timestamp, so their file modification time is
        // their only reliable chronology.
        logical_seconds: if save_timestamp > 0 {
            save_timestamp
        } else {
            modified_seconds
        },
        // Save timestamps have one-second precision. Use the file clock to deterministically
        // resolve multiple saves written in the same second.
        modified_nanos,
        file_stem: file_stem.to_string(),
    }
}

// Every readable save, newest first. Timestamps of migrated legacy saves are 0, so those sort
// by file mtime instead. File mtime and stem make equal-second ordering stable and deterministic.
pub fn list_saves() -> Vec<SaveSummary> {
    let mut summaries: Vec<(SaveSortKey, SaveSummary)> = save_file_paths()
        .into_iter()
        .filter_map(|path| {
            let save = read_save_file(&path)?;
            let file_stem = path.file_stem()?.to_str()?.to_string();
            let modified = std::fs::metadata(&path)
                .and_then(|metadata| metadata.modified())
                .ok();
            let sort_key = save_sort_key(save.timestamp, modified, &file_stem);
            let summary = SaveSummary {
                path: path.clone(),
                file_stem,
                save_name: save.save_name,
                timestamp: sort_key.logical_seconds,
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

pub fn latest_save_path() -> Option<std::path::PathBuf> {
    list_saves().into_iter().next().map(|summary| summary.path)
}

// Delete a save selected from list_saves(). Keeping this next to the other save-file operations
// gives the menu one persistence API instead of making it manipulate save files directly.
pub fn delete_save(path: &std::path::Path) -> std::io::Result<()> {
    std::fs::remove_file(path)
}

// Specific save by legacy numeric id, or the most recent save of any kind (continue).
pub fn read_player(save: Option<&u64>) -> GameSave {
    let mut game_save = if let Some(save) = save {
        let path = format!("saves/{}.save", save);
        read_save_file(std::path::Path::new(&path)).unwrap_or_else(default_game_save)
    } else {
        list_saves()
            .first()
            .and_then(|summary| read_save_file(&summary.path))
            .unwrap_or_else(default_game_save)
    };
    sync_tile_purchase_variables(&mut game_save.player);
    game_save
}

fn sync_tile_purchase_variables(player: &mut Player) {
    let map_name = &crate::game_config::get().new_game.map;
    let Ok(map) = crate::mapdef::load_map_definition(map_name) else {
        return;
    };
    for development in map.developments {
        let Some(variable) = development.purchase_variable else {
            continue;
        };
        let value = i64::from(
            player
                .owned_tiles
                .contains_key(&(development.x, development.y)),
        );
        player
            .script_variables
            .insert(variable.to_lowercase(), value);
    }
}

pub fn alter_player_names(player: &mut Player, character: &str, new_name: &str) {
    // `mom` used to live in the names map. Keep old dialogue scripts working while storing and
    // formatting it as the common noun it is.
    if character == "mom" {
        alter_player_words(player, character, new_name);
        return;
    }

    // Sanitize new_name: trim spaces and remove newlines
    let sanitized_name = new_name.trim().replace(['\n', '\r'], "");

    println!("Before alteration: {:?}", player.names);

    if let Some(name) = player.names.get_mut(character) {
        *name = sanitized_name.clone();
        println!("Altered name of {} to {}", character, sanitized_name);
    } else {
        println!("Character '{}' not found in names map!", character);
    }

    println!("Sanitized name: {}", sanitized_name);

    println!("After alteration: {:?}", player.names);
}

pub fn alter_player_words(player: &mut Player, word: &str, new_word: &str) {
    let sanitized_word = new_word.trim().replace(['\n', '\r'], "");

    if let Some(value) = player.words.get_mut(word) {
        *value = sanitized_word.clone();
    } else if word == "mom" {
        player
            .words
            .insert(word.to_string(), sanitized_word.clone());
    } else {
        println!("Word '{}' not found in words map!", word);
    }

    if word == "mom" {
        if sanitized_word.to_lowercase() != "mom" && sanitized_word.to_lowercase() != "mother" {
            step_names(player);
        } else {
            regular_names(player);
        }
    }
}

pub(crate) fn default_player() -> Player {
    let config = crate::game_config::get();
    let seed = &config.new_game;
    let disabled_gateways = config
        .world_rules
        .disabled_gateways
        .iter()
        .map(|gateway| DisabledGateway {
            building: gateway.building.clone(),
            location: gateway.location.clone(),
            time: gateway.time,
            gateway: gateway.gateway.clone(),
            any_time_disabled: gateway.any_time_disabled,
            message: gateway.message.clone(),
            unlockable_by_item: gateway
                .unlockable_by_item
                .as_ref()
                .map(|item| (item.item.clone(), item.amount as u32)),
        })
        .collect();
    Player {
        save: SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_secs(),
        names: seed.names.clone(),
        words: seed.words.clone(),
        location: seed.location.clone(),
        building: seed.building.clone(),
        inventory: seed
            .inventory
            .iter()
            .map(|item| Item {
                item: item.item.clone(),
                amount: item.amount,
            })
            .collect(),
        player_stats: PlayerStats {
            money: seed.money,
            elixer: seed.elixer,
            max_money: seed.max_money,
            max_elixer: seed.max_elixer,
        },
        all_quests: get_first_quest(),
        time: seed.time,
        active_dialogue: seed.dialogue.clone(),
        in_dialogue: seed.in_dialogue,
        active_quest_id: None,
        in_quest_story_progress: None,
        main_story_progress: 0,
        character_stats: make_default_progress(),
        dev_mode: false,
        phone_dev_mode: false,
        dialogue_dev_mode: false,
        day_of_the_week: seed.day,
        phone_state: get_default_phone_state(),
        character_activations: HashMap::new(),
        character_presences: HashMap::new(),
        interaction_overrides: HashMap::new(),
        disabled_gateways,
        exit_lock: false,
        day_background_overrides: config.world_rules.day_background_buildings.clone(),
        owned_tiles: HashMap::new(),
        known_characters: seed.known_characters.iter().cloned().collect(),
        script_variables: seed.script_variables.clone(),
        bank_history: Vec::new(),
        message_script_flows: HashMap::new(),
    }
}

fn step_names(player: &mut Player) {
    alter_player_words(player, "son", "stepson");

    alter_player_words(player, "mother", "stepmother");
    alter_player_words(player, "mothers", "stepmothers");

    alter_player_words(player, "half-brother", "adopted brother");

    alter_player_words(player, "half-sister", "adopted sister");
    alter_player_words(player, "half-sisters", "adopted sisters");

    alter_player_words(player, "sister", "stepsister");
    alter_player_words(player, "sisters", "stepsisters");

    alter_player_words(player, "sis", "stepsis");

    alter_player_words(player, "father", "stepfather");
    alter_player_words(player, "dad", "stepdad");

    alter_player_words(player, "bro", "stepbro");
    alter_player_words(player, "brother", "stepbrother");
}

fn regular_names(player: &mut Player) {
    player.words.insert("son".to_string(), "son".to_string());

    player
        .words
        .insert("mother".to_string(), "mother".to_string());
    player
        .words
        .insert("mothers".to_string(), "mothers".to_string());

    player
        .words
        .insert("half-brother".to_string(), "half-brother".to_string());

    player
        .words
        .insert("half-sister".to_string(), "half-sister".to_string());
    player
        .words
        .insert("half-sisters".to_string(), "half-sisters".to_string());

    player
        .words
        .insert("sister".to_string(), "sister".to_string());
    player
        .words
        .insert("sisters".to_string(), "sisters".to_string());
    player.words.insert("sis".to_string(), "sis".to_string());

    player
        .words
        .insert("father".to_string(), "father".to_string());
    player.words.insert("dad".to_string(), "dad".to_string());

    player.words.insert("bro".to_string(), "bro".to_string());
    player
        .words
        .insert("brother".to_string(), "brother".to_string());
}

#[cfg(test)]
mod bank_ledger_tests {
    use super::*;
    use crate::message_script::{ActiveMessageFlow, ContactMessageFlowState};
    use crate::phone_apps::messages::MessagesBySender;
    use crate::script_ir::parse_condition_expr;

    #[test]
    fn changing_mom_keeps_relationship_terms_in_words() {
        let mut player = default_player();

        alter_player_words(&mut player, "mom", "Alice");
        assert_eq!(player.words.get("mom").map(String::as_str), Some("Alice"));
        assert_eq!(
            player.words.get("mother").map(String::as_str),
            Some("stepmother")
        );
        assert!(!player.names.contains_key("mom"));
        assert!(!player.names.contains_key("mother"));

        alter_player_words(&mut player, "mom", "mother");
        assert_eq!(
            player.words.get("mother").map(String::as_str),
            Some("mother")
        );
        assert_eq!(player.words.get("son").map(String::as_str), Some("son"));
        assert!(!player.names.contains_key("son"));

        // Old scripts using $change_name mom still delegate to the noun path.
        alter_player_names(&mut player, "mom", "mom");
        assert_eq!(player.words.get("mom").map(String::as_str), Some("mom"));
        assert_eq!(
            crate::dialogue::replace_text_placeholders(
                "My [mom] couldn't get over his death.",
                &player
            ),
            "My mom couldn't get over his death."
        );
    }

    #[test]
    fn purchasing_a_tile_sets_its_configured_script_variable() {
        let mut player = default_player();
        player
            .script_variables
            .insert("rose_house_bought".into(), 0);

        player.purchase_tile(
            6,
            12,
            PlayerOwnedTile { tile_level: 0 },
            Some("rose_house_bought"),
        );

        assert!(player.owned_tiles.contains_key(&(6, 12)));
        assert_eq!(player.script_variables.get("rose_house_bought"), Some(&1));
    }

    #[test]
    fn configured_purchase_variables_backfill_from_owned_tiles() {
        let mut player = default_player();
        player.script_variables.remove("rose_house_bought");
        player.receive_tile(6, 12, PlayerOwnedTile { tile_level: 0 });

        sync_tile_purchase_variables(&mut player);

        assert_eq!(player.script_variables.get("rose_house_bought"), Some(&1));
    }

    #[test]
    fn ledger_skips_zero_caps_length_and_logs_payments() {
        let mut player = default_player();
        player.bank_history.clear();

        player.record_bank_transaction(0, "noop");
        assert!(player.bank_history.is_empty());

        for i in 0..45 {
            player.record_bank_transaction(1, &format!("t{}", i));
        }
        assert_eq!(player.bank_history.len(), 40);
        assert_eq!(player.bank_history.last().unwrap().label, "t44");

        player.player_stats.money = 100;
        assert!(player.pay(30, 0, "Snack"));
        let last = player.bank_history.last().unwrap();
        assert_eq!(last.amount, -30);
        assert_eq!(last.balance_after, 70);

        // A refused payment must not create a ledger entry.
        assert!(!player.pay(1000, 0, "Too expensive"));
        assert_eq!(player.bank_history.last().unwrap().label, "Snack");
    }

    // bank_history was added in save version 5; a version-4 byte stream must still decode,
    // arriving with an empty ledger and everything else intact.
    #[test]
    fn version_4_saves_migrate_with_empty_ledger() {
        let player = default_player();
        let v4 = PlayerV4 {
            save: player.save,
            names: player.names.clone(),
            location: player.location.clone(),
            building: player.building.clone(),
            inventory: player.inventory.clone(),
            player_stats: player.player_stats.clone(),
            time: player.time,
            active_dialogue: player.active_dialogue.clone(),
            in_dialogue: player.in_dialogue,
            active_quest_id: player.active_quest_id,
            in_quest_story_progress: player.in_quest_story_progress,
            main_story_progress: player.main_story_progress,
            character_stats: player.character_stats.clone(),
            all_quests: AllProgressV5::from(&player.all_quests),
            dev_mode: player.dev_mode,
            phone_dev_mode: player.phone_dev_mode,
            dialogue_dev_mode: player.dialogue_dev_mode,
            day_of_the_week: player.day_of_the_week,
            phone_state: player.phone_state.clone(),
            character_activations: player.character_activations.clone(),
            disabled_gateways: player.disabled_gateways.clone(),
            exit_lock: player.exit_lock,
            day_background_overrides: player.day_background_overrides.clone(),
            owned_tiles: player.owned_tiles.clone(),
            known_characters: player.known_characters.clone(),
            script_variables: player.script_variables.clone(),
        };
        let save = GameSaveV4 {
            player: v4,
            save_name: "migration-test".to_string(),
            cached_dialogue_state: None,
            timestamp: 7,
            thumbnail_png: None,
        };

        let payload = bincode::serialize(&save).unwrap();
        let mut bytes = Vec::new();
        bytes.extend_from_slice(SAVE_MAGIC);
        bytes.extend_from_slice(&4u32.to_le_bytes());
        bytes.extend_from_slice(&payload);

        let decoded = decode_game_save(&bytes).expect("version 4 save must still decode");
        assert!(decoded.player.bank_history.is_empty());
        assert_eq!(decoded.player.player_stats.money, player.player_stats.money);
        assert_eq!(decoded.save_name, "migration-test");
        assert_eq!(decoded.timestamp, 7);
    }

    #[test]
    fn version_5_saves_migrate_with_empty_quest_activation_conditions() {
        let mut player = default_player();
        player.record_bank_transaction(25, "Migration test");
        let v5 = PlayerV5 {
            save: player.save,
            names: player.names.clone(),
            location: player.location.clone(),
            building: player.building.clone(),
            inventory: player.inventory.clone(),
            player_stats: player.player_stats.clone(),
            time: player.time,
            active_dialogue: player.active_dialogue.clone(),
            in_dialogue: player.in_dialogue,
            active_quest_id: player.active_quest_id,
            in_quest_story_progress: player.in_quest_story_progress,
            main_story_progress: player.main_story_progress,
            character_stats: player.character_stats.clone(),
            all_quests: AllProgressV5::from(&player.all_quests),
            dev_mode: player.dev_mode,
            phone_dev_mode: player.phone_dev_mode,
            dialogue_dev_mode: player.dialogue_dev_mode,
            day_of_the_week: player.day_of_the_week,
            phone_state: player.phone_state.clone(),
            character_activations: player.character_activations.clone(),
            disabled_gateways: player.disabled_gateways.clone(),
            exit_lock: player.exit_lock,
            day_background_overrides: player.day_background_overrides.clone(),
            owned_tiles: player.owned_tiles.clone(),
            known_characters: player.known_characters.clone(),
            script_variables: player.script_variables.clone(),
            bank_history: player.bank_history.clone(),
        };
        let save = GameSaveV5 {
            player: v5,
            save_name: "v5-migration-test".to_string(),
            cached_dialogue_state: None,
            timestamp: 8,
            thumbnail_png: None,
        };

        let payload = bincode::serialize(&save).unwrap();
        let mut bytes = Vec::new();
        bytes.extend_from_slice(SAVE_MAGIC);
        bytes.extend_from_slice(&5u32.to_le_bytes());
        bytes.extend_from_slice(&payload);

        let decoded = decode_game_save(&bytes).expect("version 5 save must still decode");
        assert!(decoded.player.all_quests.activation_conditions.is_empty());
        assert_eq!(decoded.player.bank_history.len(), 1);
        assert_eq!(decoded.player.bank_history[0].label, "Migration test");
        assert_eq!(decoded.save_name, "v5-migration-test");
        assert_eq!(decoded.timestamp, 8);
    }

    #[test]
    fn version_6_saves_migrate_with_empty_message_script_flows() {
        let player = default_player();
        let save = GameSaveV6 {
            player: PlayerV6::from(&player),
            save_name: "v6-message-migration".to_string(),
            cached_dialogue_state: None,
            timestamp: 10,
            thumbnail_png: None,
        };
        let payload = bincode::serialize(&save).unwrap();
        let mut bytes = Vec::new();
        bytes.extend_from_slice(SAVE_MAGIC);
        bytes.extend_from_slice(&6u32.to_le_bytes());
        bytes.extend_from_slice(&payload);

        let decoded = decode_game_save(&bytes).expect("version 6 save must still decode");
        assert!(decoded.player.message_script_flows.is_empty());
        assert_eq!(decoded.save_name, "v6-message-migration");
    }

    #[test]
    fn version_7_saves_migrate_with_empty_interaction_state() {
        let player = default_player();
        let save = GameSaveV7 {
            player: PlayerV7::from(&player),
            save_name: "v7-interaction-migration".to_string(),
            cached_dialogue_state: None,
            timestamp: 12,
            thumbnail_png: None,
        };
        let payload = bincode::serialize(&save).unwrap();
        let mut bytes = Vec::new();
        bytes.extend_from_slice(SAVE_MAGIC);
        bytes.extend_from_slice(&7u32.to_le_bytes());
        bytes.extend_from_slice(&payload);

        let decoded = decode_game_save(&bytes).expect("version 7 save must still decode");
        assert!(decoded.player.character_presences.is_empty());
        assert!(decoded.player.interaction_overrides.is_empty());
        assert_eq!(decoded.save_name, "v7-interaction-migration");
    }

    #[test]
    fn version_8_saves_migrate_presences_without_stage_positions() {
        let mut player = default_player();
        player.character_presences.insert(
            "mina-evening".to_string(),
            CharacterPresence {
                id: "mina-evening".to_string(),
                character: "mina".to_string(),
                displayed_characters: vec![("mina".to_string(), "default".to_string())],
                building: "mina_home".to_string(),
                location: "living_room".to_string(),
                times: vec![2],
                days: None,
                dialogue_id: None,
                priority: 5,
                condition: None,
                // Dropped by the V8 freeze: the old layout had no position field.
                position: Some("left".to_string()),
            },
        );
        let save = GameSaveV8 {
            player: PlayerV8::from(&player),
            save_name: "v8-staging-migration".to_string(),
            cached_dialogue_state: None,
            timestamp: 13,
            thumbnail_png: None,
        };
        let payload = bincode::serialize(&save).unwrap();
        let mut bytes = Vec::new();
        bytes.extend_from_slice(SAVE_MAGIC);
        bytes.extend_from_slice(&8u32.to_le_bytes());
        bytes.extend_from_slice(&payload);

        let decoded = decode_game_save(&bytes).expect("version 8 save must still decode");
        let presence = &decoded.player.character_presences["mina-evening"];
        assert_eq!(presence.character, "mina");
        assert_eq!(presence.position, None);
        assert!(decoded.player.all_quests.step_staging.is_empty());
        assert_eq!(decoded.save_name, "v8-staging-migration");
    }

    #[test]
    fn version_9_saves_move_relationship_nouns_out_of_names() {
        let player = default_player();
        let mut legacy_player = PlayerV9::from(&player);
        legacy_player
            .names
            .insert("mother".to_string(), "stepmother".to_string());
        legacy_player
            .names
            .insert("son".to_string(), "stepson".to_string());
        let save = GameSaveV9 {
            player: legacy_player,
            save_name: "v9-word-migration".to_string(),
            cached_dialogue_state: None,
            timestamp: 14,
            thumbnail_png: None,
        };
        let payload = bincode::serialize(&save).unwrap();
        let mut bytes = Vec::new();
        bytes.extend_from_slice(SAVE_MAGIC);
        bytes.extend_from_slice(&9u32.to_le_bytes());
        bytes.extend_from_slice(&payload);

        let decoded = decode_game_save(&bytes).expect("version 9 save must still decode");
        assert_eq!(
            decoded.player.words.get("mother").map(String::as_str),
            Some("stepmother")
        );
        assert_eq!(
            decoded.player.words.get("son").map(String::as_str),
            Some("stepson")
        );
        assert!(!decoded.player.names.contains_key("mother"));
        assert_eq!(decoded.save_name, "v9-word-migration");
    }

    #[test]
    fn version_10_saves_from_the_initial_word_feature_move_mom_to_words() {
        let mut player = default_player();
        player.words.remove("mom");
        player.names.insert("mom".to_string(), "mother".to_string());
        let save = GameSave {
            player,
            save_name: "v10-mom-repair".to_string(),
            cached_dialogue_state: None,
            timestamp: 15,
            thumbnail_png: None,
        };
        let payload = bincode::serialize(&save).unwrap();
        let mut bytes = Vec::new();
        bytes.extend_from_slice(SAVE_MAGIC);
        bytes.extend_from_slice(&SAVE_VERSION.to_le_bytes());
        bytes.extend_from_slice(&payload);

        let decoded = decode_game_save(&bytes).expect("version 10 save must still decode");
        assert_eq!(
            decoded.player.words.get("mom").map(String::as_str),
            Some("mother")
        );
        assert!(!decoded.player.names.contains_key("mom"));
    }

    #[test]
    fn current_saves_preserve_pending_message_script_flow() {
        let mut player = default_player();
        player.words.insert("son".to_string(), "heir".to_string());
        player.message_script_flows.insert(
            "Stella".to_string(),
            ContactMessageFlowState {
                active: Some(ActiveMessageFlow {
                    script_id: "stella/morning_after_message".to_string(),
                    choice_label: "first_reply".to_string(),
                }),
                queued: vec!["stella/follow_up".to_string()],
            },
        );
        let save = GameSave {
            player,
            save_name: "message-flow-roundtrip".to_string(),
            cached_dialogue_state: None,
            timestamp: 11,
            thumbnail_png: None,
        };
        let payload = bincode::serialize(&save).unwrap();
        let mut bytes = Vec::new();
        bytes.extend_from_slice(SAVE_MAGIC);
        bytes.extend_from_slice(&SAVE_VERSION.to_le_bytes());
        bytes.extend_from_slice(&payload);

        let decoded = decode_game_save(&bytes).expect("current save must decode");
        assert_eq!(
            decoded.player.words.get("son").map(String::as_str),
            Some("heir")
        );
        let flow = &decoded.player.message_script_flows["Stella"];
        assert_eq!(flow.active.as_ref().unwrap().choice_label, "first_reply");
        assert_eq!(flow.queued, ["stella/follow_up"]);
    }

    #[test]
    fn current_saves_preserve_presence_and_scoped_interaction_state() {
        let mut player = default_player();
        player.character_presences.insert(
            "mina-evening".to_string(),
            CharacterPresence {
                id: "mina-evening".to_string(),
                character: "mina".to_string(),
                displayed_characters: vec![("mina".to_string(), "default".to_string())],
                building: "mina_home".to_string(),
                location: "living_room".to_string(),
                times: vec![2, 3],
                days: Some(vec![1, 3, 5]),
                dialogue_id: None,
                priority: 10,
                condition: None,
                position: None,
            },
        );
        player.interaction_overrides.insert(
            "mina-followup".to_string(),
            InteractionOverride {
                id: "mina-followup".to_string(),
                character: "mina".to_string(),
                dialogue_id: "default".to_string(),
                label: "Follow up".to_string(),
                building: "mina_home".to_string(),
                location: "living_room".to_string(),
                priority: 50,
                repeat: InteractionRepeat::Once,
                times: None,
                days: None,
                condition: None,
            },
        );
        let save = GameSave {
            player,
            save_name: "interaction-roundtrip".to_string(),
            cached_dialogue_state: None,
            timestamp: 13,
            thumbnail_png: None,
        };
        let payload = bincode::serialize(&save).unwrap();
        let mut bytes = Vec::new();
        bytes.extend_from_slice(SAVE_MAGIC);
        bytes.extend_from_slice(&SAVE_VERSION.to_le_bytes());
        bytes.extend_from_slice(&payload);

        let decoded = decode_game_save(&bytes).expect("current interaction save must decode");
        assert_eq!(decoded.player.character_presences.len(), 1);
        assert_eq!(decoded.player.interaction_overrides.len(), 1);
        assert_eq!(
            decoded.player.interaction_overrides["mina-followup"].building,
            "mina_home"
        );
    }

    #[test]
    fn current_saves_preserve_quest_activation_conditions() {
        let mut player = default_player();
        let (condition, _) =
            parse_condition_expr(&["var", "rose_in_xes", "==", "true"], 0).unwrap();
        player
            .all_quests
            .activation_conditions
            .insert(("main".to_string(), 0, 1), condition);
        let save = GameSave {
            player,
            save_name: "condition-roundtrip".to_string(),
            cached_dialogue_state: None,
            timestamp: 9,
            thumbnail_png: None,
        };

        let payload = bincode::serialize(&save).unwrap();
        let mut bytes = Vec::new();
        bytes.extend_from_slice(SAVE_MAGIC);
        bytes.extend_from_slice(&SAVE_VERSION.to_le_bytes());
        bytes.extend_from_slice(&payload);

        let mut decoded = decode_game_save(&bytes).expect("current save must decode");
        let condition = decoded
            .player
            .all_quests
            .activation_conditions
            .get(&("main".to_string(), 0, 1))
            .cloned()
            .expect("quest gate must survive save/load");
        assert!(!condition.eval(&decoded.player));
        decoded
            .player
            .script_variables
            .insert("rose_in_xes".to_string(), 1);
        assert!(condition.eval(&decoded.player));
    }

    #[test]
    fn save_sorting_uses_precise_mtime_to_break_equal_timestamp_ties() {
        let older = save_sort_key(
            100,
            Some(UNIX_EPOCH + std::time::Duration::from_nanos(100_000_000_001)),
            "older",
        );
        let newer = save_sort_key(
            100,
            Some(UNIX_EPOCH + std::time::Duration::from_nanos(100_000_000_999)),
            "newer",
        );

        assert!(newer > older);
    }

    #[test]
    fn legacy_save_sorting_uses_file_time_as_its_chronology() {
        let older = save_sort_key(
            0,
            Some(UNIX_EPOCH + std::time::Duration::from_secs(100)),
            "legacy-a",
        );
        let newer = save_sort_key(
            0,
            Some(UNIX_EPOCH + std::time::Duration::from_secs(101)),
            "legacy-b",
        );

        assert!(newer > older);
        assert_eq!(newer.logical_seconds, 101);
    }

    #[test]
    fn loading_a_save_merges_case_variant_message_threads() {
        let mut player = default_player();
        player.phone_state.messages.messages = HashMap::from([
            (
                "rose".to_string(),
                MessagesBySender {
                    messages: vec![Message {
                        sender: "rose".to_string(),
                        message: "one".to_string(),
                        timestamp: 1,
                        ..Message::default()
                    }],
                    ..MessagesBySender::default()
                },
            ),
            (
                "Rose".to_string(),
                MessagesBySender {
                    messages: vec![Message {
                        sender: "Rose".to_string(),
                        message: "two".to_string(),
                        timestamp: 2,
                        ..Message::default()
                    }],
                    ..MessagesBySender::default()
                },
            ),
        ]);
        let save = GameSave {
            player,
            save_name: "message-normalization".to_string(),
            cached_dialogue_state: None,
            timestamp: 10,
            thumbnail_png: None,
        };
        let payload = bincode::serialize(&save).unwrap();
        let mut bytes = Vec::new();
        bytes.extend_from_slice(SAVE_MAGIC);
        bytes.extend_from_slice(&SAVE_VERSION.to_le_bytes());
        bytes.extend_from_slice(&payload);

        let decoded = decode_game_save(&bytes).expect("current save must decode");
        assert_eq!(decoded.player.phone_state.messages.messages.len(), 1);
        let thread = &decoded.player.phone_state.messages.messages["Rose"];
        assert_eq!(thread.messages.len(), 2);
        assert!(thread
            .messages
            .iter()
            .all(|message| message.sender == "Rose"));
    }
}

#[cfg(test)]
mod save_migration_tests {
    use super::*;

    // Any real save files present in saves/ must survive migrations. This runs against the
    // developer's actual saves when they exist and is a no-op in a clean checkout.
    #[test]
    fn existing_save_files_migrate() {
        let Ok(entries) = std::fs::read_dir("saves") else {
            return;
        };
        for entry in entries.filter_map(Result::ok) {
            let path = entry.path();
            if path.extension().and_then(|e| e.to_str()) != Some("save") {
                continue;
            }
            let save = read_save_file(&path);
            assert!(save.is_some(), "failed to decode {}", path.display());
            let save = save.unwrap();
            let bytes = std::fs::read(&path).expect("save should remain readable");
            if bytes.len() >= 8 && &bytes[0..4] == SAVE_MAGIC {
                let version = u32::from_le_bytes(bytes[4..8].try_into().unwrap());
                if version < 6 {
                    assert!(save.player.all_quests.activation_conditions.is_empty());
                }
            }
            println!("migrated {} ok (name: {})", path.display(), save.save_name);
        }
    }
}
