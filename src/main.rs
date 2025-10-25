use ffmpeg_next::time::current;
use ggez::context::Has;
use ggez::input::mouse;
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
use std::{fs, option};
use std::io::{Read, Write};
use std::process::Command;
use std::thread;
use std::sync::{Arc, Mutex};
use std::collections::VecDeque;
use std::any::Any; 

use rand::seq::SliceRandom;
use rand::thread_rng;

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
mod homepage;
mod movie;

use constants::{BACKGROUND_WIDTH, BACKGROUND_HEIGHT};
use player::{save_player, Player};
use world::WorldState;
use dialogue::{DialogueState, Dialogue, Button, ButtonAction, replace_text_placeholders, replace_displayed_name};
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
use crate::phone_apps::messages::{receive_message, send_message, Message, Messages, MessagesBySender, send_message_message, PhoneMessagesState, RectDetect, choose_response};
use crate::quests::{check_active_quest};
use crate::helper::format_number;
use crate::progress::AllCharacterStats;
use crate::homepage::{HOME_PAGE_BUTTON_IMAGE_PATH, HOME_PAGE_IMAGE_PATH, HomePageState};
use crate::movie::{DecodedVideo, start_decoding_video_threaded, update_frame, start_movie, create_video_decoder, VideoDecoderManager, reset_movie};

const STATS_FONT: &str = "MeowScript";
const DEFAULT_STAT_TEXT_COLOR: graphics::Color = graphics::Color::new(0.0, 0.0, 0.0, 1.0);

#[derive(Clone)]
enum GameStateType {
    Dialogue,
    World,
    HomePageState
}


trait GameState: ScaledDrawing {
    fn update(&mut self, ctx: &mut Context) -> GameResult;
    fn draw(&mut self, ctx: &mut Context, canvas: &mut graphics::Canvas, image_cache: &mut HashMap<String, Image>) -> GameResult;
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

