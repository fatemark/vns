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

// Where to go after advancing past `current`: the first jump whose condition passes, resolved by
// label search (labels live on Dialogue so they survive choice splices). None = fall through +1.
// $call pushes the fall-through index onto `call_stack` before jumping; $return pops it.
pub(crate) fn evaluate_flow(
    dialogues: &[Dialogue],
    current: usize,
    player: &Player,
    call_stack: &mut Vec<usize>,
) -> Option<usize> {
    for jump in &dialogues[current].jumps {
        let passes = match &jump.condition {
            None => true,
            Some(condition) => condition.eval(player),
        };
        if !passes {
            continue;
        }
        match &jump.target {
            FlowTarget::Return => match call_stack.pop() {
                Some(return_index) if return_index < dialogues.len() => return Some(return_index),
                Some(_) => {
                    println!("script warning: $return target is past the end of the script");
                    return None;
                }
                None => {
                    println!("script warning: $return with no matching $call (falling through)");
                    return None;
                }
            },
            FlowTarget::Label(label) | FlowTarget::Call(label) => {
                if let Some(index) = dialogues
                    .iter()
                    .position(|d| d.label.as_deref() == Some(label.as_str()))
                {
                    if matches!(jump.target, FlowTarget::Call(_)) {
                        call_stack.push(current + 1);
                    }
                    return Some(index);
                } else {
                    println!("script warning: jump label '{}' not found", label);
                }
            }
        }
    }
    None
}

// Back follows the route the player actually saw. Falling back to the adjacent raw index keeps
// Back useful immediately after loading an older save, which has no in-memory navigation trail.
pub(crate) fn previous_visited_dialogue(
    current: usize,
    navigation_history: &mut Vec<usize>,
) -> Option<usize> {
    navigation_history.pop().or_else(|| current.checked_sub(1))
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
    let variant = if crate::game_config::is_day(time)
        || day_background_overrides
            .iter()
            .any(|override_building| override_building == building)
    {
        "default"
    } else {
        "night"
    };
    format!(
        "/locations/{}/{}/{}.webp",
        building.to_lowercase(),
        location.to_lowercase(),
        variant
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
