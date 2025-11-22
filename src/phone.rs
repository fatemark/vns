use serde::{Serialize, Deserialize};
use std::collections::HashMap;

use crate::player::{self, Player};
pub const DEFAULT_POSITION: PhoneLocation = PhoneLocation {
    x: 1000.0, 
    y: 300.0, 
    width: 100.0, 
    height: 100.0 
};

const PHONE_BOOK_OFFSET_X: f32 = 300.0;
const PHONE_BOOK_OFFSET_Y: f32 = 100.0;

#[derive(Clone, Serialize, Deserialize)] 
 
pub struct PhoneLocation {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

pub struct PhoneStateConfig {
    pub small_phone_hover: bool,
    pub in_phone: bool,
    pub phone: Phone,
    pub phone_hover: bool,
    pub phone_button_hover: Option<usize>,
    pub in_app: Option<PhoneApp>,
    pub phone_physical_buttons_state: PhonePhysicalButtonsState,
    pub message: Option<(String, f32, f32, f32)>,
    pub home_app_hover_map: Vec<(f32, f32, f32, f32, usize)>,
    pub calling_app_config: CallingAppConfig,
}


pub struct CallingAppConfig {
    pub phone_book_hover: Option<usize>,
    pub phone_book_page_map: Vec<(f32, f32, f32, f32, String)>,
    pub selected_contact: Option<String>,
}

#[derive(PartialEq, Clone)]
pub enum PhysicalButtons {
    Home,
    Back,
    Forward,
}

#[derive(PartialEq, Clone)]
pub enum PhoneApp {
    Bank,
    Messages,
    Calling,
    Gallery,
    Save,
    Progress,
    MeatMarket,
    SlaveTok,
}
pub struct PhonePhysicalButtonsState {
    pub phone_physical_back_button_clicked: bool,
    pub phone_physical_forward_button_clicked: bool,
    pub phone_physical_button_hover: Option<PhysicalButtons>,
    pub phone_physical_buttons_locations: Vec<(PhysicalButtons, PhoneLocation)>,

}




#[derive(Clone, Serialize, Deserialize)]
pub struct Phone {
    pub position: Option<PhoneLocation>,
    pub small_phone_position: Option<PhoneLocation>,
    pub in_app: bool,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct PhoneButton {
    pub position: PhoneLocation,
    pub button_type: String,
}

pub fn get_phone_config() -> PhoneStateConfig {
        let phone = get_phone();
    


        let phone_physical_buttons_state = PhonePhysicalButtonsState {
            phone_physical_back_button_clicked: false,
            phone_physical_forward_button_clicked: false,
            phone_physical_button_hover: None,
            phone_physical_buttons_locations: Vec::new(),
        };
        
        PhoneStateConfig {
            small_phone_hover: false,
            in_phone: false,
            phone,
            phone_hover: false,
            phone_button_hover: None,
            in_app: None,
            phone_physical_buttons_state,
            message: None,
            home_app_hover_map: Vec::new(),
            calling_app_config: CallingAppConfig {
                phone_book_hover: None,
                phone_book_page_map: Vec::new(),
                selected_contact: None,
            }
        }

}


pub fn get_phone() -> Phone {


    Phone {
        position: None,
        small_phone_position: None,
        in_app: false,
    }
}








pub fn read_unread_message_config() -> (PhoneLocation) {
    let path = "resources/phone_ui/read_unread_message.json";
    let location = PhoneLocation {
       x: DEFAULT_POSITION.x,
       y: DEFAULT_POSITION.y,
       width: DEFAULT_POSITION.width,
       height: DEFAULT_POSITION.height,
    };
    let _ = std::fs::write(path, serde_json::to_string_pretty(&location).unwrap());
    location
}


pub fn get_read_unread_message_config() -> (PhoneLocation) {
    let path = "resources/phone_ui/read_unread_message.json";
    match std::fs::read_to_string(path) {
        Ok(content) => serde_json::from_str(&content).unwrap(),
        Err(_) => read_unread_message_config(),
    }
}


#[derive(Clone, Serialize, Deserialize)]
pub struct TopRightUi {
    pub bag_image: PhoneLocation,
    pub settings_image: PhoneLocation,
    pub map_image: PhoneLocation,
    pub time_image: PhoneLocation,
}
