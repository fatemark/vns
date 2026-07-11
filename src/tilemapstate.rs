use ffmpeg_next::ffi::sqrt;
use ggez::context::Has;
use ggez::{graphics, Context, GameResult};
use ggez::event::{self, MouseButton};
use ggez::graphics::{Image, DrawParam, FontData, InstanceArray};
use ggez::input::mouse;
use ggez::input::keyboard::{KeyCode, KeyInput};
use ggez::graphics::Drawable;
use serde::{Serialize, Deserialize};
use std::collections::{HashMap, BTreeMap};
use std::sync::{Arc, Mutex};
use std::thread;

use crate::quests::{get_quests_for_map};
use crate::image_cache::ImageCache;
use crate::mapdef::{load_map_definition, save_map_definition, DevelopmentSpec, GatewaySpec, GridSpec, MapDefinition};
use crate::{draw_glass_panel, GlassStyle};
use crate::player::{Player, PlayerStats, read_player};
use crate::{DialogueState, GameState, GameStateType, MainState, 
    UIChange, check_image_cache, draw_image_with_optional_hover, 
    Shaders, draw_text_with_stroke, draw_centralized_text_with_stroke, 
    draw_vertically_centralized_text_with_stroke,
    XES_GOLD_PATH, XES_MONEY_IMAGE_PATH_SMALL, ELIXER_IMAGE_PATH_SMALL,
draw_image_in_grayscale
};
use crate::{ELIXER_COLOUR, ELIXER_SECONDARY_COLOUR, GOLD_COLOUR, GOLD_SECONDARY_COLOUR};
use std::any::Any;


use crate::constants::{BACKGROUND_HEIGHT, BACKGROUND_WIDTH};

pub const BASE_TILE_WIDTH: f32 = 660.0;
pub const BASE_TILE_HEIGHT: f32 = 450.0;
pub const ISO_FACTOR: f32 = 0.38;
pub const TILES_PER_ROW: i32 = 21;
pub const TILES_PER_COLUMN: i32 = 10;

const SALE_IMAGE_PATH: &str = "/ui/icons/sale.png";
const QUEST_IMAGE_PATH: &str = "/ui/icons/quest.png";

const DEVELOPMENT_ACTIONS_MENU: [&DevelopedTileOptions; 4] = [
    &DevelopedTileOptions::Buy,
    &DevelopedTileOptions::Travel,
    &DevelopedTileOptions::Build,
    &DevelopedTileOptions::Sell,
];


// Define draw order inside a row (adjust as needed)
const TYPE_ORDER: [&str; 23] = [
    "road_with_construction_tunnel",
    "snow",
    "snow_patches_on_grass",
    "broken_road_turn",
    "road",
    "road_left",
    "crossroad",
    "three_way_junction",
    "three_way_junction_left",
    "grass",
    "mountain",
    "ardulin",
    "beach",
    "swimming_beach",
    "water",
    "desert_edge",
    "desert",
    "school",
    "hospital",
    "mina_home",
    "susie_home",
    "trucy_home",
    "rose_home",
];


// async-prefetch every tile texture so entering the map doesn't sync-load them all in the first draw
pub fn prefetch_tile_images(image_cache: &mut ImageCache) {
    for ty in TYPE_ORDER {
        image_cache.request(&format!("/tiles/{}.png", ty));
    }
    image_cache.request(SALE_IMAGE_PATH);
    image_cache.request(QUEST_IMAGE_PATH);
}

