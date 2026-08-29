//! Save/restore for a running dialogue: snapshotting the reader position and choice
//! history, and re-anchoring both onto a script that may have been edited since.

use super::*;

// One recorded choice, anchored to the nearest preceding $label so an edited script can still
// resolve it. `menu_offset` is measured from the label line (or from the start of the file when
// no label precedes the menu), in the coordinates the dialogue vector had when the choice was
// made — the same coordinates the replay loop reproduces.
#[derive(Clone, Serialize, Deserialize, Debug)]
pub struct SavedChoiceAnchor {
    pub(crate) menu_label: Option<String>,
    pub(crate) menu_offset: usize,
    pub(crate) option_text: String,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct SavedDialogue {
    pub(crate) current_dialogue_index: usize,
    pub(crate) choices_history: Vec<(usize, usize)>,
    pub(crate) dialogue_file_path: String,
    pub(crate) saved_quest_item_id: Option<i32>,
    pub saved_quest_character: Option<String>,
    // Hash of the script file at save time. When it still matches on load the raw indices above
    // are exact and are used as-is. When it differs (script was edited after the save), the
    // anchors below re-resolve the position and choices against the new script instead of
    // trusting stale indices.
    pub(crate) script_hash: u64,
    pub(crate) anchor_label: Option<String>,
    pub(crate) anchor_offset: usize,
    pub(crate) choice_anchors: Vec<SavedChoiceAnchor>,
    // $call return stack at save time (raw indices into the spliced dialogue vector). Only
    // trusted when the script is byte-identical to save time; cleared by anchor recovery.
    pub(crate) call_stack: Vec<usize>,
}

// Byte-for-byte SavedDialogue layout of save format version 3 (before call_stack), kept so
// player.rs can migrate old save files.
#[derive(Deserialize)]
pub struct SavedDialogueV3 {
    pub(crate) current_dialogue_index: usize,
    pub(crate) choices_history: Vec<(usize, usize)>,
    pub(crate) dialogue_file_path: String,
    pub(crate) saved_quest_item_id: Option<i32>,
    pub saved_quest_character: Option<String>,
    pub(crate) script_hash: u64,
    pub(crate) anchor_label: Option<String>,
    pub(crate) anchor_offset: usize,
    pub(crate) choice_anchors: Vec<SavedChoiceAnchor>,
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
            call_stack: Vec::new(),
        }
    }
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

// Label anchors for each recorded choice, computed in the coordinates the replay loop will have
// when it reaches that choice (by re-running the same splices over the pristine parse).
pub(crate) fn build_save_anchors(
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
        anchors.push(SavedChoiceAnchor {
            menu_label,
            menu_offset,
            option_text,
        });
        splice_choice(&mut dialogues, choice_idx, option_idx);
    }
    anchors
}

