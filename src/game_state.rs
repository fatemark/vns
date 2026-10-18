//! The contract every screen implements and the vocabulary `MainState` uses to switch between
//! them: which screen to go to next ([`GameStateType`]), what a screen can ask the shell to do
//! for it ([`UIChange`]), and the per-frame hooks themselves ([`GameState`]).

use ggez::graphics;
use ggez::input::keyboard::KeyInput;
use ggez::{event, Context, GameResult};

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
pub enum GameStateType {
    Dialogue,
    DialogueLaunch(DialogueLaunch),
    InteractionMenu {
        character: String,
    },
    World,
    HomePageState,
    // The configured overworld screen (world_rules.json `overworld_mode`): the tile map, a pin
    // map, or a screen registered by the game.
    Overworld,
    // Save/load browser; save_mode = true offers "New Save"/overwrite, false loads.
    SaveLoadMenu {
        save_mode: bool,
    },
    // Load this save file, then continue into Dialogue or World as its contents dictate.
    LoadSave(std::path::PathBuf),
    // Start a fresh playthrough from new_game.json (the title screen's "new_game" action).
    NewGame,
    MiniGame {
        game: MiniGameId,
        options: MiniGameOptions,
    },
    // A screen the game registered with `Engine::screen`, by name.
    Custom(String),
}

/// What a screen needs from the shell around it. Each screen describes itself, so the shell
/// never has to know which concrete screen is on top.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ScreenTraits {
    // Draw the current location's background behind the screen.
    pub shared_background: bool,
    // ... sharp (the screen *is* the location) instead of blurred.
    pub sharp_background: bool,
    // Draw the resource bars, top-right icons and the phone over the screen.
    pub hud: bool,
    // Show the shell's fading message box (gateway closed, save failed, ...).
    pub messages: bool,
    // A free-roaming screen: the phone, the map/time buttons and phone notifications work here.
    pub navigation: bool,
    // Background music plays on its own (otherwise only when a dialogue asks for it).
    pub automatic_music: bool,
    // Location ambience follows the player's building and location.
    pub location_ambience: bool,
    // The title screen: leaving it loads the latest save, and its movies use the home mix.
    pub title_screen: bool,
}

/// What a screen that stages its own scene (the dialogue screen) asks of the shell's audio:
/// the music cue, and the place and time whose ambience should play.
#[derive(Clone, Debug, Default)]
pub struct Staging {
    pub music: Option<MusicType>,
    pub building: Option<String>,
    pub location: Option<String>,
    pub time: Option<u8>,
    pub ambience_enabled: bool,
    pub ambience_sound_override: Option<String>,
}

impl ScreenTraits {
    /// A free-roaming screen of the world (rooms, an overworld map).
    pub const NAVIGATION: Self = Self {
        shared_background: false,
        sharp_background: false,
        hud: true,
        messages: true,
        navigation: true,
        automatic_music: false,
        location_ambience: true,
        title_screen: false,
    };
}

pub trait GameState {
    /// See [`ScreenTraits`]. The default is a bare full-screen state.
    fn traits(&self) -> ScreenTraits {
        ScreenTraits::default()
    }

    /// Short name for the dev API's `state` command.
    fn label(&self) -> String {
        "other".to_string()
    }

    /// Lines the dev overlay lists while CTRL is held.
    fn dev_shortcuts(&self) -> Vec<String> {
        Vec::new()
    }

    /// The screen to rebuild when the save/load menu opened over this one is closed.
    fn resume_state(&self) -> Option<GameStateType> {
        None
    }

    /// A screen that stages a scene: the shell plays its music (on the dialogue music channel)
    /// and the ambience of the place it shows instead of the player's own.
    fn staging(&self) -> Option<Staging> {
        None
    }

    /// Images worth loading ahead of time, requested whenever the screen changes.
    fn prefetch_images(&self, _player: &Player) -> Vec<String> {
        Vec::new()
    }

    /// Sounds worth decoding ahead of time, requested whenever the screen changes.
    fn prefetch_audio(&self) -> Vec<String> {
        Vec::new()
    }

    /// Whether leaving this screen moves the clock on by one period (a finished dialogue does,
    /// unless it pinned the time).
    fn advances_clock_on_exit(&self) -> bool {
        false
    }

    /// The running dialogue, embedded in saves made from this screen and resumed after a
    /// `$minigame`/`$screen` handoff. Engine-internal.
    #[doc(hidden)]
    fn dialogue_snapshot(&self) -> Option<crate::dialogue::SavedDialogue> {
        None
    }

    /// A save/load action the screen's own buttons asked for. Engine-internal.
    #[doc(hidden)]
    fn take_save_request(&mut self) -> Option<crate::dialogue::DialogueMenuRequest> {
        None
    }

    /// Told every frame whether a voice line is playing. Engine-internal.
    #[doc(hidden)]
    fn observe_voice_playing(&mut self, _playing: bool) {}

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

    /// The mouse wheel (or a gamepad shoulder button) moved: `y > 0` is away from the user.
    fn mouse_wheel_event(
        &mut self,
        _ctx: &mut Context,
        _x: f32,
        _y: f32,
        _player: &mut Player,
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

/// Builds a screen a game registered by name (see [`GameStateType::Custom`]).
pub type ScreenFactory = fn(&mut Context, &mut Player) -> GameResult<Box<dyn GameState>>;

static SCREENS: std::sync::LazyLock<
    std::sync::RwLock<std::collections::HashMap<String, ScreenFactory>>,
> = std::sync::LazyLock::new(Default::default);

/// Adds (or replaces) a named screen. Call before the game starts.
pub(crate) fn register_screen(name: impl Into<String>, factory: ScreenFactory) {
    SCREENS.write().unwrap().insert(name.into(), factory);
}

pub(crate) fn screen_factory(name: &str) -> Option<ScreenFactory> {
    SCREENS.read().unwrap().get(name).copied()
}

pub(crate) fn screen_names() -> Vec<String> {
    SCREENS.read().unwrap().keys().cloned().collect()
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
