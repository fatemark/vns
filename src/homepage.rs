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
use crate::player::{Player, PlayerStats, read_player};
use crate::{check_image_cache, draw_glass_panel, DialogueState, GameState, GameStateType, GlassStyle, MainState, UIChange, Shaders};
use crate::image_cache::ImageCache;

use std::any::Any;


use crate::constants::{BACKGROUND_HEIGHT, BACKGROUND_WIDTH};



pub const HOME_PAGE_BUTTON_IMAGE_PATH: &str = "/ui/homepage/home_page_button.png";
pub const HOME_PAGE_UI_IMAGE_PATH: &str = "/ui/homepage/home_page_ui.png";

pub const HOME_PAGE_IMAGE_PATH: &str = "/ui/homepage/home_page.png";


// Add these fields to WorldState
pub struct HomePageState {
    dirty: bool,
    hover_home_button: Option<i8>,
    transition_to_state: Option<GameStateType>,
}

// Update the new function
impl HomePageState {
    pub fn new(ctx: &mut Context) -> GameResult<HomePageState> {




        Ok(HomePageState {
            dirty: true,
            hover_home_button: None,
            transition_to_state: None,
        })
    }

        

    }

impl GameState for HomePageState {
    fn update(&mut self, ctx: &mut Context, player: &mut Player) -> GameResult {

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
        let scale_x = viewport_width / BACKGROUND_WIDTH as f32;
        let scale_y = viewport_height / BACKGROUND_HEIGHT as f32;


        // Capture the background into a window-sized image so the glass buttons can sample it.
        let home_page = check_image_cache(image_cache, ctx, &HOME_PAGE_IMAGE_PATH)?.clone();
        let bg_scale = viewport_height / home_page.height() as f32;

        let scene_img = image_cache.acquire_render_target(ctx, window_size.width, window_size.height);
        {
            // Clear to transparent, not opaque black: the home-screen video is drawn to the frame
            // before this state, and an opaque capture blitted over it would hide it. Transparent
            // keeps the video visible wherever the background image doesn't cover it.
            let mut scene_canvas = graphics::Canvas::from_image(ctx, scene_img.clone(), Some(graphics::Color::new(0.0, 0.0, 0.0, 0.0)));
            scene_canvas.draw(&home_page, DrawParam::default()
                .scale([bg_scale, bg_scale])
                .dest([offset_x, offset_y])
                .color([1.0, 1.0, 1.0, 1.0]));
            scene_canvas.finish(ctx)?;
        }

        // Blit the captured background as the visible layer.
        canvas.draw(&scene_img, DrawParam::default().dest([0.0, 0.0]));

        // Glass menu buttons over the background, sampling the captured scene.
        for i in 0..6 {
            let hovered = self.hover_home_button == Some(i);

            let (tint_top, tint_bottom) = if hovered {
                (graphics::Color::new(1.0, 1.0, 1.0, 0.10), graphics::Color::new(0.85, 0.9, 1.0, 0.12))
            } else {
                (graphics::Color::new(1.0, 1.0, 1.0, 0.045), graphics::Color::new(0.72, 0.78, 0.95, 0.065))
            };

            let rect = graphics::Rect::new(
                offset_x + 80.0 * scale_x,
                offset_y + 410.0 * scale_y + (i as f32 * 305.0 * scale_y),
                1510.0 * scale_x,
                240.0 * scale_y,
            );
            crate::interaction::register(format!("home:button_{}", i), rect);

            let glass_style = GlassStyle::clear(tint_top, tint_bottom);
            draw_glass_panel(
                ctx,
                canvas,
                &shaders.glass_shader,
                image_cache,
                &scene_img,
                (window_width, window_height),
                rect,
                34.0 * scale_y,
                &glass_style,
            )?;
        }

        // UI overlay (labels/frame) on top of the glass.
        let home_page_ui = check_image_cache(image_cache, ctx, &HOME_PAGE_UI_IMAGE_PATH)?;

        canvas.draw(home_page_ui, DrawParam::default()
        .scale([scale_x, scale_y])
        .dest([offset_x, offset_y])
        .color([1.0, 1.0, 1.0, 1.0]));



        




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
        let window_width = window_size.width as f32;
        let window_height = window_size.height as f32;
        
        // Calculate viewport dimensions and offsets
        let (viewport_width, viewport_height, offset_x, offset_y) = 
            self.get_scaled_dimensions(window_width, window_height);
        
        let scale_x = viewport_width / BACKGROUND_WIDTH as f32;
        let scale_y = viewport_height / BACKGROUND_HEIGHT as f32;


        //         offset_x + 80.0 * scale_x,
        //         offset_y + 410.0 * scale_y + (i as f32 * 305.0 * scale_y),
        //         1510.0 * scale_x,
        //         240.0 * scale_y

        let mut hovering_temp: Option<i8> = None;

        if x >= offset_x + 80.0 * scale_x && x <= offset_x + 80.0 * scale_x + 1510.0 * scale_x {
            // Inside X bounds
            for i in 0..6 {
                let button_top = offset_y + 410.0 * scale_y + (i as f32 * 305.0 * scale_y);
                let button_bottom = button_top + 240.0 * scale_y;
                if y >= button_top && y <= button_bottom {
                    // Inside Y bounds
                    hovering_temp = Some(i as i8);
                    break;
                }
            }
        }
        if self.hover_home_button != hovering_temp {
            self.hover_home_button = hovering_temp;
            self.dirty = true;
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
        // Dispatch from the click coordinates via the interaction registry rather than hover
        // state, so dev-api synthesized clicks (which don't move the real cursor) work too.
        if button == MouseButton::Left {
            let clicked_button = crate::interaction::hit_test(x, y)
                .and_then(|id| id.strip_prefix("home:button_").and_then(|n| n.parse::<i8>().ok()));
            if let Some(index) = clicked_button {
                match index {
                    // Play: continue the most recent save (handled by transition_state).
                    0 => {
                        self.transition_to_state = Some(GameStateType::World);
                    },
                    // Load: browse all saves.
                    1 => {
                        self.transition_to_state = Some(GameStateType::SaveLoadMenu { save_mode: false });
                    },
                    // Quit.
                    5 => {
                        ctx.request_quit();
                    },
                    _ => {
                        // Scenes / Patreon / Subscribestar are not wired up yet.
                    },
                }
            }
        }



        Ok(())
    }

    fn next_state(&self) -> Option<GameStateType> {

        if let Some(state) = &self.transition_to_state {
            return Some(state.clone());
        }
        None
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


    fn as_any(&self) -> &dyn Any {
        self
    }

    fn as_any_mut(&mut self) -> &mut dyn Any {
        self
    }
    

    fn request_ui_change(&mut self) -> Option<UIChange> {
        Some(UIChange {
            display_message: None,
            offsets: None,
            sleep_time: None,
            updated_location_building: None,
            //movie_scenes_to_cache: None,
            play_movie_from_cache: None,
            stop_playing_movie: false,
            dirty: self.dirty,
            music_change: None,
            new_character_position: None,

        })
    }

}
