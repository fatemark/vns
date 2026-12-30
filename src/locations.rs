use serde::{Deserialize, Serialize};

use crate::player::{CharacterActivation, Player};
use crate::quests::{active_quests_at, check_active_quest};
use crate::world::{Character, Position};

fn configured_position(values: [f32; 4]) -> Position {
    Position {
        x: values[0],
        y: values[1],
        width: values[2],
        height: values[3],
    }
}
fn default_gateway_position() -> Position {
    configured_position(
        crate::game_config::get()
            .presentation
            .editor_defaults
            .gateway_position,
    )
}

#[derive(Clone)] // Add this derive
#[derive(Default)]
pub struct Location {
    pub name: String, // Make these public
    pub characters: Option<Vec<Character>>,
    pub exit_location: Option<String>,
    pub exit_building: Option<String>,
    pub exit: bool,
    pub gateways: Option<Vec<GateWay>>,
}

#[derive(Serialize, Deserialize)]
struct ExitConfig {
    #[serde(flatten)]
    locations: std::collections::HashMap<String, Vec<String>>,
}


impl Default for GateWay {
    fn default() -> Self {
        GateWay {
            id: None,
            label: None,
            leading_to_location: String::new(),
            leading_to_building: None,
            position: default_gateway_position(),
            visual: GatewayVisual::default(),
            exit_building: String::new(),
        }
    }
}

#[derive(Clone, Serialize, Deserialize, Debug, Default)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum GatewayVisual {
    #[default]
    LocationArt,
    Arrow {
        #[serde(default)]
        rotation_degrees: f32,
    },
}

impl GatewayVisual {
    pub fn is_location_art(&self) -> bool {
        matches!(self, Self::LocationArt)
    }

    pub fn arrow_rotation_degrees(&self) -> Option<f32> {
        match self {
            Self::LocationArt => None,
            Self::Arrow { rotation_degrees } => Some(*rotation_degrees),
        }
    }
}

#[derive(Clone, Serialize, Deserialize, Debug)]
pub struct GateWay {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    pub leading_to_location: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub leading_to_building: Option<String>,
    pub position: Position,
    #[serde(default, skip_serializing_if = "GatewayVisual::is_location_art")]
    pub visual: GatewayVisual,
    // Legacy authoring metadata. Older gateway configs contain this field, but traversal never
    // used it consistently (school gateways, for example, contain "map"). New routes should use
    // `leading_to_building`.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub exit_building: String,
}

impl GateWay {
    pub fn gateway_id(&self) -> &str {
        self.id
            .as_deref()
            .filter(|id| !id.is_empty())
            .unwrap_or(&self.leading_to_location)
    }

    pub fn display_label(&self, humanize_fallback: bool) -> String {
        if let Some(custom) = self.label.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            return custom.to_string();
        }
        if !humanize_fallback {
            return self.leading_to_location.clone();
        }
        humanize_slug(&self.leading_to_location)
    }

    pub fn destination_building<'a>(&'a self, current_building: &'a str) -> &'a str {
        self.leading_to_building
            .as_deref()
            .filter(|building| !building.is_empty())
            .unwrap_or(current_building)
    }

    pub fn leads_to_another_building(&self, current_building: &str) -> bool {
        !self
            .destination_building(current_building)
            .eq_ignore_ascii_case(current_building)
    }
}

pub(crate) fn humanize_slug(slug: &str) -> String {
    let words: Vec<String> = slug
        .split(['_', '-'])
        .filter(|part| !part.is_empty())
        .map(|part| {
            let mut chars = part.chars();
            match chars.next() {
                Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
                None => String::new(),
            }
        })
        .collect();
    if words.is_empty() {
        slug.to_string()
    } else {
        words.join(" ")
    }
}

#[derive(Clone, Serialize, Deserialize, Debug)]
pub struct DisabledGateway {
    pub building: String,
    pub location: String,
    pub time: Option<u8>,
    pub gateway: String,
    pub any_time_disabled: bool,
    pub message: String,
    pub unlockable_by_item: Option<(String, u32)>,
}

impl Default for DisabledGateway {
    fn default() -> Self {
        DisabledGateway {
            building: "".to_string(),
            location: "".to_string(),
            time: None,
            gateway: "".to_string(),
            any_time_disabled: true,
            message: crate::ui_text::get("gateway_not_allowed"),
            unlockable_by_item: None,
        }
    }
}

