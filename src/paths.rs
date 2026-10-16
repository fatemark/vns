//! Where the engine reads game content from and where it writes player data.
//!
//! - The **game root** holds everything a game ships: `game/manifest.json`, scripts, assets.
//!   It defaults to `resources/` (relative to the working directory) and can be changed with
//!   `--game <dir>` or the `VNS_GAME_ROOT` environment variable.
//! - The **user directory** holds what belongs to the player: saves, settings, the seen-lines
//!   history and crash logs. It defaults to the platform's per-user
//!   data directory (for example `~/Library/Application Support/<author>.<id>` on macOS), so a game
//!   installed somewhere read-only still works. `--user-dir <dir>` or `VNS_USER_DIR` overrides
//!   it; `VNS_USER_DIR=.` restores the old "next to the game" layout.
//!
//! Runtime asset paths inside the engine are written the way ggez expects them (`/locations/..`);
//! [`game_path`] turns such a path into a filesystem path under the game root.

use std::path::{Path, PathBuf};
use std::sync::OnceLock;

static GAME_ROOT: OnceLock<PathBuf> = OnceLock::new();
static USER_DIR: OnceLock<PathBuf> = OnceLock::new();

const DEFAULT_GAME_ROOT: &str = "resources";

/// Fixes the game root before anything reads it. Returns false when it was already decided
/// (the first caller wins, so call this at the very start of `main`).
pub fn set_game_root(path: impl Into<PathBuf>) -> bool {
    GAME_ROOT.set(path.into()).is_ok()
}

/// Fixes the user directory before anything reads it. See [`set_game_root`].
pub fn set_user_dir(path: impl Into<PathBuf>) -> bool {
    USER_DIR.set(path.into()).is_ok()
}

pub fn game_root() -> &'static Path {
    GAME_ROOT.get_or_init(|| {
        if let Some(path) = std::env::var_os("VNS_GAME_ROOT").filter(|value| !value.is_empty()) {
            return PathBuf::from(path);
        }
        // Tests run against the example game shipped with the engine, so a fresh clone (which
        // has no private `resources/`) can run the whole suite.
        if cfg!(test) {
            return PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("resources_example");
        }
        PathBuf::from(DEFAULT_GAME_ROOT)
    })
}

/// A path under the game root. Accepts runtime paths (`/locations/x.webp`), plain relative
/// paths (`locations/x.webp`) and legacy `resources/...` spellings alike.
pub fn game_path(relative: impl AsRef<str>) -> PathBuf {
    game_root().join(strip_root_prefix(relative.as_ref()))
}

/// [`game_path`] as a string, for the code paths that pass script and asset paths around as
/// text (save files, include resolution, reports).
pub fn game_path_string(relative: impl AsRef<str>) -> String {
    game_path(relative).to_string_lossy().into_owned()
}

/// A stable, root-independent spelling of a path under the game root: `resources/<relative>`.
/// Used wherever a path becomes an identity that is persisted (seen-line ids, save anchors),
/// so moving the game folder or running it from `--game <dir>` never resets that data.
pub fn canonical_game_path(path: &str) -> String {
    let path_ref = Path::new(path);
    if let Ok(relative) = path_ref.strip_prefix(game_root()) {
        let mut canonical = String::from("resources");
        for component in relative.components() {
            canonical.push('/');
            canonical.push_str(&component.as_os_str().to_string_lossy());
        }
        return canonical;
    }
    path.to_string()
}

/// Resolves a script path read from a save file. Saves written before the game root became
/// configurable store `resources/...`; map those onto the current root.
pub fn resolve_saved_game_path(path: &str) -> String {
    if Path::new(path).is_file() {
        return path.to_string();
    }
    let candidate = game_path(path);
    if candidate.is_file() {
        return candidate.to_string_lossy().into_owned();
    }
    path.to_string()
}

/// Normalizes a path that may carry a leading `/` or a legacy `resources/` prefix into a
/// path relative to the game root.
pub fn strip_root_prefix(path: &str) -> &str {
    let path = path.trim_start_matches('/');
    path.strip_prefix("resources/").unwrap_or(path)
}

/// Turns a filesystem path under the game root back into a runtime asset path (`/x/y.webp`).
pub fn runtime_path(path: &Path) -> Option<String> {
    let relative = path.strip_prefix(game_root()).ok()?;
    let mut runtime = String::new();
    for component in relative.components() {
        runtime.push('/');
        runtime.push_str(component.as_os_str().to_str()?);
    }
    Some(runtime)
}

