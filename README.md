# VN Engine

A config-driven visual-novel engine written in Rust (on [ggez](https://ggez.rs)), in the
spirit of Ren'Py: the engine is code, a game is a plain directory of JSON configuration,
`.txt` dialogue scripts, and assets. Everything a game declares is validated at startup —
invalid content stops the engine with diagnostics instead of failing mid-play.

## Features

- Dialogue DSL with speakers/emotions, choices (gateable, with stat consequences), labels,
  jumps and calls, script variables, scenes, movies, sounds, and quest/world directives.
  Effects apply as the reader passes them, so later lines and conditions see them, and Back
  rolls everything back
- Game-defined vocabulary: resources (money, energy, ...), character stats, music cues,
  time periods and their art variants are all declared in config, not built into the engine
- Quests with map markers, character activators, and phone completion messages
- Per-scene dialogue themes (`$dialogue_box`) — boxes, scrims, name plates, text styles
- An optional in-game phone: message threads with response options, contacts, wallpapers, apps
- World navigation: locations with pixel-accurate gateways, plus a pluggable overworld — a
  plain location, an isometric tile map, a picture with clickable pins, or your own kind
- Configurable minigames that map outcomes to generic engine effects
- Video playback with hardware decoding (VideoToolbox / D3D11VA / VAAPI) and seamless loops
- Ambience and music mixing; JSON saves that survive script edits (positions are stored by
  label), with migrations from every older save format
- Headless validation (`--lint`, `--playthrough`, `--check-dialogue`) and a scriptable
  dev API for automated testing
- Translations as mirrored script folders plus UI text, chosen in the settings menu
- Keyboard and gamepad play (choices included), mouse-wheel rollback, adjustable text size

## Requirements

- Rust (stable, via [rustup](https://rustup.rs))
- FFmpeg 7.x shared libraries (movie decoding):
  - macOS: `brew install ffmpeg`
  - Windows: set `FFMPEG_DIR` to a shared FFmpeg 7.x dev build (e.g. BtbN/FFmpeg-Builds), or
    `vcpkg install ffmpeg`
  - Linux: your distribution's FFmpeg development packages

## Quick start

```sh
cargo run -- --game resources_example
```

Without `--game`, the engine loads the game in `resources/` (relative to the working
directory; `VNS_GAME_ROOT` also works). The example project boots straight to a title screen
and a short two-scene story that exercises most engine systems.

Player data — saves, settings, the seen-lines history, `crash.log` — goes to the platform's
per-user data directory, named after presentation.json `window.author`/`window.id` (for
example `~/Library/Application Support/<author>.<id>` on macOS). `--user-dir <dir>` or `VNS_USER_DIR`
overrides it. Saves and settings left in the working directory by older builds are copied
there on first start.

## Making your own game

Your game lives in `resources/` (or any directory you pass to `--game`), which is
intentionally **not tracked by git** — pulling engine updates never touches your content.
Start from a copy of the example (`cp -r resources_example resources`) and reshape it:

- `resources/game/manifest.json` is the single entry point; every file it references is
  validated at startup.
- [resources_example/README.md](resources_example/README.md) — tour of the example project
  and the directory layout.
- [resources_example/game/README.md](resources_example/game/README.md) — the full
  configuration reference (characters, quests, presentation, themes, minigames, home page).
- [resources_example/dialogues/LLM_AUTHORING_GUIDE.md](resources_example/dialogues/LLM_AUTHORING_GUIDE.md)
  — the complete dialogue script grammar.

Tip: run `git init` inside `resources/` to version your game separately from the engine.

## Extending the engine in Rust

The engine is also a library (`vns`). When content files are not enough, make a small binary
crate that depends on it, registers what it adds, and runs:

```rust
fn main() -> vns::ggez::GameResult {
    vns::Engine::new()
        .minigame(my_minigame::REGISTRATION)      // a Rust minigame for game/minigames.json
        .overworld("hex_map", hex_map::create, hex_map::check_settings) // a new overworld_mode
        .screen("journal", journal::create)       // a screen for `$screen journal`
        .run()
}
```

Screens implement `vns::GameState` and describe themselves through `ScreenTraits` (HUD,
background, navigation, music), so the shell never needs to know them. A registered screen is
opened by a dialogue line `$screen journal`, or by any screen returning
`GameStateType::Custom("journal")` from `next_state`. Opened from a dialogue, the screen
returns `GameStateType::Dialogue` to continue the scene on the line after `$screen`; going
anywhere else abandons the scene. A screen can also start a dialogue script directly with
`GameStateType::DialogueLaunch(DialogueLaunch::Script(path))`.
[tests/extension_api.rs](tests/extension_api.rs) is a compiling example of all three.

Run `--lint` and `--playthrough` with your own binary: `$screen` only accepts names that binary
registered.

## Validating your game

Every launch parses all dialogue scripts and checks their jump targets before play starts, so
a broken script is reported up front (with `--dev`/`--dialogue` the problems are logged and the
game starts anyway, for hot reload). Errors during play show an error screen with Retry/Home
instead of closing the game, and are appended to `crash.log` in the player data directory
alongside panics (with a backtrace).

```sh
cargo run -- --lint          # structure + referenced assets, warnings for soft issues
cargo run -- --playthrough   # walks every branch of every script headlessly
cargo run -- --check-dialogue  # strict asset-readiness gate, writes reports
```

## Development tools

- `--dev` — world/dev editing modes (stage slots, gateway arrows, tile settings)
- `--dev-api` — a line-based TCP API on `127.0.0.1:7878` (`state`, `list`, `click <owner>`,
  `type <text>`, `key <key>`) for driving and testing the game programmatically
- `VNS_LOG=debug` (or `trace`, `warn`, ...) — engine log level, `info` by default; add
  `VNS_LOG_ALL=1` to include the graphics/audio libraries' own logging
- `--export-assets` — emits the exact file manifest a shipped build needs; see
  [scripts/PACKAGING.md](scripts/PACKAGING.md) for the macOS/Windows packaging scripts

## Repository layout

| Path | Contents |
| --- | --- |
| `src/` | The engine (`lib.rs` is the public API, `main.rs` the stock binary) |
| `tests/` | Integration tests of the public extension API |
| `resources_example/` | A complete example game (`cargo run -- --game resources_example`) |
| `resources/` | Your game — untracked, yours |
| `scripts/` | Packaging and asset-reencoding scripts |
| `tools/` | Editor support (VS Code grammar for the dialogue DSL) |
