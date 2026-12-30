use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::path::{Component, Path, PathBuf};

use crate::phone_apps::messages::{
    canonical_contact_name, get_unix_time, receive_message_message, send_message_message, Message,
    ResponseOptionView,
};
use crate::player::Player;
use crate::script_ir::{
    apply_variable_sets, parse_condition_expr, parse_set_directive, ConditionExpr, VariableSet,
};
use crate::script_text::{tokenize_line, unquote};

fn message_script_root() -> std::path::PathBuf {
    crate::paths::game_path("messages")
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

#[derive(Clone, Debug)]
struct MessageScript {
    id: String,
    contact: String,
    instructions: Vec<MessageInstruction>,
    labels: HashMap<String, usize>,
}

#[derive(Clone, Debug)]
enum MessageInstruction {
    Incoming {
        text: String,
        image: Option<String>,
    },
    Outgoing {
        text: String,
        image: Option<String>,
    },
    Choice {
        label: String,
        options: Vec<MessageChoice>,
    },
    Set(VariableSet),
    Jump {
        target: String,
        condition: Option<ConditionExpr>,
    },
    End,
}

#[derive(Clone, Debug)]
struct MessageChoice {
    text: String,
    image: Option<String>,
    target: String,
    condition: Option<ConditionExpr>,
    locked_condition: Option<ConditionExpr>,
}

#[derive(Clone, Debug)]
struct SourceLine {
    number: usize,
    text: String,
}

enum RunStop {
    Choice(String),
    End,
}

fn safe_relative_path(value: &str) -> bool {
    !value.trim().is_empty()
        && value.trim() == value
        && !Path::new(value).is_absolute()
        && Path::new(value)
            .components()
            .all(|component| matches!(component, Component::Normal(_)))
}

fn valid_label(value: &str) -> bool {
    !value.is_empty()
        && value
            .chars()
            .all(|character| character.is_ascii_alphanumeric() || "_.-".contains(character))
}

pub(crate) fn validate_script_id(id: &str) -> Result<(), String> {
    if !safe_relative_path(id) || Path::new(id).extension().is_some() {
        return Err(format!(
            "message script id '{}' must be a safe extensionless path below {}",
            id, message_script_root().display()
        ));
    }
    Ok(())
}

fn script_path(id: &str) -> Result<PathBuf, String> {
    validate_script_id(id)?;
    Ok(message_script_root()
        .join(id)
        .with_extension("txt"))
}

fn configured_contact(value: &str) -> Option<String> {
    crate::game_config::get()
        .characters
        .characters
        .iter()
        .find(|character| {
            character.id.eq_ignore_ascii_case(value)
                || character.display_name.eq_ignore_ascii_case(value)
                || character.asset_slug.eq_ignore_ascii_case(value)
                || character
                    .aliases
                    .iter()
                    .any(|alias| alias.eq_ignore_ascii_case(value))
        })
        .map(|character| character.display_name.clone())
}

fn meaningful_line<'a>(lines: &'a [SourceLine], cursor: &mut usize) -> Option<&'a SourceLine> {
    while let Some(line) = lines.get(*cursor) {
        *cursor += 1;
        let trimmed = line.text.trim();
        if !trimmed.is_empty() && !trimmed.starts_with("//") {
            return Some(line);
        }
    }
    None
}

fn parse_variable_condition(
    parts: &[&str],
    start: usize,
) -> Result<(ConditionExpr, usize), String> {
    let (condition, end) = parse_condition_expr(parts, start)?;
    if !condition.uses_only_script_variables() {
        return Err("message scripts only support `var` conditions".to_string());
    }
    Ok((condition, end))
}

fn parse_message_payload(
    parts: &[&str],
    expected_sender: &str,
    line_number: usize,
) -> Result<(String, Option<String>), String> {
    if parts.len() != 2 && parts.len() != 3 {
        return Err(format!(
            "line {}: expected {} \"<text>\" [image-path]",
            line_number, expected_sender
        ));
    }
    if !parts[0].eq_ignore_ascii_case(expected_sender) {
        return Err(format!(
            "line {}: sender '{}' must be '{}'",
            line_number, parts[0], expected_sender
        ));
    }
    if !parts[1].starts_with('"') || !parts[1].ends_with('"') {
        return Err(format!("line {}: message text must be quoted", line_number));
    }
    let text = unquote(parts[1]);
    if text.trim().is_empty() {
        return Err(format!(
            "line {}: message text cannot be empty",
            line_number
        ));
    }
    let image = parts.get(2).map(|value| value.to_string());
    if image
        .as_deref()
        .is_some_and(|value| !safe_relative_path(value))
    {
        return Err(format!(
            "line {}: image must be a safe path relative to the contact's messages_images folder",
            line_number
        ));
    }
    Ok((text.to_string(), image))
}

