//! Tests for the dialogue module.

use super::*;

// Compiles `script` from target/<name>.txt.
fn compile_script(name: &str, script: &str) -> DialogueSequence {
    let path = format!("target/{}.txt", name);
    std::fs::write(&path, script).unwrap();
    let player = default_player();
    let mut movies = Vec::new();
    DialogueSequence::from_file(&path, &player, &mut movies).unwrap()
}

// What reading a script produced: the player afterwards, the end-of-dialogue outcome, and the
// lines shown in order.
struct Run {
    player: Player,
    flow: FlowOutcome,
    outcome: PendingOutcome,
    shown: Vec<usize>,
}

// Reads `dialogues` from the start the way the runtime does, picking `choices[n]` at the n-th
// menu (0 when the list runs out), until the script ends.
fn play(dialogues: &[Dialogue], mut player: Player, choices: &[usize]) -> Run {
    let mut flow = FlowOutcome::default();
    let mut outcome = PendingOutcome::default();
    let mut call_stack = Vec::new();
    let mut shown = Vec::new();
    let mut menus = 0;
    {
        let mut apply = |effect: &ScriptEffect, player: &mut Player| {
            let mut cx = EffectContext {
                quest: None,
                outcome: &mut outcome,
                flow: &mut flow,
            };
            effect.apply(player, &mut cx);
        };
        let mut current = arrive(
            dialogues,
            CallFrame::line(0),
            &mut player,
            &mut call_stack,
            &mut apply,
        );
        while let Some(index) = current {
            assert!(shown.len() < 1000, "script did not end");
            shown.push(index);
            current = match &dialogues[index].choice_menu {
                Some(menu) => {
                    let pick = choices.get(menus).copied().unwrap_or(0);
                    menus += 1;
                    arrive(
                        dialogues,
                        CallFrame::line(menu.choices[pick].line),
                        &mut player,
                        &mut call_stack,
                        &mut apply,
                    )
                }
                None => {
                    let next =
                        leave_line(dialogues, index, &mut player, &mut call_stack, &mut apply);
                    arrive(dialogues, next, &mut player, &mut call_stack, &mut apply)
                }
            };
        }
    }
    Run {
        player,
        flow,
        outcome,
        shown,
    }
}

// Every effect a compiled script contains, in line order.
fn script_effects(dialogues: &[Dialogue]) -> Vec<&ScriptEffect> {
    dialogues
        .iter()
        .flat_map(|line| line.on_enter.iter().chain(line.on_leave.iter()))
        .filter_map(|op| match op {
            LineOp::Effect(effect) => Some(effect.as_ref()),
            _ => None,
        })
        .collect()
}

fn texts(dialogues: &[Dialogue], shown: &[usize]) -> Vec<String> {
    shown.iter().map(|&i| dialogues[i].text.clone()).collect()
}

// Where the reader goes after leaving line `index` (on a copy of `player`).
fn next_line(dialogues: &[Dialogue], index: usize, player: &Player) -> Option<usize> {
    let mut player = player.clone();
    let mut call_stack = Vec::new();
    let mut ignore = |_: &ScriptEffect, _: &mut Player| {};
    let destination = leave_line(dialogues, index, &mut player, &mut call_stack, &mut ignore);
    arrive(
        dialogues,
        destination,
        &mut player,
        &mut call_stack,
        &mut ignore,
    )
}

// A live dialogue screen running `script` (written to target/<name>.txt).
fn start_dialogue(name: &str, script: &str, player: &mut Player) -> DialogueState {
    let path = format!("target/{}.txt", name);
    std::fs::write(&path, script).unwrap();
    DialogueState::new_with_launch(player, None, Some(DialogueLaunch::Script(path))).unwrap()
}

fn shown_text(state: &DialogueState) -> String {
    state.current_dialogue_sequence.as_ref().unwrap().dialogues[state.current_dialogue_index]
        .text
        .clone()
}

fn test_displayed_character(name: &str, mirrored: bool) -> DisplayedCharacter {
    DisplayedCharacter {
        name: name.to_string(),
        emotion: "neutral".to_string(),
        height_factor: 1.0,
        image_path: format!("/characters/{}/default/neutral.webp", name),
        requested_emotion: "neutral".to_string(),
        outfit: "default".to_string(),
        mirrored,
    }
}

// Square sprites keep the arithmetic readable: scaled width equals the target height.
fn test_image_sizes(count: usize) -> Vec<Option<(f32, f32)>> {
    vec![Some((500.0, 500.0)); count]
}

fn test_layout(characters: &[DisplayedCharacter]) -> CastLayout {
    layout_displayed_characters(
        characters,
        &test_image_sizes(characters.len()),
        1000.0,
        500.0,
        0.0,
        0.0,
    )
}

#[test]
fn dropping_a_cast_member_moves_the_survivor_to_a_new_slot() {
    let pair = vec![
        test_displayed_character("mc", false),
        test_displayed_character("rose", true),
    ];
    let solo = vec![test_displayed_character("mc", false)];

    let before = test_layout(&pair).placement(0).expect("mc is placed");
    let after = test_layout(&solo).placement(0).expect("mc is placed");

    // The survivor is re-centered, so the draw pass has a gap to interpolate across.
    assert!((before.dest_x - after.dest_x).abs() > 1.0);
    let midway =
        before.dest_x + (after.dest_x - before.dest_x) * displayed_character_move_progress(0.3);
    assert!(midway > before.dest_x.min(after.dest_x));
    assert!(midway < before.dest_x.max(after.dest_x));
}

#[test]
fn move_progress_eases_from_rest_to_settled_before_the_fade_ends() {
    assert_eq!(displayed_character_move_progress(0.0), 0.0);
    assert!(displayed_character_move_progress(0.1) < 0.1);
    assert_eq!(
        displayed_character_move_progress(DISPLAYED_CHARACTERS_MOVE_FRACTION),
        1.0
    );
    // Movement is finished well before the cross-fade completes, and stays finished.
    assert_eq!(displayed_character_move_progress(1.0), 1.0);
}

#[test]
fn an_unchanged_cast_lays_out_identically_so_nobody_drifts() {
    let cast = vec![
        test_displayed_character("mc", false),
        test_displayed_character("rose", true),
        test_displayed_character("lily", true),
    ];
    let first = test_layout(&cast);
    let second = test_layout(&cast);

    assert_eq!(first.draw_order, second.draw_order);
    for index in 0..cast.len() {
        let before = first.placement(index).expect("placed");
        let after = second.placement(index).expect("placed");
        assert_eq!(before.dest_x, after.dest_x);
        assert_eq!(before.dest_y, after.dest_y);
    }
}

#[test]
fn switching_sides_interpolates_from_the_same_visual_position() {
    let before_cast = vec![
        test_displayed_character("mina", false),
        test_displayed_character("susie", true),
        test_displayed_character("mc", true),
    ];
    let after_cast = vec![
        test_displayed_character("mina", false),
        test_displayed_character("susie", false),
        test_displayed_character("mc", true),
    ];
    let before = test_layout(&before_cast)
        .placement(1)
        .expect("susie is placed before the flip");
    let after = test_layout(&after_cast)
        .placement(1)
        .expect("susie is placed after the flip");

    let before_center = before.center_x(true);
    let after_center = after.center_x(false);
    assert_ne!(before_center, after_center);

    // At the first transition frame, Susie has flipped but still occupies her old visual
    // position instead of treating the old right-edge anchor as her new left edge.
    let start_dest = interpolated_character_dest_x(before, true, after, false, 0.0);
    assert_eq!(start_dest + after.scaled_width / 2.0, before_center);

    let midway_dest = interpolated_character_dest_x(before, true, after, false, 0.5);
    let midway_center = midway_dest + after.scaled_width / 2.0;
    assert!(midway_center > before_center.min(after_center));
    assert!(midway_center < before_center.max(after_center));

    let end_dest = interpolated_character_dest_x(before, true, after, false, 1.0);
    assert!((end_dest - after.dest_x).abs() < 0.001);
}

fn test_outcome_entry(label: &str) -> OutcomeEntry {
    OutcomeEntry {
        label: label.to_string(),
        amount: 1,
        icon: String::new(),
        accent: [1.0; 4],
        rarity: "common".to_string(),
        rarity_color: [1.0; 4],
        spin: 0.0,
    }
}

#[test]
fn quest_item_requires_parses_a_persistent_variable_gate() {
    let parsed = parse_new_quest_item(&[
        "$new_quest_item",
        "\"PE class\"",
        "$building",
        "school",
        "$location",
        "sports_field",
        "$time",
        "1",
        "$requires",
        "var",
        "rose_in_xes",
        "==",
        "true",
    ])
    .expect("valid quest activation condition");

    assert_eq!(parsed.item.quest_item_name, "PE class");
    assert_eq!(parsed.item.building, "school");
    assert_eq!(parsed.item.location, "sports_field");
    assert_eq!(parsed.item.time, 1);

    let condition = parsed
        .activation_condition
        .expect("condition should be kept");
    let mut player = crate::player::default_player();
    assert!(!condition.eval(&player));
    player.script_variables.insert("rose_in_xes".to_string(), 1);
    assert!(condition.eval(&player));
}

#[test]
fn quest_item_activator_supports_a_cast_and_stage_position() {
    let parsed = parse_new_quest_item(&[
        "$new_quest_item",
        "\"Talk housing plans\"",
        "$building",
        "susie_home",
        "$location",
        "living_room",
        "$time",
        "2",
        "$activator",
        "Rose",
        "Susie",
        "$at",
        "left",
    ])
    .expect("cast activator should parse");

    assert_eq!(parsed.item.initiator, "rose");
    let staging = parsed.staging.expect("cast and position should be staged");
    assert_eq!(staging.cast, vec!["rose".to_string(), "susie".to_string()]);
    assert_eq!(staging.position.as_deref(), Some("left"));

    let single = parse_new_quest_item(&["$new_quest_item", "\"Solo step\"", "$activator", "rose"])
        .expect("single activator should parse");
    assert_eq!(single.item.initiator, "rose");
    assert!(single.staging.is_none());

    let unknown = parse_new_quest_item(&[
        "$new_quest_item",
        "\"Bad slot\"",
        "$activator",
        "rose",
        "$at",
        "balcony_nowhere",
    ])
    .expect_err("unknown stage positions should be rejected");
    assert!(unknown.contains("unknown stage position"));
}

#[test]
fn quest_item_activator_supports_an_underscore_separated_cast() {
    let parsed = parse_new_quest_item(&[
        "$new_quest_item",
        "\"Talk housing plans\"",
        "$building",
        "susie_home",
        "$location",
        "living_room",
        "$time",
        "2",
        "$activator",
        "Rose_Susie",
    ])
    .expect("underscore-separated cast should parse");

    assert_eq!(parsed.item.initiator, "rose");
    let staging = parsed
        .staging
        .expect("multiple characters should be staged");
    assert_eq!(staging.cast, vec!["rose".to_string(), "susie".to_string()]);
}

#[test]
fn quest_item_requires_rejects_unstable_or_nonfinal_conditions() {
    let chance = parse_new_quest_item(&[
        "$new_quest_item",
        "\"Unstable\"",
        "$requires",
        "chance",
        "<",
        "50",
    ])
    .expect_err("chance would reroll on every activation check");
    assert!(chance.contains("cannot use chance"));

    let nonfinal = parse_new_quest_item(&[
        "$new_quest_item",
        "\"Out of order\"",
        "$requires",
        "var",
        "rose_in_xes",
        "==",
        "true",
        "$time",
        "1",
    ])
    .expect_err("requires must consume the final field");
    assert!(nonfinal.contains("must be the final"));
}

