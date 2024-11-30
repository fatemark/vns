use ggez::{graphics, Context, GameResult};
use ggez::event::{self, MouseButton};
use ggez::graphics::{Image, DrawParam, FontData};
use ggez::input::mouse;
use ggez::input::keyboard::KeyInput;
use ggez::graphics::Drawable;
use serde::{Serialize, Deserialize};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::thread;
use std::any::Any;


use crate::{GameState, MainState, ScaledDrawing, DialogueState, GameStateType, UIChange};


use crate::player::{Player, PlayerStats};
use crate::locations::{Location, get_location, write_gateways, write_character_position, get_default_location};
use crate::helper::{format_number, format_bank_balance};
use crate::constants::{BACKGROUND_WIDTH, BACKGROUND_HEIGHT};
use crate::phone::{
    Phone,
     write_phone,
     get_phone, 
     get_phone_physical_buttons, 
     write_phone_physical_buttons, 
     PhonePhysicalButtons, 
     get_first_phonebook_area_from_config,
     get_small_phone_icon_debug_config,
     get_read_unread_message_config,
     write_read_unread_message_config,
     PhoneLocation};
use crate::phone_apps::messages::{Messages, MessagesBySender, Message, get_unix_time};

const STATS_FONT: &str = "MeowScript";
const DEFAULT_STAT_TEXT_COLOR: graphics::Color = graphics::Color::new(0.0, 0.0, 0.0, 1.0);
const MENU_HEIGHT: f32 = 80.0;
const EXIT_BUTTON_WIDTH: f32 = 200.0;
const EXIT_BUTTON_HEIGHT: f32 = 50.0;

#[derive(Clone, Serialize, Deserialize)] 
pub struct Character {
    pub name: String,
    pub position: Position,
}



#[derive(Clone, Serialize, Deserialize)] 
 
pub struct Position {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}


// Add these fields to WorldState
pub struct WorldState {
    player: Player,
    current_location: Location,
    pub is_hovering: bool,
    dev_mode: bool,
    should_transition_to_dialogue: bool,
    should_reload_world: bool,
    gateway_hover_images: Vec<(Image, bool)>, // (image, is_hovering)
    selected_character: bool,
    selected_gateway_index: Option<usize>,
    is_hovering_gateway: bool,
    hover_gateway_index: Option<usize>,
    exit_hover: bool,
    small_phone_hover: bool,
    in_phone: bool,
    phone: Phone,
    phone_hover: bool,
    phone_button_hover: Option<String>,
    phone_dev_mode_options: DevMode,
    in_app: Option<String>,
    phone_physical_buttons_state: PhonePhysicalButtonsState,
}

pub struct PhonePhysicalButtonsState {
    phone_physical_buttons: PhonePhysicalButtons,
    phone_physical_home_button_hover: bool,
    phone_physical_back_button_hover: bool,
    phone_physical_back_button_clicked: bool,
    phone_physical_forward_button_hover: bool,
    phone_physical_forward_button_clicked: bool,
}

pub struct DevMode {
    phone_dev_mode: bool,
    home_button_select:bool,
    back_button_select: bool,
    forward_button_select: bool,
    dev_phone_selected: bool,
    dev_phone_button_selected: bool,
    dev_phone_button_hover_name: Option<String>,
    dev_small_phone_selected: bool,
    dev_big_phone_selected: bool,
    big_phone_button_hover_name: Option<String>,
    dev_read_unread_message_selected: bool,
    dev_read_unread_message_hover_postion: PhoneLocation,
}


// Update the new function
impl WorldState {
    pub fn new(ctx: &mut Context, player: Player) -> GameResult<WorldState> {

        let mut dev_mode = player.dev_mode;
        if player.dialogue_dev_mode {
            dev_mode = false;
        }
        println!("dev_mode: {:?}", dev_mode);
        let font_data = FontData::from_path(ctx, "/fonts/MeowScript-Regular.ttf")?;
        ctx.gfx.add_font("MeowScript", font_data);





        let location = get_location(&player);
        
        
    
        // Load gateway hover images
        let gateway_hover_images = if let Some(gateways) = &location.gateways {
            let mut images = Vec::new();
            for gateway in gateways {
                let hover_path = format!("/locations/{}/{}/gateways/{}.webp", 
                    &player.building.to_lowercase(), 
                    location.name.to_lowercase(), 
                    gateway.leading_to_location);
                images.push((Image::from_path(ctx, hover_path)?, false));
            }
            images
        } else {
            Vec::new()
        };

        let phone = get_phone();
    
        let phone_dev_mode_options = DevMode {
            phone_dev_mode: player.phone_dev_mode,
            home_button_select: false,
            back_button_select: false,
            forward_button_select: false,
            dev_phone_selected: false,
            dev_phone_button_selected: false,
            dev_phone_button_hover_name: None,
            dev_small_phone_selected: false,
            dev_big_phone_selected: false,
            big_phone_button_hover_name: None,
            dev_read_unread_message_selected: false,
            dev_read_unread_message_hover_postion: get_read_unread_message_config(),
        };

        let phone_physical_buttons_state = PhonePhysicalButtonsState {
            phone_physical_buttons: get_phone_physical_buttons(),
            phone_physical_home_button_hover: false,
            phone_physical_back_button_hover: false,
            phone_physical_back_button_clicked: false,
            phone_physical_forward_button_hover: false,
            phone_physical_forward_button_clicked: false,
        };

        Ok(WorldState {
            player,
            current_location: location,
            is_hovering: false,
            dev_mode,
            should_transition_to_dialogue: false,
            should_reload_world: false,
            gateway_hover_images,
            selected_character: false,
            selected_gateway_index: None,
            is_hovering_gateway: false,
            hover_gateway_index: None,
            exit_hover: false,
            small_phone_hover: false,
            in_phone: false,
            phone,
            phone_hover: false,
            phone_button_hover: None,
            phone_dev_mode_options,
            in_app: None,
            phone_physical_buttons_state,
        })
    }

