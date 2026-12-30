//! `--export-assets`: compute the exact set of repository files a shipped build can load and
//! write it as a JSON manifest for the packaging scripts (see scripts/PACKAGING.md).
//!
//! The set is the union of:
//! - structural walks that mirror each subsystem's loading rules: all-branch dialogue script
//!   references, compiled game-config assets, `{id}` template expansions, map tile grids; and
//! - whole-directory rules where the engine discovers files by scanning at runtime: character
//!   and location art (emotion/outfit fallback and gateway discovery pick from whatever `.webp`
//!   files exist), twemoji glyphs, homepage videos, notification icons, crown-court sounds; and
//! - a scan of `src/**/*.rs` for hardcoded runtime paths (test code after `#[cfg(test)]` is
//!   ignored), so UI assets referenced only from Rust stay covered without a hand-kept list.
//!
//! Source-only twins are excluded by construction: a `.png` next to a used `.webp` is never
//! referenced, and a `.mp4` next to a `.webm` ships only when script resolution picked it.
//! Nothing is written except the manifest at the caller-chosen path (default: stdout).

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use crate::game_config::{self, GameConfig, GameManifest};
use crate::player::Player;

#[derive(Default)]
struct Collector {
    // Game-root-relative paths with forward slashes, e.g. "scenes/intro.webp".
    files: BTreeSet<String>,
    // Referenced but absent on disk: runtime path -> what referenced it. Informational: the
    // dev build tolerates these the same way, and --check-dialogue remains the strict gate.
    missing: BTreeMap<String, String>,
}

impl Collector {
    fn add_disk(&mut self, path: &Path) -> bool {
        if !path.is_file() {
            return false;
        }
        let relative = path
            .strip_prefix(crate::paths::game_root())
            .unwrap_or(path);
        let normalized = relative
            .to_string_lossy()
            .replace('\\', "/")
            .trim_start_matches("./")
            .to_string();
        self.files.insert(normalized);
        true
    }

    // `runtime` uses the engine's resource form: "/scenes/x.webp" under the game root.
    fn add_runtime(&mut self, runtime: &str, origin: &str) {
        if !self.add_disk(&runtime_disk_path(runtime)) {
            self.missing
                .entry(runtime.to_string())
                .or_insert_with(|| origin.to_string());
        }
    }

    // Like add_runtime, but absence is expected (per-id art that many ids simply don't have).
    fn add_runtime_if_present(&mut self, runtime: &str) {
        self.add_disk(&runtime_disk_path(runtime));
    }

    // `root` is relative to the game root, e.g. "dialogues".
    fn add_tree(&mut self, root: &str, mut keep: impl FnMut(&Path) -> bool) {
        for entry in walkdir::WalkDir::new(crate::paths::game_path(root))
            .into_iter()
            .filter_map(Result::ok)
            .filter(|entry| entry.file_type().is_file())
        {
            let path = entry.into_path();
            let hidden = path
                .file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| name.starts_with('.'));
            if !hidden && keep(&path) {
                self.add_disk(&path);
            }
        }
    }
}

fn runtime_disk_path(runtime: &str) -> PathBuf {
    crate::paths::game_path(runtime)
}

fn extension_is(path: &Path, extensions: &[&str]) -> bool {
    path.extension()
        .and_then(|extension| extension.to_str())
        .map(|extension| extension.to_ascii_lowercase())
        .is_some_and(|extension| extensions.contains(&extension.as_str()))
}