#[test]
fn randomized_outcomes_open_individually_before_the_summary() {
    let mut reveal = OutcomeReveal::new(
        vec![
            test_outcome_entry("Roll one"),
            test_outcome_entry("Roll two"),
        ],
        vec![test_outcome_entry("Karina · Lust")],
    );

    assert_eq!(reveal.phase, OutcomeRevealPhase::ReadyToOpen);
    assert!(!reveal.advance());
    assert_eq!(reveal.phase, OutcomeRevealPhase::Spinning);
    reveal.update(OutcomeReveal::SPIN_DURATION);
    assert_eq!(reveal.phase, OutcomeRevealPhase::Revealed);

    assert!(!reveal.advance());
    assert_eq!(reveal.random_index, 1);
    assert_eq!(reveal.phase, OutcomeRevealPhase::ReadyToOpen);
    assert!(!reveal.advance());
    reveal.update(OutcomeReveal::SPIN_DURATION);
    assert_eq!(reveal.phase, OutcomeRevealPhase::Revealed);
    assert!(!reveal.advance());
    assert_eq!(reveal.phase, OutcomeRevealPhase::Summary);
    assert_eq!(reveal.summary_entries.len(), 1);
}

#[test]
fn outcome_summary_animation_finishes_without_expiring_the_popup() {
    let mut reveal = OutcomeReveal::new(Vec::new(), vec![test_outcome_entry("Money")]);

    reveal.update(10.0);

    assert_eq!(reveal.elapsed, reveal.animation_duration);
    assert_eq!(reveal.phase, OutcomeRevealPhase::Summary);
    assert!(reveal.advance());
}

#[test]
fn reward_directives_parse_modes_and_signed_items() {
    let rewards = parse_stats(&[
        "$stats", "money", "random", "100", "0.75", "1.35", "2.0", "elixer", "absolute", "-2",
    ])
    .unwrap();
    assert_eq!(rewards.len(), 2);
    assert_eq!(rewards[0].id, "money");
    assert!(matches!(
        rewards[0].randomization,
        RewardRandomization::Random(Some(_))
    ));
    assert_eq!(rewards[1].amount, -2);
    assert!(matches!(
        rewards[1].randomization,
        RewardRandomization::Absolute
    ));

    let items = parse_items(&["$items", "\"Canali suit\"", "-1"]);
    assert_eq!(items[0].item, "Canali suit");
    assert_eq!(items[0].amount, -1);
}
use crate::player::default_player;
use crate::script_ir::validate_script_instruction;

// Whole-project structural check, on every `cargo test`: every script under
// resources/dialogues must parse, every jump/call and choice jump must land on a real
// label, and every variable read must be $set somewhere. Asset existence is checked by
// the heavier `game --lint` instead, so a missing image never blocks the test suite.
#[test]
fn all_repository_scripts_validate() {
    let player = default_player();
    match validate_dialogue_scripts(crate::paths::game_path("dialogues"), &player) {
        Ok(count) => assert!(count > 0, "no dialogue scripts found"),
        Err(errors) => panic!(
            "script validation failed with {} errors:\n{}",
            errors.len(),
            errors.join("\n")
        ),
    }
}

#[test]
fn sticky_time_is_preserved_as_a_sequence_exit_rule() {
    let sequence = compile_script("test_sticky_time", "$time 2 sticky\nmc neutral \"Done\"\n");
    let run = play(&sequence.dialogues, default_player(), &[]);
    assert_eq!(run.flow.final_time, Some(2));
    assert!(run.flow.sticky_time);

    let sequence = compile_script(
        "test_sticky_time",
        "$time 2 sticky\n$time 1\nmc neutral \"Done\"\n",
    );
    let run = play(&sequence.dialogues, default_player(), &[]);
    assert_eq!(run.flow.final_time, Some(1));
    assert!(!run.flow.sticky_time);
}

#[test]
fn final_time_and_place_follow_the_branch_that_was_read() {
    let script = r#"mc neutral "Where to?"
$choices 2

mc neutral "Stay up"
mc neutral "Late night it is."
none $jump late

mc neutral "Head home"
mc neutral "Home then."
none $jump home

$label late
$time 3 sticky
mc neutral "It's late."
$jump finish

$label home
$location cottage facade sticky
mc neutral "Home."

$label finish
mc neutral "Done."
"#;
    let sequence = compile_script("test_branch_flow", script);
    let late = play(&sequence.dialogues, default_player(), &[0]);
    assert_eq!(late.flow.final_time, Some(3));
    assert!(late.flow.final_location.is_none());

    let home = play(&sequence.dialogues, default_player(), &[1]);
    assert_eq!(home.flow.final_time, None);
    assert_eq!(
        home.flow.final_location,
        Some(("cottage".to_string(), "facade".to_string()))
    );
}

#[test]
fn message_script_reward_is_validated_and_preserved() {
    let path = "target/test_message_script_reward.txt";
    std::fs::write(
        path,
        "$receive_message_script _fixtures/ava_first\nmc neutral \"Done\"\n",
    )
    .unwrap();
    let player = default_player();
    let mut movies = Vec::new();
    let sequence = DialogueSequence::from_file(path, &player, &mut movies).unwrap();
    assert!(matches!(
        script_effects(&sequence.dialogues).as_slice(),
        [ScriptEffect::Message(PhoneMessageReward::IncomingScript(id))] if id == "_fixtures/ava_first"
    ));

    std::fs::write(
        path,
        "$receive_message_script _fixtures/does_not_exist\nmc neutral \"Done\"\n",
    )
    .unwrap();
    let error = DialogueSequence::from_file(path, &player, &mut movies)
        .err()
        .expect("missing message script must fail dialogue compilation");
    let error = error.to_string();
    assert!(error.contains("target/test_message_script_reward.txt:1"));
    assert!(error.contains("messages/_fixtures/does_not_exist.txt"));

    std::fs::write(
        path,
        "$send_message_script _fixtures/mc_first\nmc neutral \"Done\"\n",
    )
    .unwrap();
    let sequence = DialogueSequence::from_file(path, &player, &mut movies).unwrap();
    assert!(matches!(
        script_effects(&sequence.dialogues).as_slice(),
        [ScriptEffect::Message(PhoneMessageReward::OutgoingScript(id))] if id == "_fixtures/mc_first"
    ));
}

#[test]
fn locked_choice_gate_parses_and_gates_selection() {
    let script = r#"
mina neutral "Pick one."
$choices 3
mc neutral "Always available"
mina neutral "Sure."
none
$if var secret == 1
mc neutral "Hidden until secret"
mina neutral "You know?!"
none
$if_locked money >= 100
mc neutral "Locked until rich"
mina neutral "Big spender."
none
"#;
    let path = "target/test_locked_choice_gate.txt";
    std::fs::write(path, script).unwrap();
    let mut player = default_player();
    player.set_resource("money", 0);
    let mut movies = Vec::new();
    let sequence = DialogueSequence::from_file(path, &player, &mut movies).unwrap();

    let menu = sequence.dialogues[1].choice_menu.as_ref().unwrap();
    assert_eq!(menu.choices.len(), 3);
    assert!(menu.choices[0].condition.is_none());
    assert!(menu.choices[1].condition.is_some());
    assert!(menu.choices[2].locked_condition.is_some());

    // secret == 0: the hidden option disappears, the locked one stays visible but is
    // excluded from the selectable pool while money < 100.
    assert_eq!(visible_option_indices(menu, &player), vec![0, 2]);
    assert!(option_locked(&menu.choices[2], &player));
    assert_eq!(selectable_option_indices(menu, &player), vec![0]);

    player.set_resource("money", 150);
    player.script_variables.insert("secret".to_string(), 1);
    assert_eq!(visible_option_indices(menu, &player), vec![0, 1, 2]);
    assert!(!option_locked(&menu.choices[2], &player));
    assert_eq!(selectable_option_indices(menu, &player), vec![0, 1, 2]);
}

#[test]
fn placeholders_interpolate_names_stats_and_script_variables() {
    let mut player = default_player();
    player.set_resource("money", 75);
    player.script_variables.insert("mina_trust".to_string(), 3);
    // Character names keep priority over variables; unset variables stay literal.
    assert_eq!(
        replace_text_placeholders("You have [money] dollars and trust [mina_trust].", &player),
        "You have 75 dollars and trust 3."
    );
    assert_eq!(
        replace_text_placeholders("A [typoed_var] stays visible.", &player),
        "A [typoed_var] stays visible."
    );
}

#[test]
fn placeholders_format_names_and_words_by_grammar() {
    let mut player = default_player();
    player.names.insert("mc".to_string(), "alex".to_string());
    player.words.insert("son".to_string(), "Heir".to_string());

    assert_eq!(
        replace_text_placeholders("[mc] called [mc].", &player),
        "Alex called Alex."
    );
    assert_eq!(
        replace_text_placeholders("[son], come here. Your [son] is waiting!", &player),
        "Heir, come here. Your heir is waiting!"
    );
    assert_eq!(
        replace_text_placeholders("Wait! \"[son], listen.\"", &player),
        "Wait! \"Heir, listen.\""
    );
    assert_eq!(
        replace_text_placeholders(
            "{color=#ffffff}[son]{/color} starts after a text tag.",
            &player
        ),
        "{color=#ffffff}Heir{/color} starts after a text tag."
    );
}

#[test]
fn change_word_builds_a_word_input_dialogue() {
    let script = "$change_word bedroom son \"What should this word be?\"\n";
    let path = "target/test_change_word.txt";
    std::fs::write(path, script).unwrap();
    let player = default_player();
    let mut movies = Vec::new();

    let sequence = DialogueSequence::from_file(path, &player, &mut movies).unwrap();
    assert_eq!(sequence.dialogues.len(), 1);
    assert_eq!(sequence.dialogues[0].word_change.as_deref(), Some("son"));
    assert!(sequence.dialogues[0].name_change.is_none());
    assert_eq!(sequence.dialogues[0].text, "What should this word be?");
}

#[test]
fn random_jump_and_variable_copy_parse_into_flow() {
    let script = r#"
mc neutral "Start"
$set pocket money
$random 30 jump lucky
mc neutral "Fallthrough"
$label lucky
mc neutral "Lucky!"
"#;
    let path = "target/test_random_jump.txt";
    std::fs::write(path, script).unwrap();
    let mut player = default_player();
    player.set_resource("money", 42);
    let mut movies = Vec::new();
    let sequence = DialogueSequence::from_file(path, &player, &mut movies).unwrap();

    // Both the $set and the $random jump attach to the "Start" line.
    assert_eq!(sequence.dialogues[0].on_leave.len(), 1);
    assert_eq!(sequence.dialogues[0].jumps.len(), 1);
    assert_eq!(sequence.dialogues[2].label.as_deref(), Some("lucky"));

    let run = play(&sequence.dialogues, player, &[]);
    assert_eq!(run.player.script_variables.get("pocket"), Some(&42));
}

#[test]
fn name_change_requires_non_whitespace_input_and_trims_edges() {
    assert_eq!(normalize_name_change_input(""), None);
    assert_eq!(normalize_name_change_input("   \t\n"), None);
    assert_eq!(
        normalize_name_change_input("  Alice Smith  "),
        Some("Alice Smith".to_string())
    );
}

#[test]
fn committed_name_change_stays_visible_when_drawn_during_fade() {
    let player = default_player();
    assert_eq!(dialogue_box_display_name("alice", true, &player), "Alice");
    assert_eq!(dialogue_box_display_name("élise", true, &player), "Élise");
    assert_eq!(dialogue_box_display_name("Alice", false, &player), "?");
}

