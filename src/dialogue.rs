use chrono::offset;
use ffmpeg_next::device::input;
use ffmpeg_next::time::current;
use ggez::{Context, GameResult};
use ggez::graphics::{self, DrawParam, Drawable};
use ggez::input::keyboard::KeyCode;
use ggez::audio::{self, SoundSource};
use std::ffi::os_str::Display;
use std::fmt::format;
use std::fs::File;
use std::path::Path;
use std::collections::HashMap;
use ggez::input::keyboard::KeyInput;
use ggez::event::{self, EventHandler};
use std::any::Any;
use rand::Rng;
use serde::{Serialize, Deserialize};
use std::sync::LazyLock;

use crate::constants::{BACKGROUND_WIDTH, BACKGROUND_HEIGHT};
use crate::{GameState, GameStateType, MainState, MoviePlaying, MusicType, Shaders, UIChange, check_image_cache, draw_image_with_optional_hover};
use crate::image_cache::ImageCache;
use crate::player::{CharacterActivation, Player, PlayerStats, add_player_items, add_player_stats, alter_player_names, read_player, save_player};
use crate::quests::{check_active_quest, increase_progress, add_quest_item_to_quest, QuestItem, Quest, Item, add_quest_to_quests};
use crate::locations::{DisabledGateway, add_disabled_gateway, remove_disabled_gateway};
use crate::progress::{set_number_true, check_color, apply_consequences};
use crate::phone_apps::messages::{Messages, Message, receive_message, send_message};

const FALLBACK_DEFAULT_HEIGHT: f32 = 1.73;
const FALLBACK_DIALOGUE_BOX: &str = "girl";

// Character presentation metadata loaded from resources/characters.txt. That file stays
// free-form prose; only the documented `$height` and dialogue-box directives are read here.
pub struct CharacterHeights {
    map: HashMap<String, f32>,
    dialogue_boxes: HashMap<String, String>,
    default_dialogue_box: String,
    pub default_height: f32,
    pub tallest: f32,
}

impl CharacterHeights {
    // Height for a character, falling back to the default for unknown names.
    pub fn height(&self, name: &str) -> f32 {
        self.map.get(&name.to_lowercase()).copied().unwrap_or(self.default_height)
    }

    pub fn ratio_to_default(&self, name: &str) -> f32 {
        self.height(name) / self.default_height
    }

    pub fn contains(&self, name: &str) -> bool {
        self.map.contains_key(&name.to_lowercase())
    }

    pub fn dialogue_box(&self, name: &str) -> &str {
        self.dialogue_boxes
            .get(&name.to_lowercase())
            .map(String::as_str)
            .unwrap_or(&self.default_dialogue_box)
    }
}

pub static CHARACTER_HEIGHTS: LazyLock<CharacterHeights> = LazyLock::new(|| {
    let mut map = HashMap::new();
    let mut dialogue_boxes = HashMap::new();
    let mut default_height = FALLBACK_DEFAULT_HEIGHT;
    let mut default_dialogue_box = FALLBACK_DIALOGUE_BOX.to_string();
    match std::fs::read_to_string("resources/characters.txt") {
        Ok(contents) => {
            for line in contents.lines() {
                let parts: Vec<&str> = line.split_whitespace().collect();
                match parts.as_slice() {
                    ["$height", name, value] => match value.parse::<f32>() {
                        Ok(height) if height > 0.0 => {
                            map.insert(name.to_lowercase(), height);
                        }
                        _ => println!("characters.txt: invalid $height value '{}' for {}", value, name),
                    },
                    ["$default_height", value] => match value.parse::<f32>() {
                        Ok(height) if height > 0.0 => default_height = height,
                        _ => println!("characters.txt: invalid $default_height value '{}'", value),
                    },
                    ["$dialogue_box", name, box_type] => {
                        dialogue_boxes.insert(name.to_lowercase(), box_type.to_lowercase());
                    }
                    ["$dialogue_box_group", box_type, characters @ ..]
                        if !characters.is_empty() =>
                    {
                        for character in characters {
                            dialogue_boxes
                                .insert(character.to_lowercase(), box_type.to_lowercase());
                        }
                    }
                    ["$default_dialogue_box", box_type] => {
                        default_dialogue_box = box_type.to_lowercase();
                    }
                    _ => {}
                }
            }
        }
        Err(err) => println!("could not read resources/characters.txt ({}); using default heights", err),
    }
    let tallest = map
        .values()
        .fold(default_height, |tallest, &height| tallest.max(height));
    CharacterHeights {
        map,
        dialogue_boxes,
        default_dialogue_box,
        default_height,
        tallest,
    }
});

static EMOTIONS_MAP: LazyLock<HashMap<&'static str, Vec<&'static str>>> = LazyLock::new(|| {
    let mut m = HashMap::new();
    
    // Define groups of related emotions
    let groups = vec![
        vec!["sad", "crying", "disappointed"],
        vec!["happy", "smiling", "smile"],
        vec!["pensive", "thinking", "serious"],
        vec!["angry", "frustrated", "annoyed", "furious"],
    ];

    for group in groups {
        for &emotion in &group {
            // Map each emotion to all other emotions in the same group
            let alternatives = group.iter()
                .filter(|&&e| e != emotion)
                .cloned()
                .collect();
            m.insert(emotion, alternatives);
        }
    }
    m
});


// One recorded choice, anchored to the nearest preceding $label so an edited script can still
// resolve it. `menu_offset` is measured from the label line (or from the start of the file when
// no label precedes the menu), in the coordinates the dialogue vector had when the choice was
// made — the same coordinates the replay loop reproduces.
#[derive(Clone, Serialize, Deserialize, Debug)]
pub struct SavedChoiceAnchor {
    menu_label: Option<String>,
    menu_offset: usize,
    option_text: String,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct SavedDialogue {
    current_dialogue_index: usize,
    choices_history: Vec<(usize, usize)>,
    dialogue_file_path: String,
    saved_quest_item_id: Option<i32>,
    pub saved_quest_character: Option<String>,
    // Hash of the script file at save time. When it still matches on load the raw indices above
    // are exact and are used as-is. When it differs (script was edited after the save), the
    // anchors below re-resolve the position and choices against the new script instead of
    // trusting stale indices.
    script_hash: u64,
    anchor_label: Option<String>,
    anchor_offset: usize,
    choice_anchors: Vec<SavedChoiceAnchor>,
}

impl SavedDialogue {
    // Upgrade a pre-anchor save (raw indices only). script_hash 0 marks the position as
    // unverified, so loading takes the recovery path with the raw indices as fallback.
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
        }
    }
}

// FNV-1a over the raw script bytes; only compared against hashes produced by this same function,
// so it just needs to be deterministic, not cryptographic.
fn script_file_hash(path: &str) -> u64 {
    let Ok(bytes) = std::fs::read(path) else { return 0 };
    let mut hash: u64 = 0xcbf29ce484222325;
    for byte in bytes {
        hash ^= byte as u64;
        hash = hash.wrapping_mul(0x100000001b3);
    }
    // 0 is reserved for "unknown" (legacy saves / unreadable file).
    if hash == 0 { 1 } else { hash }
}

// Label anchors for each recorded choice, computed in the coordinates the replay loop will have
// when it reaches that choice (by re-running the same splices over the pristine parse).
fn build_save_anchors(
    initial_dialogues: &[Dialogue],
    choices_history: &[(usize, usize)],
) -> Vec<SavedChoiceAnchor> {
    let mut dialogues = initial_dialogues.to_vec();
    let mut anchors = Vec::new();
    for &(choice_idx, option_idx) in choices_history {
        let (menu_label, menu_offset) = nearest_label_at_or_before(&dialogues, choice_idx);
        let option_text = dialogues
            .get(choice_idx)
            .and_then(|d| d.choice_menu.as_ref())
            .and_then(|menu| menu.choices.get(option_idx))
            .map(|option| option.choice_dialogue.text.clone())
            .unwrap_or_default();
        anchors.push(SavedChoiceAnchor { menu_label, menu_offset, option_text });
        splice_choice(&mut dialogues, choice_idx, option_idx);
    }
    anchors
}

// Nearest $label at or before `index`: (label, distance from it). No label -> (None, index),
// i.e. the offset is absolute.
fn nearest_label_at_or_before(dialogues: &[Dialogue], index: usize) -> (Option<String>, usize) {
    let index = index.min(dialogues.len().saturating_sub(1));
    for i in (0..=index).rev() {
        if let Some(label) = &dialogues[i].label {
            return (Some(label.clone()), index - i);
        }
    }
    (None, index)
}

// Replace the choice menu at `menu_index` with the picked option's two lines (choice text +
// response). Shared by live selection, save replay, hot reload, and the back button so the
// coordinate math can never drift between them.
fn splice_choice(dialogues: &mut Vec<Dialogue>, menu_index: usize, option_index: usize) -> bool {
    let Some(menu) = dialogues.get(menu_index).and_then(|d| d.choice_menu.as_ref()) else {
        return false;
    };
    let Some(option) = menu.choices.get(option_index) else {
        return false;
    };
    let choice_line = option.choice_dialogue.clone();
    let response_line = option.response_dialogue.clone();
    dialogues.splice(menu_index..=menu_index, [choice_line, response_line]);
    true
}

#[derive(Default)]
struct ResolvedSave {
    replayed_consequences: Vec<Consequence>,
    choices_history: Vec<(usize, usize)>,
    current_index: usize,
    recovery_note: Option<String>,
}

// Replay a save's recorded choices into a freshly parsed script (mutating `dialogues`) and
// resolve the resume position.
//
// Two paths: when the script file is byte-identical to save time (hash match) the raw saved
// indices are exact and are replayed directly. When the script was edited after the save, each
// choice is re-resolved from its label anchor (falling back to scanning for the nearest menu,
// and matching the picked option by text before trusting its index), so an edit earlier in the
// file can no longer make later choices silently apply to the wrong lines.
fn resolve_saved_dialogue(dialogues: &mut Vec<Dialogue>, saved: &SavedDialogue) -> ResolvedSave {
    let mut resolved = ResolvedSave::default();
    let script_unchanged =
        saved.script_hash != 0 && saved.script_hash == script_file_hash(&saved.dialogue_file_path);

    if script_unchanged {
        for &(choice_idx, option_idx) in &saved.choices_history {
            let consequences = dialogues
                .get(choice_idx)
                .and_then(|d| d.choice_menu.as_ref())
                .and_then(|menu| menu.choices.get(option_idx))
                .map(|option| option.consequences.clone());
            if let Some(consequences) = consequences {
                resolved.replayed_consequences.extend(consequences);
                splice_choice(dialogues, choice_idx, option_idx);
                resolved.choices_history.push((choice_idx, option_idx));
            }
        }
        resolved.current_index = saved.current_dialogue_index;
        return resolved;
    }

    // Script changed since this save was made: anchor-based recovery.
    for (i, &(raw_idx, raw_option)) in saved.choices_history.iter().enumerate() {
        let anchor = saved.choice_anchors.get(i);

        // Where should this menu be? Label position + offset when the anchor's label still
        // exists, otherwise the raw index; then scan (forward first) to the nearest actual
        // choice menu in case lines shifted.
        let base = anchor
            .and_then(|a| a.menu_label.as_ref())
            .and_then(|label| dialogues.iter().position(|d| d.label.as_deref() == Some(label.as_str())))
            .map(|label_idx| label_idx + anchor.map_or(0, |a| a.menu_offset))
            .unwrap_or(raw_idx);
        let menu_idx = (base..dialogues.len())
            .chain((0..base.min(dialogues.len())).rev())
            .find(|&idx| dialogues[idx].choice_menu.is_some());
        let Some(menu_idx) = menu_idx else {
            resolved.recovery_note = Some(format!(
                "save recovery: dropped choice {} of {} (no menu found near anchor)",
                i + 1, saved.choices_history.len()
            ));
            break;
        };

        // Prefer matching the option by its text; fall back to the saved index.
        let menu = dialogues[menu_idx].choice_menu.as_ref().unwrap();
        let option_idx = anchor
            .and_then(|a| menu.choices.iter().position(|c| c.choice_dialogue.text == a.option_text))
            .or_else(|| (raw_option < menu.choices.len()).then_some(raw_option));
        let Some(option_idx) = option_idx else {
            resolved.recovery_note = Some(format!(
                "save recovery: dropped choice {} of {} (option no longer exists)",
                i + 1, saved.choices_history.len()
            ));
            break;
        };

        resolved.replayed_consequences.extend(menu.choices[option_idx].consequences.clone());
        splice_choice(dialogues, menu_idx, option_idx);
        resolved.choices_history.push((menu_idx, option_idx));
    }
    if resolved.recovery_note.is_none() && !saved.choices_history.is_empty() {
        resolved.recovery_note =
            Some("save recovery: script changed since save; choices re-anchored".to_string());
    }

    // Re-anchor the resume position: label + offset when the label survived the edit,
    // otherwise the raw index (the pre-anchor behavior). Callers clamp to the vector length.
    resolved.current_index = saved
        .anchor_label
        .as_ref()
        .and_then(|label| dialogues.iter().position(|d| d.label.as_deref() == Some(label.as_str())))
        .map(|label_idx| label_idx + saved.anchor_offset)
        .unwrap_or(saved.current_dialogue_index);

    resolved
}


pub struct DialogueState {
    dialogue: Option<String>,
    current_scene: usize,
    current_dialogue_sequence: Option<DialogueSequence>,
    current_dialogue_index: usize,
    dialogue_file_path: String,
    buttons: Vec<Button>,
    requested_state: Option<GameStateType>,
    dev_mode: bool,
    current_audio: Option<audio::Source>,
    quest_character: String,
    play_quest_dialogue: bool,
    alt_outfits: HashMap<String, String>,
    last_displayed_characters: Option<Vec<DisplayedCharacter>>,
    last_displayed_characters_fading: Option<f32>,
    quest_item_id: i32,
    updated_location: Option<String>,
    updated_building: Option<String>,
    updated_time: Option<u8>,
    final_location: Option<(String, String)>,
    pub movie_scenes: Option<Vec<MoviePlaying>>,
    play_movie_scene: Option<usize>,
    background: Option<String>,
    final_time: Option<u8>,
    player_rewards: Option<PlayerStats>,
    disabled_gateways: Option<Vec<DisabledGateway>>,
    gateways_to_disable: Option<Vec<GatewayToDisable>>,
    player_item_rewards: Option<Vec<Item>>,
    message_rewards: Option<Vec<Message>>,
    consequences_rewards: Option<Vec<Consequence>>,
    choices_history: Vec<(usize, usize)>,
    changing_name: bool,
    input_time: f32,
    display_input_cursor: bool,
    stop_playing_movie: bool,
    dirty: bool,
    music_change: Option<MusicType>,
    scene_fade: Option<f32>,
    dialogue_text_fade: Option<f32>,
    selected_choice_index: Option<usize>,
    character_activations: HashMap<(String, String), CharacterActivation>,
    // Dev-mode script hot reload: last seen mtime of the .txt, a throttle timer, and the most
    // recent parse error (shown on screen instead of crashing).
    script_mtime: Option<std::time::SystemTime>,
    reload_check_timer: f32,
    script_error: Option<String>,
    // Save/load requests for MainState to fulfill (thumbnail capture happens there).
    menu_request: Option<DialogueMenuRequest>,
}

#[derive(Clone)]
struct DialogueSequence {
    dialogues: Vec<Dialogue>,
    initial_dialogues: Vec<Dialogue>,
    new_quest_items: Vec<QuestItem>,
    character_deactivations: Vec<String>,
    exit_lock: Option<bool>,
    new_quests: Option<Vec<Quest>>,
    number_rewards: Option<Vec<String>>,
}

#[derive(Clone, Debug)]
pub struct DialogueAudio {
    pub audio_path: String,
    pub looped: bool,
}

#[derive(Clone, Debug)]
pub struct Dialogue {
    pub text: String,
    pub name: String,
    character_emotion: String,
    image_scale: f32,
    image_offset_x: f32,
    image_offset_y: f32,
    choice_menu: Option<ChoiceMenu>,
    scene_image: Option<String>,
    pub audio: Option<DialogueAudio>,
    displayed_characters: Option<Vec<DisplayedCharacter>>,
    new_location: Option<String>,
    new_building: Option<String>,
    time: u8,
    pub movie_scene: Option<usize>,
    background: Option<String>,
    name_change: Option<String>,
    music_change: Option<MusicType>,
    props: Option<Vec<String>>,
    name_reveal : Option<Vec<String>>,
    // Script flow control: `$label name` marks the next line; `$jump`/`$if ... jump ...` attach to
    // the previous line and are evaluated when advancing past it (first passing jump wins).
    label: Option<String>,
    jumps: Vec<DialogueJump>,
}

#[derive(Clone, Debug)]
pub struct DialogueJump {
    target: String,
    condition: Option<JumpCondition>,
}

#[derive(Clone, Debug)]
struct JumpCondition {
    subject: ConditionSubject,
    op: String,
    value: i64,
}

#[derive(Clone, Debug)]
enum ConditionSubject {
    Money,
    Elixer,
    Item(String),
    Progress(String),
    // change_stats field (love/lust/energy/submissiveness) of a character
    Stat { character: String, stat: String },
}

// Parse "$if money >= 100 jump rich" / "$if item rose >= 1 jump has_rose" /
// "$if progress mina >= 3 jump route" / "$if stat mina love >= 10 jump loved".
// Returns a readable error string for the on-screen dev overlay.
fn parse_if_directive(parts: &[&str]) -> Result<DialogueJump, String> {
    // parts[0] == "$if"
    let (subject, rest) = match parts.get(1) {
        Some(&"money") => (ConditionSubject::Money, &parts[2..]),
        Some(&"elixer") => (ConditionSubject::Elixer, &parts[2..]),
        Some(&"item") => {
            let name = parts.get(2).ok_or("$if item needs an item name")?;
            (ConditionSubject::Item(name.to_string()), &parts[3..])
        }
        Some(&"progress") => {
            let character = parts.get(2).ok_or("$if progress needs a character")?;
            (ConditionSubject::Progress(character.to_lowercase()), &parts[3..])
        }
        Some(&"stat") => {
            let character = parts.get(2).ok_or("$if stat needs a character")?;
            let stat = parts.get(3).ok_or("$if stat needs a stat name (love/lust/energy/submissiveness)")?;
            (
                ConditionSubject::Stat { character: character.to_lowercase(), stat: stat.to_lowercase() },
                &parts[4..],
            )
        }
        other => return Err(format!("$if: unknown subject {:?} (expected money/elixer/item/progress/stat)", other)),
    };

    let op = rest.get(0).ok_or("$if: missing comparison operator")?;
    if !matches!(*op, ">=" | "<=" | "==" | "!=" | ">" | "<") {
        return Err(format!("$if: unknown operator '{}'", op));
    }
    let value: i64 = rest
        .get(1)
        .ok_or("$if: missing comparison value")?
        .parse()
        .map_err(|_| format!("$if: '{}' is not a number", rest.get(1).unwrap()))?;
    if rest.get(2) != Some(&"jump") {
        return Err("$if: expected 'jump <label>' after the comparison".to_string());
    }
    let target = rest.get(3).ok_or("$if: missing jump label")?;

    Ok(DialogueJump {
        target: target.to_string(),
        condition: Some(JumpCondition { subject, op: op.to_string(), value }),
    })
}

// Fast, side-effect-free syntax validation used by both startup parsing and hot reload. Keeping
// this separate from runtime construction is the first step toward a standalone script compiler.
fn validate_script_instruction(parts: &[&str]) -> Result<(), String> {
    let command = parts.first().ok_or("empty instruction")?;
    if !command.starts_with('$') {
        return if parts.len() >= 2 {
            Ok(())
        } else {
            Err("dialogue needs at least a speaker and emotion".to_string())
        };
    }

    let require = |minimum: usize, usage: &str| {
        if parts.len() >= minimum {
            Ok(())
        } else {
            Err(format!("{}; expected {}", command, usage))
        }
    };

    match *command {
        "$exit_lock" | "$exit_unlock" | "$background_clear" | "$clear_background"
        | "$props_clear" | "$alias_clear" | "$aliases_clear" | "$clear_aliases"
        | "$clear_alias" | "$clear_sound" => require(1, command),
        "$music" => {
            require(2, "$music <dark|energetic|excited|happy|none|sad>")?;
            match parts[1].to_ascii_lowercase().as_str() {
                "dark" | "energetic" | "excited" | "happy" | "none" | "sad" => Ok(()),
                other => Err(format!("unknown music type '{}'", other)),
            }
        }
        "$character_activation" | "$activate_character" => {
            require(5, "$character_activation <building> <location> <time> <character>")?;
            parts[3]
                .parse::<u8>()
                .map(|_| ())
                .map_err(|_| format!("invalid activation time '{}'", parts[3]))
        }
        "$sound" => require(2, "$sound <path> [$loop] [$persistent]"),
        "$stats" => {
            require(3, "$stats <name> <change> [<name> <change> ...]")?;
            if (parts.len() - 1) % 2 != 0 {
                return Err("$stats requires name/value pairs".to_string());
            }
            for pair in parts[1..].chunks_exact(2) {
                if !matches!(pair[0].to_ascii_lowercase().as_str(), "money" | "elixer") {
                    return Err(format!("unknown player stat '{}'", pair[0]));
                }
                pair[1]
                    .parse::<i64>()
                    .map_err(|_| format!("invalid stat change '{}'", pair[1]))?;
            }
            Ok(())
        }
        "$label" => require(2, "$label <name>"),
        "$jump" => require(2, "$jump <label>"),
        "$if" => parse_if_directive(parts).map(|_| ()),
        "$alias" => require(3, "$alias <character> <alias>"),
        "$props" | "$background" | "$get_numbers" | "$items" | "$name_reveal"
        | "$new_quest_item" | "$new_quest_full" | "$receive_message"
        | "$disabled_gateway" | "$enable_gateway" | "$disappear_character" => {
            require(2, command)
        }
        "$time" => {
            require(2, "$time <0..3>")?;
            match parts[1].parse::<u8>() {
                Ok(0..=3) => Ok(()),
                _ => Err(format!("invalid time '{}' (expected 0..3)", parts[1])),
            }
        }
        "$outfits" => {
            require(3, "$outfits <character> <outfit> [...]")?;
            if (parts.len() - 1) % 2 == 0 {
                Ok(())
            } else {
                Err("$outfits requires character/outfit pairs".to_string())
            }
        }
        "$characters" => require(2, "$characters <character> [...]"),
        "$change_emotion" => require(3, "$change_emotion <character> <emotion>"),
        "$location" => require(2, "$location <building> [location] [sticky]"),
        "$choices" => {
            require(2, "$choices <positive count>")?;
            match parts[1].parse::<usize>() {
                Ok(1..) => Ok(()),
                _ => Err(format!("invalid choice count '{}'", parts[1])),
            }
        }
        "$scene" | "$change_name" => require(2, command),
        "$movie" => {
            require(2, "$movie <path> [+ <path>] [$limit <seconds>] [$no_loop] [speaker text]")?;
            let mut index = 2;
            while index < parts.len() {
                match parts[index] {
                    "+" => {
                        if index + 1 >= parts.len() || parts[index + 1].starts_with('$') {
                            return Err("'+' requires another movie path".to_string());
                        }
                        index += 2;
                    }
                    "$limit" => {
                        let value = parts.get(index + 1).ok_or("$limit requires seconds")?;
                        let seconds = value
                            .parse::<f32>()
                            .map_err(|_| format!("invalid movie limit '{}'", value))?;
                        if seconds <= 0.0 {
                            return Err("movie limit must be greater than zero".to_string());
                        }
                        index += 2;
                    }
                    "$no_loop" => index += 1,
                    token if token.starts_with('$') => {
                        return Err(format!("unknown movie modifier '{}'", token));
                    }
                    _ => index += 1,
                }
            }
            Ok(())
        }
        other => Err(format!("unknown directive '{}'", other)),
    }
}