// The developer-authored game data the config compiler reads at startup.
fn collect_game_data(collector: &mut Collector) -> Result<(), String> {
    let manifest_path = crate::paths::game_path("game/manifest.json");
    let manifest_path = manifest_path.as_path();
    let bytes = std::fs::read(manifest_path)
        .map_err(|error| format!("{}: {}", manifest_path.display(), error))?;
    let manifest: GameManifest = serde_json::from_slice(&bytes)
        .map_err(|error| format!("{}: {}", manifest_path.display(), error))?;
    collector.add_disk(manifest_path);

    let directory = manifest_path.parent().unwrap_or(Path::new("."));
    let resolve = |value: &str| {
        let path = Path::new(value);
        if path.is_absolute() {
            path.to_path_buf()
        } else {
            directory.join(path)
        }
    };
    let mut referenced = vec![
        manifest.ambience.clone(),
        manifest.characters.clone(),
        manifest.new_game.clone(),
        manifest.world_rules.clone(),
        manifest.presentation.clone(),
        manifest.tuning.clone(),
    ];
    referenced.extend(manifest.phone.iter().cloned());
    referenced.extend(manifest.quests.iter().cloned());
    referenced.extend(manifest.minigames.iter().cloned());
    for value in referenced {
        let path = resolve(&value);
        if !collector.add_disk(&path) {
            collector
                .missing
                .insert(path.to_string_lossy().to_string(), "game manifest".into());
        }
    }

    collector.add_disk(&crate::stage_positions::config_path());
    // Dialogue layout tuning from the in-game editor.
    collector.add_disk(&crate::settings::developer_config_path());
    if let Some(legacy) = crate::settings::legacy_developer_config_path() {
        eprintln!(
            "note: dialogue layout tuning is in {} (outside the game), so it does not ship; move it to {}",
            legacy.display(),
            crate::settings::developer_config_path().display()
        );
    }
    Ok(())
}

fn collect_config_assets(collector: &mut Collector, config: &GameConfig) {
    let presentation = &config.presentation;

    for path in presentation.fonts.values() {
        collector.add_runtime(path, "presentation.fonts");
    }
    for path in presentation.dialogue_boxes.values() {
        collector.add_runtime(path, "presentation.dialogue_boxes");
    }
    for theme in presentation.dialogue_themes.values() {
        if let crate::game_config::DialogueThemeBackground::Image {
            path: Some(path), ..
        } = &theme.background
        {
            collector.add_runtime(path, "presentation.dialogue_themes");
        }
    }
    for path in [
        &presentation.homepage.background,
        &presentation.homepage.overlay,
        &presentation.homepage.button_image,
    ]
    .into_iter()
    .flatten()
    {
        collector.add_runtime(path, "presentation.homepage");
    }
    for screen in &presentation.splash.screens {
        collector.add_runtime(screen.path(), "presentation.splash");
    }
    for path in presentation.music.tracks.values() {
        collector.add_runtime(path, "presentation.music");
    }
    for path in [
        &presentation.assets.pinned_tile,
        &presentation.assets.phone_quick_save,
        &presentation.assets.phone_frame,
        &presentation.assets.phone_money,
        &presentation.assets.phone_home_button,
        &presentation.assets.phone_forward_button,
        &presentation.assets.phone_back_button,
        &presentation.assets.tile_sale,
        &presentation.assets.tile_quest,
    ] {
        collector.add_runtime(path, "presentation.assets");
    }
    collector.add_runtime(&presentation.window.icon, "presentation.window");
    for resource in &presentation.resources {
        collector.add_runtime(&resource.icon, "presentation.resources");
    }
    for item in &presentation.inventory_items {
        collector.add_runtime(&item.icon, "presentation.inventory_items");
    }
    for action in &presentation.development_actions {
        collector.add_runtime(&action.icon, "presentation.development_actions");
    }

    for stat in &presentation.stats {
        collector.add_runtime(
            &game_config::asset(
                &presentation.assets.stat_icon_template,
                &stat.id.to_lowercase(),
            ),
            "presentation.stats",
        );
    }
    for app in presentation
        .phone_apps
        .iter()
        .chain(config.phone.locked_apps.keys())
    {
        collector.add_runtime(
            &game_config::asset(&presentation.assets.phone_app_icon_template, app),
            "phone app icons",
        );
    }
    for id in presentation
        .top_right_ui
        .iter()
        .filter(|id| id.as_str() != "time")
        .chain(presentation.time_period_icons.iter())
    {
        collector.add_runtime(
            &game_config::asset(&presentation.assets.top_right_icon_template, id),
            "top-right icons",
        );
    }
    for wallpaper in config
        .phone
        .starting_wallpapers
        .iter()
        .chain(std::iter::once(&config.phone.active_wallpaper))
    {
        collector.add_runtime(
            &game_config::asset(&presentation.assets.phone_background_template, wallpaper),
            "phone wallpapers",
        );
    }
    // Contact portraits are looked up per character; a character without one renders without a
    // portrait, so absence is not an error.
    for character in &config.characters.characters {
        for id in [
            character.id.to_lowercase(),
            character.asset_slug.to_lowercase(),
        ] {
            collector.add_runtime_if_present(&game_config::asset(
                &presentation.assets.phone_contact_icon_template,
                &id,
            ));
        }
    }
    // Notification/small icons are requested by arbitrary lowercased sender and quest names;
    // ship the template's whole directory instead of guessing the id space.
    if let Some(directory) = template_directory(&presentation.assets.phone_small_icon_template) {
        collector.add_tree(&directory, |_| true);
    }

    // Ambience sounds are authored relative to <game root>/sounds.
    for building in config.ambience.buildings.values() {
        let mut sounds: Vec<&String> = Vec::new();
        sounds.extend(building.default.iter());
        sounds.extend(building.time_overrides.values().flatten());
        for entry in &building.overrides {
            sounds.push(&entry.sound);
            sounds.extend(entry.time_overrides.values().flatten());
        }
        for sound in sounds {
            collector.add_runtime(&format!("/sounds/{}", sound), "ambience.json");
        }
    }

    // Homepage screen videos: the runtime lists this directory and plays .webm files from it.
    if presentation.homepage.videos_count > 0 {
        if let Some(videos_path) = &presentation.homepage.videos_path {
            collector.add_tree(crate::paths::strip_root_prefix(videos_path), |path| {
                extension_is(path, &["webm"])
            });
        }
    }
}

