use ggez::{Context, GameResult};
use ggez::graphics::{self, DrawParam, Image, Drawable, FontData};
use ggez::event::{self, EventHandler};
use ggez::input::keyboard::{KeyCode, KeyInput};
use ggez::audio::{self, SoundSource};

use std::path::Path;
use std::collections::HashMap;
use serde_json::Value;
use chrono::{DateTime, Utc};

use std::time::{SystemTime, UNIX_EPOCH};
use std::fs;
use std::io::{Read, Write};
use std::process::Command;
use std::thread;
use std::sync::{Arc, Mutex};
use std::collections::VecDeque;
use std::any::Any; 

mod player;
mod world;
mod locations;
mod dialogue;
mod progress;
mod helper;
mod constants;
mod phone;
mod quests;
mod phone_apps;
mod locations_scripts;


use constants::{BACKGROUND_WIDTH, BACKGROUND_HEIGHT};
use player::{save_player, Player};
use world::WorldState;
use dialogue::{DialogueState, Dialogue, Button, ButtonAction};
use locations::{get_location, GateWay, Location};
use phone::{
    get_phone_book_offsets_from_config, 
    get_phone_book_offsets, 
    get_first_phonebook_area_from_config, 
    get_small_phone_icon_debug_config, 
    get_read_unread_message_config,
    read_top_right_ui_config,
    write_top_right_ui_config,
    TopRightUi};
use crate::phone_apps::messages::{Message, Messages, MessagesBySender, receive_message};
use crate::helper::create_mixed_text;
use crate::quests::{check_active_quest};
use crate::helper::format_number;

const STATS_FONT: &str = "MeowScript";
const DEFAULT_STAT_TEXT_COLOR: graphics::Color = graphics::Color::new(0.0, 0.0, 0.0, 1.0);


enum GameStateType {
    Dialogue,
    World,
}


trait GameState: ScaledDrawing {
    fn update(&mut self, ctx: &mut Context) -> GameResult;
    fn draw(&mut self, ctx: &mut Context, canvas: &mut graphics::Canvas) -> GameResult;
    fn key_down_event(&mut self, ctx: &mut Context, input: KeyInput, repeated: bool) -> GameResult;
    fn mouse_button_down_event(&mut self, ctx: &mut Context, button: event::MouseButton, x: f32, y: f32) -> GameResult;
    fn text_input_event(&mut self, ctx: &mut Context, character: char) -> GameResult;
    
    // Method to check if state transition is requested
    fn next_state(&self) -> Option<GameStateType> {
        None
    }

    fn get_player(&self) -> Player;
    fn as_any(&self) -> &dyn Any;  // Add this method

    fn request_ui_change(&mut self) -> Option<UIChange> {
        None
    }

}

pub struct UIChange {
    pub in_phone: Option<bool>,
    pub small_phone_hover: Option<bool>,
    pub phone_button_hover: Option<String>,
    pub in_app: Option<String>,
    pub back_button_click: Option<bool>,
    pub forward_button_click: Option<bool>,
    pub offsets: Option<(f32, f32)>,
    pub sleep_time: Option<bool>,
    pub updated_location_building: Option<(String, String, u8, bool)>,
    pub movie_scenes: Option<Vec<String>>,
    pub play_movie_dialogue: Option<Dialogue>,
    pub updated_time: Option<u8>,
}

pub trait ScaledDrawing {
    fn get_scaled_dimensions(&self, window_width: f32, window_height: f32) -> (f32, f32, f32, f32) {
        let target_aspect_ratio = 16.0 / 9.0;
        let current_aspect_ratio = window_width / window_height;
        
        let (viewport_width, viewport_height);
        let (offset_x, offset_y);
        
        if current_aspect_ratio > target_aspect_ratio {
            viewport_height = window_height;
            viewport_width = window_height * target_aspect_ratio;
            offset_x = (window_width - viewport_width) / 2.0;
            offset_y = 0.0;
        } else {
            viewport_width = window_width;
            viewport_height = window_width / target_aspect_ratio;
            offset_x = 0.0;
            offset_y = (window_height - viewport_height) / 2.0;
        }
        
        (viewport_width, viewport_height, offset_x, offset_y)
    }
}

// Keep the trait implementations
impl ScaledDrawing for DialogueState {}
impl ScaledDrawing for WorldState {}

struct MainState {
    current_state: Box<dyn GameState>,
    player: Player,
    in_dialogue: bool,
    dialogue_box: Image,
    background: Image,
    character_images: HashMap<String, Image>,
    character_hover_images: HashMap<String, Image>,
    stats_menu: Image,
    small_phone: Image,
    stats_menu_small_phone_hover: Image,
    in_phone: bool,
    phone_background_image: Image,
    small_phone_hover: bool,
    phone_button_hover_images: HashMap<String, Image>,
    hovering_button: bool,
    hovering_button_type: Option<String>,
    in_app: Option<String>,
    phone_quick_save: Image,
    home_images: HomeImages,
    phone_book_images: Vec<PhoneBookImage>,
    phone_book_hover: Option<String>,
    calling_active_page: i32,
    background_music: BackgroundMusic,
    phone_message_notifications_alerts: VecDeque<(String, i16)>,
    phone_message_notifications_first_draw: VecDeque<bool>,
    extra_small_icons: HashMap<String, Image>,
    small_phone_notification_image: Image,
    pending_notifications: Vec<String>,
    read_message_image_bg: Image,
    unread_message_image_bg: Image,
    read_message_image_bg_hover: Image,
    unread_message_image_bg_hover: Image,
    hovering_read_unread_message: Option<u8>,
    messages_y_offset: f32,
    entered_messages_by_sender: Option<MessagesBySender>,
    entered_messages_by_sender_name: Option<String>,
    messages_images: Option<HashMap<String, Image>>,
    ui_images: UIimages,
    ui_hovers: UIhovers,
    time: u8,
    time_click_cooldown: f32, 
    image_cache: HashMap<String, Image>,
    image_caching_queue: VecDeque<String>,
    simulating_new_location: bool,
    auto_save_timer: f32,
    saving_player: f32,
    offsets: (f32, f32),
    background_width: f32,
    background_height: f32,
    movie_scenes_queue: VecDeque<String>,
    movie_scenes_cache: HashMap<String, Image>,
    play_movie_dialogue: Option<Dialogue>,
    movie_frames: Vec<Image>,
    current_movie_frame: f32,
    movie_last_update: Option<std::time::Instant>,
    movie_playback_speed: f32,
    movie_target_fps: f32,
    movie_preloaded: bool, // New field to track preload status
    buttons: Vec<Button>,
}

struct HomeImages {
    bank: Image,
    date_app: Image,
    gallery: Image,
    messages: Image,
    calling: Image,
    progress: Image,
}

struct UIhovers {
    bag_hover: bool,
    settings_hover: bool,
    map_hover: bool,
    time_hover: bool,
}

struct BackgroundMusic {
    background_music: audio::Source,
    background_music_volume: f32,
    background_music_playing: bool,
}

struct PhoneBookImage {
    image: Image,
    hover_image: Image,
    name: String,
    col_x: f32,
    row_y: f32,
    page: i32,
}

struct UIimages {
    bag_image: Image,
    bag_image_hover: Image,
    settings_image: Image,
    settings_image_hover: Image,
    map_image: Image,
    map_image_hover: Image,
    morning_image: Image,
    afternoon_image: Image,
    evening_image: Image,
    night_image: Image,
    morning_image_hover: Image,
    afternoon_image_hover: Image,
    evening_image_hover: Image,
    night_image_hover: Image,
}



