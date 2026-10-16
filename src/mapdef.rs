use std::collections::HashMap;

use serde::{Deserialize, Serialize};

use crate::tilemapstate::TileSettings;

// Defaults preserve the original hardcoded ardulin map so old-style maps stay valid.
fn default_tile_width() -> f32 {
    660.0
}
fn default_tile_height() -> f32 {
    450.0
}
fn default_iso_factor() -> f32 {
    0.38
}

#[derive(Serialize, Deserialize, Clone)]
pub struct GridSpec {
    pub x_start: i32,
    pub x_end: i32,
    pub y_start: i32,
    pub y_end: i32,
}

impl GridSpec {
    pub fn width(&self) -> i32 {
        self.x_end - self.x_start + 1
    }
    pub fn height(&self) -> i32 {
        self.y_end - self.y_start + 1
    }
}

#[derive(Serialize, Deserialize, Clone, Default)]
pub struct GatewaySpec {
    #[serde(default)]
    pub blocked_message: Option<String>,
}

#[derive(Serialize, Deserialize, Clone)]
pub struct PurchaseMessageSpec {
    pub sender: String,
    pub message: String,
}

// Mirrors TileDevelopmentInfo but carries a position and omits the runtime `player_owned` field.
#[derive(Serialize, Deserialize, Clone)]
pub struct DevelopmentSpec {
    pub x: i32,
    pub y: i32,
    // What buying the tile costs, by resource id.
    #[serde(default)]
    pub costs: HashMap<String, i64>,
    // Older spellings of `costs` for the money/elixer resources.
    #[serde(default)]
    pub money_cost: i64,
    #[serde(default)]
    pub elixer_cost: i64,
    #[serde(default)]
    pub upkeep: (i64, i64),
    pub development_time_seconds: f32,
    pub mandated_building: Option<String>,
    pub name: Option<String>,
    pub max_level: i32,
    #[serde(default)]
    pub allowed_actions: Vec<String>,
    // Optional persistent dialogue/quest flag set to 1 when this tile is bought.
    #[serde(default)]
    pub purchase_variable: Option<String>,
    // Optional story gate: the Buy action and sale marker stay hidden until this variable is 1.
    #[serde(default)]
    pub purchase_requires_variable: Option<String>,
    #[serde(default)]
    pub purchase_blocked_message: Option<String>,
    // Optional phone message delivered immediately after a successful tile purchase.
    #[serde(default)]
    pub purchase_message: Option<PurchaseMessageSpec>,
}

impl DevelopmentSpec {
    /// The purchase cost per resource, with the legacy money/elixer fields folded in, in a
    /// stable (sorted) order.
    pub fn costs(&self) -> Vec<(String, i64)> {
        let mut costs: std::collections::BTreeMap<String, i64> = self
            .costs
            .iter()
            .map(|(id, amount)| (id.to_ascii_lowercase(), *amount))
            .collect();
        if self.money_cost != 0 {
            costs.entry("money".to_string()).or_insert(self.money_cost);
        }
        if self.elixer_cost != 0 {
            costs.entry("elixer".to_string()).or_insert(self.elixer_cost);
        }
        costs.into_iter().filter(|(_, amount)| *amount != 0).collect()
    }
}

#[derive(Serialize, Deserialize, Clone)]
pub struct MapDefinition {
    pub name: String,
    #[serde(default = "default_tile_width")]
    pub tile_width: f32,
    #[serde(default = "default_tile_height")]
    pub tile_height: f32,
    #[serde(default = "default_iso_factor")]
    pub iso_factor: f32,
    pub grid: GridSpec,
    // Extent used for the fit-to-screen / camera-clamp math. Kept separate from `grid`
    // because the original map's fit math used different bounds than its drawn extent.
    pub fit_cols: i32,
    pub fit_rows: i32,
    pub draw_order: Vec<String>,
    // Optional short-code -> tile-type map. Tokens not present here are treated as literal
    // tile-type names, so a row can spell out full names when no legend entry exists.
    #[serde(default)]
    pub legend: HashMap<String, String>,
    // One string per grid row (top y_start to bottom y_end), tokens separated by whitespace,
    // one token per column x_start..=x_end.
    pub rows: Vec<String>,
    // Tile types that act as building gateways, keyed by tile-type name.
    #[serde(default)]
    pub gateways: HashMap<String, GatewaySpec>,
    #[serde(default)]
    pub developments: Vec<DevelopmentSpec>,
    // Per-map tile visual tuning, merged over the global tilesettings_config.json.
    #[serde(default)]
    pub tile_settings: HashMap<String, TileSettings>,
}

impl MapDefinition {
    // Resolve a row token to its tile-type name (via legend, else the token itself).
    pub fn resolve_token<'a>(&'a self, token: &'a str) -> &'a str {
        self.legend.get(token).map(|s| s.as_str()).unwrap_or(token)
    }

    // Parse the grid into an (x, y) -> tile_type map, validating shape and known types.
    pub fn tile_types(&self) -> Result<HashMap<(i32, i32), String>, String> {
        let expected_rows = self.grid.height();
        if self.rows.len() as i32 != expected_rows {
            return Err(format!(
                "map '{}': expected {} rows, found {}",
                self.name,
                expected_rows,
                self.rows.len()
            ));
        }

        let mut map = HashMap::new();
        for (row_index, row) in self.rows.iter().enumerate() {
            let y = self.grid.y_start + row_index as i32;
            let tokens: Vec<&str> = row.split_whitespace().collect();
            if tokens.len() as i32 != self.grid.width() {
                return Err(format!(
                    "map '{}': row for y={} has {} tokens, expected {}",
                    self.name,
                    y,
                    tokens.len(),
                    self.grid.width()
                ));
            }
            for (col_index, token) in tokens.iter().enumerate() {
                let x = self.grid.x_start + col_index as i32;
                let tile_type = self.resolve_token(token).to_string();
                if !self.draw_order.contains(&tile_type) {
                    return Err(format!(
                        "map '{}': tile type '{}' at ({},{}) is not in draw_order",
                        self.name, tile_type, x, y
                    ));
                }
                map.insert((x, y), tile_type);
            }
        }
        Ok(map)
    }
}

pub fn load_map_definition(name: &str) -> Result<MapDefinition, String> {
    let path = crate::paths::game_path_string(format!("maps/{}.json", name));
    let contents =
        std::fs::read_to_string(&path).map_err(|e| format!("failed to read {}: {}", path, e))?;
    let def: MapDefinition =
        serde_json::from_str(&contents).map_err(|e| format!("failed to parse {}: {}", path, e))?;
    // Validate eagerly so a malformed map fails loudly at load, not mid-draw.
    def.tile_types()?;
    Ok(def)
}

#[allow(dead_code)] // Editor-facing API; the runtime currently only loads definitions.
pub fn save_map_definition(def: &MapDefinition) -> Result<(), String> {
    let path = crate::paths::game_path_string(format!("maps/{}.json", def.name));
    if let Some(dir) = std::path::Path::new(&path).parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let json = serde_json::to_string_pretty(def).map_err(|e| e.to_string())?;
    std::fs::write(&path, json).map_err(|e| format!("failed to write {}: {}", path, e))?;
    log::info!("Saved map definition to {}", path);
    Ok(())
}