    // Add this helper method to handle character position updates
    fn update_position(&mut self, dx: f32, dy: f32, width: f32, height: f32) {
        if self.dev_mode {
            if self.selected_character {
                if let Some(character) = &mut self.current_location.character {
                    character.position.x += dx;
                    character.position.y += dy;
                    character.position.width += width;
                    character.position.height += height;
                }
            } else if let Some(gateway_index) = self.selected_gateway_index {
                if let Some(gateways) = &mut self.current_location.gateways {
                    if let Some(gateway) = gateways.get_mut(gateway_index) {
                        gateway.position.x += dx;
                        gateway.position.y += dy;
                        gateway.position.width += width;
                        gateway.position.height += height;
                    }
                }
            }
            
            if self.phone_dev_mode_options.phone_dev_mode {
            
                if self.phone_dev_mode_options.dev_small_phone_selected {
                    self.phone.small_phone_position.x += dx;
                    self.phone.small_phone_position.y += dy;
                    self.phone.small_phone_position.width += width;
                    self.phone.small_phone_position.height += height;
                } else if let Some(button_name) = self.phone_dev_mode_options.dev_phone_button_hover_name.as_ref() {
                    let button = self.phone.phone_buttons.get_mut(button_name).unwrap();
                    button.position.x += dx;
                    button.position.y += dy;
                    button.position.width += width;
                    button.position.height += height;
                } else if self.phone_dev_mode_options.dev_big_phone_selected {
                    self.phone.position.x += dx;
                    self.phone.position.y += dy;
                    self.phone.position.width += width;
                    self.phone.position.height += height;
                } else if let Some(button_name) = self.phone_dev_mode_options.big_phone_button_hover_name.as_ref() {
                    let button = self.phone.big_phone_buttons.get_mut(button_name).unwrap();
                    button.position.x += dx;
                    button.position.y += dy;
                    button.position.width += width;
                    button.position.height += height;
                } else if self.phone_dev_mode_options.home_button_select {
                    self.phone_physical_buttons_state.phone_physical_buttons.home_button.x += dx;
                    self.phone_physical_buttons_state.phone_physical_buttons.home_button.y += dy;
                    self.phone_physical_buttons_state.phone_physical_buttons.home_button.width += width;
                    self.phone_physical_buttons_state.phone_physical_buttons.home_button.height += height;
                } else if self.phone_dev_mode_options.back_button_select {
                    self.phone_physical_buttons_state.phone_physical_buttons.back_button.x += dx;
                    self.phone_physical_buttons_state.phone_physical_buttons.back_button.y += dy;
                    self.phone_physical_buttons_state.phone_physical_buttons.back_button.width += width;
                    self.phone_physical_buttons_state.phone_physical_buttons.back_button.height += height;
                } else if self.phone_dev_mode_options.forward_button_select {
                    self.phone_physical_buttons_state.phone_physical_buttons.forward_button.x += dx;
                    self.phone_physical_buttons_state.phone_physical_buttons.forward_button.y += dy;
                    self.phone_physical_buttons_state.phone_physical_buttons.forward_button.width += width;
                    self.phone_physical_buttons_state.phone_physical_buttons.forward_button.height += height;
                } else if self.phone_dev_mode_options.dev_read_unread_message_selected {
                    self.phone_dev_mode_options.dev_read_unread_message_hover_postion.x += dx;
                    self.phone_dev_mode_options.dev_read_unread_message_hover_postion.y += dy;
                    self.phone_dev_mode_options.dev_read_unread_message_hover_postion.width += width;
                    self.phone_dev_mode_options.dev_read_unread_message_hover_postion.height += height;
                }
            }

        }
    }

        fn save_positions(&self) {
            if self.dev_mode {
                if let Some(gateways) = &self.current_location.gateways {

                    write_gateways(&self.player.building, &self.current_location.name, &gateways);
                }
                if let Some(character) = &self.current_location.character {
                    write_character_position(
                        &self.player.building,
                        &self.current_location.name,
                        &self.player.time,
                        &character.name,
                        &character.position
                    );

                    if self.phone_dev_mode_options.phone_dev_mode {
                        if self.phone_dev_mode_options.dev_small_phone_selected {
                            write_phone(&self.phone);
                        }
                        if let Some(button_name) = self.phone_dev_mode_options.dev_phone_button_hover_name.as_ref() {
                            write_phone(&self.phone);
                        }
                        if let Some(button_name) = self.phone_dev_mode_options.big_phone_button_hover_name.as_ref() {
                            write_phone(&self.phone);
                        }
                        if self.phone_dev_mode_options.dev_big_phone_selected {
                            write_phone(&self.phone);
                        }
                        if self.phone_dev_mode_options.back_button_select {
                            write_phone_physical_buttons(&self.phone_physical_buttons_state.phone_physical_buttons);
                        }
                        if self.phone_dev_mode_options.home_button_select {
                            write_phone_physical_buttons(&self.phone_physical_buttons_state.phone_physical_buttons);
                        } if self.phone_dev_mode_options.forward_button_select {
                            write_phone_physical_buttons(&self.phone_physical_buttons_state.phone_physical_buttons);
                        }
                        if self.phone_dev_mode_options.dev_read_unread_message_selected {
                            write_read_unread_message_config(&self.phone_dev_mode_options.dev_read_unread_message_hover_postion);
                        }
                    }
                }
            }
        }
        

    }