pub fn get_location(player: &Player) -> Location {
    // A tile-map overworld is a navigation state, not a filesystem-backed location. Returning a
    // synthetic location here also protects prefetch and developer tooling from probing
    // resources/locations/<overworld>/.
    if crate::game_config::is_overworld_screen(&player.building) {
        return Location {
            name: crate::game_config::get().world_rules.world_location.clone(),
            characters: None,
            exit_location: None,
            exit_building: None,
            exit: false,
            gateways: None,
        };
    }

    let art = crate::game_config::art_variant(
        player.time,
        &player.building,
        &player.day_background_overrides,
    );
    let gateways = get_gateways(&player.building, &player.location, art);

    let mut exit = false;
    let mut exit_location = None;
    let mut exit_building = Some(player.building.clone());

    if player.location == crate::game_config::get().world_rules.default_entry_location {
        let facade_exit = &crate::game_config::get().world_rules.facade_exit;
        exit_building = Some(facade_exit.exit_building.clone());
        exit_location = Some(facade_exit.exit_location.clone());
        exit = true;
    } else {
        let exit_result = get_exit(&player.location, &player.building);
        if let Ok((has_exit, loc)) = exit_result {
            exit = has_exit;
            if has_exit {
                exit_location = Some(loc);
            }
        }
    }

    // Dev mode keeps an escape hatch for locations without an authored exit, but an authored
    // route (including the facade's route to the overworld) must take precedence.
    if player.dev_mode && !exit {
        exit = true;
        exit_location = Some(
            crate::game_config::get()
                .world_rules
                .default_entry_location
                .clone(),
        );
    }

    let characters = if player.dev_mode {
        log::debug!("getting dev mode characters");
        get_dev_mode_characters(player)
    } else {
        // Positions are viewport-fraction stage slots (see stage_positions.rs); WorldState
        // converts them to background-pixel space. Groups that would land on the same slot are
        // spread over the remaining slots so independent activations never overlap.
        let mut used_slots = Vec::new();
        active_character_activations(player)
            .into_iter()
            .map(|mut character_activation| {
                let (slot_name, position) = crate::stage_positions::resolve(
                    character_activation.position.as_deref(),
                    &mut used_slots,
                );
                // Keep the resolved slot (which can differ from the requested slot when another
                // activation already occupies it) so rendering uses that slot's default facing.
                character_activation.position = Some(slot_name);
                Character {
                    position,
                    character_activation,
                }
            })
            .collect()
    };

    Location {
        name: player.location.clone(),
        characters: if characters.is_empty() {
            None
        } else {
            Some(characters)
        },
        exit_location,
        exit_building,
        exit,
        gateways,
    }
}

pub fn get_dev_mode_characters(player: &Player) -> Vec<Character> {
    let mut characters = Vec::new();

    if player.dev_mode {
        let rules = &crate::game_config::get().world_rules;
        let (default_slot, position) = crate::stage_positions::resolve(None, &mut Vec::new());
        characters.push(Character {
            character_activation: CharacterActivation {
                character: rules.dev_preview_character.clone(),
                displayed_characters: vec![(
                    rules.dev_preview_character.clone(),
                    rules.dev_preview_outfit.clone(),
                )],
                time: player.time,
                days: None,
                position: Some(default_slot),
            },
            position,
        });

        // if let Ok(entries) = fs::read_dir(dir_path) {
        //     for entry in entries.flatten() {
        //         println!("entry: {:?}", entry);
        //         let file_name = entry.file_name();
        //         if let Some(file_name_str) = file_name.to_str() {
        //             if file_name_str != "night.webp" && file_name_str != "night.png" && file_name_str != "default.webp" && file_name_str != "default.png" && file_name_str.ends_with(".webp") && !file_name_str.ends_with(".json"){
        //                 // Remove _hover.webp to get character name
        //                 let char_name = file_name_str
        //                     .strip_suffix(".webp")
        //                     .unwrap()
        //                     .to_string();

        //                 characters.push(Character {
        //                     character_activation: CharacterActivation {
        //                         character: char_name.clone(),
        //                         time: player.time,
        //                         days: None,
        //                         outfit: "default".to_string(),
        //                     },
        //                     position: get_character_position(
        //                         &player.building,
        //                         &player.location,
        //                         "default"
        //                     )
        //                 });
        //             }
        //         }
        //     }
        // }
    }

    characters
}

pub fn get_default_location(building: &str, time: &u8) -> (String, Option<String>) {
    let rules = &crate::game_config::get().world_rules;
    if building == rules.world_building {
        return (rules.world_location.clone(), None);
    }
    let message = rules
        .building_closures
        .iter()
        .find(|closure| closure.building == building && closure.times.contains(time))
        .map(|closure| closure.message.clone());
    (rules.default_entry_location.clone(), message)
}

