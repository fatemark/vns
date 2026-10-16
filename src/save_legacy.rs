//! Reading save files from engine versions that stored saves as positional bincode
//! (header versions 2–10, plus the headerless format before that).
//!
//! Bincode carries no field names, so decoding needs the exact type layout each version was
//! written with. This module keeps those layouts frozen: the `v10` types below are verbatim
//! copies of the save types as they stood at format version 10, and the older `PlayerV*`
//! layouts convert into them exactly as they always did. A decoded save is then turned into
//! JSON and upgraded to the current, self-describing save format (see `player.rs`), so the live
//! types can keep evolving without breaking any save ever written.
//!
//! Nothing outside this module may use these types, and nothing in it may be changed except to
//! fix a decoding bug.

#![allow(dead_code)]

use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};


// ---------------------------------------------------------------------------------------------
// Frozen format-10 types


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
        let resources = crate::game_config::legacy_resource_limits();
        PlayerStats {
            money: 0,
            elixer: 0,
            max_money: resources.0,
            max_elixer: resources.1,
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
    #[serde(with = "crate::serde_pairs")]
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
    #[serde(with = "crate::serde_pairs")]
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

#[derive(Clone, Serialize, Deserialize, Debug)]
pub struct BankTransaction {
    pub amount: i64,
    pub balance_after: i64,
    pub label: String,
    pub day: u8,
    pub time: u8,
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

#[derive(Clone, Serialize, Deserialize, Debug)]
pub struct AllProgress {
    pub quests: HashMap<String, Vec<Quest>>,
    // Runtime quest-step gates keyed by (quest owner, quest id, quest item id). Keeping these
    // beside quest progress avoids baking dialogue-only parsing state into QuestItem payloads
    // that can also be embedded in phone messages.
    #[serde(with = "crate::serde_pairs")]
    pub activation_conditions: HashMap<(String, i32, i32), ConditionExpr>,
    // World staging per quest step (extra cast members, named stage position), keyed like
    // activation_conditions. Stored beside the quests for the same reason: QuestItem payloads
    // are embedded in phone messages, so their byte layout must stay frozen.
    #[serde(with = "crate::serde_pairs")]
    pub step_staging: HashMap<(String, i32, i32), QuestStepStaging>,
}

#[derive(Clone, Serialize, Deserialize, Debug, Default)]
pub struct QuestStepStaging {
    // Characters displayed beside the step's initiator (the initiator itself may be included;
    // it is deduplicated at display time).
    pub cast: Vec<String>,
    // Named stage position (see stage_positions.rs); None uses the configured default slot.
    pub position: Option<String>,
}

#[derive(Clone, Serialize, Deserialize, Debug)]
pub struct AllProgressV8 {
    pub quests: HashMap<String, Vec<Quest>>,
    #[serde(with = "crate::serde_pairs")]
    pub activation_conditions: HashMap<(String, i32, i32), ConditionExpr>,
}

#[derive(Clone, Serialize, Deserialize, Debug)]
pub struct AllProgressV5 {
    pub quests: HashMap<String, Vec<Quest>>,
}

#[derive(Clone, Serialize, Deserialize, Debug)]
pub struct Quest {
    pub quest_name: String,
    pub main_story_progress_required: i32,
    pub quest_main_character: String,
    pub quest_id: i32,
    pub quest_progress: i32,
    pub quest_item: Vec<QuestItem>,
    pub completed: bool,
    pub quest_completed_message_reward: Option<Message>,
    pub active_quest_item_id: i32,
}

#[derive(Clone, Serialize, Deserialize, Debug)]
pub struct QuestItem {
    pub quest_item_id: i32,
    pub quest_item_name: String,
    pub stats_required: Option<PlayerStats>,
    pub item_requirements: Option<Vec<Item>>,
    pub building: String,
    pub location: String,
    pub time: u8,
    pub initiator: String,
    pub completed: bool,
}

#[derive(Clone, Serialize, Deserialize, Debug)]
pub struct Item {
    pub item: String,
    pub amount: i32,
}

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

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct JumpCondition {
    pub subject: ConditionSubject,
    pub op: String,
    pub value: i64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum BoolOp {
    And,
    Or,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ConditionExpr {
    // The first clause's BoolOp is ignored.
    pub clauses: Vec<(BoolOp, JumpCondition)>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub enum ConditionSubject {
    Money,
    Elixer,
    Item(String),
    Progress(String),
    // change_stats field (love/lust/energy/submissiveness) of a character
    Stat { character: String, stat: String },
    // General-purpose script variable ($set), default 0 when never set.
    Var(String),
    // Rolled fresh on every evaluation: a uniform value in 0..100. "$if chance < 30 jump x"
    // passes 30% of the time; "$random 30 jump x" is sugar for exactly that.
    Chance,
}

#[derive(Clone, Serialize, Deserialize, Debug)]
pub struct Messages {
    pub messages: HashMap<String, MessagesBySender>,
}

#[derive(Clone, Serialize, Deserialize, Debug)]
#[derive(Default)]
pub struct MessagesBySender {
    pub messages: Vec<Message>,
    pub notified_last_message: bool,
    pub read: bool,
    pub message_index: u32,
}

#[derive(Clone, Serialize, Deserialize, Debug)]
pub struct Message {
    pub sender: String,
    pub message: String,
    pub image: Option<String>,
    pub optional_mc_responses: Option<Vec<Message>>,
    pub character_responses: Option<Vec<Message>>,
    pub quest_item: Option<(String, QuestItem)>,
    pub quest: Option<Vec<Quest>>,
    pub timestamp: u32,
    pub mc_sent_message: bool,
}

#[derive(Clone, Serialize, Deserialize, Debug)]
pub struct DisabledGateway {
    pub building: String,
    pub location: String,
    pub time: Option<u8>,
    pub gateway: String,
    pub any_time_disabled: bool,
    pub message: String,
    pub unlockable_by_item: Option<(String, u32)>,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct PlayerOwnedTile {
    pub tile_level: i32,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct ContactMessageFlowState {
    pub active: Option<ActiveMessageFlow>,
    pub queued: Vec<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct ActiveMessageFlow {
    pub script_id: String,
    pub choice_label: String,
}

#[derive(Clone, Serialize, Deserialize, Debug)]
pub struct SavedChoiceAnchor {
    pub menu_label: Option<String>,
    pub menu_offset: usize,
    pub option_text: String,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct SavedDialogue {
    pub current_dialogue_index: usize,
    pub choices_history: Vec<(usize, usize)>,
    pub dialogue_file_path: String,
    pub saved_quest_item_id: Option<i32>,
    pub saved_quest_character: Option<String>,
    // Hash of the script file at save time. When it still matches on load the raw indices above
    // are exact and are used as-is. When it differs (script was edited after the save), the
    // anchors below re-resolve the position and choices against the new script instead of
    // trusting stale indices.
    pub script_hash: u64,
    pub anchor_label: Option<String>,
    pub anchor_offset: usize,
    pub choice_anchors: Vec<SavedChoiceAnchor>,
    // $call return stack at save time (raw indices into the spliced dialogue vector). Only
    // trusted when the script is byte-identical to save time; cleared by anchor recovery.
    pub call_stack: Vec<usize>,
}

#[derive(Serialize, Deserialize)]
pub struct SavedDialogueV3 {
    pub current_dialogue_index: usize,
    pub choices_history: Vec<(usize, usize)>,
    pub dialogue_file_path: String,
    pub saved_quest_item_id: Option<i32>,
    pub saved_quest_character: Option<String>,
    pub script_hash: u64,
    pub anchor_label: Option<String>,
    pub anchor_offset: usize,
    pub choice_anchors: Vec<SavedChoiceAnchor>,
}

impl From<AllProgressV8> for AllProgress {
    fn from(old: AllProgressV8) -> Self {
        Self {
            quests: old.quests,
            activation_conditions: old.activation_conditions,
            step_staging: HashMap::new(),
        }
    }
}

#[cfg(test)]
impl From<&AllProgress> for AllProgressV8 {
    fn from(progress: &AllProgress) -> Self {
        Self {
            quests: progress.quests.clone(),
            activation_conditions: progress.activation_conditions.clone(),
        }
    }
}

#[cfg(test)]
impl From<&AllProgress> for AllProgressV5 {
    fn from(progress: &AllProgress) -> Self {
        Self {
            quests: progress.quests.clone(),
        }
    }
}

impl From<AllProgressV5> for AllProgress {
    fn from(old: AllProgressV5) -> Self {
        Self {
            quests: old.quests,
            activation_conditions: HashMap::new(),
            step_staging: HashMap::new(),
        }
    }
}

impl From<SavedDialogueV3> for SavedDialogue {
    fn from(old: SavedDialogueV3) -> SavedDialogue {
        SavedDialogue {
            current_dialogue_index: old.current_dialogue_index,
            choices_history: old.choices_history,
            dialogue_file_path: old.dialogue_file_path,
            saved_quest_item_id: old.saved_quest_item_id,
            saved_quest_character: old.saved_quest_character,
            script_hash: old.script_hash,
            anchor_label: old.anchor_label,
            anchor_offset: old.anchor_offset,
            choice_anchors: old.choice_anchors,
            call_stack: Vec::new(),
        }
    }
}

impl SavedDialogue {
    pub fn from_legacy(
        current_dialogue_index: usize,
        choices_history: Vec<(usize, usize)>,
        dialogue_file_path: String,
        saved_quest_item_id: Option<i32>,
        saved_quest_character: Option<String>,
    ) -> SavedDialogue {
        SavedDialogue {
            current_dialogue_index,
            choices_history,
            dialogue_file_path,
            saved_quest_item_id,
            saved_quest_character,
            script_hash: 0,
            anchor_label: None,
            anchor_offset: current_dialogue_index,
            choice_anchors: Vec::new(),
            call_stack: Vec::new(),
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Older layouts and their migrations into the format-10 types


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

pub(crate) const SAVE_MAGIC: &[u8; 4] = b"SHSV";
pub(crate) const LAST_BINCODE_VERSION: u32 = 10;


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

/// Decodes a bincode-era save file into the frozen format-10 types. `None` when the bytes are
/// not a bincode-era save (or are corrupt).
pub(crate) fn decode_game_save(bytes: &[u8]) -> Option<GameSave> {
    if bytes.len() > 8 && &bytes[0..4] == SAVE_MAGIC {
        let version = u32::from_le_bytes(bytes[4..8].try_into().ok()?);
        let mut save = match version {
            LAST_BINCODE_VERSION => bincode::deserialize(&bytes[8..]).ok(),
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
                log::warn!("save has unknown version {}", version);
                None
            }
        }?;
        normalize_word_storage(&mut save.player);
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
    Some(save)
}


// ---------------------------------------------------------------------------------------------
// Upgrade to the current save format

/// Converts a decoded bincode-era save into the current save type. The frozen tree is turned
/// into JSON, reshaped where the save format changed, and read back with the live types, so
/// everything that did not change carries over without conversion code.
pub(crate) fn upgrade(mut save: GameSave) -> Result<crate::player::GameSave, String> {
    let thumbnail_png = save.thumbnail_png.take();
    let mut value =
        serde_json::to_value(&save).map_err(|error| format!("could not read save: {}", error))?;
    upgrade_value(&mut value);
    let mut upgraded: crate::player::GameSave = serde_json::from_value(value)
        .map_err(|error| format!("could not upgrade save: {}", error))?;
    upgraded.thumbnail_png = thumbnail_png;
    Ok(upgraded)
}

fn upgrade_value(save: &mut serde_json::Value) {
    use serde_json::{json, Map, Value};

    // Quest requirements (inside quests and inside phone messages carrying quests) were a fixed
    // money/elixer struct; they are now a resource-id -> amount map without empty entries.
    fn upgrade_requirements(value: &mut Value) {
        match value {
            Value::Object(map) => {
                if let Some(required) = map.get_mut("stats_required") {
                    if required.get("max_money").is_some() {
                        let mut resources = Map::new();
                        for id in ["money", "elixer"] {
                            let amount = required.get(id).and_then(Value::as_i64).unwrap_or(0);
                            if amount > 0 {
                                resources.insert(id.to_string(), json!(amount));
                            }
                        }
                        *required = if resources.is_empty() {
                            Value::Null
                        } else {
                            Value::Object(resources)
                        };
                    }
                }
                for child in map.values_mut() {
                    upgrade_requirements(child);
                }
            }
            Value::Array(items) => items.iter_mut().for_each(upgrade_requirements),
            _ => {}
        }
    }
    upgrade_requirements(save);

    let Some(player) = save.get_mut("player").and_then(Value::as_object_mut) else {
        return;
    };

    // player_stats {money, elixer, max_money, max_elixer} -> resources {money, elixer}. Limits
    // now come from the configuration.
    if let Some(stats) = player.remove("player_stats") {
        let mut resources = Map::new();
        for id in ["money", "elixer"] {
            if let Some(amount) = stats.get(id).and_then(Value::as_i64) {
                resources.insert(id.to_string(), json!(amount));
            }
        }
        player.insert("resources".to_string(), Value::Object(resources));
    }

    // Character stats were keyed by display name with a fixed stat struct; they are keyed by
    // character id with a stat map now.
    if let Some(characters) = player
        .get_mut("character_stats")
        .and_then(|stats| stats.get_mut("characters"))
        .and_then(Value::as_object_mut)
    {
        let previous = std::mem::take(characters);
        for (name, mut stats) in previous {
            if let Some(object) = stats.as_object_mut() {
                if let Some(values) = object.remove("change_stats") {
                    object.insert("stats".to_string(), values);
                }
            }
            let id = crate::game_config::character_id(&name)
                .unwrap_or_else(|| name.to_ascii_lowercase());
            characters.insert(id, stats);
        }
    }

    // Dialogue positions were indices into a script whose choice menus were replaced in place
    // by the picked option. They are resolved against the current layout when the save loads.
    if let Some(dialogue) = save
        .get_mut("cached_dialogue_state")
        .and_then(Value::as_object_mut)
    {
        let mut legacy = Map::new();
        for key in [
            "current_dialogue_index",
            "choices_history",
            "anchor_label",
            "anchor_offset",
            "choice_anchors",
            "call_stack",
        ] {
            if let Some(value) = dialogue.remove(key) {
                legacy.insert(key.to_string(), value);
            }
        }
        dialogue.insert("legacy".to_string(), Value::Object(legacy));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // A format-10 player built from the example game's starting player, reshaped exactly the
    // opposite way `upgrade` reshapes old saves.
    fn frozen_player() -> Player {
        let live = crate::player::default_player();
        let mut value = serde_json::to_value(&live).unwrap();
        let object = value.as_object_mut().unwrap();
        let resources = object.remove("resources").unwrap();
        object.insert(
            "player_stats".to_string(),
            serde_json::json!({
                "money": resources.get("money").and_then(|v| v.as_i64()).unwrap_or(0),
                "elixer": resources.get("elixer").and_then(|v| v.as_i64()).unwrap_or(0),
                "max_money": 100000,
                "max_elixer": 10000,
            }),
        );
        object.remove("days_elapsed");
        for flag in ["dev_mode", "phone_dev_mode", "dialogue_dev_mode"] {
            object.insert(flag.to_string(), serde_json::json!(false));
        }
        let characters = object["character_stats"]["characters"]
            .as_object_mut()
            .unwrap();
        let live_characters = std::mem::take(characters);
        for (_, mut stats) in live_characters {
            let name = stats["character"].as_str().unwrap().to_string();
            let values = stats.as_object_mut().unwrap().remove("stats").unwrap();
            let stat = |id: &str| values.get(id).and_then(|v| v.as_i64()).unwrap_or(0);
            stats.as_object_mut().unwrap().insert(
                "change_stats".to_string(),
                serde_json::json!({
                    "love": stat("love"),
                    "lust": stat("lust"),
                    "energy": stat("energy"),
                    "submissiveness": stat("submissiveness"),
                }),
            );
            characters.insert(name, stats);
        }
        serde_json::from_value(value).unwrap()
    }

    fn encode(version: u32, payload: Vec<u8>) -> Vec<u8> {
        let mut bytes = Vec::new();
        bytes.extend_from_slice(SAVE_MAGIC);
        bytes.extend_from_slice(&version.to_le_bytes());
        bytes.extend_from_slice(&payload);
        bytes
    }

    #[test]
    fn format_10_saves_upgrade_to_the_current_types() {
        let mut player = frozen_player();
        player.player_stats.money = 321;
        let ava = player
            .character_stats
            .characters
            .get_mut("Ava")
            .expect("format-10 stats are keyed by display name");
        ava.change_stats.love = 42;
        let save = GameSave {
            player,
            save_name: "upgrade".to_string(),
            cached_dialogue_state: Some(SavedDialogue::from_legacy(
                3,
                vec![(1, 0)],
                "resources/dialogues/default.txt".to_string(),
                None,
                None,
            )),
            timestamp: 9,
            thumbnail_png: Some(vec![1, 2, 3]),
        };
        let bytes = encode(LAST_BINCODE_VERSION, bincode::serialize(&save).unwrap());
        let decoded = decode_game_save(&bytes).expect("format 10 decodes");
        let upgraded = upgrade(decoded).expect("format 10 upgrades");

        assert_eq!(upgraded.player.resource("money"), 321);
        let ava = upgraded.player.character_stats.find("ava").unwrap();
        assert_eq!(ava.stat("love"), 42);
        assert!(upgraded.player.character_stats.characters.contains_key("ava"));
        assert_eq!(upgraded.thumbnail_png, Some(vec![1, 2, 3]));
        let dialogue = upgraded.cached_dialogue_state.unwrap();
        let legacy = dialogue.legacy.expect("old positions are kept for re-anchoring");
        assert_eq!(legacy.current_dialogue_index, 3);
        assert_eq!(legacy.choices_history, vec![(1, 0)]);
    }

    #[test]
    fn quest_requirements_inside_quests_and_messages_upgrade() {
        let mut save = serde_json::json!({
            "player": {
                "all_quests": {"quests": {"main": [{"quest_item": [{
                    "stats_required": {"money": 50, "elixer": 0, "max_money": 1, "max_elixer": 1}
                }]}]}},
                "phone_state": {"messages": {"messages": {"Ava": {"messages": [{
                    "quest_item": ["main", {"stats_required": {"money": 0, "elixer": 0, "max_money": 1, "max_elixer": 1}}]
                }]}}}}
            }
        });
        upgrade_value(&mut save);
        assert_eq!(
            save["player"]["all_quests"]["quests"]["main"][0]["quest_item"][0]["stats_required"],
            serde_json::json!({"money": 50})
        );
        assert!(save["player"]["phone_state"]["messages"]["messages"]["Ava"]["messages"][0]
            ["quest_item"][1]["stats_required"]
            .is_null());
    }

    // bank_history was added in save version 5; a version-4 byte stream must still decode,
    // arriving with an empty ledger and everything else intact.
    #[test]
    fn version_4_saves_migrate_with_empty_ledger() {
        let player = frozen_player();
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
        let mut player = frozen_player();
        player.bank_history.push(BankTransaction {
            amount: 25,
            balance_after: 25,
            label: "Migration test".to_string(),
            day: 0,
            time: 0,
        });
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
        let player = frozen_player();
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
        let player = frozen_player();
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
        let mut player = frozen_player();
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
        let player = frozen_player();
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
        let mut player = frozen_player();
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
        bytes.extend_from_slice(&LAST_BINCODE_VERSION.to_le_bytes());
        bytes.extend_from_slice(&payload);

        let decoded = decode_game_save(&bytes).expect("version 10 save must still decode");
        assert_eq!(
            decoded.player.words.get("mom").map(String::as_str),
            Some("mother")
        );
        assert!(!decoded.player.names.contains_key("mom"));
    }

}