fn attach_pending_label(
    pending: &mut Option<(String, usize)>,
    labels: &mut HashMap<String, usize>,
    instruction_index: usize,
) {
    if let Some((label, _)) = pending.take() {
        labels.insert(label, instruction_index);
    }
}

fn compile_source(id: &str, source: &str) -> Result<MessageScript, String> {
    let lines: Vec<SourceLine> = source
        .lines()
        .enumerate()
        .map(|(index, text)| SourceLine {
            number: index + 1,
            text: text.to_string(),
        })
        .collect();
    let mut cursor = 0;
    let mut contact: Option<String> = None;
    let mut instructions = Vec::new();
    let mut labels = HashMap::new();
    let mut declared_labels = HashSet::new();
    let mut pending_label: Option<(String, usize)> = None;
    let mut targets: Vec<(String, usize)> = Vec::new();
    let mut saw_end = false;

    while let Some(line) = meaningful_line(&lines, &mut cursor) {
        let tokens = tokenize_line(line.text.trim())
            .map_err(|error| format!("line {}: {}", line.number, error))?;
        let parts: Vec<&str> = tokens.iter().map(String::as_str).collect();
        let command = parts[0];

        if contact.is_none() && command != "$contact" {
            return Err(format!(
                "line {}: first directive must be $contact",
                line.number
            ));
        }

        match command {
            "$contact" => {
                if contact.is_some() {
                    return Err(format!(
                        "line {}: $contact may only appear once",
                        line.number
                    ));
                }
                if parts.len() != 2 {
                    return Err(format!(
                        "line {}: expected $contact <character>",
                        line.number
                    ));
                }
                contact = Some(configured_contact(parts[1]).ok_or_else(|| {
                    format!("line {}: unknown contact '{}'", line.number, parts[1])
                })?);
            }
            "$label" => {
                if parts.len() != 2 {
                    return Err(format!("line {}: expected $label <name>", line.number));
                }
                if !valid_label(parts[1]) {
                    return Err(format!(
                        "line {}: '{}' is not a valid label",
                        line.number, parts[1]
                    ));
                }
                if pending_label.is_some() {
                    return Err(format!(
                        "line {}: previous $label has no target instruction",
                        line.number
                    ));
                }
                if !declared_labels.insert(parts[1].to_string()) {
                    return Err(format!(
                        "line {}: duplicate label '{}'",
                        line.number, parts[1]
                    ));
                }
                pending_label = Some((parts[1].to_string(), line.number));
            }
            "$choices" => {
                if parts.len() != 2 {
                    return Err(format!(
                        "line {}: expected $choices <positive count>",
                        line.number
                    ));
                }
                let count = parts[1]
                    .parse::<usize>()
                    .ok()
                    .filter(|count| *count > 0)
                    .ok_or_else(|| {
                        format!("line {}: invalid choice count '{}'", line.number, parts[1])
                    })?;
                let choice_label = pending_label
                    .as_ref()
                    .map(|(label, _)| label.clone())
                    .ok_or_else(|| {
                        format!(
                            "line {}: every $choices menu must be immediately preceded by $label",
                            line.number
                        )
                    })?;
                let mut options = Vec::with_capacity(count);
                for _ in 0..count {
                    let mut condition = None;
                    let mut locked_condition = None;
                    let mut option_line =
                        meaningful_line(&lines, &mut cursor).ok_or_else(|| {
                            format!(
                                "line {}: unexpected end of file inside $choices",
                                line.number
                            )
                        })?;
                    let mut option_tokens = tokenize_line(option_line.text.trim())
                        .map_err(|error| format!("line {}: {}", option_line.number, error))?;
                    loop {
                        let gate = option_tokens.first().map(String::as_str);
                        if !matches!(gate, Some("$if" | "$if_locked")) {
                            break;
                        }
                        let gate_parts: Vec<&str> =
                            option_tokens.iter().map(String::as_str).collect();
                        let (parsed, end) = parse_variable_condition(&gate_parts, 1)
                            .map_err(|error| format!("line {}: {}", option_line.number, error))?;
                        if end != gate_parts.len() {
                            return Err(format!(
                                "line {}: choice gate has unexpected token '{}'",
                                option_line.number, gate_parts[end]
                            ));
                        }
                        if gate == Some("$if") {
                            if condition.replace(parsed).is_some() {
                                return Err(format!(
                                    "line {}: duplicate $if gate",
                                    option_line.number
                                ));
                            }
                        } else if locked_condition.replace(parsed).is_some() {
                            return Err(format!(
                                "line {}: duplicate $if_locked gate",
                                option_line.number
                            ));
                        }
                        option_line = meaningful_line(&lines, &mut cursor).ok_or_else(|| {
                            format!("line {}: missing choice after condition", line.number)
                        })?;
                        option_tokens = tokenize_line(option_line.text.trim())
                            .map_err(|error| format!("line {}: {}", option_line.number, error))?;
                    }

                    let mut option_parts: Vec<&str> =
                        option_tokens.iter().map(String::as_str).collect();
                    if option_parts.len() < 4 || option_parts[option_parts.len() - 2] != "$jump" {
                        return Err(format!(
                            "line {}: choice must end with $jump <label>",
                            option_line.number
                        ));
                    }
                    let target = option_parts[option_parts.len() - 1].to_string();
                    option_parts.truncate(option_parts.len() - 2);
                    let mc_sender = if option_parts
                        .first()
                        .is_some_and(|sender| sender.eq_ignore_ascii_case("[mc]"))
                    {
                        "[mc]"
                    } else {
                        "mc"
                    };
                    let (text, image) =
                        parse_message_payload(&option_parts, mc_sender, option_line.number)?;
                    targets.push((target.clone(), option_line.number));
                    options.push(MessageChoice {
                        text,
                        image,
                        target,
                        condition,
                        locked_condition,
                    });
                }
                let index = instructions.len();
                attach_pending_label(&mut pending_label, &mut labels, index);
                instructions.push(MessageInstruction::Choice {
                    label: choice_label,
                    options,
                });
            }
            "$set" => {
                let set = parse_set_directive(&parts)
                    .map_err(|error| format!("line {}: {}", line.number, error))?;
                let index = instructions.len();
                attach_pending_label(&mut pending_label, &mut labels, index);
                instructions.push(MessageInstruction::Set(set));
            }
            "$jump" => {
                if parts.len() != 2 {
                    return Err(format!("line {}: expected $jump <label>", line.number));
                }
                let index = instructions.len();
                attach_pending_label(&mut pending_label, &mut labels, index);
                targets.push((parts[1].to_string(), line.number));
                instructions.push(MessageInstruction::Jump {
                    target: parts[1].to_string(),
                    condition: None,
                });
            }
            "$if" => {
                let (condition, end) = parse_variable_condition(&parts, 1)
                    .map_err(|error| format!("line {}: {}", line.number, error))?;
                if !matches!(parts.get(end), Some(&"jump" | &"$jump"))
                    || parts.get(end + 1).is_none()
                    || parts.len() != end + 2
                {
                    return Err(format!(
                        "line {}: expected $if var ... jump <label>",
                        line.number
                    ));
                }
                let target = parts[end + 1].to_string();
                let index = instructions.len();
                attach_pending_label(&mut pending_label, &mut labels, index);
                targets.push((target.clone(), line.number));
                instructions.push(MessageInstruction::Jump {
                    target,
                    condition: Some(condition),
                });
            }
            "$if_locked" => {
                return Err(format!(
                    "line {}: $if_locked is only valid immediately before a choice",
                    line.number
                ));
            }
            "$end" => {
                if parts.len() != 1 {
                    return Err(format!("line {}: $end takes no arguments", line.number));
                }
                let index = instructions.len();
                attach_pending_label(&mut pending_label, &mut labels, index);
                instructions.push(MessageInstruction::End);
                saw_end = true;
                if meaningful_line(&lines, &mut cursor).is_some() {
                    return Err(format!(
                        "line {}: no instructions are allowed after $end",
                        line.number
                    ));
                }
                break;
            }
            directive if directive.starts_with('$') => {
                return Err(format!(
                    "line {}: unknown directive '{}'",
                    line.number, directive
                ));
            }
            _ if command.eq_ignore_ascii_case("mc") || command.eq_ignore_ascii_case("[mc]") => {
                let mc_sender = if command.eq_ignore_ascii_case("[mc]") {
                    "[mc]"
                } else {
                    "mc"
                };
                let (text, image) = parse_message_payload(&parts, mc_sender, line.number)?;
                let index = instructions.len();
                attach_pending_label(&mut pending_label, &mut labels, index);
                instructions.push(MessageInstruction::Outgoing { text, image });
            }
            _ => {
                let canonical_contact = contact.as_ref().unwrap();
                let authored_sender = configured_contact(parts[0]).ok_or_else(|| {
                    format!("line {}: unknown sender '{}'", line.number, parts[0])
                })?;
                if authored_sender != *canonical_contact {
                    return Err(format!(
                        "line {}: sender '{}' does not match $contact {}",
                        line.number, parts[0], canonical_contact
                    ));
                }
                let (text, image) = parse_message_payload(&parts, parts[0], line.number)?;
                let index = instructions.len();
                attach_pending_label(&mut pending_label, &mut labels, index);
                instructions.push(MessageInstruction::Incoming { text, image });
            }
        }
    }

    let contact = contact.ok_or("message script is missing $contact".to_string())?;
    if let Some((label, line)) = pending_label {
        return Err(format!(
            "line {}: label '{}' has no target instruction",
            line, label
        ));
    }
    if !saw_end {
        return Err("message script must end with $end".to_string());
    }
    for (target, line) in &targets {
        if !labels.contains_key(target) {
            return Err(format!("line {}: unresolved label '{}'", line, target));
        }
    }

    let script = MessageScript {
        id: id.to_string(),
        contact,
        instructions,
        labels,
    };
    reject_immediate_cycles(&script)?;
    Ok(script)
}

