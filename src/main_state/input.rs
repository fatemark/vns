//! Input routing. Every handler gives the shell's own overlays (phone, menus, modals) the first
//! chance at the event and forwards the rest to the active screen.

use super::*;

impl MainState {
    pub(crate) fn on_key_up(&mut self, ctx: &mut Context, input: KeyInput) -> GameResult {
        if self.splash.is_some() {
            return Ok(());
        }
        // Releases still reach the destination state while the reward modal is open, preventing
        // held movement keys from getting stuck when future states start a reward presentation.
        self.current_state.key_up_event(ctx, input)
    }

    pub(crate) fn on_key_down(
        &mut self,
        ctx: &mut Context,
        input: KeyInput,
        repeated: bool,
    ) -> GameResult {
        // The startup splash swallows all input; a fresh press asks it to skip the current
        // screen (which its config may refuse).
        if self.splash.is_some() {
            if !repeated {
                self.splash_skip_requested(ctx)?;
            }
            return Ok(());
        }
        self.dirty = true;
        if self.confirm.is_some() {
            match input.keycode {
                Some(KeyCode::Return | KeyCode::Space) => self.answer_confirm(ctx, true)?,
                Some(KeyCode::Escape) => self.answer_confirm(ctx, false)?,
                _ => {}
            }
            return Ok(());
        }
        if self.outcome_reveal.is_some() {
            if matches!(
                input.keycode,
                Some(KeyCode::Space | KeyCode::Return | KeyCode::Escape)
            ) {
                self.advance_outcome_reveal();
            }
            return Ok(());
        }
        if self.inventory_menu_open {
            if input.keycode == Some(KeyCode::Escape) {
                self.inventory_menu_open = false;
                self.time_click_cooldown = 0.5;
            }
            return Ok(());
        }
        //
        if self.settings_menu_open && input.keycode == Some(KeyCode::Escape) {
            self.settings_menu_open = false;
            return Ok(());
        }

        if self.player.dev_mode
            && input.keycode == Some(KeyCode::F8)
            && self.current_state.traits().navigation
        {
            if let Some(id) = game_config::get().new_game.enabled_game_modes.first() {
                self.transition_state(
                    ctx,
                    GameStateType::MiniGame {
                        game: MiniGameId::configured(id).map_err(ggez::GameError::CustomError)?,
                        options: MiniGameOptions {
                            allow_escape_to_world: true,
                            ..MiniGameOptions::default()
                        },
                    },
                )?;
            }
            return Ok(());
        }

        // Global quick save / quick load. F5 embeds the running dialogue when there is one.
        if input.keycode == Some(KeyCode::F5) {
            let dialogue = self.save_snapshot();
            self.pending_capture = Some(CaptureRequest::QuickSave { dialogue });
            self.dirty = true;
            return Ok(());
        }
        if input.keycode == Some(KeyCode::F9) {
            return self.ask_quick_load(ctx);
        }

        self.current_state
            .key_down_event(ctx, input, repeated, &mut self.player)
    }

