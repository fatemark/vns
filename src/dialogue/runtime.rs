//! Runtime behaviour of a live dialogue: constructing a sequence, advancing and rewinding
//! through it, committing rewards, hot-reloading edited scripts and skipping ahead.

use super::*;

impl DialogueState {
    pub fn sticky_time_on_exit(&self) -> bool {
        self.flow.sticky_time
    }

    // (quest owner, quest id) while this is a quest dialogue: `$new_quest_item` adds steps there.
    fn quest_context(&self, player: &Player) -> Option<(String, i32)> {
        self.play_quest_dialogue.then(|| {
            (
                self.quest_character.clone(),
                player.active_quest_id.unwrap_or(player.main_story_progress),
            )
        })
    }

    // Applies one effect of this dialogue, recording what it changed for the outcome reveal.
    pub(crate) fn apply_effect(&mut self, effect: &ScriptEffect, player: &mut Player) {
        let quest = self.quest_context(player);
        let mut cx = EffectContext {
            quest: quest.as_ref().map(|(owner, id)| (owner.as_str(), *id)),
            outcome: &mut self.outcome,
            flow: &mut self.flow,
        };
        effect.apply(player, &mut cx);
    }

    // Remembers the state before leaving the current line, for Back.
    fn push_history(&mut self, player: &Player) {
        self.history.push(HistoryEntry {
            index: self.current_dialogue_index,
            player: player.clone(),
            call_stack: self.call_stack.clone(),
            outcome: self.outcome.clone(),
            flow: self.flow.clone(),
            backlog_len: self.backlog.len(),
        });
        if self.history.len() > HISTORY_LIMIT {
            let excess = self.history.len() - HISTORY_LIMIT;
            self.history.drain(..excess);
        }
    }

    // Runs `walk` with the effect applier for this dialogue, on a sequence taken out of `self`
    // for the duration (the flow functions borrow it while effects mutate `self`).
    fn with_flow<T>(
        &mut self,
        player: &mut Player,
        walk: impl FnOnce(
            &[Dialogue],
            &mut Player,
            &mut Vec<CallFrame>,
            &mut dyn FnMut(&ScriptEffect, &mut Player),
        ) -> T,
    ) -> Option<T> {
        let sequence = self.current_dialogue_sequence.take()?;
        let quest = self.quest_context(player);
        let (outcome, flow) = (&mut self.outcome, &mut self.flow);
        let mut apply = |effect: &ScriptEffect, player: &mut Player| {
            let mut cx = EffectContext {
                quest: quest.as_ref().map(|(owner, id)| (owner.as_str(), *id)),
                outcome: &mut *outcome,
                flow: &mut *flow,
            };
            effect.apply(player, &mut cx);
        };
        let result = walk(
            &sequence.dialogues,
            player,
            &mut self.call_stack,
            &mut apply,
        );
        self.current_dialogue_sequence = Some(sequence);
        Some(result)
    }

    /// Leaves the current line and arrives at the next one, applying everything written in
    /// between. Returns the line now shown, or `None` when the script has ended.
    pub(crate) fn step_forward(&mut self, player: &mut Player) -> Option<usize> {
        self.push_history(player);
        self.walk_forward(player)
    }

    /// Picks option `option` of the menu on screen: the reader moves to the option's line, which
    /// applies its consequences. Back returns to the menu with the choice undone.
    pub(crate) fn choose_option(&mut self, option: usize, player: &mut Player) -> Option<usize> {
        let line = self
            .current_dialogue_sequence
            .as_ref()?
            .dialogues
            .get(self.current_dialogue_index)?
            .choice_menu
            .as_ref()?
            .choices
            .get(option)?
            .line;
        self.push_history(player);
        self.with_flow(player, |dialogues, player, call_stack, apply| {
            arrive(dialogues, CallFrame::line(line), player, call_stack, apply)
        })
        .flatten()
    }

    /// The player picked option `option` of the menu on screen (mouse, keyboard or gamepad).
    /// Locked options are ignored. The option's line comes in like any forward step: its
    /// consequences apply on arrival, and Back returns to the menu and undoes them.
    pub(crate) fn pick_choice(&mut self, option: usize, player: &mut Player) {
        let Some(choice) = self
            .current_dialogue_sequence
            .as_ref()
            .and_then(|sequence| sequence.dialogues.get(self.current_dialogue_index))
            .and_then(|dialogue| dialogue.choice_menu.as_ref())
            .and_then(|menu| menu.choices.get(option))
            .cloned()
        else {
            return;
        };
        if option_locked(&choice, player) {
            return;
        }
        crate::seen_history::mark_choice_picked(crate::seen_history::choice_id(
            &self.dialogue_file_path,
            &choice.text,
        ));
        let menu_index = self.current_dialogue_index;
        self.transition_from_dialogue_index = Some(menu_index);
        match self.choose_option(option, player) {
            Some(next) => {
                self.current_dialogue_index = next;
                self.reset_reveal();
                self.present_forward_transition(menu_index, player);
            }
            None => self.finish_sequence(player),
        }
        self.selected_choice_index = None;
        self.dirty = true;
    }

    /// The script has ended: settle the quest step, the final time and place, and hand the
    /// collected outcome to the reveal.
    pub(crate) fn finish_sequence(&mut self, player: &mut Player) {
        self.dialogue = None;
        if let Some(sequence) = &self.current_dialogue_sequence {
            // Keep the final frame available as a backdrop while the outcome cards play.
            self.current_dialogue_index = self
                .current_dialogue_index
                .min(sequence.dialogues.len().saturating_sub(1));
        }

        if self.play_quest_dialogue {
            let quest_id = player.active_quest_id.unwrap_or(player.main_story_progress);
            increase_progress(
                player,
                self.quest_character.clone(),
                quest_id,
                self.quest_item_id,
            );
            player.active_quest_id = None;
            player.in_quest_story_progress = None;
        }

        if let Some((building, location)) = self.flow.final_location.clone() {
            player.building = building;
            player.location = location;
        }
        if let Some(time) = self.flow.final_time.take() {
            player.time = time;
        }

        self.begin_outcome_reveal(player);
    }

    pub(crate) fn begin_outcome_reveal(&mut self, player: &mut Player) {
        let Some(reveal) = std::mem::take(&mut self.outcome).into_reveal() else {
            self.finish_outcome_reveal(player);
            return;
        };
        self.outcome_reveal = Some(reveal);
        // Exit first. MainState takes ownership of the reveal before replacing this state, so
        // World/TileMap becomes the live background and input target beneath the modal overlay.
        self.finish_outcome_reveal(player);
    }