fn reject_immediate_cycles(script: &MessageScript) -> Result<(), String> {
    fn visit(script: &MessageScript, index: usize, states: &mut [u8]) -> Result<(), String> {
        if index >= script.instructions.len() {
            return Ok(());
        }
        match states[index] {
            1 => {
                return Err("message script contains a control-flow cycle without a choice".into())
            }
            2 => return Ok(()),
            _ => {}
        }
        states[index] = 1;
        let mut edges = Vec::new();
        match &script.instructions[index] {
            MessageInstruction::Incoming { .. }
            | MessageInstruction::Outgoing { .. }
            | MessageInstruction::Set(_) => edges.push(index + 1),
            MessageInstruction::Jump { target, condition } => {
                edges.push(script.labels[target]);
                if condition.is_some() {
                    edges.push(index + 1);
                }
            }
            MessageInstruction::Choice { .. } | MessageInstruction::End => {}
        }
        for edge in edges {
            visit(script, edge, states)?;
        }
        states[index] = 2;
        Ok(())
    }

    let mut states = vec![0; script.instructions.len()];
    for index in 0..script.instructions.len() {
        visit(script, index, &mut states)?;
    }
    Ok(())
}

fn load_script(id: &str) -> Result<MessageScript, String> {
    let path = std::path::PathBuf::from(crate::i18n::localized_script_path(
        &script_path(id)?.to_string_lossy(),
    ));
    let source =
        std::fs::read_to_string(&path).map_err(|error| format!("{}: {}", path.display(), error))?;
    compile_source(id, &source).map_err(|error| format!("{}: {}", path.display(), error))
}

