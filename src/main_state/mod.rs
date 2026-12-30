//! The application shell. `MainState` owns the player, the audio manager, the image cache and the
//! phone/menu overlays, and it drives whichever [`GameState`](crate::GameState) is on screen.
//!
//! - [`transitions`] — building the next screen and the movie/music hand-off between screens
//! - [`update`]      — the per-frame tick, including the dev-api input queue
//! - [`input`]       — keyboard and mouse routing (shell overlays first, then the active screen)
//! - [`draw`]        — the frame: active screen, then shared HUD, phone, menus and modals
//! - [`phone_ui`]    — the phone frame itself plus the messages and calling apps
//! - [`apps`]        — the quest and bank apps
//! - [`menus`]       — the inventory and preferences panels
//! - [`events`]      — the `ggez::EventHandler` impl, delegating into the modules above

mod apps;
mod draw;
mod events;
mod input;
mod menus;
mod phone_ui;
mod splash;
mod transitions;
mod update;

use ggez::event::{self, EventHandler, MouseButton};
use ggez::graphics::{self, Color, DrawParam, Drawable, FontData, Image};
use ggez::input::keyboard::{KeyCode, KeyInput};
use ggez::mint::Point2;
use ggez::{Context, GameResult};

use std::collections::HashMap;

use std::collections::VecDeque;

use rand::seq::SliceRandom;
use rand::thread_rng;

use crate::audio_manager::AudioManager;
use crate::audio_manager::MusicType;
use crate::constants::{background_height, background_width};
use crate::dialogue::{location_background_path, replace_text_placeholders, DialogueState};
use crate::error_state::ErrorDisplayState;
use crate::helper::format_number;
use crate::homepage::HomePageState;
use crate::image_cache::ImageCache;
use crate::interaction_menu::InteractionMenuState;
use crate::locations::{get_location, Location};
use crate::minigame::MiniGameId;
use crate::minigamestate::{MiniGameOptions, MiniGameReturnTarget, MiniGameState};
use crate::movie::{
    create_video_decoder, start_decoding_video_threaded, DecodedVideo, EmbeddedAudioStatus,
};
use crate::movie::{
    MovieAudioTrack, MovieDisplayType, MovieEndBehavior, MovieLayout, MovieOptions, MoviePlayer,
    MoviePlaying, MovieViewport,
};
use crate::phone::{
    get_phone_config, PhoneApp, PhoneLocation, PhoneStateConfig, PhysicalButtons, QuestHit,
    QuestTab,
};
use crate::phone_apps::messages::{
    choose_response, refresh_response_options, Message, PhoneMessagesState, RectDetect,
};
use crate::player::Player;
use crate::progress::AllCharacterStats;
use crate::quests::check_active_quest;
use crate::world::Character;
use crate::world::WorldState;

use crate::ui_draw::*;
use crate::{dialogue, game_config, interaction, player, reward, save_menu, settings, ui};
use crate::{GameState, GameStateType};

// The submodules are one struct's implementation split across files; re-export the types they
// define so `MainState`'s own fields and its sibling modules can name them.
pub(crate) use menus::{
    auto_delay_to_norm, norm_to_auto_delay, norm_to_text_scale, text_scale_to_norm,
    SettingsMenuItem,
};
pub(crate) use phone_ui::{check_phone_book_images, PhoneBookImage};
pub(crate) use splash::SplashPlayback;

pub(crate) fn embedded_movie_audio_for_video_boundary(
    movie: &MoviePlaying,
    movie_index: usize,
) -> Option<(String, bool)> {
    movie.embedded_audio_boundary(movie_index)
}

pub struct MoviePlayingState {
    pub playing_movie: bool,
    pub current_movie: Option<MoviePlaying>,
    pub movies: HashMap<String, DecodedVideo>,
    pub home_page_screen_movies: Vec<String>,
    pub cached_movies: Vec<MoviePlaying>,
    pub update_movie_after_reverse_flag: bool,
}

pub(crate) struct PendingMovieAudio {
    path: String,
    looped: bool,
    requested_at: std::time::Instant,
}

