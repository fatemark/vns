//! The dialogue screen: script parsing, the running sequence, and the presentation on top of it.
//!
//! The module is split along the lifecycle of a script:
//!
//! - [`parser`]   — `.txt` script -> `Dialogue` vector and sequence-level rewards
//! - [`runtime`]  — the live sequence: advancing, rewinding, committing rewards, hot reload
//! - [`transitions`] — flow control and the fade rules that gate scene/audio/location changes
//! - [`events`]   — `GameState` wiring: per-frame update and input
//! - [`render`]   — drawing the dialogue box, cast, buttons and outcome reveal
//! - [`cast`]     — which characters are on stage and where their sprites land
//! - [`text`]     — placeholder interpolation, casing and the history backlog
//! - [`save`]     — snapshotting a position and re-anchoring it onto an edited script
//! - [`lint`]     — offline script tooling (asset reports, validation, headless playthrough)
//!
//! Types shared by more than one of those live here, so every submodule can reach their fields.

mod cast;
mod effects;
mod events;
mod lint;
mod parser;
mod render;
mod runtime;
mod save;
mod text;
mod transitions;

#[cfg(test)]
mod tests;

// The submodules form one logical module; re-export their items so siblings (and the rest of the
// crate) keep seeing a flat `dialogue::` namespace.
pub(crate) use cast::*;
pub(crate) use effects::*;
pub(crate) use lint::*;
pub(crate) use parser::*;
pub(crate) use render::*;
pub(crate) use save::*;
pub(crate) use text::*;
pub(crate) use transitions::*;

use ggez::event;
use ggez::graphics::{self, DrawParam, Drawable};
use ggez::input::keyboard::KeyCode;
use ggez::input::keyboard::KeyInput;
use ggez::{Context, GameResult};
use rand::Rng;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::Path;
use std::sync::LazyLock;

use crate::audio_manager::AudioCommand;
use crate::constants::{background_height, background_width};
use crate::image_cache::ImageCache;
use crate::interactions::DialogueLaunch;
use crate::locations::{add_disabled_gateway, remove_disabled_gateway, DisabledGateway};
use crate::message_script::{trigger_message_script, validate_message_script};
use crate::minigame::MiniGameId;
use crate::minigamestate::{MiniGameOptions, MiniGameReturnTarget};
use crate::phone_apps::messages::{receive_message, Message, MessageExtras};
use crate::player::{
    add_player_items, alter_player_names, alter_player_words, CharacterActivation,
    CharacterPresence, InteractionOverride, InteractionRepeat, Player,
};
use crate::progress::{apply_consequences, check_color, set_number_true};
use crate::quests::{
    add_quest_item_to_quest_with_condition, add_quest_to_quests_with_condition, check_active_quest,
    increase_progress, Item, Quest, QuestItem,
};
use crate::reward::{
    lowest_possible_reward, parse_reward_value, roll_reward, Consequence, OutcomeEntry,
    OutcomeReveal, OutcomeRevealPhase, ResourceReward, RewardRandomDefaults, RewardRandomization,
};
use crate::script_ir::{
    apply_variable_sets, compile_instruction, parse_condition_expr,
    validate_consequence_instruction, ConditionExpr, DialogueBoxStyle, DialogueJump, FlowTarget,
    ScriptInstruction, VariableSet,
};
use crate::script_text::{tokenize_line, unquote, TextEffect, TextSegment};
use crate::ui_draw::Viewport;
use crate::{
    check_image_cache, GameState, GameStateType, MovieAudioTrack, MoviePlaying, MusicType, Shaders,
    UIChange,
};

const DISPLAYED_CHARACTERS_FADE_SPEED: f32 = 1.0;
// Fraction of the cross-fade a character takes to slide from its old stage slot to its new one.
// Shorter than the fade so movement reads as a deliberate step rather than tracking the dissolve.
const DISPLAYED_CHARACTERS_MOVE_FRACTION: f32 = 0.6;

// Character presentation metadata is compiled with the rest of the developer configuration.
pub struct CharacterHeights {
    map: HashMap<String, f32>,
    dialogue_boxes: HashMap<String, String>,
    default_dialogue_box: String,
    pub default_height: f32,
    pub tallest: f32,
}

