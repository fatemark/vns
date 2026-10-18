# Dialogue Script Authoring Guide for LLMs

This file is the source-of-truth prompt for generating dialogue `.txt` files for this game. It describes the format implemented by `src/dialogue.rs` and `src/script_text.rs`, not a generic visual-novel format.

## 1. Output contract

When asked to write a dialogue script:

1. Output only valid script text unless the user explicitly asks for commentary.
2. Preserve requested story facts, character voices, location, time, and quest continuity.
3. Use only character IDs, emotions, outfits, scenes, movies, backgrounds, props, sounds, buildings, locations, items, and gateways that exist in the repository. Inspect the relevant resource/config files before writing.
4. Prefer quoted dialogue text on every spoken or narrated line.
5. Keep one dialogue instruction or directive per physical line.
6. Do not invent directives. The parser rejects unknown `$...` commands.
7. After writing, run the validation commands in section 15 and correct every error.

## 2. Lexing rules

- Leading whitespace is ignored. Blank lines are ignored.
- A line whose first non-whitespace characters are `//` is a comment.
- Inline comments are not supported. Text after `//` on a non-comment line is parsed normally.
- Whitespace separates tokens, except inside double quotes.
- Quoted text is kept as one token and preserves repeated spaces.
- Escape a quote inside quoted text as `\"` and a backslash as `\\`.
- An unterminated quote is a parse error.
- Directive names and special words are case-sensitive; use the lowercase forms shown here.
- Speaker IDs are normalized to lowercase for dialogue display, but asset/config identifiers should still be copied exactly from existing data.

Good:

```text
mc neutral "I said \"hello\" twice.  Really."
```

Avoid unquoted prose. In a normal dialogue line, an unquoted audio file (`.wav`, `.mp3`, `.ogg`, `.flac`) or plain decimal number (`3`, `-0.5`) starts the parameter section, so `mc neutral I have 3 apples` shows only "I have" (`--lint` warns about it). Words such as `Nan` or `inf` stay prose. Quoting avoids all of this.

## 3. Normal dialogue lines

Grammar:

```text
<speaker> <emotion> "<text>" [audio.wav|.mp3|.ogg|.flac] [scale] [offset_x] [offset_y]
```

Examples:

```text
mc neutral "Ready?"
mina smiling "You made it, [mc]."
mc_thoughts nervous "This might be a mistake..."
none neutral "A nameless line."
sophia smiling "Well done, [mc]." 32.wav 1.0 0.0 -8.0
```

Semantics:

- The first token is the speaker ID and the second is the emotion.
- `none` becomes an empty speaker name.
- `mc_thoughts` displays the configured MC name and updates the `mc` sprite if it is on stage.
- `nar` is treated as narration in the backlog and has no displayed name. **Prefer not to use it** (see below).
- `mc` and `nar` are the default ids for the player and the narrator; a game can rename them with `characters.json` `player`/`narrator` (then `<player>_thoughts` is the thought form).
- A spoken line changes the emotion of an already displayed matching character. It does **not** add the speaker to the stage.
- Missing emotion art tries a configured emotion fallback group, then falls back to `neutral`. Use an emotion asset that actually exists whenever possible.
- Optional numeric parameters are image `scale`, `offset_x`, and `offset_y`, in that order. Defaults are `1.0`, `0.0`, `0.0`.
- A line-specific audio filename is used once on that line. `sounds/foo.mp3` resolves to `/sounds/foo.mp3`; other filenames resolve beside the dialogue script's resource audio directory.

### Narration policy (`nar` — avoid by default)

Do **not** use `nar` as a default way to tell the player what is happening. Stage directions in narrator voice are weak storytelling.

| What you want | Prefer |
|---|---|
| MC’s reaction, judgment, or internal description of a place/action | `mc_thoughts` |
| Someone does or says something in the room | That character’s spoken line (or another character noticing it) |
| A wordless visual beat | `$scene <scene-id>` (and only then optional short `nar` if a caption is still required) |
| A cinematic with voice-over | `$movie ...` with speaker text as needed |

Bad (narrator reports action):

```text
nar neutral "Veronique slides a glossy sheet across without performing sympathy."
```

Good (character does it; MC reacts):

```text
veronique speaking "Here. Numbers only. No performance."
mc_thoughts serious "She slides the glossy sheet over like she's dealing cards."
```

Also good (place read as MC thought):