impl GameState for WorldState {
    fn update(&mut self, ctx: &mut Context) -> GameResult {

        self.phone_physical_buttons_state.phone_physical_back_button_clicked = false;
        self.phone_physical_buttons_state.phone_physical_forward_button_clicked = false;


        let window_size = ctx.gfx.window().inner_size();
        let window_width = window_size.width as f32;
        let window_height = window_size.height as f32;
        let (viewport_width, viewport_height, offset_x, offset_y) = 
        self.get_scaled_dimensions(window_width, window_height);
        let mouse_pos = &ctx.mouse.position();

        let scale_x = viewport_width / BACKGROUND_WIDTH as f32;
        let scale_y = viewport_height / BACKGROUND_HEIGHT as f32;
        let adjusted_mouse_x = (mouse_pos.x - offset_x) / scale_x;
        let adjusted_mouse_y = (mouse_pos.y - offset_y) / scale_y;
        // Check if mouse is hovering over character position with scaling

        use ggez::input::keyboard::KeyCode;


        // Add keyboard movement in dev mode
        if self.dev_mode {
            
            const MOVE_SPEED: f32 = 1.0;
            
            if ctx.keyboard.is_key_pressed(KeyCode::Left) {
                self.update_position(-MOVE_SPEED, 0.0, 0.0, 0.0);
            }
            if ctx.keyboard.is_key_pressed(KeyCode::Right) {
                self.update_position(MOVE_SPEED, 0.0, 0.0, 0.0);
            }
            if ctx.keyboard.is_key_pressed(KeyCode::Up) {
                self.update_position(0.0, -MOVE_SPEED, 0.0, 0.0);
            }
            if ctx.keyboard.is_key_pressed(KeyCode::Down) {
                self.update_position(0.0, MOVE_SPEED, 0.0, 0.0);
            }
            if ctx.keyboard.is_key_pressed(KeyCode::W) {
                self.update_position(0.0, 0.0, 0.0, MOVE_SPEED);
            }
            if ctx.keyboard.is_key_pressed(KeyCode::S) && !ctx.keyboard.is_key_pressed(KeyCode::LControl) && !ctx.keyboard.is_key_pressed(KeyCode::RControl) {
                self.update_position(0.0, 0.0, 0.0, -MOVE_SPEED);
            }
            if ctx.keyboard.is_key_pressed(KeyCode::A) {
                self.update_position(-MOVE_SPEED, 0.0, -MOVE_SPEED, 0.0);
            }
            if ctx.keyboard.is_key_pressed(KeyCode::D) {
                self.update_position(MOVE_SPEED, 0.0, MOVE_SPEED, 0.0);
            }

            if ctx.keyboard.is_key_pressed(KeyCode::S) && (
                ctx.keyboard.is_key_pressed(KeyCode::LControl) || 
                ctx.keyboard.is_key_pressed(KeyCode::RControl)
            ) {
                self.save_positions();
            }
        }


            if ctx.keyboard.is_key_pressed(KeyCode::D) && ctx.keyboard.is_key_pressed(KeyCode::LControl) {
                self.dev_mode = true;
            }
            if ctx.keyboard.is_key_pressed(KeyCode::D) && ctx.keyboard.is_key_pressed(KeyCode::RControl) {
                self.dev_mode = false;
            }

        self.phone_button_hover = None;
        // Check for phone button selection
        if self.in_phone {
            for (button_type, button) in &self.phone.big_phone_buttons {
                let pos = &button.position;
                if adjusted_mouse_x >= pos.x 
                    && adjusted_mouse_x <= pos.x + pos.width
                    && adjusted_mouse_y >= pos.y 
                    && adjusted_mouse_y <= pos.y + pos.height {
                    self.phone_button_hover = Some(button_type.clone());
                }
            }

            let big_phone_pos = &self.phone.position;
            if adjusted_mouse_x >= big_phone_pos.x 
            && adjusted_mouse_x <= big_phone_pos.x + big_phone_pos.width
            && adjusted_mouse_y >= big_phone_pos.y 
            && adjusted_mouse_y <= big_phone_pos.y + big_phone_pos.height {
                self.phone_hover = true;

            } else {
                self.phone_hover = false;
            }
        }


        
        if !self.in_phone {
            let pos = &self.phone.small_phone_position;
            let small_phone_rect = graphics::Rect::new(
                        offset_x + pos.x * scale_x,
                        offset_y + pos.y * scale_y,
                        pos.width * scale_x,
                        pos.height * scale_y
            );

            self.small_phone_hover = small_phone_rect.contains([mouse_pos.x, mouse_pos.y]);
        } else {
            self.small_phone_hover = false;
        }



        // Check if mouse is hovering over character position with scaling
        if let Some(character) = &self.current_location.character {
            let pos = &character.position;
            if adjusted_mouse_x >= pos.x 
                && adjusted_mouse_x <= pos.x + pos.width
                && adjusted_mouse_y >= pos.y 
                && adjusted_mouse_y <= pos.y + pos.height {
                    self.is_hovering = true;
                } else {
                    self.is_hovering = false;
                }
        } else {
            self.is_hovering = false;
        }

        // Check gateway hovers
        if !self.in_phone {
            if let Some(gateways) = &self.current_location.gateways {
                let mouse_pos = &ctx.mouse.position();
                


                let adjusted_mouse_x = (mouse_pos.x - offset_x) / scale_x;
                let adjusted_mouse_y = (mouse_pos.y - offset_y) / scale_y;

                // Reset hover states
                self.is_hovering_gateway = false;
                self.hover_gateway_index = None;

                if !self.small_phone_hover {
                // Update hover state for each gateway
                    for (i, gateway) in gateways.iter().enumerate() {
                        let pos = &gateway.position;
                        let is_hovering = adjusted_mouse_x >= pos.x 
                            && adjusted_mouse_x <= pos.x + pos.width
                            && adjusted_mouse_y >= pos.y 
                            && adjusted_mouse_y <= pos.y + pos.height;
                        
                        self.gateway_hover_images[i].1 = is_hovering;
                        
                        if is_hovering {
                            self.is_hovering_gateway = true;
                            self.hover_gateway_index = Some(i);
                        }
                    }
                }
            }


        }


        let mouse_pos = ctx.mouse.position();

        // handle exit button hover
        if self.current_location.exit {
            let exit_button_rect = graphics::Rect::new(
                offset_x + (viewport_width - EXIT_BUTTON_WIDTH) / 2.0,
                offset_y + viewport_height - MENU_HEIGHT + 20.0,
                EXIT_BUTTON_WIDTH,
                EXIT_BUTTON_HEIGHT
            );
            self.exit_hover = exit_button_rect.contains([mouse_pos.x, mouse_pos.y]);
        }





        Ok(())
    }

