//! Display text: placeholder interpolation, grammar-sensitive casing and the history backlog.

use super::*;

pub(crate) fn normalize_name_change_input(input: &str) -> Option<String> {
    let name = input.trim();
    (!name.is_empty()).then(|| name.to_string())
}

pub(crate) fn is_text_change(dialogue: &Dialogue) -> bool {
    dialogue.name_change.is_some() || dialogue.word_change.is_some()
}

pub(crate) fn capitalize_first_letter(value: &str) -> String {
    let mut result = String::with_capacity(value.len());
    let mut capitalized = false;
    for character in value.chars() {
        if !capitalized && character.is_alphabetic() {
            result.extend(character.to_uppercase());
            capitalized = true;
        } else {
            result.push(character);
        }
    }
    result
}

pub(crate) fn lowercase_first_letter(value: &str) -> String {
    let mut result = String::with_capacity(value.len());
    let mut lowercased = false;
    for character in value.chars() {
        if !lowercased && character.is_alphabetic() {
            result.extend(character.to_lowercase());
            lowercased = true;
        } else {
            result.push(character);
        }
    }
    result
}

pub(crate) fn placeholder_starts_sentence(rendered_prefix: &str) -> bool {
    let visible = crate::script_text::strip_text_tags(rendered_prefix);
    for character in visible.chars().rev() {
        if character.is_whitespace()
            || matches!(character, '"' | '\'' | '“' | '”' | '‘' | '’' | '(' | '[')
        {
            continue;
        }
        return matches!(character, '.' | '!' | '?' | '~');
    }
    true
}

pub(crate) fn dialogue_box_display_name(
    name: &str,
    is_name_change: bool,
    player: &Player,
) -> String {
    let displayed = if is_name_change {
        name.to_string()
    } else if player.known_characters.contains(&name.to_lowercase())
        || name.eq_ignore_ascii_case(crate::game_config::player_speaker())
        || crate::game_config::is_player_thought(name)
    {
        replace_displayed_name(name, player)
    } else {
        "?".to_string()
    };
    capitalize_first_letter(&displayed)
}

// Append one dialogue line to the history backlog: display name resolved the same way the
// dialogue box resolves it, text with placeholders substituted and {tags} stripped. A free
// function so callers holding a borrow of the dialogue vector can still push.
pub(crate) fn append_backlog(
    backlog: &mut Vec<(String, String)>,
    dialogue: &Dialogue,
    player: &Player,
) {
    const BACKLOG_CAP: usize = 300;
    if dialogue.text.is_empty() {
        return;
    }
    let name = if is_text_change(dialogue) {
        normalize_name_change_input(&dialogue.name).unwrap_or_default()
    } else {
        let player_id = crate::game_config::player_speaker();
        match dialogue.name.as_str() {
            "" => String::new(),
            name if crate::game_config::is_narrator(name) => String::new(),
            name if crate::game_config::is_player_thought(name) => {
                replace_displayed_name(player_id, player)
            }
            name if player.known_characters.contains(&name.to_lowercase())
                || name.eq_ignore_ascii_case(player_id) =>
            {
                replace_displayed_name(name, player)
            }
            _ => "?".to_string(),
        }
    };
    let name = capitalize_first_letter(&name);
    let text =
        crate::script_text::strip_text_tags(&replace_text_placeholders(&dialogue.text, player));
    backlog.push((name, text));
    if backlog.len() > BACKLOG_CAP {
        let drop = backlog.len() - BACKLOG_CAP;
        backlog.drain(..drop);
    }
}

pub(crate) fn numeric_placeholder(key: &str, player: &Player) -> Option<String> {
    if crate::game_config::is_resource(key) {
        return Some(player.resource(key).to_string());
    }
    player
        .script_variables
        .get(key)
        .map(|value| value.to_string())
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
                // Proper names are capitalized wherever they occur.
                result.push_str(&capitalize_first_letter(value));
                // Update last_idx to after ]
                last_idx = end_pos + 1;
            } else if let Some(value) = player.words.get(&key_lower) {
                result.push_str(&text[last_idx..start_pos]);
                let replacement = if placeholder_starts_sentence(&result) {
                    capitalize_first_letter(value)
                } else {
                    lowercase_first_letter(value)
                };
                result.push_str(&replacement);
                // Update last_idx to after ]
                last_idx = end_pos + 1;
            } else if let Some(value) = numeric_placeholder(&key_lower, player) {
                // [money], [elixer] and any $set script variable render as their value.
                // Unset variables stay literal so a typo'd name is visible on screen.
                result.push_str(&text[last_idx..start_pos]);
                result.push_str(&value);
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
    player
        .names
        .get(name)
        .or_else(|| player.words.get(name))
        .cloned()
        .unwrap_or_else(|| name.to_string())
}
