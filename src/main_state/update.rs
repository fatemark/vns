//! The per-frame tick: draining the image worker and the dev-api input queue, advancing movies,
//! the phone and modal reveals, and finally updating the active screen.

use super::*;

impl MainState {
    pub(crate) fn advance_outcome_reveal(&mut self) {
        let finished = self
            .outcome_reveal
            .as_mut()
            .map(reward::OutcomeReveal::advance)
            .unwrap_or(false);
        if finished {
            self.outcome_reveal = None;
        }
        self.dirty = true;
    }

    pub(crate) fn update_phone(&mut self, _ctx: &mut Context) -> GameResult {
        // if self.phone_state_config.in_app.is_some() && self.phone_state_config.in_app.as_deref() == Some("save") {
        //     self.phone_state_config.in_app = None;
        // }

        self.phone_state_config
            .phone_physical_buttons_state
            .phone_physical_back_button_clicked = false;
        self.phone_state_config
            .phone_physical_buttons_state
            .phone_physical_forward_button_clicked = false;

        Ok(())
    }

    pub(crate) fn check_phone_mouse(&mut self, _ctx: &mut Context, mouse_pos: &Point2<f32>) {
        if self.phone_state_config.in_phone {
            if !self.phone_state_config.home_app_hover_map.is_empty() {
                let mut hovered_button: Option<usize> = None;
                for (x, x_max, y, y_max, i) in &self.phone_state_config.home_app_hover_map {
                    if &mouse_pos.x >= x
                        && &mouse_pos.x <= x_max
                        && &mouse_pos.y >= y
                        && &mouse_pos.y <= y_max
                    {
                        hovered_button = Some(*i);
                        break;
                    }
                }
                if self.phone_state_config.phone_button_hover != hovered_button {
                    self.phone_state_config.phone_button_hover = hovered_button;
                    self.dirty = true;
                    return;
                }
            }

            if !self
                .phone_state_config
                .phone_physical_buttons_state
                .phone_physical_buttons_locations
                .is_empty()
            {
                let mut hovered_physical_button: Option<PhysicalButtons> = None;
                for (button, position) in &self
                    .phone_state_config
                    .phone_physical_buttons_state
                    .phone_physical_buttons_locations
                {
                    if mouse_pos.x >= position.x
                        && mouse_pos.x <= position.x + position.width
                        && mouse_pos.y >= position.y
                        && mouse_pos.y <= position.y + position.height
                    {
                        hovered_physical_button = Some(button.clone());
                        break;
                    }
                }

                if self
                    .phone_state_config
                    .phone_physical_buttons_state
                    .phone_physical_button_hover
                    != hovered_physical_button
                {
                    self.phone_state_config
                        .phone_physical_buttons_state
                        .phone_physical_button_hover = hovered_physical_button;
                    self.dirty = true;
                    return;
                };
            }

            if let Some(big_phone_pos) = &self.phone_state_config.phone.position {
                if mouse_pos.x >= big_phone_pos.x
                    && mouse_pos.x <= big_phone_pos.x + big_phone_pos.width
                    && mouse_pos.y >= big_phone_pos.y
                    && mouse_pos.y <= big_phone_pos.y + big_phone_pos.height
                {
                    if !self.phone_state_config.phone_hover {
                        self.dirty = true;
                        self.phone_state_config.phone_hover = true;
                    }
                } else if self.phone_state_config.phone_hover {
                    self.dirty = true;
                    self.phone_state_config.phone_hover = false;
                }
            }
        }

        if !self.phone_state_config.in_phone {
            if self.phone_state_config.phone_button_hover.is_some() {
                self.phone_state_config.phone_button_hover = None;
                self.dirty = true;
            }

            if let Some(pos) = &self.phone_state_config.phone.small_phone_position {
                if mouse_pos.x >= pos.x
                    && mouse_pos.x <= pos.x + pos.width
                    && mouse_pos.y >= pos.y
                    && mouse_pos.y <= pos.y + pos.height
                {
                    if !self.phone_state_config.small_phone_hover {
                        self.dirty = true;
                        self.phone_state_config.small_phone_hover = true;
                    }
                } else if self.phone_state_config.small_phone_hover {
                    self.dirty = true;
                    self.phone_state_config.small_phone_hover = false;
                }
            }
        } else if self.phone_state_config.small_phone_hover {
            self.dirty = true;
            self.phone_state_config.small_phone_hover = false;
        }
    }