pub(crate) fn validate_message_script(id: &str) -> Result<(), String> {
    load_script(id).map(|_| ())
}

fn visible_choices<'a>(choices: &'a [MessageChoice], player: &Player) -> Vec<&'a MessageChoice> {
    let visible: Vec<&MessageChoice> = choices
        .iter()
        .filter(|choice| {
            choice
                .condition
                .as_ref()
                .is_none_or(|gate| gate.eval(player))
        })
        .collect();
    if visible.is_empty() {
        choices.iter().collect()
    } else {
        visible
    }
}

fn choice_at_label<'a>(
    script: &'a MessageScript,
    label: &str,
) -> Result<&'a [MessageChoice], String> {
    let index = script
        .labels
        .get(label)
        .copied()
        .ok_or_else(|| format!("choice label '{}' no longer exists", label))?;
    match &script.instructions[index] {
        MessageInstruction::Choice {
            label: actual,
            options,
        } if actual == label => Ok(options),
        _ => Err(format!(
            "label '{}' no longer identifies a choice menu",
            label
        )),
    }
}

fn run_until_pause(
    player: &mut Player,
    script: &MessageScript,
    mut index: usize,
    read: bool,
) -> Result<RunStop, String> {
    let mut steps = 0usize;
    while let Some(instruction) = script.instructions.get(index) {
        steps += 1;
        if steps > script.instructions.len().saturating_mul(2).max(1) {
            return Err("message script exceeded its automatic execution limit".to_string());
        }
        match instruction {
            MessageInstruction::Incoming { text, image } => {
                receive_message_message(
                    &mut player.phone_state.messages,
                    Message {
                        sender: script.contact.clone(),
                        message: text.clone(),
                        image: image.clone(),
                        timestamp: get_unix_time(),
                        ..Message::default()
                    },
                    read,
                );
                index += 1;
            }
            MessageInstruction::Outgoing { text, image } => {
                send_message_message(
                    &mut player.phone_state.messages,
                    script.contact.clone(),
                    Message {
                        sender: "[mc]".to_string(),
                        message: text.clone(),
                        image: image.clone(),
                        timestamp: get_unix_time(),
                        mc_sent_message: true,
                        ..Message::default()
                    },
                );
                index += 1;
            }
            MessageInstruction::Choice { label, .. } => {
                return Ok(RunStop::Choice(label.clone()));
            }
            MessageInstruction::Set(set) => {
                apply_variable_sets(std::slice::from_ref(set), player);
                index += 1;
            }
            MessageInstruction::Jump { target, condition } => {
                if condition
                    .as_ref()
                    .is_none_or(|condition| condition.eval(player))
                {
                    index = script.labels[target];
                } else {
                    index += 1;
                }
            }
            MessageInstruction::End => return Ok(RunStop::End),
        }
    }
    Err("message script ran past its required $end".to_string())
}