    fn mouse_motion_event(
        &mut self,
        ctx: &mut Context,
        x: f32,
        y: f32,
        dx: f32,
        dy: f32,
    ) -> GameResult {
        Ok(())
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
    pub updated_location_building: Option<(String, String, u8)>,
    pub movie_scenes_to_cache: Option<Vec<MoviePlaying>>,
    pub play_movie_from_cache: Option<usize>,
    pub stop_playing_movie: bool,
    pub updated_time: Option<u8>,
    pub dirty: bool,
}


#[derive(Clone)]
pub struct MoviePlaying{
    pub movie_paths: Vec<String>,
    pub movie_index: usize,
    pub double_loop_movie: bool,
    pub fading_into_movie: Option<usize>,
    pub fading_alpha: f32,
}

pub struct MoviePlayingState {
    pub movie_playback_speed: f32,
    pub playing_movie: bool,
    pub current_movie: Option<MoviePlaying>,
    pub movies: HashMap<String, DecodedVideo>,
    pub home_page_screen_movies: Vec<String>,
    pub cached_movies: Vec<MoviePlaying>,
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
impl ScaledDrawing for HomePageState {}



struct MainState {
    current_state: Box<dyn GameState>,
    player: Player,
    in_dialogue: bool,
    dialogue_box: Image,
    background: String,
    character_images: HashMap<String, Image>,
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
    phone_book_images_cache: HashMap<String, Image>,
    phone_book_images_cache_hover: HashMap<String, Image>,
    phone_book_hover: Option<String>,
    selected_phone_book_character: Option<String>,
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
    phone_messages_state: PhoneMessagesState,
    ui_images: UIimages,
    ui_hovers: UIhovers,
    time: u8,
    time_click_cooldown: f32, 
    image_cache: HashMap<String, Image>,
    image_caching_queue: VecDeque<String>,
    simulating_new_location: bool,
    auto_save_timer: f32,
    saving_player_alpha: f32,
    offsets: (f32, f32),
    background_width: f32,
    background_height: f32,
    buttons: Vec<Button>,
    progress_quest_selected: Option<String>,
    progress_quest_hover: Option<String>,
    progress_quests_selected_hover: Option<i32>,
    progress_single_quest_selected: Option<i32>,
    calling_stats_image: Image,
    movie_playing_state: MoviePlayingState,
    dirty: bool,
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
    image: String,
    hover_image: String,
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
    fn new(ctx: &mut Context, player: Player, skip_gateways: bool) -> GameResult<MainState> {

        let home_page_videos_count = 5;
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

        check_image_cache(&mut image_cache, ctx, HOME_PAGE_BUTTON_IMAGE_PATH)?;
        check_image_cache(&mut image_cache, ctx, HOME_PAGE_IMAGE_PATH)?;


        // get gateway images in /locations/world/city/gateways
        // let gateway_images = ctx.fs.read_dir("/locations/world/city/gateways")?;
        // for image in gateway_images {
        //     if let Some(file_name) = image.file_name() {
        //         let file_name = file_name.to_string_lossy();
        //         if file_name.ends_with(".webp") && !skip_gateways{
        //             check_image_cache(&mut image_cache, ctx, &format!("/locations/world/city/gateways/{}", file_name))?;
        //             println!("loaded gateway images, {:?}", file_name);

        //     }
        //     }
        // }
       
        // let night_gateway_images = ctx.fs.read_dir("/locations/world/city/night_gateways")?;
        // for image in night_gateway_images {
        //     if let Some(file_name) = image.file_name() {
        //         let file_name = file_name.to_string_lossy();
        //         if file_name.ends_with(".webp") && !skip_gateways {
        //             check_image_cache(&mut image_cache, ctx, &format!("/locations/world/city/night_gateways/{}", file_name))?;
        //     }
        //     }
        // }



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


            let bg_path = if player.time < 3 || player.day_background_overrides.contains(&player.building.to_string()) { format!("/locations/{}/{}/default.webp",
                &player.building.to_lowercase(),
                location.name.to_lowercase()) } else {
                    format!("/locations/{}/{}/night.webp",
                &player.building.to_lowercase(),
                location.name.to_lowercase())
                };
            let background = Image::from_path(ctx, &bg_path)?;
    

        let mut character_images = HashMap::new();

        if let Some(characters) = &location.characters {
            for character in characters {
                let character_path = if player.time < 3 || player.day_background_overrides.contains(&player.building.to_string()) { format!("/locations/{}/{}/{}.webp", 
                    &player.building.to_lowercase(), 
                    location.name.to_lowercase(), 
                    character.name.to_lowercase()) } else {
                        format!("/locations/{}/{}/{}_night.webp", 
                    &player.building.to_lowercase(), 
                    location.name.to_lowercase(), 
                    character.name.to_lowercase()) 
                    };


                character_images.insert(character.name.clone(), Image::from_path(ctx, &character_path)?);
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
        
        let mut phone_book_images_cache = HashMap::new();
        let mut phone_book_images_cache_hover = HashMap::new();
        for (i, (name, character)) in player.character_stats.characters.iter()
        .filter(|(_, character)| character.phone_number)
        .enumerate() {            
            let image_path = format!("/phone_ui/calling/icons/{}.webp", name.to_lowercase());
            let image = Image::from_path(ctx, image_path.clone())?;
            phone_book_images_cache.insert(name.clone(), image);
            

            let hover_image_path = format!("/phone_ui/calling/icons/{}_hover.webp", name.to_lowercase());
            let hover_image = Image::from_path(ctx, hover_image_path.clone())?;
            phone_book_images_cache_hover.insert(name.clone(), hover_image);
            // Calculate row and column within the current page
            let row = (i % 6) / 2;
            let col = (i % 6) % 2;
            
            // Calculate page number
            page = i / 6;
            
            let col_x = col as f32;
            let row_y = row as f32;
                        
            phone_book_images.push(PhoneBookImage {
                image: image_path,
                hover_image: hover_image_path,
                name: name.clone(),
                col_x,
                row_y,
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
                    if name_str != ".DS_Store" {
                        let image = Image::from_path(ctx, format!("{}/{}.webp", extra_small_icons_path, name_str))?;
                        extra_small_icons.insert(name_str.to_lowercase(), image);
                    }
                }
            }
        }

        let calling_stats_image = Image::from_path(ctx, "/phone_ui/calling/stats.png")?;


        // load read and unread message background images
        let read_message_image_bg = Image::from_path(ctx, "/phone_ui/messages/read_message.png")?;
        let unread_message_image_bg = Image::from_path(ctx, "/phone_ui/messages/unread_message.png")?;
        let read_message_image_bg_hover = Image::from_path(ctx, "/phone_ui/messages/read_message_hover.png")?;
        let unread_message_image_bg_hover = Image::from_path(ctx, "/phone_ui/messages/unread_message_hover.png")?;


        // music
        let mut background_music = audio::Source::new(ctx, "/sounds/background.mp3")?;
        background_music.set_repeat(true);  // Set music to loop
        background_music.play(ctx)?;  // Play music
        background_music.set_volume(0.5);
        
        let time = player.time;

      //  let gateway_hover_images = get_gateway_hover_images(&mut image_cache, ctx, &player.building, &location, if player.day_background_overrides.contains(&player.building.to_string()) { &0 } else { &time })?;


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



        let mut movies = HashMap::new();
        let mut home_page_screen_movies = Vec::new();


        let homepage_videos_path = "/movies/homepage";
        // Load all extra small icon images from the directory
        let homepage_videos_path_entries = ctx.fs.read_dir(homepage_videos_path)?;
        let mut home_page_videos = Vec::new();


        for entry in homepage_videos_path_entries {
            if entry.to_string_lossy().ends_with(".mp4") {
                continue;
            }
            if let Some(name) = entry.file_stem() {
                if let Some(name_str) = name.to_str() {
                    if name_str != ".DS_Store" {
                        home_page_videos.push(name_str.to_string());
                    }
                }
            }
        }


       // let mut home_page_videos = vec!["stella", "susie", "livia", "sophia", "mina", "mina1", "grandma_trudy", "grandma_trudy1", "rose", "jackie", "elanor"];
        home_page_videos.shuffle(&mut thread_rng());
        home_page_videos.truncate(home_page_videos_count); // Select 5 random videos



        for video_name in home_page_videos {
            let path = format!("/movies/homepage/{}.webm", video_name);
            let video_decoder = create_video_decoder();

            movies.insert(path.clone(), start_decoding_video_threaded(&path, video_decoder, false));
            home_page_screen_movies.push(path);

        }

        let movie_playing: MoviePlaying = MoviePlaying {
            movie_paths: home_page_screen_movies.clone(),
            movie_index: 0,
            double_loop_movie: false,
            fading_into_movie: None,
            fading_alpha: 0.0,
        };

        Ok(MainState {
            current_state: Box::new(HomePageState::new(ctx, player.dev_mode)?),
            // current_state: if player.in_dialogue {
            //     Box::new(DialogueState::new(ctx, player.clone(), dialogue_box.clone())?)
            //  } else { 
            //     Box::new(WorldState::new(ctx, player.clone(), gateway_hover_images, offsets, background_width, background_height)?)
            //  },
            player,
            dialogue_box,
            in_dialogue,
            background: bg_path,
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
            phone_book_images_cache,
            phone_book_images_cache_hover,
            selected_phone_book_character: None,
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
            phone_messages_state: PhoneMessagesState {
                hovering_read_unread_message: None,
                messages_y_offset: 0.0,
                entered_messages_by_sender: None,
                entered_messages_by_sender_name: None,
                messages_images: None,
                optional_responses: None,
                optional_responses_detect: None,
                optional_response_hover: None,
            },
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
            saving_player_alpha: 0.0,
            offsets,
            background_width,
            background_height,
            buttons,
            progress_quest_selected: None,
            progress_quest_hover: None,
            progress_quests_selected_hover: None,
            progress_single_quest_selected: None,
            calling_stats_image,
            movie_playing_state: MoviePlayingState {
                movie_playback_speed: 1.0,
                playing_movie: true,
                current_movie: Some(movie_playing),
                movies,
                home_page_screen_movies,
                cached_movies: Vec::new(),
            },
            dirty: true,
        })
    
  
        
    }

    fn transition_state(&mut self, ctx: &mut Context, mut state_type: GameStateType, update_player: bool) -> GameResult {
        // Get updated player state

        self.movie_playing_state.current_movie = None;
        self.movie_playing_state.playing_movie = false;
        self.movie_playing_state.movies.clear();
        self.movie_playing_state.movie_playback_speed = 1.0;
        self.movie_playing_state.cached_movies.clear();
        



        if self.current_state.as_any().downcast_ref::<dialogue::DialogueState>().is_some() {
            self.time += 1;
            if self.time > 3 {
                self.time = 0;
            }
        }
        
        let mut previous_state_player = if update_player { self.current_state.get_player() } else { self.player.clone() };
       // location changes are handled in the world state or dialogue state

       if previous_state_player.character_stats.characters.iter()
       .filter(|(name, character)| 
           character.phone_number && 
           !self.phone_book_images.iter().any(|pbi| pbi.name.to_lowercase() == name.to_lowercase())
       )
       .count() > 0 {
        check_phone_book_images(&mut self.phone_book_images, &previous_state_player.character_stats, ctx, &mut self.phone_book_images_cache, &mut self.phone_book_images_cache_hover);
       }

       previous_state_player.phone_state = self.player.phone_state.clone();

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
        let gateway_hover_images = get_gateway_hover_images(&mut self.image_cache, ctx, &self.player.building, &location, if self.player.day_background_overrides.contains(&self.player.building.to_string()) { &0 } else { &self.player.time })?;
        // Update background and hover images when transitioning to World state
        if matches!(state_type, GameStateType::World) {


            println!("location characters: {:?}", location.characters);
            let mut character_images = HashMap::new();
            if let Some(characters) = &location.characters {
                for character in characters {
                    let character_path = if self.player.time < 3 || self.player.day_background_overrides.contains(&self.player.building.to_string()) { format!("/locations/{}/{}/{}.webp", 
                        &self.player.building.to_lowercase(), 
                        location.name.to_lowercase(), 
                        character.name.to_lowercase()) } else {
                            format!("/locations/{}/{}/{}_night.webp", 
                        &self.player.building.to_lowercase(), 
                        location.name.to_lowercase(), 
                        character.name.to_lowercase()) 
                        };
    

    
                    character_images.insert(character.name.clone(), Image::from_path(ctx, &character_path)?);
                }
            }

            println!("character images: {:?}", character_images);
            let mut bg_path;
            let new_background = if matches!(state_type, GameStateType::Dialogue) {
                bg_path = if self.player.time < 3 || self.player.day_background_overrides.contains(&self.player.building.to_string()) { format!("/locations/{}/{}/default.webp",
                    &self.player.building.to_lowercase(),
                    location.name.to_lowercase()) } else {
                        format!("/locations/{}/{}/night.webp",
                        &self.player.building.to_lowercase(),
                        location.name.to_lowercase()) 
                    };
                
                    check_image_cache(&mut self.image_cache, ctx, &bg_path)
                
            } else {
                bg_path = if self.player.time < 3 || self.player.day_background_overrides.contains(&self.player.building.to_string()) { format!("/locations/{}/{}/default.webp",
                    &self.player.building.to_lowercase(),
                    location.name.to_lowercase()) } else {
                        format!("/locations/{}/{}/night.webp",
                        &self.player.building.to_lowercase(),
                        location.name.to_lowercase()) 
                    };
                
                    check_image_cache(&mut self.image_cache, ctx, &bg_path)
                
            };
    
            // Update the MainState images
            self.background = bg_path;
            self.character_images = character_images;

            new_background_width = new_background.as_ref().unwrap().width() as f32;
            new_background_height = new_background.as_ref().unwrap().height() as f32;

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
            GameStateType::HomePageState => Box::new(HomePageState::new(ctx, self.player.dev_mode)?),
        };
        
        self.simulating_new_location = true;

        self.dirty = true;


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


        let background_image = check_image_cache(&mut self.image_cache, ctx, &self.background);

        let background_width = background_image.as_ref().unwrap().width() as f32;
        let background_height = background_image.as_ref().unwrap().height() as f32;

        // Calculate scaling factors
        let scale_x = viewport_width / background_width as f32;
        let scale_y = viewport_height / background_height as f32;

        if self.player.building != "world" {
            self.offsets = (0.0, 0.0);
        }
        // Draw background
        canvas.draw(*background_image.as_ref().unwrap(), DrawParam::default()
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
                    canvas.draw(*background_image.as_ref().unwrap(), DrawParam::default()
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
        if world_state.is_hovering.is_some() {
            if let Some(character_name) = world_state.is_hovering.as_ref() {
                if let Some(character_image) = self.character_images.get(character_name) {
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
        }
    
        // Draw all character images
        for (character_name, character_image) in &self.character_images {
            let is_hovered = world_state.is_hovering.is_some() && &character_name == &world_state.is_hovering.as_ref().unwrap();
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


                if self.selected_phone_book_character.is_some() {

                    let character = self.selected_phone_book_character.clone().unwrap();


                    canvas.draw(
                        &self.phone_book_images_cache[&character],
                        DrawParam::default()
                            .scale([scale_x * 1.97, scale_y * 2.0])
                            .dest([offset_x - 1500.0 * scale_x, offset_y - 180.0 * scale_y])
                    );

                    canvas.draw(&self.calling_stats_image, DrawParam::default()
                    .scale([scale_x * 1.97, scale_y * 2.0])
                    .dest([offset_x - 1500.0 * scale_x, offset_y - 180.0 * scale_y])
                    );
                    
                    let character_stats = self.player.character_stats.characters.get(&character).unwrap();
             
                    let love_text = graphics::Text::new(graphics::TextFragment::new(&format!("{} %", character_stats.change_stats.love)).scale(124.0 * scale_x).font(STATS_FONT));
                    canvas.draw(&love_text, DrawParam::default().color(if character_stats.change_stats.love <= 10 { graphics::Color::RED } else if character_stats.change_stats.love >= 90 { graphics::Color::GREEN } else { graphics::Color::WHITE }).dest([offset_x + 1740.0 * scale_x, offset_y + 1310.0 * scale_y]));

                    let submissive_text = graphics::Text::new(graphics::TextFragment::new(&format!("{} %", character_stats.change_stats.submissiveness)).scale(124.0 * scale_x).font(STATS_FONT));
                    canvas.draw(&submissive_text, DrawParam::default().color(if character_stats.change_stats.submissiveness <= 10 { graphics::Color::RED } else if character_stats.change_stats.submissiveness >= 90 { graphics::Color::GREEN } else { graphics::Color::WHITE }).dest([offset_x + 1740.0 * scale_x, offset_y + 1430.0 * scale_y]));

                    let lust_text = graphics::Text::new(graphics::TextFragment::new(&format!("{} %", character_stats.change_stats.lust)).scale(124.0 * scale_x).font(STATS_FONT));
                    canvas.draw(&lust_text, DrawParam::default().color(if character_stats.change_stats.lust <= 10 { graphics::Color::RED } else if character_stats.change_stats.lust >= 90 { graphics::Color::GREEN } else { graphics::Color::WHITE }).dest([offset_x + 2140.0 * scale_x, offset_y + 1310.0 * scale_y]));

                    let energy_text = graphics::Text::new(graphics::TextFragment::new(&format!("{} %", character_stats.change_stats.energy)).scale(124.0 * scale_x).font(STATS_FONT));
                    canvas.draw(&energy_text, DrawParam::default().color(if character_stats.change_stats.energy <= 10 { graphics::Color::RED } else if character_stats.change_stats.energy >= 90 { graphics::Color::GREEN } else { graphics::Color::WHITE }).dest([offset_x + 2140.0 * scale_x, offset_y + 1430.0 * scale_y]));

                    if character_stats.working.is_some() {
                        let working_text = graphics::Text::new(graphics::TextFragment::new(&format!("{}", character_stats.working.as_ref().unwrap())).scale(100.0 * scale_x).font("HostGroteskBoldRegular"));
                        canvas.draw(&working_text, DrawParam::default().color(graphics::Color::WHITE).dest([offset_x + 1735.0 * scale_x, offset_y + 1655.0 * scale_y]));
                    } else {
                        let working_text = graphics::Text::new(graphics::TextFragment::new("Not set to work").scale(100.0 * scale_x).font("HostGroteskBoldRegular"));
                        canvas.draw(&working_text, DrawParam::default().color(graphics::Color::WHITE).dest([offset_x + 1735.0 * scale_x, offset_y + 1655.0 * scale_y]));
                    }

                } else {
                    let (phone_book_offset_x, phone_book_offset_y) = get_phone_book_offsets_from_config();
                    for phone_book_image in &self.phone_book_images {
                        if phone_book_image.page == self.calling_active_page {
                            let scaled_offset_x = phone_book_image.col_x * phone_book_offset_x * scale_x;
                            let scaled_offset_y = phone_book_image.row_y * phone_book_offset_y * scale_y;

                            

                            canvas.draw(
                                &self.phone_book_images_cache[&phone_book_image.name],
                                DrawParam::default()
                                    .scale([scale_x, scale_y])
                                    .dest([offset_x + scaled_offset_x, offset_y + scaled_offset_y]),
                            );

                            // Draw hover image if applicable
                            if Some(&phone_book_image.name) == self.phone_book_hover.as_ref() {
                                canvas.draw(
                                    &self.phone_book_images_cache_hover[&phone_book_image.name],
                                    DrawParam::default()
                                        .scale([scale_x, scale_y])
                                        .dest([offset_x + scaled_offset_x, offset_y + scaled_offset_y]),
                                );
                            }

                            // Calculate dimensions for the name rectangle
                            let label_width = 360.0 * scale_x;
                            let label_height = 80.0 * scale_y;
                            
                            let name_rect = graphics::Mesh::new_rounded_rectangle(
                                ctx,
                                graphics::DrawMode::Fill(graphics::FillOptions::DEFAULT),
                                graphics::Rect::new(
                                    offset_x + scaled_offset_x + 1600.0 * scale_x,
                                    offset_y + scaled_offset_y + 600.0 * scale_y, // Position just below the image
                                    label_width,
                                    label_height
                                ),
                                5.0, // rounded corner radius
                                graphics::Color::new(0.3, 0.5, 0.9, 0.8), // Blue with transparency
                            )?;
                            canvas.draw(&name_rect, DrawParam::default());
                            
                            // Add stroke around the rectangle
                            let name_rect_stroke = graphics::Mesh::new_rounded_rectangle(
                                ctx,
                                graphics::DrawMode::Stroke(graphics::StrokeOptions::default().with_line_width(2.0)),
                                graphics::Rect::new(
                                    offset_x + scaled_offset_x + 1600.0 * scale_x,
                                    offset_y + scaled_offset_y + 600.0 * scale_y,
                                    label_width,
                                    label_height
                                ),
                                5.0, // rounded corner radius
                                graphics::Color::new(0.2, 0.2, 0.2, 1.0), // Dark stroke
                            )?;
                            canvas.draw(&name_rect_stroke, DrawParam::default());
                            
                            // Draw the contact name inside the rectangle
                            let contact_name = graphics::Text::new(
                                graphics::TextFragment::new(&phone_book_image.name)
                                    .scale(64.0 * scale_x)
                                    .font("HostGroteskBoldRegular")
                            );
                            
                            // Get text dimensions to center it in the rect
                            let text_dims = contact_name.dimensions(ctx).unwrap_or(graphics::Rect::new(0.0, 0.0, 0.0, 0.0));
                            
                            canvas.draw(
                                &contact_name,
                                DrawParam::default()
                                    .color(graphics::Color::WHITE)
                                    .dest([
                                        offset_x + scaled_offset_x + 1600.0 * scale_x + (label_width - text_dims.w) / 2.0,
                                        offset_y + scaled_offset_y + 600.0 * scale_y + (label_height - text_dims.h) / 2.0
                                    ])
                            );




                        }
                    }
                }
            }

            if in_app == "messages" {



                // load messages images
                if self.phone_messages_state.messages_images.is_none() {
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
                        for message in &messages_by_sender.messages {
                            if let Some(image_path) = &message.image {
                                load_image_if_needed(&message.sender.to_lowercase(), image_path)?;
                            }
                        }
                        
                    }
                    
                    self.phone_messages_state.messages_images = Some(images);

                }





                if self.phone_messages_state.entered_messages_by_sender.is_none() {

                    // Start masked drawing
                    let _ = canvas.set_scissor_rect(graphics::Rect::new(
                        0.0,
                        offset_y + 140.0 * scale_y,  // Top boundary
                        window_width,
                        viewport_height - 510.0 * scale_y  // Height (adjusted for top and bottom margins)
                    ));
                
                    // Collect and sort messages by time
                    let mut recent_messages: Vec<(u32, &String, &Message, bool)> = Vec::new();

                    for (sender, messages_by_sender) in &self.player.phone_state.messages.messages {
                        let last_message: &Message = messages_by_sender.messages.last().unwrap();
                        recent_messages.push((last_message.timestamp, sender, &last_message, messages_by_sender.read));
                    }                
                    
                    // Sort by time (most recent first)
                    recent_messages.sort_by(|a, b| b.0.cmp(&a.0));
                    
                    // Display messages
                    for (i, (_time, sender, message, is_read)) in recent_messages.iter().enumerate() {
                        // Calculate vertical offset for each message (adjust 150.0 to change spacing)
                        let y_offset = 250.0 * i as f32 + self.phone_messages_state.messages_y_offset;
                        
                        // Draw message background based on read status
                        let bg_image = if *is_read {
                            if self.phone_messages_state.hovering_read_unread_message.is_some() && i as u8 == self.phone_messages_state.hovering_read_unread_message.unwrap() {
                                &self.read_message_image_bg_hover
                            } else {
                                &self.read_message_image_bg
                            }
                        } else {
                            if self.phone_messages_state.hovering_read_unread_message.is_some() && i as u8 == self.phone_messages_state.hovering_read_unread_message.unwrap() {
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



                        let title = replace_text_placeholders(&message.message, &self.player);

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
                        let icon = self.extra_small_icons.get(&sender.to_lowercase())
                            .expect("Icon should exist in extra_small_icons");
                        
                        canvas.draw(icon, DrawParam::default()
                        .dest([offset_x + 1574.0 * scale_x, offset_y + (393.0 + y_offset) * scale_y])
                        .scale([scale_x * 0.46, scale_y * 0.46])
                        .color([1.0, 1.0, 1.0, 1.0]));


                    }
                
                } else {
                // draw this message exchange
                if let Some(messages_by_sender) = &self.phone_messages_state.entered_messages_by_sender {
                    // Combine and sort all messages
                    let mut all_messages: Vec<(&Message, bool)> = Vec::new();
                    
                    // Add received messages (is_sent_by_mc = false)
                    for message in &messages_by_sender.messages {
                        all_messages.push((&message, message.mc_sent_message));
                    }

                    let real_message_count = all_messages.len();
                    
                    if self.phone_messages_state.optional_responses.is_some()  {
                        for response in self.phone_messages_state.optional_responses.as_ref().unwrap() {
                            all_messages.push((&response, true));
                        }
                    }
                    


                    // Start masked drawing for scrollable area
                    let _ = canvas.set_scissor_rect(graphics::Rect::new(
                        0.0,
                        offset_y + 140.0 * scale_y,  // Top boundary
                        window_width,
                        viewport_height - 510.0 * scale_y  // Height (adjusted for top and bottom margins)
                    ));

                    

                    let mut response_detects: Vec<RectDetect> = Vec::new();
                    let mut messagecount = 0;
                    let mut response_count: i8 = 0;

                    // Draw messages
                    let mut current_y = 400.0 + self.phone_messages_state.messages_y_offset;
                    
                    for (message, is_sent_by_mc) in all_messages {
                        let is_response: bool = messagecount >= real_message_count;
                        let time_as_date = DateTime::from_timestamp(message.timestamp as i64, 0).unwrap();

                        // Calculate text dimensions
                        let max_text_width = 740.0; // Reduced from 500.0 to make text narrower
                         
                        // Build mixed text+emoji layout with wrapping
                        let font_name = "HostGroteskBoldExtra";
                        let font_scale = 40.0 * scale_x; // keep prior scaling behavior
                        let emoji_target_px = 40.0 * scale_x; // match text height visually

                        // Helper: basic emoji detection (single codepoint emojis)
                        let is_emoji_char = |ch: char| -> bool {
                            let c = ch as u32;
                            (0x1F300..=0x1FAFF).contains(&c) // Misc Symbols & Pictographs, Supplemental Symbols & Pictographs
                                || (0x1F900..=0x1F9FF).contains(&c) // Supplemental Symbols
                                || (0x2600..=0x27BF).contains(&c)   // Misc symbols, dingbats
                                || (0x1F1E6..=0x1F1FF).contains(&c) // Regional indicator symbols
                                || c == 0xFE0F // VS16
                        };

                        // Tokenize into segments (Text or Emoji image name): accumulate text runs
                        enum Seg {
                            Txt(String),
                            Emoji(String), // hex filename without extension
                            Newline,
                        }
                        let mut segs: Vec<Seg> = Vec::new();
                        let mut current = String::new();

                        let message_for_display = replace_text_placeholders(&message.message, &self.player);
                        println!("Rendering message: {}", message_for_display);

                        for ch in message_for_display.chars() {
                            if ch == '~' { // force line break
                                if !current.is_empty() { segs.push(Seg::Txt(std::mem::take(&mut current))); }
                                segs.push(Seg::Newline);
                                continue;
                            }
                            if is_emoji_char(ch) {
                                if !current.is_empty() { segs.push(Seg::Txt(std::mem::take(&mut current))); }
                                let hex = format!("{:x}", ch as u32);
                                segs.push(Seg::Emoji(hex));
                            } else {
                                current.push(ch);
                            }
                        }
                        if !current.is_empty() { segs.push(Seg::Txt(current)); }

                        // Layout into lines with wrapping
                        struct Item {
                            kind: u8, // 0=text, 1=emoji
                            x_unscaled: f32,
                            text: Option<graphics::Text>,
                            emoji_key: Option<String>, // "/emojis/<hex>.png"
                            emoji_scale: f32,
                        }
                        struct Line { items: Vec<Item>, height_unscaled: f32 }

                        let mut lines: Vec<Line> = vec![Line { items: Vec::new(), height_unscaled: 0.0 }];
                        let mut cursor_x_unscaled = 0.0f32;

                        // Split text segments into word-like chunks preserving whitespace so wrapping is nice
                        // let split_words = |s: &str| -> Vec<String> {
                        //     let mut out = Vec::new();
                        //     let mut buf = String::new();
                        //     let mut chars = s.chars().peekable();
                        //     let checks = ['.', '!', '?', ','];
                        //     while let Some(ch) = chars.next() {
                        //         buf.push(ch);
                                
                        //         // If we have a period, check if next char is whitespace
                        //         if checks.contains(&ch) && chars.peek().map_or(false, |next| next.is_whitespace()) {
                        //             // Include the whitespace with the period
                        //                 buf.push(' ');
                                    
                        //         } else if ch.is_whitespace() {
                        //             // Handle regular whitespace as before
                                    
                        //             out.push(std::mem::take(&mut buf));
                        //         }
                        //     }

                        //     if !buf.is_empty() { out.push(buf); }
                        //     out
                        // };
                        let split_words = |s: &str| -> Vec<String> {
                            let mut out = Vec::new();
                            let mut buf = String::new();
                            for ch in s.chars() {
                                if ch.is_whitespace() {
                                    if !buf.is_empty() {
                                        out.push(std::mem::take(&mut buf));
                                    }
                                    // Push an empty string to represent a space, which can be handled by the caller.
                                //    out.push(String::new()); 
                                } else {
                                    buf.push(ch);
                                }
                            }
                            if !buf.is_empty() {
                                out.push(buf);
                            }
                            out
                        };




                        for seg in segs {
                            match seg {
                                Seg::Newline => {
                                    // finalize current line
                                    if lines.last().map(|l| l.items.is_empty()).unwrap_or(true) {
                                        // keep empty line with height from font
                                        let t = graphics::Text::new(graphics::TextFragment::new(" ").scale(font_scale).font(font_name));
                                        let dims = t.dimensions(ctx).unwrap_or(graphics::Rect::new(0.0,0.0,0.0,0.0));
                                        let h_unscaled = dims.h / scale_y; // follow existing code's vertical conversion
                                        lines.last_mut().unwrap().height_unscaled = lines.last().unwrap().height_unscaled.max(h_unscaled);
                                    }
                                    lines.push(Line { items: Vec::new(), height_unscaled: 0.0 });
                                    cursor_x_unscaled = 0.0;
                                }
                                Seg::Txt(s) => {
                                        println!("Word chunk: '{}'", s);

                                    for token in split_words(&s) {
                                        println!("Word token: '{}'", token);

                                        let t: graphics::Text = graphics::Text::new(graphics::TextFragment::new(token.clone()).scale(font_scale).font(font_name));
                                        let dims = t.dimensions(ctx).unwrap_or(graphics::Rect::new(0.0,0.0,0.0,0.0));
                                        let w_unscaled = if scale_x != 0.0 { dims.w / scale_x } else { dims.w };
                                        let h_unscaled = if scale_y != 0.0 { 1.2 * dims.h / scale_y } else { dims.h };
                                        // wrap if needed
                                        if cursor_x_unscaled + w_unscaled > max_text_width {
                                            // new line
                                            if lines.last().unwrap().items.is_empty() {
                                                lines.last_mut().unwrap().height_unscaled = lines.last().unwrap().height_unscaled.max(h_unscaled);
                                            }
                                            lines.push(Line { items: Vec::new(), height_unscaled: 0.0 });
                                            cursor_x_unscaled = 0.0;
                                        }
                                        let line = lines.last_mut().unwrap();
                                        line.height_unscaled = line.height_unscaled.max(h_unscaled);
                                        line.items.push(Item {
                                            kind: 0,
                                            x_unscaled: cursor_x_unscaled,
                                            text: Some(t),
                                            emoji_key: None,
                                            emoji_scale: 1.0,
                                        });
                                        cursor_x_unscaled += w_unscaled + 7.0 / scale_x;
                                    }
                                }
                                Seg::Emoji(hex) => {
                                    let key = format!("/fonts/twemoji/assets/72x72/{}.png", hex);
                                    if !self.image_cache.contains_key(&key) {
                                        if let Ok(img) = Image::from_path(ctx, &key) { self.image_cache.insert(key.clone(), img); }
                                    }
                                    if let Some(img) = self.image_cache.get(&key) {
                                        let scale = emoji_target_px / img.height() as f32;
                                        let w_scaled = img.width() as f32 * scale;
                                        let h_scaled = img.height() as f32 * scale;
                                        let w_unscaled = if scale_x != 0.0 { w_scaled / scale_x } else { w_scaled };
                                        let h_unscaled = if scale_y != 0.0 { h_scaled / scale_y } else { h_scaled };
                                        // wrap if needed
                                        if cursor_x_unscaled + w_unscaled > max_text_width {
                                            lines.push(Line { items: Vec::new(), height_unscaled: 0.0 });
                                            cursor_x_unscaled = 0.0;
                                        }
                                        let line = lines.last_mut().unwrap();
                                        line.height_unscaled = line.height_unscaled.max(h_unscaled);
                                        line.items.push(Item {
                                            kind: 1,
                                            x_unscaled: cursor_x_unscaled,
                                            text: None,
                                            emoji_key: Some(key.clone()),
                                            emoji_scale: scale,
                                        });
                                        cursor_x_unscaled += w_unscaled;
                                    } 

                                }
                            }
                        }

                        // Compute total content height (unscaled)
                        let content_height_unscaled: f32 = lines.iter().map(|l| if l.height_unscaled > 0.0 { l.height_unscaled } else { (emoji_target_px/scale_y).max(1.0) }).sum();

                        // Calculate rectangle dimensions and position
                        let padding = 20.0; // Padding inside bubble (unscaled)
                        let rect_width = max_text_width + padding * 2.0; // Fixed width based on max_text_width
                        let rect_height = if is_response { content_height_unscaled + padding * 2.0 } else { content_height_unscaled + padding * 3.5 }; // Extra space for time if not optional response
                        
                        let rect_x: f32 = if !is_sent_by_mc {
                            1750.0 + 720.0 - rect_width - 30.0 // Right align for sent messages
                        } else {
                            if is_response {
                            1750.0 + 720.0 - rect_width - 15.0 // Right align for sent messages
                            } else {
                                1770.0 
                            }
                        };

                        // Create and draw message bubble
                        let stroke = graphics::Mesh::new_rounded_rectangle(
                            ctx,
                            graphics::DrawMode::Stroke(graphics::StrokeOptions::default().with_line_width(3.0)),
                            graphics::Rect::new(
                                offset_x + rect_x * scale_x * 0.94,
                                offset_y + current_y * scale_y,
                                rect_width * scale_x,
                                rect_height * scale_y
                            ),
                            20.0, // corner radius
                            graphics::Color::BLACK,
                        )?;

                        if is_response {
                            response_detects.push(RectDetect {
                                    x: offset_x + rect_x * scale_x * 0.94,
                                    x_end: offset_x + rect_x * scale_x * 0.94 + rect_width * scale_x,
                                    y: offset_y + current_y * scale_y,
                                    y_end: offset_y + current_y * scale_y + rect_height * scale_y
                            });
                        }
                        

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
                            if messagecount >= real_message_count {
                                if self.phone_messages_state.optional_response_hover.is_some() && response_count == self.phone_messages_state.optional_response_hover.unwrap() {
                                    graphics::Color::new(0.2, 0.8, 0.8, 1.0) // Slightly darker gray on hover
                                } else {
                                    graphics::Color::new(0.9, 0.9, 0.9, 1.0) // Light gray for optional responses
                                }
                            } else if is_sent_by_mc {
                                graphics::Color::new(0.8, 0.9, 1.0, 1.0) // Light blue for sent
                            } else {
                                graphics::Color::new(1.0, 0.8, 0.9, 1.0) // Light pink for received
                            },
                        )?;

                        // Draw both meshes
                        canvas.draw(&fill, DrawParam::default());
                        canvas.draw(&stroke, DrawParam::default());

                        // Draw laid out content
                        let mut y_accum_unscaled = padding; // start after top padding
                        for line in &lines {
                            let line_h = if line.height_unscaled > 0.0 { line.height_unscaled } else { (emoji_target_px/scale_y).max(1.0) };
                            for item in &line.items {
                                let dest_x = offset_x + (rect_x + padding + item.x_unscaled) * scale_x * 0.95;
                                let dest_y = offset_y + (current_y + y_accum_unscaled) * scale_y;
                                match item.kind {
                                    0 => {
                                        if let Some(t) = &item.text {
                                            canvas.draw(
                                                t,
                                                DrawParam::default()
                                                    .dest([dest_x, dest_y])
                                                    .color(graphics::Color::BLACK)
                                            );
                                        }
                                    }
                                    _ => {
                                        if let Some(key) = &item.emoji_key {
                                            if let Some(img) = self.image_cache.get(key) {
                                                canvas.draw(
                                                    img,
                                                    DrawParam::default()
                                                        .dest([dest_x, dest_y])
                                                        .scale([item.emoji_scale, item.emoji_scale])
                                                );
                                            }
                                        }
                                    }
                                }
                            }
                            y_accum_unscaled += line_h;
                        }


                        if !is_response {
                            // Draw time text below content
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
                                            offset_x + (rect_x + rect_width - padding - time_text.dimensions(ctx).unwrap().w / if scale_x!=0.0 {1.0} else {1.0}) * scale_x * 0.85
                                        } else {
                                            offset_x + (rect_x + padding) * scale_x * 0.95
                                        },
                                        offset_y + (current_y + padding + content_height_unscaled) * scale_y
                                    ])
                                    .color(graphics::Color::new(0.5, 0.5, 0.5, 1.0))
                            );

                        
                            current_y += rect_height + 15.0; // Add spacing between messages


                            // Draw message image if present
                            if let Some(image_path) = &message.image {
                                let full_path = format!("{}/{}", message.sender.to_lowercase(), image_path);
                                if let Some(images) = &self.phone_messages_state.messages_images {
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
                        } else  {
                            current_y += rect_height + 15.0; // Add spacing between messages
                            response_count += 1;
                        }



                        messagecount += 1;
                        if messagecount == real_message_count {
                            current_y += 70.0; // Extra space after real messages
                        }
                        

                    }


                    if response_detects.is_empty() {
                        self.phone_messages_state.optional_responses_detect = None;
                    } else {
                        self.phone_messages_state.optional_responses_detect = Some(response_detects);
                    }



                    let sender_name = if let Some(entered_messages_by_sender_name) = &self.phone_messages_state.entered_messages_by_sender_name {
                        entered_messages_by_sender_name
                    } else {
                        &"?".to_string()
                    };


                    let sender_text = graphics::Text::new(
                        graphics::TextFragment::new(sender_name)
                            .scale(100.0 * scale_x)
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
                            130.0 * scale_y,
                        ),
                        10.0,
                        graphics::Color::new(0.3, 0.5, 0.9, 1.0), // Blue with transparency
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

                let _ = canvas.set_scissor_rect(graphics::Rect::new(
                    0.0,
                    offset_y + 140.0 * scale_y,  // Top boundary
                    window_width,
                    viewport_height - 510.0 * scale_y  // Height (adjusted for top and bottom margins)
                ));


                let mut y_offset = 350.0 + self.phone_messages_state.messages_y_offset;


                if self.progress_single_quest_selected.is_some() && self.progress_quest_selected.is_some() {
                    // Get the selected character and quest ID
                    let character = self.progress_quest_selected.as_ref().unwrap();
                    let quest_id = self.progress_single_quest_selected.unwrap();
                    
                    // Find the specific quest
                    if let Some(quests) = self.player.all_quests.quests.get(character) {
                        if let Some(quest) = quests.iter().find(|q| q.quest_id == quest_id) {
                            // Display quest title
                            let title_text = graphics::Text::new(
                                graphics::TextFragment::new(&quest.quest_name)
                                    .scale(80.0 * scale_x)
                                    .font("HostGroteskBoldExtra")
                            );
                            
                            canvas.draw(
                                &title_text,
                                DrawParam::default()
                                    .color(graphics::Color::BLACK)
                                    .dest([offset_x + 1800.0 * scale_x, offset_y + 320.0 * scale_y])
                            );
                            
                            let mut sorted_items = quest.quest_item.clone();
                            sorted_items.sort_by(|a, b| b.quest_item_id.cmp(&a.quest_item_id)); // Descending order
                            for item in &sorted_items {
                                // Background color changes based on completion status and hover
                                let rect_color = if item.completed {
                                    graphics::Color::new(0.4, 1.0, 0.4, 1.0) // Bright green for completed
                                } else {
                                    graphics::Color::new(0.95, 0.95, 0.95, 1.0) // Original gray for incomplete
                                };
    
    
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
                                    rect_color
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
                                    graphics::TextFragment::new({
                                        let name = if character == "main" { &self.player.names["mc"] } else { character };
                                        let mut chars = name.chars();
                                        match chars.next() {
                                            Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
                                            None => String::new(),
                                        }
                                    })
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
                                    graphics::TextFragment::new(if item.quest_item_name.len() < 26 {
                                        item.quest_item_name.to_owned()
                                    } else {
                                        item.quest_item_name[0..26].to_owned() + "..."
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
                                    .unwrap_or_else(|| self.extra_small_icons.get("mc").expect("Default MC icon not found"));
                            
                                canvas.draw(icon, DrawParam::default()
                                .dest([offset_x + 1550.0 * scale_x, offset_y + (y_offset - 15.0) * scale_y])
                                .scale([scale_x * 0.86, scale_y * 0.86])
                                .color([1.0, 1.0, 1.0, 1.0]));
                                

                                
                                                                
                                // Add time requirement
                                let time_text = match item.time {
                                    0 => "Morning",
                                    1 => "Midday",
                                    2 => "Afternoon",
                                    3 => "Night",
                                    _ => "Unknown time"
                                };
                                let mut item_text = format!("Time: {}\n", time_text);
                                
                                // Add stat requirements if any
                                if let Some(stats) = &item.stats_required {
                                    item_text.push_str("Required stats:\n");
                                    if stats.money > 0 { item_text.push_str(&format!("  Money: {}\n", stats.money)); }
                                    if stats.health > 0 { item_text.push_str(&format!("  Health: {}\n", stats.health)); }
                                    if stats.energy > 0 { item_text.push_str(&format!("  Energy: {}\n", stats.energy)); }
                                    if stats.intelligence > 0 { item_text.push_str(&format!("  Intelligence: {}\n", stats.intelligence)); }
                                    if stats.strength > 0 { item_text.push_str(&format!("  Strength: {}\n", stats.strength)); }
                                    if stats.fame > 0 { item_text.push_str(&format!("  Fame: {}\n", stats.fame)); }
                                    if stats.loyalty > 0 { item_text.push_str(&format!("  Loyalty: {}\n", stats.loyalty)); }
                                    if stats.infamy > 0 { item_text.push_str(&format!("  Infamy: {}\n", stats.infamy)); }
                                }
                                
                                // Add item requirements if any
                                if let Some(items) = &item.item_requirements {
                                    if !items.is_empty() {
                                        item_text.push_str("Required items:\n");
                                        for item in items {
                                            item_text.push_str(&format!("  {}\n", item.item));
                                        }
                                    }
                                }
                                
                                // Create text object with bounds for wrapping
                                let mut quest_item_text = graphics::Text::new(
                                    graphics::TextFragment::new(item_text)
                                        .scale(36.0 * scale_x)
                                        .font("HostGroteskLightItalic")
                                );
                            
                                quest_item_text = quest_item_text.set_bounds([540.0 * scale_x, f32::INFINITY])
                                    .set_layout(graphics::TextLayout::top_left())
                                    .to_owned();
                                
                                canvas.draw(
                                    &quest_item_text,
                                    DrawParam::default()
                                        .color(graphics::Color::new(graphics::Color::BLACK.r, graphics::Color::BLACK.g, graphics::Color::BLACK.b, 1.0))
                                        .dest([offset_x + 1900.0 * scale_x, offset_y + (y_offset + 100.0) * scale_y])
                                );
                            
    
                                y_offset += 360.0; // Space between each character's quests
                            }

                        }
                    }
                } else if let Some(character) = &self.progress_quest_selected {
                    if let Some(quests) = self.player.all_quests.quests.get(character) {
                        for quest in quests {

                

                            let rect_color = if Some(&quest.quest_id) == self.progress_quests_selected_hover.as_ref() {
                                graphics::Color::new(0.85, 0.90, 1.0, 1.0) // Light blue when hovering
                            } else {
                                graphics::Color::new(0.95, 0.95, 0.95, 1.0) // Default light gray
                            };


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
                                rect_color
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
                                graphics::TextFragment::new({
                                    let name = if character == "main" { &self.player.names["mc"] } else { character };
                                    let mut chars = name.chars();
                                    match chars.next() {
                                        Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
                                        None => String::new(),
                                    }
                                })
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
                                graphics::TextFragment::new(if quest.quest_name.len() < 26 {
                                    quest.quest_name.to_owned()
                                } else {
                                    quest.quest_name[0..26].to_owned() + "..."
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
                                .unwrap_or_else(|| self.extra_small_icons.get("mc").expect("Default MC icon not found"));
                        
                            canvas.draw(icon, DrawParam::default()
                            .dest([offset_x + 1550.0 * scale_x, offset_y + (y_offset - 15.0) * scale_y])
                            .scale([scale_x * 0.86, scale_y * 0.86])
                            .color([1.0, 1.0, 1.0, 1.0]));
                            

                            // Find the QuestItem with the highest quest_item_id
                            if let Some(current_quest_item) = quest.quest_item.iter()
                                .max_by_key(|item| item.quest_item_id) {
                                
                                let mut quest_item_text = graphics::Text::new(
                                    graphics::TextFragment::new(current_quest_item.quest_item_name.to_owned())
                                        .scale(40.0 * scale_x)
                                        .font("HostGroteskLightItalic")
                                );

                                quest_item_text = quest_item_text.set_bounds([540.0 * scale_x, f32::INFINITY])
                                .set_layout(graphics::TextLayout::top_left())
                                .to_owned();

                                
                                canvas.draw(
                                    &quest_item_text,
                                    DrawParam::default()
                                        .color(graphics::Color::new(0.3, 0.3, 0.3, 1.0))
                                        .dest([offset_x + 1900.0 * scale_x, offset_y + (y_offset + 100.0) * scale_y])
                                );
                            }

                            y_offset += 360.0; // Space between each character's quests
                        }
                        
                    }
                        
                } else {
                
                    for (character, quests) in &self.player.all_quests.quests {

                        // Find the first uncompleted quest for this character
                        if let Some(active_quest) = quests.iter()
                            .filter(|q| !q.completed)
                            .min_by_key(|q| q.quest_id) {

                            let rect_color = if Some(character) == self.progress_quest_hover.as_ref() {
                                graphics::Color::new(0.85, 0.90, 1.0, 1.0) // Light blue when hovering
                            } else {
                                graphics::Color::new(0.95, 0.95, 0.95, 1.0) // Default light gray
                            };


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
                                rect_color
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
                                graphics::TextFragment::new({
                                    let name = if character == "main" { &self.player.names["mc"] } else { character };
                                    let mut chars = name.chars();
                                    match chars.next() {
                                        Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
                                        None => String::new(),
                                    }
                                })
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
                                .unwrap_or_else(|| self.extra_small_icons.get("mc").expect("Default MC icon not found"));
                        
                            canvas.draw(icon, DrawParam::default()
                            .dest([offset_x + 1550.0 * scale_x, offset_y + (y_offset - 15.0) * scale_y])
                            .scale([scale_x * 0.86, scale_y * 0.86])
                            .color([1.0, 1.0, 1.0, 1.0]));
                            

                            // Find the QuestItem with the highest quest_item_id
                            if let Some(current_quest_item) = active_quest.quest_item.iter()
                                .max_by_key(|item| item.quest_item_id) {
                                
                                let mut quest_item_text = graphics::Text::new(
                                    graphics::TextFragment::new(current_quest_item.quest_item_name.to_owned())
                                        .scale(40.0 * scale_x)
                                        .font("HostGroteskLightItalic")
                                );

                                quest_item_text = quest_item_text.set_bounds([540.0 * scale_x, f32::INFINITY])
                                .set_layout(graphics::TextLayout::top_left())
                                .to_owned();

                                
                                canvas.draw(
                                    &quest_item_text,
                                    DrawParam::default()
                                        .color(graphics::Color::new(0.3, 0.3, 0.3, 1.0))
                                        .dest([offset_x + 1900.0 * scale_x, offset_y + (y_offset + 100.0) * scale_y])
                                );
                            }

                            y_offset += 360.0; // Space between each character's quests
                        }
                    }
                }

            }


            
        }

        if self.in_phone && &self.saving_player_alpha > &0.0 {
            canvas.draw(
                &self.phone_quick_save,
                DrawParam::default()
                    .scale([scale_x, scale_y])
                    .dest([offset_x, offset_y])
                    .color([1.0, 1.0, 1.0, self.saving_player_alpha])
            );
        }


        canvas.set_scissor_rect(graphics::Rect::new(
            0.0,
            0.0,
            window_width,
            window_height
        ));
            
        Ok(())
    }

    fn draw_movie(&mut self, ctx: &mut Context, canvas: &mut graphics::Canvas) -> GameResult {

        if let Some(current_movie) = &self.movie_playing_state.current_movie {
            let movie_path = current_movie.movie_paths.get(current_movie.movie_index as usize).unwrap();

            if let Some(movie) = self.movie_playing_state.movies.get(movie_path) {
                
                let real_index = movie.current_frame_index; //if movie.is_currently_reversing { &movie.total_frames - &movie.current_frame_index } else { movie.current_frame_index };
                if let Some(frame) = movie.frames.get(&real_index) {

                    let (win_width, win_height) = ctx.gfx.drawable_size();
                    let (viewport_width, viewport_height, offset_x, _offset_y) =
                        self.current_state.get_scaled_dimensions(win_width, win_height);

                    // Scale the video to match the viewport height
                    let scale = viewport_height / frame.height() as f32;
                    let scaled_video_width = frame.width() as f32 * scale;

                    // Position the video on the right side of the viewport
                    let dest_x = offset_x + viewport_width - scaled_video_width;
                    let dest_y = (win_height - frame.height() as f32 * scale) / 2.0;


                    // Draw only the current frame to avoid blending artifacts/flicker
                    println!("🎨 Drawing movie frame index: {}", real_index);
                    canvas.draw(
                        frame,
                        DrawParam::new().dest([dest_x, dest_y]).scale([scale, scale]),
                    );


                    
                    if let Some(fading_index) = current_movie.fading_into_movie {
                        let fading_movie_path = current_movie.movie_paths.get(fading_index).unwrap();
                        if let Some(fading_movie) = self.movie_playing_state.movies.get(fading_movie_path) {

                            if let Some(fading_frame) = fading_movie.frames.get(&fading_movie.current_frame_index) {
                                canvas.draw(
                                    fading_frame,
                                    DrawParam::new()
                                        .dest([dest_x, dest_y])
                                        .scale([scale, scale])
                                        .color([1.0, 1.0, 1.0, current_movie.fading_alpha.clamp(0.0, 1.0)]),
                                );
                            }
                        }
                    }



                } else {
                    println!("‼️ No frame found for current frame index: {}", real_index);
                }
            }
            
        };
        
        
        Ok(())
    }


}

impl EventHandler for MainState {
    fn update(&mut self, ctx: &mut Context) -> GameResult {
        // Skip all other processing if movie is playing


        

        // Update auto-save timer
        // self.auto_save_timer += ctx.time.delta().as_secs_f32();
        // if self.auto_save_timer >= 60.0 {  // 60 seconds = 1 minute
        //     save_player(&self.player);
        //     self.auto_save_timer = 0.0;  // Reset timer
        // }

        // Check for state transition
        if let Some(next_state) = self.current_state.next_state() {
            self.transition_state(ctx, next_state, true)?;
        }


        // Check for UI change requests
        if let Some(ui_change) = self.current_state.request_ui_change() {
            if ui_change.dirty {
                self.dirty = true;
            }

            if let Some(in_phone) = ui_change.in_phone {
                self.in_phone = in_phone;
                if in_phone {
                    self.phone_message_notifications_alerts.clear();
                    self.phone_message_notifications_first_draw.clear();
                } else {
                    self.phone_messages_state.messages_y_offset = 0.0;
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
                self.phone_messages_state.messages_y_offset = 0.0;
            }

            if let Some(back_button_click) = ui_change.back_button_click {
                if self.in_phone && self.in_app.is_some() && back_button_click {
                    if self.in_app.as_deref() == Some("calling") {
                        if self.selected_phone_book_character.is_some() {
                            self.selected_phone_book_character = None;
                        } else {
                            if self.calling_active_page > 0 {
                                self.calling_active_page -= 1;
                            }
                        }
                    }
                    if self.in_app.as_deref() == Some("messages") {
                        self.phone_messages_state.entered_messages_by_sender = None;
                        self.phone_messages_state.entered_messages_by_sender_name = None;
                        self.phone_messages_state.messages_y_offset = 0.0;
                    }
                    if self.in_app.as_deref() == Some("progress") {
                        self.phone_messages_state.messages_y_offset = 0.0;

                        if self.progress_single_quest_selected.is_some() {
                            self.progress_single_quest_selected = None;
                            self.progress_quests_selected_hover = None;
                        } else if self.progress_quest_selected.is_some() {
                            self.progress_quest_selected = None;
                            self.progress_quest_hover = None;
                        }
                    }
                }
            }
            if let Some(forward_button_click) = ui_change.forward_button_click {
                if self.in_phone && self.in_app.is_some() && forward_button_click {
                    if self.in_app.as_deref() == Some("calling") {
                        self.calling_active_page += 1;
                    }
                    self.phone_messages_state.messages_y_offset = 0.0;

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
                let bg_path = if updated_location_building.2 < 3 || self.player.day_background_overrides.contains(&updated_location_building.1.to_string()) { format!("/locations/{}/{}/default.webp",
                &updated_location_building.1.to_lowercase(),
                updated_location_building.0.to_lowercase()) } else {
                    format!("/locations/{}/{}/night.webp",
                    &updated_location_building.1.to_lowercase(),
                    &updated_location_building.0.to_lowercase()) 
                };

                
                check_image_cache(&mut self.image_cache, ctx, &bg_path)?;
                self.background = bg_path;
                self.player.time = updated_location_building.2;
            }


            if let Some(movie_scenes) = ui_change.movie_scenes_to_cache {
                println!("Caching movie scenes: {:?}", movie_scenes.len());
                self.movie_playing_state.cached_movies = movie_scenes;
                for movie_playing in &self.movie_playing_state.cached_movies {
                    for path in &movie_playing.movie_paths {
                        if !self.movie_playing_state.movies.contains_key(path) {
                            let video_decoder = create_video_decoder();
                            println!("Caching movie at path: {}", path);
                            self.movie_playing_state.movies.insert(path.clone(), start_decoding_video_threaded(path, video_decoder, movie_playing.double_loop_movie));
                        }
                    }
                }
    
            }

            if let Some(movie_index) = ui_change.play_movie_from_cache {
                println!("Playing movie from cache at index: {}", movie_index);
                if movie_index < self.movie_playing_state.cached_movies.len() {
                    println!("Movie found in cache, starting playback.");
                    let mut playing_same_movie = false;
                    if let Some(current_movie) = &self.movie_playing_state.current_movie {
                        let old_path = &current_movie.movie_paths[current_movie.movie_index];
                        if old_path == &self.movie_playing_state.cached_movies[movie_index].movie_paths[0] {
                            playing_same_movie = true;
                        } else {
                            if let Some(old_video) = self.movie_playing_state.movies.get_mut(old_path) {
                                reset_movie(old_video);
                            }    
                        }
                    }


                    self.movie_playing_state.current_movie = Some(self.movie_playing_state.cached_movies[movie_index].clone());
                    self.movie_playing_state.current_movie.as_mut().unwrap().movie_index = 0;
                    self.movie_playing_state.playing_movie = true;
                    self.movie_playing_state.movie_playback_speed = 1.0;
                


                     // Ensure playback clock is reset before first update_frame()
                    if let Some(current) = &self.movie_playing_state.current_movie {
                        if let Some(first_path) = current.movie_paths.get(0) {
                            if let Some(video) = self.movie_playing_state.movies.get_mut(first_path) {
                                println!("🎬 Starting movie playback for: {} with double_loop_movie: {}", first_path, current.double_loop_movie);
                                video.double_loop = current.double_loop_movie;
                                

                                if !playing_same_movie { 
                                    video.is_currently_reversing = false;
                                    start_movie(video) 
                                };

                            }
                        }
                    }


                }
            }

            if ui_change.stop_playing_movie {
                self.movie_playing_state.playing_movie = false;
                if let Some(current) = &self.movie_playing_state.current_movie {
                    if let Some(current_path) = current.movie_paths.get(current.movie_index as usize) {
                        if let Some(video) = self.movie_playing_state.movies.get_mut(current_path) {
                            reset_movie(video);
                        }
                    }
                    self.movie_playing_state.current_movie = None;
                }
            }



            if let Some(updated_time) = ui_change.updated_time {
                self.player.time = updated_time;
                self.time = updated_time;
            }

        }





        if !self.movie_playing_state.cached_movies.is_empty() {
            // Load cached movies if not already loaded
            for movie_playing in &mut self.movie_playing_state.cached_movies {
                for movie_path in &mut movie_playing.movie_paths {
                    if let Some(movie) = self.movie_playing_state.movies.get_mut(movie_path){
                        movie.update_texture_cache(ctx);
                    }
                }
            }
        }



        if self.movie_playing_state.playing_movie {
            self.current_state.update(ctx)?;
            
            if let Some(current_movie) = &mut self.movie_playing_state.current_movie {

                let movie_path: &String = current_movie.movie_paths.get(current_movie.movie_index as usize).unwrap();


                if let Some(movie) = self.movie_playing_state.movies.get_mut(movie_path) {
                    movie.update_texture_cache(ctx);
                
                    let movie_play_result = update_frame(movie);
                    if movie_play_result.dirty {
                        self.dirty = true;
                    }
                    
                    println!(" movie index: {}, frame index: {}", current_movie.movie_index, movie.current_frame_index);

                    
                    let next_movie_index = if current_movie.movie_paths.len() > current_movie.movie_index + 1 {
                        current_movie.movie_index + 1
                    } else {
                        0
                    };



                    if current_movie.fading_into_movie.is_some() {
                        current_movie.fading_alpha += ctx.time.delta().as_secs_f32(); // 1 second fade duration
                        let fading_movie_path: &String = current_movie.movie_paths.get(current_movie.fading_into_movie.unwrap() as usize).unwrap();

                        if let Some(fading_movie) = self.movie_playing_state.movies.get_mut(fading_movie_path) {
                            fading_movie.update_texture_cache(ctx);
                            update_frame(fading_movie);
                            
                        }
                    }

                    if movie_play_result.end_video {
                        let next = next_movie_index;

                        if current_movie.fading_into_movie == Some(next) {
                            // We were cross-fading into this video; finalize transition
                            current_movie.movie_index = next;
                            current_movie.fading_into_movie = None;
                            current_movie.fading_alpha = 0.0;
                            // Do not restart; the next movie was already started when fade began
                        } else {
                            // No fade-in in progress; start the next video now
                            current_movie.movie_index = next;
                            if let Some(next_movie) = self.movie_playing_state.movies.get_mut(
                                current_movie.movie_paths.get(next).unwrap()
                            ) {
                                start_movie(next_movie);
                            }
                        }
                    }


                    if let Some(transition) = movie_play_result.pre_end_video_transition {
                        if transition {
                            if next_movie_index != current_movie.movie_index {
                                if current_movie.fading_into_movie != Some(next_movie_index) {
                                    println!("Starting fade into next movie index: {}", next_movie_index);
                                    current_movie.fading_alpha = 0.0;
                                    start_movie(
                                        self.movie_playing_state.movies
                                            .get_mut(current_movie.movie_paths.get(next_movie_index).unwrap())
                                            .unwrap()
                                    );
                                    current_movie.fading_into_movie = Some(next_movie_index);
                                }
                            }
                        } else if let Some(fade_target) = current_movie.fading_into_movie {
                            // Not in transition window anymore; cancel any pending fade
                            // Important: reset the movie we were fading INTO, not the current one
                            if fade_target != current_movie.movie_index {
                                if let Some(cancel_movie) = self.movie_playing_state.movies.get_mut(
                                    current_movie.movie_paths.get(fade_target).unwrap()
                                ) {
                                    reset_movie(cancel_movie);
                                }
                            }
                            current_movie.fading_into_movie = None;
                            current_movie.fading_alpha = 0.0;
                        }
                    }
                }
            }

            
            return Ok(());
        }




        // Update cooldown timer
        if self.time_click_cooldown > 0.0 {
            self.time_click_cooldown -= ctx.time.delta().as_secs_f32();
        }



        if !self.in_phone || self.in_app.is_none() {
            self.phone_messages_state.entered_messages_by_sender = None;
            self.phone_messages_state.entered_messages_by_sender_name = None;
            self.calling_active_page = 0;
            self.progress_quest_selected = None;
            self.progress_quest_hover = None;
            self.progress_single_quest_selected = None;
            self.progress_quests_selected_hover = None;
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
                    self.dirty = true;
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
                queue_gateway_hover_images(&mut self.image_caching_queue, &simul_player.building, &location, if simul_player.day_background_overrides.contains(&simul_player.building.to_string()) { &0 } else { &simul_player.time })?;
            }

            if pre_location.gateways.is_some() {
                for gateway in &pre_location.gateways.unwrap() {
                    simul_player.location = gateway.leading_to_location.clone();
                    simul_player.building = gateway.exit_building.clone();
                    let location = get_location(&simul_player);
                    queue_gateway_hover_images(&mut self.image_caching_queue, &simul_player.building, &location, if simul_player.day_background_overrides.contains(&simul_player.building.to_string()) { &0 } else { &simul_player.time })?;
                }
            }
            self.simulating_new_location = false;
        }


        if self.in_phone && &self.saving_player_alpha > &0.0 {
            self.saving_player_alpha -= ctx.time.delta().as_secs_f32();
            self.dirty = true;
        }

        if self.in_app.is_some() && self.in_app.as_deref() == Some("save") {
            save_player(&self.player);
            self.saving_player_alpha = 1.0;
        }

        self.current_state.update(ctx)
    }

    fn draw(&mut self, ctx: &mut Context) -> GameResult {

        
        if self.dirty || self.player.dev_mode {
         //   println!("Redrawing screen...");
            let mut canvas = graphics::Canvas::from_frame(ctx, None);
            



            // If we have an active movie, only draw the movie frames
            // if self.play_movie_dialogue.is_some() && !self.movie_frames.is_empty() {
            //     self.draw_movie(ctx, &mut canvas)?;
            //     canvas.finish(ctx)?;
            //     return Ok(());
            // }

            // Rest of draw logic only runs if no movie is playing
            // ... existing draw code ...

            // Draw shared elements first (background layer)
          //  if !self.current_state.as_any().is::<HomePageState>() {
                self.draw_shared_elements(ctx, &mut canvas)?;
          //  }
            
            if self.movie_playing_state.playing_movie {
                self.draw_movie(ctx, &mut canvas)?;
            };


            // Draw state-specific elements on top
            self.current_state.draw(ctx, &mut canvas, &mut self.image_cache)?;

            if !self.current_state.as_any().is::<HomePageState>() {
                self.draw_ui(ctx, &mut canvas)?;
            }


            canvas.finish(ctx)?;

            self.dirty = false;

        }     
        
        Ok(())
    }

    fn key_down_event(&mut self, ctx: &mut Context, input: KeyInput, repeated: bool) -> GameResult {

        self.dirty = true;
        // 
        if self.movie_playing_state.playing_movie {
            if input.keycode == Some(KeyCode::Left) {
                self.movie_playing_state.movie_playback_speed -= 0.1;
            }
            if input.keycode == Some(KeyCode::Right) {
                self.movie_playing_state.movie_playback_speed += 0.1;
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

        self.dirty = true;

        // If movie is playing, only process clicks to advance/end movie
        // if self.movie_playing_state.playing_movie {
        //     if button == event::MouseButton::Left {
        //         // Optional: Add logic to advance or end movie on click
        //         self.play_movie_dialogue = None;
        //         self.movie_frames.clear();
        //         self.current_state.mouse_button_down_event(ctx, button, x, y)?;
        //     }
        //     return Ok(());
        // }
        

        if self.in_app.is_some() &&self.in_app == Some("progress".to_string()) {
            if button == event::MouseButton::Left {
                if self.progress_quest_selected.is_some() && self.progress_quests_selected_hover.is_some() {
                    self.progress_single_quest_selected = Some(self.progress_quests_selected_hover.clone().unwrap());
                    self.phone_messages_state.messages_y_offset = 0.0;
                }
                else if self.progress_quest_hover.is_some() {
                    self.progress_quest_selected = Some(self.progress_quest_hover.clone().unwrap());
                    self.phone_messages_state.messages_y_offset = 0.0;
                }
            }
        }

        if self.in_app.is_some() && self.in_app.as_deref() == Some("calling") {
            if button == event::MouseButton::Left {
                if self.phone_book_hover.is_some() && self.selected_phone_book_character.is_none() {
                    self.selected_phone_book_character = Some(self.phone_book_hover.clone().unwrap());
                }
            }
        }

        // ... existing mouse_button code ...
        self.current_state.mouse_button_down_event(ctx, button, x, y)
    }

    fn text_input_event(&mut self, ctx: &mut Context, character: char) -> GameResult {
        
        self.dirty = true;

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

        self.current_state.mouse_motion_event(ctx, x, y, dx, dy)?;
                        


        if self.in_app.is_some() && self.in_app.as_deref() == Some("calling") {


            let (offset_x, offset_y) = get_phone_book_offsets_from_config();
            let pos = get_first_phonebook_area_from_config();
            
            
            // Check each phone book image
            let mut temp_phone_book_hover = None;
            for phone_book_image in &self.phone_book_images {
                if phone_book_image.page == self.calling_active_page {
                    // Calculate position for this specific image
                    let image_x = pos.x + (phone_book_image.col_x * offset_x);
                    let image_y = pos.y + (phone_book_image.row_y * offset_y);
                    
                    if adjusted_mouse_x >= image_x 
                        && adjusted_mouse_x <= image_x + pos.width
                        && adjusted_mouse_y >= image_y 
                        && adjusted_mouse_y <= image_y + pos.height 
                    {
                        temp_phone_book_hover = Some(phone_book_image.name.clone());
                        break;
                    }
                }
            }
            if temp_phone_book_hover != self.phone_book_hover {
                self.phone_book_hover = temp_phone_book_hover;
                self.dirty = true;
            }
        }


        if self.in_app.is_some() && self.in_app.as_deref() == Some("messages") {

            // Handle scrolling
            if ctx.mouse.button_pressed(event::MouseButton::Left) {
                self.phone_messages_state.messages_y_offset += dy / scale_y;
                self.dirty = true;
            }
    
            // Reset hover state
            let mut temp_hovering_read_unread_message = None;
    
            if self.phone_messages_state.entered_messages_by_sender.is_none() {
                // Get message configuration
                let pos = get_read_unread_message_config();
        
                // Collect and sort messages by time (same logic as in draw)
                let mut recent_messages: Vec<(u32, &String, &MessagesBySender)> = Vec::new();

                for (sender, messages_by_sender) in &self.player.phone_state.messages.messages {
                    let last_message: &Message = messages_by_sender.messages.last().unwrap();
                    recent_messages.push((last_message.timestamp, &sender, &messages_by_sender));
                }                
                
                // Sort by time (most recent first)
                recent_messages.sort_by(|a, b| b.0.cmp(&a.0));
        
                // Check each message area for hover
                for (i, (_time, sender, messages_by_sender)) in recent_messages.iter().enumerate() {
                    let y_offset = 250.0 * i as f32 + self.phone_messages_state.messages_y_offset;
                    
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
                            temp_hovering_read_unread_message = Some(i as u8);
                            if ctx.mouse.button_pressed(event::MouseButton::Left) {
                                self.phone_messages_state.entered_messages_by_sender = Some((*messages_by_sender).clone());
                                self.phone_messages_state.entered_messages_by_sender_name = Some((*sender).clone());
                                self.phone_messages_state.messages_y_offset = 0.0;
                                self.phone_messages_state.optional_responses = None;
                                // Mark all messages as read for this sender
                                if let Some(messages_by_sender) = self.player.phone_state.messages.messages.get_mut(&sender.to_string()) {
                                    messages_by_sender.read = true;
                                    if(messages_by_sender.messages.len() > 0) {
                                        if messages_by_sender.messages.last().unwrap().optional_mc_responses.is_some() {
                                            self.phone_messages_state.optional_responses = Some(messages_by_sender.messages.last().unwrap().optional_mc_responses.clone().unwrap_or_default());
                                        }
                                    }
                                }
                                
                            }
                            break;
                        }
                    }
                }
            } else {
                let mut hovered_optional_response: Option<i8> = None;
                if let Some(optional_responses_detect) = &self.phone_messages_state.optional_responses_detect {
                    if !optional_responses_detect.is_empty() {
                        for (i, detect_rect) in optional_responses_detect.iter().enumerate() {
                            if mouse_pos.x >= detect_rect.x 
                                && mouse_pos.x <= detect_rect.x_end
                                && mouse_pos.y >= detect_rect.y 
                                && mouse_pos.y <= detect_rect.y_end {
                                    hovered_optional_response = Some(i as i8);
                                    if ctx.mouse.button_pressed(event::MouseButton::Left) {
                                        choose_response(&mut self.phone_messages_state, &mut self.player.phone_state, i);
                                        self.dirty = true;
                                    }
                                    break;
                            }
                        }
                    }
                }
                if hovered_optional_response != self.phone_messages_state.optional_response_hover {
                    self.phone_messages_state.optional_response_hover = hovered_optional_response;
                    self.dirty = true;
                }
            }

            if temp_hovering_read_unread_message != self.phone_messages_state.hovering_read_unread_message {
                self.phone_messages_state.hovering_read_unread_message = temp_hovering_read_unread_message;
                self.dirty = true;
            }

        }


        let mut temp_progress_quest_hover = None;

        if self.in_app.is_some() && self.in_app.as_deref() == Some("progress") {
            // Reset hover state first
            
            
            let window_size = ctx.gfx.window().inner_size();
            let window_width = window_size.width as f32;
            let window_height = window_size.height as f32;
            
            let (viewport_width, viewport_height, offset_x, offset_y) = 
                self.current_state.get_scaled_dimensions(window_width, window_height);
            
            let scale_x = viewport_width / BACKGROUND_WIDTH;
            let scale_y = viewport_height / BACKGROUND_HEIGHT;

            if ctx.mouse.button_pressed(event::MouseButton::Left) {
                self.phone_messages_state.messages_y_offset += dy / scale_y;
                self.dirty = true;
            }
            
            let adjusted_mouse_x = (mouse_pos.x - offset_x) / scale_x;
            let adjusted_mouse_y = (mouse_pos.y - offset_y) / scale_y;
            
            // Calculate quest rectangle areas and check for hovering
            let mut y_offset = 350.0 + self.phone_messages_state.messages_y_offset;

            if self.progress_quest_selected.is_some() {

                let character = self.progress_quest_selected.as_ref().unwrap();
                if let Some(quests) = self.player.all_quests.quests.get(character) {
                    
                    // Reset hover state at the beginning of the check
                    let mut temp_progress_quests_selected_hover = None;
                    
                    for quest in quests {
                        // Calculate rectangle area for each quest
                        let rect_x = 1545.0;
                        let rect_y = y_offset - 20.0;
                        let rect_width = 910.0;
                        let rect_height = 350.0;
                        
                        // Check if mouse is within this quest's rectangle
                        if adjusted_mouse_x >= rect_x 
                        && adjusted_mouse_x <= rect_x + rect_width
                        && adjusted_mouse_y >= rect_y 
                        && adjusted_mouse_y <= rect_y + rect_height {
                            temp_progress_quests_selected_hover = Some(quest.quest_id.clone());
                            break;
                        }
                        y_offset += 360.0; // Same spacing as in draw function
                    }

                    if temp_progress_quests_selected_hover != self.progress_quests_selected_hover {
                        self.progress_quests_selected_hover = temp_progress_quests_selected_hover;
                        self.dirty = true;
                    }

                }


            } else {
                for (character, quests) in &self.player.all_quests.quests {
                    if let Some(active_quest) = quests.iter()
                        .filter(|q| !q.completed)
                        .min_by_key(|q| q.quest_id) {
                        
                        // Calculate rectangle area
                        let rect_x = 1545.0;
                        let rect_y = y_offset - 20.0;
                        let rect_width = 910.0;
                        let rect_height = 350.0;
                        
                        // Check if mouse is within this quest's rectangle
                        if adjusted_mouse_x >= rect_x 
                        && adjusted_mouse_x <= rect_x + rect_width
                        && adjusted_mouse_y >= rect_y 
                        && adjusted_mouse_y <= rect_y + rect_height {
                            temp_progress_quest_hover = Some(character.clone());
                            break;
                        }
                        
                        y_offset += 360.0; // Same spacing as in draw function
                    }
                }
            }
        }

        if temp_progress_quest_hover != self.progress_quest_hover {
            self.progress_quest_hover = temp_progress_quest_hover;
            self.dirty = true;
        }

        

        
        // Check for ui button hovers
        if !self.in_dialogue {
            let pos = read_top_right_ui_config();
            if adjusted_mouse_x >= pos.bag_image.x 
                && adjusted_mouse_x <= pos.bag_image.x + pos.bag_image.width
                && adjusted_mouse_y >= pos.bag_image.y 
                && adjusted_mouse_y <= pos.bag_image.y + pos.bag_image.height {
                if !self.ui_hovers.bag_hover {
                    self.dirty = true;
                }
                self.ui_hovers.bag_hover = true;
            } else if self.ui_hovers.bag_hover {
                self.dirty = true;
                self.ui_hovers.bag_hover = false;
            }
            

            if adjusted_mouse_x >= pos.settings_image.x 
                && adjusted_mouse_x <= pos.settings_image.x + pos.settings_image.width
                && adjusted_mouse_y >= pos.settings_image.y 
                && adjusted_mouse_y <= pos.settings_image.y + pos.settings_image.height {
                if !self.ui_hovers.settings_hover {
                    self.dirty = true;
                }
                self.ui_hovers.settings_hover = true;
            } else if self.ui_hovers.settings_hover {
                self.dirty = true;
                self.ui_hovers.settings_hover = false;
            }
                
            if adjusted_mouse_x >= pos.map_image.x 
                && adjusted_mouse_x <= pos.map_image.x + pos.map_image.width
                && adjusted_mouse_y >= pos.map_image.y 
                && adjusted_mouse_y <= pos.map_image.y + pos.map_image.height {
                if !self.ui_hovers.map_hover {
                    self.dirty = true;
                }
                self.ui_hovers.map_hover = true;
            } else if self.ui_hovers.map_hover {
                self.dirty = true;
                self.ui_hovers.map_hover = false;
            }

            if adjusted_mouse_x >= pos.time_image.x 
                && adjusted_mouse_x <= pos.time_image.x + pos.time_image.width
                && adjusted_mouse_y >= pos.time_image.y 
                && adjusted_mouse_y <= pos.time_image.y + pos.time_image.height {
                if !self.ui_hovers.time_hover {
                    self.dirty = true;
                }
                self.ui_hovers.time_hover = true;
            } else if self.ui_hovers.time_hover {
                self.dirty = true;
                self.ui_hovers.time_hover = false;
            }
        } else {

            self.ui_hovers.bag_hover = false;
            self.ui_hovers.settings_hover = false;
            self.ui_hovers.map_hover = false;
            self.ui_hovers.time_hover = false;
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

    fn resize_event(&mut self, _ctx: &mut Context, _width: f32, _height: f32) -> GameResult {
    self.dirty = true;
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
    let skip_gateways = args.contains(&"--skip".to_string());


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
        play(player, skip_gateways)
    } else {
        Ok(())
    }
}



pub fn play(player: Player, skip_gateways: bool) -> GameResult {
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

    let state = MainState::new(&mut ctx, player, skip_gateways)?;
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
fn check_image_cache<'a>(image_cache: &'a mut HashMap<String, Image>, ctx: &Context, path: &str) -> GameResult<&'a Image> {
    if !image_cache.contains_key(path) {
        let image = Image::from_path(ctx, path)?;
        image_cache.insert(path.to_string(), image);
    }
    Ok(image_cache.get(path).unwrap())
}



fn get_gateway_hover_images<'a>(image_cache: &'a mut HashMap<String, Image>, ctx: &mut Context, building: &str, location: &Location, time: &u8) -> GameResult<Vec<(Image, bool)>> {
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
            let image = check_image_cache(image_cache, ctx, &hover_path)?.clone();  // Remove & from image_cache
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






fn check_phone_book_images(phone_book_images: &mut Vec<PhoneBookImage>, character_stats: &AllCharacterStats, ctx: &mut Context, phone_book_images_cache: &mut HashMap<String, Image>, phone_book_images_cache_hover: &mut HashMap<String, Image>) {
    let mut page = 0;
    phone_book_images.clear();
    for (i, (name, character)) in character_stats.characters.iter()
    .filter(|(_, character)| character.phone_number)
    .enumerate() {         

        // Calculate page number
        page = i / 6;        
        
        let image_path = format!("/phone_ui/calling/icons/{}.webp", name.to_lowercase());
        let hover_image_path = format!("/phone_ui/calling/icons/{}_hover.webp", name.to_lowercase());

        if !&phone_book_images_cache.contains_key(&image_path) {
            if let Ok(image) = Image::from_path(ctx, &image_path) {
                phone_book_images_cache.insert(name.clone(), image);
            } else {
                println!("Failed to load image: {:?}", image_path);
            }
        }
        if !&phone_book_images_cache_hover.contains_key(&hover_image_path) {
            if let Ok(hover_image) = Image::from_path(ctx, &hover_image_path) {
                phone_book_images_cache_hover.insert(name.clone(), hover_image);
            } else {
                println!("Failed to load hover image: {:?}", hover_image_path);
            }
        }

        // Calculate row and column within the current page
        let row = (i % 6) / 2;
        let col = (i % 6) % 2;
        

        
        let col_x = col as f32;
        let row_y = row as f32;
                    
        phone_book_images.push(PhoneBookImage {
            image: image_path,
            hover_image: hover_image_path,
            name: name.clone(),
            col_x,
            row_y,
            page: page as i32,
        });
    }

    
}