/// The phone's screen inside its frame: where app content goes, and the phone's scale.
#[derive(Clone, Copy, Debug)]
pub(crate) struct PhoneScreen {
    pub scale: f32,
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

/// Where a full-window phone app (quests, bank) lays itself out: the viewport offset, the
/// background-to-window scale, and the window width.
#[derive(Clone, Copy, Debug)]
pub(crate) struct AppArea {
    pub offset_x: f32,
    pub offset_y: f32,
    pub scale_x: f32,
    pub scale_y: f32,
    pub window_width: f32,
}

pub(crate) struct DraggingState {
    pub is_dragging: bool,
    pub y_offset: f32,
    pub app_button_click: Option<(usize, f32, f32)>,
}

pub(crate) struct MainState {
    shaders: Shaders,
    current_state: Box<dyn GameState>,
    player: Player,
    in_dialogue: bool,
    background: String,
    activated_characters: Vec<Character>,
    phone_book_images: HashMap<usize, Vec<PhoneBookImage>>,
    phone_book_hover: Option<String>,
    selected_phone_book_character: Option<String>,
    calling_active_page: usize,
    audio_manager: AudioManager,
    phone_message_notifications_alerts: VecDeque<(String, i16)>,
    phone_message_notifications_first_draw: VecDeque<bool>,
    pending_notifications: Vec<String>,
    phone_messages_state: PhoneMessagesState,
    phone_state_config: PhoneStateConfig,
    top_right_ui_hover: Option<usize>,
    time_click_cooldown: f32,
    image_cache: ImageCache,
    simulating_new_location: bool,
    saving_player_alpha: f32,
    offsets: (f32, f32),
    background_width: f32,
    background_height: f32,
    progress_tab: QuestTab,
    progress_selected_quest: Option<(String, i32)>,
    progress_hover: Option<QuestHit>,
    progress_hit_map: Vec<(graphics::Rect, QuestHit)>,
    movie_playing_state: MoviePlayingState,
    pending_movie_audio: Option<PendingMovieAudio>,
    // Active startup splash sequence; while set, the update/draw/input flow belongs to it.
    splash: Option<SplashPlayback>,
    dirty: bool,
    dragging_state: DraggingState,
    inventory_menu_open: bool,
    inventory_page: usize,
    settings_menu_open: bool,
    settings_menu_items: Vec<(graphics::Rect, SettingsMenuItem)>,
    master_volume_slider: ui::Slider,
    music_volume_slider: ui::Slider,
    voice_volume_slider: ui::Slider,
    sfx_volume_slider: ui::Slider,
    // Auto-advance delay (0.5..=6.0 s) and typewriter text speed (0..=120 cps, 0 = instant).
    auto_delay_slider: ui::Slider,
    text_speed_slider: ui::Slider,
    // Dialogue text size multiplier (settings::TEXT_SCALE_MIN..=MAX).
    text_scale_slider: ui::Slider,
    // A save that wants a screenshot: the next drawn frame is rendered offscreen, shrunk into a
    // PNG thumbnail, and then the request completes (write the file / open the save menu).
    pending_capture: Option<CaptureRequest>,
    // Offscreen frame waiting for its GPU commands to be submitted (which ggez does at end of
    // frame); the pixels are read back at the start of the NEXT draw.
    pending_readback: Option<(graphics::Image, CaptureRequest)>,
    captured_thumbnail: Option<Vec<u8>>,
    // Dialogue snapshot to resume when returning from the save/load menu, and to seed
    // GameStateType::Dialogue transitions that come from a loaded file.
    dialogue_resume: Option<dialogue::SavedDialogue>,
    // The current screen was opened by a dialogue's `$minigame`/`$screen` and should return to
    // it; `dialogue_resume` holds where.
    dialogue_handoff: bool,
    // State restored by Back when the save/load browser was opened as an overlay action.
    save_menu_return_state: GameStateType,
    // State-independent modal reward UI. The current state continues to render underneath it.
    outcome_reveal: Option<reward::OutcomeReveal>,
    // The last error shown by `show_runtime_error`, so a screen failing every frame is logged once.
    last_runtime_error: Option<String>,
    // A line the next save/load browser opens with (why it opened instead of loading).
    save_menu_notice: Option<String>,
    // A yes/no question over everything else (leaving for the title, loading over progress).
    confirm: Option<PendingConfirm>,
    // Translations the game ships (folder names), offered in the settings menu.
    languages: Vec<String>,
}

/// A question the shell asks before an action that throws away unsaved progress.
pub(crate) struct PendingConfirm {
    pub title: String,
    pub detail: String,
    pub confirm_label: String,
    // None for a notice with only an OK button.
    pub action: Option<GameStateType>,
}

pub(crate) enum CaptureRequest {
    // Write saves/quicksave.save immediately.
    QuickSave {
        dialogue: Option<dialogue::SavedDialogue>,
    },
    // Write the timestamped autosave slot immediately (phone save app path).
    AutoSave {
        dialogue: Option<dialogue::SavedDialogue>,
    },
    // Open the save menu with the captured thumbnail attached.
    OpenSaveMenu {
        dialogue: Option<dialogue::SavedDialogue>,
    },
    // Write a full-resolution PNG capture for --dev-api visual inspection.
    DevScreenshot {
        path: String,
    },
}

pub(crate) fn save_full_screenshot_png(
    mut pixels: Vec<u8>,
    width: u32,
    height: u32,
    format: graphics::ImageFormat,
    path: &str,
) -> Result<(), String> {
    use graphics::ImageFormat as F;
    let swap_bgra = matches!(format, F::Bgra8Unorm | F::Bgra8UnormSrgb);
    for px in pixels.chunks_exact_mut(4) {
        if swap_bgra {
            px.swap(0, 2);
        }
        px[3] = 255;
    }
    let full = image::RgbaImage::from_raw(width, height, pixels)
        .ok_or_else(|| "invalid pixel buffer length for screenshot".to_string())?;
    if let Some(parent) = std::path::Path::new(path).parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
    }
    full.save_with_format(path, image::ImageFormat::Png)
        .map_err(|e| e.to_string())
}