impl MainState {
    fn new(ctx: &mut Context, player: Player) -> GameResult<MainState> {

        let mut player = player;


        // add fonts
        ctx.gfx.add_font("MeowScript", FontData::from_path(ctx, "/fonts/MeowScript-Regular.ttf")?);
        ctx.gfx.add_font("HostGroteskBold", FontData::from_path(ctx, "/fonts/Host_Grotesk/static/HostGrotesk-Bold.ttf")?);
        ctx.gfx.add_font("HostGroteskBoldExtra", FontData::from_path(ctx, "/fonts/Host_Grotesk/static/HostGrotesk-ExtraBold.ttf")?);
        ctx.gfx.add_font("HostGroteskBoldLight", FontData::from_path(ctx, "/fonts/Host_Grotesk/static/HostGrotesk-Light.ttf")?);
        ctx.gfx.add_font("HostGroteskBoldRegular", FontData::from_path(ctx, "/fonts/Host_Grotesk/static/HostGrotesk-Regular.ttf")?);
        ctx.gfx.add_font("HostGroteskLightItalic", FontData::from_path(ctx, "/fonts/Host_Grotesk/static/HostGrotesk-LightItalic.ttf")?);
        ctx.gfx.add_font("acme-regular", FontData::from_path(ctx, "/fonts/acme-regular.ttf")?);

        let emoji_font = FontData::from_path(ctx, "/fonts/Noto_Color_Emoji/NotoColorEmoji-Regular.ttf")?;
        ctx.gfx.add_font("EmojiFont", emoji_font);

        let mut image_cache = HashMap::new();
        check_image_cache(&mut image_cache, ctx, "/locations/world/city/default.webp")?;
        // get gateway images in /locations/world/city/gateways
        let gateway_images = ctx.fs.read_dir("/locations/world/city/gateways")?;
        for image in gateway_images {
            if let Some(file_name) = image.file_name() {
                let file_name = file_name.to_string_lossy();
                if file_name.ends_with(".webp") {
                    check_image_cache(&mut image_cache, ctx, &format!("/locations/world/city/gateways/{}", file_name))?;
                    println!("loaded gateway images, {:?}", file_name);

            }
            }
        }
       
        let night_gateway_images = ctx.fs.read_dir("/locations/world/city/night_gateways")?;
        for image in night_gateway_images {
            if let Some(file_name) = image.file_name() {
                let file_name = file_name.to_string_lossy();
                if file_name.ends_with(".webp") {
                    check_image_cache(&mut image_cache, ctx, &format!("/locations/world/city/night_gateways/{}", file_name))?;
            }
            }
        }



        // Load stats menu overlay
        let stats_menu = Image::from_path(ctx, format!("/phone_ui/ui.png"))?;
        let stats_menu_small_phone_hover = Image::from_path(ctx, format!("/phone_ui/{}/small_phone_hover.png", player.phone_background.to_lowercase()))?;
        let small_phone = Image::from_path(ctx, format!("/phone_ui/{}/small_phone.png", player.phone_background.to_lowercase()))?;
        let phone_background_image = Image::from_path(ctx, format!("/phone_ui/backgrounds/{}.png", player.phone_background.to_lowercase()))?;
        
        let mut phone_button_hover_images = HashMap::new();
        let phone = phone::get_phone();
        for (button_type, button) in &phone.phone_buttons {
            let hover_path = format!("/phone_ui/home_icons/{}_hover.png", button_type);
            phone_button_hover_images.insert(button_type.clone(), Image::from_path(ctx, hover_path)?);
        }


        let in_dialogue = player.in_dialogue;

        // Load background and hover images
        let location = get_location(&player);


            let bg_path = if player.time < 3 { format!("/locations/{}/{}/default.webp",
                &player.building.to_lowercase(),
                location.name.to_lowercase()) } else {
                    format!("/locations/{}/{}/night.webp",
                &player.building.to_lowercase(),
                location.name.to_lowercase())
                };
            let background = Image::from_path(ctx, &bg_path)?;
    

        let mut character_hover_images = HashMap::new();
        let mut character_images = HashMap::new();

        if let Some(characters) = &location.characters {
            for character in characters {
                let character_path = if player.time < 3 { format!("/locations/{}/{}/{}.webp", 
                    &player.building.to_lowercase(), 
                    location.name.to_lowercase(), 
                    character.name.to_lowercase()) } else {
                        format!("/locations/{}/{}/{}_night.webp", 
                    &player.building.to_lowercase(), 
                    location.name.to_lowercase(), 
                    character.name.to_lowercase()) 
                    };

                let hover_path = if player.time < 3 { format!("/locations/{}/{}/{}_hover.webp", 
                    &player.building.to_lowercase(), 
                    location.name.to_lowercase(), 
                    character.name.to_lowercase()) } else {
                        format!("/locations/{}/{}/{}_hover.webp", 
                    &player.building.to_lowercase(), 
                    location.name.to_lowercase(), 
                    character.name.to_lowercase()) 
                    };

                character_images.insert(character.name.clone(), Image::from_path(ctx, &character_path)?);
                character_hover_images.insert(character.name.clone(), Image::from_path(ctx, &hover_path)?);
            }
        }

        let background_width = background.width() as f32;
        let background_height = background.height() as f32;



        let dialogue_box = Image::from_path(ctx, "/dialogue_box.png")?;
        // save game
        let phone_quick_save: Image = Image::from_path(ctx, format!("/phone_ui/quick_save.png"))?;
        // calling
        let phone_calling_home: Image = Image::from_path(ctx, format!("/phone_ui/calling/home.png"))?;
        let mut page = 0;
        let mut phone_book_images = Vec::new();
        for (i, name) in player.phone_state.phone_book.iter().enumerate() {
            let image = Image::from_path(ctx, format!("/phone_ui/calling/icons/{}.png", name))?;
            let hover_image = Image::from_path(ctx, format!("/phone_ui/calling/icons/{}_hover.png", name))?;
            
            // Calculate row and column within the current page
            let row = (i % 6) / 2;
            let col = (i % 6) % 2;
            
            // Calculate page number
            page = i / 6;
            
            let col_x = col as f32;
            let row_y = row as f32;
                        
            phone_book_images.push(PhoneBookImage {
                image,
                name: name.clone(),
                col_x,
                row_y,
                hover_image,
                page: page as i32,
            });
        }
    
        // bank app
        let phone_bank: Image = Image::from_path(ctx, format!("/phone_ui/bank/home.png"))?;
        // dating app
        let phone_dating_home: Image = Image::from_path(ctx, format!("/phone_ui/date_app/home.png"))?;
        let phone_dating_buy: Image = Image::from_path(ctx, format!("/phone_ui/date_app/buy.png"))?;
        // gallery app
        let phone_gallery_home: Image = Image::from_path(ctx, format!("/phone_ui/gallery/home.png"))?;
        let phone_messages_home: Image = Image::from_path(ctx, format!("/phone_ui/messages/home.png"))?;
        let phone_progress_home: Image = Image::from_path(ctx, format!("/phone_ui/progress/home.png"))?;

        let home_images = HomeImages {
            bank: phone_bank,
            date_app: phone_dating_home,
            gallery: phone_gallery_home,
            messages: phone_messages_home,
            calling: phone_calling_home,
            progress: phone_progress_home,
        };

        // load small_phone_notification_image
        let small_phone_notification_image = Image::from_path(ctx, "/phone_ui/small_phone_notification.png")?;

        // extra small icons
        let mut extra_small_icons = HashMap::new();
        let extra_small_icons_path = "/phone_ui/small_icons";
        // Load all extra small icon images from the directory
        let entries = ctx.fs.read_dir(extra_small_icons_path)?;
        for entry in entries {
            if let Some(name) = entry.file_stem() {
                if let Some(name_str) = name.to_str() {
                    let image = Image::from_path(ctx, format!("{}/{}.png", extra_small_icons_path, name_str))?;
                    extra_small_icons.insert(name_str.to_lowercase(), image);
                }
            }
        }


        // load read and unread message background images
        let read_message_image_bg = Image::from_path(ctx, "/phone_ui/messages/read_message.png")?;
        let unread_message_image_bg = Image::from_path(ctx, "/phone_ui/messages/unread_message.png")?;
        let read_message_image_bg_hover = Image::from_path(ctx, "/phone_ui/messages/read_message_hover.png")?;
        let unread_message_image_bg_hover = Image::from_path(ctx, "/phone_ui/messages/unread_message_hover.png")?;


        // music
        let mut background_music = audio::Source::new(ctx, "/sounds/background.mp3")?;
        background_music.set_repeat(true);  // Set music to loop
        background_music.play(ctx)?;  // Play music
        background_music.set_volume(0.0);
        
        let time = player.time;

        let gateway_hover_images = get_gateway_hover_images(&mut image_cache, ctx, &player.building, &location, &time)?;


        if player.building == "world" {
            player.zoom = 2.0;
        } else {
            player.zoom = 1.0;
        }

        let offsets = if player.building == "world" {(0.0, 0.0)} else {(0.0, 0.0)};
        let buttons = vec![
            Button {
                text: "Back".to_string(),
                rect: graphics::Rect::new(0.0, 0.0, 100.0, 40.0), // Position will be set in draw
                action: ButtonAction::Back,
            },
            Button {
                text: "Save".to_string(),
                rect: graphics::Rect::new(0.0, 0.0, 100.0, 40.0), // Position will be set in draw
                action: ButtonAction::Save,
            },
        ];

        println!("player exit lock initial: {}", player.exit_lock);


        if player.in_dialogue { 
            Ok(MainState {
                current_state: Box::new(DialogueState::new(ctx, player.clone(), dialogue_box.clone())?),
                player,
                dialogue_box,
                in_dialogue,
                background,
                character_hover_images,
                character_images,
                stats_menu,
                small_phone,
                in_phone: false,
                small_phone_hover: false,
                stats_menu_small_phone_hover,
                phone_background_image,
                phone_button_hover_images,
                hovering_button: false,
                hovering_button_type: None,
                in_app: None,
                phone_quick_save,
                home_images,
                phone_book_images,
                phone_book_hover: None,
                calling_active_page: 0,
                background_music: BackgroundMusic {
                background_music,
                background_music_volume: 0.0,
                background_music_playing: true,
                },
                phone_message_notifications_alerts: VecDeque::new(),
                phone_message_notifications_first_draw: VecDeque::new(),
                extra_small_icons,
                small_phone_notification_image,
                pending_notifications: Vec::new(),
                read_message_image_bg,
                unread_message_image_bg,
                read_message_image_bg_hover,
                unread_message_image_bg_hover,
                hovering_read_unread_message: None,
                messages_y_offset: 0.0,
                entered_messages_by_sender: None,
                entered_messages_by_sender_name: None,
                messages_images: None,
                ui_images: UIimages {
                    bag_image: Image::from_path(ctx, "/phone_ui/topright/bag.png")?,
                    bag_image_hover: Image::from_path(ctx, "/phone_ui/topright/bag_hover.png")?,
                    settings_image: Image::from_path(ctx, "/phone_ui/topright/settings.png")?,
                    settings_image_hover: Image::from_path(ctx, "/phone_ui/topright/settings_hover.png")?,
                    map_image: Image::from_path(ctx, "/phone_ui/topright/map.png")?,
                    map_image_hover: Image::from_path(ctx, "/phone_ui/topright/map_hover.png")?,
                    morning_image: Image::from_path(ctx, "/phone_ui/topright/morning.png")?,
                    morning_image_hover: Image::from_path(ctx, "/phone_ui/topright/morning_hover.png")?,
                    afternoon_image: Image::from_path(ctx, "/phone_ui/topright/afternoon.png")?,
                    afternoon_image_hover: Image::from_path(ctx, "/phone_ui/topright/afternoon_hover.png")?,
                    evening_image: Image::from_path(ctx, "/phone_ui/topright/evening.png")?,
                    evening_image_hover: Image::from_path(ctx, "/phone_ui/topright/evening_hover.png")?,
                    night_image: Image::from_path(ctx, "/phone_ui/topright/night.png")?,
                    night_image_hover: Image::from_path(ctx, "/phone_ui/topright/night_hover.png")?,
                },
                ui_hovers: UIhovers {
                    bag_hover: false,
                    settings_hover: false,
                    map_hover: false,
                    time_hover: false,
                },
                time,
                time_click_cooldown: 0.0,
                image_cache,
                image_caching_queue: VecDeque::new(),
                simulating_new_location: true,
                auto_save_timer: 0.0,
                saving_player: 0.0,
                offsets,
                background_width,
                background_height,
                movie_scenes_queue: VecDeque::new(),
                movie_scenes_cache: HashMap::new(),
                play_movie_dialogue: None,
                movie_frames: Vec::new(),
                current_movie_frame: 0.0,
                movie_last_update: None,
                movie_playback_speed: 1.0,
                movie_target_fps: 60.0, // Reduced from 60 for better performance
                movie_preloaded: false, // New field to track preload status
                buttons,
            })
        } else {
            Ok(MainState {
                current_state: Box::new(WorldState::new(ctx, player.clone(), gateway_hover_images, offsets, background_width, background_height)?),
                player,
                dialogue_box,
                in_dialogue,
                background,
                character_hover_images,
                character_images,
                stats_menu,
                small_phone,
                in_phone: false,
                small_phone_hover: false,
                stats_menu_small_phone_hover,
                phone_background_image,
                phone_button_hover_images,
                hovering_button: false,
                hovering_button_type: None,
                in_app: None,
                phone_quick_save,
                home_images,
                phone_book_images,
                phone_book_hover: None,
                calling_active_page: 0,
                background_music: BackgroundMusic {
                background_music,
                background_music_volume: 0.0,
                background_music_playing: true,
                },
                phone_message_notifications_alerts: VecDeque::new(),
                phone_message_notifications_first_draw: VecDeque::new(),
                extra_small_icons,
                small_phone_notification_image,
                pending_notifications: Vec::new(),
                read_message_image_bg,
                unread_message_image_bg,
                read_message_image_bg_hover,
                unread_message_image_bg_hover,
                hovering_read_unread_message: None,
                messages_y_offset: 0.0,
                entered_messages_by_sender: None,
                entered_messages_by_sender_name: None,
                messages_images: None,
                ui_images: UIimages {
                    bag_image: Image::from_path(ctx, "/phone_ui/topright/bag.png")?,
                    bag_image_hover: Image::from_path(ctx, "/phone_ui/topright/bag_hover.png")?,
                    settings_image: Image::from_path(ctx, "/phone_ui/topright/settings.png")?,
                    settings_image_hover: Image::from_path(ctx, "/phone_ui/topright/settings_hover.png")?,
                    map_image: Image::from_path(ctx, "/phone_ui/topright/map.png")?,
                    map_image_hover: Image::from_path(ctx, "/phone_ui/topright/map_hover.png")?,
                    morning_image: Image::from_path(ctx, "/phone_ui/topright/morning.png")?,
                    morning_image_hover: Image::from_path(ctx, "/phone_ui/topright/morning_hover.png")?,
                    afternoon_image: Image::from_path(ctx, "/phone_ui/topright/afternoon.png")?,
                    afternoon_image_hover: Image::from_path(ctx, "/phone_ui/topright/afternoon_hover.png")?,
                    evening_image: Image::from_path(ctx, "/phone_ui/topright/evening.png")?,
                    evening_image_hover: Image::from_path(ctx, "/phone_ui/topright/evening_hover.png")?,
                    night_image: Image::from_path(ctx, "/phone_ui/topright/night.png")?,
                    night_image_hover: Image::from_path(ctx, "/phone_ui/topright/night_hover.png")?,
                },
                ui_hovers: UIhovers {
                    bag_hover: false,
                    settings_hover: false,
                    map_hover: false,
                    time_hover: false,
                },
                time,
                time_click_cooldown: 0.0,
                image_cache,
                image_caching_queue: VecDeque::new(),
                simulating_new_location: true,
                auto_save_timer: 0.0,
                saving_player: 0.0,
                offsets,
                background_width,
                background_height,
                movie_scenes_queue: VecDeque::new(),
                movie_scenes_cache: HashMap::new(),
                play_movie_dialogue: None,
                movie_frames: Vec::new(),
                current_movie_frame: 0.0,
                movie_last_update: None,
                movie_playback_speed: 1.0,
                movie_target_fps: 60.0, // Reduced from 60 for better performance
                movie_preloaded: true, // New field to track preload status
                buttons,
            })
        }
    }

