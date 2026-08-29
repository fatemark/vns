# VN Engine

A config-driven visual-novel engine written in Rust (on [ggez](https://ggez.rs)), in the
spirit of Ren'Py: the engine is code, a game is a plain directory of JSON configuration,
`.txt` dialogue scripts, and assets. Everything a game declares is validated at startup —
invalid content stops the engine with diagnostics instead of failing mid-play.

## Features

- Dialogue DSL with speakers/emotions, choices (gateable, with stat consequences), labels,
  jumps and calls, script variables, scenes, movies, sounds, and quest/world directives
- Quests with map markers, character activators, and phone completion messages
- Per-scene dialogue themes (`$dialogue_box`) — boxes, scrims, name plates, text styles
- An in-game phone: message threads with response options, contacts, wallpapers, apps
- World navigation: locations with pixel-accurate gateways, plus a tile-map overworld
- Configurable minigames that map outcomes to generic engine effects
- Video playback with hardware decoding (VideoToolbox / D3D11VA / VAAPI) and seamless loops
- Ambience and music mixing, save system with versioned migrations
- Headless validation (`--lint`, `--playthrough`, `--check-dialogue`) and a scriptable
  dev API for automated testing

## Requirements

- Rust (stable, via [rustup](https://rustup.rs))
- FFmpeg 7.x shared libraries (movie decoding):
  - macOS: `brew install ffmpeg`
  - Windows: set `FFMPEG_DIR` to a shared FFmpeg 7.x dev build (e.g. BtbN/FFmpeg-Builds), or
    `vcpkg install ffmpeg`
  - Linux: your distribution's FFmpeg development packages

## Quick start

```sh
cp -r resources_example resources
cargo run
```

The engine loads the game in `resources/` (relative to the working directory). The copy of the
example project boots straight to a title screen and a short two-scene story that exercises
most engine systems.

## Making your own game

Your game lives in `resources/`, which is intentionally **not tracked by git** — pulling
engine updates never touches your content. Start from the example copy and reshape it:

- `resources/game/manifest.json` is the single entry point; every file it references is
  validated at startup.
- [resources_example/README.md](resources_example/README.md) — tour of the example project
  and the directory layout.
- [resources_example/game/README.md](resources_example/game/README.md) — the full
  configuration reference (characters, quests, presentation, themes, minigames, home page).
- [resources_example/dialogues/LLM_AUTHORING_GUIDE.md](resources_example/dialogues/LLM_AUTHORING_GUIDE.md)
  — the complete dialogue script grammar.

Tip: run `git init` inside `resources/` to version your game separately from the engine.

## Validating your game

```sh
cargo run -- --lint          # structure + referenced assets, warnings for soft issues
cargo run -- --playthrough   # walks every branch of every script headlessly
cargo run -- --check-dialogue  # strict asset-readiness gate, writes reports
```

## Development tools

- `--dev` — world/dev editing modes (stage slots, gateway arrows, tile settings)
- `--dev-api` — a line-based TCP API on `127.0.0.1:7878` (`state`, `list`, `click <owner>`,
  `type <text>`, `key <key>`) for driving and testing the game programmatically
- `--export-assets` — emits the exact file manifest a shipped build needs; see
  [scripts/PACKAGING.md](scripts/PACKAGING.md) for the macOS/Windows packaging scripts

## Repository layout

| Path | Contents |
| --- | --- |
| `src/` | The engine |
| `resources_example/` | A complete example game (copy to `resources/` to run) |
| `resources/` | Your game — untracked, yours |
| `scripts/` | Packaging and asset-reencoding scripts |
| `tools/` | Editor support (VS Code grammar for the dialogue DSL) |
