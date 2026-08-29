// Persistent, cross-save record of which dialogue lines the player has read and which choice
// options they have picked. Backs "skip stops at unseen text" and the seen markers on choices.
// Lives in seen_history.json next to settings.json, deliberately outside any save file: like
// Ren'Py's persistent seen data, it belongs to the player, not to one playthrough.
//
// Line identity survives script edits the same way save anchors do: a line is keyed by its
// script file, the nearest $label at or before it, its offset within that label span, plus
// speaker and text. Editing a line's text resets just that line to unseen; inserting lines
// under an unrelated label leaves other spans untouched.

use std::collections::HashSet;
use std::sync::{LazyLock, Mutex};

const SEEN_HISTORY_PATH: &str = "seen_history.json";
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
    let history = std::fs::read_to_string(SEEN_HISTORY_PATH)
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default();
    Mutex::new(Store {
        history,
        unsaved: 0,
    })
});

// FNV-1a with a separator fold between parts, so ids stay stable across compiler and std
// releases (DefaultHasher makes no such promise) and ("ab","c") never collides with ("a","bc").
fn fnv1a(parts: &[&str]) -> u64 {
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

pub fn line_id(script: &str, label: Option<&str>, offset: usize, speaker: &str, text: &str) -> u64 {
    fnv1a(&[
        script,
        label.unwrap_or(""),
        &offset.to_string(),
        speaker,
        text,
    ])
}

pub fn choice_id(script: &str, choice_text: &str) -> u64 {
    fnv1a(&["choice", script, choice_text])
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
            if let Err(error) = std::fs::write(SEEN_HISTORY_PATH, json) {
                eprintln!("failed to write {}: {}", SEEN_HISTORY_PATH, error);
            } else {
                store.unsaved = 0;
            }
        }
        Err(error) => eprintln!("failed to serialize seen history: {}", error),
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
