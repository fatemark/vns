# Game configuration

`manifest.json` is the only entry point. Paths in it are relative to this directory, and every
referenced file is validated at startup.

- `characters.json` defines the cast, asset IDs, dialogue presentation, aliases, initial contact
  state, starting values for the stats declared in presentation.json, and named temporary height
  factors such as `"kneeling_height": 0.5`. Top-level `player` (default `"mc"`) and `narrator`
  (default `"nar"`) name the speaker ids used for the player character (`[mc]` in text,
  `mc_thoughts` lines) and for unnamed narration.
- `ambience.json` maps buildings and locations to looping sounds under `resources/sounds/`.
  Each building can define a `default`, plus grouped `overrides` whose `locations` share one
  `sound`. Paths are relative to `resources/sounds`, and a location override wins over its
  building default. Both building entries and location overrides may define `time_overrides`
  keyed by time period (`"0"` up to `time_period_count - 1`); a sound path replaces the base sound at that time, while
  `null` explicitly selects silence.
- `new_game.json` defines the initial player, location, quest dialogue, starting `resources`
  (by id, overriding presentation.json `initial`), inventory, names, words, variables, enabled
  game modes, `word_rules`, and — for the tile-map overworld — the `map` to load
  (`maps/<map>.json`). The older `money`/`elixer`/`max_money`/`max_elixer` keys still work.
- `quests/*.json` defines quest and step IDs, requirements, locations, optional dialogue paths,
  and completion messages.
- `phone.json` defines locked apps, wallpapers, and initial message threads. `"enabled": false`
  removes the phone from the game, along with every phone asset requirement. The manifest's
  `phone` entry may also be omitted.
- `world_rules.json` defines entrances, closures, day-background exceptions, gateway locks, and
  the overworld — see [The overworld](#the-overworld).

Gateway artwork lives under a source location's `gateways/` or `night_gateways/` directory.
Existing same-building gateways remain flat (`gateways/<gateway>.webp`). A gateway into another
building uses `gateways/<destination-building>/<gateway>.webp` (and the equivalent
`night_gateways/` path) plus `leading_to_building` and `leading_to_location` in the source
directory's `gateways_config.json`. An optional `id` separates the gateway/lock identity and
artwork filename from its destination; without one, `leading_to_location` remains the gateway ID.
The legacy `exit_building` gateway property is still accepted but does not control traversal.

```json
{
  "id": "ardulin_portal",
  "leading_to_building": "ardulin",
  "leading_to_location": "courtyard",
  "position": {"x": 1000.0, "y": 300.0, "width": 200.0, "height": 300.0}
}
```

A gateway can instead use the shared visible arrow at `resources/ui/gateway_arrow.png`. Its
`position` is the arrow's unrotated destination rectangle in background pixels, and rotation is
clockwise in degrees around the rectangle's center. It otherwise has exactly the same destination,
lock, quest, and interaction behavior as an artwork gateway:

```json
{
  "id": "stairs_up",
  "label": "Upstairs Bedroom",
  "leading_to_location": "second_floor",
  "position": {"x": 1720.0, "y": 760.0, "width": 180.0, "height": 180.0},
  "visual": {"type": "arrow", "rotation_degrees": 90.0}
}
```

An optional `label` gives the hovered gateway an explicit tooltip name; without one, the engine
humanizes `leading_to_location` (for example `second_floor` → `Second Floor`). Tooltip visibility,
anchoring (`above_gateway`, `bottom_right`, `bottom_center`), font, colors, corner radius, border
and padding are configured in `presentation.json` under `world_menu.gateway_labels`.

Instead of drawing spatial gateway arrows or hover cutouts over the scene, a game can render a
translucent bottom pill bar (or collapsible `Move` drawer) by configuring
`presentation.json` `world_menu.navigation`:

- `mode`: `"gateways"` (default — spatial in-scene gateways + classic exit button),
  `"preview_drawer"` (compact stacked-thumbnail trigger that unfolds into clickable `16:9` room
  preview cards with live location artwork, quest ribbons, and character avatars),
  `"preview_cards"` (starts unfolded), `"bar"` (frosted bottom capsule dock), or `"drawer"`
  (compact text/compass trigger).
- `dock_style` (`"tray"` | `"floating_pills"`), `collapsible` (adds a circular minimize toggle +
  `Tab` shortcut in `"bar"` mode too), `drawer_anchor` (`"bottom_right"` | `"bottom_center"`),
  and `avoid_phone` (keeps wide docks clear of the bottom-left phone).
- `show_location_title`, `title_position` (`"top_center"` | `"top_left"` | `"in_dock"` |
  `"hidden"`), `show_time_badge`, and `location_names` (`"<building>/<location>"` or
  `"<building>"` → title): floating frosted-glass location & time breadcrumb plaque.
- `show_icons`, `show_quest_badges`, `show_character_badges`, `show_character_initials`,
  `propagate_badges`: leading directional/action medallions plus quest-star and character-initial
  jewel orbs on room pills when an active quest or character waits in that room (or down that
  branch).
- `glass_blur`, `pill_glass_blur`, `glass_refraction`, `glass_saturation`, `overworld_exit_label`,
  `back_prefix`, `deduplicate_exit_gateway`, `font`, size ratios, widths/margins, corner radii,
  gloss, and dock/pill/exit/sleep/badge RGBA colors are all configurable in
  `world_menu.navigation`.
- For `preview_drawer` and `preview_cards`, the engine automatically generates, warms in the
  background, and caches `448×252` (`16:9`) PNG thumbnails under `<game>/thumbnails/` (falling back
  to the user data directory when the game directory is read-only), refreshing any thumbnail whose
  source artwork timestamp changes.
- `presentation.json` `ui_theme` optionally customizes global HUD, phone, and menu chrome:
  `hud_style` (`"bars"` default | `"compact_chips"`), `minimized_phone_style` (`"peek"` default |
  `"button"`), `minimized_phone_label`, and RGBA palette tokens (`panel_color`,
  `panel_border_color`, `card_color`, `card_hover_color`, `card_border_color`,
  `card_hover_border_color`, `accent_color`, `danger_color`, `danger_border_color`,
  `text_primary`, `text_secondary`).

In world dev mode, `G` adds an arrow at the mouse cursor, `Q`/`E` rotate the selected arrow by
15 degrees, `Delete`/`Backspace` removes it, arrow keys move it, and `W`/`S`/`A`/`D` resize it
(height/width). A new arrow initially points back to the current location; after `Ctrl+S`, edit
its generated `leading_to_location` (and optional `leading_to_building`) in that location's day
or night `gateways_config.json`. `Ctrl+S` saves only the current time-of-day's config;
`Ctrl+Shift+S` additionally mirrors the arrow gateways into the other time's config (replacing
its arrows, leaving its location-art gateways untouched) so shared cues like stairs only need
authoring once.

