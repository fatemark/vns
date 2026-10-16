//! The `GameState` wiring for the dialogue screen: per-frame update, input handling and the
//! state/UI changes it hands back to `MainState`.

use super::*;

impl GameState for DialogueState {
    fn update(&mut self, ctx: &mut Context, player: &mut Player) -> GameResult {
        self.dirty = false;

        if self.changing_name {
            self.input_time += ctx.time.delta().as_secs_f32();
            if self.input_time > 1.0 {
                self.input_time = 0.0;
            }
        } else {
            self.input_time = 0.0;
        }

        if self.changing_name && self.input_time < 0.5 && !self.display_input_cursor {
            self.display_input_cursor = true;
            self.dirty = true;
        } else if self.changing_name && self.display_input_cursor {
            self.display_input_cursor = false;
            self.dirty = true;
        }

        if self.dev_mode || player.dev_mode || player.dialogue_dev_mode {
            self.check_script_hot_reload(ctx, player);
        }

        // `$minigame` / `$screen` lines are zero-length. Step past them before leaving (running
        // the directives written after them) so the captured resume point continues with the
        // following line.
        if self.requested_state.is_none() {
            if let Some(next) = self.take_handoff(player) {
                self.requested_state = Some(next);
                return Ok(());
            }
        }

        if self.dev_mode {
            self.update_current_dialogue(ctx)?;
        }

        if self.last_displayed_characters_fading.is_some() {
            if self.last_displayed_characters_fading.unwrap() < 1.0 {
                self.last_displayed_characters_fading = Some(
                    self.last_displayed_characters_fading.unwrap()
                        + DISPLAYED_CHARACTERS_FADE_SPEED * ctx.time.delta().as_secs_f32(),
                );
                self.dirty = true;
            } else {
                self.last_displayed_characters_fading = None;
            }
        }

        if let Some(fade) = self.scene_fade {
            let duration = self
                .scene_fade_timing
                .map(|timing| if fade < 1.0 { timing.0 } else { timing.1 })
                .unwrap_or(1.0);
            let next = if duration <= f32::EPSILON {
                if fade < 1.0 {
                    1.0
                } else {
                    2.0
                }
            } else {
                fade + ctx.time.delta().as_secs_f32() / duration
            };
            self.scene_fade = Some(next);
            // println!("scene_fade: {:?} with last alpha: {:?}", self.scene_fade, 255.0 * (1.0 - fade.abs().powi(10)));

            if self.scene_fade.unwrap() >= 2.0 {
                self.scene_fade = None;
                self.scene_fade_timing = None;
            }
            self.dirty = true;
        }

        let showing_cutaway = self
            .current_dialogue_sequence
            .as_ref()
            .and_then(|sequence| sequence.dialogues.get(self.current_dialogue_index))
            .is_some_and(|dialogue| dialogue.cutaway);
        if showing_cutaway
            && self.scene_fade.is_none()
            && !self.backlog_open
            && self.reveal_complete(player)
        {
            self.cutaway_elapsed += ctx.time.delta().as_secs_f32();
            self.dirty = true;
            if self.cutaway_elapsed >= crate::game_config::get().presentation.cutaway.hold_seconds {
                self.advance_dialogue(player)?;
            }
        } else if !showing_cutaway {
            self.cutaway_elapsed = 0.0;
        }

        if let Some(fade) = self.dialogue_text_fade {
            self.dialogue_text_fade = Some(fade + ctx.time.delta().as_secs_f32());
            // println!("scene_fade: {:?} with last alpha: {:?}", self.scene_fade, 255.0 * (1.0 - fade.abs().powi(10)));

            if self.dialogue_text_fade.unwrap() >= 2.0 {
                self.dialogue_text_fade = None;
            }
            self.dirty = true;
        }

        // Typewriter reveal clock. Only forces redraws while there is still text to reveal.
        let game_settings = crate::settings::settings();
        if game_settings.text_speed > 0.0 && !self.reveal_complete(player) {
            self.reveal_elapsed += ctx.time.delta().as_secs_f32();
            self.dirty = true;
        }

        // {shake}/{wave} text animates continuously, so keep redrawing while it is on screen.
        if let Some(sequence) = &self.current_dialogue_sequence {
            if let Some(dialogue) = sequence.dialogues.get(self.current_dialogue_index) {
                if dialogue.text.contains("{shake") || dialogue.text.contains("{wave") {
                    self.dirty = true;
                }
            }
        }

        // Auto-advance: once the current line is fully shown, wait the configured delay and
        // move on. Never advances through choice menus, name input, or an open backlog.
        if game_settings.auto_advance && !self.backlog_open && !self.changing_name {
            let waiting_line = self
                .current_dialogue_sequence
                .as_ref()
                .and_then(|sequence| sequence.dialogues.get(self.current_dialogue_index))
                .is_some_and(|dialogue| {
                    !dialogue.cutaway
                        && dialogue.choice_menu.is_none()
                        && !(is_text_change(dialogue) && dialogue.name.is_empty())
                });
            if waiting_line && self.reveal_complete(player) {
                self.auto_advance_timer += ctx.time.delta().as_secs_f32();
                if self.auto_advance_timer >= game_settings.auto_advance_delay_seconds.max(0.2) {
                    self.advance_dialogue(player)?;
                    self.dirty = true;
                }
            } else {
                self.auto_advance_timer = 0.0;
            }
        }

        Ok(())
    }