    fn transition_state(&mut self, ctx: &mut Context, mut state_type: GameStateType, update_player: bool) -> GameResult {
        // Get updated player state

        if self.current_state.as_any().downcast_ref::<dialogue::DialogueState>().is_some() {
            self.time += 1;
            if self.time > 3 {
                self.time = 0;
            }
        }
        
        let previous_state_player = if update_player { self.current_state.get_player() } else { self.player.clone() };
       // location changes are handled in the world state or dialogue state


        
        self.player = previous_state_player;

        self.player.time = self.time;

        let location = get_location(&self.player);

        if self.player.building == "world" {
            self.player.zoom = 2.0;
        } else {
            self.player.zoom = 1.0;
        }

        let mut new_background_width = self.background_width;
        let mut new_background_height = self.background_height;
        let gateway_hover_images = get_gateway_hover_images(&mut self.image_cache, ctx, &self.player.building, &location, &self.player.time)?;
        // Update background and hover images when transitioning to World state
        if matches!(state_type, GameStateType::World) {


            println!("location characters: {:?}", location.characters);
            let mut character_images = HashMap::new();
            let mut character_hover_images = HashMap::new();
            if let Some(characters) = &location.characters {
                for character in characters {
                    let character_path = if self.player.time < 3 { format!("/locations/{}/{}/{}.webp", 
                        &self.player.building.to_lowercase(), 
                        location.name.to_lowercase(), 
                        character.name.to_lowercase()) } else {
                            format!("/locations/{}/{}/{}_night.webp", 
                        &self.player.building.to_lowercase(), 
                        location.name.to_lowercase(), 
                        character.name.to_lowercase()) 
                        };
    
                    let hover_path = if self.player.time < 3 { format!("/locations/{}/{}/{}_hover.webp", 
                        &self.player.building.to_lowercase(), 
                        location.name.to_lowercase(), 
                        character.name.to_lowercase()) } else {
                            format!("/locations/{}/{}/{}_hover.webp", 
                        &self.player.building.to_lowercase(), 
                        location.name.to_lowercase(), 
                        character.name.to_lowercase()) 
                        };
    
                    character_images.insert(character.name.clone(), Image::from_path(ctx, &character_path)?);
                    character_hover_images.insert(character.name.clone(), Image::from_path(ctx, &hover_path)?);
                }
            }

            println!("character images: {:?}", character_images);
            println!("character hover images: {:?}", character_hover_images);
            
            let new_background = if matches!(state_type, GameStateType::Dialogue) {
                let bg_path = if self.player.time < 3 { format!("/locations/{}/{}/default.webp",
                    &self.player.building.to_lowercase(),
                    location.name.to_lowercase()) } else {
                        format!("/locations/{}/{}/night.webp",
                        &self.player.building.to_lowercase(),
                        location.name.to_lowercase()) 
                    };
                
                    check_image_cache(&mut self.image_cache, ctx, &bg_path)
                
            } else {
                let bg_path = if self.player.time < 3 { format!("/locations/{}/{}/default.webp",
                    &self.player.building.to_lowercase(),
                    location.name.to_lowercase()) } else {
                        format!("/locations/{}/{}/night.webp",
                        &self.player.building.to_lowercase(),
                        location.name.to_lowercase()) 
                    };
                
                    check_image_cache(&mut self.image_cache, ctx, &bg_path)
                
            };
    
            // Update the MainState images
            self.background = new_background?;
            self.character_hover_images = character_hover_images;
            self.character_images = character_images;
            new_background_width = self.background.width() as f32;
            new_background_height = self.background.height() as f32;

            // check for auto initiator quest dialogue
            let quest_dialogue = check_active_quest(&self.player, &self.player.building, &self.player.location, &self.player.time);            
            if quest_dialogue.is_some() && quest_dialogue.as_ref().unwrap().initiator.clone() == "auto" {
                state_type = GameStateType::Dialogue;
            };


        }


        self.in_dialogue = matches!(state_type, GameStateType::Dialogue);

        // Create new state
        self.current_state = match state_type {
            GameStateType::Dialogue => Box::new(DialogueState::new(ctx, self.player.clone(), self.dialogue_box.clone())?),
            GameStateType::World => Box::new(WorldState::new(ctx, self.player.clone(), gateway_hover_images, (0.0, 0.0), new_background_width,new_background_height)?),
        };
        self.simulating_new_location = true;
        Ok(())
    }

    fn draw_shared_elements(&mut self, ctx: &mut Context, canvas: &mut graphics::Canvas) -> GameResult {
        

        let window_size = ctx.gfx.window().inner_size();
        let window_width = window_size.width as f32;
        let window_height = window_size.height as f32;

        
        // Get scaled dimensions
        let (viewport_width, viewport_height, offset_x, offset_y) = 
            self.current_state.get_scaled_dimensions(window_width, window_height);
        
            canvas.set_scissor_rect(graphics::Rect::new(
                offset_x,
                offset_y,
                viewport_width,
                viewport_height
            ));



        let background_width = self.background.width() as f32;
        let background_height = self.background.height() as f32;

        // Calculate scaling factors
        let scale_x = viewport_width / background_width as f32;
        let scale_y = viewport_height / background_height as f32;

        // Draw background
        canvas.draw(&self.background, DrawParam::default()
            .scale([viewport_width * &self.player.zoom / background_width, viewport_height * &self.player.zoom / background_height])
            .dest([offset_x + self.offsets.0 * scale_x, offset_y + self.offsets.1 * scale_y])
            .color(if self.in_dialogue {
                graphics::Color::new(0.7, 0.7, 0.7, 1.0)
            } else {
                graphics::Color::new(1.0, 1.0, 1.0, 1.0)
            }));




        // If in dialogue, create blur effect using multiple semi-transparent overlays
        if self.in_dialogue {
            let blur_steps = 3;
            let blur_amount = 2.0;
            
            for i in 0..blur_steps {
                let offset = i as f32 * blur_amount;
                
                // Draw offset copies with reduced alpha
                for &(dx, dy) in &[(1.0, 0.0), (-1.0, 0.0), (0.0, 1.0), (0.0, -1.0)] {
                    canvas.draw(&self.background, DrawParam::default()
                        .scale([viewport_width * &self.player.zoom / background_width, viewport_height * &self.player.zoom / background_height])
                        .dest([
                            offset_x + self.offsets.0 * scale_x + dx * offset,
                            offset_y + self.offsets.1 * scale_y + dy * offset
                        ])
                        .color(graphics::Color::new(0.7, 0.7, 0.7, 0.1)));
                }
            }
        
        // Add final darkening overlay
        let blur_rect = graphics::Mesh::new_rectangle(
            ctx,
            graphics::DrawMode::fill(),
            graphics::Rect::new(
                offset_x,
                offset_y,
                viewport_width,
                viewport_height
            ),
            graphics::Color::new(0.0, 0.0, 0.0, 0.2)
        )?;
        canvas.draw(&blur_rect, DrawParam::default());
    }


    if let Some(world_state) = self.current_state.as_any().downcast_ref::<WorldState>() {
        if !world_state.is_hovering.is_empty() {
            if let Some(character_image) = self.character_images.get(&world_state.is_hovering) {
                // Glow effect parameters
                let glow_layers = 6;
                let glow_spread: f32 = 1.015;
                let base_opacity: f32 = 0.15;
                let glow_color = [1.0, 0.95, 0.8, 1.0]; // Warm glow color
                
                // Draw outer glow layers
                for i in (0..glow_layers).rev() {
                    let scale_factor = glow_spread.powf(i as f32);
                    let layer_opacity = base_opacity / ((i as f32 * 0.7) + 1.0);
                    
                    canvas.draw(character_image, DrawParam::default()
                        .scale([scale_x * scale_factor, scale_y * scale_factor])
                        .offset([
                            (scale_factor - 1.0) / 2.0,
                            (scale_factor - 1.0) / 2.0
                        ])
                        .dest([offset_x, offset_y])
                        .color([glow_color[0], glow_color[1], glow_color[2], layer_opacity]));
                }
            }
        }
    
        // Draw all character images
        for (character_name, character_image) in &self.character_images {
            let is_hovered = character_name == &world_state.is_hovering;
            canvas.draw(character_image, DrawParam::default()
                .scale([scale_x, scale_y])
                .dest([offset_x, offset_y])
                .color([
                    if is_hovered { 1.2 } else { 1.0 }, // Increase red
                    if is_hovered { 1.2 } else { 1.0 }, // Increase green
                    if is_hovered { 1.2 } else { 1.0 }, // Increase blue
                    1.0
                ]));
        }
    }


        Ok(())
    }