- `presentation.json` defines fonts, music, the home page, dialogue boxes, themes and
  toolbar, window identity, UI/app ordering, the inventory item catalog (names, descriptions,
  and icons), the game's resources and stats (see [Game vocabulary](#game-vocabulary)), editor
  positions, developer-action menus, UI text overrides, asset templates, ambience mixing, reward
  randomization and rarity tiers, and grid layouts.
- `tuning.json` defines the clock (`time_period_count`, `night_time`, `days_per_week`, and the
  optional `time_period_names` and `time_period_art`) and gameplay timings, including
  `auto_advance_seconds_per_character` (default 0.02): auto-advance waits the player's delay
  plus this much per visible character, and never cuts off a playing voice line.

**Fonts.** Every key of `presentation.json` `fonts` is a font name scripts, themes and layouts
can use. The engine's own screens (menus, phone, HUD) draw with a fixed set of names —
`HostGroteskBold`, `HostGroteskBoldExtra`, `HostGroteskBoldLight`, `HostGroteskBoldRegular`,
`HostGroteskLightItalic`, `MeowScript`, `acme-regular`. Register any of them to restyle those
screens; each one left out falls back to `fallback_font` (default: `stats_font`), so a game never
has to ship them. `stats_font` and `fallback_font` must name declared fonts.

**Dialogue layout tuning** made with the in-game layout editor (`--dev` or `--dialogue`) is saved
to `<game>/developer_config.json` and ships with the game (`--export-assets` includes it), so a
packaged build draws exactly what was tuned.

## Game vocabulary

The engine has no built-in resources, stats, music moods or times of day: the game declares
them, and scripts may use whatever it declares.