impl CharacterHeights {
    pub fn height(&self, name: &str) -> f32 {
        self.map
            .get(&name.to_lowercase())
            .copied()
            .unwrap_or(self.default_height)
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
    let config = &crate::game_config::get().characters;
    let mut map = HashMap::new();
    let mut dialogue_boxes = HashMap::new();
    for character in &config.characters {
        let height = character.height.unwrap_or(config.default_height);
        let dialogue_box = character
            .dialogue_box
            .clone()
            .unwrap_or_else(|| config.default_dialogue_box.clone());
        for id in std::iter::once(&character.id).chain(character.aliases.iter()) {
            map.insert(id.to_lowercase(), height);
            dialogue_boxes.insert(id.to_lowercase(), dialogue_box.clone());
        }
    }
    let tallest = map
        .values()
        .fold(config.default_height, |tallest, &height| {
            tallest.max(height)
        });
    CharacterHeights {
        map,
        dialogue_boxes,
        default_dialogue_box: config.default_dialogue_box.clone(),
        default_height: config.default_height,
        tallest,
    }
});

static EMOTIONS_MAP: LazyLock<HashMap<String, Vec<String>>> = LazyLock::new(|| {
    let mut result = HashMap::new();
    for group in &crate::game_config::get().characters.emotion_fallback_groups {
        for emotion in group {
            result.insert(
                emotion.clone(),
                group
                    .iter()
                    .filter(|candidate| *candidate != emotion)
                    .cloned()
                    .collect(),
            );
        }
    }
    result
});

// A dialogue screen going away is the natural moment to persist any batched seen-text marks.
impl Drop for DialogueState {
    fn drop(&mut self) {
        crate::seen_history::flush();
    }
}

pub struct DialogueState {
    dialogue: Option<String>,
    current_dialogue_sequence: Option<DialogueSequence>,
    current_dialogue_index: usize,
    dialogue_file_path: String,
    buttons: Vec<Button>,
    requested_state: Option<GameStateType>,
    dev_mode: bool,
    pending_audio_commands: Vec<AudioCommand>,
    quest_character: String,
    play_quest_dialogue: bool,
    last_displayed_characters: Option<Vec<DisplayedCharacter>>,
    last_displayed_characters_fading: Option<f32>,
    quest_item_id: i32,
    updated_location: Option<String>,
    updated_building: Option<String>,
    updated_time: Option<u8>,
    pub movie_scenes: Option<Vec<MoviePlaying>>,
    play_movie_scene: Option<usize>,
    background: Option<String>,
    // What the reveal shows when the dialogue ends, and where it leaves the player.
    outcome: PendingOutcome,
    flow: FlowOutcome,
    changing_name: bool,
    input_time: f32,
    display_input_cursor: bool,
    stop_playing_movie: bool,
    dirty: bool,
    music_change: Option<MusicType>,
    scene_fade: Option<f32>,
    scene_fade_timing: Option<(f32, f32)>,
    // Dialogue that was actually visible before the current forward transition. This differs
    // from `current_dialogue_index - 1` when script flow reaches the current line through a jump.
    transition_from_dialogue_index: Option<usize>,
    cutaway_elapsed: f32,
    dialogue_text_fade: Option<f32>,
    selected_choice_index: Option<usize>,
    // Filesystem state of the root script and all transitive includes.
    compiled_source_stamps: Vec<ScriptSourceStamp>,
    reload_check_timer: f32,
    script_error: Option<String>,
    // $call return stack: where each $return resumes.
    call_stack: Vec<CallFrame>,
    // Rollback trail: one entry per line left while moving forward, holding the state from
    // before leaving it. Back pops an entry and restores it, which also undoes the line's
    // effects. Script flow is not linear, so Back must follow this trail rather than `index - 1`.
    history: Vec<HistoryEntry>,
    // (real option index, screen rect) of each visible choice as drawn last frame; hover
    // tracking reads these so hidden options can never be highlighted or clicked.
    choice_hover_rects: Vec<(usize, graphics::Rect)>,
    // Auto-advance: seconds since the current line finished revealing.
    auto_advance_timer: f32,
    // Whether a voice line is still playing (from the shell's audio); auto-advance waits for it.
    voice_playing: bool,
    // Unconsumed mouse-wheel travel (see mouse_wheel_event).
    wheel_accumulator: f32,
    // Dialogue history: (display name, plain text) of every line the player has passed.
    backlog: Vec<(String, String)>,
    backlog_open: bool,
    // How many entries up from the newest the backlog view is scrolled.
    backlog_scroll: usize,
    // Typewriter reveal: seconds since the current line appeared, and whether a click asked
    // for the rest of the text immediately.
    reveal_elapsed: f32,
    reveal_skip: bool,
    dialogue_layout_dev_mode: bool,
    dialogue_dev_selection: Option<DialogueDevSelection>,
    dialogue_dev_dragging: bool,
    dialogue_dev_name_rect: Option<graphics::Rect>,
    dialogue_dev_text_rect: Option<graphics::Rect>,
    // Save/load requests for MainState to fulfill (thumbnail capture happens there).
    menu_request: Option<DialogueMenuRequest>,
    outcome_reveal: Option<OutcomeReveal>,
}