    fn draw(&mut self, ctx: &mut Context, canvas: &mut graphics::Canvas) -> GameResult {
        
        let window_size = ctx.gfx.window().inner_size();
        let window_width = window_size.width as f32;
        let window_height = window_size.height as f32;
        
        // Calculate viewport dimensions and offsets
        let (viewport_width, viewport_height, offset_x, offset_y) = 
            self.get_scaled_dimensions(window_width, window_height);
        
        // Draw background scaled to viewport // TODO: fix this
        let scale_x = viewport_width / BACKGROUND_WIDTH as f32;
        let scale_y = viewport_height / BACKGROUND_HEIGHT as f32;
        




        // Draw gateway hover images
        if let Some(gateways) = &self.current_location.gateways {
            for (i, (hover_image, is_hovering)) in self.gateway_hover_images.iter().enumerate() {
                canvas.draw(hover_image, DrawParam::default()
                    .scale([scale_x, scale_y])
                    .dest([offset_x, offset_y])
                    .color([1.0, 1.0, 1.0, if *is_hovering { 1.0 } else { 0.0 }]));
                
                // Add debug visualization for gateways
                if self.dev_mode {
                    let pos = &gateways[i].position;
                    let rect = graphics::Mesh::new_rectangle(
                        ctx,
                        graphics::DrawMode::fill(),
                        graphics::Rect::new(
                            offset_x + pos.x * scale_x,
                            offset_y + pos.y * scale_y,
                            pos.width * scale_x,
                            pos.height * scale_y
                        ),
                        graphics::Color::new(0.0, 1.0, 0.0, 0.5), // Green tint for gateways
                    )?;
                    canvas.draw(&rect, DrawParam::default());
                }
            }
        }

        // Add debug visualization 
        if self.dev_mode {

            let pos = &self.phone_dev_mode_options.dev_read_unread_message_hover_postion; 
            let rect = graphics::Mesh::new_rectangle(
                ctx,
                graphics::DrawMode::fill(),
                graphics::Rect::new(
                    offset_x + pos.x * scale_x,
                    offset_y + pos.y * scale_y,
                    pos.width * scale_x,
                    pos.height * scale_y
                ),
                graphics::Color::new(1.0, 0.0, 0.0, 1.0), 
            )?;
            canvas.draw(&rect, DrawParam::default());


            // debug visualization for phone book
            let pos = &get_first_phonebook_area_from_config(); 
            let rect = graphics::Mesh::new_rectangle(
                ctx,
                graphics::DrawMode::fill(),
                graphics::Rect::new(
                    offset_x + pos.x * scale_x,
                    offset_y + pos.y * scale_y,
                    pos.width * scale_x,
                    pos.height * scale_y
                ),
                graphics::Color::new(0.4, 0.4, 0.4, 1.0), 
            )?;
            canvas.draw(&rect, DrawParam::default());


            if let Some(character) = &self.current_location.character {
                let pos = &character.position;
                let color = if self.selected_character {
                    graphics::Color::new(1.0, 0.0, 0.0, 0.5) // Red when selected
                } else {
                    graphics::Color::new(1.0, 1.0, 1.0, 0.5) // White when not selected
                };
                let rect = graphics::Mesh::new_rectangle(
                    ctx,
                    graphics::DrawMode::fill(),
                    graphics::Rect::new(
                        offset_x + pos.x * scale_x,
                        offset_y + pos.y * scale_y,
                        pos.width * scale_x,
                        pos.height * scale_y
                    ),
                    color,
                )?;
                canvas.draw(&rect, DrawParam::default());
            }

            // Gateway debug visualization
            if let Some(gateways) = &self.current_location.gateways {
                for (i, gateway) in gateways.iter().enumerate() {
                    let pos = &gateway.position;
                    let color = if Some(i) == self.selected_gateway_index {
                        graphics::Color::new(1.0, 0.0, 0.0, 0.5) // Red when selected
                    } else {
                        graphics::Color::new(0.0, 1.0, 0.0, 0.5) // Green when not selected
                    };
                    let rect = graphics::Mesh::new_rectangle(
                        ctx,
                        graphics::DrawMode::fill(),
                        graphics::Rect::new(
                            offset_x + pos.x * scale_x,
                            offset_y + pos.y * scale_y,
                            pos.width * scale_x,
                            pos.height * scale_y
                        ),
                        color,
                    )?;
                    canvas.draw(&rect, DrawParam::default());
                }
            }
        }




        
        // Draw exit button if location has exit enabled
        if self.current_location.exit {


            // Draw black outline with thicker stroke
            let exit_button_outline = graphics::Mesh::new_rectangle(
                ctx,
                graphics::DrawMode::stroke(4.0), // Increased from 2.0
                graphics::Rect::new(
                    offset_x + (viewport_width - EXIT_BUTTON_WIDTH) / 2.0,
                    offset_y + viewport_height - MENU_HEIGHT + 20.0,
                    EXIT_BUTTON_WIDTH,
                    EXIT_BUTTON_HEIGHT
                ),
                graphics::Color::BLACK,
            )?;
            canvas.draw(&exit_button_outline, DrawParam::default());

            // Draw red background
            let exit_button = graphics::Mesh::new_rectangle(
                ctx,
                graphics::DrawMode::fill(),
                graphics::Rect::new(
                    offset_x + (viewport_width - EXIT_BUTTON_WIDTH) / 2.0,
                    offset_y + viewport_height - MENU_HEIGHT + 20.0,
                    EXIT_BUTTON_WIDTH,
                    EXIT_BUTTON_HEIGHT
                ),
                if self.exit_hover {
                    graphics::Color::new(1.0, 0.2, 0.2, 1.0)
                } else {
                    graphics::Color::new(0.8, 0.0, 0.0, 1.0)
                },
            )?;
            canvas.draw(&exit_button, DrawParam::default());

            let exit_text = if self.in_app.is_none() { graphics::Text::new(graphics::TextFragment::new("Exit").scale(30.0)) } else { graphics::Text::new(graphics::TextFragment::new("Back").scale(30.0)) }; // Increased font size
            let text_dims = exit_text.measure(ctx)?;
            canvas.draw(
                &exit_text,
                DrawParam::default()
                    .color(graphics::Color::WHITE)
                    .dest([
                        offset_x + viewport_width/2.0 - (text_dims.x / 2.0),
                        offset_y + viewport_height - MENU_HEIGHT + 30.0 // Adjusted y position for larger text
                    ])
            );
        }


        // stats menu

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
 





        // Add debug visualization for phone
        if self.dev_mode && self.phone_dev_mode_options.phone_dev_mode {






            let pos = &self.phone.small_phone_position; // small phone icon
            let rect = graphics::Mesh::new_rectangle(
                ctx,
                graphics::DrawMode::fill(),
                graphics::Rect::new(
                    offset_x + pos.x * scale_x,
                    offset_y + pos.y * scale_y,
                    pos.width * scale_x,
                    pos.height * scale_y
                ),
                graphics::Color::new(1.0, 1.0, 0.0, 0.5), // Green tint for small phone
            )?;
            canvas.draw(&rect, DrawParam::default());

            let pos = &self.phone.position; // big phone icon
            let rect = graphics::Mesh::new_rectangle(
                ctx,
                graphics::DrawMode::fill(),
                graphics::Rect::new(
                    offset_x + pos.x * scale_x,
                    offset_y + pos.y * scale_y,
                    pos.width * scale_x,
                    pos.height * scale_y
                ),
                graphics::Color::new(1.0, 1.0, 0.0, 0.5), // Green tint for small phone
            )?;
            canvas.draw(&rect, DrawParam::default());

            // small phone buttons
            for (i, button) in self.phone.phone_buttons.iter() {
                let pos = &button.position;
                let rect = graphics::Mesh::new_rectangle(
                    ctx,
                    graphics::DrawMode::fill(),
                    graphics::Rect::new(
                        offset_x + pos.x * scale_x,
                        offset_y + pos.y * scale_y,
                        pos.width * scale_x,
                        pos.height * scale_y
                    ),
                    graphics::Color::new(1.0, 1.0, 1.0, 1.0), // tint for buttons
                )?;
                canvas.draw(&rect, DrawParam::default());
            }


            // big phone buttons
            for (i, button) in self.phone.big_phone_buttons.iter() {
                let pos = &button.position;
                let rect = graphics::Mesh::new_rectangle(
                    ctx,
                    graphics::DrawMode::fill(),
                    graphics::Rect::new(
                        offset_x + pos.x * scale_x,
                        offset_y + pos.y * scale_y,
                        pos.width * scale_x,
                        pos.height * scale_y
                    ),
                    graphics::Color::new(1.0, 1.0, 1.0, 1.0), // tint for buttons
                )?;
                canvas.draw(&rect, DrawParam::default());
            }

            // Draw button name text if a button is selected
            if let Some(button_name) = &self.phone_dev_mode_options.dev_phone_button_hover_name {
                let scaled_padding_x = &padding_x * &scale_x; // scale padding with window size
                let scaled_padding_y = &padding_y * &scale_y; // scale padding with window size
                let stats_text = graphics::Text::new(graphics::TextFragment::new(button_name).scale(574.0 * &scale_x).font(STATS_FONT)); // scale text size
                canvas.draw(&stats_text, DrawParam::default().color(DEFAULT_STAT_TEXT_COLOR).dest([&offset_x + &scaled_padding_x, &offset_y + &scaled_padding_y]));
         
            }

            // Draw button name text if a big button is selected
            if let Some(button_name) = &self.phone_dev_mode_options.big_phone_button_hover_name {
                let scaled_padding_x = &padding_x * &scale_x; // scale padding with window size
                let scaled_padding_y = &padding_y * &scale_y; // scale padding with window size
                let stats_text = graphics::Text::new(graphics::TextFragment::new(button_name).scale(574.0 * &scale_x).font(STATS_FONT)); // scale text size
                canvas.draw(&stats_text, DrawParam::default().color(DEFAULT_STAT_TEXT_COLOR).dest([&offset_x + &scaled_padding_x, &offset_y + &scaled_padding_y]));
            
            }

            if self.phone_dev_mode_options.forward_button_select {
                let stats_text = graphics::Text::new(graphics::TextFragment::new("Forward button").scale(574.0 * &scale_x).font(STATS_FONT)); // scale text size
                canvas.draw(&stats_text, DrawParam::default().color(DEFAULT_STAT_TEXT_COLOR).dest([&offset_x + &scaled_padding_x, &offset_y + &scaled_padding_y]));
            } else if self.phone_dev_mode_options.back_button_select {
                let stats_text = graphics::Text::new(graphics::TextFragment::new("Back button").scale(574.0 * &scale_x).font(STATS_FONT)); // scale text size
                canvas.draw(&stats_text, DrawParam::default().color(DEFAULT_STAT_TEXT_COLOR).dest([&offset_x + &scaled_padding_x, &offset_y + &scaled_padding_y]));
            } else if self.phone_dev_mode_options.home_button_select {
                let stats_text = graphics::Text::new(graphics::TextFragment::new("Home button").scale(574.0 * &scale_x).font(STATS_FONT)); // scale text size
                canvas.draw(&stats_text, DrawParam::default().color(DEFAULT_STAT_TEXT_COLOR).dest([&offset_x + &scaled_padding_x, &offset_y + &scaled_padding_y]));
            }



            // debug visualization for phone physical buttons
            let pos = &self.phone_physical_buttons_state.phone_physical_buttons.home_button; // big phone icon
            let rect = graphics::Mesh::new_rectangle(
                ctx,
                graphics::DrawMode::fill(),
                graphics::Rect::new(
                    offset_x + pos.x * scale_x,
                    offset_y + pos.y * scale_y,
                    pos.width * scale_x,
                    pos.height * scale_y
                ),
                graphics::Color::new(1.0, 0.7, 0.0, 0.5), // Green tint for small phone
            )?;
            canvas.draw(&rect, DrawParam::default());


            let pos = &self.phone_physical_buttons_state.phone_physical_buttons.back_button;// big phone icon
            let rect = graphics::Mesh::new_rectangle(
                ctx,
                graphics::DrawMode::fill(),
                graphics::Rect::new(
                    offset_x + pos.x * scale_x,
                    offset_y + pos.y * scale_y,
                    pos.width * scale_x,
                    pos.height * scale_y
                ),
                graphics::Color::new(1.0, 0.7, 0.3, 0.8), // Green tint for small phone
            )?;
            canvas.draw(&rect, DrawParam::default());

            let pos = &self.phone_physical_buttons_state.phone_physical_buttons.forward_button;// big phone icon
            let rect = graphics::Mesh::new_rectangle(
                ctx,
                graphics::DrawMode::fill(),
                graphics::Rect::new(
                    offset_x + pos.x * scale_x,
                    offset_y + pos.y * scale_y,
                    pos.width * scale_x,
                    pos.height * scale_y
                ),
                graphics::Color::new(1.0, 0.7, 0.3, 0.8), // Green tint for small phone
            )?;
            canvas.draw(&rect, DrawParam::default());

        }


        Ok(())
    }