**Resources** (`presentation.json` `resources`) are the player's amounts — money, energy,
reputation, anything. Each entry has an `id`, `icon`, `primary_color`/`secondary_color` (the HUD
bar), and optionally a display `name`, a `symbol` drawn before the amount (`"$"`), `initial`,
`min` and `max`, and `"hud": false` to keep it out of the top-left bars. Scripts change them with
`$stats <id> <amount>`, gate on them with `$if <id> >= 10` (or `resource <id>`), and quest steps
can require them. `bank_resource` picks the resource the phone's bank app shows (default:
`money`, when declared).

**Stats** (`presentation.json` `stats`) are per-character values such as affection or trust:
`id`, `color`, and optionally `name`, `default`, `min` (default 0) and `max` (default 100).
characters.json sets each character's starting values by stat id. Choice consequences and
`$if <character> <stat> ...` conditions accept any declared stat.

**Music cues** are the keys of `presentation.json` `music.tracks`; `music.default` is the cue
that plays automatically. `$music <cue>` accepts any key, plus `silence`.

**Time of day**: `tuning.json` `time_period_count` periods per day, the first `night_time`
period onward counting as night. `time_period_names` names them in the UI, and
`time_period_art` gives each period's art variant: location backgrounds load
`<variant>.webp`, gateways `<variant>_gateways/`, outfits `<outfit>_<variant>.webp`, tiles
`<tile>_<variant>.png`, each falling back to the default art. Without it, periods before
`night_time` use the default art and the rest use `night` (`night.webp`, `night_gateways/`,
`<outfit>_night.webp`). Passing the last period starts a new day; `days_per_week` (default 7)
sets when weekday schedules wrap.

**Word rules** (`new_game.json` `word_rules`) let one word the player chooses rewrite others.
When `$change_word` (or `$change_name`) sets `word`, the rule applies `then` if the new value is
one of `values` (case-insensitive) and `otherwise` if not:

```json
"word_rules": [
  {"word": "mom", "values": ["stepmom", "stepmother"],
   "then": {"son": "stepson", "mother": "stepmother"},
   "otherwise": {"son": "son", "mother": "mother"}}
]
```

**UI text**: every string the engine itself draws (menu labels, save-menu prompts, the bank app,
error screens) has an English default and a key. `presentation.json` `text` overrides any of
them by key, which is also how a game is translated. The full key list is in `src/ui_text.rs`;
unknown keys are reported at startup.

## The overworld

The overworld is the screen the player returns to between buildings. `world_rules.json`
`overworld_mode` picks it and `overworld_settings` configures it:

- `location`: an ordinary location (`world_building`/`world_location`) with gateways.
- `tilemap`: the isometric tile map in `maps/<new_game.json map>.json`, with purchasable
  developments (see below) and tile art in `tiles/`.
- `pin_map`: a picture with a clickable pin per destination. `x`/`y` are fractions of the
  picture; a pin enters `location`, or the building's `default_entry_location` when it has none.
  It respects building closures, shows a badge while a quest step waits in its building, and is
  hidden while its `requires` condition is false:

  ```json
  "overworld_mode": "pin_map",
  "overworld_settings": {
    "background": "/maps/island.webp",
    "pin_icon": "/ui/pin.png",
    "pin_size": 0.06,
    "pins": [
      {"label": "Cottage", "building": "cottage", "x": 0.42, "y": 0.55},
      {"label": "Lighthouse", "building": "lighthouse", "location": "stairs",
       "x": 0.8, "y": 0.2, "requires": "var met_ava == 1"}
    ]
  }
  ```

- any kind a game registers in Rust with `Engine::overworld` (see the top-level README), which
  receives `overworld_settings` and validates it at startup.

Background music plays automatically on the overworld (and the home page), but not in ordinary
rooms. Rooms resolve ambience from the live player building, location and time. Dialogue
`$music` directives remain explicit overrides.

## Home page

Every visual layer of the home page is optional; only the `buttons` list is required, and it
must include one button with the `continue` action (actions are `continue`, `new_game`, `load`,
`quit`, and `none`). `continue` loads the newest save (a new game when there is none; when the
newest save cannot be read, the load menu opens instead of silently using an older one);
`new_game` always starts over from `new_game.json`. Optional layers, all under
`presentation.json`'s `homepage`:

- `background` — an image drawn full-height. Omit it for a flat `background_color` fill, or
  leave transparent regions in it to let the videos show through.
- `videos_path` + `videos_count` — a directory of `.webm` clips; `videos_count` of them are
  picked at random and looped full-height on the right. With a count of `0` (or no path) the
  home page is fully static. When a count is set, startup validation requires the directory to
  contain at least one `.webm`.
