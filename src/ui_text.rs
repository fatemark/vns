//! Every piece of text the engine draws on its own (menus, phone apps, prompts), by key.
//!
//! The defaults below are English. A game overrides any of them in presentation.json `text`
//! (`"text": {"bank_title": "CITY BANK"}`), which is also how a game is translated. `{name}`
//! style placeholders are filled by [`format`]; the keys and their placeholders are listed in
//! `resources_example/game/README.md`.

use std::collections::HashMap;
use std::sync::{LazyLock, RwLock};

pub(crate) const DEFAULTS: &[(&str, &str)] = &[
    // Dialogue screen
    ("history", "History"),
    ("history_empty", "Nothing yet"),
    // World and map
    ("exit", "Exit"),
    ("gateway_not_allowed", "Not allowed"),
    ("new_message", "New Message"),
    ("autosave_name", "Autosave"),
    ("not_working", "Not Working"),
    ("empty_land", "empty land"),
    ("talk", "Talk"),
    ("talk_to", "Talk to {name}"),
    ("leave", "Leave"),
    // Save menu
    ("saved_status", "Saved \"{name}\""),
    ("save_failed", "Save failed: {error}"),
    ("save_menu_save_title", "Save Game"),
    ("save_menu_load_title", "Load Game"),
    ("save_menu_back", "Back"),
    ("save_menu_empty", "No saves yet"),
    ("save_menu_name_prompt", "Enter a name for the save"),
    ("save_menu_delete", "Delete"),
    ("save_menu_delete_confirm", "Delete this save?"),
    ("save_menu_cancel", "Cancel"),
    ("save_menu_deleted", "Deleted \"{name}\""),
    ("save_unreadable", "That save could not be read."),
    ("save_newest_unreadable", "Your most recent save could not be read. Pick a save to load."),
    ("save_menu_unreadable", "Unreadable save"),
    ("save_menu_new_save", "+ New Save"),
    ("save_menu_overwrite_confirm", "Overwrite this save?"),
    ("save_menu_overwrite", "Overwrite"),
    ("save_menu_load_confirm", "Load this save?"),
    ("save_menu_name_hint", "Save name (Enter to confirm, Esc to cancel)"),
    ("save_menu_cannot_recover", "\"{name}\" cannot be recovered."),
    ("save_menu_replaces", "\"{name}\" will be replaced."),
    ("unsaved_progress_lost", "Progress since your last save will be lost."),
    ("confirm_title_screen", "Return to the title screen?"),
    ("confirm_quick_load", "Load your quick save?"),
    ("no_quick_save", "There is no quick save yet."),
    ("confirm_ok", "OK"),
    // Phone: contacts, quests, bank
    ("job", "Job"),
    ("story_progress", "Story progress"),
    ("quests_title", "Quests"),
    ("no_active_quests", "No active quests."),
    ("no_active_quests_now", "No active quests right now."),
    ("quest_next", "Next"),
    ("no_notes", "You haven't learned much about them yet."),
    ("quest_bring", "Bring: {item}"),
    ("bank_title", "BANK"),
    ("bank_balance", "BALANCE"),
    ("bank_history", "RECENT ACTIVITY"),
    ("bank_no_history", "No activity yet."),
    ("bank_story_label", "Story"),
    // Preferences
    ("settings_title", "Settings"),
    ("settings_master_volume", "Master volume"),
    ("settings_music_volume", "Music volume"),
    ("settings_voice_volume", "Voice volume"),
    ("settings_sfx_volume", "SFX volume"),
    ("settings_text_speed_instant", "Text speed (instant)"),
    ("settings_fullscreen", "Fullscreen"),
    ("settings_auto_advance", "Auto-advance"),
    ("settings_skip_choices", "Skip stops at choices"),
    ("settings_skip_movies", "Skip stops at movies"),
    ("settings_skip_unseen", "Skip stops at unseen text"),
    ("settings_text_size_value", "Text size ({percent}%)"),
    ("settings_language", "Language: {name}"),
    ("language_original", "Original"),
    // Inventory
    ("inventory_title", "Inventory"),
    ("inventory_empty", "Your bag is empty."),
    // More screens
    ("return_when_affordable", "Return when you have {amount}."),
    ("save_menu_delete_failed", "Could not delete \"{name}\""),
    ("more_quests", "+{n} more"),
    ("quest_time", "Time: {time}"),
    ("quest_resource_needed", "{resource} needed: {amount}"),
    ("quest_bring_many", "Bring: {item} x{amount}"),
    ("bank_limit", "Limit {amount}"),
    ("bank_transaction_time", "Day {day} - {time}"),
    ("settings_text_speed_value", "Text speed ({speed}/s)"),
    ("settings_auto_delay_value", "Auto delay ({seconds}s)"),
    ("page_of", "Page {page} of {pages}"),
    ("inventory_item_default_description", "A useful item in your bag."),
    ("page_previous", "Previous"),
    ("page_next", "Next"),
    ("quest_tab_active", "Active ({n})"),
    ("quest_tab_done", "Done ({n})"),
    ("menu_save", "Save"),
    ("menu_quick_save", "Quick Save"),
    ("menu_load", "Load"),
    ("menu_quick_load", "Quick Load"),
    ("menu_main_menu", "Main Menu"),
    ("continue_quest", "Continue quest"),
    ("you", "You"),
    ("quest_current_step", "CURRENT STEP"),
    ("quest_upcoming", "UPCOMING"),
    ("quest_completed_heading", "COMPLETED"),
    ("no_completed_quests", "Nothing completed yet."),
    ("quest_completed", "Completed"),
    ("bank_app_title", "Bank"),
    ("bank_account_holder", "Account holder"),
    ("bank_no_history_hint", "Money you earn or spend shows up here."),
    ("error_stayed_open", "The game stayed open instead of crashing."),
    ("error_missing_background", "Missing location background"),
    ("error_fix_asset", "Fix or add the asset, then Retry — or leave via Home."),
    ("error_runtime_title", "Something went wrong"),
    ("error_saved_to_log", "Details were written to crash.log in the save folder."),
    ("error_footer", "Enter / Space / click — Retry    |    Esc — Home"),
    ("property_investment", "Property investment"),
    ("property_unavailable", "This property is not available yet."),
    ("reward_random_title", "Random reward"),
    ("reward_open_hint", "Click or press Space to open"),
    ("reward_spinning_hint", "Spinning... click or press Space to skip"),
    ("reward_collect_hint", "Click or press Space to collect"),
    ("reward_summary_title", "Outcome"),
    ("reward_continue_hint", "Click or press Space to continue"),
    ("minigame_run_over", "RUN OVER"),
    ("minigame_return_hint", "Press Enter or Space to return"),
    // Time periods when tuning.json has no `time_period_names`
    ("time_period_0", "Morning"),
    ("time_period_1", "Midday"),
    ("time_period_2", "Afternoon"),
    ("time_period_3", "Night"),
    ("time_period_other", "Period {n}"),
];