```text
mc_thoughts shocked "Glass, white stone, ocean in the window—even Mina's beautiful house would look modest beside this place."
```

Reserve bare `nar` for rare cases where no character can carry the line and no scene asset fits—not for routine blocking, prop handling, or room description.

Before choosing IDs or emotions, inspect:

- `resources/game/characters.json`
- `resources/characters/<character>/<outfit>/`

## 4. Text placeholders and inline presentation tags

Any bracketed name key found in `player.names` is replaced case-insensitively at display time:

```text
mina smiling "Welcome home, [mc]. Your [sister] called."
```

Unknown `[keys]` remain literal. Prefer placeholders already used by nearby scripts or configured by the game.

Supported inline tags inside dialogue text:

```text
{color=#ff8800}orange text{/color}
{shake}shaking text{/shake}
{wave}wavy text{/wave}
{pause=0.6}
{speed=2}fast text{speed} normal text
```

- Colors require exactly six hexadecimal RGB digits.
- `{pause=N}` adds a non-negative typewriter delay before following text.
- `{speed=N}` requires `N > 0`; `{speed}` resets the multiplier to `1`.
- `{{` renders a literal `{`.
- Unknown or malformed tags stay visible as literal text.
- Close color/effect tags explicitly. Effects are stateful, not automatically scoped by nesting.

## 5. Parser state: directives usually affect later lines

The parser walks the file from top to bottom and snapshots current presentation state into each dialogue-producing instruction. State directives generally do not create a playable line themselves.

Because the snapshot follows file order, a line reached by `$jump` shows the scene written above its `$label` in the file, not the scene of the line that jumped there. Set the background/cast right after a label that is reached from different scenes; `--lint` warns when a jump would otherwise change the scene unexpectedly.

```text
$outfits mina formal
$characters mina $mirror mc
$background office_evening
$dialogue_box custom
mina serious "We need to talk."
```

The line receives the selected outfits, stage roster, background, and dialogue-box style. Most state persists until changed or cleared. Important exceptions are called out below.

## 6. Stage, sprite, and presentation directives

### Characters and emotions

```text
$characters <character> [...] [$mirror <character> ...]
$change_emotion <character> <emotion>
$outfits <character> <outfit> [<character> <outfit> ...]
$alias <speaker-id> <sprite-id>
$alias_clear
```

Aliases for clearing are also accepted: `$aliases_clear`, `$clear_aliases`, and `$clear_alias`.

- `$characters` replaces the complete displayed roster. Characters before `$mirror` render on the normal side; `$mirror` makes every following character mirrored. It does not toggle back.
- Re-listing a displayed character preserves its current emotion; newly listed characters begin at `neutral` (with fallback behavior).
- `$change_emotion` changes an already displayed character.
- Every `$outfits` line replaces the entire outfit map; include all outfits that must remain active.
- `$alias` makes a speaker update a different sprite, useful for a combined or alternate asset. It does not rename dialogue text.
- Use `$characters` again whenever the cast composition changes. Do not assume speaking adds a sprite.

### Backgrounds, props, and box style

```text
$background <background-id>
$background_clear
$props <prop-id>
$props_clear
$dialogue_box <theme>
```

- `$clear_background` is an alias for `$background_clear`.
- Background IDs resolve to `resources/backgrounds/<id>.webp`.
- Each `$props` line appends one prop to the current prop list; `$props_clear` removes all.
- `$dialogue_box` selects a dialogue theme: `drawn` (classic rectangle) and `custom` (per-archetype
  image box) always exist, plus any named entry from `presentation.json`'s `dialogue_themes`
  (currently `cinematic`, `floating`, and `bare`). Unknown names are script errors. The style
  persists until the next `$dialogue_box`. A theme whose box image is unavailable falls back to
  `drawn`.

### Music and sound

```text
$music <cue>|none
$sound <path> [$loop] [$persistent]
$clear_sound
```

- A cue is any key of the game's `presentation.json` `music.tracks` (the example declares
  `happy`, `energetic`, `excited`, `sad`, `dark`); `none` silences music.
- `$music` is attached to the next dialogue-producing instruction, then the pending music change is cleared.
- `$sound` resolves under `/sounds/`.
- Without `$persistent`, the sound is consumed by the next parsed dialogue-producing instruction.
- With `$persistent`, it remains active across subsequent lines without restarting until another
  `$sound` or `$clear_sound`.