    pub(crate) fn on_mouse_button_down(
        &mut self,
        ctx: &mut Context,
        button: event::MouseButton,
        x: f32,
        y: f32,
    ) -> GameResult {
        // Any click during the startup splash is a skip request (which its config may refuse).
        if self.splash.is_some() {
            return self.splash_skip_requested(ctx);
        }
        self.dirty = true;

        // The confirmation is modal: only its own buttons answer it.
        if self.confirm.is_some() {
            if button == event::MouseButton::Left {
                match interaction::hit_test(x, y).as_deref() {
                    Some("confirm:yes") => self.answer_confirm(ctx, true)?,
                    Some("confirm:no") => self.answer_confirm(ctx, false)?,
                    _ => {}
                }
            }
            return Ok(());
        }

        if self.outcome_reveal.is_some() {
            self.advance_outcome_reveal();
            return Ok(());
        }

        // The bag is modal: clicks either operate its controls or dismiss it, and never leak
        // through to the world/phone underneath.
        if self.inventory_menu_open {
            if button == event::MouseButton::Left {
                self.handle_inventory_menu_click(x, y);
            }
            return Ok(());
        }

        // While the preferences panel is open it swallows all clicks.
        if self.settings_menu_open {
            if button == event::MouseButton::Left {
                self.handle_settings_menu_click(ctx, x, y)?;
            }
            return Ok(());
        }

        // Top-right icons dispatch by owner id from the CLICK coordinates (not hover state),
        // so dev-api synthesized clicks behave exactly like real ones.
        if button == event::MouseButton::Left && !self.in_dialogue {
            if let Some(id) = interaction::hit_test(x, y) {
                match id.as_str() {
                    "ui:bag" => {
                        if self.time_click_cooldown <= 0.0 {
                            self.inventory_menu_open = true;
                            self.inventory_page = 0;
                            self.time_click_cooldown = 0.5;
                            self.dirty = true;
                        }
                        return Ok(());
                    }
                    "ui:time"
                        if self.player.building
                            == game_config::get().world_rules.world_building =>
                    {
                        if self.time_click_cooldown <= 0.0
                            && self.player.time + 1 < game_config::get().tuning.time_period_count
                        {
                            self.player.time += 1;
                            if self.player.time == game_config::get().tuning.night_time {
                                self.transition_state(ctx, GameStateType::World)?;
                            }
                            self.time_click_cooldown = 0.5;
                        }
                        return Ok(());
                    }
                    "ui:map"
                        if self.player.building
                            != game_config::get().world_rules.world_building
                            && !self.player.exit_lock =>
                    {
                        if self.time_click_cooldown <= 0.0 {
                            self.player.building =
                                game_config::get().world_rules.world_building.clone();
                            self.player.location =
                                game_config::get().world_rules.world_location.clone();
                            self.transition_state(ctx, GameStateType::Overworld)?;
                            self.time_click_cooldown = 0.5;
                        }
                        return Ok(());
                    }
                    "ui:phone" if game_config::phone_enabled() => {
                        self.phone_state_config.in_phone = true;
                        self.phone_message_notifications_alerts.clear();
                        self.phone_message_notifications_first_draw.clear();
                        self.dirty = true;
                        return Ok(());
                    }
                    "ui:settings" => {
                        if self.time_click_cooldown <= 0.0 {
                            self.settings_menu_open = true;
                            // Sync in case another code path changed the volume since last open.
                            let audio = settings::settings();
                            self.master_volume_slider.set_value(audio.master_volume);
                            self.music_volume_slider.set_value(audio.music_volume);
                            self.voice_volume_slider.set_value(audio.voice_volume);
                            self.sfx_volume_slider.set_value(audio.sfx_volume);
                            self.auto_delay_slider.set_value(auto_delay_to_norm(
                                settings::settings().auto_advance_delay_seconds,
                            ));
                            self.text_speed_slider.set_value(
                                settings::settings().text_speed
                                    / game_config::get().tuning.text_speed_max,
                            );
                            self.text_scale_slider
                                .set_value(text_scale_to_norm(settings::settings().text_scale));
                            self.time_click_cooldown = 0.5;
                            self.dirty = true;
                        }
                        return Ok(());
                    }
                    _ => {}
                }
            }
        }

        if game_config::phone_enabled() && self.current_state.traits().navigation {
            self.phone_mouse_button_down(button)?;
        }

        if let Some(app) = &self.phone_state_config.in_app {
            match app {
                PhoneApp::Progress => {
                    if button == event::MouseButton::Left {
                        match self.progress_hover.clone() {
                            Some(QuestHit::Tab(tab)) => {
                                if tab != self.progress_tab {
                                    self.progress_tab = tab;
                                    self.dragging_state.y_offset = 0.0;
                                    self.dirty = true;
                                }
                            }
                            Some(QuestHit::Quest(character, quest_id)) => {
                                self.progress_selected_quest = Some((character, quest_id));
                                self.progress_hover = None;
                                self.dragging_state.y_offset = 0.0;
                                self.dirty = true;
                            }
                            None => {}
                        }
                    }
                }

                PhoneApp::Calling => {
                    if button == event::MouseButton::Left
                        && self.phone_book_hover.is_some()
                        && self.selected_phone_book_character.is_none()
                    {
                        self.selected_phone_book_character =
                            Some(self.phone_book_hover.clone().unwrap());
                    }
                }

                PhoneApp::Messages => {
                    if self
                        .phone_messages_state
                        .hovering_read_unread_message
                        .is_some()
                        && button == event::MouseButton::Left
                    {
                        // Avoid holding an immutable borrow while attempting a mutable borrow:
                        // first obtain the sender key as an owned String, then use that to fetch/clone and later mutably borrow.
                        self.dragging_state.app_button_click = Some((
                            self.phone_messages_state
                                .hovering_read_unread_message
                                .unwrap(),
                            x,
                            y,
                        ));
                    }
                }
                _ => {}
            }
        }

        if self.phone_state_config.in_app.is_some()
            && (self.phone_state_config.in_app == Some(PhoneApp::Messages)
                || self.phone_state_config.in_app == Some(PhoneApp::Progress))
            && button == event::MouseButton::Left
        {
            self.dragging_state.is_dragging = true;
        }

        // ... existing mouse_button code ...
        if !self.phone_state_config.in_phone {
            self.current_state
                .mouse_button_down_event(ctx, button, x, y, &mut self.player)
        } else {
            Ok(())
        }
    }