    pub(crate) fn finish_outcome_reveal(&mut self, player: &mut Player) {
        self.requested_state = Some(GameStateType::World);
        player.in_dialogue = false;
        self.dirty = true;
    }

    #[allow(dead_code)] // Convenience constructor retained for embedders without a launch override.
    pub fn new(
        player: &mut Player,
        saved_dialogue: Option<SavedDialogue>,
    ) -> GameResult<DialogueState> {
        Self::new_with_launch(player, saved_dialogue, None)
    }

    pub fn new_with_launch(
        player: &mut Player,
        saved_dialogue: Option<SavedDialogue>,
        launch: Option<DialogueLaunch>,
    ) -> GameResult<DialogueState> {
        // Get command line arguments

        let dev_mode = player.dev_mode;
        let quest_dialogue = match &launch {
            Some(DialogueLaunch::Quest(quest)) => Some(quest.clone()),
            Some(DialogueLaunch::DialogueId(_))
            | Some(DialogueLaunch::Ambient(_))
            | Some(DialogueLaunch::Script(_)) => None,
            Some(DialogueLaunch::Leave) => None,
            None => check_active_quest(player, &player.building, &player.location, &player.time),
        };
        let mut play_quest_dialogue = false;
        let mut quest_character = String::new();
        if let Some(quest_dialogue) = quest_dialogue.as_ref() {
            player.active_quest_id = Some(quest_dialogue.quest_id);
            player.in_quest_story_progress = Some(quest_dialogue.quest_item_id);
            quest_character = quest_dialogue.quest_main_character.clone();
            play_quest_dialogue = true;
        }

        let mut quest_item_id = 0;

        // Load location specific dialogue sequence from file

        let mut movie_scenes: Vec<MoviePlaying> = Vec::new();

        let (dialogue_path, mut initial_dialogue) = if let Some(saved) = saved_dialogue.as_ref() {
            if saved.saved_quest_item_id.is_some() {
                quest_item_id = saved.saved_quest_item_id.unwrap();
                if player.active_quest_id.is_none() {
                    return Err(ggez::GameError::CustomError(
                        "saved quest dialogue is missing its active quest id".to_string(),
                    ));
                }
                player.in_quest_story_progress = Some(quest_item_id);
                play_quest_dialogue = true;
                if saved.saved_quest_character.is_some() {
                    quest_character = saved.saved_quest_character.as_ref().unwrap().clone();
                }
            }
            // Saves store the script path as it was spelled when saving (older saves always say
            // resources/...); map it onto the current game root.
            let dialogue_path = crate::paths::resolve_saved_game_path(&saved.dialogue_file_path);
            (
                dialogue_path.clone(),
                DialogueSequence::from_file(&dialogue_path, player, &mut movie_scenes)?,
            )
        } else if let Some(DialogueLaunch::DialogueId(id)) = &launch {
            let dialogue_path =
                crate::interactions::dialogue_id_path(id).map_err(ggez::GameError::CustomError)?;
            (
                dialogue_path.clone(),
                DialogueSequence::from_file(&dialogue_path, player, &mut movie_scenes)?,
            )
        } else if let Some(DialogueLaunch::Script(path)) = &launch {
            (
                path.clone(),
                DialogueSequence::from_file(path, player, &mut movie_scenes)?,
            )
        } else if let Some(DialogueLaunch::Ambient(character)) = &launch {
            let dialogue_path = crate::interactions::ambient_dialogue_path(player, character);
            (
                dialogue_path.clone(),
                DialogueSequence::from_file(&dialogue_path, player, &mut movie_scenes)?,
            )
        } else if matches!(launch, Some(DialogueLaunch::Leave)) {
            return Err(ggez::GameError::CustomError(
                "leave interaction cannot launch dialogue".to_string(),
            ));
        } else if play_quest_dialogue {
            quest_item_id = player.in_quest_story_progress.unwrap();
            let dialogue_path = crate::game_config::quest_dialogue(
                &quest_character,
                player.active_quest_id.unwrap(),
                quest_item_id,
            );
            (
                dialogue_path.clone(),
                DialogueSequence::from_file(&dialogue_path, player, &mut movie_scenes)?,
            )
        } else {
            let dialogue_path =
                crate::interactions::ambient_dialogue_path(player, &player.active_dialogue);
            (
                dialogue_path.clone(),
                DialogueSequence::from_file(&dialogue_path, player, &mut movie_scenes)?,
            )
        };

        if initial_dialogue.dialogues.is_empty() {
            return Err(ggez::GameError::CustomError(format!(
                "{} contains no dialogue instructions",
                dialogue_path
            )));
        }

        // A resumed save continues where it was; its effects so far are already in the player.
        let mut resolved = match &saved_dialogue {
            Some(saved) => {
                let resolved = resolve_saved_dialogue(&initial_dialogue, saved);
                if let Some(note) = &resolved.recovery_note {
                    log::warn!("{}: {}", dialogue_path, note);
                }
                resolved
            }
            None => ResolvedSave::default(),
        };
        let resolved_call_stack = std::mem::take(&mut resolved.call_stack);

        // A fresh start that takes resources the player cannot pay before any branch is
        // reached is turned away with a single line instead.
        if saved_dialogue.is_none() {
            if let Some(shortfall) = upfront_shortfall(&initial_dialogue.dialogues, player) {
                initial_dialogue.dialogues = vec![unaffordable_line(&shortfall, player.time)];
                play_quest_dialogue = false;
                player.active_quest_id = None;
                player.in_quest_story_progress = None;
            }
        }

        let current_dialogue_index = resolved
            .current_index
            .min(initial_dialogue.dialogues.len() - 1);

        let buttons = crate::game_config::get()
            .presentation
            .dialogue_toolbar
            .iter()
            .filter_map(|configured| {
                ButtonAction::from_config_id(&configured.id).map(|action| Button {
                    text: crate::ui_text::get_or(
                        &format!("toolbar_{}", configured.id),
                        &configured.label,
                    ),
                    rect: graphics::Rect::new(0.0, 0.0, 100.0, 40.0), // Position will be set in draw
                    action,
                    hovered: false,
                })
            })
            .collect();

        let initial_background = if initial_dialogue.dialogues[current_dialogue_index]
            .background
            .is_some()
        {
            initial_dialogue.dialogues[current_dialogue_index]
                .background
                .clone()
        } else {
            None
        };

        let (updated_location, updated_building, updated_time) = (
            initial_dialogue.dialogues[current_dialogue_index]
                .new_location
                .clone(),
            initial_dialogue.dialogues[current_dialogue_index]
                .new_building
                .clone(),
            Some(initial_dialogue.dialogues[current_dialogue_index].time),
        );

        // A save can resume after several music directives. Reconstruct the last cue that would
        // have been active at this point instead of replaying only the first line's directive.
        let music_change = music_at_or_before(&initial_dialogue.dialogues, current_dialogue_index);
        let pending_audio_commands = initial_dialogue.dialogues[current_dialogue_index]
            .audio
            .clone();
        let changing_name = is_text_change(&initial_dialogue.dialogues[current_dialogue_index]);
        let compiled_source_stamps = source_stamps(&initial_dialogue.source_files);
        let initial_scene_fade = initial_dialogue_scene_fade(
            initial_dialogue.dialogues[current_dialogue_index].movie_scene,
        );

        let mut state = DialogueState {
            dialogue: Some(
                initial_dialogue.dialogues[current_dialogue_index]
                    .text
                    .clone(),
            ),
            current_dialogue_sequence: Some(initial_dialogue),
            current_dialogue_index,
            dialogue_file_path: dialogue_path,
            buttons,
            requested_state: None,
            dev_mode,
            pending_audio_commands,
            quest_character,
            play_quest_dialogue,
            last_displayed_characters: None,
            last_displayed_characters_fading: None,
            quest_item_id,
            updated_location,
            updated_building,
            updated_time,
            movie_scenes: if !movie_scenes.is_empty() {
                Some(movie_scenes)
            } else {
                None
            },
            play_movie_scene: None,
            background: initial_background,
            outcome: saved_dialogue
                .as_ref()
                .map(|saved| saved.outcome.clone())
                .unwrap_or_default(),
            flow: saved_dialogue
                .as_ref()
                .map(|saved| saved.flow.clone())
                .unwrap_or_default(),
            changing_name,
            input_time: 0.0,
            display_input_cursor: false,
            stop_playing_movie: false,
            dirty: false,
            music_change,
            scene_fade: initial_scene_fade,
            scene_fade_timing: None,
            transition_from_dialogue_index: None,
            cutaway_elapsed: 0.0,
            dialogue_text_fade: None,
            selected_choice_index: None,
            compiled_source_stamps,
            reload_check_timer: 0.0,
            script_error: None,
            call_stack: resolved_call_stack,
            history: Vec::new(),
            choice_hover_rects: Vec::new(),
            auto_advance_timer: 0.0,
            voice_playing: false,
            wheel_accumulator: 0.0,
            backlog: Vec::new(),
            backlog_open: false,
            backlog_scroll: 0,
            reveal_elapsed: 0.0,
            reveal_skip: false,
            // The layout editor is part of both the general --dev mode and the narrower
            // --dialogue mode. Previously it only checked dialogue_dev_mode, so --dev showed
            // the older developer UI while clicks still advanced the conversation.
            dialogue_layout_dev_mode: player.dev_mode || player.dialogue_dev_mode,
            dialogue_dev_selection: None,
            dialogue_dev_dragging: false,
            dialogue_dev_name_rect: None,
            dialogue_dev_text_rect: None,
            menu_request: None,
            outcome_reveal: None,
        };
        if saved_dialogue.is_none() {
            // Arriving at the first line runs the directives written before it.
            match state
                .with_flow(player, |dialogues, player, call_stack, apply| {
                    arrive(dialogues, CallFrame::line(0), player, call_stack, apply)
                })
                .flatten()
            {
                Some(first) if first != state.current_dialogue_index => {
                    state.current_dialogue_index = first;
                    state.refresh_presented_line(player);
                }
                Some(_) => {}
                None => {
                    state.finish_sequence(player);
                    return Ok(state);
                }
            }
        } else {
            // Saves from before effects ran as the reader passed them still owe what the old
            // runtime would have granted at the end for lines already read.
            for effect in std::mem::take(&mut resolved.legacy_effects) {
                state.apply_effect(&effect, player);
            }
        }

        if let Some(dialogue_sequence) = &state.current_dialogue_sequence {
            let dialogue = &dialogue_sequence.dialogues[current_dialogue_index];
            if let Some(movie_scene_index) = dialogue.movie_scene {
                state.play_movie_scene = Some(movie_scene_index);
            }
        }

        Ok(state)
    }