fn validate_consequence_instruction(parts: &[&str]) -> Result<(), String> {
    if parts.is_empty() || parts.len() % 3 != 0 {
        return Err(
            "choice consequence must contain <character> <stat> <change> triples".to_string(),
        );
    }
    for triple in parts.chunks_exact(3) {
        triple[2]
            .parse::<i32>()
            .map_err(|_| format!("invalid consequence change '{}'", triple[2]))?;
    }
    Ok(())
}

fn eval_jump_condition(condition: &JumpCondition, player: &Player) -> bool {
    let actual: i64 = match &condition.subject {
        ConditionSubject::Money => player.player_stats.money,
        ConditionSubject::Elixer => player.player_stats.elixer,
        ConditionSubject::Item(name) => player
            .inventory
            .iter()
            .find(|item| item.item.to_lowercase() == name.to_lowercase())
            .map(|item| item.amount as i64)
            .unwrap_or(0),
        ConditionSubject::Progress(character) => player
            .character_stats
            .characters
            .get(character)
            .map(|c| c.character_progress as i64)
            .unwrap_or(0),
        ConditionSubject::Stat { character, stat } => player
            .character_stats
            .characters
            .get(character)
            .map(|c| match stat.as_str() {
                "love" => c.change_stats.love as i64,
                "lust" => c.change_stats.lust as i64,
                "energy" => c.change_stats.energy as i64,
                "submissiveness" => c.change_stats.submissiveness as i64,
                _ => 0,
            })
            .unwrap_or(0),
    };
    match condition.op.as_str() {
        ">=" => actual >= condition.value,
        "<=" => actual <= condition.value,
        "==" => actual == condition.value,
        "!=" => actual != condition.value,
        ">" => actual > condition.value,
        "<" => actual < condition.value,
        _ => false,
    }
}

// Where to go after advancing past `current`: the first jump whose condition passes, resolved by
// label search (labels live on Dialogue so they survive choice splices). None = fall through +1.
fn evaluate_jumps(dialogues: &[Dialogue], current: usize, player: &Player) -> Option<usize> {
    for jump in &dialogues[current].jumps {
        let passes = match &jump.condition {
            None => true,
            Some(condition) => eval_jump_condition(condition, player),
        };
        if passes {
            if let Some(index) = dialogues.iter().position(|d| d.label.as_deref() == Some(jump.target.as_str())) {
                return Some(index);
            } else {
                println!("script warning: jump label '{}' not found", jump.target);
            }
        }
    }
    None
}



#[derive(Clone, Debug)]
struct DisplayedCharacter {
    name: String,
    emotion: String,
    image_path: String,
    mirrored: bool,
}

#[derive(Clone, Debug)]
struct CurrentDisplayedCharacter {
    character: DisplayedCharacter,
    x_position: f32,
    y_position: f32,
    fading: Option<f32>,
    image_scale: f32,
}

#[derive(Clone, Debug)]
struct ChoiceMenu {
    choices: Vec<ChoiceOption>,
}

#[derive(Clone, Debug)]
struct ChoiceOption {
    choice_dialogue: Dialogue,
    response_dialogue: Dialogue,
    consequences: Vec<Consequence>,
}

#[derive(Clone, Debug)]
pub struct Consequence {
    pub character: String,
    pub stat: String,
    pub change: i32,
}


pub struct Button {
    pub text: String,
    pub rect: graphics::Rect,
    pub action: ButtonAction,
    pub hovered: bool,
}

pub struct GatewayToDisable {
    pub building: String,
    pub location: String,
    pub gateway: String,
}

#[derive(Clone, Copy)]
pub enum ButtonAction {
    Back,
    Save,
    QuickSave,
    Load,
    QuickLoad,
    Menu,
    Skip,
}

// Requests the dialogue screen can't fulfill itself (they need a frame capture for the save
// thumbnail, or a state the dialogue can't construct). MainState drains these each update.
pub enum DialogueMenuRequest {
    QuickSave(SavedDialogue),
    OpenSaveMenu(SavedDialogue),
    OpenLoadMenu(SavedDialogue),
}

impl DialogueSequence {
    pub fn from_file(file_path: &str, player: &Player, movie_scenes: &mut Vec<MoviePlaying>) -> 
    GameResult<(DialogueSequence, 
        Option<u8>, 
        Option<PlayerStats>, 
        Option<Vec<DisabledGateway>>, 
        Option<Vec<GatewayToDisable>>,
        Option<Vec<Item>>,
        Option<Vec<Message>>,
        Option<(String, String)>,
        HashMap<(String, String), CharacterActivation>
    )> {
        use std::fs::File;
        use std::io::{BufRead, BufReader};

        let file = File::open(file_path).map_err(|e| ggez::GameError::ResourceLoadError(e.to_string()))?;
        
        let reader = BufReader::new(file);
        let mut dialogues: Vec<Dialogue> = Vec::new();

        let mut lines = reader.lines();
        let mut displayed_characters: Vec<DisplayedCharacter> = Vec::new();

        let mut new_quest_items = Vec::new();

        let mut new_location: Option<String> = Some(player.location.clone());
        let mut new_building: Option<String> = Some(player.building.clone());

        let mut time = player.time;
        let mut alt_outfits = HashMap::new();

        let mut background: Option<String> = None;
        let mut exit_lock: Option<bool> = None;
        let mut final_time: Option<u8> = None;
        let mut player_rewards: Option<PlayerStats> = None;
        let mut disabled_gateways: Option<Vec<DisabledGateway>> = None;
        let mut gateways_to_disable: Option<Vec<GatewayToDisable>> = None;
        let mut player_item_rewards: Option<Vec<Item>> = None;
        let mut new_quests: Option<Vec<Quest>> = None;
        let mut number_rewards: Option<Vec<String>> = None;
        let mut message_rewards: Option<Vec<Message>> = None;
        let mut final_location: Option<(String, String)> = None;
        let mut music_change : Option<MusicType> = None;
        let mut props: Option<Vec<String>> = None;
        let mut name_reveal: Vec<String> = Vec::new();
        let mut aliases: HashMap<String, String> = HashMap::new();
        let mut playing_audio: Option<DialogueAudio> = None;
        let mut persistent_audio: bool = false;
        let mut character_activations: HashMap<(String, String), CharacterActivation> = HashMap::new();
        let mut character_deactivations = Vec::new();
        // $label waiting to be attached to the next dialogue that gets parsed.
        let mut pending_label: Option<String> = None;
        let mut label_marker: usize = 0;
        let mut line_number: usize = 0;

        // Per-line ParseContext from the running parse state. A macro (not a closure) because it
        // must take `playing_audio` while other fields are being borrowed.
        macro_rules! line_ctx {
            () => {
                ParseContext {
                    player,
                    dialogue_path: file_path,
                    new_location: &new_location,
                    new_building: &new_building,
                    time,
                    background: background.clone(),
                    props: props.clone(),
                    name_reveal: if !name_reveal.is_empty() { Some(name_reveal.clone()) } else { None },
                    input_audio: if persistent_audio { playing_audio.clone() } else { playing_audio.take() },
                    alt_outfits: &alt_outfits,
                    aliases: &aliases,
                }
            };
        }

        while let Some(line_result) = lines.next() {
            line_number += 1;
            let line = line_result.map_err(|e| ggez::GameError::ResourceLoadError(e.to_string()))?;

            // Attach a pending $label to the first dialogue parsed after it.
            if pending_label.is_some() && dialogues.len() > label_marker {
                dialogues[label_marker].label = pending_label.take();
            }
            label_marker = dialogues.len();

            // Skip empty lines and comments
            if line.trim().is_empty() || line.starts_with("//") {
                continue;
            }

            // Split the line into parts
            let parts: Vec<&str> = line.split_whitespace().collect();
            validate_script_instruction(&parts).map_err(|error| {
                ggez::GameError::CustomError(format!(
                    "{}:{}: {}",
                    file_path, line_number, error
                ))
            })?;
            // Skip if we don't have at least a name and emotion
            if parts.len() == 1 {
                if parts[0] == "$exit_lock" {
                    exit_lock = Some(true);
                }
                if parts[0] == "$exit_unlock" {
                    exit_lock = Some(false);
                }
                if parts[0] == "$background_clear" || parts[0] == "$clear_background" {
                    background = None;
                }
                if parts[0] == "$props_clear" {
                    props = None;
                }
                if parts[0] == "$alias_clear" || parts[0] == "$aliases_clear" || parts[0] == "$clear_aliases" || parts[0] == "$clear_alias" {
                    aliases.clear();
                }
                continue;
            }

            if line.starts_with("$music") {
                match parts[1].to_lowercase().as_str() {
                    "dark" => music_change = Some(MusicType::Dark),
                    "energetic" => music_change = Some(MusicType::Energetic),
                    "excited" => music_change = Some(MusicType::Excited),
                    "happy" => music_change = Some(MusicType::Happy),
                    "none" => music_change = Some(MusicType::None),
                    "sad" => music_change = Some(MusicType::Sad),
                    _ => (),
                }
                continue;
            }

            if line.starts_with("$character_activation") || line.starts_with("$activate_character") {
                if parts.len() > 3 {
                    character_activations.insert((parts[1].to_string(), parts[2].to_string()), CharacterActivation {
                        character: parts[4].to_lowercase().to_string(),
                        displayed_characters: vec![(parts[4].to_lowercase().to_string(), "default".to_string())],
                        time: parts[3].parse::<u8>().unwrap_or(0),
                        days: None,
                    });
                }
                if parts.len() > 4 {
                    let activation = character_activations.get_mut(&(parts[1].to_string(), parts[2].to_string())).unwrap();
                    let mut i = 5;
                    while i < parts.len() {
                        if parts[i] == "$days" {
                            let mut days = Vec::new();
                            i += 1;
                            while i < parts.len() && !parts[i].starts_with("$") {
                                days.push(parts[i].parse::<u8>().unwrap_or(0));
                                i += 1;
                            }
                            activation.days = Some(days);
                        } else if parts[i] == "$outfit" {
                            if i + 1 < parts.len() {
                                activation.displayed_characters = vec![(activation.character.clone(), parts[i + 1].to_string())];
                                i += 2;
                            } else {
                                i += 1;
                            }
                        } else if parts[i] == "$characters" {
                            let mut characters: Vec<(String, String)> = Vec::new();
                            for c in &displayed_characters {
                                characters.push((c.name.clone(), alt_outfits.get(&c.name.to_lowercase()).cloned().unwrap_or("default".to_string())));
                            }
                            activation.displayed_characters = characters;
                            i += 1;
                        } 
                        else {
                            i += 1;
                        }
                    }
                }
                continue;
            }

            if line.starts_with("$disappear_character") {
                character_deactivations.push(parts[1].to_ascii_lowercase());
                continue;
            }

            if line.starts_with("$sound") {
                let audio_path = parts[1].to_string();
                let mut looped = false;
                persistent_audio = false;
                if parts.len() > 2 {
                    for part in &parts[2..] {
                        if part == &"$loop" {
                            looped = true;
                        } else if part == &"$persistent" {
                            persistent_audio = true;
                        }
                    }

                }
                playing_audio = Some(DialogueAudio { audio_path: format!("/sounds/{}", audio_path), looped });
                continue;
            }

            if line.starts_with("$clear_sound") {
                playing_audio = None;
                continue;
            }

            if line.starts_with("$stats") {
                player_rewards = Some(PlayerStats::default());
                parse_stats(&parts, player_rewards.as_mut().unwrap());
                continue;
            }

            if line.starts_with("$name_reveal") {
                name_reveal.append(parts[1..].iter().map(|s| s.to_string()).collect::<Vec<String>>().as_mut());
                continue;
            }

            // Flow control. $label marks the NEXT dialogue line; $jump/$if attach to the
            // PREVIOUS one and are evaluated when the reader advances past it.
            if line.starts_with("$label") {
                match parts.get(1) {
                    Some(name) => pending_label = Some(name.to_string()),
                    None => return Err(ggez::GameError::CustomError("$label needs a name".to_string())),
                }
                continue;
            }
            if line.starts_with("$jump") {
                let target = parts.get(1).ok_or_else(|| ggez::GameError::CustomError("$jump needs a label name".to_string()))?;
                match dialogues.last_mut() {
                    Some(prev) => prev.jumps.push(DialogueJump { target: target.to_string(), condition: None }),
                    None => return Err(ggez::GameError::CustomError("$jump must come after a dialogue line".to_string())),
                }
                continue;
            }
            if line.starts_with("$if") {
                let jump = parse_if_directive(&parts)
                    .map_err(|e| ggez::GameError::CustomError(format!("{} (line: '{}')", e, line)))?;
                match dialogues.last_mut() {
                    Some(prev) => prev.jumps.push(jump),
                    None => return Err(ggez::GameError::CustomError("$if must come after a dialogue line".to_string())),
                }
                continue;
            }

            if line.starts_with("$alias") {
                if parts.len() > 2 {
                    aliases.insert(parts[1].to_lowercase(), parts[2].to_string());
                }
                continue;
            }

            if line.starts_with("$props") {
                if props.is_none() {
                    props = Some(vec![parts[1].to_string()]);
                } else {
                    props.as_mut().unwrap().push(parts[1].to_string());
                }
                continue;
            }


            if line.starts_with("$receive_message") {
                if message_rewards.is_none() {
                    message_rewards = Some(Vec::new());
                }
                parse_receive_message(&parts, message_rewards.as_mut().unwrap());
                continue;
            }

            if line.starts_with("$get_numbers") {
                let mut new_numbers = Vec::new();
                for i in 1..parts.len() {
                    new_numbers.push(parts[i].to_string());
                }
                if number_rewards.is_none() {
                    number_rewards = Some(new_numbers);
                } else {
                    number_rewards.as_mut().unwrap().extend(new_numbers);
                }
                continue;
            }

            if line.starts_with("$items") {
                if player_item_rewards.is_none() {
                    player_item_rewards = Some(Vec::new());
                }
                parse_items(&parts, player_item_rewards.as_mut().unwrap());
                continue;
            }

            if line.starts_with("$disabled_gateway") {
                if disabled_gateways.is_none() {
                    disabled_gateways = Some(Vec::new());
                }
                parse_disabled_gateway(&parts, disabled_gateways.as_mut().unwrap());
                continue;
            }

            if line.starts_with("$enable_gateway") {
                if gateways_to_disable.is_none() {
                    gateways_to_disable = Some(Vec::new());
                }
                parse_enable_gateway(&parts, gateways_to_disable.as_mut().unwrap());
                continue;
            }

            if line.starts_with("$background") {
                background = Some(parts[1].to_string());
                continue;
            }

            let mut speaking_character = String::new();
            let mut speaking_character_emotion = String::new();

            if line.starts_with("$time") {
                time = parts[1].parse::<u8>().unwrap_or(time);
                final_time = Some(time);
                continue;
            }

            if line.starts_with("$outfits") {
                alt_outfits = HashMap::new();
                let mut i = 1;
                while i < parts.len() {
                    if i + 1 < parts.len() {
                        alt_outfits.insert(parts[i].to_lowercase(), parts[i+1].to_string());
                    }
                    i += 2;
                }

                continue;
            }

            if line.starts_with("$new_quest_full") {
                if new_quests.is_none() {
                    new_quests = Some(Vec::new());
                }
                let quest = parse_new_quest(&parts);
                new_quests.as_mut().unwrap().push(quest);
                continue;
            }


            if line.starts_with("$characters") {
                displayed_characters = adjust_displayed_characters(&displayed_characters, &parts[1..].to_vec(), &alt_outfits, None, None);
                continue;
            }

            if line.starts_with("$change_emotion") {
                adjust_single_displayed_character(&mut displayed_characters, &parts[1], &parts[2], &alt_outfits, &aliases);
                continue;
            }

            if line.starts_with("$location") {
                new_building = Some(parts[1].to_string());
                if parts.len() > 2 {
                    new_location = Some(parts[2].to_string());
                }
                if parts.len() > 3 {
                    if parts[3] == "sticky" {
                        final_location = Some((new_building.clone().unwrap(), new_location.clone().unwrap()));
                    }
                }
                continue;
            }

            // Check if the line starts with $choices
            if !line.starts_with("$") {
                let dialogue = parse_dialogue(&parts, line_ctx!(), &mut displayed_characters, movie_scenes);
                name_reveal.clear();
                dialogues.push(dialogue);    

            } else if line.starts_with("$choices") {

                    let choice_count = parts[1].parse::<usize>().unwrap_or(0);
                    let mut choices_in_menu = Vec::new();
                    
                    // Process each choice group
                    for _ in 0..choice_count {
                        let mut choice_display_characters = displayed_characters.clone();

                        // Skip any empty lines or comments until we find the choice line
                        let mut choice_line;
                        loop {
                            line_number += 1;
                            choice_line = lines.next()
                                .ok_or_else(|| ggez::GameError::ResourceLoadError("Unexpected end of file".to_string()))?
                                .map_err(|e| ggez::GameError::ResourceLoadError(e.to_string()))?;
                            if !choice_line.trim().is_empty() && !choice_line.starts_with("//") {
                                break;
                            }
                        }
                        let choice_parts: Vec<&str> = choice_line.split_whitespace().collect();
                        validate_script_instruction(&choice_parts).map_err(|error| {
                            ggez::GameError::CustomError(format!(
                                "{}:{}: invalid choice: {}",
                                file_path, line_number, error
                            ))
                        })?;
                        let choice_dialogue = parse_dialogue(&choice_parts, line_ctx!(), &mut choice_display_characters, movie_scenes);
                        name_reveal.clear();
        
                        // Skip any empty lines or comments until we find the response line
                        let mut response_line;
                        loop {
                            line_number += 1;
                            response_line = lines.next()
                                .ok_or_else(|| ggez::GameError::ResourceLoadError("Unexpected end of file".to_string()))?
                                .map_err(|e| ggez::GameError::ResourceLoadError(e.to_string()))?;
                            if !response_line.trim().is_empty() && !response_line.starts_with("//") {
                                break;
                            }
                        }
                        let response_parts: Vec<&str> = response_line.split_whitespace().collect();
                        validate_script_instruction(&response_parts).map_err(|error| {
                            ggez::GameError::CustomError(format!(
                                "{}:{}: invalid choice response: {}",
                                file_path, line_number, error
                            ))
                        })?;
                        let response_dialogue = parse_dialogue(&response_parts, line_ctx!(), &mut choice_display_characters, movie_scenes);
                        name_reveal.clear();
        
                        // Skip any empty lines or comments until we find the consequence line
                        let mut consequence_line;
                        loop {
                            line_number += 1;
                            consequence_line = lines.next()
                                .ok_or_else(|| ggez::GameError::ResourceLoadError("Unexpected end of file".to_string()))?
                                .map_err(|e| ggez::GameError::ResourceLoadError(e.to_string()))?;
                            if !consequence_line.trim().is_empty() && !consequence_line.starts_with("//") {
                                break;
                            }
                        }
                        let consequence_parts: Vec<&str> = consequence_line.split_whitespace().collect();
                        validate_consequence_instruction(&consequence_parts).map_err(|error| {
                            ggez::GameError::CustomError(format!(
                                "{}:{}: {}",
                                file_path, line_number, error
                            ))
                        })?;
                        let consequences = parse_consequences(&consequence_parts, &player);
                        
                        choices_in_menu.push(ChoiceOption { 
                            choice_dialogue, 
                            response_dialogue, 
                            consequences,
                        });
                    }
                    
                    dialogues.push(Dialogue {
                        name: String::new(),
                        character_emotion: String::new(),
                        text: String::new(),
                        image_scale: 0.0,
                        image_offset_x: 0.0,
                        image_offset_y: 0.0,
                        choice_menu: Some(ChoiceMenu { choices: choices_in_menu }),
                        scene_image: None,
                        audio: None,
                        displayed_characters: None,
                        new_location: new_location.clone(),
                        new_building: new_building.clone(),
                        time,
                        movie_scene: None,
                        background: background.clone(),
                        name_change: None,
                        music_change: None,
                        props: props.clone(),
                        name_reveal: None,
                        label: None,
                        jumps: Vec::new(),
                    });
            } else if line.starts_with("$scene") {
                let dialogue = parse_scene_dialogue(&parts, line_ctx!());
                name_reveal.clear();
                dialogues.push(dialogue);
            } else if line.starts_with("$movie") {
                let dialogue = parse_movie_dialogue(&parts, line_ctx!(), movie_scenes);
                name_reveal.clear();
                dialogues.push(dialogue);
            } else if line.starts_with("$new_quest_item") {
                let quest_item = parse_new_quest_item(&parts);
                new_quest_items.push(quest_item);
            } else if line.starts_with("$change_name") {
                let dialogue = parse_scene_change_name(&parts, line_ctx!());
                name_reveal.clear();
                dialogues.push(dialogue);
            } else {
                // Normal dialogue
                let dialogue = parse_dialogue(&parts, line_ctx!(), &mut displayed_characters, movie_scenes);
                name_reveal.clear();
                dialogues.push(dialogue);
            }



            if dialogues.len() > 0 {
                let last_index = dialogues.len() - 1;
                // if props.is_some() {
                //     dialogues[last_index].props = props.clone();
                // }

                if music_change.is_some() {
                    dialogues[last_index].music_change = music_change;
                    music_change = None;
                }
            }


        }





        if let Some(player_rewards) = &player_rewards {
            if player_rewards.money + player.player_stats.money < 0 {
                dialogues = vec![];
                let no_money_dialogue = Dialogue {
                    name: String::new(),
                    character_emotion: String::new(),
                    text: format!("Return when you have ${}", player_rewards.money * -1),
                    image_scale: 1.0,
                    image_offset_x: 0.0,
                    image_offset_y: 0.0,
                    choice_menu: None,
                    scene_image: None,
                    audio: None,
                    displayed_characters: None,
                    new_location: None,
                    new_building: None,
                    time,
                    movie_scene: None,
                    background: None,
                    name_change: None,
                    music_change: None,
                    props: None,
                    name_reveal : None,
                    label: None,
                    jumps: Vec::new(),
                };
                dialogues.push(no_money_dialogue);
                new_quest_items = vec![];
                exit_lock = None;
                final_time = if player.time > 0 { Some(player.time - 1) } else { Some(3) };
                disabled_gateways = None;
                gateways_to_disable = None;
                player_item_rewards = None;
                new_quests = None;
                number_rewards = None;
                message_rewards = None;
                final_location = None;
            }
        }

        // A $label whose target line was parsed in the final iteration still needs attaching.
        if pending_label.is_some() && dialogues.len() > label_marker {
            dialogues[label_marker].label = pending_label.take();
        }

        Ok((DialogueSequence {
            dialogues: dialogues.clone(),
            initial_dialogues: dialogues,
            new_quest_items: new_quest_items,
            character_deactivations,
            exit_lock: exit_lock,
            new_quests: new_quests,
            number_rewards: number_rewards,
        }, final_time, player_rewards, disabled_gateways, gateways_to_disable, player_item_rewards, message_rewards, final_location, character_activations))
    }
}

