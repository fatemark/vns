use ggez::graphics::Image;
use serde::{Deserialize, Serialize};
use std::collections::{hash_map::Entry, HashMap};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::player::Player;
use crate::quests::{Quest, QuestItem};

#[derive(Clone, Serialize, Deserialize, Debug)]
pub struct Messages {
    pub messages: HashMap<String, MessagesBySender>,
}

// A message thread's map key is also the name rendered by the phone UI. Resolve every spelling
// of a configured contact (id, display name, asset slug, or alias) to that contact's canonical
// display name so identity remains case-insensitive without showing lowercase script ids.
pub fn canonical_contact_name(name: &str) -> String {
    let name = name.trim();
    if name.eq_ignore_ascii_case("[mc]") {
        return "[mc]".to_string();
    }
    crate::game_config::get()
        .characters
        .characters
        .iter()
        .find(|character| {
            character.id.eq_ignore_ascii_case(name)
                || character.display_name.eq_ignore_ascii_case(name)
                || character.asset_slug.eq_ignore_ascii_case(name)
                || character
                    .aliases
                    .iter()
                    .any(|alias| alias.eq_ignore_ascii_case(name))
        })
        .map(|character| character.display_name.clone())
        // Preserve the authored spelling for non-character senders. Thread lookup below remains
        // case-insensitive even when no configured display name exists.
        .unwrap_or_else(|| name.to_string())
}

fn contact_thread_key(messages: &Messages, name: &str) -> String {
    let canonical_name = canonical_contact_name(name);
    messages
        .messages
        .keys()
        .find(|existing| existing.eq_ignore_ascii_case(&canonical_name))
        .cloned()
        .unwrap_or(canonical_name)
}

#[derive(Clone, Serialize, Deserialize, Debug, Default)]
pub struct MessagesBySender {
    pub messages: Vec<Message>,
    pub notified_last_message: bool,
    pub read: bool,
    pub message_index: u32,
}

impl Messages {
    // Canonicalize and merge threads from older saves that may contain both `rose` and `Rose`.
    // A merged thread stays unread/unnotified if either source thread still was, and messages
    // retain chronological order.
    pub fn normalize_contact_threads(&mut self) {
        let previous = std::mem::take(&mut self.messages);
        for (name, mut thread) in previous {
            let canonical_name = canonical_contact_name(&name);
            for message in &mut thread.messages {
                canonicalize_message_senders(message);
            }
            let thread_key = self
                .messages
                .keys()
                .find(|existing| existing.eq_ignore_ascii_case(&canonical_name))
                .cloned()
                .unwrap_or(canonical_name);
            match self.messages.entry(thread_key) {
                Entry::Vacant(entry) => {
                    thread.message_index = thread.messages.len().saturating_sub(1) as u32;
                    entry.insert(thread);
                }
                Entry::Occupied(mut entry) => {
                    let existing = entry.get_mut();
                    existing.read &= thread.read;
                    existing.notified_last_message &= thread.notified_last_message;
                    existing.messages.append(&mut thread.messages);
                    existing.messages.sort_by_key(|message| message.timestamp);
                    existing.message_index = existing.messages.len().saturating_sub(1) as u32;
                }
            }
        }
    }
}

#[derive(Clone, Serialize, Deserialize, Debug)]
pub struct Message {
    pub sender: String,
    pub message: String,
    pub image: Option<String>,
    pub optional_mc_responses: Option<Vec<Message>>,
    pub character_responses: Option<Vec<Message>>,
    pub quest_item: Option<(String, QuestItem)>,
    pub quest: Option<Vec<Quest>>,
    pub timestamp: u32,
    pub mc_sent_message: bool,
}

impl Default for Message {
    fn default() -> Self {
        Message {
            sender: "".to_string(),
            message: "".to_string(),
            image: None,
            optional_mc_responses: None,
            character_responses: None,
            quest_item: None,
            quest: None,
            timestamp: 0,
            mc_sent_message: false,
        }
    }
}

fn canonicalize_message_senders(message: &mut Message) {
    if message.mc_sent_message || message.sender.eq_ignore_ascii_case("[mc]") {
        message.sender = "[mc]".to_string();
    } else {
        message.sender = canonical_contact_name(&message.sender);
    }
    if let Some(responses) = &mut message.optional_mc_responses {
        for response in responses {
            canonicalize_message_senders(response);
        }
    }
    if let Some(responses) = &mut message.character_responses {
        for response in responses {
            canonicalize_message_senders(response);
        }
    }
}

#[derive(Clone, Copy)]
pub struct RectDetect {
    pub x: f32,
    pub x_end: f32,
    pub y: f32,
    pub y_end: f32,
    pub response_index: usize,
}

#[derive(Clone, Debug)]
pub struct ResponseOptionView {
    pub message: Message,
    pub locked: bool,
}

pub struct PhoneMessagesState {
    pub hovering_read_unread_message: Option<usize>,
    pub messages_locations: Vec<(f32, f32, f32, f32, usize)>,
    pub entered_messages_by_sender: Option<MessagesBySender>,
    pub entered_messages_by_sender_name: Option<String>,
    pub messages_images: Option<HashMap<String, Image>>,
    pub optional_responses: Option<Vec<ResponseOptionView>>,
    pub optional_responses_detect: Option<Vec<RectDetect>>,
    pub optional_response_hover: Option<i8>,
}

