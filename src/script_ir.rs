// Typed intermediate representation for dialogue scripts.
//
// `compile_instruction` is the single place that knows directive syntax: it turns one tokenized
// script line into a `ScriptInstruction`. `DialogueSequence::from_file` matches on the result to
// build runtime `Dialogue` structs, hot reload reuses the same compile as its validator, and the
// whole-project script check walks every script with it without needing a `Player` or a
// graphics context.
//
// Directives whose payload depends on parse state (the current displayed characters, location,
// pending audio, ...) compile to marker variants (`Say`, `Movie`, `Stats`, ...); their syntax is
// still fully checked here, but `from_file` builds the payload from the raw tokens with the
// contextual helpers it always used.

use std::cell::Cell;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::minigame::MiniGameId;
use crate::player::Player;
use crate::script_text::unquote;
use crate::MusicType;

/// The random source of scripted outcomes: reward rolls and `chance` conditions. It lives in the
/// player, so Back restores it with everything else and a save stores it. Reading past a line
/// again therefore draws exactly what it drew the first time, instead of re-rolling until the
/// result pleases; a probe walk on a clone of the player draws what the real step will.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ScriptRng {
    seed: u64,
    // Draws taken so far. A Cell so conditions, which only see the player, still advance it.
    draws: Cell<u64>,
}

impl Default for ScriptRng {
    fn default() -> Self {
        Self::seeded(rand::random())
    }
}

impl ScriptRng {
    pub fn seeded(seed: u64) -> Self {
        Self {
            seed,
            draws: Cell::new(0),
        }
    }

    // SplitMix64 over (seed, draw index): self-contained, so a save replays the same rolls on
    // every platform and dependency version.
    pub fn next_u64(&self) -> u64 {
        let draw = self.draws.get();
        self.draws.set(draw.wrapping_add(1));
        let mut z = self
            .seed
            .wrapping_add(draw.wrapping_add(1).wrapping_mul(0x9E37_79B9_7F4A_7C15));
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    /// A roll in 0..100, what `chance` compares against.
    pub fn percent(&self) -> i64 {
        (self.next_u64() % 100) as i64
    }
}

impl rand::RngCore for &ScriptRng {
    fn next_u32(&mut self) -> u32 {
        (ScriptRng::next_u64(self) >> 32) as u32
    }

    fn next_u64(&mut self) -> u64 {
        ScriptRng::next_u64(self)
    }

    fn fill_bytes(&mut self, dest: &mut [u8]) {
        for chunk in dest.chunks_mut(8) {
            let bytes = ScriptRng::next_u64(self).to_le_bytes();
            chunk.copy_from_slice(&bytes[..chunk.len()]);
        }
    }

    fn try_fill_bytes(&mut self, dest: &mut [u8]) -> Result<(), rand::Error> {
        self.fill_bytes(dest);
        Ok(())
    }
}

// A dialogue theme reference: an index into game_config::dialogue_themes(). Names resolve to
// indices while scripts parse; indices are never persisted (saves replay scripts), so config
// edits reordering themes are safe. "drawn" and "custom" are always present as built-ins.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct DialogueBoxStyle(u16);

impl DialogueBoxStyle {
    pub(crate) const DRAWN: Self = Self(crate::game_config::DIALOGUE_THEME_DRAWN);
    pub(crate) const CUSTOM: Self = Self(crate::game_config::DIALOGUE_THEME_CUSTOM);

    pub(crate) fn configured(value: &str) -> Result<Self, String> {
        let name = value.trim().to_ascii_lowercase();
        // The built-ins resolve without touching the config so plain scripts parse anywhere.
        match name.as_str() {
            "drawn" => Ok(Self::DRAWN),
            "custom" => Ok(Self::CUSTOM),
            _ => crate::game_config::dialogue_theme_index(&name)
                .map(Self)
                .ok_or_else(|| {
                    format!(
                        "unknown dialogue theme '{}'; use drawn, custom or a dialogue_themes entry from presentation.json",
                        value
                    )
                }),
        }
    }

    pub(crate) fn name(self) -> &'static str {
        &crate::game_config::dialogue_theme(self.0).0
    }

    pub(crate) fn theme(self) -> &'static crate::game_config::DialogueThemeConfig {
        &crate::game_config::dialogue_theme(self.0).1
    }
}

// Where a piece of flow control sends the reader: a plain label jump, a subroutine call
// (pushes the fall-through index so $return comes back), or a return to the top of the
// call stack.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum FlowTarget {
    Label(String),
    Call(String),
    Return,
    // A compiled-in jump to a line index (how a choice option continues after its menu).
    Index(usize),
}

impl FlowTarget {
    pub(crate) fn label(&self) -> Option<&str> {
        match self {
            FlowTarget::Label(name) | FlowTarget::Call(name) => Some(name),
            FlowTarget::Return | FlowTarget::Index(_) => None,
        }
    }
}