#[test]
fn dialogue_asset_reports_are_grouped_and_catalog_webp_outfits() {
    let root = Path::new("target/test_dialogue_asset_reports/resources");
    let _ = std::fs::remove_dir_all(root.parent().unwrap());
    std::fs::create_dir_all(root.join("characters/amy/default")).unwrap();
    std::fs::create_dir_all(root.join("characters/amy/calling")).unwrap();
    std::fs::create_dir_all(root.join("characters/empty")).unwrap();
    std::fs::write(root.join("characters/amy/default/neutral.webp"), []).unwrap();
    std::fs::write(root.join("characters/amy/default/neutral.png"), []).unwrap();
    std::fs::write(root.join("characters/amy/calling/happy.webp"), []).unwrap();
    std::fs::write(root.join("characters/amy/portrait.webp"), []).unwrap();

    let mut references = DialogueAssetReferences::default();
    references
        .character_images
        .entry("amy".to_string())
        .or_default()
        .entry("/characters/amy/default/missing.webp".to_string())
        .or_default()
        .insert("dialogue_b.txt".to_string());
    references
        .character_images
        .entry("amy".to_string())
        .or_default()
        .entry("/characters/amy/default/neutral.webp".to_string())
        .or_default()
        .insert("dialogue_a.txt".to_string());
    references
        .scene_images
        .entry("/scenes/missing.webp".to_string())
        .or_default()
        .insert("dialogue_a.txt".to_string());
    references
        .movies
        .entry("/movies/missing.webm".to_string())
        .or_default()
        .insert("dialogue_a.txt".to_string());

    let (missing, character_count, scene_count, movie_count) =
        render_missing_dialogue_assets(&references, root);
    assert_eq!((character_count, scene_count, movie_count), (1, 1, 1));
    assert!(missing.contains(
        "amy\n  - target/test_dialogue_asset_reports/resources/characters/amy/default/missing.webp"
    ));
    assert!(!missing.contains("neutral.webp (referenced by"));

    let characters = scan_character_assets(&root.join("characters")).unwrap();
    let catalog = render_character_catalog(&characters);
    assert!(catalog.contains("## `amy`"));
    assert!(catalog.contains("- `default` **(default)**: `neutral`"));
    assert!(catalog.contains("- `calling`: `happy`"));
    assert!(catalog.contains("Standalone images (no outfit): `portrait`"));
    assert!(catalog.contains("## `empty`"));
    assert!(!catalog.contains("neutral.png"));

    let fallback_character = DisplayedCharacter {
        name: "amy".to_string(),
        emotion: "neutral".to_string(),
        height_factor: 1.0,
        image_path: "/characters/amy/default/neutral.webp".to_string(),
        requested_emotion: "waving".to_string(),
        outfit: "default".to_string(),
        mirrored: false,
    };
    assert_eq!(
        requested_character_image_path(&fallback_character),
        "/characters/amy/default/waving.webp"
    );
}

#[test]
fn lint_reports_missing_assets_without_failing_script_structure() {
    let root = Path::new("target/test_lint_missing_asset");
    let _ = std::fs::remove_dir_all(root);
    std::fs::create_dir_all(root).unwrap();
    std::fs::write(root.join("scene.txt"), "$scene definitely_missing\n").unwrap();

    let report = lint_dialogue_scripts(root, &default_player());
    assert!(report.errors.is_empty());
    assert!(report
        .warnings
        .iter()
        .any(|warning| warning.contains("missing scene file")));
}

#[test]
fn headless_playthrough_ignores_zero_byte_placeholders() {
    let root = Path::new("target/test_empty_playthrough");
    let _ = std::fs::remove_dir_all(root);
    std::fs::create_dir_all(root).unwrap();
    std::fs::write(root.join("planned_scene.txt"), []).unwrap();

    let report = headless_playthrough(root, &default_player());
    assert!(report.errors.is_empty());
    assert_eq!(report.paths_walked, 0);
}

// Verifies $label / $jump / $if parse correctly and that jump evaluation resolves labels.
#[test]
fn parse_flow_control_directives() {
    let script = r#"
mc neutral "Start line"
$if money >= 100 jump rich
mc neutral "You're broke"
$jump end
$label rich
mc neutral "You're rich"
$label end
mc neutral "The end"
"#;
    let path = "target/test_flow_control.txt";
    std::fs::write(path, script).unwrap();

    let player = default_player();
    let mut movies: Vec<MoviePlaying> = Vec::new();
    let sequence = DialogueSequence::from_file(path, &player, &mut movies).unwrap();

    assert_eq!(sequence.dialogues.len(), 4, "four dialogue lines expected");
    assert_eq!(
        sequence.dialogues[0].jumps.len(),
        1,
        "$if attaches to the line before it"
    );
    assert!(sequence.dialogues[0].jumps[0].condition.is_some());
    assert_eq!(
        sequence.dialogues[1].jumps.len(),
        1,
        "$jump attaches to the line before it"
    );
    assert!(sequence.dialogues[1].jumps[0].condition.is_none());
    assert_eq!(sequence.dialogues[2].label.as_deref(), Some("rich"));
    assert_eq!(sequence.dialogues[3].label.as_deref(), Some("end"));

    // Conditional jump: only taken when the player is rich.
    let mut broke = default_player();
    broke.set_resource("money", 0);
    assert_eq!(next_line(&sequence.dialogues, 0, &broke), Some(1));

    // Unconditional jump from "You're broke" goes to the end label.
    assert_eq!(next_line(&sequence.dialogues, 1, &broke), Some(3));

    // A rich player takes the conditional jump.
    let mut rich = default_player();
    rich.set_resource("money", 500);
    assert_eq!(next_line(&sequence.dialogues, 0, &rich), Some(2));
}

#[test]
fn back_tracks_the_visited_route_across_a_jump() {
    let script = r#"
mc neutral "Branch source"
$jump hug
mc neutral "Unvisited fallback"
$jump end
$label hug
nar neutral "First hugged line"
mina neutral "Second hugged line"
$label end
mc neutral "Afterwards"
"#;
    let mut player = default_player();
    let mut state = start_dialogue("test_back_across_jump", script, &mut player);

    // Forward follows 0 -> 2 -> 3. Raw index 1 is never displayed.
    state.advance_dialogue(&mut player).unwrap();
    assert_eq!(state.current_dialogue_index, 2);
    state.advance_dialogue(&mut player).unwrap();
    assert_eq!(state.current_dialogue_index, 3);

    // Back follows the visited trail 3 -> 2 -> 0, then forward replays 0 -> 2.
    state.go_back_dialogue(&mut player).unwrap();
    assert_eq!(state.current_dialogue_index, 2);
    state.go_back_dialogue(&mut player).unwrap();
    assert_eq!(state.current_dialogue_index, 0);
    state.advance_dialogue(&mut player).unwrap();
    assert_eq!(shown_text(&state), "First hugged line");

    // Fade-out also uses the visited source, not raw index 1 (the skipped fallback).
    assert_eq!(dialogue_index_during_fade(2, Some(0), None, Some(0.0)), 0);
    assert_eq!(dialogue_index_during_fade(2, Some(0), None, Some(1.0)), 2);
}

#[test]
fn ordinary_dialogue_entry_does_not_begin_under_a_black_fade() {
    assert_eq!(initial_dialogue_scene_fade(None), None);
    assert_eq!(initial_dialogue_scene_fade(Some(0)), Some(0.8));
}

#[test]
fn incoming_audio_waits_until_fade_in_starts() {
    let command = AudioCommand::PlaySfx {
        path: "/sounds/door.wav".to_string(),
        looped: false,
        persistent: false,
    };
    let mut pending = vec![command.clone()];

    assert!(take_audio_commands_for_presented_dialogue(&mut pending, Some(0.75), None,).is_empty());
    assert_eq!(pending, vec![command.clone()]);

    assert_eq!(
        take_audio_commands_for_presented_dialogue(&mut pending, Some(1.0), None),
        vec![command.clone()]
    );
    assert!(pending.is_empty());

    pending.push(command.clone());
    assert!(take_audio_commands_for_presented_dialogue(&mut pending, None, Some(0.5),).is_empty());
    assert_eq!(
        take_audio_commands_for_presented_dialogue(&mut pending, None, Some(1.0)),
        vec![command]
    );
}

#[test]
fn incoming_location_waits_until_fade_in_starts() {
    let mut location = Some("facade".to_string());
    let mut building = Some("school".to_string());
    let mut time = Some(2);

    assert_eq!(
        take_location_update_for_presented_dialogue(
            &mut location,
            &mut building,
            &mut time,
            Some(0.75),
        ),
        None
    );
    assert_eq!(location.as_deref(), Some("facade"));
    assert_eq!(building.as_deref(), Some("school"));
    assert_eq!(time, Some(2));

    assert_eq!(
        take_location_update_for_presented_dialogue(
            &mut location,
            &mut building,
            &mut time,
            Some(1.0),
        ),
        Some(("facade".to_string(), "school".to_string(), 2))
    );
    assert!(location.is_none());
    assert!(building.is_none());
    assert!(time.is_none());
}

#[test]
fn location_directive_requires_a_scene_fade() {
    let script = r#"
$characters mc $mirror freddy
freddy neutral "Move."
$location school facade sticky
$props karina_limousine
$scene car/luxury_limo nar "Freddy dragged me to the parking lot."
"#;
    let path = "target/test_location_scene_transition.txt";
    std::fs::write(path, script).unwrap();
    let player = default_player();
    let mut movies = Vec::new();
    let sequence = DialogueSequence::from_file(path, &player, &mut movies).unwrap();

    assert!(dialogue_location_changed(
        &sequence.dialogues[0],
        &sequence.dialogues[1]
    ));

    let incoming = &sequence.dialogues[1];
    let assets = dialogue_asset_paths(incoming, &[]);
    let location_path = location_background_path(
        incoming.new_location.as_deref().unwrap(),
        incoming.new_building.as_deref().unwrap(),
        incoming.time,
        &[],
    );
    assert!(assets.contains(&location_path));
    assert!(assets.contains(&"/scenes/car/luxury_limo.webp".to_string()));
    assert!(assets.contains(&"/props/karina_limousine.webp".to_string()));

    assert_eq!(
        location_background_path("facade", "cottage", u8::MAX, &[]),
        "/locations/cottage/facade/night.webp"
    );
    assert_eq!(
        location_background_path("facade", "cottage", u8::MAX, &["cottage".to_string()],),
        "/locations/cottage/facade/default.webp"
    );
    // A location without art for the variant falls back to its default picture.
    assert_eq!(
        location_background_path("facade", "school", u8::MAX, &[]),
        "/locations/school/facade/default.webp"
    );
}