#[derive(PartialEq, Clone, Debug)]
pub enum DevelopedTileOptions {
    Buy,
    Travel,
    Build,
    Sell,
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
    pub money_cost: i64,
    pub elixer_cost: i64,
    pub upkeep: (i64, i64),
    pub development_time_seconds: f32,
    pub mandated_building: Option<String>,
    pub name: Option<String>,
    pub player_owned: Option<PlayerOwnedTile>,
    pub max_level: i32,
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

pub struct TileMapConfiguration {
    tile_map_rows: BTreeMap<i32, HashMap<String, Vec<(f32, f32, bool)>>>,
    tile_map_type_lookup_rows: BTreeMap<i32, HashMap<i32, Tile>>,
    positions_for_debugging: Vec<(i32, i32, f32, f32, String)>,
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

// A blank configuration, populated lazily on first draw or via load_map.
fn empty_tilemap_configuration() -> TileMapConfiguration {
    TileMapConfiguration {
        tile_map_rows: BTreeMap::new(),
        tile_map_type_lookup_rows: BTreeMap::new(),
        positions_for_debugging: Vec::new(),
        tile_width: BASE_TILE_WIDTH,
        tile_height: BASE_TILE_HEIGHT,
        iso_factor: ISO_FACTOR,
        fit_cols: TILES_PER_COLUMN,
        fit_rows: TILES_PER_ROW,
        draw_order: TYPE_ORDER.iter().map(|s| s.to_string()).collect(),
        zoom: 1.0,
        x_position_offset: 0.0,
        y_position_offset: 0.0,
        zoom_keycode_pressed: None,
        move_vertical_keycode_pressed: None,
        move_horizontal_keycode_pressed: None,
        hovered_tile: None,
        tile_settings_map: HashMap::new(),
        bounce_offset: None,
        sales_bounce_direction: 1,
        quest_building_map: HashMap::new(),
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
    displayed_message: Option<String>,
    selected_tile: Option<(i32, i32)>,
    tile_menu_state: TileMenuState,
    
}

// Update the new function
impl TileMapState {
    pub fn new(ctx: &mut Context, player: &Player) -> GameResult<TileMapState> {



        Ok(TileMapState {
            dirty: true,
            transition_to_state: None,
            tile_map_configuration: empty_tilemap_configuration(),
            displayed_message: None,
            selected_tile: None,
            tile_menu_state: TileMenuState { 
                tile_menu_item_locations: Vec::new(), 
                hovered_menu_item: None,
                enabled_development_actions: Vec::new(),
                submenu_button_location: None,
                submenu_button_hover: false,
            },
            })
    }

    // Load a different map by name (resources/maps/<name>.json) and reset the camera/selection.
    pub fn load_map(&mut self, name: &str, player: &Player) -> Result<(), String> {
        let def = load_map_definition(name)?;
        self.tile_map_configuration = build_tilemap_configuration(&def, player)?;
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
        let map_h = (1 + self.tile_map_configuration.fit_rows) as f32 * self.tile_map_configuration.row_pitch();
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

        self.tile_map_configuration.x_position_offset =
            self.tile_map_configuration.x_position_offset.clamp(0.0, max_cam_x_tiles);
        self.tile_map_configuration.y_position_offset =
            self.tile_map_configuration.y_position_offset.clamp(0.0, max_cam_y_tiles);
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
        let eff_after  = base_scale * clamped_new_zoom;

        // Focal screen point: mouse if inside the viewport, else center
        let mpos = ctx.mouse.position();
        let inside = mpos.x >= offset_x
            && mpos.x <= offset_x + viewport_width
            && mpos.y >= offset_y
            && mpos.y <= offset_y + viewport_height;
        let focus_sx = if inside { mpos.x } else { offset_x + viewport_width * 0.5 };
        let focus_sy = if inside { mpos.y } else { offset_y + viewport_height * 0.5 };

        // Current camera in world-pixels
        let cam_px = self.tile_map_configuration.x_position_offset * self.tile_map_configuration.tile_width;
        let cam_py = self.tile_map_configuration.y_position_offset * self.tile_map_configuration.row_pitch();

        // World coords under the focal point before zoom
        let world_fx = cam_px + (focus_sx - offset_x) / eff_before;
        let world_fy = cam_py + (focus_sy - offset_y) / eff_before;

        // New camera so the same world point remains under the focal point after zoom
        let new_cam_px = world_fx - (focus_sx - offset_x) / eff_after;
        let new_cam_py = world_fy - (focus_sy - offset_y) / eff_after;

        // Store camera as tile offsets
        self.tile_map_configuration.x_position_offset = new_cam_px / self.tile_map_configuration.tile_width;
        self.tile_map_configuration.y_position_offset = new_cam_py / self.tile_map_configuration.row_pitch();
        self.tile_map_configuration.zoom = clamped_new_zoom;

        // // Keep within bounds
        // self.clamp_tilemap_camera_to_view(ctx);
        // self.dirty = true;
    }

    fn draw_selected_menu(&mut self, ctx: &mut Context, canvas: &mut graphics::Canvas, shaders: &Shaders, image_cache: &mut ImageCache, backdrop: &Image, resolution: (f32, f32), px: f32, py: f32, eff_scale: f32) -> GameResult {
        // Draw a simple menu box above the selected tile
             if let Some((x, y)) = self.selected_tile {
                if let Some(tile_row) =  self.tile_map_configuration.tile_map_type_lookup_rows.get(&y) {
                    if let Some(tile) = tile_row.get(&x) {
                        if let Some(development) = &tile.development {

                            
                            let menu_height = 400.0 * eff_scale;
                            let menu_height_padding = menu_height * 0.08;

                            let icon_scale = (menu_height - 2.0 * menu_height_padding) / 512.0;

                            let menu_width_padding = menu_height * 0.1;
                            let menu_width = (512.0 * icon_scale + menu_width_padding) * DEVELOPMENT_ACTIONS_MENU.len() as f32 + 2.0 * menu_width_padding;



                            let menu_x = px + 150.0 * eff_scale;
                            let menu_y = py - 500.0 * eff_scale;
                            let draw_submenu = self.tile_menu_state.hovered_menu_item.is_some() && self.tile_menu_state.enabled_development_actions.contains(&self.tile_menu_state.hovered_menu_item.as_ref().unwrap());

                            let info_menu_rect = graphics::Rect::new(
                                menu_x,
                                if draw_submenu { menu_y - menu_height - menu_height_padding } else { menu_y },
                                menu_width,
                                if draw_submenu { menu_height * 2.0 + menu_height_padding } else { menu_height }
                            );
                            let mut glass_style = GlassStyle::frosted(
                                graphics::Color::new(0.62, 0.16, 0.60, 0.32),
                                graphics::Color::new(0.30, 0.02, 0.40, 0.44),
                            );
                            glass_style.blur = 14.0;
                            draw_glass_panel(
                                ctx,
                                canvas,
                                &shaders.glass_shader,
                                image_cache,
                                backdrop,
                                resolution,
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
                                    menu_height
                                );
                                let mut submenu_glass_style = GlassStyle::frosted(
                                    graphics::Color::new(1.0, 0.82, 1.0, 0.30),
                                    graphics::Color::new(0.86, 0.52, 0.94, 0.42),
                                );
                                submenu_glass_style.blur = 14.0;
                                draw_glass_panel(
                                    ctx,
                                    canvas,
                                    &shaders.glass_shader,
                                    image_cache,
                                    backdrop,
                                    resolution,
                                    submenu_rect,
                                    24.0 * eff_scale,
                                    &submenu_glass_style,
                                )?;

                                let submenu_title = match self.tile_menu_state.hovered_menu_item.as_ref().unwrap() {
                                    DevelopedTileOptions::Buy => "Buy ".to_string(),
                                    DevelopedTileOptions::Travel => "Travel to ".to_string(),
                                    DevelopedTileOptions::Build => "Build ".to_string(),
                                    DevelopedTileOptions::Sell => "Sell ".to_string(),
                                };
                                let location_name = if development.name.is_some() {
                                    development.name.as_ref().unwrap()
                                } else {
                                    "empty land"
                                };

                                draw_centralized_text_with_stroke(ctx, canvas, &(submenu_title + location_name), "HostGroteskBoldRegular",140.0 * eff_scale, 
                                    submenu_x + submenu_width * 0.5, 
                                    submenu_y + menu_height * 0.02, 
                                    graphics::Color::new(0.0, 0.0, 0.0, 1.0), 
                                    graphics::Color::new(1.0, 1.0, 1.0, 1.0) )?;
                                


                                match self.tile_menu_state.hovered_menu_item.as_ref().unwrap() {
                                    DevelopedTileOptions::Buy => {
                                        let mut currencies = vec![
                                            (XES_GOLD_PATH, GOLD_COLOUR, GOLD_SECONDARY_COLOUR, "$".to_owned() + &development.money_cost.to_string()), 
                                            (ELIXER_IMAGE_PATH_SMALL, ELIXER_COLOUR, ELIXER_SECONDARY_COLOUR, "€".to_owned() + &development.elixer_cost.to_string())
                                        ];
                                        if development.elixer_cost <= 0 {
                                            currencies.remove(1);
                                        }
                                        if development.money_cost <= 0 {
                                            currencies.remove(0);
                                        }

                                        let rect_width = (submenu_width - menu_width_padding * (1.0 + currencies.len() as f32)) / currencies.len() as f32;
                                        let rect_height = menu_height * 0.5;
                                        let rect_y = submenu_y + menu_height * 0.42;


                                        
                                        // if currencies.len() > 1 {
                                            let encompassing_rect = graphics::Mesh::new_rounded_rectangle(
                                                ctx,
                                                graphics::DrawMode::fill(),
                                                graphics::Rect::new(
                                                    submenu_x + menu_width_padding * 0.5,
                                                    rect_y - menu_height_padding * 0.5,
                                                    submenu_width - menu_width_padding,
                                                    rect_height + menu_height_padding
                                                ),
                                                25.0,
                                                if self.tile_menu_state.submenu_button_hover { graphics::Color::new(1.0, 1.0, 1.0, 1.0) } else { graphics::Color::new(1.0,1.0,1.0,0.5) },
                                            )?;
                                            canvas.draw(&encompassing_rect, DrawParam::default());

                                       // }

                                        let submenu_btn = (
                                            submenu_x + menu_width_padding * 0.5,
                                            submenu_x - menu_width_padding * 0.5 + submenu_width,
                                            rect_y - menu_height_padding * 0.5,
                                            rect_y + menu_height_padding * 0.5 + rect_height,
                                        );
                                        self.tile_menu_state.submenu_button_location = Some(submenu_btn);
                                        crate::interaction::register(
                                            "tile_menu:confirm",
                                            graphics::Rect::new(
                                                submenu_btn.0, submenu_btn.2,
                                                submenu_btn.1 - submenu_btn.0, submenu_btn.3 - submenu_btn.2,
                                            ),
                                        );

                                        for (i, (icon_path, colour, secondary_colour, cost)) in currencies.iter().enumerate() {




                                            let info_menu_rect = graphics::Mesh::new_rounded_rectangle(
                                                ctx,
                                                graphics::DrawMode::fill(),
                                                graphics::Rect::new(
                                                    submenu_x + menu_width_padding + i as f32 * (rect_width + menu_width_padding),
                                                    rect_y,
                                                    rect_width,
                                                    rect_height
                                                ),
                                                20.0,
                                                *colour,
                                            )?;
                                            canvas.draw(&info_menu_rect, DrawParam::default());

                                            let info_menu_rect_stroke = graphics::Mesh::new_rounded_rectangle(
                                                ctx,
                                                graphics::DrawMode::Stroke(graphics::StrokeOptions::default().with_line_width(12.0 * eff_scale)),
                                                graphics::Rect::new(
                                                    submenu_x + menu_width_padding + i as f32 * (rect_width + menu_width_padding),
                                                    rect_y,
                                                    rect_width,
                                                    rect_height
                                                ),
                                                20.0,
                                                *secondary_colour,
                                            )?;
                                            canvas.draw(&info_menu_rect_stroke, DrawParam::default());


                                            let money_icon = check_image_cache(image_cache, ctx, icon_path)?;
                                            let money_icon_scale = (0.85 * rect_height) / money_icon.height() as f32;
                                            let y_icon = rect_y + money_icon.height() as f32 * icon_scale * 0.075;
                                            let x_icon = submenu_x + menu_width_padding + i as f32 * (rect_width + menu_width_padding);
                                            canvas.draw(money_icon, DrawParam::default()
                                                .dest([x_icon, y_icon])
                                                .scale([money_icon_scale, money_icon_scale])
                                            );




                                            draw_vertically_centralized_text_with_stroke(ctx, canvas, &cost, "HostGroteskBoldRegular",120.0 * eff_scale, 5.5 * eff_scale, 
                                                x_icon + money_icon.width() as f32 * money_icon_scale + menu_width_padding, 
                                                rect_y + rect_height * 0.5, 
                                                graphics::Color::new(0.0, 0.0, 0.0, 1.0), 
                                                graphics::Color::new(1.0, 1.0, 1.0, 1.0) )?;

                                            // draw_text_with_stroke(canvas, &cost, "HostGroteskBoldRegular",120.0 * eff_scale, 5.5 * eff_scale, 
                                            //     x_icon + money_icon.width() as f32 * money_icon_scale + menu_width_padding, 
                                            //     y_icon + (rect_height * 0.3), 
                                            //     graphics::Color::new(0.0, 0.0, 0.0, 1.0), 
                                            //     graphics::Color::new(1.0, 1.0, 1.0, 1.0) )?;

                                        }

                                    },
                                    DevelopedTileOptions::Travel => {



                                    draw_centralized_text_with_stroke(ctx, canvas, location_name, "HostGroteskBoldRegular",140.0 * eff_scale,
                                        submenu_x + submenu_width * 0.5, 
                                        submenu_y + menu_height * 0.4,
                                        graphics::Color::new(0.0, 0.0, 0.0, 1.0), 
                                        graphics::Color::new(1.0, 1.0, 1.0, 1.0) )?;
                                    },
                                    _ => {
                                        // Other submenu options can be handled here
                                    }
                                }
                            }


                            let mut tile_menu_map: Vec<(f32, f32, f32, f32, DevelopedTileOptions)> = Vec::new();

                            for (i, action) in DEVELOPMENT_ACTIONS_MENU.iter().enumerate() {

                                let action_str = match action {
                                    DevelopedTileOptions::Buy => "dollar",
                                    DevelopedTileOptions::Travel => "travel",
                                    DevelopedTileOptions::Build => "build",
                                    DevelopedTileOptions::Sell => "for_sale",
                                };

                                let icon = check_image_cache(image_cache, ctx, &format!("/phone_ui/icons/{}.png", action_str))?;
                                let x_pos = menu_width_padding + menu_x + i as f32 * (512.0 * icon_scale + menu_width_padding);
                                let y_pos = menu_y + menu_height_padding;
                                // canvas.draw(icon, DrawParam::default()
                                //     .dest([x_pos, y_pos])
                                //     .scale([icon_scale, icon_scale])
                                //     .color(if self.tile_menu_state.hovered_menu_item.is_some() && self.tile_menu_state.hovered_menu_item.unwrap() == i {
                                //          [1.2, 1.2, 1.2, 1.0] 
                                //         } else { [1.0, 1.0, 1.0, 1.0] })
                                // );

                                if !self.tile_menu_state.enabled_development_actions.contains(action) {
                                    draw_image_in_grayscale(
                                        canvas,
                                        &shaders.grayscale_shader,
                                        icon,
                                        icon_scale, 
                                        icon_scale,
                                        x_pos, 
                                        y_pos,
                                        )?;
                                } else {
                                    draw_image_with_optional_hover(canvas, 
                                        &shaders.glow_shader, 
                                        icon, 
                                        icon_scale, 
                                        icon_scale,
                                        x_pos, 
                                        y_pos, 
                                        self.tile_menu_state.hovered_menu_item.is_some() && self.tile_menu_state.hovered_menu_item.as_ref().unwrap() == *action, 
                                        50.0 * icon_scale
                                        ,graphics::Color::new(1.0, 1.0, 1.0, 1.0), graphics::Color::new(1.2, 1.2, 1.2, 1.0));
                                }



                                let x_start = x_pos - menu_width_padding * 0.5;
                                let x_end = icon_scale * 512.0 + x_pos + menu_width_padding * 0.5;
                                tile_menu_map.push((
                                    x_start,
                                    x_end,
                                    y_pos,
                                    y_pos + 512.0 * icon_scale,
                                    (*action).clone(),
                                ));

                                // Register enabled actions as interaction owners (the click handler
                                // already dispatches by these coords; this exposes them to dev api).
                                if self.tile_menu_state.enabled_development_actions.contains(action) {
                                    crate::interaction::register(
                                        format!("tile_menu:{}", action_str),
                                        graphics::Rect::new(x_start, y_pos, x_end - x_start, 512.0 * icon_scale),
                                    );
                                }
                            }
                            self.tile_menu_state.tile_menu_item_locations = tile_menu_map;

                            // let travel_icon = check_image_cache(image_cache, ctx, "/phone_ui/icons/travel.png")?;
                            // canvas.draw(travel_icon, DrawParam::default()
                            //     .dest([px + 60.0 * eff_scale, py - 190.0 * eff_scale])
                            //     .scale([eff_scale * 0.5, eff_scale * 0.5])
                            // );


                            // let info_text = format!(
                            //     "Development Info:\nMoney Cost: {}\nElixer Cost: {}\nDevelopment Time: {} seconds",
                            //     development.money_cost,
                            //     development.elixer_cost,
                            //     development.development_time_seconds
                            // );
                            // let info_graphics_text = graphics::Text::new(
                            //     graphics::TextFragment::new(info_text)
                            //         .scale(24.0)
                            //         .font("HostGroteskBoldRegular")
                            //         .color(graphics::Color::new(1.0, 1.0, 1.0, 1.0))
                            // );
                            // canvas.draw(&info_graphics_text, DrawParam::default()
                            //     .dest([px, py])
                            //     .color([0.0, 0.0, 0.0, 0.75]));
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
            let box_top  = (ty as f32) * tile_h;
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
        let mut candidates: Vec<(i32,i32)> = Vec::with_capacity(7);
        candidates.push((tx0, ty0)); // self
        candidates.push((tx0 - 1, ty0));
        candidates.push((tx0 + 1, ty0));

        let even0 = ty0 % 2 == 0;
        if even0 {
            candidates.push((tx0 - 1, ty0 - 1));
            candidates.push((tx0,     ty0 - 1));
        } else {
            candidates.push((tx0,     ty0 - 1));
            candidates.push((tx0 + 1, ty0 - 1));
        }
        if even0 {
            candidates.push((tx0 - 1, ty0 + 1));
            candidates.push((tx0,     ty0 + 1));
        } else {
            candidates.push((tx0,     ty0 + 1));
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
            let d2 = dx*dx + dy*dy;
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
    fn update(&mut self, ctx: &mut Context, player: &mut Player) -> GameResult {

        let mut dirty = false;

        if let Some(keycode) = self.tile_map_configuration.zoom_keycode_pressed {
            match keycode {
                KeyCode::W => { 
                    let new_zoom = self.tile_map_configuration.zoom + ctx.time.delta().as_secs_f32();

                self.set_tilemap_zoom_about_pointer(ctx, new_zoom);
                },
                KeyCode::S => { 
                    let new_zoom = self.tile_map_configuration.zoom - ctx.time.delta().as_secs_f32();

                self.set_tilemap_zoom_about_pointer(ctx, new_zoom);
                },
                _ => {}
            }
            dirty = true;
        }

        if let Some(keycode) = self.tile_map_configuration.move_horizontal_keycode_pressed {
            match keycode {
                    KeyCode::Left => { 
                    self.tile_map_configuration.x_position_offset -= 2.0 * ctx.time.delta().as_secs_f32();
                   },
                    KeyCode::Right => { 
                    self.tile_map_configuration.x_position_offset += 2.0 * ctx.time.delta().as_secs_f32();
                   },
                    KeyCode::A => { 
                    self.tile_map_configuration.x_position_offset -= 2.0 * ctx.time.delta().as_secs_f32();
                   },
                    KeyCode::D => { 
                    self.tile_map_configuration.x_position_offset += 2.0 * ctx.time.delta().as_secs_f32();
                   },
                    _ => {}
                }
            dirty = true;
        }
        if let Some(keycode) = self.tile_map_configuration.move_vertical_keycode_pressed {
            match keycode {
                    KeyCode::Up => { 
                    self.tile_map_configuration.y_position_offset -= 3.0 * ctx.time.delta().as_secs_f32();
                   },
                    KeyCode::Down => { 
                    self.tile_map_configuration.y_position_offset += 3.0 * ctx.time.delta().as_secs_f32();
                   },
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

            let delta = 0.5 * ctx.time.delta().as_secs_f32() * (self.tile_map_configuration.sales_bounce_direction as f32);
            self.tile_map_configuration.bounce_offset = Some(offset + delta);
            dirty = true;
        }


        if dirty {
            self.dirty = true;
            self.clamp_tilemap_camera_to_view(ctx);
            println!("Tile map zoom level: {}, offsets: {}, {}", self.tile_map_configuration.zoom, self.tile_map_configuration.x_position_offset, self.tile_map_configuration.y_position_offset);
        }


        Ok(())
    }

    fn draw(&mut self, ctx: &mut Context, canvas: &mut graphics::Canvas, image_cache: &mut ImageCache, player: &mut Player, shaders: &Shaders) -> GameResult {
        
        let window_size = ctx.gfx.window().inner_size();
        let window_width = window_size.width as f32;
        let window_height = window_size.height as f32;

        let (viewport_width, viewport_height, offset_x, offset_y) =
            self.get_scaled_dimensions(window_width, window_height);


        let _ = canvas.set_scissor_rect(graphics::Rect::new(
            offset_x,
            offset_y,
            viewport_width,
            viewport_height
        ));


        if self.tile_map_configuration.tile_map_rows.is_empty() {
            // Generate tile map configuration if empty
            self.tile_map_configuration = make_initial_tilemap_configuration(player);
        }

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


        // Cache tile images per type once
        let mut tile_images: HashMap<String, Image> = HashMap::new();
        for ty in &draw_order {
            if let Ok(img) = check_image_cache(image_cache, ctx, &format!("/tiles/{}.png", ty)) {
                tile_images.insert(ty.clone(), img.clone());
            }
        }

        let sale_image = check_image_cache(image_cache, ctx, SALE_IMAGE_PATH)?;
        let sale_image_width = sale_image.width() as f32 * eff_scale;
        let sales_offset = if let Some(offset) = self.tile_map_configuration.bounce_offset {
            offset
        } else {
            0.0
        };
        let sale_image_height = (sale_image.height() as f32 * (1.0 + sales_offset)) * eff_scale;

        let mut tiles_for_sale_batch = InstanceArray::new(ctx, sale_image.clone());

        // Capture the map into an offscreen image so the selected-tile menu can render as frosted
        // glass sampling it. Clearing to transparent keeps the capture+blit identical to drawing
        // the map straight to the frame (gaps show the prior frame, as before).
        let win = ctx.gfx.window().inner_size();
        let resolution = (win.width as f32, win.height as f32);
        let scene_img = image_cache.acquire_render_target(ctx, win.width, win.height);
        let mut scene_canvas = graphics::Canvas::from_image(ctx, scene_img.clone(), Some(graphics::Color::new(0.0, 0.0, 0.0, 0.0)));

        let mut selected_tile: Option<(f32, f32)> = None;
        {
            let canvas = &mut scene_canvas;
        // Draw row by row to preserve vertical layering
            for (_row, type_map) in self.tile_map_configuration.tile_map_rows.iter() {
                for tile_type in &draw_order {
                    if let Some(list) = type_map.get(tile_type) {
                        if let Some(tile_img) = tile_images.get(tile_type) {
                            let settings = get_tile_settings_for_tile_type(tile_type, &self.tile_map_configuration.tile_settings_map);
                            let mut batch = InstanceArray::new(ctx, tile_img.clone());

                            for &(x, y, development) in list {
                                // x and y are in tile-units; x may include +0.5 on even rows (pointy/offset grid)
                                // Apply camera (subtract cam_*), then convert to pixels and apply zoom.
                                let px = offset_x
                                    + (((x - cam_x_tiles) * tile_width) + settings.offset_x) * eff_scale;
                                let py = offset_y
                                    + (((y - cam_y_tiles) * row_pitch) + settings.offset_y) * eff_scale;

                                if development {
                                    tiles_for_sale_batch.push(
                                    DrawParam::new()
                                        .dest([px + sale_image_width * 0.7, py - sale_image_height * 0.4])
                                        .scale([
                                            eff_scale,
                                            eff_scale,
                                        ]),
                                    );
                                }
                                

                                if self.tile_map_configuration.hovered_tile.is_some() && self.tile_map_configuration.hovered_tile == Some((x as i32, y as i32)) || self.selected_tile.is_some() && self.selected_tile == Some((x as i32, y as i32)) {
                                    // Draw Highlight hovered tile

                                    if self.selected_tile.is_some() && self.selected_tile == Some((x as i32, y as i32)) {
                                        selected_tile = Some((px, py));
                                    }
                                    
                                    canvas.draw(tile_img, DrawParam::default()
                                    .dest([px, py])
                                    .scale([
                                        eff_scale * settings.scale_multiplier,
                                        eff_scale * settings.scale_multiplier,
                                    ])
                                    .color(graphics::Color::new(1.2, 1.2, 1.2, 1.0)));
                                } else {
                                    batch.push(
                                        DrawParam::new()
                                            .dest([px, py])
                                            .scale([
                                                eff_scale * settings.scale_multiplier,
                                                eff_scale * settings.scale_multiplier,
                                            ]),
                                    );
                                }
                            }
                            
                            canvas.draw(&batch, DrawParam::default());
                        }
                    }
                }
            }

        let quest_image = check_image_cache(image_cache, ctx, QUEST_IMAGE_PATH)?;
        let mut quest_image_batch = InstanceArray::new(ctx, quest_image.clone());
        let mut character_images: Vec<(String, f32, f32)> = Vec::new();

        for (_building_name, (quest_name, x_pos, y_pos)) in &self.tile_map_configuration.quest_building_map {
            let px = offset_x
                + (((*x_pos - cam_x_tiles) * tile_width)) * eff_scale;
            let py = offset_y
                + (((*y_pos - cam_y_tiles) * row_pitch)) * eff_scale;
            quest_image_batch.push(
                DrawParam::new()
                    .dest([px + 250.0 * eff_scale, py - 320.0 * eff_scale * (1.0 + sales_offset)])
                    .scale([
                        eff_scale * 0.9,
                        eff_scale * 0.9,
                    ]),
            );
            character_images.push((format!("/phone_ui/small_icons/{}.webp", quest_name ), px, py)); //if quest_name != "main" { quest_name} else { "mc" }
        }
            canvas.draw(&quest_image_batch, DrawParam::default());

        for (char_image_path, px, py) in character_images {
            if let Ok(char_image) = check_image_cache(image_cache, ctx, &char_image_path) {
                canvas.draw(char_image, DrawParam::default()
                    .dest([px + 265.0 * eff_scale, py  - 320.0 * eff_scale * (1.0 + sales_offset) + 74.0 * eff_scale])
                    .scale([
                        eff_scale * 0.5,
                        eff_scale * 0.5,
                    ]));
            }
        }
        
        
            canvas.draw(&tiles_for_sale_batch, DrawParam::default());
        }

        scene_canvas.finish(ctx)?;
        canvas.draw(&scene_img, DrawParam::default().dest([0.0, 0.0]));

        if let Some((px, py)) = selected_tile {
            self.draw_selected_menu(ctx, canvas, shaders, image_cache, &scene_img, resolution, px, py, eff_scale)?;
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
                for (x, y, x_pos, y_pos, ttype) in &self.tile_map_configuration.positions_for_debugging {
                    // Apply same camera and zoom for debug overlays
                    let settings = get_tile_settings_for_tile_type(ttype, &self.tile_map_configuration.tile_settings_map);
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
                            .font("HostGroteskBoldRegular")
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
                            .color(color)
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
        let window_size = ctx.gfx.window().inner_size();
        let window_width = window_size.width as f32;
        let window_height = window_size.height as f32;

        let (viewport_width, viewport_height, offset_x, offset_y) =
            self.get_scaled_dimensions(window_width, window_height);

        // Outside the viewport? No hover.
        
        let mut new_hovered_menu_item: Option<DevelopedTileOptions> = None;
        if let Some(_tile) = &self.selected_tile{
            if self.tile_menu_state.tile_menu_item_locations.len() > 0 {
                for (x_start, x_end, y_start, y_end, index) in &self.tile_menu_state.tile_menu_item_locations {
                    
                    if self.tile_menu_state.enabled_development_actions.contains(&index) && &x >= x_start && &x <= x_end && &y >= y_start && &y <= y_end {
                        new_hovered_menu_item = Some(index.clone());
                        break;
                    }
                }
                
                if new_hovered_menu_item.is_none() && self.tile_menu_state.hovered_menu_item.is_some() && !self.tile_menu_state.tile_menu_item_locations.is_empty() {
                    // let (x_start, x_end, y_start, y_end, index) = &self.tile_menu_state.tile_menu_item_locations[0].0;
                    if &x >= &self.tile_menu_state.tile_menu_item_locations.first().unwrap().0 
                     && &x <= &self.tile_menu_state.tile_menu_item_locations.last().unwrap().1
                     && &y >= &(self.tile_menu_state.tile_menu_item_locations.first().unwrap().2 - 1.5 * (self.tile_menu_state.tile_menu_item_locations.first().unwrap().3 - self.tile_menu_state.tile_menu_item_locations.first().unwrap().2))
                     && &y <= &self.tile_menu_state.tile_menu_item_locations.first().unwrap().3 {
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
        if let Some((x_start, x_end, y_start, y_end)) = &self.tile_menu_state.submenu_button_location {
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
        player: &mut Player
    ) -> GameResult {
        // Clear any displayed message when clicking anywhere
        // if let Some(development) = self.tile_menu_state.hovered_menu_item {

        // }

        if button == MouseButton::Left {

            // Menu action icon click (a tile is selected): select that action so its confirm
            // submenu shows. Coordinate-based so dev-api clicks work like hover-then-look.
            if self.selected_tile.is_some() {
                let icon_hit = self.tile_menu_state.tile_menu_item_locations.iter()
                    .find(|(xs, xe, ys, ye, action)| {
                        self.tile_menu_state.enabled_development_actions.contains(&action)
                            && x >= *xs && x <= *xe && y >= *ys && y <= *ye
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
            let submenu_clicked = self.tile_menu_state.submenu_button_location
                .map_or(false, |(xs, xe, ys, ye)| x >= xs && x <= xe && y >= ys && y <= ye);

            if let Some((x,y)) = self.selected_tile {
                if let Some(row_map) = self.tile_map_configuration.tile_map_type_lookup_rows.get(&y) {
                    if let Some(tile) = row_map.get(&x) {
                        if submenu_clicked {
                            println!("Submenu button clicked");
                            if let Some(development_action) = &self.tile_menu_state.hovered_menu_item {
                                println!("Development action selected:", );
                                if let Some(development) = &tile.development {
                                    println!("Performing development action: {:?}", development_action);
                                    match development_action {
                                        DevelopedTileOptions::Buy => {
                                            println!("Attempting to buy development at tile ({}, {})", x, y);
                                            if player.pay(development.money_cost, development.elixer_cost) {
                                                println!("Development purchased successfully");
                                                player.receive_tile(x, y, PlayerOwnedTile { tile_level: 0 });

                                                self.tile_map_configuration = make_initial_tilemap_configuration(player);

                                            }
                                        },
                                        DevelopedTileOptions::Travel => {
                                            if let Some(blocked_msg) = &tile.blocked_message {
                                                self.displayed_message = Some(blocked_msg.clone());
                                                return Ok(());
                                            }
                                            
                                            player.building = tile.tile_type.to_string();
                                            player.location = "facade".to_string();
                                            self.transition_to_state = Some(GameStateType::World);
                                            return Ok(());
                                        },
                                        _ => {}
                                    }
                                } else {
                                    println!("No development options available for this tile.");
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
                if let Some(row_map) = self.tile_map_configuration.tile_map_type_lookup_rows.get(&y) {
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
                            
                            player.building = tile.tile_type.to_string();
                            player.location = "facade".to_string();
                            self.transition_to_state = Some(GameStateType::World);
                            return Ok(());
                            
                        



                            //self.transition_to_state
                        
                       
                        } else if let Some(development) = &tile.development {
                            println!("Clicked on tile with development option:",);
                            if self.selected_tile == Some((x, y)) && self.tile_menu_state.enabled_development_actions.contains(&&DevelopedTileOptions::Travel) {
                                // Deselect if clicking the same tile
                                if let Some(blocked_msg) = &tile.blocked_message {
                                    self.displayed_message = Some(blocked_msg.clone());
                                    return Ok(());
                                }
                                
                                player.building = tile.tile_type.to_string();
                                player.location = "facade".to_string();
                                self.transition_to_state = Some(GameStateType::World);
                                return Ok(());
                            }

                            new_selected_tile = Some((x, y));

                            if development.player_owned.is_none() { 
                                self.tile_menu_state.enabled_development_actions = vec![&DevelopedTileOptions::Buy];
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



                                self.tile_menu_state.enabled_development_actions = enabled_development_actions;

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
        if self.tile_map_configuration.zoom_keycode_pressed.is_some() || self.tile_map_configuration.move_horizontal_keycode_pressed.is_some() || self.tile_map_configuration.move_vertical_keycode_pressed.is_some() {
            if let Some(keycode) = input.keycode {
                if keycode == KeyCode::W || keycode == KeyCode::S {
                    if input.keycode == self.tile_map_configuration.zoom_keycode_pressed {
                        self.tile_map_configuration.zoom_keycode_pressed = None;
                    }
                } else if keycode == KeyCode::Left || keycode == KeyCode::Right || keycode == KeyCode::A || keycode == KeyCode::D {
                    if input.keycode == self.tile_map_configuration.move_horizontal_keycode_pressed {
                        self.tile_map_configuration.move_horizontal_keycode_pressed = None;
                    }
                } else if keycode == KeyCode::Up || keycode == KeyCode::Down {
                    if input.keycode == self.tile_map_configuration.move_vertical_keycode_pressed {
                        self.tile_map_configuration.move_vertical_keycode_pressed = None;
                    }
                }
            }

        }
        
        Ok(())
    }


    fn key_down_event(&mut self, ctx: &mut Context, input: KeyInput, _repeated: bool, player: &mut Player) -> GameResult {

        
        

        if let Some(keycode) = input.keycode {

            if player.dev_mode && ctx.keyboard.is_key_pressed(KeyCode::LShift) {
                if let Some((x, y)) = self.tile_map_configuration.hovered_tile {
                    if let Some(row_map) = self.tile_map_configuration.tile_map_type_lookup_rows.get(&y) {
                        if let Some(tile) = row_map.get(&x) {
                            if let Some(settings) = self.tile_map_configuration.tile_settings_map.get_mut(&tile.tile_type) {
                                match keycode {
                                    KeyCode::W => {
                                        settings.scale_multiplier += 0.01;
                                        self.dirty = true;
                                    }
                                    KeyCode::S => {
                                        settings.scale_multiplier -= 0.01;
                                        if settings.scale_multiplier < 0.1 {
                                            settings.scale_multiplier = 0.1;
                                        }
                                        self.dirty = true;
                                    }
                                    KeyCode::Up => {
                                        settings.offset_y -= 1.0;
                                        self.dirty = true;
                                    }
                                    KeyCode::Down => {
                                        settings.offset_y += 1.0;
                                        self.dirty = true;
                                    }
                                    KeyCode::Left => {
                                        settings.offset_x -= 1.0;
                                        self.dirty = true;
                                    }
                                    KeyCode::Right => {
                                        settings.offset_x += 1.0;
                                        self.dirty = true;
                                    }
                                    _ => {}
                                }
                            }
                        }
                    }
                }


            } else if player.dev_mode && ctx.keyboard.is_key_pressed(KeyCode::LControl) {
                if keycode == KeyCode::S {
                    write_tile_settings(&self.tile_map_configuration.tile_settings_map);
                } else if keycode == KeyCode::M {
                    // Regenerate resources/maps/ardulin.json from the hardcoded layout.
                    if let Err(err) = export_hardcoded_map_to_json() {
                        println!("map export failed: {}", err);
                    }
                } else if keycode == KeyCode::L {
                    // Reload the current map from JSON (useful when hand-editing the map file).
                    if let Err(err) = self.load_map("ardulin", player) {
                        println!("map reload failed: {}", err);
                    }
                }
            } else {
                if keycode == KeyCode::W || keycode == KeyCode::S {
                    self.tile_map_configuration.zoom_keycode_pressed = Some(keycode);
                } else if keycode == KeyCode::Left || keycode == KeyCode::Right || keycode == KeyCode::A || keycode == KeyCode::D {
                    self.tile_map_configuration.move_horizontal_keycode_pressed = Some(keycode);
                } else if keycode == KeyCode::Up || keycode == KeyCode::Down {
                    self.tile_map_configuration.move_vertical_keycode_pressed = Some(keycode);
                }
            }
        
        }


        Ok(())
    }

    fn text_input_event(&mut self, _ctx: &mut Context, _character: char) -> GameResult {
        Ok(())
    }


    fn as_any(&self) -> &dyn Any {
        self
    }

    fn as_any_mut(&mut self) -> &mut dyn Any {
        self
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
            new_character_position: None,

        })
    }

}




// The original hardcoded tile layout, as a pure (x, y) -> tile_type function.
// This is the single source of truth used to export the map to JSON; once resources/maps/ardulin.json
// exists it is no longer called at runtime.
fn hardcoded_tile_type(x: i32, y: i32) -> &'static str {
    if x == 8 && y == 2 {
        "ardulin"
    } else if
        y < 0 || (y == 0 && !(4..=5).contains(&x)) || (y == 1 && !(4..=6).contains(&x)) || (y == 2 && !(3..=7).contains(&x)) {
        "mountain"
    } else if x == 4 && y == 20 {
        "road_with_construction_tunnel"
    } else if x == 4 && y == 13 {
        "school"
    } else if x == 5 && y == 14 {
        "hospital"
    } else if x == 6 && y == 7 {
        "mina_home"
    } else if x == 9 && y == 13 {
        "swimming_beach"
    } else if x == 7 && y == 6 {
        "susie_home"
    } else if x == 5 && y == 4 {
        "trucy_home"
    }
    else if ((14..=15).contains(&y) && x == 8)
                        || (x == 9 && (12..=13).contains(&y))
    || (x == 7 && (16..=17).contains(&y))
    || (x == 6 && (18..=19).contains(&y))
    || (x == 5 && (20..=21).contains(&y))
    {
        "beach"
    } else if (y > 15 && x > 6)
    || (x == 6 && y >= 20)
    || ((14..=15).contains(&y) && x == 9)
    {
        "water"
    } else if x == -1 && y == 14
        || ((15..=16).contains(&y) && x == 0)
        || ((17..=18).contains(&y) && x == 1)
        || ((19..=20).contains(&y) && x == 2)
        || x == 3 && y == 21
    {
        "desert_edge"
    } else if (15..=16).contains(&y) && x == -1
        || (17..=18).contains(&y) && x == 0
        || (19..=20).contains(&y) && ((0..=1).contains(&x))
        || (20..=21).contains(&y) && x == 1
        || (21..=22).contains(&y) && x == 0
        || (21..=22).contains(&y) && x == 0
        || x == 2 && y == 21
        || x == -1 && y == 20
        || x == -1 && y == 18
    {
        "desert"
    } else if (y < 4 && !(4..=9).contains(&x)) || ((4..=9).contains(&x) && y < 2) {
        "snow"
    } else if (((4..=5).contains(&y) && !(4..=9).contains(&x))
        || ((4..=9).contains(&x) && (2..=3).contains(&y)))
    {
        "snow_patches_on_grass"
    } else if x == 2 && y == 6
    {
        "broken_road_turn"
    }
    else if y == 17 && x == 3 || x == 0 && y == 11 || x == 1 && y == 14 {
        "three_way_junction"
    } else if y == 15 && x == 7 {
        "three_way_junction_left"
    }
    else if ((14..=15).contains(&y) && x == 4)
        || x == 5 && y == 13 || x == 3 && y == 16
                                || ((10..=11).contains(&y) && x == 9)
        || ((12..=13).contains(&y) && x == 8)
        || ((14..=15).contains(&y) && x == 7)
        || ((16..=17).contains(&y) && x == 6)
        || ((18..=19).contains(&y) && x == 5)
        || ((8..=9).contains(&y) && x == 7)
        || ((6..=7).contains(&y) && x == 8)
        || ((10..=11).contains(&y) && x == 6)
        || (x == 2 && (12..=13).contains(&y))
        || (x == 3 && (10..=11).contains(&y))
        || (x == 1 && (8..=9).contains(&y))
        || x == 2 && y == 7
        || x == 0 && y == 10
        || (x == 6 && (4..=5).contains(&y))
        || (x == 5 && (6..=7).contains(&y))
        || x == 4 && y == 8
        || x == 4 && y == 21
        || ((4..=5).contains(&y) && x == 9)
    {
        "road"
    } else if x == 5 && y == 11
    || (x == 6 && (13..=14).contains(&y))
    || x == -1 && y == 10 || x == 4 && y == 19
    || (x == 0 && (11..=12).contains(&y))
    || (x == 1 && (13..=14).contains(&y))
    || (x == 2 && (15..=16).contains(&y))
    || (x == 3 && (17..=18).contains(&y))
    ||  x ==4 && y == 10
    || (x == 3 && (7..=8).contains(&y))
    {
        "road_left"
    } else if x == 5 && y == 12 || x ==4 && y == 9 {
        "crossroad"
    }
    else {
        "grass"
    }
}

// The original hardcoded development plots, as a pure function. Runtime `player_owned` is
// filled in separately when a configuration is built.
fn hardcoded_development(x: i32, y: i32) -> Option<TileDevelopmentInfo> {
    if x == 6 && y == 12 {
        Some(TileDevelopmentInfo {
            money_cost: 1000,
            elixer_cost: 0,
            upkeep: (200, 0),
            development_time_seconds: 10.0,
            mandated_building: Some("rose_home".to_string()),
            name: Some("the cheap house".to_string()),
            player_owned: None,
            max_level: 0,
        })
    } else {
        None
    }
}

// Serialize the current hardcoded ardulin map to resources/maps/ardulin.json. One-time migration
// helper, triggered from dev mode; safe to keep for regenerating the map file.
pub fn export_hardcoded_map_to_json() -> Result<(), String> {
    let x_start = -1;
    let x_end = TILES_PER_COLUMN - 1; // loop was -1..TILES_PER_COLUMN
    let y_start = -2;
    let y_end = TILES_PER_ROW; // loop was -2..=TILES_PER_ROW

    let mut rows: Vec<String> = Vec::new();
    for y in y_start..=y_end {
        let mut tokens: Vec<String> = Vec::new();
        for x in x_start..=x_end {
            tokens.push(hardcoded_tile_type(x, y).to_string());
        }
        rows.push(tokens.join(" "));
    }

    let mut gateways: HashMap<String, GatewaySpec> = HashMap::new();
    for ty in ["school", "ardulin", "hospital", "mina_home", "swimming_beach", "susie_home", "trucy_home"] {
        let blocked_message = if ty == "ardulin" {
            Some("You are turned away at the gate.".to_string())
        } else {
            None
        };
        gateways.insert(ty.to_string(), GatewaySpec { blocked_message });
    }

    let mut developments: Vec<DevelopmentSpec> = Vec::new();
    for y in y_start..=y_end {
        for x in x_start..=x_end {
            if let Some(dev) = hardcoded_development(x, y) {
                developments.push(DevelopmentSpec {
                    x,
                    y,
                    money_cost: dev.money_cost,
                    elixer_cost: dev.elixer_cost,
                    upkeep: dev.upkeep,
                    development_time_seconds: dev.development_time_seconds,
                    mandated_building: dev.mandated_building,
                    name: dev.name,
                    max_level: dev.max_level,
                });
            }
        }
    }

    let def = MapDefinition {
        name: "ardulin".to_string(),
        tile_width: BASE_TILE_WIDTH,
        tile_height: BASE_TILE_HEIGHT,
        iso_factor: ISO_FACTOR,
        grid: GridSpec { x_start, x_end, y_start, y_end },
        fit_cols: TILES_PER_COLUMN,
        fit_rows: TILES_PER_ROW,
        draw_order: TYPE_ORDER.iter().map(|s| s.to_string()).collect(),
        legend: HashMap::new(),
        rows,
        gateways,
        developments,
        tile_settings: HashMap::new(),
    };

    save_map_definition(&def)
}

// Build a tilemap configuration from a loaded map definition. Replaces the hardcoded generator.
fn build_tilemap_configuration(def: &MapDefinition, player: &Player) -> Result<TileMapConfiguration, String> {
    let tile_types = def.tile_types()?;

    let development_lookup: HashMap<(i32, i32), &DevelopmentSpec> =
        def.developments.iter().map(|d| ((d.x, d.y), d)).collect();

    let mut rows: BTreeMap<i32, HashMap<String, Vec<(f32, f32, bool)>>> = BTreeMap::new();
    let mut tile_map_type_lookup_rows: BTreeMap<i32, HashMap<i32, Tile>> = BTreeMap::new();
    let mut positions_for_debugging: Vec<(i32, i32, f32, f32, String)> = Vec::new();
    let mut any_bounce = false;

    let mut quest_building_map: HashMap<String, (String, f32, f32)> = get_quests_for_map(player);

    for y in def.grid.y_start..=def.grid.y_end {
        let y_is_even = y % 2 == 0;
        for x in def.grid.x_start..=def.grid.x_end {
            let mut tile_type = tile_types
                .get(&(x, y))
                .cloned()
                .ok_or_else(|| format!("map '{}': missing tile at ({},{})", def.name, x, y))?;

            let development: Option<TileDevelopmentInfo> = development_lookup.get(&(x, y)).map(|spec| {
                TileDevelopmentInfo {
                    money_cost: spec.money_cost,
                    elixer_cost: spec.elixer_cost,
                    upkeep: spec.upkeep,
                    development_time_seconds: spec.development_time_seconds,
                    mandated_building: spec.mandated_building.clone(),
                    name: spec.name.clone(),
                    player_owned: player.get_tile_level(x, y),
                    max_level: spec.max_level,
                }
            });

            let mut draw_sales_bounce = false;
            if let Some(dev) = &development {
                if dev.player_owned.is_some() {
                    if let Some(mandated_building) = &dev.mandated_building {
                        tile_type = mandated_building.clone();
                    }
                } else {
                    draw_sales_bounce = true;
                }
            }

            if !any_bounce && development.is_some() || !any_bounce && !quest_building_map.is_empty() {
                any_bounce = true;
            }

            let placed_x = if !y_is_even { x as f32 } else { x as f32 + 0.5 };

            rows.entry(y)
                .or_insert_with(HashMap::new)
                .entry(tile_type.clone())
                .or_insert_with(Vec::new)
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
                .or_insert_with(HashMap::new)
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

fn make_initial_tilemap_configuration(player: &Player) -> TileMapConfiguration {
    match load_map_definition("ardulin").and_then(|def| build_tilemap_configuration(&def, player)) {
        Ok(config) => config,
        Err(err) => {
            eprintln!("failed to load map 'ardulin': {} — falling back to empty map", err);
            empty_tilemap_configuration()
        }
    }
}



fn load_tile_settings() -> HashMap<String, TileSettings> {

    const TILE_SETTINGS_PATH: &str = "resources/tiles/tilesettings_config.json";

    if let Ok(contents) = std::fs::read_to_string(TILE_SETTINGS_PATH) {
        if let Ok(settings_map) = serde_json::from_str::<HashMap<String, TileSettings>>(&contents) {
            return settings_map;
        }
    }

    // If loading failed, return empty map
    HashMap::new()
}

fn get_tile_settings_for_tile_type(tile_type: &str, tile_settings_map: &HashMap<String, TileSettings>) -> TileSettings {


    if let Some(settings) = tile_settings_map.get(tile_type) {
        return settings.clone();
    } else {
        // Default settings
        return TileSettings {
            scale_multiplier: 1.0,
            offset_x: 0.0,
            offset_y: 0.0,
        };
    }
}


fn write_tile_settings(settings_map: &HashMap<String, TileSettings>) -> () {

    const TILE_SETTINGS_PATH: &str = "resources/tiles/tilesettings_config.json";
    println!("Saving tiles to {}", TILE_SETTINGS_PATH);
    if let Some(dir) = std::path::Path::new(&TILE_SETTINGS_PATH).parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    // Create config file with default position
    let json = serde_json::to_string_pretty(&settings_map)
        .unwrap_or_default();
    let _ = std::fs::write(&TILE_SETTINGS_PATH, json);

}


#[cfg(test)]
mod tests {
    use super::*;

    // Generates resources/maps/ardulin.json from the hardcoded layout and verifies that reloading
    // it reproduces the exact same per-tile types. Run with `cargo test export_ardulin_map`.
    #[test]
    fn export_ardulin_map() {
        export_hardcoded_map_to_json().expect("export should succeed");

        let def = load_map_definition("ardulin").expect("reload should succeed");
        let types = def.tile_types().expect("grid should be valid");

        for y in -2..=TILES_PER_ROW {
            for x in -1..TILES_PER_COLUMN {
                assert_eq!(
                    types.get(&(x, y)).map(|s| s.as_str()),
                    Some(hardcoded_tile_type(x, y)),
                    "tile type mismatch at ({}, {})",
                    x,
                    y
                );
            }
        }
    }

    // Proves a differently-sized map (5x5, non-default tile size / iso factor, short-code legend)
    // loads, validates, and resolves its legend correctly.
    #[test]
    fn load_test5_map() {
        let def = load_map_definition("test5").expect("test5 should load and validate");
        assert_eq!(def.grid.width(), 5);
        assert_eq!(def.grid.height(), 5);
        assert_eq!(def.tile_width, 512.0);
        assert_eq!(def.iso_factor, 0.5);

        let types = def.tile_types().expect("grid should be valid");
        assert_eq!(types.get(&(2, 2)).map(|s| s.as_str()), Some("school")); // "sc" legend
        assert_eq!(types.get(&(0, 0)).map(|s| s.as_str()), Some("mountain"));
        assert_eq!(types.get(&(0, 4)).map(|s| s.as_str()), Some("water"));
        assert_eq!(types.get(&(2, 4)).map(|s| s.as_str()), Some("road"));
    }
}
