//! Tests for the dialogue module.

use super::*;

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

    let mut items = Vec::new();
    parse_items(&vec!["$items", "\"Canali suit\"", "-1"], &mut items);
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
    match validate_dialogue_scripts("resources/dialogues", &player) {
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
    let path = "target/test_sticky_time.txt";
    std::fs::write(path, "$time 2 sticky\nmc neutral \"Done\"\n").unwrap();

    let player = default_player();
    let mut movies = Vec::new();
    let (sequence, final_time, ..) =
        DialogueSequence::from_file(path, &player, &mut movies).unwrap();

    assert_eq!(final_time, Some(2));
    assert!(sequence.sticky_time_on_exit);

    std::fs::write(path, "$time 2 sticky\n$time 1\nmc neutral \"Done\"\n").unwrap();
    let (sequence, final_time, ..) =
        DialogueSequence::from_file(path, &player, &mut movies).unwrap();

    assert_eq!(final_time, Some(1));
    assert!(!sequence.sticky_time_on_exit);
}

#[test]
fn message_script_reward_is_validated_and_preserved() {
    let path = "target/test_message_script_reward.txt";
    std::fs::write(
        path,
        "$receive_message_script _fixtures/stella_first\nmc neutral \"Done\"\n",
    )
    .unwrap();
    let player = default_player();
    let mut movies = Vec::new();
    let (_, _, _, _, _, _, rewards, _, _) =
        DialogueSequence::from_file(path, &player, &mut movies).unwrap();
    assert!(matches!(
        rewards.as_deref(),
        Some([PhoneMessageReward::IncomingScript(id)]) if id == "_fixtures/stella_first"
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
    assert!(error.contains("resources/messages/_fixtures/does_not_exist.txt"));

    std::fs::write(
        path,
        "$send_message_script _fixtures/mc_first\nmc neutral \"Done\"\n",
    )
    .unwrap();
    let (_, _, _, _, _, _, rewards, _, _) =
        DialogueSequence::from_file(path, &player, &mut movies).unwrap();
    assert!(matches!(
        rewards.as_deref(),
        Some([PhoneMessageReward::OutgoingScript(id)]) if id == "_fixtures/mc_first"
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
    player.player_stats.money = 0;
    let mut movies = Vec::new();
    let (sequence, ..) = DialogueSequence::from_file(path, &player, &mut movies).unwrap();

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

    player.player_stats.money = 150;
    player.script_variables.insert("secret".to_string(), 1);
    assert_eq!(visible_option_indices(menu, &player), vec![0, 1, 2]);
    assert!(!option_locked(&menu.choices[2], &player));
    assert_eq!(selectable_option_indices(menu, &player), vec![0, 1, 2]);
}

#[test]
fn placeholders_interpolate_names_stats_and_script_variables() {
    let mut player = default_player();
    player.player_stats.money = 75;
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

    let (sequence, ..) = DialogueSequence::from_file(path, &player, &mut movies).unwrap();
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
    player.player_stats.money = 42;
    let mut movies = Vec::new();
    let (sequence, ..) = DialogueSequence::from_file(path, &player, &mut movies).unwrap();

    // Both the $set and the $random jump attach to the "Start" line.
    assert_eq!(sequence.dialogues[0].variable_sets.len(), 1);
    assert_eq!(sequence.dialogues[0].jumps.len(), 1);
    assert_eq!(sequence.dialogues[2].label.as_deref(), Some("lucky"));

    crate::script_ir::apply_variable_sets(&sequence.dialogues[0].variable_sets, &mut player);
    assert_eq!(player.script_variables.get("pocket"), Some(&42));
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
    let (sequence, ..) = DialogueSequence::from_file(path, &player, &mut movies).unwrap();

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
    let expected = if player.player_stats.money >= 100 {
        Some(2)
    } else {
        None
    };
    assert_eq!(
        evaluate_flow(&sequence.dialogues, 0, &player, &mut Vec::new()),
        expected
    );

    // Unconditional jump from "You're broke" goes to the end label.
    assert_eq!(
        evaluate_flow(&sequence.dialogues, 1, &player, &mut Vec::new()),
        Some(3)
    );

    // A rich player takes the conditional jump.
    let mut rich = default_player();
    rich.player_stats.money = 500;
    assert_eq!(
        evaluate_flow(&sequence.dialogues, 0, &rich, &mut Vec::new()),
        Some(2)
    );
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
    let path = "target/test_back_across_jump.txt";
    std::fs::write(path, script).unwrap();

    let player = default_player();
    let mut movies = Vec::new();
    let (sequence, ..) = DialogueSequence::from_file(path, &player, &mut movies).unwrap();
    let mut trail = Vec::new();
    let mut call_stack = Vec::new();

    // Forward follows 0 -> 2 -> 3. Raw index 1 was never displayed.
    let mut current = 0;
    trail.push(current);
    current = evaluate_flow(&sequence.dialogues, current, &player, &mut call_stack).unwrap();
    assert_eq!(current, 2);
    trail.push(current);
    current += 1;
    assert_eq!(current, 3);

    // Back follows the visited trail 3 -> 2 -> 0, then forward replays 0 -> 2.
    current = previous_visited_dialogue(current, &mut trail).unwrap();
    assert_eq!(current, 2);
    current = previous_visited_dialogue(current, &mut trail).unwrap();
    assert_eq!(current, 0);
    current = evaluate_flow(&sequence.dialogues, current, &player, &mut call_stack).unwrap();
    assert_eq!(current, 2);
    assert_eq!(sequence.dialogues[current].text, "First hugged line");

    // Fade-out also uses the visited source, not raw index 1 (the skipped fallback).
    assert_eq!(
        dialogue_index_during_fade(current, Some(0), None, Some(0.0)),
        0
    );
    assert_eq!(
        dialogue_index_during_fade(current, Some(0), None, Some(1.0)),
        current
    );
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
    let (sequence, ..) = DialogueSequence::from_file(path, &player, &mut movies).unwrap();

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
        location_background_path("facade", "school", u8::MAX, &[]),
        "/locations/school/facade/night.webp"
    );
    assert_eq!(
        location_background_path("facade", "school", u8::MAX, &["school".to_string()],),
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
    let (sequence, ..) = DialogueSequence::from_file(path, &player, &mut movies).unwrap();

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
    let (sequence, ..) = DialogueSequence::from_file(path, &player, &mut movies).unwrap();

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
    let (sequence, ..) = DialogueSequence::from_file(path, &player, &mut movies).unwrap();

    assert_eq!(
        music_at_or_before(&sequence.dialogues, 1),
        Some(MusicType::Happy)
    );
    assert_eq!(
        music_at_or_before(&sequence.dialogues, 3),
        Some(MusicType::Sad)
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
    let (sequence, ..) = DialogueSequence::from_file(path, &player, &mut movies).unwrap();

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
    let (sequence, ..) = DialogueSequence::from_file(path, &player, &mut movies).unwrap();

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
    let (sequence, ..) = DialogueSequence::from_file(path, &player, &mut movies).unwrap();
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
$location school sophia_classroom
$cutaway "Meanwhile, at Xes High..."
sophia neutral "After"
"#;
    let path = "target/test_cutaway_directive.txt";
    std::fs::write(path, script).unwrap();
    let player = default_player();
    let mut movies = Vec::new();
    let (sequence, ..) = DialogueSequence::from_file(path, &player, &mut movies).unwrap();

    assert_eq!(sequence.dialogues.len(), 2);
    assert!(sequence.dialogues[0].cutaway);
    assert_eq!(sequence.dialogues[0].name, "nar");
    assert_eq!(sequence.dialogues[0].text, "Meanwhile, at Xes High...");
    assert!(sequence.dialogues[0]
        .scene_image
        .as_deref()
        .is_some_and(|path| path.starts_with("/locations/school/facade/")));
    assert_eq!(
        sequence.dialogues[0].new_building.as_deref(),
        Some("school")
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
    let (sequence, ..) = DialogueSequence::from_file(path, &player, &mut movies).unwrap();
    assert_eq!(sequence.dialogues.len(), 3);
    assert_eq!(sequence.dialogues[0].text, "Before");
    assert_eq!(
        sequence.dialogues[1]
            .minigame
            .as_ref()
            .map(MiniGameId::as_str),
        Some("traffic_runner")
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
    let (sequence, _, _, _, _, _, _, _, legacy_activations) =
        DialogueSequence::from_file(path, &player, &mut movies).unwrap();

    assert_eq!(sequence.presence_activations.len(), 1);
    assert_eq!(sequence.presence_activations[0].building, "mina_home");
    assert_eq!(sequence.presence_activations[0].location, "living_room");
    assert_eq!(sequence.presence_activations[0].times, vec![2, 3]);
    assert!(legacy_activations.is_empty());
    assert_eq!(sequence.interaction_overrides.len(), 2);
    assert!(sequence
        .interaction_overrides
        .iter()
        .all(|offer| { offer.building == "mina_home" && offer.location == "living_room" }));
    assert_eq!(sequence.interaction_clears.len(), 1);
    assert_eq!(sequence.interaction_clears[0].building, "mina_home");
    assert_eq!(sequence.interaction_clears[0].location, "kitchen");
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
    let (sequence, ..) = DialogueSequence::from_file(path, &player, &mut movies).unwrap();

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
    assert_eq!(
        menu.choices[0].choice_dialogue.dialogue_box_style,
        DialogueBoxStyle::CUSTOM
    );
    assert_eq!(
        menu.choices[0].response_dialogue.dialogue_box_style,
        DialogueBoxStyle::CUSTOM
    );
    assert_eq!(
        sequence.dialogues[5].dialogue_box_style,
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
    let mut tuned = crate::settings::DialogueLayoutConfig::default();
    tuned.name_top_offset_ratio = 0.123;
    developer.theme_layouts.insert("floating".to_string(), tuned);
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
    let (sequence, ..) = DialogueSequence::from_file(path, &player, &mut movies).unwrap();

    assert_eq!(
        sequence.dialogues[0].dialogue_box_style,
        DialogueBoxStyle::DRAWN
    );
    assert_eq!(
        sequence.dialogues[1].dialogue_box_style.name(),
        "cinematic"
    );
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
        resolve_movie_asset_path("susie/first_bj"),
        "/movies/susie/first_bj.mp4"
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
    let count = validate_dialogue_scripts("resources/dialogues", &player).unwrap();
    assert!(count > 0);
}

// Save on an unchanged script must replay exactly: same choice indices, same consequences,
// same resume position.
#[test]
fn unchanged_script_save_replays_exactly() {
    let script = r#"
mc neutral "Intro"
$label decision
$choices 2

mc neutral "Take the rose"
mc neutral "You took the rose"
mina love 5

mc neutral "Refuse it"
mc neutral "You refused"
mina love -5

$label after
mc neutral "Continuing"
mc neutral "The end"
"#;
    let path = "target/test_save_exact.txt";
    std::fs::write(path, script).unwrap();
    let player = default_player();
    let mut movies = Vec::new();
    let (sequence, ..) = DialogueSequence::from_file(path, &player, &mut movies).unwrap();

    // Simulate playing: pick option 0 at the menu (index 1), then stand on the last line.
    let menu_idx = sequence
        .dialogues
        .iter()
        .position(|d| d.choice_menu.is_some())
        .unwrap();
    let mut spliced = sequence.initial_dialogues.clone();
    splice_choice(&mut spliced, menu_idx, 0);
    let history = vec![(menu_idx, 0)];
    let position = spliced.len() - 1;
    let (anchor_label, anchor_offset) = nearest_label_at_or_before(&spliced, position);
    let saved = SavedDialogue {
        current_dialogue_index: position,
        choices_history: history.clone(),
        dialogue_file_path: path.to_string(),
        saved_quest_item_id: None,
        saved_quest_character: None,
        script_hash: script_file_hash(path),
        anchor_label,
        anchor_offset,
        choice_anchors: build_save_anchors(&sequence.initial_dialogues, &history),
        call_stack: Vec::new(),
    };

    let mut reloaded = sequence.initial_dialogues.clone();
    let resolved = resolve_saved_dialogue(&mut reloaded, &saved);
    assert!(
        resolved.recovery_note.is_none(),
        "unchanged script must not need recovery"
    );
    assert_eq!(resolved.choices_history, history);
    assert_eq!(resolved.current_index, position);
    assert_eq!(reloaded[menu_idx].text, "Take the rose");
    assert_eq!(resolved.replayed_consequences.len(), 1);
    assert_eq!(resolved.replayed_consequences[0].change, 5);
}

// The whole point of the anchors: edit the script after saving (insert lines before the
// menu, reorder the options) and the save must still resolve the same choice by label +
// option text and resume at the same labeled position.
#[test]
fn edited_script_save_recovers_via_labels() {
    let v1 = r#"
mc neutral "Intro"
$label decision
$choices 2

mc neutral "Take the rose"
mc neutral "You took the rose"
mina love 5

mc neutral "Refuse it"
mc neutral "You refused"
mina love -5

$label after
mc neutral "Continuing"
mc neutral "The end"
"#;
    // v2: two new lines up front, options reordered, a third option added, and an extra
    // line inside the "after" section before the resume point.
    let v2 = r#"
mc neutral "Brand new opening line"
mc neutral "Another new line"
mc neutral "Intro"
$label decision
$choices 3

mc neutral "Walk away"
mc neutral "You walked away"
mina love -10

mc neutral "Refuse it"
mc neutral "You refused"
mina love -5

mc neutral "Take the rose"
mc neutral "You took the rose"
mina love 5

$label after
mc neutral "Continuing"
mc neutral "The end"
"#;
    let path = "target/test_save_recovery.txt";
    std::fs::write(path, v1).unwrap();
    let player = default_player();
    let mut movies = Vec::new();
    let (sequence_v1, ..) = DialogueSequence::from_file(path, &player, &mut movies).unwrap();

    // Save taken in v1: picked "Take the rose" (option 0), resting on the final line.
    let menu_idx_v1 = sequence_v1
        .dialogues
        .iter()
        .position(|d| d.choice_menu.is_some())
        .unwrap();
    let mut spliced_v1 = sequence_v1.initial_dialogues.clone();
    splice_choice(&mut spliced_v1, menu_idx_v1, 0);
    let history = vec![(menu_idx_v1, 0)];
    let position_v1 = spliced_v1.len() - 1;
    let (anchor_label, anchor_offset) = nearest_label_at_or_before(&spliced_v1, position_v1);
    let saved = SavedDialogue {
        current_dialogue_index: position_v1,
        choices_history: history.clone(),
        dialogue_file_path: path.to_string(),
        saved_quest_item_id: None,
        saved_quest_character: None,
        script_hash: script_file_hash(path),
        anchor_label,
        anchor_offset,
        choice_anchors: build_save_anchors(&sequence_v1.initial_dialogues, &history),
        call_stack: Vec::new(),
    };

    // The script is edited after the save.
    std::fs::write(path, v2).unwrap();
    let mut movies = Vec::new();
    let (sequence_v2, ..) = DialogueSequence::from_file(path, &player, &mut movies).unwrap();
    let mut reloaded = sequence_v2.initial_dialogues.clone();
    let resolved = resolve_saved_dialogue(&mut reloaded, &saved);

    // The choice re-resolved to the same option ("Take the rose"), now at index 2.
    assert_eq!(resolved.choices_history.len(), 1);
    let (menu_idx_v2, option_idx_v2) = resolved.choices_history[0];
    assert_eq!(
        option_idx_v2, 2,
        "option should be re-matched by text, not raw index"
    );
    assert_eq!(reloaded[menu_idx_v2].text, "Take the rose");
    assert_eq!(resolved.replayed_consequences[0].change, 5);

    // The resume position re-anchored to $label after + offset -> still "The end".
    let resume = resolved.current_index.min(reloaded.len() - 1);
    assert_eq!(reloaded[resume].text, "The end");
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
    let path = "target/test_variables.txt";
    std::fs::write(path, script).unwrap();
    let mut player = default_player();
    let mut movies = Vec::new();
    let (sequence, ..) = DialogueSequence::from_file(path, &player, &mut movies).unwrap();

    // Both $set lines attach to the first dialogue.
    assert_eq!(sequence.dialogues[0].variable_sets.len(), 2);

    // Walk: leaving line 0 applies the sets, then the compound jump fires.
    let mut call_stack = Vec::new();
    apply_variable_sets(&sequence.dialogues[0].variable_sets, &mut player);
    assert_eq!(player.script_variables.get("met_elanor"), Some(&1));
    assert_eq!(player.script_variables.get("courage"), Some(&2));
    let target = evaluate_flow(&sequence.dialogues, 0, &player, &mut call_stack).unwrap();
    assert_eq!(sequence.dialogues[target].text, "Both conditions held");
    let target = evaluate_flow(&sequence.dialogues, target, &player, &mut call_stack).unwrap();
    assert_eq!(sequence.dialogues[target].text, "The end");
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
mina love 1

$label brave_path
mc neutral "The end"
"#;
    let path = "target/test_choice_gates.txt";
    std::fs::write(path, script).unwrap();
    let mut player = default_player();
    let mut movies = Vec::new();
    let (sequence, ..) = DialogueSequence::from_file(path, &player, &mut movies).unwrap();

    let menu_idx = sequence
        .dialogues
        .iter()
        .position(|d| d.choice_menu.is_some())
        .unwrap();
    let menu = sequence.dialogues[menu_idx].choice_menu.as_ref().unwrap();
    assert_eq!(menu.choices.len(), 2);
    assert!(menu.choices[0].condition.is_some());
    assert_eq!(menu.choices[0].jump.as_deref(), Some("brave_path"));
    assert!(menu.choices[0].consequences.is_empty());
    assert!(menu.choices[1].condition.is_none());
    assert_eq!(menu.choices[1].consequences.len(), 1);

    // Gate hides option 0 until the variable is set; indices stay the real ones.
    assert_eq!(visible_option_indices(menu, &player), vec![1]);
    player.script_variables.insert("bold".to_string(), 1);
    assert_eq!(visible_option_indices(menu, &player), vec![0, 1]);

    // Picking the gated option routes to its $jump label after the response line.
    let mut spliced = sequence.dialogues.clone();
    splice_choice(&mut spliced, menu_idx, 0);
    assert_eq!(spliced[menu_idx].text, "Brave option");
    assert_eq!(spliced[menu_idx + 1].text, "Brave response");
    let target = evaluate_flow(&spliced, menu_idx + 1, &player, &mut Vec::new()).unwrap();
    assert_eq!(spliced[target].text, "The end");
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
    let (sequence, ..) =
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
    let path = "target/test_call_return.txt";
    std::fs::write(path, script).unwrap();
    let player = default_player();
    let mut movies = Vec::new();
    let (sequence, ..) = DialogueSequence::from_file(path, &player, &mut movies).unwrap();

    let mut call_stack = Vec::new();
    // Leaving "Before call" calls into the subroutine, remembering the fall-through.
    let target = evaluate_flow(&sequence.dialogues, 0, &player, &mut call_stack).unwrap();
    assert_eq!(sequence.dialogues[target].text, "Inside subroutine");
    assert_eq!(call_stack, vec![1]);
    // Leaving the subroutine returns to "After call".
    let target = evaluate_flow(&sequence.dialogues, target, &player, &mut call_stack).unwrap();
    assert_eq!(sequence.dialogues[target].text, "After call");
    assert!(call_stack.is_empty());
    // $return with an empty stack falls through (None -> +1) with a warning.
    assert_eq!(
        evaluate_flow(&sequence.dialogues, 2, &player, &mut Vec::new()),
        None
    );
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
    let (sequence, ..) = DialogueSequence::from_file(path, &player, &mut movies).unwrap();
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
    let script = "mc neutral \"One\"\nmc neutral \"Two\"\nmc neutral \"Three\"\n";
    let path = "target/test_save_legacy.txt";
    std::fs::write(path, script).unwrap();
    let player = default_player();
    let mut movies = Vec::new();
    let (sequence, ..) = DialogueSequence::from_file(path, &player, &mut movies).unwrap();

    let saved = SavedDialogue::from_legacy(2, Vec::new(), path.to_string(), None, None);
    let mut reloaded = sequence.initial_dialogues.clone();
    let resolved = resolve_saved_dialogue(&mut reloaded, &saved);
    assert_eq!(resolved.current_index, 2);
    assert_eq!(reloaded[resolved.current_index].text, "Three");
}