- `$clear_sound` stops the active persistent or looping sound when the next dialogue-producing
  instruction is entered.
- Audio filenames written directly on dialogue lines use the voice volume bus; `$sound` uses the
  SFX volume bus. Both are also affected by the master volume.
- Avoid setting a one-shot sound immediately before `$choices`: parsing consumes it while compiling the first option, not when the player chooses a branch.

## 7. Scenes, movies, minigames, custom screens, and name input

### Scene

```text
$scene <scene-id>
$scene <scene-id> <speaker> "<text>" [audio.wav|.mp3|.ogg|.flac]
```

The scene ID resolves to `resources/scenes/<scene-id>.webp`. With no speaker/text, the instruction still creates a playable visual line. If a speaker is supplied but text is omitted, the displayed text defaults to `...`.

For a wordless visual beat, prefer `$scene` alone (or `$scene` plus a short character/`mc_thoughts` caption). Do not invent a `nar` line just to describe what the scene already shows.

### Movie

```text
$movie <movie-id> [+ <movie-id> ...] [$limit <seconds>] [$no_loop] [<speaker> "<text>"]
```

Examples:

```text
$movie intro/arrival
$movie intro/arrival + intro/closeup $limit 8 $no_loop mc_thoughts "The car stopped."
$movie intro/arrival mc "We're here." $limit 5
```

- Movie IDs resolve to `resources/movies/<id>.webm`.
- `+` appends another movie clip.
- `$limit` must be a number greater than zero.
- `$no_loop` disables the default double-loop behavior.
- Modifiers may appear before or after speaker/text, but a consistent order improves readability.
- Prefer a real speaker (`mc`, `mc_thoughts`, a character) on movie lines when text is needed; bare `nar` is a last resort.

### Minigame

```text
$minigame traffic_runner
```

This creates its own playable instruction. Accepted minigame IDs are the ones
configured in `resources/game/manifest.json` (the example project ships
`traffic_runner`). Directives written after `$minigame` (`$set`, `$stats`, ...)
attach to it and run as the minigame starts; the scene resumes on the next line
when the minigame ends.

### Custom screen

```text
$screen journal
```

Hands the reader to a screen the game's own Rust code registered (the example
registers none, so it cannot use this). Like `$minigame`, directives written
after it run before the screen opens, and the scene continues on the following
line when the screen returns. Unregistered names are a script error.

### Name input over a scene

```text
$change_name <scene-id> <name-key> "<prompt>" [audio.wav|.mp3|.ogg|.flac]
```

Example:

```text
$change_name mc_family/graveyard_close mc "What is my name?"
```

This creates a scene line and requests a name change for the supplied key.

## 8. Choices: fixed block structure

`$choices N` consumes exactly `N` option groups. Blank lines and full-line comments are skipped while consuming a group.

Each group has:

1. An optional visibility condition line.
2. One choice dialogue line (the player-selected line).
3. One response dialogue line.
4. One consequence line, optionally ending in `$jump <label>`.

Template:

```text
$choices 2

$if var bold >= 1
mc speaking "Tell the truth."
mina surprised "I didn't expect that."
mina love +5 $jump honest_path

mc neutral "Change the subject."
mina pensive "Fine—for now."
none $jump evasive_path
```

A complete valid example:

```text
$choices 2

$if var bold >= 1
mc speaking "Tell the truth."
mina surprised "I didn't expect that."
mina love +5 mina lust +2 $jump honest_path

mc neutral "Change the subject."
mina pensive "Fine—for now."
none $jump evasive_path

$label honest_path
mina smiling "Honesty suits you."
$jump after_choice

$label evasive_path
mina annoyed "You're hiding something."

$label after_choice
mc_thoughts neutral "The conversation moves on."
```

Choice rules:

- The option and response must be dialogue-producing lines. Use normal dialogue, `$scene`, or `$movie`. Do not put state/reward directives in these two slots.
- A consequence is either exactly `none` or one or more `<character> <stat> [absolute|random] <signed-integer> [<min-multiplier> <max-multiplier> <curve>]` groups. With no mode, the stat inherits its `presentation.json` default. `absolute` forces the exact value. `random` forces a roll; its three optional numbers override the configured range and curve.
- Any stat declared in `presentation.json` `stats` may be used (the example declares `love`, `submissiveness`, `lust`, `energy`; ids are case-insensitive). Results are clamped to that stat's `min`/`max` (default `0..100`).
- An optional `$jump <label>` must be the final two tokens of the consequence line.
- A choice gate is `$if <condition>` with **no** `jump`. It hides that option while false.
- If every option is hidden, the runtime warns and shows all options, so always provide at least one ungated fallback.
- Picking an option shows its choice line and then its response line; the consequences apply the moment the option is picked, so the response and everything after it see them. The option jump runs after the response; without one, play continues after the whole `$choices` block.
- Directives immediately after the entire `$choices` block that attach to the previous instruction (such as `$set`, `$if`, or `$jump`) attach to the menu and are transferred to the selected response.
- Saves record the position as the nearest preceding `$label` plus a line offset (and, inside a choice, the option text), so they survive edits elsewhere in the script. Keep published option wording stable when practical, and place a unique `$label` immediately before important menus.

## 9. Labels, jumps, calls, variables, and conditions

### Attachment direction

This is the most important flow-control rule:

- `$label name` attaches to the **next dialogue-producing instruction**.
- `$jump`, `$call`, `$return`, `$if ... jump ...`, `$set`, and reward/world directives (`$stats`, `$items`, `$new_quest_item`, ...) attach to the **previous dialogue-producing instruction** and run when the reader leaves it. `$set` and rewards run before that line's jumps are evaluated, so a jump on the same line already sees them.
- **Exception — arrival directives:** directives written between a `$label` and the line it labels (and directives before the first line of the script) attach to that **following** line and run whenever the reader arrives there, whether by falling through or by a jump. This is how a jump target sets up its own state:

  ```text
  $label shop
  $set visited_shop true
  $stats money -20
  mina smiling "Welcome back."
  ```

- Multiple jumps are checked in source order; the first passing jump wins. Never place an unconditional jump before a conditional jump on the same line.
- Effects apply as the reader passes them, not at the end of the scene: later lines, conditions, and choice gates see the new values. The outcome reveal at the end of the scene summarizes everything that changed.
- **Back** (rolling back a line) undoes everything the reader passed since that line — variables, resources, items, stats, quests — so effects are never applied twice.

### Basic flow

```text
$label intro
mc neutral "Start."
$if money >= 100 jump rich
mc neutral "Not enough money."
$jump end

$label rich
mc smiling "You can afford it."

$label end
mc neutral "Done."
```

Labels are case-sensitive string matches. Use unique, descriptive, snake_case labels. A label at end-of-file has no line to attach to and cannot be reached.

### Calls and returns

```text
mc neutral "Before the greeting."
$call greeting
mc neutral "Back from the greeting."
$jump end

$label greeting
mina smiling "Hello."
$return

$label end
mc neutral "Done."
```

`$call` pushes the fall-through line and jumps to the label. `$return` resumes there. A return without a matching call warns and falls through.

### Script variables

```text
$set met_mina true
$set courage 3
$set courage +1
$set courage -2
```

- Variable names are normalized to lowercase.
- `true` and `false` assign `1` and `0`.
- A plain integer assigns; an explicitly signed integer adds.
- An unread variable defaults to `0`.
- A `$set` before the first dialogue line is initial setup applied once on a fresh start (it is an arrival directive of the first line). It is not replayed when resuming a save.

### Conditions

Jump form:

```text
$if <expression> jump <label>
```

Choice-gate form:

```text
$if <expression>
```

Subjects:

```text
<resource-id> <op> <integer>          # any resource declared in presentation.json, e.g. money
resource <resource-id> <op> <integer> # the same, spelled out
item <item-name> <op> <integer>
progress <character> <op> <integer>
stat <character> <stat-id> <op> <integer>   # any stat declared in presentation.json
var <variable-name> <op> <integer|true|false>
chance <op> <integer>                       # a roll in 0..100, jump conditions only
```

`chance` rolls are reproducible: they come from the player's script RNG, which Back restores and saves store, so reading past a line again takes the same branch (no re-rolling by going back). Choice gates cannot use `chance` (they are re-checked every frame); roll with `$if chance ... jump` before the menu and gate on a variable instead. Randomized `$stats` rewards follow the same rule.

Operators are `>=`, `<=`, `==`, `!=`, `>`, and `<`.

Clauses may be joined with lowercase `and` and `or`, but evaluation is strictly left-to-right with no precedence or parentheses. Thus `a and b or c` means `(a and b) or c`. Split complex logic into labels/variables when grouping might be ambiguous.