    pub fn asset_paths_ahead(
        &self,
        instruction_count: usize,
        day_background_overrides: &[String],
    ) -> Vec<String> {
        let mut paths = std::collections::HashSet::new();
        let Some(sequence) = &self.current_dialogue_sequence else {
            return Vec::new();
        };
        for dialogue in sequence
            .dialogues
            .iter()
            .skip(self.current_dialogue_index)
            .take(instruction_count)
        {
            paths.extend(dialogue_asset_paths(dialogue, day_background_overrides));
        }
        paths.into_iter().collect()
    }

    pub fn audio_paths_ahead(&self, instruction_count: usize) -> Vec<String> {
        let Some(sequence) = &self.current_dialogue_sequence else {
            return Vec::new();
        };
        let mut paths = std::collections::HashSet::new();
        for dialogue in sequence
            .dialogues
            .iter()
            .skip(self.current_dialogue_index)
            .take(instruction_count)
        {
            paths.extend(dialogue.audio.iter().filter_map(|command| match command {
                AudioCommand::PlayVoice { path, .. } | AudioCommand::PlaySfx { path, .. } => {
                    Some(path.clone())
                }
                _ => None,
            }));
            if let Some(track) = dialogue
                .movie_scene
                .and_then(|index| {
                    self.movie_scenes
                        .as_ref()
                        .and_then(|movies| movies.get(index))
                })
                .and_then(MoviePlaying::audio)
            {
                paths.insert(track.path.clone());
            }
        }
        paths.into_iter().collect()
    }

    pub(crate) fn update_current_dialogue(&mut self, ctx: &mut Context) -> GameResult {
        if self.dialogue_dev_selection.is_some() {
            return Ok(());
        }

        let mut should_save = false;

        // Skip image adjustments if we're editing text

        // First, check if we have a dialogue sequence and get the current values
        if let Some(dialogue_sequence) = &mut self.current_dialogue_sequence {
            let current_dialogue = &mut dialogue_sequence.dialogues[self.current_dialogue_index];

            // Handle image scaling with + and - keys
            if ctx.keyboard.is_key_pressed(KeyCode::W) {
                current_dialogue.image_scale += 0.01;
            }
            if ctx.keyboard.is_key_pressed(KeyCode::S) {
                current_dialogue.image_scale -= 0.01;
            }

            // Handle image position with arrow keys
            if ctx.keyboard.is_key_pressed(KeyCode::Left) {
                current_dialogue.image_offset_x -= 10.0;
            }
            if ctx.keyboard.is_key_pressed(KeyCode::Right) {
                current_dialogue.image_offset_x += 10.0;
            }
            if ctx.keyboard.is_key_pressed(KeyCode::Up) {
                current_dialogue.image_offset_y -= 10.0;
            }
            if ctx.keyboard.is_key_pressed(KeyCode::Down) {
                current_dialogue.image_offset_y += 10.0;
            }

            // Check if we should save
            if ctx.keyboard.is_key_pressed(KeyCode::S) {
                should_save = true;
            }

            // Save changes if needed
            if should_save {
                log::trace!("image scale: {:?}", current_dialogue.image_scale);
                log::trace!("image offset x: {:?}", current_dialogue.image_offset_x);
                log::trace!("image offset y: {:?}", current_dialogue.image_offset_y);
            }
        }

        Ok(())
    }

