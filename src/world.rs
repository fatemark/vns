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


use crate::{GameState, MainState, DialogueState, GameStateType, UIChange, draw_image_with_optional_hover, Shaders};
use crate::check_image_cache;
use crate::image_cache::ImageCache;
use crate::dialogue::CHARACTER_HEIGHTS;
use ggez::graphics::Color;
use crate::constants::{BACKGROUND_HEIGHT, BACKGROUND_WIDTH};

use crate::player::{CharacterActivation, Player, PlayerStats};
use crate::locations::{Location, get_location, write_gateways, write_character_position, get_default_location, DisabledGateway};
use crate::helper::{format_number, format_bank_balance};
use crate::quests::{Quest, QuestItem, check_active_quest, QuestItemInitiator};


const STATS_FONT: &str = "MeowScript";
const DEFAULT_STAT_TEXT_COLOR: graphics::Color = graphics::Color::new(0.0, 0.0, 0.0, 1.0);
const MENU_HEIGHT: f32 = 80.0;
const EXIT_BUTTON_WIDTH: f32 = 200.0;
const EXIT_BUTTON_HEIGHT: f32 = 50.0;

#[derive(Clone, Serialize, Deserialize)] 
pub struct Character {
    pub character_activation: CharacterActivation,
    pub position: Position,
}



#[derive(Clone, Serialize, Deserialize, Debug)] 
 
pub struct Position {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}


// Add these fields to WorldState
pub struct WorldState {
    current_location: Location,
    pub is_hovering: Option<String>,
    dev_mode: bool,
    should_transition_to_dialogue: bool,
    should_reload_world: bool,
    gateway_hover_images: Vec<(Image, bool)>, // (image, is_hovering)
    selected_character_name: Option<String>,
    selected_gateway_index: Option<usize>,
    is_hovering_gateway: bool,
    hover_gateway_index: Option<usize>,
    exit_hover: bool,
    offsets: (f32, f32),
    sleep: bool,
    background_width: f32,
    background_height: f32,
    active_quest_initiator: Option<QuestItemInitiator>,
    dirty: bool,
    displayed_message: Option<String>,
    glow_shader: graphics::Shader,
    update_character_position: Option<Position>,
}



// Update the new function
impl WorldState {
    pub fn new(ctx: &mut Context, player: &Player, gateway_hover_images: Vec<(Image, bool)>, offsets: (f32, f32), background_width: f32, background_height: f32) -> GameResult<WorldState> {

        let mut dev_mode = player.dev_mode;
        if player.dialogue_dev_mode {
            dev_mode = false;
        }
        let font_data = FontData::from_path(ctx, "/fonts/MeowScript-Regular.ttf")?;
        ctx.gfx.add_font("MeowScript", font_data);






        let location = get_location(&player);
        let active_quest_initiator = check_active_quest(&player, &player.building, &player.location, &player.time);
        println!("active_quest_initiator: {:?}", active_quest_initiator);
        println!("quests: {:?}", player.all_quests);


        let glow_shader = graphics::ShaderBuilder::new()
            .fragment_code(include_str!("shaders/outer_glow.wgsl"))
            .build(ctx)?;

        Ok(WorldState {
            current_location: location,
            is_hovering: None,
            dev_mode,
            should_transition_to_dialogue: false,
            should_reload_world: false,
            gateway_hover_images,
            selected_character_name: None,
            selected_gateway_index: None,
            is_hovering_gateway: false,
            hover_gateway_index: None,
            exit_hover: false,
            offsets,
            sleep: false,
            background_width,
            background_height,
            active_quest_initiator,
            dirty: true,
            displayed_message: None,
            glow_shader,
            update_character_position: None,
        })
    }