    fn mouse_button_down_event(
        &mut self,
        ctx: &mut Context,
        button: MouseButton,
        x: f32,
        y: f32
    ) -> GameResult {

    
        let window_size = ctx.gfx.window().inner_size();
        let (viewport_width, viewport_height, offset_x, offset_y) = 
            self.get_scaled_dimensions(window_size.width as f32, window_size.height as f32);
        
        // TODO: fix this
        let scale_x = viewport_width / BACKGROUND_WIDTH as f32;
        let scale_y = viewport_height / BACKGROUND_HEIGHT as f32;

        let adjusted_mouse_x = (x - offset_x) / scale_x;
        let adjusted_mouse_y = (y - offset_y) / scale_y;

        
        if self.dev_mode && button == MouseButton::Left {
            let window_size = ctx.gfx.window().inner_size();
            let (viewport_width, viewport_height, offset_x, offset_y) = 
                self.get_scaled_dimensions(window_size.width as f32, window_size.height as f32);
            
            // TODO: fix this
            let scale_x = viewport_width / BACKGROUND_WIDTH as f32;
            let scale_y = viewport_height / BACKGROUND_HEIGHT as f32;

            let adjusted_mouse_x = (x - offset_x) / scale_x;
            let adjusted_mouse_y = (y - offset_y) / scale_y;


            
            // Check for character selection
            if let Some(character) = &self.current_location.character {
                let pos = &character.position;
                if adjusted_mouse_x >= pos.x 
                    && adjusted_mouse_x <= pos.x + pos.width
                    && adjusted_mouse_y >= pos.y 
                    && adjusted_mouse_y <= pos.y + pos.height {
                    self.selected_character = true;
                    self.selected_gateway_index = None;
                    return Ok(());
                }
            }

            // Check for gateway selection
            if let Some(gateways) = &self.current_location.gateways {
                for (i, gateway) in gateways.iter().enumerate() {
                    let pos = &gateway.position;
                    if adjusted_mouse_x >= pos.x 
                        && adjusted_mouse_x <= pos.x + pos.width
                        && adjusted_mouse_y >= pos.y 
                        && adjusted_mouse_y <= pos.y + pos.height {
                        self.selected_gateway_index = Some(i);
                        self.selected_character = false;
                        return Ok(());
                    }
                }
            }



            // phone buttons dev selection
            if self.phone_dev_mode_options.phone_dev_mode {
                // Check for read unread message selection
                let pos = &self.phone_dev_mode_options.dev_read_unread_message_hover_postion;
                if adjusted_mouse_x >= pos.x 
                    && adjusted_mouse_x <= pos.x + pos.width
                    && adjusted_mouse_y >= pos.y 
                    && adjusted_mouse_y <= pos.y + pos.height {
                    self.phone_dev_mode_options.dev_read_unread_message_selected = true;
                    println!("read unread message selected");
                    return Ok(());
                }


                    // Check for phone button selection
                for (button_type, button) in &self.phone.big_phone_buttons {
                    let pos = &button.position;
                    if adjusted_mouse_x >= pos.x 
                        && adjusted_mouse_x <= pos.x + pos.width
                        && adjusted_mouse_y >= pos.y 
                        && adjusted_mouse_y <= pos.y + pos.height {
                        self.phone_dev_mode_options.big_phone_button_hover_name = Some(button_type.clone());
                        return Ok(());
                    }
                }

                // Check for phone button selection
                for (button_type, button) in &self.phone.phone_buttons {
                    let pos = &button.position;
                    if adjusted_mouse_x >= pos.x 
                        && adjusted_mouse_x <= pos.x + pos.width
                        && adjusted_mouse_y >= pos.y 
                        && adjusted_mouse_y <= pos.y + pos.height {
                        self.phone_dev_mode_options.dev_phone_button_hover_name = Some(button_type.clone());
                        return Ok(());
                    }
                }


                // check for phone physical buttons selection
                let pos = &self.phone_physical_buttons_state.phone_physical_buttons.home_button;
                if adjusted_mouse_x >= pos.x 
                    && adjusted_mouse_x <= pos.x + pos.width
                    && adjusted_mouse_y >= pos.y 
                    && adjusted_mouse_y <= pos.y + pos.height {
                    self.phone_dev_mode_options.home_button_select = true;
                    return Ok(());
                }

                let pos = &self.phone_physical_buttons_state.phone_physical_buttons.back_button;
                if adjusted_mouse_x >= pos.x 
                    && adjusted_mouse_x <= pos.x + pos.width
                    && adjusted_mouse_y >= pos.y 
                    && adjusted_mouse_y <= pos.y + pos.height {
                    self.phone_dev_mode_options.back_button_select = true;
                    return Ok(());
                }

                let pos = &self.phone_physical_buttons_state.phone_physical_buttons.forward_button;
                if adjusted_mouse_x >= pos.x 
                    && adjusted_mouse_x <= pos.x + pos.width
                    && adjusted_mouse_y >= pos.y 
                    && adjusted_mouse_y <= pos.y + pos.height {
                    self.phone_dev_mode_options.forward_button_select = true;
                    return Ok(());
                }


                // Check for phone selection
                let pos = &self.phone.small_phone_position;
                if adjusted_mouse_x >= pos.x 
                    && adjusted_mouse_x <= pos.x + pos.width
                    && adjusted_mouse_y >= pos.y 
                    && adjusted_mouse_y <= pos.y + pos.height {
                    self.phone_dev_mode_options.dev_small_phone_selected = true;
                    return Ok(());
                    }

                // Check for phone selection
                let pos = &self.phone.position;
                if adjusted_mouse_x >= pos.x 
                    && adjusted_mouse_x <= pos.x + pos.width
                    && adjusted_mouse_y >= pos.y 
                    && adjusted_mouse_y <= pos.y + pos.height {
                    self.phone_dev_mode_options.dev_big_phone_selected = true;
                    return Ok(());
                    }
            }
            // end of phone dev mode selection


            self.phone_dev_mode_options.forward_button_select = false;
            self.phone_dev_mode_options.back_button_select = false;
            self.phone_dev_mode_options.home_button_select = false;
            // Clicking outside any hitbox deselects everything
            self.phone_dev_mode_options.dev_big_phone_selected = false;
            self.selected_character = false;
            self.selected_gateway_index = None;
            self.phone_dev_mode_options.dev_small_phone_selected = false;
            self.phone_dev_mode_options.dev_phone_button_hover_name = None;
        }



        // handle small phone click
        if button == MouseButton::Left && self.small_phone_hover {
            self.in_phone = true;

            return Ok(());
        }

        if button == MouseButton::Left && !self.phone_hover && self.in_phone{
            self.in_phone = false;
            self.in_app = None;
        }


        // Handle existing character hover click
        if button == MouseButton::Left && self.is_hovering && !self.in_phone {
           self.player.active_dialogue = self.current_location.character.as_ref().unwrap().name.clone();
           self.should_transition_to_dialogue = true;
           return Ok(());
        }

        // handle gateway hover click
        if button == MouseButton::Left && self.is_hovering_gateway {
            if let Some(gateways) = &self.current_location.gateways {
                if let Some(hover_gateway_index) = self.hover_gateway_index {
                    if self.player.building == "world" {
                        self.player.building = gateways[hover_gateway_index].leading_to_location.clone();
                        self.player.location = get_default_location(&gateways[hover_gateway_index].leading_to_location.clone());
                    } else {
                        self.player.location = gateways[hover_gateway_index].leading_to_location.clone();
                    }
                    self.should_reload_world = true;
                }
            }
            return Ok(());
        }

        // Handle exit button click
        if button == MouseButton::Left && self.current_location.exit && self.exit_hover {
            if self.in_phone {
                if self.in_app.is_none(){
                    self.in_phone = false;
                } else {
                    self.in_app = None;
                }
            } else {
                if let Some(exit_location) = &self.current_location.exit_location {
                    self.player.location = exit_location.clone();
                }
                if let Some(exit_building) = &self.current_location.exit_building {
                    self.player.building = exit_building.clone();
                }
                self.should_reload_world = true;
            }
            return Ok(());
        }




        if button == MouseButton::Left && self.in_phone {
        // Check for phone button selection
            if self.in_app.is_none() {
                for (button_type, button) in &self.phone.big_phone_buttons {
                    let pos = &button.position;
                    if adjusted_mouse_x >= pos.x 
                        && adjusted_mouse_x <= pos.x + pos.width
                        && adjusted_mouse_y >= pos.y 
                        && adjusted_mouse_y <= pos.y + pos.height {
                        self.in_app = Some(button_type.clone());
                    }
                }

                let back_pos = &self.phone_physical_buttons_state.phone_physical_buttons.back_button;
                if adjusted_mouse_x >= back_pos.x 
                    && adjusted_mouse_x <= back_pos.x + back_pos.width
                    && adjusted_mouse_y >= back_pos.y 
                    && adjusted_mouse_y <= back_pos.y + back_pos.height {
                    self.phone_physical_buttons_state.phone_physical_back_button_clicked = true;
                    self.in_phone = false;
                }
                let home_pos = &self.phone_physical_buttons_state.phone_physical_buttons.home_button;
                if adjusted_mouse_x >= home_pos.x 
                    && adjusted_mouse_x <= home_pos.x + home_pos.width
                    && adjusted_mouse_y >= home_pos.y 
                    && adjusted_mouse_y <= home_pos.y + home_pos.height {
                    self.in_phone = false;
                }
            } else {
                let back_pos = &self.phone_physical_buttons_state.phone_physical_buttons.back_button;
                if adjusted_mouse_x >= back_pos.x 
                    && adjusted_mouse_x <= back_pos.x + back_pos.width
                    && adjusted_mouse_y >= back_pos.y 
                    && adjusted_mouse_y <= back_pos.y + back_pos.height {
                    self.phone_physical_buttons_state.phone_physical_back_button_clicked = true;
                }
                let forward_pos = &self.phone_physical_buttons_state.phone_physical_buttons.forward_button;
                if adjusted_mouse_x >= forward_pos.x 
                    && adjusted_mouse_x <= forward_pos.x + forward_pos.width
                    && adjusted_mouse_y >= forward_pos.y 
                    && adjusted_mouse_y <= forward_pos.y + forward_pos.height {
                    self.phone_physical_buttons_state.phone_physical_forward_button_clicked = true;
                }
                let home_pos = &self.phone_physical_buttons_state.phone_physical_buttons.home_button;
                if adjusted_mouse_x >= home_pos.x 
                    && adjusted_mouse_x <= home_pos.x + home_pos.width
                    && adjusted_mouse_y >= home_pos.y 
                    && adjusted_mouse_y <= home_pos.y + home_pos.height {
                    self.in_app = None;
                }
            }
        }

        

        // check clicks inside big phone
        // self.in_phone = false;


        Ok(())
    }

    fn next_state(&self) -> Option<GameStateType> {
        if self.should_transition_to_dialogue {
            Some(GameStateType::Dialogue)
        } else if self.should_reload_world {
            Some(GameStateType::World)
        } else {
            None
        }
    }

    fn key_down_event(&mut self, _ctx: &mut Context, _input: KeyInput, _repeated: bool) -> GameResult {
        Ok(())
    }

    fn text_input_event(&mut self, _ctx: &mut Context, _character: char) -> GameResult {
        Ok(())
    }

    fn get_player(&self) -> Player {
        self.player.clone()
    }

    fn as_any(&self) -> &dyn Any {
        self
    }

    fn request_ui_change(&self) -> Option<UIChange> {
        Some(UIChange {
            in_phone: Some(self.in_phone),
            small_phone_hover: Some(self.small_phone_hover),
            phone_button_hover: self.phone_button_hover.clone(),
            in_app: self.in_app.clone(),
            back_button_click: Some(self.phone_physical_buttons_state.phone_physical_back_button_clicked),
            forward_button_click: Some(self.phone_physical_buttons_state.phone_physical_forward_button_clicked),
        })
    }
}