// Shrink a captured frame (raw surface-format bytes) to a 480-wide PNG for save slots.
pub(crate) fn make_thumbnail_png(
    mut pixels: Vec<u8>,
    width: u32,
    height: u32,
    format: graphics::ImageFormat,
) -> Option<Vec<u8>> {
    use graphics::ImageFormat as F;
    let swap_bgra = matches!(format, F::Bgra8Unorm | F::Bgra8UnormSrgb);
    for px in pixels.chunks_exact_mut(4) {
        if swap_bgra {
            px.swap(0, 2);
        }
        // Blending leaves the render target's alpha channel undefined; the thumbnail is a
        // screenshot, so it is always fully opaque.
        px[3] = 255;
    }
    let full = image::RgbaImage::from_raw(width, height, pixels)?;
    let thumb_w = 480u32;
    let thumb_h = (thumb_w as f32 * height as f32 / width.max(1) as f32)
        .round()
        .max(1.0) as u32;
    let thumb = image::imageops::resize(
        &full,
        thumb_w,
        thumb_h,
        image::imageops::FilterType::Triangle,
    );
    let mut png = Vec::new();
    let mut cursor = std::io::Cursor::new(&mut png);
    image::DynamicImage::ImageRgba8(thumb)
        .write_to(&mut cursor, image::ImageFormat::Png)
        .ok()?;
    Some(png)
}

pub(crate) fn activated_characters_check(
    location: &Location,
    activated_characters: &mut Vec<Character>,
) {
    // let mut activated_characters = Vec::new();
    if let Some(characters) = &location.characters {
        for character in characters {
            activated_characters.push(character.clone());
        }
    }
}

impl MainState {
    /// The dialogue a save made right now should embed: the one on screen, or the one a
    /// `$minigame`/`$screen` handoff will return to.
    pub(crate) fn save_snapshot(&self) -> Option<dialogue::SavedDialogue> {
        self.current_state.dialogue_snapshot().or_else(|| {
            self.dialogue_handoff
                .then(|| self.dialogue_resume.clone())
                .flatten()
        })
    }