    pub(crate) fn move_selected_dialogue_element(&mut self, dx_ratio: f32, dy_ratio: f32) {
        let Some(selection) = self.dialogue_dev_selection else {
            return;
        };
        let current_dialogue = self
            .current_dialogue_sequence
            .as_ref()
            .and_then(|sequence| sequence.dialogues.get(self.current_dialogue_index));
        let style = current_dialogue
            .map(|dialogue| dialogue.dialogue_box_style)
            .unwrap_or(DialogueBoxStyle::DRAWN);
        let current_text_is_centered = current_dialogue.is_some_and(|dialogue| {
            crate::game_config::is_narrator(&dialogue.name)
                || crate::game_config::is_player_thought(&dialogue.name)
        });
        crate::settings::update_developer_config(|config| {
            let layout = configured_dialogue_layout_mut(config, style);
            match selection {
                DialogueDevSelection::Name => {
                    layout.name_padding_left_ratio += dx_ratio;
                    layout.name_top_offset_ratio += dy_ratio;
                }
                DialogueDevSelection::Text => {
                    if current_text_is_centered {
                        layout.centered_text_x_offset_ratio += dx_ratio;
                    } else {
                        layout.text_padding_left_ratio += dx_ratio;
                    }
                    layout.text_top_offset_ratio += dy_ratio;
                }
            }
        });
        self.dirty = true;
    }

    pub(crate) fn scale_selected_dialogue_font(&mut self, delta: f32) {
        let Some(selection) = self.dialogue_dev_selection else {
            return;
        };
        let style = self
            .current_dialogue_sequence
            .as_ref()
            .and_then(|sequence| sequence.dialogues.get(self.current_dialogue_index))
            .map(|dialogue| dialogue.dialogue_box_style)
            .unwrap_or(DialogueBoxStyle::DRAWN);
        crate::settings::update_developer_config(|config| {
            let layout = configured_dialogue_layout_mut(config, style);
            let size = match selection {
                DialogueDevSelection::Name => &mut layout.name_font_size_ratio,
                DialogueDevSelection::Text => &mut layout.text_font_size_ratio,
            };
            *size = (*size + delta).max(0.005);
        });
        self.dirty = true;
    }

    // Back: undo the last step. The player, the $call stack and the collected outcome return to
    // what they were before the line was left, so any `$set`, effect or choice consequence
    // applied on the way is undone with it.
    pub(crate) fn go_back_dialogue(&mut self, player: &mut Player) -> GameResult {
        let leaving_cutaway = self
            .current_dialogue_sequence
            .as_ref()
            .and_then(|sequence| sequence.dialogues.get(self.current_dialogue_index))
            .is_some_and(|dialogue| dialogue.cutaway);
        let Some(entry) = self.history.pop() else {
            // No trail (for example right after loading a save): step back only onto a line that
            // plainly leads here, without undoing anything.
            let Some(sequence) = &self.current_dialogue_sequence else {
                return Ok(());
            };
            let current = self.current_dialogue_index;
            let previous_falls_through = current
                .checked_sub(1)
                .and_then(|previous| sequence.dialogues.get(previous))
                .is_some_and(|previous| {
                    previous.option_of.is_none()
                        && previous.choice_menu.is_none()
                        && previous.jumps.is_empty()
                        && sequence.dialogues[current].option_of.is_none()
                });
            if previous_falls_through {
                self.backlog.pop();
                self.current_dialogue_index = current - 1;
                self.reset_reveal();
                self.present_after_back(leaving_cutaway, player);
            }
            return Ok(());
        };
        self.current_dialogue_index = entry.index;
        *player = entry.player;
        self.call_stack = entry.call_stack;
        self.outcome = entry.outcome;
        self.flow = entry.flow;
        self.backlog.truncate(entry.backlog_len);
        self.selected_choice_index = None;
        self.reset_reveal();
        self.present_after_back(leaving_cutaway, player);
        Ok(())
    }

    fn present_after_back(&mut self, leaving_cutaway: bool, player: &mut Player) {
        self.play_movie_scene = None;
        self.transition_from_dialogue_index = None;
        let Some(current_dialogue) = self
            .current_dialogue_sequence
            .as_ref()
            .and_then(|sequence| sequence.dialogues.get(self.current_dialogue_index))
        else {
            return;
        };
        if leaving_cutaway || current_dialogue.cutaway {
            let config = &crate::game_config::get().presentation.cutaway;
            // Backward navigation cannot use the forward fade's "previous index" lookup. Start at
            // black and reveal the destination instead, avoiding a flash of the line before the
            // actual destination while leaving or revisiting a cutaway.
            self.scene_fade = Some(1.0);
            self.scene_fade_timing = Some((0.0, config.fade_in_seconds));
            self.dialogue_text_fade = None;
        }
        self.refresh_presented_line(player);
    }

    // Shows the line at the current index as it is, without a forward transition: its text,
    // backdrop, movie, location, time, audio and the music cue active at that point.
    pub(crate) fn refresh_presented_line(&mut self, player: &mut Player) {
        let Some(sequence) = &self.current_dialogue_sequence else {
            return;
        };
        let Some(current_dialogue) = sequence.dialogues.get(self.current_dialogue_index) else {
            return;
        };
        // Backward navigation must restore the cue that was active historically, even when the
        // destination line does not itself carry a $music directive.
        self.music_change = music_at_or_before(&sequence.dialogues, self.current_dialogue_index);
        self.changing_name = is_text_change(current_dialogue);
        self.dialogue = Some(current_dialogue.text.clone());
        self.background = current_dialogue.background.clone();
        if current_dialogue.movie_scene.is_some() {
            self.play_movie_scene = current_dialogue.movie_scene;
            self.stop_playing_movie = false;
        } else {
            self.stop_playing_movie = true;
        }
        if let Some(new_location) = &current_dialogue.new_location {
            self.updated_location = Some(new_location.clone());
        }
        if let Some(new_building) = &current_dialogue.new_building {
            self.updated_building = Some(new_building.clone());
        }
        self.updated_time = Some(current_dialogue.time);
        player.time = current_dialogue.time;
        self.pending_audio_commands = current_dialogue.audio.clone();
        self.dirty = true;
    }

