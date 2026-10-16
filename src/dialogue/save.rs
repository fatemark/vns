//! Save/restore for a running dialogue: the reader's position, its `$call` stack and what the
//! dialogue has collected for its outcome reveal, plus re-anchoring a position onto a script
//! that was edited after the save was made.

use super::*;

/// A running dialogue inside a save file.
#[derive(Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct SavedDialogue {
    pub(crate) dialogue_file_path: String,
    pub(crate) saved_quest_item_id: Option<i32>,
    pub saved_quest_character: Option<String>,
    // Hash of the script file at save time. When it still matches on load, `position` and
    // `call_stack` are exact; otherwise the anchor below re-finds the position in the edited
    // script.
    pub(crate) script_hash: u64,
    pub(crate) position: usize,
    pub(crate) anchor: SavedAnchor,
    pub(crate) call_stack: Vec<CallFrame>,
    pub(crate) outcome: PendingOutcome,
    pub(crate) flow: FlowOutcome,
    // Saves made before choice options were compiled into the script store positions in the
    // old layout, where a picked menu was replaced by the option's two lines.
    pub(crate) legacy: Option<LegacyDialoguePosition>,
}

/// A position that survives script edits: the nearest `$label` at or before it, how many lines
/// (menus count as one) after that label, and — inside a choice option — which option and line.
#[derive(Clone, Serialize, Deserialize, Default, Debug, PartialEq, Eq)]
#[serde(default)]
pub(crate) struct SavedAnchor {
    pub(crate) label: Option<String>,
    pub(crate) offset: usize,
    pub(crate) option: Option<(usize, u8)>,
    // The option's caption, matched first so reordered options still resolve.
    pub(crate) option_text: Option<String>,
}

/// Position data of a save written before choice options were compiled into the script.
#[derive(Clone, Serialize, Deserialize, Default, Debug)]
#[serde(default)]
pub(crate) struct LegacyDialoguePosition {
    pub(crate) current_dialogue_index: usize,
    // (menu index, picked option) in old-layout coordinates, oldest first.
    pub(crate) choices_history: Vec<(usize, usize)>,
    pub(crate) anchor_label: Option<String>,
    pub(crate) anchor_offset: usize,
    pub(crate) choice_anchors: Vec<SavedChoiceAnchor>,
    pub(crate) call_stack: Vec<usize>,
}

#[derive(Clone, Serialize, Deserialize, Debug, Default)]
#[serde(default)]
pub struct SavedChoiceAnchor {
    pub(crate) menu_label: Option<String>,
    pub(crate) menu_offset: usize,
    pub(crate) option_text: String,
}

// FNV-1a over the raw script bytes; only compared against hashes produced by this same function,
// so it just needs to be deterministic, not cryptographic.
pub(crate) fn script_file_hash(path: &str) -> u64 {
    let Ok(bytes) = std::fs::read(path) else {
        return 0;
    };
    let mut hash: u64 = 0xcbf29ce484222325;
    for byte in bytes {
        hash ^= byte as u64;
        hash = hash.wrapping_mul(0x100000001b3);
    }
    // 0 is reserved for "unknown" (legacy saves / unreadable file).
    if hash == 0 {
        1
    } else {
        hash
    }
}

// Lines a main line counts for in the old layout: a menu became two lines when picked.
fn legacy_weight(line: &Dialogue) -> usize {
    if line.option_of.is_some() {
        0
    } else if line.choice_menu.is_some() {
        2
    } else {
        1
    }
}

/// The nearest `$label` at or before `index` and the distance from it in old-layout lines (a
/// menu counts as two, option lines as part of their menu). Used for persistent ids — the
/// seen-text history — so data recorded before options were compiled into the script keeps
/// matching.
pub(crate) fn legacy_anchor(dialogues: &[Dialogue], index: usize) -> (Option<String>, usize) {
    let index = index.min(dialogues.len().saturating_sub(1));
    if let Some(slot) = dialogues.get(index).and_then(|line| line.option_of) {
        let (label, offset) = legacy_anchor(dialogues, slot.menu);
        return (label, offset + slot.step as usize);
    }
    let mut offset = 0;
    for i in (0..=index).rev() {
        if i < index {
            offset += legacy_weight(&dialogues[i]);
        }
        if let Some(label) = &dialogues[i].label {
            return (Some(label.clone()), offset);
        }
    }
    (None, offset)
}