    pub(crate) fn new(
        ctx: &mut Context,
        player: Player,
        _skip_gateways: bool,
    ) -> GameResult<MainState> {
        let home_page_videos_count = game_config::get().presentation.homepage.videos_count;

        let presentation = &game_config::get().presentation;
        for (name, path) in &presentation.fonts {
            ctx.gfx.add_font(name, FontData::from_path(ctx, path)?);
        }
        // Engine screens and the dialogue layouts name fonts the game may not ship; those names
        // become aliases of the fallback font instead of failing the first draw that uses them.
        let developer = settings::developer_config();
        let layout_fonts: Vec<String> = [
            &developer.drawn_dialogue.layout,
            &developer.custom_dialogue.layout,
        ]
        .into_iter()
        .chain(developer.theme_layouts.values())
        .flat_map(|layout| {
            [
                layout.name_font.clone(),
                layout.text_font.clone(),
                layout.thought_font.clone(),
            ]
        })
        .collect();
        for (name, path) in presentation.font_aliases(
            game_config::ENGINE_FONTS
                .iter()
                .copied()
                .chain(layout_fonts.iter().map(String::as_str)),
        ) {
            if !game_config::ENGINE_FONTS.contains(&name.as_str()) {
                log::warn!(
                    "developer_config.json names font '{}', which presentation.json does not declare; using '{}'",
                    name,
                    presentation.fallback_font()
                );
            }
            ctx.gfx.add_font(&name, FontData::from_path(ctx, &path)?);
        }

        let mut image_cache = ImageCache::new();
        image_cache.warm_all_location_thumbnails();

        let homepage = &game_config::get().presentation.homepage;
        for asset in [&homepage.button_image, &homepage.background]
            .into_iter()
            .flatten()
        {
            image_cache.pin(ctx, asset)?;
        }

        if game_config::get().world_rules.overworld_mode == "tilemap" {
            image_cache.pin(ctx, &game_config::get().presentation.assets.pinned_tile)?;
        }

        let in_dialogue = player.in_dialogue;

        // The tile-map overworld intentionally has no regular location directory. Keep a valid
        // placeholder for shared rendering until the first gameplay state is selected; the window
        // icon is the one image every game is guaranteed to ship.
        let (location, bg_path) = if game_config::is_overworld_screen(&player.building) {
            let placeholder = homepage
                .background
                .clone()
                .unwrap_or_else(|| game_config::get().presentation.window.icon.clone());
            (None, placeholder)
        } else {
            let location = get_location(&player);
            let bg_path = game_config::location_background(
                &player.building,
                &player.location,
                game_config::art_variant(
                    player.time,
                    &player.building,
                    &player.day_background_overrides,
                ),
            );
            (Some(location), bg_path)
        };

        let background = Image::from_path(ctx, &bg_path)?;

        let mut activated_characters = Vec::new();

        if let Some(characters) = location
            .as_ref()
            .and_then(|location| location.characters.as_ref())
        {
            for character in characters {
                // let character_path = if player.time < 3 || player.day_background_overrides.contains(&player.building.to_string()) {
                //     format!("/characters/{}/{}.webp",
                //         character.character_activation.character.to_lowercase(),
                //         character.character_activation.outfit.to_lowercase())
                //     } else {
                //     format!("/characters/{}/{}_night.webp",
                //         character.character_activation.character.to_lowercase(),
                //         character.character_activation.outfit.to_lowercase())
                //                     };

                activated_characters.push(character.clone());
            }
        }

        let background_width = background.width() as f32;
        let background_height = background.height() as f32;

        // calling
        let mut phone_book_images: HashMap<usize, Vec<PhoneBookImage>> = HashMap::new();

        let phonebook_columns = game_config::get().presentation.phonebook_grid[0];
        let total_phone_book =
            phonebook_columns * game_config::get().presentation.phonebook_grid[1];

        for (i, (name, _character)) in player
            .character_stats
            .characters
            .iter()
            .filter(|(_, character)| character.phone_number)
            .enumerate()
        {
            // Calculate row and column within the current page
            let row = (i % total_phone_book) / phonebook_columns;
            let col = (i % total_phone_book) % phonebook_columns;

            // Calculate page number
            let page = i / total_phone_book;

            let col_x = col as f32;
            let row_y = row as f32;

            let page_numbers = phone_book_images.get_mut(&page);
            if let Some(existing_page) = page_numbers {
                existing_page.push(PhoneBookImage {
                    name: name.clone(),
                    col_x,
                    row_y,
                });
            } else {
                phone_book_images.insert(
                    page,
                    vec![PhoneBookImage {
                        name: name.clone(),
                        col_x,
                        row_y,
                    }],
                );
            }
        }

        // The startup splash sequence, when one is configured. While it runs, the home-page
        // movies and music mix stay parked; finish_splash starts them.
        let splash = SplashPlayback::new(game_config::get().presentation.splash.screens.clone());

        let music_config = &game_config::get().presentation.music;
        let music_types: HashMap<MusicType, String> = music_config
            .tracks
            .iter()
            .filter_map(|(id, path)| MusicType::from_config_id(id).map(|kind| (kind, path.clone())))
            .collect();
        let default_music = MusicType::from_config_id(&music_config.default).ok_or_else(|| {
            ggez::GameError::CustomError(format!(
                "unknown default music '{}'",
                music_config.default
            ))
        })?;
        // With a splash sequence active, the default track must not start at boot — splash
        // movies carry their own audio. The homepage fades the music in when it appears.
        let mut audio_manager = AudioManager::new(
            ctx,
            music_types,
            default_music,
            &settings::settings(),
            &music_config.movie,
            &game_config::get().presentation.ambience,
            splash.is_none(),
        )?;
        if splash.is_none() {
            audio_manager.begin_movie_music_mix(music_config.movie.homepage_volume);
        }

        //  let gateway_hover_images = get_gateway_hover_images(&mut image_cache, ctx, &player.building, &location, if player.day_background_overrides.contains(&player.building.to_string()) { &0 } else { &time })?;

        let offsets = (0.0, 0.0);

        log::debug!("player exit lock initial: {}", player.exit_lock);

        let mut movies = HashMap::new();
        let mut home_page_screen_movies = Vec::new();

        // Home-page videos are optional: with a count of zero (or no configured directory) the
        // home page simply draws its static layers.
        let homepage_videos_path = game_config::get()
            .presentation
            .homepage
            .videos_path
            .as_deref();
        if let Some(homepage_videos_path) =
            homepage_videos_path.filter(|_| home_page_videos_count > 0)
        {
            let homepage_videos_path_entries = ctx.fs.read_dir(homepage_videos_path)?;
            let mut home_page_videos = Vec::new();

            // Only .webm files are home-page videos; anything else in the folder is ignored.
            for entry in homepage_videos_path_entries {
                if entry.extension().and_then(|extension| extension.to_str()) != Some("webm") {
                    continue;
                }
                if let Some(name) = entry.file_stem().and_then(|name| name.to_str()) {
                    home_page_videos.push(name.to_string());
                }
            }

            home_page_videos.shuffle(&mut thread_rng());
            home_page_videos.truncate(home_page_videos_count);

            for video_name in home_page_videos {
                let path = format!(
                    "{}/{}.webm",
                    homepage_videos_path.trim_end_matches('/'),
                    video_name
                );
                if splash.is_none() {
                    let video_decoder = create_video_decoder();
                    movies.insert(
                        path.clone(),
                        start_decoding_video_threaded(&path, video_decoder, false, None),
                    );
                }
                home_page_screen_movies.push(path);
            }
        }

        // With a splash sequence the home-page videos start when it ends (finish_splash calls
        // start_home_page_movies); decode the splash's own assets right away instead.
        let (current_movie, playing_movie, pending_movie_audio) = match &splash {
            Some(splash_run) => {
                for screen in splash_run.screens() {
                    match screen {
                        game_config::SplashScreenConfig::Movie { path, .. } => {
                            movies.entry(path.clone()).or_insert_with(|| {
                                start_decoding_video_threaded(
                                    path,
                                    create_video_decoder(),
                                    false,
                                    None,
                                )
                            });
                        }
                        game_config::SplashScreenConfig::Image { path, .. } => {
                            image_cache.request(path);
                        }
                    }
                }
                (None, false, None)
            }
            None if home_page_screen_movies.is_empty() => (None, false, None),
            None => {
                let movie_playing = MoviePlayer::new(
                    home_page_screen_movies.clone(),
                    MovieOptions {
                        layout: MovieLayout::Right,
                        end_behavior: MovieEndBehavior::Loop,
                        ..MovieOptions::default()
                    },
                )
                .map_err(ggez::GameError::CustomError)?;

                let pending_movie_audio =
                    movie_playing.paths().first().map(|path| PendingMovieAudio {
                        path: path.clone(),
                        looped: false,
                        requested_at: std::time::Instant::now(),
                    });
                (Some(movie_playing), true, pending_movie_audio)
            }
        };

        let phone_state_config = get_phone_config();

        let glow_shader = graphics::ShaderBuilder::new()
            .fragment_code(include_str!("../shaders/hover_glow.wgsl"))
            .build(&ctx.gfx)?;

        let blur_shader = graphics::ShaderBuilder::new()
            .fragment_code(include_str!("../shaders/blur.wgsl"))
            .build(&ctx.gfx)?;

        let grayscale_shader = graphics::ShaderBuilder::new()
            .fragment_code(include_str!("../shaders/grayscale.wgsl"))
            .build(&ctx.gfx)?;

        let tile_night_shader = graphics::ShaderBuilder::new()
            .fragment_code(include_str!("../shaders/tile_night.wgsl"))
            .build(&ctx.gfx)?;

        let erosion_shader = graphics::ShaderBuilder::new()
            .fragment_code(include_str!("../shaders/erosion.wgsl"))
            .build(&ctx.gfx)?;

        let glass_shader = graphics::ShaderBuilder::new()
            .fragment_code(include_str!("../shaders/glass.wgsl"))
            .build(&ctx.gfx)?;

        let win = ctx.gfx.window().inner_size();
        let blur_uniforms = BlurUniforms {
            blur_direction_x: 1.0,
            blur_direction_y: 0.0,
            resolution_x: win.width as f32,
            resolution_y: win.height as f32,
            blur_amount: 2.0,
        };

        let params = graphics::ShaderParamsBuilder::new(&blur_uniforms).build(ctx);

        let blur_uniforms_second = BlurUniforms {
            blur_direction_x: 0.0,
            blur_direction_y: 1.0,
            resolution_x: win.width as f32,
            resolution_y: win.height as f32,
            blur_amount: 2.0,
        };
        let shader_params_second_pass =
            graphics::ShaderParamsBuilder::new(&blur_uniforms_second).build(ctx);

        Ok(MainState {
            shaders: Shaders {
                glow_shader,
                blur_shader,
                grayscale_shader,
                tile_night_shader,
                erosion_shader,
                glass_shader,
                shader_params: params,
                shader_params_second_pass,
            },

            current_state: Box::new(HomePageState::new(ctx)?),
            // current_state: if player.in_dialogue {
            //     Box::new(DialogueState::new(ctx, player.clone(), dialogue_box.clone())?)
            //  } else {
            //     Box::new(WorldState::new(ctx, player.clone(), gateway_hover_images, offsets, background_width, background_height)?)
            //  },
            player,
            in_dialogue,
            background: bg_path,
            activated_characters,
            phone_book_images,
            selected_phone_book_character: None,
            phone_book_hover: None,
            calling_active_page: 0,
            audio_manager,
            phone_message_notifications_alerts: VecDeque::new(),
            phone_message_notifications_first_draw: VecDeque::new(),
            pending_notifications: Vec::new(),
            phone_messages_state: PhoneMessagesState {
                hovering_read_unread_message: None,
                messages_locations: Vec::new(),
                entered_messages_by_sender: None,
                entered_messages_by_sender_name: None,
                messages_images: None,
                optional_responses: None,
                optional_responses_detect: None,
                optional_response_hover: None,
            },
            phone_state_config,
            top_right_ui_hover: None,
            time_click_cooldown: 0.0,
            image_cache,
            simulating_new_location: true,
            saving_player_alpha: 0.0,
            offsets,
            background_width,
            background_height,
            progress_tab: QuestTab::Active,
            progress_selected_quest: None,
            progress_hover: None,
            progress_hit_map: Vec::new(),
            movie_playing_state: MoviePlayingState {
                playing_movie,
                current_movie,
                movies,
                home_page_screen_movies,
                cached_movies: Vec::new(),
                update_movie_after_reverse_flag: false,
            },
            pending_movie_audio,
            splash,
            dirty: true,
            inventory_menu_open: false,
            inventory_page: 0,
            settings_menu_open: false,
            settings_menu_items: Vec::new(),
            master_volume_slider: ui::Slider::new(
                ui::SliderOrientation::Horizontal,
                settings::settings().master_volume,
            ),
            music_volume_slider: ui::Slider::new(
                ui::SliderOrientation::Horizontal,
                settings::settings().music_volume,
            ),
            voice_volume_slider: ui::Slider::new(
                ui::SliderOrientation::Horizontal,
                settings::settings().voice_volume,
            ),
            sfx_volume_slider: ui::Slider::new(
                ui::SliderOrientation::Horizontal,
                settings::settings().sfx_volume,
            ),
            auto_delay_slider: ui::Slider::new(
                ui::SliderOrientation::Horizontal,
                auto_delay_to_norm(settings::settings().auto_advance_delay_seconds),
            ),
            text_speed_slider: ui::Slider::new(
                ui::SliderOrientation::Horizontal,
                settings::settings().text_speed / game_config::get().tuning.text_speed_max,
            ),
            text_scale_slider: ui::Slider::new(
                ui::SliderOrientation::Horizontal,
                text_scale_to_norm(settings::settings().text_scale),
            ),
            pending_capture: None,
            pending_readback: None,
            captured_thumbnail: None,
            dialogue_resume: None,
            dialogue_handoff: false,
            save_menu_return_state: GameStateType::HomePageState,
            outcome_reveal: None,
            last_runtime_error: None,
            save_menu_notice: None,
            confirm: None,
            languages: crate::i18n::available_languages(),
            dragging_state: DraggingState {
                is_dragging: false,
                y_offset: 0.0,
                app_button_click: None,
            },
        })
    }
}