    fn draw(
        &mut self,
        ctx: &mut Context,
        canvas: &mut graphics::Canvas,
        image_cache: &mut ImageCache,
        player: &mut Player,
        shaders: &Shaders,
    ) -> GameResult {
        self.draw_screen(ctx, canvas, image_cache, player, shaders)
    }

    fn mouse_motion_event(
        &mut self,
        ctx: &mut Context,
        x: f32,
        y: f32,
        dx: f32,
        dy: f32,
    ) -> GameResult {
        if self.dialogue_layout_dev_mode && self.dialogue_dev_dragging {
            if ctx.mouse.button_pressed(event::MouseButton::Left) {
                let window_size = ctx.gfx.window().inner_size();
                let (viewport_width, viewport_height, _, _) =
                    self.get_scaled_dimensions(window_size.width as f32, window_size.height as f32);
                let config = crate::settings::developer_config();
                let style = self
                    .current_dialogue_sequence
                    .as_ref()
                    .and_then(|sequence| sequence.dialogues.get(self.current_dialogue_index))
                    .map(|dialogue| dialogue.dialogue_box_style)
                    .unwrap_or(DialogueBoxStyle::DRAWN);
                let layout = configured_dialogue_layout(&config, style);
                let dialogue_height = (viewport_height * layout.dialogue_height_ratio).max(1.0);
                self.move_selected_dialogue_element(
                    dx / viewport_width.max(1.0),
                    dy / dialogue_height,
                );
            } else {
                self.dialogue_dev_dragging = false;
            }
        }

        for btn in &mut self.buttons {
            if btn.rect.contains([x, y]) {
                if !btn.hovered {
                    self.dirty = true;
                    btn.hovered = true;
                }
            } else if btn.hovered {
                self.dirty = true;
                btn.hovered = false;
            }
        }

        // Hover uses the same rects the choices were drawn with last frame (real option
        // indices, hidden options excluded).
        let mut new_selected_choice_index = None;
        for &(option_index, rect) in &self.choice_hover_rects {
            if rect.contains([x, y]) {
                new_selected_choice_index = Some(option_index);
            }
        }

        if self.selected_choice_index != new_selected_choice_index {
            self.dirty = true;
            self.selected_choice_index = new_selected_choice_index;
        }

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
        player: &mut Player,
    ) -> GameResult {
        if self.dialogue_layout_dev_mode && self.dialogue_dev_selection.is_some() {
            let handled = match input.keycode {
                Some(KeyCode::Left) => {
                    self.move_selected_dialogue_element(-0.0025, 0.0);
                    true
                }
                Some(KeyCode::Right) => {
                    self.move_selected_dialogue_element(0.0025, 0.0);
                    true
                }
                Some(KeyCode::Up) => {
                    self.move_selected_dialogue_element(0.0, -0.01);
                    true
                }
                Some(KeyCode::Down) => {
                    self.move_selected_dialogue_element(0.0, 0.01);
                    true
                }
                Some(KeyCode::W) => {
                    self.scale_selected_dialogue_font(0.002);
                    true
                }
                Some(KeyCode::S) => {
                    self.scale_selected_dialogue_font(-0.002);
                    true
                }
                Some(KeyCode::Escape) => {
                    self.dialogue_dev_selection = None;
                    self.dialogue_dev_dragging = false;
                    self.dirty = true;
                    true
                }
                _ => false,
            };
            if handled {
                return Ok(());
            }
        }

        // Backlog overlay captures keys while open.
        if self.backlog_open {
            match input.keycode {
                Some(KeyCode::Escape) | Some(KeyCode::L) => {
                    self.backlog_open = false;
                    self.dirty = true;
                }
                Some(KeyCode::Up) => {
                    self.backlog_scroll =
                        (self.backlog_scroll + 1).min(self.backlog.len().saturating_sub(1));
                    self.dirty = true;
                }
                Some(KeyCode::Down) => {
                    self.backlog_scroll = self.backlog_scroll.saturating_sub(1);
                    self.dirty = true;
                }
                Some(KeyCode::PageUp) => {
                    self.backlog_scroll =
                        (self.backlog_scroll + 10).min(self.backlog.len().saturating_sub(1));
                    self.dirty = true;
                }
                Some(KeyCode::PageDown) => {
                    self.backlog_scroll = self.backlog_scroll.saturating_sub(10);
                    self.dirty = true;
                }
                _ => {}
            }
            return Ok(());
        }
        if input.keycode == Some(KeyCode::L) && !self.changing_name {
            self.backlog_open = true;
            self.backlog_scroll = 0;
            self.dirty = true;
            return Ok(());
        }

        match input.keycode {
            Some(KeyCode::Space) | Some(KeyCode::Return) => {
                // Only advance if current dialogue is not a choice menu
                if let Some(dialogue_sequence) = &self.current_dialogue_sequence {
                    let current_dialogue =
                        &dialogue_sequence.dialogues[self.current_dialogue_index];
                    if current_dialogue.choice_menu.is_none() {
                        if is_text_change(current_dialogue)
                            && normalize_name_change_input(&current_dialogue.name).is_none()
                        {
                            return Ok(());
                        }

                        // First press while text is still typing out completes it.
                        if !self.reveal_complete(player) {
                            self.reveal_skip = true;
                            self.dirty = true;
                            return Ok(());
                        }

                        log::debug!("advancing dialogue");
                        self.advance_dialogue(player)?;
                    }
                }
            }
            _ => {}
        }
        Ok(())
    }