    fn draw_ui(&mut self, ctx: &mut Context, canvas: &mut graphics::Canvas) -> GameResult {
        let window_size = ctx.gfx.window().inner_size();
        let window_width = window_size.width as f32;
        let window_height = window_size.height as f32;
        
        // Get scaled dimensions
        let (viewport_width, viewport_height, offset_x, offset_y) = 
            self.current_state.get_scaled_dimensions(window_width, window_height);
        
        // Calculate scaling factors
        let scale_x = viewport_width / BACKGROUND_WIDTH as f32;
        let scale_y = viewport_height / BACKGROUND_HEIGHT as f32;

        // Draw stats menu
        canvas.draw(&self.stats_menu, DrawParam::default()
            .scale([scale_x, scale_y])
            .dest([offset_x, offset_y])
            .color([1.0, 1.0, 1.0, if self.in_dialogue { 0.0 } else { 1.0 }]));
        
            // draw small phone
            canvas.draw(&self.small_phone, DrawParam::default()
                .scale([scale_x, scale_y])
                .dest([offset_x, offset_y])
                .color([1.0, 1.0, 1.0, if self.in_dialogue || self.in_phone { 0.0 } else { 1.0 }]));
    
    
            canvas.draw(&self.stats_menu_small_phone_hover, DrawParam::default()
                .scale([scale_x, scale_y])
                .dest([offset_x, offset_y])
                .color([1.0, 1.0, 1.0, if self.small_phone_hover { 1.0 } else { 0.0 }]));
    
            canvas.draw(&self.phone_background_image, DrawParam::default()
                .scale([scale_x, scale_y])
                .dest([offset_x, offset_y])
                .color([1.0, 1.0, 1.0, if self.in_phone { 1.0 } else { 0.0 }]));
    
                if self.hovering_button && self.hovering_button_type.is_some() && self.in_app.is_none() {
                    let hover_image = self.phone_button_hover_images.get(self.hovering_button_type.as_ref().unwrap());
                    if let Some(image) = hover_image {
                        canvas.draw(image, DrawParam::default()
                            .scale([scale_x, scale_y])
                            .dest([offset_x, offset_y])
                            .color([1.0, 1.0, 1.0, 1.0]));
                    }
            }




        // draw phone message notifications alerts if not in_phone
        if !self.in_dialogue {
            if !self.in_phone{
                // Draw message notifications
                for (i, (sender, remaining_time)) in self.phone_message_notifications_alerts.iter().enumerate() {
                    // Calculate opacity based on remaining time (5000ms total duration)
                    let opacity = if *remaining_time > 3000 { 1.0 } else { *remaining_time as f32 / 3000.0};

                    canvas.draw(&self.small_phone_notification_image, DrawParam::default()
                    .dest([offset_x, offset_y])
                        .scale([scale_x, scale_y])
                        .color([1.0, 1.0, 1.0, opacity]));     
            
            
                    // Load and draw the notification icon
                    let icon = self.extra_small_icons.get(&sender.to_lowercase())
                        .expect("Icon should exist in extra_small_icons");
                    
                    canvas.draw(icon, DrawParam::default()
                    .dest([offset_x + 75.0 * scale_x, offset_y + 1665.0 * scale_y])
                    .scale([scale_x * 0.68, scale_y * 0.68])
                    .color([1.0, 1.0, 1.0, opacity]));
                
                    let sender_as_string = &sender.to_string();
                    let character_length = sender_as_string.len() as f32;
                    let name = graphics::Text::new(graphics::TextFragment::new(sender_as_string).scale(70.0 * &scale_x).font("HostGroteskBoldExtra")); // scale text size

                    
                    canvas.set_premultiplied_text(false);
            
                    canvas.draw(&name, 
                        DrawParam::new()
                            .color(graphics::Color::new(1.0, 1.0, 1.0, opacity))
                            .dest([offset_x + 215.0 * scale_x, offset_y + 1945.0 * scale_y])
                            .rotation(0.0)
                            .offset([0.5, 0.0])
                            );
                            
            
                    let new = graphics::Text::new(graphics::TextFragment::new("New").scale(50.0 * &scale_x).font("HostGroteskBoldExtra")); // scale text size
                    canvas.draw(&new, 
                        DrawParam::new()
                            .color(graphics::Color::new(1.54, 0.0, 0.0, opacity))
                            .dest([offset_x + 215.0 * scale_x, offset_y + 2045.0 * scale_y])
                            .rotation(0.0)
                            .offset([0.5, 0.0])
                            );
                    let message = graphics::Text::new(graphics::TextFragment::new("Message").scale(50.0 * &scale_x).font("HostGroteskBoldExtra")); // scale text size
                    canvas.draw(&message, 
                        DrawParam::new()
                            .color(graphics::Color::new(1.54, 0.0, 0.0, opacity))
                            .dest([offset_x + 215.0 * scale_x, offset_y + 2075.0 * scale_y])
                            .rotation(0.0)
                            .offset([0.5, 0.0])
                            );

                }
            }


        // draw top right ui images:
        canvas.draw( if self.ui_hovers.bag_hover { &self.ui_images.bag_image_hover } else { &self.ui_images.bag_image }, DrawParam::default()
        .scale([scale_x, scale_y])
        .dest([offset_x, offset_y])
        .color([1.0, 1.0, 1.0, 1.0 ]));

        
        canvas.draw(if self.ui_hovers.settings_hover { &self.ui_images.settings_image_hover } else { &self.ui_images.settings_image }, DrawParam::default()
        .scale([scale_x, scale_y])
        .dest([offset_x, offset_y])
        .color([1.0, 1.0, 1.0, 1.0 ]));


        canvas.draw(if self.ui_hovers.map_hover { &self.ui_images.map_image_hover } else { &self.ui_images.map_image }, DrawParam::default()
        .scale([scale_x, scale_y])
        .dest([offset_x, offset_y])
        .color([1.0, 1.0, 1.0, 1.0 ]));
        
        let time_image = match self.player.time {
            0 => if self.ui_hovers.time_hover { &self.ui_images.morning_image_hover } else { &self.ui_images.morning_image },
            1 => if self.ui_hovers.time_hover { &self.ui_images.afternoon_image_hover } else { &self.ui_images.afternoon_image },
            2 => if self.ui_hovers.time_hover { &self.ui_images.evening_image_hover } else { &self.ui_images.evening_image },
            3 => if self.ui_hovers.time_hover { &self.ui_images.night_image_hover } else { &self.ui_images.night_image },
            _ => if self.ui_hovers.time_hover { &self.ui_images.morning_image_hover } else { &self.ui_images.morning_image },
        };
        canvas.draw(time_image, DrawParam::default()
        .scale([scale_x, scale_y])
        .dest([offset_x, offset_y])
        .color([1.0, 1.0, 1.0, 1.0 ]));



        // draw player stats with padding from top-left corner
        let mut padding_x = 250.0; // pixels of padding from edges
        let mut padding_y = 95.0; // pixels of padding from edges
        let scaled_padding_x = &padding_x * &scale_x; // scale padding with window size
        let scaled_padding_y = &padding_y * &scale_y; // scale padding with window size
        let stats_text = format_number(self.player.player_stats.money);
        let stats_text = graphics::Text::new(graphics::TextFragment::new(&stats_text).scale(74.0 * &scale_x).font(STATS_FONT)); // scale text size
        canvas.draw(&stats_text, DrawParam::default().color(DEFAULT_STAT_TEXT_COLOR).dest([&offset_x + &scaled_padding_x, &offset_y + &scaled_padding_y]));

        padding_x += 325.0;
        let scaled_padding_x = &padding_x * &scale_x; // scale padding with window size
        let scaled_padding_y = &padding_y * &scale_y; // scale padding with window size
        let stats_text = format_number(self.player.player_stats.fame);
        let stats_text = graphics::Text::new(graphics::TextFragment::new(&stats_text).scale(74.0 * &scale_x).font(STATS_FONT)); // scale text size
        canvas.draw(&stats_text, DrawParam::default().color(DEFAULT_STAT_TEXT_COLOR).dest([&offset_x + &scaled_padding_x, &offset_y + &scaled_padding_y]));
 
        padding_x += 320.0;
        let scaled_padding_x = &padding_x * &scale_x; // scale padding with window size
        let scaled_padding_y = &padding_y * &scale_y; // scale padding with window size
        let stats_text = format_number(self.player.player_stats.energy);
        let stats_text = graphics::Text::new(graphics::TextFragment::new(&stats_text).scale(74.0 * &scale_x).font(STATS_FONT)); // scale text size
        canvas.draw(&stats_text, DrawParam::default().color(if self.player.player_stats.energy <= 10 { graphics::Color::new(1.0, 0.0, 0.0, 1.0) } else { DEFAULT_STAT_TEXT_COLOR }).dest([&offset_x + &scaled_padding_x, &offset_y + &scaled_padding_y]));
 
        padding_x += 280.0;
        let scaled_padding_x = &padding_x * &scale_x; // scale padding with window size
        let scaled_padding_y = &padding_y * &scale_y; // scale padding with window size
        let stats_text = format_number(self.player.player_stats.loyalty);
        let stats_text = graphics::Text::new(graphics::TextFragment::new(&stats_text).scale(74.0 * &scale_x).font(STATS_FONT)); // scale text size
        canvas.draw(&stats_text, DrawParam::default().color(DEFAULT_STAT_TEXT_COLOR).dest([&offset_x + &scaled_padding_x, &offset_y + &scaled_padding_y]));
 

        padding_x = 250.0;
        padding_y = 200.0;

        let scaled_padding_x = &padding_x * &scale_x; // scale padding with window size
        let scaled_padding_y = &padding_y * &scale_y; // scale padding with window size
        let stats_text = format_number(self.player.player_stats.strength);
        let stats_text = graphics::Text::new(graphics::TextFragment::new(&stats_text).scale(74.0 * &scale_x).font(STATS_FONT)); // scale text size
        canvas.draw(&stats_text, DrawParam::default().color(DEFAULT_STAT_TEXT_COLOR).dest([&offset_x + &scaled_padding_x, &offset_y + &scaled_padding_y]));

        padding_x += 325.0;
        let scaled_padding_x = &padding_x * &scale_x; // scale padding with window size
        let scaled_padding_y = &padding_y * &scale_y; // scale padding with window size
        let stats_text = format_number(self.player.player_stats.intelligence);
        let stats_text = graphics::Text::new(graphics::TextFragment::new(&stats_text).scale(74.0 * &scale_x).font(STATS_FONT)); // scale text size
        canvas.draw(&stats_text, DrawParam::default().color(DEFAULT_STAT_TEXT_COLOR).dest([&offset_x + &scaled_padding_x, &offset_y + &scaled_padding_y]));
 
        padding_x += 320.0;
        let scaled_padding_x = &padding_x * &scale_x; // scale padding with window size
        let scaled_padding_y = &padding_y * &scale_y; // scale padding with window size
        let stats_text = format_number(self.player.player_stats.health);
        let stats_text = graphics::Text::new(graphics::TextFragment::new(&stats_text).scale(74.0 * &scale_x).font(STATS_FONT)); // scale text size
        canvas.draw(&stats_text, DrawParam::default().color(if self.player.player_stats.health <= 10 { graphics::Color::new(1.0, 0.0, 0.0, 1.0) } else { DEFAULT_STAT_TEXT_COLOR }).dest([&offset_x + &scaled_padding_x, &offset_y + &scaled_padding_y]));
 
        padding_x += 280.0;
        let scaled_padding_x = &padding_x * &scale_x; // scale padding with window size
        let scaled_padding_y = &padding_y * &scale_y; // scale padding with window size
        let stats_text = format_number(self.player.player_stats.infamy);
        let stats_text = graphics::Text::new(graphics::TextFragment::new(&stats_text).scale(74.0 * &scale_x).font(STATS_FONT)); // scale text size
        canvas.draw(&stats_text, DrawParam::default().color(DEFAULT_STAT_TEXT_COLOR).dest([&offset_x + &scaled_padding_x, &offset_y + &scaled_padding_y]));
 

        }






        // Handle drawing for in_app home screen
        if let Some(in_app) = &self.in_app {



            let image: Option<&Image> = match in_app.as_str() {
                "bank" => Some(&self.home_images.bank),
                "date_app" => Some(&self.home_images.date_app),
                "gallery" => Some(&self.home_images.gallery),
                "messages" => Some(&self.home_images.messages),
                "calling" => Some(&self.home_images.calling),
                "progress" => Some(&self.home_images.progress),
                _ => None,
            };

            if let Some(image) = image {
                canvas.draw(
                    image,
                    DrawParam::default()
                        .scale([scale_x, scale_y])
                        .dest([offset_x, offset_y])
                        .color([1.0, 1.0, 1.0, 1.0]),
                );
            }

            if in_app == "calling" {
                let (phone_book_offset_x, phone_book_offset_y) = get_phone_book_offsets_from_config();
                for phone_book_image in &self.phone_book_images {
                    if phone_book_image.page == self.calling_active_page {
                        let scaled_offset_x = phone_book_image.col_x * phone_book_offset_x * scale_x;
                        let scaled_offset_y = phone_book_image.row_y * phone_book_offset_y * scale_y;

                        canvas.draw(
                            &phone_book_image.image,
                            DrawParam::default()
                                .scale([scale_x, scale_y])
                                .dest([offset_x + scaled_offset_x, offset_y + scaled_offset_y]),
                        );

                        // Draw hover image if applicable
                        if Some(&phone_book_image.name) == self.phone_book_hover.as_ref() {
                            let hover_image_path = format!(
                                "/phone_ui/calling/icons/{}_hover.png",
                                phone_book_image.name
                            );

                            if let Ok(hover_image) = Image::from_path(ctx, hover_image_path) {
                                canvas.draw(
                                    &hover_image,
                                    DrawParam::default()
                                        .scale([scale_x, scale_y])
                                        .dest([offset_x + scaled_offset_x, offset_y + scaled_offset_y]),
                                );
                            }
                        }
                    }
                }
            }

            if in_app == "messages" {



                // load messages images
                if self.messages_images.is_none() {
                    let mut images = HashMap::new();
                    
                    // Helper function to load image if not already loaded
                    let mut load_image_if_needed = |sender: &str, image_path: &str| -> GameResult<()> {
                        let full_path = format!("{}/{}", sender, image_path);
                        if !images.contains_key(&full_path) {
                            let image = Image::from_path(ctx, format!("/messages_images/{}", full_path))?;
                            images.insert(full_path, image);
                        }
                        Ok(())
                    };
                    
                    // Load images from all messages
                    for (_, messages_by_sender) in &self.player.phone_state.messages.messages {
                        // Check received messages
                        for (_, message) in &messages_by_sender.messages {
                            if let Some(image_path) = &message.image {
                                load_image_if_needed(&message.sender.to_lowercase(), image_path)?;
                            }
                        }
                        
                        // Check sent messages
                        for (_, message) in &messages_by_sender.mc_sent_messages {
                            if let Some(image_path) = &message.image {
                                load_image_if_needed(&message.sender.to_lowercase(), image_path)?;
                            }
                        }
                    }
                    
                    self.messages_images = Some(images);

                }





                if self.entered_messages_by_sender.is_none() {

                    // Start masked drawing
                    canvas.set_screen_coordinates(graphics::Rect::new(0.0, 0.0, window_width, window_height));
                    let _ = canvas.set_scissor_rect(graphics::Rect::new(
                        0.0,
                        offset_y + 140.0 * scale_y,  // Top boundary
                        window_width,
                        viewport_height - 510.0 * scale_y  // Height (adjusted for top and bottom margins)
                    ));
                
                    // Collect and sort messages by time
                    let mut recent_messages: Vec<(u32, &String, &Message, bool)> = Vec::new();

                    for (sender, messages_by_sender) in &self.player.phone_state.messages.messages {
                        if let Some((time, message)) = messages_by_sender.messages
                            .iter()
                            .max_by_key(|(&time, _)| time) {
                            recent_messages.push((*time, sender, message, messages_by_sender.read));
                        }
                    }
                    
                    // Sort by time (most recent first)
                    recent_messages.sort_by(|a, b| b.0.cmp(&a.0));
                    
                    // Display messages
                    for (i, (_time, sender, message, is_read)) in recent_messages.iter().enumerate() {
                        // Calculate vertical offset for each message (adjust 150.0 to change spacing)
                        let y_offset = 250.0 * i as f32 + self.messages_y_offset;
                        
                        // Draw message background based on read status
                        let bg_image = if *is_read {
                            if self.hovering_read_unread_message.is_some() && i as u8 == self.hovering_read_unread_message.unwrap() {
                                &self.read_message_image_bg_hover
                            } else {
                                &self.read_message_image_bg
                            }
                        } else {
                            if self.hovering_read_unread_message.is_some() && i as u8 == self.hovering_read_unread_message.unwrap() {
                                &self.unread_message_image_bg_hover
                            } else {
                                &self.unread_message_image_bg
                            }
                        };


                        
                        // draw message background
                        canvas.draw(
                            bg_image,
                            DrawParam::default()
                                .scale([scale_x, scale_y])
                                .dest([offset_x, offset_y + y_offset * scale_y])
                        );
                        canvas.set_premultiplied_text(false);


                        // draw sender name in message preview
                        let title_text = graphics::Text::new(
                            graphics::TextFragment::new(sender.to_string())
                                .scale(70.0 * scale_x)
                                .font("HostGroteskBoldExtra"),
                        );
                        
                        canvas.draw(
                            &title_text,
                            DrawParam::default()
                                .color(graphics::Color::BLACK)
                                .dest([offset_x + 1820.0 * scale_x, offset_y + (y_offset + 425.0) * scale_y])
                        );



                        let title = &message.message.replace("[mc]", &self.player.name);
                        // Draw message title
                        let truncated_title = if title.len() < 20 {
                            title.to_owned()
                        } else {
                            title[0..20].to_owned() + "..."
                        };
                        
                        let title_text = graphics::Text::new(
                            graphics::TextFragment::new(truncated_title)
                                .scale(70.0 * scale_x)
                                .font("HostGroteskLightItalic"),
                        );
                        
                        canvas.draw(
                            &title_text,
                            DrawParam::default()
                                .color(graphics::Color::BLACK)
                                .dest([offset_x + 1820.0 * scale_x, offset_y + (y_offset + 485.0) * scale_y])
                        );


                        // Load and draw the message icon
                        let icon = self.extra_small_icons.get(&message.sender.to_lowercase())
                            .expect("Icon should exist in extra_small_icons");
                        
                        canvas.draw(icon, DrawParam::default()
                        .dest([offset_x + 1574.0 * scale_x, offset_y + (393.0 + y_offset) * scale_y])
                        .scale([scale_x * 0.46, scale_y * 0.46])
                        .color([1.0, 1.0, 1.0, 1.0]));


                    }
                
                } else {
                // draw this message exchange
                if let Some(messages_by_sender) = &self.entered_messages_by_sender {
                    // Combine and sort all messages
                    let mut all_messages: Vec<(u32, &Message, bool)> = Vec::new();
                    
                    // Add received messages (is_sent_by_mc = false)
                    for (time, message) in &messages_by_sender.messages {
                        all_messages.push((*time, message, false));
                    }
                    
                    // Add sent messages (is_sent_by_mc = true)
                    for (time, message) in &messages_by_sender.mc_sent_messages {
                        all_messages.push((*time, message, true));
                    }
                    
                    // Sort by time
                    all_messages.sort_by_key(|(time, _, _)| *time);

                    // Start masked drawing for scrollable area
                    let _ = canvas.set_scissor_rect(graphics::Rect::new(
                        0.0,
                        offset_y + 140.0 * scale_y,  // Top boundary
                        window_width,
                        viewport_height - 510.0 * scale_y  // Height (adjusted for top and bottom margins)
                    ));

                    



                    // Draw messages
                    let mut current_y = 400.0 + self.messages_y_offset;
                    
                    for (time, message, is_sent_by_mc) in all_messages {
                        let time_as_date = DateTime::from_timestamp(time as i64, 0).unwrap();

                        // Calculate text dimensions
                        let max_text_width = 740.0; // Reduced from 500.0 to make text narrower
                        let (mut text, emojis) = create_mixed_text(&message.message.replace("[mc]", &self.player.name), 40.0 * scale_x);
                            
                        text = text.set_wrap(true)
                            .set_bounds([max_text_width * scale_x, f32::INFINITY])
                            .to_owned();  // This ensures we have a owned value, not a temporary
                        
                        let text_dims = text.dimensions(ctx);
                        let text_height = text_dims.unwrap().h / scale_y;
                        
                        // Calculate rectangle dimensions and position
                        let padding = 20.0; // Padding inside bubble
                        let rect_width = max_text_width + padding * 2.0; // Fixed width based on max_text_width
                        let rect_height = text_height + padding * 3.5;
                        
                        let rect_x = if !is_sent_by_mc {
                            1750.0 + 720.0 - rect_width - 30.0 // Right align for sent messages
                        } else {
                            1770.0 
                        };

                        // Create and draw message bubble
                        let stroke = graphics::Mesh::new_rounded_rectangle(
                            ctx,
                            graphics::DrawMode::Stroke(graphics::StrokeOptions::default().with_line_width(2.0)),
                            graphics::Rect::new(
                                offset_x + rect_x * scale_x * 0.94,
                                offset_y + current_y * scale_y,
                                rect_width * scale_x,
                                rect_height * scale_y
                            ),
                            20.0, // corner radius
                            graphics::Color::BLACK,
                        )?;

                        // Draw fill rectangle
                        let fill = graphics::Mesh::new_rounded_rectangle(
                            ctx,
                            graphics::DrawMode::Fill(graphics::FillOptions::DEFAULT),
                            graphics::Rect::new(
                                offset_x + rect_x * scale_x * 0.94,
                                offset_y + current_y * scale_y,
                                rect_width * scale_x,
                                rect_height * scale_y
                            ),
                            20.0, // corner radius
                            if is_sent_by_mc {
                                graphics::Color::new(0.8, 0.9, 1.0, 1.0) // Light blue for sent
                            } else {
                                graphics::Color::new(1.0, 0.8, 0.9, 1.0) // Light pink for received
                            },
                        )?;

                        // Draw both meshes
                        canvas.draw(&fill, DrawParam::default());
                        canvas.draw(&stroke, DrawParam::default());

                        // Draw message text
                        canvas.draw(
                            &text,
                            DrawParam::default()
                                .dest([
                                    offset_x + (rect_x + padding) * scale_x * 0.95,
                                    offset_y + (current_y + padding) * scale_y
                                ])
                                .color(graphics::Color::BLACK)
                        );

                        // draw time text
                        // Draw time text
                        let time_text = graphics::Text::new(
                            graphics::TextFragment::new(&time_as_date.to_string())
                                .scale(40.0 * scale_x)
                                .font("HostGroteskBoldRegular")
                        );

                        canvas.draw(
                            &time_text,
                            DrawParam::default()
                                .dest([
                                    if is_sent_by_mc {
                                        offset_x + (rect_x + rect_width - padding - time_text.dimensions(ctx).unwrap().w) * scale_x * 0.85
                                    } else {
                                        offset_x + (rect_x + padding) * scale_x * 0.95
                                    },
                                    offset_y + (current_y + padding + text_height) * scale_y
                                ])
                                .color(graphics::Color::new(0.5, 0.5, 0.5, 1.0))
                        );



                        current_y += rect_height + 10.0; // Add spacing between messages

                        // Draw message image if present
                        if let Some(image_path) = &message.image {
                            let full_path = format!("{}/{}", message.sender.to_lowercase(), image_path);
                            if let Some(images) = &self.messages_images {
                                if let Some(message_image) = images.get(&full_path) {
                                    let image_scale = 0.5 * scale_x; // Adjust scale as needed
                                    let scaled_height = message_image.height() as f32 * image_scale;
                                    
                                    canvas.draw(
                                        message_image,
                                        DrawParam::default()
                                            .scale([image_scale, image_scale])
                                            .dest([
                                                if is_sent_by_mc {
                                                    offset_x + (rect_x + rect_width - padding - message_image.width() as f32 * image_scale) * scale_x * 0.98
                                                } else {
                                                    offset_x + (rect_x + padding) * scale_x * 0.92
                                                },
                                                offset_y + current_y * scale_y
                                            ])
                                    );
                                    
                                    current_y += scaled_height + 10.0; // Add image height plus spacing
                                }
                            }
                        }
                    }



                    let sender_name = if let Some(entered_messages_by_sender_name) = &self.entered_messages_by_sender_name {
                        entered_messages_by_sender_name
                    } else {
                        &"?".to_string()
                    };


                    let sender_text = graphics::Text::new(
                        graphics::TextFragment::new(sender_name)
                            .scale(40.0)
                            .font("MeowScript")
                            .color(graphics::Color::new(1.0, 0.8, 0.9, 1.0))
                    );

                        

                    let text_dims = sender_text.dimensions(ctx).unwrap();
                    let rect_width = 880.0 * scale_x;  // Width of the name rectangle
                    let rect_x = offset_x + 1670.0 * scale_x * 0.94;  // X position of rectangle
                    
                    // Calculate center position for text
                    let text_x = rect_x + (rect_width - text_dims.w) / 2.0;
                    let text_y = offset_y + 220.0 * scale_y + (130.0 * scale_y - text_dims.h) / 2.0;

                    
                    // Create and draw name bubble
                    let name_rect = graphics::Mesh::new_rounded_rectangle(
                        ctx,
                        graphics::DrawMode::Fill(graphics::FillOptions::DEFAULT),
                        graphics::Rect::new(
                            offset_x + 1670.0 * scale_x * 0.94,
                            offset_y + 220.0 * scale_y,
                            rect_width,
                            (130.0 * scale_y),
                        ),
                        10.0,
                        graphics::Color::BLACK,
                    )?;
                    
                    canvas.draw(&name_rect, DrawParam::default());
                    canvas.draw(
                        &sender_text,
                        DrawParam::default()
                            .color(graphics::Color::WHITE)
                            .dest([text_x, text_y])
                    );





                    // Reset scissor rect
                    let _ = canvas.set_scissor_rect(graphics::Rect::new(
                        0.0,
                        0.0,
                        window_width,
                        window_height
                    ));
                    }



                }
            }


            if in_app == "progress" {
                // Draw each character's active quest
                let mut y_offset = 350.0;
                
                for (character, quests) in &self.player.all_quests.quests {

                    // Find the first uncompleted quest for this character
                    if let Some(active_quest) = quests.iter()
                        .filter(|q| !q.completed)
                        .min_by_key(|q| q.quest_id) {

                        // Draw rounded rectangle background
                        let quest_rect = graphics::Mesh::new_rounded_rectangle(
                            ctx,
                            graphics::DrawMode::Fill(graphics::FillOptions::DEFAULT),
                            graphics::Rect::new(
                                offset_x + 1545.0 * scale_x,
                                offset_y + (y_offset - 20.0) * scale_y,
                                910.0 * scale_x,
                                350.0 * scale_y
                            ),
                            10.0,
                            graphics::Color::new(0.95, 0.95, 0.95, 1.0)
                        )?;

                        let stroke = graphics::Mesh::new_rounded_rectangle(
                            ctx,
                            graphics::DrawMode::Stroke(graphics::StrokeOptions::default().with_line_width(2.0)),
                            graphics::Rect::new(
                                offset_x + 1545.0 * scale_x,
                                offset_y + (y_offset - 20.0) * scale_y,
                                910.0 * scale_x,
                                350.0 * scale_y
                            ),
                            10.0,
                            graphics::Color::BLACK,
                        )?;
                        
                        canvas.draw(&quest_rect, DrawParam::default());
                        canvas.draw(&stroke, DrawParam::default());
                        
                        // Draw character name
                        let character_text = graphics::Text::new(
                            graphics::TextFragment::new(if character == "main" { &self.player.name } else { character })
                                .scale(60.0 * scale_x)
                                .font("HostGroteskBoldExtra")
                        );
                        

                        canvas.draw(
                            &character_text,
                            DrawParam::default()
                                .color(graphics::Color::BLACK)
                                .dest([offset_x + 1900.0 * scale_x, offset_y + y_offset * scale_y])
                        );
                        
                        // Draw quest name
                        let quest_text = graphics::Text::new(
                            graphics::TextFragment::new(if active_quest.quest_name.len() < 26 {
                                active_quest.quest_name.to_owned()
                            } else {
                                active_quest.quest_name[0..26].to_owned() + "..."
                            })
                                .scale(50.0 * scale_x)
                                .font("HostGroteskLightItalic")
                        );
                        
                        canvas.draw(
                            &quest_text,
                            DrawParam::default()
                                .color(graphics::Color::new(0.5, 0.5, 0.5, 1.0))
                                .dest([offset_x + 1900.0 * scale_x, offset_y + (y_offset + 50.0) * scale_y])
                        );

                        let icon = self.extra_small_icons.get(&if character == "main" { "mc".to_string().to_lowercase() } else { character.to_lowercase() })
                        .expect("Icon should exist in extra_small_icons");
                    
                        canvas.draw(icon, DrawParam::default()
                        .dest([offset_x + 1550.0 * scale_x, offset_y + (y_offset - 15.0) * scale_y])
                        .scale([scale_x * 0.86, scale_y * 0.86])
                        .color([1.0, 1.0, 1.0, 1.0]));
                        

                        y_offset += 360.0; // Space between each character's quests
                    }
                }
            }


            
        }

        if self.in_phone && &self.saving_player > &0.0 {
            canvas.draw(
                &self.phone_quick_save,
                DrawParam::default()
                    .scale([scale_x, scale_y])
                    .dest([offset_x, offset_y])
                    .color([1.0, 1.0, 1.0, self.saving_player])
            );
            self.saving_player -= ctx.time.delta().as_secs_f32();
        }


        canvas.set_scissor_rect(graphics::Rect::new(
            0.0,
            0.0,
            window_width,
            window_height
        ));
            
        Ok(())
    }

