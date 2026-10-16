# Packaging the game for macOS and Windows

Both packagers build a **standalone copy** of the game containing only the files the game
actually uses. The development tree is read, never modified — everything is staged as copies
under `target/package/` (gitignored). Point `PACKAGE_OUT` somewhere else to change that:

```
PACKAGE_OUT=~/Desktop/dist scripts/package_macos.sh
```

The game is read from `resources/` unless `GAME_ROOT` names another directory; whichever it
is, the package always contains it as `resources/`, where the shipped binary looks:

```
GAME_ROOT=resources_example scripts/package_macos.sh
```

## Quick start

macOS (run on a Mac with the normal build setup — Homebrew FFmpeg):

```
scripts/package_macos.sh          # -> target/package/macos/<Title>.app
scripts/package_macos.sh --zip    # also produces <Title>-macos.zip
```

Windows (run on a Windows machine with the normal build setup — MSVC toolchain and
`FFMPEG_DIR` pointing at a shared FFmpeg 7.x dev build, see cargo.toml):

```
powershell -ExecutionPolicy Bypass -File scripts\package_windows.ps1        # -> target\package\windows\<Title>\
powershell -ExecutionPolicy Bypass -File scripts\package_windows.ps1 -Zip
```

The app/folder name and icon come from `<GAME_ROOT>/game/presentation.json` (`window.title`,
`window.icon`), so renaming the game does not require touching the scripts.

Both scripts package the stock `game` binary. A game with its own Rust extensions (see the
top-level README) builds its own binary instead; point the scripts at it by building that
binary as `game`, or adapt the `cargo build` line.

## How "only used files" is decided

`game --export-assets [output.json]` is a new offline mode (alongside `--lint` /
`--check-dialogue`) that computes the exact file set and writes a manifest
(`target/package/used_assets.json`). Because it runs inside the game it reuses the real
parser, the validated game config, and the real path-resolution rules:

- **Dialogue scripts**: every script is parsed and every branch walked (choices and responses
  included), collecting scenes, character images, backgrounds, props, voice/sfx, ambience
  overrides, movies and movie audio. Movies keep the engine's rule: `.webm` preferred, `.mp4`
  only when no `.webm` exists — so a `.mp4` next to a used `.webm` never ships.
- **Game config**: fonts, dialogue boxes, homepage art and videos, music tracks, ambience
  sounds, UI assets, window icon, and every `{id}` template expansion (stat/app/wallpaper/
  top-right/time icons), plus minigame card art and portraits.
- **Runtime directory scans get whole-directory rules**: character art (`.webp` only —
  emotion/outfit fallback picks from what exists; the `.png` siblings are authoring sources),
  location art and gateway configs (`.webp` + `.json`), twemoji `72x72` glyphs, notification
  (`small_icons`) art, homepage `.webm` videos, message attachments, crown-court sounds.
- **Hardcoded paths in Rust**: `src/**/*.rs` is scanned for complete resource paths (test code
  after `#[cfg(test)]` is ignored), so a new hardcoded UI asset is picked up automatically.
- Dialogue and message **scripts all ship** (they are resolved dynamically by
  character/location/quest and are tiny), as do font license files.

Everything else is excluded automatically: `.png` sources next to `.webp` art, unreferenced
movies and scenes, `story_bible/`, `resources/icons/` (unreferenced), `icons_old/`,
`depr_small_icons/`, generated reports, `.DS_Store`, dev-only JSON in `phone_ui/`, and so on.
Current result: ~8,400 files, ~1.6 GiB staged from a ~27 GiB resources tree.

`missing_references` in the manifest lists assets that scripts reference but that do not exist
in the dev tree either (not-yet-authored art). That list is informational — the dev build
tolerates those the same way, and `--check-dialogue` remains the strict gate.

## Verification built into every run

After staging, the packager runs the staged binary's `--lint` **inside the package** and
compares its missing-file warnings against the dev tree's. Any file lint can see in the dev
tree but not in the package fails the build. Validating the game config at startup additionally
hard-fails if any config-referenced asset is absent. (This is how a missing FFmpeg sub-library
was caught during development of these scripts.)

## Platform notes

**macOS** — the `.app` bundles the entire Homebrew FFmpeg dylib closure (~90 libraries) into
`Contents/Frameworks`, rewrites the load commands to `@rpath` (`scripts/macos_bundle_dylibs.py`)
and ad-hoc signs everything. Assets live in `Contents/Resources`; the game chdirs there at
launch. An ad-hoc signed app downloaded from the internet needs right-click → Open on first
launch (or `xattr -dr com.apple.quarantine "<Title>.app"`).

**Windows** — the staged folder gets every DLL from `%FFMPEG_DIR%\bin` next to the exe. If you
build FFmpeg differently (e.g. static vcpkg), the warning about a missing `FFMPEG_DIR` can be
ignored. The exe currently ships without an embedded icon (would need a `winres` build step).

**Saves and settings** go to the player's per-user data directory, named after
presentation.json `window.author` and `window.id` (macOS: `~/Library/Application Support/<author>.<id>`,
Windows: `%APPDATA%\<author>\<id>\data`). The package itself is never written to, so it can be
installed read-only or signed, and deleting the app keeps the player's saves. Saves that older
builds wrote next to the game are copied there on first start. `--user-dir <dir>` or
`VNS_USER_DIR` overrides the location (`VNS_USER_DIR=.` restores the old layout).
