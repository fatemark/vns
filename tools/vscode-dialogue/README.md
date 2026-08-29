# Game Dialogue Script — VS Code extension

Syntax highlighting for the dialogue `.txt` scripting language under `resources/dialogues/`.

## Install

```sh
# from the repo root
ln -s "$(pwd)/tools/vscode-dialogue" ~/.vscode/extensions/game-dialogue-script
```

(or copy the folder there), then reload VS Code. Files matching
`**/resources/dialogues/**/*.txt` are highlighted automatically.

## Language quick reference

```
// comment
mc neutral "Dialogue text with [mc] placeholders"          // speaker emotion "text" [scale] [x] [y] [audio.wav]
$scene path/to/scene mc "Text over a full scene image"
$movie path/to/movie mc "Text" $limit 5.0 $no_loop $movie_audio effects/once.wav
$movie path/to/movie mc "Text" $movie_audio_loop effects/independent_loop.wav
$characters mc $mirror elanor                              // who is on screen
$location school sophia_classroom                         // changes the following lines' setting
$cutaway "Meanwhile, at Xes High..."                      // facade + narrator line; auto-advances
$ambience off                                              // silence automatic ambience until $ambience on
$ambience on                                               // resume ambience for the presented location/time
$set_ambience_sound ardulin/hall_council.wav               // manual looping sound, relative to resources/sounds/ambient
$set_ambience_default                                      // resume location/time ambience
$height sophia kneeling_height                             // character height × configured named factor
$height_reset sophia                                       // restore the character's normal configured height
$time 2                                                    // stage directions

// Flow control (attach to the line ABOVE them)
$label start
$jump start                                                // unconditional
$if money >= 100 and var met_elanor == 1 jump rich         // subjects: money elixer item progress stat var
$set met_elanor 1                                          // also: +N / -N / true / false
$call greeting                                             // subroutine; $return comes back here
$return

$include shared/intro.txt                                  // splice another script in place

// Choices: [gate] choice line, response line, consequences [+ $jump]
$choices 2

$if var bold >= 1
mc neutral "Only shown when bold"
elanor amused "Response"
none $jump brave_path

mc neutral "Always shown"
elanor neutral "Response"
elanor love +5

// Inline text tags (rendered by the game)
mc shy "A {color=#ff8800}warm{/color} word, a {shake}rumble{/shake}, a {wave}wobble{/wave}"
mc neutral "Dramatic{pause=0.8} pause and {speed=0.5}slow text{speed} (needs Text speed > 0)"
```

`$cutaway` uses the current building from the nearest preceding `$location` and looks for its
facade at `resources/locations/<building>/facade/` (`night.webp` at night, then
`default.webp`; `.png` is also supported). Ambience is configured centrally in
`resources/game/ambience.json`, with an optional building default and grouped location overrides;
sound paths are relative to `resources/sounds/`. Building defaults and location overrides can each
provide `time_overrides` for times `0` through `3`; `null` means silence at that time. During the
cutaway, the facade override is used, then the destination location's override or building default
takes over. Ambience cross-fades when the resolved sound changes. `$ambience off` and `$ambience on`
temporarily control automatic ambience inside a dialogue. World/location screens use ambience
without automatic background music; the tile map keeps the default music. A `$music <cue>` inside
dialogue explicitly starts music and lowers ambience under it; `$music none` keeps ambience but
explicitly silences music. The automatic state policy resumes when the dialogue ends.

`$set_ambience_sound <path>` manually selects a looping ambience file for subsequent dialogue
lines; the path is relative to `resources/sounds/ambient/`. `$set_ambience_default` removes the manual
selection and immediately resumes the normal building/location/time ambience. `$ambience off`
still silences either source until `$ambience on`.

On a `$movie` line, `$movie_audio <path>` starts a movie-owned sound once and
`$movie_audio_loop <path>` loops it independently from the video's own timeline. These paths are
relative to `resources/sounds/` (so write `ardulin/hall.wav`, not `sounds/ardulin/hall.wav`). The
track starts with the movie, stops when the movie scene stops, and overrides any embedded movie
audio. Use ambience commands only for location ambience that should persist beyond the movie.

Named height factors live in `resources/game/characters.json`. `$height <character> <factor>`
multiplies that character's configured height for every subsequent displayed-character layout;
`$height_reset <character>` restores a factor of `1.0`. The effective factor is preserved when
moving backward or forward through dialogue and is reconstructed when a save is resumed.

Validate every script from the repo root with:

```sh
cargo run --release -- --check         # parse + labels + assets + emotion typos
cargo run --release -- --playthrough   # walk every branch headlessly
```