impl DialogueState {

    pub fn new(ctx: &mut Context, player: &mut Player, saved_dialogue: Option<SavedDialogue>) -> GameResult<DialogueState> {
        // Get command line arguments

        let dev_mode = player.dev_mode;
        let quest_dialogue = check_active_quest(&player, &player.building, &player.location, &player.time);
        println!("building: {:?}, location: {:?}, time: {:?}", player.building, player.location, player.time);
        let mut play_quest_dialogue = false;
        let mut quest_character = String::new();
        if quest_dialogue.is_some() {
            player.active_quest_id = Some(quest_dialogue.as_ref().unwrap().quest_id);
            player.in_quest_story_progress = Some(quest_dialogue.as_ref().unwrap().quest_item_id);
            quest_character = quest_dialogue.as_ref().unwrap().quest_main_character.clone();
            play_quest_dialogue = true;
        }

        let mut quest_item_id = 0;

        // Load location specific dialogue sequence from file
        
        let mut dialogue_path = String::new();
        let mut movie_scenes: Vec<MoviePlaying> = Vec::new();

        let (dialogue_path, (mut initial_dialogue, final_time, player_rewards, disabled_gateways, gateways_to_disable, player_item_rewards, message_rewards, final_location, character_activations)) = 
        if saved_dialogue.is_some() {
            let saved = saved_dialogue.as_ref().unwrap();
            if saved.saved_quest_item_id.is_some() {
                quest_item_id = saved.saved_quest_item_id.unwrap();
                if player.active_quest_id.is_none() {
                    return Err(ggez::GameError::CustomError(
                        "saved quest dialogue is missing its active quest id".to_string(),
                    ));
                }
                player.in_quest_story_progress = Some(quest_item_id);   
                play_quest_dialogue = true;
                if saved.saved_quest_character.is_some() {
                    quest_character = saved.saved_quest_character.as_ref().unwrap().clone();
                }
            }
            dialogue_path = saved.dialogue_file_path.clone();
            println!("dialogue_path: {:?}", dialogue_path);
            (dialogue_path.clone(), DialogueSequence::from_file(&dialogue_path, &player, &mut movie_scenes)?)
        }
        
        else if play_quest_dialogue {
            quest_item_id = player.in_quest_story_progress.unwrap();
            dialogue_path = format!("resources/dialogues/quest/{}/{}/{}.txt", &quest_character, &player.active_quest_id.unwrap(), &quest_item_id);
            println!("dialogue_path: {:?}", dialogue_path);
            (dialogue_path.clone(), DialogueSequence::from_file(&dialogue_path, &player, &mut movie_scenes)?)
        } else {
            println!("active dialogue: {:?}", player.active_dialogue);

            // Safe progress lookup (no unwrap panic)
            quest_item_id = player
                .character_stats
                .characters
                .get(&player.active_dialogue)
                .map(|c| c.character_progress)
                .unwrap_or(0);

            let base_dir = format!(
                "resources/dialogues/location_dialogue/{}/{}/",
                player.location.to_lowercase(),
                player.active_dialogue.to_lowercase()
            );

            let progress_path = format!("{}{}.txt", base_dir, quest_item_id);
            let default_path: String = "resources/dialogues/default.txt".to_string();
            let zero_path = format!("{}0.txt", base_dir);

            // Prefer progress file, then default.txt, then 0.txt
            dialogue_path = if Path::new(&progress_path).exists() {
                progress_path
            } else if Path::new(&default_path).exists() {
                default_path
            } else if Path::new(&zero_path).exists() {
                zero_path
            } else {
                default_path
            };

            println!("dialogue_path: {:?}", dialogue_path);
            (dialogue_path.clone(), DialogueSequence::from_file(&dialogue_path, &player, &mut movie_scenes)?)
        };

        // REPLAY CHOICES: Reconstruct both the dialogue vector and the pending
        // consequences. A loaded game must behave exactly like an uninterrupted run.
        let resolved = match &saved_dialogue {
            Some(saved) => {
                let resolved = resolve_saved_dialogue(&mut initial_dialogue.dialogues, saved);
                if let Some(note) = &resolved.recovery_note {
                    println!("⚠️ {}", note);
                }
                resolved
            }
            None => ResolvedSave::default(),
        };
        let replayed_consequences = resolved.replayed_consequences;
        let resolved_choices_history = resolved.choices_history;

        if initial_dialogue.dialogues.is_empty() {
            return Err(ggez::GameError::CustomError(format!(
                "{} contains no dialogue instructions",
                dialogue_path
            )));
        }

        let current_dialogue_index = resolved
            .current_index
            .min(initial_dialogue.dialogues.len() - 1);

        let buttons = [
            ("Back", ButtonAction::Back),
            ("Save", ButtonAction::Save),
            ("Quick Save", ButtonAction::QuickSave),
            ("Load", ButtonAction::Load),
            ("Quick Load", ButtonAction::QuickLoad),
            ("Menu", ButtonAction::Menu),
            ("Skip", ButtonAction::Skip),
        ]
        .into_iter()
        .map(|(text, action)| Button {
            text: text.to_string(),
            rect: graphics::Rect::new(0.0, 0.0, 100.0, 40.0), // Position will be set in draw
            action,
            hovered: false,
        })
        .collect();



        


        let initial_background = if initial_dialogue.dialogues[current_dialogue_index].background.is_some() {
            initial_dialogue.dialogues[current_dialogue_index].background.clone()
        } else {
            None
        };

        let (updated_location, updated_building, updated_time) = (
            initial_dialogue.dialogues[current_dialogue_index].new_location.clone(),
            initial_dialogue.dialogues[current_dialogue_index].new_building.clone(),
            Some(initial_dialogue.dialogues[current_dialogue_index].time),
        );



        let music_change = initial_dialogue.dialogues[0].music_change.clone();
        let changing_name = initial_dialogue.dialogues[current_dialogue_index].name_change.is_some();

        let mut state = DialogueState {
            dialogue: Some(initial_dialogue.dialogues[current_dialogue_index].text.clone()),
            current_scene: 0,
            current_dialogue_sequence: Some(initial_dialogue),
            current_dialogue_index: current_dialogue_index,
            dialogue_file_path: dialogue_path,
            buttons,
            requested_state: None,
            dev_mode,
            current_audio: None,
            quest_character,
            play_quest_dialogue,
            alt_outfits: HashMap::new(),
            last_displayed_characters: None,
            last_displayed_characters_fading: None,
            quest_item_id,
            updated_location,
            updated_building,
            updated_time,
            final_location,
            movie_scenes: if movie_scenes.len() > 0 { Some(movie_scenes) } else { None },
            play_movie_scene: None,
            background: initial_background,
            final_time,
            player_rewards,
            disabled_gateways,
            gateways_to_disable,
            player_item_rewards,
            message_rewards,
            consequences_rewards: if replayed_consequences.is_empty() {
                None
            } else {
                Some(replayed_consequences)
            },
            choices_history: resolved_choices_history,
            changing_name,
            input_time: 0.0,
            display_input_cursor: false,
            stop_playing_movie: false,
            dirty: false,
            music_change,
            scene_fade: Some(0.8),
            dialogue_text_fade: None,
            selected_choice_index: None,
            character_activations,
            script_mtime: None,
            reload_check_timer: 0.0,
            script_error: None,
            menu_request: None,
        };
        // Preload initial images
        
        
        //state.preload_images(ctx, state.current_dialogue_index)?;
        

        // Play initial audio if present
        if let Some(dialogue_sequence) = &state.current_dialogue_sequence {
            let dialogue = &dialogue_sequence.dialogues[current_dialogue_index];
            if let Some(audio) = &dialogue.audio {
                let looped = audio.looped;
                match audio::Source::new(ctx, format!("{}", audio.audio_path)) {
                    Ok(mut audio) => {
                        audio.set_volume(1.0);
                        audio.set_repeat(looped);
                        audio.play(ctx)?;
                        state.current_audio = Some(audio);
                    },
                    Err(e) => println!("Failed to load initial audio {}: {}", audio.audio_path, e)
                }
            }

            if let Some(movie_scene_index) = dialogue.movie_scene {
                state.play_movie_scene = Some(movie_scene_index);
            }
            
        }

        Ok(state)
    }

    pub fn asset_paths_ahead(&self, instruction_count: usize) -> Vec<String> {
        let mut paths = std::collections::HashSet::new();
        let Some(sequence) = &self.current_dialogue_sequence else {
            return Vec::new();
        };
        for dialogue in sequence
            .dialogues
            .iter()
            .skip(self.current_dialogue_index)
            .take(instruction_count)
        {
            if let Some(scene) = &dialogue.scene_image {
                paths.insert(scene.clone());
            }
            if let Some(characters) = &dialogue.displayed_characters {
                paths.extend(characters.iter().map(|character| character.image_path.clone()));
            }
            if let Some(props) = &dialogue.props {
                paths.extend(props.iter().map(|prop| format!("/props/{}.webp", prop)));
            }
            if let Some(background) = &dialogue.background {
                paths.insert(format!("/backgrounds/{}.webp", background));
            }
        }
        paths.into_iter().collect()
    }



    fn update_current_dialogue(&mut self, ctx: &mut Context) -> GameResult {
        
        let mut should_save = false;
        
        // Skip image adjustments if we're editing text

            // First, check if we have a dialogue sequence and get the current values
            if let Some(dialogue_sequence) = &mut self.current_dialogue_sequence {
                let current_dialogue = &mut dialogue_sequence.dialogues[self.current_dialogue_index];
                
                // Handle image scaling with + and - keys
                if ctx.keyboard.is_key_pressed(KeyCode::W) {
                    current_dialogue.image_scale += 0.01;
                }
                if ctx.keyboard.is_key_pressed(KeyCode::S) {
                    current_dialogue.image_scale -= 0.01;
                }

                // Handle image position with arrow keys
                if ctx.keyboard.is_key_pressed(KeyCode::Left) {
                    current_dialogue.image_offset_x -= 10.0;
                }
                if ctx.keyboard.is_key_pressed(KeyCode::Right) {
                    current_dialogue.image_offset_x += 10.0;
                }
                if ctx.keyboard.is_key_pressed(KeyCode::Up) {
                    current_dialogue.image_offset_y -= 10.0;
                }
                if ctx.keyboard.is_key_pressed(KeyCode::Down) {
                    current_dialogue.image_offset_y += 10.0;
                }

                // Check if we should save
                if ctx.keyboard.is_key_pressed(KeyCode::S) {
                    should_save = true;
                }

            // Save changes if needed
            if should_save {
                println!("image scale: {:?}", current_dialogue.image_scale);
                println!("image offset x: {:?}", current_dialogue.image_offset_x);
                println!("image offset y: {:?}", current_dialogue.image_offset_y);


            }
        }
        
        Ok(())
    }

    // Update go_back_dialogue method similarly
    fn go_back_dialogue(&mut self, ctx: &mut Context, player: &mut Player) -> GameResult {
        self.play_movie_scene = None;
        if let Some(dialogue_sequence) = &mut self.current_dialogue_sequence {

            if let Some(&(last_choice_idx, last_option_idx)) = self.choices_history.last() {
                if self.current_dialogue_index == last_choice_idx {
                    // Undo the choice
                    self.choices_history.pop();

                    // Rebuild dialogues from initial state + remaining history
                    let mut current_dialogues = dialogue_sequence.initial_dialogues.clone();
                    for &(choice_idx, option_idx) in &self.choices_history {
                        splice_choice(&mut current_dialogues, choice_idx, option_idx);
                    }
                    dialogue_sequence.dialogues = current_dialogues;

                    // Roll back the undone choice's queued stat consequences. They were appended
                    // in selection order, so the undone (most recent) choice's entries sit at the
                    // end of the pending list.
                    let undone_consequences = dialogue_sequence.dialogues
                        .get(self.current_dialogue_index)
                        .and_then(|d| d.choice_menu.as_ref())
                        .and_then(|menu| menu.choices.get(last_option_idx))
                        .map(|option| option.consequences.len())
                        .unwrap_or(0);
                    if undone_consequences > 0 {
                        if let Some(pending) = &mut self.consequences_rewards {
                            let keep = pending.len().saturating_sub(undone_consequences);
                            pending.truncate(keep);
                            if pending.is_empty() {
                                self.consequences_rewards = None;
                            }
                        }
                    }

                    // Refresh current dialogue state to show the menu again
                    let current_dialogue = &dialogue_sequence.dialogues[self.current_dialogue_index];
                    self.dialogue = Some(current_dialogue.text.clone());
                    self.selected_choice_index = None;

                    // Restore background if needed
                    if current_dialogue.background.is_some() {
                        self.background = Some(current_dialogue.background.clone().unwrap());
                    }

                    return Ok(());
                }
            }


            if self.current_dialogue_index > 0 {
                self.current_dialogue_index -= 1;

                let current_dialogue = &dialogue_sequence.dialogues[self.current_dialogue_index];


                if current_dialogue.music_change.is_some() {
                    self.music_change = current_dialogue.music_change.clone();
                } else {
                    self.music_change = None;
                }

                self.changing_name = current_dialogue.name_change.is_some();


                self.dialogue = Some(current_dialogue.text.clone());

                if current_dialogue.background.is_some() {
                    self.background = Some(current_dialogue.background.clone().unwrap());
                } else {
                    self.background = None;
                }

                if current_dialogue.movie_scene.is_some() {
                    self.play_movie_scene = current_dialogue.movie_scene;
                    self.stop_playing_movie = false;
                } else {
                    self.stop_playing_movie = true;
                }
                
                if let Some(new_location) = &current_dialogue.new_location {
                    self.updated_location = Some(new_location.clone());
                }
                if let Some(new_building) = &current_dialogue.new_building {
                    self.updated_building = Some(new_building.clone());
                }
                self.updated_time = Some(current_dialogue.time);
                player.time = current_dialogue.time;

            // Play audio if present
            if let Some(audio) = &current_dialogue.audio {
                let looped = audio.looped;
                println!("playing audio: {:?}", audio.audio_path);
                // Stop previous audio if it exists
                if let Some(current_audio) = &mut self.current_audio {
                    current_audio.stop(ctx)?;
                }
                
                match audio::Source::new(ctx, format!("{}", audio.audio_path)) {
                    Ok(mut audio) => {
                        audio.set_volume(1.0);
                        audio.set_repeat(looped);
                        audio.play(ctx)?;
                        self.current_audio = Some(audio);
                    },
                    Err(e) => println!("Failed to load audio {}: {}", audio.audio_path, e)
                    }
                }




            }
        }
        Ok(())
    }

    