// "/phone_ui/small_icons/{id}.webp" -> "phone_ui/small_icons" (relative to the game root)
fn template_directory(template: &str) -> Option<String> {
    let prefix = template.split("{id}").next()?;
    let directory = prefix.trim_end_matches('/');
    if directory.is_empty() {
        return None;
    }
    Some(crate::paths::strip_root_prefix(directory).to_string())
}

// Minigame definitions reference art by id: every `portrait` anywhere maps to a calling icon,
// and card/queen/leader ids map to crown-court card art (mirrors minigame/crown_court/view.rs).
fn collect_minigame_assets(collector: &mut Collector, config: &GameConfig) {
    fn visit(collector: &mut Collector, key: Option<&str>, value: &serde_json::Value) {
        match value {
            serde_json::Value::Object(map) => {
                if matches!(key, Some("cards" | "queens" | "leader")) {
                    if let Some(id) = map.get("id").and_then(|id| id.as_str()) {
                        collector.add_runtime(
                            &format!("/ui/crown_court/card_art/{}.png", id),
                            "minigame card art",
                        );
                    }
                }
                for (child_key, child) in map {
                    if child_key == "portrait" {
                        if let Some(portrait) = child.as_str() {
                            collector.add_runtime(
                                &format!("/phone_ui/calling/icons/{}.png", portrait),
                                "minigame portraits",
                            );
                        }
                    }
                    visit(collector, Some(child_key), child);
                }
            }
            serde_json::Value::Array(items) => {
                for item in items {
                    visit(collector, key, item);
                }
            }
            _ => {}
        }
    }

    for definition in config.minigames.iter() {
        if let Ok(value) = serde_json::to_value(definition) {
            visit(collector, None, &value);
        }
    }
    // The crown-court engine plays whatever audio files exist in this directory.
    collector.add_tree("sounds/crown_court", |_| true);
}

fn collect_maps_and_tiles(collector: &mut Collector) {
    let mut map_names = Vec::new();
    collector.add_tree("maps", |path| {
        if extension_is(path, &["json"]) {
            if let Some(stem) = path.file_stem().and_then(|stem| stem.to_str()) {
                map_names.push(stem.to_string());
            }
            true
        } else {
            false
        }
    });
    for name in map_names {
        let Ok(definition) = crate::mapdef::load_map_definition(&name) else {
            continue;
        };
        for tile_type in &definition.draw_order {
            collector.add_runtime(
                &format!("/tiles/{}.png", tile_type),
                &format!("maps/{}.json", name),
            );
            // Art-variant tiles (`<tile>_night.png`, ...) fall back to the default tile when absent.
            for time in 0..crate::game_config::time_period_count() {
                let art = crate::game_config::time_period_art(time);
                if art != "default" {
                    collector.add_runtime_if_present(&format!("/tiles/{}_{}.png", tile_type, art));
                }
            }
        }
    }
    collector.add_disk(&crate::paths::game_path("tiles/tilesettings_config.json"));
}

