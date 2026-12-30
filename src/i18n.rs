//! Translations. A game ships each language as a `translations/<language>/` folder:
//!
//! - `dialogues/` and `messages/` mirror the game's own script trees file for file. A translated
//!   script must keep the original's structure (the same labels, lines and choices in the same
//!   order) so saves and the seen-text history line up across languages; `--lint` checks that.
//!   Any script without a translation falls back to the original.
//! - `text.json` overrides UI strings (the same keys as presentation.json `text`) and may name
//!   the language for the settings menu with `language_name`.
//!
//! The language is a player setting (`settings.json` `language`); none means the game's own.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

// Off for the offline tools (--lint, --playthrough, ...), which check the original scripts
// whatever language the player picked.
static LOCALIZE_SCRIPTS: AtomicBool = AtomicBool::new(true);

/// Makes every script load as written, ignoring the player's language.
pub fn use_original_scripts() {
    LOCALIZE_SCRIPTS.store(false, Ordering::Relaxed);
}

fn translations_root() -> PathBuf {
    crate::paths::game_path("translations")
}

/// Languages the game ships, by folder name, sorted.
pub fn available_languages() -> Vec<String> {
    let Ok(entries) = std::fs::read_dir(translations_root()) else {
        return Vec::new();
    };
    let mut languages: Vec<String> = entries
        .flatten()
        .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_dir()))
        .filter_map(|entry| entry.file_name().to_str().map(str::to_string))
        .filter(|name| !name.starts_with('.'))
        .collect();
    languages.sort();
    languages
}

/// The language the player chose, when the game still ships it.
pub fn current_language() -> Option<String> {
    crate::settings::settings()
        .language
        .filter(|language| translations_root().join(language).is_dir())
}

/// UI string overrides of `language` (its `text.json`).
pub fn text_overrides(language: &str) -> HashMap<String, String> {
    let path = translations_root().join(language).join("text.json");
    let Ok(contents) = std::fs::read_to_string(&path) else {
        return HashMap::new();
    };
    serde_json::from_str(&contents).unwrap_or_else(|error| {
        log::warn!("{} could not be read: {}", path.display(), error);
        HashMap::new()
    })
}

/// How the settings menu names `language`: its `language_name`, else the folder name.
pub fn language_name(language: &str) -> String {
    text_overrides(language)
        .remove("language_name")
        .unwrap_or_else(|| language.to_string())
}

/// The file to read for the script at `path`: its translation in the current language when
/// there is one, otherwise `path` itself.
pub fn localized_script_path(path: &str) -> String {
    if !LOCALIZE_SCRIPTS.load(Ordering::Relaxed) {
        return path.to_string();
    }
    match current_language() {
        Some(language) => translated_path(Path::new(path), &language)
            .filter(|candidate| candidate.is_file())
            .map(|candidate| candidate.to_string_lossy().into_owned())
            .unwrap_or_else(|| path.to_string()),
        None => path.to_string(),
    }
}

/// Where `path` (a file under the game root) lives inside `language`'s translation folder.
pub fn translated_path(path: &Path, language: &str) -> Option<PathBuf> {
    let relative = path.strip_prefix(crate::paths::game_root()).ok()?;
    Some(translations_root().join(language).join(relative))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn translated_paths_mirror_the_game_tree() {
        let original = crate::paths::game_path("dialogues/quest/main/0/0.txt");
        assert_eq!(
            translated_path(&original, "de").unwrap(),
            crate::paths::game_path("translations/de/dialogues/quest/main/0/0.txt")
        );
        assert!(translated_path(Path::new("/elsewhere/x.txt"), "de").is_none());
    }

    #[test]
    fn the_example_game_ships_a_named_german_translation() {
        assert!(available_languages().contains(&"de".to_string()));
        assert_eq!(language_name("de"), "Deutsch");
        assert_eq!(text_overrides("de")["menu_load"], "Laden");
        assert_eq!(language_name("xx"), "xx");
    }
}