#[test]
fn sound_directives_preserve_persistence_and_clear_explicitly() {
    let script = r#"
$sound ambience.wav $loop $persistent
mc neutral "Persistent starts"
mc neutral "Persistent continues" voice.wav
$clear_sound
mc neutral "Persistent stops"
mc neutral "No sound"
$sound click.wav
mc neutral "One shot"
mc neutral "Consumed"
"#;
    let path = "target/test_audio_directives.txt";
    std::fs::write(path, script).unwrap();
    let player = default_player();
    let mut movies = Vec::new();
    let sequence = DialogueSequence::from_file(path, &player, &mut movies).unwrap();

    let persistent = AudioCommand::PlaySfx {
        path: "/sounds/ambience.wav".to_string(),
        looped: true,
        persistent: true,
    };
    assert_eq!(sequence.dialogues[0].audio, vec![persistent.clone()]);
    assert_eq!(
        sequence.dialogues[1].audio,
        vec![
            persistent,
            AudioCommand::PlayVoice {
                path: "target/test_audio_directives/voice.wav".to_string(),
                looped: false,
                persistent: false,
            },
        ]
    );
    assert_eq!(sequence.dialogues[2].audio, vec![AudioCommand::StopSfx]);
    assert!(sequence.dialogues[3].audio.is_empty());
    assert_eq!(
        sequence.dialogues[4].audio,
        vec![AudioCommand::PlaySfx {
            path: "/sounds/click.wav".to_string(),
            looped: false,
            persistent: false,
        }]
    );
    assert!(sequence.dialogues[5].audio.is_empty());
}

#[test]
fn scene_with_only_audio_has_no_speaker_or_dialogue_text() {
    let script = "$scene school/bell sounds/school_bell.mp3\n";
    let path = "target/test_scene_with_only_audio.txt";
    std::fs::write(path, script).unwrap();
    let player = default_player();
    let mut movies = Vec::new();
    let sequence = DialogueSequence::from_file(path, &player, &mut movies).unwrap();

    assert_eq!(sequence.dialogues.len(), 1);
    let scene = &sequence.dialogues[0];
    assert_eq!(
        scene.scene_image.as_deref(),
        Some("/scenes/school/bell.webp")
    );
    assert!(scene.name.is_empty());
    assert!(scene.text.is_empty());
    assert_eq!(
        scene.audio,
        vec![AudioCommand::PlayVoice {
            path: "/sounds/school_bell.mp3".to_string(),
            looped: false,
            persistent: false,
        }]
    );
}

#[test]
fn music_resume_uses_the_latest_cue() {
    let script = r#"
$music happy
mc neutral "Opening"
mc neutral "Still happy"
$music sad
mc neutral "Now sad"
mc neutral "Still sad"
"#;
    let path = "target/test_music_resume.txt";
    std::fs::write(path, script).unwrap();
    let player = default_player();
    let mut movies = Vec::new();
    let sequence = DialogueSequence::from_file(path, &player, &mut movies).unwrap();

    assert_eq!(
        music_at_or_before(&sequence.dialogues, 1),
        Some(MusicType::named("happy"))
    );
    assert_eq!(
        music_at_or_before(&sequence.dialogues, 3),
        Some(MusicType::named("sad"))
    );
}

#[test]
fn ambience_directive_persists_until_changed() {
    let script = r#"
$ambience off
mc neutral "Quiet now"
mc neutral "Still quiet"
$ambience on
mc neutral "Ambience returns"
"#;
    let path = "target/test_ambience_directive.txt";
    std::fs::write(path, script).unwrap();
    let player = default_player();
    let mut movies = Vec::new();
    let sequence = DialogueSequence::from_file(path, &player, &mut movies).unwrap();

    assert!(!sequence.dialogues[0].ambience_enabled);
    assert!(!sequence.dialogues[1].ambience_enabled);
    assert!(sequence.dialogues[2].ambience_enabled);
    assert!(validate_script_instruction(&["$ambience", "off"]).is_ok());
    assert!(validate_script_instruction(&["$ambience", "maybe"]).is_err());
}

#[test]
fn manual_ambience_persists_until_default_is_restored() {
    let script = r#"
mc neutral "Location ambience"
$set_ambience_sound ardulin/hall_council.wav
mc neutral "Manual ambience"
mc neutral "Still manual"
$set_ambience_default
mc neutral "Location ambience again"
"#;
    let path = "target/test_manual_ambience_directive.txt";
    std::fs::write(path, script).unwrap();
    let player = default_player();
    let mut movies = Vec::new();
    let sequence = DialogueSequence::from_file(path, &player, &mut movies).unwrap();

    assert_eq!(sequence.dialogues[0].ambience_sound_override, None);
    assert_eq!(
        sequence.dialogues[1].ambience_sound_override.as_deref(),
        Some("ardulin/hall_council.wav")
    );
    assert_eq!(
        sequence.dialogues[2].ambience_sound_override.as_deref(),
        Some("ardulin/hall_council.wav")
    );
    assert_eq!(sequence.dialogues[3].ambience_sound_override, None);

    assert!(
        validate_script_instruction(&["$set_ambience_sound", "ardulin/hall_council.wav"]).is_ok()
    );
    assert!(validate_script_instruction(&["$set_ambience_sound", "../outside.wav"]).is_err());
    assert!(validate_script_instruction(&["$set_ambience_default"]).is_ok());
    assert!(validate_script_instruction(&["$set_ambience_default", "extra"]).is_err());
}

#[test]
fn named_height_factor_persists_until_character_reset() {
    let script = r#"
$characters sophia mc
sophia neutral "Standing before"
$height sophia kneeling_height
sophia neutral "Kneeling"
mc neutral "Still kneeling"
$height_reset sophia
sophia neutral "Standing again"
"#;
    let path = "target/test_height_factor_directive.txt";
    std::fs::write(path, script).unwrap();
    let player = default_player();
    let mut movies = Vec::new();
    let sequence = DialogueSequence::from_file(path, &player, &mut movies).unwrap();
    let factor = |index: usize, name: &str| {
        sequence.dialogues[index]
            .displayed_characters
            .as_ref()
            .unwrap()
            .iter()
            .find(|character| character.name == name)
            .unwrap()
            .height_factor
    };
    let configured_factor = crate::game_config::get().characters.height_factors["kneeling_height"];

    assert_eq!(factor(0, "sophia"), 1.0);
    assert_eq!(factor(1, "sophia"), configured_factor);
    assert_eq!(factor(2, "sophia"), configured_factor);
    assert_eq!(factor(2, "mc"), 1.0);
    assert_eq!(factor(3, "sophia"), 1.0);

    let standing = sequence.dialogues[0]
        .displayed_characters
        .as_ref()
        .unwrap()
        .iter()
        .find(|character| character.name == "sophia")
        .unwrap();
    let kneeling = sequence.dialogues[1]
        .displayed_characters
        .as_ref()
        .unwrap()
        .iter()
        .find(|character| character.name == "sophia")
        .unwrap();
    assert!(!displayed_character_visual_matches(standing, kneeling));
    assert!(validate_script_instruction(&["$height", "sophia", "kneeling_height"]).is_ok());
    assert!(validate_script_instruction(&["$height", "sophia", "unknown"]).is_err());
    assert!(validate_script_instruction(&["$height_reset", "sophia"]).is_ok());
}

#[test]
fn character_cross_fade_keeps_the_outgoing_height() {
    let outgoing = DisplayedCharacter {
        name: "__test_unknown".to_string(),
        emotion: "neutral".to_string(),
        height_factor: 0.5,
        image_path: "/characters/test/default/neutral.webp".to_string(),
        requested_emotion: "neutral".to_string(),
        outfit: "default".to_string(),
        mirrored: true,
    };
    let incoming = DisplayedCharacter {
        name: "__test_unknown".to_string(),
        emotion: "neutral".to_string(),
        height_factor: 1.0,
        image_path: "/characters/test/default/neutral.webp".to_string(),
        requested_emotion: "neutral".to_string(),
        outfit: "default".to_string(),
        mirrored: false,
    };

    // Position and orientation follow the incoming layout, while the outgoing snapshot
    // remains at half height and bottom-aligned until its fade completes.
    let (scale, dest) = displayed_character_cross_fade_transform(
        &outgoing, &incoming, 600.0, 1_200.0, 250.0, 700.0,
    );
    assert_eq!(scale, [0.25, 0.25]);
    assert_eq!(dest, [250.0, 400.0]);
}

#[test]
fn cutaway_uses_the_presented_building_facade() {
    let script = r#"
$location cottage den
$cutaway "Meanwhile, at the cottage..."
ava neutral "After"
"#;
    let path = "target/test_cutaway_directive.txt";
    std::fs::write(path, script).unwrap();
    let player = default_player();
    let mut movies = Vec::new();
    let sequence = DialogueSequence::from_file(path, &player, &mut movies).unwrap();

    assert_eq!(sequence.dialogues.len(), 2);
    assert!(sequence.dialogues[0].cutaway);
    assert_eq!(sequence.dialogues[0].name, "nar");
    assert_eq!(sequence.dialogues[0].text, "Meanwhile, at the cottage...");
    assert!(sequence.dialogues[0]
        .scene_image
        .as_deref()
        .is_some_and(|path| path.starts_with("/locations/cottage/facade/")));
    assert_eq!(
        sequence.dialogues[0].new_building.as_deref(),
        Some("cottage")
    );
    assert!(!sequence.dialogues[1].cutaway);

    assert!(validate_script_instruction(&["$cutaway", "unquoted"]).is_err());
    assert!(validate_script_instruction(&["$cutaway", "\"   \""]).is_err());
}

// Malformed $if lines must produce a readable error, not a panic or silent skip.
#[test]
fn parses_traffic_runner_as_its_own_instruction() {
    let script = r#"
mc neutral "Before"
$minigame traffic_runner
mc neutral "After"
"#;
    let path = "target/test_minigame_directive.txt";
    std::fs::write(path, script).unwrap();
    let player = default_player();
    let mut movies = Vec::new();
    let sequence = DialogueSequence::from_file(path, &player, &mut movies).unwrap();
    assert_eq!(sequence.dialogues.len(), 3);
    assert_eq!(sequence.dialogues[0].text, "Before");
    assert_eq!(
        sequence.dialogues[1].handoff,
        Some(Handoff::MiniGame(MiniGameId::for_test("traffic_runner")))
    );
    assert_eq!(sequence.dialogues[2].text, "After");
}

#[test]
fn rejects_unknown_or_malformed_minigames() {
    assert!(validate_script_instruction(&["$minigame"]).is_err());
    assert!(validate_script_instruction(&["$minigame", "unknown"]).is_err());
    assert!(validate_script_instruction(&["$minigame", "traffic_runner", "extra"]).is_err());
}

#[test]
fn bad_if_directive_errors() {
    let script = "mc neutral \"Hello\"\n$if frobnicate >= 3 jump nowhere\n";
    let path = "target/test_bad_if.txt";
    std::fs::write(path, script).unwrap();

    let player = default_player();
    let mut movies: Vec<MoviePlaying> = Vec::new();
    let result = DialogueSequence::from_file(path, &player, &mut movies);
    assert!(
        result.is_err(),
        "unknown $if subject should be a parse error"
    );
}

#[test]
fn malformed_directives_are_rejected_without_panicking() {
    assert!(validate_script_instruction(&["$change_emotion", "mc"]).is_err());
    assert!(validate_script_instruction(&["$character_activation", "home", "room", "1"]).is_err());
    assert!(validate_script_instruction(&["$mvoie", "intro"]).is_err());
    assert!(validate_script_instruction(&["$movie", "intro", "$limit", "soon"]).is_err());
    assert!(validate_script_instruction(&["$dialogue_box", "ornate"]).is_err());
    assert!(validate_script_instruction(&["$dialogue_box", "custom", "extra"]).is_err());
    assert!(validate_script_instruction(&["$sound", "effect.wav", "$typo"]).is_err());
    assert!(validate_script_instruction(&["$sound", "$loop"]).is_err());
}