    fn mouse_button_down_event(
        &mut self,
        ctx: &mut Context,
        button: event::MouseButton,
        x: f32,
        y: f32,
        player: &mut Player,
    ) -> GameResult {
        // Any click while the history overlay is open just closes it.
        if self.backlog_open {
            self.backlog_open = false;
            self.dirty = true;
            return Ok(());
        }

        let clicked_action = self
            .buttons
            .iter()
            .find(|button| button.rect.contains([x, y]))
            .map(|button| button.action);
        if let Some(action) = clicked_action {
            match action {
                ButtonAction::Back => self.go_back_dialogue(player)?,
                ButtonAction::Save => {
                    self.menu_request =
                        Some(DialogueMenuRequest::OpenSaveMenu(self.to_saved_dialogue()));
                }
                ButtonAction::QuickSave => {
                    self.menu_request =
                        Some(DialogueMenuRequest::QuickSave(self.to_saved_dialogue()));
                }
                ButtonAction::Load => {
                    self.menu_request =
                        Some(DialogueMenuRequest::OpenLoadMenu(self.to_saved_dialogue()));
                }
                ButtonAction::QuickLoad => {
                    if let Some(path) = crate::player::latest_save_path() {
                        self.requested_state = Some(GameStateType::LoadSave(path));
                    } else {
                        log::warn!("no save to load");
                    }
                }
                ButtonAction::Menu => {
                    player.in_dialogue = false;
                    self.requested_state = Some(GameStateType::HomePageState);
                }
                ButtonAction::Skip => self.skip_to_last_dialogue(player),
                ButtonAction::Auto => {
                    crate::settings::update_settings(|s| s.auto_advance = !s.auto_advance);
                    self.auto_advance_timer = 0.0;
                    self.dirty = true;
                }
                ButtonAction::Log => {
                    self.backlog_open = true;
                    self.backlog_scroll = 0;
                    self.dirty = true;
                }
            }
            return Ok(());
        }

        if self.dialogue_layout_dev_mode && button == event::MouseButton::Left {
            let selected = if self
                .dialogue_dev_name_rect
                .is_some_and(|rect| rect.contains([x, y]))
            {
                Some(DialogueDevSelection::Name)
            } else if self
                .dialogue_dev_text_rect
                .is_some_and(|rect| rect.contains([x, y]))
            {
                Some(DialogueDevSelection::Text)
            } else {
                None
            };
            self.dialogue_dev_selection = selected;
            self.dialogue_dev_dragging = selected.is_some();
            self.dirty = true;
            // Layout editing deliberately consumes viewport clicks so selecting/deselecting an
            // element cannot accidentally advance the script.
            return Ok(());
        }

        if let Some(dialogue_sequence) = &self.current_dialogue_sequence {
            let current_dialogue = &dialogue_sequence.dialogues[self.current_dialogue_index];

            if let Some(choice_menu) = &current_dialogue.choice_menu {
                // Resolve the clicked choice from the CLICK position, not stored hover state,
                // so dev-api synthesized clicks (no cursor motion) select the right choice.
                if let Some(selected_choice_index) = self.choice_index_at(ctx, player, x, y) {
                    let selected_choice = choice_menu.choices[selected_choice_index].clone();

                    // A locked option is visible but not selectable.
                    if option_locked(&selected_choice, player) {
                        return Ok(());
                    }
                    crate::seen_history::mark_choice_picked(crate::seen_history::choice_id(
                        &self.dialogue_file_path,
                        &selected_choice.text,
                    ));

                    // The picked option's line comes in like any forward step (its consequences
                    // apply on arrival; Back returns to the menu and undoes them).
                    let menu_index = self.current_dialogue_index;
                    self.transition_from_dialogue_index = Some(menu_index);
                    match self.choose_option(selected_choice_index, player) {
                        Some(next) => {
                            self.current_dialogue_index = next;
                            self.reset_reveal();
                            self.present_forward_transition(menu_index, player);
                        }
                        None => self.finish_sequence(player),
                    }
                    self.dirty = true;
                    return Ok(());
                }
            } else {
                if is_text_change(current_dialogue)
                    && normalize_name_change_input(&current_dialogue.name).is_none()
                {
                    return Ok(());
                }
                // First click while text is still typing out completes it.
                if !self.reveal_complete(player) {
                    self.reveal_skip = true;
                    self.dirty = true;
                    return Ok(());
                }
                self.advance_dialogue(player)?;
            }
        }

        Ok(())
    }