    fn load_movie_frames(&mut self, ctx: &mut Context, movie_path: &str) -> GameResult {
        // Skip if already preloaded
        if self.movie_preloaded {
            return Ok(());
        }

        println!("Loading movie frames from path: {}", movie_path);
        self.movie_frames.clear();
        self.current_movie_frame = 0.0;
        self.movie_last_update = Some(std::time::Instant::now());

        let scene_dir = format!("resources/{}", movie_path);
        
        match fs::read_dir(&scene_dir) {
            Ok(entries) => {
                let mut frame_paths: Vec<_> = entries
                    .filter_map(|e| e.ok())
                    .filter(|e| e.path().extension().map_or(false, |ext| ext == "webp"))
                    .collect();
                
                frame_paths.sort_by_key(|e| {
                    // Extract number from filename for proper numeric sorting
                    e.file_name()
                        .to_string_lossy()
                        .split('.')
                        .next()
                        .and_then(|s| s.parse::<u32>().ok())
                        .unwrap_or(0)
                });

                // Preallocate vector capacity
                self.movie_frames.reserve(frame_paths.len());

                // Load frames in batches to prevent stuttering
                for entry in frame_paths {
                    if let Some(frame_name) = entry.file_name().to_str() {
                        let frame_path = format!("/{}/{}", movie_path, frame_name);
                        
                        // First check if frame exists in cache
                        if let Some(cached_image) = self.movie_scenes_cache.get(&frame_path) {
                            self.movie_frames.push(cached_image.clone());
                        } else {
                            // If not in cache, load it and store in both places
                            match Image::from_path(ctx, &frame_path) {
                                Ok(image) => {
                                    self.movie_scenes_cache.insert(frame_path.clone(), image.clone());
                                    self.movie_frames.push(image);
                                },
                                Err(e) => println!("Failed to load frame {}: {}", frame_path, e)
                            }
                        }
                    }
                }
            },
            Err(e) => println!("Failed to read directory {}: {}", scene_dir, e)
        }

        self.movie_preloaded = true;
        Ok(())
    }

