# Example project

This directory is a template for a game project. The engine loads a game from
`resources/` (relative to the working directory), which is intentionally not
tracked by git — engine updates via `git pull` never touch your game data.

## Getting started

Copy this directory to `resources/` and make it yours:

```sh
cp -r resources_example resources
```

Start from `resources/game/manifest.json` — it is the single entry point, and
every file it references is validated at startup (missing or invalid files stop
the engine with diagnostics rather than falling back to defaults). See
[game/README.md](game/README.md) for the full configuration reference.

The configs in `game/` are a working reference taken from a real project. They
reference dialogue scripts, art, and sounds that you supply in the directories
below; trim the configs down to the content you actually have, then grow from
there.

## Directory layout

| Directory | Contents |
| --- | --- |
| `game/` | Engine-read configuration; `manifest.json` is the entry point |
| `backgrounds/` | Full-screen background art |
| `characters/` | Character sprite art, one subdirectory per character |
| `dialogue_boxes/` | Per-archetype dialogue box images (the `custom` theme) |
| `dialogues/` | Dialogue scripts (`.txt`): `interactions/`, `location_dialogue/`, `character/` |
| `fonts/` | Fonts referenced by `game/presentation.json` |
| `icons/` | Icons referenced through asset templates |
| `items/` | Inventory item art |
| `locations/` | Per-building/location art, including `gateways/` and `gateways_config.json` |
| `maps/` | Tile map definitions (`maps/<name>.json`) |
| `messages/`, `messages_images/` | Phone message threads and attached media |
| `movies/` | Video assets |
| `phone_ui/` | Phone interface art |
| `props/` | Prop art |
| `scenes/` | Scene art |
| `sounds/` | Audio; `game/ambience.json` paths resolve relative to this directory |
| `tiles/` | Overworld tile art |
| `ui/` | Shared UI art; `gateway_arrow.png` is required by the engine |

Empty directories carry a `.gitkeep` placeholder so the layout survives in git;
the files are inert and safe to delete from your copy.
