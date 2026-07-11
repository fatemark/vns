use std::collections::HashMap;
use bincode::de::read;
use serde::{Serialize, Deserialize};
use std::time::{SystemTime, UNIX_EPOCH};
use ggez::{context, graphics, Context};
use ggez::graphics::{Image};

use crate::quests::{QuestItem, Quest};
use crate::player::PhoneState;



#[derive(Clone, Serialize, Deserialize, Debug)]
pub struct Messages {
    pub messages: HashMap<String, MessagesBySender>,
}

#[derive(Clone, Serialize, Deserialize, Debug)]
pub struct MessagesBySender {
    pub messages: Vec<Message>,
    pub notified_last_message: bool,
    pub read: bool,
    pub message_index: u32,
}

impl Default for MessagesBySender {
    fn default() -> Self {
        MessagesBySender {
            messages: Vec::new(),
            notified_last_message: false,
            read: false,
            message_index: 0,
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
    pub mc_sent_message: bool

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
            mc_sent_message: false
        }
    }
}

pub struct RectDetect {
    pub x: f32,
    pub x_end: f32,
    pub y: f32,
    pub y_end: f32,
}




pub struct PhoneMessagesState {
    pub hovering_read_unread_message: Option<usize>,
    pub messages_locations: Vec<(f32, f32, f32, f32, usize)>,
    pub entered_messages_by_sender: Option<MessagesBySender>,
    pub entered_messages_by_sender_name: Option<String>,
    pub messages_images: Option<HashMap<String, Image>>,
    pub optional_responses: Option<Vec<Message>>,
    pub optional_responses_detect: Option<Vec<RectDetect>>,
    pub optional_response_hover: Option<i8>,
}

pub fn get_unix_time() -> u32 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_secs() as u32
}

pub fn receive_message(
    messages: &mut Messages, 
    sender: String, 
    message: String, 
    image: Option<String>, 
    quest_item: Option<(String, QuestItem)>, 
    quest: Option<Vec<Quest>>, 
    optional_mc_responses: Option<Vec<Message>>, 
    character_responses: Option<Vec<Message>>,
) -> () {

    let new_message = Message { sender: sender.clone(), message, image, optional_mc_responses, character_responses, quest_item, quest, timestamp: get_unix_time(), mc_sent_message : false };
    

    messages.messages
        .entry(sender)
        .and_modify(|sender_messages: &mut MessagesBySender| {
            sender_messages.messages.push( new_message.clone());
            sender_messages.read = false;  // Set read to false when receiving a new message
            sender_messages.message_index += 1;
        })
        .or_insert_with(|| MessagesBySender {
            messages: {
                let mut map = Vec::new();
                map.push( new_message);
                map
            },
            notified_last_message: false,
            read: false,
            message_index: 0,
        });
}

pub fn receive_message_message(
    messages: &mut Messages, 
    new_message: Message,
    read: bool
) -> () {

    

    messages.messages
        .entry(new_message.sender.clone())
        .and_modify(|sender_messages: &mut MessagesBySender| {
            sender_messages.messages.push( new_message.clone());
            sender_messages.read = read;  // Set read to false when receiving a new message
            sender_messages.message_index += 1;
        })
        .or_insert_with(|| MessagesBySender {
            messages: {
                let mut map = Vec::new();
                map.push( new_message);
                map
            },
            notified_last_message: false,
            read: read,
            message_index: 0,
        });
}


pub fn send_message(
    messages: &mut Messages, 
    to: String, 
    message: String, 
    image: Option<String>, 
    quest_item: Option<(String, QuestItem)>, 
    quest: Option<Vec<Quest>>, 
    optional_mc_responses: Option<Vec<Message>>, 
    character_responses: Option<Vec<Message>>) -> () {
    let new_message = Message { sender: "[mc]".to_string(), message, image, optional_mc_responses, character_responses, quest, quest_item, timestamp: get_unix_time(), mc_sent_message : true };

    
    messages.messages
        .entry(to)
        .and_modify(|sender_messages| {
            sender_messages.messages.push(new_message.clone());
            sender_messages.message_index += 1;
        })
        .or_insert_with(|| MessagesBySender {
            messages: {
                let mut map = Vec::new();
                map.push( new_message);
                map
            },
            notified_last_message: false,
            read: true,
            message_index: 0,
        });
}

pub fn send_message_message(
    messages: &mut Messages, 
    to: String, 
    new_message: Message) -> () {
    
    messages.messages
        .entry(to)
        .and_modify(|sender_messages| {
            sender_messages.messages.push(new_message.clone());
            sender_messages.message_index += 1;
            sender_messages.read = true;
        })
        .or_insert_with(|| MessagesBySender {
            messages: {
                let mut map = Vec::new();
                map.push( new_message);
                map
            },
            notified_last_message: false,
            read: true,
            message_index: 0,
        });
}




pub fn make_message(
    sender: &str, 
    message: &str, 
    image: Option<String>, 
    quest_item: Option<(String, QuestItem)>, 
    quest: Option<Vec<Quest>>, 
    optional_mc_responses: Option<Vec<Message>>, 
    character_responses: Option<Vec<Message>>,
    in_mc_sent_message: bool
) -> Message {
    return Message { sender: sender.to_string().clone(), message: message.to_string(), image, optional_mc_responses, character_responses, quest_item, quest, timestamp: get_unix_time(), mc_sent_message: in_mc_sent_message };
}


pub fn make_simple_message_one_off_response(
    message: &str, 
    image: Option<String>, 
    message_in_mc_sent_message: bool,
    responder: &str, 
    response: &str,
    response_image: Option<String>,
    response_in_mc_sent_message: bool
) -> Message {
    let response_message = make_message(responder, response, response_image, None, None, None, None, response_in_mc_sent_message);
    return make_message("[mc]", message, image, None, None, None, Some(vec!(response_message)), message_in_mc_sent_message);
}




pub fn choose_response(
    phone_response_state: &mut PhoneMessagesState,
    phone_state: &mut PhoneState,
    response_index: usize

) {

    let selected_response = phone_response_state.optional_responses.as_ref().unwrap()[response_index as usize].clone();

    send_message_message(&mut phone_state.messages, phone_response_state.entered_messages_by_sender_name.as_ref().unwrap().clone(), selected_response.clone());

    if selected_response.character_responses.is_some() {
        let character_responses = selected_response.character_responses.as_ref().unwrap().clone();
        for cr in character_responses {
            receive_message_message(&mut phone_state.messages, cr, true);
        }
    }

    phone_response_state.entered_messages_by_sender = phone_state.messages.messages.get(&phone_response_state.entered_messages_by_sender_name.as_ref().unwrap().clone()).cloned();

    let messages_by_sender = phone_state.messages.messages.get(&phone_response_state.entered_messages_by_sender_name.as_ref().unwrap().clone()).cloned().unwrap();
    if messages_by_sender.messages.last().unwrap().optional_mc_responses.is_some() {
        phone_response_state.optional_responses = Some(messages_by_sender.messages.last().unwrap().optional_mc_responses.clone().unwrap_or_default());
    } else {
        phone_response_state.optional_responses = None;
    }
    phone_response_state.optional_responses_detect = None;
    phone_response_state.optional_response_hover = None;

}