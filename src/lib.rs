//! The engine as a library. A game is a resources directory (`--game <dir>`, see
//! resources_example/) plus, optionally, a small Rust crate that adds what the content files
//! cannot express and then hands control to the engine:
//!
//! ```no_run
//! fn main() -> vns::ggez::GameResult {
//!     vns::Engine::new()
//!         // .minigame(my_minigame::REGISTRATION)
//!         // .overworld("hex_map", hex_map::create, hex_map::check_settings)
//!         // .screen("journal", journal::create)
//!         .run()
//! }
//! ```
//!
//! - [`Engine::minigame`]: a Rust minigame that game/minigames.json can configure.
//! - [`Engine::overworld`]: a new world_rules.json `overworld_mode`.
//! - [`Engine::screen`]: a named screen, opened by a dialogue's `$screen <name>` line or by any
//!   screen returning `GameStateType::Custom(name)` from [`GameState::next_state`]. Opened
//!   from a dialogue, it returns `GameStateType::Dialogue` to continue the scene.
//!
//! A registered screen can start a dialogue script directly with
//! `GameStateType::DialogueLaunch(DialogueLaunch::Script(path))`.

use ggez::event;
use ggez::GameResult;

pub use ggez;

mod asset_export;
mod audio_manager;
mod constants;
mod dialogue;
mod error_state;
mod game_config;
mod game_state;
mod helper;
mod homepage;
mod i18n;
mod image_cache;
mod interaction;
mod interaction_menu;
mod interactions;
mod locations;
mod logging;
mod main_state;
mod mapdef;
mod message_script;
mod minigame;
mod minigamestate;
mod movie;
mod overworld;
mod paths;
mod phone;
mod phone_apps;
mod pinmap;
mod player;
mod progress;
mod quests;
mod reward;
mod save_legacy;
mod save_menu;
mod script_ir;
mod script_text;
mod seen_history;
mod serde_pairs;
mod settings;
mod stage_positions;
mod tilemapstate;
mod ui;
mod ui_draw;
mod ui_text;
mod world;

pub use crate::audio_manager::MusicType;
pub use crate::movie::{
    MovieAudioTrack, MovieDisplayType, MovieEndBehavior, MovieLayout, MovieOptions, MoviePlayer,
    MoviePlayerUpdate, MoviePlaying, MovieTransition, MovieViewport, PlaybackDirection,
};
pub use crate::game_state::{GameState, GameStateType, ScreenFactory, ScreenTraits, UIChange};
pub use crate::image_cache::ImageCache;
pub use crate::interactions::DialogueLaunch;
pub use crate::minigame::{
    MiniGame, MiniGameAction, MiniGameContext, MiniGameId, MiniGameOutcome, MiniGameRegistration,
    MiniGameViewport,
};
pub use crate::minigamestate::{MiniGameOptions, MiniGameReturnTarget};
pub use crate::overworld::OverworldFactory;
pub use crate::player::Player;
pub use crate::ui_draw::{Shaders, Viewport};

// The shared drawing helpers live in their own module but stay part of the crate-root
// namespace, which is how every screen module refers to them.
pub(crate) use main_state::MainState;
pub(crate) use ui_draw::*;

/// The value after `flag` on the command line (`--game <dir>`), if present.
fn option_value(args: &[String], flag: &str) -> Option<String> {
    let position = args.iter().position(|argument| argument == flag)?;
    args.get(position + 1)
        .filter(|value| !value.starts_with("--"))
        .cloned()
}

// When launched by double-click (Finder/Explorer) the working directory is not the game's, so the
// default `resources/` would miss. If the executable's directory contains resources/, make it the
// working directory. In a macOS .app the assets live in Contents/Resources (codesign forbids data
// next to the executable), so that directory becomes the working directory instead.
fn locate_installed_game() {
    if std::env::var_os("VNS_GAME_ROOT").is_some() || std::path::Path::new("resources").is_dir() {
        return;
    }
    let Some(exe_dir) = std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(std::path::Path::to_path_buf))
    else {
        return;
    };
    if exe_dir.join("resources").is_dir() {
        let _ = std::env::set_current_dir(&exe_dir);
    } else if let Some(bundle_resources) = exe_dir
        .parent()
        .map(|contents| contents.join("Resources"))
        .filter(|resources| resources.join("resources").is_dir())
    {
        let _ = std::env::set_current_dir(bundle_resources);
    }
}