#[test]
fn scoped_presence_and_interaction_directives_compile_into_outcomes() {
    let script = r#"
mc neutral "Setup"
$character_activation mina_home living_room 2 mina $id mina-evening $times 2 3 $days 1 2 $dialogue default
$set_next_interaction mina default $building mina_home $location living_room $label "Follow up" $once
$interaction_offer ask-mina mina default $label "Ask about school" $building mina_home $location living_room $times 2 $persistent
$clear_next_interaction mina $building mina_home $location kitchen
"#;
    let path = "target/test_scoped_interactions.txt";
    std::fs::write(path, script).unwrap();

    let player = default_player();
    let mut movies = Vec::new();
    let sequence = DialogueSequence::from_file(path, &player, &mut movies).unwrap();
    let effects = script_effects(&sequence.dialogues);
    let presences: Vec<&CharacterPresence> = effects
        .iter()
        .filter_map(|effect| match effect {
            ScriptEffect::Presence(presence) => Some(presence),
            _ => None,
        })
        .collect();
    assert_eq!(presences.len(), 1);
    assert_eq!(presences[0].building, "mina_home");
    assert_eq!(presences[0].location, "living_room");
    assert_eq!(presences[0].times, vec![2, 3]);
    let interactions: Vec<&InteractionOverride> = effects
        .iter()
        .filter_map(|effect| match effect {
            ScriptEffect::Interaction(interaction) => Some(interaction),
            _ => None,
        })
        .collect();
    assert_eq!(interactions.len(), 2);
    assert!(interactions
        .iter()
        .all(|offer| offer.building == "mina_home" && offer.location == "living_room"));
    let clears: Vec<&InteractionClear> = effects
        .iter()
        .filter_map(|effect| match effect {
            ScriptEffect::ClearInteraction(clear) => Some(clear),
            _ => None,
        })
        .collect();
    assert_eq!(clears.len(), 1);
    assert_eq!(clears[0].building, "mina_home");
    assert_eq!(clears[0].location, "kitchen");

    // Applying the script records the presence and the interactions on the player.
    let run = play(&sequence.dialogues, default_player(), &[]);
    assert!(run.player.character_presences.contains_key("mina-evening"));
    assert_eq!(run.player.interaction_overrides.len(), 2);
}

#[test]
fn dialogue_box_style_is_drawn_by_default_and_persists_until_changed() {
    let script = r#"
mc neutral "Default"
$dialogue_box custom
mc neutral "Custom normal"
$scene test/scene mc "Custom scene"
$movie test/movie mc "Custom movie"
$choices 1
mc neutral "Custom choice"
amy neutral "Custom response"
mc love 0
$dialogue_box drawn
mc neutral "Drawn again"
"#;
    let path = "target/test_dialogue_box_style.txt";
    std::fs::write(path, script).unwrap();

    let player = default_player();
    let mut movies = Vec::new();
    let sequence = DialogueSequence::from_file(path, &player, &mut movies).unwrap();

    assert_eq!(
        sequence.dialogues[0].dialogue_box_style,
        DialogueBoxStyle::DRAWN
    );
    assert_eq!(
        sequence.dialogues[1].dialogue_box_style,
        DialogueBoxStyle::CUSTOM
    );
    assert_eq!(
        sequence.dialogues[2].dialogue_box_style,
        DialogueBoxStyle::CUSTOM
    );
    assert_eq!(
        sequence.dialogues[3].dialogue_box_style,
        DialogueBoxStyle::CUSTOM
    );
    let menu = sequence.dialogues[4].choice_menu.as_ref().unwrap();
    assert_eq!(
        sequence.dialogues[4].dialogue_box_style,
        DialogueBoxStyle::CUSTOM
    );
    // The option's two lines follow the menu.
    let choice_line = menu.choices[0].line;
    assert_eq!(
        sequence.dialogues[choice_line].dialogue_box_style,
        DialogueBoxStyle::CUSTOM
    );
    assert_eq!(
        sequence.dialogues[choice_line + 1].dialogue_box_style,
        DialogueBoxStyle::CUSTOM
    );
    assert_eq!(
        sequence.dialogues[7].dialogue_box_style,
        DialogueBoxStyle::DRAWN
    );
}

#[test]
fn unavailable_custom_dialogue_box_falls_back_to_drawn_style() {
    assert_eq!(
        effective_dialogue_box_style(DialogueBoxStyle::CUSTOM, false),
        DialogueBoxStyle::DRAWN,
    );
    assert_eq!(
        effective_dialogue_box_style(DialogueBoxStyle::CUSTOM, true),
        DialogueBoxStyle::CUSTOM,
    );
    assert_eq!(
        effective_dialogue_box_style(DialogueBoxStyle::DRAWN, true),
        DialogueBoxStyle::DRAWN,
    );
}

#[test]
fn named_dialogue_themes_resolve_and_unknown_names_error() {
    // Built-ins occupy the reserved indices without needing config access.
    assert_eq!(
        DialogueBoxStyle::configured("drawn").unwrap(),
        DialogueBoxStyle::DRAWN
    );
    assert_eq!(
        DialogueBoxStyle::configured("Custom").unwrap(),
        DialogueBoxStyle::CUSTOM
    );

    // Themes shipped in presentation.json resolve by name, case-insensitively.
    let cinematic = DialogueBoxStyle::configured("cinematic").unwrap();
    assert_eq!(cinematic.name(), "cinematic");
    assert!(matches!(
        cinematic.theme().background,
        crate::game_config::DialogueThemeBackground::Scrim { .. }
    ));

    assert!(DialogueBoxStyle::configured("no_such_theme")
        .unwrap_err()
        .contains("unknown dialogue theme"));
}

#[test]
fn themes_without_an_image_background_never_fall_back() {
    // A scrim theme has nothing to load, so image availability must not demote it.
    let cinematic = DialogueBoxStyle::configured("cinematic").unwrap();
    assert_eq!(effective_dialogue_box_style(cinematic, false), cinematic);
}

#[test]
fn named_theme_layout_prefers_developer_override_then_shipped_block() {
    let floating = DialogueBoxStyle::configured("floating").unwrap();
    let bare = DialogueBoxStyle::configured("bare").unwrap();

    // A theme with no layout block inherits the LIVE drawn-family layout, so it tracks the
    // values tuned in developer_config.json rather than the compiled-in defaults.
    let mut developer = crate::settings::DeveloperConfig::default();
    developer.drawn_dialogue.layout.name_font_size_ratio = 0.5;
    assert_eq!(
        configured_dialogue_layout(&developer, bare).name_font_size_ratio,
        0.5
    );

    // A shipped layout block stands on its own and ignores the family layout.
    assert_eq!(
        configured_dialogue_layout(&developer, floating).name_top_offset_ratio,
        -0.22
    );

    // An editor-written override in developer config wins over the shipped block.
    let tuned = crate::settings::DialogueLayoutConfig {
        name_top_offset_ratio: 0.123,
        ..Default::default()
    };
    developer
        .theme_layouts
        .insert("floating".to_string(), tuned);
    assert_eq!(
        configured_dialogue_layout(&developer, floating).name_top_offset_ratio,
        0.123
    );

    // Editing seeds the override map from the effective (here: inherited) layout.
    let mut fresh = crate::settings::DeveloperConfig::default();
    fresh.drawn_dialogue.layout.name_font_size_ratio = 0.25;
    let seeded = configured_dialogue_layout_mut(&mut fresh, bare);
    assert_eq!(seeded.name_font_size_ratio, 0.25);
    assert!(fresh.theme_layouts.contains_key("bare"));
}

#[test]
fn scripts_can_select_named_dialogue_themes() {
    let script = r#"
mc neutral "Default"
$dialogue_box cinematic
mc neutral "Cinematic line"
$dialogue_box drawn
mc neutral "Back to drawn"
"#;
    let path = "target/test_dialogue_theme_selection.txt";
    std::fs::write(path, script).unwrap();

    let player = default_player();
    let mut movies = Vec::new();
    let sequence = DialogueSequence::from_file(path, &player, &mut movies).unwrap();

    assert_eq!(
        sequence.dialogues[0].dialogue_box_style,
        DialogueBoxStyle::DRAWN
    );
    assert_eq!(sequence.dialogues[1].dialogue_box_style.name(), "cinematic");
    assert_eq!(
        sequence.dialogues[2].dialogue_box_style,
        DialogueBoxStyle::DRAWN
    );
}

#[test]
fn movie_paths_modifiers_and_speaker_compile_independently() {
    let location = Some("room".to_string());
    let building = Some("home".to_string());
    let parts = vec![
        "$movie",
        "intro/base",
        "+",
        "intro/cut",
        "$limit",
        "5",
        "$movie_audio_loop",
        "ardulin/council.wav",
        "mc",
        "\"Hello there\"",
        "$no_loop",
    ];
    validate_script_instruction(&parts).unwrap();
    let mut movies = Vec::new();
    let outfits = HashMap::new();
    let aliases = HashMap::new();
    let ctx = ParseContext {
        dialogue_path: "resources/dialogues/test.txt",
        new_location: &location,
        new_building: &building,
        time: 0,
        background: None,
        props: None,
        name_reveal: None,
        input_audio: None,
        alt_outfits: &outfits,
        aliases: &aliases,
        dialogue_box_style: DialogueBoxStyle::DRAWN,
        ambience_enabled: true,
        ambience_sound_override: None,
    };
    let dialogue = parse_movie_dialogue(&parts, ctx, &mut movies);

    assert_eq!(dialogue.name, "mc");
    assert_eq!(dialogue.text, "Hello there");
    assert_eq!(movies[0].paths().len(), 2);
    assert_eq!(movies[0].max_duration_seconds(), Some(5.0));
    assert_eq!(movies[0].end_behavior(), crate::MovieEndBehavior::Loop);
    assert_eq!(
        movies[0].audio().cloned(),
        Some(MovieAudioTrack {
            path: "/sounds/ardulin/council.wav".to_string(),
            looped: true,
        })
    );
    assert!(dialogue.audio.is_empty());

    assert!(validate_script_instruction(&[
        "$movie",
        "intro/base",
        "$movie_audio",
        "effects/impact.wav",
    ])
    .is_ok());
    assert!(validate_script_instruction(&[
        "$movie",
        "intro/base",
        "$movie_audio",
        "effects/impact.wav",
        "$movie_audio_loop",
        "effects/loop.wav",
    ])
    .is_err());
    assert!(validate_script_instruction(&[
        "$movie",
        "intro/base",
        "$movie_audio_loop",
        "../outside.wav",
    ])
    .is_err());
}

#[test]
fn extensionless_movie_path_uses_an_existing_mp4() {
    assert_eq!(
        resolve_movie_asset_path("_fixtures/with_audio"),
        "/movies/_fixtures/with_audio.mp4"
    );
    assert_eq!(
        resolve_movie_asset_path("missing/movie"),
        "/movies/missing/movie.webm"
    );
}

#[test]
fn one_shot_movie_audio_compiles_as_movie_owned_audio() {
    let path = "target/test_one_shot_movie_audio.txt";
    std::fs::write(path, "$movie test/silent $movie_audio effects/impact.wav\n").unwrap();
    let player = default_player();
    let mut movies = Vec::new();
    DialogueSequence::from_file(path, &player, &mut movies).unwrap();

    assert_eq!(
        movies[0].audio().cloned(),
        Some(MovieAudioTrack {
            path: "/sounds/effects/impact.wav".to_string(),
            looped: false,
        })
    );
}

#[test]
fn repository_dialogue_library_validates() {
    let player = default_player();
    let count = validate_dialogue_scripts(crate::paths::game_path("dialogues"), &player).unwrap();
    assert!(count > 0);
}

