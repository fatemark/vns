//! Scene/state transitions: script flow evaluation, the back trail, and the fade rules
//! that decide when a queued location, audio cue or background belongs to the incoming line.

use super::*;

pub(crate) fn music_at_or_before(dialogues: &[Dialogue], index: usize) -> Option<MusicType> {
    dialogues
        .iter()
        .take(index.saturating_add(1))
        .filter_map(|dialogue| dialogue.music_change.clone())
        .next_back()
}

/// Where the reader goes next: a line, starting with its `first_op`-th arrival directive (non-zero
/// only when a `$call` made from an arrival directive returns).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct CallFrame {
    pub(crate) line: usize,
    pub(crate) first_op: usize,
}

impl CallFrame {
    pub(crate) fn line(line: usize) -> Self {
        Self { line, first_op: 0 }
    }
}

// Most lines a single step may pass through (arrival jumps chaining into each other) before the
// step is treated as a jump loop.
const MAX_FLOW_STEPS: usize = 10_000;

// Where one jump leads when its condition passes. `$call` records `return_to`.
fn jump_destination(
    jump: &DialogueJump,
    dialogues: &[Dialogue],
    player: &Player,
    call_stack: &mut Vec<CallFrame>,
    return_to: CallFrame,
) -> Option<CallFrame> {
    if !jump
        .condition
        .as_ref()
        .is_none_or(|condition| condition.eval(player))
    {
        return None;
    }
    match &jump.target {
        FlowTarget::Return => match call_stack.pop() {
            Some(frame) if frame.line <= dialogues.len() => Some(frame),
            Some(_) => {
                log::warn!("script: $return target is past the end of the script");
                None
            }
            None => {
                log::warn!("script: $return with no matching $call (falling through)");
                None
            }
        },
        FlowTarget::Index(index) => Some(CallFrame::line(*index)),
        FlowTarget::Label(label) | FlowTarget::Call(label) => {
            match dialogues
                .iter()
                .position(|d| d.label.as_deref() == Some(label.as_str()))
            {
                Some(index) => {
                    if matches!(jump.target, FlowTarget::Call(_)) {
                        call_stack.push(return_to);
                    }
                    Some(CallFrame::line(index))
                }
                None => {
                    log::warn!("script: jump label '{}' not found", label);
                    None
                }
            }
        }
    }
}

// Runs one `$set` or effect.
fn run_op(
    op: &LineOp,
    player: &mut Player,
    apply_effect: &mut dyn FnMut(&ScriptEffect, &mut Player),
) {
    match op {
        LineOp::Set(set) => apply_variable_sets(std::slice::from_ref(set), player),
        LineOp::Effect(effect) => apply_effect(effect, player),
        LineOp::Jump(_) => {}
    }
}

/// Leaves line `current`: its `$set`s and effects run in source order, then the first passing
/// jump is taken (or the reader falls through to the next line). Returns where the reader goes;
/// [`arrive`] then runs that line's arrival directives.
pub(crate) fn leave_line(
    dialogues: &[Dialogue],
    current: usize,
    player: &mut Player,
    call_stack: &mut Vec<CallFrame>,
    apply_effect: &mut dyn FnMut(&ScriptEffect, &mut Player),
) -> CallFrame {
    let line = &dialogues[current];
    for op in &line.on_leave {
        run_op(op, player, apply_effect);
    }
    let fall_through = CallFrame::line(current + 1);
    line.jumps
        .iter()
        .find_map(|jump| jump_destination(jump, dialogues, player, call_stack, fall_through))
        .unwrap_or(fall_through)
}

/// Arrives at `destination`: its arrival directives run in order, and a passing jump among them
/// moves the reader on at once. Returns the line that ends up shown, or `None` when the script
/// has ended.
pub(crate) fn arrive(
    dialogues: &[Dialogue],
    destination: CallFrame,
    player: &mut Player,
    call_stack: &mut Vec<CallFrame>,
    apply_effect: &mut dyn FnMut(&ScriptEffect, &mut Player),
) -> Option<usize> {
    let mut at = destination;
    'arrival: for _ in 0..MAX_FLOW_STEPS {
        let line = dialogues.get(at.line)?;
        for (op_index, op) in line.on_enter.iter().enumerate().skip(at.first_op) {
            match op {
                LineOp::Jump(jump) => {
                    let return_to = CallFrame {
                        line: at.line,
                        first_op: op_index + 1,
                    };
                    if let Some(next) =
                        jump_destination(jump, dialogues, player, call_stack, return_to)
                    {
                        at = next;
                        continue 'arrival;
                    }
                }
                other => run_op(other, player, apply_effect),
            }
        }
        return Some(at.line);
    }
    log::warn!(
        "script: stopped after {} arrival jumps in a row (jump loop?)",
        MAX_FLOW_STEPS
    );
    None
}