    // Record the line at `index` in the history overlay (plain text, placeholders resolved).
    // Stable identity of the line at `index` for the persistent seen-text history, anchored to
    // the nearest $label exactly like the save system's choice anchors. None for choice menus
    // (their options are tracked separately when picked).
    pub(crate) fn line_seen_id(&self, index: usize) -> Option<u64> {
        let sequence = self.current_dialogue_sequence.as_ref()?;
        let dialogue = sequence.dialogues.get(index)?;
        if dialogue.choice_menu.is_some() {
            return None;
        }
        let (label, offset) = legacy_anchor(&sequence.dialogues, index);
        Some(crate::seen_history::line_id(
            &self.dialogue_file_path,
            label.as_deref(),
            offset,
            &dialogue.name,
            &dialogue.text,
        ))
    }

    pub(crate) fn push_backlog_entry(&mut self, index: usize, player: &Player) {
        let Some(sequence) = &self.current_dialogue_sequence else {
            return;
        };
        let Some(dialogue) = sequence.dialogues.get(index) else {
            return;
        };
        if dialogue.cutaway {
            return;
        }
        append_backlog(&mut self.backlog, dialogue, player);
    }

    // A new line just appeared: restart the typewriter reveal and the auto-advance timer.
    pub(crate) fn reset_reveal(&mut self) {
        self.reveal_elapsed = 0.0;
        self.reveal_skip = false;
        self.auto_advance_timer = 0.0;
        self.cutaway_elapsed = 0.0;
    }

    pub fn presented_building(&self) -> Option<&str> {
        self.current_dialogue_sequence
            .as_ref()
            .and_then(|sequence| sequence.dialogues.get(self.current_dialogue_index))
            .and_then(|dialogue| dialogue.new_building.as_deref())
    }

    pub fn presented_location(&self) -> Option<&str> {
        let dialogue = self
            .current_dialogue_sequence
            .as_ref()?
            .dialogues
            .get(self.current_dialogue_index)?;
        if dialogue.cutaway {
            Some(
                crate::game_config::get()
                    .world_rules
                    .default_entry_location
                    .as_str(),
            )
        } else {
            dialogue.new_location.as_deref()
        }
    }

    pub fn presented_time(&self) -> Option<u8> {
        self.current_dialogue_sequence
            .as_ref()?
            .dialogues
            .get(self.current_dialogue_index)
            .map(|dialogue| dialogue.time)
    }

    pub fn presented_ambience_enabled(&self) -> bool {
        self.current_dialogue_sequence
            .as_ref()
            .and_then(|sequence| sequence.dialogues.get(self.current_dialogue_index))
            .is_none_or(|dialogue| dialogue.ambience_enabled)
    }

    pub fn presented_ambience_sound_override(&self) -> Option<&str> {
        self.current_dialogue_sequence
            .as_ref()
            .and_then(|sequence| sequence.dialogues.get(self.current_dialogue_index))
            .and_then(|dialogue| dialogue.ambience_sound_override.as_deref())
    }

    pub fn presented_music(&self) -> Option<MusicType> {
        let sequence = self.current_dialogue_sequence.as_ref()?;
        music_at_or_before(&sequence.dialogues, self.current_dialogue_index)
    }

    // True once the current line's text is fully on screen (always true when the typewriter
    // reveal is off or was skipped with a click).
    pub(crate) fn reveal_complete(&self, player: &Player) -> bool {
        let speed = crate::settings::settings().text_speed;
        if speed <= 0.0 || self.reveal_skip {
            return true;
        }
        let Some(sequence) = &self.current_dialogue_sequence else {
            return true;
        };
        let Some(dialogue) = sequence.dialogues.get(self.current_dialogue_index) else {
            return true;
        };
        if dialogue.text.is_empty() {
            return true;
        }
        let text = replace_text_placeholders(&dialogue.text, player);
        let segments = crate::script_text::parse_text_tags(&text);
        self.reveal_elapsed >= crate::script_text::reveal_duration(&segments, speed)
    }

    pub fn advance_dialogue(&mut self, player: &mut Player) -> GameResult {
        // A $change_name line cannot be committed with only whitespace. Normalize the accepted
        // value here as well as checking in the input handlers, since other paths can call this
        // method directly.
        let normalized_name_change = self
            .current_dialogue_sequence
            .as_ref()
            .and_then(|sequence| sequence.dialogues.get(self.current_dialogue_index))
            .and_then(|dialogue| {
                is_text_change(dialogue).then(|| normalize_name_change_input(&dialogue.name))
            });
        if let Some(name) = normalized_name_change {
            let Some(name) = name else {
                return Ok(());
            };
            if let Some(dialogue) = self
                .current_dialogue_sequence
                .as_mut()
                .and_then(|sequence| sequence.dialogues.get_mut(self.current_dialogue_index))
            {
                dialogue.name = name;
            }
        }

        self.play_movie_scene = None;
        self.push_backlog_entry(self.current_dialogue_index, player);
        // Advancing past a line means the player has read it: record it in the persistent
        // seen-text history that powers "skip stops at unseen text".
        if let Some(id) = self.line_seen_id(self.current_dialogue_index) {
            crate::seen_history::mark_line_seen(id);
        }
        self.reset_reveal();
        let Some(sequence) = &self.current_dialogue_sequence else {
            return Ok(());
        };
        let previous_dialogue_index = self.current_dialogue_index;
        let leaving = &sequence.dialogues[previous_dialogue_index];
        self.last_displayed_characters = leaving.displayed_characters.clone();
        self.last_displayed_characters_fading = Some(0.0);
        let name_change = leaving
            .name_change
            .clone()
            .map(|key| (key, leaving.name.clone()));
        let word_change = leaving
            .word_change
            .clone()
            .map(|key| (key, leaving.name.clone()));

        // Rollback point first, so Back also undoes a name typed on this line.
        self.push_history(player);
        if let Some((key, value)) = name_change {
            alter_player_names(player, &key, &value);
        }
        if let Some((key, value)) = word_change {
            alter_player_words(player, &key, &value);
        }
        self.transition_from_dialogue_index = Some(previous_dialogue_index);

        match self.walk_forward(player) {
            None => self.finish_sequence(player),
            Some(next) => {
                self.current_dialogue_index = next;
                self.present_forward_transition(previous_dialogue_index, player);
            }
        }
        Ok(())
    }