Item names in conditions are one token; use the exact inventory name and avoid attempting a quoted multiword item condition unless repository behavior has first been verified.

## 10. Includes

```text
$include <path>
```

- Includes are expanded in place before parsing.
- Resolution first tries a path relative to the including file, then `resources/dialogues/<path>`.
- Include cycles are errors.
- Maximum nesting is eight open files.
- Parser state flows into and out of included text exactly as if its lines were pasted at the include site.
- The target is the entire trimmed remainder of the line. Do not surround it with quotes; prefer paths without spaces.

## 11. World, time, and sequence outcome directives

These are mostly accumulated while parsing and applied by the game as sequence state or rewards. Copy identifiers from existing world/quest data.

```text
$time <period> [sticky]
$location <building> [location] [sticky]
$exit_lock
$exit_unlock
```

- `<period>` is `0` up to the game's `time_period_count - 1` (`0`–`3` in the example).
- `$time` changes the time snapshot for following lines and the final time outcome. By default,
  leaving the dialogue advances once more to the next period.
- `$time <period> sticky` suppresses that final `+1`, leaving the player at exactly the specified
  period when the dialogue ends.
- `$location` changes the building and optionally location snapshot for following lines.
- `sticky` records the location as the sequence's final destination. It is only recognized as the fourth token, after both building and location.
- Exit lock/unlock is a sequence outcome flag.

### Player and inventory rewards

```text
$stats <resource-id> [absolute|random] <integer> [<min-multiplier> <max-multiplier> <curve>] [<resource-id> ...]
$items "<item name>" <signed-integer> ["<item name>" <signed-integer> ...]
$get_numbers <character> [character ...]
$name_reveal <character> [character ...]
```

- `$stats` accepts any resource declared in `presentation.json` `resources` (the example declares `money` and `elixer`). With no mode, the reward inherits that resource's `random_by_default` setting. `absolute` forces the written value. `random` forces a roll; optionally follow the base value with minimum multiplier, maximum multiplier, and curve.
- Examples: `$stats money 100`, `$stats money random 100`, `$stats money random 100 0.75 1.35 2.0`, `$stats money absolute -100`.
- Signed resource values are supported. The applied result is clamped to the player's configured minimum/maximum, and the outcome reveal shows the effective change.
- Every `$stats` directive applies when the reader passes it; several directives add up.
- A scene that takes resources for certain before its first branch (a choice, a conditional jump, a `$call`) and the player cannot pay is not started: the player sees one line naming the shortfall instead. Put optional costs behind a choice or condition.
- `$items` accumulates inventory changes; quote multiword names. Negative quantities remove items without allowing inventory to fall below zero. Existing identical item names on reward lines are combined.
- `$get_numbers` accumulates phone-number unlocks for sequence completion.
- `$name_reveal` is copied onto the next dialogue-producing instruction, then cleared.

### Quest creation/progression

```text
$new_quest_item "<description>" $building <id> $location <id> $time <0..3> [$activator <id>] [$required_item "<item>" <amount> ...] [$requires <condition>]

$new_quest_full [$character <character>] [$quest_name "<name>"] $new_quest_item "<description>" $building <id> $location <id> $time <0..3> [$activator <id>] [$required_item "<item>" <amount> ...] [$requires <condition>]
```

- `$new_quest_item` appends an item to the current quest on sequence completion.
- `$new_quest_full` creates a quest containing one parsed quest item.
- `$requires` keeps that quest item dormant until its condition passes. It uses the same
  comparisons and `and`/`or` syntax as `$if`; for example,
  `$requires var rose_in_xes == true`. A dormant next item also hides its map marker and blocks
  later items in the same linear quest.
- Put `$requires` last. `chance` is not allowed because activation conditions are checked
  repeatedly; use persistent variables for random outcomes instead.
- When `$activator` exactly matches a configured character ID (case-insensitively), that character
  automatically appears at the quest step's building, location, and time with the `default` outfit.
  The appearance is derived from the active step and disappears when the step is completed.
- Non-character activators such as `auto`, gateways, props, and `sleep` do not create a character.
- Use the dollar-prefixed subkeys shown above. Some legacy scripts omit `$` on `activator`, but the parser ignores that spelling.
- Current parsing recognizes the fields listed above. Do not assume other legacy-looking subkeys are implemented merely because they occur in old content.

### Character activation/deactivation