- `title` — a drawn text line: `text`, `font` (a key from `fonts`), `position` (center point in
  the same logical space as `button_layout`), `size`, `color`, and `shadow` (default true).
- `overlay` — an image drawn on top of everything.
- `button_image` — an image used for each button; omitted, buttons render as glass panels using
  `corner_radius`. Labels use `button_font`, `button_text_size`, and `button_text_color`. (A
  legacy `button` key is still parsed for compatibility with old configs but is never rendered.)
- `tuning.json` defines engine-wide time rules, movement, preference bounds, and default messages.
- `minigames/*.json` defines configured mini-game instances. Each file selects a registered Rust
  implementation, owns all implementation-specific tuning, and maps named outcomes to generic
  engine effects. `manifest.json` lists the enabled files.

## Dialogue themes

`presentation.json`'s `dialogue_themes` map defines named looks for the dialogue area. Scripts
switch looks per line with `$dialogue_box <theme>`; the choice persists until the next
`$dialogue_box` and never enters save files (saves replay scripts). Two built-ins always exist:
`drawn` (the classic full-width rectangle, numbers taken from `developer_config.json`) and
`custom` (the per-archetype images from `dialogue_boxes`). Defining a theme named `drawn` or
`custom` replaces that built-in. Unknown theme names are reported as script errors by the lint
pass.

A theme has three independent parts plus an optional layout. Ratios are relative to the 16:9
dialogue viewport, colors are 0..1 RGBA:

```json
"dialogue_themes": {
  "cinematic": {
    "background": {"scrim": {"height_ratio": 0.34}},
    "name_style": {"underline": {"thickness_ratio": 0.07, "extend_ratio": 0.006}},
    "text_style": {"shadow": {}}
  }
}
```

- `background` is one of: `"none"` (bare text over the scene); `{"rect": {...}}` with `color`,
  `corner_radius_ratio` (relative to box height), `inset_x_ratio`, `bottom_margin_ratio`
  (lifts box and text off the bottom edge), `full_window` (span letterbox bars like the drawn
  built-in), and optional `top_border` (`height_ratio`, `color`); `{"image": {...}}` with an
  explicit `path` or, when omitted, the per-archetype `dialogue_boxes` map, plus
  `alpha`/`x_offset_ratio`/`y_offset_ratio`/`width_ratio`/`height_ratio`; or `{"scrim": {...}}`
  (`color`, `height_ratio`, `curve`), a soft bottom gradient with no hard box edge — alpha
  follows `t^curve` top to bottom, so higher `curve` values keep the top feathered while the
  text zone turns solid sooner (default 1.6). An image theme whose asset fails to load falls
  back to `drawn`.
- `name_style` is one of `"stroked"` (classic 8-direction stroke), `"plain"`, `"hidden"` (no
  speaker label, text keeps its position), `{"plate": {...}}` (rounded box behind the name:
  `use_character_color` — the character's hue darkened for contrast with the plate's light
  `text_color` — or a fixed `color`, whose alpha always applies; `corner_radius_ratio`
  relative to plate height where 0.5 is a pill, `padding_x_ratio`, `padding_y_ratio`), or
  `{"underline": {...}}` (stroked name plus a line: `use_character_color`, `color`,
  `thickness_ratio` and `gap_ratio` relative to the name font size, `extend_ratio` widening
  past the text). Plates and underlines read the name's position, so pair them with a `layout`
  that raises the name (negative `name_top_offset_ratio`) to keep them clear of the text rows.
  During `$change_name`/`$change_word` input, every theme (including `hidden` names) replaces
  the name treatment with a bordered text field at the name position — stable minimum width,
  dark backing, white text and cursor — so the player always sees where to type.
- `text_style` is one of `"stroked"`, `"plain"`, or `{"shadow": {"offset_ratio": 0.06,
  "alpha": 0.8}}` — a single drop shadow, which reads better than a stroke when there is no box
  behind the text.
- `layout`, when present, is a dialogue layout block (same fields as `developer_config.json`'s
  `drawn_dialogue`/`custom_dialogue` layouts: fonts, size ratios, paddings, stroke ratios) and
  stands on its own — fields left out of the block take engine defaults, so prefer shipping the
  full block (start from a copy of your tuned `drawn_dialogue` values). A theme with **no**
  `layout` inherits the live layout of its classic family — `drawn_dialogue` for
  rect/scrim/none backgrounds, `custom_dialogue` for image backgrounds — so it automatically
  tracks your tuned geometry. Precedence while tuning: `developer_config.json`'s
  `theme_layouts` entry for the theme (written live by the in-game layout editor) beats the
  theme's shipped `layout`, which beats the inherited family layout. `developer_config.json`
  ships with the game, so tuned values apply in packaged builds as well.

