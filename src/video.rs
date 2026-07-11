use ggez::{Context, GameResult};
use ggez::graphics::{self, Image, DrawParam};
use ggez::event::{self, EventHandler};
use ggez::timer;
use std::path::PathBuf;
use std::fs;
use std::time::Instant;

struct MainState {
    frames: Vec<Image>,
    current_frame: f32,
    frame_time: f32,
    last_update: Instant,
    playback_speed: f32,
    target_fps: f32,
}

impl MainState {
    fn new(ctx: &mut Context) -> GameResult<MainState> {
        let mut frames = Vec::new();
        let target_fps = 60.0;
        let relative_path = "movies/elanor/handjob/crying_biting";
        // Get the project's resources directory instead of the build directory
        let dir = if let Ok(manifest_dir) = std::env::var("CARGO_MANIFEST_DIR") {
            PathBuf::from(manifest_dir).join(format!("resources/{}", relative_path))
        } else {
            ctx.fs.resources_dir().join(relative_path)
        };
        
        // Print debug information
        println!("Attempting to load frames from: {:?}", dir);
        if !dir.exists() {
            println!("Directory does not exist!");
            return Ok(MainState {
                frames,
                current_frame: 0.0,
                frame_time: 1.0 / target_fps,
                last_update: Instant::now(),
                playback_speed: 1.0,
                target_fps,
            });
        }
        
        // Load all numbered webp files
        let mut frame_number = 0;
        loop {
            let frame_path = dir.join(format!("{}.webp", frame_number));
            if !frame_path.exists() {
                println!("Loaded {} frames", frame_number);
                break;
            }
            
            // Use relative path for ggez resource loading
            let relative_path = format!("/{}/{}.webp", relative_path, frame_number);
            frames.push(Image::from_path(ctx, relative_path)?);
            frame_number += 1;
        }

        Ok(MainState {
            frames,
            current_frame: 0.0,
            frame_time: 1.0 / target_fps,
            last_update: Instant::now(),
            playback_speed: 1.0,
            target_fps,
        })
    }
}

impl EventHandler for MainState {
    fn update(&mut self, ctx: &mut Context) -> GameResult {
        if self.frames.is_empty() {
            return Ok(());
        }

        // Use precise timing
        let now = Instant::now();
        let dt = now.duration_since(self.last_update).as_secs_f32();
        self.last_update = now;

        // Update frame counter with delta time
        self.current_frame += dt * self.target_fps * self.playback_speed;
        
        // Wrap around smoothly
        while self.current_frame >= self.frames.len() as f32 {
            self.current_frame -= self.frames.len() as f32;
        }

        Ok(())
    }

    fn draw(&mut self, ctx: &mut Context) -> GameResult {
        let mut canvas = graphics::Canvas::from_frame(ctx, graphics::Color::from([0.0, 0.0, 0.0, 1.0]));
        
        if !self.frames.is_empty() {
            // Get the current frame index
            let frame_index = self.current_frame.floor() as usize % self.frames.len();
            let frame = &self.frames[frame_index];
            
            // Get window and image dimensions
            let window_size = ctx.gfx.window().inner_size();
            let window_width = window_size.width as f32;
            let window_height = window_size.height as f32;
            let image_width = frame.width() as f32;
            let image_height = frame.height() as f32;
            
            // Calculate scaling to fit the window while maintaining aspect ratio
            let scale_width = window_width / image_width;
            let scale_height = window_height / image_height;
            let scale = scale_width.min(scale_height);
            
            let scaled_width = image_width * scale;
            let scaled_height = image_height * scale;
            let x = (window_width - scaled_width) / 2.0;
            let y = (window_height - scaled_height) / 2.0;
            
            canvas.draw(
                frame,
                DrawParam::default()
                    .dest([x, y])
                    .scale([scale, scale])
            );
        }
        
        canvas.finish(ctx)?;
        Ok(())
    }

    fn key_down_event(&mut self, _ctx: &mut Context, input: ggez::input::keyboard::KeyInput, _repeat: bool) -> GameResult {
        match input.keycode {
            Some(ggez::input::keyboard::KeyCode::Up) => {
                self.playback_speed *= 1.2;
                println!("Speed: {:.2}x", self.playback_speed);
            }
            Some(ggez::input::keyboard::KeyCode::Down) => {
                self.playback_speed *= 0.8;
                println!("Speed: {:.2}x", self.playback_speed);
            }
            Some(ggez::input::keyboard::KeyCode::Space) => {
                self.playback_speed = 1.0;
                println!("Speed reset to 1.0x");
            }
            _ => (),
        }
        Ok(())
    }
}

fn main() -> GameResult {
    let mut cb = ggez::ContextBuilder::new("image_player", "author");
    
    // Set window dimensions for 16:9 aspect ratio (e.g., 1280x720)
    cb = cb.window_setup(ggez::conf::WindowSetup::default().title("Image Player"))
          .window_mode(ggez::conf::WindowMode::default()
              .dimensions(1280.0, 720.0)
              .resizable(true));
    
    // Point directly to the project's resources directory
    if let Ok(manifest_dir) = std::env::var("CARGO_MANIFEST_DIR") {
        let resources_dir = PathBuf::from(manifest_dir).join("resources");
        println!("Adding resources directory: {:?}", resources_dir);
        cb = cb.add_resource_path(resources_dir);
    }

    let (mut ctx, event_loop) = cb.build()?;
    let state = MainState::new(&mut ctx)?;
    println!("Resources directory: {:?}", ctx.fs.resources_dir());
    event::run(ctx, event_loop, state)
}