    // Add this helper method to handle character position updates
    // Screen-space rect of the exit button (matches the draw), or None when this location has no
    // exit. Used both to register the interaction owner and to hit-test clicks.
    fn exit_rect(&self, ctx: &Context) -> Option<graphics::Rect> {
        if !self.current_location.exit {
            return None;
        }
        let window_size = ctx.gfx.window().inner_size();
        let (viewport_width, viewport_height, offset_x, offset_y) =
            self.get_scaled_dimensions(window_size.width as f32, window_size.height as f32);
        Some(graphics::Rect::new(
            offset_x + (viewport_width - EXIT_BUTTON_WIDTH) / 2.0,
            offset_y + viewport_height - MENU_HEIGHT + 20.0,
            EXIT_BUTTON_WIDTH,
            EXIT_BUTTON_HEIGHT,
        ))
    }

    // Gateway index under a screen point, using the same game-space→screen mapping as draw/hover.
    fn gateway_index_at(&self, ctx: &Context, x: f32, y: f32) -> Option<usize> {
        let window_size = ctx.gfx.window().inner_size();
        let (viewport_width, viewport_height, offset_x, offset_y) =
            self.get_scaled_dimensions(window_size.width as f32, window_size.height as f32);
        let scale_x = viewport_width / self.background_width as f32;
        let scale_y = viewport_height / self.background_height as f32;
        let gateways = self.current_location.gateways.as_ref()?;
        for (i, gateway) in gateways.iter().enumerate() {
            let pos = &gateway.position;
            let rect = graphics::Rect::new(
                offset_x + (pos.x + self.offsets.0) * scale_x,
                offset_y + (pos.y + self.offsets.1) * scale_y,
                pos.width * scale_x,
                pos.height * scale_y,
            );
            if rect.contains([x, y]) {
                return Some(i);
            }
        }
        None
    }