    pub(crate) fn on_mouse_button_up(
        &mut self,
        ctx: &mut Context,
        button: event::MouseButton,
        x: f32,
        y: f32,
    ) -> GameResult {
        if self.splash.is_some() {
            return Ok(());
        }
        if self.outcome_reveal.is_some() {
            return Ok(());
        }
        if button == event::MouseButton::Left {
            // End of a volume-slider drag: persist the final value.
            if self.master_volume_slider.mouse_up() {
                let volume = self.master_volume_slider.value();
                settings::update_settings(|s| s.master_volume = volume);
                self.dirty = true;
                return Ok(());
            }
            if self.music_volume_slider.mouse_up() {
                let volume = self.music_volume_slider.value();
                settings::update_settings(|s| s.music_volume = volume);
                self.dirty = true;
                return Ok(());
            }
            if self.voice_volume_slider.mouse_up() {
                let volume = self.voice_volume_slider.value();
                settings::update_settings(|s| s.voice_volume = volume);
                self.dirty = true;
                return Ok(());
            }
            if self.sfx_volume_slider.mouse_up() {
                let volume = self.sfx_volume_slider.value();
                settings::update_settings(|s| s.sfx_volume = volume);
                self.dirty = true;
                return Ok(());
            }
            if self.auto_delay_slider.mouse_up() {
                let delay = norm_to_auto_delay(self.auto_delay_slider.value());
                settings::update_settings(|s| s.auto_advance_delay_seconds = delay);
                self.dirty = true;
                return Ok(());
            }
            if self.text_scale_slider.mouse_up() {
                let scale = norm_to_text_scale(self.text_scale_slider.value());
                settings::update_settings(|s| s.text_scale = scale);
                self.dirty = true;
                return Ok(());
            }
            if self.text_speed_slider.mouse_up() {
                let speed =
                    self.text_speed_slider.value() * game_config::get().tuning.text_speed_max;
                // Snap near-zero to exactly 0 so "instant" is easy to hit.
                let speed = if speed < 1.0 { 0.0 } else { speed };
                settings::update_settings(|s| s.text_speed = speed);
                self.dirty = true;
                return Ok(());
            }

            self.dragging_state.is_dragging = false;

            if let Some((index, saved_x, saved_y)) = self.dragging_state.app_button_click {
                if let Some(app) = &self.phone_state_config.in_app {
                    if app == &PhoneApp::Messages {
                        let distance = ((x - saved_x).powi(2) + (y - saved_y).powi(2)).sqrt();
                        if distance < 5.0
                            && self
                                .phone_messages_state
                                .hovering_read_unread_message
                                .is_some()
                            && button == event::MouseButton::Left
                        {
                            // Avoid holding an immutable borrow while attempting a mutable borrow:
                            // first obtain the sender key as an owned String, then use that to fetch/clone and later mutably borrow.

                            if let Some(sender_ref) =
                                self.player.phone_state.messages.messages.keys().nth(index)
                            {
                                let sender = sender_ref.clone();
                                if let Some(messages_by_sender_ref) =
                                    self.player.phone_state.messages.messages.get(&sender)
                                {
                                    self.phone_messages_state.entered_messages_by_sender =
                                        Some(messages_by_sender_ref.clone());
                                }
                                self.phone_messages_state.entered_messages_by_sender_name =
                                    Some(sender.clone());
                                self.dragging_state.y_offset = 0.0;
                                self.phone_messages_state.optional_responses = None;
                                // Now perform the mutable borrow safely using the owned sender String
                                if let Some(messages_by_sender_mut) =
                                    self.player.phone_state.messages.messages.get_mut(&sender)
                                {
                                    messages_by_sender_mut.read = true;
                                }
                                refresh_response_options(
                                    &mut self.phone_messages_state,
                                    &mut self.player,
                                );
                            }
                        }
                    }
                }
            }
        }

        self.current_state
            .mouse_button_up_event(ctx, button, x, y, &mut self.player)?;

        Ok(())
    }