#[derive(Clone, Debug)]
pub struct DialogueJump {
    pub(crate) target: FlowTarget,
    pub(crate) condition: Option<ConditionExpr>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct JumpCondition {
    pub(crate) subject: ConditionSubject,
    pub(crate) op: String,
    pub(crate) value: i64,
}

// Clauses combined left-to-right: ((c1 AND c2) OR c3) for "$if c1 and c2 or c3 ...".
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) enum BoolOp {
    And,
    Or,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ConditionExpr {
    // The first clause's BoolOp is ignored.
    pub(crate) clauses: Vec<(BoolOp, JumpCondition)>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) enum ConditionSubject {
    // Read from saves written before resources were configurable; new scripts compile to
    // `Resource("money")` / `Resource("elixer")`.
    Money,
    Elixer,
    Item(String),
    Progress(String),
    // A stat declared in presentation.json `stats`, of one character.
    Stat { character: String, stat: String },
    // General-purpose script variable ($set), default 0 when never set.
    Var(String),
    // Rolled fresh on every evaluation: a uniform value in 0..100. "$if chance < 30 jump x"
    // passes 30% of the time; "$random 30 jump x" is sugar for exactly that.
    Chance,
    // A resource declared in presentation.json `resources`.
    Resource(String),
}

// $set: mutate a script variable when the reader passes the line this directive follows.
// "$set flag 3" assigns; "$set flag +1" / "$set flag -2" adds; true/false read as 1/0;
// "$set flag other" copies another variable (or money/elixer); "$set flag +other" adds it.
#[derive(Clone, Debug)]
pub struct VariableSet {
    pub(crate) name: String,
    pub(crate) op: VarOp,
}

#[derive(Clone, Debug)]
pub(crate) enum VarOp {
    Assign(i64),
    Add(i64),
    AssignVar(String),
    AddVar { name: String, negate: bool },
}

// A named value a $set can read: a declared resource, otherwise a script variable (default 0
// when never set).
fn resolve_value_source(name: &str, player: &Player) -> i64 {
    if crate::game_config::is_resource(name) {
        return player.resource(name);
    }
    player.script_variables.get(name).copied().unwrap_or(0)
}

impl VariableSet {
    // The variable this $set writes, for the whole-project set/read analysis.
    pub(crate) fn variable_written(&self) -> &str {
        &self.name
    }

    // The script variable this $set reads (a var-to-var assign or add), if any. Resources
    // always exist, so they never count as an unwritten read.
    pub(crate) fn variable_read(&self) -> Option<&str> {
        match &self.op {
            VarOp::AssignVar(name) | VarOp::AddVar { name, .. }
                if !crate::game_config::is_resource(name) =>
            {
                Some(name)
            }
            _ => None,
        }
    }
}

pub(crate) fn apply_variable_sets(sets: &[VariableSet], player: &mut Player) {
    for set in sets {
        let (add, value) = match &set.op {
            VarOp::Assign(value) => (false, *value),
            VarOp::Add(delta) => (true, *delta),
            VarOp::AssignVar(source) => (false, resolve_value_source(source, player)),
            VarOp::AddVar { name, negate } => {
                let value = resolve_value_source(name, player);
                (true, if *negate { -value } else { value })
            }
        };
        let entry = player.script_variables.entry(set.name.clone()).or_insert(0);
        if add {
            *entry += value;
        } else {
            *entry = value;
        }
    }
}

// A variable (or $set source) name: not a number, not a directive, nothing that could ever be
// confused with a literal value.
pub(crate) fn is_valid_var_name(name: &str) -> bool {
    !name.is_empty()
        && !name.starts_with('$')
        && name.parse::<i64>().is_err()
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '.')
        && name.chars().next().is_some_and(|c| !c.is_ascii_digit())
}

pub(crate) fn parse_set_directive(parts: &[&str]) -> Result<VariableSet, String> {
    let name = parts.get(1).ok_or("$set needs a variable name")?;
    if !is_valid_var_name(name) {
        return Err(format!("$set: '{}' is not a valid variable name", name));
    }
    let value = parts
        .get(2)
        .ok_or("$set needs a value (number, +N, -N, true, false or another variable)")?;
    if parts.len() > 3 {
        return Err("$set takes exactly a name and a value".to_string());
    }
    let op = match *value {
        "true" => VarOp::Assign(1),
        "false" => VarOp::Assign(0),
        v if v.starts_with('+') || v.starts_with('-') => {
            if let Ok(delta) = v.parse::<i64>() {
                VarOp::Add(delta)
            } else {
                let source = v[1..].to_lowercase();
                if !is_valid_var_name(&source) {
                    return Err(format!("$set: '{}' is not a number or variable", v));
                }
                VarOp::AddVar {
                    name: source,
                    negate: v.starts_with('-'),
                }
            }
        }
        v => {
            if let Ok(value) = v.parse::<i64>() {
                VarOp::Assign(value)
            } else {
                let source = v.to_lowercase();
                if !is_valid_var_name(&source) {
                    return Err(format!("$set: '{}' is not a number or variable", v));
                }
                VarOp::AssignVar(source)
            }
        }
    };
    Ok(VariableSet {
        name: name.to_lowercase(),
        op,
    })
}

// Parse one comparison clause starting at parts[start]:
//   money >= 100 | resource money >= 100 | item rose >= 1 | progress mina >= 3 |
//   stat mina trust >= 10 | var flag == 1 | chance < 30
// A bare declared resource id (`money`) is short for `resource money`.
// Returns the clause and the index of the first token after it.
fn parse_condition_clause(parts: &[&str], start: usize) -> Result<(JumpCondition, usize), String> {
    let (subject, mut index) = match parts.get(start) {
        Some(&"chance") => (ConditionSubject::Chance, start + 1),
        Some(&"resource") => {
            let id = parts
                .get(start + 1)
                .ok_or("$if resource needs a resource id")?
                .to_ascii_lowercase();
            if !crate::game_config::is_resource(&id) {
                return Err(format!(
                    "$if: unknown resource '{}' (declare it in presentation.json resources)",
                    id
                ));
            }
            (ConditionSubject::Resource(id), start + 2)
        }
        Some(&"item") => {
            let name = parts.get(start + 1).ok_or("$if item needs an item name")?;
            (ConditionSubject::Item(name.to_string()), start + 2)
        }
        Some(&"progress") => {
            let character = parts
                .get(start + 1)
                .ok_or("$if progress needs a character")?;
            check_character(character)?;
            (
                ConditionSubject::Progress(character.to_lowercase()),
                start + 2,
            )
        }
        Some(&"stat") => {
            let character = parts.get(start + 1).ok_or("$if stat needs a character")?;
            let stat = parts
                .get(start + 2)
                .ok_or("$if stat needs a stat id (declared in presentation.json stats)")?;
            check_character(character)?;
            check_stat(stat)?;
            (
                ConditionSubject::Stat {
                    character: character.to_lowercase(),
                    stat: stat.to_lowercase(),
                },
                start + 3,
            )
        }
        Some(&"var") => {
            let name = parts
                .get(start + 1)
                .ok_or("$if var needs a variable name")?;
            (ConditionSubject::Var(name.to_lowercase()), start + 2)
        }
        Some(id) if crate::game_config::is_resource(id) => (
            ConditionSubject::Resource(id.to_ascii_lowercase()),
            start + 1,
        ),
        other => {
            return Err(format!(
                "$if: unknown subject {:?} (expected a resource id, resource/item/progress/stat/var/chance)",
                other
            ))
        }
    };

    let op = parts.get(index).ok_or("$if: missing comparison operator")?;
    if !matches!(*op, ">=" | "<=" | "==" | "!=" | ">" | "<") {
        return Err(format!("$if: unknown operator '{}'", op));
    }
    index += 1;
    let value_token = parts.get(index).ok_or("$if: missing comparison value")?;
    let value: i64 = match *value_token {
        "true" => 1,
        "false" => 0,
        v => v
            .parse()
            .map_err(|_| format!("$if: '{}' is not a number", v))?,
    };
    Ok((
        JumpCondition {
            subject,
            op: op.to_string(),
            value,
        },
        index + 1,
    ))
}

