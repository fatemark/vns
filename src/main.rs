use ffmpeg_next::decoder::check;
use ffmpeg_next::filter::graph;
use ffmpeg_next::time::current;
use ggez::context::Has;
use ggez::input::mouse;
use ggez::mint::Point2;
use ggez::{Context, GameResult};
use ggez::graphics::{self, Color, DrawParam, Drawable, FontData, Image, InstanceArray, Shader, ShaderParams};
use ggez::event::{self, EventHandler, MouseButton};
use ggez::input::keyboard::{KeyCode, KeyInput};
use ggez::audio::{self, SoundSource};

// use crevice::std140::{AsStd140};

use crevice::std140::{AsStd140, Vec4 as Std140Vec4};


use std::hash::Hash;
use std::path::Path;
use std::collections::HashMap;
use serde_json::Value;
use chrono::{DateTime, Utc, format, offset};

use std::time::{SystemTime, UNIX_EPOCH};
use std::{fs, option};
use std::io::{Read, Write};
use std::process::Command;
use std::thread;
use std::sync::{Arc, Mutex};
use std::collections::{BTreeMap, VecDeque};
use std::any::Any; 

use rand::seq::{SliceRandom, index};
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
mod homepage;
mod tilemapstate;
mod movie;
mod image_cache;
mod mapdef;
mod settings;
mod ui;
mod interaction;
mod save_menu;

use constants::{BACKGROUND_WIDTH, BACKGROUND_HEIGHT};
use player::{save_player, Player, read_player};
use world::{Position, WorldState};
use dialogue::{DialogueState, Dialogue, Button, ButtonAction, replace_text_placeholders, replace_displayed_name};
use locations::{get_location, GateWay, Location};
use phone::{
    get_read_unread_message_config,
    PhoneStateConfig,
    get_phone_config,
    PhoneLocation,
    PhysicalButtons,
    PhoneApp,
    };
use crate::phone::Phone;
use crate::phone_apps::messages::{receive_message, send_message, Message, Messages, MessagesBySender, send_message_message, PhoneMessagesState, RectDetect, choose_response};
use crate::player::CharacterActivation;
use crate::quests::{check_active_quest};
use crate::helper::format_number;
use crate::progress::AllCharacterStats;
use crate::homepage::{HOME_PAGE_BUTTON_IMAGE_PATH, HOME_PAGE_IMAGE_PATH, HomePageState};
use crate::movie::{DecodedVideo, start_decoding_video_threaded, update_frame, start_movie, create_video_decoder, VideoDecoderManager, reset_movie};
use crate::tilemapstate::{BASE_TILE_HEIGHT, BASE_TILE_WIDTH, TILES_PER_COLUMN, TILES_PER_ROW, TileMapState, TileSettings};
use crate::world::Character;
use crate::image_cache::ImageCache;
use bytemuck;



const STATS_FONT: &str = "MeowScript";
const DEFAULT_STAT_TEXT_COLOR: graphics::Color = graphics::Color::new(0.0, 0.0, 0.0, 1.0);
pub const ELIXER_COLOUR: graphics::Color = graphics::Color::new(0.83, 0.0, 0.0, 0.8);
pub const ELIXER_SECONDARY_COLOUR: graphics::Color = graphics::Color::new(0.9, 0.7, 0.7, 1.0);


pub const GOLD_COLOUR: graphics::Color =  graphics::Color::new(246.0 / 255.0, 223.0 / 255.0, 144.0 / 255.0, 0.8);

pub const GOLD_SECONDARY_COLOUR: graphics::Color = graphics::Color::new(246.0 / 255.0, 203.0 / 255.0, 94.0 / 255.0, 1.0);

pub const XES_MONEY_IMAGE_PATH_SMALL: &str = "/ui/icons/xes_dollar_small.png";
pub const XES_GOLD_PATH: &str = "/ui/icons/xes_gold.png";
pub const ELIXER_IMAGE_PATH_SMALL: &str = "/phone_ui/icons/elixer.png";
// 
const TOP_RIGHT_UI: [&str; 4] = ["bag", "settings", "map", "time"];
const HOME_APPS_PHONE_STRINGS: [&str; 8] = ["bank", "messages", "calling", "gallery", "save", "progress", "date_app", "slave_tok"];
const HOME_APPS_PHONE: [PhoneApp; 8] = [PhoneApp::Bank, PhoneApp::Messages, PhoneApp::Calling, PhoneApp::Gallery, PhoneApp::Save, PhoneApp::Progress, PhoneApp::MeatMarket, PhoneApp::SlaveTok];

const PHONEBOOK_IMAGES_PER_ROW: usize = 2;


#[derive(Clone)]
pub(crate) enum GameStateType {
    Dialogue,
    World,
    HomePageState,
    TileMapState,
    // Save/load browser; save_mode = true offers "New Save"/overwrite, false loads.
    SaveLoadMenu { save_mode: bool },
    // Load this save file, then continue into Dialogue or World as its contents dictate.
    LoadSave(std::path::PathBuf),
    Custom(String),
}


pub(crate) trait GameState {
    fn get_scaled_dimensions(&self, window_width: f32, window_height: f32) -> (f32, f32, f32, f32) {
        let target_aspect_ratio = 16.0 / 9.0;
        let current_aspect_ratio = window_width / window_height;
        if current_aspect_ratio > target_aspect_ratio {
            let viewport_height = window_height;
            let viewport_width = window_height * target_aspect_ratio;
            (viewport_width, viewport_height, (window_width - viewport_width) / 2.0, 0.0)
        } else {
            let viewport_width = window_width;
            let viewport_height = window_width / target_aspect_ratio;
            (viewport_width, viewport_height, 0.0, (window_height - viewport_height) / 2.0)
        }
    }

    fn update(&mut self, ctx: &mut Context, player: &mut Player) -> GameResult;
    fn draw(&mut self, ctx: &mut Context, canvas: &mut graphics::Canvas, image_cache: &mut ImageCache, player: &mut Player, shaders: &Shaders) -> GameResult;
    fn key_up_event(&mut self, ctx: &mut Context, input: KeyInput) -> GameResult;
    fn key_down_event(&mut self, ctx: &mut Context, input: KeyInput, repeated: bool,  player: &mut Player,) -> GameResult;
    fn mouse_button_down_event(&mut self, ctx: &mut Context, button: event::MouseButton, x: f32, y: f32, player: &mut Player) -> GameResult;
    fn text_input_event(&mut self, ctx: &mut Context, character: char) -> GameResult;
    
    // Method to check if state transition is requested
    fn next_state(&self) -> Option<GameStateType> {
        None
    }

    fn as_any(&self) -> &dyn Any;  // Add this method

    fn as_any_mut(&mut self) -> &mut dyn Any;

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
    pub display_message: Option<String>,
    pub offsets: Option<(f32, f32)>,
    pub sleep_time: Option<bool>,
    pub updated_location_building: Option<(String, String, u8)>,
    // pub movie_scenes_to_cache: Option<Vec<MoviePlaying>>,
    pub play_movie_from_cache: Option<usize>,
    pub stop_playing_movie: bool,
    pub dirty: bool,
    pub music_change: Option<MusicType>,
    pub new_character_position: Option<Position>,
}

#[derive(Clone)]
pub enum MovieDisplayType {
    Right,
    Left,
    Fullscreen,
    Phone
}

#[derive(Clone)]
pub struct MoviePlaying{
    pub movie_paths: Vec<String>,
    pub movie_index: usize,
    pub double_loop_movie: bool,
    pub fading_into_movie: Option<usize>,
    pub fading_alpha: f32,
    pub movie_display_type: MovieDisplayType,
    pub max_movie_seconds: Option<f32>,
}



pub struct MoviePlayingState {
    pub movie_playback_speed: f32,
    pub playing_movie: bool,
    pub current_movie: Option<MoviePlaying>,
    pub movies: HashMap<String, DecodedVideo>,
    pub home_page_screen_movies: Vec<String>,
    pub cached_movies: Vec<MoviePlaying>,
    pub update_movie_after_reverse_flag: bool,
}

#[derive(AsStd140)]
struct BlurUniforms {
    blur_direction_x: f32,
    blur_direction_y: f32,
    resolution_x: f32,
    resolution_y: f32,
    blur_amount: f32,
}

// Group related controls into vec4s so the Rust and WGSL std140 layouts remain explicit and the
// derive does not have to evaluate offsets for a long list of individual scalar fields.
#[derive(AsStd140)]
struct GlassUniforms {
    resolution_rect: Std140Vec4,
    tint_top: Std140Vec4,
    tint_bottom: Std140Vec4,
    geometry: Std140Vec4,
    optics: Std140Vec4,
    bevel: Std140Vec4,
}


pub struct Shaders {
    pub glow_shader: graphics::Shader,
    pub blur_shader: graphics::Shader,
    pub grayscale_shader: graphics::Shader,
    pub yuv_shader: graphics::Shader,
    pub erosion_shader: graphics::Shader,
    pub dialogue_glow_shader: graphics::Shader,
    pub glass_shader: graphics::Shader,
    shader_params: ShaderParams<BlurUniforms>,
    shader_params_second_pass: ShaderParams<BlurUniforms>,

}


type CustomStateFactory = fn(&mut Context, &mut Player) -> GameResult<Box<dyn GameState>>;


struct DraggingState {
    pub is_dragging: bool,
    pub y_offset: f32,
    pub x_offset: f32,
    pub app_button_click: Option<(usize, f32, f32)>,
}

struct MainState {
    shaders: Shaders,
    current_state: Box<dyn GameState>,
    player: Player,
    in_dialogue: bool,
    background: String,
    activated_characters: Vec<Character>,
    phone_quick_save: Image,
    phone_book_images: HashMap<usize, Vec<PhoneBookImage>>,
    phone_book_hover: Option<String>,
    selected_phone_book_character: Option<String>,
    calling_active_page: usize,
    background_music: BackgroundMusic,
    phone_message_notifications_alerts: VecDeque<(String, i16)>,
    phone_message_notifications_first_draw: VecDeque<bool>,
    pending_notifications: Vec<String>,
    phone_messages_state: PhoneMessagesState,
    phone_state_config: PhoneStateConfig,
    top_right_ui_hover: Option<usize>,
    time: u8,
    time_click_cooldown: f32, 
    image_cache: ImageCache,
    simulating_new_location: bool,
    auto_save_timer: f32,
    saving_player_alpha: f32,
    offsets: (f32, f32),
    background_width: f32,
    background_height: f32,
    progress_quest_selected: Option<String>,
    progress_quest_hover: Option<String>,
    progress_quests_selected_hover: Option<i32>,
    progress_single_quest_selected: Option<i32>,
    movie_playing_state: MoviePlayingState,
    dirty: bool,
    dragging_state: DraggingState,
    settings_menu_open: bool,
    settings_menu_items: Vec<(graphics::Rect, SettingsMenuItem)>,
    volume_slider: ui::Slider,
    custom_state_factories: HashMap<String, CustomStateFactory>,
    // A save that wants a screenshot: the next drawn frame is rendered offscreen, shrunk into a
    // PNG thumbnail, and then the request completes (write the file / open the save menu).
    pending_capture: Option<CaptureRequest>,
    // Offscreen frame waiting for its GPU commands to be submitted (which ggez does at end of
    // frame); the pixels are read back at the start of the NEXT draw.
    pending_readback: Option<(graphics::Image, CaptureRequest)>,
    captured_thumbnail: Option<Vec<u8>>,
    // Dialogue snapshot to resume when returning from the save/load menu, and to seed
    // GameStateType::Dialogue transitions that come from a loaded file.
    dialogue_resume: Option<dialogue::SavedDialogue>,
    // State restored by Back when the save/load browser was opened as an overlay action.
    save_menu_return_state: GameStateType,
}

enum CaptureRequest {
    // Write saves/quicksave.save immediately.
    QuickSave { dialogue: Option<dialogue::SavedDialogue> },
    // Write the timestamped autosave slot immediately (phone save app path).
    AutoSave { dialogue: Option<dialogue::SavedDialogue> },
    // Open the save menu with the captured thumbnail attached.
    OpenSaveMenu { dialogue: Option<dialogue::SavedDialogue> },
}

// Shrink a captured frame (raw surface-format bytes) to a 480-wide PNG for save slots.
fn make_thumbnail_png(
    mut pixels: Vec<u8>,
    width: u32,
    height: u32,
    format: graphics::ImageFormat,
) -> Option<Vec<u8>> {
    use graphics::ImageFormat as F;
    let swap_bgra = matches!(format, F::Bgra8Unorm | F::Bgra8UnormSrgb);
    for px in pixels.chunks_exact_mut(4) {
        if swap_bgra {
            px.swap(0, 2);
        }
        // Blending leaves the render target's alpha channel undefined; the thumbnail is a
        // screenshot, so it is always fully opaque.
        px[3] = 255;
    }
    let full = image::RgbaImage::from_raw(width, height, pixels)?;
    let thumb_w = 480u32;
    let thumb_h = (thumb_w as f32 * height as f32 / width.max(1) as f32).round().max(1.0) as u32;
    let thumb = image::imageops::resize(&full, thumb_w, thumb_h, image::imageops::FilterType::Triangle);
    let mut png = Vec::new();
    let mut cursor = std::io::Cursor::new(&mut png);
    image::DynamicImage::ImageRgba8(thumb)
        .write_to(&mut cursor, image::ImageFormat::Png)
        .ok()?;
    Some(png)
}

// Clickable rows in the preferences panel; rects are recomputed each draw.
// (The volume slider is a ui::Slider field, not a row.)
#[derive(Clone, PartialEq)]
enum SettingsMenuItem {
    Save,
    QuickSave,
    Load,
    QuickLoad,
    Menu,
    ToggleSkipStopsAtChoices,
    ToggleSkipStopsAtMovies,
    ToggleFullscreen,
    Close,
}




struct BackgroundMusic {
    background_music: audio::Source,
    background_music_volume: f32,
    background_music_playing: bool,
    music_types: HashMap<MusicType, String>,
    active_music_type: MusicType,
}

#[derive(Hash, Eq, PartialEq, Debug, Clone)]
pub enum MusicType {
    Dark,
    Energetic,
    Excited,
    Happy,
    Sad,
    None
}

struct PhoneBookImage {
    image: String,
    name: String,
    col_x: f32,
    row_y: f32,
    page: i32,
}



impl MainState {
    fn register_custom_state(&mut self, name: impl Into<String>, factory: CustomStateFactory) {
        self.custom_state_factories.insert(name.into(), factory);
    }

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

        let mut image_cache = ImageCache::new();


        image_cache.pin(ctx, HOME_PAGE_BUTTON_IMAGE_PATH)?;
        image_cache.pin(ctx, HOME_PAGE_IMAGE_PATH)?;


        image_cache.pin(ctx, "/tiles/grass.png")?;






        
        let phone = phone::get_phone();

        


        let in_dialogue = player.in_dialogue;

        // Load background and hover images
        let location = get_location(&player);


        // let bg_path: String = if player.time < 3 || player.day_background_overrides.contains(&player.building.to_string()) { format!("/locations/{}/{}/default.webp",
        //     &player.building.to_lowercase(),
        //     location.name.to_lowercase()) } else {
        //         format!("/locations/{}/{}/night.webp",
        //     &player.building.to_lowercase(),
        //     location.name.to_lowercase())
        //     };
            let bg_path: String = "/locations/school/sophia_classroom/default.webp".to_string();

            

            let background = Image::from_path(ctx, &bg_path)?;
    

        let mut activated_characters = Vec::new();

        if let Some(characters) = &location.characters {
            for character in characters {
                // let character_path = if player.time < 3 || player.day_background_overrides.contains(&player.building.to_string()) { 
                //     format!("/characters/{}/{}.webp", 
                //         character.character_activation.character.to_lowercase(),
                //         character.character_activation.outfit.to_lowercase())
                //     } else {
                //     format!("/characters/{}/{}_night.webp", 
                //         character.character_activation.character.to_lowercase(),
                //         character.character_activation.outfit.to_lowercase())
                //                     };


                activated_characters.push(character.clone());
            }
        }

        let background_width = background.width() as f32;
        let background_height = background.height() as f32;



        // save game
        let phone_quick_save: Image = Image::from_path(ctx, format!("/phone_ui/quick_save.png"))?;
        // calling
        let mut page = 0;

        let mut phone_book_images: HashMap<usize, Vec<PhoneBookImage>> = HashMap::new();
        
        
        let total_phone_book = PHONEBOOK_IMAGES_PER_ROW * 3; // images per page

            for (i, (name, _character)) in player.character_stats.characters.iter()
            .filter(|(_, character)| character.phone_number)
            .enumerate() {            
                let image_path = format!("/phone_ui/calling/icons/{}.png", name.to_lowercase());

                // Calculate row and column within the current page
                let row = (i % total_phone_book) / PHONEBOOK_IMAGES_PER_ROW;
                let col = (i % total_phone_book) % PHONEBOOK_IMAGES_PER_ROW;

                // Calculate page number
                page = i / total_phone_book;
                
                let col_x = col as f32;
                let row_y = row as f32;
                            
                let page_numbers = phone_book_images.get_mut(&page);
                if let Some(existing_page) = page_numbers {
                    existing_page.push(PhoneBookImage {
                        image: image_path,
                        name: name.clone(),
                        col_x,
                        row_y,
                        page: page as i32,
                    });
                } else {
                    phone_book_images.insert(page, vec![PhoneBookImage {
                        image: image_path.clone(),
                        name: name.clone(),
                        col_x,
                        row_y,
                        page: page as i32,
                    }]);

                }
        }




        let mut music_types: HashMap<MusicType, String> = HashMap::new();
        music_types.insert(MusicType::Happy, "/sounds/music/happy-Blue-Ribbons-TrackTribe.mp3".to_string());
        music_types.insert(MusicType::Energetic, "/sounds/music/energetic_Blue_Danube_by_Strauss_Strauss.mp3".to_string());
        music_types.insert(MusicType::Excited, "/sounds/music/excited_Messiah_by_Handel.mp3".to_string());
        music_types.insert(MusicType::Sad, "/sounds/music/sad_Fur_Elise_by_Beethoven_Beethoven.mp3".to_string());
        music_types.insert(MusicType::Dark, "/sounds/music/dark_Moonlight_Sonata_by_Beethoven.mp3".to_string());

        // music
        let mut background_music = audio::Source::new(ctx, music_types.get(&MusicType::Happy).unwrap().clone())?;
        background_music.set_repeat(true);  // Set music to loop
        background_music.play(ctx)?;  // Play music
        background_music.set_volume(settings::settings().volume);
        
        let time = player.time;

      //  let gateway_hover_images = get_gateway_hover_images(&mut image_cache, ctx, &player.building, &location, if player.day_background_overrides.contains(&player.building.to_string()) { &0 } else { &time })?;


        let offsets = if player.building == "world" {(0.0, 0.0)} else {(0.0, 0.0)};

        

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

