use serde::{Serialize, Deserialize};
use std::collections::HashMap;
pub const DEFAULT_POSITION: Location = Location {
    x: 1000.0, 
    y: 300.0, 
    width: 100.0, 
    height: 100.0 
};



#[derive(Clone, Serialize, Deserialize)] 
 
pub struct Location {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}


#[derive(Clone, Serialize, Deserialize)]
pub struct Phone {
    pub position: Location,
    pub small_phone_position: Location,
    pub active_button: PhoneButton,
    pub in_app: bool,
    pub phone_buttons: HashMap<String, PhoneButton>,
    pub big_phone_buttons: HashMap<String, PhoneButton>,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct PhoneButton {
    pub position: Location,
    pub button_type: String,
}

pub fn default_phone() -> Phone {

    let mut phone_buttons = HashMap::new();
    phone_buttons.insert("bank".to_string(), PhoneButton { position: DEFAULT_POSITION, button_type: "bank".to_string() });
    phone_buttons.insert("messages".to_string(), PhoneButton { position: DEFAULT_POSITION, button_type: "messages".to_string() });
    phone_buttons.insert("calling".to_string(), PhoneButton { position: DEFAULT_POSITION, button_type: "calling".to_string() });
    phone_buttons.insert("gallary".to_string(), PhoneButton { position: DEFAULT_POSITION, button_type: "gallary".to_string() });
    phone_buttons.insert("save".to_string(), PhoneButton { position: DEFAULT_POSITION, button_type: "save".to_string() });
    phone_buttons.insert("date_app".to_string(), PhoneButton { position: DEFAULT_POSITION, button_type: "date_app".to_string() });
    


    let mut big_phone_buttons = HashMap::new();
    big_phone_buttons.insert("bank".to_string(), PhoneButton { position: DEFAULT_POSITION, button_type: "bank".to_string() });
    big_phone_buttons.insert("messages".to_string(), PhoneButton { position: DEFAULT_POSITION, button_type: "messages".to_string() });
    big_phone_buttons.insert("calling".to_string(), PhoneButton { position: DEFAULT_POSITION, button_type: "calling".to_string() });
    big_phone_buttons.insert("gallary".to_string(), PhoneButton { position: DEFAULT_POSITION, button_type: "gallary".to_string() });
    big_phone_buttons.insert("save".to_string(), PhoneButton { position: DEFAULT_POSITION, button_type: "save".to_string() });
    big_phone_buttons.insert("date_app".to_string(), PhoneButton { position: DEFAULT_POSITION, button_type: "date_app".to_string() });
    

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