// Parse "clause (and|or clause)*" starting at parts[start]; stops at the first token that is
// neither "and" nor "or" after a clause (usually "jump", or end of line for choice gates).
pub(crate) fn parse_condition_expr(
    parts: &[&str],
    start: usize,
) -> Result<(ConditionExpr, usize), String> {
    let (first, mut index) = parse_condition_clause(parts, start)?;
    let mut clauses = vec![(BoolOp::And, first)];
    loop {
        let bool_op = match parts.get(index) {
            Some(&"and") => BoolOp::And,
            Some(&"or") => BoolOp::Or,
            _ => break,
        };
        let (clause, next) = parse_condition_clause(parts, index + 1)?;
        clauses.push((bool_op, clause));
        index = next;
    }
    Ok((ConditionExpr { clauses }, index))
}

// Parse "$if <expr> jump <label>". Returns a readable error string for the on-screen dev overlay.
fn parse_if_directive(parts: &[&str]) -> Result<DialogueJump, String> {
    // parts[0] == "$if"
    let (condition, index) = parse_condition_expr(parts, 1)?;
    if parts.get(index) != Some(&"jump") {
        return Err("$if: expected 'jump <label>' after the comparison".to_string());
    }
    let target = parts.get(index + 1).ok_or("$if: missing jump label")?;
    if parts.len() > index + 2 {
        return Err(format!(
            "$if: unexpected token '{}' after the jump label",
            parts[index + 2]
        ));
    }

    Ok(DialogueJump {
        target: FlowTarget::Label(target.to_string()),
        condition: Some(condition),
    })
}

// Parse "$random <percent> jump <label>": sugar for "$if chance < <percent> jump <label>".
fn parse_random_directive(parts: &[&str]) -> Result<DialogueJump, String> {
    let percent = parts
        .get(1)
        .ok_or("$random needs a percentage (1-99)")?
        .parse::<i64>()
        .map_err(|_| format!("$random: '{}' is not a number", parts[1]))?;
    if !(1..=99).contains(&percent) {
        return Err(format!("$random: percentage must be 1-99, got {}", percent));
    }
    if parts.get(2) != Some(&"jump") {
        return Err("$random: expected 'jump <label>' after the percentage".to_string());
    }
    let target = parts.get(3).ok_or("$random: missing jump label")?;
    if parts.len() > 4 {
        return Err(format!(
            "$random: unexpected token '{}' after the jump label",
            parts[4]
        ));
    }
    Ok(DialogueJump {
        target: FlowTarget::Label(target.to_string()),
        condition: Some(ConditionExpr {
            clauses: vec![(
                BoolOp::And,
                JumpCondition {
                    subject: ConditionSubject::Chance,
                    op: "<".to_string(),
                    value: percent,
                },
            )],
        }),
    })
}

// A character id, alias or display name that characters.json declares.
pub(crate) fn check_character(who: &str) -> Result<(), String> {
    if crate::game_config::character(who).is_some() {
        Ok(())
    } else {
        Err(format!(
            "unknown character '{}' (not an id, alias or name in characters.json)",
            who
        ))
    }
}

// A stat id that presentation.json `stats` declares.
pub(crate) fn check_stat(stat: &str) -> Result<(), String> {
    if crate::game_config::is_stat(stat) {
        Ok(())
    } else {
        let declared: Vec<&str> = crate::game_config::get()
            .presentation
            .stats
            .iter()
            .map(|stat| stat.id.as_str())
            .collect();
        Err(format!(
            "unknown stat '{}' (declared stats: {})",
            stat,
            declared.join(", ")
        ))
    }
}

