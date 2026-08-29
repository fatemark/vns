use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use crate::minigame::{MiniGameDefinition, MiniGameDefinitions};

const MANIFEST_PATH: &str = "resources/game/manifest.json";
const CACHE_PATH: &str = "target/game_config.bin";
// Bump whenever the compiled representation or compiler semantics change.
const COMPILER_VERSION: u32 = 17;

static GAME_CONFIG: OnceLock<GameConfig> = OnceLock::new();

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GameManifest {
    pub schema_version: u32,
    pub ambience: String,
    pub characters: String,
    pub new_game: String,
    pub quests: Vec<String>,
    pub phone: String,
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

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct CharacterStatsDefinition {
    pub progress: i32,
    pub love: i32,
    pub lust: i32,
    pub energy: i32,
    pub submissiveness: i32,
    pub working: Option<String>,
    pub quality: Option<u8>,
}

impl Default for CharacterStatsDefinition {
    fn default() -> Self {
        Self {
            progress: 0,
            love: 0,
            lust: 0,
            energy: 60,
            submissiveness: 0,
            working: None,
            quality: None,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NewGameConfig {
    pub map: String,
    pub building: String,
    pub location: String,
    pub dialogue: String,
    pub in_dialogue: bool,
    pub time: u8,
    pub day: u8,
    pub money: i64,
    pub elixer: i64,
    pub max_money: i64,
    pub max_elixer: i64,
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
    #[serde(default)]
    pub required_money: Option<i64>,
    #[serde(default)]
    pub required_elixer: Option<i64>,
    #[serde(default)]
    pub dialogue: Option<String>,
}

fn default_initiator() -> String {
    "auto".to_string()
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PhoneConfig {
    #[serde(default)]
    pub locked_apps: HashMap<String, String>,
    pub starting_wallpapers: Vec<String>,
    pub active_wallpaper: String,
    #[serde(default)]
    pub initial_messages: Vec<PhoneMessageDefinition>,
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
    pub overworld_mode: OverworldMode,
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

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OverworldMode {
    Tilemap,
    Location,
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
    pub development_actions: Vec<DevelopmentActionPresentation>,
    pub editor_defaults: EditorDefaults,
    pub world_menu: WorldMenuPresentation,
    pub text: LocalizedText,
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

// Externally tagged (`{"image": {...}}` / `{"movie": {...}}`) so the compiled-config bincode
// cache can round-trip these; internal `kind` tags cannot.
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

// Externally tagged (`{"rect": {...}}`, or just `"none"` for variants without options) so the
// compiled-config bincode cache can round-trip these; internal `kind` tags cannot.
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
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LocalizedText {
    pub history: String,
    pub exit: String,
    pub not_working: String,
    pub empty_land: String,
    pub saved_status: String,
    pub job: String,
    pub story_progress: String,
    pub quests_title: String,
    pub no_active_quests: String,
    pub quest_next: String,
    pub more_quests: String,
    pub no_notes: String,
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

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ResourcePresentation {
    pub id: String,
    pub icon: String,
    pub primary_color: [f32; 4],
    pub secondary_color: [f32; 4],
    #[serde(default)]
    pub random_by_default: bool,
    #[serde(default = "default_reward_random_range")]
    pub random_range: [f64; 2],
    #[serde(default = "default_reward_chance_curve")]
    pub chance_curve: f64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StatPresentation {
    pub id: String,
    pub color: [f32; 4],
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
    pub world_move_speed: f32,
    pub sleep_earliest_time: u8,
    pub sleep_too_early_message: String,
    pub exit_locked_message: String,
    pub auto_delay_min: f32,
    pub auto_delay_max: f32,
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

#[derive(Serialize, Deserialize)]
struct CompiledCache {
    compiler_version: u32,
    schema_version: u32,
    fingerprint: u64,
    config: GameConfig,
}

pub fn initialize() -> Result<&'static GameConfig, String> {
    if let Some(config) = GAME_CONFIG.get() {
        return Ok(config);
    }
    let config = load_or_compile(Path::new(MANIFEST_PATH), Path::new(CACHE_PATH))?;
    let _ = GAME_CONFIG.set(config);
    Ok(GAME_CONFIG.get().expect("game config was just initialized"))
}

pub fn get() -> &'static GameConfig {
    GAME_CONFIG.get_or_init(|| {
        load_or_compile(Path::new(MANIFEST_PATH), Path::new(CACHE_PATH))
            .unwrap_or_else(|error| panic!("game configuration failed:\n{}", error))
    })
}

pub const DIALOGUE_THEME_DRAWN: u16 = 0;
pub const DIALOGUE_THEME_CUSTOM: u16 = 1;

static DIALOGUE_THEMES: OnceLock<Vec<(String, DialogueThemeConfig)>> = OnceLock::new();

// The ordered theme registry scripts resolve `$dialogue_box` names against. Indices 0 and 1
// are always "drawn" and "custom"; the rest follow in name order. Built outside the compiled
// config cache because the two built-ins fold in developer_config.json values, which the
// cache fingerprint does not track.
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

pub fn resource(id: &str) -> &'static ResourcePresentation {
    get()
        .presentation
        .resources
        .iter()
        .find(|resource| resource.id == id)
        .unwrap_or_else(|| panic!("validated resource '{}' is missing", id))
}

pub fn stat(id: &str) -> Option<&'static StatPresentation> {
    get()
        .presentation
        .stats
        .iter()
        .find(|stat| stat.id.eq_ignore_ascii_case(id))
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

pub fn is_day(time: u8) -> bool {
    time < get().tuning.night_time
}

pub fn asset(template: &str, id: &str) -> String {
    template.replace("{id}", id)
}

pub fn is_tilemap_overworld(building: &str) -> bool {
    let rules = &get().world_rules;
    rules.overworld_mode == OverworldMode::Tilemap && building == rules.world_building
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
        .and_then(|step| step.dialogue.clone())
        .unwrap_or_else(|| {
            format!(
                "resources/dialogues/quest/{}/{}/{}.txt",
                owner, quest_id, step_id
            )
        })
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

fn fingerprint_files(paths: &[PathBuf]) -> Result<u64, String> {
    // Stable FNV-1a over path names and contents; unlike mtimes this detects restored/rewritten files.
    let mut hash = 0xcbf29ce484222325u64;
    for path in paths {
        for byte in path.to_string_lossy().bytes().chain(std::iter::once(0)) {
            hash ^= byte as u64;
            hash = hash.wrapping_mul(0x100000001b3);
        }
        for byte in std::fs::read(path).map_err(|e| format!("{}: {}", path.display(), e))? {
            hash ^= byte as u64;
            hash = hash.wrapping_mul(0x100000001b3);
        }
    }
    Ok(hash)
}

fn load_or_compile(manifest_path: &Path, cache_path: &Path) -> Result<GameConfig, String> {
    let manifest: GameManifest = read_json(manifest_path)?;
    if manifest.schema_version != 1 {
        return Err(format!(
            "{}: unsupported schema_version {}",
            manifest_path.display(),
            manifest.schema_version
        ));
    }
    let dir = manifest_path.parent().unwrap_or(Path::new("."));
    let mut paths = vec![
        manifest_path.to_path_buf(),
        resolve(dir, &manifest.ambience),
        resolve(dir, &manifest.characters),
        resolve(dir, &manifest.new_game),
        resolve(dir, &manifest.phone),
        resolve(dir, &manifest.world_rules),
        resolve(dir, &manifest.presentation),
        resolve(dir, &manifest.tuning),
    ];
    paths.extend(manifest.quests.iter().map(|path| resolve(dir, path)));
    paths.extend(manifest.minigames.iter().map(|path| resolve(dir, path)));
    let fingerprint = fingerprint_files(&paths)?;
    if let Ok(bytes) = std::fs::read(cache_path) {
        if let Ok(cache) = bincode::deserialize::<CompiledCache>(&bytes) {
            if cache.compiler_version == COMPILER_VERSION
                && cache.schema_version == manifest.schema_version
                && cache.fingerprint == fingerprint
            {
                return Ok(cache.config);
            }
        }
    }
    let ambience = read_json(&resolve(dir, &manifest.ambience))?;
    let characters = read_json(&resolve(dir, &manifest.characters))?;
    let new_game = read_json(&resolve(dir, &manifest.new_game))?;
    let phone = read_json(&resolve(dir, &manifest.phone))?;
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
    let cache = CompiledCache {
        compiler_version: COMPILER_VERSION,
        schema_version: manifest.schema_version,
        fingerprint,
        config: config.clone(),
    };
    let bytes =
        bincode::serialize(&cache).map_err(|e| format!("could not encode config cache: {}", e))?;
    if let Some(parent) = cache_path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| format!("{}: {}", parent.display(), e))?;
    }
    let tmp = cache_path.with_extension("bin.tmp");
    std::fs::write(&tmp, bytes)
        .and_then(|_| std::fs::rename(&tmp, cache_path))
        .map_err(|e| format!("{}: {}", cache_path.display(), e))?;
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
    validate_ambience_config(&config.ambience, &mut errors);
    crate::minigame::validate_definitions(
        config.minigames.as_slice(),
        &config.new_game.script_variables,
        &mut errors,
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
    if !(0..=3).contains(&config.new_game.time) {
        errors.push("new_game.json: time must be 0..=3".into());
    }
    if !(0..=6).contains(&config.new_game.day) {
        errors.push("new_game.json: day must be 0..=6".into());
    }
    let start_dir = Path::new("resources/locations")
        .join(&config.new_game.building)
        .join(&config.new_game.location);
    if !start_dir.is_dir() {
        errors.push(format!(
            "new_game.json: starting location does not exist: {}",
            start_dir.display()
        ));
    }
    if config.world_rules.overworld_mode == OverworldMode::Location {
        let overworld_dir = Path::new("resources/locations")
            .join(&config.world_rules.world_building)
            .join(&config.world_rules.world_location);
        if !overworld_dir.is_dir() {
            errors.push(format!(
                "world_rules.json: location-mode overworld does not exist: {}",
                overworld_dir.display()
            ));
        }
    }
    match crate::mapdef::load_map_definition(&config.new_game.map) {
        Err(error) => errors.push(format!(
            "new_game.json: invalid map '{}': {}",
            config.new_game.map, error
        )),
        Ok(map) => {
            for development in map.developments {
                if let Some(variable) = &development.purchase_variable {
                    if !crate::script_ir::is_valid_var_name(variable)
                        || variable != &variable.to_lowercase()
                    {
                        errors.push(format!(
                            "maps/{}.json: development ({},{}) has invalid purchase_variable '{}' (use a lowercase script variable name)",
                            map.name, development.x, development.y, variable
                        ));
                    } else if !config.new_game.script_variables.contains_key(variable) {
                        errors.push(format!(
                            "maps/{}.json: development ({},{}) purchase_variable '{}' must be declared in new_game.json script_variables",
                            map.name, development.x, development.y, variable
                        ));
                    }
                }
                if let Some(variable) = &development.purchase_requires_variable {
                    if !crate::script_ir::is_valid_var_name(variable)
                        || variable != &variable.to_lowercase()
                    {
                        errors.push(format!(
                            "maps/{}.json: development ({},{}) has invalid purchase_requires_variable '{}' (use a lowercase script variable name)",
                            map.name, development.x, development.y, variable
                        ));
                    } else if !config.new_game.script_variables.contains_key(variable) {
                        errors.push(format!(
                            "maps/{}.json: development ({},{}) purchase_requires_variable '{}' must be declared in new_game.json script_variables",
                            map.name, development.x, development.y, variable
                        ));
                    }
                }
                if let Some(message) = &development.purchase_message {
                    if message.sender.trim().is_empty() || message.message.trim().is_empty() {
                        errors.push(format!(
                            "maps/{}.json: development ({},{}) purchase_message needs a non-empty sender and message",
                            map.name, development.x, development.y
                        ));
                    }
                }
                for action in development.allowed_actions {
                    if !["buy", "travel", "build", "sell"].contains(&action.as_str()) {
                        errors.push(format!(
                            "maps/{}.json: development ({},{}) has unknown allowed action '{}'",
                            map.name, development.x, development.y, action
                        ));
                    }
                }
            }
        }
    }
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
    let supported_apps: HashSet<&str> = [
        "bank",
        "messages",
        "calling",
        "gallery",
        "save",
        "progress",
        "date_app",
        "slave_tok",
    ]
    .into_iter()
    .collect();
    for app in config
        .presentation
        .phone_apps
        .iter()
        .chain(config.phone.locked_apps.keys())
    {
        if !supported_apps.contains(app.as_str()) {
            errors.push(format!(
                "phone/presentation config: unavailable app '{}'",
                app
            ));
        }
    }
    if !config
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
            if step.time > 3 {
                errors.push(format!(
                    "quests: quest {}/{} step {} time must be 0..=3",
                    quest.owner, quest.id, step.id
                ));
            }
            if step.required_items.iter().any(|item| item.amount <= 0) {
                errors.push(format!(
                    "quests: quest {}/{} step {} item amounts must be positive",
                    quest.owner, quest.id, step.id
                ));
            }
            let location = Path::new("resources/locations")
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
            let dialogue = step.dialogue.clone().unwrap_or_else(|| {
                format!(
                    "resources/dialogues/quest/{}/{}/{}.txt",
                    quest.owner, quest.id, step.id
                )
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
        if gateway.time.is_some_and(|time| time > 3) {
            errors.push(format!(
                "world_rules.json: gateway {}/{}/{} time must be 0..=3",
                gateway.building, gateway.location, gateway.gateway
            ));
        }
        let location = Path::new("resources/locations")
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
    if config.presentation.logical_width <= 0.0 || config.presentation.logical_height <= 0.0 {
        errors.push("presentation.json: logical dimensions must be positive".into());
    }
    let mut resource_ids = HashSet::new();
    for resource in &config.presentation.resources {
        if !resource_ids.insert(resource.id.as_str()) {
            errors.push(format!(
                "presentation.json: duplicate resource '{}'",
                resource.id
            ));
        }
        validate_asset(&resource.icon, "presentation.json", &mut errors);
        validate_color(
            resource.primary_color,
            &format!("presentation.json: resource '{}' primary", resource.id),
            &mut errors,
        );
        validate_color(
            resource.secondary_color,
            &format!("presentation.json: resource '{}' secondary", resource.id),
            &mut errors,
        );
        validate_reward_randomization(
            &format!("resource '{}'", resource.id),
            resource.random_range,
            resource.chance_curve,
            &mut errors,
        );
    }
    for required in ["money", "elixer"] {
        if !resource_ids.contains(required) {
            errors.push(format!(
                "presentation.json: required resource '{}' is missing",
                required
            ));
        }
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
            &mut errors,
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
        validate_asset(&item.icon, "presentation.json", &mut errors);
    }
    for item in &config.new_game.inventory {
        if !inventory_item_ids.contains(&item.item.trim().to_ascii_lowercase()) {
            errors.push(format!(
                "new_game.json: initial inventory item '{}' has no presentation entry",
                item.item
            ));
        }
    }
    for path in config.presentation.fonts.values() {
        validate_asset(path, "presentation.json", &mut errors);
    }
    for path in config.presentation.dialogue_boxes.values() {
        validate_asset(path, "presentation.json", &mut errors);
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
            validate_asset(path, "presentation.json", &mut errors);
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
        validate_asset(asset, "presentation.json", &mut errors);
    }
    validate_color(
        homepage.background_color,
        "presentation.json: homepage background_color",
        &mut errors,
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
        &mut errors,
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
        validate_color(
            title.color,
            "presentation.json: homepage title",
            &mut errors,
        );
    }
    // A requested video rotation must be resolvable at startup: the directory has to exist and
    // hold at least one .webm, otherwise the home page would have nothing to play.
    if homepage.videos_count > 0 {
        match &homepage.videos_path {
            None => errors.push(
                "presentation.json: homepage videos_count > 0 requires videos_path".into(),
            ),
            Some(path) => {
                let directory = Path::new("resources").join(path.trim_start_matches('/'));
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
            validate_asset(screen.path(), &source, &mut errors);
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
    for asset in [
        &config.presentation.assets.pinned_tile,
        &config.presentation.assets.phone_quick_save,
        &config.presentation.assets.phone_frame,
        &config.presentation.assets.phone_money,
        &config.presentation.assets.phone_home_button,
        &config.presentation.assets.phone_forward_button,
        &config.presentation.assets.phone_back_button,
        &config.presentation.assets.tile_sale,
        &config.presentation.assets.tile_quest,
    ] {
        validate_asset(asset, "presentation.json", &mut errors);
    }
    validate_asset(
        &config.presentation.window.icon,
        "presentation.json",
        &mut errors,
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
    for id in &config.presentation.phone_apps {
        validate_asset(
            &asset(&config.presentation.assets.phone_app_icon_template, id),
            "presentation.json",
            &mut errors,
        );
    }
    let mut stat_ids = HashSet::new();
    for stat in &config.presentation.stats {
        if !stat_ids.insert(stat.id.to_ascii_lowercase()) {
            errors.push(format!("presentation.json: duplicate stat '{}'", stat.id));
        }
        validate_color(
            stat.color,
            &format!("presentation.json: stat '{}'", stat.id),
            &mut errors,
        );
        validate_reward_randomization(
            &format!("stat '{}'", stat.id),
            stat.random_range,
            stat.chance_curve,
            &mut errors,
        );
        validate_asset(
            &asset(
                &config.presentation.assets.stat_icon_template,
                &stat.id.to_lowercase(),
            ),
            "presentation.json",
            &mut errors,
        );
    }
    for required in ["love", "lust", "submissiveness", "energy"] {
        if !stat_ids.contains(required) {
            errors.push(format!(
                "presentation.json: required stat '{}' is missing",
                required
            ));
        }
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
            &mut errors,
        );
    }
    let homepage_actions: HashSet<&str> =
        ["continue", "load", "quit", "none"].into_iter().collect();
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
        validate_asset(&action.icon, "presentation.json", &mut errors);
    }
    for (id, path) in &config.presentation.music.tracks {
        if crate::audio_manager::MusicType::from_config_id(id).is_none() {
            errors.push(format!("presentation.json: unknown music cue '{}'", id));
        }
        validate_asset(path, "presentation.json", &mut errors);
    }
    for required in ["dark", "energetic", "excited", "happy", "sad"] {
        if !config.presentation.music.tracks.contains_key(required) {
            errors.push(format!(
                "presentation.json: music cue '{}' has no track",
                required
            ));
        }
    }
    if crate::audio_manager::MusicType::from_config_id(&config.presentation.music.default).is_none()
    {
        errors.push(format!(
            "presentation.json: unknown default music cue '{}'",
            config.presentation.music.default
        ));
    }
    if !config
        .presentation
        .music
        .tracks
        .contains_key(&config.presentation.music.default)
    {
        errors.push("presentation.json: default music has no track".into());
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
    if !config.presentation.text.saved_status.contains("{name}") {
        errors.push("presentation.json: text.saved_status must contain {name}".into());
    }
    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors.join("\n"))
    }
}

fn validate_ambience_config(config: &AmbienceConfig, errors: &mut Vec<String>) {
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
        let building_dir = Path::new("resources/locations").join(building_id);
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
    errors: &mut Vec<String>,
) {
    for (time, sound) in overrides {
        if *time > 3 {
            errors.push(format!(
                "{}: invalid time '{}' (expected 0..3)",
                source, time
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
    let path = Path::new("resources/sounds").join(relative);
    if !path.is_file() {
        errors.push(format!(
            "{}: referenced sound does not exist: {}",
            source,
            path.display()
        ));
    }
}

fn validate_asset(asset: &str, source: &str, errors: &mut Vec<String>) {
    let relative = asset.trim_start_matches('/');
    let path = Path::new("resources").join(relative);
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

    #[test]
    fn repository_config_compiles_and_cache_is_reusable() {
        let cache = Path::new("target/test_game_config.bin");
        let first = load_or_compile(Path::new(MANIFEST_PATH), cache).unwrap();
        let first_bytes = std::fs::read(cache).unwrap();
        let _: CompiledCache = bincode::deserialize(&first_bytes).unwrap();
        let second = load_or_compile(Path::new(MANIFEST_PATH), cache).unwrap();
        assert_eq!(first.schema_version, second.schema_version);
        assert_eq!(first_bytes, std::fs::read(cache).unwrap());
        assert_eq!(
            first.ambience.sound_for("school", "school_entrance", 0),
            Some("ambient/school/inside_school.wav")
        );
        assert_eq!(
            first.ambience.sound_for("school", "facade", 0),
            Some("ambient/outside_quiet_crowd_car_doors.wav")
        );
        assert_eq!(
            first.ambience.sound_for("hospital", "facade", 0),
            Some("ambient/outside_quiet_crowd_car_doors.wav")
        );
    }

    #[test]
    fn changing_a_referenced_minigame_rebuilds_the_cache() {
        let root = Path::new("target/test_game_config_source");
        let _ = std::fs::remove_dir_all(root);
        std::fs::create_dir_all(root).unwrap();
        for name in [
            "manifest.json",
            "ambience.json",
            "characters.json",
            "new_game.json",
            "phone.json",
            "world_rules.json",
            "presentation.json",
            "tuning.json",
        ] {
            std::fs::copy(Path::new("resources/game").join(name), root.join(name)).unwrap();
        }
        let manifest: GameManifest = read_json(Path::new(MANIFEST_PATH)).unwrap();
        for relative in manifest.quests.iter().chain(manifest.minigames.iter()) {
            let destination = root.join(relative);
            std::fs::create_dir_all(destination.parent().unwrap()).unwrap();
            std::fs::copy(Path::new("resources/game").join(relative), destination).unwrap();
        }
        let cache = Path::new("target/test_changed_game_config.bin");
        load_or_compile(&root.join("manifest.json"), cache).unwrap();
        let before = std::fs::read(cache).unwrap();
        let minigame_path = root.join(&manifest.minigames[0]);
        let mut minigame = std::fs::read_to_string(&minigame_path).unwrap();
        minigame.push('\n');
        std::fs::write(&minigame_path, minigame).unwrap();
        load_or_compile(&root.join("manifest.json"), cache).unwrap();
        assert_ne!(before, std::fs::read(cache).unwrap());
    }

    #[test]
    fn validation_rejects_bad_ids_ranges_and_references() {
        let mut config = load_or_compile(
            Path::new(MANIFEST_PATH),
            Path::new("target/test_validation_config.bin"),
        )
        .unwrap();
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
        let school_ambience = config.ambience.buildings.get_mut("school").unwrap();
        school_ambience.default = Some("../outside.wav".into());
        school_ambience.time_overrides.insert(4, None);
        school_ambience.overrides.push(LocationAmbienceOverride {
            locations: vec!["facade".into()],
            sound: "ambient/outside_quiet_crowd_car_doors.wav".into(),
            time_overrides: HashMap::new(),
        });
        let error = validate(&config).unwrap_err();
        assert!(error.contains("duplicate character id"));
        assert!(error.contains("color components"));
        assert!(error.contains("unknown known_character"));
        assert!(error.contains("time must be 0..=3"));
        assert!(error.contains("unknown owner"));
        assert!(error.contains("height factor 'Bad Factor'"));
        assert!(error.contains("must be greater than zero"));
        assert!(error.contains("random_range"));
        assert!(error.contains("chance_curve"));
        assert!(error.contains("duplicate rarity tier"));
        assert!(error.contains("safe path relative to resources/sounds"));
        assert!(error.contains("invalid time '4'"));
        assert!(error.contains("more than one ambience override"));
    }

    #[test]
    fn ambience_time_overrides_precede_base_sounds_and_can_be_silent() {
        let parsed: AmbienceConfig = serde_json::from_str(
            r#"{"buildings":{"school":{"time_overrides":{"3":null},"overrides":[]}}}"#,
        )
        .unwrap();
        assert_eq!(
            parsed.buildings["school"].time_overrides.get(&3),
            Some(&None)
        );

        let mut config = load_or_compile(
            Path::new(MANIFEST_PATH),
            Path::new("target/test_ambience_time_config.bin"),
        )
        .unwrap()
        .ambience;
        let school = config.buildings.get_mut("school").unwrap();
        school
            .time_overrides
            .insert(3, Some("ambient/outside_quiet_crowd_car_doors.wav".into()));
        school.overrides[0].time_overrides.insert(3, None);

        assert_eq!(
            config.sound_for("school", "school_entrance", 3),
            Some("ambient/outside_quiet_crowd_car_doors.wav")
        );
        assert_eq!(config.sound_for("school", "facade", 3), None);
        assert_eq!(
            config.sound_for("school", "facade", 2),
            Some("ambient/outside_quiet_crowd_car_doors.wav")
        );
    }

    #[test]
    fn new_player_is_seeded_from_the_compiled_config() {
        let config = initialize().unwrap();
        let player = crate::player::default_player();
        assert_eq!(player.building, config.new_game.building);
        assert_eq!(player.location, config.new_game.location);
        assert_eq!(player.player_stats.money, config.new_game.money);
        assert_eq!(
            player
                .inventory
                .iter()
                .map(|item| (item.item.as_str(), item.amount))
                .collect::<Vec<_>>(),
            vec![("apple", 1), ("phone", 1), ("camera", 1)]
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
        assert_eq!(config.world_rules.overworld_mode, OverworldMode::Tilemap);
        assert!(is_tilemap_overworld(&config.world_rules.world_building));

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
}
