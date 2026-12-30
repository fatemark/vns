use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::dialogue::SavedDialogue;
use crate::locations::DisabledGateway;
use crate::message_script::ContactMessageFlowState;
use crate::phone_apps::messages::{Message, Messages};
use crate::progress::{make_default_progress, AllCharacterStats};
use crate::quests::{get_first_quest, AllProgress, Item};
use crate::script_ir::{ConditionExpr, ScriptRng};
use crate::tilemapstate::PlayerOwnedTile;

// The player's numeric resources (money, energy, keys collected...), keyed by the ids declared
// in presentation.json `resources`. Limits come from the configuration, so they are never saved.
pub type Resources = BTreeMap<String, i64>;

// A save file: magic + format version, then the save as JSON, then the optional PNG thumbnail.
// JSON carries field names, so new fields only need a `#[serde(default)]`; bincode-era saves
// (format versions up to 10) are read by `save_legacy` and upgraded on load.
#[derive(Clone, Serialize, Deserialize)]
pub struct GameSave {
    pub player: Player,
    pub save_name: String,
    #[serde(default)]
    pub cached_dialogue_state: Option<SavedDialogue>,
    #[serde(default)]
    pub timestamp: u64,
    // Stored as raw bytes after the JSON document instead of inside it.
    #[serde(skip)]
    pub thumbnail_png: Option<Vec<u8>>,
}

const SAVE_MAGIC: &[u8; 4] = crate::save_legacy::SAVE_MAGIC;
const SAVE_VERSION: u32 = 11;
const FIRST_JSON_SAVE_VERSION: u32 = crate::save_legacy::LAST_BINCODE_VERSION + 1;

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
    // False when the file could not be read: the save menu shows it (it can still be deleted)
    // instead of hiding it, and Continue does not quietly fall back to an older save.
    pub readable: bool,
}

// The few fields a save list shows, read without building the whole player.
#[derive(Deserialize)]
struct SaveHeader {
    save_name: String,
    #[serde(default)]
    timestamp: u64,
    #[serde(default)]
    cached_dialogue_state: Option<serde::de::IgnoredAny>,
    player: SaveHeaderPlayer,
}