// Complete-looking runtime paths hardcoded in production Rust. Everything after the first
// `#[cfg(test)]` in a file is ignored, as are `//` comment lines and paths with `{}` holes
// (those are handled by the structural rules above).
fn collect_source_literals(collector: &mut Collector) -> Result<(), String> {
    const ROOTS: [&str; 16] = [
        "backgrounds",
        "characters",
        "dialogue_boxes",
        "fonts",
        "icons",
        "items",
        "locations",
        "maps",
        "messages_images",
        "movies",
        "phone_ui",
        "props",
        "scenes",
        "sounds",
        "tiles",
        "ui",
    ];

    fn looks_like_runtime_path(candidate: &str) -> bool {
        if !candidate.starts_with('/')
            || candidate.len() > 200
            || candidate.contains('{')
            || candidate.contains('}')
            || candidate.contains("..")
        {
            return false;
        }
        let Some((root, remainder)) = candidate.trim_start_matches('/').split_once('/') else {
            return false;
        };
        if !ROOTS.contains(&root) || remainder.is_empty() {
            return false;
        }
        let Some((_, extension)) = candidate.rsplit_once('.') else {
            return false;
        };
        (2..=5).contains(&extension.len())
            && extension.chars().all(|character| character.is_ascii_alphanumeric())
    }

    // The engine's own source tree on the machine that built it (packaging always runs there).
    let source_root = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    if !source_root.is_dir() {
        return Err(format!("{} not found", source_root.display()));
    }
    for entry in walkdir::WalkDir::new(&source_root)
        .into_iter()
        .filter_map(Result::ok)
        .filter(|entry| entry.file_type().is_file())
    {
        let path = entry.path();
        if !extension_is(path, &["rs"]) || path.to_string_lossy().contains(".bak") {
            continue;
        }
        let Ok(source) = std::fs::read_to_string(path) else {
            continue;
        };
        let production = source.split("#[cfg(test)]").next().unwrap_or("");
        for line in production.lines() {
            if line.trim_start().starts_with("//") {
                continue;
            }
            // Odd-indexed segments of a split on '"' are string literal contents.
            for candidate in line.split('"').skip(1).step_by(2) {
                if looks_like_runtime_path(candidate) {
                    // Only existing files: dead references in code stay a code concern.
                    collector.add_runtime_if_present(candidate);
                }
            }
        }
    }
    Ok(())
}

// Ship the license/notice files that govern any font or glyph set that ships: every ancestor
// directory of a shipped file (up to <game root>/fonts) is checked, so a package license at the
// root of a glyph collection (twemoji) is included alongside per-family OFL files.
fn collect_font_licenses(collector: &mut Collector) {
    let mut font_directories: BTreeSet<PathBuf> = BTreeSet::new();
    for file in collector.files.iter() {
        if !file.starts_with("fonts/") {
            continue;
        }
        let mut ancestor = Path::new(file).parent();
        while let Some(directory) = ancestor {
            if directory.as_os_str().is_empty() {
                break;
            }
            font_directories.insert(crate::paths::game_root().join(directory));
            ancestor = directory.parent();
        }
    }
    for directory in font_directories {
        let Ok(entries) = std::fs::read_dir(&directory) else {
            continue;
        };
        for entry in entries.filter_map(Result::ok) {
            let name = entry.file_name().to_string_lossy().to_lowercase();
            if ["license", "ofl", "copying", "notice", "attribution", "authors"]
                .iter()
                .any(|prefix| name.starts_with(prefix))
            {
                collector.add_disk(&entry.path());
            }
        }
    }
}