/// The anchor of the line at `index`.
pub(crate) fn anchor_for(dialogues: &[Dialogue], index: usize) -> SavedAnchor {
    let index = index.min(dialogues.len().saturating_sub(1));
    let (main, option) = match dialogues.get(index).and_then(|line| line.option_of) {
        Some(slot) => (slot.menu, Some((slot.option, slot.step))),
        None => (index, None),
    };
    let option_text = option.and_then(|(option, _)| {
        dialogues[main]
            .choice_menu
            .as_ref()
            .and_then(|menu| menu.choices.get(option))
            .map(|choice| choice.text.clone())
    });
    let mut offset = 0;
    let mut label = None;
    for i in (0..=main).rev() {
        if i < main && dialogues[i].option_of.is_none() {
            offset += 1;
        }
        if let Some(found) = &dialogues[i].label {
            label = Some(found.clone());
            break;
        }
    }
    SavedAnchor {
        label,
        offset,
        option,
        option_text,
    }
}

// The main line `offset` main lines after `start`.
fn main_line_after(dialogues: &[Dialogue], start: usize, offset: usize) -> Option<usize> {
    let mut remaining = offset;
    for (i, line) in dialogues.iter().enumerate().skip(start) {
        if line.option_of.is_some() {
            continue;
        }
        if remaining == 0 {
            return Some(i);
        }
        remaining -= 1;
    }
    None
}

/// Finds an anchor in a (possibly edited) script.
pub(crate) fn resolve_anchor(dialogues: &[Dialogue], anchor: &SavedAnchor) -> Option<usize> {
    let start = match &anchor.label {
        Some(label) => dialogues
            .iter()
            .position(|d| d.label.as_deref() == Some(label.as_str()))?,
        None => 0,
    };
    let main = main_line_after(dialogues, start, anchor.offset)?;
    match anchor.option {
        None => Some(main),
        Some((option, step)) => {
            let menu = dialogues[main].choice_menu.as_ref()?;
            let choice = anchor
                .option_text
                .as_ref()
                .and_then(|text| menu.choices.iter().find(|choice| &choice.text == text))
                .or_else(|| menu.choices.get(option))?;
            Some(choice.line + step.min(1) as usize)
        }
    }
}

/// Where a loaded dialogue resumes.
#[derive(Default)]
pub(crate) struct ResolvedSave {
    pub(crate) current_index: usize,
    pub(crate) call_stack: Vec<CallFrame>,
    // Saves from the old layout: effects their dialogue would have granted at the end, which
    // must be applied now because the current runtime applies effects as they are passed.
    pub(crate) legacy_effects: Vec<ScriptEffect>,
    pub(crate) recovery_note: Option<String>,
}

pub(crate) fn resolve_saved_dialogue(
    dialogues: &[Dialogue],
    saved: &SavedDialogue,
) -> ResolvedSave {
    let script_unchanged = saved.script_hash != 0
        && saved.script_hash
            == script_file_hash(&crate::paths::resolve_saved_game_path(
                &saved.dialogue_file_path,
            ));
    if let Some(legacy) = &saved.legacy {
        return resolve_legacy(dialogues, legacy, script_unchanged);
    }
    let last = dialogues.len().saturating_sub(1);
    if script_unchanged {
        return ResolvedSave {
            current_index: saved.position.min(last),
            call_stack: saved.call_stack.clone(),
            ..ResolvedSave::default()
        };
    }
    match resolve_anchor(dialogues, &saved.anchor) {
        Some(index) => ResolvedSave {
            current_index: index,
            recovery_note: Some(
                "save recovery: script changed since save; position re-anchored".into(),
            ),
            ..ResolvedSave::default()
        },
        None => ResolvedSave {
            current_index: saved.position.min(last),
            recovery_note: Some(
                "save recovery: the saved position's label no longer exists; resuming at the saved line number"
                    .into(),
            ),
            ..ResolvedSave::default()
        },
    }
}

