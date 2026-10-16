use ggez::event::MouseButton;
use ggez::graphics::{DrawParam, Image, InstanceArray};
use ggez::input::keyboard::{KeyCode, KeyInput, KeyMods};
use ggez::{graphics, Context, GameResult};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet};

use crate::image_cache::ImageCache;
use crate::mapdef::{load_map_definition, DevelopmentSpec, MapDefinition, PurchaseMessageSpec};
use crate::phone_apps::messages::{receive_message, MessageExtras};
use crate::player::Player;
use crate::quests::get_quests_for_map;
use crate::{
    check_image_cache, draw_centralized_text_with_stroke, draw_image_in_grayscale,
    draw_image_with_optional_hover, draw_vertically_centralized_text_with_stroke, GameState,
    GameStateType, Shaders, UIChange,
};
use crate::{
    draw_glass_panel, draw_panel, GlassBackdrop, GlassStyle, HoverGlow, PanelStyle, StrokedText,
};

// async-prefetch every tile texture so entering the map doesn't sync-load them all in the first draw
pub fn prefetch_tile_images(image_cache: &mut ImageCache) {
    if let Ok(definition) = load_map_definition(configured_map_name()) {
        for ty in definition.draw_order {
            image_cache.request(&format!("/tiles/{}.png", ty));
        }
    }
    image_cache.request(&crate::game_config::get().presentation.assets.tile_sale);
    image_cache.request(&crate::game_config::get().presentation.assets.tile_quest);
}

#[derive(PartialEq, Clone, Debug)]
pub enum DevelopedTileOptions {
    Buy,
    Travel,
    Build,
    Sell,
}

impl DevelopedTileOptions {
    fn id(&self) -> &'static str {
        match self {
            Self::Buy => "buy",
            Self::Travel => "travel",
            Self::Build => "build",
            Self::Sell => "sell",
        }
    }
}

fn development_actions() -> Vec<&'static DevelopedTileOptions> {
    crate::game_config::get()
        .presentation
        .development_actions
        .iter()
        .filter_map(|action| match action.id.as_str() {
            "buy" => Some(&DevelopedTileOptions::Buy),
            "travel" => Some(&DevelopedTileOptions::Travel),
            "build" => Some(&DevelopedTileOptions::Build),
            "sell" => Some(&DevelopedTileOptions::Sell),
            _ => None,
        })
        .collect()
}