pub fn run(output: Option<&str>, player: &Player) -> Result<(), String> {
    if !crate::paths::game_root().is_dir() {
        return Err(format!(
            "game root {} not found (pass --game <dir>)",
            crate::paths::game_root().display()
        ));
    }
    let config = game_config::get();
    let mut collector = Collector::default();

    collect_game_data(&mut collector)?;
    collect_config_assets(&mut collector, config);
    collect_minigame_assets(&mut collector, config);
    collect_maps_and_tiles(&mut collector);
    collect_source_literals(&mut collector)?;

    // Every dialogue and message script: the runtime resolves script files dynamically by
    // character/location/quest, and scripts $include each other, so the whole text tree ships.
    collector.add_tree("dialogues", |path| extension_is(path, &["txt"]));
    collector.add_tree("messages", |path| {
        extension_is(path, &["txt"])
            && !path
                .components()
                .any(|component| component.as_os_str() == "_fixtures")
    });
    // Translations: mirrored script trees and UI text per language.
    collector.add_tree("translations", |path| extension_is(path, &["txt", "json"]));
    // Message attachments are keyed by script-authored names; the id space is not enumerable
    // statically, and the directory holds nothing but shippable attachments.
    collector.add_tree("messages_images", |_| true);

    // Character art: `.webp` only — emotion/outfit fallback and world display pick from the
    // files that exist, and the `.png` siblings are authoring sources by convention.
    collector.add_tree("characters", |path| extension_is(path, &["webp"]));
    // Location art and configs: gateway discovery scans directories for `.webp`, dialogue can
    // name any `/locations/{building}/{location}/{image}.webp`, and the JSON files are gateway
    // and exit configs. `.png` siblings are authoring sources.
    collector.add_tree("locations", |path| {
        extension_is(path, &["webp", "json"])
    });
    if crate::paths::game_path("thumbnails").is_dir() {
        collector.add_tree("thumbnails", |path| extension_is(path, &["png", "webp"]));
    }

    // Emoji glyphs for phone text: rendered per grapheme from this directory at runtime.
    collector.add_tree("fonts/twemoji/assets/72x72", |path| {
        extension_is(path, &["png"])
    });

    // All-branch script walk: scenes, character images, backgrounds, props, voice/sfx,
    // ambience overrides, movies and their audio tracks.
    for (runtime, source) in crate::dialogue::collect_runtime_asset_paths(crate::paths::game_path("dialogues"), player)
    {
        collector.add_runtime(&runtime, &source);
    }

    collect_font_licenses(&mut collector);

    let total_bytes: u64 = collector
        .files
        .iter()
        .filter_map(|file| std::fs::metadata(file).ok())
        .map(|metadata| metadata.len())
        .sum();
    let manifest = serde_json::json!({
        "generated_by": "game --export-assets",
        // Every path in `files` is relative to this directory; the packaging scripts copy them
        // into the shipped game's `resources/` folder.
        "root": crate::paths::game_root()
            .canonicalize()
            .unwrap_or_else(|_| crate::paths::game_root().to_path_buf())
            .to_string_lossy(),
        "file_count": collector.files.len(),
        "total_bytes": total_bytes,
        "files": collector.files.iter().collect::<Vec<_>>(),
        "missing_references": collector.missing,
    });
    let rendered = serde_json::to_string_pretty(&manifest)
        .map_err(|error| format!("could not encode asset manifest: {}", error))?;

    match output {
        Some(path) => {
            if let Some(parent) = Path::new(path).parent().filter(|parent| !parent.as_os_str().is_empty()) {
                std::fs::create_dir_all(parent)
                    .map_err(|error| format!("{}: {}", parent.display(), error))?;
            }
            std::fs::write(path, rendered).map_err(|error| format!("{}: {}", path, error))?;
            eprintln!("wrote {}", path);
        }
        None => println!("{}", rendered),
    }
    eprintln!(
        "used assets: {} files, {:.2} GiB; {} referenced-but-missing (see manifest)",
        collector.files.len(),
        total_bytes as f64 / (1024.0 * 1024.0 * 1024.0),
        collector.missing.len()
    );
    Ok(())
}