    fn update_movie(&mut self) -> GameResult {
        if self.movie_frames.is_empty() || self.movie_last_update.is_none() {
            return Ok(());
        }

        let now = std::time::Instant::now();
        let dt = now.duration_since(self.movie_last_update.unwrap()).as_secs_f32();
        self.movie_last_update = Some(now);

        // Use fixed timestep for smoother playback
        let timestep: f32 = 1.0 / self.movie_target_fps; // 60 FPS
        self.current_movie_frame += timestep * self.movie_target_fps * self.movie_playback_speed;
        
        while self.current_movie_frame >= self.movie_frames.len() as f32 {
            self.current_movie_frame -= self.movie_frames.len() as f32;
        }

        Ok(())
    }

    fn draw_movie(&mut self, ctx: &mut Context, canvas: &mut graphics::Canvas) -> GameResult {
        if self.movie_frames.is_empty() {
            return Ok(());
        }

        let frame_index = self.current_movie_frame.floor() as usize % self.movie_frames.len();
        let frame = &self.movie_frames[frame_index];

        // Cache window dimensions
        let window_size = ctx.gfx.window().inner_size();
        let window_width = window_size.width as f32;
        let window_height = window_size.height as f32;

        // Calculate scaling once
        let scale = {
            let image_width = frame.width() as f32;
            let image_height = frame.height() as f32;
            let scale_width = window_width / image_width;
            let scale_height = window_height / image_height;
            scale_width.min(scale_height)
        };

        // Calculate position once
        let x = (window_width - frame.width() as f32 * scale) / 2.0;
        let y = (window_height - frame.height() as f32 * scale) / 2.0;

        // Draw with minimal parameter construction
        canvas.draw(frame, DrawParam::default()
            .dest([x, y])
            .scale([scale, scale]));


        
        // Calculate viewport dimensions and offsets
        let (viewport_width, viewport_height, offset_x, offset_y) = 
        self.current_state.get_scaled_dimensions(window_width, window_height);
        let scale_x = viewport_width / BACKGROUND_WIDTH as f32;
        let scale_y = viewport_height / BACKGROUND_HEIGHT as f32;
        let dialogue_height = viewport_height * 0.23; // 25% of viewport height
        let dialogue_y = offset_y + viewport_height - dialogue_height;
        let text_font_size = viewport_height * 0.03; // 3% of viewport height


        if self.play_movie_dialogue.is_some() && self.play_movie_dialogue.as_ref().unwrap().text != "" {
            // Draw dialogue box
            canvas.draw(&self.dialogue_box, DrawParam::default()
            .scale([scale_x, scale_y])
            .dest([offset_x, offset_y])
            .color([1.0, 1.0, 1.0, 1.0 ]));



            // Calculate font sizes based on viewport height
            let name_font_size = viewport_height * 0.06; // 4% of viewport height
            let current_dialogue = self.play_movie_dialogue.as_ref().unwrap();
            // Get character color
            let character_color = self.player.character_stats.characters
                .get(&current_dialogue.name)
                .map(|c| {
                    graphics::Color::from_rgba(
                        (c.color[0]) as u8,
                        (c.color[1]) as u8,
                        (c.color[2]) as u8,
                        (c.color[3]) as u8
                    )
                })
                .unwrap_or_else(|| graphics::Color::WHITE);

            // Format name
            let mut displayed_name = current_dialogue.name.replace("mc_thoughts", &(self.player.name.clone() + " thinking"));
            displayed_name = displayed_name.replace("mc", &self.player.name);

            // Draw character name with stroke
            let name_text = graphics::Text::new(
                graphics::TextFragment::new(&displayed_name)
                    .scale(name_font_size)
                    .font("acme-regular")
            );
            
            // Draw black stroke for name (offset in 4 directions)
            // Scale stroke size with font size
            let stroke_size = name_font_size * 0.05;
            let stroke_offsets = [
                (stroke_size, 0.0),
                (-stroke_size, 0.0), 
                (0.0, stroke_size),
                (0.0, -stroke_size),
                (stroke_size, stroke_size),
                (-stroke_size, stroke_size),
                (stroke_size, -stroke_size), 
                (-stroke_size, -stroke_size)
            ];
            
            // Draw stroke with partial transparency for smoother look
            for (dx, dy) in stroke_offsets.iter() {
                canvas.draw(&name_text, DrawParam::default()
                    .dest([offset_x + 30.0 + dx, dialogue_y + 10.0 + dy])
                    .color(graphics::Color::new(0.0, 0.0, 0.0, 0.8)));
            }
            
            // Draw main name text
            canvas.draw(&name_text, DrawParam::default()
                .dest([offset_x + 30.0, dialogue_y + 10.0])
                .color(character_color));

            let display_text = &current_dialogue.text;
            let text = graphics::Text::new(graphics::TextFragment::new(display_text).scale(text_font_size));
            
            // Draw black stroke for dialogue text (smaller offset)
            let stroke_size = text_font_size * 0.05;
            let dialogue_stroke_offsets = [
                (stroke_size, 0.0),
                (-stroke_size, 0.0), 
                (0.0, stroke_size),
                (0.0, -stroke_size),
                (stroke_size, stroke_size),
                (-stroke_size, stroke_size),
                (stroke_size, -stroke_size), 
                (-stroke_size, -stroke_size)
            ];
            
            for (dx, dy) in dialogue_stroke_offsets.iter() {
                canvas.draw(&text, DrawParam::default()
                    .dest([offset_x + 30.0 + dx, dialogue_y + 70.0 + dy])
                    .color(graphics::Color::BLACK));
            }
            
            // Draw main dialogue text
            canvas.draw(&text, DrawParam::default()
                .dest([offset_x + 30.0, dialogue_y + 70.0]));
        }



        // Draw speed adjustment hint
        let hint_text = "Use ← → to adjust speed";
        let hint = graphics::Text::new(graphics::TextFragment::new(hint_text).scale(text_font_size * 0.6));
        
        // Position in bottom right of dialogue box, with fixed offset from edge
        let hint_x = offset_x + viewport_width - 280.0; // Fixed width offset
        let hint_y = dialogue_y + dialogue_height - 30.0;

        // Draw with subtle transparency
        canvas.draw(&hint, DrawParam::default()
            .dest([hint_x, hint_y])
            .color(graphics::Color::new(0.7, 0.7, 0.7, 0.7)));
        



            let button_spacing = 10.0;
            let total_button_width = self.buttons.len() as f32 * (100.0 + button_spacing) - button_spacing;
            let start_x = offset_x + (viewport_width - total_button_width) / 2.0;
            let button_y = offset_y + viewport_height - 40.0;
    
            for (i, button) in self.buttons.iter_mut().enumerate() {
                let button_x = start_x + i as f32 * (100.0 + button_spacing);
                button.rect.x = button_x;
                button.rect.y = button_y;
    
                let button_mesh = graphics::Mesh::new_rectangle(
                    ctx,
                    graphics::DrawMode::fill(),
                    button.rect,
                    graphics::Color::from_rgba(50, 50, 50, 200),
                )?;
                canvas.draw(&button_mesh, DrawParam::default());
    
                let text = graphics::Text::new(graphics::TextFragment::new(&button.text).scale(20.0));
                let text_dims = text.dimensions(ctx).unwrap();
                canvas.draw(&text, DrawParam::default()
                    .dest([
                        button_x + (button.rect.w - text_dims.w) / 2.0,
                        button_y + (button.rect.h - text_dims.h) / 2.0,
                    ]));
            }

            
        Ok(())
    }

}


