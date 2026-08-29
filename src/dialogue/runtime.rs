//! Runtime behaviour of a live dialogue: constructing a sequence, advancing and rewinding
//! through it, committing rewards, hot-reloading edited scripts and skipping ahead.

use super::*;

impl DialogueState {
    pub fn sticky_time_on_exit(&self) -> bool {
        self.current_dialogue_sequence
            .as_ref()
            .is_some_and(|sequence| sequence.sticky_time_on_exit)
    }

    pub(crate) fn commit_rewards(
        &mut self,
        player: &mut Player,
    ) -> (Vec<OutcomeEntry>, Vec<OutcomeEntry>) {
        let mut rng = rand::thread_rng();
        let mut random_entries = Vec::new();
        let mut summary_entries = Vec::new();

        if let Some(rewards) = &self.player_rewards {
            let before_money = player.player_stats.money;
            let before_elixer = player.player_stats.elixer;
            let mut totals: HashMap<String, (i64, f64)> = HashMap::new();
            for reward in rewards {
                let rolled = roll_reward(
                    &mut rng,
                    reward.amount,
                    &reward.randomization,
                    resource_random_defaults(&reward.id),
                );
                if rolled.randomized {
                    let resource = crate::game_config::get()
                        .presentation
                        .resources
                        .iter()
                        .find(|resource| resource.id.eq_ignore_ascii_case(&reward.id))
                        .expect("validated reward resource is missing");
                    let rarity = crate::game_config::reward_rarity(rolled.rarity_roll);
                    random_entries.push(OutcomeEntry {
                        label: display_reward_name(&reward.id),
                        amount: rolled.amount,
                        icon: resource.icon.clone(),
                        accent: resource.primary_color,
                        rarity: rarity.id.clone(),
                        rarity_color: rarity.color,
                        spin: rng.gen_range(-0.32..0.32),
                    });
                }
                let total = totals.entry(reward.id.to_ascii_lowercase()).or_default();
                total.0 += rolled.amount;
                total.1 = total.1.max(rolled.rarity_roll);
            }
            let resolved = PlayerStats {
                money: totals.get("money").map_or(0, |value| value.0),
                elixer: totals.get("elixer").map_or(0, |value| value.0),
                ..PlayerStats::default()
            };
            add_player_stats(&mut player.player_stats, &resolved);

            // Ledger entry for the bank app. The quest owner is the best context a script
            // reward has; label its money delta with that character's display name.
            let money_delta = player.player_stats.money - before_money;
            if money_delta != 0 {
                let label = crate::game_config::get()
                    .characters
                    .characters
                    .iter()
                    .find(|character| character.id.eq_ignore_ascii_case(&self.quest_character))
                    .map(|character| character.display_name.clone())
                    .unwrap_or_else(|| "Story".to_string());
                player.record_bank_transaction(money_delta, &label);
            }

            for (id, before, after) in [
                ("money", before_money, player.player_stats.money),
                ("elixer", before_elixer, player.player_stats.elixer),
            ] {
                let amount = after - before;
                if amount == 0 || !totals.contains_key(id) {
                    continue;
                }
                let resource = crate::game_config::get()
                    .presentation
                    .resources
                    .iter()
                    .find(|resource| resource.id.eq_ignore_ascii_case(id))
                    .expect("validated reward resource is missing");
                let rarity = crate::game_config::reward_rarity(totals[id].1);
                summary_entries.push(OutcomeEntry {
                    label: display_reward_name(id),
                    amount,
                    icon: resource.icon.clone(),
                    accent: resource.primary_color,
                    rarity: rarity.id.clone(),
                    rarity_color: rarity.color,
                    spin: rng.gen_range(-0.32..0.32),
                });
            }
        }

        if let Some(items) = &self.player_item_rewards {
            let before: HashMap<String, i32> = player
                .inventory
                .iter()
                .map(|item| (item.item.clone(), item.amount))
                .collect();
            add_player_items(&mut player.inventory, items);
            let rarity = crate::game_config::reward_rarity(0.0);
            for item in items {
                let old = before.get(&item.item).copied().unwrap_or(0);
                let new = player
                    .inventory
                    .iter()
                    .find(|owned| owned.item == item.item)
                    .map_or(0, |owned| owned.amount);
                let amount = (new - old) as i64;
                if amount == 0 {
                    continue;
                }
                summary_entries.push(OutcomeEntry {
                    label: item.item.clone(),
                    amount,
                    icon: "/ui/topright_icons/bag.png".to_string(),
                    accent: [0.82, 0.72, 0.48, 1.0],
                    rarity: rarity.id.clone(),
                    rarity_color: rarity.color,
                    spin: rng.gen_range(-0.32..0.32),
                });
            }
        }

        if let Some(consequences) = &self.consequences_rewards {
            let mut before = HashMap::new();
            let mut rarity_rolls: HashMap<(String, String), f64> = HashMap::new();
            let mut resolved = Vec::new();
            for consequence in consequences {
                let key = (
                    consequence.character.to_ascii_lowercase(),
                    consequence.stat.to_ascii_lowercase(),
                );
                if let Some(value) =
                    character_stat_value(player, &consequence.character, &consequence.stat)
                {
                    before.entry(key.clone()).or_insert(value);
                }
                let rolled = roll_reward(
                    &mut rng,
                    consequence.change as i64,
                    &consequence.randomization,
                    stat_random_defaults(&consequence.stat),
                );
                if rolled.randomized {
                    let presentation = crate::game_config::stat(&consequence.stat)
                        .expect("validated reward stat is missing");
                    let rarity = crate::game_config::reward_rarity(rolled.rarity_roll);
                    random_entries.push(OutcomeEntry {
                        label: format!(
                            "{} · {}",
                            display_reward_name(&consequence.character),
                            display_reward_name(&consequence.stat)
                        ),
                        amount: rolled.amount,
                        icon: crate::game_config::asset(
                            &crate::game_config::get()
                                .presentation
                                .assets
                                .stat_icon_template,
                            &consequence.stat,
                        ),
                        accent: presentation.color,
                        rarity: rarity.id.clone(),
                        rarity_color: rarity.color,
                        spin: rng.gen_range(-0.32..0.32),
                    });
                }
                let rarity = rarity_rolls.entry(key).or_default();
                *rarity = rarity.max(rolled.rarity_roll);
                resolved.push(Consequence {
                    character: consequence.character.clone(),
                    stat: consequence.stat.clone(),
                    change: rolled.amount.clamp(i32::MIN as i64, i32::MAX as i64) as i32,
                    randomization: RewardRandomization::Absolute,
                });
            }
            apply_consequences(&mut player.character_stats, resolved);

            for ((character, stat), old) in before {
                let Some(new) = character_stat_value(player, &character, &stat) else {
                    continue;
                };
                let amount = (new - old) as i64;
                if amount == 0 {
                    continue;
                }
                let presentation =
                    crate::game_config::stat(&stat).expect("validated reward stat is missing");
                let rarity = crate::game_config::reward_rarity(
                    rarity_rolls
                        .get(&(character.clone(), stat.clone()))
                        .copied()
                        .unwrap_or(0.0),
                );
                summary_entries.push(OutcomeEntry {
                    label: format!(
                        "{} · {}",
                        display_reward_name(&character),
                        display_reward_name(&stat)
                    ),
                    amount,
                    icon: crate::game_config::asset(
                        &crate::game_config::get()
                            .presentation
                            .assets
                            .stat_icon_template,
                        &stat,
                    ),
                    accent: presentation.color,
                    rarity: rarity.id.clone(),
                    rarity_color: rarity.color,
                    spin: rng.gen_range(-0.32..0.32),
                });
            }
        }

        (random_entries, summary_entries)
    }