#[cfg_attr(not(test), allow(dead_code))]
pub fn check_character_activation(player: &Player) -> Option<CharacterActivation> {
    let explicit_activation = player
        .character_activations
        .get(&(player.building.clone(), player.location.clone()))
        .filter(|activation| {
            activation.time == player.time
                && activation
                    .days
                    .as_ref()
                    .is_none_or(|days| days.contains(&player.day_of_the_week))
        })
        .cloned();

    let quest_character =
        check_active_quest(player, &player.building, &player.location, &player.time).and_then(
            |quest| {
                crate::game_config::get()
                    .characters
                    .characters
                    .iter()
                    .find(|character| character.id.eq_ignore_ascii_case(&quest.initiator))
                    .map(|character| character.id.clone())
            },
        );

    match (explicit_activation, quest_character) {
        (Some(mut activation), Some(quest_character)) => {
            // An explicit activation owns appearance details such as outfit, days, and cast.
            // If it describes another ambient character, retain that cast and add the quest
            // activator so both remain visible while the quest step is active.
            if !activation
                .displayed_characters
                .iter()
                .any(|(character, _)| character.eq_ignore_ascii_case(&quest_character))
            {
                activation
                    .displayed_characters
                    .push((quest_character.clone(), "default".to_string()));
            }
            // World clicks use this field as the dialogue target. The active quest character
            // therefore owns the combined group until the step is completed.
            activation.character = quest_character;
            Some(activation)
        }
        (Some(activation), None) => Some(activation),
        (None, Some(quest_character)) => Some(CharacterActivation {
            character: quest_character.clone(),
            displayed_characters: vec![(quest_character, "default".to_string())],
            time: player.time,
            days: None,
            position: None,
        }),
        (None, None) => None,
    }
}

/// Resolve every independently clickable character at the current coordinate. Legacy activation
/// records, new scheduled presences, and quest-derived presences are merged without allowing a
/// quest to turn an unrelated ambient character into its click target.
pub fn active_character_activations(player: &Player) -> Vec<CharacterActivation> {
    active_character_activations_at(player, &player.building, &player.location)
}

pub fn active_character_activations_at(
    player: &Player,
    building: &str,
    location: &str,
) -> Vec<CharacterActivation> {
    // Quest groups always sort before ambient groups. The numeric priority remains meaningful
    // within each kind, but even a high-priority presence must not duplicate a quest cast member.
    let mut resolved: Vec<(bool, i32, String, CharacterActivation)> = Vec::new();

    if let Some(legacy) = player
        .character_activations
        .get(&(building.to_string(), location.to_string()))
        .filter(|activation| {
            activation.time == player.time
                && activation
                    .days
                    .as_ref()
                    .is_none_or(|days| days.contains(&player.day_of_the_week))
        })
    {
        resolved.push((
            false,
            0,
            format!("legacy:{}", legacy.character),
            legacy.clone(),
        ));
    }

    for presence in player
        .character_presences
        .values()
        .filter(|presence| presence.is_active_at(player, building, location))
    {
        resolved.push((
            false,
            presence.priority,
            presence.id.clone(),
            presence.as_activation(),
        ));
    }

    for quest in active_quests_at(player, building, location, &player.time) {
        let Some(character) = crate::game_config::get()
            .characters
            .characters
            .iter()
            .find(|character| character.id.eq_ignore_ascii_case(&quest.initiator))
            .map(|character| character.id.clone())
        else {
            continue;
        };
        // The step's cast stands beside the initiator as one group: same stage slot, one click
        // target. Unknown cast names are dropped rather than drawing a sprite with no character.
        let mut displayed = vec![(character.clone(), "default".to_string())];
        for name in &quest.cast {
            if name.eq_ignore_ascii_case(&character) {
                continue;
            }
            let Some(cast_member) = crate::game_config::get()
                .characters
                .characters
                .iter()
                .find(|definition| definition.id.eq_ignore_ascii_case(name))
                .map(|definition| definition.id.clone())
            else {
                log::warn!("Quest cast character '{}' is not defined; skipping", name);
                continue;
            };
            if !displayed
                .iter()
                .any(|(shown, _)| shown.eq_ignore_ascii_case(&cast_member))
            {
                displayed.push((cast_member, "default".to_string()));
            }
        }
        resolved.push((
            true,
            100,
            format!(
                "quest:{}:{}:{}",
                quest.quest_main_character, quest.quest_id, quest.quest_item_id
            ),
            CharacterActivation {
                character,
                displayed_characters: displayed,
                time: player.time,
                days: None,
                position: quest.position.clone(),
            },
        ));
    }

    resolved.sort_by(|a, b| {
        b.0.cmp(&a.0)
            .then_with(|| b.1.cmp(&a.1))
            .then_with(|| a.2.cmp(&b.2))
    });
    let mut claimed_characters = std::collections::HashSet::new();
    resolved
        .into_iter()
        .filter_map(|(_, _, _, mut activation)| {
            let click_target = activation.character.to_ascii_lowercase();
            if claimed_characters.contains(&click_target) {
                return None;
            }

            // Keep unique, unclaimed sprites in lower-priority groups. This preserves unrelated
            // ambient characters while ensuring a quest cast member is drawn only in its quest
            // group. A lower-priority group whose click target is already claimed is discarded
            // above because it no longer has a valid independent interaction owner.
            let mut group_characters = std::collections::HashSet::new();
            activation.displayed_characters.retain(|(character, _)| {
                let character = character.to_ascii_lowercase();
                group_characters.insert(character.clone())
                    && !claimed_characters.contains(&character)
            });
            if activation.displayed_characters.is_empty() {
                return None;
            }

            claimed_characters.insert(click_target);
            claimed_characters.extend(
                activation
                    .displayed_characters
                    .iter()
                    .map(|(character, _)| character.to_ascii_lowercase()),
            );
            Some(activation)
        })
        .collect()
}