    // Leaves the current line and arrives at the next without recording a rollback point.
    /// On a `$minigame`/`$screen` line: steps past it and returns the screen to hand over to.
    pub(super) fn take_handoff(&mut self, player: &mut Player) -> Option<GameStateType> {
        let handoff = self
            .current_dialogue_sequence
            .as_ref()?
            .dialogues
            .get(self.current_dialogue_index)?
            .handoff
            .clone()?;
        match self.walk_forward(player) {
            Some(next) => self.current_dialogue_index = next,
            // The script ends here: resume one past the end, which finishes it.
            None => self.current_dialogue_index += 1,
        }
        Some(match handoff {
            Handoff::MiniGame(game) => GameStateType::MiniGame {
                game,
                options: MiniGameOptions {
                    allow_escape_to_world: false,
                    return_to: MiniGameReturnTarget::Dialogue,
                },
            },
            Handoff::Screen(name) => GameStateType::Custom(name),
        })
    }

    fn walk_forward(&mut self, player: &mut Player) -> Option<usize> {
        let current = self.current_dialogue_index;
        self.with_flow(player, |dialogues, player, call_stack, apply| {
            let destination = leave_line(dialogues, current, player, call_stack, apply);
            arrive(dialogues, destination, player, call_stack, apply)
        })
        .flatten()
    }

    // The reader moved forward from `previous_dialogue_index` to the current line: decide the
    // fades, music, backdrop, movie and audio of the transition.
    pub(crate) fn present_forward_transition(
        &mut self,
        previous_dialogue_index: usize,
        player: &mut Player,
    ) {
        let Some(dialogue_sequence) = &self.current_dialogue_sequence else {
            return;
        };
        let current_dialogue = &dialogue_sequence.dialogues[self.current_dialogue_index];
        let previous_dialogue = &dialogue_sequence.dialogues[previous_dialogue_index];

        if let Some(names) = &current_dialogue.name_reveal {
            for name in names {
                player.known_characters.insert(name.clone().to_lowercase());
            }
        }

        if self.current_dialogue_index + 1 < dialogue_sequence.dialogues.len() {
            if current_dialogue.cutaway || previous_dialogue.cutaway {
                self.dialogue_text_fade = None;
            } else if crate::game_config::is_narrator(&current_dialogue.name)
                || crate::game_config::is_narrator(&previous_dialogue.name)
            {
                self.dialogue_text_fade = Some(0.0);
            } else {
                self.dialogue_text_fade = None;
            }

            if current_dialogue.scene_image.is_some() || previous_dialogue.scene_image.is_some() {
                if current_dialogue.scene_image == previous_dialogue.scene_image {
                    self.scene_fade = None;
                } else {
                    self.scene_fade = Some(0.0);
                }
            } else {
                self.scene_fade = None;
            }
        }

        // A `$location` changes the backdrop even when neither line has a `$scene` or
        // movie. Treat it as a scene transition so the old location remains visible
        // during fade-out and the new one can be installed at black.
        if dialogue_location_changed(previous_dialogue, current_dialogue) {
            self.scene_fade = Some(0.0);
        }

        if current_dialogue.music_change.is_some() {
            self.music_change = current_dialogue.music_change.clone();
        } else {
            self.music_change = None;
        }

        if current_dialogue.background.is_some() {
            self.background = Some(current_dialogue.background.clone().unwrap());
        } else {
            self.background = None;
        }

        if self.scene_fade.is_none()
            && (current_dialogue.movie_scene.is_some() || previous_dialogue.movie_scene.is_some())
        {
            let mut same_movie = false;

            // Only compare if both have a movie scene
            if let (Some(curr_idx), Some(prev_idx)) =
                (current_dialogue.movie_scene, previous_dialogue.movie_scene)
            {
                // Safely access the movie scenes vector
                if let Some(scenes) = &self.movie_scenes {
                    if scenes[curr_idx].paths() == scenes[prev_idx].paths() {
                        same_movie = true;
                    }
                }
            }

            if same_movie {
                self.scene_fade = None;
            } else {
                self.scene_fade = Some(0.0);
            }
        }

        if (current_dialogue.cutaway || previous_dialogue.cutaway)
            && current_dialogue.scene_image != previous_dialogue.scene_image
            && self.scene_fade.is_none()
        {
            self.scene_fade = Some(0.0);
        }
        if self.scene_fade.is_some() && (current_dialogue.cutaway || previous_dialogue.cutaway) {
            let config = &crate::game_config::get().presentation.cutaway;
            self.scene_fade_timing = Some((config.fade_out_seconds, config.fade_in_seconds));
        } else {
            self.scene_fade_timing = None;
        }

        if current_dialogue.movie_scene.is_some() {
            // if self.scene_fade.is_none() {
            //     if self.play_movie_scene != current_dialogue.movie_scene {
            //         self.scene_fade = Some(0.0);
            //     }
            // }

            self.play_movie_scene = current_dialogue.movie_scene;
            self.stop_playing_movie = false;
        } else {
            self.stop_playing_movie = true;
        }

        self.dialogue = Some(current_dialogue.text.clone());

        if let Some(new_location) = &current_dialogue.new_location {
            self.updated_location = Some(new_location.clone());
        }
        if let Some(new_building) = &current_dialogue.new_building {
            self.updated_building = Some(new_building.clone());
        }
        self.updated_time = Some(current_dialogue.time);
        player.time = current_dialogue.time;

        self.changing_name = is_text_change(current_dialogue);

        self.pending_audio_commands = current_dialogue.audio.clone();
    }

