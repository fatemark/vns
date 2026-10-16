use serde::{Deserialize, Serialize};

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
    pub phone_book_page_map: Vec<(f32, f32, f32, f32, String)>,
}

#[derive(PartialEq, Clone)]
pub enum PhysicalButtons {
    Home,
    Back,
    Forward,
}

// Which section of the quest app is shown: quests still in progress or finished ones.
#[derive(PartialEq, Eq, Clone, Copy, Debug)]
pub enum QuestTab {
    Active,
    Completed,
}

// A clickable region inside the quest app. The draw pass records one of these per on-screen
// control (in screen coordinates) so hover/click handling never re-derives the layout.
#[derive(PartialEq, Clone, Debug)]
pub enum QuestHit {
    Tab(QuestTab),
    Quest(String, i32),
}

// The phone's apps. The built-in ones are implemented by the engine; any other id listed in
// presentation.json `phone_apps` is a `Placeholder` that opens an empty screen (useful while a
// game's own app is being built).
#[derive(PartialEq, Clone, Debug)]
pub enum PhoneApp {
    Bank,
    Messages,
    Calling,
    Gallery,
    Save,
    Progress,
    Placeholder(String),
}

impl PhoneApp {
    pub fn from_config_id(id: &str) -> Option<Self> {
        Some(match id {
            "bank" => Self::Bank,
            "messages" => Self::Messages,
            "calling" => Self::Calling,
            "gallery" => Self::Gallery,
            "save" => Self::Save,
            "progress" => Self::Progress,
            other if crate::game_config::is_simple_id(other) => Self::Placeholder(other.to_string()),
            _ => return None,
        })
    }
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
            phone_book_page_map: Vec::new(),
        },
    }
}

pub fn get_phone() -> Phone {
    Phone {
        position: None,
        small_phone_position: None,
        in_app: false,
    }
}

#[derive(Clone, Serialize, Deserialize)]
pub struct TopRightUi {
    pub bag_image: PhoneLocation,
    pub settings_image: PhoneLocation,
    pub map_image: PhoneLocation,
    pub time_image: PhoneLocation,
}