pub(crate) fn eval_jump_condition(condition: &JumpCondition, player: &Player) -> bool {
    let actual: i64 = match &condition.subject {
        ConditionSubject::Money => player.resource("money"),
        ConditionSubject::Elixer => player.resource("elixer"),
        ConditionSubject::Resource(id) => player.resource(id),
        ConditionSubject::Chance => player.script_rng.percent(),
        ConditionSubject::Item(name) => player
            .inventory
            .iter()
            .find(|item| item.item.to_lowercase() == name.to_lowercase())
            .map(|item| item.amount as i64)
            .unwrap_or(0),
        ConditionSubject::Progress(character) => player
            .character_stats
            .find(character)
            .map(|stats| stats.character_progress as i64)
            .unwrap_or(0),
        ConditionSubject::Stat { character, stat } => player
            .character_stats
            .find(character)
            .map(|stats| stats.stat(stat) as i64)
            .unwrap_or(0),
        ConditionSubject::Var(name) => player.script_variables.get(name).copied().unwrap_or(0),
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

impl ConditionExpr {
    // Left-to-right fold: "a and b or c" is ((a AND b) OR c).
    pub(crate) fn eval(&self, player: &Player) -> bool {
        let mut result = true;
        for (i, (bool_op, clause)) in self.clauses.iter().enumerate() {
            let value = eval_jump_condition(clause, player);
            result = if i == 0 {
                value
            } else {
                match bool_op {
                    BoolOp::And => result && value,
                    BoolOp::Or => result || value,
                }
            };
        }
        result
    }

    // Variable names this condition reads, for the whole-project set/read analysis.
    pub(crate) fn variables_read(&self) -> impl Iterator<Item = &str> {
        self.clauses.iter().filter_map(|(_, clause)| {
            if let ConditionSubject::Var(name) = &clause.subject {
                Some(name.as_str())
            } else {
                None
            }
        })
    }

    pub(crate) fn contains_chance(&self) -> bool {
        self.clauses
            .iter()
            .any(|(_, clause)| matches!(clause.subject, ConditionSubject::Chance))
    }

    pub(crate) fn uses_only_script_variables(&self) -> bool {
        self.clauses
            .iter()
            .all(|(_, clause)| matches!(clause.subject, ConditionSubject::Var(_)))
    }
}

fn validate_dialogue_ambience_path(path: &str) -> Result<(), String> {
    let relative = Path::new(path);
    if path.trim().is_empty()
        || path.trim() != path
        || relative.is_absolute()
        || relative
            .components()
            .any(|component| !matches!(component, std::path::Component::Normal(_)))
    {
        Err("ambience sound must be a safe path relative to resources/sounds/ambient".to_string())
    } else {
        Ok(())
    }
}

fn validate_movie_audio_path(path: &str) -> Result<(), String> {
    let relative = Path::new(path);
    if path.trim().is_empty()
        || path.trim() != path
        || relative.is_absolute()
        || relative
            .components()
            .any(|component| !matches!(component, std::path::Component::Normal(_)))
    {
        Err("movie audio must be a safe path relative to resources/sounds".to_string())
    } else {
        Ok(())
    }
}

// One fully checked script line. Variants with payloads carry everything from_file needs;
// unit variants mark contextual lines whose payload from_file builds from the raw tokens.
#[derive(Clone, Debug)]
pub(crate) enum ScriptInstruction {
    // Flow control. Label marks the NEXT dialogue line; Jump/Call/Return/If/Set attach to the
    // PREVIOUS one and take effect when the reader advances past it.
    Label(String),
    Jump(String),
    Call(String),
    Return,
    If(DialogueJump),
    Set(VariableSet),
    // Scene and presentation state carried forward until changed.
    Music(MusicType),
    Ambience(bool),
    SetAmbienceSound(String),
    SetAmbienceDefault,
    Sound {
        path: String,
        looped: bool,
        persistent: bool,
    },
    ClearSound,
    Background(String),
    BackgroundClear,
    Props(String),
    PropsClear,
    Alias {
        character: String,
        alias: String,
    },
    AliasClear,
    Height {
        character: String,
        factor: f32,
    },
    HeightReset(String),
    DialogueBox(DialogueBoxStyle),
    Outfits(Vec<(String, String)>),
    Characters(Vec<String>),
    ChangeEmotion {
        character: String,
        emotion: String,
    },
    Location {
        building: String,
        location: Option<String>,
        sticky: bool,
    },
    Time {
        value: u8,
        sticky: bool,
    },
    ExitLock,
    ExitUnlock,
    // Removes one entry from the player's locked phone apps when the dialogue finishes.
    UnlockApp(String),
    NameReveal(Vec<String>),
    GetNumbers(Vec<String>),
    DisappearCharacter(String),
    Cutaway(String),
    Choices(usize),
    Minigame(MiniGameId),
    // `$screen <name>`: hand over to a screen the game registered.
    Screen(String),
    // Contextual lines: compile checks the syntax, from_file builds the payload.
    Say,
    Scene,
    Movie,
    ChangeName,
    ChangeWord,
    Stats,
    Items,
    ReceiveMessage,
    ReceiveMessageScript(String),
    SendMessageScript(String),
    DisabledGateway,
    EnableGateway,
    NewQuestFull,
    NewQuestItem,
    CharacterActivation,
    SetNextInteraction,
    ClearNextInteraction,
    InteractionOffer,
}

// Compile one tokenized script line. This is the single source of truth for directive syntax:
// every parse error a writer can cause surfaces here with a message for the dev overlay.
pub(crate) fn compile_instruction(parts: &[&str]) -> Result<ScriptInstruction, String> {
    let command = parts.first().ok_or("empty instruction")?;
    if !command.starts_with('$') {
        return if parts.len() >= 2 {
            Ok(ScriptInstruction::Say)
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
    let exactly = |count: usize, message: &str| {
        if parts.len() == count {
            Ok(())
        } else {
            Err(message.to_string())
        }
    };

    match *command {
        "$exit_lock" => Ok(ScriptInstruction::ExitLock),
        "$exit_unlock" => Ok(ScriptInstruction::ExitUnlock),
        "$unlock_app" => {
            require(2, "$unlock_app <app-id>")?;
            exactly(2, "$unlock_app accepts exactly one app id")?;
            let id = parts[1].to_ascii_lowercase();
            if !crate::game_config::get()
                .presentation
                .phone_apps
                .iter()
                .any(|app| app.eq_ignore_ascii_case(&id))
            {
                return Err(format!(
                    "unknown phone app '{}' (not in presentation.json phone_apps)",
                    parts[1]
                ));
            }
            Ok(ScriptInstruction::UnlockApp(id))
        }
        "$background_clear" | "$clear_background" => Ok(ScriptInstruction::BackgroundClear),
        "$props_clear" => Ok(ScriptInstruction::PropsClear),
        "$alias_clear" | "$aliases_clear" | "$clear_aliases" | "$clear_alias" => {
            Ok(ScriptInstruction::AliasClear)
        }
        "$clear_sound" => Ok(ScriptInstruction::ClearSound),
        "$music" => {
            require(2, "$music <cue id from presentation.json music.tracks | none>")?;
            MusicType::from_config_id(parts[1])
                .map(ScriptInstruction::Music)
                .ok_or_else(|| {
                    let mut cues: Vec<&str> = crate::game_config::get()
                        .presentation
                        .music
                        .tracks
                        .keys()
                        .map(String::as_str)
                        .collect();
                    cues.sort_unstable();
                    format!(
                        "unknown music cue '{}' (configured: {}, none)",
                        parts[1],
                        cues.join(", ")
                    )
                })
        }
        "$ambience" => {
            require(2, "$ambience <on|off>")?;
            exactly(2, "$ambience accepts exactly one state")?;
            match parts[1].to_ascii_lowercase().as_str() {
                "on" => Ok(ScriptInstruction::Ambience(true)),
                "off" => Ok(ScriptInstruction::Ambience(false)),
                other => Err(format!("unknown ambience state '{}'", other)),
            }
        }
        "$set_ambience_sound" => {
            require(
                2,
                "$set_ambience_sound <path-relative-to-resources/sounds/ambient>",
            )?;
            exactly(2, "$set_ambience_sound accepts exactly one path")?;
            validate_dialogue_ambience_path(parts[1])?;
            Ok(ScriptInstruction::SetAmbienceSound(parts[1].to_string()))
        }
        "$set_ambience_default" => {
            exactly(1, "$set_ambience_default accepts no arguments")?;
            Ok(ScriptInstruction::SetAmbienceDefault)
        }
        "$height" => {
            require(3, "$height <character> <height_factor>")?;
            exactly(3, "$height accepts exactly one character and factor")?;
            let key = parts[2].to_ascii_lowercase();
            match crate::game_config::get()
                .characters
                .height_factors
                .get(&key)
            {
                Some(&factor) => Ok(ScriptInstruction::Height {
                    character: parts[1].to_ascii_lowercase(),
                    factor,
                }),
                None => Err(format!("unknown height factor '{}'", parts[2])),
            }
        }
        "$height_reset" => {
            require(2, "$height_reset <character>")?;
            exactly(2, "$height_reset accepts exactly one character")?;
            Ok(ScriptInstruction::HeightReset(
                parts[1].to_ascii_lowercase(),
            ))
        }
        "$dialogue_box" => {
            require(2, "$dialogue_box <theme>")?;
            exactly(2, "$dialogue_box accepts exactly one theme name")?;
            DialogueBoxStyle::configured(parts[1]).map(ScriptInstruction::DialogueBox)
        }
        "$minigame" => {
            require(2, "$minigame <configured-id>")?;
            exactly(2, "$minigame accepts exactly one configured minigame id")?;
            MiniGameId::configured(parts[1]).map(ScriptInstruction::Minigame)
        }
        "$screen" => {
            require(2, "$screen <registered screen name>")?;
            exactly(2, "$screen accepts exactly one screen name")?;
            if crate::game_state::screen_factory(parts[1]).is_none() {
                let mut known = crate::game_state::screen_names();
                known.sort_unstable();
                return Err(format!(
                    "unknown screen '{}' (registered by this game's binary: {})",
                    parts[1],
                    if known.is_empty() { "none".to_string() } else { known.join(", ") }
                ));
            }
            Ok(ScriptInstruction::Screen(parts[1].to_string()))
        }
        "$character_activation" | "$activate_character" => {
            require(
                5,
                "$character_activation <building> <location> <time> <character>",
            )?;
            let time = parts[3]
                .parse::<u8>()
                .map_err(|_| format!("invalid activation time '{}'", parts[3]))?;
            if !crate::game_config::is_valid_time(time) {
                return Err(format!(
                    "invalid activation time '{}' (outside tuning.json time_period_count)",
                    parts[3]
                ));
            }
            Ok(ScriptInstruction::CharacterActivation)
        }
        "$set_next_interaction" => {
            require(
                7,
                "$set_next_interaction <character> <dialogue-id> $building <building> $location <location> [flags]",
            )?;
            if !parts.windows(2).any(|pair| pair[0] == "$building")
                || !parts.windows(2).any(|pair| pair[0] == "$location")
            {
                return Err(
                    "$set_next_interaction requires both $building and $location".to_string(),
                );
            }
            Ok(ScriptInstruction::SetNextInteraction)
        }
        "$clear_next_interaction" => {
            require(
                6,
                "$clear_next_interaction <character> $building <building> $location <location>",
            )?;
            if !parts.windows(2).any(|pair| pair[0] == "$building")
                || !parts.windows(2).any(|pair| pair[0] == "$location")
            {
                return Err(
                    "$clear_next_interaction requires both $building and $location".to_string(),
                );
            }
            Ok(ScriptInstruction::ClearNextInteraction)
        }
        "$interaction_offer" => {
            require(
                10,
                "$interaction_offer <offer-id> <character> <dialogue-id> $label <label> $building <building> $location <location> [flags]",
            )?;
            for required in ["$label", "$building", "$location"] {
                if !parts.windows(2).any(|pair| pair[0] == required) {
                    return Err(format!("$interaction_offer requires {}", required));
                }
            }
            Ok(ScriptInstruction::InteractionOffer)
        }
        "$sound" => {
            require(2, "$sound <path> [$loop] [$persistent]")?;
            if parts[1].starts_with('$') {
                return Err("$sound requires an audio path before its flags".to_string());
            }
            let mut looped = false;
            let mut persistent = false;
            for flag in &parts[2..] {
                match *flag {
                    "$loop" => looped = true,
                    "$persistent" => persistent = true,
                    other => return Err(format!("unknown $sound flag '{}'", other)),
                }
            }
            Ok(ScriptInstruction::Sound {
                path: parts[1].to_string(),
                looped,
                persistent,
            })
        }
        "$stats" => {
            require(
                3,
                "$stats <name> [absolute|random] <change> [<min multiplier> <max multiplier> <curve>] ...",
            )?;
            let mut index = 1;
            while index < parts.len() {
                let name = parts[index];
                if !crate::game_config::is_resource(name) {
                    return Err(format!(
                        "unknown resource '{}' (declare it in presentation.json resources)",
                        name
                    ));
                }
                let (_, _, next) = crate::reward::parse_reward_value(
                    parts,
                    index + 1,
                    &format!("{} reward", name),
                )?;
                index = next;
            }
            Ok(ScriptInstruction::Stats)
        }
        "$label" => {
            require(2, "$label <name>")?;
            Ok(ScriptInstruction::Label(parts[1].to_string()))
        }
        "$jump" => {
            require(2, "$jump <label>")?;
            Ok(ScriptInstruction::Jump(parts[1].to_string()))
        }
        "$call" => {
            require(2, "$call <label>")?;
            Ok(ScriptInstruction::Call(parts[1].to_string()))
        }
        "$return" => {
            exactly(1, "$return takes no arguments")?;
            Ok(ScriptInstruction::Return)
        }
        "$set" => parse_set_directive(parts).map(ScriptInstruction::Set),
        "$if" => parse_if_directive(parts).map(ScriptInstruction::If),
        "$random" => parse_random_directive(parts).map(ScriptInstruction::If),
        "$alias" => {
            require(3, "$alias <character> <alias>")?;
            Ok(ScriptInstruction::Alias {
                character: parts[1].to_lowercase(),
                alias: parts[2].to_string(),
            })
        }
        "$props" => {
            require(2, "$props <prop>")?;
            Ok(ScriptInstruction::Props(parts[1].to_string()))
        }
        "$background" => {
            require(2, "$background <image>")?;
            Ok(ScriptInstruction::Background(parts[1].to_string()))
        }
        "$get_numbers" => {
            require(2, "$get_numbers <character> [...]")?;
            Ok(ScriptInstruction::GetNumbers(
                parts[1..].iter().map(|s| s.to_string()).collect(),
            ))
        }
        "$items" => {
            require(2, "$items <item> [...]")?;
            let mut index = 1;
            while index < parts.len() {
                if unquote(parts[index]).trim().is_empty() {
                    return Err("$items item names cannot be empty".to_string());
                }
                index += 1;
                if parts
                    .get(index)
                    .is_some_and(|token| token.parse::<i32>().is_ok())
                {
                    index += 1;
                }
            }
            Ok(ScriptInstruction::Items)
        }
        "$name_reveal" => {
            require(2, "$name_reveal <name> [...]")?;
            Ok(ScriptInstruction::NameReveal(
                parts[1..].iter().map(|s| s.to_string()).collect(),
            ))
        }
        "$new_quest_item" => {
            require(2, "$new_quest_item <item>")?;
            Ok(ScriptInstruction::NewQuestItem)
        }
        "$new_quest_full" => {
            require(2, "$new_quest_full <quest>")?;
            Ok(ScriptInstruction::NewQuestFull)
        }
        "$receive_message" => {
            require(2, "$receive_message <message>")?;
            Ok(ScriptInstruction::ReceiveMessage)
        }
        "$receive_message_script" => {
            exactly(
                2,
                "$receive_message_script expects exactly one extensionless resource id",
            )?;
            crate::message_script::validate_script_id(parts[1])?;
            Ok(ScriptInstruction::ReceiveMessageScript(
                parts[1].to_string(),
            ))
        }
        "$send_message_script" => {
            exactly(
                2,
                "$send_message_script expects exactly one extensionless resource id",
            )?;
            crate::message_script::validate_script_id(parts[1])?;
            Ok(ScriptInstruction::SendMessageScript(parts[1].to_string()))
        }
        "$disabled_gateway" => {
            require(2, "$disabled_gateway <gateway>")?;
            Ok(ScriptInstruction::DisabledGateway)
        }
        "$enable_gateway" => {
            require(2, "$enable_gateway <gateway>")?;
            Ok(ScriptInstruction::EnableGateway)
        }
        "$disappear_character" => {
            require(2, "$disappear_character <character>")?;
            let has_building = parts.windows(2).any(|pair| pair[0] == "$building");
            let has_location = parts.windows(2).any(|pair| pair[0] == "$location");
            if has_building != has_location {
                return Err(
                    "$disappear_character requires $building and $location together".to_string(),
                );
            }
            Ok(ScriptInstruction::DisappearCharacter(
                parts[1].to_ascii_lowercase(),
            ))
        }
        "$time" => {
            require(2, "$time <period> [sticky]")?;
            if parts.len() > 3 || (parts.len() == 3 && parts[2] != "sticky") {
                return Err("$time expects $time <period> [sticky]".to_string());
            }
            match parts[1].parse::<u8>() {
                Ok(value) if crate::game_config::is_valid_time(value) => {
                    Ok(ScriptInstruction::Time {
                        value,
                        sticky: parts.get(2) == Some(&"sticky"),
                    })
                }
                _ => Err(format!(
                    "invalid time '{}' (expected 0..{}, see tuning.json time_period_count)",
                    parts[1],
                    crate::game_config::time_period_count().saturating_sub(1)
                )),
            }
        }
        "$outfits" => {
            require(3, "$outfits <character> <outfit> [...]")?;
            if (parts.len() - 1) % 2 != 0 {
                return Err("$outfits requires character/outfit pairs".to_string());
            }
            Ok(ScriptInstruction::Outfits(
                parts[1..]
                    .chunks_exact(2)
                    .map(|pair| (pair[0].to_lowercase(), pair[1].to_string()))
                    .collect(),
            ))
        }
        "$characters" => {
            require(2, "$characters <character> [...]")?;
            Ok(ScriptInstruction::Characters(
                parts[1..].iter().map(|s| s.to_lowercase()).collect(),
            ))
        }
        "$change_emotion" => {
            require(3, "$change_emotion <character> <emotion>")?;
            Ok(ScriptInstruction::ChangeEmotion {
                character: parts[1].to_string(),
                emotion: parts[2].to_string(),
            })
        }
        "$location" => {
            require(2, "$location <building> [location] [sticky]")?;
            Ok(ScriptInstruction::Location {
                building: parts[1].to_string(),
                location: parts.get(2).map(|s| s.to_string()),
                sticky: parts.get(3) == Some(&"sticky"),
            })
        }
        "$cutaway" => {
            require(2, "$cutaway \"<text>\"")?;
            if parts.len() != 2 {
                Err("$cutaway accepts exactly one quoted text value".to_string())
            } else if !parts[1].starts_with('"') || !parts[1].ends_with('"') {
                Err("$cutaway text must be quoted".to_string())
            } else if unquote(parts[1]).trim().is_empty() {
                Err("$cutaway text cannot be empty".to_string())
            } else {
                Ok(ScriptInstruction::Cutaway(unquote(parts[1]).to_string()))
            }
        }
        "$choices" => {
            require(2, "$choices <positive count>")?;
            match parts[1].parse::<usize>() {
                Ok(count @ 1..) => Ok(ScriptInstruction::Choices(count)),
                _ => Err(format!("invalid choice count '{}'", parts[1])),
            }
        }
        "$scene" => {
            require(2, "$scene <image> [...]")?;
            Ok(ScriptInstruction::Scene)
        }
        "$change_name" => {
            require(2, "$change_name <character>")?;
            Ok(ScriptInstruction::ChangeName)
        }
        "$change_word" => {
            require(2, "$change_word <word>")?;
            Ok(ScriptInstruction::ChangeWord)
        }
        "$movie" => {
            require(
                2,
                "$movie <path> [+ <path>] [$limit <seconds>] [$no_loop] \
                 [$movie_audio <sound>] [$movie_audio_loop <sound>] [speaker text]",
            )?;
            let mut index = 2;
            let mut has_movie_audio = false;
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
                    "$movie_audio" | "$movie_audio_loop" => {
                        if has_movie_audio {
                            return Err(
                                "$movie accepts only one external movie audio track".to_string()
                            );
                        }
                        let value = parts
                            .get(index + 1)
                            .ok_or("movie audio modifier requires a sound path")?;
                        if value.starts_with('$') {
                            return Err("movie audio modifier requires a sound path".to_string());
                        }
                        validate_movie_audio_path(value)?;
                        has_movie_audio = true;
                        index += 2;
                    }
                    token if token.starts_with('$') => {
                        return Err(format!("unknown movie modifier '{}'", token));
                    }
                    _ => index += 1,
                }
            }
            Ok(ScriptInstruction::Movie)
        }
        other => Err(format!("unknown directive '{}'", other)),
    }
}

// Syntax-only check: compile and discard. Kept for callers (and tests) that only care
// whether a line is well-formed.
#[cfg_attr(not(test), allow(dead_code))]
pub(crate) fn validate_script_instruction(parts: &[&str]) -> Result<(), String> {
    compile_instruction(parts).map(|_| ())
}

// Choice consequence line: "<character> <stat> [mode] <signed value> [range curve] ..." groups.
// Characters must exist in characters.json and stats in presentation.json; a typo is an error
// instead of a change that silently never happens.
pub(crate) fn validate_consequence_instruction(parts: &[&str]) -> Result<(), String> {
    // "none" marks an option with no stat consequences.
    if parts == ["none"] {
        return Ok(());
    }
    if parts.is_empty() {
        return Err("choice consequence must not be empty".to_string());
    }
    let mut index = 0;
    while index < parts.len() {
        let character = parts
            .get(index)
            .ok_or("choice consequence needs a character")?;
        let stat = parts
            .get(index + 1)
            .ok_or("choice consequence needs a stat")?;
        check_character(character)?;
        check_stat(stat)?;
        let (change, _, next) = crate::reward::parse_reward_value(
            parts,
            index + 2,
            &format!("{} {} consequence", character, stat),
        )?;
        i32::try_from(change)
            .map_err(|_| format!("consequence change '{}' is outside the i32 range", change))?;
        index = next;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn compile(line: &str) -> Result<ScriptInstruction, String> {
        let tokens = crate::script_text::tokenize_line(line).unwrap();
        let parts: Vec<&str> = tokens.iter().map(String::as_str).collect();
        compile_instruction(&parts)
    }

    #[test]
    fn unlock_app_accepts_only_known_app_ids() {
        assert!(matches!(
            compile("$unlock_app progress"),
            Ok(ScriptInstruction::UnlockApp(id)) if id == "progress"
        ));
        // Ids are case-insensitive; apps the game does not list and wrong arity are writer errors.
        assert!(matches!(
            compile("$unlock_app PROGRESS"),
            Ok(ScriptInstruction::UnlockApp(id)) if id == "progress"
        ));
        assert!(compile("$unlock_app atm").is_err());
        assert!(compile("$unlock_app").is_err());
        assert!(compile("$unlock_app progress extra").is_err());
    }

    #[test]
    fn next_interaction_requires_building_and_location_scope() {
        assert!(matches!(
            compile("$set_next_interaction mina mina/followup $building mina_home $location living_room $once"),
            Ok(ScriptInstruction::SetNextInteraction)
        ));
        assert!(
            compile("$set_next_interaction mina mina/followup $location living_room $once")
                .is_err()
        );
        assert!(
            compile("$set_next_interaction mina mina/followup $building mina_home $once").is_err()
        );
    }

    #[test]
    fn exact_token_dispatch_rejects_prefix_collisions() {
        // The old starts_with cascade would have routed these to the wrong directive.
        assert!(compile("$music_fade happy").is_err());
        assert!(compile("$jumpx somewhere").is_err());
        assert!(compile("$settings x 1").is_err());
    }

    #[test]
    fn say_lines_and_directives_compile() {
        assert!(matches!(
            compile("mc neutral \"Hey!\""),
            Ok(ScriptInstruction::Say)
        ));
        assert!(matches!(
            compile("$music happy"),
            Ok(ScriptInstruction::Music(cue)) if cue == MusicType::named("happy")
        ));
        assert!(compile("$music battle").is_err());
        assert!(matches!(
            compile("$time 2"),
            Ok(ScriptInstruction::Time {
                value: 2,
                sticky: false
            })
        ));
        assert!(matches!(
            compile("$time 2 sticky"),
            Ok(ScriptInstruction::Time {
                value: 2,
                sticky: true
            })
        ));
        assert!(compile("$time 7").is_err());
        assert!(compile("$time 2 fixed").is_err());
        assert!(compile("$time 2 sticky extra").is_err());
        assert!(compile("just_a_speaker").is_err());
    }

    #[test]
    fn change_word_compiles_as_its_own_text_input_directive() {
        assert!(matches!(
            compile("$change_word bedroom son \"What should this word be?\""),
            Ok(ScriptInstruction::ChangeWord)
        ));
        assert!(matches!(
            compile("$change_name bedroom mc \"What is your name?\""),
            Ok(ScriptInstruction::ChangeName)
        ));
        assert!(compile("$change_word").is_err());
    }

    #[test]
    fn message_script_trigger_requires_one_safe_extensionless_id() {
        assert!(matches!(
            compile("$receive_message_script stella/morning_after"),
            Ok(ScriptInstruction::ReceiveMessageScript(id)) if id == "stella/morning_after"
        ));
        assert!(compile("$receive_message_script ../secret").is_err());
        assert!(compile("$receive_message_script stella/test.txt").is_err());
        assert!(compile("$receive_message_script").is_err());
        assert!(compile("$receive_message_script stella/a extra").is_err());

        assert!(matches!(
            compile("$send_message_script rose/ticket_confirmation"),
            Ok(ScriptInstruction::SendMessageScript(id)) if id == "rose/ticket_confirmation"
        ));
        assert!(compile("$send_message_script ../secret").is_err());
        assert!(compile("$send_message_script rose/test.txt").is_err());
        assert!(compile("$send_message_script").is_err());
        assert!(compile("$send_message_script rose/a extra").is_err());
    }

    #[test]
    fn reward_modes_and_overrides_compile() {
        assert!(compile("$stats money 100").is_ok());
        assert!(compile("$stats money absolute -100").is_ok());
        assert!(compile("$stats money random 100").is_ok());
        assert!(compile("$stats money random 100 0.75 1.35 2.0 elixer absolute 2").is_ok());
        assert!(compile("$stats money random 100 1.5 0.5 2.0").is_err());
        assert!(compile("$stats money random 100 0.5 1.5 0").is_err());

        assert!(validate_consequence_instruction(&["ava", "love", "5"]).is_ok());
        assert!(validate_consequence_instruction(&[
            "ava", "love", "random", "5", "0.8", "1.4", "1.8", "ava", "lust", "absolute", "-3",
        ])
        .is_ok());
        // Legacy ignored stats remain syntactically valid.
        // Stats a game does not declare are rejected instead of silently ignored.
        assert!(validate_consequence_instruction(&["mc", "fame", "-5"]).is_err());
    }

    #[test]
    fn set_accepts_literals_and_variable_sources() {
        let set = parse_set_directive(&["$set", "x", "3"]).unwrap();
        assert!(matches!(set.op, VarOp::Assign(3)));
        let set = parse_set_directive(&["$set", "x", "+2"]).unwrap();
        assert!(matches!(set.op, VarOp::Add(2)));
        let set = parse_set_directive(&["$set", "x", "money"]).unwrap();
        assert!(matches!(set.op, VarOp::AssignVar(ref name) if name == "money"));
        let set = parse_set_directive(&["$set", "x", "-other"]).unwrap();
        assert!(matches!(
            set.op,
            VarOp::AddVar { ref name, negate: true } if name == "other"
        ));
        assert!(parse_set_directive(&["$set", "x", "$flag"]).is_err());
        assert!(parse_set_directive(&["$set", "3x", "1"]).is_err());
    }

    #[test]
    fn random_compiles_to_a_chance_condition() {
        let jump = parse_random_directive(&["$random", "30", "jump", "lucky"]).unwrap();
        assert_eq!(jump.target, FlowTarget::Label("lucky".to_string()));
        let expr = jump.condition.unwrap();
        assert_eq!(expr.clauses.len(), 1);
        assert!(matches!(
            expr.clauses[0].1.subject,
            ConditionSubject::Chance
        ));
        assert_eq!(expr.clauses[0].1.value, 30);
        assert!(parse_random_directive(&["$random", "0", "jump", "x"]).is_err());
        assert!(parse_random_directive(&["$random", "100", "jump", "x"]).is_err());
        assert!(parse_random_directive(&["$random", "30", "x"]).is_err());
    }

    #[test]
    fn chance_condition_is_evaluated_per_roll() {
        let always = JumpCondition {
            subject: ConditionSubject::Chance,
            op: "<".to_string(),
            value: 100,
        };
        let never = JumpCondition {
            subject: ConditionSubject::Chance,
            op: "<".to_string(),
            value: 0,
        };
        let player = crate::player::default_player();
        assert!(eval_jump_condition(&always, &player));
        assert!(!eval_jump_condition(&never, &player));
    }
}
