use serde::{Serialize, Deserialize};
use crate::world::{Character, Position};
use crate::player::Player;

pub const DEFAULT_POSITION: Position = Position {
    x: 1000.0, 
    y: 300.0, 
    width: 200.0, 
    height: 300.0 
};

#[derive(Clone)] // Add this derive
pub struct Location {
    pub name: String, // Make these public
    pub character: Option<Character>,
    pub exit_location: Option<String>,
    pub exit_building: Option<String>,
    pub exit: bool,
    pub gateways: Option<Vec<GateWay>>,
}

#[derive(Clone, Serialize, Deserialize, Debug)] 
pub struct GateWay {
    pub leading_to_location: String,
    pub position: Position,
    pub exit_building: String,
}

pub fn get_location(player: &Player) -> Location {
    let exit = true;
    let gateways = get_gateways(&player.building, &player.location, &player.time);
    let gateways_cloned = gateways.clone();

    if player.building == "school" {
        get_school_location(&player, exit, gateways)
    } else if player.building == "mina_home" {
        get_mina_home_location(&player, exit, gateways)
    } else if player.building == "world" {
        get_world_location(&player, exit, gateways)
    } else {
        Location { name: player.location.clone(), character: None, exit_location: None, exit_building: None, exit: false, gateways: None }
    }
}

pub fn get_default_location(building: &str, time: &u8) -> (String, Option<String>) {
    if building == "world" {
        ("city".to_string(), None)
    } else if building == "school" {
        if *time <= 2 {
            ("front_door".to_string(), None)
        } else {
            ("front_door".to_string(), Some("School is closed at night".to_string()))
        }
    } else if building == "mina_home" {
        ("facade".to_string(), None)
    } else {
        ("".to_string(), None)
    }
}


fn get_world_location(player: &Player, exit: bool, gateways: Option<Vec<GateWay>>) -> Location {
    if player.location == "city" {
        Location { 
            name: player.location.clone(), 
            character: None,
            exit_location: None,
            exit_building: None,
            exit: false,
            gateways,
        }
    } else {
        get_school_location(player, exit, gateways)
    }
}