// pub fn add_character_activation(player: &mut Player, character: &str, bulding: &str, location: &str, time: u8) {
//     player.character_activations.insert((bulding.to_string(), location.to_string()), CharacterActivation { character: character.to_string(), time });
// }

// ... existing code ...
#[allow(dead_code)] // Compatibility helper for external game-specific state transitions.
pub fn remove_character_activation(
    player: &mut Player,
    character: &str,
    bulding: &str,
    location: &str,
) {
    let key = (bulding.to_string(), location.to_string());
    if let Some(activation) = player.character_activations.get(&key) {
        if activation.character == character {
            player.character_activations.remove(&key);
        }
    }
    player.character_presences.retain(|_, presence| {
        !(presence.character.eq_ignore_ascii_case(character)
            && presence.building.eq_ignore_ascii_case(bulding)
            && presence.location.eq_ignore_ascii_case(location))
    });
}

pub fn get_exit(location: &str, building: &str) -> Result<(bool, String), std::io::Error> {
    let path = crate::paths::game_path_string(format!(
        "locations/{}/{}_location_exits.json",
        building, building
    ));
    match std::fs::read_to_string(&path) {
        Ok(content) => {
            let config: Result<ExitConfig, _> = serde_json::from_str(&content);
            match config {
                Ok(exit_config) => {
                    // Look for the current location in the hashmap
                    if let Some(exits) = exit_config.locations.get(location) {
                        if let Some(first_exit) = exits.first() {
                            log::debug!("Found exit for {}: {}", path, first_exit);
                            Ok((true, first_exit.clone()))
                        } else {
                            log::warn!("No exits found for {} in config", path);
                            Ok((false, String::new()))
                        }
                    } else {
                        log::warn!("No exit config found for {} in config", path);
                        Ok((false, String::new()))
                    }
                }
                Err(e) => {
                    log::warn!("Error parsing exit config for {}: {}", path, e);
                    Ok((false, String::new()))
                }
            }
        }
        Err(e) => {
            if e.kind() == std::io::ErrorKind::NotFound {
                log::warn!("Exit config file not found for {}: {}", path, e);
                Ok((false, String::new()))
            } else {
                log::warn!("Error reading exit config for {}: {}", path, e);
                Err(e)
            }
        }
    }
}

// Gateways for the time period's art variant: `gateways/` for the default art, `<art>_gateways/`
// (for example `night_gateways/`) otherwise.
fn time_gateway_directory(time: u8) -> String {
    gateway_directory_for_art(crate::game_config::time_period_art(time))
}

/// The gateway folder a location uses for an art variant: `<art>_gateways/` when the location
/// has one, otherwise the default `gateways/`.
pub fn gateway_directory(building: &str, location: &str, art: &str) -> String {
    let directory = gateway_directory_for_art(art);
    if art != "default"
        && !crate::paths::game_path(format!(
            "locations/{}/{}/{}",
            building.to_lowercase(),
            location.to_lowercase(),
            directory
        ))
        .is_dir()
    {
        return gateway_directory_for_art("default");
    }
    directory
}

fn gateway_directory_for_art(art: &str) -> String {
    if art == "default" {
        "gateways".to_string()
    } else {
        format!("{}_gateways", art)
    }
}

fn gateways_config_path(building: &str, location: &str, directory: &str) -> String {
    crate::paths::game_path_string(format!(
        "locations/{}/{}/{}/gateways_config.json",
        building,
        location.to_lowercase(),
        directory,
    ))
}

pub fn get_gateways(building: &str, location: &str, art: &str) -> Option<Vec<GateWay>> {
    let directory = gateway_directory(building, location, art);
    let path = gateways_config_path(building, location, &directory);

    let gateway_dir = crate::paths::game_path(format!(
        "locations/{}/{}/{}",
        building,
        location.to_lowercase(),
        directory,
    ));
    if !gateway_dir.exists() {
        return None;
    }

    // A config that exists but does not parse is an authoring mistake: report it and use no
    // gateways, but never rewrite the file, which would replace hand-placed positions with
    // defaults.
    let mut config_is_authoritative = true;
    let mut existing_gateways = match std::fs::read_to_string(&path) {
        Ok(text) => match serde_json::from_str(&text) {
            Ok(gateways) => gateways,
            Err(error) => {
                log::error!("{} is not valid gateway JSON ({}); fix it by hand", path, error);
                config_is_authoritative = false;
                Vec::new()
            }
        },
        Err(_) => Vec::new(),
    };

    let gateways_changed = discover_gateway_assets(&mut existing_gateways, &gateway_dir);

    if existing_gateways.is_empty() {
        return None;
    }
    // Write back only when discovery added an asset to a config that parsed. Besides avoiding
    // needless filesystem churn, this preserves legacy field names until a config changes.
    if gateways_changed && config_is_authoritative {
        if let Some(dir) = std::path::Path::new(&path).parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        match serde_json::to_string_pretty(&existing_gateways) {
            Ok(json) => {
                if let Err(error) = std::fs::write(&path, json + "\n") {
                    log::warn!("could not update {}: {}", path, error);
                }
            }
            Err(error) => log::warn!("could not encode {}: {}", path, error),
        }
    }
    Some(existing_gateways)
}

