
use ggez::event::MouseButton;
use ggez::graphics::{self, Color, DrawParam, Text, TextFragment};
use ggez::input::keyboard::{KeyCode, KeyInput};
use ggez::{Context, GameResult};

use crate::image_cache::ImageCache;
use crate::player::Player;
use crate::{GameState, GameStateType, Shaders};

/// Full-screen resource / load failure UI. Replaces panics when required assets fail to load so
/// the game stays running and the player can see what went wrong and recover.
pub struct ErrorDisplayState {
    title: String,
    details: Vec<String>,
    /// Where Enter / click "Retry" should go (usually World with the current player location).
    retry_state: GameStateType,
    /// Where Escape / "Home" should go.
    home_state: GameStateType,
    requested: Option<GameStateType>,
    dirty: bool,
}

impl ErrorDisplayState {
    pub fn new(
        title: impl Into<String>,
        details: Vec<String>,
        retry_state: GameStateType,
        home_state: GameStateType,
    ) -> Self {
        Self {
            title: title.into(),
            details,
            retry_state,
            home_state,
            requested: None,
            dirty: true,
        }
    }

    /// Build a location-background failure from the usual path + context fields.
    pub fn missing_location_background(
        path: &str,
        building: &str,
        location: &str,
        time: u8,
        error: &ggez::GameError,
    ) -> Self {
        let details = vec![
            format!("Resource path: {}", path),
            format!("Building: {}", building),
            format!("Location: {}", location),
            format!("Time period: {}", time),
            String::new(),
            format!("Load error: {}", error),
            String::new(),
            crate::ui_text::get("error_stayed_open"),
            crate::ui_text::get("error_fix_asset"),
        ];
        Self::new(
            crate::ui_text::get("error_missing_background"),
            details,
            GameStateType::World,
            GameStateType::HomePageState,
        )
    }

    /// Any other error a screen returned while the game was running (a script that no longer
    /// parses, an asset that failed to load, ...). `retry_state` reopens the screen that failed.
    pub fn runtime_error(origin: &str, error: &str, retry_state: GameStateType) -> Self {
        let mut details: Vec<String> = error.lines().map(str::to_string).collect();
        details.push(String::new());
        details.push(format!("({})", origin));
        details.push(crate::ui_text::get("error_stayed_open"));
        details.push(crate::ui_text::get("error_saved_to_log"));
        Self::new(
            crate::ui_text::get("error_runtime_title"),
            details,
            retry_state,
            GameStateType::HomePageState,
        )
    }
}

impl GameState for ErrorDisplayState {
    fn update(&mut self, _ctx: &mut Context, _player: &mut Player) -> GameResult {
        Ok(())
    }