const ROSE_SCRIPT: &str = r#"
mc neutral "Intro"
$label decision
$choices 2

mc neutral "Take the rose"
mc neutral "You took the rose"
ava love 5

mc neutral "Refuse it"
mc neutral "You refused"
ava love -5

$label after
mc neutral "Continuing"
mc neutral "The end"
"#;

fn ava_love(player: &Player) -> i32 {
    player.character_stats.find("ava").unwrap().stat("love")
}

// Advance a live dialogue until the line with `text` is on screen.
fn advance_to(state: &mut DialogueState, player: &mut Player, text: &str) {
    for _ in 0..50 {
        if shown_text(state) == text {
            return;
        }
        state.advance_dialogue(player).unwrap();
    }
    panic!("never reached {:?}", text);
}

// A save on an unchanged script resumes at exactly the saved line; the choice consequence was
// applied when the option was picked and lives in the saved player.
#[test]
fn unchanged_script_save_resumes_exactly() {
    let mut player = default_player();
    let before = ava_love(&player);
    let mut state = start_dialogue("test_save_exact", ROSE_SCRIPT, &mut player);
    state.advance_dialogue(&mut player).unwrap();
    assert!(state.current_dialogue_sequence.as_ref().unwrap().dialogues
        [state.current_dialogue_index]
        .choice_menu
        .is_some());
    if let Some(next) = state.choose_option(0, &mut player) {
        state.current_dialogue_index = next;
    }
    assert_eq!(ava_love(&player), before + 5);
    advance_to(&mut state, &mut player, "The end");
    let saved = state.to_saved_dialogue();

    let mut loaded_player = player.clone();
    let resumed = DialogueState::new_with_launch(&mut loaded_player, Some(saved), None).unwrap();
    assert_eq!(shown_text(&resumed), "The end");
    // Nothing is applied twice on resume.
    assert_eq!(ava_love(&loaded_player), before + 5);
}

// Edit the script after saving (lines inserted before the menu, options reordered) and the
// save still resumes at the same labeled position — also from inside a choice option.
#[test]
fn edited_script_save_recovers_via_labels() {
    let v2 = r#"
mc neutral "Brand new opening line"
mc neutral "Another new line"
mc neutral "Intro"
$label decision
$choices 3

mc neutral "Walk away"
mc neutral "You walked away"
ava love -10

mc neutral "Refuse it"
mc neutral "You refused"
ava love -5

mc neutral "Take the rose"
mc neutral "You took the rose"
ava love 5

$label after
mc neutral "Continuing"
mc neutral "The end"
"#;
    let mut player = default_player();
    let mut state = start_dialogue("test_save_recovery", ROSE_SCRIPT, &mut player);
    state.advance_dialogue(&mut player).unwrap();
    state.current_dialogue_index = state.choose_option(0, &mut player).unwrap();
    state.advance_dialogue(&mut player).unwrap();
    assert_eq!(shown_text(&state), "You took the rose");
    let in_option = state.to_saved_dialogue();
    advance_to(&mut state, &mut player, "The end");
    let at_end = state.to_saved_dialogue();

    // The script is edited after both saves.
    std::fs::write("target/test_save_recovery.txt", v2).unwrap();
    let mut movies = Vec::new();
    let sequence = DialogueSequence::from_file(
        "target/test_save_recovery.txt",
        &default_player(),
        &mut movies,
    )
    .unwrap();
    for (saved, expected) in [(&at_end, "The end"), (&in_option, "You took the rose")] {
        let resolved = resolve_saved_dialogue(&sequence, saved);
        assert!(resolved.recovery_note.is_some());
        assert_eq!(sequence.dialogues[resolved.current_index].text, expected);
    }
}

// Saves from the old layout (a picked menu replaced by its option's two lines) resume on the
// same line, and are granted what the old runtime would have applied at the end for lines
// already read — here the picked option's consequence.
#[test]
fn old_layout_save_resolves_and_keeps_its_choice_consequence() {
    let sequence = compile_script("test_save_old_layout", ROSE_SCRIPT);
    let menu = sequence
        .dialogues
        .iter()
        .position(|d| d.choice_menu.is_some())
        .unwrap();
    // Old layout: Intro, [Take the rose, You took the rose], Continuing, The end.
    let legacy = LegacyDialoguePosition {
        current_dialogue_index: 4,
        choices_history: vec![(menu, 0)],
        anchor_label: Some("after".to_string()),
        anchor_offset: 1,
        choice_anchors: vec![SavedChoiceAnchor {
            menu_label: Some("decision".to_string()),
            menu_offset: 0,
            option_text: "Take the rose".to_string(),
        }],
        call_stack: Vec::new(),
    };
    let saved = SavedDialogue {
        dialogue_file_path: "target/test_save_old_layout.txt".to_string(),
        script_hash: script_file_hash("target/test_save_old_layout.txt"),
        legacy: Some(legacy),
        ..SavedDialogue::default()
    };
    let resolved = resolve_saved_dialogue(&sequence, &saved);
    assert_eq!(sequence.dialogues[resolved.current_index].text, "The end");
    assert!(resolved.legacy_effects.iter().any(|effect| matches!(
        effect,
        ScriptEffect::Consequences(consequences) if consequences[0].change == 5
    )));
}

// $set writes variables, $if var reads them, and and/or combine left-to-right.
#[test]
fn set_and_var_conditions_drive_flow() {
    let script = r#"
mc neutral "Start"
$set met_elanor 1
$set courage +2
$if var met_elanor == 1 and var courage >= 2 jump both
mc neutral "Should be skipped"
$label both
mc neutral "Both conditions held"
$if var met_elanor == 0 or var courage >= 1 jump end
mc neutral "Also skipped"
$label end
mc neutral "The end"
"#;
    let sequence = compile_script("test_variables", script);
    // Both $set lines attach to the first dialogue.
    assert_eq!(sequence.dialogues[0].on_leave.len(), 2);

    let run = play(&sequence.dialogues, default_player(), &[]);
    assert_eq!(run.player.script_variables.get("met_elanor"), Some(&1));
    assert_eq!(run.player.script_variables.get("courage"), Some(&2));
    assert_eq!(
        texts(&sequence.dialogues, &run.shown),
        ["Start", "Both conditions held", "The end"]
    );
}

// Choice gates hide options while their condition fails; option $jump routes after the
// response; "none" means no stat consequences.
#[test]
fn choice_gates_and_option_jumps() {
    let script = r#"
mc neutral "Intro"
$choices 2

$if var bold >= 1
mc neutral "Brave option"
mc neutral "Brave response"
none $jump brave_path

mc neutral "Plain option"
mc neutral "Plain response"
ava love 1

mc neutral "After the menu"
$label brave_path
mc neutral "The end"
"#;
    let sequence = compile_script("test_choice_gates", script);
    let mut player = default_player();
    let menu_idx = sequence
        .dialogues
        .iter()
        .position(|d| d.choice_menu.is_some())
        .unwrap();
    let menu = sequence.dialogues[menu_idx].choice_menu.as_ref().unwrap();
    assert_eq!(menu.choices.len(), 2);
    assert!(menu.choices[0].condition.is_some());
    assert!(menu.choices[1].condition.is_none());
    assert_eq!(
        sequence.dialogues[menu.choices[0].line].text,
        "Brave option"
    );
    assert_eq!(
        sequence.dialogues[menu.choices[0].line + 1].text,
        "Brave response"
    );

    // Gate hides option 0 until the variable is set; indices stay the real ones.
    assert_eq!(visible_option_indices(menu, &player), vec![1]);
    player.script_variables.insert("bold".to_string(), 1);
    assert_eq!(visible_option_indices(menu, &player), vec![0, 1]);

    // The gated option jumps past the rest of the scene; the plain one continues after the
    // menu and applies its consequence.
    let love = ava_love(&player);
    let brave = play(&sequence.dialogues, player.clone(), &[0]);
    assert_eq!(
        texts(&sequence.dialogues, &brave.shown),
        ["Intro", "", "Brave option", "Brave response", "The end"]
    );
    assert_eq!(ava_love(&brave.player), love);
    let plain = play(&sequence.dialogues, player, &[1]);
    assert_eq!(
        texts(&sequence.dialogues, &plain.shown),
        [
            "Intro",
            "",
            "Plain option",
            "Plain response",
            "After the menu",
            "The end"
        ]
    );
    assert_eq!(ava_love(&plain.player), love + 1);
}

// The bug this layout fixes: effects inside a branch only happen on that branch.
#[test]
fn effects_in_an_untaken_branch_are_not_applied() {
    let script = r#"mc neutral "Pick"
$choices 2

mc neutral "A"
ava neutral "ok"
none $jump path_a

mc neutral "B"
ava neutral "ok"
none $jump path_b

$label path_a
$items lantern 5
$stats money 50
mc neutral "path a"
$jump finish

$label path_b
mc neutral "path b"

$label finish
mc neutral "done"
"#;
    let sequence = compile_script("test_branch_rewards", script);
    let lanterns = |player: &Player| {
        player
            .inventory
            .iter()
            .find(|item| item.item == "lantern")
            .map_or(0, |item| item.amount)
    };
    let start = default_player();
    let a = play(&sequence.dialogues, start.clone(), &[0]);
    assert_eq!(lanterns(&a.player), lanterns(&start) + 5);
    assert_eq!(a.player.resource("money"), start.resource("money") + 50);
    assert!(!a.outcome.is_empty());

    let b = play(&sequence.dialogues, start.clone(), &[1]);
    assert_eq!(lanterns(&b.player), lanterns(&start));
    assert_eq!(b.player.resource("money"), start.resource("money"));
    assert!(b.outcome.is_empty());
}

// A later `$if` sees what an earlier effect changed.
#[test]
fn conditions_see_effects_applied_earlier_in_the_script() {
    let script = r#"mc neutral "Payday"
$stats money absolute 1000
$if money >= 1000 jump rich
mc neutral "Still broke"
$label rich
mc neutral "Rich"
"#;
    let sequence = compile_script("test_effects_visible", script);
    let mut player = default_player();
    player.set_resource("money", 0);
    let run = play(&sequence.dialogues, player, &[]);
    assert_eq!(texts(&sequence.dialogues, &run.shown), ["Payday", "Rich"]);
}

// A hub menu can be returned to by jumping to its label after an option was picked.
#[test]
fn hub_menus_can_be_revisited() {
    let script = r#"mc neutral "start"
$label hub
$choices 2

mc neutral "Ask A"
ava neutral "A answer"
none $jump after_a

mc neutral "Leave"
ava neutral "bye"
none $jump end

$label after_a
mc neutral "back to hub"
$jump hub

$label end
mc neutral "done"
"#;
    let sequence = compile_script("test_hub_menu", script);
    let run = play(&sequence.dialogues, default_player(), &[0, 0, 1]);
    assert_eq!(
        texts(&sequence.dialogues, &run.shown),
        [
            "start",
            "",
            "Ask A",
            "A answer",
            "back to hub",
            "",
            "Ask A",
            "A answer",
            "back to hub",
            "",
            "Leave",
            "bye",
            "done"
        ]
    );
}

// Directives between a $label and its line run whenever the reader arrives at the label.
#[test]
fn directives_after_a_label_run_on_arrival() {
    let script = r#"mc neutral "Start"
$jump counted
mc neutral "Skipped"
$label counted
$set visits +1
$if var visits >= 2 jump done
mc neutral "Counted line"
$jump counted
$label done
mc neutral "Done"
"#;
    let sequence = compile_script("test_arrival_ops", script);
    let run = play(&sequence.dialogues, default_player(), &[]);
    assert_eq!(run.player.script_variables.get("visits"), Some(&2));
    assert_eq!(
        texts(&sequence.dialogues, &run.shown),
        ["Start", "Counted line", "Done"]
    );
}