fn get_mina_home_location(player: &Player, exit: bool, gateways: Option<Vec<GateWay>>) -> Location {
    if player.location == "facade" {
        Location { 
            name: player.location.clone(), 
            character: None,
            exit_location: Some("city".to_string()),
            exit_building: Some("world".to_string()),
            exit,
            gateways,
        }
    } else if player.location == "hall" {
        let character = if false { // TODO: add character for quest
            Some(Character { 
                name: "Mina".to_string(), 
                position: get_character_position(&player.building, &player.location, &player.time, "Mina")
            })
        } else {
            None
        };
        Location { 
            name: player.location.clone(), 
            character: character.clone(),
            exit_location: Some("facade".to_string()),
            exit_building: None,
            exit,
            gateways: if character.is_some() && gateways.is_some() {
                Some(exclude_gateways(gateways.as_ref().unwrap(), "stairs_hallway"))
            } else {
                gateways
            },
        }
    } else if player.location == "bathroom" {
        let character = if false{ // TODO: add character for quest
            Some(Character { 
                name: "Mina".to_string(), 
                position: get_character_position(&player.building, &player.location, &player.time, "Mina")
            })
        } else {
            None
        };
        Location { 
            name: player.location.clone(), 
            character: character.clone(),
            exit_location: Some("hall".to_string()),
            exit_building: None,
            exit,
            gateways,
        }
    } else if player.location == "living_room" {
        let character = if player.time == 2 { // TODO: add character for quest
            Some(Character { 
                name: "Mina".to_string(), 
                position: get_character_position(&player.building, &player.location, &player.time, "Mina")
            })
        } else {
            None
        };
        Location { 
            name: player.location.clone(), 
            character: character.clone(),
            exit_location: Some("hall".to_string()),
            exit_building: None,
            exit,
            gateways,
        }
    } else if player.location == "stairs_hallway" {
        let character = if false { // TODO: add character for quest
            Some(Character { 
                name: "Chris".to_string(), 
                position: get_character_position(&player.building, &player.location, &player.time, "Chris")
            })
        } else {
            None
        };
        Location { 
            name: player.location.clone(), 
            character: character.clone(),
            exit_location: Some("hall".to_string()),
            exit_building: None,
            exit,
            gateways: if character.is_some() && gateways.is_some() {
                Some(exclude_gateways(gateways.as_ref().unwrap(), "upstairs_hallway"))
            } else {
                gateways
            },    
        }
    } else if player.location == "upstairs_hallway" {
        let character = if false { // TODO: add character for quest
            Some(Character { 
                name: "Chris".to_string(), 
                position: get_character_position(&player.building, &player.location, &player.time, "Puck")
            })
        } else {
            None
        };
        Location { 
            name: player.location.clone(), 
            character: character.clone(),
            exit_location: Some("stairs_hallway".to_string()),
            exit_building: None,
            exit,
            gateways: if character.is_some() && gateways.is_some() {
                Some(exclude_gateways(gateways.as_ref().unwrap(), "mina_bedroom"))
            } else {
                gateways
            },    
        }
    } else if player.location == "mina_bedroom" {
        let character = if player.time == 0 { // TODO: add character for quest
            Some(Character { 
                name: "Mina".to_string(), 
                position: get_character_position(&player.building, &player.location, &player.time, "Mina")
            })
        } else {
            None
        };
        Location { 
            name: player.location.clone(), 
            character: character.clone(),
            exit_location: Some("upstairs_hallway".to_string()),
            exit_building: None,
            exit,
            gateways,    
        }
    } else if player.location == "balcony" {
        let character = if false { // TODO: add character for quest
            Some(Character { 
                name: "Mina".to_string(), 
                position: get_character_position(&player.building, &player.location, &player.time, "Mina")
            })
        } else {
            None
        };
        Location { 
            name: player.location.clone(), 
            character: character.clone(),
            exit_location: Some("mina_bedroom".to_string()),
            exit_building: None,
            exit,
            gateways,    
        }
    } else if player.location == "mc_bedroom" {
        let character = if false { // TODO: add character for quest
            Some(Character { 
                name: "Casey".to_string(), 
                position: get_character_position(&player.building, &player.location, &player.time, "Casey")
            })
        } else {
            None
        };
        Location { 
            name: player.location.clone(), 
            character: character.clone(),
            exit_location: Some("upstairs_hallway".to_string()),
            exit_building: None,
            exit,
            gateways,    
        }
    } else if player.location == "kitchen" {
        let character = if false { // TODO: add character for quest
            Some(Character { 
                name: "Mina".to_string(), 
                position: get_character_position(&player.building, &player.location, &player.time, "Mina")
            })
        } else {
            None
        };
        Location { 
            name: player.location.clone(), 
            character: character.clone(),
            exit_location: Some("stairs_hallway".to_string()),
            exit_building: None,
            exit,
            gateways,
        }
    } else if player.location == "basement" {
        let character = if false { // TODO: add character for quest
            Some(Character { 
                name: "Casey".to_string(), 
                position: get_character_position(&player.building, &player.location, &player.time, "Casey")
            })
        } else {
            None
        };
        Location { 
            name: player.location.clone(), 
            character: character.clone(),
            exit_location: Some("kitchen".to_string()),
            exit_building: None,
            exit,
            gateways,
        }
    }
    
    else {           
        Location { name: player.location.clone(), character: None, exit_location: None, exit_building: None, exit: false, gateways: None }
    }
}