#[derive(Serialize, Clone, Deserialize)]
pub struct TileSettings {
    pub scale_multiplier: f32,
    pub offset_y: f32,
    pub offset_x: f32,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct PlayerOwnedTile {
    pub tile_level: i32,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct TileDevelopmentInfo {
    // Resource id -> amount the purchase costs.
    pub costs: Vec<(String, i64)>,
    pub upkeep: (i64, i64),
    pub development_time_seconds: f32,
    pub mandated_building: Option<String>,
    pub name: Option<String>,
    pub player_owned: Option<PlayerOwnedTile>,
    pub max_level: i32,
    pub allowed_actions: Vec<String>,
    pub purchase_variable: Option<String>,
    pub purchase_requires_variable: Option<String>,
    pub purchase_blocked_message: Option<String>,
    pub purchase_message: Option<PurchaseMessageSpec>,
}

fn purchase_requirement_met(required_variable: Option<&str>, player: &Player) -> bool {
    required_variable
        .is_none_or(|variable| player.script_variables.get(variable).copied().unwrap_or(0) == 1)
}

pub struct Tile {
    pub tile_type: String,
    pub building_gateway: bool,
    pub blocked_message: Option<String>,
    pub development: Option<TileDevelopmentInfo>,
}

impl Default for TileSettings {
    fn default() -> Self {
        TileSettings {
            scale_multiplier: 1.0,
            offset_y: 0.0,
            offset_x: 0.0,
        }
    }
}

const MIN_TILE_EDIT_STEP_MULTIPLIER: f32 = 0.125;
const MAX_TILE_EDIT_STEP_MULTIPLIER: f32 = 16.0;

fn adjust_tile_edit_step_multiplier(current: f32, keycode: KeyCode) -> Option<f32> {
    match keycode {
        KeyCode::Equals | KeyCode::NumpadAdd => {
            Some((current * 2.0).min(MAX_TILE_EDIT_STEP_MULTIPLIER))
        }
        KeyCode::Minus | KeyCode::NumpadSubtract => {
            Some((current * 0.5).max(MIN_TILE_EDIT_STEP_MULTIPLIER))
        }
        _ => None,
    }
}

fn edit_tile_settings(settings: &mut TileSettings, keycode: KeyCode, step_multiplier: f32) -> bool {
    let scale_step = 0.01 * step_multiplier;
    let move_step = step_multiplier;
    match keycode {
        KeyCode::W => settings.scale_multiplier += scale_step,
        KeyCode::S => {
            settings.scale_multiplier = (settings.scale_multiplier - scale_step).max(0.1);
        }
        KeyCode::Up => settings.offset_y -= move_step,
        KeyCode::Down => settings.offset_y += move_step,
        KeyCode::Left => settings.offset_x -= move_step,
        KeyCode::Right => settings.offset_x += move_step,
        _ => return false,
    }
    true
}

fn edit_tile_type_settings(
    settings_map: &mut HashMap<String, TileSettings>,
    tile_type: &str,
    keycode: KeyCode,
    step_multiplier: f32,
) -> bool {
    if !matches!(
        keycode,
        KeyCode::W | KeyCode::S | KeyCode::Up | KeyCode::Down | KeyCode::Left | KeyCode::Right
    ) {
        return false;
    }

    let settings = settings_map.entry(tile_type.to_string()).or_default();
    edit_tile_settings(settings, keycode, step_multiplier)
}

// Tile screen positions by tile type within one row: (x, y, bounces).
type TileRow = HashMap<String, Vec<(f32, f32, bool)>>;
// (column, row, x, y, label) for the dev overlay.
type DebugTilePosition = (i32, i32, f32, f32, String);

pub struct TileMapConfiguration {
    tile_map_rows: BTreeMap<i32, TileRow>,
    tile_map_type_lookup_rows: BTreeMap<i32, HashMap<i32, Tile>>,
    positions_for_debugging: Vec<DebugTilePosition>,
    // Map geometry, sourced from the loaded MapDefinition (previously module constants).
    tile_width: f32,
    tile_height: f32,
    iso_factor: f32,
    fit_cols: i32,
    fit_rows: i32,
    draw_order: Vec<String>,
    zoom: f32,
    x_position_offset: f32,
    y_position_offset: f32,
    zoom_keycode_pressed: Option<KeyCode>,
    move_vertical_keycode_pressed: Option<KeyCode>,
    move_horizontal_keycode_pressed: Option<KeyCode>,
    hovered_tile: Option<(i32, i32)>,
    tile_settings_map: HashMap<String, TileSettings>,
    bounce_offset: Option<f32>,
    sales_bounce_direction: i8,
    quest_building_map: HashMap<String, (String, f32, f32)>,
}

impl TileMapConfiguration {
    // Vertical distance between rows in world pixels (isometric flattening).
    fn row_pitch(&self) -> f32 {
        self.tile_height * self.iso_factor
    }
    // Map size in world pixels used for fit-to-screen and camera clamping.
    fn fit_width(&self) -> f32 {
        self.fit_cols as f32 * self.tile_width
    }
    fn fit_height(&self) -> f32 {
        self.fit_rows as f32 * self.row_pitch()
    }
}

pub struct TileMenuState {
    pub tile_menu_item_locations: Vec<(f32, f32, f32, f32, DevelopedTileOptions)>,
    pub hovered_menu_item: Option<DevelopedTileOptions>,
    pub enabled_development_actions: Vec<&'static DevelopedTileOptions>,
    pub submenu_button_location: Option<(f32, f32, f32, f32)>,
    pub submenu_button_hover: bool,
}

// Add these fields to WorldState
pub struct TileMapState {
    dirty: bool,
    transition_to_state: Option<GameStateType>,
    tile_map_configuration: TileMapConfiguration,
    // Night overrides are optional. Remember misses so a map containing only day artwork does not
    // retry the same failed filesystem loads every frame.
    unavailable_night_tiles: HashSet<String>,
    displayed_message: Option<String>,
    selected_tile: Option<(i32, i32)>,
    tile_menu_state: TileMenuState,
    tile_edit_step_multiplier: f32,
}

// Update the new function
impl TileMapState {
    pub fn new(_ctx: &mut Context, player: &Player) -> GameResult<TileMapState> {
        let map_name = configured_map_name();
        let definition = load_map_definition(map_name).map_err(ggez::GameError::CustomError)?;
        let tile_map_configuration = build_tilemap_configuration(&definition, player)
            .map_err(ggez::GameError::CustomError)?;
        Ok(TileMapState {
            dirty: true,
            transition_to_state: None,
            tile_map_configuration,
            unavailable_night_tiles: HashSet::new(),
            displayed_message: None,
            selected_tile: None,
            tile_menu_state: TileMenuState {
                tile_menu_item_locations: Vec::new(),
                hovered_menu_item: None,
                enabled_development_actions: Vec::new(),
                submenu_button_location: None,
                submenu_button_hover: false,
            },
            tile_edit_step_multiplier: 1.0,
        })
    }

    pub(crate) fn tile_edit_step_multiplier(&self) -> f32 {
        self.tile_edit_step_multiplier
    }

    // Load a different map by name (resources/maps/<name>.json) and reset the camera/selection.
    pub fn load_map(&mut self, name: &str, player: &Player) -> Result<(), String> {
        let def = load_map_definition(name)?;
        self.tile_map_configuration = build_tilemap_configuration(&def, player)?;
        self.unavailable_night_tiles.clear();
        self.selected_tile = None;
        self.tile_menu_state.tile_menu_item_locations.clear();
        self.tile_menu_state.hovered_menu_item = None;
        self.tile_menu_state.submenu_button_location = None;
        self.dirty = true;
        Ok(())
    }

    fn clamp_tilemap_camera_to_view(&mut self, ctx: &Context) {
        // Compute current viewport
        let window_size = ctx.gfx.window().inner_size();
        let window_width = window_size.width as f32;
        let window_height = window_size.height as f32;
        let (viewport_width, viewport_height, _ox, _oy) =
            self.get_scaled_dimensions(window_width, window_height);

        // Base scale (fits whole map with letterboxing)
        let map_w = self.tile_map_configuration.fit_width();
        let map_h = (1 + self.tile_map_configuration.fit_rows) as f32
            * self.tile_map_configuration.row_pitch();
        let base_scale_x = viewport_width / map_w;
        let base_scale_y = viewport_height / map_h;
        let base_scale = base_scale_x.min(base_scale_y);

        let zoom = self.tile_map_configuration.zoom;
        // At zoom 1.0, lock camera to origin.
        if zoom <= 1.0 {
            self.tile_map_configuration.x_position_offset = 0.0;
            self.tile_map_configuration.y_position_offset = 0.0;
            return;
        }

        let eff_scale = base_scale * zoom;

        // Visible window size in "world pixels"
        let view_w_world = viewport_width / eff_scale;
        let view_h_world = viewport_height / eff_scale;

        // How much world remains to pan after zoom-in (never negative)
        let max_pan_world_x = (map_w - view_w_world).max(0.0);
        let max_pan_world_y = (map_h - view_h_world).max(0.0);

        // Convert to tile units for our x/y offsets
        let max_cam_x_tiles = max_pan_world_x / self.tile_map_configuration.tile_width;
        let max_cam_y_tiles = max_pan_world_y / self.tile_map_configuration.row_pitch();

        self.tile_map_configuration.x_position_offset = self
            .tile_map_configuration
            .x_position_offset
            .clamp(0.0, max_cam_x_tiles);
        self.tile_map_configuration.y_position_offset = self
            .tile_map_configuration
            .y_position_offset
            .clamp(0.0, max_cam_y_tiles);
    }

    fn set_tilemap_zoom_about_pointer(&mut self, ctx: &Context, new_zoom: f32) {
        let window_size = ctx.gfx.window().inner_size();
        let window_width = window_size.width as f32;
        let window_height = window_size.height as f32;
        let (viewport_width, viewport_height, offset_x, offset_y) =
            self.get_scaled_dimensions(window_width, window_height);

        // Map size in "world pixels"
        let map_w = self.tile_map_configuration.fit_width();
        let map_h = self.tile_map_configuration.fit_height();

        // Base scale that fits the map into the viewport
        let base_scale = (viewport_width / map_w).min(viewport_height / map_h);

        let old_zoom = self.tile_map_configuration.zoom;
        let clamped_new_zoom = new_zoom.clamp(1.0, 5.0);
        if (clamped_new_zoom - old_zoom).abs() < f32::EPSILON {
            return;
        }

        let eff_before = base_scale * old_zoom;
        let eff_after = base_scale * clamped_new_zoom;

        // Focal screen point: mouse if inside the viewport, else center
        let mpos = ctx.mouse.position();
        let inside = mpos.x >= offset_x
            && mpos.x <= offset_x + viewport_width
            && mpos.y >= offset_y
            && mpos.y <= offset_y + viewport_height;
        let focus_sx = if inside {
            mpos.x
        } else {
            offset_x + viewport_width * 0.5
        };
        let focus_sy = if inside {
            mpos.y
        } else {
            offset_y + viewport_height * 0.5
        };

        // Current camera in world-pixels
        let cam_px =
            self.tile_map_configuration.x_position_offset * self.tile_map_configuration.tile_width;
        let cam_py =
            self.tile_map_configuration.y_position_offset * self.tile_map_configuration.row_pitch();

        // World coords under the focal point before zoom
        let world_fx = cam_px + (focus_sx - offset_x) / eff_before;
        let world_fy = cam_py + (focus_sy - offset_y) / eff_before;

        // New camera so the same world point remains under the focal point after zoom
        let new_cam_px = world_fx - (focus_sx - offset_x) / eff_after;
        let new_cam_py = world_fy - (focus_sy - offset_y) / eff_after;

        // Store camera as tile offsets
        self.tile_map_configuration.x_position_offset =
            new_cam_px / self.tile_map_configuration.tile_width;
        self.tile_map_configuration.y_position_offset =
            new_cam_py / self.tile_map_configuration.row_pitch();
        self.tile_map_configuration.zoom = clamped_new_zoom;

        // // Keep within bounds
        // self.clamp_tilemap_camera_to_view(ctx);
        // self.dirty = true;
    }

    fn draw_selected_menu(
        &mut self,
        ctx: &mut Context,
        canvas: &mut graphics::Canvas,
        shaders: &Shaders,
        image_cache: &mut ImageCache,
        glass: &GlassBackdrop,
        // The selected tile's screen position, and the zoom-adjusted UI scale.
        ([px, py], eff_scale): ([f32; 2], f32),
    ) -> GameResult {
        // Draw a simple menu box above the selected tile
        if let Some((x, y)) = self.selected_tile {
            if let Some(tile_row) = self
                .tile_map_configuration
                .tile_map_type_lookup_rows
                .get(&y)
            {
                if let Some(tile) = tile_row.get(&x) {
                    if let Some(development) = &tile.development {
                        let menu_height = 400.0 * eff_scale;
                        let menu_height_padding = menu_height * 0.08;

                        // Each action renders as a button: a rounded backplate with the icon on
                        // top and a small caption underneath.
                        let button_h = menu_height - 2.0 * menu_height_padding;
                        let button_w = button_h * 0.95;
                        let icon_side = button_h * 0.62;
                        let icon_scale = icon_side / 512.0;

                        let menu_width_padding = menu_height * 0.1;
                        let configured_actions = development_actions();
                        let menu_width = (button_w + menu_width_padding)
                            * configured_actions.len() as f32
                            + menu_width_padding;

                        let menu_x = px + 150.0 * eff_scale;
                        let menu_y = py - 500.0 * eff_scale;
                        let draw_submenu = self.tile_menu_state.hovered_menu_item.is_some()
                            && self.tile_menu_state.enabled_development_actions.contains(
                                &self.tile_menu_state.hovered_menu_item.as_ref().unwrap(),
                            );

                        let info_menu_rect = graphics::Rect::new(
                            menu_x,
                            if draw_submenu {
                                menu_y - menu_height - menu_height_padding
                            } else {
                                menu_y
                            },
                            menu_width,
                            if draw_submenu {
                                menu_height * 2.0 + menu_height_padding
                            } else {
                                menu_height
                            },
                        );
                        let mut glass_style = GlassStyle::frosted(
                            graphics::Color::new(0.34, 0.10, 0.40, 0.42),
                            graphics::Color::new(0.13, 0.03, 0.22, 0.60),
                        );
                        glass_style.blur = 14.0;
                        draw_glass_panel(
                            ctx,
                            canvas,
                            image_cache,
                            glass,
                            info_menu_rect,
                            24.0 * eff_scale,
                            &glass_style,
                        )?;

                        if draw_submenu {
                            let submenu_x = menu_x + menu_width_padding;
                            let submenu_y = menu_y - menu_height;
                            let submenu_width = menu_width - 2.0 * menu_width_padding;

                            let submenu_rect = graphics::Rect::new(
                                submenu_x,
                                submenu_y,
                                submenu_width,
                                menu_height,
                            );
                            let mut submenu_glass_style = GlassStyle::frosted(
                                graphics::Color::new(0.42, 0.14, 0.50, 0.40),
                                graphics::Color::new(0.18, 0.05, 0.28, 0.58),
                            );
                            submenu_glass_style.blur = 14.0;
                            draw_glass_panel(
                                ctx,
                                canvas,
                                image_cache,
                                glass,
                                submenu_rect,
                                24.0 * eff_scale,
                                &submenu_glass_style,
                            )?;

                            let action_id = self
                                .tile_menu_state
                                .hovered_menu_item
                                .as_ref()
                                .unwrap()
                                .id();
                            let submenu_title = crate::game_config::development_action(action_id)
                                .label_prefix
                                .clone();
                            let empty_land = crate::ui_text::get("empty_land");
                            let location_name =
                                development.name.as_deref().unwrap_or(empty_land.as_str());

                            draw_centralized_text_with_stroke(
                                ctx,
                                canvas,
                                &(submenu_title + location_name),
                                StrokedText::new(
                                    "HostGroteskBoldExtra",
                                    100.0 * eff_scale,
                                    graphics::Color::new(1.0, 1.0, 1.0, 1.0),
                                    graphics::Color::new(0.16, 0.05, 0.20, 1.0),
                                ),
                                [
                                    submenu_x + submenu_width * 0.5,
                                    submenu_y + menu_height * 0.05,
                                ],
                            )?;

                            // Thin divider between the title and the action content.
                            let divider = graphics::Mesh::new_rectangle(
                                ctx,
                                graphics::DrawMode::fill(),
                                graphics::Rect::new(
                                    submenu_x + menu_width_padding,
                                    submenu_y + menu_height * 0.34,
                                    submenu_width - 2.0 * menu_width_padding,
                                    2.5 * eff_scale,
                                ),
                                graphics::Color::new(1.0, 1.0, 1.0, 0.28),
                            )?;
                            canvas.draw(&divider, DrawParam::default());

                            match self.tile_menu_state.hovered_menu_item.as_ref().unwrap() {
                                DevelopedTileOptions::Buy => {
                                    // One price chip per resource the purchase costs.
                                    let currencies: Vec<_> = development
                                        .costs
                                        .iter()
                                        .filter(|(_, amount)| *amount > 0)
                                        .filter_map(|(id, amount)| {
                                            let resource = crate::game_config::find_resource(id)?;
                                            Some((
                                                resource.icon.as_str(),
                                                graphics::Color::from(resource.primary_color),
                                                graphics::Color::from(resource.secondary_color),
                                                format!("{}{}", resource.symbol, amount),
                                            ))
                                        })
                                        .collect();

                                    let rect_width = (submenu_width
                                        - menu_width_padding * (1.0 + currencies.len() as f32))
                                        / currencies.len().max(1) as f32;
                                    let rect_height = menu_height * 0.42;
                                    let rect_y = submenu_y + menu_height * 0.47;

                                    // Confirm button: a glossy plate that holds the price chips.
                                    let confirm_rect = graphics::Rect::new(
                                        submenu_x + menu_width_padding * 0.5,
                                        rect_y - menu_height_padding * 0.5,
                                        submenu_width - menu_width_padding,
                                        rect_height + menu_height_padding,
                                    );
                                    let mut confirm_style = PanelStyle::glossy(
                                        if self.tile_menu_state.submenu_button_hover {
                                            graphics::Color::new(1.0, 0.97, 0.86, 0.98)
                                        } else {
                                            graphics::Color::new(1.0, 1.0, 1.0, 0.82)
                                        },
                                        if self.tile_menu_state.submenu_button_hover {
                                            graphics::Color::new(1.0, 0.78, 0.30, 1.0)
                                        } else {
                                            graphics::Color::new(0.35, 0.14, 0.42, 0.90)
                                        },
                                    );
                                    confirm_style.border_width = 4.0 * eff_scale;
                                    confirm_style.shadow_offset = 6.0 * eff_scale;
                                    draw_panel(
                                        ctx,
                                        canvas,
                                        confirm_rect,
                                        confirm_rect.h * 0.28,
                                        &confirm_style,
                                    )?;

                                    let submenu_btn = (
                                        confirm_rect.x,
                                        confirm_rect.x + confirm_rect.w,
                                        confirm_rect.y,
                                        confirm_rect.y + confirm_rect.h,
                                    );
                                    self.tile_menu_state.submenu_button_location =
                                        Some(submenu_btn);
                                    crate::interaction::register("tile_menu:confirm", confirm_rect);

                                    for (i, (icon_path, colour, secondary_colour, cost)) in
                                        currencies.iter().enumerate()
                                    {
                                        let chip_x = submenu_x
                                            + menu_width_padding
                                            + i as f32 * (rect_width + menu_width_padding);
                                        let chip_rect = graphics::Rect::new(
                                            chip_x,
                                            rect_y,
                                            rect_width,
                                            rect_height,
                                        );
                                        let chip = graphics::Mesh::new_rounded_rectangle(
                                            ctx,
                                            graphics::DrawMode::fill(),
                                            chip_rect,
                                            rect_height * 0.24,
                                            *colour,
                                        )?;
                                        canvas.draw(&chip, DrawParam::default());

                                        let chip_stroke = graphics::Mesh::new_rounded_rectangle(
                                            ctx,
                                            graphics::DrawMode::Stroke(
                                                graphics::StrokeOptions::default()
                                                    .with_line_width(6.0 * eff_scale),
                                            ),
                                            chip_rect,
                                            rect_height * 0.24,
                                            *secondary_colour,
                                        )?;
                                        canvas.draw(&chip_stroke, DrawParam::default());

                                        let money_icon =
                                            check_image_cache(image_cache, ctx, icon_path)?;
                                        let money_icon_scale =
                                            (0.78 * rect_height) / money_icon.height() as f32;
                                        let x_icon = chip_x + rect_height * 0.12;
                                        let y_icon = rect_y
                                            + (rect_height
                                                - money_icon.height() as f32 * money_icon_scale)
                                                * 0.5;
                                        canvas.draw(
                                            money_icon,
                                            DrawParam::default()
                                                .dest([x_icon, y_icon])
                                                .scale([money_icon_scale, money_icon_scale]),
                                        );

                                        draw_vertically_centralized_text_with_stroke(
                                            ctx,
                                            canvas,
                                            cost,
                                            StrokedText {
                                                font: "HostGroteskBoldRegular",
                                                size: 110.0 * eff_scale,
                                                stroke: 5.0 * eff_scale,
                                                fill: graphics::Color::new(0.08, 0.04, 0.10, 1.0),
                                                outline: graphics::Color::new(1.0, 1.0, 1.0, 0.85),
                                            },
                                            [
                                                x_icon
                                                    + money_icon.width() as f32 * money_icon_scale
                                                    + rect_height * 0.14,
                                                rect_y + rect_height * 0.5,
                                            ],
                                        )?;
                                    }
                                }
                                DevelopedTileOptions::Travel => {
                                    draw_centralized_text_with_stroke(
                                        ctx,
                                        canvas,
                                        location_name,
                                        StrokedText::new(
                                            "HostGroteskBoldRegular",
                                            120.0 * eff_scale,
                                            graphics::Color::new(1.0, 1.0, 1.0, 1.0),
                                            graphics::Color::new(0.16, 0.05, 0.20, 1.0),
                                        ),
                                        [
                                            submenu_x + submenu_width * 0.5,
                                            submenu_y + menu_height * 0.5,
                                        ],
                                    )?;
                                }
                                _ => {
                                    // Other submenu options can be handled here
                                }
                            }
                        }

                        let mut tile_menu_map: Vec<(f32, f32, f32, f32, DevelopedTileOptions)> =
                            Vec::new();

                        for (i, action) in configured_actions.iter().enumerate() {
                            let action_config = crate::game_config::development_action(action.id());
                            let icon = check_image_cache(image_cache, ctx, &action_config.icon)?;
                            let enabled = self
                                .tile_menu_state
                                .enabled_development_actions
                                .contains(action);
                            let hovered = enabled
                                && self.tile_menu_state.hovered_menu_item.as_ref() == Some(*action);

                            let button_x = menu_x
                                + menu_width_padding
                                + i as f32 * (button_w + menu_width_padding);
                            let button_y = menu_y + menu_height_padding;
                            let button_rect =
                                graphics::Rect::new(button_x, button_y, button_w, button_h);

                            // Backplate: subtle glass chip, brighter with a warm border on hover,
                            // dimmed for unavailable actions.
                            let backplate = graphics::Mesh::new_rounded_rectangle(
                                ctx,
                                graphics::DrawMode::fill(),
                                button_rect,
                                18.0 * eff_scale,
                                if !enabled {
                                    graphics::Color::new(0.05, 0.02, 0.08, 0.30)
                                } else if hovered {
                                    graphics::Color::new(1.0, 1.0, 1.0, 0.28)
                                } else {
                                    graphics::Color::new(1.0, 1.0, 1.0, 0.12)
                                },
                            )?;
                            canvas.draw(&backplate, DrawParam::default());
                            let backplate_border = graphics::Mesh::new_rounded_rectangle(
                                ctx,
                                graphics::DrawMode::Stroke(
                                    graphics::StrokeOptions::default()
                                        .with_line_width(4.0 * eff_scale),
                                ),
                                button_rect,
                                18.0 * eff_scale,
                                if !enabled {
                                    graphics::Color::new(1.0, 1.0, 1.0, 0.10)
                                } else if hovered {
                                    graphics::Color::new(1.0, 0.78, 0.30, 0.95)
                                } else {
                                    graphics::Color::new(1.0, 1.0, 1.0, 0.35)
                                },
                            )?;
                            canvas.draw(&backplate_border, DrawParam::default());

                            let icon_x = button_x + (button_w - icon_side) * 0.5;
                            let icon_y = button_y + button_h * 0.09;
                            if !enabled {
                                draw_image_in_grayscale(
                                    canvas,
                                    &shaders.grayscale_shader,
                                    icon,
                                    icon_scale,
                                    icon_scale,
                                    icon_x,
                                    icon_y,
                                )?;
                            } else {
                                draw_image_with_optional_hover(
                                    canvas,
                                    &shaders.glow_shader,
                                    icon,
                                    [icon_scale, icon_scale],
                                    [icon_x, icon_y],
                                    hovered,
                                    HoverGlow {
                                        size: 50.0 * icon_scale,
                                        base: graphics::Color::new(1.0, 1.0, 1.0, 1.0),
                                        hover: graphics::Color::new(1.2, 1.2, 1.2, 1.0),
                                    },
                                );
                            }

                            let label = if action_config.label.is_empty() {
                                action_config.label_prefix.trim().to_string()
                            } else {
                                action_config.label.clone()
                            };
                            draw_centralized_text_with_stroke(
                                ctx,
                                canvas,
                                &label,
                                StrokedText::new(
                                    "HostGroteskBoldRegular",
                                    button_h * 0.17,
                                    if enabled {
                                        graphics::Color::new(1.0, 1.0, 1.0, 1.0)
                                    } else {
                                        graphics::Color::new(0.75, 0.75, 0.78, 0.80)
                                    },
                                    graphics::Color::new(0.14, 0.04, 0.18, 1.0),
                                ),
                                [button_x + button_w * 0.5, button_y + button_h * 0.745],
                            )?;

                            tile_menu_map.push((
                                button_x,
                                button_x + button_w,
                                button_y,
                                button_y + button_h,
                                (*action).clone(),
                            ));

                            // Register enabled actions as interaction owners (the click handler
                            // already dispatches by these coords; this exposes them to dev api).
                            if enabled {
                                crate::interaction::register(
                                    format!("tile_menu:{}", action.id()),
                                    button_rect,
                                );
                            }
                        }
                        self.tile_menu_state.tile_menu_item_locations = tile_menu_map;
                    }
                }
            }
        }

        Ok(())
    }

    // Resolve the tile (tx, ty) under a screen point via the staggered-diamond picker. Shared by
    // hover (mouse_motion) and click dispatch so real and dev-api clicks land on the same tile.
    fn tile_at_screen(&self, ctx: &Context, x: f32, y: f32) -> Option<(i32, i32)> {
        let window_size = ctx.gfx.window().inner_size();
        let (viewport_width, viewport_height, offset_x, offset_y) =
            self.get_scaled_dimensions(window_size.width as f32, window_size.height as f32);

        let scale_x = viewport_width / self.tile_map_configuration.fit_width();
        let scale_y = viewport_height / self.tile_map_configuration.fit_height();
        let scale = scale_x.min(scale_y);
        let eff_scale = scale * self.tile_map_configuration.zoom;

        let cam_x_tiles = self.tile_map_configuration.x_position_offset;
        let cam_y_tiles = self.tile_map_configuration.y_position_offset;

        // Convert screen -> world pixel space (the same space used in draw before scaling).
        // Note: pick uses a slightly taller diamond (0.4) than the draw row pitch (iso_factor).
        let tile_w = self.tile_map_configuration.tile_width;
        let tile_h = self.tile_map_configuration.tile_height * 0.4;

        let world_x = ((x - offset_x) / eff_scale) + cam_x_tiles * tile_w;
        let world_y = ((y - offset_y) / eff_scale) + cam_y_tiles * tile_h;

        // Initial coarse guess
        let ty0 = (world_y / tile_h).floor() as i32;
        let row_even0 = ty0 % 2 == 0;
        let row_shift0 = if row_even0 { 0.5 } else { 0.0 };
        let tx0 = (world_x / tile_w - row_shift0).floor() as i32;

        // Helper: test if world point lies in the diamond of (tx,ty)
        let point_in_diamond = |wx: f32, wy: f32, tx: i32, ty: i32| {
            let even = ty % 2 == 0;
            let shift = if even { 0.5 } else { 0.0 };
            let box_left = (tx as f32 + shift) * tile_w;
            let box_top = (ty as f32) * tile_h;
            let local_x = wx - box_left;
            let local_y = wy - box_top;
            if local_x < 0.0 || local_x > tile_w || local_y < 0.0 || local_y > tile_h {
                return false;
            }
            let half_w = tile_w * 0.5;
            let half_h = tile_h * 0.5;
            let dxn = (local_x - half_w) / half_w;
            let dyn_ = (local_y - half_h) / half_h;
            dxn.abs() + dyn_.abs() <= 1.0
        };

        // Candidate tiles: self + 6 neighbors (diamond adjacency in this staggered layout)
        let mut candidates: Vec<(i32, i32)> = Vec::with_capacity(7);
        candidates.push((tx0, ty0)); // self
        candidates.push((tx0 - 1, ty0));
        candidates.push((tx0 + 1, ty0));

        let even0 = ty0 % 2 == 0;
        if even0 {
            candidates.push((tx0 - 1, ty0 - 1));
            candidates.push((tx0, ty0 - 1));
        } else {
            candidates.push((tx0, ty0 - 1));
            candidates.push((tx0 + 1, ty0 - 1));
        }
        if even0 {
            candidates.push((tx0 - 1, ty0 + 1));
            candidates.push((tx0, ty0 + 1));
        } else {
            candidates.push((tx0, ty0 + 1));
            candidates.push((tx0 + 1, ty0 + 1));
        }

        // Find containing diamond
        for (cx, cy) in candidates.clone() {
            if point_in_diamond(world_x, world_y, cx, cy) {
                return Some((cx, cy));
            }
        }

        // Fallback: nearest center if none matched (edge overshoot)
        let mut best = (tx0, ty0);
        let mut best_d2 = f32::MAX;
        for (cx, cy) in candidates {
            let even = cy % 2 == 0;
            let shift = if even { 0.5 } else { 0.0 };
            let center_x = (cx as f32 + shift + 0.5) * tile_w;
            let center_y = (cy as f32 + 0.5) * tile_h;
            let dx = world_x - center_x;
            let dy = world_y - center_y;
            let d2 = dx * dx + dy * dy;
            if d2 < best_d2 {
                best_d2 = d2;
                best = (cx, cy);
            }
        }
        Some(best)
    }

    // Screen center of a tile (tx, ty), inverse of the picker's mapping. Used to register a
    // clickable owner rect over gateway/development tiles for the dev API.
    fn tile_screen_center(&self, ctx: &Context, tx: i32, ty: i32) -> (f32, f32, f32) {
        let window_size = ctx.gfx.window().inner_size();
        let (viewport_width, viewport_height, offset_x, offset_y) =
            self.get_scaled_dimensions(window_size.width as f32, window_size.height as f32);
        let scale_x = viewport_width / self.tile_map_configuration.fit_width();
        let scale_y = viewport_height / self.tile_map_configuration.fit_height();
        let eff_scale = scale_x.min(scale_y) * self.tile_map_configuration.zoom;
        let tile_w = self.tile_map_configuration.tile_width;
        let tile_h = self.tile_map_configuration.tile_height * 0.4;
        let cam_x_tiles = self.tile_map_configuration.x_position_offset;
        let cam_y_tiles = self.tile_map_configuration.y_position_offset;
        let shift = if ty % 2 == 0 { 0.5 } else { 0.0 };
        let center_wx = (tx as f32 + shift + 0.5) * tile_w;
        let center_wy = (ty as f32 + 0.5) * tile_h;
        let sx = offset_x + (center_wx - cam_x_tiles * tile_w) * eff_scale;
        let sy = offset_y + (center_wy - cam_y_tiles * tile_h) * eff_scale;
        (sx, sy, tile_w * 0.4 * eff_scale)
    }
}

impl GameState for TileMapState {
    fn update(&mut self, ctx: &mut Context, _player: &mut Player) -> GameResult {
        let mut dirty = false;

        if let Some(keycode) = self.tile_map_configuration.zoom_keycode_pressed {
            match keycode {
                KeyCode::W => {
                    let new_zoom =
                        self.tile_map_configuration.zoom + ctx.time.delta().as_secs_f32();

                    self.set_tilemap_zoom_about_pointer(ctx, new_zoom);
                }
                KeyCode::S => {
                    let new_zoom =
                        self.tile_map_configuration.zoom - ctx.time.delta().as_secs_f32();

                    self.set_tilemap_zoom_about_pointer(ctx, new_zoom);
                }
                _ => {}
            }
            dirty = true;
        }

        if let Some(keycode) = self.tile_map_configuration.move_horizontal_keycode_pressed {
            match keycode {
                KeyCode::Left => {
                    self.tile_map_configuration.x_position_offset -=
                        2.0 * ctx.time.delta().as_secs_f32();
                }
                KeyCode::Right => {
                    self.tile_map_configuration.x_position_offset +=
                        2.0 * ctx.time.delta().as_secs_f32();
                }
                KeyCode::A => {
                    self.tile_map_configuration.x_position_offset -=
                        2.0 * ctx.time.delta().as_secs_f32();
                }
                KeyCode::D => {
                    self.tile_map_configuration.x_position_offset +=
                        2.0 * ctx.time.delta().as_secs_f32();
                }
                _ => {}
            }
            dirty = true;
        }
        if let Some(keycode) = self.tile_map_configuration.move_vertical_keycode_pressed {
            match keycode {
                KeyCode::Up => {
                    self.tile_map_configuration.y_position_offset -=
                        3.0 * ctx.time.delta().as_secs_f32();
                }
                KeyCode::Down => {
                    self.tile_map_configuration.y_position_offset +=
                        3.0 * ctx.time.delta().as_secs_f32();
                }
                _ => {}
            }
            dirty = true;
        }

        if let Some(offset) = self.tile_map_configuration.bounce_offset {
            if offset >= 0.5 && self.tile_map_configuration.sales_bounce_direction == 1 {
                self.tile_map_configuration.sales_bounce_direction = -1;
            } else if offset <= 0.0 && self.tile_map_configuration.sales_bounce_direction == -1 {
                self.tile_map_configuration.sales_bounce_direction = 1;
            }

            let delta = 0.5
                * ctx.time.delta().as_secs_f32()
                * (self.tile_map_configuration.sales_bounce_direction as f32);
            self.tile_map_configuration.bounce_offset = Some(offset + delta);
            dirty = true;
        }

        if dirty {
            self.dirty = true;
            self.clamp_tilemap_camera_to_view(ctx);
            log::trace!(
                "Tile map zoom level: {}, offsets: {}, {}",
                self.tile_map_configuration.zoom,
                self.tile_map_configuration.x_position_offset,
                self.tile_map_configuration.y_position_offset
            );
        }

        Ok(())
    }

    fn draw(
        &mut self,
        ctx: &mut Context,
        canvas: &mut graphics::Canvas,
        image_cache: &mut ImageCache,
        player: &mut Player,
        shaders: &Shaders,
    ) -> GameResult {
        let window_size = ctx.gfx.window().inner_size();
        let window_width = window_size.width as f32;
        let window_height = window_size.height as f32;

        let (viewport_width, viewport_height, offset_x, offset_y) =
            self.get_scaled_dimensions(window_width, window_height);

        let _ = canvas.set_scissor_rect(graphics::Rect::new(
            offset_x,
            offset_y,
            viewport_width,
            viewport_height,
        ));

        let tile_width = self.tile_map_configuration.tile_width;
        let row_pitch = self.tile_map_configuration.row_pitch();
        let scale_x = viewport_width / self.tile_map_configuration.fit_width();
        let scale_y = viewport_height / self.tile_map_configuration.fit_height();
        let scale = scale_x.min(scale_y);

        let eff_scale = scale * self.tile_map_configuration.zoom;
        let cam_x_tiles = self.tile_map_configuration.x_position_offset; // in tile-units
        let cam_y_tiles = self.tile_map_configuration.y_position_offset; // in tile-units

        let draw_order = self.tile_map_configuration.draw_order.clone();

        // Register interaction owners for the interesting tiles — building gateways (travel) and
        // development plots (open the buy/build menu) — so the dev API can list and click them.
        // Regular grass/road tiles aren't registered (hundreds of them, and not clickable actions).
        for (ty, row) in &self.tile_map_configuration.tile_map_type_lookup_rows {
            for (tx, tile) in row {
                let id = if tile.building_gateway {
                    Some(format!("tile:{}", tile.tile_type))
                } else if tile.development.is_some() {
                    Some(format!("tile:dev_{}_{}", tx, ty))
                } else {
                    None
                };
                if let Some(id) = id {
                    let (sx, sy, half) = self.tile_screen_center(ctx, *tx, *ty);
                    crate::interaction::register(
                        id,
                        graphics::Rect::new(sx - half, sy - half, half * 2.0, half * 2.0),
                    );
                }
            }
        }

        // Cache tile images per type once. Outside the default art, an optional
        // `<type>_<variant>.png` is used as-is; otherwise the regular texture is passed through
        // the shared night shader.
        let art = crate::game_config::time_period_art(player.time);
        let night = art != "default";
        let mut tile_images: HashMap<String, (Image, bool)> = HashMap::new();
        for ty in &draw_order {
            if night && !self.unavailable_night_tiles.contains(ty) {
                let night_path = format!("/tiles/{}_{}.png", ty, art);
                if let Some(img) = image_cache.try_get_or_load(ctx, &night_path) {
                    tile_images.insert(ty.clone(), (img.clone(), false));
                    continue;
                }
                self.unavailable_night_tiles.insert(ty.clone());
            }

            if let Ok(img) = check_image_cache(image_cache, ctx, &format!("/tiles/{}.png", ty)) {
                tile_images.insert(ty.clone(), (img.clone(), night));
            }
        }

        let sale_image = check_image_cache(
            image_cache,
            ctx,
            &crate::game_config::get().presentation.assets.tile_sale,
        )?;
        let sale_image_width = sale_image.width() as f32 * eff_scale;
        let sales_offset = self.tile_map_configuration.bounce_offset.unwrap_or(0.0);
        let sale_image_height = (sale_image.height() as f32 * (1.0 + sales_offset)) * eff_scale;

        let mut tiles_for_sale_batch = InstanceArray::new(ctx, sale_image.clone());

        // Capture the map into an offscreen image so the selected-tile menu can render as frosted
        // glass sampling it. Clearing to transparent keeps the capture+blit identical to drawing
        // the map straight to the frame (gaps show the prior frame, as before).
        let win = ctx.gfx.window().inner_size();
        let resolution = (win.width as f32, win.height as f32);
        let scene_img = image_cache.acquire_render_target(ctx, win.width, win.height);
        let mut scene_canvas = graphics::Canvas::from_image(
            ctx,
            scene_img.clone(),
            Some(graphics::Color::new(0.0, 0.0, 0.0, 0.0)),
        );

        let mut selected_tile: Option<(f32, f32)> = None;
        {
            let canvas = &mut scene_canvas;
            // Draw row by row to preserve vertical layering
            for (_row, type_map) in self.tile_map_configuration.tile_map_rows.iter() {
                for tile_type in &draw_order {
                    if let Some(list) = type_map.get(tile_type) {
                        if let Some((tile_img, use_night_shader)) = tile_images.get(tile_type) {
                            let settings = get_tile_settings_for_tile_type(
                                tile_type,
                                &self.tile_map_configuration.tile_settings_map,
                            );
                            let mut batch = InstanceArray::new(ctx, tile_img.clone());

                            if *use_night_shader {
                                canvas.set_shader(&shaders.tile_night_shader);
                            }

                            for &(x, y, development) in list {
                                // x and y are in tile-units; x may include +0.5 on even rows (pointy/offset grid)
                                // Apply camera (subtract cam_*), then convert to pixels and apply zoom.
                                let px = offset_x
                                    + (((x - cam_x_tiles) * tile_width) + settings.offset_x)
                                        * eff_scale;
                                let py = offset_y
                                    + (((y - cam_y_tiles) * row_pitch) + settings.offset_y)
                                        * eff_scale;

                                if development {
                                    tiles_for_sale_batch.push(
                                        DrawParam::new()
                                            .dest([
                                                px + sale_image_width * 0.7,
                                                py - sale_image_height * 0.4,
                                            ])
                                            .scale([eff_scale, eff_scale]),
                                    );
                                }

                                if self.tile_map_configuration.hovered_tile.is_some()
                                    && self.tile_map_configuration.hovered_tile
                                        == Some((x as i32, y as i32))
                                    || self.selected_tile.is_some()
                                        && self.selected_tile == Some((x as i32, y as i32))
                                {
                                    // Draw Highlight hovered tile

                                    if self.selected_tile.is_some()
                                        && self.selected_tile == Some((x as i32, y as i32))
                                    {
                                        selected_tile = Some((px, py));
                                    }

                                    canvas.draw(
                                        tile_img,
                                        DrawParam::default()
                                            .dest([px, py])
                                            .scale([
                                                eff_scale * settings.scale_multiplier,
                                                eff_scale * settings.scale_multiplier,
                                            ])
                                            .color(graphics::Color::new(1.2, 1.2, 1.2, 1.0)),
                                    );
                                } else {
                                    batch.push(DrawParam::new().dest([px, py]).scale([
                                        eff_scale * settings.scale_multiplier,
                                        eff_scale * settings.scale_multiplier,
                                    ]));
                                }
                            }

                            canvas.draw(&batch, DrawParam::default());
                            if *use_night_shader {
                                canvas.set_default_shader();
                            }
                        }
                    }
                }
            }

            let quest_image = check_image_cache(
                image_cache,
                ctx,
                &crate::game_config::get().presentation.assets.tile_quest,
            )?;
            let mut quest_image_batch = InstanceArray::new(ctx, quest_image.clone());
            let mut character_images: Vec<(String, f32, f32)> = Vec::new();

            for (quest_name, x_pos, y_pos) in
                self.tile_map_configuration.quest_building_map.values()
            {
                let px = offset_x + ((*x_pos - cam_x_tiles) * tile_width) * eff_scale;
                let py = offset_y + ((*y_pos - cam_y_tiles) * row_pitch) * eff_scale;
                quest_image_batch.push(
                    DrawParam::new()
                        .dest([
                            px + 250.0 * eff_scale,
                            py - 320.0 * eff_scale * (1.0 + sales_offset),
                        ])
                        .scale([eff_scale * 0.9, eff_scale * 0.9]),
                );
                character_images.push((
                    crate::game_config::asset(
                        &crate::game_config::get()
                            .presentation
                            .assets
                            .phone_small_icon_template,
                        quest_name,
                    ),
                    px,
                    py,
                ));
            }
            canvas.draw(&quest_image_batch, DrawParam::default());

            for (char_image_path, px, py) in character_images {
                if let Ok(char_image) = check_image_cache(image_cache, ctx, &char_image_path) {
                    canvas.draw(
                        char_image,
                        DrawParam::default()
                            .dest([
                                px + 265.0 * eff_scale,
                                py - 320.0 * eff_scale * (1.0 + sales_offset) + 74.0 * eff_scale,
                            ])
                            .scale([eff_scale * 0.5, eff_scale * 0.5]),
                    );
                }
            }

            canvas.draw(&tiles_for_sale_batch, DrawParam::default());
        }

        scene_canvas.finish(ctx)?;
        canvas.draw(&scene_img, DrawParam::default().dest([0.0, 0.0]));

        if let Some((px, py)) = selected_tile {
            let glass = GlassBackdrop {
                shader: &shaders.glass_shader,
                image: &scene_img,
                resolution,
            };
            self.draw_selected_menu(
                ctx,
                canvas,
                shaders,
                image_cache,
                &glass,
                ([px, py], eff_scale),
            )?;
        }

        // if let Some((hover_x, hover_y)) = self.tile_map_configuration.hovered_tile {
        //     if let Some(row_map) = self.tile_map_configuration.tile_map_type_lookup_rows.get(&hover_y) {
        //         if let Some(tile_type) = row_map.get(&hover_x) {
        //             if let Some(tile_img) = tile_images.get(tile_type) {
        //                 let settings = get_tile_settings_for_tile_type(tile_type);

        //                 let y_is_even = hover_y % 2 == 0;
        //                 let x = if !y_is_even { hover_x as f32 } else { hover_x as f32 + 0.5 };

        //                 let px = offset_x
        //                     + (((x - cam_x_tiles) * BASE_TILE_WIDTH) + settings.offset_x) * eff_scale;
        //                 let py = offset_y
        //                     + (((hover_y as f32 - cam_y_tiles) * BASE_TILE_HEIGHT * 0.38) + settings.offset_y) * eff_scale;

        //                     canvas.draw(tile_img, DrawParam::default()
        //                         .dest([px, py])
        //                         .scale([
        //                             eff_scale * settings.scale_multiplier,
        //                             eff_scale * settings.scale_multiplier,
        //                         ])
        //                         .color(graphics::Color::new(1.2, 1.2, 1.2, 1.0)));

        //             }
        //         }
        //     }
        // }

        if player.dev_mode {
            for (x, y, x_pos, y_pos, ttype) in &self.tile_map_configuration.positions_for_debugging
            {
                // Apply same camera and zoom for debug overlays
                let settings = get_tile_settings_for_tile_type(
                    ttype,
                    &self.tile_map_configuration.tile_settings_map,
                );
                let label_x = offset_x
                    + (((*x_pos - cam_x_tiles) * tile_width) + settings.offset_x) * eff_scale;
                let label_y = offset_y
                    + (((*y_pos - cam_y_tiles) * row_pitch) + settings.offset_y) * eff_scale;

                if let Ok(marker) = graphics::Mesh::new_rectangle(
                    ctx,
                    graphics::DrawMode::fill(),
                    graphics::Rect::new(label_x, label_y, 6.0, 6.0),
                    graphics::Color::new(1.0, 0.0, 0.0, 0.85),
                ) {
                    canvas.draw(&marker, DrawParam::default());
                }

                let font_scale = (tile_width * eff_scale * 0.18).clamp(10.0, 28.0);
                let label = format!("{},{} {}", x, y, ttype);
                let text = graphics::Text::new(
                    graphics::TextFragment::new(label)
                        .scale(font_scale)
                        .font("HostGroteskBoldRegular"),
                );

                let color = if self.tile_map_configuration.hovered_tile == Some((*x, *y)) {
                    [1.0, 0.5, 0.0, 1.0]
                } else {
                    [0.0, 0.0, 0.0, 1.0]
                };
                canvas.draw(
                    &text,
                    DrawParam::default()
                        .dest([label_x + 8.0, label_y + 8.0])
                        .color(color),
                );
            }
        }

        Ok(())
    }

    // ...existing code...
    fn mouse_motion_event(
        &mut self,
        ctx: &mut Context,
        x: f32,
        y: f32,
        _dx: f32,
        _dy: f32,
    ) -> GameResult {
        // Outside the viewport? No hover.

        let mut new_hovered_menu_item: Option<DevelopedTileOptions> = None;
        if let Some(_tile) = &self.selected_tile {
            if !self.tile_menu_state.tile_menu_item_locations.is_empty() {
                for (x_start, x_end, y_start, y_end, index) in
                    &self.tile_menu_state.tile_menu_item_locations
                {
                    if self
                        .tile_menu_state
                        .enabled_development_actions
                        .contains(&index)
                        && &x >= x_start
                        && &x <= x_end
                        && &y >= y_start
                        && &y <= y_end
                    {
                        new_hovered_menu_item = Some(index.clone());
                        break;
                    }
                }

                if new_hovered_menu_item.is_none()
                    && self.tile_menu_state.hovered_menu_item.is_some()
                    && !self.tile_menu_state.tile_menu_item_locations.is_empty()
                {
                    // let (x_start, x_end, y_start, y_end, index) = &self.tile_menu_state.tile_menu_item_locations[0].0;
                    if x >= self
                        .tile_menu_state
                        .tile_menu_item_locations
                        .first()
                        .unwrap()
                        .0
                        && x <= self
                            .tile_menu_state
                            .tile_menu_item_locations
                            .last()
                            .unwrap()
                            .1
                        && y >= (self
                            .tile_menu_state
                            .tile_menu_item_locations
                            .first()
                            .unwrap()
                            .2
                            - 1.5
                                * (self
                                    .tile_menu_state
                                    .tile_menu_item_locations
                                    .first()
                                    .unwrap()
                                    .3
                                    - self
                                        .tile_menu_state
                                        .tile_menu_item_locations
                                        .first()
                                        .unwrap()
                                        .2))
                        && y <= self
                            .tile_menu_state
                            .tile_menu_item_locations
                            .first()
                            .unwrap()
                            .3
                    {
                        new_hovered_menu_item = self.tile_menu_state.hovered_menu_item.clone();
                    }
                }
            }
        }
        if self.tile_menu_state.hovered_menu_item != new_hovered_menu_item {
            self.tile_menu_state.hovered_menu_item = new_hovered_menu_item;
            self.dirty = true;
        }

        let mut temp_submenu_button_hover = false;
        if let Some((x_start, x_end, y_start, y_end)) =
            &self.tile_menu_state.submenu_button_location
        {
            if &x >= x_start && &x <= x_end && &y >= y_start && &y <= y_end {
                temp_submenu_button_hover = true;
            }
        }

        if temp_submenu_button_hover != self.tile_menu_state.submenu_button_hover {
            self.tile_menu_state.submenu_button_hover = temp_submenu_button_hover;
            self.dirty = true;
        }

        let hovered = self.tile_at_screen(ctx, x, y);
        self.tile_map_configuration.hovered_tile = hovered;
        Ok(())
    }

    fn mouse_button_down_event(
        &mut self,
        ctx: &mut Context,
        button: MouseButton,
        x: f32,
        y: f32,
        player: &mut Player,
    ) -> GameResult {
        // Clear any displayed message when clicking anywhere
        // if let Some(development) = self.tile_menu_state.hovered_menu_item {

        // }

        if button == MouseButton::Left {
            // Menu action icon click (a tile is selected): select that action so its confirm
            // submenu shows. Coordinate-based so dev-api clicks work like hover-then-look.
            if self.selected_tile.is_some() {
                let icon_hit = self
                    .tile_menu_state
                    .tile_menu_item_locations
                    .iter()
                    .find(|(xs, xe, ys, ye, action)| {
                        self.tile_menu_state
                            .enabled_development_actions
                            .contains(&action)
                            && x >= *xs
                            && x <= *xe
                            && y >= *ys
                            && y <= *ye
                    })
                    .map(|(_, _, _, _, action)| action.clone());
                if let Some(action) = icon_hit {
                    self.tile_menu_state.hovered_menu_item = Some(action);
                    self.dirty = true;
                    return Ok(());
                }
            }

            // Submenu confirm button: coordinate hit-test replaces the hover flag so both real and
            // synthesized clicks perform the selected action.
            let submenu_clicked = self
                .tile_menu_state
                .submenu_button_location
                .is_some_and(|(xs, xe, ys, ye)| x >= xs && x <= xe && y >= ys && y <= ye);

            if let Some((x, y)) = self.selected_tile {
                if let Some(row_map) = self
                    .tile_map_configuration
                    .tile_map_type_lookup_rows
                    .get(&y)
                {
                    if let Some(tile) = row_map.get(&x) {
                        if submenu_clicked {
                            log::debug!("Submenu button clicked");
                            if let Some(development_action) =
                                &self.tile_menu_state.hovered_menu_item
                            {
                                log::debug!("Development action selected:",);
                                if let Some(development) = &tile.development {
                                    log::debug!(
                                        "Performing development action: {:?}",
                                        development_action
                                    );
                                    match development_action {
                                        DevelopedTileOptions::Buy => {
                                            log::debug!(
                                                "Attempting to buy development at tile ({}, {})",
                                                x,
                                                y
                                            );
                                            if player.pay(
                                                &development.costs,
                                                &crate::ui_text::get("property_investment"),
                                            ) {
                                                log::debug!("Development purchased successfully");
                                                player.purchase_tile(
                                                    x,
                                                    y,
                                                    PlayerOwnedTile { tile_level: 0 },
                                                    development.purchase_variable.as_deref(),
                                                );

                                                if let Some(message) = &development.purchase_message
                                                {
                                                    receive_message(
                                                        &mut player.phone_state.messages,
                                                        message.sender.clone(),
                                                        message.message.clone(),
                                                        MessageExtras::default(),
                                                    );
                                                }

                                                let map_name = configured_map_name();
                                                let definition = load_map_definition(map_name)
                                                    .map_err(ggez::GameError::CustomError)?;
                                                self.tile_map_configuration =
                                                    build_tilemap_configuration(
                                                        &definition,
                                                        player,
                                                    )
                                                    .map_err(ggez::GameError::CustomError)?;
                                            }
                                        }
                                        DevelopedTileOptions::Travel => {
                                            if let Some(blocked_msg) = &tile.blocked_message {
                                                self.displayed_message = Some(blocked_msg.clone());
                                                return Ok(());
                                            }

                                            player.building = tile.tile_type.to_string();
                                            player.location = "facade".to_string();
                                            self.transition_to_state = Some(GameStateType::World);
                                            return Ok(());
                                        }
                                        _ => {}
                                    }
                                } else {
                                    log::debug!("No development options available for this tile.");
                                }
                            }
                        }
                    }
                }
            }

            let mut new_selected_tile = None;
            // self.selected_tile = None;

            // Resolve the clicked tile from the click position, not stored hover state.
            let clicked_tile = self.tile_at_screen(ctx, x, y);
            if let Some((x, y)) = clicked_tile {
                if let Some(row_map) = self
                    .tile_map_configuration
                    .tile_map_type_lookup_rows
                    .get(&y)
                {
                    if let Some(tile) = row_map.get(&x) {
                        if tile.building_gateway {
                            // if let Some(active_quest_initiator) = &self.active_quest_initiator {
                            //     if active_quest_initiator.initiator == gateway.leading_to_location {
                            //         self.should_transition_to_dialogue = true;
                            //         println!("should_transition_to_dialogue ny clicking gateway: {:?}", gateway.leading_to_location);
                            //         return Ok(());
                            //     }
                            // }

                            if let Some(blocked_msg) = &tile.blocked_message {
                                self.displayed_message = Some(blocked_msg.clone());
                                return Ok(());
                            }

                            let (entry, closed_message) = crate::locations::get_default_location(
                                &tile.tile_type,
                                &player.time,
                            );
                            if let Some(message) = closed_message {
                                self.displayed_message = Some(message);
                                return Ok(());
                            }
                            player.building = tile.tile_type.to_string();
                            player.location = entry;
                            self.transition_to_state = Some(GameStateType::World);
                            return Ok(());

                            //self.transition_to_state
                        } else if let Some(development) = &tile.development {
                            log::debug!("Clicked on tile with development option:",);
                            if self.selected_tile == Some((x, y))
                                && self
                                    .tile_menu_state
                                    .enabled_development_actions
                                    .contains(&&DevelopedTileOptions::Travel)
                            {
                                // Deselect if clicking the same tile
                                if let Some(blocked_msg) = &tile.blocked_message {
                                    self.displayed_message = Some(blocked_msg.clone());
                                    return Ok(());
                                }

                                player.building = tile.tile_type.to_string();
                                player.location = crate::game_config::get()
                                    .world_rules
                                    .default_entry_location
                                    .clone();
                                self.transition_to_state = Some(GameStateType::World);
                                return Ok(());
                            }

                            new_selected_tile = Some((x, y));

                            if development.player_owned.is_none() {
                                let purchase_available = purchase_requirement_met(
                                    development.purchase_requires_variable.as_deref(),
                                    player,
                                );
                                if purchase_available {
                                    self.tile_menu_state.enabled_development_actions =
                                        vec![&DevelopedTileOptions::Buy];
                                } else {
                                    self.tile_menu_state.enabled_development_actions = Vec::new();
                                    self.displayed_message =
                                        development.purchase_blocked_message.clone().or_else(
                                            || Some(crate::ui_text::get("property_unavailable")),
                                        );
                                }
                            } else if let Some(player_owned) = &development.player_owned {
                                let mut enabled_development_actions = Vec::new();

                                if development.mandated_building.is_some() {
                                    enabled_development_actions.push(&DevelopedTileOptions::Travel);
                                } else {
                                    enabled_development_actions.push(&DevelopedTileOptions::Sell);
                                }

                                if development.max_level > player_owned.tile_level {
                                    enabled_development_actions.push(&DevelopedTileOptions::Build);
                                }

                                self.tile_menu_state.enabled_development_actions =
                                    enabled_development_actions;
                            }
                            if !development.allowed_actions.is_empty() {
                                self.tile_menu_state
                                    .enabled_development_actions
                                    .retain(|action| {
                                        development
                                            .allowed_actions
                                            .iter()
                                            .any(|allowed| allowed == action.id())
                                    });
                            }

                            // else development.mandated_building.is_some() {
                            //     vec![&DevelopedTileOptions::Travel]
                            // };self.tile_menu_state.disabled_development_action
                        }
                    }
                }
            }

            if new_selected_tile != self.selected_tile {
                self.selected_tile = new_selected_tile;
                self.dirty = true;
            }
        }

        Ok(())
    }

    fn next_state(&self) -> Option<GameStateType> {
        if let Some(state) = &self.transition_to_state {
            return Some(state.clone());
        }
        None
    }

    fn key_up_event(&mut self, _ctx: &mut Context, input: KeyInput) -> GameResult {
        if self.tile_map_configuration.zoom_keycode_pressed.is_some()
            || self
                .tile_map_configuration
                .move_horizontal_keycode_pressed
                .is_some()
            || self
                .tile_map_configuration
                .move_vertical_keycode_pressed
                .is_some()
        {
            if let Some(keycode) = input.keycode {
                if keycode == KeyCode::W || keycode == KeyCode::S {
                    if input.keycode == self.tile_map_configuration.zoom_keycode_pressed {
                        self.tile_map_configuration.zoom_keycode_pressed = None;
                    }
                } else if keycode == KeyCode::Left
                    || keycode == KeyCode::Right
                    || keycode == KeyCode::A
                    || keycode == KeyCode::D
                {
                    if input.keycode == self.tile_map_configuration.move_horizontal_keycode_pressed
                    {
                        self.tile_map_configuration.move_horizontal_keycode_pressed = None;
                    }
                } else if (keycode == KeyCode::Up || keycode == KeyCode::Down)
                    && input.keycode == self.tile_map_configuration.move_vertical_keycode_pressed
                {
                    self.tile_map_configuration.move_vertical_keycode_pressed = None;
                }
            }
        }

        Ok(())
    }

    fn key_down_event(
        &mut self,
        ctx: &mut Context,
        input: KeyInput,
        _repeated: bool,
        player: &mut Player,
    ) -> GameResult {
        if let Some(keycode) = input.keycode {
            let shift_held = input.mods.contains(KeyMods::SHIFT)
                || ctx.keyboard.is_key_pressed(KeyCode::LShift)
                || ctx.keyboard.is_key_pressed(KeyCode::RShift);
            let control_held = input.mods.contains(KeyMods::CTRL)
                || ctx.keyboard.is_key_pressed(KeyCode::LControl)
                || ctx.keyboard.is_key_pressed(KeyCode::RControl);

            if player.dev_mode && shift_held {
                if let Some(multiplier) =
                    adjust_tile_edit_step_multiplier(self.tile_edit_step_multiplier, keycode)
                {
                    self.tile_edit_step_multiplier = multiplier;
                    self.dirty = true;
                    return Ok(());
                }

                if let Some((x, y)) = self.tile_map_configuration.hovered_tile {
                    if let Some(row_map) = self
                        .tile_map_configuration
                        .tile_map_type_lookup_rows
                        .get(&y)
                    {
                        if let Some(tile) = row_map.get(&x) {
                            if edit_tile_type_settings(
                                &mut self.tile_map_configuration.tile_settings_map,
                                &tile.tile_type,
                                keycode,
                                self.tile_edit_step_multiplier,
                            ) {
                                self.dirty = true;
                            }
                        }
                    }
                }
            } else if player.dev_mode && control_held {
                if keycode == KeyCode::S {
                    write_tile_settings(&self.tile_map_configuration.tile_settings_map);
                } else if keycode == KeyCode::L {
                    // Reload the current map from JSON (useful when hand-editing the map file).
                    if let Err(err) = self.load_map(configured_map_name(), player) {
                        log::warn!("map reload failed: {}", err);
                    }
                }
            } else if keycode == KeyCode::W || keycode == KeyCode::S {
                self.tile_map_configuration.zoom_keycode_pressed = Some(keycode);
            } else if keycode == KeyCode::Left
                || keycode == KeyCode::Right
                || keycode == KeyCode::A
                || keycode == KeyCode::D
            {
                self.tile_map_configuration.move_horizontal_keycode_pressed = Some(keycode);
            } else if keycode == KeyCode::Up || keycode == KeyCode::Down {
                self.tile_map_configuration.move_vertical_keycode_pressed = Some(keycode);
            }
        }

        Ok(())
    }

    fn text_input_event(&mut self, _ctx: &mut Context, _character: char) -> GameResult {
        Ok(())
    }

    fn traits(&self) -> crate::game_state::ScreenTraits {
        crate::game_state::ScreenTraits {
            automatic_music: true,
            location_ambience: false,
            ..crate::game_state::ScreenTraits::NAVIGATION
        }
    }

    fn label(&self) -> String {
        "tilemap".to_string()
    }

    fn dev_shortcuts(&self) -> Vec<String> {
        vec![
            format!("Tile edit speed: {:.3}x", self.tile_edit_step_multiplier()),
            "Shift +/-: halve/double tile edit speed".to_string(),
            "Shift+W/S: scale hovered tile type".to_string(),
            "Shift+arrows: nudge hovered tile type".to_string(),
            "Ctrl+S: save tile settings".to_string(),
            "Ctrl+M: export map to JSON".to_string(),
            "Ctrl+L: reload map from JSON".to_string(),
        ]
    }

    fn resume_state(&self) -> Option<GameStateType> {
        Some(GameStateType::Overworld)
    }

    fn request_ui_change(&mut self) -> Option<UIChange> {
        Some(UIChange {
            display_message: self.displayed_message.take(),
            offsets: None,
            sleep_time: None,
            updated_location_building: None,
            //movie_scenes_to_cache: None,
            play_movie_from_cache: None,
            stop_playing_movie: false,
            dirty: self.dirty,
            music_change: None,
            audio_commands: Vec::new(),
            new_character_position: None,
        })
    }
}

// Build a tilemap configuration from a loaded map definition. Replaces the hardcoded generator.
fn build_tilemap_configuration(
    def: &MapDefinition,
    player: &Player,
) -> Result<TileMapConfiguration, String> {
    let tile_types = def.tile_types()?;

    let development_lookup: HashMap<(i32, i32), &DevelopmentSpec> =
        def.developments.iter().map(|d| ((d.x, d.y), d)).collect();

    let mut rows: BTreeMap<i32, TileRow> = BTreeMap::new();
    let mut tile_map_type_lookup_rows: BTreeMap<i32, HashMap<i32, Tile>> = BTreeMap::new();
    let mut positions_for_debugging: Vec<DebugTilePosition> = Vec::new();
    let mut any_bounce = false;

    let mut quest_building_map: HashMap<String, (String, f32, f32)> = get_quests_for_map(player);

    for y in def.grid.y_start..=def.grid.y_end {
        let y_is_even = y % 2 == 0;
        for x in def.grid.x_start..=def.grid.x_end {
            let mut tile_type = tile_types
                .get(&(x, y))
                .cloned()
                .ok_or_else(|| format!("map '{}': missing tile at ({},{})", def.name, x, y))?;

            let development: Option<TileDevelopmentInfo> =
                development_lookup
                    .get(&(x, y))
                    .map(|spec| TileDevelopmentInfo {
                        costs: spec.costs(),
                        upkeep: spec.upkeep,
                        development_time_seconds: spec.development_time_seconds,
                        mandated_building: spec.mandated_building.clone(),
                        name: spec.name.clone(),
                        player_owned: player.get_tile_level(x, y),
                        max_level: spec.max_level,
                        allowed_actions: spec.allowed_actions.clone(),
                        purchase_variable: spec.purchase_variable.clone(),
                        purchase_requires_variable: spec.purchase_requires_variable.clone(),
                        purchase_blocked_message: spec.purchase_blocked_message.clone(),
                        purchase_message: spec.purchase_message.clone(),
                    });

            let mut draw_sales_bounce = false;
            if let Some(dev) = &development {
                if dev.player_owned.is_some() {
                    if let Some(mandated_building) = &dev.mandated_building {
                        tile_type = mandated_building.clone();
                    }
                } else {
                    draw_sales_bounce =
                        purchase_requirement_met(dev.purchase_requires_variable.as_deref(), player);
                }
            }

            if !any_bounce && (development.is_some() || !quest_building_map.is_empty()) {
                any_bounce = true;
            }

            let placed_x = if !y_is_even { x as f32 } else { x as f32 + 0.5 };

            rows.entry(y)
                .or_default()
                .entry(tile_type.clone())
                .or_default()
                .push((placed_x, y as f32, draw_sales_bounce));

            if let Some(entry) = quest_building_map.get_mut(&tile_type) {
                entry.1 = placed_x;
                entry.2 = y as f32;
            }

            let gateway_spec = def.gateways.get(&tile_type);
            let tile = Tile {
                tile_type: tile_type.clone(),
                building_gateway: gateway_spec.is_some(),
                blocked_message: gateway_spec.and_then(|g| g.blocked_message.clone()),
                development: development.clone(),
            };

            tile_map_type_lookup_rows
                .entry(y)
                .or_default()
                .insert(x, tile);

            if player.dev_mode {
                positions_for_debugging.push((x, y, placed_x, y as f32, tile_type.clone()));
            }
        }
    }

    // Per-map tile settings override the global base.
    let mut tile_settings_map = load_tile_settings();
    for (ty, settings) in &def.tile_settings {
        tile_settings_map.insert(ty.clone(), settings.clone());
    }

    Ok(TileMapConfiguration {
        tile_map_rows: rows,
        positions_for_debugging,
        tile_map_type_lookup_rows,
        tile_width: def.tile_width,
        tile_height: def.tile_height,
        iso_factor: def.iso_factor,
        fit_cols: def.fit_cols,
        fit_rows: def.fit_rows,
        draw_order: def.draw_order.clone(),
        zoom: 1.0,
        x_position_offset: 0.0,
        y_position_offset: 0.0,
        zoom_keycode_pressed: None,
        move_horizontal_keycode_pressed: None,
        move_vertical_keycode_pressed: None,
        hovered_tile: None,
        tile_settings_map,
        bounce_offset: if any_bounce { Some(0.0) } else { None },
        sales_bounce_direction: 1,
        quest_building_map,
    })
}

fn load_tile_settings() -> HashMap<String, TileSettings> {
    let tile_settings_path = crate::paths::game_path("tiles/tilesettings_config.json");

    if let Ok(contents) = std::fs::read_to_string(&tile_settings_path) {
        if let Ok(settings_map) = serde_json::from_str::<HashMap<String, TileSettings>>(&contents) {
            return settings_map;
        }
    }

    // If loading failed, return empty map
    HashMap::new()
}

fn get_tile_settings_for_tile_type(
    tile_type: &str,
    tile_settings_map: &HashMap<String, TileSettings>,
) -> TileSettings {
    if let Some(settings) = tile_settings_map.get(tile_type) {
        settings.clone()
    } else {
        // Default settings
        TileSettings {
            scale_multiplier: 1.0,
            offset_x: 0.0,
            offset_y: 0.0,
        }
    }
}

fn write_tile_settings(settings_map: &HashMap<String, TileSettings>) {
    let tile_settings_path = crate::paths::game_path("tiles/tilesettings_config.json");
    log::info!("Saving tiles to {}", tile_settings_path.display());
    if let Some(dir) = tile_settings_path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    // Create config file with default position
    let json = serde_json::to_string_pretty(&settings_map).unwrap_or_default();
    let _ = std::fs::write(&tile_settings_path, json);
}

// The tile map named by new_game.json `map` (validated to exist in tilemap mode).
pub(crate) fn configured_map_name() -> &'static str {
    crate::game_config::get()
        .new_game
        .map
        .as_deref()
        .unwrap_or_default()
}

/// Startup checks for `overworld_mode: "tilemap"`: the map loads and its developments only use
/// declared variables and known actions.
pub(crate) fn validate_overworld(
    config: &crate::game_config::GameConfig,
    errors: &mut Vec<String>,
) {
    let Some(map_name) = config.new_game.map.as_deref() else {
        errors.push("new_game.json: `map` is required when overworld_mode is tilemap".into());
        return;
    };
    match crate::mapdef::load_map_definition(map_name) {
        Err(error) => errors.push(format!(
            "new_game.json: invalid map '{}': {}",
            map_name, error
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
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::player::default_player;

    #[test]
    fn dev_tile_editor_scales_and_moves_tile_settings() {
        let mut settings = TileSettings::default();

        assert!(edit_tile_settings(&mut settings, KeyCode::W, 1.0));
        assert!(edit_tile_settings(&mut settings, KeyCode::Right, 1.0));
        assert!(edit_tile_settings(&mut settings, KeyCode::Down, 1.0));

        assert!((settings.scale_multiplier - 1.01).abs() < f32::EPSILON);
        assert_eq!(settings.offset_x, 1.0);
        assert_eq!(settings.offset_y, 1.0);
    }

    #[test]
    fn dev_tile_editor_clamps_scale_and_ignores_unrelated_keys() {
        let mut settings = TileSettings {
            scale_multiplier: 0.1,
            ..TileSettings::default()
        };

        assert!(edit_tile_settings(&mut settings, KeyCode::S, 1.0));
        assert_eq!(settings.scale_multiplier, 0.1);
        assert!(!edit_tile_settings(&mut settings, KeyCode::Space, 1.0));
    }

    #[test]
    fn dev_tile_editor_creates_settings_for_unconfigured_tile_types() {
        let mut settings_map = HashMap::new();

        assert!(edit_tile_type_settings(
            &mut settings_map,
            "grass",
            KeyCode::Left,
            1.0,
        ));
        assert_eq!(settings_map["grass"].offset_x, -1.0);
        assert_eq!(settings_map["grass"].scale_multiplier, 1.0);
    }

    #[test]
    fn dev_tile_editor_step_multiplier_changes_edit_speed_and_is_clamped() {
        assert_eq!(
            adjust_tile_edit_step_multiplier(1.0, KeyCode::Equals),
            Some(2.0)
        );
        assert_eq!(
            adjust_tile_edit_step_multiplier(1.0, KeyCode::Minus),
            Some(0.5)
        );
        assert_eq!(
            adjust_tile_edit_step_multiplier(MAX_TILE_EDIT_STEP_MULTIPLIER, KeyCode::NumpadAdd),
            Some(MAX_TILE_EDIT_STEP_MULTIPLIER)
        );
        assert_eq!(
            adjust_tile_edit_step_multiplier(
                MIN_TILE_EDIT_STEP_MULTIPLIER,
                KeyCode::NumpadSubtract
            ),
            Some(MIN_TILE_EDIT_STEP_MULTIPLIER)
        );

        let mut settings = TileSettings::default();
        assert!(edit_tile_settings(&mut settings, KeyCode::W, 4.0));
        assert!(edit_tile_settings(&mut settings, KeyCode::Right, 4.0));
        assert!((settings.scale_multiplier - 1.04).abs() < f32::EPSILON);
        assert_eq!(settings.offset_x, 4.0);
    }

    // The example game's map loads, validates and resolves its legend.
    #[test]
    fn example_map_loads_and_resolves_its_legend() {
        let def = load_map_definition("island").expect("island should load and validate");
        assert_eq!(def.grid.width(), 5);
        assert_eq!(def.grid.height(), 4);

        let types = def.tile_types().expect("grid should be valid");
        assert_eq!(types.get(&(2, 1)).map(|s| s.as_str()), Some("cottage"));
        assert_eq!(types.get(&(0, 0)).map(|s| s.as_str()), Some("water"));
        assert_eq!(types.get(&(1, 2)).map(|s| s.as_str()), Some("path"));
    }

    #[test]
    fn purchases_can_be_gated_by_a_script_variable_and_cost_any_resource() {
        let development: crate::mapdef::DevelopmentSpec =
            serde_json::from_value(serde_json::json!({
                "x": 1, "y": 1, "max_level": 1, "mandated_building": null, "name": "Harbor",
                "development_time_seconds": 0.0,
                "costs": {"money": 3500, "elixer": 0},
                "elixer_cost": 7,
                "purchase_variable": "harbor_bought",
                "purchase_requires_variable": "harbor_unlocked"
            }))
            .unwrap();
        // `costs` wins over the legacy field for the same resource, and zero costs are dropped.
        assert_eq!(development.costs(), vec![("money".to_string(), 3500)]);

        let mut player = default_player();
        player.script_variables.insert("harbor_unlocked".into(), 0);
        assert!(!purchase_requirement_met(
            development.purchase_requires_variable.as_deref(),
            &player
        ));
        player.script_variables.insert("harbor_unlocked".into(), 1);
        assert!(purchase_requirement_met(
            development.purchase_requires_variable.as_deref(),
            &player
        ));
    }
}