fn advance_flow(
    player: &mut Player,
    contact: &str,
    state: &mut ContactMessageFlowState,
    mut next: Option<(MessageScript, usize, bool)>,
) {
    loop {
        let (script, start, read) = if let Some(next) = next.take() {
            next
        } else {
            let Some(script_id) = state.queued.first().cloned() else {
                state.active = None;
                return;
            };
            state.queued.remove(0);
            match load_script(&script_id) {
                Ok(script) if script.contact.eq_ignore_ascii_case(contact) => (script, 0, true),
                Ok(script) => {
                    log::warn!(
                        "MESSAGE SCRIPT SKIPPED: queued '{}' changed contact from '{}' to '{}'",
                        script_id, contact, script.contact
                    );
                    continue;
                }
                Err(error) => {
                    log::warn!("MESSAGE SCRIPT SKIPPED: {}", error);
                    continue;
                }
            }
        };

        match run_until_pause(player, &script, start, read) {
            Ok(RunStop::Choice(choice_label)) => {
                state.active = Some(ActiveMessageFlow {
                    script_id: script.id,
                    choice_label,
                });
                return;
            }
            Ok(RunStop::End) => state.active = None,
            Err(error) => {
                log::warn!("MESSAGE SCRIPT '{}' ABANDONED: {}", script.id, error);
                state.active = None;
            }
        }
    }
}

pub(crate) fn trigger_message_script(player: &mut Player, id: &str) -> Result<(), String> {
    let script = load_script(id)?;
    let contact = canonical_contact_name(&script.contact);
    let mut state = player
        .message_script_flows
        .remove(&contact)
        .unwrap_or_default();
    if state.active.is_some() {
        state.queued.push(id.to_string());
    } else {
        advance_flow(player, &contact, &mut state, Some((script, 0, false)));
    }
    if state.active.is_some() || !state.queued.is_empty() {
        player.message_script_flows.insert(contact, state);
    }
    Ok(())
}

pub(crate) fn has_active_flow(player: &Player, contact: &str) -> bool {
    let contact = canonical_contact_name(contact);
    player
        .message_script_flows
        .get(&contact)
        .is_some_and(|state| state.active.is_some())
}

pub(crate) fn normalize_flow_contacts(flows: &mut HashMap<String, ContactMessageFlowState>) {
    let previous = std::mem::take(flows);
    for (contact, mut state) in previous {
        let key = canonical_contact_name(&contact);
        let existing = flows.entry(key).or_default();
        if existing.active.is_none() {
            existing.active = state.active.take();
        } else if let Some(active) = state.active.take() {
            existing.queued.push(active.script_id);
        }
        existing.queued.append(&mut state.queued);
    }
}