// Image files in a gateway folder are gateways too: `hall.webp` leads to location `hall`, and
// `<building>/hall.webp` to `hall` in another building.
fn discover_gateway_assets(gateways: &mut Vec<GateWay>, gateway_path: &std::path::Path) -> bool {
    let mut changed = false;
    let mut entries: Vec<_> = std::fs::read_dir(gateway_path)
        .into_iter()
        .flatten()
        .flatten()
        .collect();
    entries.sort_by_key(|entry| entry.path());

    for entry in entries {
        let Ok(file_type) = entry.file_type() else {
            continue;
        };

        if file_type.is_file() {
            changed |= add_discovered_gateway(gateways, &entry.path(), None);
            continue;
        }

        if !file_type.is_dir() {
            continue;
        }

        let Some(destination_building) = entry.file_name().to_str().map(str::to_owned) else {
            continue;
        };
        let mut nested_entries: Vec<_> = std::fs::read_dir(entry.path())
            .into_iter()
            .flatten()
            .flatten()
            .collect();
        nested_entries.sort_by_key(|nested| nested.path());
        for nested in nested_entries {
            if nested.file_type().is_ok_and(|kind| kind.is_file()) {
                changed |= add_discovered_gateway(
                    gateways,
                    &nested.path(),
                    Some(destination_building.as_str()),
                );
            }
        }
    }

    changed
}

fn add_discovered_gateway(
    gateways: &mut Vec<GateWay>,
    asset_path: &std::path::Path,
    destination_building: Option<&str>,
) -> bool {
    if asset_path
        .extension()
        .and_then(|extension| extension.to_str())
        != Some("webp")
    {
        return false;
    }
    let Some(gateway_name) = asset_path.file_stem().and_then(|name| name.to_str()) else {
        return false;
    };
    // IDs identify interaction owners and disabled-gateway rules, so they must remain unique
    // within a source location even when two routes point into different buildings.
    if gateways
        .iter()
        .any(|gateway| gateway.gateway_id() == gateway_name)
    {
        return false;
    }

    gateways.push(GateWay {
        id: None,
        label: None,
        leading_to_location: gateway_name.to_string(),
        leading_to_building: destination_building.map(str::to_string),
        position: default_gateway_position(),
        visual: GatewayVisual::default(),
        exit_building: String::new(),
    });
    true
}

pub fn write_gateways(building: &str, location: &str, time: u8, gateways: &[GateWay]) {
    let path = gateways_config_path(building, location, &time_gateway_directory(time));
    log::info!("saving gateways to {}", path);
    write_gateways_config(&path, gateways);
}

fn write_gateways_config(path: &str, gateways: &[GateWay]) {
    if let Some(dir) = std::path::Path::new(path).parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let json = serde_json::to_string_pretty(&gateways).unwrap_or_default();
    let _ = std::fs::write(path, json + "\n");
}

// Replace `other_config`'s arrow gateways with the current ones, leaving its location-art
// gateways untouched (their assets are discovered per time-of-day directory and may differ).
fn merge_arrow_gateways(mut other_config: Vec<GateWay>, current: &[GateWay]) -> Vec<GateWay> {
    other_config.retain(|gateway| gateway.visual.is_location_art());
    other_config.extend(
        current
            .iter()
            .filter(|gateway| !gateway.visual.is_location_art())
            .cloned(),
    );
    other_config
}

// Mirror the current arrow gateways into the other time-of-day's authored config so shared
// navigation cues (stairs, doors without artwork) don't have to be placed twice.
pub fn sync_arrow_gateways_to_other_time(
    building: &str,
    location: &str,
    time: u8,
    gateways: &[GateWay],
) {
    // Every other art variant this game uses.
    let current = crate::game_config::time_period_art(time);
    let mut variants: Vec<&str> = (0..crate::game_config::time_period_count())
        .map(crate::game_config::time_period_art)
        .filter(|art| *art != current)
        .collect();
    variants.sort_unstable();
    variants.dedup();
    for art in variants {
        let path = gateways_config_path(building, location, &gateway_directory_for_art(art));
        let existing: Vec<GateWay> = match std::fs::read_to_string(&path) {
            Ok(json) => match serde_json::from_str(&json) {
                Ok(gateways) => gateways,
                Err(error) => {
                    log::error!("not syncing arrows into {}: {}", path, error);
                    continue;
                }
            },
            Err(_) => Vec::new(),
        };
        let merged = merge_arrow_gateways(existing, gateways);
        log::info!("syncing arrow gateways to {}", path);
        write_gateways_config(&path, &merged);
    }
}