pub fn get_unix_time() -> u32 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs() as u32
}

/// The optional parts of a phone message: an attached image, the quest step or quest it
/// starts, the replies offered to the player, and the sender's answers.
#[derive(Clone, Debug, Default)]
pub struct MessageExtras {
    pub image: Option<String>,
    pub quest_item: Option<(String, QuestItem)>,
    pub quest: Option<Vec<Quest>>,
    pub optional_mc_responses: Option<Vec<Message>>,
    pub character_responses: Option<Vec<Message>>,
}

pub fn receive_message(
    messages: &mut Messages,
    sender: String,
    message: String,
    extras: MessageExtras,
) {
    let MessageExtras {
        image,
        quest_item,
        quest,
        optional_mc_responses,
        character_responses,
    } = extras;
    messages.normalize_contact_threads();
    let sender = canonical_contact_name(&sender);
    let thread_key = contact_thread_key(messages, &sender);
    let new_message = Message {
        sender: sender.clone(),
        message,
        image,
        optional_mc_responses,
        character_responses,
        quest_item,
        quest,
        timestamp: get_unix_time(),
        mc_sent_message: false,
    };

    messages
        .messages
        .entry(thread_key)
        .and_modify(|sender_messages: &mut MessagesBySender| {
            sender_messages.messages.push(new_message.clone());
            sender_messages.read = false; // Set read to false when receiving a new message
            sender_messages.message_index += 1;
        })
        .or_insert_with(|| MessagesBySender {
            messages: vec![new_message],
            notified_last_message: false,
            read: false,
            message_index: 0,
        });
}

pub fn receive_message_message(messages: &mut Messages, mut new_message: Message, read: bool) {
    messages.normalize_contact_threads();
    canonicalize_message_senders(&mut new_message);
    let sender = contact_thread_key(messages, &new_message.sender);
    messages
        .messages
        .entry(sender)
        .and_modify(|sender_messages: &mut MessagesBySender| {
            sender_messages.messages.push(new_message.clone());
            sender_messages.read = read; // Set read to false when receiving a new message
            sender_messages.message_index += 1;
        })
        .or_insert_with(|| MessagesBySender {
            messages: vec![new_message],
            notified_last_message: false,
            read,
            message_index: 0,
        });
}

#[cfg_attr(not(test), allow(dead_code))]
pub fn send_message(messages: &mut Messages, to: String, message: String, extras: MessageExtras) {
    let MessageExtras {
        image,
        quest_item,
        quest,
        optional_mc_responses,
        character_responses,
    } = extras;
    messages.normalize_contact_threads();
    let to = canonical_contact_name(&to);
    let thread_key = contact_thread_key(messages, &to);
    let new_message = Message {
        sender: "[mc]".to_string(),
        message,
        image,
        optional_mc_responses,
        character_responses,
        quest,
        quest_item,
        timestamp: get_unix_time(),
        mc_sent_message: true,
    };

    messages
        .messages
        .entry(thread_key)
        .and_modify(|sender_messages| {
            sender_messages.messages.push(new_message.clone());
            sender_messages.message_index += 1;
        })
        .or_insert_with(|| MessagesBySender {
            messages: vec![new_message],
            notified_last_message: false,
            read: true,
            message_index: 0,
        });
}

pub fn send_message_message(messages: &mut Messages, to: String, mut new_message: Message) {
    messages.normalize_contact_threads();
    let to = contact_thread_key(messages, &to);
    canonicalize_message_senders(&mut new_message);
    messages
        .messages
        .entry(to)
        .and_modify(|sender_messages| {
            sender_messages.messages.push(new_message.clone());
            sender_messages.message_index += 1;
            sender_messages.read = true;
        })
        .or_insert_with(|| MessagesBySender {
            messages: vec![new_message],
            notified_last_message: false,
            read: true,
            message_index: 0,
        });
}

#[allow(dead_code)] // Legacy constructor API retained for game-specific message integrations.
pub fn make_message(
    sender: &str,
    message: &str,
    extras: MessageExtras,
    in_mc_sent_message: bool,
) -> Message {
    let MessageExtras {
        image,
        quest_item,
        quest,
        optional_mc_responses,
        character_responses,
    } = extras;
    Message {
        sender: sender.to_string().clone(),
        message: message.to_string(),
        image,
        optional_mc_responses,
        character_responses,
        quest_item,
        quest,
        timestamp: get_unix_time(),
        mc_sent_message: in_mc_sent_message,
    }
}

#[allow(dead_code)] // Legacy convenience API retained for game-specific message integrations.
pub fn make_simple_message_one_off_response(
    message: &str,
    image: Option<String>,
    message_in_mc_sent_message: bool,
    responder: &str,
    response: &str,
    response_image: Option<String>,
    response_in_mc_sent_message: bool,
) -> Message {
    let response_message = make_message(
        responder,
        response,
        MessageExtras {
            image: response_image,
            ..Default::default()
        },
        response_in_mc_sent_message,
    );
    make_message(
        "[mc]",
        message,
        MessageExtras {
            image,
            character_responses: Some(vec![response_message]),
            ..Default::default()
        },
        message_in_mc_sent_message,
    )
}