    pub fn advance_dialogue(&mut self, ctx: &mut Context, player: &mut Player) -> GameResult {
        self.play_movie_scene = None;
        if let Some(dialogue_sequence) = &self.current_dialogue_sequence {
            self.last_displayed_characters = self.current_dialogue_sequence.as_ref().unwrap().dialogues[self.current_dialogue_index].displayed_characters.clone();
            self.last_displayed_characters_fading = Some(0.0);

            if let Some(new_name) = &self.current_dialogue_sequence.as_ref().unwrap().dialogues[self.current_dialogue_index].name_change {
                println!("changing name to: {:?}", new_name);
                alter_player_names(player, new_name, &self.current_dialogue_sequence.as_ref().unwrap().dialogues[self.current_dialogue_index].name);
            }





            let number_rewards = dialogue_sequence.number_rewards.clone();
            // Flow control: a passing $jump/$if on the line we're leaving redirects the advance.
            if let Some(target) = evaluate_jumps(&dialogue_sequence.dialogues, self.current_dialogue_index, player) {
                self.current_dialogue_index = target;
            } else {
                self.current_dialogue_index += 1;
            }
            if self.current_dialogue_index >= dialogue_sequence.dialogues.len() {

                
                if let Some(exit_lock) = dialogue_sequence.exit_lock {
                    player.exit_lock = exit_lock;
                }

                let new_quest_items = dialogue_sequence.new_quest_items.clone();
                let new_quests = dialogue_sequence.new_quests.clone();
                let character_deactivations = dialogue_sequence.character_deactivations.clone();
                self.current_dialogue_sequence = None;
                self.dialogue = None;
                self.current_dialogue_index = 0;


                


                if self.play_quest_dialogue {
                    let quest_id = if &player.active_dialogue == "main" {
                        player.main_story_progress
                    } else {
                        player.active_quest_id.unwrap()
                    };

                    increase_progress(player, self.quest_character.clone(), quest_id, self.quest_item_id);
                    player.active_quest_id = None;
                    player.in_quest_story_progress = None;

                    if new_quest_items.len() > 0 {
                        for quest_item in new_quest_items.iter() {
                            player.all_quests = add_quest_item_to_quest(&player.all_quests, quest_item.clone(), &self.quest_character, &quest_id);
                            println!("new quest item: {:?}", quest_item);
                        }
                    }

                    if let Some(new_quests) = &new_quests {
                        for quest in new_quests {
                            add_quest_to_quests(&mut player.all_quests, quest.clone());
                        }
                    }
                }

                self.requested_state = Some(GameStateType::World);
                player.in_dialogue = false;


                if let Some(rewards) = &self.player_rewards {
                    add_player_stats(&mut player.player_stats, &rewards);
                }

                if let Some(disabled_gateways) = &self.disabled_gateways {
                    for disabled_gateway in disabled_gateways {
                        add_disabled_gateway(player, disabled_gateway.clone());
                    }
                }

                if let Some(gateways_to_disable) = &self.gateways_to_disable {
                    for gateway_to_disable in gateways_to_disable {
                        remove_disabled_gateway(player, &gateway_to_disable.building, &gateway_to_disable.location, &gateway_to_disable.gateway);
                    }
                }

                if let Some(player_item_rewards) = &self.player_item_rewards {
                    add_player_items(&mut player.inventory, &player_item_rewards);
                }

                if let Some(message_rewards) = &self.message_rewards {
                    for message in message_rewards {
                        receive_message(&mut player.phone_state.messages, message.sender.clone(), message.message.clone(), message.image.clone(), None, None, None, None);
                    }
                }

                if let Some(consequences_rewards) = &self.consequences_rewards {
                    apply_consequences(&mut player.character_stats, consequences_rewards.clone());
                }
            
                if number_rewards.is_some() {
                    for number in number_rewards.unwrap() {
                        set_number_true(&number, &mut player.character_stats);
                    }
                }

                if let Some(final_location) = &self.final_location {
                    player.building = final_location.0.clone();
                    player.location = final_location.1.clone();
                }

                if self.final_time.is_some() {
                    println!("setting final time to: {:?}", self.final_time);
                    player.time = self.final_time.take().unwrap();
                }

                if !self.character_activations.is_empty() {
                    player.concat_character_activations(self.character_activations.clone());
                }

                if !character_deactivations.is_empty() {
                    player.character_activations.retain(|_, activation| {
                        !character_deactivations
                            .iter()
                            .any(|name| activation.character.eq_ignore_ascii_case(name))
                    });
                }
  



            } else {
                let current_dialogue = &dialogue_sequence.dialogues[self.current_dialogue_index];

                if let Some(names) = &current_dialogue.name_reveal {
                    for name in names {
                        player.known_characters.insert(name.clone().to_lowercase());
                    }
                }

                if self.current_dialogue_index + 1 < dialogue_sequence.dialogues.len() {

                    if current_dialogue.name == "nar" || self.current_dialogue_sequence.as_ref().unwrap().dialogues[self.current_dialogue_index - 1].name == "nar" {
                        self.dialogue_text_fade = Some(0.0);
                    } else {
                        self.dialogue_text_fade = None;
                    }


                    if current_dialogue.scene_image.is_some() || self.current_dialogue_sequence.as_ref().unwrap().dialogues[self.current_dialogue_index - 1].scene_image.is_some() {
                        
                        if &current_dialogue.scene_image == &self.current_dialogue_sequence.as_ref().unwrap().dialogues[self.current_dialogue_index - 1].scene_image {
                            self.scene_fade = None;
                        } else {
                            self.scene_fade = Some(0.0);
                        }
                    } else {
                        self.scene_fade = None;
                    }
                }

                if current_dialogue.music_change.is_some() {
                    self.music_change = current_dialogue.music_change.clone();
                } else {
                    self.music_change = None;
                }

                if current_dialogue.background.is_some() {
                    self.background = Some(current_dialogue.background.clone().unwrap());
                    println!("background: {:?}", self.background);
                } else {
                    self.background = None;
                }

                if self.scene_fade.is_none() {
                    let prev_dialogue = &self.current_dialogue_sequence.as_ref().unwrap().dialogues[self.current_dialogue_index - 1];
                    
                    if current_dialogue.movie_scene.is_some() || prev_dialogue.movie_scene.is_some() {
                        let mut same_movie = false;

                        // Only compare if both have a movie scene
                        if let (Some(curr_idx), Some(prev_idx)) = (current_dialogue.movie_scene, prev_dialogue.movie_scene) {
                            // Safely access the movie scenes vector
                            if let Some(scenes) = &self.movie_scenes {
                                if scenes[curr_idx].movie_paths == scenes[prev_idx].movie_paths {
                                    same_movie = true;
                                }
                            }
                        }

                        if same_movie {
                            self.scene_fade = None;
                        } else {
                            self.scene_fade = Some(0.0);
                        }
                    }
                }

                if current_dialogue.movie_scene.is_some() {
                    // if self.scene_fade.is_none() {
                    //     if self.play_movie_scene != current_dialogue.movie_scene {
                    //         self.scene_fade = Some(0.0);
                    //     }
                    // }

                    self.play_movie_scene = current_dialogue.movie_scene;
                    self.stop_playing_movie = false;
                } else {
                    self.stop_playing_movie = true;
                }

                self.dialogue = Some(current_dialogue.text.clone());

                if let Some(new_location) = &current_dialogue.new_location {
                    self.updated_location = Some(new_location.clone());
                    println!("updated_location: {:?}", self.updated_location);
                }
                if let Some(new_building) = &current_dialogue.new_building {
                    self.updated_building = Some(new_building.clone());
                }
                self.updated_time = Some(current_dialogue.time);
                player.time = current_dialogue.time;

                
                self.changing_name = current_dialogue.name_change.is_some();


            // Play audio if present
            if let Some(audio) = &current_dialogue.audio {
                let looped = audio.looped;
                println!("playing audio: {:?}", audio.audio_path);
                // Stop previous audio if it exists
                if let Some(current_audio) = &mut self.current_audio {
                    current_audio.stop(ctx)?;
                }
                
                match audio::Source::new(ctx, format!("{}", audio.audio_path)) {
                    Ok(mut audio) => {
                        audio.set_volume(1.0);
                        audio.set_repeat(looped);
                        audio.play(ctx)?;
                        self.current_audio = Some(audio);
                    },
                    Err(e) => println!("Failed to load audio {}: {}", audio.audio_path, e)
                }
            }




            }
        }

        Ok(())
    }


    // Dev-mode hot reload: when the script file on disk changes, re-parse it and splice the
    // recorded choice history back in so the writer lands on the same line they were viewing.
    // Parse errors are stored in script_error (drawn on screen) instead of crashing.
    // Reward/consequence metadata from the re-parse is deliberately discarded — reloading a
    // script mid-scene must not grant items or stats again.
    fn check_script_hot_reload(&mut self, ctx: &mut Context, player: &Player) {
        self.reload_check_timer += ctx.time.delta().as_secs_f32();
        if self.reload_check_timer < 0.5 {
            return;
        }
        self.reload_check_timer = 0.0;

        let mtime = match std::fs::metadata(&self.dialogue_file_path).and_then(|m| m.modified()) {
            Ok(mtime) => mtime,
            Err(_) => return,
        };
        match self.script_mtime {
            None => {
                // First check: just record the baseline.
                self.script_mtime = Some(mtime);
                return;
            }
            Some(seen) if seen == mtime => return,
            _ => {}
        }
        self.script_mtime = Some(mtime);

        let mut movie_scenes: Vec<MoviePlaying> = Vec::new();
        match DialogueSequence::from_file(&self.dialogue_file_path, player, &mut movie_scenes) {
            Ok((mut sequence, ..)) => {
                // Replay recorded choices into the fresh parse (same splice as DialogueState::new).
                for &(choice_idx, option_idx) in &self.choices_history {
                    splice_choice(&mut sequence.dialogues, choice_idx, option_idx);
                }

                self.current_dialogue_index =
                    self.current_dialogue_index.min(sequence.dialogues.len().saturating_sub(1));
                self.movie_scenes = if movie_scenes.is_empty() { None } else { Some(movie_scenes) };
                self.current_dialogue_sequence = Some(sequence);
                self.script_error = None;
                self.dirty = true;
                println!("🔁 hot-reloaded dialogue script: {}", self.dialogue_file_path);
            }
            Err(err) => {
                self.script_error = Some(format!("{}: {}", self.dialogue_file_path, err));
                self.dirty = true;
                println!("❌ script reload failed: {}", err);
            }
        }
    }

    // The choice index under a screen point, using the same rects the choices are drawn with
    // (draw_selected... in draw). Coordinate-based so real and synthesized clicks agree.
    fn choice_index_at(&self, ctx: &Context, x: f32, y: f32) -> Option<usize> {
        let window_size = ctx.gfx.window().inner_size();
        let (viewport_width, viewport_height, offset_x, offset_y) =
            self.get_scaled_dimensions(window_size.width as f32, window_size.height as f32);
        let sequence = self.current_dialogue_sequence.as_ref()?;
        let current_dialogue = sequence.dialogues.get(self.current_dialogue_index)?;
        let choice_menu = current_dialogue.choice_menu.as_ref()?;

        let choice_height = viewport_height * 0.08;
        let spacing = viewport_height * 0.02;
        let total_height = choice_menu.choices.len() as f32 * (choice_height + spacing);
        let start_y = offset_y + (viewport_height - total_height) / 2.0;
        for (i, _) in choice_menu.choices.iter().enumerate() {
            let choice_y = start_y + i as f32 * (choice_height + spacing);
            let rect = graphics::Rect::new(
                offset_x + 0.05 * viewport_width,
                choice_y,
                viewport_width - 0.1 * viewport_width,
                choice_height,
            );
            if rect.contains([x, y]) {
                return Some(i);
            }
        }
        None
    }

    pub fn skip_to_last_dialogue(&mut self, player: &mut Player) {
        let skip_settings = crate::settings::settings();
        let mut steps = 0;
        while self.current_dialogue_index < self.current_dialogue_sequence.as_ref().unwrap().dialogues.len() - 1 {
            let current_dialogue = &self.current_dialogue_sequence.as_ref().unwrap().dialogues[self.current_dialogue_index];

            // Configurable stops: at the next choice menu (instead of picking randomly), and/or
            // at the next line that starts a movie scene. steps > 0 so skipping while already
            // standing on a movie line still moves past it.
            if skip_settings.skip_stops_at_choices && current_dialogue.choice_menu.is_some() {
                return;
            }
            if skip_settings.skip_stops_at_movies && steps > 0 && current_dialogue.movie_scene.is_some() {
                return;
            }
            steps += 1;

            if let Some(names) = &current_dialogue.name_reveal {
                for name in names {
                    player.known_characters.insert(name.clone().to_lowercase());
                }
            }

            if let Some(new_location) = &current_dialogue.new_location {
                self.updated_location = Some(new_location.clone());
            }
            if let Some(new_building) = &current_dialogue.new_building {
                self.updated_building = Some(new_building.clone());
            }
            self.updated_time = Some(current_dialogue.time);
            player.time = current_dialogue.time;

            if let Some(choice_dialogue) = &current_dialogue.choice_menu {
                let choice_index = rand::thread_rng().gen_range(0..choice_dialogue.choices.len());

                let choice = choice_dialogue.choices[choice_index].clone();
                self.choices_history.push((self.current_dialogue_index, choice_index));
                for consequence in choice.consequences {
                    if self.consequences_rewards.is_none() {
                        self.consequences_rewards = Some(Vec::new());
                    }
                    self.consequences_rewards.as_mut().unwrap().push(consequence);
                }
            }


            if current_dialogue.name_change.is_some() {
                self.changing_name = true;
                return;
            }

            // Honor flow-control jumps while skipping; the step cap guards against a backwards
            // jump making skip loop forever.
            if steps > 10_000 {
                println!("script warning: skip aborted after 10000 steps (jump loop?)");
                return;
            }
            if let Some(target) = evaluate_jumps(
                &self.current_dialogue_sequence.as_ref().unwrap().dialogues,
                self.current_dialogue_index,
                player,
            ) {
                self.current_dialogue_index = target;
            } else {
                self.current_dialogue_index += 1;
            }
        }


        self.current_dialogue_index = self.current_dialogue_sequence.as_ref().unwrap().dialogues.len() - 1;
    }

    // Snapshot of the running dialogue for a save file. Raw indices are kept for the fast path
    // (unchanged script); label anchors are computed for recovery after script edits. The anchor
    // for choice k is computed in the coordinates the replay loop will have when it reaches
    // choice k, by re-running the same splices over the pristine parse.
    pub fn to_saved_dialogue(&self) -> SavedDialogue {
        let choice_anchors = self
            .current_dialogue_sequence
            .as_ref()
            .map(|sequence| build_save_anchors(&sequence.initial_dialogues, &self.choices_history))
            .unwrap_or_default();
        let (anchor_label, anchor_offset) = self
            .current_dialogue_sequence
            .as_ref()
            .map(|sequence| nearest_label_at_or_before(&sequence.dialogues, self.current_dialogue_index))
            .unwrap_or((None, self.current_dialogue_index));

        SavedDialogue {
            current_dialogue_index: self.current_dialogue_index,
            choices_history: self.choices_history.clone(),
            dialogue_file_path: self.dialogue_file_path.clone(),
            saved_quest_item_id: self.play_quest_dialogue.then_some(self.quest_item_id),
            saved_quest_character: self.play_quest_dialogue.then_some(self.quest_character.clone()),
            script_hash: script_file_hash(&self.dialogue_file_path),
            anchor_label,
            anchor_offset,
            choice_anchors,
        }
    }

    pub fn take_menu_request(&mut self) -> Option<DialogueMenuRequest> {
        self.menu_request.take()
    }

    // (current instruction, total instructions, on a choice menu) — for the dev API state label.
    pub fn position_summary(&self) -> (usize, usize, bool) {
        match &self.current_dialogue_sequence {
            Some(sequence) => (
                self.current_dialogue_index,
                sequence.dialogues.len(),
                sequence
                    .dialogues
                    .get(self.current_dialogue_index)
                    .map_or(false, |d| d.choice_menu.is_some()),
            ),
            None => (0, 0, false),
        }
    }
}




impl GameState for DialogueState {
    fn update(&mut self, ctx: &mut Context, player: &mut Player) -> GameResult {
        self.dirty = false;
        
        if self.changing_name {
            self.input_time += ctx.time.delta().as_secs_f32();
            if self.input_time > 1.0 {
                self.input_time = 0.0;
            } 
            
        } else {
            self.input_time = 0.0;
        }

        
        if self.changing_name && self.input_time < 0.5 && !self.display_input_cursor {
            self.display_input_cursor = true;
            self.dirty = true;
        } else if self.changing_name && self.display_input_cursor {
            self.display_input_cursor = false;
            self.dirty = true;
        }
        


        
        if self.dev_mode || player.dev_mode || player.dialogue_dev_mode {
            self.check_script_hot_reload(ctx, player);
        }

        if  self.dev_mode {
            self.update_current_dialogue(ctx)?;
        }

        // Process UI change request - reset location/building flags after they've been used
        if self.updated_location.is_some() || self.updated_building.is_some() {
            // The request_ui_change method will be called after this update
            // We'll reset these values in the next frame
            self.updated_location = None;
            self.updated_building = None;
        }
        




        if self.last_displayed_characters_fading.is_some() {
            if self.last_displayed_characters_fading.unwrap() < 1.0 {
                self.last_displayed_characters_fading = Some(self.last_displayed_characters_fading.unwrap() + 2.0 * ctx.time.delta().as_secs_f32());
                self.dirty = true;
            } else {
                self.last_displayed_characters_fading = None;
            }
        }

        if let Some(fade) = self.scene_fade {
            self.scene_fade = Some(fade + ctx.time.delta().as_secs_f32());
            // println!("scene_fade: {:?} with last alpha: {:?}", self.scene_fade, 255.0 * (1.0 - fade.abs().powi(10)));
            
            if self.scene_fade.unwrap() >= 2.0 {
                self.scene_fade = None;
            }
            self.dirty = true;
        }

        if let Some(fade) = self.dialogue_text_fade {
            self.dialogue_text_fade = Some(fade + ctx.time.delta().as_secs_f32());
            // println!("scene_fade: {:?} with last alpha: {:?}", self.scene_fade, 255.0 * (1.0 - fade.abs().powi(10)));
            
            if self.dialogue_text_fade.unwrap() >= 2.0 {
                self.dialogue_text_fade = None;
            }
            self.dirty = true;
        }


        
        Ok(())
    }