    fn text_input_event(&mut self, _ctx: &mut Context, character: char) -> GameResult {
        if self.changing_name && self.current_dialogue_sequence.is_some() {
            let dialogue_seq = self.current_dialogue_sequence.as_mut().unwrap();
            let name = &mut dialogue_seq.dialogues[self.current_dialogue_index].name;

            if character == '\r' || character == '\n' {
                return Ok(());
            }

            if character == '\u{8}' || character == '\u{7f}' {
                // Handle backspace/delete
                name.pop();
            } else {
                name.push(character);
            }
        }

        Ok(())
    }

    fn next_state(&self) -> Option<GameStateType> {
        self.requested_state.clone()
    }

    fn traits(&self) -> crate::game_state::ScreenTraits {
        crate::game_state::ScreenTraits {
            shared_background: true,
            ..Default::default()
        }
    }

    fn label(&self) -> String {
        let (index, total, on_choice) = self.position_summary();
        format!(
            "dialogue idx={}/{}{}",
            index,
            total,
            if on_choice { " choice" } else { "" }
        )
    }

    fn dev_shortcuts(&self) -> Vec<String> {
        [
            "W/S: scale character image",
            "arrows: move character image",
            "script hot reload: save the .txt (auto)",
        ]
        .into_iter()
        .map(String::from)
        .collect()
    }

    fn resume_state(&self) -> Option<GameStateType> {
        Some(GameStateType::Dialogue)
    }

    fn staging(&self) -> Option<crate::game_state::Staging> {
        Some(crate::game_state::Staging {
            music: self.presented_music(),
            building: self.presented_building().map(str::to_string),
            location: self.presented_location().map(str::to_string),
            time: self.presented_time(),
            ambience_enabled: self.presented_ambience_enabled(),
            ambience_sound_override: self.presented_ambience_sound_override().map(str::to_string),
        })
    }

    fn prefetch_images(&self, player: &Player) -> Vec<String> {
        self.asset_paths_ahead(12, &player.day_background_overrides)
    }

    fn prefetch_audio(&self) -> Vec<String> {
        self.audio_paths_ahead(12)
    }

    fn advances_clock_on_exit(&self) -> bool {
        !self.sticky_time_on_exit()
    }

    fn dialogue_snapshot(&self) -> Option<SavedDialogue> {
        Some(self.to_saved_dialogue())
    }

    fn take_save_request(&mut self) -> Option<DialogueMenuRequest> {
        self.take_menu_request()
    }

    fn request_ui_change(&mut self) -> Option<UIChange> {
        //let movie_scenes = self.movie_scenes.take(); // Use take() to get and clear the value

        // Commands belong to the incoming dialogue snapshot. Keep them queued while the outgoing
        // snapshot is still fading away, then release them on the first frame of the fade-in.
        let audio_commands = take_audio_commands_for_presented_dialogue(
            &mut self.pending_audio_commands,
            self.scene_fade,
            self.dialogue_text_fade,
        );
        let updated_location_building = take_location_update_for_presented_dialogue(
            &mut self.updated_location,
            &mut self.updated_building,
            &mut self.updated_time,
            self.scene_fade,
        );

        Some(UIChange {
            display_message: None,
            offsets: None,
            sleep_time: None,
            updated_location_building,
            // movie_scenes_to_cache: movie_scenes,
            play_movie_from_cache: if self.scene_fade.is_some() && self.scene_fade.unwrap() < 1.0 {
                None
            } else {
                self.play_movie_scene.take()
            },
            stop_playing_movie: if self.scene_fade.is_some() && self.scene_fade.unwrap() < 1.0 {
                false
            } else {
                self.stop_playing_movie
            },
            dirty: self.dirty,
            music_change: self.music_change.take(),
            audio_commands,
            new_character_position: None,
        })
    }

    fn take_outcome_reveal(&mut self) -> Option<OutcomeReveal> {
        self.outcome_reveal.take()
    }
}