pub fn choose_response(
    phone_response_state: &mut PhoneMessagesState,
    player: &mut Player,
    response_index: usize,
) {
    let Some(sender) = phone_response_state.entered_messages_by_sender_name.clone() else {
        return;
    };

    if crate::message_script::has_active_flow(player, &sender) {
        if let Err(error) =
            crate::message_script::select_scripted_response(player, &sender, response_index)
        {
            log::warn!("MESSAGE RESPONSE REJECTED: {}", error);
        }
    } else {
        let Some(selected) = phone_response_state
            .optional_responses
            .as_ref()
            .and_then(|responses| responses.get(response_index))
            .cloned()
        else {
            return;
        };
        if selected.locked {
            return;
        }
        let selected_response = selected.message;
        send_message_message(
            &mut player.phone_state.messages,
            sender.clone(),
            selected_response.clone(),
        );
        if let Some(character_responses) = selected_response.character_responses {
            for response in character_responses {
                receive_message_message(&mut player.phone_state.messages, response, true);
            }
        }
    }
    refresh_response_options(phone_response_state, player);
    phone_response_state.optional_responses_detect = None;
    phone_response_state.optional_response_hover = None;
}

pub fn refresh_response_options(
    phone_response_state: &mut PhoneMessagesState,
    player: &mut Player,
) {
    let Some(sender) = phone_response_state.entered_messages_by_sender_name.clone() else {
        phone_response_state.optional_responses = None;
        return;
    };

    phone_response_state.optional_responses =
        crate::message_script::scripted_response_options(player, &sender).or_else(|| {
            player
                .phone_state
                .messages
                .messages
                .get(&sender)
                .and_then(|thread| thread.messages.last())
                .and_then(|message| message.optional_mc_responses.as_ref())
                .map(|responses| {
                    responses
                        .iter()
                        .cloned()
                        .map(|message| ResponseOptionView {
                            message,
                            locked: false,
                        })
                        .collect()
                })
        });
    phone_response_state.entered_messages_by_sender =
        player.phone_state.messages.messages.get(&sender).cloned();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn case_variants_share_one_configured_contact_thread() {
        let mut messages = Messages {
            messages: HashMap::new(),
        };

        receive_message(
            &mut messages,
            "ava".to_string(),
            "lowercase".to_string(),
            MessageExtras::default(),
        );
        receive_message(
            &mut messages,
            "AVA".to_string(),
            "uppercase".to_string(),
            MessageExtras::default(),
        );
        send_message(
            &mut messages,
            "Ava".to_string(),
            "reply".to_string(),
            MessageExtras::default(),
        );

        assert_eq!(messages.messages.len(), 1);
        let thread = messages
            .messages
            .get("Ava")
            .expect("configured display name should be the canonical key");
        assert_eq!(thread.messages.len(), 3);
        assert_eq!(thread.messages[0].sender, "Ava");
        assert_eq!(thread.messages[1].sender, "Ava");
        assert_eq!(thread.messages[2].sender, "[mc]");
    }

    #[test]
    fn normalization_merges_legacy_case_variant_threads() {
        let mut messages = Messages {
            messages: HashMap::from([
                (
                    "ava".to_string(),
                    MessagesBySender {
                        messages: vec![Message {
                            sender: "ava".to_string(),
                            message: "first".to_string(),
                            timestamp: 1,
                            ..Message::default()
                        }],
                        notified_last_message: true,
                        read: true,
                        message_index: 0,
                    },
                ),
                (
                    "AVA".to_string(),
                    MessagesBySender {
                        messages: vec![Message {
                            sender: "AVA".to_string(),
                            message: "second".to_string(),
                            timestamp: 2,
                            ..Message::default()
                        }],
                        notified_last_message: false,
                        read: false,
                        message_index: 0,
                    },
                ),
            ]),
        };

        messages.normalize_contact_threads();

        assert_eq!(messages.messages.len(), 1);
        let thread = &messages.messages["Ava"];
        assert_eq!(thread.messages.len(), 2);
        assert_eq!(thread.messages[0].sender, "Ava");
        assert_eq!(thread.messages[1].sender, "Ava");
        assert!(!thread.read);
        assert!(!thread.notified_last_message);
        assert_eq!(thread.message_index, 1);
    }

    #[test]
    fn unknown_sender_threads_are_also_case_insensitive() {
        let mut messages = Messages {
            messages: HashMap::new(),
        };
        receive_message(
            &mut messages,
            "TestSender".to_string(),
            "first".to_string(),
            MessageExtras::default(),
        );
        receive_message(
            &mut messages,
            "testsender".to_string(),
            "second".to_string(),
            MessageExtras::default(),
        );

        assert_eq!(messages.messages.len(), 1);
        assert_eq!(messages.messages["TestSender"].messages.len(), 2);
    }
}
