//! On-stage cast bookkeeping: which characters are shown, and where each sprite lands
//! while the cross-fade slides it between stage slots.

use super::*;

pub(crate) fn adjust_displayed_characters(
    old_displayed_characters: &[DisplayedCharacter],
    character_parts: &Vec<String>,
    alt_outfits: &HashMap<String, String>,
    character_height_factors: &HashMap<String, f32>,
    speaking_character: Option<&str>,
    speaking_character_emotion: Option<&str>,
) -> Vec<DisplayedCharacter> {
    let mut new_displayed_characters = Vec::new();
    let old_len = old_displayed_characters.len();

    let mut mirrored = false;
    for part in character_parts {
        if *part == "$mirror" {
            mirrored = true;
            continue;
        }
        let mut emotion = if speaking_character.is_some() && *part == speaking_character.unwrap() {
            speaking_character_emotion.unwrap().to_string()
        } else {
            "neutral".to_string()
        };

        if old_len != 0 {
            // If character exists in old_displayed_characters, use their previous emotion
            if let Some(old_char) = old_displayed_characters.iter().find(|c| c.name == *part) {
                emotion = match (speaking_character, speaking_character_emotion) {
                    (Some(char), Some(emotion)) if *part == char => emotion.to_string(),
                    _ => old_char.emotion.to_string(),
                };
            }
        }

        let outfit = alt_outfits
            .get(&part.to_lowercase())
            .map_or("default", |s| s);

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

        let requested_emotion = emotion.clone();
        let image_path = get_character_image_path(part, outfit, &mut emotion, None);

        new_displayed_characters.push(DisplayedCharacter {
            name: part.to_string(),
            emotion: emotion.clone(),
            height_factor: character_height_factors
                .get(&part.to_ascii_lowercase())
                .copied()
                .unwrap_or(1.0),
            image_path,
            requested_emotion,
            outfit: outfit.to_string(),
            mirrored,
        });
    }
    new_displayed_characters
}

pub(crate) fn set_displayed_character_height_factor(
    displayed_characters: &mut [DisplayedCharacter],
    character: &str,
    factor: f32,
) {
    for displayed in displayed_characters {
        if displayed.name.eq_ignore_ascii_case(character) {
            displayed.height_factor = factor;
        }
    }
}

pub(crate) fn displayed_character_visual_matches(
    old: &DisplayedCharacter,
    current: &DisplayedCharacter,
) -> bool {
    old.image_path == current.image_path
        && old.height_factor.to_bits() == current.height_factor.to_bits()
        && old.mirrored == current.mirrored
}

pub(crate) fn displayed_character_height_ratio(character: &DisplayedCharacter) -> f32 {
    CHARACTER_HEIGHTS.ratio_to_default(&character.name) * character.height_factor
}

// A character cross-fade follows the incoming position and orientation, but the outgoing image
// keeps its own saved height until it has faded away. Both images remain anchored to the bottom
// of the viewport. This keeps movement/mirroring aligned without making a `$height` directive
// resize the previous snapshot prematurely.
pub(crate) fn displayed_character_cross_fade_transform(
    outgoing: &DisplayedCharacter,
    current: &DisplayedCharacter,
    base_target_height: f32,
    image_height: f32,
    current_x: f32,
    baseline_y: f32,
) -> ([f32; 2], [f32; 2]) {
    let target_height = base_target_height * displayed_character_height_ratio(outgoing);
    let image_scale = target_height / image_height;
    (
        [
            if current.mirrored {
                -image_scale
            } else {
                image_scale
            },
            image_scale,
        ],
        [current_x, baseline_y - target_height],
    )
}

// Where one character's sprite lands on screen: exactly the dest/scale handed to DrawParam, so
// `dest_x` already accounts for mirrored sprites anchoring at their right edge.
#[derive(Clone, Copy, Debug)]
pub(crate) struct CharacterPlacement {
    pub(crate) dest_x: f32,
    pub(crate) dest_y: f32,
    pub(crate) image_scale: f32,
    pub(crate) scaled_width: f32,
}