// crash.log stops growing past this size: the next entry starts a fresh file.
const CRASH_LOG_LIMIT: u64 = 1024 * 1024;

/// Appends a timestamped entry to crash.log in the user directory, the one place a player can
/// find (and send) what went wrong in a game launched without a terminal.
pub(crate) fn append_crash_log(entry: &str) {
    use std::io::Write;
    let path = paths::user_path("crash.log");
    let too_big = std::fs::metadata(&path).is_ok_and(|metadata| metadata.len() > CRASH_LOG_LIMIT);
    let file = std::fs::OpenOptions::new()
        .create(true)
        .write(true)
        .append(!too_big)
        .truncate(too_big)
        .open(&path);
    if let Ok(mut file) = file {
        let _ = writeln!(
            file,
            "==== {} (engine {})\n{}\n",
            chrono::Local::now().format("%Y-%m-%d %H:%M:%S"),
            env!("CARGO_PKG_VERSION"),
            entry
        );
    }
}

// Panics still abort the game, but leave a crash.log in the user directory for bug reports.
// Installed before anything else runs so configuration panics are captured too. The backtrace
// is forced: `Backtrace::capture` records nothing unless RUST_BACKTRACE is set, which a shipped
// game never has.
fn install_crash_hook() {
    let default_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        append_crash_log(&format!(
            "panic: {}\n{}",
            info,
            std::backtrace::Backtrace::force_capture()
        ));
        default_hook(info);
    }));
}

/// A game built on the engine: what it registers, then [`Engine::run`].
#[derive(Default)]
pub struct Engine {
    minigames: Vec<MiniGameRegistration>,
    overworlds: Vec<overworld::OverworldKind>,
    screens: Vec<(String, ScreenFactory)>,
}

impl Engine {
    pub fn new() -> Self {
        Self::default()
    }

    /// Adds a Rust minigame implementation (replacing a built-in one with the same name).
    pub fn minigame(mut self, registration: MiniGameRegistration) -> Self {
        self.minigames.push(registration);
        self
    }

    /// Adds an overworld kind that world_rules.json `overworld_mode` can name. `check_settings`
    /// receives `overworld_settings` at startup; an `Err` stops the game with that message.
    pub fn overworld(
        mut self,
        id: &str,
        create: OverworldFactory,
        check_settings: fn(&serde_json::Value) -> Result<(), String>,
    ) -> Self {
        self.overworlds.push(overworld::OverworldKind::with_settings_check(
            id,
            create,
            check_settings,
        ));
        self
    }

    /// Adds a named screen, opened by `$screen <name>` in a dialogue or by
    /// `GameStateType::Custom(name)`.
    pub fn screen(mut self, name: &str, factory: ScreenFactory) -> Self {
        self.screens.push((name.to_string(), factory));
        self
    }

    /// Parses the command line (`--game`, `--user-dir`, `--lint`, `--dev`, ...) and runs.
    pub fn run(self) -> GameResult {
        // Registration comes first: configuration validation checks minigame implementations
        // and the overworld mode against these registries.
        for registration in self.minigames {
            minigame::register(registration);
        }
        for kind in self.overworlds {
            overworld::register(kind);
        }
        for (name, factory) in self.screens {
            game_state::register_screen(name, factory);
        }
        run_command_line(std::env::args().collect())
    }
}

