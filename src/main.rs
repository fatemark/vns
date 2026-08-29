use ggez::event;
use ggez::GameResult;

mod asset_export;
mod audio_manager;
mod constants;
mod dialogue;
mod error_state;
mod game_config;
mod game_state;
mod helper;
mod homepage;
mod image_cache;
mod interaction;
mod interaction_menu;
mod interactions;
mod locations;
mod main_state;
mod mapdef;
mod message_script;
mod minigame;
mod minigamestate;
mod movie;
mod phone;
mod phone_apps;
mod player;
mod progress;
mod quests;
mod reward;
mod save_menu;
mod script_ir;
mod script_text;
mod seen_history;
mod settings;
mod stage_positions;
mod tilemapstate;
mod ui;
mod ui_draw;
mod world;

pub use crate::audio_manager::MusicType;
pub use crate::movie::{
    MovieAudioTrack, MovieDisplayType, MovieEndBehavior, MovieLayout, MovieOptions, MoviePlayer,
    MoviePlayerUpdate, MoviePlaying, MovieTransition, MovieViewport, PlaybackDirection,
};
use player::Player;

// The screen contract and the shared drawing helpers live in their own modules but stay part of
// the crate-root namespace, which is how every screen module refers to them.
pub(crate) use game_state::{GameState, GameStateType, UIChange};
pub(crate) use main_state::MainState;
pub(crate) use ui_draw::*;

pub fn main() -> GameResult {
    // When launched by double-click (Finder/Explorer) the CWD is not the game dir, and every
    // relative path (resources/, saves/, settings.json) would miss. If the executable's directory
    // contains resources/, make it the CWD so all relative paths keep working. In a macOS .app
    // the assets live in Contents/Resources (codesign forbids data next to the executable), so
    // that directory becomes the CWD instead.
    if let Ok(exe) = std::env::current_exe() {
        if let Some(exe_dir) = exe.parent() {
            if !std::path::Path::new("resources").is_dir() {
                if exe_dir.join("resources").is_dir() {
                    let _ = std::env::set_current_dir(exe_dir);
                } else if let Some(bundle_resources) = exe_dir
                    .parent()
                    .map(|contents| contents.join("Resources"))
                    .filter(|resources| resources.join("resources").is_dir())
                {
                    let _ = std::env::set_current_dir(bundle_resources);
                }
            }
        }
    }

    // Compile changed developer-authored JSON before any player defaults or UI state are built.
    // Invalid content is a startup error; a stale cache is never used as a fallback.
    game_config::initialize().map_err(|error| {
        ggez::GameError::CustomError(format!("game configuration failed:\n{}", error))
    })?;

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

    player.dev_mode = dev_mode; // Set the dev_mode flag

    player.phone_dev_mode = phone_dev_mode;

    if args.contains(&"--check-dialogue".to_string()) {
        let assets =
            dialogue::write_dialogue_asset_reports("resources/dialogues", "resources", &player)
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
            dialogue::AVAILABLE_CHARACTERS_REPORT,
            assets.available_characters
        );

        return match dialogue::validate_dialogue_scripts("resources/dialogues", &player) {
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

    // Packaging support: emit the exact file set a shipped build needs (scripts/PACKAGING.md).
    if let Some(position) = args.iter().position(|argument| argument == "--export-assets") {
        let output = args
            .get(position + 1)
            .filter(|value| !value.starts_with("--"))
            .cloned();
        return asset_export::run(output.as_deref(), &player)
            .map_err(ggez::GameError::CustomError);
    }

    let game = 1;
    if game == 1 {
        play(player, skip_gateways)
    } else {
        Ok(())
    }
}

pub fn play(player: Player, skip_gateways: bool) -> GameResult {
    let window = &game_config::get().presentation.window;
    let cb = ggez::ContextBuilder::new(&window.id, &window.author)
        .add_resource_path("./resources")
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