fn response_views(
    player: &Player,
    script: &MessageScript,
    choice_label: &str,
) -> Result<Vec<ResponseOptionView>, String> {
    let choices = choice_at_label(script, choice_label)?;
    Ok(visible_choices(choices, player)
        .into_iter()
        .map(|choice| ResponseOptionView {
            message: Message {
                sender: "[mc]".to_string(),
                message: choice.text.clone(),
                image: choice.image.clone(),
                timestamp: get_unix_time(),
                mc_sent_message: true,
                ..Message::default()
            },
            locked: choice
                .locked_condition
                .as_ref()
                .is_some_and(|condition| !condition.eval(player)),
        })
        .collect())
}

pub(crate) fn scripted_response_options(
    player: &mut Player,
    contact: &str,
) -> Option<Vec<ResponseOptionView>> {
    let contact = canonical_contact_name(contact);
    loop {
        let active = player
            .message_script_flows
            .get(&contact)
            .and_then(|state| state.active.clone())?;
        match load_script(&active.script_id).and_then(|script| {
            if !script.contact.eq_ignore_ascii_case(&contact) {
                return Err(format!(
                    "script contact changed from '{}' to '{}'",
                    contact, script.contact
                ));
            }
            response_views(player, &script, &active.choice_label)
        }) {
            Ok(options) => return Some(options),
            Err(error) => {
                log::warn!(
                    "MESSAGE SCRIPT '{}' ABANDONED WHILE RESTORING '{}': {}",
                    active.script_id, active.choice_label, error
                );
                let mut state = player
                    .message_script_flows
                    .remove(&contact)
                    .unwrap_or_default();
                state.active = None;
                advance_flow(player, &contact, &mut state, None);
                if state.active.is_some() || !state.queued.is_empty() {
                    player.message_script_flows.insert(contact.clone(), state);
                }
            }
        }
    }
}