    pub(crate) fn on_text_input(&mut self, ctx: &mut Context, character: char) -> GameResult {
        if self.splash.is_some() || self.confirm.is_some() {
            return Ok(());
        }
        self.dirty = true;

        if self.outcome_reveal.is_some() {
            return Ok(());
        }

        self.current_state.text_input_event(ctx, character)
    }

    pub(crate) fn on_mouse_motion(
        &mut self,
        ctx: &mut Context,
        x: f32,
        y: f32,
        dx: f32,
        dy: f32,
    ) -> GameResult {
        if self.splash.is_some() {
            return Ok(());
        }
        if self.confirm.is_some() {
            if interaction::update_hover(x, y) {
                self.dirty = true;
            }
            return Ok(());
        }
        if self.outcome_reveal.is_some() {
            return Ok(());
        }
        // The preferences panel is modal: while it is open, mouse motion only updates its own
        // hover registry and slider. Background gateways, tiles, phone controls, and top-right
        // icons remain inert.
        if self.settings_menu_open {
            if interaction::update_hover(x, y) {
                self.dirty = true;
            }
            if self.master_volume_slider.mouse_motion(x, y)
                || self.music_volume_slider.mouse_motion(x, y)
                || self.voice_volume_slider.mouse_motion(x, y)
                || self.sfx_volume_slider.mouse_motion(x, y)
            {
                self.apply_audio_slider_values();
                self.dirty = true;
            }
            if self.auto_delay_slider.mouse_motion(x, y)
                || self.text_speed_slider.mouse_motion(x, y)
                || self.text_scale_slider.mouse_motion(x, y)
            {
                self.dirty = true;
            }
            if self.top_right_ui_hover.is_some() {
                self.top_right_ui_hover = None;
                self.dirty = true;
            }
            return Ok(());
        }

        let mouse_pos = &ctx.mouse.position();

        if !self.phone_state_config.in_phone {
            self.current_state.mouse_motion_event(ctx, x, y, dx, dy)?;
            if (self.player.dev_mode || self.player.dialogue_dev_mode)
                && self.current_state.staging().is_some()
            {
                // Dialogue layout dragging changes live config values during pointer movement.
                self.dirty = true;
            }
        }

        if game_config::phone_enabled() && self.current_state.traits().navigation {
            self.check_phone_mouse(ctx, mouse_pos);
        }

        if self.phone_state_config.in_app.is_some()
            && self.phone_state_config.in_app == Some(PhoneApp::Calling)
        {
            // Check each phone book image
            let mut temp_phone_book_hover = None;
            if !self
                .phone_state_config
                .calling_app_config
                .phone_book_page_map
                .is_empty()
            {
                for (x, max_x, y, max_y, name) in &self
                    .phone_state_config
                    .calling_app_config
                    .phone_book_page_map
                {
                    if &mouse_pos.x > x
                        && &mouse_pos.x < max_x
                        && &mouse_pos.y > y
                        && &mouse_pos.y < max_y
                    {
                        temp_phone_book_hover = Some(name)
                    }
                }
            }

            // for phone_book_image in &self.phone_book_images {
            //     if phone_book_image.page == self.calling_active_page {
            //         // Calculate position for this specific image
            //         let image_x = pos.x + (phone_book_image.col_x * offset_x);
            //         let image_y = pos.y + (phone_book_image.row_y * offset_y);

            //         if adjusted_mouse_x >= image_x
            //             && adjusted_mouse_x <= image_x + pos.width
            //             && adjusted_mouse_y >= image_y
            //             && adjusted_mouse_y <= image_y + pos.height
            //         {
            //             temp_phone_book_hover = Some(phone_book_image.name.clone());
            //             break;
            //         }
            //     }
            // }
            if temp_phone_book_hover != self.phone_book_hover.as_ref() {
                self.phone_book_hover = temp_phone_book_hover.cloned();
                self.dirty = true;
            }
        }

        if self.phone_state_config.in_app.is_some()
            && self.phone_state_config.in_app == Some(PhoneApp::Messages)
        {
            // Handle scrolling
            if self.dragging_state.is_dragging {
                self.dragging_state.y_offset += dy;
                self.dirty = true;
            }

            // Reset hover state
            let mut temp_hovering_read_unread_message = None;

            if self
                .phone_messages_state
                .entered_messages_by_sender
                .is_none()
            {
                if !self.phone_messages_state.messages_locations.is_empty() {
                    for (x, max_x, y, max_y, index) in &self.phone_messages_state.messages_locations
                    {
                        if mouse_pos.x >= *x
                            && mouse_pos.x <= *max_x
                            && mouse_pos.y >= *y
                            && mouse_pos.y <= *max_y
                        {
                            temp_hovering_read_unread_message = Some(*index);
                            break;
                        }
                    }
                }
            } else {
                let mut hovered_optional_response: Option<i8> = None;
                if let Some(optional_responses_detect) =
                    self.phone_messages_state.optional_responses_detect.clone()
                {
                    if !optional_responses_detect.is_empty() {
                        for detect_rect in &optional_responses_detect {
                            if mouse_pos.x >= detect_rect.x
                                && mouse_pos.x <= detect_rect.x_end
                                && mouse_pos.y >= detect_rect.y
                                && mouse_pos.y <= detect_rect.y_end
                            {
                                hovered_optional_response = Some(detect_rect.response_index as i8);
                                if ctx.mouse.button_pressed(event::MouseButton::Left) {
                                    choose_response(
                                        &mut self.phone_messages_state,
                                        &mut self.player,
                                        detect_rect.response_index,
                                    );
                                    self.dirty = true;
                                }
                                break;
                            }
                        }
                    }
                }
                if hovered_optional_response != self.phone_messages_state.optional_response_hover {
                    self.phone_messages_state.optional_response_hover = hovered_optional_response;
                    self.dirty = true;
                }
            }

            if temp_hovering_read_unread_message
                != self.phone_messages_state.hovering_read_unread_message
            {
                self.phone_messages_state.hovering_read_unread_message =
                    temp_hovering_read_unread_message;
                self.dirty = true;
            }
        }

        let mut temp_progress_hover = None;

        if matches!(
            self.phone_state_config.in_app,
            Some(PhoneApp::Progress) | Some(PhoneApp::Bank)
        ) {
            let window_size = ctx.gfx.window().inner_size();
            let window_width = window_size.width as f32;
            let window_height = window_size.height as f32;

            let (_viewport_width, viewport_height, _offset_x, _offset_y) = self
                .current_state
                .get_scaled_dimensions(window_width, window_height);

            let scale_y = viewport_height / background_height();

            if ctx.mouse.button_pressed(event::MouseButton::Left) {
                // Scroll offset lives in logical units; the draw pass clamps it to the content.
                self.dragging_state.y_offset += dy / scale_y;
                self.dirty = true;
            }

            if self.phone_state_config.in_app == Some(PhoneApp::Progress) {
                // Hit-test against the regions the last draw pass recorded (screen coordinates).
                for (rect, hit) in &self.progress_hit_map {
                    if rect.contains([mouse_pos.x, mouse_pos.y]) {
                        temp_progress_hover = Some(hit.clone());
                        break;
                    }
                }
            }
        }

        if temp_progress_hover != self.progress_hover {
            self.progress_hover = temp_progress_hover;
            self.dirty = true;
        }

        // Top-right icon hover via the interaction registry (the icons register their owners
        // in draw_ui; the drawn images are just their visuals).
        if !self.in_dialogue {
            if interaction::update_hover(mouse_pos.x, mouse_pos.y) {
                self.dirty = true;
            }
            let new_top_right_ui_hover = interaction::hovered_id().and_then(|id| {
                game_config::get()
                    .presentation
                    .top_right_ui
                    .iter()
                    .position(|name| format!("ui:{}", name) == id)
            });
            if self.top_right_ui_hover != new_top_right_ui_hover {
                self.top_right_ui_hover = new_top_right_ui_hover;
                self.dirty = true;
            }
        }

        Ok(())
    }

