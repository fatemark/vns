use serde::{Serialize, Deserialize};
use std::collections::HashMap;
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


#[derive(Clone, Serialize, Deserialize)]
pub struct PhonePhysicalButtons {
    pub home_button: PhoneLocation,
    pub back_button: PhoneLocation,
    pub forward_button: PhoneLocation,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Phone {
    pub position: PhoneLocation,
    pub small_phone_position: PhoneLocation,
    pub active_button: PhoneButton,
    pub in_app: bool,
    pub phone_buttons: HashMap<String, PhoneButton>,
    pub big_phone_buttons: HashMap<String, PhoneButton>,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct PhoneButton {
    pub position: PhoneLocation,
    pub button_type: String,
}

pub fn default_phone() -> Phone {

    let mut phone_buttons = HashMap::new();
    phone_buttons.insert("bank".to_string(), PhoneButton { position: DEFAULT_POSITION, button_type: "bank".to_string() });
    phone_buttons.insert("messages".to_string(), PhoneButton { position: DEFAULT_POSITION, button_type: "messages".to_string() });
    phone_buttons.insert("calling".to_string(), PhoneButton { position: DEFAULT_POSITION, button_type: "calling".to_string() });
    phone_buttons.insert("gallery".to_string(), PhoneButton { position: DEFAULT_POSITION, button_type: "gallery".to_string() });
    phone_buttons.insert("save".to_string(), PhoneButton { position: DEFAULT_POSITION, button_type: "save".to_string() });
    phone_buttons.insert("date_app".to_string(), PhoneButton { position: DEFAULT_POSITION, button_type: "date_app".to_string() });
    phone_buttons.insert("progress".to_string(), PhoneButton { position: DEFAULT_POSITION, button_type: "progress".to_string() });
    


    let mut big_phone_buttons = HashMap::new();
    big_phone_buttons.insert("bank".to_string(), PhoneButton { position: DEFAULT_POSITION, button_type: "bank".to_string() });
    big_phone_buttons.insert("messages".to_string(), PhoneButton { position: DEFAULT_POSITION, button_type: "messages".to_string() });
    big_phone_buttons.insert("calling".to_string(), PhoneButton { position: DEFAULT_POSITION, button_type: "calling".to_string() });
    big_phone_buttons.insert("gallery".to_string(), PhoneButton { position: DEFAULT_POSITION, button_type: "gallery".to_string() });
    big_phone_buttons.insert("save".to_string(), PhoneButton { position: DEFAULT_POSITION, button_type: "save".to_string() });
    big_phone_buttons.insert("date_app".to_string(), PhoneButton { position: DEFAULT_POSITION, button_type: "date_app".to_string() });
    big_phone_buttons.insert("progress".to_string(), PhoneButton { position: DEFAULT_POSITION, button_type: "progress".to_string() });
    

    Phone {
        position: DEFAULT_POSITION,
        small_phone_position: DEFAULT_POSITION,
        in_app: false,
        active_button: PhoneButton { position: DEFAULT_POSITION, button_type: "none".to_string() },
        phone_buttons,
        big_phone_buttons,
    }
}


pub fn get_phone() -> Phone {
    let path = "resources/phone_ui/phone_config.json";

    match std::fs::read_to_string(path) {
        Ok(content) => {
            match serde_json::from_str(&content) {
                Ok(mut phone) => {
                    // Ensure all fields exist by merging with default
                    merge_phone_with_default(&mut phone);
                    phone
                },
                Err(_) => {
                    write_phone(&default_phone());
                    default_phone()
                }
            }
        },
        Err(_) => {
            write_phone(&default_phone());
            default_phone()
        }
    }
}

fn merge_phone_with_default(phone: &mut Phone) {
    // Check and set position if needed
    if phone.position.x == 0.0 && phone.position.y == 0.0 {
        phone.position = default_phone().position.clone();
    }

    if phone.small_phone_position.x == 0.0 && phone.small_phone_position.y == 0.0 {
        phone.small_phone_position = default_phone().small_phone_position.clone();
    }

    // Check and set active_button if needed
    if phone.active_button.button_type.is_empty() {
        phone.active_button = default_phone().active_button.clone();
    }

    // Get default buttons for reference
    let default_buttons = default_phone().phone_buttons;

    // Ensure all default buttons exist and have valid positions
    for (button_name, default_button) in default_buttons {
        match phone.phone_buttons.get_mut(&button_name) {
            Some(button) => {
                // If button exists but has invalid position, update it
                if button.position.x == 0.0 && button.position.y == 0.0 {
                    button.position = default_button.position.clone();
                }
            }
            None => {
                // If button doesn't exist, add it with default values
                phone.phone_buttons.insert(button_name, default_button);
            }
        }
    }
}

pub fn write_phone(phone: &Phone) {
    let path = "resources/phone_ui/phone_config.json";
    
    // Ensure directory exists
    if let Some(dir) = std::path::Path::new(path).parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    
    // Pretty print the JSON
    if let Ok(json) = serde_json::to_string_pretty(&phone) {
        let _ = std::fs::write(path, json);
    }
}



pub fn get_default_phone_physical_buttons() -> PhonePhysicalButtons {
    PhonePhysicalButtons {
        home_button: DEFAULT_POSITION,
        back_button: DEFAULT_POSITION,
        forward_button: DEFAULT_POSITION,
    }
}


pub fn write_phone_physical_buttons(phone_physical_buttons: &PhonePhysicalButtons) {
    let path = "resources/phone_ui/phone_physical_buttons_config.json";
    let _ = std::fs::write(path, serde_json::to_string_pretty(phone_physical_buttons).unwrap());
}

pub fn get_phone_physical_buttons() -> PhonePhysicalButtons {
    let path = "resources/phone_ui/phone_physical_buttons_config.json";
    match std::fs::read_to_string(path) {
        Ok(content) => serde_json::from_str(&content).unwrap(),
        Err(_) => get_default_phone_physical_buttons(),
    }
}

pub fn get_phone_book_offsets() -> (f32, f32) {
    (PHONE_BOOK_OFFSET_X, PHONE_BOOK_OFFSET_Y)
}


pub fn get_phone_book_offsets_from_config() -> (f32, f32) {
    let path = "resources/phone_ui/phone_book_offsets_config.json";
    match std::fs::read_to_string(path) {
        Ok(content) => serde_json::from_str(&content).unwrap(),
        Err(_) => create_phone_book_offsets_config(),
    }
}

pub fn create_phone_book_offsets_config() -> (f32, f32) {
    let (phone_book_offset_x, phone_book_offset_y) = get_phone_book_offsets();
    let path = "resources/phone_ui/phone_book_offsets_config.json";
    let _ = std::fs::write(path, serde_json::to_string_pretty(&(phone_book_offset_x, phone_book_offset_y)).unwrap());
    (phone_book_offset_x, phone_book_offset_y)
}

pub fn get_phone_book_image_dimensions_from_config() -> (f32, f32) {
    let path = "resources/phone_ui/phone_book_image_dimensions_config.json";
    match std::fs::read_to_string(path) {
        Ok(content) => serde_json::from_str(&content).unwrap(),
        Err(_) => create_phone_book_offsets_config(),
    }
}


pub fn create_first_phonebook_area_config() -> (PhoneLocation) {
    let path = "resources/phone_ui/init_phonebook_area.json";
    let location = PhoneLocation {
       x: DEFAULT_POSITION.x,
       y: DEFAULT_POSITION.y,
       width: DEFAULT_POSITION.width,
       height: DEFAULT_POSITION.height,
    };
    let _ = std::fs::write(path, serde_json::to_string_pretty(&location).unwrap());
    location
}


pub fn get_first_phonebook_area_from_config() -> (PhoneLocation) {
    let path = "resources/phone_ui/init_phonebook_area.json";
    match std::fs::read_to_string(path) {
        Ok(content) => serde_json::from_str(&content).unwrap(),
        Err(_) => create_first_phonebook_area_config(),
    }
}


pub fn create_small_phone_icon_debug_config() -> (PhoneLocation) {
    let path = "resources/phone_ui/small_phone_icon_debug.json";
    let location = PhoneLocation {
       x: DEFAULT_POSITION.x,
       y: DEFAULT_POSITION.y,
       width: DEFAULT_POSITION.width,
       height: DEFAULT_POSITION.height,
    };
    let _ = std::fs::write(path, serde_json::to_string_pretty(&location).unwrap());
    location
}


pub fn get_small_phone_icon_debug_config() -> (PhoneLocation) {
    let path = "resources/phone_ui/small_phone_icon_debug.json";
    match std::fs::read_to_string(path) {
        Ok(content) => serde_json::from_str(&content).unwrap(),
        Err(_) => create_small_phone_icon_debug_config(),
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

pub fn write_read_unread_message_config(location: &PhoneLocation) {
    let path = "resources/phone_ui/read_unread_message.json";
    let _ = std::fs::write(path, serde_json::to_string_pretty(location).unwrap());
}


#[derive(Clone, Serialize, Deserialize)]
pub struct TopRightUi {
    pub bag_image: PhoneLocation,
    pub settings_image: PhoneLocation,
    pub map_image: PhoneLocation,
    pub time_image: PhoneLocation,
}

fn get_top_right_ui_config() -> (TopRightUi) {
    let path = "resources/phone_ui/top_right_ui.json";
    let location = TopRightUi {
       bag_image: PhoneLocation {
       x: DEFAULT_POSITION.x,   
       y: DEFAULT_POSITION.y,
       width: DEFAULT_POSITION.width,
       height: DEFAULT_POSITION.height,
    },
    settings_image: PhoneLocation {
       x: DEFAULT_POSITION.x,
       y: DEFAULT_POSITION.y,
       width: DEFAULT_POSITION.width,
       height: DEFAULT_POSITION.height,
    },
    map_image: PhoneLocation {
       x: DEFAULT_POSITION.x,
       y: DEFAULT_POSITION.y,
       width: DEFAULT_POSITION.width,
       height: DEFAULT_POSITION.height,
    },
    time_image: PhoneLocation {
       x: DEFAULT_POSITION.x,
       y: DEFAULT_POSITION.y,
       width: DEFAULT_POSITION.width,
       height: DEFAULT_POSITION.height,
    },
    };
    let _ = std::fs::write(path, serde_json::to_string_pretty(&location).unwrap());
    location
}

pub fn write_top_right_ui_config(top_right_ui: &TopRightUi) {
    let path = "resources/phone_ui/top_right_ui.json";
    let _ = std::fs::write(path, serde_json::to_string_pretty(top_right_ui).unwrap());
}

pub fn read_top_right_ui_config() -> (TopRightUi) {
    let path = "resources/phone_ui/top_right_ui.json";
    match std::fs::read_to_string(path) {
        Ok(content) => serde_json::from_str(&content).unwrap(),
        Err(_) => get_top_right_ui_config(),
    }
}