pub(crate) fn select_scripted_response(
    player: &mut Player,
    contact: &str,
    response_index: usize,
) -> Result<(), String> {
    let contact = canonical_contact_name(contact);
    let mut state = player
        .message_script_flows
        .remove(&contact)
        .ok_or_else(|| format!("contact '{}' has no scripted message flow", contact))?;
    let Some(active) = state.active.take() else {
        player.message_script_flows.insert(contact.clone(), state);
        return Err(format!(
            "contact '{}' has no active scripted choice",
            contact
        ));
    };
    let script = match load_script(&active.script_id) {
        Ok(script) => script,
        Err(error) => {
            state.active = Some(active);
            player.message_script_flows.insert(contact, state);
            return Err(error);
        }
    };
    if !script.contact.eq_ignore_ascii_case(&contact) {
        let error = format!(
            "script contact changed from '{}' to '{}'",
            contact, script.contact
        );
        state.active = Some(active);
        player.message_script_flows.insert(contact, state);
        return Err(error);
    }
    let choices = match choice_at_label(&script, &active.choice_label) {
        Ok(choices) => choices,
        Err(error) => {
            state.active = Some(active);
            player.message_script_flows.insert(contact, state);
            return Err(error);
        }
    };
    let visible = visible_choices(choices, player);
    let Some(selected) = visible.get(response_index) else {
        state.active = Some(active);
        player.message_script_flows.insert(contact, state);
        return Err(format!(
            "response index {} is no longer available",
            response_index
        ));
    };
    if selected
        .locked_condition
        .as_ref()
        .is_some_and(|condition| !condition.eval(player))
    {
        state.active = Some(active);
        player.message_script_flows.insert(contact, state);
        return Err("that response is locked".to_string());
    }

    send_message_message(
        &mut player.phone_state.messages,
        contact.clone(),
        Message {
            sender: "[mc]".to_string(),
            message: selected.text.clone(),
            image: selected.image.clone(),
            timestamp: get_unix_time(),
            mc_sent_message: true,
            ..Message::default()
        },
    );
    let target = script.labels[&selected.target];
    advance_flow(player, &contact, &mut state, Some((script, target, true)));
    if state.active.is_some() || !state.queued.is_empty() {
        player.message_script_flows.insert(contact, state);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::player::default_player;

    const VALID: &str = r#"
$contact ava
ava "Did you take it?" evidence.webp
$label answer
$choices 2
mc "I did." $jump confessed
$if var deny_available == true
$if_locked var deny_locked == false
mc "No." $jump denied
$label confessed
ava "I knew it."
$set confessed true
$jump finish
$label denied
ava "I doubt that."
$label finish
ava "Later."
$end
"#;

    #[test]
    fn compiles_labeled_branching_script() {
        let script = compile_source("ava/test", VALID).unwrap();
        assert_eq!(script.contact, "Ava");
        assert!(script.labels.contains_key("answer"));
        assert!(script.labels.contains_key("finish"));
    }

    #[test]
    fn scripted_thread_can_start_with_an_outgoing_mc_message() {
        let source = r#"
$contact finn
mc "I bought the tickets. Check your email."
finn "Oh, nice. Thank you."
$end
"#;
        let script = compile_source("finn/tickets", source).unwrap();
        let mut player = default_player();
        assert!(matches!(
            run_until_pause(&mut player, &script, 0, false).unwrap(),
            RunStop::End
        ));
        let thread = &player.phone_state.messages.messages["Finn"].messages;
        let sent = &thread[thread.len() - 2];
        let reply = &thread[thread.len() - 1];
        assert!(sent.mc_sent_message);
        assert_eq!(sent.message, "I bought the tickets. Check your email.");
        assert!(!reply.mc_sent_message);
        assert_eq!(reply.message, "Oh, nice. Thank you.");
    }

    #[test]
    fn rejects_unsafe_ids_missing_labels_and_immediate_cycles() {
        assert!(validate_script_id("../secret").is_err());
        assert!(compile_source(
            "ava/bad",
            "$contact ava\nava \"Hi\"\n$choices 1\nmc \"A\" $jump nowhere\n$end"
        )
        .is_err());
        assert!(compile_source(
            "ava/cycle",
            "$contact ava\n$label loop\n$jump loop\n$end"
        )
        .unwrap_err()
        .contains("cycle"));
    }

    #[test]
    fn runtime_branches_sets_variables_and_keeps_transcript_order() {
        let script = compile_source("ava/test", VALID).unwrap();
        let mut player = default_player();
        let stop = run_until_pause(&mut player, &script, 0, false).unwrap();
        assert!(matches!(stop, RunStop::Choice(label) if label == "answer"));
        player.script_variables.insert("deny_available".into(), 1);
        player.script_variables.insert("deny_locked".into(), 1);
        let choices = choice_at_label(&script, "answer").unwrap();
        assert_eq!(visible_choices(choices, &player).len(), 2);
        let views = response_views(&player, &script, "answer").unwrap();
        assert!(!views[0].locked);
        assert!(views[1].locked);
        let target = script.labels["confessed"];
        assert!(matches!(
            run_until_pause(&mut player, &script, target, true).unwrap(),
            RunStop::End
        ));
        assert_eq!(player.script_variables.get("confessed"), Some(&1));
        let thread = &player.phone_state.messages.messages["Ava"];
        assert_eq!(
            thread.messages[thread.messages.len() - 3].image.as_deref(),
            Some("evidence.webp")
        );
        let texts: Vec<&str> = thread
            .messages
            .iter()
            .rev()
            .take(3)
            .map(|message| message.message.as_str())
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .collect();
        assert_eq!(texts, ["Did you take it?", "I knew it.", "Later."]);
    }

    #[test]
    fn same_contact_queues_while_different_contacts_run_independently() {
        let mut player = default_player();
        trigger_message_script(&mut player, "_fixtures/ava_first").unwrap();
        trigger_message_script(&mut player, "_fixtures/ava_second").unwrap();
        trigger_message_script(&mut player, "_fixtures/finn_first").unwrap();

        assert_eq!(player.message_script_flows["Ava"].queued.len(), 1);
        assert!(player.message_script_flows["Finn"].active.is_some());

        select_scripted_response(&mut player, "Ava", 0).unwrap();
        assert!(!player.message_script_flows.contains_key("Ava"));
        let ava = &player.phone_state.messages.messages["Ava"].messages;
        let tail: Vec<&str> = ava
            .iter()
            .rev()
            .take(3)
            .map(|message| message.message.as_str())
            .collect();
        assert_eq!(
            tail,
            [
                "Queued scripted message.",
                "First flow complete.",
                "Continue."
            ]
        );
    }
}