    // Dev-mode hot reload: recompile when the root script or any transitive include changes.
    // Parse errors are stored in script_error (drawn on screen) instead of crashing.
    // Reward/consequence metadata from the re-parse is deliberately discarded — reloading a
    // script mid-scene must not grant items or stats again.
    pub(crate) fn check_script_hot_reload(&mut self, ctx: &mut Context, player: &Player) {
        self.reload_check_timer += ctx.time.delta().as_secs_f32();
        if self.reload_check_timer < 0.5 {
            return;
        }
        self.reload_check_timer = 0.0;

        let observed = source_stamps(
            &self
                .compiled_source_stamps
                .iter()
                .map(|stamp| stamp.path.clone())
                .collect::<Vec<_>>(),
        );
        if observed == self.compiled_source_stamps {
            return;
        }
        self.compiled_source_stamps = observed;

        let mut movie_scenes: Vec<MoviePlaying> = Vec::new();
        match DialogueSequence::from_file(&self.dialogue_file_path, player, &mut movie_scenes) {
            Ok(sequence) => {
                self.compiled_source_stamps = source_stamps(&sequence.source_files);
                // Find the line on screen in the edited script by its label anchor.
                let anchor = self
                    .current_dialogue_sequence
                    .as_ref()
                    .map(|old| anchor_for(&old.dialogues, self.current_dialogue_index))
                    .unwrap_or_default();
                self.current_dialogue_index = resolve_anchor(&sequence.dialogues, &anchor)
                    .unwrap_or(self.current_dialogue_index)
                    .min(sequence.dialogues.len().saturating_sub(1));
                // Return points and the rollback trail refer to the old script's lines; an edit
                // can move every one of them, so start fresh rather than land somewhere unrelated.
                self.call_stack.clear();
                self.history.clear();
                self.transition_from_dialogue_index = None;
                self.movie_scenes = if movie_scenes.is_empty() {
                    None
                } else {
                    Some(movie_scenes)
                };
                self.current_dialogue_sequence = Some(sequence);
                self.script_error = None;
                self.dirty = true;
                log::info!("hot-reloaded dialogue script: {}", self.dialogue_file_path);
            }
            Err(err) => {
                self.script_error = Some(format!("{}: {}", self.dialogue_file_path, err));
                self.dirty = true;
                log::error!("script reload failed: {}", err);
            }
        }
    }

    // The choice index under a screen point, using the same rects the choices are drawn with
    // (draw_selected... in draw). Coordinate-based so real and synthesized clicks agree.
    // Returns the REAL option index (into the unfiltered menu), not the on-screen row.
    pub(crate) fn choice_index_at(
        &self,
        ctx: &Context,
        player: &Player,
        x: f32,
        y: f32,
    ) -> Option<usize> {
        let window_size = ctx.gfx.window().inner_size();
        let (viewport_width, viewport_height, offset_x, offset_y) =
            self.get_scaled_dimensions(window_size.width as f32, window_size.height as f32);
        let sequence = self.current_dialogue_sequence.as_ref()?;
        let current_dialogue = sequence.dialogues.get(self.current_dialogue_index)?;
        let choice_menu = current_dialogue.choice_menu.as_ref()?;
        let visible = visible_option_indices(choice_menu, player);

        let choice_height = viewport_height * 0.08;
        let spacing = viewport_height * 0.02;
        let total_height = visible.len() as f32 * (choice_height + spacing);
        let start_y = offset_y + (viewport_height - total_height) / 2.0;
        for (row, &option_index) in visible.iter().enumerate() {
            let choice_y = start_y + row as f32 * (choice_height + spacing);
            let rect = graphics::Rect::new(
                offset_x + 0.05 * viewport_width,
                choice_y,
                viewport_width - 0.1 * viewport_width,
                choice_height,
            );
            if rect.contains([x, y]) {
                return Some(option_index);
            }
        }
        None
    }

    // True when leaving the current line would end the script. Evaluated on copies, so nothing
    // the line does is applied.
    pub fn skip_to_last_dialogue(&mut self, player: &mut Player) {
        let skip_settings = crate::settings::settings();
        self.reset_reveal();
        // Skip jumps to its landing line without the advance_dialogue presentation step, which
        // is what normally queues movie playback. Remember where we started so a movie landing
        // can be presented (with its fade) exactly like a normal transition would.
        let skip_start_index = self.current_dialogue_index;
        let starting_movie_scene = self
            .current_dialogue_sequence
            .as_ref()
            .and_then(|sequence| sequence.dialogues.get(skip_start_index))
            .and_then(|dialogue| dialogue.movie_scene);
        let mut steps = 0;
        loop {
            let Some(current_dialogue) = self
                .current_dialogue_sequence
                .as_ref()
                .and_then(|sequence| sequence.dialogues.get(self.current_dialogue_index))
                .cloned()
            else {
                break;
            };

            // Configurable stops: at the next choice menu (instead of picking randomly), and/or
            // at the next line that starts a movie scene. steps > 0 so skipping while already
            // standing on a movie line still moves past it.
            if skip_settings.skip_stops_at_choices && current_dialogue.choice_menu.is_some() {
                break;
            }
            if skip_settings.skip_stops_at_movies
                && steps > 0
                && current_dialogue.movie_scene.is_some()
            {
                break;
            }
            // Ren'Py-style "skip read text only": stop the moment we hit a line the player has
            // never actually read. steps > 0 so the line being displayed can still be left.
            if skip_settings.skip_stops_at_unseen
                && steps > 0
                && self
                    .line_seen_id(self.current_dialogue_index)
                    .is_some_and(|id| !crate::seen_history::is_line_seen(id))
            {
                break;
            }
            if is_text_change(&current_dialogue) {
                self.changing_name = true;
                break;
            }
            // The step cap guards against a backwards jump making skip loop forever.
            if steps > 10_000 {
                log::warn!("script: skip stopped after 10000 steps (jump loop?)");
                break;
            }

            if let Some(menu) = &current_dialogue.choice_menu {
                // Skip never makes story choices for a player. Developers (--dev, --dialogue)
                // who turn "skip stops at choices" off get a random pick among the options a
                // player could select, to sweep branches quickly.
                let developer = self.dev_mode || player.dev_mode || player.dialogue_dev_mode;
                if !developer {
                    break;
                }
                let selectable = selectable_option_indices(menu, player);
                if selectable.is_empty() {
                    break;
                }
                let option = selectable[rand::thread_rng().gen_range(0..selectable.len())];
                steps += 1;
                match self.choose_option(option, player) {
                    Some(next) => self.current_dialogue_index = next,
                    None => break,
                }
                continue;
            }

            steps += 1;
            append_backlog(&mut self.backlog, &current_dialogue, player);
            if let Some(names) = &current_dialogue.name_reveal {
                for name in names {
                    player.known_characters.insert(name.clone().to_lowercase());
                }
            }
            if let Some(new_location) = &current_dialogue.new_location {
                self.updated_location = Some(new_location.clone());
            }
            if let Some(new_building) = &current_dialogue.new_building {
                self.updated_building = Some(new_building.clone());
            }
            match self.step_forward(player) {
                Some(next) => {
                    self.current_dialogue_index = next;
                    if let Some(line) = self
                        .current_dialogue_sequence
                        .as_ref()
                        .and_then(|sequence| sequence.dialogues.get(next))
                    {
                        self.updated_time = Some(line.time);
                        player.time = line.time;
                    }
                }
                None => {
                    // That step ended the script. Skip stops on the final line instead of ending
                    // the dialogue mid-skip, so undo the step from the snapshot it just took
                    // (cheaper than probing every line on a cloned player first).
                    if let Some(entry) = self.history.pop() {
                        *player = entry.player;
                        self.call_stack = entry.call_stack;
                        self.outcome = entry.outcome;
                        self.flow = entry.flow;
                    }
                    self.backlog.pop();
                    break;
                }
            }
        }

        if let Some(line) = self
            .current_dialogue_sequence
            .as_ref()
            .and_then(|sequence| sequence.dialogues.get(self.current_dialogue_index))
        {
            self.dialogue = Some(line.text.clone());
            self.background = line.background.clone();
            self.pending_audio_commands = line.audio.clone();
            self.music_change = music_at_or_before(
                &self.current_dialogue_sequence.as_ref().unwrap().dialogues,
                self.current_dialogue_index,
            );
        }
        self.present_movie_on_skip_landing(starting_movie_scene, skip_start_index);
    }