    pub(crate) fn on_mouse_wheel(&mut self, ctx: &mut Context, x: f32, y: f32) -> GameResult {
        if self.splash.is_some()
            || self.confirm.is_some()
            || self.outcome_reveal.is_some()
            || self.settings_menu_open
            || self.inventory_menu_open
            || self.phone_state_config.in_phone
        {
            return Ok(());
        }
        self.dirty = true;
        self.current_state
            .mouse_wheel_event(ctx, x, y, &mut self.player)
    }

    // Gamepads drive the same paths as the keyboard: the d-pad moves through choices, A
    // confirms, B backs out, the left shoulder rolls back like the mouse wheel.
    pub(crate) fn on_gamepad_button(
        &mut self,
        ctx: &mut Context,
        button: ggez::input::gamepad::gilrs::Button,
    ) -> GameResult {
        use ggez::input::gamepad::gilrs::Button;
        let keycode = match button {
            Button::DPadUp => KeyCode::Up,
            Button::DPadDown => KeyCode::Down,
            Button::DPadLeft => KeyCode::Left,
            Button::DPadRight => KeyCode::Right,
            Button::South => KeyCode::Return,
            Button::East | Button::Start => KeyCode::Escape,
            Button::West => KeyCode::L,
            // One wheel notch away from the user.
            Button::LeftTrigger | Button::LeftTrigger2 => {
                return self.on_mouse_wheel(ctx, 0.0, 1.0)
            }
            _ => return Ok(()),
        };
        let input = KeyInput {
            scancode: 0,
            keycode: Some(keycode),
            mods: ggez::input::keyboard::KeyMods::empty(),
        };
        self.on_key_down(ctx, input, false)?;
        self.on_key_up(ctx, input)
    }