/// The jumps a line can take when the reader leaves it or arrives at it, for analysis.
pub(crate) fn line_jumps(line: &Dialogue) -> impl Iterator<Item = &DialogueJump> {
    line.jumps
        .iter()
        .chain(line.on_enter.iter().filter_map(|op| match op {
            LineOp::Jump(jump) => Some(jump),
            _ => None,
        }))
}

/// Every `$set` and effect written on a line (leaving and arriving), for analysis.
pub(crate) fn line_ops(line: &Dialogue) -> impl Iterator<Item = &LineOp> {
    line.on_leave
        .iter()
        .chain(line.on_enter.iter())
        .filter(|op| !matches!(op, LineOp::Jump(_)))
}

pub(crate) fn transition_is_fading_out(
    scene_fade: Option<f32>,
    dialogue_text_fade: Option<f32>,
) -> bool {
    scene_fade.is_some_and(|fade| fade < 1.0) || dialogue_text_fade.is_some_and(|fade| fade < 1.0)
}

pub(crate) fn initial_dialogue_scene_fade(movie_scene: Option<usize>) -> Option<f32> {
    // Ordinary dialogue entry already has the world/location backdrop beneath it, so applying
    // the old 0.8 fade progress covered the very first frame in near-black and looked like a
    // flicker. A dialogue that opens directly on a movie keeps the short lead-in because its
    // decoder needs time to produce the first frame before playback takes over the canvas.
    movie_scene.map(|_| 0.8)
}

pub(crate) fn take_audio_commands_for_presented_dialogue(
    pending: &mut Vec<AudioCommand>,
    scene_fade: Option<f32>,
    dialogue_text_fade: Option<f32>,
) -> Vec<AudioCommand> {
    if transition_is_fading_out(scene_fade, dialogue_text_fade) {
        Vec::new()
    } else {
        std::mem::take(pending)
    }
}

pub(crate) fn take_location_update_for_presented_dialogue(
    updated_location: &mut Option<String>,
    updated_building: &mut Option<String>,
    updated_time: &mut Option<u8>,
    scene_fade: Option<f32>,
) -> Option<(String, String, u8)> {
    // The background belongs to the incoming scene. Keep the queued location intact until the
    // outgoing scene has reached black, then consume it exactly once for the fade-in.
    if scene_fade.is_some_and(|fade| fade < 1.0)
        || updated_location.is_none()
        || updated_building.is_none()
        || updated_time.is_none()
    {
        return None;
    }

    Some((
        updated_location.take().unwrap(),
        updated_building.take().unwrap(),
        updated_time.take().unwrap(),
    ))
}

pub(crate) fn dialogue_location_changed(previous: &Dialogue, current: &Dialogue) -> bool {
    previous.new_location != current.new_location || previous.new_building != current.new_building
}

pub fn location_background_path(
    location: &str,
    building: &str,
    time: u8,
    day_background_overrides: &[String],
) -> String {
    crate::game_config::location_background(
        building,
        location,
        crate::game_config::art_variant(time, building, day_background_overrides),
    )
}

pub(crate) fn dialogue_asset_paths(
    dialogue: &Dialogue,
    day_background_overrides: &[String],
) -> Vec<String> {
    let mut paths = std::collections::HashSet::new();
    if let Some(scene) = &dialogue.scene_image {
        paths.insert(scene.clone());
    }
    if let Some(characters) = &dialogue.displayed_characters {
        paths.extend(
            characters
                .iter()
                .map(|character| character.image_path.clone()),
        );
    }
    if let Some(props) = &dialogue.props {
        paths.extend(props.iter().map(|prop| format!("/props/{}.webp", prop)));
    }
    if let Some(background) = &dialogue.background {
        paths.insert(format!("/backgrounds/{}.webp", background));
    }
    if let (Some(location), Some(building)) = (&dialogue.new_location, &dialogue.new_building) {
        paths.insert(location_background_path(
            location,
            building,
            dialogue.time,
            day_background_overrides,
        ));
    }
    paths.into_iter().collect()
}

pub(crate) fn dialogue_index_during_fade(
    current: usize,
    transition_from: Option<usize>,
    scene_fade: Option<f32>,
    dialogue_text_fade: Option<f32>,
) -> usize {
    if transition_is_fading_out(scene_fade, dialogue_text_fade) {
        transition_from.unwrap_or(current)
    } else {
        current
    }
}