#[allow(dead_code)] // Compatibility helper retained for game-specific gateway filtering.
pub fn exclude_gateways(gateways: &[GateWay], exclude: &str) -> Vec<GateWay> {
    gateways
        .iter()
        .filter(|g| g.gateway_id() != exclude)
        .cloned()
        .collect()
}

pub fn add_disabled_gateway(player: &mut Player, disabled_gateway: DisabledGateway) {
    player.disabled_gateways.push(disabled_gateway);
}

pub fn remove_disabled_gateway(player: &mut Player, building: &str, location: &str, gateway: &str) {
    player.disabled_gateways.retain(|dg| {
        !(dg.building == building && dg.location == location && dg.gateway == gateway)
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::quests::{Quest, QuestItem};

    fn dev_player(building: &str, location: &str) -> Player {
        let mut player = crate::player::default_player();
        player.building = building.to_string();
        player.location = location.to_string();
        player.dev_mode = true;
        player
    }

    #[test]
    fn dev_mode_exit_uses_the_authored_location_route() {
        let player = dev_player("cottage", "den");

        let location = get_location(&player);

        assert!(location.exit);
        assert_eq!(location.exit_location.as_deref(), Some("facade"));
        assert_eq!(location.exit_building.as_deref(), Some("cottage"));
    }

    #[test]
    fn dev_mode_facade_exit_uses_the_overworld_route() {
        let player = dev_player("cottage", "facade");
        let rules = &crate::game_config::get().world_rules;

        let location = get_location(&player);

        assert!(location.exit);
        assert_eq!(
            location.exit_location.as_deref(),
            Some(rules.facade_exit.exit_location.as_str())
        );
        assert_eq!(
            location.exit_building.as_deref(),
            Some(rules.facade_exit.exit_building.as_str())
        );
    }

    fn player_with_quest_activator(initiator: &str) -> Player {
        let mut player = crate::player::default_player();
        player.building = "ava_home".to_string();
        player.location = "living_room".to_string();
        player.time = 2;
        player.character_activations.clear();
        player.all_quests.quests.clear();
        player.all_quests.quests.insert(
            "main".to_string(),
            vec![Quest {
                quest_main_character: "main".to_string(),
                quest_item: vec![QuestItem {
                    building: player.building.clone(),
                    location: player.location.clone(),
                    time: player.time,
                    initiator: initiator.to_string(),
                    ..QuestItem::default()
                }],
                ..Quest::default()
            }],
        );
        player
    }

    #[test]
    fn character_quest_activator_gets_default_appearance_without_persisting() {
        let player = player_with_quest_activator("AvA");

        let activation = check_character_activation(&player).expect("Ava should be visible");

        assert_eq!(activation.character, "ava");
        assert_eq!(
            activation.displayed_characters,
            vec![("ava".to_string(), "default".to_string())]
        );
        assert!(player.character_activations.is_empty());
    }

    #[test]
    fn non_character_quest_activator_does_not_create_character() {
        let player = player_with_quest_activator("sleep");

        assert!(check_character_activation(&player).is_none());
    }

    #[test]
    fn matching_explicit_activation_preserves_appearance_details() {
        let mut player = player_with_quest_activator("ava");
        player.day_of_the_week = 2;
        player.character_activations.insert(
            (player.building.clone(), player.location.clone()),
            CharacterActivation {
                character: "ava".to_string(),
                displayed_characters: vec![("ava".to_string(), "pajamas".to_string())],
                time: player.time,
                days: Some(vec![2, 4]),
                position: None,
            },
        );

        let activation = check_character_activation(&player).expect("Ava should be visible");

        assert_eq!(
            activation.displayed_characters,
            vec![("ava".to_string(), "pajamas".to_string())]
        );
        assert_eq!(activation.days, Some(vec![2, 4]));
    }

    #[test]
    fn explicit_activation_days_are_enforced() {
        let mut player = player_with_quest_activator("ava");
        player.day_of_the_week = 3;
        player.all_quests.quests.clear();
        player.character_activations.insert(
            (player.building.clone(), player.location.clone()),
            CharacterActivation {
                character: "ava".to_string(),
                displayed_characters: vec![("ava".to_string(), "pajamas".to_string())],
                time: player.time,
                days: Some(vec![2, 4]),
                position: None,
            },
        );

        assert!(check_character_activation(&player).is_none());
    }

    #[test]
    fn different_explicit_character_is_kept_beside_quest_activator() {
        let mut player = player_with_quest_activator("ava");
        player.character_activations.insert(
            (player.building.clone(), player.location.clone()),
            CharacterActivation {
                character: "finn".to_string(),
                displayed_characters: vec![("finn".to_string(), "casual".to_string())],
                time: player.time,
                days: None,
                position: None,
            },
        );

        let activation = check_character_activation(&player).expect("the cast should be visible");

        assert_eq!(activation.character, "ava");
        assert_eq!(
            activation.displayed_characters,
            vec![
                ("finn".to_string(), "casual".to_string()),
                ("ava".to_string(), "default".to_string()),
            ]
        );
    }

    #[test]
    fn implicit_character_disappears_when_quest_step_is_completed() {
        let mut player = player_with_quest_activator("ava");
        player.all_quests.quests.get_mut("main").unwrap()[0].quest_item[0].completed = true;

        assert!(check_character_activation(&player).is_none());
    }

    #[test]
    fn multiple_scheduled_presences_are_independently_resolved() {
        let mut player = player_with_quest_activator("sleep");
        player.day_of_the_week = 2;
        for character in ["ava", "finn"] {
            let id = format!("living-room-{}", character);
            player.character_presences.insert(
                id.clone(),
                crate::player::CharacterPresence {
                    id,
                    character: character.to_string(),
                    displayed_characters: vec![(character.to_string(), "default".to_string())],
                    building: player.building.clone(),
                    location: player.location.clone(),
                    times: vec![player.time],
                    days: Some(vec![2]),
                    dialogue_id: None,
                    priority: 0,
                    condition: None,
                    position: None,
                },
            );
        }

        let active = active_character_activations(&player);
        assert_eq!(active.len(), 2);
        assert!(active.iter().any(|entry| entry.character == "ava"));
        assert!(active.iter().any(|entry| entry.character == "finn"));
    }

    #[test]
    fn independent_groups_never_share_a_stage_slot() {
        let mut player = player_with_quest_activator("sleep");
        player.day_of_the_week = 2;
        for character in ["ava", "finn"] {
            let id = format!("living-room-{}", character);
            player.character_presences.insert(
                id.clone(),
                crate::player::CharacterPresence {
                    id,
                    character: character.to_string(),
                    displayed_characters: vec![(character.to_string(), "default".to_string())],
                    building: player.building.clone(),
                    location: player.location.clone(),
                    times: vec![player.time],
                    days: Some(vec![2]),
                    dialogue_id: None,
                    priority: 0,
                    condition: None,
                    position: None,
                },
            );
        }

        let location = get_location(&player);
        let characters = location.characters.expect("both groups should be placed");
        assert_eq!(characters.len(), 2);
        assert_ne!(
            (characters[0].position.x, characters[0].position.y),
            (characters[1].position.x, characters[1].position.y)
        );
    }

    #[test]
    fn quest_cast_stands_beside_the_initiator_as_one_group() {
        let mut player = player_with_quest_activator("ava");
        player.all_quests.step_staging.insert(
            ("main".to_string(), 0, 0),
            crate::quests::QuestStepStaging {
                cast: vec!["ava".to_string(), "finn".to_string()],
                position: None,
            },
        );

        let active = active_character_activations(&player);
        assert_eq!(active.len(), 1);
        assert_eq!(active[0].character, "ava");
        assert_eq!(
            active[0].displayed_characters,
            vec![
                ("ava".to_string(), "default".to_string()),
                ("finn".to_string(), "default".to_string()),
            ]
        );
    }

    #[test]
    fn quest_cast_suppresses_an_ambient_activation_for_the_same_character() {
        let mut player = player_with_quest_activator("ava");
        player.all_quests.step_staging.insert(
            ("main".to_string(), 0, 0),
            crate::quests::QuestStepStaging {
                cast: vec!["ava".to_string(), "finn".to_string()],
                position: None,
            },
        );
        player.character_presences.insert(
            "ambient-finn".to_string(),
            crate::player::CharacterPresence {
                id: "ambient-finn".to_string(),
                character: "finn".to_string(),
                displayed_characters: vec![("finn".to_string(), "casual".to_string())],
                building: player.building.clone(),
                location: player.location.clone(),
                times: vec![player.time],
                days: None,
                dialogue_id: None,
                // Quest ownership must win even over an unusually high ambient priority.
                priority: i32::MAX,
                condition: None,
                position: Some("right".to_string()),
            },
        );

        let active = active_character_activations(&player);
        assert_eq!(active.len(), 1);
        assert_eq!(active[0].character, "ava");
        assert_eq!(
            active[0].displayed_characters,
            vec![
                ("ava".to_string(), "default".to_string()),
                ("finn".to_string(), "default".to_string()),
            ]
        );
    }

    #[test]
    fn quest_step_position_selects_its_stage_slot() {
        let mut player = player_with_quest_activator("ava");
        player.all_quests.step_staging.insert(
            ("main".to_string(), 0, 0),
            crate::quests::QuestStepStaging {
                cast: Vec::new(),
                position: Some("right".to_string()),
            },
        );

        let location = get_location(&player);
        let characters = location.characters.expect("ava should be placed");
        let expected = crate::stage_positions::get("right").expect("right slot must exist");
        assert_eq!(characters[0].position.x, expected.x);
        assert_eq!(characters[0].position.y, expected.y);
    }

    #[test]
    fn legacy_gateway_defaults_to_the_current_building() {
        let gateway: GateWay = serde_json::from_str(
            r#"{
                "leading_to_location":"hall",
                "position":{"x":1.0,"y":2.0,"width":3.0,"height":4.0},
                "exit_building":"map"
            }"#,
        )
        .unwrap();

        assert_eq!(gateway.gateway_id(), "hall");
        assert_eq!(gateway.destination_building("school"), "school");
        assert!(!gateway.leads_to_another_building("school"));
        assert!(gateway.visual.is_location_art());
    }

    #[test]
    fn arrow_gateway_visual_round_trips_through_json() {
        let gateway: GateWay = serde_json::from_str(
            r#"{
                "id":"stairs_up",
                "leading_to_location":"second_floor",
                "position":{"x":1.0,"y":2.0,"width":120.0,"height":120.0},
                "visual":{"type":"arrow","rotation_degrees":90.0}
            }"#,
        )
        .unwrap();

        assert_eq!(gateway.visual.arrow_rotation_degrees(), Some(90.0));
        let serialized = serde_json::to_value(&gateway).unwrap();
        assert_eq!(serialized["visual"]["type"], "arrow");
        assert_eq!(serialized["visual"]["rotation_degrees"], 90.0);
    }

    #[test]
    fn arrow_sync_replaces_other_arrows_but_keeps_that_configs_art_gateways() {
        let other_art = GateWay {
            id: Some("hall".to_string()),
            leading_to_location: "hall".to_string(),
            ..GateWay::default()
        };
        let stale_arrow = GateWay {
            id: Some("arrow_gateway_1".to_string()),
            leading_to_location: "old_destination".to_string(),
            visual: GatewayVisual::Arrow {
                rotation_degrees: 0.0,
            },
            ..GateWay::default()
        };
        let current_arrow = GateWay {
            id: Some("arrow_gateway_2".to_string()),
            leading_to_location: "second_floor".to_string(),
            visual: GatewayVisual::Arrow {
                rotation_degrees: 90.0,
            },
            ..GateWay::default()
        };
        // Art gateways from the current time must not leak into the other config: their
        // assets are discovered per time-of-day directory and may not exist there.
        let current_art = GateWay {
            id: Some("day_only_door".to_string()),
            ..GateWay::default()
        };

        let merged = merge_arrow_gateways(
            vec![other_art, stale_arrow],
            &[current_art, current_arrow],
        );

        assert_eq!(merged.len(), 2);
        assert_eq!(merged[0].gateway_id(), "hall");
        assert!(merged[0].visual.is_location_art());
        assert_eq!(merged[1].gateway_id(), "arrow_gateway_2");
        assert_eq!(merged[1].visual.arrow_rotation_degrees(), Some(90.0));
    }

    #[test]
    fn gateway_display_label_prefers_explicit_label_and_humanizes_slug_fallback() {
        let explicit = GateWay {
            label: Some("Guest Bedroom".to_string()),
            leading_to_location: "guest_room".to_string(),
            ..GateWay::default()
        };
        assert_eq!(explicit.display_label(true), "Guest Bedroom");
        assert_eq!(explicit.display_label(false), "Guest Bedroom");

        let fallback = GateWay {
            leading_to_location: "guest_room".to_string(),
            ..GateWay::default()
        };
        assert_eq!(fallback.display_label(true), "Guest Room");
        assert_eq!(fallback.display_label(false), "guest_room");
    }

    #[test]
    fn explicit_gateway_destination_can_change_buildings() {
        let gateway: GateWay = serde_json::from_str(
            r#"{
                "id":"ardulin_portal",
                "leading_to_building":"ardulin",
                "leading_to_location":"courtyard",
                "position":{"x":1.0,"y":2.0,"width":3.0,"height":4.0}
            }"#,
        )
        .unwrap();

        assert_eq!(gateway.gateway_id(), "ardulin_portal");
        assert_eq!(gateway.destination_building("ava_home"), "ardulin");
        assert!(gateway.leads_to_another_building("ava_home"));
    }

    #[test]
    fn nested_gateway_asset_discovers_its_destination_building() {
        let unique = format!(
            "game-gateway-test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        );
        let root = std::env::temp_dir().join(unique);
        let nested = root.join("ardulin");
        std::fs::create_dir_all(&nested).unwrap();
        std::fs::write(nested.join("courtyard.webp"), []).unwrap();

        let mut gateways = Vec::new();
        assert!(discover_gateway_assets(&mut gateways, &root));
        assert_eq!(gateways.len(), 1);
        assert_eq!(gateways[0].gateway_id(), "courtyard");
        assert_eq!(gateways[0].destination_building("ava_home"), "ardulin");

        std::fs::remove_dir_all(root).unwrap();
    }
}