    fn draw(
        &mut self,
        ctx: &mut Context,
        canvas: &mut graphics::Canvas,
        _image_cache: &mut ImageCache,
        player: &mut Player,
        _shaders: &Shaders,
    ) -> GameResult {
        self.dirty = false;

        let window_size = ctx.gfx.window().inner_size();
        let window_width = window_size.width as f32;
        let window_height = window_size.height as f32;
        let (viewport_width, viewport_height, offset_x, offset_y) =
            self.get_scaled_dimensions(window_width, window_height);

        // Dark panel covering the letterboxed play area.
        let backdrop = graphics::Mesh::new_rectangle(
            ctx,
            graphics::DrawMode::fill(),
            graphics::Rect::new(offset_x, offset_y, viewport_width, viewport_height),
            Color::new(0.06, 0.07, 0.1, 1.0),
        )?;
        canvas.draw(&backdrop, DrawParam::default());

        let margin = viewport_width * 0.06;
        let mut y = offset_y + viewport_height * 0.08;
        let max_text_width = viewport_width - margin * 2.0;

        let title = Text::new(
            TextFragment::new(&self.title)
                .scale(viewport_height * 0.055)
                .color(Color::new(1.0, 0.55, 0.45, 1.0)),
        );
        canvas.draw(
            &title,
            DrawParam::default().dest([offset_x + margin, y]),
        );
        y += viewport_height * 0.08;

        let context_line = format!(
            "Player is at {} / {} (day {}, time {})",
            player.building, player.location, player.day_of_the_week, player.time
        );
        let context = Text::new(
            TextFragment::new(context_line)
                .scale(viewport_height * 0.028)
                .color(Color::new(0.75, 0.8, 0.9, 1.0)),
        );
        canvas.draw(
            &context,
            DrawParam::default().dest([offset_x + margin, y]),
        );
        y += viewport_height * 0.05;

        let body_scale = viewport_height * 0.026;
        for line in &self.details {
            if line.is_empty() {
                y += body_scale * 0.6;
                continue;
            }
            // Wrap long paths by splitting on separators when needed.
            for wrapped in wrap_line(line, 96) {
                let text = Text::new(
                    TextFragment::new(wrapped)
                        .scale(body_scale)
                        .color(Color::new(0.92, 0.93, 0.95, 1.0)),
                );
                // Soft clip: stop before the footer instructions.
                if y > offset_y + viewport_height * 0.78 {
                    break;
                }
                let _ = max_text_width;
                canvas.draw(
                    &text,
                    DrawParam::default().dest([offset_x + margin, y]),
                );
                y += body_scale * 1.35;
            }
        }

        let footer = Text::new(
            TextFragment::new(crate::ui_text::get("error_footer"))
                .scale(viewport_height * 0.03)
                .color(Color::new(0.65, 0.85, 1.0, 1.0)),
        );
        let footer_y = offset_y + viewport_height * 0.88;
        canvas.draw(
            &footer,
            DrawParam::default().dest([offset_x + margin, footer_y]),
        );

        Ok(())
    }

    fn key_up_event(&mut self, _ctx: &mut Context, _input: KeyInput) -> GameResult {
        Ok(())
    }

    fn key_down_event(
        &mut self,
        _ctx: &mut Context,
        input: KeyInput,
        _repeated: bool,
        _player: &mut Player,
    ) -> GameResult {
        match input.keycode {
            Some(KeyCode::Escape) => {
                self.requested = Some(self.home_state.clone());
                self.dirty = true;
            }
            Some(KeyCode::Return) | Some(KeyCode::Space) => {
                self.requested = Some(self.retry_state.clone());
                self.dirty = true;
            }
            _ => {}
        }
        Ok(())
    }

    fn mouse_button_down_event(
        &mut self,
        _ctx: &mut Context,
        button: MouseButton,
        _x: f32,
        _y: f32,
        _player: &mut Player,
    ) -> GameResult {
        if button == MouseButton::Left {
            self.requested = Some(self.retry_state.clone());
            self.dirty = true;
        }
        Ok(())
    }

    fn text_input_event(&mut self, _ctx: &mut Context, _character: char) -> GameResult {
        Ok(())
    }

    fn next_state(&self) -> Option<GameStateType> {
        self.requested.clone()
    }

    fn label(&self) -> String {
        "resource_error".to_string()
    }

    fn request_ui_change(&mut self) -> Option<crate::UIChange> {
        if self.dirty {
            Some(crate::UIChange {
                display_message: None,
                offsets: None,
                sleep_time: None,
                updated_location_building: None,
                play_movie_from_cache: None,
                stop_playing_movie: false,
                dirty: true,
                music_change: None,
                audio_commands: Vec::new(),
                new_character_position: None,
            })
        } else {
            None
        }
    }
}

fn wrap_line(line: &str, max_chars: usize) -> Vec<String> {
    if line.chars().count() <= max_chars {
        return vec![line.to_string()];
    }
    let mut out = Vec::new();
    let mut current = String::new();
    for ch in line.chars() {
        current.push(ch);
        if current.chars().count() >= max_chars {
            out.push(std::mem::take(&mut current));
        }
    }
    if !current.is_empty() {
        out.push(current);
    }
    out
}