fn configured_color(color: [f32; 4], alpha: f32) -> graphics::Color {
    graphics::Color::new(color[0], color[1], color[2], color[3] * alpha)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum DialogueDevSelection {
    Name,
    Text,
}

// A compiled script. Choice options are lowered into ordinary lines placed right after their
// menu (`Dialogue::option_of`), so the vector never changes while it is being read: labels stay
// put, `$return` indices stay valid, and a menu can be reached again by jumping to it.
#[derive(Clone)]
pub(crate) struct DialogueSequence {
    dialogues: Vec<Dialogue>,
    source_files: Vec<String>,
    // Soft problems found while parsing (file:line prefixed), reported by --lint.
    warnings: Vec<String>,
}

// Rollback state captured when the reader leaves a line.
#[derive(Clone)]
pub(crate) struct HistoryEntry {
    index: usize,
    player: Player,
    call_stack: Vec<CallFrame>,
    outcome: PendingOutcome,
    flow: FlowOutcome,
    backlog_len: usize,
}

// How many lines Back can undo.
const HISTORY_LIMIT: usize = 200;

#[derive(Clone, Debug)]
pub(crate) struct InteractionClear {
    pub(crate) character: String,
    pub(crate) building: String,
    pub(crate) location: String,
}

#[derive(Clone, Debug)]
pub(crate) enum PresenceRemoval {
    Character(String),
    Scoped {
        character: String,
        building: String,
        location: String,
    },
    Id(String),
}

#[derive(Clone, Debug)]
pub(crate) struct ParsedQuestItem {
    item: QuestItem,
    activation_condition: Option<ConditionExpr>,
    staging: Option<crate::quests::QuestStepStaging>,
}

#[derive(Clone, Debug)]
pub(crate) struct ParsedQuest {
    quest: Quest,
    activation_condition: Option<ConditionExpr>,
    staging: Option<crate::quests::QuestStepStaging>,
}

#[derive(Clone, Debug)]
pub(crate) enum PhoneMessageReward {
    Simple(Box<Message>),
    IncomingScript(String),
    OutgoingScript(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ScriptSourceStamp {
    path: String,
    modified: Option<std::time::SystemTime>,
    len: Option<u64>,
}

fn source_stamps(paths: &[String]) -> Vec<ScriptSourceStamp> {
    paths
        .iter()
        .map(|path| {
            let metadata = std::fs::metadata(path).ok();
            ScriptSourceStamp {
                path: path.clone(),
                modified: metadata
                    .as_ref()
                    .and_then(|metadata| metadata.modified().ok()),
                len: metadata.as_ref().map(std::fs::Metadata::len),
            }
        })
        .collect()
}

fn resolve_cutaway_facade(building: &str, art: &str) -> Option<String> {
    let mut files = Vec::with_capacity(4);
    if art != "default" {
        files.extend([format!("{}.webp", art), format!("{}.png", art)]);
    }
    files.extend(["default.webp".to_string(), "default.png".to_string()]);
    files.into_iter().find_map(|file| {
        let runtime_path = format!("/locations/{}/facade/{}", building, file);
        crate::paths::game_path(&runtime_path)
            .is_file()
            .then_some(runtime_path)
    })
}

// A theme whose image background has nothing to draw falls back to the drawn built-in, so a
// missing or misnamed asset degrades to a readable box instead of bare text.
fn effective_dialogue_box_style(
    requested: DialogueBoxStyle,
    image_available: bool,
) -> DialogueBoxStyle {
    let needs_image = matches!(
        requested.theme().background,
        crate::game_config::DialogueThemeBackground::Image { .. }
    );
    if needs_image && !image_available {
        DialogueBoxStyle::DRAWN
    } else {
        requested
    }
}

// Effective layout for a theme: developer_config.json override first (where the in-game
// editor writes), then the theme's shipped `layout` block, then the LIVE layout of the classic
// family its background resembles — so a theme with no layout of its own inherits the tuned
// drawn/custom geometry instead of the untuned compiled-in defaults.
fn configured_dialogue_layout(
    config: &crate::settings::DeveloperConfig,
    style: DialogueBoxStyle,
) -> crate::settings::DialogueLayoutConfig {
    if style == DialogueBoxStyle::DRAWN {
        return config.drawn_dialogue.layout.clone();
    }
    if style == DialogueBoxStyle::CUSTOM {
        return config.custom_dialogue.layout.clone();
    }
    if let Some(layout) = config.theme_layouts.get(style.name()) {
        return layout.clone();
    }
    let theme = style.theme();
    if let Some(layout) = &theme.layout {
        return layout.clone();
    }
    match theme.background {
        crate::game_config::DialogueThemeBackground::Image { .. } => {
            config.custom_dialogue.layout.clone()
        }
        _ => config.drawn_dialogue.layout.clone(),
    }
}

fn configured_dialogue_layout_mut(
    config: &mut crate::settings::DeveloperConfig,
    style: DialogueBoxStyle,
) -> &mut crate::settings::DialogueLayoutConfig {
    if style == DialogueBoxStyle::DRAWN {
        return &mut config.drawn_dialogue.layout;
    }
    if style == DialogueBoxStyle::CUSTOM {
        return &mut config.custom_dialogue.layout;
    }
    // Editing a named theme seeds its developer override from the currently effective layout,
    // so the first nudge in the editor starts from what is on screen.
    let seed = configured_dialogue_layout(config, style);
    config
        .theme_layouts
        .entry(style.name().to_string())
        .or_insert(seed)
}

#[derive(Clone, Debug)]
pub struct Dialogue {
    pub text: String,
    pub name: String,
    character_emotion: String,
    image_scale: f32,
    image_offset_x: f32,
    image_offset_y: f32,
    dialogue_box_style: DialogueBoxStyle,
    choice_menu: Option<ChoiceMenu>,
    scene_image: Option<String>,
    cutaway: bool,
    pub audio: Vec<AudioCommand>,
    displayed_characters: Option<Vec<DisplayedCharacter>>,
    new_location: Option<String>,
    new_building: Option<String>,
    time: u8,
    pub movie_scene: Option<usize>,
    background: Option<String>,
    name_change: Option<String>,
    word_change: Option<String>,
    music_change: Option<MusicType>,
    ambience_enabled: bool,
    // Manual looping ambience path relative to resources/sounds/ambient. None uses the normal
    // building/location/time resolution.
    ambience_sound_override: Option<String>,
    props: Option<Vec<String>>,
    name_reveal: Option<Vec<String>>,
    // Script flow control: `$label name` marks the next line; `$jump`/`$if ... jump ...`/`$call`/
    // `$return` attach to the previous line and are evaluated when advancing past it (first
    // passing jump wins). `$set` and effects also attach to the previous line and apply just
    // before the jumps are evaluated.
    label: Option<String>,
    jumps: Vec<DialogueJump>,
    // `$set`s and effects written after the line, in source order; never jumps.
    on_leave: Vec<LineOp>,
    // Directives between this line's `$label` (or the start of the script) and the line: they
    // run in order whenever the reader arrives here, however it got here. A passing jump among
    // them redirects the reader right away.
    on_enter: Vec<LineOp>,
    // Set on the two lines each choice option compiles to.
    option_of: Option<OptionSlot>,
    // `$minigame` / `$screen`: a zero-length line that hands the reader to another screen, which
    // returns to the line after it.
    handoff: Option<Handoff>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Handoff {
    MiniGame(MiniGameId),
    // A screen the game registered with `Engine::screen`.
    Screen(String),
}

// Where a lowered choice line sits: option `option` of the menu at `menu`; `step` 0 is the line
// the player picked, 1 the response.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct OptionSlot {
    pub(crate) menu: usize,
    pub(crate) option: usize,
    pub(crate) step: u8,
}

#[derive(Clone, Debug)]
pub(crate) struct DisplayedCharacter {
    name: String,
    emotion: String,
    height_factor: f32,
    image_path: String,
    // Kept separately because image_path may point at a neutral/fallback sprite.
    requested_emotion: String,
    outfit: String,
    mirrored: bool,
}

#[derive(Clone, Debug)]
pub(crate) struct ChoiceMenu {
    choices: Vec<ChoiceOption>,
}

#[derive(Clone, Debug)]
pub(crate) struct ChoiceOption {
    // The option's caption: the text of its choice line.
    text: String,
    // Index of the option's choice line (its response line follows it).
    line: usize,
    // `$if <expr>` line before the choice line: the option is hidden while the condition fails.
    condition: Option<ConditionExpr>,
    // `$if_locked <expr>` line before the choice line: the option stays visible but is greyed
    // out and unselectable while the condition fails — the player sees what they're missing.
    locked_condition: Option<ConditionExpr>,
}

// True while the option's $if_locked gate fails: drawn greyed out, hover and click ignored.
fn option_locked(option: &ChoiceOption, player: &Player) -> bool {
    option
        .locked_condition
        .as_ref()
        .is_some_and(|condition| !condition.eval(player))
}

pub struct Button {
    pub text: String,
    pub rect: graphics::Rect,
    pub action: ButtonAction,
    pub hovered: bool,
}

#[derive(Clone, Debug)]
pub struct GatewayToDisable {
    pub building: String,
    pub location: String,
    pub gateway: String,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ButtonAction {
    Back,
    Save,
    QuickSave,
    Load,
    QuickLoad,
    Menu,
    Skip,
    // Toggle the auto-advance preference.
    Auto,
    // Toggle the dialogue history overlay.
    Log,
}

impl ButtonAction {
    fn from_config_id(id: &str) -> Option<Self> {
        match id {
            "back" => Some(Self::Back),
            "save" => Some(Self::Save),
            "quick_save" => Some(Self::QuickSave),
            "load" => Some(Self::Load),
            "quick_load" => Some(Self::QuickLoad),
            "menu" => Some(Self::Menu),
            "skip" => Some(Self::Skip),
            "auto" => Some(Self::Auto),
            "log" => Some(Self::Log),
            _ => None,
        }
    }
}

// Requests the dialogue screen can't fulfill itself (they need a frame capture for the save
// thumbnail, or a state the dialogue can't construct). MainState drains these each update.
pub enum DialogueMenuRequest {
    QuickSave(SavedDialogue),
    OpenSaveMenu(SavedDialogue),
    OpenLoadMenu(SavedDialogue),
    // Both throw the scene away, so the shell asks first.
    QuickLoad,
    ReturnToTitle,
}

// Every emotion that exists as a sprite for at least one character
// (resources/characters/<name>/<outfit>/<emotion>.webp). This is the game's de-facto emotion
// vocabulary; a scripted emotion outside it (and outside EMOTIONS_MAP) is almost surely a typo.
fn known_emotions() -> &'static std::collections::HashSet<String> {
    static KNOWN: LazyLock<std::collections::HashSet<String>> = LazyLock::new(|| {
        walkdir::WalkDir::new(crate::paths::game_path("characters"))
            .max_depth(3)
            .into_iter()
            .filter_map(Result::ok)
            .filter(|entry| entry.file_type().is_file())
            .filter_map(|entry| {
                let path = entry.into_path();
                if path.extension().and_then(|e| e.to_str()) != Some("webp") {
                    return None;
                }
                path.file_stem()
                    .and_then(|s| s.to_str())
                    .map(|s| s.to_lowercase())
            })
            .collect()
    });
    &KNOWN
}