pub fn user_dir() -> &'static Path {
    USER_DIR.get_or_init(|| {
        if let Some(path) = std::env::var_os("VNS_USER_DIR").filter(|value| !value.is_empty()) {
            return PathBuf::from(path);
        }
        if cfg!(test) {
            return PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("target/test_user_data");
        }
        platform_user_dir().unwrap_or_else(|| PathBuf::from("."))
    })
}

/// A path under the user directory, creating the directory itself on first use.
pub fn user_path(relative: impl AsRef<Path>) -> PathBuf {
    let dir = user_dir();
    let _ = std::fs::create_dir_all(dir);
    dir.join(relative)
}

pub fn saves_dir() -> PathBuf {
    user_path("saves")
}

/// Per-user data directory named after the game's window id. Read straight from the manifest's
/// presentation file so it works before (and independently of) the full config compile.
fn platform_user_dir() -> Option<PathBuf> {
    let (id, author) = window_identity()?;
    let dirs = directories::ProjectDirs::from("", &author, &id)?;
    Some(dirs.data_dir().to_path_buf())
}

fn window_identity() -> Option<(String, String)> {
    let manifest_path = game_path("game/manifest.json");
    let manifest: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&manifest_path).ok()?).ok()?;
    let presentation = manifest.get("presentation")?.as_str()?;
    let presentation_path = manifest_path.parent()?.join(presentation);
    let presentation: serde_json::Value =
        serde_json::from_slice(&std::fs::read(presentation_path).ok()?).ok()?;
    let window = presentation.get("window")?;
    let id = window.get("id")?.as_str()?.trim();
    let author = window.get("author")?.as_str().unwrap_or("").trim();
    (!id.is_empty()).then(|| (sanitize(id), sanitize(author)))
}

fn sanitize(value: &str) -> String {
    value
        .chars()
        .map(|character| {
            if character.is_ascii_alphanumeric() || matches!(character, '-' | '_' | '.' | ' ') {
                character
            } else {
                '_'
            }
        })
        .collect()
}

/// One-time move of player data from the old layout (saves/, settings.json and
/// seen_history.json in the working directory) into the user directory, so upgrading the
/// engine never makes existing saves disappear. Files are copied, never deleted, and only into
/// a user directory that does not have them yet.
pub fn migrate_legacy_user_data() {
    let target = user_dir();
    let Ok(cwd) = std::env::current_dir() else {
        return;
    };
    if same_dir(&cwd, target) {
        return;
    }
    let legacy_saves = cwd.join("saves");
    let target_saves = target.join("saves");
    if legacy_saves.is_dir() && !target_saves.exists() {
        if let Ok(entries) = std::fs::read_dir(&legacy_saves) {
            let _ = std::fs::create_dir_all(&target_saves);
            for entry in entries.flatten() {
                let path = entry.path();
                if path.extension().and_then(|ext| ext.to_str()) == Some("save") {
                    let _ = std::fs::copy(&path, target_saves.join(entry.file_name()));
                }
            }
            log::info!(
                "copied legacy saves from {} to {}",
                legacy_saves.display(),
                target_saves.display()
            );
        }
    }
    for file in ["settings.json", "seen_history.json"] {
        let legacy = cwd.join(file);
        let destination = target.join(file);
        if legacy.is_file() && !destination.exists() {
            let _ = std::fs::create_dir_all(target);
            let _ = std::fs::copy(&legacy, &destination);
        }
    }
}

fn same_dir(left: &Path, right: &Path) -> bool {
    match (left.canonicalize(), right.canonicalize()) {
        (Ok(left), Ok(right)) => left == right,
        _ => left == right,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn root_prefixes_are_normalized() {
        assert_eq!(strip_root_prefix("/locations/a.webp"), "locations/a.webp");
        assert_eq!(strip_root_prefix("resources/maps/x.json"), "maps/x.json");
        assert_eq!(strip_root_prefix("sounds/a.wav"), "sounds/a.wav");
    }

    #[test]
    fn runtime_paths_round_trip() {
        let path = game_path("/characters/ava/default/neutral.webp");
        assert_eq!(
            runtime_path(&path).as_deref(),
            Some("/characters/ava/default/neutral.webp")
        );
    }
}