    fn update_position(&mut self, dx: f32, dy: f32, width: f32, height: f32) {
        if self.dev_mode {
            if let Some(selected_name) = &self.selected_character_name {
                if let Some(characters) = &mut self.current_location.characters {
                    if let Some(character) = characters.iter_mut().find(|c| &c.character_activation.character == selected_name) {
                        character.position.x += dx;
                        character.position.y += dy;
                        character.position.width += width;
                        character.position.height += height;
                        self.update_character_position = Some(character.position.clone());
                    }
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
            

        }
    }

        fn save_positions(&self, player: &mut Player) {
            if self.dev_mode {
                if let Some(gateways) = &self.current_location.gateways {

                    write_gateways(&player.building, &self.current_location.name, &gateways);
                }
                if let Some(characters) = &self.current_location.characters {
                    for character in characters {
                        write_character_position(
                            &player.building,
                            &self.current_location.name,
                            "default",
                            &character.position
                        );
                    }
                }
            }
        }
        

    }

impl GameState for WorldState {
    fn update(&mut self, ctx: &mut Context, player: &mut Player) -> GameResult {

        self.sleep = false;

        self.should_reload_world = false;


        let window_size = ctx.gfx.window().inner_size();
        let window_width = window_size.width as f32;
        let window_height = window_size.height as f32;
        let (viewport_width, viewport_height, offset_x, offset_y) = 
        self.get_scaled_dimensions(window_width, window_height);
        let mouse_pos = &ctx.mouse.position();

        let scale_x = viewport_width / self.background_width as f32;
        let scale_y = viewport_height / self.background_height as f32;
        let constant_scale_x = viewport_width / BACKGROUND_WIDTH as f32;
        let constant_scale_y = viewport_height / BACKGROUND_HEIGHT as f32;

        let constant_adjusted_mouse_x = (mouse_pos.x - offset_x) / constant_scale_x;
        let constant_adjusted_mouse_y = (mouse_pos.y - offset_y) / constant_scale_y;
        let adjusted_mouse_x = (mouse_pos.x - offset_x) / scale_x;
        let adjusted_mouse_y = (mouse_pos.y - offset_y) / scale_y;
        // Check if mouse is hovering over character position with scaling

        use ggez::input::keyboard::KeyCode;

        if player.building == "world" {

            if ctx.keyboard.is_key_pressed(KeyCode::W) && !self.dev_mode || ctx.keyboard.is_key_pressed(KeyCode::W) && self.dev_mode && ctx.keyboard.is_key_pressed(KeyCode::LControl) {
                if self.offsets.1 <= -20.0 {
                    self.offsets.1 += 20.0;
                    self.dirty = true;
                }
            }
            if ctx.keyboard.is_key_pressed(KeyCode::S) && !self.dev_mode || ctx.keyboard.is_key_pressed(KeyCode::S) && self.dev_mode && ctx.keyboard.is_key_pressed(KeyCode::LControl) {
                if self.offsets.1 >= -2240.0 {
                    self.offsets.1 -= 20.0;
                    self.dirty = true;
                }
                
            }
            if ctx.keyboard.is_key_pressed(KeyCode::A) && !self.dev_mode || ctx.keyboard.is_key_pressed(KeyCode::A) && self.dev_mode && ctx.keyboard.is_key_pressed(KeyCode::LControl) {
                if self.offsets.0 <= -20.0 {
                    self.offsets.0 += 20.0;
                    self.dirty = true;
                }
            }
            if ctx.keyboard.is_key_pressed(KeyCode::D) && !self.dev_mode || ctx.keyboard.is_key_pressed(KeyCode::D) && self.dev_mode && ctx.keyboard.is_key_pressed(KeyCode::LControl) {
                if self.offsets.0 >= -3990.0 {
                self.offsets.0 -= 20.0;
                self.dirty = true;
                }
            }
        }


        // Add keyboard movement in dev mode
        if self.dev_mode {
            
            const MOVE_SPEED: f32 = 5.0;

            if ctx.keyboard.is_key_pressed(KeyCode::Escape) {
                self.dev_mode = false;
            }
            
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
                self.save_positions(player);
            }
        }


        if ctx.keyboard.is_key_pressed(KeyCode::D) && ctx.keyboard.is_key_pressed(KeyCode::LControl) {
            self.dev_mode = true;
        }
        if ctx.keyboard.is_key_pressed(KeyCode::D) && ctx.keyboard.is_key_pressed(KeyCode::RControl) {
            self.dev_mode = false;
        }








        Ok(())
    }

    fn draw(&mut self, ctx: &mut Context, canvas: &mut graphics::Canvas, image_cache: &mut ImageCache, player: &mut Player, shaders: &Shaders) -> GameResult {
        
        self.dirty = false;
        
        
        let window_size = ctx.gfx.window().inner_size();
        let window_width = window_size.width as f32;
        let window_height = window_size.height as f32;
        
        // Calculate viewport dimensions and offsets
        let (viewport_width, viewport_height, offset_x, offset_y) = 
            self.get_scaled_dimensions(window_width, window_height);
        



        // Draw background scaled to viewport // TODO: fix this
        let scale_x = viewport_width / self.background_width as f32;
        let scale_y = viewport_height / self.background_height as f32;

        // Register gateway owners in screen space so real clicks and dev-api clicks resolve to
        // the same gateway (the click handler hit-tests these coords, not stored hover state).
        if let Some(gateways) = &self.current_location.gateways {
            for gateway in gateways {
                let pos = &gateway.position;
                crate::interaction::register(
                    format!("gateway:{}", gateway.leading_to_location),
                    graphics::Rect::new(
                        offset_x + (pos.x + self.offsets.0) * scale_x,
                        offset_y + (pos.y + self.offsets.1) * scale_y,
                        pos.width * scale_x,
                        pos.height * scale_y,
                    ),
                );
            }
        }
        if let Some(rect) = self.exit_rect(ctx) {
            crate::interaction::register("world:exit", rect);
        }





        // Draw gateway hover images
        if let Some(gateways) = &self.current_location.gateways {
            for (i, (hover_image, is_hovering)) in self.gateway_hover_images.iter().enumerate() {
                if *is_hovering {
                    // canvas.draw(hover_image, DrawParam::default()
                    //     .scale([scale_x, scale_y])
                    //     .dest([offset_x + self.offsets.0 * scale_x, offset_y + self.offsets.1 * scale_y])
                    //     .color([1.1, 1.2, 1.4, 1.0]));

                    draw_image_with_outer_glow(canvas, &self.glow_shader, hover_image, scale_x, scale_y, offset_x + self.offsets.0 * scale_x, offset_y + self.offsets.1 * scale_y, true)?;


                }
            // Draw gateway names for city location in world building
            if !self.dev_mode && player.building == "world" && player.location == "city" {
                for (i, gateway) in gateways.iter().enumerate() {
                    if self.gateway_hover_images[i].1 { // If hovering over this gateway
                        // Create text with gateway name
                        let text = graphics::Text::new(
                            graphics::TextFragment::new(&gateway.leading_to_location)
                                .scale(viewport_height * 0.04) // Scale text relative to viewport
                        );
                        
                        // Position text in bottom right corner
                        let text_dims = text.dimensions(ctx).unwrap();
                        let text_x = offset_x + viewport_width - text_dims.w - 20.0;
                        let text_y = offset_y + viewport_height - text_dims.h - 20.0;

                        // Draw semi-transparent black background for text
                        let bg_padding = 10.0;
                        let bg = graphics::Mesh::new_rectangle(
                            ctx,
                            graphics::DrawMode::fill(),
                            graphics::Rect::new(
                                text_x - bg_padding,
                                text_y - bg_padding,
                                text_dims.w + bg_padding * 2.0,
                                text_dims.h + bg_padding * 2.0
                            ),
                            graphics::Color::from_rgba(0, 0, 0, 180),
                        )?;
                        canvas.draw(&bg, DrawParam::default());

                        // Draw text
                        canvas.draw(&text, DrawParam::default()
                            .dest([text_x, text_y])
                            .color([1.0, 1.0, 1.0, 1.0]));
                    }
                }
            }

            }
        }

        // Draw character images
        if let Some(characters) = &self.current_location.characters {
            for character in characters {
                let is_hovered = self.is_hovering.is_some() && &character.character_activation.character == self.is_hovering.as_ref().unwrap();
                let mut l_x_pos = offset_x + character.position.x * scale_x;
                let mut r_x_pos = offset_x + character.position.x * scale_x;

                for (i, (dc_char, outfit)) in character.character_activation.displayed_characters.iter().enumerate() {
                    let even = i % 2 == 0;

                    let character_path = if player.time < 3 || player.day_background_overrides.contains(&player.building.to_string()) { 
                        format!("/characters/{}/{}.webp", 
                            dc_char.to_lowercase(),
                            outfit.to_lowercase())
                        } else {
                        format!("/characters/{}/{}_night.webp", 
                            dc_char.to_lowercase(),
                            outfit.to_lowercase())
                                        };

                    match check_image_cache(image_cache, ctx, &character_path) {
                        Ok(image) => {     

                            let character_height = CHARACTER_HEIGHTS.height(&character.character_activation.character);
                            let tallest_height = CHARACTER_HEIGHTS.tallest;
                            let character_image_height_real = character.position.height * (character_height / tallest_height); 
                            let image_scale = character_image_height_real / image.height() as f32;
                            let extra_y_offset = (tallest_height - character_height) * scale_y * image_scale * character.position.height;
                            let scaled_width = image.width() as f32 * image_scale * scale_x;

                            // Shift left-side characters (except center) by their own width before drawing
                            if even && i != 0 {
                                l_x_pos -= scaled_width;
                            }

                            let x_pos = if even { l_x_pos } else { r_x_pos };
                            let y_pos= offset_y + character.position.y * scale_y + extra_y_offset;

                            // Push the right stack forward. Index 0 also pushes right stack so index 1 doesn't overlap.
                            if i == 0 {
                                r_x_pos += scaled_width * 0.7;
                            } else if !even {
                                r_x_pos += scaled_width * 0.7;
                            }

                            let (final_scale_x, final_x_pos) = if !even {
                                (-image_scale * scale_x, x_pos + scaled_width)
                            } else {
                                (image_scale * scale_x, x_pos)
                            };

                            draw_image_with_optional_hover(
                                canvas, 
                                &shaders.glow_shader,
                                image, 
                                final_scale_x, 
                                image_scale * scale_y, 
                                final_x_pos, 
                                y_pos, 
                                is_hovered, 
                                5.0, 
                                Color::WHITE, 
                                Color::new(1.05,1.05,1.05,1.0)
                            );
                
                            },
                        Err(_) => {
                            continue; // Skip drawing if image fails to load
                        }
                    }
                }
            }
        }

        // Add debug visualization 
        if self.dev_mode {


            if let Some(characters) = &self.current_location.characters {
                for character in characters {
                    let pos = &character.position;
                    let color = if Some(&character.character_activation.character) == self.selected_character_name.as_ref() {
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
            }

            // Gateway debug visualization
            if let Some(gateways) = &self.current_location.gateways {
                for (i, (hover_image, is_hovering)) in self.gateway_hover_images.iter().enumerate() {
                    canvas.draw(hover_image, DrawParam::default()
                        .scale([scale_x, scale_y])
                        .dest([offset_x + self.offsets.0 * scale_x, offset_y + self.offsets.1 * scale_y])
                        .color([1.0, 1.0, 1.0, if *is_hovering { 1.0 } else { 0.0 }]));
                    
                    // Add debug visualization for gateways
                    if self.dev_mode {
                        let pos = &gateways[i].position;
                        let rect = graphics::Mesh::new_rectangle(
                            ctx,
                            graphics::DrawMode::fill(),
                            graphics::Rect::new(
                                offset_x + (pos.x + self.offsets.0) * scale_x,
                                offset_y + (pos.y + self.offsets.1) * scale_y,
                                pos.width * scale_x,
                                pos.height * scale_y
                            ),
                            graphics::Color::new(0.0, 1.0, 0.0, 0.5),
                        )?;
                        canvas.draw(&rect, DrawParam::default());
                    }
                }
            }

            // Display gateway name if one is selected
            if let Some(gateway_idx) = self.selected_gateway_index {
                if let Some(gateways) = &self.current_location.gateways {
                    if let Some(gateway) = gateways.get(gateway_idx) {
                        let gateway_text = graphics::Text::new(
                            graphics::TextFragment::new(&gateway.leading_to_location).scale(40.0)
                        );
                        let text_dims = gateway_text.measure(ctx)?;
                        canvas.draw(
                            &gateway_text,
                            DrawParam::default()
                                .color(graphics::Color::WHITE)
                                .dest([
                                    offset_x + viewport_width - text_dims.x - 40.0,
                                    offset_y + viewport_height - text_dims.y - 40.0
                                ])
                        );
                    }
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

            let exit_text = graphics::Text::new(graphics::TextFragment::new("Exit").scale(30.0)); // Increased font size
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


        Ok(())
    }

    fn mouse_button_down_event(
        &mut self,
        ctx: &mut Context,
        button: MouseButton,
        x: f32,
        y: f32,
        player: &mut Player
    ) -> GameResult {

        let window_size = ctx.gfx.window().inner_size();
        let (viewport_width, viewport_height, offset_x, offset_y) =
            self.get_scaled_dimensions(window_size.width as f32, window_size.height as f32);

        // Resolve gateway/exit from the CLICK position (works for real and dev-api clicks alike;
        // the old path required prior hover motion which synthesized clicks don't produce).
        let clicked_gateway = self.gateway_index_at(ctx, x, y);
        let clicked_exit = self.exit_rect(ctx).map_or(false, |r| r.contains([x, y]));
        
        // TODO: fix this
        let scale_x = viewport_width / self.background_width as f32;
        let scale_y = viewport_height / self.background_height as f32;

        let adjusted_mouse_x = (x - offset_x) / scale_x;
        let adjusted_mouse_y = (y - offset_y) / scale_y;


        // for use in ui
        let constant_scale_x = viewport_width / BACKGROUND_WIDTH as f32;
        let constant_scale_y = viewport_height / BACKGROUND_HEIGHT as f32;
        let constant_adjusted_mouse_x = (x - offset_x) / constant_scale_x;
        let constant_adjusted_mouse_y = (y - offset_y) / constant_scale_y;
        
        if self.dev_mode && button == MouseButton::Left {
            let window_size = ctx.gfx.window().inner_size();
            let (viewport_width, viewport_height, offset_x, offset_y) = 
                self.get_scaled_dimensions(window_size.width as f32, window_size.height as f32);
            
            // TODO: fix this
            let scale_x = viewport_width / self.background_width as f32;
            let scale_y = viewport_height / self.background_height as f32;

            let adjusted_mouse_x = (x - offset_x) / scale_x;
            let adjusted_mouse_y = (y - offset_y) / scale_y;





            
            // Check for character selection
            if let Some(characters) = &self.current_location.characters {
                for character in characters {
                    let pos = &character.position;
                    let adjusted_pos_x = pos.x + self.offsets.0;
                    let adjusted_pos_y = pos.y + self.offsets.1;
                    let adjusted_width = pos.width;
                    let adjusted_height = pos.height;
                    
                    if adjusted_mouse_x >= adjusted_pos_x 
                        && adjusted_mouse_x <= adjusted_pos_x + adjusted_width
                        && adjusted_mouse_y >= adjusted_pos_y 
                        && adjusted_mouse_y <= adjusted_pos_y + adjusted_height {
                        self.selected_character_name = Some(character.character_activation.character.clone());
                        self.selected_gateway_index = None;
                        return Ok(());
                    }
                }
            }
            
            // Check for gateway selection
            if let Some(gateways) = &self.current_location.gateways {
                for (i, gateway) in gateways.iter().enumerate() {
                    let pos = &gateway.position;
                    let adjusted_pos_x = pos.x + self.offsets.0;
                    let adjusted_pos_y = pos.y + self.offsets.1;
                    let adjusted_width = pos.width;
                    let adjusted_height = pos.height;
                    
                    if adjusted_mouse_x >= adjusted_pos_x 
                        && adjusted_mouse_x <= adjusted_pos_x + adjusted_width
                        && adjusted_mouse_y >= adjusted_pos_y 
                        && adjusted_mouse_y <= adjusted_pos_y + adjusted_height {
                        self.selected_gateway_index = Some(i);
                        self.selected_character_name = None;
                        println!("selected gateway index: {}", i);
                        return Ok(());
                    }
                }
            }

            self.selected_character_name = None;
            self.selected_gateway_index = None;




        }



        // Handle exit button click
        if button == MouseButton::Left && self.current_location.exit && clicked_exit {
            if let Some(exit_location) = &self.current_location.exit_location {
                player.location = exit_location.clone();
            }
            if let Some(exit_building) = &self.current_location.exit_building {
                player.building = exit_building.clone();
            }
            self.should_reload_world = true;
            
            return Ok(());
        }

        // handle gateway hover click
        if !self.dev_mode && button == MouseButton::Left && clicked_gateway.is_some() {


            if let Some(gateways) = &self.current_location.gateways {
                if let Some(hover_gateway_index) = clicked_gateway {
                    let gateway = &gateways[hover_gateway_index];
                    

                    // Check if gateway is disabled
                    if let Some(disabled_gateway) = player.disabled_gateways.iter().find(|dg| {
                        dg.building == player.building && 
                        dg.location == player.location && 
                        dg.gateway == gateway.leading_to_location
                    }) {
                        // Check if gateway can be unlocked with item
                        if let Some((item_name, required_amount)) = &disabled_gateway.unlockable_by_item {
                            if let Some(item) = player.inventory.iter().find(|i| &i.item == item_name) {
                                if item.amount >= *required_amount as i32 {
                                    // Remove the disabled gateway if player has required items
                                    player.disabled_gateways.retain(|dg| 
                                        !(dg.building == player.building && 
                                        dg.location == player.location && 
                                        dg.gateway == gateway.leading_to_location)
                                    );
                                } else {
                                   self.displayed_message = Some(disabled_gateway.message.clone());
                                    return Ok(());
                                }
                            } else {
                                   self.displayed_message = Some(disabled_gateway.message.clone());
                                return Ok(());
                            }
                        } else if disabled_gateway.any_time_disabled {
                                   self.displayed_message = Some(disabled_gateway.message.clone());
                            return Ok(());
                        } else if let Some(time) = disabled_gateway.time {
                            if time == player.time {
                                   self.displayed_message = Some(disabled_gateway.message.clone());
                                return Ok(());
                            }
                        }
                    }



                    if player.building == "world" {
                        let (location, message) = get_default_location(&gateway.leading_to_location, &player.time);
                        if message.is_some() {
                                   self.displayed_message = Some(message.unwrap());
                            return Ok(());
                        } else if player.exit_lock {
                           self.displayed_message = Some("You can't leave yet".to_string());
                            return Ok(());
                        } else {
                            player.building = gateway.leading_to_location.clone();
                            player.location = location;
                            self.should_reload_world = true;
                            return Ok(());
                        }
                    } else {
                        let new_location = gateway.leading_to_location.clone();
                        if let Some(active_quest_initiator) = &self.active_quest_initiator {
                            if active_quest_initiator.initiator == gateway.leading_to_location {
                                self.should_transition_to_dialogue = true;
                                println!("should_transition_to_dialogue ny clicking gateway: {:?}", gateway.leading_to_location);
                                return Ok(());
                            }
                        }


                        if new_location == "sleep" {
                            if player.time == 3 {
                                self.sleep = true;
                                player.day_of_the_week += 1;
                                return Ok(());

                            } else {
                               self.displayed_message = Some("It's too early to go to bed".to_string());
                                return Ok(());
                            }
                        } else {
                            player.location = new_location;
                            self.should_reload_world = true;
                            return Ok(());
                        }
                    }
                }
            }
            return Ok(());
        }
        
        // Handle existing character hover click
        if button == MouseButton::Left && self.is_hovering.is_some() {
            player.active_dialogue = self.is_hovering.as_ref().unwrap().clone();
            self.should_transition_to_dialogue = true;
            return Ok(());
         }






        

        // check clicks inside big phone
        // self.phone_state_config.in_phone = false;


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

    fn key_up_event(&mut self, ctx: &mut Context, input: KeyInput) -> GameResult {
        Ok(())
    }

    fn key_down_event(&mut self, _ctx: &mut Context, _input: KeyInput, _repeated: bool, player: &mut Player) -> GameResult {

        

        Ok(())
    }

    fn text_input_event(&mut self, _ctx: &mut Context, _character: char) -> GameResult {
        Ok(())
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
        let (viewport_width, viewport_height, offset_x, offset_y) = 
            self.get_scaled_dimensions(window_size.width as f32, window_size.height as f32);
        
        // TODO: fix this
        let scale_x = viewport_width / self.background_width as f32;
        let scale_y = viewport_height / self.background_height as f32;

        let adjusted_mouse_x = (x - offset_x) / scale_x;
        let adjusted_mouse_y = (y - offset_y) / scale_y;

        // Check if mouse is hovering over character position with scaling
        let mut hover_character: Option<String> =  None;
        if let Some(characters) = &self.current_location.characters {
            for character in characters {
                let pos = &character.position;
                if adjusted_mouse_x >= pos.x 
                    && adjusted_mouse_x <= pos.x + pos.width
                    && adjusted_mouse_y >= pos.y 
                    && adjusted_mouse_y <= pos.y + pos.height {
                    hover_character = Some(character.character_activation.character.clone());
                    break;
                }
            }
        }

        if hover_character != self.is_hovering {
            self.is_hovering = hover_character;
            self.dirty = true;
        }


            if let Some(gateways) = &self.current_location.gateways {
                let mouse_pos = &ctx.mouse.position();
                


                let adjusted_mouse_x = (mouse_pos.x - offset_x - (self.offsets.0 * scale_x)) / (scale_x);
                let adjusted_mouse_y = (mouse_pos.y - offset_y - (self.offsets.1 * scale_y)) / (scale_y);


                // Temp hover states
                let mut self_is_hovering_gateway = false;
                let mut self_hover_gateway_index = None;

                // Update hover state for each gateway
                    for (i, gateway) in gateways.iter().enumerate() {
                        let pos = &gateway.position;
                        let is_hovering = adjusted_mouse_x >= pos.x 
                            && adjusted_mouse_x <= pos.x + pos.width
                            && adjusted_mouse_y >= pos.y 
                            && adjusted_mouse_y <= pos.y + pos.height;
                        
                        self.gateway_hover_images[i].1 = is_hovering;
                        
                        if is_hovering {
                            self_is_hovering_gateway = true;
                            self_hover_gateway_index = Some(i);
                        }
                    }
                

                if self_is_hovering_gateway != self.is_hovering_gateway {
                    self.is_hovering_gateway = self_is_hovering_gateway;
                    self.dirty = true;
                }
                if self_hover_gateway_index != self.hover_gateway_index {
                    self.hover_gateway_index = self_hover_gateway_index;
                    self.dirty = true;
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

            if exit_button_rect.contains([mouse_pos.x, mouse_pos.y]) {
                if !self.exit_hover {
                    self.dirty = true;
                    self.exit_hover = true;
                }
            } else {
              if self.exit_hover {
                    self.dirty = true;
                    self.exit_hover = false;
                }
            }
        }


        Ok(())
    }

    

    fn as_any(&self) -> &dyn Any {
        self
    }

    fn as_any_mut(&mut self) -> &mut dyn Any {
        self
    }
    

    fn request_ui_change(&mut self) -> Option<UIChange> {
        Some(UIChange {
            display_message: self.displayed_message.take(),
            offsets: Some(self.offsets),
            sleep_time: Some(self.sleep),
            updated_location_building: None,
          //  movie_scenes_to_cache: None,
            play_movie_from_cache: None,
            stop_playing_movie: false,
            dirty: self.dirty,
            music_change: None,
            new_character_position: self.update_character_position.take(),
        })
    }

}



fn draw_image_with_outer_glow(
    canvas: &mut graphics::Canvas,
    glow_shader: &graphics::Shader,
    image: &Image,
    scale_x: f32,
    scale_y: f32,
    x_pos: f32,
    y_pos: f32,
    hover: bool,
) -> GameResult {
    if hover {
        canvas.set_shader(glow_shader);
        // canvas.draw(image, DrawParam::default()
        //     .scale([scale_x * (1.0 + outer_glow_size), scale_y  * (1.0 + outer_glow_size)])
        //     .dest([x_pos - (outer_glow_size * 0.5) * image.width() as f32 * scale_x, y_pos - (outer_glow_size * 0.5) * image.height() as f32 * scale_y])
        //     .color([1.0, 1.0, 1.0, 1.0]));


        canvas.draw(image, DrawParam::default()
            .scale([scale_x, scale_y])
            .dest([x_pos, y_pos]) // fixed: was scale_y
            .color([1.3, 1.3, 1.3, 1.0]));

        canvas.set_default_shader();
    } else {

        canvas.draw(image, DrawParam::default()
            .scale([scale_x, scale_y])
            .dest([x_pos, y_pos]) // fixed: was scale_y
            .color([1.0, 1.0, 1.0, 1.0]));
    }

    Ok(())
}
