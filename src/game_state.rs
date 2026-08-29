//! The contract every screen implements and the vocabulary `MainState` uses to switch between
//! them: which screen to go to next ([`GameStateType`]), what a screen can ask the shell to do
//! for it ([`UIChange`]), and the per-frame hooks themselves ([`GameState`]).

use ggez::graphics;
use ggez::input::keyboard::KeyInput;
use ggez::{event, Context, GameResult};
use std::any::Any;

use crate::audio_manager::{AudioCommand, MusicType};
use crate::image_cache::ImageCache;
use crate::interactions::DialogueLaunch;
use crate::minigame::MiniGameId;
use crate::minigamestate::MiniGameOptions;
use crate::player::Player;
use crate::reward;
use crate::world::Position;
use crate::Shaders;

//
#[derive(Clone)]
pub(crate) enum GameStateType {
    Dialogue,
    DialogueLaunch(DialogueLaunch),
    InteractionMenu {
        character: String,
    },
    World,
    HomePageState,
    TileMapState,
    // Save/load browser; save_mode = true offers "New Save"/overwrite, false loads.
    SaveLoadMenu {
        save_mode: bool,
    },
    // Load this save file, then continue into Dialogue or World as its contents dictate.
    LoadSave(std::path::PathBuf),
    MiniGame {
        game: MiniGameId,
        options: MiniGameOptions,
    },
    #[allow(dead_code)]
    // Public extension hook; games can register a factory before requesting it.
    Custom(String),
}

pub(crate) trait GameState {
    fn get_scaled_dimensions(&self, window_width: f32, window_height: f32) -> (f32, f32, f32, f32) {
        let target_aspect_ratio = 16.0 / 9.0;
        let current_aspect_ratio = window_width / window_height;
        if current_aspect_ratio > target_aspect_ratio {
            let viewport_height = window_height;
            let viewport_width = window_height * target_aspect_ratio;
            (
                viewport_width,
                viewport_height,
                (window_width - viewport_width) / 2.0,
                0.0,
            )
        } else {
            let viewport_width = window_width;
            let viewport_height = window_width / target_aspect_ratio;
            (
                viewport_width,
                viewport_height,
                0.0,
                (window_height - viewport_height) / 2.0,
            )
        }
    }

    fn update(&mut self, ctx: &mut Context, player: &mut Player) -> GameResult;
    fn draw(
        &mut self,
        ctx: &mut Context,
        canvas: &mut graphics::Canvas,
        image_cache: &mut ImageCache,
        player: &mut Player,
        shaders: &Shaders,
    ) -> GameResult;
    fn key_up_event(&mut self, ctx: &mut Context, input: KeyInput) -> GameResult;
    fn key_down_event(
        &mut self,
        ctx: &mut Context,
        input: KeyInput,
        repeated: bool,
        player: &mut Player,
    ) -> GameResult;
    fn mouse_button_down_event(
        &mut self,
        ctx: &mut Context,
        button: event::MouseButton,
        x: f32,
        y: f32,
        player: &mut Player,
    ) -> GameResult;
    fn text_input_event(&mut self, ctx: &mut Context, character: char) -> GameResult;

    // Method to check if state transition is requested
    fn next_state(&self) -> Option<GameStateType> {
        None
    }

    fn as_any(&self) -> &dyn Any; // Add this method

    fn as_any_mut(&mut self) -> &mut dyn Any;

    fn request_ui_change(&mut self) -> Option<UIChange> {
        None
    }

    /// Transfers a modal reward presentation to MainState before this state is replaced.
    /// Implementors can use this to show rewards over whichever state they transition into.
    fn take_outcome_reveal(&mut self) -> Option<reward::OutcomeReveal> {
        None
    }

    fn mouse_motion_event(
        &mut self,
        _ctx: &mut Context,
        _x: f32,
        _y: f32,
        _dx: f32,
        _dy: f32,
    ) -> GameResult {
        Ok(())
    }

    /// Release half of a press. States supporting drag-and-drop (for example mini-games)
    /// override this; everything else keeps the click-only default.
    fn mouse_button_up_event(
        &mut self,
        _ctx: &mut Context,
        _button: event::MouseButton,
        _x: f32,
        _y: f32,
        _player: &mut Player,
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
    pub audio_commands: Vec<AudioCommand>,
    pub new_character_position: Option<Position>,
}