The repository ships `cinematic` (scrim, underlined name raised above the text, shadowed
text), `floating` (inset rounded rectangle with the name on a colored plate tab overlapping
its top edge), and `bare` (no box at all: stroked name and shadowed text over the scene) as
working examples.

## Translations

A game ships each language as `translations/<language>/` (the folder name is the language id):

- `dialogues/` and `messages/` mirror the game's script trees file for file; a script without a
  translation falls back to the original. A translation must keep the original's structure —
  the same labels, lines and choices in the same order — so saves and the seen-text history line
  up across languages. `--lint` parses every translation and warns when the structure differs.
- `text.json` overrides UI strings (the same keys as `presentation.json` `text`) and may set
  `language_name`, shown in the settings menu. Labels the game writes in its own configuration
  are translated with `home_button_<id>` (title screen buttons) and `toolbar_<id>` (dialogue
  toolbar actions).

When a game has translations, the settings menu offers a Language row ("Original" plus each
language). UI text switches immediately; scripts switch from the next scene. The example ships a
small German (`de`) translation.

## Startup splash screens

`presentation.json`'s optional `splash.screens` list plays once at launch, before the home
page. Leave it empty (or omit `splash` entirely) to boot straight to the home page. Each entry
is either an `image` or a `movie`:

```json
"splash": {
  "screens": [
    {"image": {"path": "/ui/splash/studio.png", "duration_seconds": 3.0,
               "fade_in_seconds": 0.5, "fade_out_seconds": 0.5}},
    {"movie": {"path": "/movies/splash/intro.webm", "skippable": false}},
    {"movie": {"path": "/movies/splash/ambient.webm", "loop_seconds": 6.0,
               "fade_out_seconds": 1.0}}
  ]
}
```

- `image` shows the file letterboxed on black for `duration_seconds` in total.
- `movie` plays fullscreen (cover-scaled) with its embedded audio. Without `loop_seconds` the
  clip plays through once and the sequence advances; with it, the clip loops seamlessly and the
  screen ends after that many seconds.
- `fade_in_seconds` / `fade_out_seconds` (default 0) fade the screen from and to black, and
  count as part of the screen's total time, so they must fit inside
  `duration_seconds`/`loop_seconds`.
- `skippable` (default true) decides per screen whether any key or click ends it early: the
  first press starts the fade-out, a second press during the fade-out hard-cuts. Set it to
  `false` for screens the player must sit through; all input is swallowed either way.

Referenced files must exist — the config compiler fails startup otherwise — and
`--export-assets` includes them in packaged builds automatically. For automated flows, the
dev-api reports `state=splash i/n image|movie` and a skippable screen registers a full-window
`splash:skip` owner.

## Extending mini-games

Dialogue launches a configured ID and never passes implementation-specific arguments:

```text
$minigame traffic_runner
```

Each entry in `manifest.json`'s `minigames` list points to one JSON object with these fields:

- `id`: the ID dialogue uses. Multiple IDs may use the same Rust implementation, allowing an
  easy/hard/story variant to differ entirely through configuration.
- `implementation`: the Rust registry ID.
- `settings`: an implementation-owned JSON object. The implementation deserializes and validates
  it, so its tuning does not enlarge the engine's global configuration schema.
- `outcomes`: optional mappings from implementation-defined outcome names to engine effects.

The generic effects currently supported are `set_variable` and `add_item`. Effect values may be a
fixed integer or an emitted metric, for example:

```json
{
  "type": "set_variable",
  "name": "traffic_runner_distance",
  "value": { "metric": "distance" }
}
```

Script variables written by outcomes must be declared in `new_game.json`, so dialogue can branch
on them with the ordinary `$if var ...` syntax. Adding a configured variant requires only its JSON
file and a manifest entry. Adding a new Rust implementation requires a type implementing
`vns::MiniGame` and a `vns::MiniGameRegistration` passed to `Engine::minigame` in your game's
binary (see the top-level README); no engine source changes.