            movies.insert(path.clone(), start_decoding_video_threaded(&path, video_decoder, false, None));
            home_page_screen_movies.push(path);

        }

        let movie_playing: MoviePlaying = MoviePlaying {
            movie_paths: home_page_screen_movies.clone(),
            movie_index: 0,
            double_loop_movie: false,
            fading_into_movie: None,
            fading_alpha: 0.0,
            movie_display_type: MovieDisplayType::Right,
            max_movie_seconds: None,
        };



        let phone_state_config = get_phone_config();

        let glow_shader = graphics::ShaderBuilder::new()
            .fragment_code(include_str!("shaders/hover_glow.wgsl"))
            .build(&ctx.gfx)?;

        let blur_shader = graphics::ShaderBuilder::new()
            .fragment_code(include_str!("shaders/blur.wgsl"))
            .build(&ctx.gfx)?;

        let grayscale_shader = graphics::ShaderBuilder::new()
            .fragment_code(include_str!("shaders/grayscale.wgsl"))
            .build(&ctx.gfx)?;


        let yuv_shader = graphics::ShaderBuilder::new()
            .fragment_code(include_str!("shaders/yuv.wgsl"))
            .build(&ctx.gfx)?;

        let erosion_shader = graphics::ShaderBuilder::new()
            .fragment_code(include_str!("shaders/erosion.wgsl"))
            .build(&ctx.gfx)?;

        let dialogue_glow_shader = graphics::ShaderBuilder::new()
            .fragment_code(include_str!("shaders/dialogue_glow.wgsl"))
            .build(&ctx.gfx)?;

        let glass_shader = graphics::ShaderBuilder::new()
            .fragment_code(include_str!("shaders/glass.wgsl"))
            .build(&ctx.gfx)?;

        let win = ctx.gfx.window().inner_size();
        let blur_uniforms = BlurUniforms {
            blur_direction_x: 1.0,
            blur_direction_y: 0.0,
            resolution_x: win.width as f32,
            resolution_y: win.height as f32,
            blur_amount: 2.0,
        };

        let params = graphics::ShaderParamsBuilder::new(&blur_uniforms).build(ctx);

        let blur_uniforms_second = BlurUniforms {
            blur_direction_x: 0.0,
            blur_direction_y: 1.0,
            resolution_x: win.width as f32,
            resolution_y: win.height as f32,
            blur_amount: 2.0,
        };
        let shader_params_second_pass = graphics::ShaderParamsBuilder::new(&blur_uniforms_second).build(ctx);

        Ok(MainState {
            shaders: Shaders {glow_shader, blur_shader, grayscale_shader, yuv_shader, erosion_shader, dialogue_glow_shader, glass_shader, shader_params: params, shader_params_second_pass},

            current_state: Box::new(HomePageState::new(ctx)?),
            // current_state: if player.in_dialogue {
            //     Box::new(DialogueState::new(ctx, player.clone(), dialogue_box.clone())?)
            //  } else { 
            //     Box::new(WorldState::new(ctx, player.clone(), gateway_hover_images, offsets, background_width, background_height)?)
            //  },
            player,
            in_dialogue,
            background: bg_path,
            activated_characters,
            phone_quick_save,
            phone_book_images,
            selected_phone_book_character: None,
            phone_book_hover: None,
            calling_active_page: 0,
            background_music: BackgroundMusic {
            background_music,
            background_music_volume: 1.0,
            background_music_playing: true,
            music_types,
            active_music_type: MusicType::Happy,
            },
            phone_message_notifications_alerts: VecDeque::new(),
            phone_message_notifications_first_draw: VecDeque::new(),
            pending_notifications: Vec::new(),
            phone_messages_state: PhoneMessagesState {
                hovering_read_unread_message: None,
                messages_locations: Vec::new(),
                entered_messages_by_sender: None,
                entered_messages_by_sender_name: None,
                messages_images: None,
                optional_responses: None,
                optional_responses_detect: None,
                optional_response_hover: None,
            },
            phone_state_config,
            top_right_ui_hover: None,
            time,
            time_click_cooldown: 0.0,
            image_cache,
            simulating_new_location: true,
            auto_save_timer: 0.0,
            saving_player_alpha: 0.0,
            offsets,
            background_width,
            background_height,
            progress_quest_selected: None,
            progress_quest_hover: None,
            progress_quests_selected_hover: None,
            progress_single_quest_selected: None,
            movie_playing_state: MoviePlayingState {
                movie_playback_speed: 1.0,
                playing_movie: true,
                current_movie: Some(movie_playing),
                movies,
                home_page_screen_movies,
                cached_movies: Vec::new(),
                update_movie_after_reverse_flag: false,
            },
            dirty: true,
            settings_menu_open: false,
            settings_menu_items: Vec::new(),
            volume_slider: ui::Slider::new(ui::SliderOrientation::Horizontal, settings::settings().volume),
            custom_state_factories: HashMap::new(),
            pending_capture: None,
            pending_readback: None,
            captured_thumbnail: None,
            dialogue_resume: None,
            save_menu_return_state: GameStateType::HomePageState,
            dragging_state: DraggingState {
                is_dragging: false,
                y_offset: 0.0,
                x_offset: 0.0,
                app_button_click: None
            },

        })
    
  
        
    }

    fn transition_state(&mut self, ctx: &mut Context, mut state_type: GameStateType) -> GameResult {
        // A specific save file was chosen (load menu): swap the player in and let the save's
        // contents decide whether we land in a dialogue or the world.
        if let GameStateType::LoadSave(path) = &state_type {
            match player::read_save_file(path) {
                Some(save) => {
                    let dev_mode = self.player.dev_mode;
                    self.player = save.player;
                    self.player.dev_mode = dev_mode;
                    self.time = self.player.time;
                    self.dialogue_resume = save.cached_dialogue_state;
                    state_type = if self.dialogue_resume.is_some() {
                        self.player.in_dialogue = true;
                        GameStateType::Dialogue
                    } else {
                        self.player.in_dialogue = false;
                        GameStateType::World
                    };
                }
                None => {
                    eprintln!("could not read save file {:?}", path);
                    state_type = GameStateType::HomePageState;
                }
            }
        }

        // Remember which gameplay screen opened the browser so Back can restore it. This must be
        // captured before current_state is replaced by SaveMenuState.
        if matches!(state_type, GameStateType::SaveLoadMenu { .. }) {
            self.save_menu_return_state = if self.current_state.as_any().is::<DialogueState>() {
                GameStateType::Dialogue
            } else if self.current_state.as_any().is::<TileMapState>() {
                GameStateType::TileMapState
            } else if self.current_state.as_any().is::<WorldState>() {
                GameStateType::World
            } else {
                GameStateType::HomePageState
            };
        }

        // Opening the save/load browser must not trigger the homepage "continue latest save"
        // shortcut or the post-dialogue time advance below.
        let opening_save_menu = matches!(state_type, GameStateType::SaveLoadMenu { .. });

        // Get updated player state
        let was_in_homepage = self.current_state.as_any().downcast_ref::<HomePageState>().is_some()
            && !opening_save_menu;
        let mut cached_dialogue_state = None;
        if was_in_homepage {
            let dev_mode = self.player.dev_mode;
            println!("Transitioning from homepage to other state.");
            let save = read_player(None);
            self.player = save.player;
            self.player.dev_mode = dev_mode;
            self.time = self.player.time;
            cached_dialogue_state = save.cached_dialogue_state;
            if cached_dialogue_state.is_some() {
                println!("Cached dialogue state found during homepage transition.");
                state_type = GameStateType::Dialogue;
            } else {
                println!("No cached dialogue state found during homepage transition.");
            }
        }
        println!("Transitioning to state:");

        self.movie_playing_state.current_movie = None;
        self.movie_playing_state.playing_movie = false;
        self.movie_playing_state.movies.clear();
        self.movie_playing_state.movie_playback_speed = 1.0;
        self.movie_playing_state.cached_movies.clear();
        



        if self.current_state.as_any().downcast_ref::<dialogue::DialogueState>().is_some() && !opening_save_menu {
            self.time = self.player.time;
            self.time += 1;
            if self.time > 3 {
                self.time = 0;
            }
        }
        

        // location changes are handled in the world state or dialogue state
        if self.player.building == "world" && matches!(state_type, GameStateType::World) {
            state_type = GameStateType::TileMapState;
        }


       if self.player.character_stats.characters.iter()
       .filter(|(name, character)| 
           character.phone_number && 
           !self.phone_book_images.values().flatten().any(|pbi| pbi.name.to_lowercase() == name.to_lowercase())
       )
       .count() > 0 {
        check_phone_book_images(&mut self.phone_book_images, &self.player.character_stats, ctx);
       }

       self.player.phone_state = self.player.phone_state.clone();


        if !opening_save_menu {
            self.player.time = self.time;
        }

        let location = get_location(&self.player);



        let mut new_background_width = self.background_width;
        let mut new_background_height = self.background_height;
        let gateway_hover_images = get_gateway_hover_images(&mut self.image_cache, ctx, &self.player.building, &location, if self.player.day_background_overrides.contains(&self.player.building.to_string()) { &0 } else { &self.player.time })?;
        // Update background and hover images when transitioning to World state
        if matches!(state_type, GameStateType::World) {


            let mut activated_characters = Vec::new();
            activated_characters_check(&location, &mut activated_characters);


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
            self.activated_characters = activated_characters;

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
            GameStateType::Dialogue => {
                // Resume snapshots come from the homepage continue path, a loaded save file, or
                // backing out of the save/load menu into the dialogue it was opened from.
                let resume = cached_dialogue_state.or_else(|| self.dialogue_resume.take());
                let dialogue_state = DialogueState::new(ctx, &mut self.player, resume)?;

                for path in dialogue_state.asset_paths_ahead(12) {
                    self.image_cache.request(&path);
                }

                if let Some(movie_scenes) = &dialogue_state.movie_scenes {
                    println!("Caching movie scenes: {:?}", movie_scenes.len());
                    self.movie_playing_state.cached_movies = movie_scenes.clone();
                    for movie_playing in &self.movie_playing_state.cached_movies {
                        for path in &movie_playing.movie_paths {
                            if !self.movie_playing_state.movies.contains_key(path) {
                                let video_decoder = create_video_decoder();
                                println!("Caching movie at path: {}", path);
                                self.movie_playing_state.movies.insert(path.clone(), start_decoding_video_threaded(path, video_decoder, movie_playing.double_loop_movie, movie_playing.max_movie_seconds));
                            }
                        }
                    }
                }

                Box::new(dialogue_state)
            },
            GameStateType::World => Box::new(WorldState::new(ctx, &mut self.player, gateway_hover_images, (0.0, 0.0), new_background_width,new_background_height)?),
            GameStateType::HomePageState => {
                // A stale dialogue snapshot must not leak into a later Dialogue transition.
                self.dialogue_resume = None;
                Box::new(HomePageState::new(ctx)?)
            },
            GameStateType::SaveLoadMenu { save_mode } => {
                Box::new(save_menu::SaveMenuState::new(
                    ctx,
                    save_mode,
                    self.dialogue_resume.clone(),
                    self.captured_thumbnail.take(),
                    self.save_menu_return_state.clone(),
                )?)
            },
            GameStateType::LoadSave(_) => unreachable!("LoadSave is resolved at the top of transition_state"),
            GameStateType::TileMapState => {
                tilemapstate::prefetch_tile_images(&mut self.image_cache);
                Box::new(TileMapState::new(ctx, &self.player)?)
            },
            GameStateType::Custom(name) => {
                let factory = self.custom_state_factories.get(&name).copied().ok_or_else(|| {
                    ggez::GameError::CustomError(format!(
                        "custom game state '{}' is not registered",
                        name
                    ))
                })?;
                factory(ctx, &mut self.player)?
            },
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
        
            let _ = canvas.set_scissor_rect(graphics::Rect::new(
                offset_x,
                offset_y,
                viewport_width,
                viewport_height
            ));


        // Clone the (Arc-like) handle so the cache can be re-borrowed for the render-target pool.
        let background_image = check_image_cache(&mut self.image_cache, ctx, &self.background)
            .map(|image| image.clone());

        let background_width = background_image.as_ref().unwrap().width() as f32;
        let background_height = background_image.as_ref().unwrap().height() as f32;

        // Calculate scaling factors
        let scale_x = viewport_width / background_width as f32;
        let scale_y = viewport_height / background_height as f32;

        if self.player.building != "world" {
            self.offsets = (0.0, 0.0);
        }



        // Draw background
        // If in dialogue, create blur effect using multiple semi-transparent overlays
        if !self.current_state.as_any().downcast_ref::<WorldState>().is_some() {
            draw_image_with_blur(
                ctx,
                canvas,
                &self.shaders.blur_shader,
                &self.shaders.shader_params,
                &self.shaders.shader_params_second_pass,
                &mut self.image_cache,
                background_image.as_ref().unwrap(),
                viewport_width / background_width,
                viewport_height / background_height,
                offset_x + self.offsets.0 * scale_x,
                offset_y + self.offsets.1 * scale_y,
            )?;

            // let passes = [
            //     (4, 1.5, 0.08), // 4 samples at a small offset with low alpha
            //     (4, 3.5, 0.05), // 4 samples at a medium offset with lower alpha
            // ];

            // for &(steps, amount, alpha) in &passes {
            //     for i in 1..=steps {
            //         let offset = (i as f32 / steps as f32) * amount;
            //         // Draw in 4 diagonal directions for a smoother circular pattern
            //         for &(dx, dy) in &[(1.0, 1.0), (1.0, -1.0), (-1.0, 1.0), (-1.0, -1.0)] {
            //             canvas.draw(*background_image.as_ref().unwrap(), DrawParam::default()
            //                 .scale([viewport_width / background_width, viewport_height / background_height])
            //                 .dest([
            //                     offset_x + self.offsets.0 * scale_x + dx * offset,
            //                     offset_y + self.offsets.1 * scale_y + dy * offset
            //                 ])
            //                 .color(graphics::Color::new(0.7, 0.7, 0.7, alpha)));
            //         }
            //     }
            // }
        
            // // Add final darkening overlay
            // let blur_rect = graphics::Mesh::new_rectangle(
            //     ctx,
            //     graphics::DrawMode::fill(),
            //     graphics::Rect::new(
            //         offset_x,
            //         offset_y,
            //         viewport_width,
            //         viewport_height
            //     ),
            //     graphics::Color::new(0.0, 0.0, 0.0, 0.2)
            // )?;
            // canvas.draw(&blur_rect, DrawParam::default());
        } else {
            canvas.draw(background_image.as_ref().unwrap(), DrawParam::default()
                .scale([viewport_width / background_width, viewport_height / background_height])
                .dest([offset_x + self.offsets.0 * scale_x, offset_y + self.offsets.1 * scale_y])
                .color(if self.in_dialogue {
                    graphics::Color::new(0.7, 0.7, 0.7, 1.0)
                } else {
                    graphics::Color::new(1.0, 1.0, 1.0, 1.0)
                }));
        }


    //if let Some(world_state) = self.current_state.as_any().downcast_ref::<WorldState>() {
        // if world_state.is_hovering.is_some() {
        //     if let Some(character_name) = world_state.is_hovering.as_ref() {
        //         if let Some(character_image) = self.character_images.get(character_name) {
        //             // Glow effect parameters
        //             let glow_layers = 6;
        //             let glow_spread: f32 = 1.015;
        //             let base_opacity: f32 = 0.15;
        //             let glow_color = [1.0, 0.95, 0.8, 1.0]; // Warm glow color
                    
        //             // Draw outer glow layers
        //             for i in (0..glow_layers).rev() {
        //                 let scale_factor = glow_spread.powf(i as f32);
        //                 let layer_opacity = base_opacity / ((i as f32 * 0.7) + 1.0);
                        
        //                 canvas.draw(character_image, DrawParam::default()
        //                     .scale([scale_x * scale_factor, scale_y * scale_factor])
        //                     .offset([
        //                         (scale_factor - 1.0) / 2.0,
        //                         (scale_factor - 1.0) / 2.0
        //                     ])
        //                     .dest([offset_x, offset_y])
        //                     .color([glow_color[0], glow_color[1], glow_color[2], layer_opacity]));
        //             }
        //         }
        //     }
        // }
    
        // Draw all character images (moved to WorldState::draw)
    //}

        Ok(())
    }

    fn draw_top_left_stats(
        &mut self,
        ctx: &mut Context,
        canvas: &mut graphics::Canvas,
    ) -> GameResult {
    let window_size = ctx.gfx.window().inner_size();
    let window_height = window_size.height as f32;

    let (viewport_width, viewport_height, offset_x, offset_y) = 
        self.current_state.get_scaled_dimensions(window_size.width as f32, window_height);
    
    let dollar_image = check_image_cache(&mut self.image_cache, ctx, XES_GOLD_PATH)?.clone();
    let rect_x = offset_x + viewport_width * 0.007;
    let rect_y = offset_y + viewport_height * 0.02;
    let rect_width = viewport_width * 0.12;
    // Resource-bar layout is independent of whichever icon asset is used. Icons and text scale
    // down from this fixed UI height rather than allowing their source dimensions to resize bars.
    let rect_height = viewport_height * 0.05;
    let bar_gap: f32 = rect_height * 0.18;
    let icon_height = rect_height * 0.8;
    let dollar_scale = icon_height / dollar_image.height() as f32;
    let dollar_image_x = rect_x + rect_height * 0.05;
    let dollar_image_y = rect_y + (rect_height - icon_height) * 0.5;
    let text_size = rect_height * 0.62;
    let text_start_x = rect_x + rect_height * 0.92;
    let text_y_offset = rect_height * 0.16;
    
    let dollar_rect = graphics::Rect::new(
        rect_x,
        rect_y,
        rect_width,
        rect_height,
    );
    let money_percentage = if self.player.player_stats.max_money > 0 {
        self.player.player_stats.money as f32 / self.player.player_stats.max_money as f32
    } else {
        0.0
    };
    draw_resource_bar(
        ctx,
        canvas,
        dollar_rect,
        rect_height * 0.38,
        graphics::Color::new(0.9, 0.65, 0.0, 1.0),
        money_percentage,
    )?;


    let elixer_rect = graphics::Rect::new(
        rect_x,
        rect_y + rect_height + bar_gap,
        rect_width,
        rect_height,
    );
    let elixer_percentage = if self.player.player_stats.max_elixer > 0 {
        self.player.player_stats.elixer as f32 / self.player.player_stats.max_elixer as f32
    } else {
        0.0
    };
    draw_resource_bar(
        ctx,
        canvas,
        elixer_rect,
        rect_height * 0.38,
        graphics::Color::new(ELIXER_COLOUR.r, ELIXER_COLOUR.g, ELIXER_COLOUR.b, 1.0),
        elixer_percentage,
    )?;




    
    canvas.draw(&dollar_image, DrawParam::default()
        .scale([dollar_scale, dollar_scale])
        .dest([dollar_image_x, dollar_image_y])
        .color([1.0, 1.0, 1.0, 1.0]));

    let elixer_image = check_image_cache(&mut self.image_cache, ctx, ELIXER_IMAGE_PATH_SMALL)?.clone();
    let elixer_scale = icon_height / elixer_image.height() as f32;
    let elixer_image_x = rect_x + (icon_height - elixer_image.width() as f32 * elixer_scale) * 0.5
        - rect_height * 0.04;
    let elixer_image_y = elixer_rect.y + (rect_height - icon_height) * 0.5;

    canvas.draw(&elixer_image, DrawParam::default()
        .scale([elixer_scale, elixer_scale])
        .dest([elixer_image_x, elixer_image_y])
        .color([1.0, 1.0, 1.0, 1.0]));
    
    
    
    let money = "$".to_owned() + &format_number(self.player.player_stats.money) ;
    // let money_stats_text = graphics::Text::new(graphics::TextFragment::new(&money).scale(90.0 * &scale_x).font("HostGroteskBoldLight")); // scale text size
    // canvas.draw(&money_stats_text, DrawParam::default().color(DEFAULT_STAT_TEXT_COLOR).dest([dollar_text_start_x, dollar_image_y]));

    let elixer = "€".to_owned() + &format_number(self.player.player_stats.elixer) ;

    draw_text_with_stroke(
        canvas,
        &money,
        "HostGroteskBoldLight",
        text_size,
        1.0,
        text_start_x,
        dollar_rect.y + text_y_offset,
        graphics::Color::WHITE,
        graphics::Color::BLACK,
    )?;

    draw_text_with_stroke(
        canvas,
        &elixer,
        "HostGroteskBoldLight",
        text_size,
        1.0,
        text_start_x,
        elixer_rect.y + text_y_offset,
        graphics::Color::WHITE,
        graphics::Color::BLACK,
    )?;

    // let elixer_stats_text = graphics::Text::new(graphics::TextFragment::new(&elixer).scale(90.0 * &scale_x).font("HostGroteskBoldLight")); // scale text size
    // canvas.draw(&elixer_stats_text, DrawParam::default().color(DEFAULT_STAT_TEXT_COLOR).dest([dollar_text_start_x, elixer_image_y]));

    Ok(())
    }


    fn draw_messages_app(&mut self, ctx: &mut Context, canvas: &mut graphics::Canvas, phone_scale: f32, phone_x: f32, phone_top_y: f32, phone_width: f32, phone_screen_height: f32) -> GameResult {
                // Start masked drawing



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


                    
                

                    let mut visible_message_locations: Vec<(f32, f32, f32, f32, usize)> = Vec::new();

                    // Display messages
                    for (i, (name, message)) in self.player.phone_state.messages.messages.iter().enumerate() {
                        // Calculate vertical offset for each message (adjust 150.0 to change spacing)
                            
                        let last_message = message.messages.last().unwrap();

                        let message_height = 0.17 * phone_screen_height;

                        let message_x = phone_x + 0.1 * phone_width;

                        let y_offset = (message_height) * i as f32 + self.dragging_state.y_offset;

                        if y_offset + message_height < 0.0 {
                            continue; // Skip drawing messages above the visible area
                        }
                        if y_offset - message_height > phone_screen_height {
                            break; // Stop drawing further messages if we've exceeded the visible area
                        }

                        let message_y = phone_top_y + y_offset;


                        if let Some(hover) = self.phone_messages_state.hovering_read_unread_message {
                            if i == hover {
                                let highlight_rect = graphics::Mesh::new_rounded_rectangle(
                                    ctx,
                                    graphics::DrawMode::Fill(graphics::FillOptions::DEFAULT),
                                    graphics::Rect::new(
                                        message_x - phone_width * 0.05,
                                        message_y,
                                        phone_width * 0.9,
                                        message_height,
                                    ),
                                    0.0, // rounded corner radius
                                    graphics::Color::new(0.3, 0.3, 0.3, 1.0),
                                )?;
                                canvas.draw(&highlight_rect, DrawParam::default());
                            }
                        }
                        visible_message_locations.push((message_x - phone_width * 0.05, message_x + phone_width * 0.9, message_y, message_y + message_height, i));


                        let points = [
                            [message_x + phone_width * 0.1, message_y],
                            [message_x + phone_width * 0.85, message_y],
                        ];
                        let line = graphics::Mesh::new_line(&ctx.gfx, &points, 1.0, graphics::Color::new(0.3, 0.3, 0.3, 0.8))?;
                        canvas.draw(&line, DrawParam::default());

                        canvas.set_premultiplied_text(false);

                            // Load and draw the message icon
                        let small_icon_path = format!("/phone_ui/small_icons/{}.webp", name.to_lowercase());
                        // Load and draw the notification icon
                        let icon = check_image_cache(&mut self.image_cache, ctx, &small_icon_path);
                        let icon_height = icon.as_ref().unwrap().height() as f32;
                        let padding_y = 0.05 * message_height;
                        let icon_scale = (message_height - 2.0 * padding_y) / icon_height;

                        let icon_width = icon.as_ref().unwrap().width() as f32 * icon_scale;

                        canvas.draw(*icon.as_ref().unwrap(), DrawParam::default()
                            .dest([message_x + 0.1 * icon_width, message_y + padding_y])
                            .scale([icon_scale, icon_scale])
                            .color([1.0, 1.0, 1.0, 1.0]));

                        if !message.read {
                            let circle = graphics::Mesh::new_circle(
                                ctx,
                                graphics::DrawMode::Fill(graphics::FillOptions::DEFAULT),
                                [
                                    message_x - icon_width * 0.05,
                                    message_y + message_height * 0.5 - 10.0 * phone_scale,
                                ],
                                20.0 * phone_scale,
                                0.05,
                                graphics::Color::new(0.5, 0.5, 1.0, 0.9),
                            )?;
                            canvas.draw(&circle, DrawParam::default());
                            let circle_stroke = graphics::Mesh::new_circle(
                                ctx,
                                graphics::DrawMode::Stroke(graphics::StrokeOptions::default().with_line_width(1.0)),
                                [
                                    message_x - icon_width * 0.05,
                                    message_y + message_height * 0.5 - 10.0 * phone_scale,
                                ],
                                20.0 * phone_scale,
                                0.05,
                                graphics::Color::new(0.0, 0.0, 0.0, 0.9),
                            )?;
                            canvas.draw(&circle_stroke, DrawParam::default());
                        }

                    
                        // draw sender name in message preview
                        let title_text = graphics::Text::new(
                            graphics::TextFragment::new(name.to_string())
                                .scale(70.0 * phone_scale)
                                .font("HostGroteskBoldExtra"),
                        );
                        
                        canvas.draw(
                            &title_text,
                            DrawParam::default()
                                .color(graphics::Color::WHITE)
                                .dest([message_x + icon_width * 1.2, message_y])
                        );



                        let title = replace_text_placeholders(&last_message.message, &self.player);

                        // Draw message title
                        let truncated_message_text = if title.len() < 22 {
                            title.to_owned()
                        } else {
                            title[0..22].to_owned() + "..."
                        };
                        
                        let message_text = graphics::Text::new(
                            graphics::TextFragment::new(truncated_message_text)
                                .scale(70.0 * phone_scale)
                                .font("HostGroteskLightItalic"),
                        );
                        

                        canvas.draw(
                            &message_text,
                            DrawParam::default()
                                .color(graphics::Color::new(0.8, 0.8, 0.8, 0.8))
                                .dest([message_x + icon_width * 1.2, message_y + 80.0 * phone_scale])
                        );


                    }

                    self.phone_messages_state.messages_locations = visible_message_locations;
                
                } else {
                // draw this message exchange
                if let Some(messages_by_sender) = &self.phone_messages_state.entered_messages_by_sender {
                    // Combine and sort all messages
                    let mut all_messages: Vec<(&Message, bool)> = Vec::new();
                    
                    // // Add received messages (is_sent_by_mc = false)
                    for message in &messages_by_sender.messages {
                        all_messages.push((&message, message.mc_sent_message));
                    }

                    let real_message_count = all_messages.len();
                    
                    if self.phone_messages_state.optional_responses.is_some()  {
                        for response in self.phone_messages_state.optional_responses.as_ref().unwrap() {
                            all_messages.push((&response, true));
                        }
                    }
                    
                    

                    let mut response_detects: Vec<RectDetect> = Vec::new();
                    let mut messagecount = 0;
                    let mut response_count: i8 = 0;

                    let name_title_height = 350.0 * phone_scale;
                    // Draw messages
                    let mut current_y = name_title_height + self.dragging_state.y_offset;
                    
                    for (message, is_sent_by_mc) in all_messages {
                        let is_response: bool = messagecount >= real_message_count;
                        let time_as_date = DateTime::from_timestamp(message.timestamp as i64, 0).unwrap();

                        // Calculate text dimensions
                        let x_padding = 0.07 * phone_width;
                        let response_offset = 0.1 * phone_width;
                        let max_text_width = phone_width - 2.0 * x_padding - response_offset;
                         
                        // Build mixed text+emoji layout with wrapping
                        let font_name = "HostGroteskBoldExtra";
                        let font_scale = 40.0 * phone_scale; // keep prior scaling behavior
                        let emoji_target_px = 40.0 * phone_scale; // match text height visually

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
                                        let h_unscaled = dims.h; // follow existing code's vertical conversion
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
                                        let w_unscaled = if phone_scale != 0.0 { dims.w / phone_scale } else { dims.w };
                                        let h_unscaled = if phone_scale != 0.0 { 1.2 * dims.h / phone_scale } else { dims.h };
                                        // wrap if needed
                                        if (cursor_x_unscaled + w_unscaled) * phone_scale + 0.04 * phone_width  > max_text_width {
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
                                        cursor_x_unscaled += w_unscaled + 7.0 / phone_scale;
                                    }
                                }
                                Seg::Emoji(hex) => {
                                    let key = format!("/fonts/twemoji/assets/72x72/{}.png", hex);
                                    if let Some(img) = self.image_cache.try_get_or_load(ctx, &key) {
                                        let scale = emoji_target_px / img.height() as f32;
                                        let w_scaled = img.width() as f32 * scale;
                                        let h_scaled = img.height() as f32 * scale;
                                        let w_unscaled = if phone_scale != 0.0 { w_scaled / phone_scale } else { w_scaled };
                                        let h_unscaled = if phone_scale != 0.0 { h_scaled / phone_scale } else { h_scaled };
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
                        let content_height_unscaled: f32 = lines.iter().map(|l| if l.height_unscaled > 0.0 { l.height_unscaled } else { (emoji_target_px/phone_scale).max(1.0) }).sum();

                        // Calculate rectangle dimensions and position
                        let padding = 0.02 * phone_width; // Padding inside bubble (unscaled)
                        let rect_height = if is_response { content_height_unscaled + padding * 2.0 } else { content_height_unscaled + padding * 3.5 }; // Extra space for time if not optional response
                        
                        
                        
                        let rect_x: f32 = if !is_sent_by_mc {
                             x_padding // Right align for sent messages
                        } else {
                            if is_response {
                            x_padding + response_offset / 2.0 // Right align for sent messages
                            } else {
                                x_padding + response_offset
                            }
                        };

                        let message_x_start = phone_x + rect_x;
                        let message_x_end = message_x_start + max_text_width;
                        let message_y_start = phone_top_y + current_y;
                        let message_y_end = message_y_start + rect_height * phone_scale;
                        
                        // Create and draw message bubble
                        let stroke = graphics::Mesh::new_rounded_rectangle(
                            ctx,
                            graphics::DrawMode::Stroke(graphics::StrokeOptions::default().with_line_width(3.0)),
                            graphics::Rect::new(
                                message_x_start,
                                message_y_start,
                                max_text_width,
                                rect_height * phone_scale
                            ),
                            20.0, // corner radius
                            graphics::Color::new(0.3, 0.3, 0.3, 1.0),
                        )?;

                        if is_response {
                            response_detects.push(RectDetect {
                                    x: phone_x + rect_x,
                                    x_end: message_x_end,
                                    y: phone_top_y + current_y,
                                    y_end: message_y_end,
                            });
                        }
                        

                        // Draw fill rectangle
                        let fill = graphics::Mesh::new_rounded_rectangle(
                            ctx,
                            graphics::DrawMode::Fill(graphics::FillOptions::DEFAULT),
                            graphics::Rect::new(
                                message_x_start,
                                message_y_start,
                                max_text_width,
                                rect_height * phone_scale
                            ),
                            20.0, // corner radius
                            if messagecount >= real_message_count {
                                if self.phone_messages_state.optional_response_hover.is_some() && response_count == self.phone_messages_state.optional_response_hover.unwrap() {
                                    graphics::Color::new(0.2, 0.8, 0.8, 1.0) // Slightly darker gray on hover
                                } else {
                                    graphics::Color::new(0.9, 0.9, 0.9, 1.0) // Light gray for optional responses
                                }
                            } else if is_sent_by_mc {
                                graphics::Color::new(0.0, 0.5, 1.0, 1.0) //  blue for sent
                            } else {
                                graphics::Color::new(0.2, 0.2, 0.2, 1.0) // Light pink for received
                            },
                        )?;

                        // Draw both meshes
                        canvas.draw(&fill, DrawParam::default());
                        canvas.draw(&stroke, DrawParam::default());

                        // Draw laid out content
                        let mut y_accum_unscaled = padding; // start after top padding
                        for line in &lines {
                            let line_h = if line.height_unscaled > 0.0 { line.height_unscaled } else { (emoji_target_px / phone_scale).max(1.0) };
                            for item in &line.items {
                                let dest_x = message_x_start + padding + item.x_unscaled * phone_scale; //(rect_x + padding + item.x_unscaled) * phone_scale * 0.95;
                                let dest_y = phone_top_y + current_y + (y_accum_unscaled) * phone_scale;
                                match item.kind {
                                    0 => {
                                        if let Some(t) = &item.text {
                                            canvas.draw(
                                                t,
                                                DrawParam::default()
                                                    .dest([dest_x, dest_y])
                                                    .color(if is_response { graphics::Color::BLACK } else { graphics::Color::WHITE })
                                            );
                                        }
                                    }
                                    _ => {
                                        if let Some(key) = &item.emoji_key {
                                            if let Some(img) = self.image_cache.peek(key) {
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
                        
                            current_y += rect_height * phone_scale + phone_screen_height * 0.01; //rect_height + 15.0 *; // Add spacing between messages


                            // Draw message image if present
                            if let Some(image_path) = &message.image {
                                let full_path = format!("{}/{}", message.sender.to_lowercase(), image_path);
                                if let Some(images) = &self.phone_messages_state.messages_images {
                                    if let Some(message_image) = images.get(&full_path) {
                                        let image_scale = 0.5 * phone_scale; // Adjust scale as needed
                                        let scaled_height = message_image.height() as f32 * image_scale;
                                        
                                        canvas.draw(
                                            message_image,
                                            DrawParam::default()
                                                .scale([image_scale, image_scale])
                                                .dest([
                                                    if is_sent_by_mc {
                                                        phone_x + (rect_x + max_text_width - padding - message_image.width() as f32 * image_scale) * phone_scale * 0.98
                                                    } else {
                                                        phone_x + (rect_x + padding) * phone_scale * 0.92
                                                    },
                                                    phone_top_y + current_y * phone_scale
                                                ])
                                        );
                                        
                                        current_y += scaled_height + 10.0; // Add image height plus spacing
                                    }
                                }
                            }
                        } else  {
                            current_y += rect_height * phone_scale + phone_screen_height * 0.005; // Add spacing between messages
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

                    let top_name_rect = graphics::Mesh::new_rounded_rectangle(
                        ctx,
                        graphics::DrawMode::Fill(graphics::FillOptions::DEFAULT),
                        graphics::Rect::new(
                            phone_x + 0.05 * phone_width,
                            phone_top_y,
                            phone_width * 0.9,
                            name_title_height * 0.95,
                        ),
                        0.0,
                        graphics::Color::new(0.1, 0.1, 0.1, 1.0),
                    )?;
                    canvas.draw(&top_name_rect, DrawParam::default());


                    let sender_text = graphics::Text::new(
                        graphics::TextFragment::new(sender_name)
                            .scale(90.0 * phone_scale)
                            .font("MeowScript")
                            .color(graphics::Color::new(1.0, 1.0, 1.0, 1.0))
                    );
                    let text_dims = sender_text.dimensions(ctx).unwrap();

                    let small_icon_path = format!("/phone_ui/small_icons/{}.webp", sender_name.to_lowercase());
                    let small_icon = check_image_cache(&mut self.image_cache, ctx, &small_icon_path);
                
                    let icon_scale = (name_title_height - text_dims.h) / small_icon.as_ref().unwrap().height() as f32;
                    let icon_x = phone_x + (phone_width - icon_scale * small_icon.as_ref().unwrap().width() as f32) * 0.5;
                    canvas.draw(
                        *small_icon.as_ref().unwrap(),
                        DrawParam::default()
                            .scale([icon_scale, icon_scale])
                            .dest([
                                icon_x,
                                phone_top_y //+ (name_title_height - small_icon.as_ref().unwrap().height() as f32 * icon_scale) * 0.5
                            ])
                    );

                    let rect_width = text_dims.w * 1.5;  // Width of the name rectangle
                    let rect_x = phone_x + phone_width * 0.5 - rect_width * 0.5;  // X position of rectangle
                    
                    // Calculate center position for text
                    let text_x = rect_x + (rect_width - text_dims.w) * 0.5;
                    let text_y = phone_top_y + icon_scale * 0.95 * small_icon.as_ref().unwrap().height() as f32;


                    
                    // canvas.draw(&name_rect, DrawParam::default());
                    canvas.draw(
                        &sender_text,
                        DrawParam::default()
                            .color(graphics::Color::WHITE)
                            .dest([text_x, text_y])
                    );


                    }



                }


    Ok(())
    }

    fn draw_calling_app(&mut self, ctx: &mut Context, canvas: &mut graphics::Canvas, phone_scale: f32, phone_x: f32, y_offset: f32, phone_width: f32) -> GameResult {
        if self.selected_phone_book_character.is_some() {

            let character = self.selected_phone_book_character.clone().unwrap();

            let phone_image = check_image_cache(&mut self.image_cache, ctx, format!("/phone_ui/calling/icons/{}.png", character.to_lowercase()).as_str());
            
            let icon_scale = (phone_width) / 512.0;


            canvas.draw(
                *phone_image.as_ref().unwrap(),
                DrawParam::default()
                    .scale([icon_scale, icon_scale])
                    .dest([phone_x, y_offset])
            );

            let stats_width = phone_width * 0.85;
            let stats_x = phone_x + 0.075 * phone_width;

            let stats_height = phone_width * 0.225;
            let stats_y = y_offset + icon_scale * 518.0;


            let stats_rect = graphics::Mesh::new_rounded_rectangle(
                ctx,
                graphics::DrawMode::Fill(graphics::FillOptions::DEFAULT),
                graphics::Rect::new(
                    stats_x,
                    stats_y,
                    stats_width,
                    stats_height
                ),
                25.0,
                graphics::Color::new(0.3, 0.5, 0.9, 0.8),
            )?;

            
            // Add stroke around the rectangle
            let stats_rect_stroke = graphics::Mesh::new_rounded_rectangle(
                ctx,
                graphics::DrawMode::Stroke(graphics::StrokeOptions::default().with_line_width(2.0)),
                graphics::Rect::new(
                    stats_x,
                    stats_y,
                    stats_width,
                    stats_height
                ),
                25.0,
                graphics::Color::new(1.0, 1.0, 1.0, 1.0),
            )?;

            canvas.draw(&stats_rect, DrawParam::default());
            canvas.draw(&stats_rect_stroke, DrawParam::default());
            
            let character_stats = self.player.character_stats.characters.get(&character).unwrap();
        


            const STATS: [&str; 4] = ["Love", "Submissiveness", "Lust", "Energy"];
            let stats_numbers: Vec<i32> = vec![
                character_stats.change_stats.love,
                character_stats.change_stats.submissiveness,
                character_stats.change_stats.lust,
                character_stats.change_stats.energy,
            ];
            const STATS_RECT_FILL_COLORS: [graphics::Color; 4] = [
                graphics::Color::new(1.0, 0.5, 0.9, 0.4), // Pink for Love
                graphics::Color::new(0.5, 0.8, 1.0, 0.4), // Light Blue for Submissiveness
                graphics::Color::new(1.0, 0.7, 0.3, 0.4), // Orange for Lust
                graphics::Color::new(0.3, 1.0, 0.5, 0.4), // Light Green for Energy
            ];

            let stat_padding_x = 0.03 * stats_width;
            let stat_width = (stats_width - stat_padding_x * 3.0) / 2.0;


            let stat_padding_y = 0.04 * stats_height;
            let stat_height = (stats_height - stat_padding_y * 3.0) / 2.0;

            for (i, stat) in STATS.iter().enumerate() {

                let col = i % 2;
                let row = i / 2;

                let x_stat = stats_x + stat_padding_x + (stat_width + stat_padding_x) * col as f32;
                let y_stat =  stats_y + stat_padding_y + (stat_height + stat_padding_y) * row as f32;

                let image = check_image_cache(&mut self.image_cache, ctx, format!("/phone_ui/icons/{}.png", stat.to_lowercase()).as_str());


                let stats_rect = graphics::Mesh::new_rounded_rectangle(
                    ctx,
                    graphics::DrawMode::Fill(graphics::FillOptions::DEFAULT),
                    graphics::Rect::new(
                        x_stat,
                        y_stat,
                        stat_width,
                        stat_height
                    ),
                    25.0, // rounded corner radius
                    STATS_RECT_FILL_COLORS[i], 
                )?;

                canvas.draw(&stats_rect, DrawParam::default());


                let mut fill_color = STATS_RECT_FILL_COLORS[i];
                fill_color.a = 1.0;
                let stats_rect_fill = graphics::Mesh::new_rounded_rectangle(
                    ctx,
                    graphics::DrawMode::Fill(graphics::FillOptions::DEFAULT),
                    graphics::Rect::new(
                        x_stat,
                        y_stat,
                        stat_width,
                        stat_height
                    ),
                    25.0, // rounded corner radius
                    if stats_numbers[i] <= 10 { graphics::Color::new(1.0, 0.0, 0.0, 0.9) } else if stats_numbers[i] >= 90 { graphics::Color::GREEN } else { fill_color }, 
                )?;

                canvas.draw(&stats_rect_fill, DrawParam::default());

                

                // Add stroke around the rectangle
                let stats_rect_stroke = graphics::Mesh::new_rounded_rectangle(
                    ctx,
                    graphics::DrawMode::Stroke(graphics::StrokeOptions::default().with_line_width(2.0)),
                    graphics::Rect::new(
                        x_stat,
                        y_stat,
                        stat_width,
                        stat_height
                    ),
                    25.0, // rounded corner radius
                    graphics::Color::new(1.0, 1.0, 1.0, 1.0),
                )?;

                canvas.draw(&stats_rect_stroke, DrawParam::default());

                let image_scale = 0.9 * stat_height / (image.as_ref().unwrap().height() as f32);
                let image_width = image.as_ref().unwrap().width() as f32 * image_scale;
                canvas.draw(*image.as_ref().unwrap(), DrawParam::default()
                    .scale([image_scale, image_scale])
                    .dest([x_stat + stat_padding_x, y_stat + 0.05 * image_scale * (image.as_ref().unwrap().height() as f32)])
                    .color([1.0, 1.0, 1.0, 1.0]));

                let love_text = graphics::Text::new(graphics::TextFragment::new(&format!("{} %", stats_numbers[i])).scale(124.0 * phone_scale).font(STATS_FONT));
                canvas.draw(&love_text, DrawParam::default().color(if stats_numbers[i] <= 10 { graphics::Color::RED } else if stats_numbers[i] >= 90 { graphics::Color::GREEN } else { graphics::Color::WHITE }).dest([x_stat + 2.0 * stat_padding_x + image_width, y_stat - stat_height * 0.1]));
            }


            let money_y = stats_y + stats_height + stat_padding_y * 2.0;

            let money_stats_rect = graphics::Mesh::new_rounded_rectangle(
                ctx,
                graphics::DrawMode::Fill(graphics::FillOptions::DEFAULT),
                graphics::Rect::new(
                    stats_x,
                    money_y,
                    stats_width,
                    stat_height
                ),
                10.0, // rounded corner radius
                graphics::Color::new(0.0, 0.4, 0.0, 0.65), 
            )?;
            canvas.draw(&money_stats_rect, DrawParam::default());

            let money_stats_rect_stroke = graphics::Mesh::new_rounded_rectangle(
                ctx,
                graphics::DrawMode::Stroke(graphics::StrokeOptions::default().with_line_width(2.0)),
                graphics::Rect::new(
                    stats_x,
                    money_y,
                    stats_width,
                    stat_height
                ),
                10.0, // rounded corner radius
                graphics::Color::new(1.0, 1.0, 1.0, 1.0),
            )?;

            canvas.draw(&money_stats_rect_stroke, DrawParam::default());

            let money_image = check_image_cache(&mut self.image_cache, ctx, "/phone_ui/icons/money.png");
            let image_scale = 0.9 * stat_height / (money_image.as_ref().unwrap().height() as f32);
            let image_width = money_image.as_ref().unwrap().width() as f32 * image_scale;
            canvas.draw(*money_image.as_ref().unwrap(), DrawParam::default()
                .scale([image_scale, image_scale])
                .dest([stats_x + 2.0 * stat_padding_x, money_y + 0.05 * image_scale * (money_image.as_ref().unwrap().height() as f32)])
                .color([1.0, 1.0, 1.0, 1.0]));


            //    let money = graphics::Text::new(graphics::TextFragment::new(&format!("${}", stats_numbers[i])).scale(124.0 * phone_scale).font(STATS_FONT));
            let money_text = graphics::TextFragment::new(&format!("Not Working")).scale(104.0 * phone_scale).font(STATS_FONT);
            let money: graphics::Text = graphics::Text::new(money_text);
            let money_width = money.dimensions(ctx).map_or(0.0, |rect| rect.w);

            canvas.draw(&money, DrawParam::default().color(graphics::Color::RED).dest([stats_x + 0.5 * stats_width - 0.5 * money_width, money_y - stat_height * 0.1]));
            // if character_stats.working.is_some() {
            //     let working_text = graphics::Text::new(graphics::TextFragment::new(&format!("{}", character_stats.working.as_ref().unwrap())).scale(100.0 * phone_scale).font("HostGroteskBoldRegular"));
            //     canvas.draw(&working_text, DrawParam::default().color(graphics::Color::WHITE).dest([phone_x + 1735.0 * phone_scale, phone_y + 1655.0 * phone_scale]));
            // } else {
            //     let working_text = graphics::Text::new(graphics::TextFragment::new("Not set to work").scale(100.0 * phone_scale).font("HostGroteskBoldRegular"));
            //     canvas.draw(&working_text, DrawParam::default().color(graphics::Color::WHITE).dest([phone_x + 1735.0 * phone_scale, phone_y + 1655.0 * phone_scale]));
            // }




        } else {




            let icon_scale = 0.775 * (phone_width) / (PHONEBOOK_IMAGES_PER_ROW as f32 * 512.0);
            let icon_width = 512.0 * icon_scale;
            let icon_height = 512.0 * icon_scale;
            let padding_x: f32 = (phone_width - 2.0 * icon_width) * 0.3333;
            // Calculate dimensions for the name rectangle
            let label_width = 512.0 * icon_scale;
            let label_height = 60.0 * icon_scale;
            
            let padding_y: f32 = 0.5 * label_height;


            let mut phone_book_page_map: Vec<(f32, f32, f32, f32, String)> = Vec::new();

            let phone_book_images = self.phone_book_images.get(&self.calling_active_page);
            if let Some(page) = phone_book_images {
                for (i, phone_book_image) in page.iter().enumerate() {

                    let scaled_offset_x = phone_book_image.col_x * (icon_width + padding_x) + padding_x;
                    let scaled_offset_y = phone_book_image.row_y * (512.0 * icon_scale + label_height + padding_y);
                    
                    
                    let phone_image = check_image_cache(&mut self.image_cache, ctx, format!("/phone_ui/calling/icons/{}.png", &phone_book_image.name.to_lowercase()).as_str());

                    // canvas.draw(
                    //     *phone_image.as_ref().unwrap(),
                    //     DrawParam::default()
                    //         .scale([icon_scale, icon_scale])
                    //         .dest([phone_x + scaled_offset_x, y_offset + scaled_offset_y]),
                    // );

                    // Draw hover image if applicable
                    let hover = if self.phone_book_hover.is_some() && self.phone_book_hover.as_ref().unwrap() == &phone_book_image.name {
                        true
                    } else {
                        false
                    };
                    draw_image_with_optional_hover(canvas, 
                        &self.shaders.glow_shader, 
                        *phone_image.as_ref().unwrap(),
                        icon_scale, 
                        icon_scale, 
                        phone_x + scaled_offset_x, 
                        y_offset + scaled_offset_y, 
                        hover, 
                        20.0 * icon_scale, graphics::Color::new(1.0, 1.0, 1.0, 1.0), graphics::Color::new(1.2, 1.2, 1.2, 1.0));
                    
                        

                    let name_rect_y = y_offset + scaled_offset_y + icon_height + padding_y * 0.5;
                    let name_rect = graphics::Mesh::new_rounded_rectangle(
                        ctx,
                        graphics::DrawMode::Fill(graphics::FillOptions::DEFAULT),
                        graphics::Rect::new(
                            phone_x + scaled_offset_x,
                            name_rect_y, // Position just below the image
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
                            phone_x + scaled_offset_x,
                            name_rect_y, // Position just below the image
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
                            .scale(64.0 * icon_scale)
                            .font("HostGroteskBoldRegular")
                    );
                    
                    // Get text dimensions to center it in the rect
                    let text_dims = contact_name.dimensions(ctx).unwrap_or(graphics::Rect::new(0.0, 0.0, 0.0, 0.0));
                    
                    canvas.draw(
                        &contact_name,
                        DrawParam::default()
                            .color(graphics::Color::WHITE)
                            .dest([
                                phone_x + scaled_offset_x + (label_width - text_dims.w) / 2.0,
                                name_rect_y + (label_height - text_dims.h) / 2.0
                            ])
                    );

                    phone_book_page_map.push((
                        phone_x + scaled_offset_x,
                        phone_x + scaled_offset_x + icon_width,
                        y_offset + scaled_offset_y,
                        name_rect_y + label_height,
                        phone_book_image.name.clone(),
                    ));


                    
                }
                self.phone_state_config.calling_app_config.phone_book_page_map = phone_book_page_map;
            }
        }

        Ok(())
    }


    // Preferences and game actions panel. Rects for hit-testing are rebuilt every draw into
    // settings_menu_items.
    fn draw_settings_menu(&mut self, ctx: &mut Context, canvas: &mut graphics::Canvas) -> GameResult {
        let window_size = ctx.gfx.window().inner_size();
        let (viewport_width, viewport_height, offset_x, offset_y) =
            self.current_state.get_scaled_dimensions(window_size.width as f32, window_size.height as f32);

        let panel_w = viewport_width * 0.34;
        let row_h = viewport_height * 0.055;
        let pad = row_h * 0.5;
        let rows = 9.2; // preferences plus three rows of save/load/menu actions
        let panel_h = pad * 2.0 + row_h * (rows + 0.5);
        let panel_x = offset_x + (viewport_width - panel_w) * 0.5;
        let panel_y = offset_y + (viewport_height - panel_h) * 0.5;

        // Dim the scene behind the panel.
        let dim = graphics::Mesh::new_rectangle(
            ctx,
            graphics::DrawMode::fill(),
            graphics::Rect::new(offset_x, offset_y, viewport_width, viewport_height),
            Color::new(0.0, 0.0, 0.0, 0.45),
        )?;
        canvas.draw(&dim, DrawParam::default());

        let panel_rect = graphics::Rect::new(panel_x, panel_y, panel_w, panel_h);
        let mut panel_style = PanelStyle::glossy(
            Color::new(0.10, 0.07, 0.13, 0.94),
            Color::new(0.78, 0.66, 0.88, 0.95),
        );
        panel_style.gloss = 0.10;
        panel_style.shadow_alpha = 0.48;
        panel_style.shadow_offset = row_h * 0.12;
        draw_panel(ctx, canvas, panel_rect, row_h * 0.35, &panel_style)?;

        self.settings_menu_items.clear();
        let s = settings::settings();
        let text_size = row_h * 0.52;
        let mut y = panel_y + pad;

        // Title row + close button.
        draw_text_with_stroke(
            canvas, "Settings", "HostGroteskBoldRegular", text_size * 1.25, 1.0,
            panel_x + pad, y,
            Color::new(1.0, 1.0, 1.0, 1.0), Color::new(0.0, 0.0, 0.0, 1.0),
        )?;
        let close_size = row_h * 0.7;
        let close_rect = graphics::Rect::new(panel_x + panel_w - pad - close_size, y, close_size, close_size);
        let close_hovered = interaction::is_hovered("settings:close");
        let mut close_style = PanelStyle::glossy(
            if close_hovered { Color::new(0.68, 0.12, 0.18, 1.0) } else { Color::new(0.25, 0.16, 0.30, 0.92) },
            if close_hovered { Color::new(1.0, 0.58, 0.62, 1.0) } else { Color::new(0.72, 0.62, 0.82, 0.9) },
        );
        close_style.border_width = if close_hovered { 3.0 } else { 2.0 };
        close_style.shadow_offset = if close_hovered { 5.0 } else { 3.0 };
        draw_panel(ctx, canvas, close_rect, close_size * 0.28, &close_style)?;
        draw_centralized_text_with_stroke(
            ctx, canvas, "X", "HostGroteskBoldRegular", text_size * 1.05,
            close_rect.x + close_rect.w / 2.0, close_rect.y + close_size * 0.06,
            Color::WHITE, Color::BLACK,
        )?;
        self.settings_menu_items.push((close_rect, SettingsMenuItem::Close));
        interaction::register("settings:close", close_rect);
        y += row_h * 1.3;

        // Volume slider row.
        draw_text_with_stroke(
            canvas, "Music volume", "HostGroteskBoldRegular", text_size, 1.0,
            panel_x + pad, y,
            Color::new(1.0, 1.0, 1.0, 1.0), Color::new(0.0, 0.0, 0.0, 1.0),
        )?;
        let track_x = panel_x + panel_w * 0.45;
        let track_w = panel_w - (track_x - panel_x) - pad;
        let slider_h = row_h * 0.55;
        let slider_rect = graphics::Rect::new(track_x, y + (row_h - slider_h) * 0.4, track_w, slider_h);
        self.volume_slider.set_rect(slider_rect);
        self.volume_slider.draw(ctx, canvas)?;
        // Dev-api clicking the center sets 50% volume (click-to-set semantics).
        interaction::register("settings:volume", slider_rect);
        y += row_h * 1.15;

        // Toggle rows.
        let toggles = [
            ("Skip stops at choices", s.skip_stops_at_choices, SettingsMenuItem::ToggleSkipStopsAtChoices, "settings:skip_choices"),
            ("Skip stops at movies", s.skip_stops_at_movies, SettingsMenuItem::ToggleSkipStopsAtMovies, "settings:skip_movies"),
            ("Fullscreen", s.fullscreen, SettingsMenuItem::ToggleFullscreen, "settings:fullscreen"),
        ];
        for (label, on, item, owner_id) in toggles {
            let row_rect = graphics::Rect::new(panel_x + pad, y, panel_w - 2.0 * pad, row_h);
            draw_text_with_stroke(
                canvas, label, "HostGroteskBoldRegular", text_size, 1.0,
                panel_x + pad, y,
                Color::WHITE, Color::BLACK,
            )?;
            let box_size = row_h * 0.6;
            let base_box_rect = graphics::Rect::new(
                panel_x + panel_w - pad - box_size,
                y + row_h * 0.08,
                box_size,
                box_size,
            );
            let hovered = interaction::is_hovered(owner_id);
            let grow = if hovered { box_size * 0.08 } else { 0.0 };
            let box_rect = graphics::Rect::new(
                base_box_rect.x - grow,
                base_box_rect.y - grow,
                base_box_rect.w + grow * 2.0,
                base_box_rect.h + grow * 2.0,
            );
            let mut check_style = PanelStyle::glossy(
                if on {
                    if hovered { Color::new(1.0, 0.80, 0.30, 1.0) } else { Color::new(0.9, 0.68, 0.24, 1.0) }
                } else if hovered {
                    Color::new(0.32, 0.24, 0.38, 1.0)
                } else {
                    Color::new(0.16, 0.11, 0.20, 0.92)
                },
                if hovered { Color::WHITE } else { Color::new(0.85, 0.78, 0.92, 0.9) },
            );
            check_style.border_width = if hovered { 3.0 } else { 2.0 };
            check_style.shadow_alpha = if hovered { 0.42 } else { 0.22 };
            check_style.shadow_offset = if hovered { 5.0 } else { 3.0 };
            draw_panel(ctx, canvas, box_rect, box_rect.w * 0.24, &check_style)?;
            if on {
                let check = graphics::Mesh::new_line(
                    ctx,
                    &[
                        [box_rect.x + box_rect.w * 0.22, box_rect.y + box_rect.h * 0.53],
                        [box_rect.x + box_rect.w * 0.43, box_rect.y + box_rect.h * 0.74],
                        [box_rect.x + box_rect.w * 0.80, box_rect.y + box_rect.h * 0.28],
                    ],
                    if hovered { 4.5 } else { 3.5 },
                    Color::new(0.15, 0.08, 0.18, 1.0),
                )?;
                canvas.draw(&check, DrawParam::default());
            }
            // Keep the whole row clickable, but limit hover ownership to the checkbox itself.
            self.settings_menu_items.push((row_rect, item));
            interaction::register(owner_id, base_box_rect);
            y += row_h * 1.15;
        }

        // Game actions are shared here so they are reachable from World, Tilemap, and any other
        // gameplay state that uses the top-right settings overlay.
        y += row_h * 0.1;
        let action_gap = row_h * 0.25;
        let action_h = row_h * 0.78;
        let action_w = (panel_w - pad * 2.0 - action_gap) / 2.0;
        for (left, right) in [
            (
                ("Save", SettingsMenuItem::Save, "settings:save"),
                ("Quick Save", SettingsMenuItem::QuickSave, "settings:quick_save"),
            ),
            (
                ("Load", SettingsMenuItem::Load, "settings:load"),
                ("Quick Load", SettingsMenuItem::QuickLoad, "settings:quick_load"),
            ),
        ] {
            for (column, (label, item, owner_id)) in [left, right].into_iter().enumerate() {
                let hovered = interaction::is_hovered(owner_id);
                let rect = graphics::Rect::new(
                    panel_x + pad + column as f32 * (action_w + action_gap),
                    y,
                    action_w,
                    action_h,
                );
                let mut button_style = PanelStyle::glossy(
                    if hovered { Color::new(0.46, 0.28, 0.55, 1.0) } else { Color::new(0.27, 0.17, 0.32, 0.96) },
                    if hovered { Color::new(0.98, 0.82, 1.0, 1.0) } else { Color::new(0.68, 0.53, 0.78, 0.9) },
                );
                button_style.border_width = if hovered { 3.0 } else { 2.0 };
                button_style.gloss = if hovered { 0.24 } else { 0.13 };
                button_style.shadow_alpha = if hovered { 0.48 } else { 0.28 };
                button_style.shadow_offset = if hovered { 6.0 } else { 4.0 };
                draw_panel(ctx, canvas, rect, action_h * 0.25, &button_style)?;
                draw_centralized_text_with_stroke(
                    ctx, canvas, label, "HostGroteskBoldRegular", text_size * 0.88,
                    rect.x + rect.w / 2.0, rect.y + action_h * 0.13,
                    if hovered { Color::new(1.0, 0.94, 0.68, 1.0) } else { Color::WHITE },
                    Color::BLACK,
                )?;
                self.settings_menu_items.push((rect, item));
                interaction::register(owner_id, rect);
            }
            y += action_h + row_h * 0.18;
        }

        let menu_rect = graphics::Rect::new(panel_x + pad, y, panel_w - pad * 2.0, action_h);
        let menu_hovered = interaction::is_hovered("settings:menu");
        let mut menu_style = PanelStyle::glossy(
            if menu_hovered { Color::new(0.64, 0.18, 0.24, 1.0) } else { Color::new(0.38, 0.14, 0.18, 0.96) },
            if menu_hovered { Color::new(1.0, 0.68, 0.72, 1.0) } else { Color::new(0.78, 0.42, 0.48, 0.95) },
        );
        menu_style.border_width = if menu_hovered { 3.0 } else { 2.0 };
        menu_style.gloss = if menu_hovered { 0.22 } else { 0.12 };
        menu_style.shadow_alpha = if menu_hovered { 0.5 } else { 0.3 };
        menu_style.shadow_offset = if menu_hovered { 6.0 } else { 4.0 };
        draw_panel(ctx, canvas, menu_rect, action_h * 0.25, &menu_style)?;
        draw_centralized_text_with_stroke(
            ctx, canvas, "Main Menu", "HostGroteskBoldRegular", text_size * 0.88,
            menu_rect.x + menu_rect.w / 2.0, menu_rect.y + action_h * 0.13,
            if menu_hovered { Color::new(1.0, 0.92, 0.65, 1.0) } else { Color::WHITE },
            Color::BLACK,
        )?;
        self.settings_menu_items.push((menu_rect, SettingsMenuItem::Menu));
        interaction::register("settings:menu", menu_rect);

        Ok(())
    }

    fn handle_settings_menu_click(&mut self, ctx: &mut Context, x: f32, y: f32) -> GameResult {
        // Slider first: a hit snaps the value to the click point and starts a drag
        // (mouse_motion/mouse_up continue it; the value persists on release).
        if self.volume_slider.mouse_down(x, y) {
            self.background_music.background_music.set_volume(self.volume_slider.value());
            return Ok(());
        }

        let mut clicked: Option<(graphics::Rect, SettingsMenuItem)> = None;
        for (rect, item) in &self.settings_menu_items {
            if rect.contains([x, y]) {
                clicked = Some((*rect, item.clone()));
                break;
            }
        }
        match clicked {
            Some((_, SettingsMenuItem::Save)) => {
                self.settings_menu_open = false;
                let dialogue = self.current_state.as_any().downcast_ref::<DialogueState>()
                    .map(|state| state.to_saved_dialogue());
                self.pending_capture = Some(CaptureRequest::OpenSaveMenu { dialogue });
            }
            Some((_, SettingsMenuItem::QuickSave)) => {
                self.settings_menu_open = false;
                let dialogue = self.current_state.as_any().downcast_ref::<DialogueState>()
                    .map(|state| state.to_saved_dialogue());
                self.pending_capture = Some(CaptureRequest::QuickSave { dialogue });
            }
            Some((_, SettingsMenuItem::Load)) => {
                self.settings_menu_open = false;
                self.dialogue_resume = self.current_state.as_any().downcast_ref::<DialogueState>()
                    .map(|state| state.to_saved_dialogue());
                self.transition_state(ctx, GameStateType::SaveLoadMenu { save_mode: false })?;
            }
            Some((_, SettingsMenuItem::QuickLoad)) => {
                self.settings_menu_open = false;
                let quicksave_path = std::path::PathBuf::from(format!(
                    "saves/{}.save", player::QUICKSAVE_STEM
                ));
                if quicksave_path.exists() {
                    self.transition_state(ctx, GameStateType::LoadSave(quicksave_path))?;
                } else {
                    println!("no quicksave to load");
                }
            }
            Some((_, SettingsMenuItem::Menu)) => {
                self.settings_menu_open = false;
                self.player.in_dialogue = false;
                self.transition_state(ctx, GameStateType::HomePageState)?;
            }
            Some((_, SettingsMenuItem::ToggleSkipStopsAtChoices)) => {
                settings::update_settings(|s| s.skip_stops_at_choices = !s.skip_stops_at_choices);
            }
            Some((_, SettingsMenuItem::ToggleSkipStopsAtMovies)) => {
                settings::update_settings(|s| s.skip_stops_at_movies = !s.skip_stops_at_movies);
            }
            Some((_, SettingsMenuItem::ToggleFullscreen)) => {
                let fullscreen = !settings::settings().fullscreen;
                settings::update_settings(|s| s.fullscreen = fullscreen);
                let mode = if fullscreen { ggez::conf::FullscreenType::Desktop } else { ggez::conf::FullscreenType::Windowed };
                let _ = ctx.gfx.set_fullscreen(mode);
            }
            Some((_, SettingsMenuItem::Close)) => {
                self.settings_menu_open = false;
                // Without a cooldown, a click that lands on the settings icon closes the panel
                // here and instantly reopens it via the polled click check in mouse_motion.
                self.time_click_cooldown = 0.5;
            }
            None => {
                // Click outside the panel closes it.
                self.settings_menu_open = false;
                self.time_click_cooldown = 0.5;
            }
        }
        self.dirty = true;
        Ok(())
    }

    // Dev overlay: a hint line normally, the full state-specific shortcut list while CTRL is held.
    fn draw_dev_overlay(&mut self, ctx: &mut Context, canvas: &mut graphics::Canvas) -> GameResult {
        let ctrl_held = ctx.keyboard.is_key_pressed(KeyCode::LControl) || ctx.keyboard.is_key_pressed(KeyCode::RControl);

        let mut lines: Vec<&str> = Vec::new();
        if !ctrl_held {
            lines.push("DEV  |  hold CTRL for dev shortcuts");
        } else {
            lines.push("DEV SHORTCUTS");
            if self.current_state.as_any().is::<TileMapState>() {
                lines.push("Shift+W/S: scale hovered tile type");
                lines.push("Shift+arrows: nudge hovered tile type");
                lines.push("Ctrl+S: save tile settings");
                lines.push("Ctrl+M: export map to JSON");
                lines.push("Ctrl+L: reload map from JSON");
            } else if self.current_state.as_any().is::<DialogueState>() {
                lines.push("W/S: scale character image");
                lines.push("arrows: move character image");
                lines.push("script hot reload: save the .txt (auto)");
            } else if self.current_state.as_any().is::<WorldState>() {
                lines.push("arrows/WASD: move selected character or gateway");
                lines.push("Ctrl+S: save positions");
                lines.push("Esc: deselect");
            }
            lines.push("Ctrl+click settings icon: preferences");
        }

        let window_size = ctx.gfx.window().inner_size();
        let (_vw, viewport_height, offset_x, offset_y) =
            self.current_state.get_scaled_dimensions(window_size.width as f32, window_size.height as f32);
        let text_size = (viewport_height * 0.022).max(14.0);
        let line_gap = text_size * 1.25;
        let x = offset_x + text_size * 0.8;
        let mut y = offset_y + viewport_height - line_gap * (lines.len() as f32) - text_size;

        let bg = graphics::Mesh::new_rounded_rectangle(
            ctx,
            graphics::DrawMode::fill(),
            graphics::Rect::new(x - text_size * 0.4, y - text_size * 0.4,
                text_size * 22.0, line_gap * lines.len() as f32 + text_size * 0.6),
            6.0,
            Color::new(0.0, 0.0, 0.0, 0.55),
        )?;
        canvas.draw(&bg, DrawParam::default());

        for line in lines {
            draw_text_with_stroke(
                canvas, line, "HostGroteskBoldRegular", text_size, 0.8,
                x, y,
                Color::new(0.6, 1.0, 0.6, 1.0), Color::new(0.0, 0.0, 0.0, 1.0),
            )?;
            y += line_gap;
        }
        Ok(())
    }

    fn draw_ui(
        &mut self,
        ctx: &mut Context,
        canvas: &mut graphics::Canvas,
    ) -> GameResult {
        let window_size = ctx.gfx.window().inner_size();
        let window_width = window_size.width as f32;
        let window_height = window_size.height as f32;
        
        // Get scaled dimensions
        let (viewport_width, viewport_height, offset_x, offset_y) = 
            self.current_state.get_scaled_dimensions(window_width, window_height);
        
        // Calculate scaling factors
        let scale_x = viewport_width / BACKGROUND_WIDTH as f32;
        let scale_y = viewport_height / BACKGROUND_HEIGHT as f32;

        self.draw_top_left_stats(ctx, canvas)?;


        let phone_background_image = check_image_cache(&mut self.image_cache, ctx, &format!("/phone_ui/backgrounds/{}.png", self.player.phone_state.active_background));


        let phone_scale = if self.phone_state_config.in_phone { scale_x * 1.15 } else { scale_x * 0.3 };
        let phone_offset_y = if self.phone_state_config.in_phone {  offset_y - 0.06 * viewport_height } else { offset_y + viewport_height * 0.73 };
        
        let width = phone_background_image.as_ref().unwrap().width() as f32 * phone_scale;
        let phone_x = if self.phone_state_config.in_phone { offset_x + 0.5 * viewport_width - width * 0.5 } else { offset_x + width * 0.02 };

        if !self.phone_state_config.in_phone {
            self.phone_state_config.phone.position = None;
            self.phone_state_config.phone.small_phone_position = Some(PhoneLocation {
                x: phone_x,
                y: phone_offset_y,
                width,
                height: phone_background_image.as_ref().unwrap().height() as f32 * phone_scale,
            });
        } else {
            self.phone_state_config.phone.small_phone_position = None;
            self.phone_state_config.phone.position = Some(PhoneLocation {
                x: phone_x,
                y: phone_offset_y,
                width,
                height: phone_background_image.as_ref().unwrap().height() as f32 * phone_scale,
            });
        }


        let hovered = !self.phone_state_config.in_phone && self.phone_state_config.small_phone_hover;

        let mut draw_background = true;
        if let Some(in_app) = self.phone_state_config.in_app.clone() {



            let background_color = match &in_app {
            PhoneApp::Bank => None,
            PhoneApp::Messages => graphics::Color::new(0.0, 0.0, 0.0, 1.0).into(),
            PhoneApp::Calling => graphics::Color::new(0.85, 0.85, 0.85, 0.7).into(),
            PhoneApp::Gallery => graphics::Color::new(0.95, 0.95, 0.95, 1.0).into(),
            PhoneApp::Save => None,
            PhoneApp::Progress => graphics::Color::new(0.95, 0.95, 0.95, 1.0).into(),
            PhoneApp::MeatMarket => None,
            PhoneApp::SlaveTok => None,
            };
            if background_color.is_some() && background_color.unwrap().a == 1.0 {
                draw_background = false;
            }

            if let Some(color) = background_color {
                let background_rect = graphics::Mesh::new_rectangle(
                    ctx,
                    graphics::DrawMode::Fill(graphics::FillOptions::DEFAULT),
                    graphics::Rect::new(
                        phone_x + 0.05 * width,
                        0.08 * viewport_height + offset_y,
                        width * 0.91,
                        0.8 * viewport_height
                        
                    ),
                    color,
                )?;

                if draw_background {
                    canvas.draw(*phone_background_image.as_ref().unwrap(), DrawParam::new()
                        .scale([phone_scale, phone_scale])
                        .dest([phone_x, phone_offset_y])
                        .color([1.0, 1.0, 1.0, 1.0]));
                }

                canvas.draw(&background_rect, DrawParam::default());

            }
        } else {
            canvas.draw(*phone_background_image.as_ref().unwrap(), DrawParam::new()
                .scale([phone_scale, phone_scale])
                .dest([phone_x, phone_offset_y])
                .color([1.0, 1.0, 1.0, 1.0]));
        }
        let phone_top_y = phone_offset_y + 0.04 * viewport_height;

        if !self.phone_message_notifications_alerts.is_empty() {
            draw_phone_message_notifications(
                ctx, 
                canvas, 
                &mut self.image_cache, 
                phone_x,
                phone_top_y,
                width,
                &self.phone_message_notifications_alerts)?;
            }

        let phone_image = check_image_cache(&mut self.image_cache, ctx, "/phone_ui/phone.png");


        draw_image_with_optional_hover(canvas, &self.shaders.glow_shader, *phone_image.as_ref().unwrap(), phone_scale, phone_scale, phone_x, phone_offset_y, hovered, 5.0, graphics::Color::new(1.0, 1.0, 1.0, 1.0), graphics::Color::new(1.2, 1.2, 1.2, 1.0));


        if self.phone_state_config.in_app.is_none() && self.phone_message_notifications_alerts.is_empty() {
            let app_scale = phone_scale;
            let app_width = app_scale * 256.0;
            let mid_padding = app_width * 0.08;

            let side_padding = (width - 2.0 * mid_padding - 3.0 * app_width) * 0.5;

            let mut home_app_hover_map: Vec<(f32, f32, f32, f32, usize)> = Vec::new();
            let mut app_x = side_padding + phone_x;
            let mut app_y = phone_offset_y + 360.0 * phone_scale;
            for (i, app_icon) in HOME_APPS_PHONE_STRINGS.iter().enumerate() {
                let app_image = check_image_cache(&mut self.image_cache, ctx, &format!("/phone_ui/home_icons/{}.png", app_icon));
                if i > 0 && i % 3 == 0 {
                    app_x = side_padding + phone_x;
                    app_y += app_width + mid_padding;
                }

                let app_hovered = self.phone_state_config.phone_button_hover.is_some() && self.phone_state_config.phone_button_hover.as_ref().unwrap() == &i;


                draw_image_with_optional_hover(canvas, &self.shaders.glow_shader, app_image.as_ref().unwrap(), app_scale, app_scale, app_x, app_y, app_hovered, 10.0, graphics::Color::new(1.0, 1.0, 1.0, 1.0), graphics::Color::new(1.2, 1.2, 1.2, 1.0));



                home_app_hover_map.push((app_x, app_x + app_width, app_y, app_y + app_width, i));
                app_x += app_width + mid_padding;

            }

            self.phone_state_config.home_app_hover_map = home_app_hover_map;
        }

        let home_x = phone_x + width * 0.5 - 256.0 * phone_scale * 0.5;
        let home_y = phone_offset_y + 0.9 * viewport_height;

        let forward_x = phone_x + width * 0.645;
        let back_x = phone_x + width * 0.105;

        let arrows_y = phone_offset_y + 0.898 * viewport_height;

        self.phone_state_config.phone_physical_buttons_state.phone_physical_buttons_locations = vec![
            (PhysicalButtons::Home, PhoneLocation {
                x: home_x,
                width: 256.0 * phone_scale,
                y: home_y,
                height: 128.0 * phone_scale,
            }),
            (PhysicalButtons::Forward, PhoneLocation {
                x: forward_x,
                width: 256.0 * phone_scale,
                y: arrows_y,
                height: 128.0 * phone_scale,
            }),
                (PhysicalButtons::Back, PhoneLocation {
                x: back_x,
                width: 256.0 * phone_scale,
                y: arrows_y,
                height: 128.0 * phone_scale,
            }),
        ];

        if let Some(hover) = &self.phone_state_config.phone_physical_buttons_state.phone_physical_button_hover {
            match hover {
                PhysicalButtons::Home => {
                    // draw home button hover
                    let home_button_image = check_image_cache(&mut self.image_cache, ctx, "/phone_ui/physical_phone_buttons/home.png");
                    draw_image_with_optional_hover(canvas, &self.shaders.glow_shader, home_button_image.as_ref().unwrap(), phone_scale, phone_scale, home_x, home_y, true, 3.0, graphics::Color::new(1.0, 1.0, 1.0, 1.0), graphics::Color::new(1.2, 1.2, 1.2, 1.0));

                },
                PhysicalButtons::Forward => {
                    // draw forward button hover
                    let forward_button_image = check_image_cache(&mut self.image_cache, ctx, "/phone_ui/physical_phone_buttons/forward.png");
                    draw_image_with_optional_hover(canvas, &self.shaders.glow_shader, forward_button_image.as_ref().unwrap(), phone_scale, phone_scale, forward_x, arrows_y, true, 5.0, graphics::Color::new(1.0, 1.0, 1.0, 1.0), graphics::Color::new(1.2, 1.2, 1.2, 1.0));

                },
                PhysicalButtons::Back => {
                    // draw back button hover
                    let back_button_image = check_image_cache(&mut self.image_cache, ctx, "/phone_ui/physical_phone_buttons/back.png");
                    draw_image_with_optional_hover(canvas, &self.shaders.glow_shader, back_button_image.as_ref().unwrap(), phone_scale, phone_scale, back_x, arrows_y, true, 5.0, graphics::Color::new(1.0, 1.0, 1.0, 1.0), graphics::Color::new(1.2, 1.2, 1.2, 1.0));

                },
            }
        }






        // // draw phone message notifications alerts if not in_phone
        // if !self.phone_state_config.in_phone{
        //     // Draw message notifications
        //     draw_phone_message_notifications(ctx, canvas, &mut self.image_cache, &self.phone_state_config.phone.small_phone_position, &self.player.phone_state.message_notifications)?;
        // }



        for (i, ui_top_right) in TOP_RIGHT_UI.iter().enumerate() {
            let image = check_image_cache(&mut self.image_cache, ctx, &format!("/ui/topright_icons/{}.png", if ui_top_right == &"time" {
                match self.player.time {
                    0 => "morning",
                    1 => "afternoon",
                    2 => "evening",
                    3 => "night",
                    _ => "morning",
                }
            } else {
                ui_top_right
            }));

            if let Ok(image) = image {
                canvas.draw(image, DrawParam::default()
                .scale([scale_x * 0.7, scale_y * 0.7])
                .dest([offset_x + viewport_width - (TOP_RIGHT_UI.len() - i)  as f32 * viewport_width * 0.05, offset_y + 0.005 * viewport_height])
                .color( if self.top_right_ui_hover.is_some() && self.top_right_ui_hover.unwrap() == i { [1.3, 1.3, 1.3, 1.0 ]  } else { [1.0, 1.0, 1.0, 1.0 ] }));
            }

            // Hit region (same bounds the old hover check used); the drawn image above is just
            // this owner's visual.
            let slot_x = offset_x + viewport_width - (TOP_RIGHT_UI.len() - i) as f32 * viewport_width * 0.05;
            interaction::register(
                format!("ui:{}", ui_top_right),
                graphics::Rect::new(slot_x, 0.0, viewport_width * 0.05, offset_y + 0.09 * viewport_height),
            );
        }





        // Handle drawing for in_app home screen
        if let Some(in_app) = self.phone_state_config.in_app.clone() {
                let _ = canvas.set_scissor_rect(graphics::Rect::new(
                    0.0,
                    offset_y + 0.106 * viewport_height,  // Top boundary
                    phone_x + width,
                    offset_y + 0.718 * viewport_height  // Height (adjusted for top and bottom margins)
                ));

            if in_app == PhoneApp::Calling {

                self.draw_calling_app(ctx, canvas, phone_scale, phone_x, offset_y + 0.11 * viewport_height, width)?;
            }

            if in_app == PhoneApp::Messages {

                self.draw_messages_app(ctx, canvas, phone_scale, phone_x, offset_y + 0.104 * viewport_height, width, 0.612 * viewport_height)?;


            }

            canvas.set_default_scissor_rect();


            if in_app == PhoneApp::Progress {
                // Draw each character's active quest

                let _ = canvas.set_scissor_rect(graphics::Rect::new(
                    0.0,
                    offset_y + 140.0 * scale_y,  // Top boundary
                    window_width,
                    viewport_height - 510.0 * scale_y  // Height (adjusted for top and bottom margins)
                ));


                let mut y_offset = 350.0 + self.dragging_state.y_offset;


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
    

                    let small_icon_path = format!("/phone_ui/small_icons/{}.webp", if character == "main" { "mc".to_string().to_lowercase() } else { character.to_lowercase() });
                    // Load and draw the notification icon
                    let icon = check_image_cache(&mut self.image_cache, ctx, &small_icon_path);
                    
                            
                    canvas.draw(*icon.as_ref().unwrap(), DrawParam::default()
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
                                    // if stats.health > 0 { item_text.push_str(&format!("  Health: {}\n", stats.health)); }
                                    // if stats.energy > 0 { item_text.push_str(&format!("  Energy: {}\n", stats.energy)); }
                                    // if stats.intelligence > 0 { item_text.push_str(&format!("  Intelligence: {}\n", stats.intelligence)); }
                                    // if stats.strength > 0 { item_text.push_str(&format!("  Strength: {}\n", stats.strength)); }
                                    // if stats.fame > 0 { item_text.push_str(&format!("  Fame: {}\n", stats.fame)); }
                                    // if stats.loyalty > 0 { item_text.push_str(&format!("  Loyalty: {}\n", stats.loyalty)); }
                                    // if stats.infamy > 0 { item_text.push_str(&format!("  Infamy: {}\n", stats.infamy)); }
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

                            let small_icon_path = format!("/phone_ui/small_icons/{}.webp", if character == "main" { "mc".to_string().to_lowercase() } else { character.to_lowercase() });
                            // Load and draw the notification icon
                            let icon = check_image_cache(&mut self.image_cache, ctx, &small_icon_path);
                            
                                    
                            canvas.draw(*icon.as_ref().unwrap(), DrawParam::default()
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

                            let small_icon_path = format!("/phone_ui/small_icons/{}.webp", if character == "main" { "mc".to_string().to_lowercase() } else { character.to_lowercase() });
                            // Load and draw the notification icon
                            let icon = check_image_cache(&mut self.image_cache, ctx, &small_icon_path);
                            
                                    
                            canvas.draw(*icon.as_ref().unwrap(), DrawParam::default()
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

        if self.phone_state_config.in_phone && &self.saving_player_alpha > &0.0 {
            canvas.draw(
                &self.phone_quick_save,
                DrawParam::default()
                    .scale([scale_x, scale_y])
                    .dest([offset_x, offset_y])
                    .color([1.0, 1.0, 1.0, self.saving_player_alpha])
            );
        }


        let _ = canvas.set_scissor_rect(graphics::Rect::new(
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

            if let Some(movie) = self.movie_playing_state.movies.get_mut(movie_path) {
            
                if self.movie_playing_state.update_movie_after_reverse_flag && !movie.is_currently_reversing {
                    movie.double_loop = false;
                    self.movie_playing_state.update_movie_after_reverse_flag = false;

                    if let Some(max) = current_movie.max_movie_seconds{
                        movie.total_frames = (max * movie.actual_fps) as usize;
                        println!("🎬 Max: {}, Movie total frames set to: {}", max, movie.total_frames);
                    } else {
                        movie.total_frames = movie.total_duration_in_frames;
                    }

                }

                let real_index = movie.current_frame_index;
                if let Some(frame) = movie.frames.get(&real_index) {

                    // let (win_width, win_height) = ctx.gfx.drawable_size();

                    let window_size = ctx.gfx.window().inner_size();
                    let win_width = window_size.width as f32;
                    let win_height = window_size.height as f32;

                    let (viewport_width, viewport_height, offset_x, _offset_y) =
                        self.current_state.get_scaled_dimensions(win_width, win_height);

                    // Scale the video to match the viewport height
                    let scale: f32 = viewport_height / frame.height() as f32;
                    let scaled_video_width = frame.width() as f32 * scale;

                    // Position the video on the right side of the viewport
                    let dest_x = offset_x + viewport_width - scaled_video_width;
                    let dest_y = (win_height - frame.height() as f32 * scale) / 2.0;

                    //canvas.set_shader(&self.shaders.yuv_shader);


                    let scale_x = viewport_width / frame.width() as f32;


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

                    //canvas.set_default_shader();




                } else {
                    println!("‼️ No frame found for current frame index: {}", real_index);
                }
            }
            
        };
        
        Ok(())
    }

        fn draw_display_message(&mut self, ctx: &mut Context, canvas: &mut graphics::Canvas) -> GameResult {
            if let Some((message, fade_duration, alpha_fade_ratio, time_before_fade)) = &mut self.phone_state_config.message {
                
                let (viewport_width, viewport_height, offset_x, offset_y) =
                    self.current_state.get_scaled_dimensions(
                        ctx.gfx.window().inner_size().width as f32,
                        ctx.gfx.window().inner_size().height as f32,
                    );

                let alpha = *fade_duration * *alpha_fade_ratio;

                // Scale box height based on viewport
                let box_height = viewport_height * 0.2; // 20% of viewport height

                let dialogue_box = graphics::Mesh::new_rectangle(
                    ctx,
                    graphics::DrawMode::fill(),
                    graphics::Rect::new(
                        offset_x,
                        offset_y + viewport_height - box_height,
                        viewport_width,
                        box_height
                    ),
                    graphics::Color::from_rgba(0, 0, 0, (255.0 * alpha) as u8),
                )?;
                canvas.draw(&dialogue_box, DrawParam::default());

                // Scale text size based on viewport height
                let text_scale = viewport_height * 0.03; // 3% of viewport height
                let text = graphics::Text::new(graphics::TextFragment::new(message.clone()).scale(text_scale));
                
                // Center text in dialogue box
                let text_dims = text.dimensions(ctx);
                let text_x = offset_x + (viewport_width - text_dims.unwrap().w) / 2.0;
                let text_y = offset_y + viewport_height - (box_height + text_dims.unwrap().h) / 2.0;

                canvas.set_premultiplied_text(false);

                canvas.draw(&text, DrawParam::default()
                    .dest([text_x, text_y])
                    .color([1.0, 1.0, 1.0, alpha]));

                if *time_before_fade <= 0.0 {
                    *fade_duration -= ctx.time.delta().as_millis() as f32;
                }
                println!("⏳ Phone message duration remaining: {} ms", *fade_duration);

            }

            Ok(())
        }

        fn phone_mouse_button_down(&mut self, ctx: &mut Context, button: event::MouseButton, x: f32, y: f32, viewport_width: f32, viewport_height: f32, offset_x: f32, offset_y: f32) -> GameResult {

            if button == MouseButton::Left {
                self.phone_state_config.message = None;
            }

            // handle small phone click
            if button == MouseButton::Left && self.phone_state_config.small_phone_hover {
                self.phone_state_config.in_phone = true;
                self.phone_message_notifications_alerts.clear();
                self.phone_message_notifications_first_draw.clear();

                return Ok(());
            }

            if button == MouseButton::Left && !self.phone_state_config.phone_hover && self.phone_state_config.in_phone{
                self.phone_state_config.in_phone = false;
                self.phone_state_config.in_app = None;
            }




            if button == MouseButton::Left && self.phone_state_config.in_phone {
            // Check for phone button selection
                if self.phone_state_config.in_app.is_none() {
                    if let Some(hover) = self.phone_state_config.phone_button_hover {
                        if self.player.phone_state.apps_inaccessable.contains_key(HOME_APPS_PHONE_STRINGS[hover]) {
                            self.phone_state_config.message = Some((
                                self.player.phone_state.apps_inaccessable.get(HOME_APPS_PHONE_STRINGS[hover]).unwrap().to_string(),
                                3000.0,
                                1.0 / 3000.0,
                                1000.0,
                            ));
                            return Ok(());
                        }
                        // Use .get().cloned() to avoid moving out of the const array
                        self.phone_state_config.in_app = HOME_APPS_PHONE.get(hover).cloned();
                        self.dragging_state.y_offset = 0.0;
                    }
                    
                    if let Some(hover) = &self.phone_state_config.phone_physical_buttons_state.phone_physical_button_hover {
                        if hover == &PhysicalButtons::Home || hover == &PhysicalButtons::Back {

                            if self.phone_state_config.in_phone {
                                self.phone_state_config.in_phone = false;
                                self.phone_message_notifications_alerts.clear();
                                self.phone_message_notifications_first_draw.clear();
                            } else {
                                self.dragging_state.y_offset = 0.0;
                            }
                        }
                    }

                } else if let Some(hover) = &self.phone_state_config.phone_physical_buttons_state.phone_physical_button_hover{
                    match hover {
                        PhysicalButtons::Back => {
                            if self.phone_state_config.in_phone && self.phone_state_config.in_app.is_some() {
                                if self.phone_state_config.in_app == Some(PhoneApp::Calling) {
                                    if self.selected_phone_book_character.is_some() {
                                        self.selected_phone_book_character = None;
                                    } else {
                                        if self.calling_active_page > 0 {
                                            self.calling_active_page -= 1;
                                        }
                                    }
                                }
                                else if self.phone_state_config.in_app == Some(PhoneApp::Messages) {
                                    if self.phone_messages_state.entered_messages_by_sender_name.is_none() {
                                        self.phone_state_config.in_app = None;
                                    }

                                    self.phone_messages_state.entered_messages_by_sender = None;
                                    self.phone_messages_state.entered_messages_by_sender_name = None;
                                    self.dragging_state.y_offset = 0.0;
                                }
                                else if self.phone_state_config.in_app == Some(PhoneApp::Progress) {
                                    self.dragging_state.y_offset = 0.0;

                                    if self.progress_single_quest_selected.is_some() {
                                        self.progress_single_quest_selected = None;
                                        self.progress_quests_selected_hover = None;
                                    } else if self.progress_quest_selected.is_some() {
                                        self.progress_quest_selected = None;
                                        self.progress_quest_hover = None;
                                    } else {
                                        self.phone_state_config.in_app = None;
                                    }
                                } else {
                                    self.phone_state_config.in_app = None;
                                }
                            }
                        },                        
                    
                        PhysicalButtons::Forward => {
                            if self.phone_state_config.in_phone && self.phone_state_config.in_app.is_some() {
                                if self.phone_state_config.in_app == Some(PhoneApp::Calling) {
                                    self.calling_active_page += 1;
                                }
                                self.dragging_state.y_offset = 0.0;

                            }
                        },
                        PhysicalButtons::Home => {
                            self.phone_state_config.in_app = None;
                        },
                    }

                }
            }

            Ok(())
        }

        

    fn update_phone(&mut self, ctx: &mut Context) -> GameResult {
        // if self.phone_state_config.in_app.is_some() && self.phone_state_config.in_app.as_deref() == Some("save") {
        //     self.phone_state_config.in_app = None;
        // }


        self.phone_state_config.phone_physical_buttons_state.phone_physical_back_button_clicked = false;
        self.phone_state_config.phone_physical_buttons_state.phone_physical_forward_button_clicked = false;


        Ok(())
    }

    fn check_phone_mouse(&mut self, ctx: &mut Context, mouse_pos: &Point2<f32>) {




        if self.phone_state_config.in_phone {
            if self.phone_state_config.home_app_hover_map.len() > 0 {
                let mut hovered_button: Option<usize> = None;
                for (x, x_max, y, y_max, i) in &self.phone_state_config.home_app_hover_map {
                    if &mouse_pos.x >= &x
                        && &mouse_pos.x <= &x_max
                        && &mouse_pos.y >= &y
                        && &mouse_pos.y <= &y_max {
                        hovered_button = Some(i.clone());
                        break;
                    }
                }
                if self.phone_state_config.phone_button_hover != hovered_button {
                    self.phone_state_config.phone_button_hover = hovered_button;
                    self.dirty = true;
                    return;
                }
            }

            if self.phone_state_config.phone_physical_buttons_state.phone_physical_buttons_locations.len() > 0 {
                let mut hovered_physical_button: Option<PhysicalButtons> = None;
                for (button, position) in &self.phone_state_config.phone_physical_buttons_state.phone_physical_buttons_locations {
                    if mouse_pos.x >= position.x
                        && mouse_pos.x <= position.x + position.width
                        && mouse_pos.y >= position.y
                        && mouse_pos.y <= position.y + position.height {
                        hovered_physical_button = Some(button.clone());
                        break;
                    }
                }

                if self.phone_state_config.phone_physical_buttons_state.phone_physical_button_hover != hovered_physical_button {
                    self.phone_state_config.phone_physical_buttons_state.phone_physical_button_hover = hovered_physical_button;
                    self.dirty = true;
                    return;
                };
            }


            if let Some(big_phone_pos) = &self.phone_state_config.phone.position {
                if mouse_pos.x >= big_phone_pos.x 
                && mouse_pos.x  <= big_phone_pos.x + big_phone_pos.width
                && mouse_pos.y >= big_phone_pos.y 
                && mouse_pos.y <= big_phone_pos.y + big_phone_pos.height {
                    if !self.phone_state_config.phone_hover {
                        self.dirty = true;
                        self.phone_state_config.phone_hover = true;
                    }
                } else {
                    if self.phone_state_config.phone_hover {
                        self.dirty = true;
                        self.phone_state_config.phone_hover = false;
                    }
                }
            }
        }


        
        if !self.phone_state_config.in_phone {

            if self.phone_state_config.phone_button_hover.is_some() {
                self.phone_state_config.phone_button_hover = None;
                self.dirty = true;
            }


            if let Some(pos) = &self.phone_state_config.phone.small_phone_position {
                if mouse_pos.x >= pos.x 
                && mouse_pos.x <= pos.x + pos.width
                && mouse_pos.y >= pos.y 
                && mouse_pos.y <= pos.y + pos.height {
                    if !self.phone_state_config.small_phone_hover {
                        self.dirty = true;
                        self.phone_state_config.small_phone_hover = true;
                        
                    }
                } else {
                    if self.phone_state_config.small_phone_hover {
                        self.dirty = true;
                        self.phone_state_config.small_phone_hover = false;
                    }
                }
        }
        } else {
            if self.phone_state_config.small_phone_hover {
                self.dirty = true;
                self.phone_state_config.small_phone_hover = false;
            }
        }
    }

}

impl EventHandler for MainState {
    fn update(&mut self, ctx: &mut Context) -> GameResult {
        // These must run every frame — including while a movie is playing, which early-returns
        // below: the image worker drain/eviction, and dev-api clicks (the homepage plays looping
        // videos, so the API would otherwise be dead exactly where it's most useful).
        self.image_cache.update(ctx);

        for id in interaction::take_dev_clicks() {
            if let Some((cx, cy)) = interaction::click_target(&id) {
                println!("dev api: clicking '{}' at ({:.0}, {:.0})", id, cx, cy);
                self.mouse_button_down_event(ctx, event::MouseButton::Left, cx, cy)?;
                self.mouse_button_up_event(ctx, event::MouseButton::Left, cx, cy)?;
                self.dirty = true;
            } else {
                println!("dev api: unknown button id '{}'", id);
            }
        }
        for text in interaction::take_dev_text() {
            println!("dev api: typing '{}'", text);
            for character in text.chars() {
                self.text_input_event(ctx, character)?;
            }
            self.dirty = true;
        }
        for key in interaction::take_dev_keys() {
            let keycode = match key.as_str() {
                "enter" | "return" => Some(KeyCode::Return),
                "escape" | "esc" => Some(KeyCode::Escape),
                "space" => Some(KeyCode::Space),
                "backspace" => Some(KeyCode::Back),
                "f5" => Some(KeyCode::F5),
                "f9" => Some(KeyCode::F9),
                other => {
                    println!("dev api: unknown key '{}'", other);
                    None
                }
            };
            if let Some(keycode) = keycode {
                println!("dev api: pressing '{}'", key);
                let input = KeyInput {
                    scancode: 0,
                    keycode: Some(keycode),
                    mods: ggez::input::keyboard::KeyMods::empty(),
                };
                self.key_down_event(ctx, input, false)?;
                self.key_up_event(ctx, input)?;
                self.dirty = true;
            }
        }

        if self.player.dev_mode { println!("🕹️ Updating dev mode"); }

        // Save/load requests raised by the dialogue screen's buttons. Saves go through the
        // capture pipeline so the save file carries a screenshot of the moment.
        if let Some(dialogue_state) = self.current_state.as_any_mut().downcast_mut::<DialogueState>() {
            if let Some(request) = dialogue_state.take_menu_request() {
                match request {
                    dialogue::DialogueMenuRequest::QuickSave(saved) => {
                        self.pending_capture = Some(CaptureRequest::QuickSave { dialogue: Some(saved) });
                    }
                    dialogue::DialogueMenuRequest::OpenSaveMenu(saved) => {
                        self.pending_capture = Some(CaptureRequest::OpenSaveMenu { dialogue: Some(saved) });
                    }
                    dialogue::DialogueMenuRequest::OpenLoadMenu(saved) => {
                        // Remember where to come back to when the player backs out of the menu.
                        self.dialogue_resume = Some(saved);
                        self.transition_state(ctx, GameStateType::SaveLoadMenu { save_mode: false })?;
                    }
                }
                self.dirty = true;
            }
        }
        // A pending capture needs a rendered frame to grab, and a pending readback needs one
        // more frame to collect the pixels.
        if self.pending_capture.is_some() || self.pending_readback.is_some() {
            self.dirty = true;
        }

        if self.current_state.as_any().is::<WorldState>() || self.current_state.as_any().is::<TileMapState>() {
            let _ = self.update_phone(ctx);

        }


        // Update auto-save timer
        // self.auto_save_timer += ctx.time.delta().as_secs_f32();
        // if self.auto_save_timer >= 60.0 {  // 60 seconds = 1 minute
        //     save_player(&self.player);
        //     self.auto_save_timer = 0.0;  // Reset timer
        // }

        // Check for state transition
        if let Some(next_state) = self.current_state.next_state() {
            self.transition_state(ctx, next_state)?;
        }

        


        // Check for UI change requests
        if let Some(ui_change) = self.current_state.request_ui_change() {
            if ui_change.dirty {
                self.dirty = true;
            }

            if ui_change.display_message.is_some() {
                self.phone_state_config.message = Some((ui_change.display_message.unwrap(), 2000.0, 1.0 / 2000.0, 2000.0));
            }

            if let Some(new_music) = &ui_change.music_change {
                println!("Changing music to: {:?}", new_music);
                if new_music != &self.background_music.active_music_type {
                    println!("Changing music to 2: {:?}", new_music);

                    self.background_music.background_music = audio::Source::new(ctx, self.background_music.music_types.get(new_music).unwrap().clone()).unwrap();
                    self.background_music.background_music.play(ctx);
                    self.background_music.active_music_type = new_music.clone();
                    self.background_music.background_music.set_volume(settings::settings().volume);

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
                    self.transition_state(ctx, GameStateType::World)?;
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


            // if let Some(movie_scenes) = ui_change.movie_scenes_to_cache {
            //     println!("Caching movie scenes: {:?}", movie_scenes.len());
            //     self.movie_playing_state.cached_movies = movie_scenes;
            //     for movie_playing in &self.movie_playing_state.cached_movies {
            //         for path in &movie_playing.movie_paths {
            //             if !self.movie_playing_state.movies.contains_key(path) {
            //                 let video_decoder = create_video_decoder();
            //                 println!("Caching movie at path: {}", path);
            //                 self.movie_playing_state.movies.insert(path.clone(), start_decoding_video_threaded(path, video_decoder, movie_playing.double_loop_movie));
            //             }
            //         }
            //     }
    
            // }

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


                                if  playing_same_movie && video.is_currently_reversing {
                                    // if the playing video loops and is reversing but the current movie does not loop, stop looping after reverse ends
                                    self.movie_playing_state.update_movie_after_reverse_flag = true;

                                } else {
                                    video.double_loop = current.double_loop_movie;
                                    if let Some(max) = current.max_movie_seconds{
                                        video.total_frames = (max * video.actual_fps) as usize;
                                        println!("🎬 Max: {}, Movie total frames set to: {}", max, video.total_frames);
                                    } else {
                                        video.total_frames = video.total_duration_in_frames;
                                    }
                                }
                                


                                if !playing_same_movie { 
                                    if let Some(max) = current.max_movie_seconds{
                                        video.total_frames = (max * video.actual_fps) as usize;
                                        println!("🎬 Max: {}, Movie total frames set to: {}", max, video.total_frames);
                                    } else {
                                        video.total_frames = video.total_duration_in_frames;
                                    }
                                    video.double_loop = current.double_loop_movie;

                                    video.is_currently_reversing = false;
                                    start_movie(video) 
                                }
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

            if let Some(pos) = ui_change.new_character_position {
                if self.current_state.as_any().is::<WorldState>() {
                    self.activated_characters.iter_mut().for_each(|character| {
                        character.position = pos.clone();
                    });
                }
            }



            // if let Some(updated_time) = ui_change.updated_time {
            //     self.player.time = updated_time;
            //     self.time = updated_time;
            // }

        }



        if let Some((_, fade_duration, _, time_before_fade)) = &mut self.phone_state_config.message {

            if *time_before_fade > 0.0 {
                *time_before_fade -= ctx.time.delta().as_millis() as f32;
                println!("⏳ Phone message time before fade: {} ms", *time_before_fade);               
            } else {
                if *fade_duration <= 0.0 {
                    self.phone_state_config.message = None;
                } else {
                    self.dirty = true;
                }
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
            self.current_state.update(ctx, &mut self.player)?;
            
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



        if !self.phone_state_config.in_phone || self.phone_state_config.in_app.is_none() {
            self.phone_messages_state.entered_messages_by_sender = None;
            self.phone_messages_state.entered_messages_by_sender_name = None;
            self.calling_active_page = 0;
            self.progress_quest_selected = None;
            self.progress_quest_hover = None;
            self.progress_single_quest_selected = None;
            self.progress_quests_selected_hover = None;
        }



        if !self.phone_state_config.in_phone && !self.in_dialogue {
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

            // If there's no active notification and we have pending ones, show the next one
            if self.phone_message_notifications_alerts.is_empty() && !self.pending_notifications.is_empty() {
                let next_sender = self.pending_notifications.remove(0);
                self.phone_message_notifications_alerts.push_back((next_sender, 5000));
                self.phone_message_notifications_first_draw.push_back(true);
            }
        
        }



        // set in_phone to true if phone_dev_mode is true
        if self.player.phone_dev_mode {
            self.phone_state_config.in_phone = true;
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
                queue_gateway_hover_images(&mut self.image_cache, &simul_player.building, &location, if simul_player.day_background_overrides.contains(&simul_player.building.to_string()) { &0 } else { &simul_player.time })?;
            }

            if pre_location.gateways.is_some() {
                for gateway in &pre_location.gateways.unwrap() {
                    simul_player.location = gateway.leading_to_location.clone();
                    simul_player.building = gateway.exit_building.clone();
                    let location = get_location(&simul_player);
                    queue_gateway_hover_images(&mut self.image_cache, &simul_player.building, &location, if simul_player.day_background_overrides.contains(&simul_player.building.to_string()) { &0 } else { &simul_player.time })?;
                }
            }
            self.simulating_new_location = false;
        }


        if self.phone_state_config.in_phone && &self.saving_player_alpha > &0.0 {
            self.saving_player_alpha -= ctx.time.delta().as_secs_f32();
            self.dirty = true;
        }

        if self.phone_state_config.in_app.is_some() && self.phone_state_config.in_app == Some(PhoneApp::Save) {
            // Route through the capture pipeline so the autosave gets a thumbnail too.
            self.pending_capture = Some(CaptureRequest::AutoSave { dialogue: None });
            self.saving_player_alpha = 1.0;
            self.phone_state_config.in_app = None;
            self.dirty = true;
        }


        self.current_state.update(ctx, &mut self.player)
    }

    fn draw(&mut self, ctx: &mut Context) -> GameResult {


        // Complete last frame's capture: its GPU commands were submitted when that frame
        // ended, so the pixels are readable now.
        if let Some((target, request)) = self.pending_readback.take() {
            let thumbnail = match target.to_pixels(ctx) {
                Ok(pixels) => make_thumbnail_png(pixels, target.width(), target.height(), target.format()),
                Err(err) => {
                    println!("thumbnail capture failed: {}", err);
                    None
                }
            };
            match request {
                CaptureRequest::QuickSave { dialogue } => {
                    player::save_game(&self.player, dialogue, player::QUICKSAVE_STEM, "Quick Save", thumbnail);
                    self.saving_player_alpha = 1.0;
                    self.dirty = true;
                }
                CaptureRequest::AutoSave { dialogue } => {
                    let stem = self.player.save.to_string();
                    player::save_game(&self.player, dialogue, &stem, "Autosave", thumbnail);
                    self.dirty = true;
                }
                CaptureRequest::OpenSaveMenu { dialogue } => {
                    self.captured_thumbnail = thumbnail;
                    self.dialogue_resume = dialogue;
                    self.transition_state(ctx, GameStateType::SaveLoadMenu { save_mode: true })?;
                }
            }
        }

        if self.dirty || self.player.dev_mode {
         //   println!("Redrawing screen...");

            // When a save wants a screenshot, render this frame into an offscreen target
            // instead, blit it to the real frame, and hand the pixels to the save.
            let capture_target = if self.pending_capture.is_some() {
                // A dedicated texture, NOT image_cache.acquire_render_target: that pool is
                // recycled by the glass/scene effects inside this same frame, which would
                // clobber the capture.
                let window_size = ctx.gfx.window().inner_size();
                Some(graphics::Image::new_canvas_image(
                    ctx,
                    ctx.gfx.surface_format(),
                    window_size.width.max(1),
                    window_size.height.max(1),
                    1,
                ))
            } else {
                None
            };

            let mut canvas = match &capture_target {
                Some(target) => graphics::Canvas::from_image(ctx, target.clone(), Color::BLACK),
                None => graphics::Canvas::from_frame(ctx, None),
            };

            self.dirty = false;
            self.image_cache.mark_frame_drawn();
            interaction::start_frame_registration();
            let state_name = if self.current_state.as_any().is::<HomePageState>() { "homepage".to_string() }
                else if self.current_state.as_any().is::<WorldState>() { "world".to_string() }
                else if let Some(dialogue_state) = self.current_state.as_any().downcast_ref::<DialogueState>() {
                    let (index, total, on_choice) = dialogue_state.position_summary();
                    format!("dialogue idx={}/{}{}", index, total, if on_choice { " choice" } else { "" })
                }
                else if self.current_state.as_any().is::<TileMapState>() { "tilemap".to_string() }
                else if self.current_state.as_any().is::<save_menu::SaveMenuState>() { "save_menu".to_string() }
                else { "other".to_string() };
            interaction::set_state_label(format!(
                "{}{}{}", state_name,
                if self.settings_menu_open { " +settings" } else { "" },
                if self.movie_playing_state.playing_movie { " +movie" } else { "" },
            ));

            canvas.set_default_shader();

            
            // If we have an active movie, only draw the movie frames
            // if self.play_movie_dialogue.is_some() && !self.movie_frames.is_empty() {
            //     self.draw_movie(ctx, &mut canvas)?;
            //     canvas.finish(ctx)?;
            //     return Ok(());
            // }

            // Rest of draw logic only runs if no movie is playing
            // ... existing draw code ...

            if !self.movie_playing_state.playing_movie
                && !self.current_state.as_any().is::<TileMapState>()
            {
                self.draw_shared_elements(ctx, &mut canvas)?;
            }

            if self.movie_playing_state.playing_movie {
                self.draw_movie(ctx, &mut canvas)?;
            }

            self.current_state.draw(
                ctx,
                &mut canvas,
                &mut self.image_cache,
                &mut self.player,
                &self.shaders,
            )?;

            if !self.current_state.as_any().is::<HomePageState>()
                && !self.current_state.as_any().is::<DialogueState>()
                && !self.current_state.as_any().is::<save_menu::SaveMenuState>()
            {
                self.draw_ui(ctx, &mut canvas)?;
            }
            
            if self.current_state.as_any().is::<WorldState>() || self.current_state.as_any().is::<TileMapState>() {
                self.draw_display_message(ctx, &mut canvas)?;
            }

            if self.settings_menu_open {
                self.draw_settings_menu(ctx, &mut canvas)?;
            }

            if self.player.dev_mode {
                self.draw_dev_overlay(ctx, &mut canvas)?;
            }

            canvas.finish(ctx)?;

            if let Some(target) = capture_target {
                // Show the captured frame so the player never sees a black flash.
                let mut frame_canvas = graphics::Canvas::from_frame(ctx, None);
                frame_canvas.draw(&target, DrawParam::default());
                frame_canvas.finish(ctx)?;

                // The render commands for `target` are only submitted when ggez ends this
                // frame, so reading the pixels now would return an empty texture. Park the
                // image and finish the request at the start of the next draw.
                if let Some(request) = self.pending_capture.take() {
                    self.pending_readback = Some((target, request));
                    self.dirty = true;
                }
            }

            // Commit this frame's interaction owners so hover/click/dev-api queries see exactly
            // what was just drawn (and they persist correctly once the game goes idle).
            interaction::commit_frame();
        }

        Ok(())
    }

    fn key_up_event(&mut self, ctx: &mut Context, input: KeyInput) -> GameResult {

        self.current_state.key_up_event(ctx, input)
    }

    fn key_down_event(&mut self, ctx: &mut Context, input: KeyInput, repeated: bool) -> GameResult {

        self.dirty = true;
        //
        if self.settings_menu_open && input.keycode == Some(KeyCode::Escape) {
            self.settings_menu_open = false;
            return Ok(());
        }
        if self.movie_playing_state.playing_movie {
            if input.keycode == Some(KeyCode::Left) {
                self.movie_playing_state.movie_playback_speed -= 0.1;
            }
            if input.keycode == Some(KeyCode::Right) {
                self.movie_playing_state.movie_playback_speed += 0.1;
            }
        }

        // Global quick save / quick load. F5 embeds the running dialogue when there is one.
        if input.keycode == Some(KeyCode::F5) {
            let dialogue = self
                .current_state
                .as_any()
                .downcast_ref::<DialogueState>()
                .map(|state| state.to_saved_dialogue());
            self.pending_capture = Some(CaptureRequest::QuickSave { dialogue });
            self.dirty = true;
            return Ok(());
        }
        if input.keycode == Some(KeyCode::F9) {
            let quicksave_path = std::path::PathBuf::from(format!("saves/{}.save", player::QUICKSAVE_STEM));
            if quicksave_path.exists() {
                self.transition_state(ctx, GameStateType::LoadSave(quicksave_path))?;
            } else {
                println!("no quicksave to load");
            }
            return Ok(());
        }

        self.current_state.key_down_event(ctx, input, repeated, &mut self.player)
    }

    fn mouse_button_down_event(
        &mut self,
        ctx: &mut Context,
        button: event::MouseButton,
        x: f32,
        y: f32,
    ) -> GameResult {

        self.dirty = true;

        // While the preferences panel is open it swallows all clicks.
        if self.settings_menu_open {
            if button == event::MouseButton::Left {
                self.handle_settings_menu_click(ctx, x, y)?;
            }
            return Ok(());
        }

        // Top-right icons dispatch by owner id from the CLICK coordinates (not hover state),
        // so dev-api synthesized clicks behave exactly like real ones.
        if button == event::MouseButton::Left && !self.in_dialogue {
            if let Some(id) = interaction::hit_test(x, y) {
                match id.as_str() {
                    "ui:time" if self.player.building == "world" => {
                        if self.time_click_cooldown <= 0.0 && self.player.time < 3 {
                            self.player.time += 1;
                            self.time += 1;
                            if self.time == 3 {
                                self.transition_state(ctx, GameStateType::World)?;
                            }
                            self.time_click_cooldown = 0.5;
                        }
                        return Ok(());
                    }
                    "ui:map" if self.player.building != "world" && self.player.exit_lock == false => {
                        if self.time_click_cooldown <= 0.0 {
                            self.player.building = "world".to_string();
                            self.player.location = "city".to_string();
                            self.transition_state(ctx, GameStateType::TileMapState)?;
                            self.time_click_cooldown = 0.5;
                        }
                        return Ok(());
                    }
                    "ui:settings" => {
                        if self.time_click_cooldown <= 0.0 {
                            self.settings_menu_open = true;
                            // Sync in case another code path changed the volume since last open.
                            self.volume_slider.set_value(settings::settings().volume);
                            self.time_click_cooldown = 0.5;
                            self.dirty = true;
                        }
                        return Ok(());
                    }
                    _ => {}
                }
            }
        }

        let window_size = ctx.gfx.window().inner_size();
        let window_width = window_size.width as f32;
        let window_height = window_size.height as f32;
        let (viewport_width, viewport_height, offset_x, offset_y) =

        self.current_state.get_scaled_dimensions(window_width, window_height);

        if self.current_state.as_any().is::<TileMapState>() || self.current_state.as_any().is::<WorldState>() {
            self.phone_mouse_button_down(ctx, button, x, y, viewport_width, viewport_height, offset_x, offset_y)?;
        }

        if let Some(app) = &self.phone_state_config.in_app {
            match app {
                PhoneApp::Progress => {
                    if button == event::MouseButton::Left {
                        if self.progress_quest_selected.is_some() && self.progress_quests_selected_hover.is_some() {
                            self.progress_single_quest_selected = Some(self.progress_quests_selected_hover.clone().unwrap());
                            self.dragging_state.y_offset = 0.0;
                        }
                        else if self.progress_quest_hover.is_some() {
                            self.progress_quest_selected = Some(self.progress_quest_hover.clone().unwrap());
                            self.dragging_state.y_offset = 0.0;
                        }
                    }
                }

                PhoneApp::Calling => {
                    if button == event::MouseButton::Left {
                        if self.phone_book_hover.is_some() && self.selected_phone_book_character.is_none() {
                            self.selected_phone_book_character = Some(self.phone_book_hover.clone().unwrap());
                        }
                    }
                }

                PhoneApp::Messages => {

                    if self.phone_messages_state.hovering_read_unread_message.is_some() {
                        if button == event::MouseButton::Left {
                            // Avoid holding an immutable borrow while attempting a mutable borrow:
                            // first obtain the sender key as an owned String, then use that to fetch/clone and later mutably borrow.
                            self.dragging_state.app_button_click = Some((self.phone_messages_state.hovering_read_unread_message.unwrap(), x, y));
                        }
                    }
                }
                _ => {}
            }
        }

        if self.phone_state_config.in_app.is_some() && 
        (self.phone_state_config.in_app == Some(PhoneApp::Messages) || self.phone_state_config.in_app == Some(PhoneApp::Progress)) {
            if button == event::MouseButton::Left {
                self.dragging_state.is_dragging = true;
                
            }
        }
        


        // ... existing mouse_button code ...
        if !self.phone_state_config.in_phone {
            self.current_state.mouse_button_down_event(ctx, button, x, y, &mut self.player)
        } else {
            Ok(())
        }

    }

        fn mouse_button_up_event(
        &mut self,
        _ctx: &mut Context,
        button: event::MouseButton,
        x: f32,
        y: f32,
    ) -> GameResult {
        if button == event::MouseButton::Left {
            // End of a volume-slider drag: persist the final value.
            if self.volume_slider.mouse_up() {
                let volume = self.volume_slider.value();
                settings::update_settings(|s| s.volume = volume);
                self.dirty = true;
                return Ok(());
            }

            self.dragging_state.is_dragging = false;


            if let Some((index, saved_x, saved_y)) = self.dragging_state.app_button_click {

                if let Some(app) = &self.phone_state_config.in_app {
                    match app {
                        PhoneApp::Messages => {

                            let distance = ((x - saved_x).powi(2) + (y - saved_y).powi(2)).sqrt();
                            if distance < 5.0 {
                                if self.phone_messages_state.hovering_read_unread_message.is_some() {
                                    if button == event::MouseButton::Left {
                                        // Avoid holding an immutable borrow while attempting a mutable borrow:
                                        // first obtain the sender key as an owned String, then use that to fetch/clone and later mutably borrow.

                                        if let Some(sender_ref) = self.player.phone_state.messages.messages.keys().nth(index) {
                                            let sender = sender_ref.clone();
                                            if let Some(messages_by_sender_ref) = self.player.phone_state.messages.messages.get(&sender) {
                                                self.phone_messages_state.entered_messages_by_sender = Some(messages_by_sender_ref.clone());
                                            }
                                            self.phone_messages_state.entered_messages_by_sender_name = Some(sender.clone());
                                            self.dragging_state.y_offset = 0.0;
                                            self.phone_messages_state.optional_responses = None;
                                            // Now perform the mutable borrow safely using the owned sender String
                                            if let Some(messages_by_sender_mut) = self.player.phone_state.messages.messages.get_mut(&sender) {
                                                messages_by_sender_mut.read = true;
                                                if let Some(last_message) = messages_by_sender_mut.messages.last() {
                                                    if last_message.optional_mc_responses.is_some() {
                                                        self.phone_messages_state.optional_responses = last_message.optional_mc_responses.clone();
                                                    }
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                        _ => {}
                    }
                }
            }
       
       
        }







        Ok(())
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

        // The preferences panel is modal: while it is open, mouse motion only updates its own
        // hover registry and slider. Background gateways, tiles, phone controls, and top-right
        // icons remain inert.
        if self.settings_menu_open {
            if interaction::update_hover(x, y) {
                self.dirty = true;
            }
            if self.volume_slider.mouse_motion(x, y) {
                self.background_music.background_music.set_volume(self.volume_slider.value());
                self.dirty = true;
            }
            if self.top_right_ui_hover.is_some() {
                self.top_right_ui_hover = None;
                self.dirty = true;
            }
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

        if !self.phone_state_config.in_phone {
            self.current_state.mouse_motion_event(ctx, x, y, dx, dy)?;
        }                        

        if self.current_state.as_any().is::<TileMapState>() || self.current_state.as_any().is::<WorldState>() {
            self.check_phone_mouse(ctx, mouse_pos);
        }


        if self.phone_state_config.in_app.is_some() && self.phone_state_config.in_app == Some(PhoneApp::Calling) {
                        
            // Check each phone book image
            let mut temp_phone_book_hover = None;
            if self.phone_state_config.calling_app_config.phone_book_page_map.len() > 0 {
                for (x, max_x, y, max_y, name) in &self.phone_state_config.calling_app_config.phone_book_page_map {
                    if &mouse_pos.x > x && &mouse_pos.x < max_x && &mouse_pos.y > y && &mouse_pos.y < max_y {
                        temp_phone_book_hover = Some(name)

                    }
                }
            }

            // for phone_book_image in &self.phone_book_images {
            //     if phone_book_image.page == self.calling_active_page {
            //         // Calculate position for this specific image
            //         let image_x = pos.x + (phone_book_image.col_x * offset_x);
            //         let image_y = pos.y + (phone_book_image.row_y * offset_y);
                    
            //         if adjusted_mouse_x >= image_x 
            //             && adjusted_mouse_x <= image_x + pos.width
            //             && adjusted_mouse_y >= image_y 
            //             && adjusted_mouse_y <= image_y + pos.height 
            //         {
            //             temp_phone_book_hover = Some(phone_book_image.name.clone());
            //             break;
            //         }
            //     }
            // }
            if temp_phone_book_hover != self.phone_book_hover.as_ref() {
                self.phone_book_hover = temp_phone_book_hover.cloned();
                self.dirty = true;
            }
        }

        


        if self.phone_state_config.in_app.is_some() && self.phone_state_config.in_app == Some(PhoneApp::Messages) {

            // Handle scrolling
            if self.dragging_state.is_dragging {
                self.dragging_state.y_offset += dy;
                self.dirty = true;
            }
    
            
            // Reset hover state
            let mut temp_hovering_read_unread_message = None;
    
            if self.phone_messages_state.entered_messages_by_sender.is_none() {

      
                if self.phone_messages_state.messages_locations.len() > 0 {
                    for (x, max_x, y, max_y, index) in &self.phone_messages_state.messages_locations {
                        if mouse_pos.x >= *x 
                            && mouse_pos.x <= *max_x
                            && mouse_pos.y >= *y 
                            && mouse_pos.y <= *max_y {
                                temp_hovering_read_unread_message = Some(*index);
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

        if self.phone_state_config.in_app.is_some() && self.phone_state_config.in_app == Some(PhoneApp::Progress) {
            // Reset hover state first
            
            
            let window_size = ctx.gfx.window().inner_size();
            let window_width = window_size.width as f32;
            let window_height = window_size.height as f32;
            
            let (viewport_width, viewport_height, offset_x, offset_y) = 
                self.current_state.get_scaled_dimensions(window_width, window_height);
            
            let scale_x = viewport_width / BACKGROUND_WIDTH;
            let scale_y = viewport_height / BACKGROUND_HEIGHT;

            if ctx.mouse.button_pressed(event::MouseButton::Left) {
                self.dragging_state.y_offset += dy / scale_y;
                self.dirty = true;
            }
            
            let adjusted_mouse_x = (mouse_pos.x - offset_x) / scale_x;
            let adjusted_mouse_y = (mouse_pos.y - offset_y) / scale_y;
            
            // Calculate quest rectangle areas and check for hovering
            let mut y_offset = 350.0 + self.dragging_state.y_offset;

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

        

        
        // Top-right icon hover via the interaction registry (the icons register their owners
        // in draw_ui; the drawn images are just their visuals).
        if !self.in_dialogue {
            if interaction::update_hover(mouse_pos.x, mouse_pos.y) {
                self.dirty = true;
            }
            let new_top_right_ui_hover = interaction::hovered_id().and_then(|id| {
                TOP_RIGHT_UI.iter().position(|name| format!("ui:{}", name) == id)
            });
            if self.top_right_ui_hover != new_top_right_ui_hover {
                self.top_right_ui_hover = new_top_right_ui_hover;
                self.dirty = true;
            }
        }

                

        Ok(())
    }

    fn resize_event(&mut self, ctx: &mut Context, w: f32, h: f32) -> GameResult {
    
    self.dirty = true;
    Ok(())
    }

 
}

pub fn main() -> GameResult {

    // When launched by double-click (Finder/Explorer) the CWD is not the game dir, and every
    // relative path (resources/, saves/, settings.json) would miss. If the executable's directory
    // contains resources/, make it the CWD so all relative paths keep working.
    if let Ok(exe) = std::env::current_exe() {
        if let Some(exe_dir) = exe.parent() {
            if !std::path::Path::new("resources").is_dir() && exe_dir.join("resources").is_dir() {
                let _ = std::env::set_current_dir(exe_dir);
            }
        }
    }

    // Panics still abort the game, but leave a crash.log next to the saves for bug reports.
    let default_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let msg = format!("{}\n{:?}\n", info, std::backtrace::Backtrace::capture());
        let _ = std::fs::write("crash.log", &msg);
        default_hook(info);
    }));

    let args: Vec<String> = std::env::args().collect();
    let dev_mode = args.contains(&"--dev".to_string());
    let phone_dev_mode = args.contains(&"--phone".to_string());
    // let app_dev_mode = args.iter()
    //     .position(|arg| arg == "--app")
    //     .and_then(|i| args.get(i + 1))
    //     .map(|s| s.to_string());
    let dialogue_dev_mode = args.contains(&"--dialogue".to_string());
    let skip_gateways = args.contains(&"--skip".to_string());

    if args.contains(&"--dev-api".to_string()) {
        interaction::start_dev_api();
    }


    let mut player = player::read_player(None).player;
    player.dialogue_dev_mode = dialogue_dev_mode;

    player.dev_mode = dev_mode;  // Set the dev_mode flag

    player.phone_dev_mode = phone_dev_mode;

    if args.contains(&"--check-dialogue".to_string()) {
        return match dialogue::validate_dialogue_scripts("resources/dialogues", &player) {
            Ok(count) => {
                println!("validated {} dialogue scripts", count);
                Ok(())
            }
            Err(errors) => Err(ggez::GameError::CustomError(format!(
                "dialogue validation failed:\n{}",
                errors.join("\n")
            ))),
        };
    }

    // Full lint: parse + labels + every referenced asset, over every script. CI-friendly.
    if args.contains(&"--lint".to_string()) || args.iter().any(|a| a == "lint") {
        let report = dialogue::lint_dialogue_scripts("resources/dialogues", &player);
        for warning in &report.warnings {
            println!("warning: {}", warning);
        }
        for error in &report.errors {
            println!("error: {}", error);
        }
        println!(
            "linted {} scripts: {} errors, {} warnings",
            report.files,
            report.errors.len(),
            report.warnings.len()
        );
        if report.errors.is_empty() {
            return Ok(());
        }
        return Err(ggez::GameError::CustomError(format!(
            "lint failed with {} errors",
            report.errors.len()
        )));
    }

    // Headless playthrough: walk every branch of every script the way the runtime would.
    if args.contains(&"--playthrough".to_string()) || args.iter().any(|a| a == "playthrough") {
        let report = dialogue::headless_playthrough("resources/dialogues", &player);
        for error in &report.errors {
            println!("error: {}", error);
        }
        println!(
            "walked {} branch paths across {} scripts: {} errors",
            report.paths_walked,
            report.files,
            report.errors.len()
        );
        if report.errors.is_empty() {
            return Ok(());
        }
        return Err(ggez::GameError::CustomError(format!(
            "playthrough failed with {} errors",
            report.errors.len()
        )));
    }

    let game = 1;
    if game == 1 {
        play(player, skip_gateways)
    } else {
        Ok(())
    }
}



pub fn play(player: Player, skip_gateways: bool) -> GameResult {
    let cb = ggez::ContextBuilder::new("Slave Harem", "Stunning Kitty")
        .add_resource_path("./resources")
        .window_setup(ggez::conf::WindowSetup::default()
        .title("Slave Harem")
        .samples(ggez::conf::NumSamples::Four)
        .icon("/phone_ui/icons/lust.png")
    )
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


// check if image is in cache, if not, add it
pub fn check_image_cache<'a>(image_cache: &'a mut ImageCache, ctx: &Context, path: &str) -> GameResult<&'a Image> {
    image_cache.get(ctx, path)
}


// Visual style for a raised UI panel. Composes a soft drop shadow, a base fill, a top gloss
// sheen, a border, and a thin inner highlight so panels read as lit-from-above instead of flat.
pub struct PanelStyle {
    pub base_color: Color,
    pub border_color: Color,
    pub border_width: f32,
    // Strength of the white sheen over the top of the panel (0.0 = none, ~0.18 = glossy).
    pub gloss: f32,
    // Opacity of the drop shadow (0.0 = no shadow).
    pub shadow_alpha: f32,
    // How far the drop shadow extends down/right, in pixels (scale this for large panels).
    pub shadow_offset: f32,
    // Thin bright line just inside the border, the glossy "lip".
    pub highlight: bool,
}

// Optical controls for a backdrop-sampling glass panel. Clear and frosted glass use the same
// rendering path; the presets only change how strongly the backdrop is blurred and treated.
pub struct GlassStyle {
    pub tint_top: Color,
    pub tint_bottom: Color,
    pub blur: f32,
    pub refraction: f32,
    pub saturation: f32,
    pub grain: f32,
    pub bevel_light: f32,
    pub bevel_dark: f32,
    pub sheen: f32,
    // Final compositing opacity. Values below 1.0 make glass an optical overlay on an existing
    // colored control instead of replacing that control's complete background.
    pub opacity: f32,
}

impl GlassStyle {
    pub fn clear(tint_top: Color, tint_bottom: Color) -> Self {
        GlassStyle {
            tint_top,
            tint_bottom,
            blur: 0.75,
            refraction: 3.0,
            saturation: 1.0,
            grain: 0.001,
            bevel_light: 0.16,
            bevel_dark: 0.08,
            sheen: 0.025,
            opacity: 1.0,
        }
    }

    pub fn frosted(tint_top: Color, tint_bottom: Color) -> Self {
        GlassStyle {
            tint_top,
            tint_bottom,
            blur: 12.0,
            refraction: 16.0,
            saturation: 1.18,
            grain: 0.02,
            bevel_light: 0.55,
            bevel_dark: 0.30,
            sheen: 0.06,
            opacity: 1.0,
        }
    }
}

impl PanelStyle {
    // A glossy raised panel with sensible defaults; tweak fields after if needed.
    pub fn glossy(base_color: Color, border_color: Color) -> Self {
        PanelStyle {
            base_color,
            border_color,
            border_width: 4.0,
            gloss: 0.16,
            shadow_alpha: 0.32,
            shadow_offset: 6.0,
            highlight: true,
        }
    }
}

// Compact mobile-game resource bar: a transparent glass-like track, a colored capacity fill, a
// small upper shine, and a crisp black outline. Icon and value are drawn on top by the caller.
fn draw_resource_bar(
    ctx: &mut Context,
    canvas: &mut graphics::Canvas,
    rect: graphics::Rect,
    radius: f32,
    fill_color: Color,
    percentage: f32,
) -> GameResult {
    let outline_width = 3.0;
    // Stroke geometry is centered on `rect`, so only half of its width lies inside the bar. Match
    // that inner edge exactly; using the full width leaves a visible transparent seam.
    let inset = outline_width * 0.5;
    let inner_rect = graphics::Rect::new(
        rect.x + inset,
        rect.y + inset,
        (rect.w - inset * 2.0).max(0.0),
        (rect.h - inset * 2.0).max(0.0),
    );
    let inner_radius = (radius - inset)
        .max(0.0)
        .min(inner_rect.w * 0.5)
        .min(inner_rect.h * 0.5);

    let shadow = graphics::Mesh::new_rounded_rectangle(
        ctx,
        graphics::DrawMode::fill(),
        graphics::Rect::new(rect.x + 3.0, rect.y + 4.0, rect.w, rect.h),
        radius,
        Color::new(0.0, 0.0, 0.0, 0.48),
    )?;
    canvas.draw(&shadow, DrawParam::default());

    let track = graphics::Mesh::new_rounded_rectangle(
        ctx,
        graphics::DrawMode::fill(),
        inner_rect,
        inner_radius,
        Color::new(0.70, 0.78, 0.88, 0.14),
    )?;
    canvas.draw(&track, DrawParam::default());

    let track_shine = graphics::Mesh::new_rounded_rectangle(
        ctx,
        graphics::DrawMode::fill(),
        graphics::Rect::new(
            inner_rect.x,
            inner_rect.y,
            inner_rect.w,
            inner_rect.h * 0.38,
        ),
        inner_radius.min(inner_rect.h * 0.19),
        Color::new(1.0, 1.0, 1.0, 0.10),
    )?;
    canvas.draw(&track_shine, DrawParam::default());

    let inner_w = inner_rect.w;
    let inner_h = inner_rect.h;
    let fill_w = inner_w * percentage.clamp(0.0, 1.0);
    if fill_w > 0.0 && inner_h > 0.0 {
        let fill_rect = graphics::Rect::new(inner_rect.x, inner_rect.y, fill_w, inner_h);
        let fill_radius = (radius - inset).max(0.0).min(fill_w * 0.5).min(inner_h * 0.5);
        let fill = graphics::Mesh::new_rounded_rectangle(
            ctx,
            graphics::DrawMode::fill(),
            fill_rect,
            fill_radius,
            fill_color,
        )?;
        canvas.draw(&fill, DrawParam::default());

        let shine_rect = graphics::Rect::new(
            fill_rect.x,
            fill_rect.y,
            fill_rect.w,
            fill_rect.h * 0.42,
        );
        let shine = graphics::Mesh::new_rounded_rectangle(
            ctx,
            graphics::DrawMode::fill(),
            shine_rect,
            fill_radius.min(shine_rect.h * 0.5),
            Color::new(1.0, 1.0, 1.0, 0.22),
        )?;
        canvas.draw(&shine, DrawParam::default());
    }

    let outline = graphics::Mesh::new_rounded_rectangle(
        ctx,
        graphics::DrawMode::Stroke(
            graphics::StrokeOptions::default().with_line_width(outline_width),
        ),
        rect,
        radius,
        Color::BLACK,
    )?;
    canvas.draw(&outline, DrawParam::default());

    Ok(())
}

// Draw a composed, glossy rounded panel. Replaces the flat fill+stroke pairs used across the UI.
pub fn draw_panel(
    ctx: &mut Context,
    canvas: &mut graphics::Canvas,
    rect: graphics::Rect,
    radius: f32,
    style: &PanelStyle,
) -> GameResult {
    // 1. Soft drop shadow: a few offset copies, nearest darkest, drawn back-to-front.
    if style.shadow_alpha > 0.0 {
        let layers = 4;
        for i in (1..=layers).rev() {
            let f = i as f32 / layers as f32;
            let off = style.shadow_offset * f;
            let alpha = style.shadow_alpha * (1.0 - (i as f32 - 1.0) / layers as f32);
            let shadow_rect = graphics::Rect::new(rect.x + off, rect.y + off, rect.w, rect.h);
            let mesh = graphics::Mesh::new_rounded_rectangle(
                ctx,
                graphics::DrawMode::fill(),
                shadow_rect,
                radius,
                Color::new(0.0, 0.0, 0.0, alpha),
            )?;
            canvas.draw(&mesh, DrawParam::default());
        }
    }

    // 2. Base fill.
    let base = graphics::Mesh::new_rounded_rectangle(
        ctx,
        graphics::DrawMode::fill(),
        rect,
        radius,
        style.base_color,
    )?;
    canvas.draw(&base, DrawParam::default());

    // 3. Gloss sheen over the top ~55%, fading the panel from bright top to darker bottom.
    if style.gloss > 0.0 {
        let gloss_rect = graphics::Rect::new(rect.x, rect.y, rect.w, rect.h * 0.55);
        let gloss = graphics::Mesh::new_rounded_rectangle(
            ctx,
            graphics::DrawMode::fill(),
            gloss_rect,
            radius,
            Color::new(1.0, 1.0, 1.0, style.gloss),
        )?;
        canvas.draw(&gloss, DrawParam::default());
    }

    // 4. Border.
    if style.border_width > 0.0 {
        let border = graphics::Mesh::new_rounded_rectangle(
            ctx,
            graphics::DrawMode::Stroke(
                graphics::StrokeOptions::default().with_line_width(style.border_width),
            ),
            rect,
            radius,
            style.border_color,
        )?;
        canvas.draw(&border, DrawParam::default());
    }

    // 5. Thin bright inner highlight line (the glossy lip).
    if style.highlight {
        let inset = style.border_width + 2.0;
        let hl_rect = graphics::Rect::new(
            rect.x + inset,
            rect.y + inset,
            (rect.w - 2.0 * inset).max(0.0),
            (rect.h - 2.0 * inset).max(0.0),
        );
        let hl = graphics::Mesh::new_rounded_rectangle(
            ctx,
            graphics::DrawMode::Stroke(graphics::StrokeOptions::default().with_line_width(1.5)),
            hl_rect,
            (radius - inset).max(0.0),
            Color::new(1.0, 1.0, 1.0, 0.22),
        )?;
        canvas.draw(&hl, DrawParam::default());
    }

    Ok(())
}


// Draw a frosted-glass panel. `backdrop` must be a window-sized capture of everything behind the
// panel (texel == screen pixel); the glass shader samples it at each fragment's screen position,
// blurs and tints it, and masks the result to a rounded rectangle. `resolution` is the window size
// the backdrop was captured at. Build a fresh ShaderParams per call so callers holding only an
// immutable &Shaders can still use it.
pub fn draw_glass_panel(
    ctx: &mut Context,
    canvas: &mut graphics::Canvas,
    glass_shader: &graphics::Shader,
    image_cache: &mut ImageCache,
    backdrop: &Image,
    resolution: (f32, f32),
    rect: graphics::Rect,
    radius: f32,
    style: &GlassStyle,
) -> GameResult {
    let uniforms = GlassUniforms {
        resolution_rect: Std140Vec4 {
            x: resolution.0,
            y: resolution.1,
            z: rect.w,
            w: rect.h,
        },
        tint_top: Std140Vec4 {
            x: style.tint_top.r,
            y: style.tint_top.g,
            z: style.tint_top.b,
            w: style.tint_top.a,
        },
        tint_bottom: Std140Vec4 {
            x: style.tint_bottom.r,
            y: style.tint_bottom.g,
            z: style.tint_bottom.b,
            w: style.tint_bottom.a,
        },
        geometry: Std140Vec4 {
            x: radius,
            y: style.blur,
            z: rect.x,
            w: rect.y,
        },
        optics: Std140Vec4 {
            x: style.refraction,
            y: style.saturation,
            z: style.grain,
            w: style.sheen,
        },
        bevel: Std140Vec4 {
            x: style.bevel_light,
            y: style.bevel_dark,
            z: style.opacity,
            w: 0.0,
        },
    };

    // Render the panel into its own offscreen image, NOT straight onto `canvas`. The glass shader
    // uses group(3) params, and ggez never unbinds params once set (set_default_shader only resets
    // the shader) — so drawing glass directly on `canvas` leaves the GlassUniforms bind group at
    // group 3, and the next default-shader draw (e.g. the menu video) trips a "bind group at index 3
    // incompatible" validation crash. Compositing an offscreen image back with the default shader
    // keeps the param state fully contained (same approach as draw_image_with_blur). The shader
    // re-derives true screen position from origin_x/origin_y, so backdrop sampling stays correct.
    // The target comes from the render-target pool: allocating a texture per panel per frame is
    // what made dragging UI feel laggy.
    let panel_w = rect.w.max(1.0).ceil() as u32;
    let panel_h = rect.h.max(1.0).ceil() as u32;
    let panel_img = image_cache.acquire_render_target(ctx, panel_w, panel_h);

    // Params are rebuilt per call: ggez 0.9.3's ShaderParams::set_uniforms binds the whole arena
    // buffer, so its dynamic offset overruns on the second update in a frame (validation crash).
    // A small bind-group build per panel is cheap next to the texture allocations the pool avoids.
    let params = graphics::ShaderParamsBuilder::new(&uniforms).build(ctx);
    {
        let mut panel_canvas =
            graphics::Canvas::from_image(ctx, panel_img.clone(), Some(Color::new(0.0, 0.0, 0.0, 0.0)));
        panel_canvas.set_shader(glass_shader);
        panel_canvas.set_shader_params(&params);
        panel_canvas.draw(
            backdrop,
            DrawParam::default()
                .dest([0.0, 0.0])
                .scale([rect.w / backdrop.width() as f32, rect.h / backdrop.height() as f32]),
        );
        panel_canvas.set_default_shader();
        panel_canvas.finish(ctx)?;
    }

    canvas.draw(&panel_img, DrawParam::default().dest([rect.x, rect.y]));

    Ok(())
}



fn get_gateway_hover_images<'a>(image_cache: &'a mut ImageCache, ctx: &mut Context, building: &str, location: &Location, time: &u8) -> GameResult<Vec<(Image, bool)>> {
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

fn queue_gateway_hover_images(image_cache: &mut ImageCache, building: &str, location: &Location, time: &u8) -> GameResult<()> {
    if let Some(gateways) = &location.gateways {
        for gateway in gateways {
            let hover_path = if *time < 3 { format!("/locations/{}/{}/gateways/{}.webp", 
                &building.to_lowercase(), 
                &location.name.to_lowercase(), 
                &gateway.leading_to_location) } else { format!("/locations/{}/{}/night_gateways/{}.webp", 
                &building.to_lowercase(), 
                &location.name.to_lowercase(), 
                &gateway.leading_to_location) };
            image_cache.request(&hover_path);
        }
    }

    Ok(())
}






fn check_phone_book_images(phone_book_images: &mut HashMap<usize, Vec<PhoneBookImage>>, character_stats: &AllCharacterStats, ctx: &mut Context) {
    let mut page = 0;

    phone_book_images.clear();
        
    let total_phone_book = PHONEBOOK_IMAGES_PER_ROW * 3; // images per page

    for (i, (name, _character)) in character_stats.characters.iter()
    .filter(|(_, character)| character.phone_number)
    .enumerate() {            
        let image_path = format!("/phone_ui/calling/icons/{}.png", name.to_lowercase());

        // Calculate row and column within the current page
        let row = (i % total_phone_book) / PHONEBOOK_IMAGES_PER_ROW;
        let col = (i % total_phone_book) % PHONEBOOK_IMAGES_PER_ROW;

        // Calculate page number
        page = i / total_phone_book;
        
        let col_x = col as f32;
        let row_y = row as f32;
                    
        let page_numbers = phone_book_images.get_mut(&page);
        if let Some(existing_page) = page_numbers {
            existing_page.push(PhoneBookImage {
                image: image_path,
                name: name.clone(),
                col_x,
                row_y,
                page: page as i32,
            });
        } else {
            phone_book_images.insert(page, vec![PhoneBookImage {
                image: image_path.clone(),
                name: name.clone(),
                col_x,
                row_y,
                page: page as i32,
            }]);

        }
    }

    
}


// fn calculate_movie_scale_and_position(
//     frame_width: f32,
//     frame_height: f32,
//     viewport_width: f32,
//     viewport_height: f32,
//     offset_x: f32,
//     offset_y: f32,
//     display_type: &MovieDisplayType,
// ) -> (f32, f32, f32) {
//     let scale: f32;
//     let dest_x: f32;
//     let dest_y: f32;

//     match display_type {
//         MovieDisplayType::Fullscreen => {
//             scale = viewport_height / frame_height;
//             dest_x = offset_x + (viewport_width - frame_width * scale) / 2.0;
//             dest_y = offset_y;
//         }
//         MovieDisplayType::Right => {
//             let scale: f32 = viewport_height / frame_height as f32;
//             let scaled_video_width = frame_width as f32 * scale;

//             // Position the video on the right side of the viewport
//             let dest_x = offset_x + viewport_width - scaled_video_width;
//             let dest_y = (win_height - frame_height) as f32 * scale) / 2.0;
//         }
//         MovieDisplayType::Left => {
//             scale = viewport_height / frame_height;
//             dest_x = offset_x;
//             dest_y = offset_y + (viewport_height - frame_height * scale) / 2.0;
//         }
//         MovieDisplayType::Phone => {
//             scale = (viewport_height * 0.8) / frame_height;
//             dest_x = offset_x + (viewport_width - frame_width * scale) / 2.0;
//             dest_y = offset_y + (viewport_height - frame_height * scale) / 2.0;
//         }
//     }

//     (scale, dest_x, dest_y)
// }



fn draw_image_with_optional_hover(
    canvas: &mut graphics::Canvas,
    glow_shader: &graphics::Shader,
    image: &Image,
    scale_x: f32,
    scale_y: f32,
    x_pos: f32,
    y_pos: f32,
    hover: bool,
    outer_glow_size: f32,
    base_color: graphics::Color,
    hover_color: graphics::Color,
) -> () {
    if hover {
        canvas.set_shader(glow_shader);
        // canvas.draw(image, DrawParam::default()
        //     .scale([scale_x * (1.0 + outer_glow_size), scale_y  * (1.0 + outer_glow_size)])
        //     .dest([x_pos - (outer_glow_size * 0.5) * image.width() as f32 * scale_x, y_pos - (outer_glow_size * 0.5) * image.height() as f32 * scale_y])
        //     .color([1.0, 1.0, 1.0, 1.0]));

        
        canvas.draw(image, DrawParam::default()
            .scale([scale_x + (outer_glow_size / image.width() as f32), scale_y + (outer_glow_size / image.height() as f32)])
            .dest([x_pos - outer_glow_size * 0.5, y_pos - outer_glow_size * 0.5])
            .color(base_color));

        canvas.set_default_shader();
    }

    canvas.draw(image, DrawParam::default()
        .scale([scale_x, scale_y])
        .dest([x_pos, y_pos]) // fixed: was scale_y
        .color(if hover { hover_color } else { base_color }));

}



pub fn draw_image_in_grayscale(
    canvas: &mut graphics::Canvas,
    grayscale_shader: &graphics::Shader,
    image: &Image,
    scale_x: f32,
    scale_y: f32,
    x_pos: f32,
    y_pos: f32,
) -> GameResult {

    canvas.set_shader(grayscale_shader);
    // canvas.draw(image, DrawParam::default()
    //     .scale([scale_x * (1.0 + outer_glow_size), scale_y  * (1.0 + outer_glow_size)])
    //     .dest([x_pos - (outer_glow_size * 0.5) * image.width() as f32 * scale_x, y_pos - (outer_glow_size * 0.5) * image.height() as f32 * scale_y])
    //     .color([1.0, 1.0, 1.0, 1.0]));

    
    canvas.draw(image, DrawParam::default()
        .scale([scale_x, scale_y])
        .dest([x_pos, y_pos])
        .color([1.0, 1.0, 1.0, 1.0]));

    canvas.set_default_shader();




    Ok(())
}



fn draw_image_with_blur(
    ctx: &mut Context,
    canvas: &mut graphics::Canvas,
    blur_shader: &graphics::Shader,
    params: &ShaderParams<BlurUniforms>,
    second_pass_params: &ShaderParams<BlurUniforms>,
    image_cache: &mut ImageCache,
    image: &Image,
    scale_x: f32,
    scale_y: f32,
    x_pos: f32,
    y_pos: f32,
) -> GameResult {
    // Pooled targets: this runs every dirty frame for dialogue backgrounds, and allocating two
    // background-sized textures per frame was a major source of input lag.
    let first_pass_image = image_cache.acquire_render_target(ctx, image.width(), image.height());
    let mut first_pass_canvas = graphics::Canvas::from_image(ctx, first_pass_image.clone(), Some(graphics::Color::new(0.0, 0.0, 0.0, 0.0)));

    first_pass_canvas.set_shader(blur_shader);
    first_pass_canvas.set_shader_params(params);
    first_pass_canvas.draw(
        image,
        DrawParam::default().dest([0.0, 0.0]),
    );
    first_pass_canvas.set_default_shader();
    first_pass_canvas.finish(ctx)?;

    // Second pass (vertical blur)
    let second_pass_image = image_cache.acquire_render_target(ctx, image.width(), image.height());
    let mut second_pass_canvas = graphics::Canvas::from_image(ctx, second_pass_image.clone(), Some(graphics::Color::new(0.0, 0.0, 0.0, 0.0)));

    second_pass_canvas.set_shader(blur_shader);
    second_pass_canvas.set_shader_params(second_pass_params);
    second_pass_canvas.draw(
        &first_pass_image,
        DrawParam::default().dest([0.0, 0.0]),
    );
    second_pass_canvas.set_default_shader();
    second_pass_canvas.finish(ctx)?;

    // Draw the final blurred image to the main canvas
    canvas.draw(
        &second_pass_image,
        DrawParam::default()
            .scale([scale_x, scale_y])
            .dest([x_pos, y_pos]),
    );

    Ok(())
}



pub fn draw_text_with_stroke(canvas: &mut graphics::Canvas, text: &str, font_name: &str, font_size: f32, stroke_size: f32, x_pos: f32, y_pos: f32, text_inner_color: graphics::Color, text_stroke_color: graphics::Color) -> GameResult {
            let name_text = graphics::Text::new(
            graphics::TextFragment::new(text)
                .scale(font_size)
                .font(font_name)
        );
        
        // Draw black stroke for name (offset in 4 directions)
        // Scale stroke size with font size
        // let stroke_size = font_size * 0.05;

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
        
        // Draw name stroke and name
        for (dx, dy) in stroke_offsets.iter() {
            canvas.draw(&name_text, DrawParam::default()
                .dest([x_pos + dx, y_pos + dy])
                .color(text_stroke_color));
        }
        canvas.draw(&name_text, DrawParam::default()
            .dest([x_pos, y_pos])
            .color(text_inner_color));

        Ok(())
}


pub fn draw_centralized_text_with_stroke(ctx: &Context, canvas: &mut graphics::Canvas, text: &str, font_name: &str, font_size: f32, x_pos: f32, y_pos: f32, text_inner_color: graphics::Color, text_stroke_color: graphics::Color) -> GameResult {
        let name_text = graphics::Text::new(
        graphics::TextFragment::new(text)
            .scale(font_size)
            .font(font_name)
        );
        let text_width = name_text.dimensions(ctx).unwrap().w as f32;
        let centered_x_pos = x_pos - (text_width / 2.0);

        // Draw black stroke for name (offset in 4 directions)
        // Scale stroke size with font size
        let stroke_size = font_size * 0.05;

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
        
        // Draw name stroke and name
        for (dx, dy) in stroke_offsets.iter() {
            canvas.draw(&name_text, DrawParam::default()
                .dest([centered_x_pos + dx, y_pos + dy])
                .color(text_stroke_color));
        }
        canvas.draw(&name_text, DrawParam::default()
            .dest([centered_x_pos, y_pos])
            .color(text_inner_color));

        Ok(())
}




pub fn draw_vertically_centralized_text_with_stroke(ctx: &Context, canvas: &mut graphics::Canvas, text: &str, font_name: &str, font_size: f32, stroke_size: f32, x_pos: f32, y_pos: f32, text_inner_color: graphics::Color, text_stroke_color: graphics::Color) -> GameResult {
        let name_text = graphics::Text::new(
        graphics::TextFragment::new(text)
            .scale(font_size)
            .font(font_name)
        );
        let text_height = name_text.dimensions(ctx).unwrap().h as f32;
        let centered_y_pos = y_pos - (text_height / 2.0);

        // Draw black stroke for name (offset in 4 directions)
        // Scale stroke size with font size
        // let stroke_size = font_size * 0.05;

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
        
        // Draw name stroke and name
        for (dx, dy) in stroke_offsets.iter() {
            canvas.draw(&name_text, DrawParam::default()
                .dest([x_pos + dx, centered_y_pos + dy])
                .color(text_stroke_color));
        }
        canvas.draw(&name_text, DrawParam::default()
            .dest([x_pos, centered_y_pos])
            .color(text_inner_color));

        Ok(())
}



// fn draw_glass(
//     ctx: &mut Context,
//     canvas: &mut graphics::Canvas,
//     glass_shader: &graphics::Shader,
//     glass_params: &ShaderParams<GlassUniforms>,
//     mesh: &graphics::Mesh,
//     x_pos: f32,
//     y_pos: f32,
//     width: u32,
//     height: u32,
// ) -> GameResult {
//     let format = ctx.gfx.surface_format();

//     let glass_image = graphics::Image::new_canvas_image(ctx, format, width, height, 1);
//     let mut glass_canvas = graphics::Canvas::from_image(ctx, glass_image.clone(), Some(graphics::Color::new(0.0, 0.0, 0.0, 0.0)));

//     glass_canvas.set_shader(glass_shader);
//     glass_canvas.set_shader_params(glass_params);
//     glass_canvas.draw(
//         mesh,
//         DrawParam::default().dest([0.0, 0.0]),
//     );
//     glass_canvas.set_default_shader();
//     glass_canvas.finish(ctx)?;

//     canvas.draw(
//         &glass_image,
//         DrawParam::default()
//             .dest([x_pos, y_pos]),
//     );

//     Ok(())
// }

fn draw_phone_message_notifications(
    ctx: &mut Context,
    canvas: &mut graphics::Canvas,
    image_cache: &mut ImageCache,
    phone_x: f32,
    phone_top_y: f32,
    phone_width: f32,
    phone_message_notifications_alerts: &VecDeque<(std::string::String, i16)>,
) -> GameResult {
        for (i, (sender, remaining_time)) in phone_message_notifications_alerts.iter().enumerate() {
            // Calculate opacity based on remaining time (5000ms total duration)
            let opacity = if *remaining_time > 3000 { 1.0 } else { *remaining_time as f32 / 3000.0};

            let padding = 0.05 * phone_width;
            let icon_width = phone_width - 2.0 * padding;

                    // Load and draw the notification icon
            let small_icon_path = format!("/phone_ui/small_icons/{}.webp", sender.to_lowercase());
            let icon = check_image_cache(image_cache, ctx, &small_icon_path);

            let icon_scale = icon_width / icon.as_ref().unwrap().width() as f32;

            canvas.draw(*icon.as_ref().unwrap(), DrawParam::default()
            .dest([phone_x + padding, phone_top_y + padding])
            .scale([icon_scale, icon_scale])
            .color([1.0, 1.0, 1.0, opacity]));


            // let message_icon = check_image_cache(image_cache, ctx, &format!("/phone_ui/home_icons/messages.png"));
            // let message_icon_scale = (phone_width * 0.25) / message_icon.as_ref().unwrap().width() as f32;
            // canvas.draw(*message_icon.as_ref().unwrap(), DrawParam::default()
            //     .dest([phone_x + padding, phone_top_y + padding + icon_width])
            //     .scale([message_icon_scale, message_icon_scale])
            //     .color([1.0, 1.0, 1.0, opacity]));

            let sender_as_string = &sender.to_string();

            canvas.set_premultiplied_text(false);
    
            draw_centralized_text_with_stroke(ctx, 
                canvas, 
                "New Message", 
                "HostGroteskBoldExtra", 
                75.0 * icon_scale,
                 phone_x + phone_width * 0.5, 
                 phone_top_y + padding + icon_width, 
                 graphics::Color::new(1.0, 1.0, 1.0, opacity),
                 graphics::Color::new(0.0, 0.0, 0.0, opacity))?;

            draw_centralized_text_with_stroke(ctx, 
                canvas, 
                sender_as_string, 
                "HostGroteskBoldExtra", 
                100.0 * icon_scale,
                 phone_x + phone_width * 0.5, 
                 phone_top_y + padding * 3.8 + icon_width, 
                 graphics::Color::new(1.0, 1.0, 1.0, opacity),
                 graphics::Color::new(0.0, 0.0, 0.0, opacity))?;


        }

    Ok(())
}

fn activated_characters_check(location: &Location, activated_characters: &mut Vec<Character>) {
    // let mut activated_characters = Vec::new();
    if let Some(characters) = &location.characters {
        for character in characters {
            activated_characters.push(character.clone());
        }
    }
}