impl CharacterPlacement {
    // DrawParam anchors normal sprites at their left edge and mirrored sprites at their right
    // edge. The visual center is therefore the stable coordinate to use while switching between
    // the two orientations.
    pub(crate) fn center_x(self, mirrored: bool) -> f32 {
        if mirrored {
            self.dest_x - self.scaled_width / 2.0
        } else {
            self.dest_x + self.scaled_width / 2.0
        }
    }

    pub(crate) fn dest_x_for_center(self, center_x: f32, mirrored: bool) -> f32 {
        if mirrored {
            center_x + self.scaled_width / 2.0
        } else {
            center_x - self.scaled_width / 2.0
        }
    }
}

pub(crate) fn interpolated_character_dest_x(
    previous: CharacterPlacement,
    previous_mirrored: bool,
    current: CharacterPlacement,
    current_mirrored: bool,
    progress: f32,
) -> f32 {
    if previous_mirrored == current_mirrored {
        return previous.dest_x + (current.dest_x - previous.dest_x) * progress;
    }

    let previous_center = previous.center_x(previous_mirrored);
    let current_center = current.center_x(current_mirrored);
    let center = previous_center + (current_center - previous_center) * progress;
    current.dest_x_for_center(center, current_mirrored)
}

// Placements for a whole cast, plus the order they are drawn in (later entries overlap earlier
// ones). Computing this as data rather than inline in the draw loop lets the previous cast be
// laid out too, which is what makes a character slide between slots instead of teleporting.
pub(crate) struct CastLayout {
    // Indexed like the cast; None when the sprite failed to load.
    pub(crate) placements: Vec<Option<CharacterPlacement>>,
    pub(crate) draw_order: Vec<usize>,
}

impl CastLayout {
    pub(crate) fn placement(&self, index: usize) -> Option<CharacterPlacement> {
        self.placements.get(index).copied().flatten()
    }
}

// Sprite dimensions per cast member, warming the cache so the draw pass never fails to find them.
pub(crate) fn displayed_character_image_sizes(
    ctx: &Context,
    image_cache: &mut ImageCache,
    characters: &[DisplayedCharacter],
) -> Vec<Option<(f32, f32)>> {
    characters
        .iter()
        .map(
            |character| match check_image_cache(image_cache, ctx, &character.image_path) {
                Ok(image) => Some((image.width() as f32, image.height() as f32)),
                Err(error) => {
                    log::warn!(
                        "Error loading character image {}: {}",
                        character.image_path,
                        error
                    );
                    None
                }
            },
        )
        .collect()
}