// Back undoes everything the step did: `$set`s, effects and choice consequences.
#[test]
fn back_rolls_back_effects_sets_and_choices() {
    let script = r#"mc neutral "Before"
$set coins +1
$items lantern 1
mc neutral "After"
$choices 1

mc neutral "Be kind"
ava neutral "Thanks"
ava love 3

mc neutral "End"
"#;
    let mut player = default_player();
    let lanterns = |player: &Player| {
        player
            .inventory
            .iter()
            .find(|item| item.item == "lantern")
            .map_or(0, |item| item.amount)
    };
    let start_lanterns = lanterns(&player);
    let love = ava_love(&player);
    let mut state = start_dialogue("test_rollback", script, &mut player);

    state.advance_dialogue(&mut player).unwrap();
    assert_eq!(player.script_variables.get("coins"), Some(&1));
    assert_eq!(lanterns(&player), start_lanterns + 1);
    state.go_back_dialogue(&mut player).unwrap();
    assert_eq!(shown_text(&state), "Before");
    assert_eq!(player.script_variables.get("coins"), None);
    assert_eq!(lanterns(&player), start_lanterns);

    // Going forward again applies the step once, not twice.
    state.advance_dialogue(&mut player).unwrap();
    state.advance_dialogue(&mut player).unwrap();
    assert_eq!(player.script_variables.get("coins"), Some(&1));
    state.current_dialogue_index = state.choose_option(0, &mut player).unwrap();
    assert_eq!(ava_love(&player), love + 3);
    state.go_back_dialogue(&mut player).unwrap();
    assert!(state.current_dialogue_sequence.as_ref().unwrap().dialogues
        [state.current_dialogue_index]
        .choice_menu
        .is_some());
    assert_eq!(ava_love(&player), love);
}

// A scene whose opening lines take more than the player has is turned away up front.
#[test]
fn unaffordable_scenes_are_turned_away_before_they_start() {
    let script = r#"mc neutral "Buying the boat"
$stats money absolute -500
mc neutral "Sold!"
"#;
    let mut player = default_player();
    player.set_resource("money", 20);
    let state = start_dialogue("test_unaffordable", script, &mut player);
    let lines = &state.current_dialogue_sequence.as_ref().unwrap().dialogues;
    assert_eq!(lines.len(), 1);
    assert!(lines[0].text.contains("480"), "{}", lines[0].text);

    player.set_resource("money", 600);
    let state = start_dialogue("test_unaffordable", script, &mut player);
    assert_eq!(shown_text(&state), "Buying the boat");
}

// Typos in choice consequences are compile errors instead of changes that never happen.
#[test]
fn consequences_must_name_a_known_character_and_stat() {
    for line in ["ava lov +5", "nobody love +3"] {
        let script = format!(
            "mc neutral \"Pick\"\n$choices 1\n\nmc neutral \"A\"\nava neutral \"ok\"\n{}\n",
            line
        );
        std::fs::write("target/test_bad_consequence.txt", script).unwrap();
        let mut movies = Vec::new();
        let result = DialogueSequence::from_file(
            "target/test_bad_consequence.txt",
            &default_player(),
            &mut movies,
        );
        assert!(result.is_err(), "{} should be rejected", line);
    }
}

// $include splices the referenced file's lines in place; cycles are an error.
#[test]
fn include_splices_and_detects_cycles() {
    std::fs::create_dir_all("target/include_test").unwrap();
    std::fs::write(
        "target/include_test/shared.txt",
        "mc neutral \"Shared line\"\n",
    )
    .unwrap();
    std::fs::write(
        "target/include_test/main.txt",
        "mc neutral \"Before\"\n$include shared.txt\nmc neutral \"After\"\n",
    )
    .unwrap();
    let player = default_player();
    let mut movies = Vec::new();
    let sequence =
        DialogueSequence::from_file("target/include_test/main.txt", &player, &mut movies).unwrap();
    let texts: Vec<&str> = sequence.dialogues.iter().map(|d| d.text.as_str()).collect();
    assert_eq!(texts, vec!["Before", "Shared line", "After"]);
    assert_eq!(
        sequence.source_files,
        vec![
            "target/include_test/main.txt".to_string(),
            "target/include_test/shared.txt".to_string(),
        ]
    );

    let compiled = source_stamps(&sequence.source_files);
    std::fs::write(
        "target/include_test/shared.txt",
        "mc neutral \"Shared line changed\"\n",
    )
    .unwrap();
    assert_ne!(compiled, source_stamps(&sequence.source_files));

    std::fs::write(
        "target/include_test/loop_a.txt",
        "mc neutral \"A\"\n$include loop_b.txt\n",
    )
    .unwrap();
    std::fs::write("target/include_test/loop_b.txt", "$include loop_a.txt\n").unwrap();
    let mut movies = Vec::new();
    let result =
        DialogueSequence::from_file("target/include_test/loop_a.txt", &player, &mut movies);
    assert!(result.is_err(), "include cycle must be a parse error");
}

// $call jumps to a label and $return comes back to the line after the call site.
#[test]
fn call_and_return_resume_after_call_site() {
    let script = r#"
mc neutral "Before call"
$call greeting
mc neutral "After call"
$jump end
$label greeting
mc neutral "Inside subroutine"
$return
$label end
mc neutral "The end"
"#;
    let sequence = compile_script("test_call_return", script);
    let run = play(&sequence.dialogues, default_player(), &[]);
    assert_eq!(
        texts(&sequence.dialogues, &run.shown),
        ["Before call", "Inside subroutine", "After call", "The end"]
    );
    // $return with an empty stack falls through with a warning.
    assert_eq!(
        next_line(&sequence.dialogues, 2, &default_player()),
        Some(3)
    );
}

// A $call written right after a $label returns to the rest of that label's arrival directives.
#[test]
fn call_from_an_arrival_point_resumes_its_remaining_directives() {
    let script = r#"mc neutral "Start"
$jump scene
$label scene
$call setup
$set after_setup 1
mc neutral "Scene line"
$jump end
$label setup
mc neutral "Setting up"
$return
$label end
mc neutral "End"
"#;
    let sequence = compile_script("test_arrival_call", script);
    let run = play(&sequence.dialogues, default_player(), &[]);
    assert_eq!(
        texts(&sequence.dialogues, &run.shown),
        ["Start", "Setting up", "Scene line", "End"]
    );
    assert_eq!(run.player.script_variables.get("after_setup"), Some(&1));
}

// The tokenizer keeps spacing inside quotes and rejects unterminated quotes with a
// file:line error.
#[test]
fn quoted_text_spacing_survives_parsing() {
    let script = "mc neutral \"Two  spaces   stay\"  0.5\n";
    let path = "target/test_quotes.txt";
    std::fs::write(path, script).unwrap();
    let player = default_player();
    let mut movies = Vec::new();
    let sequence = DialogueSequence::from_file(path, &player, &mut movies).unwrap();
    assert_eq!(sequence.dialogues[0].text, "Two  spaces   stay");
    assert!((sequence.dialogues[0].image_scale - 0.5).abs() < 1e-6);

    std::fs::write(path, "mc neutral \"broken\n").unwrap();
    let mut movies = Vec::new();
    let result = DialogueSequence::from_file(path, &player, &mut movies);
    assert!(result.is_err(), "unterminated quote must be a parse error");
}

// A legacy save (no anchors, hash 0) on an unchanged script must land where it always did.
#[test]
fn legacy_save_still_resolves() {
    let sequence = compile_script(
        "test_save_legacy",
        "mc neutral \"One\"\nmc neutral \"Two\"\nmc neutral \"Three\"\n",
    );
    let saved = SavedDialogue {
        dialogue_file_path: "target/test_save_legacy.txt".to_string(),
        legacy: Some(LegacyDialoguePosition {
            current_dialogue_index: 2,
            anchor_offset: 2,
            ..LegacyDialoguePosition::default()
        }),
        ..SavedDialogue::default()
    };
    let resolved = resolve_saved_dialogue(&sequence, &saved);
    assert_eq!(sequence.dialogues[resolved.current_index].text, "Three");
}

fn never_built_screen(
    _ctx: &mut ggez::Context,
    _player: &mut Player,
) -> GameResult<Box<dyn crate::GameState>> {
    unreachable!("the handoff only names the screen; the shell builds it")
}

// `$screen` hands the reader to a registered screen. Stepping past the line runs the directives
// written after it, so the screen sees them and the dialogue resumes on the following line.
#[test]
fn screen_directive_hands_off_after_running_its_directives() {
    crate::game_state::register_screen("test_journal", never_built_screen);
    let script = "mc neutral \"Before\"\n$screen test_journal\n$set journal_read true\nmc neutral \"After\"\n";
    let mut player = default_player();
    let mut state = start_dialogue("test_screen_handoff", script, &mut player);
    assert_eq!(shown_text(&state), "Before");
    assert!(state.take_handoff(&mut player).is_none());

    state.advance_dialogue(&mut player).unwrap();
    let next = state.take_handoff(&mut player);
    assert!(
        matches!(&next, Some(GameStateType::Custom(name)) if name == "test_journal"),
        "{:?}",
        next.is_some()
    );
    assert_eq!(shown_text(&state), "After");
    assert_eq!(player.script_variables.get("journal_read"), Some(&1));
}

#[test]
fn screen_directive_needs_a_registered_screen() {
    let path = "target/test_unknown_screen.txt";
    std::fs::write(path, "mc neutral \"Hi\"\n$screen no_such_screen\n").unwrap();
    let player = default_player();
    let mut movies = Vec::new();
    let error = DialogueSequence::from_file(path, &player, &mut movies)
        .err()
        .expect("an unregistered screen is a script error")
        .to_string();
    assert!(
        error.contains("unknown screen 'no_such_screen'"),
        "{}",
        error
    );
}

// Coming back from a handed-off screen rebuilds the dialogue from the snapshot taken as it
// left: the reader lands on the line after `$screen`, and the directives after it ran once.
#[test]
fn a_handoff_resumes_on_the_following_line() {
    crate::game_state::register_screen("test_resume_journal", never_built_screen);
    let script = "mc neutral \"Before\"\n$screen test_resume_journal\n$stats money 7\nmc neutral \"After\"\nmc neutral \"Later\"\n";
    let mut player = default_player();
    let money = player.resource("money");
    let mut state = start_dialogue("test_handoff_resume", script, &mut player);
    state.advance_dialogue(&mut player).unwrap();
    assert!(state.take_handoff(&mut player).is_some());
    let snapshot = state.to_saved_dialogue();

    let resumed = DialogueState::new_with_launch(&mut player, Some(snapshot), None).unwrap();
    assert_eq!(shown_text(&resumed), "After");
    assert_eq!(player.resource("money"), money + 7);
}

// `$minigame` used to skip the directives written after it; it now runs them on the way out.
#[test]
fn minigame_handoff_runs_the_directives_after_it() {
    let script =
        "mc neutral \"Before\"\n$minigame traffic_runner\n$set raced true\nmc neutral \"After\"\n";
    let mut player = default_player();
    let mut state = start_dialogue("test_minigame_handoff", script, &mut player);
    state.advance_dialogue(&mut player).unwrap();
    let next = state.take_handoff(&mut player);
    assert!(matches!(
        next,
        Some(GameStateType::MiniGame { ref game, options })
            if game.as_str() == "traffic_runner"
                && options.return_to == MiniGameReturnTarget::Dialogue
    ));
    assert_eq!(shown_text(&state), "After");
    assert_eq!(player.script_variables.get("raced"), Some(&1));
}