    // One simulation frame. Called by the `EventHandler::update` impl.
    pub(crate) fn update_frame(&mut self, ctx: &mut Context) -> GameResult {
        // These must run every frame — including while a movie is playing, which early-returns
        // below: the image worker drain/eviction, and dev-api clicks (the homepage plays looping
        // videos, so the API would otherwise be dead exactly where it's most useful).
        if self.image_cache.update(ctx) {
            self.dirty = true;
        }
        self.audio_manager
            .update(ctx, ctx.time.delta().as_secs_f32());
        self.current_state
            .observe_voice_playing(self.audio_manager.voice_playing());
        let staging = self.current_state.staging();
        if let Err(error) = self
            .audio_manager
            .set_dialogue_active(ctx, staging.is_some())
        {
            log::warn!("could not update dialogue music policy: {}", error);
        }
        if let Some(staging) = &staging {
            if let Err(error) = self
                .audio_manager
                .sync_dialogue_music(ctx, staging.music.clone())
            {
                log::warn!("could not synchronize dialogue music: {}", error);
            }
        }
        // Screens opt into automatic background music (the homepage and overworld maps do);
        // location screens stay quiet unless a dialogue explicitly requests a cue. During the
        // startup splash the hidden homepage underneath must not start the music early.
        let automatic_music_enabled =
            self.splash.is_none() && self.current_state.traits().automatic_music;
        if let Err(error) = self
            .audio_manager
            .set_automatic_music_enabled(ctx, automatic_music_enabled)
        {
            log::warn!("could not update automatic music policy: {}", error);
        }
        let (
            presented_building,
            presented_location,
            presented_time,
            ambience_enabled,
            manual_ambience_sound,
        ) = if let Some(staging) = staging {
            (
                staging.building,
                staging.location,
                staging.time.unwrap_or(self.player.time),
                staging.ambience_enabled,
                staging.ambience_sound_override,
            )
        } else if self.current_state.traits().location_ambience {
            // Rooms mutate the shared player as gateways are used, so resolving from these live
            // values makes ambience follow every building/location/time change.
            (
                Some(self.player.building.clone()),
                Some(self.player.location.clone()),
                self.player.time,
                true,
                None,
            )
        } else {
            (None, None, self.player.time, true, None)
        };
        let ambience_building = ambience_enabled
            .then_some(presented_building.as_deref())
            .flatten();
        let ambience_location = ambience_enabled
            .then_some(presented_location.as_deref())
            .flatten();
        let manual_ambience_sound = ambience_enabled
            .then_some(manual_ambience_sound.as_deref())
            .flatten();
        if let Err(error) = self.audio_manager.set_location_ambience(
            ctx,
            ambience_building,
            ambience_location,
            presented_time,
            manual_ambience_sound,
        ) {
            log::warn!("could not change location ambience: {}", error);
        }
        self.update_pending_movie_audio(ctx);

        for id in interaction::take_dev_clicks() {
            if let Some((cx, cy)) = interaction::click_target(&id) {
                log::info!("dev api: clicking '{}' at ({:.0}, {:.0})", id, cx, cy);
                self.mouse_button_down_event(ctx, event::MouseButton::Left, cx, cy)?;
                self.mouse_button_up_event(ctx, event::MouseButton::Left, cx, cy)?;
                self.dirty = true;
            } else {
                log::warn!("dev api: unknown button id '{}'", id);
            }
        }
        for (from, to) in interaction::take_dev_drags() {
            match (
                interaction::click_target(&from),
                interaction::click_target(&to),
            ) {
                (Some((fx, fy)), Some((tx, ty))) => {
                    log::info!(
                        "dev api: dragging '{}' ({:.0}, {:.0}) -> '{}' ({:.0}, {:.0})",
                        from,
                        fx,
                        fy,
                        to,
                        tx,
                        ty
                    );
                    self.mouse_button_down_event(ctx, event::MouseButton::Left, fx, fy)?;
                    self.mouse_button_up_event(ctx, event::MouseButton::Left, tx, ty)?;
                    self.dirty = true;
                }
                (from_target, _) => {
                    let missing = if from_target.is_none() { &from } else { &to };
                    log::warn!("dev api: unknown button id '{}'", missing);
                }
            }
        }
        for id in interaction::take_dev_hovers() {
            if let Some((cx, cy)) = interaction::click_target(&id) {
                log::info!("dev api: hovering '{}' at ({:.0}, {:.0})", id, cx, cy);
                self.mouse_motion_event(ctx, cx, cy, 0.0, 0.0)?;
                interaction::update_hover(cx, cy);
                self.dirty = true;
            } else {
                log::warn!("dev api: unknown button id '{}'", id);
            }
        }
        if let Some(path) = interaction::take_dev_screenshots().into_iter().last() {
            log::info!("dev api: capturing screenshot to '{}'", path);
            self.pending_capture = Some(CaptureRequest::DevScreenshot { path });
            self.dirty = true;
        }
        for text in interaction::take_dev_text() {
            log::info!("dev api: typing '{}'", text);
            for character in text.chars() {
                self.text_input_event(ctx, character)?;
            }
            self.dirty = true;
        }
        for key in interaction::take_dev_keys() {
            let keycode = match key.as_str() {
                "enter" | "return" => Some(KeyCode::Return),
                "escape" | "esc" => Some(KeyCode::Escape),
                "space" => Some(KeyCode::Space),
                "backspace" => Some(KeyCode::Back),
                "f5" => Some(KeyCode::F5),
                "f8" => Some(KeyCode::F8),
                "f9" => Some(KeyCode::F9),
                "tab" => Some(KeyCode::Tab),
                "b" => Some(KeyCode::B),
                "c" => Some(KeyCode::C),
                "o" => Some(KeyCode::O),
                "n" => Some(KeyCode::N),
                "l" => Some(KeyCode::L),
                "up" => Some(KeyCode::Up),
                "down" => Some(KeyCode::Down),
                "left" => Some(KeyCode::Left),
                "right" => Some(KeyCode::Right),
                "1" => Some(KeyCode::Key1),
                "2" => Some(KeyCode::Key2),
                "3" => Some(KeyCode::Key3),
                other => {
                    log::warn!("dev api: unknown key '{}'", other);
                    None
                }
            };
            if let Some(keycode) = keycode {
                log::info!("dev api: pressing '{}'", key);
                let input = KeyInput {
                    scancode: 0,
                    keycode: Some(keycode),
                    mods: ggez::input::keyboard::KeyMods::empty(),
                };
                self.key_down_event(ctx, input, false)?;
                self.key_up_event(ctx, input)?;
                self.dirty = true;
            }
        }

        // The startup splash owns the rest of the tick: only the shared services above (image
        // worker, audio manager, pending movie audio, dev-api queues) run while it is active.
        if self.splash.is_some() {
            return self.update_splash_frame(ctx);
        }

        if self.player.dev_mode {
            log::trace!("🕹️ Updating dev mode");
        }

        // Save/load requests raised by the dialogue screen's buttons. Saves go through the
        // capture pipeline so the save file carries a screenshot of the moment.
        if let Some(request) = self.current_state.take_save_request() {
            match request {
                dialogue::DialogueMenuRequest::QuickSave(saved) => {
                    self.pending_capture = Some(CaptureRequest::QuickSave {
                        dialogue: Some(saved),
                    });
                }
                dialogue::DialogueMenuRequest::OpenSaveMenu(saved) => {
                    self.pending_capture = Some(CaptureRequest::OpenSaveMenu {
                        dialogue: Some(saved),
                    });
                }
                dialogue::DialogueMenuRequest::OpenLoadMenu(saved) => {
                    // Remember where to come back to when the player backs out of the menu.
                    self.dialogue_resume = Some(saved);
                    self.transition_state(ctx, GameStateType::SaveLoadMenu { save_mode: false })?;
                }
                dialogue::DialogueMenuRequest::QuickLoad => self.ask_quick_load(ctx)?,
                dialogue::DialogueMenuRequest::ReturnToTitle => self.ask_return_to_title(),
            }
            self.dirty = true;
        }
        // A pending capture needs a rendered frame to grab, and a pending readback needs one
        // more frame to collect the pixels.
        if self.pending_capture.is_some() || self.pending_readback.is_some() {
            self.dirty = true;
        }

        if self.current_state.traits().navigation {
            let _ = self.update_phone(ctx);
        }

        // Check for state transition
        if let Some(next_state) = self.current_state.next_state() {
            let outcome_reveal = self.current_state.take_outcome_reveal();
            self.transition_state(ctx, next_state)?;
            if outcome_reveal.is_some() {
                self.outcome_reveal = outcome_reveal;
                self.dirty = true;
            }
        }

        if let Some(reveal) = &mut self.outcome_reveal {
            if reveal.update(ctx.time.delta().as_secs_f32()) {
                self.dirty = true;
            }
        }

        // Check for UI change requests
        if let Some(ui_change) = self.current_state.request_ui_change() {
            if ui_change.dirty {
                self.dirty = true;
            }

            if ui_change.display_message.is_some() {
                self.phone_state_config.message = Some((
                    ui_change.display_message.unwrap(),
                    2000.0,
                    1.0 / 2000.0,
                    2000.0,
                ));
            }

            if let Some(new_music) = &ui_change.music_change {
                let result = if self.current_state.staging().is_some() {
                    self.audio_manager
                        .set_dialogue_music(ctx, new_music.clone())
                } else {
                    self.audio_manager.set_music(ctx, new_music.clone())
                };
                if let Err(error) = result {
                    log::warn!("could not change music to {:?}: {}", new_music, error);
                }
            }
            for command in ui_change.audio_commands {
                if let Err(error) = self.audio_manager.process_command(ctx, command) {
                    log::warn!("audio command failed: {}", error);
                }
            }
            if ui_change.dirty {
                for path in self.current_state.prefetch_images(&self.player) {
                    self.image_cache.request(&path);
                }
                let paths = self.current_state.prefetch_audio();
                self.audio_manager
                    .preload(ctx, paths.iter().map(String::as_str));
            }

            if let Some(offsets) = ui_change.offsets {
                self.offsets = offsets;
            }

            if let Some(sleep_time) = ui_change.sleep_time {
                if sleep_time {
                    self.player.time = 0;
                    self.player.advance_day();
                    self.transition_state(ctx, GameStateType::World)?;
                }
            }

            if let Some(updated_location_building) = ui_change.updated_location_building {
                let bg_path = location_background_path(
                    &updated_location_building.0,
                    &updated_location_building.1,
                    updated_location_building.2,
                    &self.player.day_background_overrides,
                );

                match check_image_cache(&mut self.image_cache, ctx, &bg_path) {
                    Ok(_) => {
                        self.background = bg_path;
                        self.player.time = updated_location_building.2;
                    }
                    Err(error) => {
                        log::warn!(
                            "location background failed during UI location update: {} — {}",
                            bg_path,
                            error
                        );
                        self.background = bg_path.clone();
                        self.player.time = updated_location_building.2;
                        self.player.location = updated_location_building.0.clone();
                        self.player.building = updated_location_building.1.clone();
                        self.current_state =
                            Box::new(ErrorDisplayState::missing_location_background(
                                &bg_path,
                                &updated_location_building.1,
                                &updated_location_building.0,
                                updated_location_building.2,
                                &error,
                            ));
                        self.in_dialogue = false;
                        self.dirty = true;
                        // Skip remaining UIChange side effects for this poll; the error screen owns the frame.
                        return Ok(());
                    }
                }
            }

            // if let Some(movie_scenes) = ui_change.movie_scenes_to_cache {
            //     println!("Caching movie scenes: {:?}", movie_scenes.len());
            //     self.movie_playing_state.cached_movies = movie_scenes;
            //     for movie_playing in &self.movie_playing_state.cached_movies {
            //         for path in &movie_playing.movie_paths {
            //             if !self.movie_playing_state.movies.contains_key(path) {
            //                 let video_decoder = create_video_decoder();
            //                 println!("Caching movie at path: {}", path);
            //                 self.movie_playing_state.movies.insert(path.clone(), start_decoding_video_threaded(path, video_decoder, movie_playing.double_loop_movie));
            //             }
            //         }
            //     }

            // }

            if let Some(movie_index) = ui_change.play_movie_from_cache {
                // println!("Playing movie from cache at index: {}", movie_index);
                if movie_index < self.movie_playing_state.cached_movies.len() {
                    // println!("Movie found in cache, starting playback.");
                    let mut playing_same_movie = false;
                    if let Some(current_movie) = &self.movie_playing_state.current_movie {
                        let old_path = current_movie.current_path().to_string();
                        let requested_movie = &self.movie_playing_state.cached_movies[movie_index];
                        if old_path == requested_movie.current_path()
                            && current_movie.audio() == requested_movie.audio()
                        {
                            playing_same_movie = true;
                        } else if let Some(old_video) =
                            self.movie_playing_state.movies.get_mut(&old_path)
                        {
                            old_video.restart();
                        }
                    }

                    let mut requested = self.movie_playing_state.cached_movies[movie_index].clone();
                    requested.restart();
                    self.movie_playing_state.current_movie = Some(requested);
                    self.movie_playing_state.playing_movie = true;
                    let mut embedded_movie_audio_start = None;
                    let mut external_movie_audio_start = None;

                    // Ensure playback clock is reset before first update_frame()
                    if let Some(current) = &self.movie_playing_state.current_movie {
                        if let Some(first_path) = current.path(0) {
                            if let Some(track) = current.audio() {
                                external_movie_audio_start = Some(track.clone());
                            } else {
                                embedded_movie_audio_start =
                                    embedded_movie_audio_for_video_boundary(current, 0);
                            }
                            if let Some(video) = self.movie_playing_state.movies.get_mut(first_path)
                            {
                                // println!(
                                //     "🎬 Starting movie playback for: {} with double_loop_movie: {}",
                                //     first_path, current.double_loop_movie
                                // );

                                if playing_same_movie && video.is_currently_reversing {
                                    // if the playing video loops and is reversing but the current movie does not loop, stop looping after reverse ends
                                    self.movie_playing_state.update_movie_after_reverse_flag = true;
                                } else {
                                    video.configure(current.options());
                                }

                                if !playing_same_movie {
                                    video.configure(current.options());
                                    video.play(current.direction());
                                }
                            }
                        }
                    }
                    if playing_same_movie {
                        if let Some((_, looped)) = embedded_movie_audio_start {
                            // A ping-pong movie can be told to stop looping while its reverse leg
                            // completes. Audio remains forward-only but must stop repeating too.
                            if let Err(error) =
                                self.audio_manager.set_video_audio_looped(ctx, looped)
                            {
                                log::warn!("could not update movie audio looping: {}", error);
                            }
                            if let Some(pending) = &mut self.pending_movie_audio {
                                pending.looped = looped;
                            }
                        }
                    } else if let Some(track) = external_movie_audio_start {
                        self.start_external_movie_audio(ctx, &track);
                    } else if let Some((path, looped)) = embedded_movie_audio_start {
                        self.start_embedded_movie_audio(ctx, &path, looped);
                    }
                }
            }

            if ui_change.stop_playing_movie {
                self.movie_playing_state.playing_movie = false;
                self.pending_movie_audio = None;
                self.audio_manager.end_movie_music_mix();
                if let Err(error) = self.audio_manager.stop_video_audio(ctx) {
                    log::warn!("could not stop movie audio: {}", error);
                }
                if let Some(current) = &mut self.movie_playing_state.current_movie {
                    current.stop(&mut self.movie_playing_state.movies);
                }
                self.movie_playing_state.current_movie = None;
            }

            if let Some(pos) = ui_change.new_character_position {
                self.activated_characters.iter_mut().for_each(|character| {
                    character.position = pos.clone();
                });
            }
        }

        if let Some((_, fade_duration, _, time_before_fade)) = &mut self.phone_state_config.message
        {
            if *time_before_fade > 0.0 {
                *time_before_fade -= ctx.time.delta().as_millis() as f32;
                log::trace!(
                    "⏳ Phone message time before fade: {} ms",
                    *time_before_fade
                );
            } else if *fade_duration <= 0.0 {
                self.phone_state_config.message = None;
            } else {
                self.dirty = true;
            }
        }

        if !self.movie_playing_state.cached_movies.is_empty() {
            // Load cached movies if not already loaded
            for movie_playing in &self.movie_playing_state.cached_movies {
                for movie_path in movie_playing.paths() {
                    if let Some(movie) = self.movie_playing_state.movies.get_mut(movie_path) {
                        movie.update_texture_cache(ctx);
                    }
                }
            }
        }

        if self.movie_playing_state.playing_movie {
            self.current_state.update(ctx, &mut self.player)?;
            let movie_update = self
                .movie_playing_state
                .current_movie
                .as_mut()
                .map(|movie| movie.update(ctx, &mut self.movie_playing_state.movies));

            if movie_update.as_ref().is_some_and(|update| update.dirty) {
                self.dirty = true;
            }
            if let Some((path, looped)) = movie_update
                .as_ref()
                .and_then(|update| update.embedded_audio_boundary.clone())
            {
                self.start_embedded_movie_audio(ctx, &path, looped);
            }

            if movie_update.is_some_and(|update| update.finished) {
                self.movie_playing_state.playing_movie = false;
                self.pending_movie_audio = None;
                self.audio_manager.end_movie_music_mix();
                if let Err(error) = self.audio_manager.stop_video_audio(ctx) {
                    log::warn!("could not stop movie audio: {}", error);
                }
            }

            return Ok(());
        }

        // Update cooldown timer
        if self.time_click_cooldown > 0.0 {
            self.time_click_cooldown -= ctx.time.delta().as_secs_f32();
        }

        if !self.phone_state_config.in_phone || self.phone_state_config.in_app.is_none() {
            self.phone_messages_state.entered_messages_by_sender = None;
            self.phone_messages_state.entered_messages_by_sender_name = None;
            self.calling_active_page = 0;
            self.progress_tab = QuestTab::Active;
            self.progress_selected_quest = None;
            self.progress_hover = None;
            self.progress_hit_map.clear();
        }

        if !self.phone_state_config.in_phone && !self.in_dialogue {
            // Check for new messages and add them to pending notifications
            if !self.player.phone_state.messages.messages.is_empty() {
                let mut senders_to_notify = Vec::new();

                // First pass: collect senders that need notifications
                for (sender, messages_by_sender) in &self.player.phone_state.messages.messages {
                    if !messages_by_sender.notified_last_message {
                        senders_to_notify.push(sender.clone());
                    }
                }

                // Second pass: update the notified status and add to pending
                for sender in senders_to_notify {
                    self.pending_notifications.push(sender.clone());
                    if let Some(messages_by_sender) =
                        self.player.phone_state.messages.messages.get_mut(&sender)
                    {
                        messages_by_sender.notified_last_message = true;
                    }
                }
            }

            // Update notification timers
            if let Some((_, remaining_time)) = self.phone_message_notifications_alerts.front_mut() {
                if !self.phone_message_notifications_first_draw[0] {
                    *remaining_time =
                        remaining_time.saturating_sub(ctx.time.delta().as_millis() as i16);
                    self.dirty = true;
                    if *remaining_time <= 0 {
                        self.phone_message_notifications_alerts.pop_front();
                        self.phone_message_notifications_first_draw.pop_front();
                    }
                } else {
                    self.phone_message_notifications_first_draw[0] = false;
                }
            }

            // If there's no active notification and we have pending ones, show the next one
            if self.phone_message_notifications_alerts.is_empty()
                && !self.pending_notifications.is_empty()
            {
                let next_sender = self.pending_notifications.remove(0);
                self.phone_message_notifications_alerts
                    .push_back((next_sender, 5000));
                self.phone_message_notifications_first_draw.push_back(true);
            }
        }

        // set in_phone to true if phone_dev_mode is true
        if self.player.phone_dev_mode {
            self.phone_state_config.in_phone = true;
        }

        // simulate new location to cache images for new location
        if self.simulating_new_location && !game_config::is_overworld_screen(&self.player.building)
        {
            let mut simul_player = self.player.clone();
            let pre_location = get_location(&simul_player);

            // Warm overworld map thumbnail if configured (e.g. "Set Sail" sea chart preview card).
            if let Some(overworld_bg) = game_config::get()
                .world_rules
                .overworld_settings
                .get("background")
                .and_then(|v| v.as_str())
            {
                self.image_cache.request_thumbnail(overworld_bg);
            }

            if let Some(exit_loc) = pre_location.exit_location.clone() {
                let exit_bldg = pre_location
                    .exit_building
                    .clone()
                    .unwrap_or_else(|| self.player.building.clone());
                if !game_config::is_overworld_screen(&exit_bldg) {
                    let exit_bg = dialogue::location_background_path(
                        &exit_loc,
                        &exit_bldg,
                        self.player.time,
                        &self.player.day_background_overrides,
                    );
                    self.image_cache.request_thumbnail(&exit_bg);
                    self.image_cache.request(&exit_bg);

                    simul_player.location = exit_loc;
                    simul_player.building = exit_bldg;
                    let location = get_location(&simul_player);
                    queue_gateway_hover_images(
                        &mut self.image_cache,
                        &simul_player.building,
                        &location,
                        if simul_player
                            .day_background_overrides
                            .contains(&simul_player.building.to_string())
                        {
                            &0
                        } else {
                            &simul_player.time
                        },
                    )?;
                }
            }

            if let Some(gateways) = pre_location.gateways {
                for gateway in &gateways {
                    let is_sleep = gateway.leading_to_location == "sleep"
                        && !gateway.leads_to_another_building(&self.player.building);
                    if is_sleep {
                        let night_path = format!(
                            "/locations/{}/{}/night.webp",
                            self.player.building, self.player.location
                        );
                        if crate::paths::game_path(&night_path).is_file() {
                            self.image_cache.request_thumbnail(&night_path);
                        }
                        continue;
                    }
                    let dest_bldg = gateway
                        .destination_building(&self.player.building)
                        .to_string();
                    if game_config::is_overworld_screen(&dest_bldg) {
                        continue;
                    }
                    let neighbor_bg = dialogue::location_background_path(
                        &gateway.leading_to_location,
                        &dest_bldg,
                        self.player.time,
                        &self.player.day_background_overrides,
                    );
                    // High-priority thumbnail for the Locations drawer + async full-res background
                    // so both opening the preview menu and walking into the neighbor room are instant.
                    self.image_cache.request_thumbnail(&neighbor_bg);
                    self.image_cache.request(&neighbor_bg);

                    simul_player.location = gateway.leading_to_location.clone();
                    simul_player.building = dest_bldg;
                    let location = get_location(&simul_player);
                    queue_gateway_hover_images(
                        &mut self.image_cache,
                        &simul_player.building,
                        &location,
                        if simul_player
                            .day_background_overrides
                            .contains(&simul_player.building.to_string())
                        {
                            &0
                        } else {
                            &simul_player.time
                        },
                    )?;
                }
            }
            self.simulating_new_location = false;
        }
        if self.simulating_new_location {
            // Tile maps have their own image-prefetch path and no location graph to walk.
            self.simulating_new_location = false;
        }

        if self.phone_state_config.in_phone && self.saving_player_alpha > 0.0 {
            self.saving_player_alpha -= ctx.time.delta().as_secs_f32();
            self.dirty = true;
        }

        if self.phone_state_config.in_app.is_some()
            && self.phone_state_config.in_app == Some(PhoneApp::Save)
        {
            // Route through the capture pipeline so the autosave gets a thumbnail too.
            self.pending_capture = Some(CaptureRequest::AutoSave { dialogue: None });
            self.saving_player_alpha = 1.0;
            self.phone_state_config.in_app = None;
            self.dirty = true;
        }

        self.current_state.update(ctx, &mut self.player)
    }
}