fn run_command_line(args: Vec<String>) -> GameResult {
    logging::init();
    if let Some(dir) = option_value(&args, "--user-dir") {
        paths::set_user_dir(dir);
    }
    match option_value(&args, "--game") {
        Some(dir) => {
            paths::set_game_root(dir);
        }
        None => locate_installed_game(),
    }
    install_crash_hook();

    // Compile changed developer-authored JSON before any player defaults or UI state are built.
    // Invalid content is a startup error; a stale cache is never used as a fallback.
    game_config::initialize().map_err(|error| {
        let message = format!("game configuration failed:\n{}", error);
        append_crash_log(&message);
        ggez::GameError::CustomError(message)
    })?;
    paths::migrate_legacy_user_data();

    let dev_mode = args.contains(&"--dev".to_string());
    let phone_dev_mode = args.contains(&"--phone".to_string());
    let dialogue_dev_mode = args.contains(&"--dialogue".to_string());
    let skip_gateways = args.contains(&"--skip".to_string());

    if args.contains(&"--dev-api".to_string()) {
        interaction::start_dev_api();
    }

    let mut player = player::read_player(None).player;
    player.dialogue_dev_mode = dialogue_dev_mode;

    player.dev_mode = dev_mode;

    player.phone_dev_mode = phone_dev_mode;

    // The offline tools check and export the game as written, whatever language is chosen.
    let offline_tool = [
        "--check-dialogue",
        "--lint",
        "--check",
        "lint",
        "--playthrough",
        "playthrough",
        "--export-assets",
    ]
    .iter()
    .any(|flag| args.iter().any(|argument| argument == flag));
    if offline_tool {
        i18n::use_original_scripts();
    }

    if args.contains(&"--check-dialogue".to_string()) {
        let assets =
            dialogue::write_dialogue_asset_reports(paths::game_path("dialogues"), paths::game_root(), &player)
                .map_err(|error| {
                    ggez::GameError::CustomError(format!(
                        "failed to write dialogue asset reports: {}",
                        error
                    ))
                })?;
        println!(
            "wrote {} ({} missing assets) and {} ({} characters)",
            dialogue::MISSING_DIALOGUE_ASSETS_REPORT,
            assets.missing_assets(),
            dialogue::available_characters_report().display(),
            assets.available_characters
        );

        return match dialogue::validate_dialogue_scripts(paths::game_path("dialogues"), &player) {
            Ok(_count) if assets.missing_assets() > 0 => {
                Err(ggez::GameError::CustomError(format!(
                    "dialogue asset validation failed: {} missing character images, {} missing scene images, and {} missing movies; see {}",
                    assets.missing_character_images,
                    assets.missing_scene_images,
                    assets.missing_movies,
                    dialogue::MISSING_DIALOGUE_ASSETS_REPORT
                )))
            }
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

    // Structural lint over every script. Missing presentation assets are reported as warnings;
    // --check-dialogue is the strict asset-readiness gate. (--check is an alias.)
    if args.contains(&"--lint".to_string())
        || args.contains(&"--check".to_string())
        || args.iter().any(|a| a == "lint")
    {
        let report = dialogue::lint_dialogue_scripts(paths::game_path("dialogues"), &player);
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
        let report = dialogue::headless_playthrough(paths::game_path("dialogues"), &player);
        for note in &report.notes {
            println!("note: {}", note);
        }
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

    // Packaging support: emit the exact file set a shipped build needs (scripts/PACKAGING.md).
    if let Some(position) = args.iter().position(|argument| argument == "--export-assets") {
        let output = args
            .get(position + 1)
            .filter(|value| !value.starts_with("--"))
            .cloned();
        return asset_export::run(output.as_deref(), &player)
            .map_err(ggez::GameError::CustomError);
    }

    // Every script must parse and every jump must resolve before play starts; otherwise a
    // typo only surfaces when a player reaches that scene. In --dev/--dialogue mode the problems
    // are reported but the game still starts: hot reload picks up the fix.
    let script_errors = dialogue::check_dialogue_structure(paths::game_path("dialogues"), &player);
    if !script_errors.is_empty() {
        let message = format!(
            "dialogue scripts failed to load ({} errors):\n{}",
            script_errors.len(),
            script_errors.join("\n")
        );
        if player.dev_mode || player.dialogue_dev_mode {
            log::error!("{}", message);
        } else {
            append_crash_log(&message);
            return Err(ggez::GameError::CustomError(message));
        }
    }

    play(player, skip_gateways)
}

fn play(player: Player, skip_gateways: bool) -> GameResult {
    let window = &game_config::get().presentation.window;
    let cb = ggez::ContextBuilder::new(&window.id, &window.author)
        .add_resource_path(paths::game_root())
        .window_setup(
            ggez::conf::WindowSetup::default()
                .title(&window.title)
                .samples(ggez::conf::NumSamples::Four)
                .icon(&window.icon),
        )
        .window_mode(
            ggez::conf::WindowMode::default()
                .dimensions(window.width, window.height)
                .resizable(true)
                .min_dimensions(window.min_width, window.min_height)
                .fullscreen_type(ggez::conf::FullscreenType::Windowed)
                .resize_on_scale_factor_change(true)
                .maximized(false),
        );

    let (mut ctx, event_loop) = cb.build()?;

    let state = MainState::new(&mut ctx, player, skip_gateways)?;
    event::run(ctx, event_loop, state)
}
