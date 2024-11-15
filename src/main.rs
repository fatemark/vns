use ggez::{Context, GameResult};
use ggez::graphics::{self, DrawParam, Image, Drawable};
use ggez::event::{self, EventHandler};
use ggez::input::keyboard::{KeyCode, KeyInput};
use ggez::audio::{self, SoundSource};

use std::path::Path;
use std::collections::HashMap;
use serde_json::Value;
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
mod characters;


use player::Player;
use world::WorldState;
use dialogue::DialogueState;
use locations::get_location;
use phone::{get_phone_book_offsets_from_config, get_phone_book_offsets, get_first_phonebook_area_from_config};
use constants::{BACKGROUND_WIDTH, BACKGROUND_HEIGHT};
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

    fn request_ui_change(&self) -> Option<UIChange> {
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
    background: Image,
    character_hover_image: Option<Image>,
    stats_menu: Image,
    stats_menu_small_phone_hover: Image,
    in_phone: bool,
    big_phone_homepage: Image,
    small_phone_hover: bool,
    phone_button_hover_images: HashMap<String, Image>,
    hovering_button: bool,
    hovering_button_type: Option<String>,
    in_app: Option<String>,
    phone_quick_save: Image,
    phone_calling_home: Image,
    phone_bank: Image,
    phone_dating_home: Image,
    phone_dating_buy: Image,
    phone_gallery_home: Image,
    phone_messages_full_message: Image,
    phone_messages_home: Image,
    phone_messages_read_message: Image,
    phone_book_images: Vec<PhoneBookImage>,
    phone_book_hover: Option<String>,
    calling_active_page: i32,
    background_music: BackgroundMusic,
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



impl MainState {
    fn new(ctx: &mut Context, player: Player) -> GameResult<MainState> {
        
        // Load stats menu overlay
        let stats_menu = Image::from_path(ctx, format!("/phone_ui/{}/stats_ui.png", player.phone_background.to_lowercase()))?;
        let stats_menu_small_phone_hover = Image::from_path(ctx, format!("/phone_ui/{}/stats_ui_phone_light.png", player.phone_background.to_lowercase()))?;
        let big_phone_homepage = Image::from_path(ctx, format!("/phone_ui/{}/big.png", player.phone_background.to_lowercase()))?;
        
        let mut phone_button_hover_images = HashMap::new();
        let phone = phone::get_phone();
        for (button_type, button) in &phone.phone_buttons {
            let hover_path = format!("/phone_ui/{}/{}_hover.png", player.phone_background.to_lowercase(), button_type);
            phone_button_hover_images.insert(button_type.clone(), Image::from_path(ctx, hover_path)?);
        }


        let in_dialogue = player.in_dialogue;

        // Load background and hover images
        let location = get_location(&player);
        let (background, character_hover_image) = if let Some(character) = &location.character {
            let bg_path = format!("/locations/{}/{}/{}.webp", 
                &player.building.to_lowercase(), 
                location.name.to_lowercase(), 
                character.name.to_lowercase());
            let hover_path = format!("/locations/{}/{}/{}_hover.webp",
                &player.building.to_lowercase(),
                location.name.to_lowercase(),
                character.name.to_lowercase());
            
            (
                Image::from_path(ctx, &bg_path)?,
                Some(Image::from_path(ctx, hover_path)?)
            )
        } else {
            let bg_path = format!("/locations/{}/{}/default.webp",
                &player.building.to_lowercase(),
                location.name.to_lowercase());
            (Image::from_path(ctx, &bg_path)?, None)
        };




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
        let phone_bank: Image = Image::from_path(ctx, format!("/phone_ui/{}/apps/bank.png", &player.phone_background.to_lowercase()))?;
        // dating app
        let phone_dating_home: Image = Image::from_path(ctx, format!("/phone_ui/{}/apps/date_app/home.png", &player.phone_background.to_lowercase()))?;
        let phone_dating_buy: Image = Image::from_path(ctx, format!("/phone_ui/{}/apps/date_app/buy.png", &player.phone_background.to_lowercase()))?;
        // gallery app
        let phone_gallery_home: Image = Image::from_path(ctx, format!("/phone_ui/{}/apps/gallery/home.png", &player.phone_background.to_lowercase()))?;
        let phone_messages_full_message: Image = Image::from_path(ctx, format!("/phone_ui/{}/apps/messages/full_message.png", &player.phone_background.to_lowercase()))?;
        let phone_messages_home: Image = Image::from_path(ctx, format!("/phone_ui/{}/apps/messages/home.png", &player.phone_background.to_lowercase()))?;
        let phone_messages_read_message: Image = Image::from_path(ctx, format!("/phone_ui/{}/apps/messages/read_message.png", &player.phone_background.to_lowercase()))?;



        let mut background_music = audio::Source::new(ctx, "/sounds/background.mp3")?;
        background_music.set_repeat(true);  // Set music to loop
        background_music.play(ctx)?;  // Play music
        background_music.set_volume(0.3);
        
        if player.in_dialogue {
            Ok(MainState {
                current_state: Box::new(DialogueState::new(ctx, player.clone())?),
                player,
                in_dialogue,
                background,
                character_hover_image,
                stats_menu,
                in_phone: false,
                small_phone_hover: false,
                stats_menu_small_phone_hover,
                big_phone_homepage,
                phone_button_hover_images,
                hovering_button: false,
                hovering_button_type: None,
                in_app: None,
                phone_quick_save,
                phone_calling_home,
                phone_bank,
                phone_dating_home,
                phone_dating_buy,
                phone_gallery_home,
                phone_messages_full_message,
                phone_messages_home,
                phone_messages_read_message,
                phone_book_images,
                phone_book_hover: None,
                calling_active_page: 0,
                background_music: BackgroundMusic {
                    background_music,
                    background_music_volume: 0.5,
                    background_music_playing: true,
                },
            })
        } else {
            Ok(MainState {
                current_state: Box::new(WorldState::new(ctx, player.clone())?),
                player,
                in_dialogue,
                background,
                character_hover_image,
                stats_menu,
                in_phone: false,
                small_phone_hover: false,
                stats_menu_small_phone_hover,
                big_phone_homepage,
                phone_button_hover_images,
                hovering_button: false,
                hovering_button_type: None,
                in_app: None,
                phone_quick_save,
                phone_calling_home,
                phone_bank,
                phone_dating_home,
                phone_dating_buy,
                phone_gallery_home,
                phone_messages_full_message,
                phone_messages_home,
                phone_messages_read_message,
                phone_book_images,
                phone_book_hover: None,
                calling_active_page: 0,
                background_music: BackgroundMusic {
                    background_music,
                    background_music_volume: 0.5,
                    background_music_playing: true,
                },
            })
        }
    }

    fn transition_state(&mut self, ctx: &mut Context, state_type: GameStateType) -> GameResult {
        // Get updated player state
        self.player = self.current_state.get_player();
        self.in_dialogue = matches!(state_type, GameStateType::Dialogue);
    
        // Update background and hover images when transitioning to World state
        if matches!(state_type, GameStateType::World) {
            // Load new location and images
            let location = get_location(&self.player);
            let (new_background, new_hover_image) = if let Some(character) = &location.character {
                let bg_path = format!("/locations/{}/{}/{}.webp", 
                    &self.player.building.to_lowercase(), 
                    location.name.to_lowercase(), 
                    character.name.to_lowercase());
                let hover_path = format!("/locations/{}/{}/{}_hover.webp",
                    &self.player.building.to_lowercase(),
                    location.name.to_lowercase(),
                    character.name.to_lowercase());
                
                (
                    Image::from_path(ctx, &bg_path)?,
                    Some(Image::from_path(ctx, hover_path)?)
                )
            } else {
                let bg_path = format!("/locations/{}/{}/default.webp",
                    &self.player.building.to_lowercase(),
                    location.name.to_lowercase());
                (Image::from_path(ctx, &bg_path)?, None)
            };
    
            // Update the MainState images
            self.background = new_background;
            self.character_hover_image = new_hover_image;
        }
    
        // Create new state
        self.current_state = match state_type {
            GameStateType::Dialogue => Box::new(DialogueState::new(ctx, self.player.clone())?),
            GameStateType::World => Box::new(WorldState::new(ctx, self.player.clone())?),
        };
        
        Ok(())
    }

    fn draw_shared_elements(&self, ctx: &mut Context, canvas: &mut graphics::Canvas) -> GameResult {
        let window_size = ctx.gfx.window().inner_size();
        let window_width = window_size.width as f32;
        let window_height = window_size.height as f32;
        
        // Get scaled dimensions
        let (viewport_width, viewport_height, offset_x, offset_y) = 
            self.current_state.get_scaled_dimensions(window_width, window_height);
        
        // Calculate scaling factors
        let scale_x = viewport_width / self.background.width() as f32;
        let scale_y = viewport_height / self.background.height() as f32;

        // Draw background
        canvas.draw(&self.background, DrawParam::default()
            .scale([scale_x, scale_y])
            .dest([offset_x, offset_y]));

        // Draw character hover image if present
        if let Some(hover_image) = &self.character_hover_image {
            let is_hovering = if let Some(world_state) = self.current_state.as_any().downcast_ref::<WorldState>() {
                world_state.is_hovering
            } else {
                false
            };

            canvas.draw(hover_image, DrawParam::default()
                .scale([scale_x, scale_y])
                .dest([offset_x, offset_y])
                .color([1.0, 1.0, 1.0, if is_hovering { 1.0 } else { 0.0 }]));
        }


        // Draw stats menu
        canvas.draw(&self.stats_menu, DrawParam::default()
            .scale([scale_x, scale_y])
            .dest([offset_x, offset_y])
            .color([1.0, 1.0, 1.0, if self.in_dialogue || self.in_phone || self.small_phone_hover || self.hovering_button { 0.0 } else { 1.0 }]));
    

        canvas.draw(&self.stats_menu_small_phone_hover, DrawParam::default()
            .scale([scale_x, scale_y])
            .dest([offset_x, offset_y])
            .color([1.0, 1.0, 1.0, if self.small_phone_hover { 1.0 } else { 0.0 }]));

        canvas.draw(&self.big_phone_homepage, DrawParam::default()
            .scale([scale_x, scale_y])
            .dest([offset_x, offset_y])
            .color([1.0, 1.0, 1.0, if self.in_phone && !self.hovering_button { 1.0 } else { 0.0 }]));

            if self.hovering_button && self.hovering_button_type.is_some() {
                let hover_image = self.phone_button_hover_images.get(self.hovering_button_type.as_ref().unwrap());
                if let Some(image) = hover_image {
                    canvas.draw(image, DrawParam::default()
                        .scale([scale_x, scale_y])
                        .dest([offset_x, offset_y])
                        .color([1.0, 1.0, 1.0, 1.0]));
                }
            }





        // Handle drawing for in_app home screen
        if let Some(in_app) = &self.in_app {
            let image: Option<&Image> = match in_app.as_str() {
                "bank" => Some(&self.phone_bank),
                "date_app" => Some(&self.phone_dating_home),
                "gallery" => Some(&self.phone_gallery_home),
                "messages" => Some(&self.phone_messages_home),
                "calling" => Some(&self.phone_calling_home),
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
        }



        




        Ok(())
    }


    
}


impl EventHandler for MainState {
    fn update(&mut self, ctx: &mut Context) -> GameResult {
        // Check for state transition
        if let Some(next_state) = self.current_state.next_state() {
            self.transition_state(ctx, next_state)?;
        }
    
        // Check for UI change requests
        if let Some(ui_change) = self.current_state.request_ui_change() {
            if let Some(in_phone) = ui_change.in_phone {
                self.in_phone = in_phone;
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
            }

            if let Some(back_button_click) = ui_change.back_button_click {
                if self.in_phone && self.in_app.is_some() && back_button_click {
                    if self.in_app.as_deref() == Some("calling") {
                        if self.calling_active_page > 0 {
                            self.calling_active_page -= 1;
                        }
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

        }

        // set in_phone to true if phone_dev_mode is true
        if self.player.phone_dev_mode {
            self.in_phone = true;
        }
        // self.in_app = Some("calling".to_string()); //temporary
    
        self.current_state.update(ctx)
    }

    fn draw(&mut self, ctx: &mut Context) -> GameResult {
        let mut canvas = graphics::Canvas::from_frame(ctx, None);
        
        // Draw shared elements first (background layer)
        self.draw_shared_elements(ctx, &mut canvas)?;
        
        // Draw state-specific elements on top
        self.current_state.draw(ctx, &mut canvas)?;

        
        canvas.finish(ctx)?;
        Ok(())
    }

    fn key_down_event(&mut self, ctx: &mut Context, input: KeyInput, repeated: bool) -> GameResult {
        self.current_state.key_down_event(ctx, input, repeated)
    }

    fn mouse_button_down_event(
        &mut self,
        ctx: &mut Context,
        button: event::MouseButton,
        x: f32,
        y: f32,
    ) -> GameResult {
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
        let window_size = ctx.gfx.window().inner_size();
        let window_width = window_size.width as f32;
        let window_height = window_size.height as f32;
        let (viewport_width, viewport_height, offset_x, offset_y) = 
            self.current_state.get_scaled_dimensions(window_width, window_height);
        let mouse_pos = &ctx.mouse.position();

        // Use actual background dimensions instead of constants
        let scale_x = viewport_width / self.background.width() as f32;
        let scale_y = viewport_height / self.background.height() as f32;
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
        

        Ok(())
    }



}

pub fn main() -> GameResult {
    // println!("Starting menu...");
    // let output = Command::new("python3")
    //     .arg("menu/menu.py")
    //     .output()
    //     .expect("Failed to execute Python script");
    
    // println!("Python stdout: {:?}", String::from_utf8_lossy(&output.stdout));
    // println!("Python stderr: {:?}", String::from_utf8_lossy(&output.stderr));
    
    // let game = String::from_utf8_lossy(&output.stdout)
    //     .trim()
    //     .split_whitespace()  // Split by whitespace
    //     .next()  // Take the first number
    //     .and_then(|s| s.parse::<i32>().ok())  // Parse it
    //     .unwrap_or(0);  // Default to 0 if parsing fails

    // println!("Game value: {}", game);

    
    let args: Vec<String> = std::env::args().collect();
    let dev_mode = args.contains(&"--dev".to_string());
    let phone_dev_mode = args.contains(&"--phone".to_string());
    let app_dev_mode = args.contains(&"--app".to_string());

    let mut player = player::read_player_json("0");
    player.dev_mode = dev_mode;  // Set the dev_mode flag
    player.app_dev_mode = app_dev_mode;
    player.phone_dev_mode = phone_dev_mode;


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