    fn draw(&mut self, ctx: &mut Context, canvas: &mut graphics::Canvas, image_cache: &mut ImageCache, player: &mut Player, shaders: &Shaders) -> GameResult {
                // Get window size
        let window_size = ctx.gfx.window().inner_size();
        let window_width = window_size.width as f32;
        let window_height = window_size.height as f32;
        
        // Calculate viewport dimensions and offsets
        let (viewport_width, viewport_height, offset_x, offset_y) = 
            self.get_scaled_dimensions(window_width, window_height);





        if let Some(background) = &self.background {
            println!("Attempting to draw background: {}", background);
            match check_image_cache(image_cache, ctx, &format!("/backgrounds/{}.webp", background)) {
                Ok(img) => {
                    println!("Successfully loaded background image");
                    let scale_background = viewport_width / img.width() as f32;
                canvas.draw(img, DrawParam::default().scale([scale_background, scale_background]).dest([offset_x, offset_y]));

                },
                Err(e) => {
                    println!("Failed to load background image {}: {}", &format!("/backgrounds/{}.webp", background), e);
                    return Ok(())
                }
            }
            
        }



        let scale_x = viewport_width / BACKGROUND_WIDTH as f32;
        let scale_y = viewport_height / BACKGROUND_HEIGHT as f32;


        canvas.set_shader(&shaders.erosion_shader);
        // draw_displayed_characters(ctx, canvas, self, image_cache, viewport_width, viewport_height, offset_x, offset_y);
        canvas.set_default_shader();

        
        // Draw dialogue box (adjust position based on viewport)
        if let Some(dialogue_sequence) = &self.current_dialogue_sequence {
            let current_dialogue = 
                if self.scene_fade.is_some() && self.scene_fade.unwrap() < 1.0 && self.current_dialogue_index > 0 || self.dialogue_text_fade.is_some() && self.dialogue_text_fade.unwrap() < 1.0 && self.current_dialogue_index > 0 {
                    &dialogue_sequence.dialogues[self.current_dialogue_index - 1]

                } else {
                    &dialogue_sequence.dialogues[self.current_dialogue_index]
                };

                if let Some(props) = &current_dialogue.props {
                    for prop in props {

                        match check_image_cache(image_cache, ctx, &format!("/props/{}.webp", prop)) {
                            Ok(img) => {
                                println!("Successfully loaded prop image for : {}", prop);
                                let prop_scale = viewport_height / img.height() as f32;
                                canvas.draw(img, DrawParam::default()
                                .scale([prop_scale, prop_scale])
                                .dest([offset_x, offset_y]));
                            },
                            Err(e) => {
                                println!("Failed to load prop image {}: {}", &format!("/props/{}.webp", prop), e);
                                return Ok(())
                            }
                        }

                    }
                }

                draw_displayed_characters(
                    ctx, 
                    canvas,
                    shaders, 
                    current_dialogue, 
                    self.last_displayed_characters_fading,
                    &self.last_displayed_characters,
                    image_cache, 
                    viewport_width, 
                    viewport_height, 
                    offset_x, 
                    offset_y
                );

            if let Some(scene_image_path) = &current_dialogue.scene_image {
                // Try to get from preloaded images first
              //  println!("scene_image_path drawing: {:?}", scene_image_path);


                //  let scene_image = check_image_cache(image_cache, ctx, scene_image_path)?;
                match check_image_cache(image_cache, ctx, scene_image_path) {
                    Ok(scene_image) => {        

                    let scene_scale_x = viewport_width / scene_image.width() as f32;
                    let scene_scale_y = viewport_height / scene_image.height() as f32;

                    canvas.draw(scene_image, DrawParam::default()
                        .scale([scene_scale_x, scene_scale_y])
                        .dest([offset_x, offset_y]));

                    },
                    Err(e) => {
                        println!("Failed to load scene image {}: {}", scene_image_path, e);
                    }
                }
                 //  println!("draw_scene_image in dialogue.rs: {:?}", self.draw_scene_image);
                
            }


            // Get character color
            let color = check_color(&current_dialogue.name, &player.character_stats);
            let character_color = graphics::Color::from_rgba(
                color[0] as u8,
                color[1] as u8,
                color[2] as u8,
                crate::settings::developer_config().dialogue.name_color_alpha,
            );

            // A non-choice line advances on a click anywhere; expose that as a full-viewport owner
            // (registered before the buttons, which draw on top and so win the hit-test).
            if current_dialogue.choice_menu.is_none() {
                crate::interaction::register(
                    "dialogue:advance",
                    graphics::Rect::new(offset_x, offset_y, viewport_width, viewport_height),
                );
            }

            // Check if we have a choice menu
            if let Some(choice_menu) = &current_dialogue.choice_menu {
                // Draw choice options instead of normal dialogue
                let choices = &choice_menu.choices;
                
                // Scale dimensions based on viewport
                let choice_height = viewport_height * 0.08;
                let spacing = viewport_height * 0.02;
                let total_height = choices.len() as f32 * (choice_height + spacing);
                let start_y = offset_y + (viewport_height - total_height) / 2.0;
                let font_size = viewport_height * 0.04;

                for (i, choice) in choices.iter().enumerate() {
                    let choice_y = start_y + i as f32 * (choice_height + spacing);
                    let rect = graphics::Rect::new(
                        offset_x + 0.05 * viewport_width,
                        choice_y,
                        viewport_width - 0.1 * viewport_width,
                        choice_height
                    );
                    crate::interaction::register(format!("dialogue:choice_{}", i), rect);

                    let is_hovered = self.selected_choice_index == Some(i);

                    // Draw choice background
                    let fill_color = if is_hovered {
                        graphics::Color::from_rgba(0, 0, 0, 240)
                    } else {
                        graphics::Color::from_rgba(0, 0, 0, 200)
                    };

                    let choice_box = graphics::Mesh::new_rounded_rectangle(
                        ctx,
                        graphics::DrawMode::fill(),
                        rect,
                        10.0,
                        fill_color,
                    )?;
                    canvas.draw(&choice_box, DrawParam::default());

                    // Draw stroke
                    let stroke_box = graphics::Mesh::new_rounded_rectangle(
                        ctx,
                        graphics::DrawMode::stroke(2.0),
                        rect,
                        10.0,
                        graphics::Color::WHITE,
                    )?;
                    canvas.draw(&stroke_box, DrawParam::default());

                    // Draw choice text with truncation
                    let max_text_width = rect.w - (viewport_width * 0.05); // Padding
                    let full_text = &choice.choice_dialogue.text;
                    let mut display_text = full_text.clone();
                    
                    let mut text = graphics::Text::new(graphics::TextFragment::new(&display_text).scale(font_size).font("acme-regular"));
                    
                    if text.dimensions(ctx).unwrap().w > max_text_width {
                         while !display_text.is_empty() {
                            display_text.pop();
                            let candidate = format!("{}...", display_text);
                            text = graphics::Text::new(graphics::TextFragment::new(&candidate).scale(font_size).font("acme-regular"));
                            if text.dimensions(ctx).unwrap().w <= max_text_width {
                                break;
                            }
                        }
                    }

                    // Center text vertically
                    let text_height = text.dimensions(ctx).unwrap().h;
                    let text_y = choice_y + (choice_height - text_height) / 2.0;

                    canvas.draw(&text, DrawParam::default()
                        .dest([rect.x + viewport_width * 0.025, text_y]));
                }
            } else if current_dialogue.text != "" {
                
                let developer_config = crate::settings::developer_config();
                let dialogue_config = &developer_config.dialogue;

                // Calculate dialogue box dimensions
                let dialogue_height =
                    viewport_height * dialogue_config.dialogue_height_ratio;
                let dialogue_y = offset_y + viewport_height - dialogue_height;

                let dialogue_x =
                    dialogue_config.logical_x_offset * scale_x + offset_x;

                // Padding as a percentage of dialogue box height
                let name_padding_left =
                    viewport_width * dialogue_config.name_padding_left_ratio;
                let text_padding_left =
                    viewport_width * dialogue_config.text_padding_left_ratio;
                let use_dialogue_box_images = developer_config.use_dialogue_box_images;
                // Image boxes include a name plaque above the body of the old rectangle.
                let padding_top_name = if use_dialogue_box_images {
                    dialogue_height * dialogue_config.image_name_top_offset_ratio
                } else {
                    dialogue_height * dialogue_config.drawn_name_top_offset_ratio
                };
                let padding_top_text =
                    dialogue_height * dialogue_config.text_top_offset_ratio;

                if use_dialogue_box_images {
                    let box_type = CHARACTER_HEIGHTS.dialogue_box(&current_dialogue.name);
                    let normalized_path = format!("/dialogue_boxes/{}.png", box_type);
                    // The original male asset is currently named " boy.png". Keep that asset
                    // usable while also preferring the normalized filename when it is available.
                    let path = if box_type == "boy"
                        && !Path::new("resources/dialogue_boxes/boy.png").exists()
                    {
                        "/dialogue_boxes/ boy.png"
                    } else {
                        normalized_path.as_str()
                    };
                    let image = image_cache.try_get_or_load(ctx, path);

                    if let Some(image) = image {
                        canvas.draw(
                            image,
                            DrawParam::default()
                                .dest([
                                    offset_x
                                        + viewport_width
                                            * dialogue_config.image_x_offset_ratio,
                                    offset_y
                                        + viewport_height
                                            * dialogue_config.image_y_offset_ratio,
                                ])
                                .scale([
                                    viewport_width * dialogue_config.image_width_ratio
                                        / image.width() as f32,
                                    viewport_height * dialogue_config.image_height_ratio
                                        / image.height() as f32,
                                ]),
                        );
                    } else {
                        eprintln!("missing dialogue box image '{}'; using drawn rectangle", path);
                        draw_dialogue_rect(
                            ctx,
                            canvas,
                            dialogue_y,
                            window_width,
                            window_height,
                            offset_x,
                            offset_y,
                            dialogue_config,
                        )?;
                    }
                } else {
                    draw_dialogue_rect(
                        ctx,
                        canvas,
                        dialogue_y,
                        window_width,
                        window_height,
                        offset_x,
                        offset_y,
                        dialogue_config,
                    )?;
                }



                // Calculate font sizes based on viewport height
                let name_font_size =
                    viewport_height * dialogue_config.name_font_size_ratio;
                let text_font_size =
                    viewport_height * dialogue_config.text_font_size_ratio;


                // Format name
                let mut displayed_name: String = 
                if !self.changing_name { 
                    if player.known_characters.contains(&current_dialogue.name.to_lowercase()) || current_dialogue.name == "mc" || current_dialogue.name == "mc_thoughts" {

                        replace_displayed_name(&current_dialogue.name, &player) 
                    } else {
                        "?".to_string()
                    }
                
                } else { 
                    current_dialogue.name.to_string() 
                };

                if self.display_input_cursor && self.changing_name {
                    if self.scene_fade.is_none() || self.scene_fade.is_some() && self.scene_fade.unwrap() >= 1.0 {
                        displayed_name.push('|');
                    }
                }


                
                // Draw black stroke for name (offset in 4 directions)
                // Scale stroke size with font size
                let stroke_size =
                    name_font_size * dialogue_config.name_stroke_size_ratio;
                let stroke_offsets = [
                    (stroke_size, 0.0),
                    (-stroke_size, 0.0), 
                    (0.0, stroke_size),
                    (0.0, -stroke_size),
                    (stroke_size, stroke_size),
                    (-stroke_size, stroke_size),
                    (stroke_size, -stroke_size), 
                    (-stroke_size, -stroke_size)
                ];
                
                let mut center_text = true;

                if displayed_name != "nar" && displayed_name != "mc_thoughts" {
                    center_text = false;
                    // Draw character name with stroke
                    let name_text = graphics::Text::new(
                        graphics::TextFragment::new(&displayed_name)
                            .scale(name_font_size)
                            .font(dialogue_config.name_font.as_str())
                    );

                    // Draw name stroke and name
                    for (dx, dy) in stroke_offsets.iter() {
                        canvas.draw(&name_text, DrawParam::default()
                            .dest([
                                dialogue_x + name_padding_left + dx,
                                dialogue_y + padding_top_name + dy,
                            ])
                            .color(graphics::Color::new(
                                0.0,
                                0.0,
                                0.0,
                                dialogue_config.name_stroke_alpha,
                            )));
                    }
                    canvas.draw(&name_text, DrawParam::default()
                        .dest([
                            dialogue_x + name_padding_left,
                            dialogue_y + padding_top_name,
                        ])
                        .color(character_color));
                }

                let (display_text, font) = if displayed_name != "mc_thoughts" {
                    (
                        replace_text_placeholders(&current_dialogue.text, &player),
                        dialogue_config.text_font.as_str(),
                    )
                } else {
                    (
                        format!("~{}~", replace_text_placeholders(&current_dialogue.text, &player)),
                        dialogue_config.thought_font.as_str(),
                    )
                };
            
                // Define the max width for dialogue text (adjust based on your dialogue box size)
                let max_text_width =
                    viewport_width * dialogue_config.text_max_width_ratio;
                
                // Create text with appropriate wrapping
                let mut text = graphics::Text::new(
                    graphics::TextFragment::new(display_text)
                        .scale(text_font_size)
                        .font(font)
                );
                let text = text.set_bounds([max_text_width, f32::INFINITY])
                    .set_layout(graphics::TextLayout::top_left());
                
                
                
                // Draw black stroke for dialogue text (smaller offset)
                let stroke_size =
                    text_font_size * dialogue_config.text_stroke_size_ratio;
                let dialogue_stroke_offsets = [
                    (stroke_size, 0.0),
                    (-stroke_size, 0.0), 
                    (0.0, stroke_size),
                    (0.0, -stroke_size),
                    (stroke_size, stroke_size),
                    (-stroke_size, stroke_size),
                    (stroke_size, -stroke_size), 
                    (-stroke_size, -stroke_size)
                ];

                let text_x = if center_text {
                    let dimensions = text.dimensions(ctx);
                    offset_x + (viewport_width - dimensions.unwrap().w as f32) * 0.5
                    } else { 
                    dialogue_x + text_padding_left
                };

                let text_alpha = if let Some(fade) = self.dialogue_text_fade { (fade - 1.0).abs() } else { 1.0 };
                canvas.set_premultiplied_text(false);
                // Draw dialogue text stroke and text
                for (dx, dy) in dialogue_stroke_offsets.iter() {
                    canvas.draw(text, DrawParam::default()
                        .dest([text_x + dx, dialogue_y + padding_top_text + dy])
                        .color(graphics::Color::new(0.0, 0.0, 0.0, text_alpha)));
                }
                canvas.draw(text, DrawParam::default()
                    .dest([text_x, dialogue_y + padding_top_text])
                    .color(graphics::Color::new(1.0, 1.0, 1.0, text_alpha)));

                canvas.set_premultiplied_text(true);


    
            }
        }

        
        // Draw dev mode info if enabled
        if  self.dev_mode {
            if let Some(dialogue_sequence) = &self.current_dialogue_sequence {
                let current_dialogue = &dialogue_sequence.dialogues[self.current_dialogue_index];
                let dev_info = format!(
                    "DEV MODE - Scale: {:.2} | Offset: ({:.1}, {:.1})",
                    current_dialogue.image_scale,
                    current_dialogue.image_offset_x,
                    current_dialogue.image_offset_y
                );
                let dev_text = graphics::Text::new(dev_info);
                canvas.draw(&dev_text, DrawParam::default().dest([10.0, 10.0]));
            }
        }

        // Draw buttons at the bottom of the screen
        let button_width = 250.0 * scale_x;
        let button_height = 70.0 * scale_y;
        let button_spacing = 10.0 * scale_x;
        let total_button_width = self.buttons.len() as f32 * (button_width + button_spacing) - button_spacing;
        let start_x = offset_x + (viewport_width - total_button_width) / 2.0;
        let button_y = offset_y + viewport_height - button_height - (20.0 * scale_y);

        for (i, button) in self.buttons.iter_mut().enumerate() {
            let button_x = start_x + i as f32 * (button_width + button_spacing);
            button.rect.x = button_x;
            button.rect.y = button_y;
            button.rect.w = button_width;
            button.rect.h = button_height;

            // Register the interaction owner (the click handler already dispatches by rect, so
            // this just exposes the button to the dev API's list/click).
            crate::interaction::register(
                format!("dialogue:btn_{}", button.text.to_lowercase().replace(' ', "_")),
                button.rect,
            );

            let button_mesh_color = if button.hovered {
                graphics::Color::from_rgba(70, 70, 70, 255)
            } else {
                graphics::Color::from_rgba(50, 50, 50, 200)
            };

            let button_mesh = graphics::Mesh::new_rectangle(
                ctx,
                graphics::DrawMode::fill(),
                button.rect,
                button_mesh_color,
            )?;
            canvas.draw(&button_mesh, DrawParam::default());

            let text = graphics::Text::new(graphics::TextFragment::new(&button.text).scale(40.0 * scale_y));
            let text_dims = text.dimensions(ctx).unwrap();
            canvas.draw(&text, DrawParam::default()
                .dest([
                    button_x + (button.rect.w - text_dims.w) / 2.0,
                    button_y + (button.rect.h - text_dims.h) / 2.0,
                ]));
        }


        if let Some(fade) = self.scene_fade {
            let full_screen_rect = graphics::Mesh::new_rectangle(
                        ctx,
                        graphics::DrawMode::fill(),
                        graphics::Rect::new(
                            offset_x,
                            offset_y,
                            viewport_width,
                            viewport_height
                        ),
                        // graphics::Color::from_rgba(0, 0, 0, (255.0 * 3.0 * (fade - 0.5 * fade.powf(2.0))) as u8),
                        graphics::Color::from_rgba(0, 0, 0, (255.0 * (1.0 - (fade - 1.0).abs())) as u8),

                    )?;
                    canvas.draw(&full_screen_rect, DrawParam::default());
        }

        // Hot-reload parse errors: show the failure prominently instead of silently keeping the
        // stale script (the writer is mid-edit; the old version stays live until the file parses).
        if let Some(error) = &self.script_error {
            let text_size = (viewport_height * 0.025).max(14.0);
            let error_bg = graphics::Mesh::new_rounded_rectangle(
                ctx,
                graphics::DrawMode::fill(),
                graphics::Rect::new(offset_x + 10.0, offset_y + 10.0, viewport_width - 20.0, text_size * 3.4),
                8.0,
                graphics::Color::new(0.55, 0.05, 0.05, 0.9),
            )?;
            canvas.draw(&error_bg, DrawParam::default());
            let error_text = graphics::Text::new(
                graphics::TextFragment::new(format!("SCRIPT ERROR (old version still running)\n{}", error))
                    .scale(text_size)
                    .font("HostGroteskBoldRegular"),
            );
            canvas.draw(&error_text, DrawParam::default()
                .dest([offset_x + 24.0, offset_y + 18.0])
                .color(graphics::Color::new(1.0, 1.0, 1.0, 1.0)));
        }

        Ok(())
    }

    fn mouse_motion_event(
            &mut self,
            ctx: &mut Context,
            x: f32,
            y: f32,
            dx: f32,
            dy: f32,
        ) -> GameResult {
        

        for btn in &mut self.buttons {
            if btn.rect.contains([x, y]) {
                if !btn.hovered {
                    self.dirty = true;
                    btn.hovered = true;
                }
                
            } else {
                if btn.hovered {
                    self.dirty = true;
                    btn.hovered = false;
                }
                
            }
        }

        let mut new_selected_choice_index = None;
        if let Some(dialogue_sequence) = &self.current_dialogue_sequence {
            let current_dialogue = &dialogue_sequence.dialogues[self.current_dialogue_index];
            
            if let Some(choice_menu) = &current_dialogue.choice_menu {
                let choices = &choice_menu.choices;
                let choice_height = 50.0;
                let total_height = choices.len() as f32 * (choice_height + 10.0);
                let start_y = (ctx.gfx.window().inner_size().height as f32 - total_height) / 2.0;
    
                // Check if click is on a choice
                for (i, _) in choices.iter().enumerate() {
                    let choice_y = start_y + i as f32 * (choice_height + 10.0);
                    let choice_rect = graphics::Rect::new(
                        100.0,
                        choice_y,
                        ctx.gfx.window().inner_size().width as f32 - 200.0,
                        choice_height
                    );
    
                    if choice_rect.contains([x, y]) {
                        new_selected_choice_index = Some(i);
                                            }
                }
            }
        }

        if self.selected_choice_index != new_selected_choice_index {
            self.dirty = true;
            self.selected_choice_index = new_selected_choice_index;
        }
        


        Ok(())

    }
    fn key_up_event(&mut self, ctx: &mut Context, input: KeyInput) -> GameResult {
        Ok(())
    }

    fn key_down_event(&mut self, ctx: &mut Context, input: KeyInput, _repeated: bool,  player: &mut Player) -> GameResult {
        match input.keycode {
            Some(KeyCode::Space) => {
                // Only advance if current dialogue is not a choice menu
                if let Some(dialogue_sequence) = &self.current_dialogue_sequence {
                    let current_dialogue = &dialogue_sequence.dialogues[self.current_dialogue_index];
                    if current_dialogue.choice_menu.is_none(){
                        println!("advancing dialogue");

                        if current_dialogue.name_change.is_some() && current_dialogue.name == "" {
                            return Ok(());
                        }

                        self.advance_dialogue(ctx, player)?;
                    }
                }
            },
            Some(KeyCode::Return) => {
                // Only advance if current dialogue is not a choice menu
                if let Some(dialogue_sequence) = &self.current_dialogue_sequence {
                    let current_dialogue = &dialogue_sequence.dialogues[self.current_dialogue_index];
                    if current_dialogue.choice_menu.is_none() {
                        
                        if current_dialogue.name_change.is_some() && current_dialogue.name == "" {
                            return Ok(());
                        }

                        println!("advancing dialogue");
                        self.advance_dialogue(ctx, player)?;
                    }
                }
            },
            _ => {}
        }
        Ok(())
    }

    fn mouse_button_down_event(
        &mut self,
        ctx: &mut Context,
        button: event::MouseButton,
        x: f32,
        y: f32,
        player: &mut Player,
    ) -> GameResult {
        let window_size = ctx.gfx.window().inner_size();
        let (viewport_width, viewport_height, offset_x, offset_y) = 
            self.get_scaled_dimensions(window_size.width as f32, window_size.height as f32);

        // Check button clicks (always available)
        let clicked_action = self
            .buttons
            .iter()
            .find(|button| button.rect.contains([x, y]))
            .map(|button| button.action);
        if let Some(action) = clicked_action {
                match action {
                    ButtonAction::Back => self.go_back_dialogue(ctx, player)?,
                    ButtonAction::Save => {
                        self.menu_request =
                            Some(DialogueMenuRequest::OpenSaveMenu(self.to_saved_dialogue()));
                    },
                    ButtonAction::QuickSave => {
                        self.menu_request =
                            Some(DialogueMenuRequest::QuickSave(self.to_saved_dialogue()));
                    },
                    ButtonAction::Load => {
                        self.menu_request =
                            Some(DialogueMenuRequest::OpenLoadMenu(self.to_saved_dialogue()));
                    },
                    ButtonAction::QuickLoad => {
                        // Quicksave slot first, then whatever save is most recent.
                        let save = crate::player::read_quicksave().unwrap_or_else(|| read_player(None));
                        let cached_dialogue = save.cached_dialogue_state;
                        *player = save.player;
                        if let Some(cached_dialogue) = cached_dialogue {
                            *self = DialogueState::new(ctx, player, Some(cached_dialogue))?;
                        } else {
                            self.requested_state = Some(GameStateType::World);
                        }
                    },
                    ButtonAction::Menu => {
                        player.in_dialogue = false;
                        self.requested_state = Some(GameStateType::HomePageState);
                    },
                    ButtonAction::Skip => self.skip_to_last_dialogue(player),
                }
                return Ok(());
        }



        if let Some(dialogue_sequence) = &self.current_dialogue_sequence {
            let current_dialogue = &dialogue_sequence.dialogues[self.current_dialogue_index];

            if let Some(choice_menu) = &current_dialogue.choice_menu {
                    // Resolve the clicked choice from the CLICK position, not stored hover state,
                    // so dev-api synthesized clicks (no cursor motion) select the right choice.
                    if let Some(selected_choice_index) = self.choice_index_at(ctx, x, y) {

                        let selected_choice = choice_menu.choices[selected_choice_index].clone();

                        
                        if let Some(dialogue_sequence) = &mut self.current_dialogue_sequence {
                            splice_choice(&mut dialogue_sequence.dialogues, self.current_dialogue_index, selected_choice_index);

                            // Stay at current index (which now holds the choice text instead of the menu)
                            let choice_dialogue = &dialogue_sequence.dialogues[self.current_dialogue_index];
                            self.dialogue = Some(choice_dialogue.text.clone());
                            

                            
                            self.choices_history.push((self.current_dialogue_index, selected_choice_index));

                            // Handle consequences
                            for consequence in selected_choice.consequences {
                                if self.consequences_rewards.is_none() {
                                    self.consequences_rewards = Some(Vec::new());
                                }
                                self.consequences_rewards.as_mut().unwrap().push(consequence);
                                println!("consequences: {:?}", self.consequences_rewards);
                            }
                        }
                        return Ok(());
                    }
                
            } else {
                if current_dialogue.name_change.is_some() && current_dialogue.name == "" {
                    return Ok(());
                }
                self.advance_dialogue(ctx, player)?;
            }
        }


        Ok(())
    }

    fn text_input_event(&mut self, _ctx: &mut Context, character: char) -> GameResult {

        if self.changing_name && self.current_dialogue_sequence.is_some() {
            let dialogue_seq = self.current_dialogue_sequence.as_mut().unwrap();
            let name = &mut dialogue_seq.dialogues[self.current_dialogue_index].name;

            if character == '\r' || character == '\n' {
                return Ok(());
            }

            if character == '\u{8}' || character == '\u{7f}' {
                // Handle backspace/delete
                name.pop();
            } else {
                name.push(character);
            }
        }

            
            
        Ok(())


        
    }

    
    fn next_state(&self) -> Option<GameStateType> {
        // Add your state transition logic here
        // For example:
        if self.final_time.is_none() {
            self.requested_state.clone()
        } else {
            None
        }
    }


    fn as_any(&self) -> &dyn Any {
        self
    }

    fn as_any_mut(&mut self) -> &mut dyn Any {
        self
    }

    fn request_ui_change(&mut self) -> Option<UIChange> {

        //let movie_scenes = self.movie_scenes.take(); // Use take() to get and clear the value

  
        

        Some(UIChange {
            display_message: None,
            offsets: None,
            sleep_time: None,
            updated_location_building: if self.updated_location.is_some() || self.updated_building.is_some() {
                Some((
                    self.updated_location.clone()?,
                    self.updated_building.clone()?,
                    self.updated_time.clone()?,
                ))
            } else {
                None
            },
           // movie_scenes_to_cache: movie_scenes,
            play_movie_from_cache: if self.scene_fade.is_some() && self.scene_fade.unwrap() < 1.0 { None } else { self.play_movie_scene.take() },
            stop_playing_movie: if self.scene_fade.is_some() && self.scene_fade.unwrap() < 1.0 { false } else { self.stop_playing_movie },
            dirty: self.dirty,
            music_change: self.music_change.take(),
            new_character_position: None,
        })
    }
}



// Everything a single script line needs from the surrounding parse state. Immutable borrows
// for the long-lived maps, owned values for the per-line state (each line builds its own
// context). Replaces the 10+ positional arguments the parse_* functions used to take.
struct ParseContext<'a> {
    player: &'a Player,
    dialogue_path: &'a str,
    new_location: &'a Option<String>,
    new_building: &'a Option<String>,
    time: u8,
    background: Option<String>,
    props: Option<Vec<String>>,
    name_reveal: Option<Vec<String>>,
    input_audio: Option<DialogueAudio>,
    alt_outfits: &'a HashMap<String, String>,
    aliases: &'a HashMap<String, String>,
}