#[derive(Deserialize)]
struct SaveHeaderPlayer {
    #[serde(default)]
    location: String,
    #[serde(default)]
    building: String,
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

// File stems a typed save name must never claim: the quick save slot, and names Windows
// reserves for devices (with any extension).
#[rustfmt::skip]
const RESERVED_SAVE_STEMS: &[&str] = &[
    QUICKSAVE_STEM, "con", "prn", "aux", "nul", "com1", "com2", "com3", "com4", "com5", "com6",
    "com7", "com8", "com9", "lpt1", "lpt2", "lpt3", "lpt4", "lpt5", "lpt6", "lpt7", "lpt8", "lpt9",
];

// Turn a player-typed save name into a safe file stem. The same name (ignoring case) always
// gives the same stem, which is the "save under the same name replaces it" behavior the save
// menu promises; different names must not. Letters and digits of every script are kept, so
// "день 1" and "ночь 1" stay distinct; a name with none at all (punctuation, emoji) gets a hash
// of the original so it cannot collide with another such name.
pub fn sanitize_save_stem(name: &str) -> String {
    let name = name.trim().to_lowercase();
    let mut stem: String = name
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .take(40)
        .collect();
    if name.is_empty() {
        return "unnamed".to_string();
    }
    if !stem.chars().any(char::is_alphanumeric) {
        stem = format!("save_{:08x}", crate::seen_history::fnv1a(&[&name]) as u32);
    }
    if RESERVED_SAVE_STEMS.contains(&stem.as_str()) {
        stem.push('_');
    }
    stem
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Player {
    pub save: u64,
    pub names: HashMap<String, String>,
    pub words: HashMap<String, String>,
    pub location: String,
    pub building: String,
    pub inventory: Vec<Item>,
    // Current value of every declared resource. Read and change it through `resource` /
    // `change_resource` so the configured limits always apply.
    pub resources: Resources,
    // Index into tuning.json's time periods (0 = the first period of the day).
    pub time: u8,
    pub active_dialogue: String,
    pub in_dialogue: bool,
    pub active_quest_id: Option<i32>,
    pub in_quest_story_progress: Option<i32>,
    pub main_story_progress: i32,
    pub character_stats: AllCharacterStats,
    pub all_quests: AllProgress,
    // Command-line switches: they describe this run of the program, not the playthrough, so
    // they are never written into a save.
    #[serde(skip)]
    pub dev_mode: bool,
    #[serde(skip)]
    pub phone_dev_mode: bool,
    #[serde(skip)]
    pub dialogue_dev_mode: bool,
    // Weekday index, 0..tuning.days_per_week; schedules (`$days`) match against it.
    pub day_of_the_week: u8,
    // Days slept since the game started; never wraps.
    pub days_elapsed: u32,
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
    // Ledger of the bank resource (presentation.json `bank_resource`) shown by the phone's bank
    // app, newest entry last.
    pub bank_history: Vec<BankTransaction>,
    // Completed bubbles remain in phone_state.messages. Only resumable script anchors and
    // same-contact queues are stored here.
    pub message_script_flows: HashMap<String, ContactMessageFlowState>,
    // Reward rolls and `chance` conditions draw from here (see `ScriptRng`).
    pub script_rng: ScriptRng,
}

impl Default for Player {
    fn default() -> Self {
        default_player()
    }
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
    /// Current value of a resource (0 when it was never set).
    pub fn resource(&self, id: &str) -> i64 {
        self.resources
            .get(&id.to_ascii_lowercase())
            .copied()
            .unwrap_or(0)
    }

    /// Adds `delta` to a resource, clamped to its configured limits. Returns the change that was
    /// actually applied.
    pub fn change_resource(&mut self, id: &str, delta: i64) -> i64 {
        let id = id.to_ascii_lowercase();
        let (min, max) = crate::game_config::resource_limits(&id);
        let before = self.resource(&id);
        let after = before.saturating_add(delta).clamp(min, max.max(min));
        self.resources.insert(id, after);
        after - before
    }

    /// Sets a resource to `value`, clamped to its configured limits.
    pub fn set_resource(&mut self, id: &str, value: i64) {
        let id = id.to_ascii_lowercase();
        let (min, max) = crate::game_config::resource_limits(&id);
        self.resources.insert(id, value.clamp(min, max.max(min)));
    }

    /// Takes every cost at once, or nothing when any of them is unaffordable. A change of the
    /// bank resource is recorded in the bank ledger under `label`.
    pub fn pay(&mut self, costs: &[(String, i64)], label: &str) -> bool {
        if costs
            .iter()
            .any(|(id, amount)| *amount > 0 && self.resource(id) < *amount)
        {
            return false;
        }
        for (id, amount) in costs {
            let applied = self.change_resource(id, -amount);
            if crate::game_config::is_bank_resource(id) {
                self.record_bank_transaction(applied, label);
            }
        }
        true
    }

    pub fn record_bank_transaction(&mut self, amount: i64, label: &str) {
        if amount == 0 {
            return;
        }
        let balance_after = crate::game_config::bank_resource()
            .map(|id| self.resource(id))
            .unwrap_or(0);
        self.bank_history.push(BankTransaction {
            amount,
            balance_after,
            label: label.to_string(),
            day: self.day_of_the_week,
            time: self.time,
        });
        if self.bank_history.len() > BANK_HISTORY_LIMIT {
            let excess = self.bank_history.len() - BANK_HISTORY_LIMIT;
            self.bank_history.drain(0..excess);
        }
    }

    /// Moves to the next day: the weekday wraps around tuning.json's `days_per_week`, the
    /// elapsed-day counter keeps counting.
    pub fn advance_day(&mut self) {
        let days_per_week = crate::game_config::get().tuning.days_per_week.max(1);
        self.day_of_the_week = ((self.day_of_the_week as u32 + 1) % days_per_week as u32) as u8;
        self.days_elapsed = self.days_elapsed.saturating_add(1);
    }

    /// Brings a loaded player in line with the current configuration: characters, stats and
    /// resources added to the game after the save was made get their starting values, and values
    /// outside changed limits are clamped.
    pub fn reconcile_with_config(&mut self) {
        let defaults = default_resources();
        for (id, value) in defaults {
            self.resources.entry(id).or_insert(value);
        }
        let ids: Vec<String> = self.resources.keys().cloned().collect();
        for id in ids {
            let value = self.resource(&id);
            self.set_resource(&id, value);
        }
        self.character_stats.reconcile_with_config();
        let days_per_week = crate::game_config::get().tuning.days_per_week.max(1);
        if self.day_of_the_week as u32 >= days_per_week as u32 {
            self.day_of_the_week = (self.day_of_the_week as u32 % days_per_week as u32) as u8;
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
        self.is_active_at(player, &player.building, &player.location)
    }

    pub fn is_active_at(&self, player: &Player, building: &str, location: &str) -> bool {
        self.building.eq_ignore_ascii_case(building)
            && self.location.eq_ignore_ascii_case(location)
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

// Write a save to <user dir>/saves/<file_stem>.save. Returns a message describing the failure
// so callers can tell the player instead of losing the save silently.
pub fn write_game_save(file_stem: &str, save: &GameSave) -> Result<(), String> {
    let encoded = encode_game_save(save)?;
    let saves_dir = crate::paths::saves_dir();
    std::fs::create_dir_all(&saves_dir)
        .map_err(|err| format!("could not create {}: {}", saves_dir.display(), err))?;
    // Atomic write: a crash mid-write must never corrupt the existing save file.
    let final_path = saves_dir.join(format!("{}.save", file_stem));
    let tmp_path = final_path.with_extension("save.tmp");
    std::fs::write(&tmp_path, encoded)
        .and_then(|_| std::fs::rename(&tmp_path, &final_path))
        .map_err(|err| format!("could not write {}: {}", final_path.display(), err))?;
    log::info!("saved game to {}", final_path.display());
    Ok(())
}

fn encode_game_save(save: &GameSave) -> Result<Vec<u8>, String> {
    let json =
        serde_json::to_vec(save).map_err(|err| format!("could not encode save: {}", err))?;
    let json_len = u32::try_from(json.len()).map_err(|_| "save is too large".to_string())?;
    let thumbnail = save.thumbnail_png.as_deref().unwrap_or(&[]);
    let mut encoded = Vec::with_capacity(12 + json.len() + thumbnail.len());
    encoded.extend_from_slice(SAVE_MAGIC);
    encoded.extend_from_slice(&SAVE_VERSION.to_le_bytes());
    encoded.extend_from_slice(&json_len.to_le_bytes());
    encoded.extend_from_slice(&json);
    encoded.extend_from_slice(thumbnail);
    Ok(encoded)
}

// Build and write a save in one step.
pub fn save_game(
    player: &Player,
    cached_dialogue_state: Option<SavedDialogue>,
    file_stem: &str,
    save_name: &str,
    thumbnail_png: Option<Vec<u8>>,
) -> Result<(), String> {
    let save = GameSave {
        player: player.clone(),
        save_name: save_name.to_string(),
        cached_dialogue_state,
        timestamp: unix_now(),
        thumbnail_png,
    };
    write_game_save(file_stem, &save)
}

fn decode_game_save(bytes: &[u8]) -> Option<GameSave> {
    // Every format from 11 on is the JSON layout (new fields only need `#[serde(default)]`), so
    // a version bump must not send current saves to the bincode decoder.
    let mut save = if bytes.len() >= 12
        && &bytes[0..4] == SAVE_MAGIC
        && u32::from_le_bytes(bytes[4..8].try_into().ok()?) >= FIRST_JSON_SAVE_VERSION
    {
        let json_len = u32::from_le_bytes(bytes[8..12].try_into().ok()?) as usize;
        let json = bytes.get(12..12 + json_len)?;
        let mut save: GameSave = match serde_json::from_slice(json) {
            Ok(save) => save,
            Err(err) => {
                log::warn!("save could not be read: {}", err);
                return None;
            }
        };
        let thumbnail = &bytes[12 + json_len..];
        save.thumbnail_png = (!thumbnail.is_empty()).then(|| thumbnail.to_vec());
        save
    } else {
        // Saves from before the JSON format: decode the frozen bincode layout, then upgrade it.
        let legacy = crate::save_legacy::decode_game_save(bytes)?;
        match crate::save_legacy::upgrade(legacy) {
            Ok(save) => save,
            Err(err) => {
                log::warn!("old save could not be upgraded: {}", err);
                return None;
            }
        }
    };
    save.player.reconcile_with_config();
    save.player.phone_state.messages.normalize_contact_threads();
    crate::message_script::normalize_flow_contacts(&mut save.player.message_script_flows);
    Some(save)
}

pub fn read_save_file(path: &std::path::Path) -> Option<GameSave> {
    let bytes = std::fs::read(path).ok()?;
    decode_game_save(&bytes)
}

fn save_file_paths() -> Vec<std::path::PathBuf> {
    let Ok(entries) = std::fs::read_dir(crate::paths::saves_dir()) else {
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

/// (save name, timestamp, location, building, in dialogue, thumbnail) of a save file's bytes.
/// Current-format saves are read from the JSON header only; older formats decode in full.
type SaveListing = (String, u64, String, String, bool, Option<Vec<u8>>);

fn summarize_save(bytes: &[u8]) -> Option<SaveListing> {
    if bytes.len() >= 12
        && &bytes[0..4] == SAVE_MAGIC
        && u32::from_le_bytes(bytes[4..8].try_into().ok()?) >= FIRST_JSON_SAVE_VERSION
    {
        let json_len = u32::from_le_bytes(bytes[8..12].try_into().ok()?) as usize;
        let json = bytes.get(12..12 + json_len)?;
        let header: SaveHeader = serde_json::from_slice(json).ok()?;
        let thumbnail = &bytes[12 + json_len..];
        return Some((
            header.save_name,
            header.timestamp,
            header.player.location,
            header.player.building,
            header.cached_dialogue_state.is_some(),
            (!thumbnail.is_empty()).then(|| thumbnail.to_vec()),
        ));
    }
    let save = decode_game_save(bytes)?;
    Some((
        save.save_name,
        save.timestamp,
        save.player.location,
        save.player.building,
        save.cached_dialogue_state.is_some(),
        save.thumbnail_png,
    ))
}

// Every save file, newest first, including ones that cannot be read (`readable: false`).
// Timestamps of migrated legacy saves are 0, so those sort by file mtime instead. File mtime
// and stem make equal-second ordering stable and deterministic.
pub fn list_saves() -> Vec<SaveSummary> {
    let mut summaries: Vec<(SaveSortKey, SaveSummary)> = save_file_paths()
        .into_iter()
        .filter_map(|path| {
            let file_stem = path.file_stem()?.to_str()?.to_string();
            let modified = std::fs::metadata(&path)
                .and_then(|metadata| metadata.modified())
                .ok();
            let listing = std::fs::read(&path)
                .ok()
                .and_then(|bytes| summarize_save(&bytes));
            let readable = listing.is_some();
            let (save_name, timestamp, location, building, in_dialogue, thumbnail_png) = listing
                .unwrap_or_else(|| {
                    log::warn!("save {} could not be read", path.display());
                    let unknown = (String::new(), String::new());
                    (file_stem.clone(), 0, unknown.0, unknown.1, false, None)
                });
            let sort_key = save_sort_key(timestamp, modified, &file_stem);
            let summary = SaveSummary {
                path: path.clone(),
                file_stem,
                save_name,
                timestamp: sort_key.logical_seconds,
                thumbnail_png,
                location,
                building,
                in_dialogue,
                readable,
            };
            Some((sort_key, summary))
        })
        .collect();
    summaries.sort_by(|a, b| b.0.cmp(&a.0));
    summaries.into_iter().map(|(_, s)| s).collect()
}

/// The quick save slot, when there is one.
pub fn quicksave_path() -> Option<std::path::PathBuf> {
    let path = crate::paths::saves_dir().join(format!("{}.save", QUICKSAVE_STEM));
    path.is_file().then_some(path)
}

/// What the title screen's Continue leads to.
pub enum ContinueTarget {
    // No save files at all: start a new game.
    NewGame,
    Save(Box<GameSave>),
    // The newest save file cannot be read. Loading an older one (or a new game) instead would
    // silently lose progress, so the player chooses in the load menu.
    NewestUnreadable,
}

pub fn continue_target() -> ContinueTarget {
    let Some(newest) = list_saves().into_iter().next() else {
        return ContinueTarget::NewGame;
    };
    match newest
        .readable
        .then(|| read_save_file(&newest.path))
        .flatten()
    {
        Some(mut save) => {
            sync_tile_purchase_variables(&mut save.player);
            ContinueTarget::Save(Box::new(save))
        }
        None => ContinueTarget::NewestUnreadable,
    }
}

/// The player of a fresh playthrough.
pub fn new_game_player() -> Player {
    let mut player = default_player();
    sync_tile_purchase_variables(&mut player);
    player
}

// Delete a save selected from list_saves(). Keeping this next to the other save-file operations
// gives the menu one persistence API instead of making it manipulate save files directly.
pub fn delete_save(path: &std::path::Path) -> std::io::Result<()> {
    std::fs::remove_file(path)
}

// Specific save by legacy numeric id, or the most recent save of any kind (continue).
pub fn read_player(save: Option<&u64>) -> GameSave {
    let mut game_save = if let Some(save) = save {
        let path = crate::paths::saves_dir().join(format!("{}.save", save));
        read_save_file(&path).unwrap_or_else(default_game_save)
    } else {
        match continue_target() {
            ContinueTarget::Save(save) => return *save,
            ContinueTarget::NewGame | ContinueTarget::NewestUnreadable => default_game_save(),
        }
    };
    sync_tile_purchase_variables(&mut game_save.player);
    game_save
}

fn sync_tile_purchase_variables(player: &mut Player) {
    if crate::game_config::get().world_rules.overworld_mode != "tilemap" {
        return;
    }
    let map_name = crate::tilemapstate::configured_map_name();
    let Ok(map) = crate::mapdef::load_map_definition(map_name) else {
        return;
    };
    sync_tile_purchase_variables_from(player, &map);
}

// A tile bought before its development declared `purchase_variable` still sets it.
fn sync_tile_purchase_variables_from(player: &mut Player, map: &crate::mapdef::MapDefinition) {
    for development in map.developments.iter().cloned() {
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
    let sanitized_name = new_name.trim().replace(['\n', '\r'], "");
    if let Some(name) = player.names.get_mut(character) {
        *name = sanitized_name;
    } else if player.words.contains_key(character) {
        // A `$change_name` aimed at a replaceable word (older scripts did this) edits the word.
        alter_player_words(player, character, &sanitized_name);
    } else {
        log::warn!(
            "$change_name: '{}' is not declared in new_game.json names",
            character
        );
    }
}

pub fn alter_player_words(player: &mut Player, word: &str, new_word: &str) {
    let sanitized_word = new_word.trim().replace(['\n', '\r'], "");
    if let Some(value) = player.words.get_mut(word) {
        *value = sanitized_word.clone();
    } else {
        log::warn!(
            "$change_word: '{}' is not declared in new_game.json words",
            word
        );
        return;
    }
    apply_word_rules(player, word, &sanitized_word);
}

// new_game.json `word_rules`: changing one word can rewrite a set of related words, e.g. naming
// a character "Alice" instead of "mom" can turn "sister" into "stepsister" everywhere.
fn apply_word_rules(player: &mut Player, word: &str, value: &str) {
    apply_word_rules_from(&crate::game_config::get().new_game.word_rules, player, word, value);
}

fn apply_word_rules_from(
    rules: &[crate::game_config::WordRule],
    player: &mut Player,
    word: &str,
    value: &str,
) {
    for rule in rules {
        if !rule.word.eq_ignore_ascii_case(word) {
            continue;
        }
        let matched = rule
            .values
            .iter()
            .any(|candidate| candidate.eq_ignore_ascii_case(value));
        let replacements = if matched { &rule.then } else { &rule.otherwise };
        for (key, replacement) in replacements {
            player.words.insert(key.clone(), replacement.clone());
        }
    }
}

// Starting value of every declared resource.
pub(crate) fn default_resources() -> Resources {
    crate::game_config::get()
        .presentation
        .resources
        .iter()
        .map(|resource| {
            let id = resource.id.to_ascii_lowercase();
            let initial = crate::game_config::resource_initial(&id);
            (id, initial)
        })
        .collect()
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
        resources: default_resources(),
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
        days_elapsed: 0,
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
        script_rng: ScriptRng::default(),
    }
}

#[cfg(test)]
mod bank_ledger_tests {
    use super::*;
    use crate::message_script::{ActiveMessageFlow, ContactMessageFlowState};
    use crate::phone_apps::messages::MessagesBySender;
    use crate::script_ir::parse_condition_expr;

    #[test]
    fn distinct_save_names_get_distinct_stems() {
        assert_ne!(sanitize_save_stem("день 1"), sanitize_save_stem("ночь 1"));
        assert_ne!(sanitize_save_stem("!!!"), sanitize_save_stem("???"));
        assert_eq!(sanitize_save_stem("My Save"), sanitize_save_stem("my save"));
        assert_eq!(sanitize_save_stem("Chapter 2"), "chapter_2");
        assert_eq!(sanitize_save_stem("  "), "unnamed");
        assert_eq!(sanitize_save_stem("Quicksave"), "quicksave_");
        assert_eq!(sanitize_save_stem("CON"), "con_");
    }

    #[test]
    fn save_listing_reads_the_header_without_the_whole_save() {
        let mut save = default_game_save();
        save.save_name = "Chapter 3".to_string();
        save.timestamp = 1234;
        save.player.building = "cottage".to_string();
        save.thumbnail_png = Some(vec![1, 2, 3]);
        let bytes = encode_game_save(&save).unwrap();
        let (name, timestamp, _, building, in_dialogue, thumbnail) =
            summarize_save(&bytes).unwrap();
        assert_eq!(
            (name.as_str(), timestamp, building.as_str(), in_dialogue),
            ("Chapter 3", 1234, "cottage", false)
        );
        assert_eq!(thumbnail, Some(vec![1, 2, 3]));

        let mut corrupt = bytes.clone();
        corrupt[14] = b'#';
        assert!(summarize_save(&corrupt).is_none());
    }

    #[test]
    fn json_saves_from_a_newer_format_version_still_load() {
        let mut save = default_game_save();
        save.save_name = "future".to_string();
        let mut bytes = encode_game_save(&save).unwrap();
        bytes[4..8].copy_from_slice(&(SAVE_VERSION + 1).to_le_bytes());
        assert_eq!(decode_game_save(&bytes).unwrap().save_name, "future");
    }

    #[test]
    fn word_rules_rewrite_related_words() {
        let mut player = default_player();
        for (key, value) in [("mom", "mom"), ("sister", "sister"), ("son", "son")] {
            player.words.insert(key.to_string(), value.to_string());
        }
        let rule = crate::game_config::WordRule {
            word: "mom".to_string(),
            values: vec!["mom".to_string(), "mother".to_string()],
            then: [("sister", "sister"), ("son", "son")]
                .into_iter()
                .map(|(k, v)| (k.to_string(), v.to_string()))
                .collect(),
            otherwise: [("sister", "stepsister"), ("son", "stepson")]
                .into_iter()
                .map(|(k, v)| (k.to_string(), v.to_string()))
                .collect(),
        };

        player.words.insert("mom".to_string(), "Alice".to_string());
        apply_word_rules_from(std::slice::from_ref(&rule), &mut player, "mom", "Alice");
        assert_eq!(player.words["sister"], "stepsister");
        assert_eq!(player.words["son"], "stepson");

        apply_word_rules_from(std::slice::from_ref(&rule), &mut player, "mom", "Mother");
        assert_eq!(player.words["sister"], "sister");
        assert_eq!(player.words["son"], "son");
    }

    #[test]
    fn change_name_on_a_word_edits_the_word() {
        let mut player = default_player();
        player.words.insert("mom".to_string(), "mom".to_string());
        alter_player_names(&mut player, "mom", "  Mother \n");
        assert_eq!(player.words["mom"], "Mother");
        assert!(!player.names.contains_key("mom"));
        assert_eq!(
            crate::dialogue::replace_text_placeholders("My [mom] called.", &player),
            "My mother called."
        );
    }

    #[test]
    fn purchasing_a_tile_sets_its_configured_script_variable() {
        let mut player = default_player();
        player.script_variables.insert("harbor_bought".into(), 0);

        player.purchase_tile(
            6,
            12,
            PlayerOwnedTile { tile_level: 0 },
            Some("harbor_bought"),
        );

        assert!(player.owned_tiles.contains_key(&(6, 12)));
        assert_eq!(player.script_variables.get("harbor_bought"), Some(&1));
    }

    #[test]
    fn configured_purchase_variables_backfill_from_owned_tiles() {
        let mut map = crate::mapdef::load_map_definition("island").unwrap();
        map.developments.push(
            serde_json::from_value(serde_json::json!({
                "x": 6, "y": 12, "max_level": 1, "mandated_building": null, "name": null,
                "development_time_seconds": 0.0, "purchase_variable": "harbor_bought"
            }))
            .unwrap(),
        );
        let mut player = default_player();
        player.script_variables.remove("harbor_bought");
        player.receive_tile(6, 12, PlayerOwnedTile { tile_level: 0 });

        sync_tile_purchase_variables_from(&mut player, &map);

        assert_eq!(player.script_variables.get("harbor_bought"), Some(&1));
    }

    #[test]
    fn resources_are_clamped_to_their_configured_limits() {
        let mut player = default_player();
        player.set_resource("money", 10);
        assert_eq!(player.change_resource("money", -50), -10);
        assert_eq!(player.resource("money"), 0);
        let (_, max) = crate::game_config::resource_limits("money");
        player.set_resource("money", max);
        assert_eq!(player.change_resource("money", 1), 0);
    }

    #[test]
    fn days_wrap_around_the_configured_week() {
        let mut player = default_player();
        player.day_of_the_week = crate::game_config::get().tuning.days_per_week - 1;
        let elapsed = player.days_elapsed;
        player.advance_day();
        assert_eq!(player.day_of_the_week, 0);
        assert_eq!(player.days_elapsed, elapsed + 1);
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

        player.set_resource("money", 100);
        assert!(player.pay(&[("money".to_string(), 30)], "Snack"));
        let last = player.bank_history.last().unwrap();
        assert_eq!(last.amount, -30);
        assert_eq!(last.balance_after, 70);

        // A refused payment must not create a ledger entry.
        assert!(!player.pay(&[("money".to_string(), 1000)], "Too expensive"));
        assert_eq!(player.bank_history.last().unwrap().label, "Snack");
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
        let bytes = encode_game_save(&save).unwrap();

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
        let bytes = encode_game_save(&save).unwrap();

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

        let bytes = encode_game_save(&save).unwrap();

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
                "ava".to_string(),
                MessagesBySender {
                    messages: vec![Message {
                        sender: "ava".to_string(),
                        message: "one".to_string(),
                        timestamp: 1,
                        ..Message::default()
                    }],
                    ..MessagesBySender::default()
                },
            ),
            (
                "Ava".to_string(),
                MessagesBySender {
                    messages: vec![Message {
                        sender: "Ava".to_string(),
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
        let bytes = encode_game_save(&save).unwrap();

        let decoded = decode_game_save(&bytes).expect("current save must decode");
        assert_eq!(decoded.player.phone_state.messages.messages.len(), 1);
        let thread = &decoded.player.phone_state.messages.messages["Ava"];
        assert_eq!(thread.messages.len(), 2);
        assert!(thread
            .messages
            .iter()
            .all(|message| message.sender == "Ava"));
    }
}

#[cfg(test)]
mod save_migration_tests {
    use super::*;

    // Any real save files present in saves/ must survive migrations. This runs against the
    // developer's actual saves when they exist and is a no-op in a clean checkout.
    #[test]
    fn existing_save_files_migrate() {
        let Ok(entries) = std::fs::read_dir(crate::paths::saves_dir()) else {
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
            log::info!("migrated {} ok (name: {})", path.display(), save.save_name);
        }
    }
}