```text
$character_activation <building> <location> <time> <character> [$id <presence-id>] [$times <time> ...] [$days <day> ...] [$outfit <outfit>] [$characters] [$dialogue <dialogue-id>] [$priority <number>] [$requires <condition>]
$activate_character <building> <location> <time> <character> ...
$disappear_character <character> [$building <building> $location <location> | $id <presence-id>]
```

- The two activation directive names are aliases.
- Presence records have stable IDs. If `$id` is omitted, the engine derives one from building,
  location, initial time, and character. Reusing an ID replaces that schedule deterministically.
- `$times` and `$days` consume numeric tokens until the next `$...` modifier. Times are `0..3`.
- `$dialogue` makes the presence's ambient Talk option use an explicit stable dialogue ID.
- `$requires` uses the same persistent condition syntax as `$if` and quest-step `$requires`.
- Multiple presence records may match one place; each character remains independently clickable.
- `$disappear_character <character>` suppresses that character globally. Supplying both
  `$building` and `$location` scopes the suppression to that exact place. `$id` removes only the
  dynamic presence with that stable ID.
- Presence changes are committed when the dialogue finishes.

### Character interaction topics and direct continuations

Clicking a character opens a topic menu. It can contain a matching quest, authored topics, a
pending continuation, the ambient `Talk` option, and `Leave`. Ambient `Talk` is included only
while that character has a matching active presence; a quest-only initiator cannot bypass a
presence `$requires` flag and enter location dialogue early. A quest is offered only when that
character is the quest step's activator; merely sharing a building/location/time does not hijack
the click.

```text
$set_next_interaction <character> <dialogue-id> $building <building> $location <location> [$id <stable-id>] [$label "Menu label"] [$priority <number>] [$once|$persistent] [$requires <condition>]

$interaction_offer <offer-id> <character> <dialogue-id> $label "Menu label" $building <building> $location <location> [$times <time> ...] [$days <day> ...] [$priority <number>] [$once|$persistent] [$requires <condition>]
```

- Both `$building` and `$location` are mandatory. A location name alone is never treated as
  globally unique. For example:

  ```text
  $set_next_interaction mina mina_after_argument $building mina_home $location living_room $once
  ```

- Dialogue IDs are stable resource IDs under
  `resources/dialogues/interactions/<dialogue-id>.txt`; do not include `.txt` in the directive.
- `$once` removes the continuation/topic when selected. `$persistent` keeps it available.
- Offers can be time- and day-specific without multiplying the location-dialogue directory tree.
- Higher-priority authored offers are shown first; equal priorities use stable offer-ID ordering.

Ambient dialogue first checks the building-aware path
`location_dialogue/<building>/<location>/<character>/`, then falls back to the legacy
`location_dialogue/<location>/<character>/` path and, finally, the oldest
`location_dialogue/<character>/` layout. Character progress is matched
case-insensitively and is only a fallback selector, not the interaction system's sole state.

### Gateways

```text
$disabled_gateway $building <id> $location <id> $gateway <id> [$time <0..3>] [$any_time true|false] [$message <single-token-message>] [$unlockable_by_item <single-token-item> <amount>]

$enable_gateway $building <id> $location <id> $gateway <id>
```

All three building/location/gateway fields are required for `$enable_gateway` to produce an outcome. The disabled-gateway parser has legacy quote handling; for generated content, keep `$message` and `$unlockable_by_item` values to one token or verify the exact runtime result before relying on multiword text.

### Phone message reward

```text
$receive_message <sender> "<message>" [image-path]
```

The optional token after message text is treated as an image path. `$response_option` blocks are not implemented by this parser even if old scripts contain them; do not generate them.

For branching phone conversations, reference a dedicated message script instead:

```text
$receive_message_script stella/morning_after_message
```

To start the thread with a message sent by MC, use:

```text
$send_message_script rose/ticket_confirmation
```

The referenced script begins with an `mc "..."` line and may then contain incoming replies,
choices, variables, and branches like any other message script.

This resolves to `resources/messages/stella/morning_after_message.txt`. The message-specific
grammar is documented in `resources/messages/README.md`; do not put its `$contact`, message lines,
or message-choice blocks directly in a scene dialogue file.

## 12. Asset path rules

Directives normally use IDs without file extensions:

| Script construct | Resolved resource |
|---|---|
| `$scene island/sunrise` | `resources/scenes/island/sunrise.webp` |
| `$movie intro/arrival` | `resources/movies/intro/arrival.webm` |
| `$background storage_room` | `resources/backgrounds/storage_room.webp` |
| `$props old_rowboat` | `resources/props/old_rowboat.webp` |
| `$sound school_bell.mp3` | `resources/sounds/school_bell.mp3` |
| character `mina`, outfit `default`, emotion `speaking` | `resources/characters/mina/default/speaking.webp` |

A character entry containing `/` is treated as a direct character image slug and resolves to `resources/characters/<slug>.webp`.

Never infer that an asset exists from prose. Search the filesystem first. The full linter treats missing assets as errors.

## 13. Recommended complete pattern

```text
// Establish state.
$time 2
$location office karina_office
$outfits karina default mc default
$characters karina $mirror mc
$music dark
$set asked_about_job false

$label opening
karina serious "You came, [mc]."
mc neutral "You said it was important."

$label job_menu
$choices 2

$if var asked_about_job == false
mc pensive "What exactly is the job?"
karina smiling "Now you're asking the right question."
karina love +2 $jump explain_job

mc neutral "I need time to think."
karina annoyed "Don't take too long."
none $jump ending

$label explain_job
karina serious "Listen carefully."
$set asked_about_job true
$call shared_warning
karina neutral "Take the evening to consider the details."
$jump ending

$label shared_warning
karina pensive "Nothing about this arrangement is simple."
$return

$label ending
mc_thoughts nervous "I leave with more questions than answers."
$new_quest_item "Decide about Karina's offer" $building office $location karina_office $time 2 $activator karina
```

## 14. Frequent generation mistakes

- Omitting the emotion token from a normal dialogue line.
- Forgetting quotes around prose containing numbers or audio-like filenames.
- Assuming a speaker automatically appears on stage.
- Treating `$mirror` as a one-character toggle instead of a marker affecting all following characters.
- Supplying fewer or more than three consumed lines per choice group.
- Putting a state directive where a choice or response dialogue line is required.
- Writing a choice consequence that is not `none` and not a complete reward group (character, stat, optional mode, value, and optional three random settings).
- Adding `jump` to a choice gate; choice gates contain only the condition.
- Putting `$jump` before the dialogue line it should leave. Jumps attach backward; labels attach forward.
- Putting a directive between a `$label` and its line when it should run on leaving the previous line: there it runs on arrival at the labelled line instead.
- Expecting conventional `and`-before-`or` precedence.
- Inventing a label target, duplicate label, directive, character, emotion, or asset.
- Using `$set flag +0` when assignment was intended; an explicit sign means addition.
- Placing `$label` at end-of-file.
- Publishing unstable choice text without a nearby label, which weakens save recovery after edits.
- Assuming legacy-looking sub-directives are supported without checking `src/script_ir.rs` and `src/dialogue/parser.rs`.
- Using a resource, stat, or music cue the game does not declare in `presentation.json`.
- Using `nar` to describe actions, handoffs, or room detail that should be dialogue, `mc_thoughts`, or a `$scene`.

## 15. Validation workflow

From the repository root, run:

```sh
cargo run -- --check-dialogue
cargo run -- --lint
cargo run -- --playthrough
```

- `--check-dialogue` parses every `.txt` script and checks duplicate/missing labels.
- `--lint` also checks referenced assets and warns about suspicious speakers/emotions.
- `--playthrough` walks all choice branches and runtime flow, catching loops and branch-only failures.

For a documentation-only or isolated edit, at minimum run `cargo test repository_dialogue_library_validates`. Do not declare a generated script complete while any validation error remains. Review warnings and fix those caused by the new script.

## 16. Final LLM checklist

Before returning a script, verify:

- Every playable line has valid syntax and every normal line has speaker + emotion.
- All prose is quoted and embedded quotes are escaped.
- All identifiers and asset paths exist.
- Stage roster and outfits are explicitly correct at each cast change.
- Each `$choices N` has exactly `N` complete groups and an ungated fallback.
- Consequences use known characters and stats the game declares.
- Every label is unique; every jump/call/choice jump resolves.
- Flow attachment direction is correct.
- Compound conditions have the intended left-to-right meaning.
- Published option text and nearby labels are stable enough for save recovery.
- Rewards and quest/world outcomes use parser-recognized fields.
- No lazy `nar` stage-direction lines; use `mc_thoughts`, spoken dialogue, or `$scene` instead.
- Check, lint, and playthrough pass.