fn parse_dialogue(
    parts: &Vec<&str>,
    ctx: ParseContext,
    displayed_characters: &mut Vec<DisplayedCharacter>,
    movie_scenes: &mut Vec<MoviePlaying>,
) -> Dialogue {
    if parts[0].to_string() == "$movie" {
        return parse_movie_dialogue(parts, ctx, movie_scenes);
    } else if parts[0].to_string() == "$scene" {
        return parse_scene_dialogue(parts, ctx);
    }
    let ParseContext {
        player, dialogue_path, new_location, new_building, time, background,
        props, name_reveal, input_audio, alt_outfits, aliases,
    } = ctx;
    // Reconstruct the dialogue text which might contain spaces
    {
        // Check if the text is enclosed in quotation marks
        let mut text_parts = Vec::new();
        let mut in_quotes = false;
        let mut i = 2; // Start after character name and emotion
        
        while i < parts.len() {
            let part = parts[i];
            
            // Check for opening quote
            if !in_quotes && part.starts_with("\"") {
                in_quotes = true;
                text_parts.push(part);
            }
            // Check for closing quote
            else if in_quotes && part.ends_with("\"") {
                text_parts.push(part);
                in_quotes = false;
                i += 1; // Move past the closing quote
                break;
            }
            // Part of the quoted text
            else if in_quotes {
                text_parts.push(part);
            }
            // Not in quotes and not starting a quote, must be parameters
            else if part.ends_with(".wav") || part.ends_with(".mp3") || part.parse::<f32>().is_ok() {
                break;
            }
            // Single word with no quotes
            else {
                text_parts.push(part);
            }
            
            i += 1;
        }

        let text = if !text_parts.is_empty() {
            text_parts.join(" ").trim_matches('"').to_string()
        } else {
            "".to_string()
        };



        // Get the remaining parts after the text
        let remaining_parts: Vec<&str> = if i < parts.len() {
            parts[i..].iter().copied().collect()
        } else {
            Vec::new()
        };

        // Get audio file (part that ends with .wav)
        let audio_path = parse_audio_path(&remaining_parts, dialogue_path);

        // Get numerical parts (excluding the audio file)
        let num_parts: Vec<&str> = remaining_parts.iter()
            .filter(|&&s| !s.ends_with(".wav") && !s.ends_with(".mp3"))
            .copied()
            .collect();

        adjust_single_displayed_character(displayed_characters, &parts[0].to_string().to_lowercase(), &parts[1], alt_outfits, aliases);

        Dialogue {
            name: if parts[0].to_string().to_lowercase() == "none" { "".to_string() } else { parts[0].to_string().to_lowercase() },
            character_emotion: parts[1].to_string(),
            text,
            image_scale: num_parts.get(0).and_then(|s| s.parse().ok()).unwrap_or(1.0),
            image_offset_x: num_parts.get(1).and_then(|s| s.parse().ok()).unwrap_or(0.0),
            image_offset_y: num_parts.get(2).and_then(|s| s.parse().ok()).unwrap_or(0.0),
            choice_menu: None,
            scene_image: None,
            audio: if let Some(audio_path) = audio_path {Some(DialogueAudio { audio_path, looped: false }) } else { input_audio },
            displayed_characters: Some(displayed_characters.to_vec()),
            new_location: new_location.clone(),
            new_building: new_building.clone(),
            time,
            movie_scene: None,
            background: background.clone(),
            name_change: None,
            music_change: None,
            props,
            name_reveal,
            label: None,
            jumps: Vec::new(),
        }
    }
}

// example of a scene dialogue line:
// $scene rainy_new_york_day rose "This is where he was born. Our hero. My hero..." 0.wav
fn parse_scene_dialogue(parts: &Vec<&str>, ctx: ParseContext) -> Dialogue {
    let ParseContext {
        dialogue_path, new_location, new_building, time, background,
        props, name_reveal, input_audio, ..
    } = ctx;
    if parts.len() > 2 {
        let name = parts[2];
        
        // Get text parts starting from index 3 (after $scene, scene_name, and character_name)
        let text_parts: Vec<&str> = parts[3..].iter()
            .take_while(|s| !s.ends_with(".wav") && !s.ends_with(".mp3"))
            .map(|&s| s)
            .collect();
            
        let text = if !text_parts.is_empty() {
            text_parts.join(" ").trim_matches('"').to_string()
        } else {
            "...".to_string()
        };
        
        // Replace [names]
        // Update scene image path construction
        let scene_image = parts[1];

        let scene_image_path = format!("/scenes/{}.webp", scene_image);
        
        // Get audio file (last part that ends with .wav)
        let audio_path = parse_audio_path(&parts, dialogue_path);


       
        Dialogue {
            text,
            name: if name.to_string().to_lowercase() == "none" { "".to_string() } else { name.to_string().to_lowercase() },
            character_emotion: "none".to_string(),
            image_scale: 1.0,
            image_offset_x: 0.0,
            image_offset_y: 0.0,
            choice_menu: None,
            scene_image: Some(scene_image_path),
            audio: if let Some(audio_path) = audio_path {Some(DialogueAudio { audio_path, looped: false }) } else { input_audio },
            displayed_characters: None,
            new_location: new_location.clone(),
            new_building: new_building.clone(),
            time,
            movie_scene: None,
            background: background.clone(),
            name_change: None,
            music_change: None,
            props,
            name_reveal,
            label: None,
            jumps: Vec::new(),

        }
    } else {
        // Update scene image path construction in the else block too
        let scene_image = parts[1];

        let scene_image_path = format!("/scenes/{}.webp", scene_image);
        
        Dialogue {
            text: "".to_string(),
            name: "".to_string(),
            character_emotion: "".to_string(),
            image_scale: 1.0,
            image_offset_x: 0.0,
            image_offset_y: 0.0,
            choice_menu: None,
            scene_image: Some(scene_image_path),
            audio: input_audio,
            displayed_characters: None,
            new_location: new_location.clone(),
            new_building: new_building.clone(),
            time,
            movie_scene: None,
            background: background.clone(),
            name_change: None,
            music_change: None,
            props,
            name_reveal,
            label: None,
            jumps: Vec::new(),
        }
    }
}

fn parse_scene_change_name(parts: &Vec<&str>, ctx: ParseContext) -> Dialogue {
    let ParseContext {
        dialogue_path, new_location, new_building, time, background,
        props, name_reveal, input_audio, ..
    } = ctx;
    if parts.len() > 2 {
        let name = parts[2];
        
        // Get text parts starting from index 3 (after $scene, scene_name, and character_name)
        let text_parts: Vec<&str> = parts[3..].iter()
            .take_while(|s| !s.ends_with(".wav") && !s.ends_with(".mp3"))
            .map(|&s| s)
            .collect();
            
        let text = if !text_parts.is_empty() {
            text_parts.join(" ").trim_matches('"').to_string()
        } else {
            "...".to_string()
        };
        
        // Replace [names]

        // Update scene image path construction
        let scene_image = parts[1];

        let scene_image_path = format!("/scenes/{}.webp", scene_image);
        
        // Get audio file (last part that ends with .wav)
        let audio_path = parse_audio_path(&parts, dialogue_path);


       
        Dialogue {
            text,
            name: "".to_string(),
            character_emotion: "none".to_string(),
            image_scale: 1.0,
            image_offset_x: 0.0,
            image_offset_y: 0.0,
            choice_menu: None,
            scene_image: Some(scene_image_path),
            audio: if let Some(audio_path) = audio_path {Some(DialogueAudio { audio_path, looped: false }) } else { input_audio },
            displayed_characters: None,
            new_location: new_location.clone(),
            new_building: new_building.clone(),
            time,
            movie_scene: None,
            background: background.clone(),
            name_change: Some(name.to_string()),
            music_change: None,
            props,
            name_reveal,
            label: None,
            jumps: Vec::new(),
        }
    } else {
        // Update scene image path construction in the else block too
        let scene_image = parts[1];

        let scene_image_path = format!("/scenes/{}.webp", scene_image);
        
        Dialogue {
            text: "".to_string(),
            name: "".to_string(),
            character_emotion: "".to_string(),
            image_scale: 1.0,
            image_offset_x: 0.0,
            image_offset_y: 0.0,
            choice_menu: None,
            scene_image: Some(scene_image_path),
            audio: input_audio,
            displayed_characters: None,
            new_location: new_location.clone(),
            new_building: new_building.clone(),
            time,
            movie_scene: None,
            background: background.clone(),
            name_change: None,
            music_change: None,
            props,
            name_reveal,
            label: None,
            jumps: Vec::new(),
        }
    }
}

fn parse_movie_dialogue(parts: &Vec<&str>, ctx: ParseContext, movie_scenes: &mut Vec<MoviePlaying>) -> Dialogue {
    let ParseContext {
        dialogue_path, new_location, new_building, time, background,
        props, name_reveal, input_audio, ..
    } = ctx;
    let mut movie_paths = vec![format!("/movies/{}.webm", parts[1])];
    let mut movie_playing = MoviePlaying {
                movie_paths: Vec::new(),
                movie_index: 0,
                double_loop_movie: true,
                fading_into_movie: None,
                fading_alpha: 0.0,
                movie_display_type: crate::MovieDisplayType::Fullscreen,
                max_movie_seconds: None,
            };
    

    // Compile modifiers and `+ next/movie` paths independently from speaker/text. This permits
    // modifiers before or after the dialogue payload without changing who the speaker is.
    let mut content_parts = Vec::new();
    let mut i = 2;
    while i < parts.len() {
        match parts[i] {
        "+" if i + 1 < parts.len() => {
            movie_paths.push(format!("/movies/{}.webm", parts[i + 1]));
            i += 2;
        }
        "$no_loop" => {
            movie_playing.double_loop_movie = false;
            i += 1;
        }
        "$limit" if i + 1 < parts.len() => {
            movie_playing.max_movie_seconds = parts[i + 1].parse::<f32>().ok();
            i += 2;
        }
        part => {
            content_parts.push(part);
            i += 1;
        }
        }
    }
    movie_playing.movie_paths = movie_paths;
    movie_scenes.push(movie_playing);

    if !content_parts.is_empty() {
        let name = content_parts[0];
        
        // Get text parts starting from index 3 (after $scene, scene_name, and character_name)
        let text_parts: Vec<&str> = content_parts[1..].iter()
            .take_while(|s| !s.ends_with(".wav") && !s.ends_with(".mp3"))
            .map(|&s| s)
            .collect();
            
        let text = if !text_parts.is_empty() {
            text_parts.join(" ").trim_matches('"').to_string()
        } else {
            "...".to_string()
        };
        




        // Get audio file (last part that ends with .wav)
        let audio_path = parse_audio_path(&parts, dialogue_path);


       
        Dialogue {
            text,
            name: if name.to_string().to_lowercase() == "none" { "".to_string() } else { name.to_string().to_lowercase() },
            character_emotion: "none".to_string(),
            image_scale: 1.0,
            image_offset_x: 0.0,
            image_offset_y: 0.0,
            choice_menu: None,
            scene_image: None,
            audio: if let Some(audio_path) = audio_path {Some(DialogueAudio { audio_path, looped: false }) } else { input_audio },
            displayed_characters: None,
            new_location: new_location.clone(),
            new_building: new_building.clone(),
            time,
            movie_scene: Some(movie_scenes.len() - 1),
            background: background.clone(),
            name_change: None,
            music_change: None,
            props,
            name_reveal,
            label: None,
            jumps: Vec::new(),
        }
    } else {

        Dialogue {
            text: "".to_string(),
            name: "".to_string(),
            character_emotion: "".to_string(),
            image_scale: 1.0,
            image_offset_x: 0.0,
            image_offset_y: 0.0,
            choice_menu: None,
            scene_image: None,
            audio: input_audio,
            displayed_characters: None,
            new_location: new_location.clone(),
            new_building: new_building.clone(),
            time,
            movie_scene: Some(movie_scenes.len() - 1),
            background: background.clone(),
            name_change: None,
            music_change: None,
            props,
            name_reveal,
            label: None,
            jumps: Vec::new(),
        }
    }
}


fn parse_new_quest_item(parts: &Vec<&str>) -> QuestItem {
    
    let mut quest_item = QuestItem::default();
    let mut i = 0;
    while i < parts.len() {
        match parts[i] {
            "$new_quest_item" => {
                if i + 1 < parts.len() {
                    // Collect all parts between quotes into a single string
                    let mut name = String::new();
                    let mut j = i + 1;
                    
                    // Check if the first part starts with a quote
                    if parts[j].starts_with("\"") {
                        name.push_str(parts[j].trim_matches('"'));
                        j += 1;
                        
                        // Keep adding parts until we find the closing quote
                        while j < parts.len() && !parts[j-1].ends_with("\"") {
                            name.push_str(" ");
                            name.push_str(parts[j].trim_matches('"'));
                            j += 1;
                        }
                        
                        quest_item.quest_item_name = name;
                        i = j;
                        continue;
                    }
                }
                i += 2;
            }
            "$building" => {
                if i + 1 < parts.len() {
                    quest_item.building = parts[i + 1].to_string();
                }
                i += 2;
            }
            "$location" => {
                if i + 1 < parts.len() {
                    quest_item.location = parts[i + 1].to_string();
                }
                i += 2;
            }
            "$time" => {
                if i + 1 < parts.len() {
                    quest_item.time = parts[i + 1].parse().unwrap_or(0);
                }
                i += 2;
            }
            "$activator" => {
                if i + 1 < parts.len() {
                    quest_item.initiator = parts[i + 1].to_string();
                }
                i += 2;
            }
            "$required_item" => {
                if i + 1 < parts.len() {
                    // Collect all parts between quotes into a single string
                    let mut item = String::new();
                    let mut j = i + 1;
                    
                    // Check if the first part starts with a quote
                    if parts[j].starts_with("\"") {
                        item.push_str(parts[j].trim_matches('"'));
                        j += 1;
                        
                        // Keep adding parts until we find the closing quote
                        while j < parts.len() && !parts[j-1].ends_with("\"") {
                            item.push_str(" ");
                            item.push_str(parts[j].trim_matches('"'));
                            j += 1;
                        }
                        
                        // Now that j is pointing to the part after the quoted item name,
                        // get the amount from that position
                        let amount = if j < parts.len() {
                            parts[j].parse().unwrap_or(0)
                        } else {
                            0
                        };
                        
                        if quest_item.item_requirements.is_none() {
                            quest_item.item_requirements = Some(Vec::new());
                        }
                        quest_item.item_requirements.as_mut().unwrap().push(Item {
                            item: item,
                            amount: amount
                        });
                        
                        i = j + 1; // Move past both the item name and amount
                        continue;
                    }
                }
                i += 2; // If we didn't handle it above, just move past the token
            }
            
            _ => i += 1
        }
    }
    quest_item
}



fn parse_new_quest(parts: &Vec<&str>) -> Quest {
    let mut quest = Quest::default();
    let mut i = 1;
    
    while i < parts.len() {
        match parts[i] {
            "$character" => {
                if i + 1 < parts.len() {
                    quest.quest_main_character = parts[i + 1].to_string().to_lowercase();
                    i += 2;
                } else {
                    i += 1;
                }
            }
            "$quest_name" => {
                if i + 1 < parts.len() {
                    let mut name = String::new();
                    let mut j = i + 1;
                    
                    // Handle quoted quest names
                    if parts[j].starts_with("\"") {
                        // Remove starting quote
                        name.push_str(parts[j].trim_start_matches('"'));
                        j += 1;
                        
                        // Keep adding parts until we find the closing quote
                        while j < parts.len() && !parts[j-1].ends_with("\"") {
                            name.push_str(" ");
                            name.push_str(parts[j]);
                            j += 1;
                        }
                        
                        // Remove ending quote if present
                        if !name.is_empty() && name.ends_with("\"") {
                            name.pop();
                        }
                        
                        quest.quest_name = name;
                        i = j;
                    } else {
                        quest.quest_name = parts[i + 1].to_string();
                        i += 2;
                    }
                } else {
                    i += 1;
                }
            }
            "$new_quest_item" => {
                let quest_item_parts: Vec<&str> = parts[i..].to_vec();
                let quest_item = parse_new_quest_item(&quest_item_parts);
                quest.quest_item.push(quest_item);
                break;
            }
            _ => i += 1,
        }
    }
    
    quest
}


fn draw_dialogue_rect(
    ctx: &mut Context,
    canvas: &mut graphics::Canvas,
    dialogue_y: f32,
    window_width: f32,
    window_height: f32,
    offset_x: f32,
    offset_y: f32,
    config: &crate::settings::DialogueDeveloperConfig,
) -> GameResult {
    let rect_box = graphics::Mesh::new_rectangle(
        ctx,
        graphics::DrawMode::fill(),
        graphics::Rect::new(
            0.0,
            dialogue_y,
            window_width,
            window_height * config.dialogue_height_ratio,
        ),
        graphics::Color::from_rgba(0, 0, 0, config.drawn_background_alpha),
    )?;
    let top_rect_box = graphics::Mesh::new_rectangle(
        ctx,
        graphics::DrawMode::fill(),
        graphics::Rect::new(
            offset_x,
            dialogue_y,
            window_width - 2.0 * offset_x,
            (window_height - 2.0 * offset_y) * config.drawn_top_border_height_ratio,
        ),
        graphics::Color::from_rgba(255, 255, 255, config.drawn_border_alpha),
    )?;
    canvas.draw(&rect_box, DrawParam::default());
    canvas.draw(&top_rect_box, DrawParam::default());
    Ok(())
}

fn parse_stats(parts: &Vec<&str>, player_stats: &mut PlayerStats) -> () {
    let mut i = 1;
    
    while i + 1 < parts.len() {
        let stat_name = parts[i].to_lowercase();
        let stat_value = parts[i + 1].parse::<i64>().unwrap_or(0);
        
        match stat_name.as_str() {
            "money" => player_stats.money = stat_value,
            "elixer" => player_stats.elixer = stat_value,
            "max_money" => player_stats.max_money = stat_value.max(0),
            "max_elixer" => player_stats.max_elixer = stat_value.max(0),
            // "health" => player_stats.health = stat_value,
            // "energy" => player_stats.energy = stat_value,
            // "intelligence" => player_stats.intelligence = stat_value,
            // "strength" => player_stats.strength = stat_value,
            // "fame" => player_stats.fame = stat_value,
            // "loyalty" => player_stats.loyalty = stat_value,
            // "infamy" => player_stats.infamy = stat_value,
            _ => {} // Skip unknown stats
        }
        
        i += 2; // Move to the next stat-value pair
    }

    player_stats.money = player_stats.money.clamp(0, player_stats.max_money);
    player_stats.elixer = player_stats.elixer.clamp(0, player_stats.max_elixer);
    
}


fn parse_items(parts: &Vec<&str>, player_item_rewards: &mut Vec<Item>) -> () {
    let mut i = 1;
    while i < parts.len() {
        // Handle quoted item names
        let mut item_name = String::new();
        let mut j = i;
        
        // Check if this part starts with a quote
        if j < parts.len() && parts[j].starts_with("\"") {
            item_name.push_str(parts[j].trim_start_matches('"'));
            j += 1;
            
            // Continue adding parts until we find the closing quote
            while j < parts.len() && !parts[j-1].ends_with("\"") {
                item_name.push_str(" ");
                item_name.push_str(parts[j]);
                j += 1;
            }
            
            // Trim any ending quote from the last part
            if !item_name.is_empty() && item_name.ends_with("\"") {
                item_name = item_name[0..item_name.len()-1].to_string();
            }
        } else {
            // Single word item name without quotes
            item_name = parts[j].to_string();
            j += 1;
        }
        
        // Get quantity
        if j < parts.len() {
            let item_quantity = parts[j].parse::<u32>().unwrap_or(1);
            
            // Check if item already exists, if so update quantity instead of adding new item
            let existing_item = player_item_rewards.iter_mut().find(|item| item.item == item_name);
            
            if let Some(existing_item) = existing_item {
                existing_item.amount += item_quantity as i32;
            } else {
                player_item_rewards.push(Item { 
                    item: item_name, 
                    amount: item_quantity as i32 
                });
            }
            
            i = j + 1;
        } else {
            // No quantity specified, default to 1
            player_item_rewards.push(Item { 
                item: item_name, 
                amount: 1 
            });
            i = j;
        }
    }
}

fn parse_disabled_gateway(parts: &Vec<&str>, disabled_gateways: &mut Vec<DisabledGateway>) -> () {
    let mut disabled_gateway = DisabledGateway::default();
    let mut i = 1; // Start at 1 to skip the first "$disabled_gateway" token
    
    while i < parts.len() {
        if i + 1 >= parts.len() {
            break;
        }
        
        match parts[i] {
            "$building" => {
                disabled_gateway.building = parts[i+1].to_string();
                i += 2;
            },
            "$location" => {
                disabled_gateway.location = parts[i+1].to_string();
                i += 2;
            },
            "$time" => {
                disabled_gateway.time = Some(parts[i+1].parse::<u8>().unwrap_or(0));
                disabled_gateway.any_time_disabled = false;
                i += 2;
            },
            "$gateway" => {
                disabled_gateway.gateway = parts[i+1].to_string();
                i += 2;
            },
            "$any_time" => {
                disabled_gateway.any_time_disabled = parts[i+1].to_lowercase() == "true";
                i += 2;
            },
            "$message" => {
                // Handle quoted messages that might span multiple tokens
                let mut message = String::new();
                let mut j = i + 1;
                
                // If part starts with a quote
                if j < parts.len() && parts[j].starts_with("\"") {
                    message.push_str(parts[j].trim_start_matches('"'));
                    j += 1;
                    
                    // Keep adding parts until we find the closing quote or reach the end
                    while j < parts.len() {
                        message.push_str(" ");
                        
                        // If this part ends with a quote, add it without the quote and break
                        if parts[j].ends_with("\"") {
                            message.push_str(parts[j].trim_end_matches('"'));
                            j += 1;
                            break;
                        } else {
                            message.push_str(parts[j]);
                            j += 1;
                        }
                    }
                } else if j < parts.len() {
                    // Single token message without quotes
                    message = parts[j].to_string();
                    j += 1;
                }
                
                disabled_gateway.message = message;
                i = j;
            },
            "$unlockable_by_item" => {
                if i + 2 < parts.len() {
                    let item_name = parts[i+1].to_string();
                    let item_quantity = parts[i+2].parse::<u32>().unwrap_or(1);
                    disabled_gateway.unlockable_by_item = Some((item_name, item_quantity));
                    i += 3;
                } else {
                    i += 1;
                }
            },
            _ => i += 1,
        }
    }
    
    // Add the configured disabled gateway to the list
    disabled_gateways.push(disabled_gateway);
}