// A lone character stands centered; otherwise the cast splits into a left-facing and a
// right-facing group, each spread from its own edge of the stage.
pub(crate) fn layout_displayed_characters(
    characters: &[DisplayedCharacter],
    image_sizes: &[Option<(f32, f32)>],
    viewport_width: f32,
    viewport_height: f32,
    offset_x: f32,
    offset_y: f32,
) -> CastLayout {
    let mut placements = vec![None; characters.len()];
    let mut draw_order = Vec::with_capacity(characters.len());
    let base_target_height = viewport_height * 0.85;
    // (image_scale, scaled_width, scaled_height) for a cast member, or None if its sprite is missing.
    let metrics = |index: usize| -> Option<(f32, f32, f32)> {
        let (image_width, image_height) = image_sizes.get(index).copied().flatten()?;
        let target_height =
            base_target_height * displayed_character_height_ratio(&characters[index]);
        let image_scale = target_height / image_height;
        Some((
            image_scale,
            image_width * image_scale,
            image_height * image_scale,
        ))
    };
    let baseline_y = offset_y + viewport_height;

    if characters.len() == 1 {
        if let Some((image_scale, scaled_width, scaled_height)) = metrics(0) {
            placements[0] = Some(CharacterPlacement {
                dest_x: offset_x + (viewport_width - scaled_width) / 2.0,
                dest_y: baseline_y - scaled_height,
                image_scale,
                scaled_width,
            });
            draw_order.push(0);
        }
        return CastLayout {
            placements,
            draw_order,
        };
    }

    let mut left: Vec<usize> = (0..characters.len())
        .filter(|&index| !characters[index].mirrored)
        .collect();
    let right: Vec<usize> = (0..characters.len())
        .filter(|&index| characters[index].mirrored)
        .collect();

    if !left.is_empty() {
        // A crowd is spread evenly; a pair is packed inward from the quarter mark, nearest first.
        let spacing = if left.len() > 2 {
            Some(viewport_width * 0.45 / left.len() as f32)
        } else {
            left.reverse();
            None
        };
        let mut x_space = offset_x + viewport_width * 0.25;
        for (slot, &index) in left.iter().enumerate() {
            let Some((image_scale, scaled_width, scaled_height)) = metrics(index) else {
                continue;
            };
            if spacing.is_none() && slot > 0 {
                x_space -= scaled_width;
            }
            let dest_x = match spacing {
                Some(spacing) => offset_x + slot as f32 * spacing,
                None => x_space,
            };
            placements[index] = Some(CharacterPlacement {
                dest_x,
                dest_y: baseline_y - scaled_height,
                image_scale,
                scaled_width,
            });
            draw_order.push(index);
        }
    }

    if !right.is_empty() {
        let spacing = if right.len() > 2 {
            Some(viewport_width * 0.45 / right.len() as f32)
        } else {
            None
        };
        let mut x_space = offset_x + viewport_width * 0.75;
        for (slot, &index) in right.iter().enumerate() {
            let Some((image_scale, scaled_width, scaled_height)) = metrics(index) else {
                continue;
            };
            // The rightmost sprite hangs off the three-quarter mark; the rest stack to its right.
            if slot == 0 {
                x_space -= scaled_width;
            }
            let x = if characters[index].name.to_lowercase() == "dragon" {
                viewport_width * 0.75 - scaled_width * 0.5
            } else if let Some(spacing) = spacing {
                offset_x + viewport_width
                    - scaled_width
                    - ((right.len() - 1 - slot) as f32 * spacing)
            } else {
                x_space
            };
            x_space += scaled_width;
            placements[index] = Some(CharacterPlacement {
                // Mirrored sprites draw with a negative x scale, which flips them about dest.
                dest_x: x + scaled_width,
                dest_y: baseline_y - scaled_height,
                image_scale,
                scaled_width,
            });
            draw_order.push(index);
        }
    }

    CastLayout {
        placements,
        draw_order,
    }
}

// Eased 0..1 slide progress: characters accelerate out of their old slot and settle into the new
// one, and finish moving before the cross-fade does.
pub(crate) fn displayed_character_move_progress(fade_progress: f32) -> f32 {
    let t = (fade_progress / DISPLAYED_CHARACTERS_MOVE_FRACTION).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

pub(crate) fn adjust_single_displayed_character(
    displayed_characters: &mut [DisplayedCharacter],
    character: &str,
    emotion: &str,
    alt_outfits: &HashMap<String, String>,
    aliases: &HashMap<String, String>,
) {
    let mut temp_char = if crate::game_config::is_player_thought(character) {
        crate::game_config::player_speaker()
    } else {
        character
    };

    if let Some(alias) = aliases.get(temp_char) {
        temp_char = alias.as_str();
    }

    if let Some(char) = displayed_characters
        .iter_mut()
        .find(|c| c.name.to_lowercase() == temp_char.to_lowercase())
    {
        let mut current_emotion = emotion.to_string();
        let outfit = alt_outfits.get(temp_char).map_or("default", |s| s);
        let image_path = get_character_image_path(
            temp_char,
            outfit,
            &mut current_emotion,
            Some(char.emotion.as_str()),
        );

        char.emotion = current_emotion;
        char.image_path = image_path;
        char.requested_emotion = emotion.to_string();
        char.outfit = outfit.to_string();
    }
}