// Positions index the include-expanded script, so editing an included file is a script change:
// the save must re-anchor instead of trusting the raw index.
#[test]
fn editing_an_included_file_still_resumes_on_the_saved_line() {
    std::fs::create_dir_all("target/include_edit_test").unwrap();
    std::fs::write("target/include_edit_test/shared.txt", "mc neutral \"S1\"\n").unwrap();
    std::fs::write(
        "target/include_edit_test/main.txt",
        "$include shared.txt\nmc neutral \"A\"\nmc neutral \"B\"\nmc neutral \"C\"\n",
    )
    .unwrap();
    let mut player = default_player();
    let mut state = DialogueState::new_with_launch(
        &mut player,
        None,
        Some(DialogueLaunch::Script(
            "target/include_edit_test/main.txt".into(),
        )),
    )
    .unwrap();
    advance_to(&mut state, &mut player, "B");
    let saved = state.to_saved_dialogue();
    std::fs::write(
        "target/include_edit_test/shared.txt",
        "mc neutral \"S1\"\nmc neutral \"S2\"\nmc neutral \"S3\"\n",
    )
    .unwrap();
    let mut loaded = player.clone();
    let resumed = DialogueState::new_with_launch(&mut loaded, Some(saved), None).unwrap();
    assert_eq!(shown_text(&resumed), "B");
}

// A script without labels anchors on the start of the file; lines inserted above the saved
// line must not move the resume point onto a neighbour.
#[test]
fn inserted_lines_without_labels_resume_on_the_saved_line() {
    let path = "target/test_fingerprint_anchor.txt";
    std::fs::write(
        path,
        "mc neutral \"One\"\nmc neutral \"Two\"\nmc neutral \"Three\"\n",
    )
    .unwrap();
    let mut player = default_player();
    let mut state = DialogueState::new_with_launch(
        &mut player,
        None,
        Some(DialogueLaunch::Script(path.into())),
    )
    .unwrap();
    advance_to(&mut state, &mut player, "Two");
    let saved = state.to_saved_dialogue();
    std::fs::write(
        path,
        "mc neutral \"Zero\"\nmc neutral \"Half\"\nmc neutral \"One\"\nmc neutral \"Two\"\nmc neutral \"Three\"\n",
    )
    .unwrap();
    let mut loaded = player.clone();
    let resumed = DialogueState::new_with_launch(&mut loaded, Some(saved), None).unwrap();
    assert_eq!(shown_text(&resumed), "Two");
}

// A save made inside a `$call`ed block keeps its return point when the script is edited.
#[test]
fn call_return_point_survives_a_script_edit() {
    let path = "target/test_call_anchor.txt";
    let script = |extra: &str| {
        format!(
            "mc neutral \"Start\"\n$call sub\nmc neutral \"Back home\"\n$jump done\n$label sub\n{}mc neutral \"Inside\"\n$return\n$label done\nmc neutral \"End\"\n",
            extra
        )
    };
    std::fs::write(path, script("")).unwrap();
    let mut player = default_player();
    let mut state = DialogueState::new_with_launch(
        &mut player,
        None,
        Some(DialogueLaunch::Script(path.into())),
    )
    .unwrap();
    advance_to(&mut state, &mut player, "Inside");
    let saved = state.to_saved_dialogue();
    std::fs::write(
        path,
        format!(
            "mc neutral \"Prologue\"\n{}",
            script("mc neutral \"New\"\n")
        ),
    )
    .unwrap();
    let mut loaded = player.clone();
    let mut resumed = DialogueState::new_with_launch(&mut loaded, Some(saved), None).unwrap();
    assert_eq!(shown_text(&resumed), "Inside");
    resumed.advance_dialogue(&mut loaded).unwrap();
    assert_eq!(shown_text(&resumed), "Back home");
}

// Back restores the player's script RNG with everything else: reading forward again rolls the
// same reward instead of offering a re-roll.
#[test]
fn back_then_forward_replays_the_same_random_reward() {
    let script =
        "mc neutral \"Before\"\n$stats money random 100 0.1 10.0 1.0\nmc neutral \"After\"\n";
    let mut player = default_player();
    let mut state = start_dialogue("test_replay_reward", script, &mut player);
    advance_to(&mut state, &mut player, "After");
    let first = player.resource("money");
    for _ in 0..10 {
        state.go_back_dialogue(&mut player).unwrap();
        assert_eq!(shown_text(&state), "Before");
        advance_to(&mut state, &mut player, "After");
        assert_eq!(player.resource("money"), first);
    }
}

#[test]
fn back_then_forward_replays_the_same_chance_branch() {
    let script = "mc neutral \"Roll\"\n$if chance < 50 jump heads\nmc neutral \"Tails\"\n$jump end\n$label heads\nmc neutral \"Heads\"\n$label end\nmc neutral \"End\"\n";
    let mut player = default_player();
    let mut state = start_dialogue("test_replay_chance", script, &mut player);
    state.advance_dialogue(&mut player).unwrap();
    let branch = shown_text(&state);
    for _ in 0..10 {
        state.go_back_dialogue(&mut player).unwrap();
        state.advance_dialogue(&mut player).unwrap();
        assert_eq!(shown_text(&state), branch);
    }
}

#[test]
fn choice_gates_cannot_roll_chance() {
    let path = "target/test_chance_gate.txt";
    std::fs::write(
        path,
        "mc neutral \"Pick\"\n$choices 1\n$if chance < 50\nmc neutral \"Lucky\"\nmc neutral \"Yes\"\nnone\nmc neutral \"End\"\n",
    )
    .unwrap();
    let mut movies = Vec::new();
    let error = DialogueSequence::from_file(path, &default_player(), &mut movies)
        .err()
        .expect("chance in a choice gate must be rejected");
    assert!(error.to_string().contains("cannot use chance"), "{}", error);
}

// Only plain decimals end unquoted text: words the float parser accepts ("Nan", "inf") are
// prose, and a number followed by more words is reported.
#[test]
fn unquoted_text_keeps_float_like_words_and_reports_cuts() {
    let sequence = compile_script(
        "test_unquoted_text",
        "mc neutral Hi Nan how are you\nmc neutral I have 3 apples\nmc neutral Hello 1.2\n",
    );
    assert_eq!(sequence.dialogues[0].text, "Hi Nan how are you");
    assert_eq!(sequence.dialogues[1].text, "I have");
    assert_eq!(sequence.warnings.len(), 1, "{:?}", sequence.warnings);
    assert!(
        sequence.warnings[0].contains(":2:"),
        "{:?}",
        sequence.warnings
    );
}

#[test]
fn ogg_and_flac_voice_files_are_recognized() {
    let sequence = compile_script(
        "test_voice_formats",
        "ava neutral \"One\" one.ogg\nava neutral \"Two\" two.FLAC\n",
    );
    for (line, file) in sequence.dialogues.iter().zip(["one.ogg", "two.FLAC"]) {
        assert!(
            line.audio.iter().any(|command| matches!(
                command,
                AudioCommand::PlayVoice { path, .. } if path.ends_with(file)
            )),
            "{:?}",
            line.audio
        );
    }
}

#[test]
fn jumping_into_an_inherited_scene_is_a_lint_warning() {
    let sequence = compile_script(
        "test_inherited_scene",
        "$background beach\nmc neutral \"At the beach\"\n$jump meet\n$background forest\nmc neutral \"In the forest\"\n$label meet\nmc neutral \"Where am I?\"\n",
    );
    let warnings = inherited_scene_warnings(Path::new("test.txt"), &sequence);
    assert_eq!(warnings.len(), 1, "{:?}", warnings);

    // Setting the scene after the label is the intended fix and silences it.
    let fixed = compile_script(
        "test_inherited_scene_fixed",
        "$background beach\nmc neutral \"At the beach\"\n$jump meet\n$background forest\nmc neutral \"In the forest\"\n$label meet\n$background beach\nmc neutral \"Where am I?\"\n",
    );
    assert!(inherited_scene_warnings(Path::new("test.txt"), &fixed).is_empty());
}

// Skip lands on the final line without running what leaving it would (the step that ended the
// script is undone), and never walks past a choice menu for a player.
#[test]
fn skip_stops_on_the_final_line_and_at_menus() {
    let mut player = default_player();
    let before = player.resource("money");
    let mut state = start_dialogue(
        "test_skip_final",
        "mc neutral \"A\"\nmc neutral \"B\"\nmc neutral \"C\"\n$stats money absolute 50\n",
        &mut player,
    );
    // Skip stops at unread text by default; these lines count as read.
    let lines = state
        .current_dialogue_sequence
        .as_ref()
        .unwrap()
        .dialogues
        .len();
    for index in 0..lines {
        if let Some(id) = state.line_seen_id(index) {
            crate::seen_history::mark_line_seen(id);
        }
    }
    state.skip_to_last_dialogue(&mut player);
    assert_eq!(shown_text(&state), "C");
    assert_eq!(player.resource("money"), before);
    assert_eq!(state.backlog.len(), 2);

    let mut player = default_player();
    let mut state = start_dialogue("test_skip_menu", ROSE_SCRIPT, &mut player);
    state.skip_to_last_dialogue(&mut player);
    assert!(state.current_dialogue_sequence.as_ref().unwrap().dialogues
        [state.current_dialogue_index]
        .choice_menu
        .is_some());
}

// Choices are reachable without a mouse: Down/Up move the highlight over the pickable options
// (wrapping), Enter picks the highlighted one, and a digit picks directly.
#[test]
fn keyboard_moves_the_choice_highlight_and_picks() {
    use super::events::{choice_key_action, ChoiceKey};
    let options = [0, 2, 3];
    assert_eq!(
        choice_key_action(&options, None, KeyCode::Down),
        Some(ChoiceKey::Highlight(0))
    );
    assert_eq!(
        choice_key_action(&options, Some(0), KeyCode::Down),
        Some(ChoiceKey::Highlight(2))
    );
    assert_eq!(
        choice_key_action(&options, Some(3), KeyCode::Down),
        Some(ChoiceKey::Highlight(0))
    );
    assert_eq!(
        choice_key_action(&options, None, KeyCode::Up),
        Some(ChoiceKey::Highlight(3))
    );
    assert_eq!(
        choice_key_action(&options, Some(2), KeyCode::Return),
        Some(ChoiceKey::Pick(2))
    );
    assert_eq!(choice_key_action(&options, None, KeyCode::Return), None);
    assert_eq!(
        choice_key_action(&options, None, KeyCode::Key3),
        Some(ChoiceKey::Pick(3))
    );
    assert_eq!(choice_key_action(&options, None, KeyCode::Key4), None);
}

#[test]
fn picking_a_choice_runs_its_line_and_back_returns_to_the_menu() {
    let mut player = default_player();
    let before = ava_love(&player);
    let mut state = start_dialogue("test_pick_choice", ROSE_SCRIPT, &mut player);
    state.advance_dialogue(&mut player).unwrap();
    state.pick_choice(1, &mut player);
    assert_eq!(shown_text(&state), "Refuse it");
    assert_eq!(ava_love(&player), before - 5);
    state.go_back_dialogue(&mut player).unwrap();
    assert_eq!(ava_love(&player), before);
    assert!(state.current_dialogue_sequence.as_ref().unwrap().dialogues
        [state.current_dialogue_index]
        .choice_menu
        .is_some());
}