fn parse_enable_gateway(parts: &Vec<&str>, gateways_to_disable: &mut Vec<GatewayToDisable>) -> () {
    let mut gateway_to_disable = GatewayToDisable {
        building: String::new(),
        location: String::new(),
        gateway: String::new(),
    };
    
    let mut i = 1; // Start at 1 to skip the first "$enable_gateway" token
    
    while i < parts.len() {
        if i + 1 >= parts.len() {
            break;
        }
        
        match parts[i] {
            "$building" => {
                gateway_to_disable.building = parts[i+1].to_string();
                i += 2;
            },
            "$location" => {
                gateway_to_disable.location = parts[i+1].to_string();
                i += 2;
            },
            "$gateway" => {
                gateway_to_disable.gateway = parts[i+1].to_string();
                i += 2;
            },
            _ => i += 1,
        }
    }
    
    // Only add the gateway if we have all required fields
    if !gateway_to_disable.building.is_empty() && 
       !gateway_to_disable.location.is_empty() && 
       !gateway_to_disable.gateway.is_empty() {
        gateways_to_disable.push(gateway_to_disable);
    }
}



fn parse_consequences(parts: &Vec<&str>, player: &Player) -> Vec<Consequence> {
    let mut consequences = Vec::new();
    let mut i = 0;
    while i < parts.len() {
        if i + 2 >= parts.len() {
            break;
        }
        consequences.push(Consequence {
            character: parts[i].to_string(),
            stat: parts[i+1].to_string(),
            change: parts[i+2].parse().unwrap_or(0),
        });
        i += 3;
    }
    consequences
}

fn adjust_displayed_characters(old_displayed_characters: &Vec<DisplayedCharacter>, character_parts: &Vec<&str>, alt_outfits: &HashMap<String, String>, speaking_character: Option<&str>, speaking_character_emotion: Option<&str>) -> Vec<DisplayedCharacter> {
    let mut new_displayed_characters = Vec::new();
    let old_len = old_displayed_characters.len();

    let mut mirrored = false;
    let mut pos_adjust = 0;
       for (i, part) in character_parts.iter().enumerate() {

        if part.to_string() == "$mirror" {
            mirrored = true;
            pos_adjust += 1;
            continue;
        }
        let mut emotion = if speaking_character.is_some() && part.to_string() == speaking_character.unwrap() { speaking_character_emotion.unwrap().to_string() } else { "neutral".to_string() };

        if old_len != 0 {
            // If character exists in old_displayed_characters, use their previous emotion
            if let Some(old_char) = old_displayed_characters.iter().find(|c| c.name == part.to_string()) {
                (emotion) = match (speaking_character, speaking_character_emotion) {
                    (Some(char), Some(emotion)) if part.to_string() == char => {
                        (emotion.to_string())
                    },
                    _ => {
                        (old_char.emotion.to_string())
                    }
                };
            }
        }


        let outfit = alt_outfits.get(&part.to_lowercase()).map_or("default", |s| s);
 
        // let mut image_path = format!("/characters/{}/{}/{}.webp", 
        //     part.to_string(), 
        //     outfit, 
        //     emotion);

        // if emotion != "neutral" {
        //     let check_path = format!("resources{}", image_path);
        //     if !Path::new(&check_path).exists() {
        //         emotion = "neutral".to_string();
        //         image_path = format!("/characters/{}/{}/{}.webp", 
        //             part.to_string(), 
        //             outfit, 
        //             emotion);
        //     }
        // }
        
        let image_path = get_character_image_path(part, outfit, &mut emotion, None);

        new_displayed_characters.push(DisplayedCharacter {
            name: part.to_string(),
            emotion: emotion.clone(), 
            image_path: image_path, 
            mirrored: mirrored,
        });
    }
    new_displayed_characters
}



fn adjust_single_displayed_character(displayed_characters: &mut Vec<DisplayedCharacter>, character: &str, emotion: &str, alt_outfits: &HashMap<String, String>, aliases: &HashMap<String, String>) {

    let mut temp_char = if character == "mc_thoughts" {
        "mc"
    } else {
        character
    };

    if let Some(alias) = aliases.get(temp_char) {
        temp_char = alias.as_str();
    }

    
    if let Some(char) = displayed_characters.iter_mut().find(|c| c.name.to_lowercase() == temp_char.to_lowercase()) {
        let mut current_emotion = emotion.to_string();
        let image_path = get_character_image_path(temp_char, alt_outfits.get(temp_char).map_or("default", |s| s), &mut current_emotion, Some(char.emotion.as_str()));

        char.emotion = current_emotion;
        char.image_path = image_path;
    }
}

fn parse_receive_message(parts: &Vec<&str>, message_rewards: &mut Vec<Message>) -> () {
    let mut i = 1;
    let mut message: Message = Message::default();
    
    // Get sender name
    if i < parts.len() {
        message.sender = parts[i].to_string();
        i += 1;
    }
    
    // Extract the message text (within quotes)
    if i < parts.len() {
        let mut text = String::new();
        let mut j = i;
        
        // If we start with a quote
        if parts[j].starts_with("\"") {
            text.push_str(parts[j].trim_start_matches('"'));
            j += 1;
            
            // Continue adding parts until we find the closing quote
            while j < parts.len() && !parts[j-1].ends_with("\"") {
                text.push_str(" ");
                text.push_str(parts[j]);
                j += 1;
            }
            
            // Remove the end quote if present
            if !text.is_empty() && text.ends_with("\"") {
                text = text[0..text.len()-1].to_string();
            }
            
            message.message = text;
            i = j;
        } else {
            message.message = parts[i].to_string();
            i += 1;
        }
    }
    
    // Get optional image path if present
    if i < parts.len() {
        message.image = Some(parts[i].to_string());
    }
    
    message_rewards.push(message);
}



pub fn replace_text_placeholders(text: &str, player: &Player) -> String {
    let mut result = String::with_capacity(text.len());
    let mut last_idx = 0;

    while let Some(start_offset) = text[last_idx..].find('[') {
        let start_pos = last_idx + start_offset;
        
        if let Some(end_offset) = text[start_pos..].find(']') {
            let end_pos = start_pos + end_offset;
            
            // Extract content between [ and ]
            let key_content = &text[start_pos + 1..end_pos];
            let key_lower = key_content.to_lowercase();
            
            if let Some(value) = player.names.get(&key_lower) {
                // Append text before [
                result.push_str(&text[last_idx..start_pos]);
                // Append replacement value
                result.push_str(value);
                // Update last_idx to after ]
                last_idx = end_pos + 1;
            } else {
                // Not a known placeholder, keep the [ and continue searching
                result.push_str(&text[last_idx..start_pos + 1]);
                last_idx = start_pos + 1;
            }
        } else {
            // No closing bracket found, stop searching
            break;
        }
    }
    
    // Append remaining text
    result.push_str(&text[last_idx..]);
    result
}

pub fn replace_displayed_name(name: &str, player: &Player) -> String {
    if player.names.contains_key(name) {
        player.names.get(name).unwrap().to_string()
    } else {
        name.to_string()
    }
    

}

fn parse_audio_path(remaining_parts: &Vec<&str>, dialogue_path: &str) -> (Option<String>) {



    let audio = remaining_parts.iter()
        .find(|&&s| s.ends_with(".wav") || s.ends_with(".mp3"))
        .map(|&s| s.to_string());

    
    
    let audio_path = if let Some(audio) = audio {
        if audio.starts_with("sounds/") {
            Some(format!("/{}", audio))
        } else {
            Some(format!("{}/{}", dialogue_path.trim_start_matches("resources").trim_end_matches(".txt"), audio))
        }
    } else {
        None
    };

    audio_path
}



fn draw_displayed_characters(
    ctx: &Context,
    canvas: &mut graphics::Canvas, 
    shaders: &Shaders,
    current_dialogue: &Dialogue, 
    last_displayed_characters_fading: Option<f32>,
    last_displayed_characters: &Option<Vec<DisplayedCharacter>>,
    image_cache:  &mut ImageCache,
    viewport_width: f32, 
    viewport_height: f32, 
    offset_x: f32, 
    offset_y: f32
) -> () {
        // if let (Some(dialogue_sequence)) = (&dialogue_state.current_dialogue_sequence) {
        //     let current_dialogue = &dialogue_sequence.dialogues[dialogue_state.current_dialogue_index];
            let hover_outer_size: f32 = viewport_width * 0.01;
            if let Some(displayed_chars) = &current_dialogue.displayed_characters {
                // Split characters into left and right side groups
                let (mut left_chars, mut right_chars): (Vec<_>, Vec<_>) = displayed_chars.iter()
                    .partition(|c| !c.mirrored);

                // For single character, display in center
                if displayed_chars.len() == 1 {
                    let character = &displayed_chars[0];
                    match check_image_cache(image_cache, ctx, &character.image_path) {
                        Ok(image) => {            


                            let character_height_ratio = CHARACTER_HEIGHTS.ratio_to_default(&character.name);

                            let image_width = image.width() as f32;
                            let image_height = image.height() as f32;
                            
                            // Calculate target height (85% of viewport height)
                            let target_height = viewport_height * 0.85 * character_height_ratio;
                            let image_scale = target_height / image_height;
                            let scaled_width = image_width * image_scale;
                            let scaled_height = image_height * image_scale;
                    
                            // Center position
                            let x = offset_x + (viewport_width - scaled_width) / 2.0;
                            let y = offset_y + viewport_height - scaled_height;


                            let mut alpha = last_displayed_characters_fading.unwrap_or(1.0);
                            let mut old_displayed_character: Option<&DisplayedCharacter> = None;

                            if last_displayed_characters_fading.is_some() {
                                if let Some(last_characters) = &last_displayed_characters {
                                    if let Some(old_character) = last_characters.iter().find(|c| c.name == character.name) {
                                        old_displayed_character = Some(&old_character);
                                        
                                        if old_character.emotion == character.emotion {
                                            alpha = 1.0;
                                        }
                                    }
                                }
                            }

                            // draw_image_with_optional_hover(
                            //     canvas,
                            //     &shaders.dialogue_glow_shader,
                            //     image,
                            //     if character.mirrored { -image_scale } else { image_scale },
                            //     image_scale,
                            //     x,
                            //     y,
                            //     &current_dialogue.name.to_lowercase() == &character.name.to_lowercase() && alpha >= 1.0,
                            //     hover_outer_size,
                            //     graphics::Color::new(1.0, 1.0, 1.0, alpha),
                            //     graphics::Color::new(1.0, 1.0, 1.0, alpha)
                            //     );
                            
                            canvas.draw(image, DrawParam::default()
                            .scale([if character.mirrored { -image_scale } else { image_scale }, image_scale])
                            .dest([x, y])
                            .color([1.0, 1.0, 1.0, alpha]));
                            
                            if old_displayed_character.is_some() && last_displayed_characters_fading.is_some() {

                                match check_image_cache(image_cache, ctx, &old_displayed_character.unwrap().image_path) {
                                    Ok(image) => {     
                                    // fading = Some(last_displayed_characters_fading.unwrap());
                                    let image_height = image.height() as f32;
                                    let target_height = viewport_height * 0.85 * character_height_ratio;
                                    let image_scale = target_height / image_height;
                                    canvas.draw(image, DrawParam::default()
                                        .scale([if character.mirrored { -image_scale } else { image_scale }, image_scale])
                                        .dest([x, y])
                                        .color([1.0, 1.0, 1.0, 1.0 - alpha]));

                                    // draw_image_with_optional_hover(
                                    //     canvas,
                                    //     &shaders.dialogue_glow_shader,
                                    //     image,
                                    //     if character.mirrored { -image_scale } else { image_scale },
                                    //     image_scale,
                                    //     x,
                                    //     y,
                                    //     &current_dialogue.name.to_lowercase() == &character.name.to_lowercase(),
                                    //     5.0 * image_scale,
                                    //     graphics::Color::new(1.0, 1.0, 1.0, 1.0 - alpha),
                                    //     graphics::Color::new(1.0, 1.0, 1.0, 1.0 - alpha)
                                    //     );

                                },
                                    Err(e) => {            
                                        println!("Error loading character image {}: {}", &old_displayed_character.unwrap().image_path, e);
                                    }
                                }
                        
                            }
                            

                        }, 
                        Err(e) => {            
                            println!("Error loading character image {}: {}", character.image_path, e);
                        }
                    
                    }
                } else {
                    
                    // Handle left side characters
                    if !left_chars.is_empty() {

                        let spacing = if left_chars.len() > 2 { 

                            Some(viewport_width * 0.45 / left_chars.len() as f32) 
                        } else {
                            left_chars.reverse();
                             None 
                        };

                        let mut x_space = offset_x + viewport_width * 0.25;

                        for (i, character) in left_chars.iter().enumerate() {
                            match check_image_cache(image_cache, ctx, &character.image_path) {
                                Ok(image) => {        
                                    let character_height_ratio = CHARACTER_HEIGHTS.ratio_to_default(&character.name);


                                    let image_width = image.width() as f32;
                                    let image_height = image.height() as f32;
                                    let target_height = viewport_height * 0.85 * character_height_ratio;
                                    let image_scale = target_height / image_height;
                                    let scaled_width = image_width * image_scale;
                                    let scaled_height = image_height * image_scale;
                    
                                    if spacing.is_none() && i > 0 {
                                        x_space -= scaled_width;
                                    }

                                    let x = if spacing.is_some() { offset_x + (i as f32 * spacing.unwrap()) } else { x_space};

                                    // let points = [
                                    //     [x, offset_y],
                                    //     [x, offset_y + viewport_height],
                                    // ];

                                    // let line = graphics::Mesh::new_line(&ctx.gfx, &points, 1.0, graphics::Color::new(0.3, 0.3, 0.3, 0.8)).unwrap();
                                    // canvas.draw(&line, DrawParam::default());


                                    let y = offset_y + viewport_height - scaled_height;

                                    let mut alpha = last_displayed_characters_fading.unwrap_or(1.0);
                                    let mut old_displayed_character: Option<&DisplayedCharacter> = None;

                                    if last_displayed_characters_fading.is_some() {
                                        if let Some(last_characters) = &last_displayed_characters {
                                            if let Some(old_character) = last_characters.iter().find(|c| c.name == character.name) {
                                                old_displayed_character = Some(&old_character);
                                                if old_character.emotion == character.emotion {
                                                    alpha = 1.0;
                                                }
                                            }
                                        }
                                    }

                                    // draw_image_with_optional_hover(
                                    //     canvas,
                                    //     &shaders.dialogue_glow_shader,
                                    //     image,
                                    //     if character.mirrored { -image_scale } else { image_scale },
                                    //     image_scale,
                                    //     x,
                                    //     y,
                                    //     &current_dialogue.name.to_lowercase() == &character.name.to_lowercase() && alpha >= 1.0,
                                    //     hover_outer_size,
                                    //     graphics::Color::new(1.0, 1.0, 1.0, alpha),
                                    //     graphics::Color::new(1.0, 1.0, 1.0, alpha)
                                    //     );

                                    canvas.draw(image, DrawParam::default()
                                        .scale([if character.mirrored { -image_scale } else { image_scale }, image_scale])
                                        .dest([x, y])
                                        .color([1.0, 1.0, 1.0, alpha]));


                                    if old_displayed_character.is_some() && last_displayed_characters_fading.is_some() {

                                        match check_image_cache(image_cache, ctx, &old_displayed_character.unwrap().image_path) {
                                            Ok(image) => {     
                                                let image_height = image.height() as f32;
                                                let target_height = viewport_height * 0.85 * character_height_ratio;
                                                let image_scale = target_height / image_height;
                                                canvas.draw(image, DrawParam::default()
                                                .scale([if character.mirrored { -image_scale } else { image_scale }, image_scale])
                                                .dest([x, y])
                                                .color([1.0, 1.0, 1.0, 1.0 - alpha]));

                                                // draw_image_with_optional_hover(
                                                //     canvas,
                                                //     &shaders.dialogue_glow_shader,
                                                //     image,
                                                //     if character.mirrored { -image_scale } else { image_scale },
                                                //     image_scale,
                                                //     x,
                                                //     y,
                                                //     &current_dialogue.name.to_lowercase() == &character.name.to_lowercase(),
                                                //     5.0 * image_scale,
                                                //     graphics::Color::new(1.0, 1.0, 1.0, 1.0 - alpha),
                                                //     graphics::Color::new(1.0, 1.0, 1.0, 1.0 - alpha)
                                                //     );

                                            },
                                            Err(e) => {            
                                                println!("Error loading character image {}: {}", &old_displayed_character.unwrap().image_path, e);
                                            }
                                        }

                                    }

                                },
                                Err(e) => {            
                                    println!("Error loading character image {}: {}", character.image_path, e);
                                }

                            }
                        }
                    }

                    // Handle right side characters
                    if !right_chars.is_empty() {

                        let spacing = if right_chars.len() > 2 { 

                            Some(viewport_width * 0.45 / right_chars.len() as f32) 
                        } else {
                           // right_chars.reverse();
                             None 
                        };

                        let mut x_space = offset_x + viewport_width * 0.75;

                      //  let spacing = viewport_width * 0.45 / right_chars.len() as f32; // Use 40% of viewport for right side
                        for (i, character) in right_chars.iter().enumerate() {
                            match check_image_cache(image_cache, ctx, &character.image_path) {
                                Ok(image) => {  

                                    let character_height_ratio = CHARACTER_HEIGHTS.ratio_to_default(&character.name);


                                    let image_width = image.width() as f32;
                                    let image_height = image.height() as f32;
                                    let target_height = viewport_height * 0.85 * character_height_ratio;
                                    let image_scale = target_height / image_height;
                                    let scaled_width = image_width * image_scale;
                                    let scaled_height = image_height * image_scale;
                    
                                    // FIXED: Position characters from right to left in the same order they're listed
                                    // i=0 should be the rightmost character, i=1 the next one to the left, etc.
                                    if i == 0 {
                                        x_space -= scaled_width;
                                    }

                                    

                                    let x = if character.name.to_lowercase() == "dragon" {viewport_width * 0.75 - scaled_width * 0.5 } else if spacing.is_some() { offset_x + viewport_width - scaled_width - ((right_chars.len() - 1 - i) as f32 * spacing.unwrap()) } else { x_space };
                                    x_space += scaled_width;

                                    let y = offset_y + viewport_height - scaled_height;
                                    

                                    // let mut fading = None;

                                    let mut alpha = last_displayed_characters_fading.unwrap_or(1.0);
                                    let mut old_displayed_character: Option<&DisplayedCharacter> = None;

                                    if last_displayed_characters_fading.is_some() {
                                        if let Some(last_characters) = &last_displayed_characters {
                                            if let Some(old_character) = last_characters.iter().find(|c| c.name == character.name) {
                                                old_displayed_character = Some(&old_character);
                                                if old_character.emotion == character.emotion {
                                                    alpha = 1.0;
                                                }
                                            }
                                        }
                                    }


                                    canvas.draw(image, DrawParam::default()
                                        .scale([if character.mirrored { -image_scale } else { image_scale }, image_scale])
                                        .dest([x + scaled_width, y])
                                        .color([1.0, 1.0, 1.0, alpha]));

                                    // draw_image_with_optional_hover(
                                    //     canvas,
                                    //     &shaders.dialogue_glow_shader,
                                    //     image,
                                    //     if character.mirrored { -image_scale } else { image_scale },
                                    //     image_scale,
                                    //     x + scaled_width,
                                    //     y,
                                    //     &current_dialogue.name.to_lowercase() == &character.name.to_lowercase() && alpha >= 1.0,
                                    //     hover_outer_size,
                                    //     graphics::Color::new(1.0, 1.0, 1.0, alpha),
                                    //     graphics::Color::new(1.0, 1.0, 1.0, alpha)
                                    //     );

                                    if old_displayed_character.is_some() && last_displayed_characters_fading.is_some() {
                                        match check_image_cache(image_cache, ctx, &old_displayed_character.unwrap().image_path) {
                                            Ok(image) => {     
                                            let image_height = image.height() as f32;
                                            let target_height = viewport_height * 0.85 * character_height_ratio;
                                            let image_scale = target_height / image_height;

                                            canvas.draw(image, DrawParam::default()
                                                .scale([if character.mirrored { -image_scale } else { image_scale }, image_scale])
                                                .dest([x + scaled_width, y])
                                                .color([1.0, 1.0, 1.0, 1.0 - alpha]));
                                        // draw_image_with_optional_hover(
                                        //     canvas,
                                        //     &shaders.dialogue_glow_shader,
                                        //     image,
                                        //     if character.mirrored { -image_scale } else { image_scale },
                                        //     image_scale,
                                        //     x + scaled_width,
                                        //     y,
                                        //     &current_dialogue.name.to_lowercase() == &character.name.to_lowercase(),
                                        //     5.0 * image_scale,
                                        //     graphics::Color::new(1.0, 1.0, 1.0, 1.0 - alpha),
                                        //     graphics::Color::new(1.0, 1.0, 1.0, 1.0 - alpha)
                                        //     );

                                        },
                                            Err(e) => {            
                                                println!("Error loading character image {}: {}", &old_displayed_character.unwrap().image_path, e);
                                            }
                                        }
                                    }

                                },
                                Err(e) => {            
                                    println!("Error loading character image {}: {}", character.image_path, e);
                                }
                            }

                        
                        }
                    }
                }

            }
        

}


