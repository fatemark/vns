//! Moving between screens: constructing the next `GameState`, and carrying the movie playback and
//! music mix across the switch so a transition never drops audio or restarts a looping video.

use super::*;

impl MainState {
    pub(crate) fn begin_movie_music_mix(&mut self) {
        let movie_music = &game_config::get().presentation.music.movie;
        // The homepage mix only applies once the homepage is actually visible — the splash
        // sequence sits over it at startup and its movies duck music like any fullscreen movie.
        let target_music_volume =
            if self.splash.is_none() && self.current_state.traits().title_screen {
                movie_music.homepage_volume
            } else {
                match self
                    .movie_playing_state
                    .current_movie
                    .as_ref()
                    .map(MoviePlaying::layout)
                {
                    Some(MovieDisplayType::Fullscreen) => movie_music.fullscreen_volume,
                    Some(
                        MovieDisplayType::Right | MovieDisplayType::Left | MovieDisplayType::Phone,
                    )
                    | Some(MovieDisplayType::Custom { .. })
                    | None => movie_music.inline_volume,
                }
            };
        self.audio_manager
            .begin_movie_music_mix(target_music_volume);
    }

    pub(crate) fn start_embedded_movie_audio(
        &mut self,
        ctx: &mut Context,
        path: &str,
        looped: bool,
    ) {
        self.begin_movie_music_mix();

        if let Err(error) = self.audio_manager.stop_video_audio(ctx) {
            log::warn!("could not stop previous movie audio: {}", error);
        }
        self.pending_movie_audio = Some(PendingMovieAudio {
            path: path.to_string(),
            looped,
            requested_at: std::time::Instant::now(),
        });
        self.update_pending_movie_audio(ctx);
    }

    pub(crate) fn start_external_movie_audio(
        &mut self,
        ctx: &mut Context,
        track: &MovieAudioTrack,
    ) {
        self.begin_movie_music_mix();
        self.pending_movie_audio = None;
        if let Err(error) =
            self.audio_manager
                .play_external_video_audio(ctx, &track.path, track.looped)
        {
            log::warn!(
                "could not play external movie audio '{}': {}",
                track.path,
                error
            );
        }
    }

    pub(crate) fn update_pending_movie_audio(&mut self, ctx: &mut Context) {
        let Some(pending) = self.pending_movie_audio.take() else {
            return;
        };

        let status = self
            .movie_playing_state
            .movies
            .get_mut(&pending.path)
            .map(DecodedVideo::poll_embedded_audio);

        match status {
            Some(EmbeddedAudioStatus::Loading) => {
                self.pending_movie_audio = Some(pending);
            }
            Some(EmbeddedAudioStatus::Ready(audio)) => {
                if let Err(error) = self.audio_manager.play_video_audio(
                    ctx,
                    &pending.path,
                    audio,
                    pending.looped,
                    pending.requested_at.elapsed(),
                ) {
                    log::warn!(
                        "could not play embedded audio for video '{}': {}",
                        pending.path,
                        error
                    );
                }
            }
            None => {}
        }
    }

    pub(crate) fn start_home_page_movies(&mut self, ctx: &mut Context) -> GameResult {
        // A home page without configured videos has nothing to start.
        if self.movie_playing_state.home_page_screen_movies.is_empty() {
            return Ok(());
        }
        for path in &self.movie_playing_state.home_page_screen_movies {
            let video_decoder = create_video_decoder();
            self.movie_playing_state.movies.insert(
                path.clone(),
                start_decoding_video_threaded(path, video_decoder, false, None),
            );
        }

        let mut movie = MoviePlayer::new(
            self.movie_playing_state.home_page_screen_movies.clone(),
            MovieOptions {
                layout: MovieLayout::Right,
                end_behavior: MovieEndBehavior::Loop,
                ..MovieOptions::default()
            },
        )
        .map_err(ggez::GameError::CustomError)?;

        let embedded_audio = movie.embedded_audio_boundary(0);
        if !movie.start(&mut self.movie_playing_state.movies) {
            return Err(ggez::GameError::CustomError(
                "home page movie decoder was not initialized".to_string(),
            ));
        }

        self.movie_playing_state.current_movie = Some(movie);
        self.movie_playing_state.playing_movie = true;
        self.movie_playing_state.update_movie_after_reverse_flag = false;

        if let Some((path, looped)) = embedded_audio {
            self.start_embedded_movie_audio(ctx, &path, looped);
        }

        Ok(())
    }