// Old-layout saves. The old runtime replaced each picked menu with the option's two lines, so
// its indices count every picked menu twice. Rebuild that layout as a list of current indices,
// look the saved position up in it, and collect what the old runtime would still have granted.
fn resolve_legacy(
    dialogues: &[Dialogue],
    legacy: &LegacyDialoguePosition,
    script_unchanged: bool,
) -> ResolvedSave {
    // Current index of every line of the old layout, before any choice is applied.
    let mut layout: Vec<usize> = (0..dialogues.len())
        .filter(|&i| dialogues[i].option_of.is_none())
        .collect();
    let mut picked: Vec<(usize, usize)> = Vec::new();
    let mut note = None;
    for (n, &(raw_menu, raw_option)) in legacy.choices_history.iter().enumerate() {
        let anchor = legacy.choice_anchors.get(n);
        // Where the menu sits in the old layout: raw index when the script is unchanged,
        // otherwise its label anchor, then the nearest menu around it.
        let base = if script_unchanged {
            raw_menu
        } else {
            anchor
                .and_then(|anchor| anchor.menu_label.as_ref())
                .and_then(|label| {
                    layout
                        .iter()
                        .position(|&i| dialogues[i].label.as_deref() == Some(label.as_str()))
                })
                .map(|position| position + anchor.map_or(0, |anchor| anchor.menu_offset))
                .unwrap_or(raw_menu)
        };
        let Some(position) = (base..layout.len())
            .chain((0..base.min(layout.len())).rev())
            .find(|&p| dialogues[layout[p]].choice_menu.is_some())
        else {
            note = Some(format!(
                "save recovery: dropped choice {} of {} (no menu found)",
                n + 1,
                legacy.choices_history.len()
            ));
            break;
        };
        let menu_index = layout[position];
        let menu = dialogues[menu_index].choice_menu.as_ref().unwrap();
        let option = anchor
            .and_then(|anchor| {
                menu.choices
                    .iter()
                    .position(|choice| choice.text == anchor.option_text)
            })
            .or_else(|| (raw_option < menu.choices.len()).then_some(raw_option));
        let Some(option) = option else {
            note = Some(format!(
                "save recovery: dropped choice {} of {} (option no longer exists)",
                n + 1,
                legacy.choices_history.len()
            ));
            break;
        };
        let line = menu.choices[option].line;
        layout.splice(position..=position, [line, line + 1]);
        picked.push((menu_index, option));
    }

    let old_index = if script_unchanged {
        legacy.current_dialogue_index
    } else {
        legacy
            .anchor_label
            .as_ref()
            .and_then(|label| {
                layout
                    .iter()
                    .position(|&i| dialogues[i].label.as_deref() == Some(label.as_str()))
            })
            .map(|position| position + legacy.anchor_offset)
            .unwrap_or(legacy.current_dialogue_index)
    };
    let current_index = layout
        .get(old_index.min(layout.len().saturating_sub(1)))
        .copied()
        .unwrap_or(0);

    // The old runtime applied every `$stats`/`$items`/... of the script, and the consequences
    // of every picked option, when the dialogue ended. Effects before the resume point have no
    // other chance to apply, so grant them now; those after it apply as the reader passes them.
    let mut legacy_effects = Vec::new();
    for line in dialogues.iter().take(current_index) {
        if line.option_of.is_some() {
            continue;
        }
        for op in line.on_enter.iter().chain(line.on_leave.iter()) {
            if let LineOp::Effect(effect) = op {
                legacy_effects.push(effect.as_ref().clone());
            }
        }
    }
    for (menu_index, option) in picked {
        let line = dialogues[menu_index].choice_menu.as_ref().unwrap().choices[option].line;
        for op in &dialogues[line].on_enter {
            if let LineOp::Effect(effect) = op {
                legacy_effects.push(effect.as_ref().clone());
            }
        }
    }

    ResolvedSave {
        current_index,
        // Old-layout return indices cannot be mapped reliably; a `$return` falls through.
        call_stack: Vec::new(),
        legacy_effects,
        recovery_note: note.or_else(|| {
            (!script_unchanged).then(|| "save recovery: script changed since save".to_string())
        }),
    }
}

impl DialogueState {
    pub fn to_saved_dialogue(&self) -> SavedDialogue {
        let anchor = self
            .current_dialogue_sequence
            .as_ref()
            .map(|sequence| anchor_for(&sequence.dialogues, self.current_dialogue_index))
            .unwrap_or_default();

        SavedDialogue {
            // Root-independent spelling, so the save loads wherever the game folder lives.
            dialogue_file_path: crate::paths::canonical_game_path(&self.dialogue_file_path),
            saved_quest_item_id: self.play_quest_dialogue.then_some(self.quest_item_id),
            saved_quest_character: self
                .play_quest_dialogue
                .then_some(self.quest_character.clone()),
            script_hash: script_file_hash(&self.dialogue_file_path),
            position: self.current_dialogue_index,
            anchor,
            call_stack: self.call_stack.clone(),
            outcome: self.outcome.clone(),
            flow: self.flow.clone(),
            legacy: None,
        }
    }
}