fn get_school_location(player: &Player, exit: bool, gateways: Option<Vec<GateWay>>) -> Location {
    if player.location == "sophia_classroom" {
        Location { 
            name: player.location.clone(), 
            character: if player.time == 0 && !(6..=7).contains(&player.day_of_the_week){
                Some(Character { 
                    name: "Sophia".to_string(), 
                    position: get_character_position(&player.building, &player.location, &player.time, "Sophia")
                })
            } else {
                None
            },
            exit_location: Some("school_main_hallway".to_string()),
            exit_building: None,
            exit,
            gateways,
        }
    } else if player.location == "school_main_hallway" {
        Location { 
            name: player.location.clone(), 
            character: if player.time == 0 && !(6..=7).contains(&player.day_of_the_week){
                Some(Character { 
                    name: "Lin".to_string(), 
                    position: get_character_position(&player.building, &player.location, &player.time, "Lin")
                })
            } else {
                None
            },
            exit_location: Some("school_entrance".to_string()),
            exit_building: None,
            exit,
            gateways,
        }
    } else if player.location == "computer_lab" {
        Location { 
            name: player.location.clone(), 
            character: if player.time == 0 && !(6..=7).contains(&player.day_of_the_week){
                Some(Character { 
                    name: "Melissa".to_string(), 
                    position: get_character_position(&player.building, &player.location, &player.time, "Melissa")
                })
            } else {
                None
            },
            exit_location: Some("school_main_hallway".to_string()),
            exit_building: None,
            exit,
            gateways,
        }
    } else if player.location == "gwen_classroom" {
        Location { 
            name: player.location.clone(), 
            character: if player.time == 0 && !(6..=7).contains(&player.day_of_the_week){
                Some(Character { 
                    name: "Gwen".to_string(), 
                    position: get_character_position(&player.building, &player.location, &player.time, "Gwen")
                })
            } else {
                None
            },
            exit_location: Some("school_entrance".to_string()),
            exit_building: None,
            exit,
            gateways,
        }
    } else if player.location == "gwen_office" {
        Location { 
            name: player.location.clone(), 
            character: if player.time == 1 && !(6..=7).contains(&player.day_of_the_week) {
                Some(Character { 
                    name: "Gwen".to_string(), 
                    position: get_character_position(&player.building, &player.location, &player.time, "Gwen")
                })
            } else {
                None
            },
            exit_location: Some("school_entrance".to_string()),
            exit_building: None,
            exit,
            gateways,
        }
    } else if player.location == "jada_classroom" {
        Location { 
            name: player.location.clone(), 
            character: if player.time == 0 && !(6..=7).contains(&player.day_of_the_week) {
                Some(Character { 
                    name: "Jada".to_string(), 
                    position: get_character_position(&player.building, &player.location, &player.time, "Jada")
                })
            } else {
                None
            },
            exit_location: Some("school_entrance".to_string()),
            exit_building: None,
            exit,
            gateways,
        }
    } else if player.location == "jada_office" {
        Location { 
            name: player.location.clone(), 
            character: if player.time == 1 && !(6..=7).contains(&player.day_of_the_week) {
                Some(Character { 
                    name: "Jada".to_string(), 
                    position: get_character_position(&player.building, &player.location, &player.time, "Jada")
                })
            } else {
                None
            },
            exit_location: Some("school_entrance".to_string()),
            exit_building: None,
            exit,
            gateways,
        }
    } else if player.location == "lockers" {
        Location { 
            name: player.location.clone(), 
            character: if player.time == 1 && !(6..=7).contains(&player.day_of_the_week) {
                Some(Character { 
                    name: "Lisa".to_string(), 
                    position: get_character_position(&player.building, &player.location, &player.time, "Lisa")
                })
            } else {
                None
            },
            exit_location: Some("school_entrance".to_string()),
            exit_building: None,
            exit,
            gateways,
        }
    } else if player.location == "school_entrance" {
        Location { 
            name: player.location.clone(), 
            character: if player.time == 1 && !(6..=7).contains(&player.day_of_the_week) {
                Some(Character { 
                    name: "Isabel".to_string(), 
                    position: get_character_position(&player.building, &player.location, &player.time, "Isabel")
                })
            } else {
                None
            },
            exit_location: Some("front_door".to_string()),
            exit_building: None,
            exit,
            gateways: if player.time == 1 && !(6..=7).contains(&player.day_of_the_week) {
                let mut real_gateways = gateways;
                if let Some(ref mut gw) = real_gateways {
                    gw.retain(|g| g.leading_to_location != "lockers"); // Example of removing a gateway
                }
                real_gateways
            } else {
                gateways
            },
        }
    } else if player.location == "lunchroom" {
        Location { 
            name: player.location.clone(), 
            character: if player.time == 1 && !(6..=7).contains(&player.day_of_the_week) {
                Some(Character { 
                    name: "Kathy".to_string(), 
                    position: get_character_position(&player.building, &player.location, &player.time, "Kathy")
                })
            } else {
                None
            },
            exit_location: Some("school_main_hallway".to_string()),
            exit_building: None,
            exit,
            gateways: None,
        }
    } else if player.location == "front_door" {
        Location { 
            name: player.location.clone(), 
            character: None,
            exit_location: Some("city".to_string()),
            exit_building: Some("world".to_string()),
            exit,
            gateways: if player.time <= 1 { gateways } else { None },
        }
    } else {           
        Location { name: player.location.clone(), character: None, exit_location: None, exit_building: None, exit: false, gateways: None }
    }
}

pub fn get_character_position(building: &str, location: &str, time: &u8, name: &str) -> Position {
    let path = format!("resources/locations/{}/{}/{}_{}_config.json", building, location.to_lowercase(), time, name.to_lowercase());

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

pub fn write_character_position(building: &str, location: &str, time: &u8, name: &str, position: &Position) {
    let path = format!("resources/locations/{}/{}/{}_{}_config.json", building, location.to_lowercase(), time, name.to_lowercase());
    println!("Saving location to {}", path);
    if let Some(dir) = std::path::Path::new(&path).parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    // Create config file with default position
    let json = serde_json::to_string_pretty(&position)
        .unwrap_or_default();
    let _ = std::fs::write(&path, json);
}


pub fn get_gateways(building: &str, location: &str, time: &u8) -> Option<Vec<GateWay>> {
    let path = format!("resources/locations/{}/{}/gateways/gateways_config.json", building, location.to_lowercase());
    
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


fn exclude_gateways(gateways: &Vec<GateWay>, exclude: &str) -> Vec<GateWay> {
    gateways.iter()
        .filter(|g| g.leading_to_location != exclude)
        .cloned()
        .collect()
}