    /// Replaces the screen that just failed with an error screen. Retry reopens that screen
    /// (a running dialogue resumes at the same line); Home returns to the title.
    pub(crate) fn show_runtime_error(&mut self, ctx: &mut Context, origin: &str, message: &str) {
        log::error!("{} failed: {}", origin, message);
        if self.last_runtime_error.as_deref() != Some(message) {
            crate::append_crash_log(&format!("error in {}: {}", origin, message));
            self.last_runtime_error = Some(message.to_string());
        }
        if let Some(snapshot) = self.current_state.dialogue_snapshot() {
            self.dialogue_resume = Some(snapshot);
        }
        let retry = self.current_state.resume_state().unwrap_or(
            if self.current_state.traits().title_screen {
                GameStateType::HomePageState
            } else {
                GameStateType::World
            },
        );
        if let Err(error) = self.audio_manager.stop_video_audio(ctx) {
            log::warn!("could not stop movie audio: {}", error);
        }
        if let Err(error) = self.audio_manager.stop_dialogue_audio(ctx) {
            log::warn!("could not stop dialogue audio: {}", error);
        }
        self.audio_manager.end_movie_music_mix();
        self.pending_movie_audio = None;
        self.movie_playing_state.current_movie = None;
        self.movie_playing_state.playing_movie = false;
        self.splash = None;
        self.outcome_reveal = None;
        self.pending_capture = None;
        self.pending_readback = None;
        self.settings_menu_open = false;
        self.inventory_menu_open = false;
        self.in_dialogue = false;
        self.current_state = Box::new(ErrorDisplayState::runtime_error(origin, message, retry));
        self.dirty = true;
    }

    /// Swaps in another playthrough's player, keeping this run's command-line switches.
    pub(crate) fn replace_player(&mut self, player: Player) {
        let (dev_mode, phone_dev_mode, dialogue_dev_mode) = (
            self.player.dev_mode,
            self.player.phone_dev_mode,
            self.player.dialogue_dev_mode,
        );
        self.player = player;
        self.player.dev_mode = dev_mode;
        self.player.phone_dev_mode = phone_dev_mode;
        self.player.dialogue_dev_mode = dialogue_dev_mode;
    }

    /// Makes a loaded save current and returns the screen it continues on.
    fn adopt_save(&mut self, save: player::GameSave) -> GameStateType {
        self.replace_player(save.player);
        self.dialogue_resume = save.cached_dialogue_state;
        self.dialogue_handoff = false;
        self.player.in_dialogue = self.dialogue_resume.is_some();
        if self.player.in_dialogue {
            GameStateType::Dialogue
        } else {
            GameStateType::World
        }
    }

