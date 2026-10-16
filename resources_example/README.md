# Example project — "The Island"

A complete, runnable game project for this engine. The engine loads a game from
`--game <dir>`, or from `resources/` (relative to the working directory) by
default, which is intentionally not tracked by git — engine updates via
`git pull` never touch your game data.

## Quick start

```sh
cargo run -- --game resources_example
```

To start your own game from it, copy it (`cp -r resources_example resources`)
and run `cargo run`.

That's it: the game compiles and boots to the home page with no edits. Start a
new game and you get a short two-scene story that exercises most of the
engine's systems.

## What the example demonstrates

- **Startup flow** — an auto-initiated quest step (`quests/main.json` +
  `dialogues/quest/main/0/0.txt`) that plays the moment a new game begins.
- **Dialogue directives** — speaker/emotion lines, `mc_thoughts`, `$scene`,
  `$change_name` (name entry), `$choices` with a condition-gated option,
  labels/jumps, `$set` variables, `$items`, `$stats`, `$sound`, `$music`,
  `$receive_message`, `$new_quest_item`, `$time ... sticky`, and per-scene
  `$dialogue_box` themes (`drawn`, `cinematic`).
- **A quest chain** — the intro script appends a second step with a character
  activator, so Ava is standing outside with her world sprite; finishing her
  scene completes the quest and sends a completion phone message.
- **World navigation** — arrow gateways between two locations
  (`locations/cottage/*/gateways/`), the facade exit, and the tile-map
  overworld (`maps/island.json` + `tiles/`). Switching
  `world_rules.json` `overworld_mode` to `pin_map` or `location` swaps the
  overworld for a clickable picture or a plain location; see
  [game/README.md](game/README.md).
- **The phone** — messages with response options, contacts, wallpaper, and the
  save/progress apps.
- **A configured minigame** — `game/minigames/traffic_runner.json`, offered as
  an optional choice in Ava's scene.
- **Game-defined vocabulary** — the money and elixer resources, the
  character stats and the music cues are all declared in
  `game/presentation.json`; the engine has no built-in names for them.
- **Ambience and music** — per-building/location ambient loops
  (`game/ambience.json`) and five music cues (all mapped to one placeholder
  track).
- **A configured home page** — engine-drawn title, glass buttons, and a
  background with a transparent zone the looping video panel shows through.
  Every layer is optional (see the Home page section of
  [game/README.md](game/README.md)); only a `continue` button is required.

## Directory layout

| Directory | Contents |
| --- | --- |
| `game/` | Engine-read configuration; `manifest.json` is the entry point — see [game/README.md](game/README.md) for the full reference |
| `backgrounds/` | Full-screen background art for `$background` (empty here; the demo uses location art and scenes) |
| `characters/` | Sprites: `<id>/<outfit>/<emotion>.webp` for dialogue, `<id>/<outfit>.webp` (+`_night`) for the world screen |
| `dialogue_boxes/` | Dialogue box images for the `custom` theme family |
| `dialogues/` | Scripts (`.txt`) — see [dialogues/LLM_AUTHORING_GUIDE.md](dialogues/LLM_AUTHORING_GUIDE.md) for the complete script grammar |
| `fonts/` | Fonts referenced by `game/presentation.json` (Acme and Host Grotesk, both SIL OFL — see `fonts/OFL.txt`) |
| `items/` | Inventory item icons |
| `locations/` | Per-building/location art: `default.webp`/`night.webp` backgrounds plus `gateways/`/`night_gateways/` configs |
| `maps/` | Tile map definitions (`maps/<name>.json`) |
| `messages/`, `messages_images/` | Branching phone-message scripts and their media (empty here) |
| `movies/` | `.webm` video assets; `movies/homepage/` holds the optional home-page clips |
| `phone_ui/` | Phone frame, app/stat/contact icons, wallpapers |
| `props/` | Prop art for `$props` (empty here) |
| `scenes/` | Full-screen scene art for `$scene` |
| `sounds/` | `music/` tracks, `ambient/` loops (paths in `ambience.json` are relative to `sounds/`), and one-shot effects |
| `tiles/` | Overworld tile art (`<type>.png`) and `tilesettings_config.json` |
| `ui/` | Home page art, shared icons, and the engine-required `gateway_arrow.png` |

Empty directories carry a `.gitkeep` placeholder so the layout survives in git.

## Validating your changes

The engine validates all configuration at startup and refuses to boot on
errors, with diagnostics. For fast iteration run the headless checks:

```sh
cargo run -- --game resources_example --lint
cargo run -- --game resources_example --playthrough
cargo run -- --game resources_example --check-dialogue
```

All three pass on this example as shipped.

## Placeholder assets

Every image is generated flat-design placeholder art and every sound is
synthesized — there is nothing here you need to license; replace them freely
with your own work. The two font families are included under the SIL Open Font
License (`fonts/OFL.txt`).