impl EventHandler for MainState {
    fn update(&mut self, ctx: &mut Context) -> GameResult {
        // Skip all other processing if movie is playing
        if self.play_movie_dialogue.is_some() {
            if self.movie_frames.is_empty() && !self.movie_preloaded {
                if let Some(dialogue) = &self.play_movie_dialogue {
                    self.load_movie_frames(ctx, &dialogue.movie_scene.clone().unwrap())?;
                }
            }
            self.update_movie()?;
            return Ok(());
        } else {
            self.movie_frames.clear();
            self.movie_scenes_cache.clear();
            self.movie_scenes_queue.clear();
        }

        // Reset preload status when movie ends
        self.movie_preloaded = false;
        
        load_next_frame(&mut self.movie_scenes_queue, &mut self.movie_scenes_cache, ctx)?;

        // Update auto-save timer
        self.auto_save_timer += ctx.time.delta().as_secs_f32();
        if self.auto_save_timer >= 60.0 {  // 60 seconds = 1 minute
            save_player(&self.player);
            self.auto_save_timer = 0.0;  // Reset timer
        }

        // Check for state transition
        if let Some(next_state) = self.current_state.next_state() {
            self.transition_state(ctx, next_state, true)?;
        }
    
        // Update cooldown timer
        if self.time_click_cooldown > 0.0 {
            self.time_click_cooldown -= ctx.time.delta().as_secs_f32();
        }

        // Check for UI change requests
        if let Some(ui_change) = self.current_state.request_ui_change() {
            if let Some(in_phone) = ui_change.in_phone {
                self.in_phone = in_phone;
                if in_phone {
                    self.phone_message_notifications_alerts.clear();
                    self.phone_message_notifications_first_draw.clear();
                } else {
                    self.messages_y_offset = 0.0;
                }
            }
            if let Some(ui_change) = ui_change.small_phone_hover {
                self.small_phone_hover = ui_change;
            }

            // Reset hovering state before checking new hover
            self.hovering_button = false;
            self.hovering_button_type = None;
            // Only set hover if there's a button being hovered
            if let Some(phone_button_hover) = ui_change.phone_button_hover {
                self.hovering_button = true;
                self.hovering_button_type = Some(phone_button_hover);
            }
        
            if let Some(in_app) = ui_change.in_app {
                self.in_app = Some(in_app);
            } else {
                self.in_app = None;
                self.messages_y_offset = 0.0;
            }

            if let Some(back_button_click) = ui_change.back_button_click {
                if self.in_phone && self.in_app.is_some() && back_button_click {
                    if self.in_app.as_deref() == Some("calling") {
                        if self.calling_active_page > 0 {
                            self.calling_active_page -= 1;
                        }
                    }
                    if self.in_app.as_deref() == Some("messages") {
                        self.entered_messages_by_sender = None;
                        self.entered_messages_by_sender_name = None;
                        self.messages_y_offset = 0.0;
                    }
                }
            }
            if let Some(forward_button_click) = ui_change.forward_button_click {
                if self.in_phone && self.in_app.is_some() && forward_button_click {
                    if self.in_app.as_deref() == Some("calling") {
                        self.calling_active_page += 1;
                    }
                }
            }

            if let Some(offsets) = ui_change.offsets {
                self.offsets = offsets;
               
            }

            if let Some(sleep_time) = ui_change.sleep_time {
                if sleep_time {
                    self.time = 0;
                    self.player.day_of_the_week += 1;
                    println!("transitioning to world");
                    println!("player day of the week: {:?}", self.player.day_of_the_week);
                    println!("player time: {:?}", self.player.time);
                    self.transition_state(ctx, GameStateType::World, false)?;
                }
            }


            if let Some(updated_location_building) = ui_change.updated_location_building {
                let bg_path = if updated_location_building.2 < 3 { format!("/locations/{}/{}/default.webp",
                &updated_location_building.1.to_lowercase(),
                updated_location_building.0.to_lowercase()) } else {
                    format!("/locations/{}/{}/night.webp",
                    &updated_location_building.1.to_lowercase(),
                    &updated_location_building.0.to_lowercase()) 
                };

                
                let new_background = check_image_cache(&mut self.image_cache, ctx, &bg_path)?;
                self.background = new_background;
                self.player.time = updated_location_building.2;
                if updated_location_building.3 {
                    self.player.location = updated_location_building.0.clone();
                    self.player.building = updated_location_building.1.clone();
                }
            }


            if let Some(movie_scenes) = ui_change.movie_scenes {
                // Only add frames to queue if not already loaded
                for scene in movie_scenes {
                    let scene_dir = format!("resources/{}", scene);
                    
                    match fs::read_dir(&scene_dir) {
                        Ok(entries) => {
                            let mut frame_paths: Vec<_> = entries
                                .filter_map(|e| e.ok())
                                .filter(|e| e.path().extension().map_or(false, |ext| ext == "webp"))
                                .collect();
                            
                            frame_paths.sort_by_key(|e| {
                                // Extract number from filename for proper numeric sorting
                                e.file_name()
                                    .to_string_lossy()
                                    .split('.')
                                    .next()
                                    .and_then(|s| s.parse::<u32>().ok())
                                    .unwrap_or(0)
                            });

                            for entry in frame_paths {
                                if let Some(frame_name) = entry.file_name().to_str() {
                                    let frame_path = format!("/{}/{}", scene, frame_name);
                                    
                                    // Only add to queue if not already in cache
                                    if !self.movie_scenes_cache.contains_key(&frame_path) {
                                        self.movie_scenes_queue.push_back(frame_path);
                                    }
                                }
                            }
                        },
                        Err(e) => println!("Failed to read directory {}: {}", scene_dir, e)
                    }
                }
                println!("movie_scenes: {:?}", self.movie_scenes_queue);
            }

            if let Some(play_movie_dialogue) = ui_change.play_movie_dialogue {
                self.play_movie_dialogue = Some(play_movie_dialogue);
                println!("play_movie_dialogue: {:?}", self.play_movie_dialogue);
            }

            if let Some(updated_time) = ui_change.updated_time {
                self.player.time = updated_time;
                self.time = updated_time;
            }
        }

        if !self.in_phone || self.in_app.is_none() {
            self.entered_messages_by_sender = None;
            self.entered_messages_by_sender_name = None;
            self.calling_active_page = 0;
        }



        if !self.in_phone && !self.in_dialogue {
            // Check for new messages and add them to pending notifications
            if !self.player.phone_state.messages.messages.is_empty() {
                let mut senders_to_notify = Vec::new();
                
                // First pass: collect senders that need notifications
                for (sender, messages_by_sender) in &self.player.phone_state.messages.messages {
                    if !messages_by_sender.notified_last_message {
                        senders_to_notify.push(sender.clone());
                    }
                }
                
                // Second pass: update the notified status and add to pending
                for sender in senders_to_notify {
                    self.pending_notifications.push(sender.clone());
                    if let Some(messages_by_sender) = self.player.phone_state.messages.messages.get_mut(&sender) {
                        messages_by_sender.notified_last_message = true;
                    }
                }
            }

            // If there's no active notification and we have pending ones, show the next one
            if self.phone_message_notifications_alerts.is_empty() && !self.pending_notifications.is_empty() {
                let next_sender = self.pending_notifications.remove(0);
                self.phone_message_notifications_alerts.push_back((next_sender, 5000));
                self.phone_message_notifications_first_draw.push_back(true);
            }

            // Update notification timers
            if let Some((_, remaining_time)) = self.phone_message_notifications_alerts.front_mut() {
                if !self.phone_message_notifications_first_draw[0] {
                    *remaining_time = remaining_time.saturating_sub(ctx.time.delta().as_millis() as i16);
                    if *remaining_time <= 0 {
                        self.phone_message_notifications_alerts.pop_front();
                        self.phone_message_notifications_first_draw.pop_front();
                    }
                } else {
                    self.phone_message_notifications_first_draw[0] = false;
                }
            }
        }



        // set in_phone to true if phone_dev_mode is true
        if self.player.phone_dev_mode {
            self.in_phone = true;
        }
        if self.player.app_dev_mode.is_some() {
            self.in_phone = true;
            self.in_app = self.player.app_dev_mode.clone();
        }
        
        if self.image_caching_queue.len() > 0 {
            process_image_caching_queue(&mut self.image_caching_queue, &mut self.image_cache, ctx)?;
        }

        // simulate new location to cache images for new location
        if self.simulating_new_location {
            let mut simul_player = self.player.clone();
            let pre_location = get_location(&simul_player);
            if pre_location.exit_location.is_some() {   
                simul_player.location = pre_location.exit_location.clone().unwrap();
                if pre_location.exit_building.is_some() {
                    simul_player.building = pre_location.exit_building.clone().unwrap();
                }
                let location = get_location(&simul_player);
                queue_gateway_hover_images(&mut self.image_caching_queue, &simul_player.building, &location, &simul_player.time)?;
            }

            if pre_location.gateways.is_some() {
                for gateway in &pre_location.gateways.unwrap() {
                    simul_player.location = gateway.leading_to_location.clone();
                    simul_player.building = gateway.exit_building.clone();
                    let location = get_location(&simul_player);
                    queue_gateway_hover_images(&mut self.image_caching_queue, &simul_player.building, &location, &simul_player.time)?;
                }
            }
            self.simulating_new_location = false;
        }



        if self.in_app.is_some() && self.in_app.as_deref() == Some("save") {
            save_player(&self.player);
            self.saving_player = 1.0;
        }


        self.current_state.update(ctx)
    }

    fn draw(&mut self, ctx: &mut Context) -> GameResult {
        let mut canvas = graphics::Canvas::from_frame(ctx, None);
        
        // If we have an active movie, only draw the movie frames
        if self.play_movie_dialogue.is_some() && !self.movie_frames.is_empty() {
            self.draw_movie(ctx, &mut canvas)?;
            canvas.finish(ctx)?;
            return Ok(());
        }

        // Rest of draw logic only runs if no movie is playing
        // ... existing draw code ...

        // Draw shared elements first (background layer)
        self.draw_shared_elements(ctx, &mut canvas)?;
        
        // Draw state-specific elements on top
        self.current_state.draw(ctx, &mut canvas)?;

        self.draw_ui(ctx, &mut canvas)?;
        canvas.finish(ctx)?;
        Ok(())
    }

    fn key_down_event(&mut self, ctx: &mut Context, input: KeyInput, repeated: bool) -> GameResult {

        if self.play_movie_dialogue.is_some() {
            if input.keycode == Some(KeyCode::Left) {
                self.movie_playback_speed -= 0.1;
            }
            if input.keycode == Some(KeyCode::Right) {
                self.movie_playback_speed += 0.1;
            }
            if input.keycode == Some(KeyCode::Space) {
                self.play_movie_dialogue = None;
                self.movie_frames.clear();
                self.current_state.key_down_event(ctx, input, repeated)?;

                
            }
            return Ok(());
        }
        
        self.current_state.key_down_event(ctx, input, repeated)
    }

    fn mouse_button_down_event(
        &mut self,
        ctx: &mut Context,
        button: event::MouseButton,
        x: f32,
        y: f32,
    ) -> GameResult {
        // If movie is playing, only process clicks to advance/end movie
        if self.play_movie_dialogue.is_some() {
            if button == event::MouseButton::Left {
                // Optional: Add logic to advance or end movie on click
                self.play_movie_dialogue = None;
                self.movie_frames.clear();
                self.current_state.mouse_button_down_event(ctx, button, x, y)?;
            }
            return Ok(());
        }

        // ... existing mouse_button code ...
        self.current_state.mouse_button_down_event(ctx, button, x, y)
    }

    fn text_input_event(&mut self, ctx: &mut Context, character: char) -> GameResult {
        self.current_state.text_input_event(ctx, character)
    }