    pub(crate) fn transition_state(
        &mut self,
        ctx: &mut Context,
        mut state_type: GameStateType,
    ) -> GameResult {
        if self.current_state.staging().is_some()
            && !matches!(
                &state_type,
                GameStateType::Dialogue | GameStateType::DialogueLaunch(_)
            )
        {
            if let Err(error) = self.audio_manager.stop_dialogue_audio(ctx) {
                log::warn!(
                    "failed to stop dialogue audio during state transition: {}",
                    error
                );
            }
        }
        // Resolve where the title screen and the load menu lead before anything else looks at
        // the target: a save file's contents decide whether we land in a dialogue or the world.
        let mut save_resolved = false;
        if let GameStateType::LoadSave(path) = &state_type {
            save_resolved = true;
            state_type = match player::read_save_file(path) {
                Some(save) => self.adopt_save(save),
                None => {
                    log::warn!("could not read save file {:?}", path);
                    self.save_menu_notice = Some(crate::ui_text::get("save_unreadable"));
                    GameStateType::SaveLoadMenu { save_mode: false }
                }
            };
        }
        if matches!(state_type, GameStateType::NewGame) {
            save_resolved = true;
            self.replace_player(player::new_game_player());
            self.dialogue_resume = None;
            self.dialogue_handoff = false;
            state_type = GameStateType::World;
        }
        // Leaving a title screen for anything but the save browser continues the newest save.
        if !save_resolved
            && self.current_state.traits().title_screen
            && !matches!(state_type, GameStateType::SaveLoadMenu { .. })
        {
            state_type = match player::continue_target() {
                player::ContinueTarget::NewGame => {
                    self.replace_player(player::new_game_player());
                    self.dialogue_resume = None;
                    state_type
                }
                player::ContinueTarget::Save(save) => self.adopt_save(*save),
                player::ContinueTarget::NewestUnreadable => {
                    self.save_menu_notice = Some(crate::ui_text::get("save_newest_unreadable"));
                    GameStateType::SaveLoadMenu { save_mode: false }
                }
            };
        }

        // Remember which gameplay screen opened the browser so Back can restore it. This must be
        // captured before current_state is replaced by SaveMenuState.
        if matches!(state_type, GameStateType::SaveLoadMenu { .. }) {
            self.save_menu_return_state = self
                .current_state
                .resume_state()
                .unwrap_or(GameStateType::HomePageState);
        }

        // Opening the save/load browser must not trigger the homepage "continue latest save"
        // shortcut or the post-dialogue time advance below.
        let opening_save_menu = matches!(state_type, GameStateType::SaveLoadMenu { .. });
        // A dialogue handing the reader to a minigame or a registered screen (`$minigame`,
        // `$screen`) is suspended, not finished: remember where to resume, and keep the clock.
        let dialogue_snapshot = self.current_state.dialogue_snapshot();
        let opening_handoff = dialogue_snapshot.is_some()
            && match &state_type {
                GameStateType::MiniGame { options, .. } => {
                    options.return_to == MiniGameReturnTarget::Dialogue
                }
                GameStateType::Custom(_) => true,
                _ => false,
            };
        if opening_handoff {
            self.dialogue_resume = dialogue_snapshot;
            self.dialogue_handoff = true;
        } else if self.dialogue_handoff
            && !matches!(
                &state_type,
                GameStateType::Dialogue
                    | GameStateType::SaveLoadMenu { .. }
                    | GameStateType::LoadSave(_)
            )
        {
            // The handed-off screen went somewhere other than back to its dialogue: that scene
            // is abandoned, and its snapshot must not resume a later, unrelated dialogue.
            self.dialogue_resume = None;
            self.dialogue_handoff = false;
        }
        if matches!(
            &state_type,
            GameStateType::Dialogue | GameStateType::LoadSave(_)
        ) {
            self.dialogue_handoff = false;
        }

        if let Err(error) = self.audio_manager.stop_video_audio(ctx) {
            log::warn!(
                "could not stop movie audio during state transition: {}",
                error
            );
        }
        self.audio_manager.end_movie_music_mix();
        self.pending_movie_audio = None;
        self.movie_playing_state.current_movie = None;
        self.movie_playing_state.playing_movie = false;
        self.movie_playing_state.movies.clear();
        self.movie_playing_state.cached_movies.clear();

        if self.current_state.staging().is_some()
            && !opening_save_menu
            && !opening_handoff
            && self.current_state.advances_clock_on_exit()
        {
            self.player.time += 1;
            // Past the last period of the day is the first period of the next day.
            if self.player.time >= game_config::get().tuning.time_period_count {
                self.player.time = 0;
                self.player.advance_day();
            }
        }

        // location changes are handled in the world state or dialogue state
        if game_config::is_overworld_screen(&self.player.building)
            && matches!(state_type, GameStateType::World)
        {
            state_type = GameStateType::Overworld;
        }

        if self
            .player
            .character_stats
            .characters
            .iter()
            .filter(|(_, character)| {
                character.phone_number
                    && !self
                        .phone_book_images
                        .values()
                        .flatten()
                        .any(|pbi| pbi.name.eq_ignore_ascii_case(&character.character))
            })
            .count()
            > 0
        {
            check_phone_book_images(
                &mut self.phone_book_images,
                &self.player.character_stats,
                ctx,
            );
        }

        let mut new_background_width = self.background_width;
        let mut new_background_height = self.background_height;
        let mut gateway_hover_images = Vec::new();
        // Update background and hover images when transitioning to World state
        if matches!(state_type, GameStateType::World) {
            let location = get_location(&self.player);
            gateway_hover_images = get_gateway_hover_images(
                &mut self.image_cache,
                ctx,
                &self.player.building,
                &location,
                if self
                    .player
                    .day_background_overrides
                    .contains(&self.player.building.to_string())
                {
                    &0
                } else {
                    &self.player.time
                },
            )?;

            let mut activated_characters = Vec::new();
            activated_characters_check(&location, &mut activated_characters);

            let bg_path = game_config::location_background(
                &self.player.building,
                &location.name,
                game_config::art_variant(
                    self.player.time,
                    &self.player.building,
                    &self.player.day_background_overrides,
                ),
            );

            // Required for room rendering. Missing assets must not panic — show diagnostics and
            // let the player retry or return home. Gateways are left in place even if incomplete.
            let new_background = match check_image_cache(&mut self.image_cache, ctx, &bg_path) {
                Ok(image) => image,
                Err(error) => {
                    log::warn!(
                        "location background failed to load ({} / {}): {} — {}",
                        self.player.building,
                        location.name,
                        bg_path,
                        error
                    );
                    self.background = bg_path.clone();
                    self.activated_characters = activated_characters;
                    self.current_state = Box::new(ErrorDisplayState::missing_location_background(
                        &bg_path,
                        &self.player.building,
                        &location.name,
                        self.player.time,
                        &error,
                    ));
                    self.in_dialogue = false;
                    self.simulating_new_location = false;
                    self.dirty = true;
                    return Ok(());
                }
            };

            // Update the MainState images
            self.background = bg_path;
            self.activated_characters = activated_characters;

            new_background_width = new_background.width() as f32;
            new_background_height = new_background.height() as f32;

            // check for auto initiator quest dialogue
            let quest_dialogue = check_active_quest(
                &self.player,
                &self.player.building,
                &self.player.location,
                &self.player.time,
            );
            if quest_dialogue.is_some()
                && quest_dialogue.as_ref().unwrap().initiator.clone() == "auto"
            {
                state_type = GameStateType::Dialogue;
            };
        }

        self.in_dialogue = matches!(
            &state_type,
            GameStateType::Dialogue | GameStateType::DialogueLaunch(_)
        );

        let requested_dialogue_launch = match &state_type {
            GameStateType::DialogueLaunch(launch) => Some(launch.clone()),
            _ => None,
        };
        let entering_home_page = matches!(&state_type, GameStateType::HomePageState);

        if matches!(&state_type, GameStateType::InteractionMenu { .. }) {
            // Character topics are a focused, dialogue-like modal. Do not leave a previously
            // opened phone or another world HUD panel invisibly intercepting its input.
            self.phone_state_config.in_phone = false;
            self.phone_state_config.in_app = None;
            self.settings_menu_open = false;
            self.inventory_menu_open = false;
        }

        // Create new state
        self.current_state = match state_type {
            GameStateType::Dialogue | GameStateType::DialogueLaunch(_) => {
                // Resume snapshots come from a continued or loaded save, backing out of the
                // save/load menu into the dialogue it was opened from, or a finished handoff.
                let resume = self.dialogue_resume.take();
                let dialogue_state = DialogueState::new_with_launch(
                    &mut self.player,
                    resume,
                    requested_dialogue_launch,
                )?;

                for path in
                    dialogue_state.asset_paths_ahead(12, &self.player.day_background_overrides)
                {
                    self.image_cache.request(&path);
                }
                let audio_paths = dialogue_state.audio_paths_ahead(12);
                self.audio_manager
                    .preload(ctx, audio_paths.iter().map(String::as_str));

                if let Some(movie_scenes) = &dialogue_state.movie_scenes {
                    // println!("Caching movie scenes: {:?}", movie_scenes.len());
                    self.movie_playing_state.cached_movies = movie_scenes.clone();
                    for movie_playing in &self.movie_playing_state.cached_movies {
                        for path in movie_playing.paths() {
                            if !self.movie_playing_state.movies.contains_key(path) {
                                let video_decoder = create_video_decoder();
                                // println!("Caching movie at path: {}", path);
                                self.movie_playing_state.movies.insert(
                                    path.clone(),
                                    start_decoding_video_threaded(
                                        path,
                                        video_decoder,
                                        movie_playing.uses_ping_pong(),
                                        movie_playing.max_duration_seconds(),
                                    ),
                                );
                            }
                        }
                    }
                }

                Box::new(dialogue_state)
            }
            GameStateType::World => Box::new(WorldState::new(
                ctx,
                &self.player,
                gateway_hover_images,
                (0.0, 0.0),
                new_background_width,
                new_background_height,
            )?),
            GameStateType::InteractionMenu { character } => {
                Box::new(InteractionMenuState::new(&self.player, character))
            }
            GameStateType::HomePageState => {
                // A stale dialogue snapshot must not leak into a later Dialogue transition.
                self.dialogue_resume = None;
                Box::new(HomePageState::new(ctx)?)
            }
            GameStateType::SaveLoadMenu { save_mode } => Box::new(save_menu::SaveMenuState::new(
                save_mode,
                self.dialogue_resume.clone(),
                self.captured_thumbnail.take(),
                self.save_menu_return_state.clone(),
                self.save_menu_notice.take(),
            )),
            GameStateType::LoadSave(_) | GameStateType::NewGame => {
                unreachable!("LoadSave and NewGame are resolved at the top of transition_state")
            }
            GameStateType::Overworld => {
                crate::overworld::create(ctx, &mut self.image_cache, &self.player)?
            }
            GameStateType::MiniGame { game, options } => {
                Box::new(MiniGameState::new(game, options)?)
            }
            GameStateType::Custom(name) => {
                let factory = crate::game_state::screen_factory(&name).ok_or_else(|| {
                    ggez::GameError::CustomError(format!(
                        "custom game state '{}' is not registered",
                        name
                    ))
                })?;
                factory(ctx, &mut self.player)?
            }
        };

        if entering_home_page {
            self.start_home_page_movies(ctx)?;
        }

        self.simulating_new_location = true;

        self.dirty = true;

        Ok(())
    }
}
