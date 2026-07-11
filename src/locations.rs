use serde::{Serialize, Deserialize};
use std::fs;
use std::path::Path;


use crate::world::{Character, Position};
use crate::player::{Player, CharacterActivation};


pub const DEFAULT_POSITION: Position = Position {
    x: 1000.0, 
    y: 300.0, 
    width: 200.0, 
    height: 300.0 
};

#[derive(Clone)] // Add this derive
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

impl Default for Location {
    fn default() -> Self {
        Location {
            name: String::new(),
            characters: None,
            exit_location: None,
            exit_building: None,
            exit: false,
            gateways: None,
        }
    }
}

impl Default for GateWay {
    fn default() -> Self {
        GateWay {
            leading_to_location: String::new(),
            position: DEFAULT_POSITION,
            exit_building: String::new(),
        }
    }
}


#[derive(Clone, Serialize, Deserialize, Debug)] 
pub struct GateWay {
    pub leading_to_location: String,
    pub position: Position,
    pub exit_building: String,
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
            message: "Not allowed".to_string(),
            unlockable_by_item: None,
        }
    }
}


pub fn get_location(player: &Player) -> Location {

    let gateways = get_gateways(&player.building, &player.location, &player.time);
    let gateways_cloned = gateways.clone();

    if player.dev_mode && player.location != "city" {
        let characters = get_dev_mode_characters(&player, true, gateways);
        println!("getting dev mode characters");
        return Location { name: player.location.clone(), characters: Some(characters), exit_location: Some("facade".to_string()), exit_building: None, exit: true, gateways: gateways_cloned };
    }

    let mut exit = false;
    let mut exit_location = None;
    let mut exit_building = Some(player.building.clone());

    if &player.location == "facade" {
        exit_building = Some("world".to_string());
        exit_location = Some("city".to_string());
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


    let character_activated = check_character_activation(player);
    let mut characters = Vec::new();
    characters = if character_activated.is_some() { 
        let char = character_activated.unwrap();
        characters.push(Character { 
            character_activation: char.clone(), 
            position: get_character_position(&player.building, &player.location, "default")
        });
        characters
    } else {
        characters
    };

    
    Location { name: player.location.clone(), characters: if characters.is_empty() { None } else { Some(characters) }, exit_location, exit_building, exit, gateways }

}

pub fn get_dev_mode_characters(player: &Player, exit: bool, gateways: Option<Vec<GateWay>>) -> Vec<Character> {

    let mut characters = Vec::new();

    if player.dev_mode {
        let dir_path = format!("resources/locations/{}/{}", player.building, player.location);
        

        characters.push(Character {
            character_activation: CharacterActivation {
                character: "mina".to_string(),
                displayed_characters: vec![("mina".to_string(), "default".to_string())],
                time: player.time,
                days: None,
            },
            position: get_character_position(
                &player.building,
                &player.location,
                "default"
            )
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
    if building == "world" {
        ("city".to_string(), None)
    } else if building == "school" {
        if *time <= 2 {
            ("facade".to_string(), None)
        } else {
            ("facade".to_string(), Some("School is closed at night".to_string()))
        }
    } else {
        ("facade".to_string(), None)
    }
}






pub fn check_character_activation(player: &Player) -> Option<CharacterActivation> {
    if let Some(activation) = player.character_activations.get(&(player.building.clone(), player.location.clone())) {
        if activation.time == player.time {
            return Some(activation.clone());
        }
    }
    None
}

// pub fn add_character_activation(player: &mut Player, character: &str, bulding: &str, location: &str, time: u8) {
//     player.character_activations.insert((bulding.to_string(), location.to_string()), CharacterActivation { character: character.to_string(), time });
// }

// ... existing code ...
pub fn remove_character_activation(player: &mut Player, character: &str, bulding: &str, location: &str) {
    let key = (bulding.to_string(), location.to_string());
    if let Some(activation) = player.character_activations.get(&key) {
        if activation.character == character {
            player.character_activations.remove(&key);
        }
    }
}




pub fn get_character_position(building: &str, location: &str, name: &str) -> Position {
    let path = format!("resources/locations/{}/{}/{}_config.json", building, location.to_lowercase(), name.to_lowercase());

    // Try to read the config file
    match std::fs::read_to_string(&path) {
        Ok(content) => {
            // Parse the JSON content
            match serde_json::from_str(&content) {
                Ok(pos) => {
                    println!("Parsed JSON for {}", path);
                    pos
                }, 
                Err(_) => {
                    println!("Error parsing JSON for {}", path);
                    DEFAULT_POSITION
                }
            }
        },
        Err(_) => {

            if let Some(dir) = std::path::Path::new(&path).parent() {
                let _ = std::fs::create_dir_all(dir);
            }
            // Create config file with default position
            let json = serde_json::to_string_pretty(&DEFAULT_POSITION)
                .unwrap_or_default();
            let _ = std::fs::write(&path, json);

            DEFAULT_POSITION
        }
    }
}

pub fn write_character_position(building: &str, location: &str, name: &str, position: &Position) {
    let path = format!("resources/locations/{}/{}/{}_config.json", building, location.to_lowercase(), name.to_lowercase());
    println!("Saving location to {}", path);
    if let Some(dir) = std::path::Path::new(&path).parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    // Create config file with default position
    let json = serde_json::to_string_pretty(&position)
        .unwrap_or_default();
    let _ = std::fs::write(&path, json);
}

pub fn get_exit(location: &str, building: &str) -> Result<(bool, String), std::io::Error> {
    let path = format!("resources/locations/{}/{}_location_exits.json", building, building);
    match std::fs::read_to_string(&path) {
        Ok(content) => {
            let config: Result<ExitConfig, _> = serde_json::from_str(&content);
            match config {
                Ok(exit_config) => {
                    // Look for the current location in the hashmap
                    if let Some(exits) = exit_config.locations.get(location) {
                        if let Some(first_exit) = exits.first() {
                            println!("Found exit for {}: {}", path, first_exit);
                            Ok((true, first_exit.clone()))
                        } else {
                            println!("No exits found for {} in config", path);
                            Ok((false, String::new()))
                        }
                    } else {
                        println!("No exit config found for {} in config", path);
                        Ok((false, String::new()))
                    }
                },
                Err(e) => {
                    println!("Error parsing exit config for {}: {}", path, e);
                    Ok((false, String::new()))
                }
            }
        }
        Err(e) => {
            if e.kind() == std::io::ErrorKind::NotFound {
                println!("Exit config file not found for {}: {}", path, e);
                Ok((false, String::new()))
            } else {
                println!("Error reading exit config for {}: {}", path, e);
                Err(e)
            }
        }
    }
}

pub fn get_gateways(building: &str, location: &str, time: &u8) -> Option<Vec<GateWay>> {
    let path = if *time < 3 { format!("resources/locations/{}/{}/gateways/gateways_config.json", building, location.to_lowercase()) } else { format!("resources/locations/{}/{}/night_gateways/gateways_config.json", building, location.to_lowercase()) };
    
    // Try to read existing config file first
    let mut existing_gateways = if let Ok(gateways) = std::fs::read_to_string(&path) {
        serde_json::from_str(&gateways).unwrap_or_default()
    } else {
        Vec::new()
    };

    // Get all .webp files from directory
    let gateway_dir = if *time < 3 { format!("resources/locations/{}/{}/gateways", building, location.to_lowercase()) } else { format!("resources/locations/{}/{}/night_gateways", building, location.to_lowercase()) };
    let gateway_path = std::path::Path::new(&gateway_dir);
    if !gateway_path.exists() {
        return None;
    }

    let exit_building = if location == "school_entrance" { "map" } else { &building.to_string() };

    if let Ok(entries) = std::fs::read_dir(gateway_path) {
        for entry in entries.flatten() {
            if let Ok(file_type) = entry.file_type() {
                if file_type.is_file() {
                    if let Some(extension) = entry.path().extension() {
                        if extension == "webp" {
                            if let Some(filename) = entry.path().file_stem() {
                                if let Some(leading_to) = filename.to_str() {
                                    // Check if this gateway already exists in config
                                    if !existing_gateways.iter().any(|g: &GateWay| g.leading_to_location == leading_to) {
                                        existing_gateways.push(GateWay {
                                            leading_to_location: leading_to.to_string(),
                                            exit_building: exit_building.to_string(),
                                            position: DEFAULT_POSITION
                                        });
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    if existing_gateways.is_empty() {
        println!("existing_gateways is empty");
        None
    } else {
        println!("existing_gateways is not empty");
        // Save updated config
        if let Some(dir) = std::path::Path::new(&path).parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let json = serde_json::to_string_pretty(&existing_gateways).unwrap_or_default();
        let _ = std::fs::write(&path, json);
        
        Some(existing_gateways)
    }
}


pub fn write_gateways(building: &str, location: &str, gateways: &Vec<GateWay>) {
    let path = format!("resources/locations/{}/{}/gateways/gateways_config.json", building, location.to_lowercase());
    println!("Saving location to {}", path);
    if let Some(dir) = std::path::Path::new(&path).parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    // Create config file with default position
    let json = serde_json::to_string_pretty(&gateways)
        .unwrap_or_default();
    let _ = std::fs::write(&path, json);
}


pub fn exclude_gateways(gateways: &Vec<GateWay>, exclude: &str) -> Vec<GateWay> {
    gateways.iter()
        .filter(|g| g.leading_to_location != exclude)
        .cloned()
        .collect()
}






pub fn add_disabled_gateway(player: &mut Player, disabled_gateway: DisabledGateway) {
    player.disabled_gateways.push(disabled_gateway);
}

pub fn remove_disabled_gateway(player: &mut Player, building: &str, location: &str, gateway: &str) {
    player.disabled_gateways.retain(|dg| {
        !(dg.building == building && 
          dg.location == location && 
          dg.gateway == gateway)
    });
}


pub fn initialize_disabled_gateways(player: &mut Player) {
    player.disabled_gateways = Vec::new();
    add_disabled_gateway(player, DisabledGateway {
        building: "police".to_string(),
        location: "cell_block".to_string(),
        time: None,
        gateway: "prison".to_string(),
        any_time_disabled: true,
        message: "The prison is under lockdown".to_string(),
        unlockable_by_item: None,
    });

    add_disabled_gateway(player, DisabledGateway {
        building: "trucy_home".to_string(),
        location: "upstairs_hallway".to_string(),
        time: None,
        gateway: "mirror_magic".to_string(),
        any_time_disabled: true,
        message: "This isn't an ordinary mirror".to_string(),
        unlockable_by_item: None,
    });
    add_disabled_gateway(player, DisabledGateway {
        building: "trucy_home".to_string(),
        location: "upstairs_hallway".to_string(),
        time: None,
        gateway: "home_cinema".to_string(),
        any_time_disabled: true,
        message: "Aunt Trucy has a home cinema. We should watch a movie together sometime".to_string(),
        unlockable_by_item: None,
    });
    add_disabled_gateway(player, DisabledGateway {
        building: "rose_home".to_string(),
        location: "basement".to_string(),
        time: None,
        gateway: "bdsm_chest".to_string(),
        any_time_disabled: true,
        message: "It's locked".to_string(),
        unlockable_by_item: Some(("rose_bdsm_chest_key".to_string(), 1)),
    });
    add_disabled_gateway(player, DisabledGateway {
        building: "mall".to_string(),
        location: "facade".to_string(),
        time: None,
        gateway: "parking_lot".to_string(),
        any_time_disabled: true,
        message: "I don't have a car yet".to_string(),
        unlockable_by_item: None,
    });
    add_disabled_gateway(player, DisabledGateway {
        building: "mall".to_string(),
        location: "main_floor".to_string(),
        time: None,
        gateway: "secret_ardulin_shop".to_string(),
        any_time_disabled: true,
        message: "Who are you, boy without the password?".to_string(),
        unlockable_by_item: None,
    });
    add_disabled_gateway(player, DisabledGateway {
        building: "mall".to_string(),
        location: "second_floor".to_string(),
        time: None,
        gateway: "computer_store".to_string(),
        any_time_disabled: true,
        message: "Wish I could afford a new computer...".to_string(),
        unlockable_by_item: None,
    });
    add_disabled_gateway(player, DisabledGateway {
        building: "rose_home".to_string(),
        location: "amy_bedroom".to_string(),
        time: None,
        gateway: "papers".to_string(),
        any_time_disabled: true,
        message: "It's some kind of essay...".to_string(),
        unlockable_by_item: None,
    });
    add_disabled_gateway(player, DisabledGateway {
        building: "rose_home".to_string(),
        location: "hallway".to_string(),
        time: None,
        gateway: "rose_bedroom".to_string(),
        any_time_disabled: true,
        message: "Mom's door is locked...".to_string(),
        unlockable_by_item: None,
    });
    add_disabled_gateway(player, DisabledGateway {
        building: "rose_home".to_string(),
        location: "sara_bedroom".to_string(),
        time: None,
        gateway: "wardrobe".to_string(),
        any_time_disabled: true,
        message: "Sara locked it...".to_string(),
        unlockable_by_item: None,
    });
    add_disabled_gateway(player, DisabledGateway {
        building: "rose_home".to_string(),
        location: "stella_bedroom".to_string(),
        time: None,
        gateway: "diary".to_string(),
        any_time_disabled: true,
        message: "Is this her diary?".to_string(),
        unlockable_by_item: None,
    });
    add_disabled_gateway(player, DisabledGateway {
        building: "rose_home".to_string(),
        location: "bedroom_hallway".to_string(),
        time: Some(3),
        gateway: "amy_bedroom".to_string(),
        any_time_disabled: false,
        message: "Amy's room is locked".to_string(),
        unlockable_by_item: None,
    });

    add_disabled_gateway(player, DisabledGateway {
        building: "rose_home".to_string(),
        location: "hallway".to_string(),
        time: Some(3),
        gateway: "stella_bedroom".to_string(),
        any_time_disabled: false,
        message: "Stella's room is locked".to_string(),
        unlockable_by_item: None,
    });

    add_disabled_gateway(player, DisabledGateway {
        building: "rose_home".to_string(),
        location: "hallway".to_string(),
        time: None,
        gateway: "rose_bedroom".to_string(),
        any_time_disabled: true,
        message: "Mom would be mad if I went in her room".to_string(),
        unlockable_by_item: None,
    });

    add_disabled_gateway(player, DisabledGateway {
        building: "mina_home".to_string(),
        location: "kitchen".to_string(),
        time: None,
        gateway: "basement".to_string(),
        any_time_disabled: true,
        message: "It's locked".to_string(),
        unlockable_by_item: Some(("mina_basement_key".to_string(), 1)),
    });

    add_disabled_gateway(player, DisabledGateway {
        building: "mina_home".to_string(),
        location: "basement".to_string(),
        time: None,
        gateway: "chest".to_string(),
        any_time_disabled: true,
        message: "It's locked".to_string(),
        unlockable_by_item: Some(("mina_chest_key".to_string(), 1)),
    });


    add_disabled_gateway(player, DisabledGateway {
        building: "susie_home".to_string(),
        location: "basement".to_string(),
        time: None,
        gateway: "catacombs".to_string(),
        any_time_disabled: true,
        message: "This gate is locked".to_string(),
        unlockable_by_item: Some(("susie_catacombs_key".to_string(), 1)),
    });

    

    // let city_gateways = get_gateways("world", "city", &0).unwrap();
    // for gw in city_gateways {
    //     if gw.leading_to_location != "mina_home" && gw.leading_to_location != "school" && gw.leading_to_location != "hospital" && gw.leading_to_location != "susie_home" {
    //         if gw.leading_to_location == "rose_home" {
    //             add_disabled_gateway(player, DisabledGateway {
    //                 building: "world".to_string(),
    //                 location: "city".to_string(),
    //                 time: None, 
    //                 gateway: gw.leading_to_location.clone(),
    //                 any_time_disabled: true,
    //                 message: "Mom is still in New York".to_string(),
    //                 unlockable_by_item: None,
    //             });
    //         } else if gw.leading_to_location == "lin_home" {
    //             add_disabled_gateway(player, DisabledGateway {
    //                 building: "world".to_string(),
    //                 location: "city".to_string(),
    //                 time: None, 
    //                 gateway: gw.leading_to_location.clone(),
    //                 any_time_disabled: true,
    //                 message: "Lin's dad is really scary".to_string(),
    //                 unlockable_by_item: None,
    //             });    
    //         } else if gw.leading_to_location == "lin_home" {
    //             add_disabled_gateway(player, DisabledGateway {
    //                 building: "world".to_string(),
    //                 location: "city".to_string(),
    //                 time: None, 
    //                 gateway: gw.leading_to_location.clone(),
    //                 any_time_disabled: true,
    //                 message: "Lin's dad is really scary".to_string(),
    //                 unlockable_by_item: None,
    //             });    
    //         } else if gw.leading_to_location == "factory" {
    //             add_disabled_gateway(player, DisabledGateway {
    //                 building: "world".to_string(),
    //                 location: "city".to_string(),
    //                 time: None, 
    //                 gateway: gw.leading_to_location.clone(),
    //                 any_time_disabled: true,
    //                 message: "The factory is way too far".to_string(),
    //                 unlockable_by_item: None,
    //             });    
    //         } else if gw.leading_to_location == "warehouse" {
    //             add_disabled_gateway(player, DisabledGateway {
    //                 building: "world".to_string(),
    //                 location: "city".to_string(),
    //                 time: None, 
    //                 gateway: gw.leading_to_location.clone(),
    //                 any_time_disabled: true,
    //                 message: "I wonder what they're storing in there".to_string(),
    //                 unlockable_by_item: None,
    //             });    
    //         } else if gw.leading_to_location == "forest_lodge" {
    //             add_disabled_gateway(player, DisabledGateway {
    //                 building: "world".to_string(),
    //                 location: "city".to_string(),
    //                 time: None, 
    //                 gateway: gw.leading_to_location.clone(),
    //                 any_time_disabled: true,
    //                 message: "Wonder who lives in there".to_string(),
    //                 unlockable_by_item: None,
    //             });    
    //         } else if gw.leading_to_location == "winter_town" {
    //             add_disabled_gateway(player, DisabledGateway {
    //                 building: "world".to_string(),
    //                 location: "city".to_string(),
    //                 time: None, 
    //                 gateway: gw.leading_to_location.clone(),
    //                 any_time_disabled: true,
    //                 message: "What's happening in the mountains?".to_string(),
    //                 unlockable_by_item: None,
    //             });    
    //         } else if gw.leading_to_location == "ardulin" {
    //             add_disabled_gateway(player, DisabledGateway {
    //                 building: "world".to_string(),
    //                 location: "city".to_string(),
    //                 time: None, 
    //                 gateway: gw.leading_to_location.clone(),
    //                 any_time_disabled: true,
    //                 message: "There is something off about those peaks".to_string(),
    //                 unlockable_by_item: None,
    //             });    
    //         } else if gw.leading_to_location == "gate_of_ardulin" {
    //             add_disabled_gateway(player, DisabledGateway {
    //                 building: "world".to_string(),
    //                 location: "city".to_string(),
    //                 time: None, 
    //                 gateway: gw.leading_to_location.clone(),
    //                 any_time_disabled: true,
    //                 message: "Looks like some kind of train station at the base of the mountain".to_string(),
    //                 unlockable_by_item: None,
    //             });    
    //         } else if gw.leading_to_location == "castle" {
    //             add_disabled_gateway(player, DisabledGateway {
    //                 building: "world".to_string(),
    //                 location: "city".to_string(),
    //                 time: None, 
    //                 gateway: gw.leading_to_location.clone(),
    //                 any_time_disabled: true,
    //                 message: "Why is there a castle in this remote place?".to_string(),
    //                 unlockable_by_item: None,
    //             });    
    //         } else if gw.leading_to_location == "island_shed" {
    //             add_disabled_gateway(player, DisabledGateway {
    //                 building: "world".to_string(),
    //                 location: "city".to_string(),
    //                 time: None, 
    //                 gateway: gw.leading_to_location.clone(),
    //                 any_time_disabled: true,
    //                 message: "If I had a boat, i could check it out".to_string(),
    //                 unlockable_by_item: None,
    //             });    
    //         } else if gw.leading_to_location == "beach_bar" {
    //             add_disabled_gateway(player, DisabledGateway {
    //                 building: "world".to_string(),
    //                 location: "city".to_string(),
    //                 time: None, 
    //                 gateway: gw.leading_to_location.clone(),
    //                 any_time_disabled: true,
    //                 message: "Mom wouldn't like me going to a bar".to_string(),
    //                 unlockable_by_item: None,
    //             });    
    //         } else if gw.leading_to_location == "lisa_home" {
    //             add_disabled_gateway(player, DisabledGateway {
    //                 building: "world".to_string(),
    //                 location: "city".to_string(),
    //                 time: None, 
    //                 gateway: gw.leading_to_location.clone(),
    //                 any_time_disabled: true,
    //                 message: "Lisa lives here. Not chancing it".to_string(),
    //                 unlockable_by_item: None,
    //             });    
    //         } else if gw.leading_to_location == "isabel_home" {
    //             add_disabled_gateway(player, DisabledGateway {
    //                 building: "world".to_string(),
    //                 location: "city".to_string(),
    //                 time: None, 
    //                 gateway: gw.leading_to_location.clone(),
    //                 any_time_disabled: true,
    //                 message: "I believe Isabel lives here".to_string(),
    //                 unlockable_by_item: None,
    //             });    
    //         } else if gw.leading_to_location == "restaurant" {
    //             add_disabled_gateway(player, DisabledGateway {
    //                 building: "world".to_string(),
    //                 location: "city".to_string(),
    //                 time: None, 
    //                 gateway: gw.leading_to_location.clone(),
    //                 any_time_disabled: true,
    //                 message: "A nice place for a date".to_string(),
    //                 unlockable_by_item: None,
    //             });    
    //         } else if gw.leading_to_location == "hostel" {
    //             add_disabled_gateway(player, DisabledGateway {
    //                 building: "world".to_string(),
    //                 location: "city".to_string(),
    //                 time: None, 
    //                 gateway: gw.leading_to_location.clone(),
    //                 any_time_disabled: true,
    //                 message: "I wonder who runs this place".to_string(),
    //                 unlockable_by_item: None,
    //             });    
    //         } else if gw.leading_to_location == "highend_apartments" {
    //             add_disabled_gateway(player, DisabledGateway {
    //                 building: "world".to_string(),
    //                 location: "city".to_string(),
    //                 time: None, 
    //                 gateway: gw.leading_to_location.clone(),
    //                 any_time_disabled: true,
    //                 message: "Wish I could afford this place".to_string(),
    //                 unlockable_by_item: None,
    //             });    
    //         } else if gw.leading_to_location == "brown_apartments" {
    //             add_disabled_gateway(player, DisabledGateway {
    //                 building: "world".to_string(),
    //                 location: "city".to_string(),
    //                 time: None, 
    //                 gateway: gw.leading_to_location.clone(),
    //                 any_time_disabled: true,
    //                 message: "This looks like some soviet building".to_string(),
    //                 unlockable_by_item: None,
    //             });    
    //         } else if gw.leading_to_location == "light_brown_apartments2" {
    //             add_disabled_gateway(player, DisabledGateway {
    //                 building: "world".to_string(),
    //                 location: "city".to_string(),
    //                 time: None, 
    //                 gateway: gw.leading_to_location.clone(),
    //                 any_time_disabled: true,
    //                 message: "What an ugly building".to_string(),
    //                 unlockable_by_item: None,
    //             });    
    //         } else if gw.leading_to_location == "blue_apartments" {
    //             add_disabled_gateway(player, DisabledGateway {
    //                 building: "world".to_string(),
    //                 location: "city".to_string(),
    //                 time: None, 
    //                 gateway: gw.leading_to_location.clone(),
    //                 any_time_disabled: true,
    //                 message: "I believe some of my classmates live here".to_string(),
    //                 unlockable_by_item: None,
    //             });    
    //         } else if gw.leading_to_location == "red_apartments" {
    //             add_disabled_gateway(player, DisabledGateway {
    //                 building: "world".to_string(),
    //                 location: "city".to_string(),
    //                 time: None, 
    //                 gateway: gw.leading_to_location.clone(),
    //                 any_time_disabled: true,
    //                 message: "I think this will get demolished soon".to_string(),
    //                 unlockable_by_item: None,
    //             });    
    //         } else if gw.leading_to_location == "stadium" {
    //             add_disabled_gateway(player, DisabledGateway {
    //                 building: "world".to_string(),
    //                 location: "city".to_string(),
    //                 time: None, 
    //                 gateway: gw.leading_to_location.clone(),
    //                 any_time_disabled: true,
    //                 message: "Does Xes city even have a sports team?".to_string(),
    //                 unlockable_by_item: None,
    //             });    
    //         } else if gw.leading_to_location == "bakery" {
    //             add_disabled_gateway(player, DisabledGateway {
    //                 building: "world".to_string(),
    //                 location: "city".to_string(),
    //                 time: None, 
    //                 gateway: gw.leading_to_location.clone(),
    //                 any_time_disabled: true,
    //                 message: "I should get Mina some cakes sometime".to_string(),
    //                 unlockable_by_item: None,
    //             });    
    //         } else if gw.leading_to_location == "office" {
    //             add_disabled_gateway(player, DisabledGateway {
    //                 building: "world".to_string(),
    //                 location: "city".to_string(),
    //                 time: None, 
    //                 gateway: gw.leading_to_location.clone(),
    //                 any_time_disabled: true,
    //                 message: "Mina works here but I don't think I can go in".to_string(),
    //                 unlockable_by_item: None,
    //             });    
    //         } else if gw.leading_to_location == "nightbar" {
    //             add_disabled_gateway(player, DisabledGateway {
    //                 building: "world".to_string(),
    //                 location: "city".to_string(),
    //                 time: None, 
    //                 gateway: gw.leading_to_location.clone(),
    //                 any_time_disabled: true,
    //                 message: "I don't think they would let me in".to_string(),
    //                 unlockable_by_item: None,
    //             });    
    //         } else if gw.leading_to_location == "french_fries" {
    //             add_disabled_gateway(player, DisabledGateway {
    //                 building: "world".to_string(),
    //                 location: "city".to_string(),
    //                 time: None, 
    //                 gateway: gw.leading_to_location.clone(),
    //                 any_time_disabled: true,
    //                 message: "This seems unhealthy".to_string(),
    //                 unlockable_by_item: None,
    //             });    
    //         } else if gw.leading_to_location == "convenience_store" {
    //             add_disabled_gateway(player, DisabledGateway {
    //                 building: "world".to_string(),
    //                 location: "city".to_string(),
    //                 time: None, 
    //                 gateway: gw.leading_to_location.clone(),
    //                 any_time_disabled: true,
    //                 message: "It's still closed".to_string(),
    //                 unlockable_by_item: None,
    //             });    
    //         } else if gw.leading_to_location == "green_apartments" {
    //             add_disabled_gateway(player, DisabledGateway {
    //                 building: "world".to_string(),
    //                 location: "city".to_string(),
    //                 time: None, 
    //                 gateway: gw.leading_to_location.clone(),
    //                 any_time_disabled: true,
    //                 message: "Doesn't someone I know live here?".to_string(),
    //                 unlockable_by_item: None,
    //             });    
    //         } else if gw.leading_to_location == "light_brown_apartments" {
    //             add_disabled_gateway(player, DisabledGateway {
    //                 building: "world".to_string(),
    //                 location: "city".to_string(),
    //                 time: None, 
    //                 gateway: gw.leading_to_location.clone(),
    //                 any_time_disabled: true,
    //                 message: "This building seems unstable".to_string(),
    //                 unlockable_by_item: None,
    //             });    
    //         } else if gw.leading_to_location == "mall" {
    //             add_disabled_gateway(player, DisabledGateway {
    //                 building: "world".to_string(),
    //                 location: "city".to_string(),
    //                 time: None, 
    //                 gateway: gw.leading_to_location.clone(),
    //                 any_time_disabled: true,
    //                 message: "Wish I had some money".to_string(),
    //                 unlockable_by_item: None,
    //             });    
    //         } else if gw.leading_to_location == "police" {
    //             add_disabled_gateway(player, DisabledGateway {
    //                 building: "world".to_string(),
    //                 location: "city".to_string(),
    //                 time: None, 
    //                 gateway: gw.leading_to_location.clone(),
    //                 any_time_disabled: true,
    //                 message: "I don't have any business here".to_string(),
    //                 unlockable_by_item: None,
    //             });    
    //         } else if gw.leading_to_location == "hotel" {
    //             add_disabled_gateway(player, DisabledGateway {
    //                 building: "world".to_string(),
    //                 location: "city".to_string(),
    //                 time: None, 
    //                 gateway: gw.leading_to_location.clone(),
    //                 any_time_disabled: true,
    //                 message: "Not a lot of tourists here".to_string(),
    //                 unlockable_by_item: None,
    //             });    
    //         } else if gw.leading_to_location == "bank" {
    //             add_disabled_gateway(player, DisabledGateway {
    //                 building: "world".to_string(),
    //                 location: "city".to_string(),
    //                 time: None, 
    //                 gateway: gw.leading_to_location.clone(),
    //                 any_time_disabled: true,
    //                 message: "I'm broke".to_string(),
    //                 unlockable_by_item: None,
    //             });    
    //         } else if gw.leading_to_location == "city_hall" {
    //             add_disabled_gateway(player, DisabledGateway {
    //                 building: "world".to_string(),
    //                 location: "city".to_string(),
    //                 time: None, 
    //                 gateway: gw.leading_to_location.clone(),
    //                 any_time_disabled: true,
    //                 message: "I shouldn't go in there".to_string(),
    //                 unlockable_by_item: None,
    //             });    
    //         } else if gw.leading_to_location == "bobby_home" {
    //             add_disabled_gateway(player, DisabledGateway {
    //                 building: "world".to_string(),
    //                 location: "city".to_string(),
    //                 time: None, 
    //                 gateway: gw.leading_to_location.clone(),
    //                 any_time_disabled: true,
    //                 message: "Bobby lives here".to_string(),
    //                 unlockable_by_item: None,
    //             });    
    //         } else if gw.leading_to_location == "kathy_home" {
    //             add_disabled_gateway(player, DisabledGateway {
    //                 building: "world".to_string(),
    //                 location: "city".to_string(),
    //                 time: None, 
    //                 gateway: gw.leading_to_location.clone(),
    //                 any_time_disabled: true,
    //                 message: "This is a nice house".to_string(),
    //                 unlockable_by_item: None,
    //             });    
    //         } else if gw.leading_to_location == "mayor_home" {
    //             add_disabled_gateway(player, DisabledGateway {
    //                 building: "world".to_string(),
    //                 location: "city".to_string(),
    //                 time: None, 
    //                 gateway: gw.leading_to_location.clone(),
    //                 any_time_disabled: true,
    //                 message: "This is the mayor's residence".to_string(),
    //                 unlockable_by_item: None,
    //             });    
    //         } else if gw.leading_to_location == "park" {
    //             add_disabled_gateway(player, DisabledGateway {
    //                 building: "world".to_string(),
    //                 location: "city".to_string(),
    //                 time: None, 
    //                 gateway: gw.leading_to_location.clone(),
    //                 any_time_disabled: true,
    //                 message: "Who even goes walking in this park?".to_string(),
    //                 unlockable_by_item: None,
    //             });    
    //         } else if gw.leading_to_location == "barn" {
    //             add_disabled_gateway(player, DisabledGateway {
    //                 building: "world".to_string(),
    //                 location: "city".to_string(),
    //                 time: None, 
    //                 gateway: gw.leading_to_location.clone(),
    //                 any_time_disabled: true,
    //                 message: "Who builds a barn in the middle of the city?".to_string(),
    //                 unlockable_by_item: None,
    //             });    
    //         } else if gw.leading_to_location == "nightclub" {
    //             add_disabled_gateway(player, DisabledGateway {
    //                 building: "world".to_string(),
    //                 location: "city".to_string(),
    //                 time: None, 
    //                 gateway: gw.leading_to_location.clone(),
    //                 any_time_disabled: true,
    //                 message: "I shouldn't go to a nightclub".to_string(),
    //                 unlockable_by_item: None,
    //             });    
    //         } else if gw.leading_to_location == "airport" {
    //             add_disabled_gateway(player, DisabledGateway {
    //                 building: "world".to_string(),
    //                 location: "city".to_string(),
    //                 time: None, 
    //                 gateway: gw.leading_to_location.clone(),
    //                 any_time_disabled: true,
    //                 message: "I wish mom would return".to_string(),
    //                 unlockable_by_item: None,
    //             });    
    //         } else if gw.leading_to_location == "trucy_home" {
    //             add_disabled_gateway(player, DisabledGateway {
    //                 building: "world".to_string(),
    //                 location: "city".to_string(),
    //                 time: None, 
    //                 gateway: gw.leading_to_location.clone(),
    //                 any_time_disabled: true,
    //                 message: "Aunt Trucy lives here".to_string(),
    //                 unlockable_by_item: None,
    //             });    
    //         } else {
    //             add_disabled_gateway(player, DisabledGateway {
    //                 building: "world".to_string(),
    //                 location: "city".to_string(),
    //                 time: None, 
    //                 gateway: gw.leading_to_location.clone(),
    //                 any_time_disabled: true,
    //                 message: "I can't go in here yet".to_string(),
    //                 unlockable_by_item: None,
    //             });
    //         }
    //     }
    // }
  
}