An implementation may also make dynamic changes that cannot be known in shared configuration.
Every callback receives a `MiniGameContext`: it exposes the full `Player` immutably, plus validated
commands for inventory, the declared resources, character stats, and script variables. Commands are committed
by the engine after the callback. Its query helpers include changes already queued in that callback,
so repeated spends cannot underflow.

For example, a configured card game can define all opponents and their decks inside its private
`settings`. The Rust implementation can inspect the player's card items, select a card from the
current opponent at runtime, and award only the selected card after a win:

```rust
if self.player_won {
    let won_card = self.opponent.deck[self.reward_index].id.clone();
    player.give_item(won_card, 1)?;
}
Ok(MiniGameAction::Finish(MiniGameOutcome::new("match_finished")))
```

Nothing needs to predeclare the particular card reward. Likewise, entry costs can use
`try_consume_item` or `try_change_resource`; they return `false` and queue no partial change when
the player cannot afford the requested amount. A mini-game that needs to reflect queued changes
immediately should use the context query helpers rather than the raw immutable `Player` view.

Map development entries may set `allowed_actions` to any subset of `buy`, `travel`, `build`, and
`sell`. Omitting it preserves the engine-derived actions for that tile type. Asset templates use an
`{id}` placeholder and are checked after expansion for every configured app, stat, or control.

A development may also set `purchase_variable` to a lowercase variable declared in
`new_game.json`'s `script_variables`. Buying that tile sets the variable to `1`, making tile
ownership available to both quest gates and dialogue. Existing saves backfill the variable from
their owned tiles when loaded. `purchase_requires_variable` can keep the sale marker and Buy
action hidden until another declared variable is `1`; `purchase_blocked_message` supplies the
locked-state explanation. `purchase_message` can deliver a simple `{sender, message}` phone
message immediately after a successful purchase. For example:

```json
{
  "purchase_variable": "rose_house_bought",
  "purchase_requires_variable": "ninei_first_job_paid",
  "purchase_message": {
    "sender": "veronique",
    "message": "Payment received. The keys are ready."
  }
}
```

The resulting variable can be consumed by dialogue and quest gates:

```text
$new_quest_item "Meet the family" $building mina_home $location mc_bedroom $time 0 $requires var rose_house_bought == true
$if var rose_house_bought == true jump family_has_a_home
```

Quest steps can require inventory directly with `$required_item "Item name" 1`. They can also use
the general condition form for single-token item IDs, such as `$requires item rose >= 1`.

Quest activators may be a single character or an underscore-separated cast. The first character is
the click target; the remaining characters are staged around them with a slight overlap:

```text
$new_quest_item "Talk housing plans with Mom at Susie's" $building susie_home $location living_room $time 2 $activator rose_susie
```

Use `$at left`, `$at center`, or `$at right` to choose a named entry in
`stage_positions.json`. Each entry's `mirrored` value supplies its default orientation; mirroring
flips the whole cast arrangement, and the built-in `right` position faces left.

At startup the engine validates these files and their cross-references. Invalid configuration
stops startup with diagnostics; the engine does not fall back to stale data or hidden Rust
defaults.

Configuration seeds new games. Loading a save reconciles it with the current configuration: a
newly declared resource or stat starts at its configured value, and values are clamped to their
declared limits. Saves from every earlier engine version still load.

## Reward randomization and rarity

Each entry in `presentation.json`'s `resources` and `stats` lists defines:

- `random_by_default`: whether an unqualified dialogue reward rolls or stays exact.
- `random_range`: the inclusive minimum and maximum multipliers applied to the dialogue value.
- `chance_curve`: a positive curve exponent. A uniform `u` is transformed to `u^chance_curve`,
  so values above `1` favor the low end and values below `1` favor the high end.

The final multiplier is `min + (max - min) * u^chance_curve`. A negative dialogue value keeps
its sign, so the same settings work for gains and losses. `rarity_tiers` maps the transformed
`0..1` roll to the highest tier whose `minimum_roll` it reaches; a base tier at `0` is required.
Rarity changes the outcome-card presentation and never changes the reward by itself.

Dialogue may inherit the default, force an exact result, force configured randomness, or provide
one-off roll settings:

```text
$stats money 100
$stats money absolute 100
$stats money random 100
$stats money random 100 0.75 1.35 2.0
```

Choice consequences use the same mode immediately before the value:

```text
mina love random 5 0.8 1.4 1.8
mina lust absolute -3
```