    /// Asks before leaving the playthrough for the title screen.
    pub(crate) fn ask_return_to_title(&mut self) {
        self.confirm = Some(PendingConfirm {
            title: crate::ui_text::get("confirm_title_screen"),
            detail: crate::ui_text::get("unsaved_progress_lost"),
            confirm_label: crate::ui_text::get("menu_main_menu"),
            action: Some(GameStateType::HomePageState),
        });
        self.dirty = true;
    }

    /// Quick Load loads the quick save slot (F5), never some other recent save. From a title
    /// screen there is nothing to lose, so it loads without asking.
    pub(crate) fn ask_quick_load(&mut self, ctx: &mut Context) -> GameResult {
        self.dirty = true;
        match player::quicksave_path() {
            Some(path) if self.current_state.traits().title_screen => {
                self.transition_state(ctx, GameStateType::LoadSave(path))
            }
            Some(path) => {
                self.confirm = Some(PendingConfirm {
                    title: crate::ui_text::get("confirm_quick_load"),
                    detail: crate::ui_text::get("unsaved_progress_lost"),
                    confirm_label: crate::ui_text::get("menu_load"),
                    action: Some(GameStateType::LoadSave(path)),
                });
                Ok(())
            }
            None => {
                self.confirm = Some(PendingConfirm {
                    title: crate::ui_text::get("no_quick_save"),
                    detail: String::new(),
                    confirm_label: crate::ui_text::get("confirm_ok"),
                    action: None,
                });
                Ok(())
            }
        }
    }

    pub(crate) fn answer_confirm(&mut self, ctx: &mut Context, yes: bool) -> GameResult {
        let Some(confirm) = self.confirm.take() else {
            return Ok(());
        };
        self.dirty = true;
        match confirm.action.filter(|_| yes) {
            Some(GameStateType::HomePageState) => {
                self.player.in_dialogue = false;
                self.transition_state(ctx, GameStateType::HomePageState)
            }
            Some(action) => self.transition_state(ctx, action),
            None => Ok(()),
        }
    }
}
