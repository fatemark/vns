use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use crate::minigame::{MiniGameDefinition, MiniGameDefinitions};

fn manifest_path() -> PathBuf {
    crate::paths::game_path("game/manifest.json")
}

static GAME_CONFIG: OnceLock<GameConfig> = OnceLock::new();

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GameManifest {
    pub schema_version: u32,
    pub ambience: String,
    pub characters: String,
    pub new_game: String,
    pub quests: Vec<String>,
    // Omit for a game without the in-game phone.
    #[serde(default)]
    pub phone: Option<String>,
    pub world_rules: String,
    pub presentation: String,
    pub tuning: String,
    #[serde(default)]
    pub minigames: Vec<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct GameConfig {
    pub schema_version: u32,
    pub ambience: AmbienceConfig,
    pub characters: CharactersConfig,
    pub new_game: NewGameConfig,
    pub quests: Vec<QuestDefinition>,
    pub phone: PhoneConfig,
    pub world_rules: WorldRulesConfig,
    pub presentation: PresentationConfig,
    pub tuning: TuningConfig,
    pub(crate) minigames: MiniGameDefinitions,
}

impl GameConfig {
    pub(crate) fn minigame(&self, id: &str) -> Option<&MiniGameDefinition> {
        self.minigames
            .iter()
            .find(|definition| definition.id.eq_ignore_ascii_case(id))
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AmbienceConfig {
    #[serde(default)]
    pub buildings: HashMap<String, BuildingAmbienceDefinition>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BuildingAmbienceDefinition {
    #[serde(default)]
    pub default: Option<String>,
    #[serde(default)]
    pub time_overrides: HashMap<u8, Option<String>>,
    #[serde(default)]
    pub overrides: Vec<LocationAmbienceOverride>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LocationAmbienceOverride {
    pub locations: Vec<String>,
    pub sound: String,
    #[serde(default)]
    pub time_overrides: HashMap<u8, Option<String>>,
}

impl AmbienceConfig {
    pub fn sound_for(&self, building: &str, location: &str, time: u8) -> Option<&str> {
        let building = self.buildings.get(&building.trim().to_ascii_lowercase())?;
        if let Some(location) = building.overrides.iter().find(|entry| {
            entry
                .locations
                .iter()
                .any(|candidate| candidate.eq_ignore_ascii_case(location.trim()))
        }) {
            return location
                .time_overrides
                .get(&time)
                .map(|sound| sound.as_deref())
                .unwrap_or(Some(location.sound.as_str()));
        }
        building
            .time_overrides
            .get(&time)
            .map(|sound| sound.as_deref())
            .unwrap_or(building.default.as_deref())
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CharactersConfig {
    // Speaker id of the player character (`[mc]` in text). `<player>_thoughts` lines show the
    // player's name in the thought style.
    #[serde(default = "default_player_speaker")]
    pub player: String,
    // Speaker id for narration: no name is shown.
    #[serde(default = "default_narrator_speaker")]
    pub narrator: String,
    pub default_height: f32,
    #[serde(default)]
    pub height_factors: HashMap<String, f32>,
    pub default_dialogue_box: String,
    pub emotion_fallback_groups: Vec<Vec<String>>,
    pub characters: Vec<CharacterDefinition>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CharacterDefinition {
    pub id: String,
    pub display_name: String,
    pub asset_slug: String,
    #[serde(default = "default_true")]
    pub tracked: bool,
    pub color: [f32; 4],
    #[serde(default)]
    pub height: Option<f32>,
    #[serde(default)]
    pub dialogue_box: Option<String>,
    #[serde(default)]
    pub aliases: Vec<String>,
    #[serde(default)]
    pub initially_known: bool,
    #[serde(default)]
    pub initially_contactable: bool,
    // Short profile blurb shown on the character's page in the phone contacts app.
    #[serde(default)]
    pub bio: Option<String>,
    #[serde(default)]
    pub stats: CharacterStatsDefinition,
}

// A character's starting stats. `progress`, `working` and `quality` are engine fields; every
// other key is the starting value of a stat declared in presentation.json `stats` (validated).
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct CharacterStatsDefinition {
    pub progress: i32,
    pub working: Option<String>,
    pub quality: Option<u8>,
    #[serde(flatten)]
    pub values: HashMap<String, i32>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NewGameConfig {
    // The tile map (maps/<map>.json) when world_rules.json `overworld_mode` is `tilemap`.
    #[serde(default)]
    pub map: Option<String>,
    pub building: String,
    pub location: String,
    pub dialogue: String,
    pub in_dialogue: bool,
    pub time: u8,
    pub day: u8,
    // Starting value per resource id. Values here win over presentation.json `initial`.
    #[serde(default)]
    pub resources: HashMap<String, i64>,
    // Older spellings of the starting/maximum amounts of the `money` and `elixer` resources.
    #[serde(default)]
    pub money: Option<i64>,
    #[serde(default)]
    pub elixer: Option<i64>,
    #[serde(default)]
    pub max_money: Option<i64>,
    #[serde(default)]
    pub max_elixer: Option<i64>,
    #[serde(default)]
    pub inventory: Vec<ItemDefinition>,
    #[serde(default)]
    pub known_characters: Vec<String>,
    #[serde(default)]
    pub names: HashMap<String, String>,
    #[serde(default)]
    pub words: HashMap<String, String>,
    #[serde(default)]
    pub script_variables: HashMap<String, i64>,
    #[serde(default)]
    pub enabled_game_modes: Vec<String>,
    // Changing one word can rewrite related ones (see `WordRule`).
    #[serde(default)]
    pub word_rules: Vec<WordRule>,
}

// When `word` is changed (by `$change_word`), its new value is compared with `values`
// (case-insensitively): on a match every entry of `then` is written into the words map,
// otherwise every entry of `otherwise`.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WordRule {
    pub word: String,
    #[serde(default)]
    pub values: Vec<String>,
    #[serde(default)]
    pub then: HashMap<String, String>,
    #[serde(default)]
    pub otherwise: HashMap<String, String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ItemDefinition {
    pub item: String,
    pub amount: i32,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct QuestDefinition {
    pub id: i32,
    pub owner: String,
    pub name: String,
    #[serde(default)]
    pub main_story_progress_required: i32,
    pub steps: Vec<QuestStepDefinition>,
    #[serde(default)]
    pub completion_message: Option<PhoneMessageDefinition>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct QuestStepDefinition {
    pub id: i32,
    pub name: String,
    pub building: String,
    pub location: String,
    pub time: u8,
    #[serde(default = "default_initiator")]
    pub initiator: String,
    #[serde(default)]
    pub cast: Vec<String>,
    #[serde(default)]
    pub position: Option<String>,
    #[serde(default)]
    pub required_items: Vec<ItemDefinition>,
    // Resources the player must hold for the step to start, by resource id.
    #[serde(default)]
    pub required_resources: HashMap<String, i64>,
    // Older spellings of `required_resources` for the money/elixer resources.
    #[serde(default)]
    pub required_money: Option<i64>,
    #[serde(default)]
    pub required_elixer: Option<i64>,
    #[serde(default)]
    pub dialogue: Option<String>,
}

fn default_player_speaker() -> String {
    "mc".to_string()
}

fn default_narrator_speaker() -> String {
    "nar".to_string()
}

fn default_initiator() -> String {
    "auto".to_string()
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PhoneConfig {
    // `false` removes the phone (and every phone asset requirement) from the game.
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default)]
    pub locked_apps: HashMap<String, String>,
    #[serde(default)]
    pub starting_wallpapers: Vec<String>,
    #[serde(default)]
    pub active_wallpaper: String,
    #[serde(default)]
    pub initial_messages: Vec<PhoneMessageDefinition>,
}

impl PhoneConfig {
    pub fn disabled() -> Self {
        Self {
            enabled: false,
            locked_apps: HashMap::new(),
            starting_wallpapers: Vec::new(),
            active_wallpaper: String::new(),
            initial_messages: Vec::new(),
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PhoneMessageDefinition {
    pub contact: String,
    #[serde(default)]
    pub sent_by_player: bool,
    pub text: String,
    #[serde(default)]
    pub image: Option<String>,
    #[serde(default)]
    pub responses: Vec<PhoneResponseDefinition>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PhoneResponseDefinition {
    pub text: String,
    #[serde(default)]
    pub reply: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WorldRulesConfig {
    pub dev_preview_character: String,
    pub dev_preview_outfit: String,
    // `location`, `tilemap`, `pin_map`, or a kind the game registers (see overworld.rs).
    pub overworld_mode: String,
    // Free-form settings for the overworld kind (for example the pin map's pins).
    #[serde(default)]
    pub overworld_settings: serde_json::Value,
    pub world_building: String,
    pub world_location: String,
    pub default_entry_location: String,
    pub facade_exit: SpecialExitDefinition,
    #[serde(default)]
    pub disabled_gateways: Vec<DisabledGatewayDefinition>,
    #[serde(default)]
    pub special_exits: Vec<SpecialExitDefinition>,
    #[serde(default)]
    pub day_background_buildings: Vec<String>,
    #[serde(default)]
    pub building_closures: Vec<BuildingClosureDefinition>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DisabledGatewayDefinition {
    pub building: String,
    pub location: String,
    #[serde(default)]
    pub time: Option<u8>,
    pub gateway: String,
    #[serde(default = "default_true")]
    pub any_time_disabled: bool,
    pub message: String,
    #[serde(default)]
    pub unlockable_by_item: Option<ItemDefinition>,
}

fn default_true() -> bool {
    true
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SpecialExitDefinition {
    pub building: String,
    pub location: String,
    pub exit_building: String,
    pub exit_location: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BuildingClosureDefinition {
    pub building: String,
    pub times: Vec<u8>,
    pub message: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PresentationConfig {
    pub logical_width: f32,
    pub logical_height: f32,
    pub fonts: HashMap<String, String>,
    pub stats_font: String,
    // The font every engine font name a game does not register stands in for (see
    // ENGINE_FONTS); `stats_font` when absent.
    #[serde(default)]
    pub fallback_font: Option<String>,
    pub homepage: HomepagePresentation,
    // Startup splash sequence; absent or empty means the game boots straight to the home page.
    #[serde(default)]
    pub splash: SplashPresentation,
    pub music: MusicPresentation,
    #[serde(default)]
    pub ambience: AmbiencePresentation,
    #[serde(default)]
    pub cutaway: CutawayPresentation,
    pub resources: Vec<ResourcePresentation>,
    // The resource the phone's bank app shows and keeps a ledger for. Defaults to `money` when
    // such a resource is declared.
    #[serde(default)]
    pub bank_resource: Option<String>,
    #[serde(default = "default_reward_rarity_tiers")]
    pub rarity_tiers: Vec<RewardRarityTier>,
    #[serde(default)]
    pub inventory_items: Vec<InventoryItemPresentation>,
    pub top_right_ui: Vec<String>,
    pub time_period_icons: Vec<String>,
    pub phone_apps: Vec<String>,
    pub phonebook_grid: [usize; 2],
    pub stats: Vec<StatPresentation>,
    pub save_grid: [usize; 2],
    pub assets: UiAssets,
    pub dialogue_toolbar: Vec<ActionLabel>,
    pub dialogue_boxes: HashMap<String, String>,
    // Named looks for the dialogue box, selected per scene with `$dialogue_box <name>`.
    // "drawn" and "custom" always exist as built-ins; entries here add to or override them.
    #[serde(default)]
    pub dialogue_themes: HashMap<String, DialogueThemeConfig>,
    // Tile-map development actions (buy/travel/build/sell); only the tile map uses them.
    #[serde(default)]
    pub development_actions: Vec<DevelopmentActionPresentation>,
    pub editor_defaults: EditorDefaults,
    pub world_menu: WorldMenuPresentation,
    #[serde(default)]
    pub ui_theme: UiThemePresentation,
    // Overrides for the engine's own UI text, by key (see ui_text.rs for every key and its
    // English default). This is also how a game is translated.
    #[serde(default)]
    pub text: HashMap<String, String>,
    pub window: WindowPresentation,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct InventoryItemPresentation {
    pub id: String,
    pub name: String,
    pub description: String,
    pub icon: String,
}

// Every visual layer of the home page is optional: omit `background` for a flat
// `background_color` fill (or the videos, when configured), omit `button` for the drawn glass
// look, omit `overlay`/`title`/videos entirely. Only the button list itself is mandatory, and it
// must contain a `continue` action so a new game can always be started.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HomepagePresentation {
    #[serde(default)]
    pub background: Option<String>,
    #[serde(default = "default_home_background_color")]
    pub background_color: [f32; 4],
    #[serde(default)]
    pub overlay: Option<String>,
    // Legacy field: old configs shipped a `button` image that stopped being drawn when the
    // glass buttons landed. It stays accepted so those configs keep parsing — and keep their
    // glass look — but it is never rendered. `button_image` below is the field that actually
    // switches buttons to image rendering.
    #[serde(default)]
    pub button: Option<String>,
    #[serde(default)]
    pub button_image: Option<String>,
    #[serde(default)]
    pub title: Option<HomepageTitle>,
    #[serde(default)]
    pub videos_path: Option<String>,
    #[serde(default)]
    pub videos_count: usize,
    pub buttons: Vec<HomepageButtonPresentation>,
    pub button_layout: [f32; 5],
    #[serde(default = "default_home_corner_radius")]
    pub corner_radius: f32,
    #[serde(default = "default_home_button_font")]
    pub button_font: String,
    #[serde(default = "default_home_button_text_size")]
    pub button_text_size: f32,
    #[serde(default = "default_home_button_text_color")]
    pub button_text_color: [f32; 4],
    #[serde(default)]
    pub button_tint_top: Option<[f32; 4]>,
    #[serde(default)]
    pub button_tint_bottom: Option<[f32; 4]>,
    #[serde(default)]
    pub button_hover_tint_top: Option<[f32; 4]>,
    #[serde(default)]
    pub button_hover_tint_bottom: Option<[f32; 4]>,
    #[serde(default)]
    pub button_border_color: Option<[f32; 4]>,
    #[serde(default)]
    pub button_hover_border_color: Option<[f32; 4]>,
    #[serde(default)]
    pub button_blur: Option<f32>,
}

// A drawn title line, positioned in the same logical space as `button_layout`
// (`position` is the text's center point).
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HomepageTitle {
    pub text: String,
    #[serde(default = "default_home_button_font")]
    pub font: String,
    pub position: [f32; 2],
    pub size: f32,
    #[serde(default = "default_home_title_color")]
    pub color: [f32; 4],
    #[serde(default = "default_true")]
    pub shadow: bool,
}

fn default_home_background_color() -> [f32; 4] {
    [0.07, 0.09, 0.12, 1.0]
}
fn default_home_corner_radius() -> f32 {
    34.0
}
fn default_home_button_font() -> String {
    "HostGroteskBoldExtra".to_string()
}
fn default_home_button_text_size() -> f32 {
    92.0
}
fn default_home_button_text_color() -> [f32; 4] {
    [1.0, 1.0, 1.0, 1.0]
}
fn default_home_title_color() -> [f32; 4] {
    [1.0, 1.0, 1.0, 1.0]
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HomepageButtonPresentation {
    pub id: String,
    pub label: String,
    pub action: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct SplashPresentation {
    pub screens: Vec<SplashScreenConfig>,
}

// Externally tagged in JSON: `{"image": {...}}` / `{"movie": {...}}`.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum SplashScreenConfig {
    Image {
        path: String,
        // Total time on screen, including both fades.
        duration_seconds: f32,
        #[serde(default)]
        fade_in_seconds: f32,
        #[serde(default)]
        fade_out_seconds: f32,
        #[serde(default = "default_true")]
        skippable: bool,
    },
    Movie {
        path: String,
        // Loop for this many seconds in total (fades included); omit to play through once.
        #[serde(default)]
        loop_seconds: Option<f32>,
        #[serde(default)]
        fade_in_seconds: f32,
        #[serde(default)]
        fade_out_seconds: f32,
        #[serde(default = "default_true")]
        skippable: bool,
    },
}

impl SplashScreenConfig {
    pub fn path(&self) -> &str {
        match self {
            SplashScreenConfig::Image { path, .. } | SplashScreenConfig::Movie { path, .. } => path,
        }
    }

    pub fn skippable(&self) -> bool {
        match self {
            SplashScreenConfig::Image { skippable, .. }
            | SplashScreenConfig::Movie { skippable, .. } => *skippable,
        }
    }

    pub fn fade_in_seconds(&self) -> f32 {
        match self {
            SplashScreenConfig::Image {
                fade_in_seconds, ..
            }
            | SplashScreenConfig::Movie {
                fade_in_seconds, ..
            } => *fade_in_seconds,
        }
    }

    pub fn fade_out_seconds(&self) -> f32 {
        match self {
            SplashScreenConfig::Image {
                fade_out_seconds, ..
            }
            | SplashScreenConfig::Movie {
                fade_out_seconds, ..
            } => *fade_out_seconds,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ActionLabel {
    pub id: String,
    pub label: String,
}

// ---------------------------------------------------------------------------
// Dialogue themes: everything about how a dialogue line is dressed — the box (or absence of
// one) behind the text, the treatment of the speaker name, and the text relief style. Ratios
// are relative to the 16:9 dialogue viewport unless noted; colors are 0..1 RGBA like every
// other presentation color.

fn default_one() -> f32 {
    1.0
}
fn default_rect_color() -> [f32; 4] {
    [0.0, 0.0, 0.0, 175.0 / 255.0]
}
fn default_border_height_ratio() -> f32 {
    0.005
}
fn default_border_color() -> [f32; 4] {
    [1.0, 1.0, 1.0, 200.0 / 255.0]
}
fn default_scrim_color() -> [f32; 4] {
    [0.0, 0.0, 0.0, 0.9]
}
fn default_scrim_height_ratio() -> f32 {
    0.36
}
fn default_scrim_curve() -> f32 {
    1.6
}
fn default_plate_color() -> [f32; 4] {
    [0.06, 0.07, 0.11, 0.92]
}
fn default_plate_text_color() -> [f32; 4] {
    [1.0, 1.0, 1.0, 1.0]
}
fn default_plate_corner_radius_ratio() -> f32 {
    0.35
}
fn default_plate_padding_x_ratio() -> f32 {
    0.012
}
fn default_plate_padding_y_ratio() -> f32 {
    0.006
}
fn default_underline_color() -> [f32; 4] {
    [1.0, 1.0, 1.0, 0.9]
}
fn default_underline_thickness_ratio() -> f32 {
    0.08
}
fn default_underline_gap_ratio() -> f32 {
    0.12
}
fn default_shadow_offset_ratio() -> f32 {
    0.06
}
fn default_shadow_alpha() -> f32 {
    0.8
}

#[derive(Clone, Debug, Serialize, Deserialize, Default)]
#[serde(deny_unknown_fields, default)]
pub struct DialogueThemeConfig {
    pub background: DialogueThemeBackground,
    pub name_style: DialogueNameStyle,
    pub text_style: DialogueTextStyle,
    // Shipped layout for this theme. While tuning, developer_config.json `theme_layouts`
    // takes precedence (that is where the in-game editor writes).
    pub layout: Option<crate::settings::DialogueLayoutConfig>,
}

// Externally tagged in JSON: `{"rect": {...}}`, or just `"none"` for variants without options.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum DialogueThemeBackground {
    // Bare text over the scene.
    None,
    Rect {
        #[serde(default = "default_rect_color")]
        color: [f32; 4],
        // Corner radius relative to the box height; 0 keeps square corners.
        #[serde(default)]
        corner_radius_ratio: f32,
        // Horizontal inset from each viewport edge, as a fraction of viewport width.
        #[serde(default)]
        inset_x_ratio: f32,
        // Lifts the whole dialogue area (box and text) off the bottom edge.
        #[serde(default)]
        bottom_margin_ratio: f32,
        // Span the entire window including letterbox bars, like the classic drawn style.
        #[serde(default)]
        full_window: bool,
        #[serde(default)]
        top_border: Option<DialogueRectBorder>,
    },
    Image {
        // Explicit image path; omit to use the per-archetype `dialogue_boxes` map.
        #[serde(default)]
        path: Option<String>,
        #[serde(default = "default_one")]
        alpha: f32,
        #[serde(default)]
        x_offset_ratio: f32,
        #[serde(default)]
        y_offset_ratio: f32,
        #[serde(default = "default_one")]
        width_ratio: f32,
        #[serde(default = "default_one")]
        height_ratio: f32,
    },
    // A soft vertical gradient rising from the bottom edge — the classic "no box" readability
    // treatment. Its height is independent of the text area so the fade can start higher.
    // `curve` shapes the alpha ramp (alpha = t^curve from top to bottom): 1 is linear, higher
    // keeps the top feathered while turning solid sooner where the text sits.
    Scrim {
        #[serde(default = "default_scrim_color")]
        color: [f32; 4],
        #[serde(default = "default_scrim_height_ratio")]
        height_ratio: f32,
        #[serde(default = "default_scrim_curve")]
        curve: f32,
    },
}

impl Default for DialogueThemeBackground {
    fn default() -> Self {
        DialogueThemeBackground::Rect {
            color: default_rect_color(),
            corner_radius_ratio: 0.0,
            inset_x_ratio: 0.0,
            bottom_margin_ratio: 0.0,
            full_window: false,
            top_border: None,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DialogueRectBorder {
    #[serde(default = "default_border_height_ratio")]
    pub height_ratio: f32,
    #[serde(default = "default_border_color")]
    pub color: [f32; 4],
}

#[derive(Clone, Debug, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum DialogueNameStyle {
    // The classic 8-direction black stroke around the character-colored name.
    #[default]
    Stroked,
    // Character-colored name with no stroke.
    Plain,
    // No speaker name at all; text keeps its usual position.
    Hidden,
    // A rounded box behind the name. With `use_character_color` the box takes the character's
    // color (at this `color`'s alpha) and the text uses `text_color`.
    Plate {
        #[serde(default = "default_true")]
        use_character_color: bool,
        #[serde(default = "default_plate_color")]
        color: [f32; 4],
        #[serde(default = "default_plate_text_color")]
        text_color: [f32; 4],
        // Relative to the plate height; 0.5 gives fully pill-shaped ends.
        #[serde(default = "default_plate_corner_radius_ratio")]
        corner_radius_ratio: f32,
        #[serde(default = "default_plate_padding_x_ratio")]
        padding_x_ratio: f32,
        #[serde(default = "default_plate_padding_y_ratio")]
        padding_y_ratio: f32,
    },
    // Stroked name with a line underneath. Thickness and gap are relative to the name font
    // size; `extend_ratio` widens the line past the text on both sides (viewport-width ratio).
    Underline {
        #[serde(default = "default_true")]
        use_character_color: bool,
        #[serde(default = "default_underline_color")]
        color: [f32; 4],
        #[serde(default = "default_underline_thickness_ratio")]
        thickness_ratio: f32,
        #[serde(default = "default_underline_gap_ratio")]
        gap_ratio: f32,
        #[serde(default)]
        extend_ratio: f32,
    },
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, Default, PartialEq)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum DialogueTextStyle {
    // The classic 8-direction black stroke.
    #[default]
    Stroked,
    Plain,
    // Single soft drop shadow; reads better than a stroke over bright footage when there is
    // no box behind the text. Offset is relative to the text font size.
    Shadow {
        #[serde(default = "default_shadow_offset_ratio")]
        offset_ratio: f32,
        #[serde(default = "default_shadow_alpha")]
        alpha: f32,
    },
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DevelopmentActionPresentation {
    pub id: String,
    pub label_prefix: String,
    // Short button caption in the tile menu; falls back to the trimmed label_prefix when empty.
    #[serde(default)]
    pub label: String,
    pub icon: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UiAssets {
    pub pinned_tile: String,
    pub phone_quick_save: String,
    pub phone_frame: String,
    pub phone_money: String,
    pub phone_home_button: String,
    pub phone_forward_button: String,
    pub phone_back_button: String,
    pub tile_sale: String,
    pub tile_quest: String,
    pub stat_icon_template: String,
    pub phone_app_icon_template: String,
    pub phone_contact_icon_template: String,
    pub phone_small_icon_template: String,
    pub phone_background_template: String,
    pub top_right_icon_template: String,
    // Outcome-reveal icon for items without an inventory_items entry.
    #[serde(default = "default_outcome_item_icon")]
    pub outcome_item_icon: String,
}

fn default_outcome_item_icon() -> String {
    "/ui/topright_icons/bag.png".to_string()
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EditorDefaults {
    pub character_position: [f32; 4],
    pub gateway_position: [f32; 4],
    pub phone_position: [f32; 4],
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WorldMenuPresentation {
    pub menu_height: f32,
    pub exit_button_width: f32,
    pub exit_button_height: f32,
    #[serde(default)]
    pub gateway_labels: GatewayLabelPresentation,
    #[serde(default)]
    pub navigation: WorldNavigationPresentation,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HudPresentationStyle {
    #[default]
    Bars,
    CompactChips,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MinimizedPhoneStyle {
    #[default]
    Peek,
    Button,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct UiThemePresentation {
    pub hud_style: HudPresentationStyle,
    pub minimized_phone_style: MinimizedPhoneStyle,
    pub minimized_phone_label: Option<String>,
    pub panel_color: [f32; 4],
    pub panel_border_color: [f32; 4],
    pub card_color: [f32; 4],
    pub card_hover_color: [f32; 4],
    pub card_border_color: [f32; 4],
    pub card_hover_border_color: [f32; 4],
    pub accent_color: [f32; 4],
    pub danger_color: [f32; 4],
    pub danger_border_color: [f32; 4],
    pub text_primary: [f32; 4],
    pub text_secondary: [f32; 4],
}

impl Default for UiThemePresentation {
    fn default() -> Self {
        Self {
            hud_style: HudPresentationStyle::Bars,
            minimized_phone_style: MinimizedPhoneStyle::Peek,
            minimized_phone_label: None,
            panel_color: [0.06, 0.08, 0.13, 0.96],
            panel_border_color: [0.88, 0.74, 0.44, 0.68],
            card_color: [0.10, 0.13, 0.21, 0.94],
            card_hover_color: [0.17, 0.22, 0.33, 0.98],
            card_border_color: [0.84, 0.74, 0.50, 0.34],
            card_hover_border_color: [0.98, 0.84, 0.46, 0.92],
            accent_color: [0.96, 0.82, 0.46, 1.0],
            danger_color: [0.58, 0.15, 0.17, 0.96],
            danger_border_color: [0.95, 0.48, 0.48, 0.82],
            text_primary: [0.98, 0.96, 0.91, 1.0],
            text_secondary: [0.76, 0.74, 0.70, 1.0],
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WorldNavigationMode {
    #[default]
    Gateways,
    Bar,
    Drawer,
    PreviewDrawer,
    PreviewCards,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WorldNavigationDockStyle {
    #[default]
    Tray,
    FloatingPills,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WorldNavigationTitlePosition {
    #[default]
    TopCenter,
    TopLeft,
    InDock,
    Hidden,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WorldNavigationDrawerAnchor {
    #[default]
    BottomRight,
    BottomCenter,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct WorldNavigationPresentation {
    pub mode: WorldNavigationMode,
    pub dock_style: WorldNavigationDockStyle,
    pub title_position: WorldNavigationTitlePosition,
    pub drawer_anchor: WorldNavigationDrawerAnchor,
    pub collapsible: bool,
    pub show_location_title: bool,
    pub show_time_badge: bool,
    pub show_icons: bool,
    pub show_character_initials: bool,
    pub avoid_phone: bool,
    pub location_names: HashMap<String, String>,
    pub drawer_label: String,
    pub drawer_header_title: String,
    pub card_width_ratio: f32,
    pub card_columns: usize,
    pub card_corner_radius: f32,
    pub overworld_exit_label: Option<String>,
    pub back_prefix: String,
    pub deduplicate_exit_gateway: bool,
    pub show_quest_badges: bool,
    pub show_character_badges: bool,
    pub propagate_badges: bool,
    pub font: Option<String>,
    pub font_size_ratio: f32,
    pub title_font_size_ratio: f32,
    pub max_width_ratio: f32,
    pub bottom_margin_ratio: f32,
    pub dock_padding_x: f32,
    pub dock_padding_y: f32,
    pub pill_padding_x: f32,
    pub pill_padding_y: f32,
    pub pill_gap_x: f32,
    pub pill_gap_y: f32,
    pub dock_corner_radius: f32,
    pub pill_corner_radius: f32,
    pub dock_color: [f32; 4],
    pub dock_border_color: [f32; 4],
    pub dock_border_width: f32,
    pub pill_color: [f32; 4],
    pub pill_hover_color: [f32; 4],
    pub pill_border_color: [f32; 4],
    pub pill_hover_border_color: [f32; 4],
    pub pill_border_width: f32,
    pub exit_pill_color: [f32; 4],
    pub exit_pill_hover_color: [f32; 4],
    pub exit_border_color: [f32; 4],
    pub sleep_pill_color: [f32; 4],
    pub sleep_pill_hover_color: [f32; 4],
    pub sleep_border_color: [f32; 4],
    pub text_color: [f32; 4],
    pub title_color: [f32; 4],
    pub quest_badge_color: [f32; 4],
    pub gloss: f32,
    pub glass_blur: f32,
    pub pill_glass_blur: f32,
    pub glass_refraction: f32,
    pub glass_saturation: f32,
}

impl Default for WorldNavigationPresentation {
    fn default() -> Self {
        Self {
            mode: WorldNavigationMode::Gateways,
            dock_style: WorldNavigationDockStyle::Tray,
            title_position: WorldNavigationTitlePosition::TopCenter,
            drawer_anchor: WorldNavigationDrawerAnchor::BottomRight,
            collapsible: true,
            show_location_title: true,
            show_time_badge: true,
            show_icons: true,
            show_character_initials: true,
            avoid_phone: true,
            location_names: HashMap::new(),
            drawer_label: "Locations".to_string(),
            drawer_header_title: "Choose Destination".to_string(),
            card_width_ratio: 0.132,
            card_columns: 4,
            card_corner_radius: 14.0,
            overworld_exit_label: None,
            back_prefix: "Back: ".to_string(),
            deduplicate_exit_gateway: true,
            show_quest_badges: true,
            show_character_badges: true,
            propagate_badges: true,
            font: None,
            font_size_ratio: 0.0185,
            title_font_size_ratio: 0.0180,
            max_width_ratio: 0.84,
            bottom_margin_ratio: 0.022,
            dock_padding_x: 10.0,
            dock_padding_y: 8.0,
            pill_padding_x: 15.0,
            pill_padding_y: 8.5,
            pill_gap_x: 8.0,
            pill_gap_y: 7.0,
            dock_corner_radius: 26.0,
            pill_corner_radius: 999.0,
            dock_color: [0.04, 0.07, 0.14, 0.62],
            dock_border_color: [0.96, 0.86, 0.64, 0.34],
            dock_border_width: 1.2,
            pill_color: [0.07, 0.11, 0.21, 0.72],
            pill_hover_color: [0.26, 0.20, 0.11, 0.84],
            pill_border_color: [0.86, 0.90, 1.00, 0.24],
            pill_hover_border_color: [1.00, 0.86, 0.48, 0.92],
            pill_border_width: 1.1,
            exit_pill_color: [0.06, 0.21, 0.34, 0.76],
            exit_pill_hover_color: [0.11, 0.34, 0.52, 0.88],
            exit_border_color: [0.54, 0.84, 1.00, 0.56],
            sleep_pill_color: [0.17, 0.11, 0.31, 0.78],
            sleep_pill_hover_color: [0.28, 0.18, 0.48, 0.88],
            sleep_border_color: [0.84, 0.70, 1.00, 0.56],
            text_color: [0.99, 0.97, 0.93, 1.0],
            title_color: [0.97, 0.84, 0.54, 1.0],
            quest_badge_color: [1.00, 0.78, 0.20, 1.0],
            gloss: 0.045,
            glass_blur: 16.0,
            pill_glass_blur: 7.5,
            glass_refraction: 9.0,
            glass_saturation: 1.22,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GatewayLabelAnchor {
    #[default]
    AboveGateway,
    BottomRight,
    BottomCenter,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct GatewayLabelPresentation {
    pub enabled: bool,
    pub overworld_only: bool,
    pub humanize_fallback: bool,
    pub anchor: GatewayLabelAnchor,
    pub font: Option<String>,
    pub font_size_ratio: f32,
    pub text_color: [f32; 4],
    pub background_color: [f32; 4],
    pub border_color: [f32; 4],
    pub border_width: f32,
    pub corner_radius: f32,
    pub padding_x: f32,
    pub padding_y: f32,
}

impl Default for GatewayLabelPresentation {
    fn default() -> Self {
        Self {
            enabled: true,
            overworld_only: false,
            humanize_fallback: true,
            anchor: GatewayLabelAnchor::AboveGateway,
            font: None,
            font_size_ratio: 0.030,
            text_color: [0.98, 0.96, 0.90, 1.0],
            background_color: [0.05, 0.07, 0.12, 0.88],
            border_color: [0.92, 0.78, 0.48, 0.65],
            border_width: 2.0,
            corner_radius: 10.0,
            padding_x: 16.0,
            padding_y: 8.0,
        }
    }
}


#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WindowPresentation {
    pub id: String,
    pub author: String,
    pub title: String,
    pub icon: String,
    pub width: f32,
    pub height: f32,
    pub min_width: f32,
    pub min_height: f32,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MusicPresentation {
    pub default: String,
    pub tracks: HashMap<String, String>,
    #[serde(default)]
    pub movie: MovieMusicPresentation,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct MovieMusicPresentation {
    pub fullscreen_volume: f32,
    pub inline_volume: f32,
    pub homepage_volume: f32,
    pub fade_out_seconds: f32,
    pub fade_in_seconds: f32,
}

impl Default for MovieMusicPresentation {
    fn default() -> Self {
        Self {
            fullscreen_volume: 0.0,
            inline_volume: 0.38,
            homepage_volume: 1.0,
            fade_out_seconds: 0.4,
            fade_in_seconds: 0.7,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct AmbiencePresentation {
    pub volume: f32,
    pub fade_seconds: f32,
    pub fade_music_when_present: bool,
    pub music_fade_seconds: f32,
    pub volume_under_dialogue_music: f32,
}

impl Default for AmbiencePresentation {
    fn default() -> Self {
        Self {
            volume: 0.65,
            fade_seconds: 0.7,
            fade_music_when_present: true,
            music_fade_seconds: 0.7,
            volume_under_dialogue_music: 0.35,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct CutawayPresentation {
    pub hold_seconds: f32,
    pub fade_out_seconds: f32,
    pub fade_in_seconds: f32,
    pub facade_zoom: f32,
    pub overlay_alpha: f32,
}

impl Default for CutawayPresentation {
    fn default() -> Self {
        Self {
            hold_seconds: 1.4,
            fade_out_seconds: 0.35,
            fade_in_seconds: 0.55,
            facade_zoom: 1.03,
            overlay_alpha: 0.3,
        }
    }
}

// A player resource (money, energy, keys, ...). Any number of them can be declared; scripts,
// quests, minigames and map developments refer to them by id.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ResourcePresentation {
    pub id: String,
    pub icon: String,
    pub primary_color: [f32; 4],
    pub secondary_color: [f32; 4],
    // Display name; defaults to the id with its first letter capitalized.
    #[serde(default)]
    pub name: Option<String>,
    // Text drawn before the amount in the HUD and bank app (e.g. "$").
    #[serde(default)]
    pub symbol: String,
    // Starting amount (new_game.json `resources` can override it).
    #[serde(default)]
    pub initial: Option<i64>,
    #[serde(default)]
    pub min: Option<i64>,
    #[serde(default)]
    pub max: Option<i64>,
    // Show this resource as a bar in the top-left HUD.
    #[serde(default = "default_true")]
    pub hud: bool,
    #[serde(default)]
    pub random_by_default: bool,
    #[serde(default = "default_reward_random_range")]
    pub random_range: [f64; 2],
    #[serde(default = "default_reward_chance_curve")]
    pub chance_curve: f64,
}

// A per-character stat (affection, trust, ...). Choice consequences, `$if stat` conditions and
// minigames refer to them by id.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StatPresentation {
    pub id: String,
    pub color: [f32; 4],
    #[serde(default)]
    pub name: Option<String>,
    // Starting value for characters that do not set one in characters.json.
    #[serde(default)]
    pub default: Option<i32>,
    #[serde(default = "default_stat_min")]
    pub min: i32,
    #[serde(default = "default_stat_max")]
    pub max: i32,
    #[serde(default)]
    pub random_by_default: bool,
    #[serde(default = "default_reward_random_range")]
    pub random_range: [f64; 2],
    #[serde(default = "default_reward_chance_curve")]
    pub chance_curve: f64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RewardRarityTier {
    pub id: String,
    pub minimum_roll: f64,
    pub color: [f32; 4],
}

fn default_stat_min() -> i32 {
    0
}

fn default_stat_max() -> i32 {
    100
}

fn default_reward_random_range() -> [f64; 2] {
    [0.8, 1.2]
}

fn default_reward_chance_curve() -> f64 {
    1.0
}

fn default_reward_rarity_tiers() -> Vec<RewardRarityTier> {
    vec![RewardRarityTier {
        id: "common".to_string(),
        minimum_roll: 0.0,
        color: [0.78, 0.78, 0.82, 1.0],
    }]
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TuningConfig {
    pub night_time: u8,
    pub time_period_count: u8,
    // Weekdays before `day` wraps around; `$days` schedules use 0..days_per_week.
    #[serde(default = "default_days_per_week")]
    pub days_per_week: u8,
    // Art variant per time period: location backgrounds load `<variant>.webp`, gateways load
    // `<variant>_gateways/`, character outfits `<outfit>_<variant>.webp` and tiles
    // `<tile>_<variant>.png`, each falling back to the `default` art. Omitted, periods before
    // `night_time` use `default` and the rest use `night`.
    #[serde(default)]
    pub time_period_art: Vec<String>,
    // Shown wherever the UI names a time period (quest log, ...). Defaults to Morning, Midday,
    // Afternoon, Night (ui_text `time_period_<n>`).
    #[serde(default)]
    pub time_period_names: Vec<String>,
    pub world_move_speed: f32,
    pub sleep_earliest_time: u8,
    pub sleep_too_early_message: String,
    pub exit_locked_message: String,
    pub auto_delay_min: f32,
    pub auto_delay_max: f32,
    // Extra auto-advance wait per visible character, so long lines stay up long enough to read.
    #[serde(default = "default_auto_advance_seconds_per_character")]
    pub auto_advance_seconds_per_character: f32,
    pub text_speed_max: f32,
    #[serde(default)]
    pub character_blend: CharacterBlendTuning,
}

// World-state character/background compositing (character_blend.wgsl + contact shadows).
// Strengths operate in linear color space, so keep them small; 0 disables a component.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CharacterBlendTuning {
    // How strongly sprite shadows/midtones take on the scene's ambient color.
    pub tint_strength: f32,
    // How strongly sprite brightness adapts toward the scene's brightness.
    pub exposure_strength: f32,
    // Contact shadow opacity under each character's feet; 0 disables the shadow.
    pub shadow_alpha: f32,
    // Contact shadow width as a fraction of the sprite's drawn width.
    pub shadow_width: f32,
}

impl Default for CharacterBlendTuning {
    fn default() -> Self {
        Self {
            tint_strength: 0.35,
            exposure_strength: 0.35,
            shadow_alpha: 0.28,
            shadow_width: 0.62,
        }
    }
}

fn default_days_per_week() -> u8 {
    7
}

fn default_auto_advance_seconds_per_character() -> f32 {
    0.02
}

/// Font names the engine's own screens (menus, phone, HUD, dialogue defaults) draw with. A game
/// may register any of them under `presentation.fonts` to restyle those screens; every one it
/// leaves out is registered as an alias of the fallback font, so a missing name can never fail
/// a draw.
pub(crate) const ENGINE_FONTS: &[&str] = &[
    "HostGroteskBold",
    "HostGroteskBoldExtra",
    "HostGroteskBoldLight",
    "HostGroteskBoldRegular",
    "HostGroteskLightItalic",
    "MeowScript",
    "acme-regular",
];

impl PresentationConfig {
    pub fn fallback_font(&self) -> &str {
        self.fallback_font.as_deref().unwrap_or(&self.stats_font)
    }

    /// `(name, font file)` for every font name in `wanted` the game did not register, each
    /// pointing at the fallback font's file.
    pub fn font_aliases<'a>(
        &self,
        wanted: impl IntoIterator<Item = &'a str>,
    ) -> Vec<(String, String)> {
        let Some(fallback_path) = self.fonts.get(self.fallback_font()) else {
            return Vec::new();
        };
        let mut aliases: Vec<(String, String)> = Vec::new();
        for name in wanted {
            if !self.fonts.contains_key(name) && !aliases.iter().any(|(known, _)| known == name) {
                aliases.push((name.to_string(), fallback_path.clone()));
            }
        }
        aliases
    }
}

pub fn initialize() -> Result<&'static GameConfig, String> {
    if let Some(config) = GAME_CONFIG.get() {
        return Ok(config);
    }
    let config = load_config(&manifest_path())?;
    let _ = GAME_CONFIG.set(config);
    Ok(GAME_CONFIG.get().expect("game config was just initialized"))
}

pub fn get() -> &'static GameConfig {
    GAME_CONFIG.get_or_init(|| {
        load_config(&manifest_path())
            .unwrap_or_else(|error| panic!("game configuration failed:\n{}", error))
    })
}

pub const DIALOGUE_THEME_DRAWN: u16 = 0;
pub const DIALOGUE_THEME_CUSTOM: u16 = 1;

static DIALOGUE_THEMES: OnceLock<Vec<(String, DialogueThemeConfig)>> = OnceLock::new();

// The ordered theme registry scripts resolve `$dialogue_box` names against. Indices 0 and 1
// are always "drawn" and "custom"; the rest follow in name order. The two built-ins fold in
// developer_config.json values.
pub fn dialogue_themes() -> &'static [(String, DialogueThemeConfig)] {
    DIALOGUE_THEMES
        .get_or_init(|| {
            let configured = &get().presentation.dialogue_themes;
            let developer = crate::settings::developer_config();
            let mut themes = vec![
                (
                    "drawn".to_string(),
                    configured
                        .get("drawn")
                        .cloned()
                        .unwrap_or_else(|| builtin_drawn_theme(&developer)),
                ),
                (
                    "custom".to_string(),
                    configured
                        .get("custom")
                        .cloned()
                        .unwrap_or_else(|| builtin_custom_theme(&developer)),
                ),
            ];
            let mut named: Vec<_> = configured
                .iter()
                .filter(|(name, _)| name.as_str() != "drawn" && name.as_str() != "custom")
                .collect();
            named.sort_by(|a, b| a.0.cmp(b.0));
            themes.extend(named.into_iter().map(|(name, theme)| (name.clone(), theme.clone())));
            themes
        })
        .as_slice()
}

pub fn dialogue_theme_index(name: &str) -> Option<u16> {
    dialogue_themes()
        .iter()
        .position(|(theme_name, _)| theme_name == name)
        .map(|index| index as u16)
}

// Out-of-range indices resolve to "drawn" so a stale index can never panic the renderer.
pub fn dialogue_theme(index: u16) -> &'static (String, DialogueThemeConfig) {
    let themes = dialogue_themes();
    themes
        .get(index as usize)
        .unwrap_or(&themes[DIALOGUE_THEME_DRAWN as usize])
}

// The classic full-width rectangle, numbers taken from the developer config so existing
// tuning in developer_config.json keeps applying verbatim.
fn builtin_drawn_theme(developer: &crate::settings::DeveloperConfig) -> DialogueThemeConfig {
    let drawn = &developer.drawn_dialogue;
    DialogueThemeConfig {
        background: DialogueThemeBackground::Rect {
            color: [0.0, 0.0, 0.0, drawn.drawn_background_alpha as f32 / 255.0],
            corner_radius_ratio: 0.0,
            inset_x_ratio: 0.0,
            bottom_margin_ratio: 0.0,
            full_window: true,
            top_border: Some(DialogueRectBorder {
                height_ratio: drawn.drawn_top_border_height_ratio,
                color: [1.0, 1.0, 1.0, drawn.drawn_border_alpha as f32 / 255.0],
            }),
        },
        ..Default::default()
    }
}

// The classic per-archetype image box, likewise driven by developer config numbers.
fn builtin_custom_theme(developer: &crate::settings::DeveloperConfig) -> DialogueThemeConfig {
    let custom = &developer.custom_dialogue;
    DialogueThemeConfig {
        background: DialogueThemeBackground::Image {
            path: None,
            alpha: custom.dialogue_box_alpha,
            x_offset_ratio: custom.image_x_offset_ratio,
            y_offset_ratio: custom.image_y_offset_ratio,
            width_ratio: custom.image_width_ratio,
            height_ratio: custom.image_height_ratio,
        },
        ..Default::default()
    }
}

pub fn ambience_sound(building: &str, location: &str, time: u8) -> Option<&'static str> {
    get().ambience.sound_for(building, location, time)
}

pub fn find_resource(id: &str) -> Option<&'static ResourcePresentation> {
    get()
        .presentation
        .resources
        .iter()
        .find(|resource| resource.id.eq_ignore_ascii_case(id))
}

pub fn is_resource(id: &str) -> bool {
    find_resource(id).is_some()
}

/// Human-readable name of a resource or stat id: its configured `name`, else the id with
/// underscores as spaces and the first letter capitalized.
pub fn display_name(id: &str) -> String {
    if let Some(name) = find_resource(id).and_then(|resource| resource.name.clone()) {
        return name;
    }
    if let Some(name) = stat(id).and_then(|stat| stat.name.clone()) {
        return name;
    }
    let mut characters = id.replace('_', " ").chars().collect::<Vec<_>>();
    if let Some(first) = characters.first_mut() {
        first.make_ascii_uppercase();
    }
    characters.into_iter().collect()
}

// The legacy `money`/`elixer` spellings in new_game.json, for the two resources that had them.
fn legacy_resource_field(id: &str, initial: bool) -> Option<i64> {
    let seed = &get().new_game;
    match (id, initial) {
        ("money", true) => seed.money,
        ("elixer", true) => seed.elixer,
        ("money", false) => seed.max_money,
        ("elixer", false) => seed.max_elixer,
        _ => None,
    }
}

/// (minimum, maximum) a resource is clamped to. Undeclared ids are unbounded above zero.
pub fn resource_limits(id: &str) -> (i64, i64) {
    let resource = find_resource(id);
    let min = resource.and_then(|resource| resource.min).unwrap_or(0);
    let max = resource
        .and_then(|resource| resource.max)
        .or_else(|| legacy_resource_field(&id.to_ascii_lowercase(), false))
        .unwrap_or(i64::MAX);
    (min, max)
}

pub fn resource_initial(id: &str) -> i64 {
    let id = id.to_ascii_lowercase();
    let value = get()
        .new_game
        .resources
        .iter()
        .find(|(key, _)| key.eq_ignore_ascii_case(&id))
        .map(|(_, value)| *value)
        .or_else(|| legacy_resource_field(&id, true))
        .or_else(|| find_resource(&id).and_then(|resource| resource.initial))
        .unwrap_or(0);
    let (min, max) = resource_limits(&id);
    value.clamp(min, max.max(min))
}

/// Maximum amounts of the two resources that format-10 saves stored inline.
pub fn legacy_resource_limits() -> (i64, i64) {
    (resource_limits("money").1, resource_limits("elixer").1)
}

/// The resource shown by the phone's bank app (and recorded in its ledger).
pub fn bank_resource() -> Option<&'static str> {
    let presentation = &get().presentation;
    match &presentation.bank_resource {
        Some(id) => Some(id.as_str()),
        None => find_resource("money").map(|resource| resource.id.as_str()),
    }
}

pub fn is_bank_resource(id: &str) -> bool {
    bank_resource().is_some_and(|bank| bank.eq_ignore_ascii_case(id))
}

pub fn stat(id: &str) -> Option<&'static StatPresentation> {
    get()
        .presentation
        .stats
        .iter()
        .find(|stat| stat.id.eq_ignore_ascii_case(id))
}

pub fn is_stat(id: &str) -> bool {
    stat(id).is_some()
}

/// (minimum, maximum) a character stat is clamped to.
pub fn stat_limits(id: &str) -> (i32, i32) {
    stat(id).map_or((0, 100), |stat| (stat.min, stat.max.max(stat.min)))
}

/// Starting value of a stat for a character whose definition does not set one. Configs written
/// before stats were configurable relied on `energy` starting at 60.
pub fn stat_default(id: &str) -> i32 {
    stat(id)
        .and_then(|stat| stat.default)
        .unwrap_or(if id.eq_ignore_ascii_case("energy") { 60 } else { 0 })
}

/// The configured character an id, alias, asset slug or display name refers to.
pub fn character(who: &str) -> Option<&'static CharacterDefinition> {
    let who = who.trim();
    get().characters.characters.iter().find(|character| {
        character.id.eq_ignore_ascii_case(who)
            || character.display_name.eq_ignore_ascii_case(who)
            || character.asset_slug.eq_ignore_ascii_case(who)
            || character
                .aliases
                .iter()
                .any(|alias| alias.eq_ignore_ascii_case(who))
    })
}

/// Canonical (lowercase) id of the character `who` refers to.
pub fn character_id(who: &str) -> Option<String> {
    character(who).map(|character| character.id.to_ascii_lowercase())
}

pub fn reward_rarity(roll: f64) -> &'static RewardRarityTier {
    get()
        .presentation
        .rarity_tiers
        .iter()
        .filter(|tier| roll >= tier.minimum_roll)
        .max_by(|left, right| left.minimum_roll.total_cmp(&right.minimum_roll))
        .unwrap_or_else(|| {
            get()
                .presentation
                .rarity_tiers
                .first()
                .expect("validated rarity tiers are not empty")
        })
}

/// The player character's speaker id (default `mc`).
pub fn player_speaker() -> &'static str {
    &get().characters.player
}

/// The speaker id of the player's inner voice (default `mc_thoughts`).
pub fn is_player_thought(speaker: &str) -> bool {
    speaker
        .strip_suffix("_thoughts")
        .is_some_and(|base| base.eq_ignore_ascii_case(player_speaker()))
}

/// Narration: the configured narrator id (default `nar`).
pub fn is_narrator(speaker: &str) -> bool {
    speaker.eq_ignore_ascii_case(&get().characters.narrator)
}

pub fn phone_enabled() -> bool {
    get().phone.enabled
}

pub fn time_period_count() -> u8 {
    get().tuning.time_period_count
}

pub fn is_valid_time(time: u8) -> bool {
    time < time_period_count()
}

/// The art variant used during a time period ("default", "night", ...).
pub fn time_period_art(time: u8) -> &'static str {
    let tuning = &get().tuning;
    if let Some(art) = tuning.time_period_art.get(time as usize) {
        return art.as_str();
    }
    if time < tuning.night_time {
        "default"
    } else {
        "night"
    }
}

pub fn time_period_name(time: u8) -> String {
    if let Some(name) = get().tuning.time_period_names.get(time as usize) {
        return name.clone();
    }
    let key = format!("time_period_{}", time);
    if crate::ui_text::is_known_key(&key) {
        crate::ui_text::get(&key)
    } else {
        crate::ui_text::format("time_period_other", &[("n", &(time as u32 + 1).to_string())])
    }
}

/// The art variant a building shows at `time`. Buildings listed in the player's
/// `day_background_overrides` (seeded from world_rules.json `day_background_buildings`) always
/// use the default art.
pub fn art_variant(time: u8, building: &str, day_overrides: &[String]) -> &'static str {
    if day_overrides
        .iter()
        .any(|overridden| overridden.eq_ignore_ascii_case(building))
    {
        "default"
    } else {
        time_period_art(time)
    }
}

// `/<dir>/<file>` when that file exists, otherwise `None`.
fn existing_runtime_file(runtime: String) -> Option<String> {
    crate::paths::game_path(&runtime).is_file().then_some(runtime)
}

/// A location's background for an art variant: `<variant>.webp`, falling back to the default
/// art when the location has no picture for that variant.
pub fn location_background(building: &str, location: &str, variant: &str) -> String {
    let dir = format!(
        "/locations/{}/{}",
        building.to_lowercase(),
        location.to_lowercase()
    );
    existing_runtime_file(format!("{}/{}.webp", dir, variant))
        .unwrap_or_else(|| format!("{}/default.webp", dir))
}

/// A world sprite for an outfit and art variant: `<outfit>_<variant>.webp`, falling back to the
/// outfit's default sprite.
pub fn outfit_sprite(character: &str, outfit: &str, variant: &str) -> String {
    let base = format!(
        "/characters/{}/{}",
        character.to_lowercase(),
        outfit.to_lowercase()
    );
    if variant != "default" {
        if let Some(path) = existing_runtime_file(format!("{}_{}.webp", base, variant)) {
            return path;
        }
    }
    format!("{}.webp", base)
}

pub fn asset(template: &str, id: &str) -> String {
    template.replace("{id}", id)
}

/// True when `building` is the overworld and the overworld is a screen of its own (tile map,
/// pin map, ...) rather than an ordinary location.
pub fn is_overworld_screen(building: &str) -> bool {
    let rules = &get().world_rules;
    rules.overworld_mode != crate::overworld::LOCATION_MODE && building == rules.world_building
}

pub fn development_action(id: &str) -> &'static DevelopmentActionPresentation {
    get()
        .presentation
        .development_actions
        .iter()
        .find(|action| action.id == id)
        .unwrap_or_else(|| panic!("validated development action '{}' is missing", id))
}

pub fn quest_dialogue(owner: &str, quest_id: i32, step_id: i32) -> String {
    get()
        .quests
        .iter()
        .find(|quest| quest.owner.eq_ignore_ascii_case(owner) && quest.id == quest_id)
        .and_then(|quest| quest.steps.iter().find(|step| step.id == step_id))
        .and_then(|step| step.dialogue.as_deref())
        .map(quest_step_script_path)
        .unwrap_or_else(|| {
            crate::paths::game_path_string(format!(
                "dialogues/quest/{}/{}/{}.txt",
                owner, quest_id, step_id
            ))
        })
}

// A quest step's explicit `dialogue` path is relative to the game root like every other path
// in the configuration (a legacy `resources/` prefix is accepted); absolute paths stay as given.
fn quest_step_script_path(path: &str) -> String {
    if Path::new(path).is_absolute() {
        path.to_string()
    } else {
        crate::paths::game_path_string(path)
    }
}

fn read_json<T: for<'de> Deserialize<'de>>(path: &Path) -> Result<T, String> {
    let bytes = std::fs::read(path).map_err(|e| format!("{}: {}", path.display(), e))?;
    serde_json::from_slice(&bytes).map_err(|e| format!("{}: {}", path.display(), e))
}

fn resolve(manifest_dir: &Path, value: &str) -> PathBuf {
    let path = Path::new(value);
    if path.is_absolute() {
        path.to_path_buf()
    } else {
        manifest_dir.join(path)
    }
}

// Reads every file the manifest names and validates the result. Validation also checks the
// maps, location folders, dialogue files and assets the configuration points at, so it runs on
// every start: there is no compiled cache that could hide a broken game.
fn load_config(manifest_path: &Path) -> Result<GameConfig, String> {
    let manifest: GameManifest = read_json(manifest_path)?;
    if manifest.schema_version != 1 {
        return Err(format!(
            "{}: unsupported schema_version {}",
            manifest_path.display(),
            manifest.schema_version
        ));
    }
    let dir = manifest_path.parent().unwrap_or(Path::new("."));
    let ambience = read_json(&resolve(dir, &manifest.ambience))?;
    let characters = read_json(&resolve(dir, &manifest.characters))?;
    let new_game = read_json(&resolve(dir, &manifest.new_game))?;
    let phone = match &manifest.phone {
        Some(path) => read_json(&resolve(dir, path))?,
        None => PhoneConfig::disabled(),
    };
    let world_rules = read_json(&resolve(dir, &manifest.world_rules))?;
    let presentation = read_json(&resolve(dir, &manifest.presentation))?;
    let tuning = read_json(&resolve(dir, &manifest.tuning))?;
    let mut quests = Vec::new();
    for path in &manifest.quests {
        quests.extend(read_json::<Vec<QuestDefinition>>(&resolve(dir, path))?);
    }
    let mut minigames = Vec::new();
    for path in &manifest.minigames {
        minigames.push(read_json::<MiniGameDefinition>(&resolve(dir, path))?);
    }
    let config = GameConfig {
        schema_version: manifest.schema_version,
        ambience,
        characters,
        new_game,
        quests,
        phone,
        world_rules,
        presentation,
        tuning,
        minigames: MiniGameDefinitions::new(minigames),
    };
    validate(&config)?;
    Ok(config)
}

fn validate_reward_randomization(
    label: &str,
    range: [f64; 2],
    curve: f64,
    errors: &mut Vec<String>,
) {
    if !range[0].is_finite() || !range[1].is_finite() || range[0] < 0.0 || range[1] < range[0] {
        errors.push(format!(
            "presentation.json: {} random_range must contain non-negative ascending multipliers",
            label
        ));
    }
    if !curve.is_finite() || curve <= 0.0 {
        errors.push(format!(
            "presentation.json: {} chance_curve must be greater than zero",
            label
        ));
    }
}

fn validate_color(color: [f32; 4], label: &str, errors: &mut Vec<String>) {
    if color
        .iter()
        .any(|component| !component.is_finite() || !(0.0..=1.0).contains(component))
    {
        errors.push(format!(
            "{} color components must be between 0 and 1",
            label
        ));
    }
}

fn validate(config: &GameConfig) -> Result<(), String> {
    let mut errors = Vec::new();
    validate_ambience_config(
        &config.ambience,
        config.tuning.time_period_count,
        &mut errors,
    );
    let resource_ids = validate_resources_and_stats(config, &mut errors);
    let character_ids = validate_characters(config, &mut errors);
    validate_world(config, &resource_ids, &character_ids, &mut errors);
    validate_rewards_and_inventory(config, &mut errors);
    validate_fonts_and_themes(config, &mut errors);
    validate_homepage_and_splash(config, &mut errors);
    validate_ui_assets_and_actions(config, &mut errors);
    validate_audio(config, &mut errors);
    validate_layout_and_tuning(config, &mut errors);
    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors.join("\n"))
    }
}

// Declared resources (money, energy, ...) and character stats, and every reference to them
// outside the world/quest files. Returns the resource ids for the quest checks.
fn validate_resources_and_stats(config: &GameConfig, errors: &mut Vec<String>) -> HashSet<String> {
    let mut resource_ids: HashSet<String> = HashSet::new();
    for resource in &config.presentation.resources {
        if !is_simple_id(&resource.id.to_ascii_lowercase()) {
            errors.push(format!(
                "presentation.json: resource id '{}' must use letters, numbers and underscores",
                resource.id
            ));
        }
        if !resource_ids.insert(resource.id.to_ascii_lowercase()) {
            errors.push(format!(
                "presentation.json: duplicate resource '{}'",
                resource.id
            ));
        }
        validate_asset(&resource.icon, "presentation.json", errors);
        validate_color(
            resource.primary_color,
            &format!("presentation.json: resource '{}' primary", resource.id),
            errors,
        );
        validate_color(
            resource.secondary_color,
            &format!("presentation.json: resource '{}' secondary", resource.id),
            errors,
        );
        validate_reward_randomization(
            &format!("resource '{}'", resource.id),
            resource.random_range,
            resource.chance_curve,
            errors,
        );
        if let (Some(min), Some(max)) = (resource.min, resource.max) {
            if min > max {
                errors.push(format!(
                    "presentation.json: resource '{}' min is greater than max",
                    resource.id
                ));
            }
        }
    }
    for id in config.new_game.resources.keys() {
        if !resource_ids.contains(&id.to_ascii_lowercase()) {
            errors.push(format!(
                "new_game.json: resources sets undeclared resource '{}'",
                id
            ));
        }
    }
    if let Some(bank) = &config.presentation.bank_resource {
        if !resource_ids.contains(&bank.to_ascii_lowercase()) {
            errors.push(format!(
                "presentation.json: bank_resource '{}' is not a declared resource",
                bank
            ));
        }
    }
    let mut stat_ids: HashSet<String> = HashSet::new();
    for stat in &config.presentation.stats {
        // Matched case-insensitively everywhere (`Love` and `love` are the same stat).
        if !is_simple_id(&stat.id.to_ascii_lowercase()) {
            errors.push(format!(
                "presentation.json: stat id '{}' must use letters, numbers and underscores",
                stat.id
            ));
        }
        if !stat_ids.insert(stat.id.to_ascii_lowercase()) {
            errors.push(format!("presentation.json: duplicate stat '{}'", stat.id));
        }
        if stat.min > stat.max {
            errors.push(format!(
                "presentation.json: stat '{}' min is greater than max",
                stat.id
            ));
        }
        if stat
            .default
            .is_some_and(|value| value < stat.min || value > stat.max)
        {
            errors.push(format!(
                "presentation.json: stat '{}' default is outside min..max",
                stat.id
            ));
        }
        validate_color(
            stat.color,
            &format!("presentation.json: stat '{}'", stat.id),
            errors,
        );
        validate_reward_randomization(
            &format!("stat '{}'", stat.id),
            stat.random_range,
            stat.chance_curve,
            errors,
        );
        validate_asset(
            &asset(
                &config.presentation.assets.stat_icon_template,
                &stat.id.to_lowercase(),
            ),
            "presentation.json",
            errors,
        );
    }
    for character in &config.characters.characters {
        for stat in character.stats.values.keys() {
            if !stat_ids.contains(&stat.to_ascii_lowercase()) {
                errors.push(format!(
                    "characters.json: character '{}' sets undeclared stat '{}' (declare it in presentation.json stats)",
                    character.id, stat
                ));
            }
        }
    }
    resource_ids
}

// characters.json and new_game.json naming rules; returns the character ids.
fn validate_characters(config: &GameConfig, errors: &mut Vec<String>) -> HashSet<String> {
    for rule in &config.new_game.word_rules {
        if !config.new_game.words.contains_key(&rule.word) {
            errors.push(format!(
                "new_game.json: word rule for '{}' needs that word declared in words",
                rule.word
            ));
        }
        for key in rule.then.keys().chain(rule.otherwise.keys()) {
            if !config.new_game.words.contains_key(key) {
                errors.push(format!(
                    "new_game.json: word rule for '{}' sets undeclared word '{}'",
                    rule.word, key
                ));
            }
        }
    }

    crate::minigame::validate_definitions(
        config.minigames.as_slice(),
        &config.new_game.script_variables,
        errors,
    );
    for (name, factor) in &config.characters.height_factors {
        if name.trim().is_empty()
            || name.trim() != name
            || name.to_ascii_lowercase() != *name
            || !name.chars().all(|character| {
                character.is_ascii_lowercase() || character.is_ascii_digit() || character == '_'
            })
        {
            errors.push(format!(
                "characters.json: height factor '{}' must use lowercase letters, numbers, and underscores",
                name
            ));
        }
        if !factor.is_finite() || *factor <= 0.0 {
            errors.push(format!(
                "characters.json: height factor '{}' must be greater than zero",
                name
            ));
        }
    }
    let mut ids = HashSet::new();
    for (index, character) in config.characters.characters.iter().enumerate() {
        if character.id.trim().is_empty() {
            errors.push(format!(
                "characters.json: characters[{}].id is empty",
                index
            ));
        }
        if !ids.insert(character.id.to_lowercase()) {
            errors.push(format!(
                "characters.json: duplicate character id '{}'",
                character.id
            ));
        }
        if character
            .color
            .iter()
            .any(|v| !v.is_finite() || *v < 0.0 || *v > 255.0)
        {
            errors.push(format!(
                "characters.json: character '{}': color components must be 0..=255",
                character.id
            ));
        }
        if character
            .height
            .is_some_and(|height| !height.is_finite() || height <= 0.0)
        {
            errors.push(format!(
                "characters.json: character '{}': height must be positive",
                character.id
            ));
        }
    }
    ids
}

// Time periods, locations, the overworld, phone apps, quests and gateways.
fn validate_world(
    config: &GameConfig,
    resource_ids: &HashSet<String>,
    ids: &HashSet<String>,
    errors: &mut Vec<String>,
) {
    let periods = config.tuning.time_period_count;
    if config.new_game.time >= periods {
        errors.push(format!(
            "new_game.json: time must be 0..{} (tuning.json time_period_count)",
            periods
        ));
    }
    if config.tuning.days_per_week == 0 {
        errors.push("tuning.json: days_per_week must be at least 1".into());
    } else if config.new_game.day >= config.tuning.days_per_week {
        errors.push(format!(
            "new_game.json: day must be 0..{} (tuning.json days_per_week)",
            config.tuning.days_per_week
        ));
    }
    if !config.tuning.time_period_art.is_empty()
        && config.tuning.time_period_art.len() != periods as usize
    {
        errors.push(
            "tuning.json: time_period_art must list one art variant per time period".into(),
        );
    }
    for art in &config.tuning.time_period_art {
        if !is_simple_id(art) {
            errors.push(format!(
                "tuning.json: time_period_art '{}' must use lowercase letters, numbers and underscores",
                art
            ));
        }
    }
    let start_dir = crate::paths::game_path("locations")
        .join(&config.new_game.building)
        .join(&config.new_game.location);
    if !start_dir.is_dir() {
        errors.push(format!(
            "new_game.json: starting location does not exist: {}",
            start_dir.display()
        ));
    }
    if config.world_rules.overworld_mode == crate::overworld::LOCATION_MODE {
        let overworld_dir = crate::paths::game_path("locations")
            .join(&config.world_rules.world_building)
            .join(&config.world_rules.world_location);
        if !overworld_dir.is_dir() {
            errors.push(format!(
                "world_rules.json: location-mode overworld does not exist: {}",
                overworld_dir.display()
            ));
        }
    }
    crate::overworld::validate(config, errors);
    for id in &config.new_game.known_characters {
        if !ids.contains(&id.to_lowercase()) {
            errors.push(format!("new_game.json: unknown known_character '{}'", id));
        }
    }
    let supported_modes: HashSet<&str> = config
        .minigames
        .iter()
        .map(|definition| definition.id.as_str())
        .collect();
    for mode in &config.new_game.enabled_game_modes {
        if !supported_modes.contains(mode.as_str()) {
            errors.push(format!("new_game.json: unavailable game mode '{}'", mode));
        }
    }
    for app in config
        .presentation
        .phone_apps
        .iter()
        .chain(config.phone.locked_apps.keys())
    {
        if crate::phone::PhoneApp::from_config_id(app).is_none() {
            errors.push(format!(
                "phone/presentation config: app id '{}' must use lowercase letters, numbers and underscores",
                app
            ));
        }
    }
    if config.phone.enabled
        && !config
            .phone
            .starting_wallpapers
            .contains(&config.phone.active_wallpaper)
    {
        errors.push("phone.json: active_wallpaper is not in starting_wallpapers".into());
    }
    for message in &config.phone.initial_messages {
        if !ids.contains(&message.contact.to_lowercase()) {
            errors.push(format!(
                "phone.json: message references unknown character '{}'",
                message.contact
            ));
        }
    }
    let mut quest_ids = HashSet::new();
    for quest in &config.quests {
        if !quest_ids.insert((quest.owner.to_lowercase(), quest.id)) {
            errors.push(format!(
                "quests: duplicate quest {}/{}",
                quest.owner, quest.id
            ));
        }
        if quest.owner != "main" && !ids.contains(&quest.owner.to_lowercase()) {
            errors.push(format!(
                "quests: quest {}/{} has unknown owner",
                quest.owner, quest.id
            ));
        }
        if let Some(message) = &quest.completion_message {
            if !ids.contains(&message.contact.to_lowercase()) {
                errors.push(format!(
                    "quests: quest {}/{} completion message has unknown contact '{}'",
                    quest.owner, quest.id, message.contact
                ));
            }
        }
        let mut step_ids = HashSet::new();
        for step in &quest.steps {
            if !step_ids.insert(step.id) {
                errors.push(format!(
                    "quests: quest {}/{} has duplicate step {}",
                    quest.owner, quest.id, step.id
                ));
            }
            if step.time >= periods {
                errors.push(format!(
                    "quests: quest {}/{} step {} time must be 0..{}",
                    quest.owner, quest.id, step.id, periods
                ));
            }
            for resource in step.required_resources.keys() {
                if !resource_ids.contains(&resource.to_ascii_lowercase()) {
                    errors.push(format!(
                        "quests: quest {}/{} step {} requires unknown resource '{}'",
                        quest.owner, quest.id, step.id, resource
                    ));
                }
            }
            if step.required_items.iter().any(|item| item.amount <= 0) {
                errors.push(format!(
                    "quests: quest {}/{} step {} item amounts must be positive",
                    quest.owner, quest.id, step.id
                ));
            }
            let location = crate::paths::game_path("locations")
                .join(&step.building)
                .join(&step.location);
            if !location.is_dir() {
                errors.push(format!(
                    "quests: quest {}/{} step {} location does not exist: {}",
                    quest.owner,
                    quest.id,
                    step.id,
                    location.display()
                ));
            }
            let dialogue = step
                .dialogue
                .as_deref()
                .map(quest_step_script_path)
                .unwrap_or_else(|| {
                    crate::paths::game_path_string(format!(
                        "dialogues/quest/{}/{}/{}.txt",
                        quest.owner, quest.id, step.id
                    ))
                });
            if !Path::new(&dialogue).is_file() {
                errors.push(format!(
                    "quests: quest {}/{} step {} dialogue does not exist: {}",
                    quest.owner, quest.id, step.id, dialogue
                ));
            }
        }
    }
    for gateway in &config.world_rules.disabled_gateways {
        if gateway.time.is_some_and(|time| time >= periods) {
            errors.push(format!(
                "world_rules.json: gateway {}/{}/{} time must be 0..{}",
                gateway.building, gateway.location, gateway.gateway, periods
            ));
        }
        let location = crate::paths::game_path("locations")
            .join(&gateway.building)
            .join(&gateway.location);
        if !location.is_dir() {
            errors.push(format!(
                "world_rules.json: location does not exist: {}",
                location.display()
            ));
        }
    }
    if !ids.contains(&config.world_rules.dev_preview_character.to_lowercase()) {
        errors.push(format!(
            "world_rules.json: unknown dev_preview_character '{}'",
            config.world_rules.dev_preview_character
        ));
    }
}

// Logical canvas, reward rarity tiers and inventory items.
fn validate_rewards_and_inventory(config: &GameConfig, errors: &mut Vec<String>) {
    if config.presentation.logical_width <= 0.0 || config.presentation.logical_height <= 0.0 {
        errors.push("presentation.json: logical dimensions must be positive".into());
    }
    let mut rarity_ids = HashSet::new();
    if config.presentation.rarity_tiers.is_empty() {
        errors.push("presentation.json: rarity_tiers must not be empty".into());
    }
    let mut has_base_rarity = false;
    for tier in &config.presentation.rarity_tiers {
        if tier.id.trim().is_empty() {
            errors.push("presentation.json: rarity tier id must not be empty".into());
        }
        if !rarity_ids.insert(tier.id.to_ascii_lowercase()) {
            errors.push(format!(
                "presentation.json: duplicate rarity tier '{}'",
                tier.id
            ));
        }
        if !tier.minimum_roll.is_finite() || !(0.0..=1.0).contains(&tier.minimum_roll) {
            errors.push(format!(
                "presentation.json: rarity tier '{}' minimum_roll must be between 0 and 1",
                tier.id
            ));
        }
        has_base_rarity |= tier.minimum_roll == 0.0;
        validate_color(
            tier.color,
            &format!("presentation.json: rarity tier '{}'", tier.id),
            errors,
        );
    }
    if !has_base_rarity {
        errors.push("presentation.json: rarity_tiers must include minimum_roll 0".into());
    }
    let mut inventory_item_ids = HashSet::new();
    for item in &config.presentation.inventory_items {
        let id = item.id.trim().to_ascii_lowercase();
        if id.is_empty() {
            errors.push("presentation.json: inventory item id must not be empty".into());
        } else if !inventory_item_ids.insert(id) {
            errors.push(format!(
                "presentation.json: duplicate inventory item '{}'",
                item.id
            ));
        }
        if item.name.trim().is_empty() {
            errors.push(format!(
                "presentation.json: inventory item '{}' name must not be empty",
                item.id
            ));
        }
        validate_asset(&item.icon, "presentation.json", errors);
    }
    for item in &config.new_game.inventory {
        if !inventory_item_ids.contains(&item.item.trim().to_ascii_lowercase()) {
            errors.push(format!(
                "new_game.json: initial inventory item '{}' has no presentation entry",
                item.item
            ));
        }
    }
}

// Fonts, dialogue boxes and dialogue themes.
fn validate_fonts_and_themes(config: &GameConfig, errors: &mut Vec<String>) {
    for path in config.presentation.fonts.values() {
        validate_asset(path, "presentation.json", errors);
    }
    if !config
        .presentation
        .fonts
        .contains_key(&config.presentation.stats_font)
    {
        errors.push(format!(
            "presentation.json: stats_font '{}' is not one of the declared fonts",
            config.presentation.stats_font
        ));
    }
    if let Some(fallback) = &config.presentation.fallback_font {
        if !config.presentation.fonts.contains_key(fallback) {
            errors.push(format!(
                "presentation.json: fallback_font '{}' is not one of the declared fonts",
                fallback
            ));
        }
    }
    let gw_labels = &config.presentation.world_menu.gateway_labels;
    if let Some(font) = &gw_labels.font {
        if !config.presentation.fonts.contains_key(font) {
            errors.push(format!(
                "presentation.json: world_menu.gateway_labels.font '{}' is not one of the declared fonts",
                font
            ));
        }
    }
    if !(gw_labels.font_size_ratio > 0.0 && gw_labels.font_size_ratio <= 0.25) {
        errors.push(
            "presentation.json: world_menu.gateway_labels.font_size_ratio must be in (0, 0.25]"
                .into(),
        );
    }
    let nav = &config.presentation.world_menu.navigation;
    if let Some(font) = &nav.font {
        if !config.presentation.fonts.contains_key(font) {
            errors.push(format!(
                "presentation.json: world_menu.navigation.font '{}' is not one of the declared fonts",
                font
            ));
        }
    }
    if !(nav.font_size_ratio > 0.0 && nav.font_size_ratio <= 0.25) {
        errors.push(
            "presentation.json: world_menu.navigation.font_size_ratio must be in (0, 0.25]"
                .into(),
        );
    }
    if !(nav.title_font_size_ratio > 0.0 && nav.title_font_size_ratio <= 0.25) {
        errors.push(
            "presentation.json: world_menu.navigation.title_font_size_ratio must be in (0, 0.25]"
                .into(),
        );
    }
    if !(0.2..=1.0).contains(&nav.max_width_ratio) {
        errors.push(
            "presentation.json: world_menu.navigation.max_width_ratio must be in [0.2, 1.0]"
                .into(),
        );
    }
    if !nav.glass_blur.is_finite() || !(0.0..=64.0).contains(&nav.glass_blur) {
        errors.push(
            "presentation.json: world_menu.navigation.glass_blur must be in [0.0, 64.0]".into(),
        );
    }
    if !nav.pill_glass_blur.is_finite() || !(0.0..=64.0).contains(&nav.pill_glass_blur) {
        errors.push(
            "presentation.json: world_menu.navigation.pill_glass_blur must be in [0.0, 64.0]"
                .into(),
        );
    }
    if !nav.glass_saturation.is_finite() || !(0.0..=3.0).contains(&nav.glass_saturation) {
        errors.push(
            "presentation.json: world_menu.navigation.glass_saturation must be in [0.0, 3.0]"
                .into(),
        );
    }
    if !(0.05..=0.45).contains(&nav.card_width_ratio) {
        errors.push(
            "presentation.json: world_menu.navigation.card_width_ratio must be in [0.05, 0.45]"
                .into(),
        );
    }
    if nav.card_columns == 0 || nav.card_columns > 8 {
        errors.push(
            "presentation.json: world_menu.navigation.card_columns must be in 1..=8".into(),
        );
    }
    for path in config.presentation.dialogue_boxes.values() {
        validate_asset(path, "presentation.json", errors);
    }
    if !config
        .presentation
        .dialogue_boxes
        .contains_key(&config.characters.default_dialogue_box)
    {
        errors.push("presentation.json: default dialogue box asset is missing".into());
    }
    for (name, theme) in &config.presentation.dialogue_themes {
        if name.trim().is_empty() || name.trim() != name || name.to_ascii_lowercase() != *name {
            errors.push(format!(
                "presentation.json: dialogue theme '{}' must have a lowercase name without surrounding spaces",
                name
            ));
        }
        if let DialogueThemeBackground::Image {
            path: Some(path), ..
        } = &theme.background
        {
            validate_asset(path, "presentation.json", errors);
        }
        if let Some(layout) = &theme.layout {
            for font in [&layout.name_font, &layout.text_font, &layout.thought_font] {
                if !config.presentation.fonts.contains_key(font) {
                    errors.push(format!(
                        "presentation.json: dialogue theme '{}' references unknown font '{}'",
                        name, font
                    ));
                }
            }
        }
    }
}

// The title screen and the startup splash sequence.
fn validate_homepage_and_splash(config: &GameConfig, errors: &mut Vec<String>) {
    let homepage = &config.presentation.homepage;
    // The legacy `button` field is deliberately not validated: it is parsed for compatibility
    // but never rendered, so a stale path in an old config must not block startup.
    for asset in [
        &homepage.background,
        &homepage.overlay,
        &homepage.button_image,
    ]
    .into_iter()
    .flatten()
    {
        validate_asset(asset, "presentation.json", errors);
    }
    validate_color(
        homepage.background_color,
        "presentation.json: homepage background_color",
        errors,
    );
    if !config.presentation.fonts.contains_key(&homepage.button_font) {
        errors.push(format!(
            "presentation.json: homepage button_font references unknown font '{}'",
            homepage.button_font
        ));
    }
    if !homepage.button_text_size.is_finite() || homepage.button_text_size <= 0.0 {
        errors.push("presentation.json: homepage button_text_size must be positive".into());
    }
    validate_color(
        homepage.button_text_color,
        "presentation.json: homepage button_text_color",
        errors,
    );
    if let Some(title) = &homepage.title {
        if title.text.trim().is_empty() {
            errors.push("presentation.json: homepage title text must not be empty".into());
        }
        if !config.presentation.fonts.contains_key(&title.font) {
            errors.push(format!(
                "presentation.json: homepage title references unknown font '{}'",
                title.font
            ));
        }
        if !title.size.is_finite() || title.size <= 0.0 {
            errors.push("presentation.json: homepage title size must be positive".into());
        }
        if title.position.iter().any(|value| !value.is_finite()) {
            errors.push("presentation.json: homepage title position must be finite".into());
        }
        validate_color(title.color, "presentation.json: homepage title", errors);
    }
    // A requested video rotation must be resolvable at startup: the directory has to exist and
    // hold at least one .webm, otherwise the home page would have nothing to play.
    if homepage.videos_count > 0 {
        match &homepage.videos_path {
            None => errors.push(
                "presentation.json: homepage videos_count > 0 requires videos_path".into(),
            ),
            Some(path) => {
                let directory = crate::paths::game_path(path);
                let webm_count = std::fs::read_dir(&directory)
                    .map(|entries| {
                        entries
                            .flatten()
                            .filter(|entry| {
                                entry
                                    .path()
                                    .extension()
                                    .and_then(|extension| extension.to_str())
                                    == Some("webm")
                            })
                            .count()
                    })
                    .unwrap_or(0);
                if webm_count == 0 {
                    errors.push(format!(
                        "presentation.json: homepage videos_path must contain at least one .webm: {}",
                        directory.display()
                    ));
                }
            }
        }
    }
    if !homepage
        .buttons
        .iter()
        .any(|button| button.action == "continue")
    {
        errors.push(
            "presentation.json: homepage buttons must include a 'continue' action".into(),
        );
    }
    for (index, screen) in config.presentation.splash.screens.iter().enumerate() {
        let source = format!("presentation.json: splash.screens[{}]", index);
        if screen.path().trim().is_empty() {
            errors.push(format!("{}: path must not be empty", source));
        } else {
            validate_asset(screen.path(), &source, errors);
        }
        for (value, label) in [
            (screen.fade_in_seconds(), "fade_in_seconds"),
            (screen.fade_out_seconds(), "fade_out_seconds"),
        ] {
            if !value.is_finite() || value < 0.0 {
                errors.push(format!("{}: {} must be zero or positive", source, label));
            }
        }
        let fades = screen.fade_in_seconds() + screen.fade_out_seconds();
        match screen {
            SplashScreenConfig::Image {
                duration_seconds, ..
            } => {
                if !duration_seconds.is_finite() || *duration_seconds <= 0.0 {
                    errors.push(format!(
                        "{}: duration_seconds must be a positive number",
                        source
                    ));
                } else if fades > *duration_seconds {
                    errors.push(format!(
                        "{}: fades ({:.2}s) must fit inside duration_seconds ({:.2}s)",
                        source, fades, duration_seconds
                    ));
                }
            }
            SplashScreenConfig::Movie { loop_seconds, .. } => {
                if let Some(seconds) = loop_seconds {
                    if !seconds.is_finite() || *seconds <= 0.0 {
                        errors.push(format!(
                            "{}: loop_seconds must be a positive number (omit it to play once)",
                            source
                        ));
                    } else if fades > *seconds {
                        errors.push(format!(
                            "{}: fades ({:.2}s) must fit inside loop_seconds ({:.2}s)",
                            source, fades, seconds
                        ));
                    }
                }
            }
        }
    }
}

// Phone and HUD assets, title buttons, the dialogue toolbar and development actions.
fn validate_ui_assets_and_actions(config: &GameConfig, errors: &mut Vec<String>) {
    let phone_assets = [
        &config.presentation.assets.phone_quick_save,
        &config.presentation.assets.phone_frame,
        &config.presentation.assets.phone_money,
        &config.presentation.assets.phone_home_button,
        &config.presentation.assets.phone_forward_button,
        &config.presentation.assets.phone_back_button,
    ];
    let tile_assets = [
        &config.presentation.assets.pinned_tile,
        &config.presentation.assets.tile_sale,
        &config.presentation.assets.tile_quest,
    ];
    let uses_tilemap = config.world_rules.overworld_mode == "tilemap";
    for asset in phone_assets
        .into_iter()
        .filter(|_| config.phone.enabled)
        .chain(tile_assets.into_iter().filter(|_| uses_tilemap))
    {
        validate_asset(asset, "presentation.json", errors);
    }
    validate_asset(
        &config.presentation.window.icon,
        "presentation.json",
        errors,
    );
    for template in [
        &config.presentation.assets.stat_icon_template,
        &config.presentation.assets.phone_app_icon_template,
        &config.presentation.assets.phone_contact_icon_template,
        &config.presentation.assets.phone_small_icon_template,
        &config.presentation.assets.phone_background_template,
        &config.presentation.assets.top_right_icon_template,
    ] {
        if !template.contains("{id}") {
            errors.push(format!(
                "presentation.json: asset template '{}' must contain {{id}}",
                template
            ));
        }
    }
    for id in config
        .presentation
        .phone_apps
        .iter()
        .filter(|_| config.phone.enabled)
    {
        validate_asset(
            &asset(&config.presentation.assets.phone_app_icon_template, id),
            "presentation.json",
            errors,
        );
    }
    for id in config
        .presentation
        .top_right_ui
        .iter()
        .filter(|id| id.as_str() != "time")
        .chain(config.presentation.time_period_icons.iter())
    {
        validate_asset(
            &asset(&config.presentation.assets.top_right_icon_template, id),
            "presentation.json",
            errors,
        );
    }
    let homepage_actions: HashSet<&str> = ["continue", "new_game", "load", "quit", "none"]
        .into_iter()
        .collect();
    let mut homepage_button_ids = HashSet::new();
    for button in &config.presentation.homepage.buttons {
        if !homepage_button_ids.insert(button.id.as_str()) {
            errors.push(format!(
                "presentation.json: duplicate homepage button '{}'",
                button.id
            ));
        }
        if !homepage_actions.contains(button.action.as_str()) {
            errors.push(format!(
                "presentation.json: unknown homepage action '{}'",
                button.action
            ));
        }
    }
    if config.presentation.homepage.buttons.len() > i8::MAX as usize {
        errors.push("presentation.json: too many homepage buttons".into());
    }
    let toolbar_actions: HashSet<&str> = [
        "back",
        "save",
        "quick_save",
        "load",
        "quick_load",
        "menu",
        "skip",
        "auto",
        "log",
    ]
    .into_iter()
    .collect();
    let mut toolbar_action_ids = HashSet::new();
    for action in &config.presentation.dialogue_toolbar {
        if !toolbar_action_ids.insert(action.id.as_str()) {
            errors.push(format!(
                "presentation.json: duplicate dialogue toolbar action '{}'",
                action.id
            ));
        }
        if !toolbar_actions.contains(action.id.as_str()) {
            errors.push(format!(
                "presentation.json: unknown dialogue toolbar action '{}'",
                action.id
            ));
        }
    }
    let development_actions: HashSet<&str> =
        ["buy", "travel", "build", "sell"].into_iter().collect();
    let mut development_action_ids = HashSet::new();
    for action in &config.presentation.development_actions {
        if !development_action_ids.insert(action.id.as_str()) {
            errors.push(format!(
                "presentation.json: duplicate development action '{}'",
                action.id
            ));
        }
        if !development_actions.contains(action.id.as_str()) {
            errors.push(format!(
                "presentation.json: unknown development action '{}'",
                action.id
            ));
        }
        validate_asset(&action.icon, "presentation.json", errors);
    }
}

// Music cues, the movie music mix and ambience levels.
fn validate_audio(config: &GameConfig, errors: &mut Vec<String>) {
    for (id, path) in &config.presentation.music.tracks {
        if !is_simple_id(id) || id == "none" {
            errors.push(format!(
                "presentation.json: music cue '{}' must be a lowercase id other than 'none'",
                id
            ));
        }
        validate_asset(path, "presentation.json", errors);
    }
    if config.presentation.music.default != "none"
        && !config
            .presentation
            .music
            .tracks
            .contains_key(&config.presentation.music.default)
    {
        errors.push(format!(
            "presentation.json: default music cue '{}' has no track",
            config.presentation.music.default
        ));
    }
    let movie_music = &config.presentation.music.movie;
    for (name, volume) in [
        ("fullscreen_volume", movie_music.fullscreen_volume),
        ("inline_volume", movie_music.inline_volume),
        ("homepage_volume", movie_music.homepage_volume),
    ] {
        if !volume.is_finite() || !(0.0..=1.0).contains(&volume) {
            errors.push(format!(
                "presentation.json: music.movie.{} must be between 0 and 1",
                name
            ));
        }
    }
    for (name, seconds) in [
        ("fade_out_seconds", movie_music.fade_out_seconds),
        ("fade_in_seconds", movie_music.fade_in_seconds),
    ] {
        if !seconds.is_finite() || seconds < 0.0 {
            errors.push(format!(
                "presentation.json: music.movie.{} must be zero or greater",
                name
            ));
        }
    }
    if !config.presentation.ambience.volume.is_finite()
        || !(0.0..=1.0).contains(&config.presentation.ambience.volume)
    {
        errors.push("presentation.json: ambience.volume must be between 0 and 1".into());
    }
    if !config.presentation.ambience.fade_seconds.is_finite()
        || config.presentation.ambience.fade_seconds < 0.0
    {
        errors.push("presentation.json: ambience.fade_seconds must be zero or greater".into());
    }
    if !config.presentation.ambience.music_fade_seconds.is_finite()
        || config.presentation.ambience.music_fade_seconds < 0.0
    {
        errors
            .push("presentation.json: ambience.music_fade_seconds must be zero or greater".into());
    }
    if !config
        .presentation
        .ambience
        .volume_under_dialogue_music
        .is_finite()
        || !(0.0..=1.0).contains(&config.presentation.ambience.volume_under_dialogue_music)
    {
        errors.push(
            "presentation.json: ambience.volume_under_dialogue_music must be between 0 and 1"
                .into(),
        );
    }
}

// Cutaways, grids, tuning.json timing values, the window and UI text overrides.
fn validate_layout_and_tuning(config: &GameConfig, errors: &mut Vec<String>) {
    let periods = config.tuning.time_period_count;
    let cutaway = &config.presentation.cutaway;
    for (name, seconds) in [
        ("hold_seconds", cutaway.hold_seconds),
        ("fade_out_seconds", cutaway.fade_out_seconds),
        ("fade_in_seconds", cutaway.fade_in_seconds),
    ] {
        if !seconds.is_finite() || seconds < 0.0 {
            errors.push(format!(
                "presentation.json: cutaway.{} must be zero or greater",
                name
            ));
        }
    }
    if !cutaway.facade_zoom.is_finite() || cutaway.facade_zoom <= 0.0 {
        errors.push("presentation.json: cutaway.facade_zoom must be greater than zero".into());
    }
    if !cutaway.overlay_alpha.is_finite() || !(0.0..=1.0).contains(&cutaway.overlay_alpha) {
        errors.push("presentation.json: cutaway.overlay_alpha must be between 0 and 1".into());
    }
    if config.presentation.save_grid[0] == 0 || config.presentation.save_grid[1] == 0 {
        errors.push("presentation.json: save_grid dimensions must be positive".into());
    }
    if config.presentation.phonebook_grid[0] == 0 || config.presentation.phonebook_grid[1] == 0 {
        errors.push("presentation.json: phonebook_grid dimensions must be positive".into());
    }
    if config.tuning.world_move_speed <= 0.0 {
        errors.push("tuning.json: world_move_speed must be positive".into());
    }
    if config.tuning.night_time >= config.tuning.time_period_count
        || config.tuning.time_period_count == 0
    {
        errors.push("tuning.json: night_time must be within time_period_count".into());
    }
    if config.presentation.time_period_icons.len() != config.tuning.time_period_count as usize {
        errors.push(
            "presentation.json: time_period_icons must match tuning.time_period_count".into(),
        );
    }
    if config.tuning.auto_delay_min < 0.0
        || config.tuning.auto_delay_max <= config.tuning.auto_delay_min
    {
        errors.push("tuning.json: auto delay range is invalid".into());
    }
    if !(0.0..=1.0).contains(&config.tuning.auto_advance_seconds_per_character) {
        errors
            .push("tuning.json: auto_advance_seconds_per_character must be between 0 and 1".into());
    }
    if config.tuning.text_speed_max <= 0.0 {
        errors.push("tuning.json: text_speed_max must be positive".into());
    }
    if config.presentation.window.width <= 0.0
        || config.presentation.window.height <= 0.0
        || config.presentation.window.min_width <= 0.0
        || config.presentation.window.min_height <= 0.0
    {
        errors.push("presentation.json: window dimensions must be positive".into());
    }
    for (key, value) in &config.presentation.text {
        if !crate::ui_text::is_known_key(key) {
            errors.push(format!("presentation.json: text has unknown key '{}'", key));
        }
        if key == "saved_status" && !value.contains("{name}") {
            errors.push("presentation.json: text.saved_status must contain {name}".into());
        }
    }
    if !config.tuning.time_period_names.is_empty()
        && config.tuning.time_period_names.len() != periods as usize
    {
        errors.push("tuning.json: time_period_names must name every time period".into());
    }
}

fn validate_ambience_config(config: &AmbienceConfig, periods: u8, errors: &mut Vec<String>) {
    for (building_id, building) in &config.buildings {
        let source = format!("ambience.json: building '{}'", building_id);
        if building_id.trim().is_empty()
            || building_id.trim() != building_id
            || building_id.to_ascii_lowercase() != *building_id
        {
            errors.push(format!(
                "{}: building id must be non-empty, trimmed, and lowercase",
                source
            ));
        }
        let building_dir = crate::paths::game_path("locations").join(building_id);
        if !building_dir.is_dir() {
            errors.push(format!(
                "{}: building does not exist: {}",
                source,
                building_dir.display()
            ));
        }
        if building.default.is_none() && building.overrides.is_empty() {
            errors.push(format!(
                "{}: no default or location overrides configured",
                source
            ));
        }
        if let Some(sound) = &building.default {
            validate_ambience_sound(sound, &format!("{}.default", source), errors);
        }
        validate_ambience_time_overrides(
            &building.time_overrides,
            &format!("{}.time_overrides", source),
            periods,
            errors,
        );

        let mut configured_locations = HashSet::new();
        for (index, entry) in building.overrides.iter().enumerate() {
            let entry_source = format!("{}.overrides[{}]", source, index);
            if entry.locations.is_empty() {
                errors.push(format!("{}: locations cannot be empty", entry_source));
            }
            validate_ambience_sound(&entry.sound, &format!("{}.sound", entry_source), errors);
            validate_ambience_time_overrides(
                &entry.time_overrides,
                &format!("{}.time_overrides", entry_source),
                periods,
                errors,
            );
            for location in &entry.locations {
                let normalized = location.trim().to_ascii_lowercase();
                if normalized.is_empty() || normalized != *location {
                    errors.push(format!(
                        "{}: location '{}' must be non-empty, trimmed, and lowercase",
                        entry_source, location
                    ));
                    continue;
                }
                if !configured_locations.insert(normalized) {
                    errors.push(format!(
                        "{}: location '{}' has more than one ambience override",
                        source, location
                    ));
                }
                let location_dir = building_dir.join(location);
                if !location_dir.is_dir() {
                    errors.push(format!(
                        "{}: location does not exist: {}",
                        entry_source,
                        location_dir.display()
                    ));
                }
            }
        }
    }
}

fn validate_ambience_time_overrides(
    overrides: &HashMap<u8, Option<String>>,
    source: &str,
    periods: u8,
    errors: &mut Vec<String>,
) {
    for (time, sound) in overrides {
        if *time >= periods {
            errors.push(format!(
                "{}: invalid time '{}' (expected 0..{})",
                source,
                time,
                periods.saturating_sub(1)
            ));
        }
        if let Some(sound) = sound {
            validate_ambience_sound(sound, &format!("{}.{}", source, time), errors);
        }
    }
}

fn validate_ambience_sound(sound: &str, source: &str, errors: &mut Vec<String>) {
    let relative = Path::new(sound);
    if sound.trim().is_empty()
        || sound.trim() != sound
        || relative.is_absolute()
        || relative
            .components()
            .any(|component| !matches!(component, std::path::Component::Normal(_)))
    {
        errors.push(format!(
            "{}: sound must be a safe path relative to resources/sounds",
            source
        ));
        return;
    }
    let path = crate::paths::game_path("sounds").join(relative);
    if !path.is_file() {
        errors.push(format!(
            "{}: referenced sound does not exist: {}",
            source,
            path.display()
        ));
    }
}

// Lowercase ASCII letters, digits and underscores; the spelling every config-declared id uses.
pub(crate) fn is_simple_id(id: &str) -> bool {
    !id.is_empty()
        && id.chars().all(|character| {
            character.is_ascii_lowercase() || character.is_ascii_digit() || character == '_'
        })
}

fn validate_asset(asset: &str, source: &str, errors: &mut Vec<String>) {
    let path = crate::paths::game_path(asset);
    if !path.is_file() {
        errors.push(format!(
            "{}: referenced asset does not exist: {}",
            source,
            path.display()
        ));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dialogue_theme_registry_keeps_builtins_at_reserved_indices() {
        let themes = dialogue_themes();
        assert_eq!(themes[DIALOGUE_THEME_DRAWN as usize].0, "drawn");
        assert_eq!(themes[DIALOGUE_THEME_CUSTOM as usize].0, "custom");
        // Every registry entry resolves back to its own position by name.
        for (index, (name, _)) in themes.iter().enumerate() {
            assert_eq!(dialogue_theme_index(name), Some(index as u16));
        }
        assert!(dialogue_theme_index("cinematic").is_some());
        // Unknown indices clamp to drawn instead of panicking.
        assert_eq!(dialogue_theme(u16::MAX).0, "drawn");
    }

    #[test]
    fn dialogue_theme_variants_deserialize_from_presentation_shapes() {
        let theme: DialogueThemeConfig = serde_json::from_str(
            r#"{
                "background": {"rect":{"corner_radius_ratio":0.2,"top_border":{}}},
                "name_style": {"plate":{"use_character_color":false}},
                "text_style": {"shadow":{"alpha":0.5}},
                "layout": {"name_font_size_ratio": 0.05}
            }"#,
        )
        .unwrap();
        assert!(matches!(
            theme.background,
            DialogueThemeBackground::Rect { corner_radius_ratio, .. } if corner_radius_ratio == 0.2
        ));
        assert!(matches!(
            theme.name_style,
            DialogueNameStyle::Plate { use_character_color: false, .. }
        ));
        assert!(matches!(
            theme.text_style,
            DialogueTextStyle::Shadow { alpha, .. } if alpha == 0.5
        ));
        // Partial layout blocks fill remaining fields from the defaults.
        assert_eq!(theme.layout.unwrap().text_font, "acme-regular");

        // An empty object is a valid theme: classic rect, stroked name and text.
        let default_theme: DialogueThemeConfig = serde_json::from_str("{}").unwrap();
        assert!(matches!(
            default_theme.background,
            DialogueThemeBackground::Rect { full_window: false, .. }
        ));
        assert!(matches!(default_theme.name_style, DialogueNameStyle::Stroked));
    }

    fn example_config() -> GameConfig {
        load_config(&manifest_path()).unwrap()
    }

    #[test]
    fn example_game_config_compiles() {
        let config = example_config();
        assert_eq!(
            config.ambience.sound_for("cottage", "den", 0),
            Some("ambient/room.wav")
        );
        assert_eq!(
            config.ambience.sound_for("cottage", "facade", 0),
            Some("ambient/waves.wav")
        );
    }

    #[test]
    fn validation_checks_files_outside_the_manifest_on_every_load() {
        let mut config = example_config();
        config.new_game.map = Some("no_such_map".into());
        let error = validate(&config).unwrap_err();
        assert!(error.contains("invalid map 'no_such_map'"));
    }

    #[test]
    fn validation_rejects_bad_ids_ranges_and_references() {
        let mut config = example_config();
        config
            .characters
            .characters
            .push(config.characters.characters[0].clone());
        config.characters.characters[0].color[0] = 999.0;
        config
            .new_game
            .known_characters
            .push("missing-person".into());
        config.new_game.time = 9;
        config.quests[0].owner = "missing-person".into();
        config
            .characters
            .height_factors
            .insert("Bad Factor".into(), -0.5);
        config.presentation.resources[0].random_range = [1.5, 0.5];
        config.presentation.stats[0].chance_curve = 0.0;
        config
            .presentation
            .rarity_tiers
            .push(config.presentation.rarity_tiers[0].clone());
        config.characters.characters[1]
            .stats
            .values
            .insert("charisma".into(), 3);
        config.presentation.music.default = "battle".into();
        config.presentation.text.insert("no_such_text".into(), "x".into());
        let cottage = config.ambience.buildings.get_mut("cottage").unwrap();
        cottage.default = Some("../outside.wav".into());
        cottage.time_overrides.insert(4, None);
        cottage.overrides.push(LocationAmbienceOverride {
            locations: vec!["facade".into()],
            sound: "ambient/waves.wav".into(),
            time_overrides: HashMap::new(),
        });
        let error = validate(&config).unwrap_err();
        assert!(error.contains("duplicate character id"));
        assert!(error.contains("color components"));
        assert!(error.contains("unknown known_character"));
        assert!(error.contains("new_game.json: time must be 0.."));
        assert!(error.contains("unknown owner"));
        assert!(error.contains("height factor 'Bad Factor'"));
        assert!(error.contains("must be greater than zero"));
        assert!(error.contains("random_range"));
        assert!(error.contains("chance_curve"));
        assert!(error.contains("duplicate rarity tier"));
        assert!(error.contains("undeclared stat 'charisma'"));
        assert!(error.contains("default music cue 'battle' has no track"));
        assert!(error.contains("unknown key 'no_such_text'"));
        assert!(error.contains("safe path relative to resources/sounds"));
        assert!(error.contains("invalid time '4'"));
        assert!(error.contains("more than one ambience override"));
    }

    #[test]
    fn games_declare_their_own_resources_stats_and_music() {
        let mut config = example_config();
        // Nothing about the example game's particular resources, stats or cues is required.
        config.presentation.resources.retain(|resource| resource.id == "money");
        config.presentation.stats.clear();
        for character in &mut config.characters.characters {
            character.stats.values.clear();
        }
        config.presentation.music.tracks.retain(|id, _| id == "happy");
        config.presentation.music.default = "happy".into();
        validate(&config).unwrap();
    }

    #[test]
    fn ambience_time_overrides_precede_base_sounds_and_can_be_silent() {
        let parsed: AmbienceConfig = serde_json::from_str(
            r#"{"buildings":{"cottage":{"time_overrides":{"3":null},"overrides":[]}}}"#,
        )
        .unwrap();
        assert_eq!(
            parsed.buildings["cottage"].time_overrides.get(&3),
            Some(&None)
        );

        let mut config = example_config().ambience;
        let cottage = config.buildings.get_mut("cottage").unwrap();
        cottage
            .time_overrides
            .insert(3, Some("ambient/waves.wav".into()));
        cottage.overrides[0].time_overrides.insert(3, None);

        assert_eq!(
            config.sound_for("cottage", "den", 3),
            Some("ambient/waves.wav")
        );
        assert_eq!(config.sound_for("cottage", "facade", 3), None);
        assert_eq!(
            config.sound_for("cottage", "facade", 2),
            Some("ambient/waves.wav")
        );
    }

    #[test]
    fn new_player_is_seeded_from_the_compiled_config() {
        let config = initialize().unwrap();
        let player = crate::player::default_player();
        assert_eq!(player.building, config.new_game.building);
        assert_eq!(player.location, config.new_game.location);
        assert_eq!(player.resource("money"), resource_initial("money"));
        assert_eq!(
            player
                .inventory
                .iter()
                .map(|item| (item.item.as_str(), item.amount))
                .collect::<Vec<_>>(),
            vec![("lantern", 1)]
        );
        assert_eq!(
            player.character_stats.characters.len(),
            config
                .characters
                .characters
                .iter()
                .filter(|c| c.tracked)
                .count()
        );
        assert_eq!(
            player.disabled_gateways.len(),
            config.world_rules.disabled_gateways.len()
        );
        assert_eq!(
            player
                .phone_state
                .messages
                .messages
                .values()
                .map(|thread| thread.messages.len())
                .sum::<usize>(),
            config.phone.initial_messages.len()
        );
        assert_eq!(
            player
                .all_quests
                .quests
                .values()
                .map(Vec::len)
                .sum::<usize>(),
            config.quests.len()
        );
    }

    #[test]
    fn tilemap_overworld_does_not_require_location_resources() {
        let config = initialize().unwrap();
        assert_eq!(config.world_rules.overworld_mode, "tilemap");
        assert!(is_overworld_screen(&config.world_rules.world_building));

        let mut player = crate::player::default_player();
        player.building = config.world_rules.world_building.clone();
        player.location = config.world_rules.world_location.clone();
        let location = crate::locations::get_location(&player);
        assert_eq!(location.name, config.world_rules.world_location);
        assert!(location.characters.is_none());
        assert!(location.gateways.is_none());
        assert!(!location.exit);
    }

    #[test]
    fn initialization_modules_do_not_reintroduce_story_content() {
        let forbidden = [
            "sophia_classroom",
            "A new life",
            "The prison is under lockdown",
            "\"Stella\"",
            "\"Mina\"",
        ];
        for path in [
            "src/main.rs",
            "src/player.rs",
            "src/progress.rs",
            "src/locations.rs",
            "src/quests.rs",
        ] {
            let source = std::fs::read_to_string(path).unwrap();
            let production = source.split("#[cfg(test)]").next().unwrap_or(&source);
            for value in forbidden {
                assert!(
                    !production.contains(value),
                    "{} contains hardcoded game content {}",
                    path,
                    value
                );
            }
        }
    }

    // Every font the engine names in code must be in ENGINE_FONTS, or a game that does not ship
    // it would fail the draw instead of getting the fallback alias.
    #[test]
    fn every_font_named_in_engine_code_is_an_engine_font() {
        for entry in walkdir::WalkDir::new(concat!(env!("CARGO_MANIFEST_DIR"), "/src")) {
            let entry = entry.unwrap();
            if entry.path().extension().and_then(|e| e.to_str()) != Some("rs") {
                continue;
            }
            let source = std::fs::read_to_string(entry.path()).unwrap();
            let production = source.split("#[cfg(test)]").next().unwrap_or(&source);
            for pattern in [".font(\"", "StrokedText::new(\"", "_font: \""] {
                for (at, _) in production.match_indices(pattern) {
                    let rest = &production[at + pattern.len()..];
                    let name = &rest[..rest.find('"').unwrap()];
                    assert!(
                        ENGINE_FONTS.contains(&name),
                        "{} draws with font '{}', which is not in ENGINE_FONTS",
                        entry.path().display(),
                        name
                    );
                }
            }
        }
    }

    #[test]
    fn unregistered_engine_fonts_alias_the_fallback() {
        let mut presentation = get().presentation.clone();
        presentation.fonts.retain(|name, _| name == "acme-regular");
        presentation.stats_font = "acme-regular".to_string();
        let aliases = presentation.font_aliases(ENGINE_FONTS.iter().copied());
        assert_eq!(aliases.len(), ENGINE_FONTS.len() - 1);
        assert!(aliases
            .iter()
            .all(|(_, path)| path == &presentation.fonts["acme-regular"]));
    }
}