    // Skip moves the index directly, bypassing advance_dialogue. Mirror what presenting the
    // landing line would do to the movie state: when it has a movie, queue it exactly like a
    // normal transition — fading into it (which also gives the decoder time to produce the
    // first frames) unless the same movie is already on screen. When it has none, stop a
    // still-running movie so it cannot keep looping behind the new line or choice menu.
    pub(crate) fn present_movie_on_skip_landing(
        &mut self,
        starting_movie_scene: Option<usize>,
        skip_start_index: usize,
    ) {
        let landing_movie_scene = self
            .current_dialogue_sequence
            .as_ref()
            .and_then(|sequence| sequence.dialogues.get(self.current_dialogue_index))
            .and_then(|dialogue| dialogue.movie_scene);
        let Some(landing_scene) = landing_movie_scene else {
            self.play_movie_scene = None;
            self.stop_playing_movie = true;
            // Fade out of the running movie just like advancing off a movie line would;
            // request_ui_change keeps the movie on screen until the fade-out completes.
            if starting_movie_scene.is_some() && self.scene_fade.is_none() {
                self.scene_fade = Some(0.0);
                self.scene_fade_timing = None;
                self.transition_from_dialogue_index = Some(skip_start_index);
            }
            return;
        };

        self.play_movie_scene = Some(landing_scene);
        self.stop_playing_movie = false;

        let same_movie = starting_movie_scene.is_some_and(|starting_scene| {
            self.movie_scenes.as_ref().is_some_and(|scenes| {
                match (scenes.get(starting_scene), scenes.get(landing_scene)) {
                    (Some(previous), Some(landing)) => previous.paths() == landing.paths(),
                    _ => false,
                }
            })
        });
        if !same_movie {
            self.scene_fade = Some(0.0);
            self.scene_fade_timing = None;
            self.transition_from_dialogue_index = Some(skip_start_index);
        }
    }

    pub fn take_menu_request(&mut self) -> Option<DialogueMenuRequest> {
        self.menu_request.take()
    }

    // (current instruction, total instructions, on a choice menu) — for the dev API state label.
    pub fn position_summary(&self) -> (usize, usize, bool) {
        match &self.current_dialogue_sequence {
            Some(sequence) => (
                self.current_dialogue_index,
                sequence.dialogues.len(),
                sequence
                    .dialogues
                    .get(self.current_dialogue_index)
                    .is_some_and(|d| d.choice_menu.is_some()),
            ),
            None => (0, 0, false),
        }
    }
}

// Resources a fresh start will take for certain: costs on the lines the reader passes before the
// first branch (a choice menu, a conditional jump, a `$call`). Returns the shortfall per
// resource when the player cannot pay them.
fn upfront_shortfall(dialogues: &[Dialogue], player: &Player) -> Option<Vec<(String, i64)>> {
    let mut costs: std::collections::BTreeMap<String, i64> = Default::default();
    let mut add_costs = |ops: &[LineOp]| {
        for op in ops {
            if let LineOp::Effect(effect) = op {
                for (id, amount) in effect.worst_case_costs() {
                    *costs.entry(id).or_default() += amount;
                }
            }
        }
    };
    let mut visited = std::collections::HashSet::new();
    let mut index = 0;
    while let Some(line) = dialogues.get(index) {
        if !visited.insert(index) || line.choice_menu.is_some() {
            break;
        }
        let arrival_branches = line.on_enter.iter().any(|op| matches!(op, LineOp::Jump(_)));
        add_costs(&line.on_enter);
        if arrival_branches {
            break;
        }
        add_costs(&line.on_leave);
        match line.jumps.first() {
            None => index += 1,
            Some(jump) if jump.condition.is_none() => match &jump.target {
                FlowTarget::Label(label) => {
                    match dialogues
                        .iter()
                        .position(|d| d.label.as_deref() == Some(label.as_str()))
                    {
                        Some(target) => index = target,
                        None => break,
                    }
                }
                FlowTarget::Index(target) => index = *target,
                FlowTarget::Call(_) | FlowTarget::Return => break,
            },
            Some(_) => break,
        }
    }
    let shortfall: Vec<(String, i64)> = costs
        .into_iter()
        .filter_map(|(id, cost)| {
            let after = player.resource(&id) + cost;
            let (minimum, _) = crate::game_config::resource_limits(&id);
            (after < minimum).then_some((id, minimum - after))
        })
        .collect();
    (!shortfall.is_empty()).then_some(shortfall)
}

// The single line shown instead of a scene the player cannot afford.
fn unaffordable_line(shortfall: &[(String, i64)], time: u8) -> Dialogue {
    let amounts: Vec<String> = shortfall
        .iter()
        .map(|(id, amount)| {
            let symbol = crate::game_config::find_resource(id)
                .map(|resource| resource.symbol.clone())
                .unwrap_or_default();
            if symbol.is_empty() {
                format!("{} {}", amount, crate::game_config::display_name(id))
            } else {
                format!("{}{}", symbol, amount)
            }
        })
        .collect();
    Dialogue {
        name: String::new(),
        character_emotion: String::new(),
        text: crate::ui_text::format("return_when_affordable", &[("amount", &amounts.join(", "))]),
        image_scale: 1.0,
        image_offset_x: 0.0,
        image_offset_y: 0.0,
        dialogue_box_style: DialogueBoxStyle::DRAWN,
        choice_menu: None,
        scene_image: None,
        cutaway: false,
        audio: Vec::new(),
        displayed_characters: None,
        new_location: None,
        new_building: None,
        time,
        movie_scene: None,
        background: None,
        name_change: None,
        word_change: None,
        music_change: None,
        ambience_enabled: true,
        ambience_sound_override: None,
        props: None,
        name_reveal: None,
        label: None,
        jumps: Vec::new(),
        on_leave: Vec::new(),
        on_enter: Vec::new(),
        option_of: None,
        handoff: None,
    }
}