// Nearest $label at or before `index`: (label, distance from it). No label -> (None, index),
// i.e. the offset is absolute.
pub(crate) fn nearest_label_at_or_before(
    dialogues: &[Dialogue],
    index: usize,
) -> (Option<String>, usize) {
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
//
// Flow control survives the splice: the option's own $jump goes first on the response line,
// then any $jump/$if/$set that was written after the whole menu (attached to the menu
// dialogue, which is about to disappear).
pub(crate) fn splice_choice(
    dialogues: &mut Vec<Dialogue>,
    menu_index: usize,
    option_index: usize,
) -> bool {
    let Some(menu_dialogue) = dialogues.get(menu_index) else {
        return false;
    };
    let menu_jumps = menu_dialogue.jumps.clone();
    let menu_sets = menu_dialogue.variable_sets.clone();
    let Some(menu) = menu_dialogue.choice_menu.as_ref() else {
        return false;
    };
    let Some(option) = menu.choices.get(option_index) else {
        return false;
    };
    let choice_line = option.choice_dialogue.clone();
    let mut response_line = option.response_dialogue.clone();
    if let Some(target) = &option.jump {
        response_line.jumps.push(DialogueJump {
            target: FlowTarget::Label(target.clone()),
            condition: None,
        });
    }
    response_line.jumps.extend(menu_jumps);
    response_line.variable_sets.extend(menu_sets);
    dialogues.splice(menu_index..=menu_index, [choice_line, response_line]);
    true
}

#[derive(Default)]
pub(crate) struct ResolvedSave {
    pub(crate) replayed_consequences: Vec<Consequence>,
    pub(crate) choices_history: Vec<(usize, usize)>,
    pub(crate) current_index: usize,
    pub(crate) recovery_note: Option<String>,
    // Restored verbatim when the script is unchanged; cleared by recovery because raw indices
    // are meaningless after an edit ($return then falls through with a warning).
    pub(crate) call_stack: Vec<usize>,
}

// Replay a save's recorded choices into a freshly parsed script (mutating `dialogues`) and
// resolve the resume position.
//
// Two paths: when the script file is byte-identical to save time (hash match) the raw saved
// indices are exact and are replayed directly. When the script was edited after the save, each
// choice is re-resolved from its label anchor (falling back to scanning for the nearest menu,
// and matching the picked option by text before trusting its index), so an edit earlier in the
// file can no longer make later choices silently apply to the wrong lines.
pub(crate) fn resolve_saved_dialogue(
    dialogues: &mut Vec<Dialogue>,
    saved: &SavedDialogue,
) -> ResolvedSave {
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
        resolved.call_stack = saved.call_stack.clone();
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
            .and_then(|label| {
                dialogues
                    .iter()
                    .position(|d| d.label.as_deref() == Some(label.as_str()))
            })
            .map(|label_idx| label_idx + anchor.map_or(0, |a| a.menu_offset))
            .unwrap_or(raw_idx);
        let menu_idx = (base..dialogues.len())
            .chain((0..base.min(dialogues.len())).rev())
            .find(|&idx| dialogues[idx].choice_menu.is_some());
        let Some(menu_idx) = menu_idx else {
            resolved.recovery_note = Some(format!(
                "save recovery: dropped choice {} of {} (no menu found near anchor)",
                i + 1,
                saved.choices_history.len()
            ));
            break;
        };

        // Prefer matching the option by its text; fall back to the saved index.
        let menu = dialogues[menu_idx].choice_menu.as_ref().unwrap();
        let option_idx = anchor
            .and_then(|a| {
                menu.choices
                    .iter()
                    .position(|c| c.choice_dialogue.text == a.option_text)
            })
            .or_else(|| (raw_option < menu.choices.len()).then_some(raw_option));
        let Some(option_idx) = option_idx else {
            resolved.recovery_note = Some(format!(
                "save recovery: dropped choice {} of {} (option no longer exists)",
                i + 1,
                saved.choices_history.len()
            ));
            break;
        };

        resolved
            .replayed_consequences
            .extend(menu.choices[option_idx].consequences.clone());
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
        .and_then(|label| {
            dialogues
                .iter()
                .position(|d| d.label.as_deref() == Some(label.as_str()))
        })
        .map(|label_idx| label_idx + saved.anchor_offset)
        .unwrap_or(saved.current_dialogue_index);

    resolved
}

impl DialogueState {
    pub fn to_saved_dialogue(&self) -> SavedDialogue {
        let choice_anchors = self
            .current_dialogue_sequence
            .as_ref()
            .map(|sequence| build_save_anchors(&sequence.initial_dialogues, &self.choices_history))
            .unwrap_or_default();
        let (anchor_label, anchor_offset) = self
            .current_dialogue_sequence
            .as_ref()
            .map(|sequence| {
                nearest_label_at_or_before(&sequence.dialogues, self.current_dialogue_index)
            })
            .unwrap_or((None, self.current_dialogue_index));

        SavedDialogue {
            current_dialogue_index: self.current_dialogue_index,
            choices_history: self.choices_history.clone(),
            dialogue_file_path: self.dialogue_file_path.clone(),
            saved_quest_item_id: self.play_quest_dialogue.then_some(self.quest_item_id),
            saved_quest_character: self
                .play_quest_dialogue
                .then_some(self.quest_character.clone()),
            script_hash: script_file_hash(&self.dialogue_file_path),
            anchor_label,
            anchor_offset,
            choice_anchors,
            call_stack: self.call_stack.clone(),
        }
    }
}