fn get_character_image_path(name: &str, outfit: &str, emotion: &mut String, old_emotion: Option<&str>) -> String {
    let mut image_path = format!("/characters/{}/{}/{}.webp", 
    name, 
    outfit, 
    emotion);
    if name.contains("/") {
        return format!("/characters/{}.webp", name);
    }

    let check_path = format!("resources{}", image_path);
    if !Path::new(&check_path).exists() {
        let mut found_alternative = false;

        // Check for alternative emotions in the same group
        if let Some(alternatives) = EMOTIONS_MAP.get(emotion.as_str()) {
            for alt_emotion in alternatives {
                let alt_path = format!("/characters/{}/{}/{}.webp", name, outfit, alt_emotion);
                let alt_check_path = format!("resources{}", alt_path);
                
                if Path::new(&alt_check_path).exists() {
                    *emotion = alt_emotion.to_string();
                    image_path = alt_path;
                    found_alternative = true;
                    break;
                }
            }
        }

        if !found_alternative {
            *emotion = "neutral".to_string();
            image_path = format!("/characters/{}/{}/{}.webp", 
                name, 
                outfit, 
                emotion);
        }
    }
        
    if let Some(old) = old_emotion {

        if old == emotion.as_str() && old == "neutral" {
            let alt_path = format!("/characters/{}/{}/{}.webp", name, outfit, "speaking");
            let alt_check_path = format!("resources{}", alt_path);
            if Path::new(&alt_check_path).exists() {
                image_path = alt_path;
                *emotion = "speaking".to_string();
                return image_path;
            }
        } else if old == emotion.as_str() && old == "speaking" {
            *emotion = "neutral".to_string();
            image_path = format!("/characters/{}/{}/{}.webp", 
                name, 
                outfit, 
                "neutral");
            return image_path;
        }

    }

    image_path
}

fn dialogue_script_paths(root: impl AsRef<Path>) -> Vec<std::path::PathBuf> {
    let mut paths: Vec<_> = walkdir::WalkDir::new(root)
        .into_iter()
        .filter_map(Result::ok)
        .filter(|entry| entry.file_type().is_file())
        .map(|entry| entry.into_path())
        .filter(|path| path.extension().and_then(|ext| ext.to_str()) == Some("txt"))
        .collect();
    paths.sort();
    paths
}

pub struct LintReport {
    pub files: usize,
    pub errors: Vec<String>,
    pub warnings: Vec<String>,
}

// Full linter behind `game --lint`: everything --check-dialogue verifies (parse errors, unknown
// directives, malformed arguments, duplicate labels, unresolved jump targets) plus checks that
// every referenced asset actually exists on disk — scene images, character sprites, backgrounds,
// props, movies and audio — across every branch of every script, including ones a play-through
// might never reach.
pub fn lint_dialogue_scripts(root: impl AsRef<Path>, player: &Player) -> LintReport {
    let paths = dialogue_script_paths(root);
    let mut report = LintReport { files: paths.len(), errors: Vec::new(), warnings: Vec::new() };

    for path in &paths {
        let path_text = path.to_string_lossy();
        let mut movies = Vec::new();
        let (sequence, ..) = match DialogueSequence::from_file(&path_text, player, &mut movies) {
            Ok(parsed) => parsed,
            Err(error) => {
                report.errors.push(error.to_string());
                continue;
            }
        };

        // Labels and jumps.
        let mut labels = std::collections::HashSet::new();
        for dialogue in &sequence.initial_dialogues {
            if let Some(label) = &dialogue.label {
                if !labels.insert(label.clone()) {
                    report.errors.push(format!("{}: duplicate label '{}'", path.display(), label));
                }
            }
        }
        for dialogue in &sequence.initial_dialogues {
            for jump in &dialogue.jumps {
                if !labels.contains(&jump.target) {
                    report.errors.push(format!(
                        "{}: jump target '{}' does not exist",
                        path.display(), jump.target
                    ));
                }
            }
        }

        // Referenced assets. Choice branches are walked too — their lines never appear in the
        // main vector until picked.
        let mut asset_paths: std::collections::BTreeSet<(String, String)> = std::collections::BTreeSet::new();
        let mut collect = |dialogue: &Dialogue| {
            if let Some(scene) = &dialogue.scene_image {
                asset_paths.insert((scene.clone(), "scene".to_string()));
            }
            if let Some(background) = &dialogue.background {
                asset_paths.insert((format!("/backgrounds/{}.webp", background), "background".to_string()));
            }
            if let Some(props) = &dialogue.props {
                for prop in props {
                    asset_paths.insert((format!("/props/{}.webp", prop), "prop".to_string()));
                }
            }
            if let Some(audio) = &dialogue.audio {
                asset_paths.insert((audio.audio_path.clone(), "audio".to_string()));
            }
            if let Some(characters) = &dialogue.displayed_characters {
                for character in characters {
                    asset_paths.insert((character.image_path.clone(), format!("character '{}'", character.name)));
                }
            }
        };
        for dialogue in &sequence.initial_dialogues {
            collect(dialogue);
            if let Some(menu) = &dialogue.choice_menu {
                for option in &menu.choices {
                    collect(&option.choice_dialogue);
                    collect(&option.response_dialogue);
                }
            }
        }
        for movie in &movies {
            for movie_path in &movie.movie_paths {
                asset_paths.insert((movie_path.clone(), "movie".to_string()));
            }
        }
        for (asset, kind) in asset_paths {
            let on_disk = format!("resources{}", asset);
            if !Path::new(&on_disk).exists() {
                report.errors.push(format!("{}: missing {} file {}", path.display(), kind, on_disk));
            }
        }

        // Speakers without a configured height render at the default — usually a typo'd name.
        for dialogue in &sequence.initial_dialogues {
            if let Some(characters) = &dialogue.displayed_characters {
                for character in characters {
                    let name = character.name.to_lowercase();
                    if !name.contains('/') && !CHARACTER_HEIGHTS.contains(&name) {
                        report.warnings.push(format!(
                            "{}: character '{}' has no height in characters.txt (using default)",
                            path.display(), name
                        ));
                    }
                }
            }
        }
    }

    report.warnings.sort();
    report.warnings.dedup();
    report
}

pub struct PlaythroughReport {
    pub files: usize,
    pub paths_walked: usize,
    pub errors: Vec<String>,
}

// Headless playthrough behind `game --playthrough`: walks every script the way the runtime
// would — honoring $jump/$if against the given player and forking at every choice menu — without
// starting graphics. Catches jump loops, out-of-range movie references, and branch dead ends
// that only appear on paths a human tester didn't click through. Complements the interactive
// --dev-api (which drives the real game) as the CI-friendly half.
pub fn headless_playthrough(root: impl AsRef<Path>, player: &Player) -> PlaythroughReport {
    const MAX_PATHS_PER_FILE: usize = 256;
    const MAX_STEPS_PER_PATH: usize = 10_000;

    let paths = dialogue_script_paths(root);
    let mut report = PlaythroughReport { files: paths.len(), paths_walked: 0, errors: Vec::new() };

    for path in &paths {
        let path_text = path.to_string_lossy();
        let mut movies = Vec::new();
        let (sequence, ..) = match DialogueSequence::from_file(&path_text, player, &mut movies) {
            Ok(parsed) => parsed,
            Err(error) => {
                report.errors.push(error.to_string());
                continue;
            }
        };
        if sequence.initial_dialogues.is_empty() {
            report.errors.push(format!("{}: contains no dialogue instructions", path.display()));
            continue;
        }

        // DFS over choice branches; each stack entry is a full (spliced) dialogue vector plus
        // the index to continue from.
        let mut stack: Vec<(Vec<Dialogue>, usize)> = vec![(sequence.initial_dialogues.clone(), 0)];
        let mut file_paths = 0usize;
        let mut budget_exhausted = false;

        while let Some((mut dialogues, mut index)) = stack.pop() {
            if file_paths >= MAX_PATHS_PER_FILE {
                budget_exhausted = true;
                break;
            }
            let mut steps = 0usize;
            loop {
                steps += 1;
                if steps > MAX_STEPS_PER_PATH {
                    report.errors.push(format!(
                        "{}: aborted after {} steps at instruction {} (jump loop?)",
                        path.display(), MAX_STEPS_PER_PATH, index
                    ));
                    break;
                }

                let dialogue = &dialogues[index];
                if let Some(movie_scene) = dialogue.movie_scene {
                    if movie_scene >= movies.len() {
                        report.errors.push(format!(
                            "{}: instruction {} references movie scene {} but only {} exist",
                            path.display(), index, movie_scene, movies.len()
                        ));
                    }
                }

                if let Some(menu) = &dialogues[index].choice_menu {
                    // Fork: continue this walk with option 0, queue the rest.
                    let option_count = menu.choices.len();
                    for option in 1..option_count {
                        let mut fork = dialogues.clone();
                        splice_choice(&mut fork, index, option);
                        stack.push((fork, index));
                    }
                    splice_choice(&mut dialogues, index, 0);
                    // The spliced-in choice line replaces the menu at the same index; the walk
                    // continues from it like the runtime does.
                }

                match evaluate_jumps(&dialogues, index, player) {
                    Some(target) => index = target,
                    None => index += 1,
                }
                if index >= dialogues.len() {
                    file_paths += 1;
                    break;
                }
            }
        }

        if budget_exhausted {
            println!(
                "note: {} has more than {} branch combinations; walked the first {}",
                path.display(), MAX_PATHS_PER_FILE, MAX_PATHS_PER_FILE
            );
        }
        report.paths_walked += file_paths;
    }

    report
}

/// Parse every dialogue source without starting the graphics runtime. This is intentionally usable
/// from CI and editors through `game --check-dialogue`.
pub fn validate_dialogue_scripts(
    root: impl AsRef<Path>,
    player: &Player,
) -> Result<usize, Vec<String>> {
    let mut paths: Vec<_> = walkdir::WalkDir::new(root)
        .into_iter()
        .filter_map(Result::ok)
        .filter(|entry| entry.file_type().is_file())
        .map(|entry| entry.into_path())
        .filter(|path| path.extension().and_then(|ext| ext.to_str()) == Some("txt"))
        .collect();
    paths.sort();

    let mut errors = Vec::new();
    for path in &paths {
        let path_text = path.to_string_lossy();
        let mut movies = Vec::new();
        match DialogueSequence::from_file(&path_text, player, &mut movies) {
            Ok((sequence, ..)) => {
                let mut labels = std::collections::HashSet::new();
                for dialogue in &sequence.initial_dialogues {
                    if let Some(label) = &dialogue.label {
                        if !labels.insert(label.clone()) {
                            errors.push(format!("{}: duplicate label '{}'", path.display(), label));
                        }
                    }
                }
                for dialogue in &sequence.initial_dialogues {
                    for jump in &dialogue.jumps {
                        if !labels.contains(&jump.target) {
                            errors.push(format!(
                                "{}: jump target '{}' does not exist",
                                path.display(), jump.target
                            ));
                        }
                    }
                }
            }
            Err(error) => errors.push(error.to_string()),
        }
    }

    if errors.is_empty() {
        Ok(paths.len())
    } else {
        Err(errors)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::player::default_player;

    // Verifies $label / $jump / $if parse correctly and that jump evaluation resolves labels.
    #[test]
    fn parse_flow_control_directives() {
        let script = r#"
mc neutral "Start line"
$if money >= 100 jump rich
mc neutral "You're broke"
$jump end
$label rich
mc neutral "You're rich"
$label end
mc neutral "The end"
"#;
        let path = "target/test_flow_control.txt";
        std::fs::write(path, script).unwrap();

        let player = default_player();
        let mut movies: Vec<MoviePlaying> = Vec::new();
        let (sequence, ..) = DialogueSequence::from_file(path, &player, &mut movies).unwrap();

        assert_eq!(sequence.dialogues.len(), 4, "four dialogue lines expected");
        assert_eq!(sequence.dialogues[0].jumps.len(), 1, "$if attaches to the line before it");
        assert!(sequence.dialogues[0].jumps[0].condition.is_some());
        assert_eq!(sequence.dialogues[1].jumps.len(), 1, "$jump attaches to the line before it");
        assert!(sequence.dialogues[1].jumps[0].condition.is_none());
        assert_eq!(sequence.dialogues[2].label.as_deref(), Some("rich"));
        assert_eq!(sequence.dialogues[3].label.as_deref(), Some("end"));

        // Conditional jump: only taken when the player is rich.
        let expected = if player.player_stats.money >= 100 { Some(2) } else { None };
        assert_eq!(evaluate_jumps(&sequence.dialogues, 0, &player), expected);

        // Unconditional jump from "You're broke" goes to the end label.
        assert_eq!(evaluate_jumps(&sequence.dialogues, 1, &player), Some(3));

        // A rich player takes the conditional jump.
        let mut rich = default_player();
        rich.player_stats.money = 500;
        assert_eq!(evaluate_jumps(&sequence.dialogues, 0, &rich), Some(2));
    }

    // Malformed $if lines must produce a readable error, not a panic or silent skip.
    #[test]
    fn bad_if_directive_errors() {
        let script = "mc neutral \"Hello\"\n$if frobnicate >= 3 jump nowhere\n";
        let path = "target/test_bad_if.txt";
        std::fs::write(path, script).unwrap();

        let player = default_player();
        let mut movies: Vec<MoviePlaying> = Vec::new();
        let result = DialogueSequence::from_file(path, &player, &mut movies);
        assert!(result.is_err(), "unknown $if subject should be a parse error");
    }

    #[test]
    fn malformed_directives_are_rejected_without_panicking() {
        assert!(validate_script_instruction(&["$change_emotion", "mc"]).is_err());
        assert!(validate_script_instruction(&["$character_activation", "home", "room", "1"]).is_err());
        assert!(validate_script_instruction(&["$mvoie", "intro"]).is_err());
        assert!(validate_script_instruction(&["$movie", "intro", "$limit", "soon"]).is_err());
    }

    #[test]
    fn movie_paths_modifiers_and_speaker_compile_independently() {
        let player = default_player();
        let location = Some("room".to_string());
        let building = Some("home".to_string());
        let parts = vec![
            "$movie",
            "intro/base",
            "+",
            "intro/cut",
            "$limit",
            "5",
            "mc",
            "\"Hello",
            "there\"",
            "$no_loop",
        ];
        validate_script_instruction(&parts).unwrap();
        let mut movies = Vec::new();
        let outfits = HashMap::new();
        let aliases = HashMap::new();
        let ctx = ParseContext {
            player: &player,
            dialogue_path: "resources/dialogues/test.txt",
            new_location: &location,
            new_building: &building,
            time: 0,
            background: None,
            props: None,
            name_reveal: None,
            input_audio: None,
            alt_outfits: &outfits,
            aliases: &aliases,
        };
        let dialogue = parse_movie_dialogue(&parts, ctx, &mut movies);

        assert_eq!(dialogue.name, "mc");
        assert_eq!(dialogue.text, "Hello there");
        assert_eq!(movies[0].movie_paths.len(), 2);
        assert_eq!(movies[0].max_movie_seconds, Some(5.0));
        assert!(!movies[0].double_loop_movie);
    }

    #[test]
    fn repository_dialogue_library_validates() {
        let player = default_player();
        let count = validate_dialogue_scripts("resources/dialogues", &player).unwrap();
        assert!(count > 0);
    }

    // Save on an unchanged script must replay exactly: same choice indices, same consequences,
    // same resume position.
    #[test]
    fn unchanged_script_save_replays_exactly() {
        let script = r#"
mc neutral "Intro"
$label decision
$choices 2

mc neutral "Take the rose"
mc neutral "You took the rose"
mina love 5

mc neutral "Refuse it"
mc neutral "You refused"
mina love -5

$label after
mc neutral "Continuing"
mc neutral "The end"
"#;
        let path = "target/test_save_exact.txt";
        std::fs::write(path, script).unwrap();
        let player = default_player();
        let mut movies = Vec::new();
        let (sequence, ..) = DialogueSequence::from_file(path, &player, &mut movies).unwrap();

        // Simulate playing: pick option 0 at the menu (index 1), then stand on the last line.
        let menu_idx = sequence.dialogues.iter().position(|d| d.choice_menu.is_some()).unwrap();
        let mut spliced = sequence.initial_dialogues.clone();
        splice_choice(&mut spliced, menu_idx, 0);
        let history = vec![(menu_idx, 0)];
        let position = spliced.len() - 1;
        let (anchor_label, anchor_offset) = nearest_label_at_or_before(&spliced, position);
        let saved = SavedDialogue {
            current_dialogue_index: position,
            choices_history: history.clone(),
            dialogue_file_path: path.to_string(),
            saved_quest_item_id: None,
            saved_quest_character: None,
            script_hash: script_file_hash(path),
            anchor_label,
            anchor_offset,
            choice_anchors: build_save_anchors(&sequence.initial_dialogues, &history),
        };

        let mut reloaded = sequence.initial_dialogues.clone();
        let resolved = resolve_saved_dialogue(&mut reloaded, &saved);
        assert!(resolved.recovery_note.is_none(), "unchanged script must not need recovery");
        assert_eq!(resolved.choices_history, history);
        assert_eq!(resolved.current_index, position);
        assert_eq!(reloaded[menu_idx].text, "Take the rose");
        assert_eq!(resolved.replayed_consequences.len(), 1);
        assert_eq!(resolved.replayed_consequences[0].change, 5);
    }

    // The whole point of the anchors: edit the script after saving (insert lines before the
    // menu, reorder the options) and the save must still resolve the same choice by label +
    // option text and resume at the same labeled position.
    #[test]
    fn edited_script_save_recovers_via_labels() {
        let v1 = r#"
mc neutral "Intro"
$label decision
$choices 2

mc neutral "Take the rose"
mc neutral "You took the rose"
mina love 5

mc neutral "Refuse it"
mc neutral "You refused"
mina love -5

$label after
mc neutral "Continuing"
mc neutral "The end"
"#;
        // v2: two new lines up front, options reordered, a third option added, and an extra
        // line inside the "after" section before the resume point.
        let v2 = r#"
mc neutral "Brand new opening line"
mc neutral "Another new line"
mc neutral "Intro"
$label decision
$choices 3

mc neutral "Walk away"
mc neutral "You walked away"
mina love -10

mc neutral "Refuse it"
mc neutral "You refused"
mina love -5

mc neutral "Take the rose"
mc neutral "You took the rose"
mina love 5

$label after
mc neutral "Continuing"
mc neutral "The end"
"#;
        let path = "target/test_save_recovery.txt";
        std::fs::write(path, v1).unwrap();
        let player = default_player();
        let mut movies = Vec::new();
        let (sequence_v1, ..) = DialogueSequence::from_file(path, &player, &mut movies).unwrap();

        // Save taken in v1: picked "Take the rose" (option 0), resting on the final line.
        let menu_idx_v1 = sequence_v1.dialogues.iter().position(|d| d.choice_menu.is_some()).unwrap();
        let mut spliced_v1 = sequence_v1.initial_dialogues.clone();
        splice_choice(&mut spliced_v1, menu_idx_v1, 0);
        let history = vec![(menu_idx_v1, 0)];
        let position_v1 = spliced_v1.len() - 1;
        let (anchor_label, anchor_offset) = nearest_label_at_or_before(&spliced_v1, position_v1);
        let saved = SavedDialogue {
            current_dialogue_index: position_v1,
            choices_history: history.clone(),
            dialogue_file_path: path.to_string(),
            saved_quest_item_id: None,
            saved_quest_character: None,
            script_hash: script_file_hash(path),
            anchor_label,
            anchor_offset,
            choice_anchors: build_save_anchors(&sequence_v1.initial_dialogues, &history),
        };

        // The script is edited after the save.
        std::fs::write(path, v2).unwrap();
        let mut movies = Vec::new();
        let (sequence_v2, ..) = DialogueSequence::from_file(path, &player, &mut movies).unwrap();
        let mut reloaded = sequence_v2.initial_dialogues.clone();
        let resolved = resolve_saved_dialogue(&mut reloaded, &saved);

        // The choice re-resolved to the same option ("Take the rose"), now at index 2.
        assert_eq!(resolved.choices_history.len(), 1);
        let (menu_idx_v2, option_idx_v2) = resolved.choices_history[0];
        assert_eq!(option_idx_v2, 2, "option should be re-matched by text, not raw index");
        assert_eq!(reloaded[menu_idx_v2].text, "Take the rose");
        assert_eq!(resolved.replayed_consequences[0].change, 5);

        // The resume position re-anchored to $label after + offset -> still "The end".
        let resume = resolved.current_index.min(reloaded.len() - 1);
        assert_eq!(reloaded[resume].text, "The end");
    }

    // A legacy save (no anchors, hash 0) on an unchanged script must land where it always did.
    #[test]
    fn legacy_save_still_resolves() {
        let script = "mc neutral \"One\"\nmc neutral \"Two\"\nmc neutral \"Three\"\n";
        let path = "target/test_save_legacy.txt";
        std::fs::write(path, script).unwrap();
        let player = default_player();
        let mut movies = Vec::new();
        let (sequence, ..) = DialogueSequence::from_file(path, &player, &mut movies).unwrap();

        let saved = SavedDialogue::from_legacy(2, Vec::new(), path.to_string(), None, None);
        let mut reloaded = sequence.initial_dialogues.clone();
        let resolved = resolve_saved_dialogue(&mut reloaded, &saved);
        assert_eq!(resolved.current_index, 2);
        assert_eq!(reloaded[resolved.current_index].text, "Three");
    }
}
