// Persistent, cross-save record of which dialogue lines the player has read and which choice
// options they have picked. Backs "skip stops at unseen text" and the seen markers on choices.
// Lives in seen_history.json in the user directory next to settings.json, deliberately outside any save file: like
// Ren'Py's persistent seen data, it belongs to the player, not to one playthrough.
//
// Line identity survives script edits the same way save anchors do: a line is keyed by its
// script file, the nearest $label at or before it, its offset within that label span, plus
// speaker and text. Editing a line's text resets just that line to unseen; inserting lines
// under an unrelated label leaves other spans untouched.

use std::collections::HashSet;
use std::sync::{LazyLock, Mutex};

fn seen_history_path() -> std::path::PathBuf {
    crate::paths::user_path("seen_history.json")
}
// Batch line marks so normal reading doesn't write a file on every advance. Choice picks are
// rare and meaningful, so they flush immediately.
const SAVE_EVERY_MARKS: usize = 25;

#[derive(Default, serde::Serialize, serde::Deserialize)]
struct SeenHistory {
    #[serde(default)]
    lines: HashSet<u64>,
    #[serde(default)]
    choices: HashSet<u64>,
}

struct Store {
    history: SeenHistory,
    unsaved: usize,
}

static STORE: LazyLock<Mutex<Store>> = LazyLock::new(|| {
    let path = seen_history_path();
    let history = match std::fs::read_to_string(&path) {
        Ok(text) => serde_json::from_str(&text).unwrap_or_else(|error| {
            // Keep the unreadable file for recovery instead of overwriting it on the next save.
            let backup = path.with_extension("json.corrupt");
            log::warn!(
                "{} could not be read ({}); kept as {}",
                path.display(),
                error,
                backup.display()
            );
            let _ = std::fs::copy(&path, &backup);
            SeenHistory::default()
        }),
        Err(_) => SeenHistory::default(),
    };
    Mutex::new(Store {
        history,
        unsaved: 0,
    })
});

// FNV-1a with a separator fold between parts, so ids stay stable across compiler and std
// releases (DefaultHasher makes no such promise) and ("ab","c") never collides with ("a","bc").
pub(crate) fn fnv1a(parts: &[&str]) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for part in parts {
        for byte in part.bytes() {
            hash ^= byte as u64;
            hash = hash.wrapping_mul(0x100_0000_01b3);
        }
        hash ^= 0x1f;
        hash = hash.wrapping_mul(0x100_0000_01b3);
    }
    hash
}

// Script paths are hashed in their root-independent spelling, so running the game from another
// folder (`--game <dir>`) keeps every line the player has already read marked as seen.
pub fn line_id(script: &str, label: Option<&str>, offset: usize, speaker: &str, text: &str) -> u64 {
    let script = crate::paths::canonical_game_path(script);
    fnv1a(&[
        &script,
        label.unwrap_or(""),
        &offset.to_string(),
        speaker,
        text,
    ])
}

pub fn choice_id(script: &str, choice_text: &str) -> u64 {
    let script = crate::paths::canonical_game_path(script);
    fnv1a(&["choice", &script, choice_text])
}

pub fn is_line_seen(id: u64) -> bool {
    STORE.lock().unwrap().history.lines.contains(&id)
}

pub fn mark_line_seen(id: u64) {
    let mut store = STORE.lock().unwrap();
    if store.history.lines.insert(id) {
        store.unsaved += 1;
        if store.unsaved >= SAVE_EVERY_MARKS {
            save(&mut store);
        }
    }
}

pub fn is_choice_picked(id: u64) -> bool {
    STORE.lock().unwrap().history.choices.contains(&id)
}

pub fn mark_choice_picked(id: u64) {
    let mut store = STORE.lock().unwrap();
    if store.history.choices.insert(id) {
        store.unsaved += 1;
        save(&mut store);
    }
}

// Write any batched marks to disk. Called when a dialogue screen goes away; cheap when clean.
pub fn flush() {
    let mut store = STORE.lock().unwrap();
    if store.unsaved > 0 {
        save(&mut store);
    }
}

fn save(store: &mut Store) {
    // Unit tests exercise the in-memory behavior without littering the repo with a history file.
    #[cfg(test)]
    {
        store.unsaved = 0;
        return;
    }
    #[allow(unreachable_code)]
    match serde_json::to_string(&store.history) {
        Ok(json) => {
            // Temp file + rename: a crash mid-write must never leave a truncated file, which
            // the next start would read as an empty history.
            let path = seen_history_path();
            let tmp_path = path.with_extension("json.tmp");
            if let Err(error) =
                std::fs::write(&tmp_path, json).and_then(|_| std::fs::rename(&tmp_path, &path))
            {
                log::warn!("failed to write {}: {}", path.display(), error);
            } else {
                store.unsaved = 0;
            }
        }
        Err(error) => log::warn!("failed to serialize seen history: {}", error),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_are_stable_and_separator_folded() {
        let id = line_id("a.txt", Some("intro"), 2, "mc", "Hey!");
        assert_eq!(id, line_id("a.txt", Some("intro"), 2, "mc", "Hey!"));
        assert_ne!(id, line_id("a.txt", Some("intro"), 3, "mc", "Hey!"));
        assert_ne!(id, line_id("a.txt", None, 2, "mc", "Hey!"));
        assert_ne!(fnv1a(&["ab", "c"]), fnv1a(&["a", "bc"]));
    }

    #[test]
    fn mark_and_query_roundtrip() {
        let id = line_id("test_script.txt", None, 0, "mc", "roundtrip");
        mark_line_seen(id);
        assert!(is_line_seen(id));
        let choice = choice_id("test_script.txt", "roundtrip option");
        mark_choice_picked(choice);
        assert!(is_choice_picked(choice));
    }
}