    pub(crate) fn begin_outcome_reveal(&mut self, player: &mut Player) {
        let (random_entries, summary_entries) = self.commit_rewards(player);
        if random_entries.is_empty() && summary_entries.is_empty() {
            self.finish_outcome_reveal(player);
            return;
        }
        self.outcome_reveal = Some(OutcomeReveal::new(random_entries, summary_entries));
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
        ctx: &mut Context,
        player: &mut Player,
        saved_dialogue: Option<SavedDialogue>,
    ) -> GameResult<DialogueState> {
        Self::new_with_launch(ctx, player, saved_dialogue, None)
    }

    pub fn new_with_launch(
        _ctx: &mut Context,
        player: &mut Player,
        saved_dialogue: Option<SavedDialogue>,
        launch: Option<DialogueLaunch>,
    ) -> GameResult<DialogueState> {
        // Get command line arguments

        let dev_mode = player.dev_mode;
        let quest_dialogue = match &launch {
            Some(DialogueLaunch::Quest(quest)) => Some(quest.clone()),
            Some(DialogueLaunch::DialogueId(_)) | Some(DialogueLaunch::Ambient(_)) => None,
            Some(DialogueLaunch::Leave) => None,
            None => check_active_quest(player, &player.building, &player.location, &player.time),
        };
        println!(
            "building: {:?}, location: {:?}, time: {:?}",
            player.building, player.location, player.time
        );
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

        let (
            dialogue_path,
            (
                mut initial_dialogue,
                final_time,
                player_rewards,
                disabled_gateways,
                gateways_to_disable,
                player_item_rewards,
                message_rewards,
                final_location,
                character_activations,
            ),
        ) = if let Some(saved) = saved_dialogue.as_ref() {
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
            let dialogue_path = saved.dialogue_file_path.clone();
            println!("dialogue_path: {:?}", dialogue_path);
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
            println!("dialogue_path: {:?}", dialogue_path);
            (
                dialogue_path.clone(),
                DialogueSequence::from_file(&dialogue_path, player, &mut movie_scenes)?,
            )
        } else {
            println!("active dialogue: {:?}", player.active_dialogue);

            let dialogue_path =
                crate::interactions::ambient_dialogue_path(player, &player.active_dialogue);

            println!("dialogue_path: {:?}", dialogue_path);
            (
                dialogue_path.clone(),
                DialogueSequence::from_file(&dialogue_path, player, &mut movie_scenes)?,
            )
        };

        // REPLAY CHOICES: Reconstruct both the dialogue vector and the pending
        // consequences. A loaded game must behave exactly like an uninterrupted run.
        let resolved = match &saved_dialogue {
            Some(saved) => {
                let resolved = resolve_saved_dialogue(&mut initial_dialogue.dialogues, saved);
                if let Some(note) = &resolved.recovery_note {
                    println!("⚠️ {}", note);
                }
                resolved
            }
            None => ResolvedSave::default(),
        };
        let replayed_consequences = resolved.replayed_consequences;
        let resolved_choices_history = resolved.choices_history;
        let resolved_call_stack = resolved.call_stack;

        // A fresh start (not a resumed save) applies $set directives that appear before the
        // first dialogue line; a resumed save already has them in player.script_variables.
        if saved_dialogue.is_none() {
            apply_variable_sets(&initial_dialogue.initial_variable_sets, player);
        }

        if initial_dialogue.dialogues.is_empty() {
            return Err(ggez::GameError::CustomError(format!(
                "{} contains no dialogue instructions",
                dialogue_path
            )));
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
                    text: configured.label.clone(),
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
            final_location,
            movie_scenes: if !movie_scenes.is_empty() {
                Some(movie_scenes)
            } else {
                None
            },
            play_movie_scene: None,
            background: initial_background,
            final_time,
            player_rewards,
            disabled_gateways,
            gateways_to_disable,
            player_item_rewards,
            message_rewards,
            consequences_rewards: if replayed_consequences.is_empty() {
                None
            } else {
                Some(replayed_consequences)
            },
            choices_history: resolved_choices_history,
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
            character_activations,
            compiled_source_stamps,
            reload_check_timer: 0.0,
            script_error: None,
            call_stack: resolved_call_stack,
            navigation_history: Vec::new(),
            choice_hover_rects: Vec::new(),
            auto_advance_timer: 0.0,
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
        // Preload initial images

        //state.preload_images(ctx, state.current_dialogue_index)?;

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
                println!("image scale: {:?}", current_dialogue.image_scale);
                println!("image offset x: {:?}", current_dialogue.image_offset_x);
                println!("image offset y: {:?}", current_dialogue.image_offset_y);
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
        let current_text_is_centered = current_dialogue
            .is_some_and(|dialogue| dialogue.name == "nar" || dialogue.name == "mc_thoughts");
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

    // Update go_back_dialogue method similarly
    pub(crate) fn go_back_dialogue(
        &mut self,
        _ctx: &mut Context,
        player: &mut Player,
    ) -> GameResult {
        let leaving_cutaway = self
            .current_dialogue_sequence
            .as_ref()
            .and_then(|sequence| sequence.dialogues.get(self.current_dialogue_index))
            .is_some_and(|dialogue| dialogue.cutaway);
        self.play_movie_scene = None;
        self.transition_from_dialogue_index = None;
        self.backlog.pop();
        self.reset_reveal();
        if let Some(dialogue_sequence) = &mut self.current_dialogue_sequence {
            if let Some(&(last_choice_idx, last_option_idx)) = self.choices_history.last() {
                if self.current_dialogue_index == last_choice_idx {
                    // Undo the choice
                    self.choices_history.pop();

                    // Rebuild dialogues from initial state + remaining history
                    let mut current_dialogues = dialogue_sequence.initial_dialogues.clone();
                    for &(choice_idx, option_idx) in &self.choices_history {
                        splice_choice(&mut current_dialogues, choice_idx, option_idx);
                    }
                    dialogue_sequence.dialogues = current_dialogues;

                    // Roll back the undone choice's queued stat consequences. They were appended
                    // in selection order, so the undone (most recent) choice's entries sit at the
                    // end of the pending list.
                    let undone_consequences = dialogue_sequence
                        .dialogues
                        .get(self.current_dialogue_index)
                        .and_then(|d| d.choice_menu.as_ref())
                        .and_then(|menu| menu.choices.get(last_option_idx))
                        .map(|option| option.consequences.len())
                        .unwrap_or(0);
                    if undone_consequences > 0 {
                        if let Some(pending) = &mut self.consequences_rewards {
                            let keep = pending.len().saturating_sub(undone_consequences);
                            pending.truncate(keep);
                            if pending.is_empty() {
                                self.consequences_rewards = None;
                            }
                        }
                    }

                    // Refresh current dialogue state to show the menu again
                    let current_dialogue =
                        &dialogue_sequence.dialogues[self.current_dialogue_index];
                    self.dialogue = Some(current_dialogue.text.clone());
                    self.selected_choice_index = None;

                    // Restore background if needed
                    if current_dialogue.background.is_some() {
                        self.background = Some(current_dialogue.background.clone().unwrap());
                    }

                    return Ok(());
                }
            }

            if let Some(previous_index) =
                previous_visited_dialogue(self.current_dialogue_index, &mut self.navigation_history)
            {
                self.current_dialogue_index = previous_index;

                let current_dialogue = &dialogue_sequence.dialogues[self.current_dialogue_index];

                if leaving_cutaway || current_dialogue.cutaway {
                    let config = &crate::game_config::get().presentation.cutaway;
                    // Backward navigation cannot use the forward fade's "previous index" lookup.
                    // Start at black and reveal the destination instead, avoiding a flash of the
                    // line before the actual destination while leaving or revisiting a cutaway.
                    self.scene_fade = Some(1.0);
                    self.scene_fade_timing = Some((0.0, config.fade_in_seconds));
                    self.dialogue_text_fade = None;
                }

                // Backward navigation must restore the cue that was active historically, even
                // when the destination line does not itself carry a $music directive.
                self.music_change =
                    music_at_or_before(&dialogue_sequence.dialogues, self.current_dialogue_index);

                self.changing_name = is_text_change(current_dialogue);

                self.dialogue = Some(current_dialogue.text.clone());

                if current_dialogue.background.is_some() {
                    self.background = Some(current_dialogue.background.clone().unwrap());
                } else {
                    self.background = None;
                }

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
            }
        }
        Ok(())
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
        let (label, offset) = nearest_label_at_or_before(&sequence.dialogues, index);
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

    pub fn advance_dialogue(&mut self, _ctx: &mut Context, player: &mut Player) -> GameResult {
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
        if let Some(dialogue_sequence) = &self.current_dialogue_sequence {
            let previous_dialogue_index = self.current_dialogue_index;
            self.last_displayed_characters =
                self.current_dialogue_sequence.as_ref().unwrap().dialogues
                    [self.current_dialogue_index]
                    .displayed_characters
                    .clone();
            self.last_displayed_characters_fading = Some(0.0);

            if let Some(new_name) = &self.current_dialogue_sequence.as_ref().unwrap().dialogues
                [self.current_dialogue_index]
                .name_change
            {
                println!("changing name to: {:?}", new_name);
                alter_player_names(
                    player,
                    new_name,
                    &self.current_dialogue_sequence.as_ref().unwrap().dialogues
                        [self.current_dialogue_index]
                        .name,
                );
            }
            if let Some(new_word) = &self.current_dialogue_sequence.as_ref().unwrap().dialogues
                [self.current_dialogue_index]
                .word_change
            {
                alter_player_words(
                    player,
                    new_word,
                    &self.current_dialogue_sequence.as_ref().unwrap().dialogues
                        [self.current_dialogue_index]
                        .name,
                );
            }

            let number_rewards = dialogue_sequence.number_rewards.clone();
            // $set on the line we're leaving applies before its jumps are evaluated, so
            // "$set flag 1" followed by "$if var flag == 1 jump x" behaves as written.
            apply_variable_sets(
                &dialogue_sequence.dialogues[self.current_dialogue_index].variable_sets,
                player,
            );
            // Remember the line that was actually displayed. Back must follow this trail rather
            // than decrementing the raw index, because jumps can skip whole blocks of dialogue.
            self.navigation_history.push(self.current_dialogue_index);
            self.transition_from_dialogue_index = Some(previous_dialogue_index);
            // Flow control: a passing $jump/$if/$call/$return on the line we're leaving
            // redirects the advance.
            if let Some(target) = evaluate_flow(
                &dialogue_sequence.dialogues,
                self.current_dialogue_index,
                player,
                &mut self.call_stack,
            ) {
                self.current_dialogue_index = target;
            } else {
                self.current_dialogue_index += 1;
            }
            if self.current_dialogue_index >= dialogue_sequence.dialogues.len() {
                if let Some(exit_lock) = dialogue_sequence.exit_lock {
                    player.exit_lock = exit_lock;
                }
                for app in &dialogue_sequence.unlock_apps {
                    player.phone_state.apps_inaccessable.remove(app);
                }

                let new_quest_items = dialogue_sequence.new_quest_items.clone();
                let new_quests = dialogue_sequence.new_quests.clone();
                let character_deactivations = dialogue_sequence.character_deactivations.clone();
                self.dialogue = None;
                // Keep the final frame available as a backdrop while the outcome cards play.
                self.current_dialogue_index = dialogue_sequence.dialogues.len().saturating_sub(1);

                if self.play_quest_dialogue {
                    let quest_id = player.active_quest_id.unwrap_or(player.main_story_progress);

                    // New steps must land before increase_progress runs: if the step we just
                    // played was the quest's last incomplete one, adding afterwards would let
                    // increase_progress mark the quest completed (firing its completion
                    // message) and the new step would sit dead on a finished quest.
                    if !new_quest_items.is_empty() {
                        for quest_item in new_quest_items.iter() {
                            player.all_quests = add_quest_item_to_quest_with_condition(
                                &player.all_quests,
                                quest_item.item.clone(),
                                &self.quest_character,
                                &quest_id,
                                quest_item.activation_condition.clone(),
                                quest_item.staging.clone(),
                            );
                            println!("new quest item: {:?}", quest_item.item);
                        }
                    }

                    if let Some(new_quests) = &new_quests {
                        for quest in new_quests {
                            add_quest_to_quests_with_condition(
                                &mut player.all_quests,
                                quest.quest.clone(),
                                quest.activation_condition.clone(),
                                quest.staging.clone(),
                            );
                        }
                    }

                    increase_progress(
                        player,
                        self.quest_character.clone(),
                        quest_id,
                        self.quest_item_id,
                    );
                    player.active_quest_id = None;
                    player.in_quest_story_progress = None;
                }

                if let Some(disabled_gateways) = &self.disabled_gateways {
                    for disabled_gateway in disabled_gateways {
                        add_disabled_gateway(player, disabled_gateway.clone());
                    }
                }

                if let Some(gateways_to_disable) = &self.gateways_to_disable {
                    for gateway_to_disable in gateways_to_disable {
                        remove_disabled_gateway(
                            player,
                            &gateway_to_disable.building,
                            &gateway_to_disable.location,
                            &gateway_to_disable.gateway,
                        );
                    }
                }

                if let Some(message_rewards) = &self.message_rewards {
                    for reward in message_rewards {
                        match reward {
                            PhoneMessageReward::Simple(message) => receive_message(
                                &mut player.phone_state.messages,
                                message.sender.clone(),
                                message.message.clone(),
                                message.image.clone(),
                                None,
                                None,
                                None,
                                None,
                            ),
                            PhoneMessageReward::IncomingScript(id)
                            | PhoneMessageReward::OutgoingScript(id) => {
                                if let Err(error) = trigger_message_script(player, id) {
                                    eprintln!("MESSAGE SCRIPT '{}' FAILED: {}", id, error);
                                }
                            }
                        }
                    }
                }

                if let Some(number_rewards) = number_rewards {
                    for number in number_rewards {
                        set_number_true(&number, &mut player.character_stats);
                    }
                }

                if let Some(final_location) = &self.final_location {
                    player.building = final_location.0.clone();
                    player.location = final_location.1.clone();
                }

                if self.final_time.is_some() {
                    println!("setting final time to: {:?}", self.final_time);
                    player.time = self.final_time.take().unwrap();
                }

                if !self.character_activations.is_empty() {
                    player.concat_character_activations(self.character_activations.clone());
                }

                for clear in &dialogue_sequence.interaction_clears {
                    player.interaction_overrides.retain(|_, interaction| {
                        !(interaction.character.eq_ignore_ascii_case(&clear.character)
                            && interaction.building.eq_ignore_ascii_case(&clear.building)
                            && interaction.location.eq_ignore_ascii_case(&clear.location))
                    });
                }
                for interaction in &dialogue_sequence.interaction_overrides {
                    player
                        .interaction_overrides
                        .insert(interaction.id.clone(), interaction.clone());
                }
                for presence in &dialogue_sequence.presence_activations {
                    player
                        .character_presences
                        .insert(presence.id.clone(), presence.clone());
                }

                if !character_deactivations.is_empty() {
                    player.character_activations.retain(
                        |(activation_building, activation_location), activation| {
                            !character_deactivations.iter().any(|removal| match removal {
                                PresenceRemoval::Character(name) => {
                                    activation.character.eq_ignore_ascii_case(name)
                                        || activation.displayed_characters.iter().any(
                                            |(displayed, _)| displayed.eq_ignore_ascii_case(name),
                                        )
                                }
                                PresenceRemoval::Scoped {
                                    character,
                                    building,
                                    location,
                                } => {
                                    activation_building.eq_ignore_ascii_case(building)
                                        && activation_location.eq_ignore_ascii_case(location)
                                        && (activation.character.eq_ignore_ascii_case(character)
                                            || activation.displayed_characters.iter().any(
                                                |(displayed, _)| {
                                                    displayed.eq_ignore_ascii_case(character)
                                                },
                                            ))
                                }
                                PresenceRemoval::Id(_) => false,
                            })
                        },
                    );
                    player.character_presences.retain(|id, presence| {
                        !character_deactivations.iter().any(|removal| match removal {
                            PresenceRemoval::Character(name) => {
                                presence.character.eq_ignore_ascii_case(name)
                                    || presence
                                        .displayed_characters
                                        .iter()
                                        .any(|(displayed, _)| displayed.eq_ignore_ascii_case(name))
                            }
                            PresenceRemoval::Scoped {
                                character,
                                building,
                                location,
                            } => {
                                presence.building.eq_ignore_ascii_case(building)
                                    && presence.location.eq_ignore_ascii_case(location)
                                    && (presence.character.eq_ignore_ascii_case(character)
                                        || presence.displayed_characters.iter().any(
                                            |(displayed, _)| {
                                                displayed.eq_ignore_ascii_case(character)
                                            },
                                        ))
                            }
                            PresenceRemoval::Id(removal_id) => id.eq_ignore_ascii_case(removal_id),
                        })
                    });
                }

                self.begin_outcome_reveal(player);
            } else {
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
                    } else if current_dialogue.name.to_lowercase() == "nar"
                        || previous_dialogue.name == "nar"
                    {
                        self.dialogue_text_fade = Some(0.0);
                    } else {
                        self.dialogue_text_fade = None;
                    }

                    if current_dialogue.scene_image.is_some()
                        || previous_dialogue.scene_image.is_some()
                    {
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
                    println!("background: {:?}", self.background);
                } else {
                    self.background = None;
                }

                if self.scene_fade.is_none()
                    && (current_dialogue.movie_scene.is_some()
                        || previous_dialogue.movie_scene.is_some())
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
                if self.scene_fade.is_some()
                    && (current_dialogue.cutaway || previous_dialogue.cutaway)
                {
                    let config = &crate::game_config::get().presentation.cutaway;
                    self.scene_fade_timing =
                        Some((config.fade_out_seconds, config.fade_in_seconds));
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
                    println!("updated_location: {:?}", self.updated_location);
                }
                if let Some(new_building) = &current_dialogue.new_building {
                    self.updated_building = Some(new_building.clone());
                }
                self.updated_time = Some(current_dialogue.time);
                player.time = current_dialogue.time;

                self.changing_name = is_text_change(current_dialogue);

                self.pending_audio_commands = current_dialogue.audio.clone();
            }
        }

        Ok(())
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
            Ok((mut sequence, ..)) => {
                self.compiled_source_stamps = source_stamps(&sequence.source_files);
                // Replay recorded choices into the fresh parse (same splice as DialogueState::new).
                for &(choice_idx, option_idx) in &self.choices_history {
                    splice_choice(&mut sequence.dialogues, choice_idx, option_idx);
                }

                self.current_dialogue_index = self
                    .current_dialogue_index
                    .min(sequence.dialogues.len().saturating_sub(1));
                // Return indices may have shifted with the edit; drop any that are now
                // out of range ($return past them falls through with a warning).
                self.call_stack
                    .retain(|&index| index < sequence.dialogues.len());
                // Source edits can shift every raw index. Start a new navigation trail rather
                // than letting Back visit an unrelated line from the pre-reload script.
                self.navigation_history.clear();
                self.transition_from_dialogue_index = None;
                self.movie_scenes = if movie_scenes.is_empty() {
                    None
                } else {
                    Some(movie_scenes)
                };
                self.current_dialogue_sequence = Some(sequence);
                self.script_error = None;
                self.dirty = true;
                println!(
                    "🔁 hot-reloaded dialogue script: {}",
                    self.dialogue_file_path
                );
            }
            Err(err) => {
                self.script_error = Some(format!("{}: {}", self.dialogue_file_path, err));
                self.dirty = true;
                println!("❌ script reload failed: {}", err);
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
        while self.current_dialogue_index
            < self
                .current_dialogue_sequence
                .as_ref()
                .unwrap()
                .dialogues
                .len()
                - 1
        {
            let current_dialogue = &self.current_dialogue_sequence.as_ref().unwrap().dialogues
                [self.current_dialogue_index];

            // Configurable stops: at the next choice menu (instead of picking randomly), and/or
            // at the next line that starts a movie scene. steps > 0 so skipping while already
            // standing on a movie line still moves past it.
            if skip_settings.skip_stops_at_choices && current_dialogue.choice_menu.is_some() {
                self.present_movie_on_skip_landing(starting_movie_scene, skip_start_index);
                return;
            }
            if skip_settings.skip_stops_at_movies
                && steps > 0
                && current_dialogue.movie_scene.is_some()
            {
                self.present_movie_on_skip_landing(starting_movie_scene, skip_start_index);
                return;
            }
            // Ren'Py-style "skip read text only": stop the moment we hit a line the player has
            // never actually read. steps > 0 so the line being displayed can still be left.
            if skip_settings.skip_stops_at_unseen
                && steps > 0
                && self
                    .line_seen_id(self.current_dialogue_index)
                    .is_some_and(|id| !crate::seen_history::is_line_seen(id))
            {
                self.present_movie_on_skip_landing(starting_movie_scene, skip_start_index);
                return;
            }
            steps += 1;
            append_backlog(&mut self.backlog, current_dialogue, player);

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
            self.updated_time = Some(current_dialogue.time);
            player.time = current_dialogue.time;

            if let Some(choice_dialogue) = &current_dialogue.choice_menu {
                // Random pick, but only among options whose $if gate currently passes and
                // whose $if_locked gate doesn't lock them.
                let visible = selectable_option_indices(choice_dialogue, player);
                let choice_index = visible[rand::thread_rng().gen_range(0..visible.len())];

                let choice = choice_dialogue.choices[choice_index].clone();
                self.choices_history
                    .push((self.current_dialogue_index, choice_index));
                for consequence in choice.consequences {
                    if self.consequences_rewards.is_none() {
                        self.consequences_rewards = Some(Vec::new());
                    }
                    self.consequences_rewards
                        .as_mut()
                        .unwrap()
                        .push(consequence);
                }
            }

            if is_text_change(current_dialogue) {
                self.changing_name = true;
                self.present_movie_on_skip_landing(starting_movie_scene, skip_start_index);
                return;
            }

            // Honor flow-control jumps while skipping; the step cap guards against a backwards
            // jump making skip loop forever.
            if steps > 10_000 {
                println!("script warning: skip aborted after 10000 steps (jump loop?)");
                self.present_movie_on_skip_landing(starting_movie_scene, skip_start_index);
                return;
            }
            // $set applies while skipping exactly as it would line by line.
            apply_variable_sets(
                &self.current_dialogue_sequence.as_ref().unwrap().dialogues
                    [self.current_dialogue_index]
                    .variable_sets,
                player,
            );
            self.navigation_history.push(self.current_dialogue_index);
            if let Some(target) = evaluate_flow(
                &self.current_dialogue_sequence.as_ref().unwrap().dialogues,
                self.current_dialogue_index,
                player,
                &mut self.call_stack,
            ) {
                self.current_dialogue_index = target;
            } else {
                self.current_dialogue_index += 1;
            }
        }

        self.current_dialogue_index = self
            .current_dialogue_sequence
            .as_ref()
            .unwrap()
            .dialogues
            .len()
            - 1;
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

    // Snapshot of the running dialogue for a save file. Raw indices are kept for the fast path
    // (unchanged script); label anchors are computed for recovery after script edits. The anchor
    // for choice k is computed in the coordinates the replay loop will have when it reaches
    // choice k, by re-running the same splices over the pristine parse.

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