static TABLE: LazyLock<RwLock<HashMap<String, String>>> =
    LazyLock::new(|| RwLock::new(build_table()));

// English defaults, then the game's presentation.json `text`, then the current translation.
fn build_table() -> HashMap<String, String> {
    let mut table: HashMap<String, String> = DEFAULTS
        .iter()
        .map(|(key, value)| (key.to_string(), value.to_string()))
        .collect();
    for (key, value) in &crate::game_config::get().presentation.text {
        table.insert(key.clone(), value.clone());
    }
    if let Some(language) = crate::i18n::current_language() {
        table.extend(crate::i18n::text_overrides(&language));
    }
    table
}

/// Rebuilds the table after the player changes language.
pub fn reload() {
    *TABLE.write().unwrap() = build_table();
}

/// The text for `key`. An unknown key returns the key itself, so a typo shows up on screen
/// instead of an empty label.
pub fn get(key: &str) -> String {
    TABLE
        .read()
        .unwrap()
        .get(key)
        .cloned()
        .unwrap_or_else(|| key.to_string())
}

/// The text for `key` when the game or the current translation sets it, else `fallback`. Used
/// for labels a game writes in its own configuration (title buttons, dialogue toolbar), which a
/// translation overrides as `home_button_<id>` / `toolbar_<id>`.
pub fn get_or(key: &str, fallback: &str) -> String {
    TABLE
        .read()
        .unwrap()
        .get(key)
        .cloned()
        .unwrap_or_else(|| fallback.to_string())
}

/// The text for `key` with each `{placeholder}` replaced.
pub fn format(key: &str, args: &[(&str, &str)]) -> String {
    let mut text = get(key);
    for (name, value) in args {
        text = text.replace(&format!("{{{}}}", name), value);
    }
    text
}

pub fn is_known_key(key: &str) -> bool {
    DEFAULTS.iter().any(|(known, _)| *known == key)
}

#[cfg(test)]
mod tests {
    #[test]
    fn placeholders_are_filled() {
        assert_eq!(
            super::format("saved_status", &[("name", "Slot 1")]),
            "Saved \"Slot 1\""
        );
    }

    // Every key the engine asks for has an English default (a missing one would show the raw
    // key on screen).
    #[test]
    fn every_key_used_in_the_engine_has_a_default() {
        let pattern = ["ui_text::get(", "ui_text::format("];
        for entry in walkdir::WalkDir::new(concat!(env!("CARGO_MANIFEST_DIR"), "/src")) {
            let entry = entry.unwrap();
            if entry.path().extension().and_then(|e| e.to_str()) != Some("rs")
                || entry.path().ends_with("ui_text.rs")
            {
                continue;
            }
            let source = std::fs::read_to_string(entry.path()).unwrap();
            for call in pattern {
                for (at, _) in source.match_indices(call) {
                    let rest = source[at + call.len()..].trim_start();
                    let Some(rest) = rest.strip_prefix('"') else {
                        continue;
                    };
                    let key = &rest[..rest.find('"').unwrap()];
                    assert!(
                        super::is_known_key(key),
                        "{} uses ui_text key '{}' without a default",
                        entry.path().display(),
                        key
                    );
                }
            }
        }
    }

    #[test]
    fn unknown_keys_are_visible() {
        assert_eq!(super::get("no_such_key"), "no_such_key");
    }
}