    fn mouse_motion_event(
        &mut self,
        ctx: &mut Context,
        x: f32,
        y: f32,
        dx: f32,
        dy: f32,
    ) -> GameResult {
        // Skip all mouse motion processing if movie is playing
        if self.play_movie_dialogue.is_some() {
            return Ok(());
        }

        // ... existing mouse_motion code ...
        let window_size = ctx.gfx.window().inner_size();
        let window_width = window_size.width as f32;
        let window_height = window_size.height as f32;
        let (viewport_width, viewport_height, offset_x, offset_y) = 
            self.current_state.get_scaled_dimensions(window_width, window_height);
        let mouse_pos = &ctx.mouse.position();

        // Use actual background dimensions instead of constants
        let scale_x = viewport_width / BACKGROUND_WIDTH;
        let scale_y = viewport_height / BACKGROUND_HEIGHT;
        let adjusted_mouse_x = (mouse_pos.x - offset_x) / scale_x;
        let adjusted_mouse_y = (mouse_pos.y - offset_y) / scale_y;



        if self.in_app.is_some() && self.in_app.as_deref() == Some("calling") {
            let (offset_x, offset_y) = get_phone_book_offsets_from_config();
            let pos = get_first_phonebook_area_from_config();
            
            // Reset hover state
            self.phone_book_hover = None;
            
            // Check each phone book image
            for phone_book_image in &self.phone_book_images {
                // Calculate position for this specific image
                let image_x = pos.x + (phone_book_image.col_x * offset_x);
                let image_y = pos.y + (phone_book_image.row_y * offset_y);
                
                if adjusted_mouse_x >= image_x 
                    && adjusted_mouse_x <= image_x + pos.width
                    && adjusted_mouse_y >= image_y 
                    && adjusted_mouse_y <= image_y + pos.height 
                {
                    self.phone_book_hover = Some(phone_book_image.name.clone());
                    break;
                }
            }
        }

        if self.in_app.is_some() && self.in_app.as_deref() == Some("messages") {

            // Handle scrolling
            if ctx.mouse.button_pressed(event::MouseButton::Left) {
                self.messages_y_offset += dy / scale_y;
            }
    
            // Reset hover state
            self.hovering_read_unread_message = None;
    
            if self.entered_messages_by_sender.is_none() {
                // Get message configuration
                let pos = get_read_unread_message_config();
        
                // Collect and sort messages by time (same logic as in draw)
                let mut recent_messages: Vec<(u32, &String, &MessagesBySender)> = Vec::new();
                for (sender, messages_by_sender) in &self.player.phone_state.messages.messages {
                    if let Some((time, _)) = messages_by_sender.messages
                        .iter()
                        .max_by_key(|(&time, _)| time) {
                        recent_messages.push((*time, sender, messages_by_sender));
                    }
                }
                recent_messages.sort_by(|a, b| b.0.cmp(&a.0));
        
                // Check each message area for hover
                for (i, (_time, sender, messages_by_sender)) in recent_messages.iter().enumerate() {
                    let y_offset = 250.0 * i as f32 + self.messages_y_offset;
                    
                    // Calculate message area position with current offset
                    let message_x = pos.x;
                    let message_y = pos.y + y_offset;
                    
                    // Calculate the visible area boundaries in scaled coordinates
                    let scaled_message_y = message_y * scale_y + offset_y;
                    let visible_top = offset_y + 140.0 * scale_y;
                    let visible_bottom = offset_y + viewport_height - 480.0 * scale_y;
                    
                    // Only process click if message is within the visible area
                    if scaled_message_y >= visible_top && scaled_message_y <= visible_bottom {
                        // Check if mouse is within message area
                        if adjusted_mouse_x >= message_x 
                            && adjusted_mouse_x <= message_x + pos.width
                            && adjusted_mouse_y >= message_y 
                            && adjusted_mouse_y <= message_y + pos.height {
                            self.hovering_read_unread_message = Some(i as u8);
                            if ctx.mouse.button_pressed(event::MouseButton::Left) {
                                self.entered_messages_by_sender = Some((*messages_by_sender).clone());
                                self.entered_messages_by_sender_name = Some((*sender).clone());
                                self.messages_y_offset = 0.0;
                                // Mark all messages as read for this sender
                                if let Some(messages_by_sender) = self.player.phone_state.messages.messages.get_mut(&sender.to_string()) {
                                    messages_by_sender.read = true;
                                }
                                
                            }
                            break;
                        }
                    }
                }
            }
        }


        // reset ui hovers
        self.ui_hovers.bag_hover = false;
        self.ui_hovers.settings_hover = false;
        self.ui_hovers.map_hover = false;
        self.ui_hovers.time_hover = false;
        
        // Check for ui button hovers
        if !self.in_dialogue {
            let pos = read_top_right_ui_config();
            if adjusted_mouse_x >= pos.bag_image.x 
                && adjusted_mouse_x <= pos.bag_image.x + pos.bag_image.width
                && adjusted_mouse_y >= pos.bag_image.y 
                && adjusted_mouse_y <= pos.bag_image.y + pos.bag_image.height {
                self.ui_hovers.bag_hover = true;
            }
            if adjusted_mouse_x >= pos.settings_image.x 
                && adjusted_mouse_x <= pos.settings_image.x + pos.settings_image.width
                && adjusted_mouse_y >= pos.settings_image.y 
                && adjusted_mouse_y <= pos.settings_image.y + pos.settings_image.height {
                self.ui_hovers.settings_hover = true;
            }
            if adjusted_mouse_x >= pos.map_image.x 
                && adjusted_mouse_x <= pos.map_image.x + pos.map_image.width
                && adjusted_mouse_y >= pos.map_image.y 
                && adjusted_mouse_y <= pos.map_image.y + pos.map_image.height {
                self.ui_hovers.map_hover = true;
            }
            if adjusted_mouse_x >= pos.time_image.x 
                && adjusted_mouse_x <= pos.time_image.x + pos.time_image.width
                && adjusted_mouse_y >= pos.time_image.y 
                && adjusted_mouse_y <= pos.time_image.y + pos.time_image.height {
                self.ui_hovers.time_hover = true;
            }
        }

        if ctx.mouse.button_pressed(event::MouseButton::Left) && !self.in_dialogue  {
            if self.player.building == "world" && self.ui_hovers.time_hover == true {
                // Only process click if cooldown has expired
                if self.time_click_cooldown <= 0.0 && self.player.time < 3 {
                    self.player.time += 1;
                    self.time += 1;
                    if self.time == 3 {
                        self.transition_state(ctx, GameStateType::World, false)?;
                    }
                    self.time_click_cooldown = 0.5; // Set cooldown to 500ms
                }
            }
            if self.player.building != "world" && self.ui_hovers.map_hover == true && self.player.exit_lock == false {
                // Only process click if cooldown has expired
                if self.time_click_cooldown <= 0.0 {
                    self.player.building = "world".to_string();
                    self.player.location = "city".to_string();
                    self.transition_state(ctx, GameStateType::World, false)?;
                    self.time_click_cooldown = 0.5; // Set cooldown to 500ms
                }
            }
        }

        


        // let y_offset = 220.0 * i as f32 + self.messages_y_offset;

        // // draw message background
        // canvas.draw(
        //     bg_image,
        //     DrawParam::default()
        //         .scale([scale_x, scale_y])
        //         .dest([offset_x, offset_y + y_offset * scale_y])
        // );
        

        Ok(())
    }



}

pub fn main() -> GameResult {


    
    let args: Vec<String> = std::env::args().collect();
    let dev_mode = args.contains(&"--dev".to_string());
    let phone_dev_mode = args.contains(&"--phone".to_string());
    let app_dev_mode = args.iter()
        .position(|arg| arg == "--app")
        .and_then(|i| args.get(i + 1))
        .map(|s| s.to_string());
    let dialogue_dev_mode = args.contains(&"--dialogue".to_string());

    let mut player = player::read_player(None);
    player.dialogue_dev_mode = dialogue_dev_mode;

    player.dev_mode = dev_mode;  // Set the dev_mode flag
    player.app_dev_mode = app_dev_mode;

    player.phone_dev_mode = phone_dev_mode;
    if player.app_dev_mode.is_some(){
        player.phone_dev_mode = true;
    }
    let game = 1;
    if game == 1 {
        play(player)
    } else {
        Ok(())
    }
}



pub fn play(player: Player) -> GameResult {
    let cb = ggez::ContextBuilder::new("visual_novel", "you")
        .add_resource_path("./resources")
        .window_setup(ggez::conf::WindowSetup::default().title("Visual Novel"))
        .window_mode(ggez::conf::WindowMode::default()
            .dimensions(1920.0, 1080.0)
            .resizable(true)
            .min_dimensions(854.0, 480.0)
            .fullscreen_type(ggez::conf::FullscreenType::Windowed)
            .resize_on_scale_factor_change(true)
            .maximized(false));
    

    let (mut ctx, event_loop) = cb.build()?;

    let state = MainState::new(&mut ctx, player)?;
    event::run(ctx, event_loop, state)
}


fn add_path_to_queue(image_caching_queue: &mut VecDeque<String>, path: &str) {
    if !image_caching_queue.contains(&path.to_string())  {
        image_caching_queue.push_back(path.to_string());
    }
}

fn process_image_caching_queue(image_caching_queue: &mut VecDeque<String>, image_cache: &mut HashMap<String, Image>, ctx: &mut Context) -> GameResult<()> {
    if let Some(path) = image_caching_queue.pop_front() {
        check_image_cache(image_cache, ctx, &path)?;
    }
    Ok(())
}


// check if image is in cache, if not, add it
fn check_image_cache(image_cache: &mut HashMap<String, Image>, ctx: &mut Context, path: &str) -> GameResult<Image> {
    if !image_cache.contains_key(path) {
        let image = Image::from_path(ctx, path)?;
        image_cache.insert(path.to_string(), image);
    }
    Ok(image_cache.get(path).unwrap().clone())
}



fn get_gateway_hover_images(image_cache: &mut HashMap<String, Image>, ctx: &mut Context, building: &str, location: &Location, time: &u8) -> GameResult<Vec<(Image, bool)>> {
    let gateway_hover_images = if let Some(gateways) = &location.gateways {
        let mut images = Vec::new();
        for gateway in gateways {
            let hover_path = if *time < 3 { format!("/locations/{}/{}/gateways/{}.webp", 
                &building.to_lowercase(), 
                &location.name.to_lowercase(), 
                &gateway.leading_to_location) } else { format!("/locations/{}/{}/night_gateways/{}.webp", 
                &building.to_lowercase(), 
                &location.name.to_lowercase(), 
                &gateway.leading_to_location) };
            let image = check_image_cache(image_cache, ctx, &hover_path)?;  // Remove & from image_cache
            println!("added image to cache: {:?}", hover_path);
            images.push((image, false));
        }
        images
    } else {
        Vec::new()
    };
    Ok(gateway_hover_images)
}


fn queue_gateway_hover_images(image_caching_queue: &mut VecDeque<String>, building: &str, location: &Location, time: &u8) -> GameResult<()> {
    if let Some(gateways) = &location.gateways {
        for gateway in gateways {
            let hover_path = if *time < 3 { format!("/locations/{}/{}/gateways/{}.webp", 
                &building.to_lowercase(), 
                &location.name.to_lowercase(), 
                &gateway.leading_to_location) } else { format!("/locations/{}/{}/night_gateways/{}.webp", 
                &building.to_lowercase(), 
                &location.name.to_lowercase(), 
                &gateway.leading_to_location) };
            add_path_to_queue(image_caching_queue, &hover_path);
        }
    }

    Ok(())
}


fn load_next_frame(movie_scenes_queue: &mut VecDeque<String>, movie_scenes_cache: &mut HashMap<String, Image>, ctx: &mut Context) -> GameResult<bool> {
    // Return false if queue is empty
    if movie_scenes_queue.is_empty() {
        return Ok(false);
    }

    // Get next frame path from queue
    if let Some(frame_path) = movie_scenes_queue.pop_front() {
        // Only load if not already in cache
        println!("loading frame in preloading: {:?}", frame_path);
        if !movie_scenes_cache.contains_key(&frame_path) {
            match Image::from_path(ctx, &frame_path) {
                Ok(image) => {
                    movie_scenes_cache.insert(frame_path, image);
                    Ok(true)
                },
                Err(e) => {
                    println!("Failed to load frame {}: {}", frame_path, e);
                    Ok(false)
                }
            }
        } else {
            Ok(false)
        }
    } else {
        Ok(false)
    }
}




