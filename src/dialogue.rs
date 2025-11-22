use ggez::{Context, GameResult};
use ggez::graphics::{self, DrawParam, Image, Drawable};
use ggez::input::keyboard::KeyCode;
use ggez::audio::{self, SoundSource};
use std::fmt::format;
use std::fs::File;
use std::path::Path;
use std::collections::HashMap;
use ggez::input::keyboard::KeyInput;
use ggez::event::{self, EventHandler};
use std::any::Any;
use rand::Rng;

use crate::constants::{BACKGROUND_WIDTH, BACKGROUND_HEIGHT};
use crate::{movie, GameState, GameStateType, MainState, MoviePlaying, ScaledDrawing, UIChange, MusicType};
use crate::player::{Player, PlayerStats, add_player_stats, add_player_items, alter_player_names};
use crate::quests::{check_active_quest, increase_progress, add_quest_item_to_quest, QuestItem, Quest, Item, add_quest_to_quests};
use crate::locations::{DisabledGateway, add_disabled_gateway, remove_disabled_gateway};
use crate::progress::{set_number_true, check_color, apply_consequences};
use crate::phone_apps::messages::{Messages, Message, receive_message, send_message};

const MAX_CACHED_IMAGES: usize = 30;

pub struct DialogueState {
    dialogue: Option<String>,
    current_scene: usize,
    current_dialogue_sequence: Option<DialogueSequence>,
    current_dialogue_index: usize,
    dialogue_file_path: String,
    buttons: Vec<Button>,
    current_character_images: Option<HashMap<String, Image>>,
    preloaded_images: HashMap<String, Image>,
    image_load_queue: Vec<String>,
    should_transition_to_world: bool,
    dev_mode: bool,
    draw_scene_image: bool,
    current_audio: Option<audio::Source>,
    quest_character: String,
    play_quest_dialogue: bool,
    alt_outfits: HashMap<String, String>,
    current_displayed_characters: Option<Vec<CurrentDisplayedCharacter>>,
    last_displayed_characters: Option<Vec<DisplayedCharacter>>,
    last_displayed_characters_fading: Option<f32>,
    quest_item_id: i32,
    updated_location: Option<String>,
    updated_building: Option<String>,
    updated_time: Option<u8>,
    final_location: Option<(String, String)>,
    movie_scenes: Option<Vec<MoviePlaying>>,
    play_movie_scene: Option<usize>,
    background: Option<String>,
    background_image_cache: Option<HashMap<String, Image>>,
    final_time: Option<u8>,
    player_rewards: Option<PlayerStats>,
    disabled_gateways: Option<Vec<DisabledGateway>>,
    gateways_to_disable: Option<Vec<GatewayToDisable>>,
    player_item_rewards: Option<Vec<Item>>,
    message_rewards: Option<Vec<Message>>,
    consequences_rewards: Option<Vec<Consequence>>,
    changing_name: bool,
    input_time: f32,
    display_input_cursor: bool,
    stop_playing_movie: bool,
    dirty: bool,
    music_change: Option<MusicType>,
}

#[derive(Clone)]
struct DialogueSequence {
    dialogues: Vec<Dialogue>,
    initial_dialogues: Vec<Dialogue>,
    new_quest_items: Vec<QuestItem>,
    exit_lock: Option<bool>,
    new_quests: Option<Vec<Quest>>,
    number_rewards: Option<Vec<String>>,
}

#[derive(Clone, Debug)]
pub struct Dialogue {
    pub text: String,
    pub name: String,
    character_emotion: String,
    image_scale: f32,
    image_offset_x: f32,
    image_offset_y: f32,
    choice_menu: Option<ChoiceMenu>,
    scene_image: Option<String>,
    pub audio: Option<String>,
    displayed_characters: Option<Vec<DisplayedCharacter>>,
    new_location: Option<String>,
    new_building: Option<String>,
    time: u8,
    pub movie_scene: Option<usize>,
    background: Option<String>,
    name_change: Option<String>,
    music_change: Option<MusicType>,
}



#[derive(Clone, Debug)]
struct DisplayedCharacter {
    name: String,
    emotion: String,
    image_path: String,
    mirrored: bool,
}

#[derive(Clone, Debug)]
struct CurrentDisplayedCharacter {
    character: DisplayedCharacter,
    x_position: f32,
    y_position: f32,
    fading: Option<f32>,
    image_scale: f32,
}

#[derive(Clone, Debug)]
struct ChoiceMenu {
    choices: Vec<ChoiceOption>,
}

#[derive(Clone, Debug)]
struct ChoiceOption {
    choice_dialogue: Dialogue,
    response_dialogue: Dialogue,
    consequences: Vec<Consequence>,
}

#[derive(Clone, Debug)]
pub struct Consequence {
    pub character: String,
    pub stat: String,
    pub change: i32,
}


pub struct Button {
    pub text: String,
    pub rect: graphics::Rect,
    pub action: ButtonAction,
    pub hovered: bool,
}

pub struct GatewayToDisable {
    pub building: String,
    pub location: String,
    pub gateway: String,
}

pub enum ButtonAction {
    Back,
    Save,
    Skip,
}

impl DialogueSequence {
    pub fn from_file(file_path: &str, player: &Player, movie_scenes: &mut Vec<MoviePlaying>) -> 
    GameResult<(DialogueSequence, 
        Option<u8>, 
        Option<PlayerStats>, 
        Option<Vec<DisabledGateway>>, 
        Option<Vec<GatewayToDisable>>,
        Option<Vec<Item>>,
        Option<Vec<Message>>,
        Option<(String, String)>
    )> {
        use std::fs::File;
        use std::io::{BufRead, BufReader};

        let file = File::open(file_path).map_err(|e| ggez::GameError::ResourceLoadError(e.to_string()))?;
        
        let reader = BufReader::new(file);
        let mut dialogues = Vec::new();

        let mut lines = reader.lines();
        let mut displayed_characters = Vec::new();

        let mut new_quest_items = Vec::new();

        let mut new_location: Option<String> = Some(player.location.clone());
        let mut new_building: Option<String> = Some(player.building.clone());

        let mut time = player.time;
        let mut alt_outfits = HashMap::new();

        let mut background: Option<String> = None;
        let mut exit_lock: Option<bool> = None;
        let mut final_time: Option<u8> = None;
        let mut player_rewards: Option<PlayerStats> = None;
        let mut disabled_gateways: Option<Vec<DisabledGateway>> = None;
        let mut gateways_to_disable: Option<Vec<GatewayToDisable>> = None;
        let mut player_item_rewards: Option<Vec<Item>> = None;
        let mut new_quests: Option<Vec<Quest>> = None;
        let mut number_rewards: Option<Vec<String>> = None;
        let mut message_rewards: Option<Vec<Message>> = None;
        let mut final_location: Option<(String, String)> = None;
        let mut music_change : Option<MusicType> = None;
        while let Some(line_result) = lines.next() {
            let line = line_result.map_err(|e| ggez::GameError::ResourceLoadError(e.to_string()))?;
            // Skip empty lines and comments
            if line.trim().is_empty() || line.starts_with("//") {
                continue;
            }

            // Split the line into parts
            let parts: Vec<&str> = line.split_whitespace().collect();
            // Skip if we don't have at least a name and emotion
            if parts.len() == 1 {
                if parts[0] == "$exit_lock" {
                    exit_lock = Some(true);
                }
                if parts[0] == "$exit_unlock" {
                    exit_lock = Some(false);
                }
                if parts[0] == "$background_clear" {
                    background = None;
                }
                continue;
            }

            if line.starts_with("$music") {
                match parts[1].to_lowercase().as_str() {
                    "dark" => music_change = Some(MusicType::Dark),
                    "energetic" => music_change = Some(MusicType::Energetic),
                    "excited" => music_change = Some(MusicType::Excited),
                    "happy" => music_change = Some(MusicType::Happy),
                    "none" => music_change = Some(MusicType::None),
                    "sad" => music_change = Some(MusicType::Sad),
                    _ => (),
                }
                println!("music_change set to: {:?}", music_change);
                continue;
            }

            if line.starts_with("$stats") {
                player_rewards = Some(PlayerStats::default());
                parse_stats(&parts, player_rewards.as_mut().unwrap());
                continue;
            }

            if line.starts_with("$receive_message") {
                if message_rewards.is_none() {
                    message_rewards = Some(Vec::new());
                }
                parse_receive_message(&parts, message_rewards.as_mut().unwrap());
                continue;
            }

            if line.starts_with("$get_numbers") {
                let mut new_numbers = Vec::new();
                for i in 1..parts.len() {
                    new_numbers.push(parts[i].to_string());
                }
                if number_rewards.is_none() {
                    number_rewards = Some(new_numbers);
                } else {
                    number_rewards.as_mut().unwrap().extend(new_numbers);
                }
                continue;
            }

            if line.starts_with("$items") {
                if player_item_rewards.is_none() {
                    player_item_rewards = Some(Vec::new());
                }
                parse_items(&parts, player_item_rewards.as_mut().unwrap());
                continue;
            }

            if line.starts_with("$disabled_gateway") {
                if disabled_gateways.is_none() {
                    disabled_gateways = Some(Vec::new());
                }
                parse_disabled_gateway(&parts, disabled_gateways.as_mut().unwrap());
                continue;
            }

            if line.starts_with("$enable_gateway") {
                if gateways_to_disable.is_none() {
                    gateways_to_disable = Some(Vec::new());
                }
                parse_enable_gateway(&parts, gateways_to_disable.as_mut().unwrap());
                continue;
            }

            if line.starts_with("$background") {
                background = Some(parts[1].to_string());
                continue;
            }

            let mut speaking_character = String::new();
            let mut speaking_character_emotion = String::new();

            if line.starts_with("$time") {
                time = parts[1].parse::<u8>().unwrap_or(time);
                final_time = Some(time);
                continue;
            }

            if line.starts_with("$outfits") {
                alt_outfits = HashMap::new();
                let mut i = 1;
                while i < parts.len() {
                    if i + 1 < parts.len() {
                        alt_outfits.insert(parts[i].to_string(), parts[i+1].to_string());
                    }
                    i += 2;
                }

                println!("alt_outfits: {:?}", alt_outfits);

                continue;
            }

            if line.starts_with("$new_quest_full") {
                if new_quests.is_none() {
                    new_quests = Some(Vec::new());
                }
                let quest = parse_new_quest(&parts);
                new_quests.as_mut().unwrap().push(quest);
                continue;
            }


            if line.starts_with("$characters") {
                displayed_characters = adjust_displayed_characters(&displayed_characters, &parts[1..].to_vec(), &alt_outfits, None, None);
                continue;
            }

            if line.starts_with("$change_emotion") {
                adjust_single_displayed_character(&mut displayed_characters, &parts[1], &parts[2], &alt_outfits);
                continue;
            }

            if line.starts_with("$location") {
                new_building = Some(parts[1].to_string());
                if parts.len() > 2 {
                    new_location = Some(parts[2].to_string());
                }
                if parts.len() > 3 {
                    if parts[3] == "sticky" {
                        final_location = Some((new_building.clone().unwrap(), new_location.clone().unwrap()));
                    }
                }
                continue;
            }

            // Check if the line starts with $choices
            if !line.starts_with("$") {
                let dialogue = parse_dialogue(&parts, &player, &file_path, &mut displayed_characters, &alt_outfits, &new_location, &new_building, time, background.clone(), movie_scenes);
                dialogues.push(dialogue);    

            } else if line.starts_with("$choices") {

                    let choice_count = parts[1].parse::<usize>().unwrap_or(0);
                    let mut choices_in_menu = Vec::new();
                    
                    // Process each choice group
                    for _ in 0..choice_count {
                        let mut choice_display_characters = displayed_characters.clone();

                        // Skip any empty lines or comments until we find the choice line
                        let mut choice_line;
                        loop {
                            choice_line = lines.next()
                                .ok_or_else(|| ggez::GameError::ResourceLoadError("Unexpected end of file".to_string()))?
                                .map_err(|e| ggez::GameError::ResourceLoadError(e.to_string()))?;
                            if !choice_line.trim().is_empty() && !choice_line.starts_with("//") {
                                break;
                            }
                        }
                        let choice_parts: Vec<&str> = choice_line.split_whitespace().collect();
                        let choice_dialogue = parse_dialogue(&choice_parts, &player, &file_path, &mut choice_display_characters, &alt_outfits, &new_location, &new_building, time, background.clone(), movie_scenes);
        
                        // Skip any empty lines or comments until we find the response line
                        let mut response_line;
                        loop {
                            response_line = lines.next()
                                .ok_or_else(|| ggez::GameError::ResourceLoadError("Unexpected end of file".to_string()))?
                                .map_err(|e| ggez::GameError::ResourceLoadError(e.to_string()))?;
                            if !response_line.trim().is_empty() && !response_line.starts_with("//") {
                                break;
                            }
                        }
                        let response_parts: Vec<&str> = response_line.split_whitespace().collect();
                        let response_dialogue = parse_dialogue(&response_parts, &player, &file_path, &mut choice_display_characters, &alt_outfits, &new_location, &new_building, time, background.clone(), movie_scenes);
        
                        // Skip any empty lines or comments until we find the consequence line
                        let mut consequence_line;
                        loop {
                            consequence_line = lines.next()
                                .ok_or_else(|| ggez::GameError::ResourceLoadError("Unexpected end of file".to_string()))?
                                .map_err(|e| ggez::GameError::ResourceLoadError(e.to_string()))?;
                            if !consequence_line.trim().is_empty() && !consequence_line.starts_with("//") {
                                break;
                            }
                        }
                        let consequence_parts: Vec<&str> = consequence_line.split_whitespace().collect();
                        let consequences = parse_consequences(&consequence_parts, &player);
                        
                        choices_in_menu.push(ChoiceOption { 
                            choice_dialogue, 
                            response_dialogue, 
                            consequences,
                        });
                    }
                    
                    dialogues.push(Dialogue {
                        name: String::new(),
                        character_emotion: String::new(),
                        text: String::new(),
                        image_scale: 0.0,
                        image_offset_x: 0.0,
                        image_offset_y: 0.0,
                        choice_menu: Some(ChoiceMenu { choices: choices_in_menu }),
                        scene_image: None,
                        audio: None,
                        displayed_characters: None,
                        new_location: new_location.clone(),
                        new_building: new_building.clone(),
                        time,
                        movie_scene: None,
                        background: background.clone(),
                        name_change: None,
                        music_change: None,
                    });
            } else if line.starts_with("$scene") {
                let dialogue = parse_scene_dialogue(&parts, &file_path, &player, &new_location, &new_building, time, background.clone());
                dialogues.push(dialogue);
            } else if line.starts_with("$movie") {
                let dialogue = parse_movie_dialogue(&parts, &file_path, &player, &new_location, &new_building, time, background.clone(), movie_scenes);
                dialogues.push(dialogue);
            } else if line.starts_with("$new_quest_item") {
                let quest_item = parse_new_quest_item(&parts);
                new_quest_items.push(quest_item);
            } else if line.starts_with("$change_name") {
                let dialogue = parse_scene_change_name(&parts, &file_path, &player, &new_location, &new_building, time, background.clone());
                dialogues.push(dialogue);
            } else {
                // Normal dialogue
                let dialogue = parse_dialogue(&parts, &player, &file_path, &mut displayed_characters, &alt_outfits, &new_location, &new_building, time, background.clone(), movie_scenes);
                dialogues.push(dialogue);
            }



            if music_change.is_some() && dialogues.len() > 0 {
                let last_index = dialogues.len() - 1;
                
                println!("Setting music_change of last dialogue to: {:?} for index: {}", music_change.clone(), last_index);

                dialogues[last_index].music_change = music_change;
                music_change = None;
            }


        }





        if let Some(player_rewards) = &player_rewards {
            if player_rewards.money + player.player_stats.money < 0 {
                dialogues = vec![];
                let no_money_dialogue = Dialogue {
                    name: String::new(),
                    character_emotion: String::new(),
                    text: format!("Return when you have ${}", player_rewards.money * -1),
                    image_scale: 1.0,
                    image_offset_x: 0.0,
                    image_offset_y: 0.0,
                    choice_menu: None,
                    scene_image: None,
                    audio: None,
                    displayed_characters: None,
                    new_location: None,
                    new_building: None,
                    time,
                    movie_scene: None,
                    background: None,
                    name_change: None,
                    music_change: None,
                };
                dialogues.push(no_money_dialogue);
                new_quest_items = vec![];
                exit_lock = None;
                final_time = if player.time > 0 { Some(player.time - 1) } else { Some(3) };
                disabled_gateways = None;
                gateways_to_disable = None;
                player_item_rewards = None;
                new_quests = None;
                number_rewards = None;
                message_rewards = None;
                final_location = None;
            }
        }

        println!("new quests: {:?}", new_quests);
        Ok((DialogueSequence { 
            dialogues: dialogues.clone(),
            initial_dialogues: dialogues,
            new_quest_items: new_quest_items,
            exit_lock: exit_lock,
            new_quests: new_quests,
            number_rewards: number_rewards,
        }, final_time, player_rewards, disabled_gateways, gateways_to_disable, player_item_rewards, message_rewards, final_location))
    }
}

impl DialogueState {

    pub fn new(ctx: &mut Context, player: &mut Player) -> GameResult<DialogueState> {
        // Get command line arguments

        let dev_mode = player.dev_mode;
        let quest_dialogue = check_active_quest(&player, &player.building, &player.location, &player.time);
        println!("building: {:?}, location: {:?}, time: {:?}", player.building, player.location, player.time);
        let mut play_quest_dialogue = false;
        let mut quest_character = String::new();
        if quest_dialogue.is_some() {
            player.active_quest_id = Some(quest_dialogue.as_ref().unwrap().quest_id);
            player.in_quest_story_progress = Some(quest_dialogue.as_ref().unwrap().quest_item_id);
            quest_character = quest_dialogue.as_ref().unwrap().quest_main_character.clone();
            play_quest_dialogue = true;
        }

        let mut quest_item_id = 0;

        // Load location specific dialogue sequence from file
        
        let mut dialogue_path = String::new();
        let mut movie_scenes: Vec<MoviePlaying> = Vec::new();

        let (dialogue_path, (initial_dialogue, final_time, player_rewards, disabled_gateways, gateways_to_disable, player_item_rewards, message_rewards, final_location)) = if play_quest_dialogue {
            quest_item_id = player.in_quest_story_progress.unwrap();
            dialogue_path = format!("resources/dialogues/quest/{}/{}/{}.txt", &quest_character, &player.active_quest_id.unwrap(), &quest_item_id);
            println!("dialogue_path: {:?}", dialogue_path);
            (dialogue_path.clone(), DialogueSequence::from_file(&dialogue_path, &player, &mut movie_scenes)?)
        } else {
            println!("active dialogue: {:?}", player.active_dialogue);
            quest_item_id = player.character_stats.characters.get(&player.active_dialogue).unwrap().character_progress;
            dialogue_path = format!("resources/dialogues/location_dialogue/{}/{}/{}.txt", &player.location.to_lowercase(), &player.active_dialogue.to_lowercase(), quest_item_id);
            (dialogue_path.clone(), DialogueSequence::from_file(&dialogue_path, &player, &mut movie_scenes)?)
        };

        // Get initial character image from first dialogue if available
        let initial_character_images = if !initial_dialogue.dialogues.is_empty() {
            let first_dialogue = &initial_dialogue.dialogues[0];
            if let Some(displayed_chars) = &first_dialogue.displayed_characters {
                let mut images = HashMap::new();
                for character in displayed_chars {
                    if let Ok(image) = Image::from_path(ctx, &character.image_path) {
                        images.insert(character.image_path.clone(), image);
                    }
                }
                Some(images)
            } else {
                None
            }
        } else {
            None
        };

        let buttons = vec![
            Button {
                text: "Back".to_string(),
                rect: graphics::Rect::new(0.0, 0.0, 100.0, 40.0), // Position will be set in draw
                action: ButtonAction::Back,
                hovered: false,
            },
            Button {
                text: "Save".to_string(),
                rect: graphics::Rect::new(0.0, 0.0, 100.0, 40.0), // Position will be set in draw
                action: ButtonAction::Save,
                hovered: false,
            },
            Button {
                text: "Quick Save".to_string(),
                rect: graphics::Rect::new(0.0, 0.0, 100.0, 40.0), // Position will be set in draw
                action: ButtonAction::Save,
                hovered: false,
            },
            Button {
                text: "Load".to_string(),
                rect: graphics::Rect::new(0.0, 0.0, 100.0, 40.0), // Position will be set in draw
                action: ButtonAction::Save,
                hovered: false,
            },
            Button {
                text: "Quick Load".to_string(),
                rect: graphics::Rect::new(0.0, 0.0, 100.0, 40.0), // Position will be set in draw
                action: ButtonAction::Save,
                hovered: false,
            },
            Button {
                text: "Menu".to_string(),
                rect: graphics::Rect::new(0.0, 0.0, 100.0, 40.0), // Position will be set in draw
                action: ButtonAction::Skip,
                hovered: false,
            },
            Button {
                text: "Skip".to_string(),
                rect: graphics::Rect::new(0.0, 0.0, 100.0, 40.0), // Position will be set in draw
                action: ButtonAction::Skip,
                hovered: false,
            },
        ];

        let preloaded_images = if initial_character_images.is_some() {
            initial_character_images.clone().unwrap()
        } else {
            HashMap::new()
        };

        

        // let mut movie_scenes = Vec::new();
        // for dialogue in initial_dialogue.dialogues.iter() {
        //     if let Some(movie_scene) = &dialogue.movie_scene {
        //         movie_scenes.push(movie_scene.clone());
        //     }
        //     if let Some(choices) = &dialogue.choice_menu {
        //         for choice in choices.choices.iter() {
        //             if let Some(movie_scene) = &choice.choice_dialogue.movie_scene {
        //                 movie_scenes.push(movie_scene.clone());
        //             }
        //             if let Some(movie_scene) = &choice.response_dialogue.movie_scene {
        //                 movie_scenes.push(movie_scene.clone());
        //             }
        //         }
        //     }
        // }

        // let movie_scenes = if movie_scenes.is_empty() { None } else { Some(movie_scenes) };

        let initial_background = if initial_dialogue.dialogues[0].background.is_some() {
            initial_dialogue.dialogues[0].background.clone()
        } else {
            None
        };


        let background_image_cache = if initial_background.is_some() {
            let mut background_image_cache = HashMap::new();
            let background_path = format!("/backgrounds/{}.webp", initial_background.clone().unwrap());
            background_image_cache.insert(initial_background.clone().unwrap(), Image::from_path(ctx, &background_path).unwrap());
            Some(background_image_cache)
        } else {
            None
        };

        let music_change = initial_dialogue.dialogues[0].music_change.clone();

        let mut state = DialogueState {
            dialogue: Some(initial_dialogue.dialogues[0].text.clone()),
            current_scene: 0,
            current_dialogue_sequence: Some(initial_dialogue),
            current_dialogue_index: 0,
            dialogue_file_path: dialogue_path,
            buttons,
            current_character_images: initial_character_images,
            preloaded_images,
            image_load_queue: Vec::new(),
            should_transition_to_world: false,
            dev_mode,
            draw_scene_image: false,
            current_audio: None,
            quest_character,
            play_quest_dialogue,
            alt_outfits: HashMap::new(),
            current_displayed_characters: None,
            last_displayed_characters: None,
            last_displayed_characters_fading: None,
            quest_item_id,
            updated_location: None,
            updated_building: None,
            updated_time: None,
            final_location,
            movie_scenes: if movie_scenes.len() > 0 { Some(movie_scenes) } else { None },
            play_movie_scene: None,
            background: initial_background,
            background_image_cache,
            final_time,
            player_rewards,
            disabled_gateways,
            gateways_to_disable,
            player_item_rewards,
            message_rewards,
            consequences_rewards: None,
            changing_name: false,
            input_time: 0.0,
            display_input_cursor: false,
            stop_playing_movie: false,
            dirty: false,
            music_change,
        };
        // Preload initial images
        
        
        state.preload_images(ctx, state.current_dialogue_index)?;
        

        // Play initial audio if present
        if let Some(dialogue_sequence) = &state.current_dialogue_sequence {
            let dialogue = &dialogue_sequence.dialogues[0];
            if let Some(audio_path) = &dialogue.audio {
                match audio::Source::new(ctx, format!("{}", audio_path)) {
                    Ok(mut audio) => {
                        audio.set_volume(3.0);
                        audio.play(ctx)?;
                        state.current_audio = Some(audio);
                    },
                    Err(e) => println!("Failed to load initial audio {}: {}", audio_path, e)
                }
            }

            if let Some(movie_scene_index) = dialogue.movie_scene {
                state.play_movie_scene = Some(movie_scene_index);
            }
            
        }

        Ok(state)
    }

    // Update the preload_images method
    fn preload_images(&mut self, ctx: &mut Context, current_index: usize) -> GameResult {

        if self.play_movie_scene.is_some() {
            return Ok(());
        }
        
        if let Some(dialogue_sequence) = &self.current_dialogue_sequence {
            // Look further ahead and behind
            let start_index = current_index.saturating_sub(2);  // Reduced lookbehind
            let end_index = (current_index + 15).min(dialogue_sequence.dialogues.len());  // Increased lookahead
    
            // Prioritize next few images
            let priority_end = (current_index + 5).min(dialogue_sequence.dialogues.len());
            let mut priority_queue = Vec::new();
            let mut normal_queue = Vec::new();
    
            
            for i in start_index..end_index {
                let dialogue = &dialogue_sequence.dialogues[i];
                
                // Handle displayed characters
                if let Some(displayed_chars) = &dialogue.displayed_characters {
                    for character in displayed_chars {
                        if !self.preloaded_images.contains_key(&character.image_path) && 
                           !self.image_load_queue.contains(&character.image_path) {
                            if i < priority_end {
                                priority_queue.push(character.image_path.clone());
                            } else {
                                normal_queue.push(character.image_path.clone());
                            }
                        }
                    }
                }

                // Handle scene images
                if let Some(scene_image) = &dialogue.scene_image {
                    if !self.preloaded_images.contains_key(scene_image) &&
                       !self.image_load_queue.contains(scene_image) {
                        if i < priority_end {
                            priority_queue.push(scene_image.clone());
                        } else {
                            normal_queue.push(scene_image.clone());
                        }
                    }
                }



            }
    
            // Add priority images first, then normal ones
            self.image_load_queue.extend(priority_queue);
            self.image_load_queue.extend(normal_queue);
    
            // Clean up old images
            self.preloaded_images.retain(|image_path, _| {
                for i in start_index..end_index {
                    let dialogue = &dialogue_sequence.dialogues[i];
                    
                    // Check displayed characters
                    if let Some(displayed_chars) = &dialogue.displayed_characters {
                        for character in displayed_chars {
                            if image_path == &character.image_path {
                                return true;
                            }
                        }
                    }

                    // Check scene images
                    if let Some(scene_image) = &dialogue.scene_image {
                        if image_path == scene_image {
                            return true;
                        }
                    }
                }
                false
            });
        }
        Ok(())
    }

    fn update_current_dialogue(&mut self, ctx: &mut Context) -> GameResult {
        
        let mut should_save = false;
        
        // Skip image adjustments if we're editing text

            // First, check if we have a dialogue sequence and get the current values
            if let Some(dialogue_sequence) = &mut self.current_dialogue_sequence {
                let current_dialogue = &mut dialogue_sequence.dialogues[self.current_dialogue_index];
                
                // Handle image scaling with + and - keys
                if ctx.keyboard.is_key_pressed(KeyCode::W) {
                    current_dialogue.image_scale += 0.01;
                }
                if ctx.keyboard.is_key_pressed(KeyCode::S) {
                    current_dialogue.image_scale -= 0.01;
                }

                // Handle image position with arrow keys
                if ctx.keyboard.is_key_pressed(KeyCode::Left) {
                    current_dialogue.image_offset_x -= 10.0;
                }
                if ctx.keyboard.is_key_pressed(KeyCode::Right) {
                    current_dialogue.image_offset_x += 10.0;
                }
                if ctx.keyboard.is_key_pressed(KeyCode::Up) {
                    current_dialogue.image_offset_y -= 10.0;
                }
                if ctx.keyboard.is_key_pressed(KeyCode::Down) {
                    current_dialogue.image_offset_y += 10.0;
                }

                // Check if we should save
                if ctx.keyboard.is_key_pressed(KeyCode::S) {
                    should_save = true;
                }

            // Save changes if needed
            if should_save {
                println!("image scale: {:?}", current_dialogue.image_scale);
                println!("image offset x: {:?}", current_dialogue.image_offset_x);
                println!("image offset y: {:?}", current_dialogue.image_offset_y);


            }
        }
        
        Ok(())
    }

    // Update go_back_dialogue method similarly
    fn go_back_dialogue(&mut self, ctx: &mut Context, player: &mut Player) -> GameResult {
        self.play_movie_scene = None;
        if let Some(dialogue_sequence) = &self.current_dialogue_sequence {
            if self.current_dialogue_index > 0 {
                self.current_dialogue_index -= 1;

                let current_dialogue = &dialogue_sequence.dialogues[self.current_dialogue_index];


                if current_dialogue.music_change.is_some() {
                    self.music_change = current_dialogue.music_change.clone();
                } else {
                    self.music_change = None;
                }

                if current_dialogue.name_change.is_some() {
                    self.changing_name = true;
                } else {
                    self.changing_name = false;
                }


                self.dialogue = Some(current_dialogue.text.clone());

                if current_dialogue.background.is_some() {
                    self.background = Some(current_dialogue.background.clone().unwrap());
                } else {
                    self.background = None;
                }

                if current_dialogue.movie_scene.is_some() {
                    self.play_movie_scene = current_dialogue.movie_scene;
                    self.stop_playing_movie = false;
                } else {
                    self.stop_playing_movie = true;
                }
                
                if let Some(new_location) = &current_dialogue.new_location {
                    self.updated_location = Some(new_location.clone());
                }
                if let Some(new_building) = &current_dialogue.new_building {
                    self.updated_building = Some(new_building.clone());
                }
                self.updated_time = Some(current_dialogue.time);
                player.time = current_dialogue.time;

            // Play audio if present
            if let Some(audio_path) = &current_dialogue.audio {
                println!("playing audio: {:?}", audio_path);
                // Stop previous audio if it exists
                if let Some(current_audio) = &mut self.current_audio {
                    current_audio.stop(ctx)?;
                }
                
                match audio::Source::new(ctx, format!("{}", audio_path)) {
                    Ok(mut audio) => {
                        audio.set_volume(3.0);
                        audio.play(ctx)?;
                        self.current_audio = Some(audio);
                    },
                    Err(e) => println!("Failed to load audio {}: {}", audio_path, e)
                    }
                }

                if let Some(displayed_chars) = &current_dialogue.displayed_characters {
                    let mut images = HashMap::new();
                    for character in displayed_chars {
                        if let Some(preloaded) = self.preloaded_images.get(&character.image_path) {
                            images.insert(character.image_path.clone(), preloaded.clone());
                        }
                    }
                    self.current_character_images = Some(images);
                    
                } else {
                    self.current_character_images = None;
                }


            }
        }
        Ok(())
    }

    

    pub fn advance_dialogue(&mut self, ctx: &mut Context, player: &mut Player) -> GameResult {
        self.play_movie_scene = None;
        if let Some(dialogue_sequence) = &self.current_dialogue_sequence {
            self.last_displayed_characters = self.current_dialogue_sequence.as_ref().unwrap().dialogues[self.current_dialogue_index].displayed_characters.clone();
            self.last_displayed_characters_fading = Some(0.0);

            if let Some(new_name) = &self.current_dialogue_sequence.as_ref().unwrap().dialogues[self.current_dialogue_index].name_change {
                println!("changing name to: {:?}", new_name);
                alter_player_names(player, new_name, &self.current_dialogue_sequence.as_ref().unwrap().dialogues[self.current_dialogue_index].name);
            }

            let number_rewards = dialogue_sequence.number_rewards.clone();
            self.current_dialogue_index += 1;
            if self.current_dialogue_index >= dialogue_sequence.dialogues.len() {

                if let Some(exit_lock) = dialogue_sequence.exit_lock {
                    player.exit_lock = exit_lock;
                }

                let new_quest_items = dialogue_sequence.new_quest_items.clone();
                let new_quests = dialogue_sequence.new_quests.clone();
                self.current_dialogue_sequence = None;
                self.dialogue = None;
                self.current_dialogue_index = 0;
                self.current_character_images = None;
                self.image_load_queue.clear();
                self.preloaded_images.clear();
                


                if self.play_quest_dialogue {
                    let quest_id = if &player.active_dialogue == "main" {
                        player.main_story_progress
                    } else {
                        player.active_quest_id.unwrap()
                    };

                    increase_progress(player, self.quest_character.clone(), quest_id, self.quest_item_id);
                    player.active_quest_id = None;
                    player.in_quest_story_progress = None;

                    if new_quest_items.len() > 0 {
                        for quest_item in new_quest_items.iter() {
                            player.all_quests = add_quest_item_to_quest(&player.all_quests, quest_item.clone(), &self.quest_character, &quest_id);
                            println!("new quest item: {:?}", quest_item);
                        }
                    }

                    if let Some(new_quests) = &new_quests {
                        for quest in new_quests {
                            add_quest_to_quests(&mut player.all_quests, quest.clone());
                        }
                    }
                }

                self.should_transition_to_world = true;
                player.in_dialogue = false;


                if let Some(rewards) = &self.player_rewards {
                    add_player_stats(&mut player.player_stats, &rewards);
                }

                if let Some(disabled_gateways) = &self.disabled_gateways {
                    for disabled_gateway in disabled_gateways {
                        add_disabled_gateway(player, disabled_gateway.clone());
                    }
                }

                if let Some(gateways_to_disable) = &self.gateways_to_disable {
                    for gateway_to_disable in gateways_to_disable {
                        remove_disabled_gateway(player, &gateway_to_disable.building, &gateway_to_disable.location, &gateway_to_disable.gateway);
                    }
                }

                if let Some(player_item_rewards) = &self.player_item_rewards {
                    add_player_items(&mut player.inventory, &player_item_rewards);
                }

                if let Some(message_rewards) = &self.message_rewards {
                    for message in message_rewards {
                        receive_message(&mut player.phone_state.messages, message.sender.clone(), message.message.clone(), message.image.clone(), None, None, None, None);
                    }
                }

                if let Some(consequences_rewards) = &self.consequences_rewards {
                    apply_consequences(&mut player.character_stats, consequences_rewards.clone());
                }
            
                if number_rewards.is_some() {
                    for number in number_rewards.unwrap() {
                        set_number_true(&number, &mut player.character_stats);
                    }
                }

                if let Some(final_location) = &self.final_location {
                    player.building = final_location.0.clone();
                    player.location = final_location.1.clone();
                }

                if self.final_time.is_some() {
                    player.time = self.final_time.unwrap();
                }
  



            } else {
                let current_dialogue = &dialogue_sequence.dialogues[self.current_dialogue_index];

                if current_dialogue.music_change.is_some() {
                    self.music_change = current_dialogue.music_change.clone();
                } else {
                    self.music_change = None;
                }

                if current_dialogue.background.is_some() {
                    self.background = Some(current_dialogue.background.clone().unwrap());
                    println!("background: {:?}", self.background);
                } else {
                    self.background = None;
                }

                if current_dialogue.movie_scene.is_some() {
                    self.play_movie_scene = current_dialogue.movie_scene;
                    self.stop_playing_movie = false;
                } else {
                    self.stop_playing_movie = true;
                }

                self.dialogue = Some(current_dialogue.text.clone());

                if let Some(new_location) = &current_dialogue.new_location {
                    self.updated_location = Some(new_location.clone());
                    println!("updated_location: {:?}", self.updated_location);
                }
                if let Some(new_building) = &current_dialogue.new_building {
                    self.updated_building = Some(new_building.clone());
                }
                self.updated_time = Some(current_dialogue.time);
                player.time = current_dialogue.time;

                
                if current_dialogue.name_change.is_some() {
                    self.changing_name = true;
                } else {
                    self.changing_name = false;
                }

            // Play audio if present
            if let Some(audio_path) = &current_dialogue.audio {
                println!("playing audio: {:?}", audio_path);
                // Stop previous audio if it exists
                if let Some(current_audio) = &mut self.current_audio {
                    current_audio.stop(ctx)?;
                }
                
                match audio::Source::new(ctx, format!("{}", audio_path)) {
                    Ok(mut audio) => {
                        audio.set_volume(3.0);
                        audio.play(ctx)?;
                        self.current_audio = Some(audio);
                    },
                    Err(e) => println!("Failed to load audio {}: {}", audio_path, e)
                }
            }

                // Update current_character_images based on displayed_characters
                if let Some(displayed_chars) = &current_dialogue.displayed_characters {
                    let mut new_images = HashMap::new();
                    for character in displayed_chars {
                        // Try to get from preloaded images first
                        if let Some(image) = self.preloaded_images.get(&character.image_path) {
                            new_images.insert(character.image_path.clone(), image.clone());
                        } else {
                            // If not preloaded, add to queue for future loading
                            match Image::from_path(ctx, &character.image_path) {
                                Ok(image) => {
                                    new_images.insert(character.image_path.clone(), image.clone());
                                    self.preloaded_images.insert(character.image_path.clone(), image);
                                },
                                Err(e) => println!("Failed to load image {}: {}", character.image_path, e)
                            }
                        }
                    }
                    self.current_character_images = Some(new_images);
                } else {
                    // If no displayed characters, clear the images
                    self.current_character_images = None;
                }



            }
        }

        Ok(())
    }


    pub fn skip_to_last_dialogue(&mut self, player: &mut Player) {
        while self.current_dialogue_index < self.current_dialogue_sequence.as_ref().unwrap().dialogues.len() - 1 {
            let current_dialogue = &self.current_dialogue_sequence.as_ref().unwrap().dialogues[self.current_dialogue_index];

            if let Some(new_location) = &current_dialogue.new_location {
                self.updated_location = Some(new_location.clone());
            }
            if let Some(new_building) = &current_dialogue.new_building {
                self.updated_building = Some(new_building.clone());
            }
            self.updated_time = Some(current_dialogue.time);
            player.time = current_dialogue.time;

            if let Some(choice_dialogue) = &current_dialogue.choice_menu {
                let choice = choice_dialogue.choices[rand::thread_rng().gen_range(0..choice_dialogue.choices.len())].clone();
                for consequence in choice.consequences {
                    if self.consequences_rewards.is_none() {
                        self.consequences_rewards = Some(Vec::new());
                    }
                    self.consequences_rewards.as_mut().unwrap().push(consequence);
                }
            }


            if current_dialogue.name_change.is_some() {
                self.changing_name = true;
                return;
            }


            self.current_dialogue_index += 1;
        }

        
        self.current_dialogue_index = self.current_dialogue_sequence.as_ref().unwrap().dialogues.len() - 1;
    }
    
}




impl GameState for DialogueState {
    fn update(&mut self, ctx: &mut Context, player: &mut Player) -> GameResult {
        self.dirty = false;
        
        if self.changing_name {
            self.input_time += ctx.time.delta().as_secs_f32();
            if self.input_time > 1.0 {
                self.input_time = 0.0;
            } else {
                return Ok(());
            }
        } else {
            self.input_time = 0.0;
        }

        if self.changing_name && self.input_time < 0.5 && !self.display_input_cursor {
            self.display_input_cursor = true;
            self.dirty = true;
        } else if self.changing_name && self.display_input_cursor {
            self.display_input_cursor = false;
            self.dirty = true;
        }
        


        
        if  self.dev_mode {
            self.update_current_dialogue(ctx)?;
        }

        // Process UI change request - reset location/building flags after they've been used
        if self.updated_location.is_some() || self.updated_building.is_some() {
            // The request_ui_change method will be called after this update
            // We'll reset these values in the next frame
            self.updated_location = None;
            self.updated_building = None;
        }
        

        // Always try to preload images for the current position
        if let Some(dialogue_sequence) = &self.current_dialogue_sequence {
            self.preload_images(ctx, self.current_dialogue_index)?;
        }

        // Process a few images from the queue each frame
        let images_per_frame = 5;
        for _ in 0..images_per_frame {
            if let Some(image_path) = self.image_load_queue.pop() {
                let formatted_path = format!("resources/{}", image_path);
                let path = Path::new(&formatted_path);
                if path.exists() {
                    match Image::from_path(ctx, &image_path) {
                        Ok(image) => {
                            self.preloaded_images.insert(image_path, image);
                        }
                        Err(e) => {
                           println!("Failed to load image in fn update {}: {}", image_path, e);
                        }
                    }
                } else {
                   println!("Image {} does not exist in fn update", image_path);
                }
            }
        }

        while self.preloaded_images.len() > MAX_CACHED_IMAGES {
            if let Some((oldest_key, _)) = self.preloaded_images.iter().next().map(|(k, v)| (k.clone(), v)) {
                self.preloaded_images.remove(&oldest_key);
            }
        }


        let window_size = ctx.gfx.window().inner_size();
        let window_width = window_size.width as f32;
        let window_height = window_size.height as f32;
        let (viewport_width, viewport_height, offset_x, offset_y) = 
            self.get_scaled_dimensions(window_width, window_height);


        let mut current_displayed_characters = Vec::new();
        if let (Some(dialogue_sequence), Some(character_images)) = (&self.current_dialogue_sequence, &self.current_character_images) {
            let current_dialogue = &dialogue_sequence.dialogues[self.current_dialogue_index];
            
            if let Some(displayed_chars) = &current_dialogue.displayed_characters {
                // Split characters into left and right side groups
                let (left_chars, right_chars): (Vec<_>, Vec<_>) = displayed_chars.iter()
                    .partition(|c| !c.mirrored);

                // For single character, display in center
                if displayed_chars.len() == 1 {
                    let character = &displayed_chars[0];
                    if let Some(image) = character_images.get(&character.image_path) {
                        let image_width = image.width() as f32;
                        let image_height = image.height() as f32;
                        
                        // Calculate target height (85% of viewport height)
                        let target_height = viewport_height * 0.85;
                        let image_scale = target_height / image_height;
                        let scaled_width = image_width * image_scale;
                        let scaled_height = image_height * image_scale;
                
                        // Center position
                        let x = offset_x + (viewport_width - scaled_width) / 2.0;
                        let y = offset_y + viewport_height - scaled_height;

                        let mut fading = None;


                        
                        if self.last_displayed_characters_fading.is_some() {
                            if let Some(last_characters) = &self.last_displayed_characters {
                                if let Some(old_character) = last_characters.iter().find(|c| c.name == character.name && c.emotion != character.emotion) {
                                    fading = Some(self.last_displayed_characters_fading.unwrap());
                                    current_displayed_characters.push(CurrentDisplayedCharacter {
                                        character: old_character.clone(),
                                        x_position: x,
                                        y_position: y,
                                        fading: Some(1.0 - fading.unwrap()),
                                        image_scale: image_scale,
                                    });
                                }
                            }
                        }
                        

                        current_displayed_characters.push(CurrentDisplayedCharacter {
                            character: character.clone(),
                            x_position: x,
                            y_position:y,
                            fading: fading,
                            image_scale: image_scale,
                        });


                    }
                } else {
                    
                    // Handle left side characters
                    if !left_chars.is_empty() {
                        let spacing = viewport_width * 0.4 / left_chars.len() as f32; // Use 40% of viewport for left side
                        for (i, character) in left_chars.iter().enumerate() {
                            if let Some(image) = character_images.get(&character.image_path) {
                                let image_width = image.width() as f32;
                                let image_height = image.height() as f32;
                                let target_height = viewport_height * 0.85;
                                let image_scale = target_height / image_height;
                                let scaled_width = image_width * image_scale;
                                let scaled_height = image_height * image_scale;
                
                                let x = offset_x + (i as f32 * spacing);
                                let y = offset_y + viewport_height - scaled_height;

                                let mut fading = None;
                                



                                if self.last_displayed_characters_fading.is_some() {
                                    if let Some(last_characters) = &self.last_displayed_characters {
                                        if let Some(old_character) = last_characters.iter().find(|c| c.name == character.name && c.emotion != character.emotion) {
                                            fading = Some(self.last_displayed_characters_fading.unwrap());
                                            current_displayed_characters.push(CurrentDisplayedCharacter {
                                                character: old_character.clone(),
                                                x_position: x,
                                                y_position: y,
                                                fading: Some(1.0 - fading.unwrap()),
                                                image_scale: image_scale,
                                            });
                                        }
                                    }
                                }

                                current_displayed_characters.push(CurrentDisplayedCharacter {
                                    character: (*character).clone(),  // Dereference before cloning
                                    x_position: x,
                                    y_position:y,
                                    fading: fading,
                                    image_scale: image_scale,
                                });


                            }
                        }
                    }

                    // Handle right side characters
                    if !right_chars.is_empty() {
                        let spacing = viewport_width * 0.4 / right_chars.len() as f32; // Use 40% of viewport for right side
                        for (i, character) in right_chars.iter().enumerate() {
                            if let Some(image) = character_images.get(&character.image_path) {
                                let image_width = image.width() as f32;
                                let image_height = image.height() as f32;
                                let target_height = viewport_height * 0.85;
                                let image_scale = target_height / image_height;
                                let scaled_width = image_width * image_scale;
                                let scaled_height = image_height * image_scale;
                
                                // FIXED: Position characters from right to left in the same order they're listed
                                // i=0 should be the rightmost character, i=1 the next one to the left, etc.
                                let x = offset_x + viewport_width - scaled_width - ((right_chars.len() - 1 - i) as f32 * spacing);
                                let y = offset_y + viewport_height - scaled_height;
                                

                                let mut fading = None;





                                if self.last_displayed_characters_fading.is_some() {
                                    if let Some(last_characters) = &self.last_displayed_characters {
                                        if let Some(old_character) = last_characters.iter().find(|c| c.name == character.name && c.emotion != character.emotion) {
                                            fading = Some(self.last_displayed_characters_fading.unwrap());
                                            current_displayed_characters.push(CurrentDisplayedCharacter {
                                                character: old_character.clone(),
                                                x_position: x + scaled_width,
                                                y_position: y,
                                                fading: Some(1.0 - fading.unwrap()),
                                                image_scale: image_scale,
                                            });
                                        }
                                    }
                                }

                                current_displayed_characters.push(CurrentDisplayedCharacter {
                                    character: (*character).clone(),  // Dereference before cloning
                                    x_position: x + scaled_width,
                                    y_position:y,
                                    fading: fading,
                                    image_scale: image_scale,
                                });



                            }
                        }
                    }
                }

            }
        }





        if self.last_displayed_characters_fading.is_some() {
            if self.last_displayed_characters_fading.unwrap() < 1.0 {
                self.last_displayed_characters_fading = Some(self.last_displayed_characters_fading.unwrap() + 0.01);
            } else {
                self.last_displayed_characters_fading = None;
            }
        }

        self.current_displayed_characters = Some(current_displayed_characters);



        
        Ok(())
    }

    fn draw(&mut self, ctx: &mut Context, canvas: &mut graphics::Canvas, image_cache: &mut HashMap<String, Image>, player: &mut Player) -> GameResult {
        


        if let Some(background) = &self.background {
            println!("Attempting to draw background: {}", background);
            let background_path = format!("/backgrounds/{}.webp", background);
            let background_image = if let Some(preloaded) = self.preloaded_images.get(background) {
                println!("Using preloaded background image");
                preloaded
            } else {
                println!("Background not preloaded, attempting to load from path");
                match Image::from_path(ctx, &background_path) {
                    Ok(img) => {
                        println!("Successfully loaded background image");
                        self.preloaded_images.insert(background.clone(), img);
                        self.preloaded_images.get(background).unwrap()
                    },
                    Err(e) => {
                        println!("Failed to load background image {}: {}", background_path, e);
                        return Ok(())
                    }
                }
            };
            println!("Drawing background image");
            canvas.draw(background_image, DrawParam::default());
        }


        // Get window size
        let window_size = ctx.gfx.window().inner_size();
        let window_width = window_size.width as f32;
        let window_height = window_size.height as f32;
        
        // Calculate viewport dimensions and offsets
        let (viewport_width, viewport_height, offset_x, offset_y) = 
            self.get_scaled_dimensions(window_width, window_height);
        let scale_x = viewport_width / BACKGROUND_WIDTH as f32;
        let scale_y = viewport_height / BACKGROUND_HEIGHT as f32;

        self.draw_scene_image = false;
        // Draw scene image if present
        if let Some(dialogue_sequence) = &self.current_dialogue_sequence {
            let current_dialogue: &Dialogue = &dialogue_sequence.dialogues[self.current_dialogue_index];
            if let Some(scene_image_path) = &current_dialogue.scene_image {
                // Try to get from preloaded images first
              //  println!("scene_image_path drawing: {:?}", scene_image_path);
                let scene_image = if let Some(preloaded) = self.preloaded_images.get(scene_image_path) {
                    preloaded
                } else {
                    // Load directly if not preloaded
                    match Image::from_path(ctx, scene_image_path) {
                        Ok(img) => {
                            self.preloaded_images.insert(scene_image_path.clone(), img);
                            self.preloaded_images.get(scene_image_path).unwrap()
                        },
                        Err(error) => {
                            return Ok(());
                        }
                    }
                };

                let scene_scale_x = viewport_width / scene_image.width() as f32;
                let scene_scale_y = viewport_height / scene_image.height() as f32;

                canvas.draw(scene_image, DrawParam::default()
                    .scale([scene_scale_x, scene_scale_y])
                    .dest([offset_x, offset_y]));

                self.draw_scene_image = true;
              //  println!("draw_scene_image in dialogue.rs: {:?}", self.draw_scene_image);
                
            }

        
        }



        // draw characters
        if let Some(current_displayed_characters) = &self.current_displayed_characters {
            if current_displayed_characters.len() == 1 {
                  let character = &current_displayed_characters[0];
                    if let Some(image) = self.preloaded_images.get(&character.character.image_path) {
                        let image_width = image.width() as f32;
                        let image_height = image.height() as f32;
                        
                        // Calculate target height (85% of viewport height)
                        let target_height = viewport_height * 0.85;
                        let image_scale = target_height / image_height;
                        let scaled_width = image_width * image_scale;
                        let scaled_height = image_height * image_scale;
                
                        // Center position
                        let x = offset_x + (viewport_width - scaled_width) / 2.0;
                        let y = offset_y + viewport_height - scaled_height;
                        
                        let draw_param = DrawParam::default()
                            .scale([
                                if character.character.mirrored { -image_scale } else { image_scale },
                                image_scale
                            ])
                            .dest([
                                if character.character.mirrored { x + scaled_width } else { x },
                                y
                            ])
                            .color([1.0, 1.0, 1.0, character.fading.unwrap_or(1.0)]);
                        
                        canvas.draw(image, draw_param);
                    }
            } else {
                for character in current_displayed_characters {
                    // println!("drawing character: {:?}", character.character.image_path);
                    if let Some(image) = self.preloaded_images.get(&character.character.image_path) {
                        canvas.draw(image, DrawParam::default()
                        .scale([if character.character.mirrored { -character.image_scale } else { character.image_scale }, character.image_scale])
                        .dest([character.x_position, character.y_position])
                        .color([1.0, 1.0, 1.0, character.fading.unwrap_or(1.0)]));
                    
                    } else {
                        // println!("character not found: {:?}", character.character.image_path);
                    }
                }
            }
        }




        // Draw dialogue box (adjust position based on viewport)
        if let Some(dialogue_sequence) = &self.current_dialogue_sequence {
            let current_dialogue = &dialogue_sequence.dialogues[self.current_dialogue_index];

            // Get character color
            let color = check_color(&current_dialogue.name, &player.character_stats);
            let character_color = graphics::Color::from_rgba(
                color[0] as u8,
                color[1] as u8,
                color[2] as u8,
                100.0 as u8
            );

            // Check if we have a choice menu
            if let Some(choice_menu) = &current_dialogue.choice_menu {
                // Draw choice options instead of normal dialogue
                let choices = &choice_menu.choices;
                let choice_height = 50.0;
                let total_height = choices.len() as f32 * (choice_height + 10.0); // 10px spacing
                let start_y = offset_y + (viewport_height - total_height) / 2.0;

                for (i, choice) in choices.iter().enumerate() {
                    let choice_y = start_y + i as f32 * (choice_height + 10.0);
                    
                    // Draw choice background
                    let choice_box = graphics::Mesh::new_rectangle(
                        ctx,
                        graphics::DrawMode::fill(),
                        graphics::Rect::new(
                            offset_x + 100.0,
                            choice_y,
                            viewport_width - 200.0,
                            choice_height
                        ),
                        graphics::Color::from_rgba(0, 0, 0, 200),
                    )?;
                    canvas.draw(&choice_box, DrawParam::default());

                    // Draw choice text
                    let text = graphics::Text::new(graphics::TextFragment::new(&choice.choice_dialogue.text).scale(20.0));
                    canvas.draw(&text, DrawParam::default()
                        .dest([offset_x + 120.0, choice_y + 15.0]));
                }
            } else if current_dialogue.text != "" {
                
                // Calculate dialogue box dimensions
                let dialogue_height = viewport_height * 0.2; // 25% of viewport height
                let dialogue_y = offset_y + viewport_height - dialogue_height;

                let dialogue_x = -30.0 * scale_x + offset_x; //offset_x;

                // Padding as a percentage of dialogue box height
                let padding_left = viewport_width * 0.04; // 4% of width
                let padding_top_name = 0.0; // 13% of box height for name
                let padding_top_text = dialogue_height * 0.26; // 38% of box height for text

                let rect_box = graphics::Mesh::new_rectangle(
                    ctx,
                    graphics::DrawMode::fill(),
                    graphics::Rect::new(
                        0.0,
                        dialogue_y,
                        window_width,
                        window_height * 0.2
                    ),
                    graphics::Color::from_rgba(0, 0, 0, 50),
                )?;

                let top_rect_box = graphics::Mesh::new_rectangle(
                    ctx,
                    graphics::DrawMode::fill(),
                    graphics::Rect::new(
                        0.0,
                        dialogue_y,
                        window_width,
                        window_height * 0.005
                    ),
                    graphics::Color::from_rgba(255, 255, 255, 200), // character_color,
                )?;

                canvas.draw(&rect_box, DrawParam::default());
                
                canvas.draw(&top_rect_box, DrawParam::default());



                // Calculate font sizes based on viewport height
                let name_font_size = viewport_height * 0.06; // 4% of viewport height
                let text_font_size = viewport_height * 0.03; // 3% of viewport height



                // Format name
                let mut displayed_name: String = if !self.changing_name { replace_displayed_name(&current_dialogue.name, &player) } else { current_dialogue.name.to_string() };
                if self.display_input_cursor && self.changing_name {
                    displayed_name.push('|');
                }

                // Draw character name with stroke
                let name_text = graphics::Text::new(
                    graphics::TextFragment::new(&displayed_name)
                        .scale(name_font_size)
                        .font("acme-regular")
                );
                
                // Draw black stroke for name (offset in 4 directions)
                // Scale stroke size with font size
                let stroke_size = name_font_size * 0.05;
                let stroke_offsets = [
                    (stroke_size, 0.0),
                    (-stroke_size, 0.0), 
                    (0.0, stroke_size),
                    (0.0, -stroke_size),
                    (stroke_size, stroke_size),
                    (-stroke_size, stroke_size),
                    (stroke_size, -stroke_size), 
                    (-stroke_size, -stroke_size)
                ];
                


                    // Draw name stroke and name
                    for (dx, dy) in stroke_offsets.iter() {
                        canvas.draw(&name_text, DrawParam::default()
                            .dest([dialogue_x + padding_left + dx, dialogue_y + padding_top_name + dy])
                            .color(graphics::Color::new(0.0, 0.0, 0.0, 0.8)));
                    }
                    canvas.draw(&name_text, DrawParam::default()
                        .dest([dialogue_x + padding_left, dialogue_y + padding_top_name])
                        .color(character_color));


                    let display_text = replace_text_placeholders(&current_dialogue.text, &player);
                
                    // Define the max width for dialogue text (adjust based on your dialogue box size)
                    let max_text_width = viewport_width - 120.0 * scale_x; // 30px padding on each side
                    
                    // Create text with appropriate wrapping
                    let mut text = graphics::Text::new(
                        graphics::TextFragment::new(display_text)
                            .scale(text_font_size)
                    );
                    let text = text.set_bounds([max_text_width, f32::INFINITY])
                     .set_layout(graphics::TextLayout::top_left());
                    
                    
                    // Draw black stroke for dialogue text (smaller offset)
                    let stroke_size = text_font_size * 0.05;
                    let dialogue_stroke_offsets = [
                        (stroke_size, 0.0),
                        (-stroke_size, 0.0), 
                        (0.0, stroke_size),
                        (0.0, -stroke_size),
                        (stroke_size, stroke_size),
                        (-stroke_size, stroke_size),
                        (stroke_size, -stroke_size), 
                        (-stroke_size, -stroke_size)
                    ];

                    // Draw dialogue text stroke and text
                    for (dx, dy) in dialogue_stroke_offsets.iter() {
                        canvas.draw(text, DrawParam::default()
                            .dest([dialogue_x + padding_left + dx, dialogue_y + padding_top_text + dy])
                            .color(graphics::Color::BLACK));
                    }
                    canvas.draw(text, DrawParam::default()
                        .dest([dialogue_x + padding_left, dialogue_y + padding_top_text]));

    
            }
        }

        
        // Draw dev mode info if enabled
        if  self.dev_mode {
            if let Some(dialogue_sequence) = &self.current_dialogue_sequence {
                let current_dialogue = &dialogue_sequence.dialogues[self.current_dialogue_index];
                let dev_info = format!(
                    "DEV MODE - Scale: {:.2} | Offset: ({:.1}, {:.1})",
                    current_dialogue.image_scale,
                    current_dialogue.image_offset_x,
                    current_dialogue.image_offset_y
                );
                let dev_text = graphics::Text::new(dev_info);
                canvas.draw(&dev_text, DrawParam::default().dest([10.0, 10.0]));
            }
        }

        // Draw buttons at the bottom of the screen
        let button_width = 250.0 * scale_x;
        let button_height = 70.0 * scale_y;
        let button_spacing = 10.0 * scale_x;
        let total_button_width = self.buttons.len() as f32 * (button_width + button_spacing) - button_spacing;
        let start_x = offset_x + (viewport_width - total_button_width) / 2.0;
        let button_y = offset_y + viewport_height - button_height - (20.0 * scale_y);

        for (i, button) in self.buttons.iter_mut().enumerate() {
            let button_x = start_x + i as f32 * (button_width + button_spacing);
            button.rect.x = button_x;
            button.rect.y = button_y;
            button.rect.w = button_width;
            button.rect.h = button_height;

            let button_mesh_color = if button.hovered {
                graphics::Color::from_rgba(70, 70, 70, 255)
            } else {
                graphics::Color::from_rgba(50, 50, 50, 200)
            };

            let button_mesh = graphics::Mesh::new_rectangle(
                ctx,
                graphics::DrawMode::fill(),
                button.rect,
                button_mesh_color,
            )?;
            canvas.draw(&button_mesh, DrawParam::default());

            let text = graphics::Text::new(graphics::TextFragment::new(&button.text).scale(40.0 * scale_y));
            let text_dims = text.dimensions(ctx).unwrap();
            canvas.draw(&text, DrawParam::default()
                .dest([
                    button_x + (button.rect.w - text_dims.w) / 2.0,
                    button_y + (button.rect.h - text_dims.h) / 2.0,
                ]));
        }

        Ok(())
    }

    fn mouse_motion_event(
            &mut self,
            ctx: &mut Context,
            x: f32,
            y: f32,
            dx: f32,
            dy: f32,
        ) -> GameResult {
        

        for btn in &mut self.buttons {
            if btn.rect.contains([x, y]) {
                btn.hovered = true;
            } else {
                btn.hovered = false;
            }
        }

        Ok(())

    }
    fn key_up_event(&mut self, ctx: &mut Context, input: KeyInput) -> GameResult {
        Ok(())
    }

    fn key_down_event(&mut self, ctx: &mut Context, input: KeyInput, _repeated: bool,  player: &mut Player) -> GameResult {
        match input.keycode {
            Some(KeyCode::Space) => {
                // Only advance if current dialogue is not a choice menu
                if let Some(dialogue_sequence) = &self.current_dialogue_sequence {
                    let current_dialogue = &dialogue_sequence.dialogues[self.current_dialogue_index];
                    if current_dialogue.choice_menu.is_none(){
                        println!("advancing dialogue");

                        if current_dialogue.name_change.is_some() && current_dialogue.name == "" {
                            return Ok(());
                        }

                        self.advance_dialogue(ctx, player)?;
                    }
                }
            },
            Some(KeyCode::Return) => {
                // Only advance if current dialogue is not a choice menu
                if let Some(dialogue_sequence) = &self.current_dialogue_sequence {
                    let current_dialogue = &dialogue_sequence.dialogues[self.current_dialogue_index];
                    if current_dialogue.choice_menu.is_none() {
                        
                        if current_dialogue.name_change.is_some() && current_dialogue.name == "" {
                            return Ok(());
                        }

                        println!("advancing dialogue");
                        self.advance_dialogue(ctx, player)?;
                    }
                }
            },
            _ => {}
        }
        Ok(())
    }

    fn mouse_button_down_event(
        &mut self,
        ctx: &mut Context,
        button: event::MouseButton,
        x: f32,
        y: f32,
        player: &mut Player,
    ) -> GameResult {
        let window_size = ctx.gfx.window().inner_size();
        let (viewport_width, viewport_height, offset_x, offset_y) = 
            self.get_scaled_dimensions(window_size.width as f32, window_size.height as f32);

        // Check button clicks (always available)
        for btn in &self.buttons {
            if btn.rect.contains([x, y]) {
                match btn.action {
                    ButtonAction::Back => self.go_back_dialogue(ctx, player)?,
                    ButtonAction::Save => { /* TODO: Implement save functionality */ },
                    ButtonAction::Skip => self.skip_to_last_dialogue(player),
                }
                return Ok(());
            }
        }



        if let Some(dialogue_sequence) = &self.current_dialogue_sequence {
            let current_dialogue = &dialogue_sequence.dialogues[self.current_dialogue_index];
            
            if let Some(choice_menu) = &current_dialogue.choice_menu {
                let choices = &choice_menu.choices;
                let choice_height = 50.0;
                let total_height = choices.len() as f32 * (choice_height + 10.0);
                let start_y = (ctx.gfx.window().inner_size().height as f32 - total_height) / 2.0;
    
                // Check if click is on a choice
                for (i, choice) in choices.iter().enumerate() {
                    let choice_y = start_y + i as f32 * (choice_height + 10.0);
                    let choice_rect = graphics::Rect::new(
                        100.0,
                        choice_y,
                        ctx.gfx.window().inner_size().width as f32 - 200.0,
                        choice_height
                    );
    
                    if choice_rect.contains([x, y]) {
                        let selected_choice = choice_menu.choices[i].clone();
                        
                        if let Some(dialogue_sequence) = &mut self.current_dialogue_sequence {
                            let mut new_dialogues = Vec::new();
                            new_dialogues.push(selected_choice.choice_dialogue.clone());
                            new_dialogues.push(selected_choice.response_dialogue);
                            new_dialogues.extend(dialogue_sequence.dialogues[self.current_dialogue_index + 1..].to_vec());
                            dialogue_sequence.dialogues = new_dialogues;
                            
                            // Reset to show the choice dialogue and update the character image
                            self.current_dialogue_index = 0;
                            let choice_dialogue = &dialogue_sequence.dialogues[0];
                            self.dialogue = Some(choice_dialogue.text.clone());
                            
                            // Update character images for the choice dialogue
                            if let Some(displayed_chars) = &choice_dialogue.displayed_characters {
                                let mut new_images = HashMap::new();
                                for character in displayed_chars {
                                    // Try to get from preloaded images first
                                    if let Some(image) = self.preloaded_images.get(&character.image_path) {
                                        new_images.insert(character.image_path.clone(), image.clone());
                                    } else {
                                        // If not preloaded, load directly
                                        match Image::from_path(ctx, &character.image_path) {
                                            Ok(image) => {
                                                new_images.insert(character.image_path.clone(), image);
                                            },
                                            Err(e) => println!("Failed to load image {}: {}", character.image_path, e)
                                        }
                                    }
                                }
                                self.current_character_images = Some(new_images);
                            } else {
                                self.current_character_images = None;
                            }
                            
                            // Handle consequences
                            for consequence in selected_choice.consequences {
                                if self.consequences_rewards.is_none() {
                                    self.consequences_rewards = Some(Vec::new());
                                }
                                self.consequences_rewards.as_mut().unwrap().push(consequence);
                                println!("consequences: {:?}", self.consequences_rewards);
                            }
                        }
                        return Ok(());
                    }
                }
            } else {
                if current_dialogue.name_change.is_some() && current_dialogue.name == "" {
                    return Ok(());
                }
                self.advance_dialogue(ctx, player)?;
            }
        }


        Ok(())
    }

    fn text_input_event(&mut self, _ctx: &mut Context, character: char) -> GameResult {

        if self.changing_name && self.current_dialogue_sequence.is_some() {
            let dialogue_seq = self.current_dialogue_sequence.as_mut().unwrap();
            let name = &mut dialogue_seq.dialogues[self.current_dialogue_index].name;

            if character == '\r' || character == '\n' {
                return Ok(());
            }

            if character == '\u{8}' || character == '\u{7f}' {
                // Handle backspace/delete
                name.pop();
            } else {
                name.push(character);
            }
        }

            
            
        Ok(())


        
    }

    
    fn next_state(&self) -> Option<GameStateType> {
        // Add your state transition logic here
        // For example:
        if self.should_transition_to_world && self.final_time.is_none() {
            Some(GameStateType::World)
        } else {
            None
        }
    }


    fn as_any(&self) -> &dyn Any {
        self
    }

    fn request_ui_change(&mut self) -> Option<UIChange> {
        let movie_scenes = self.movie_scenes.take(); // Use take() to get and clear the value

  
        

        Some(UIChange {
            display_message: None,
            offsets: None,
            sleep_time: None,
            updated_location_building: if self.updated_location.is_some() || self.updated_building.is_some() {
                Some((
                    self.updated_location.clone()?,
                    self.updated_building.clone()?,
                    self.updated_time.clone()?,
                ))
            } else {
                None
            },
            movie_scenes_to_cache: movie_scenes,
            play_movie_from_cache: self.play_movie_scene.take(),
            stop_playing_movie: self.stop_playing_movie,
            dirty: self.dirty,
            music_change: self.music_change.take(),
        })
    }
}



fn parse_dialogue(parts: &Vec<&str>, player: &Player, dialogue_path: &str, displayed_characters: &mut Vec<DisplayedCharacter>,
     alt_outfits: &HashMap<String, String>, new_location: &Option<String>, new_building: &Option<String>, time: u8, background: Option<String>,
     movie_scenes: &mut Vec<MoviePlaying>) -> Dialogue {
    // Reconstruct the dialogue text which might contain spaces

    if parts[0].to_string() == "$movie" {
        return parse_movie_dialogue(parts, dialogue_path, player, new_location, new_building, time, background.clone(), movie_scenes);
    } else if parts[0].to_string() == "$scene" {
        return parse_scene_dialogue(parts, dialogue_path, player, new_location, new_building, time, background.clone());
    } else {
        // Check if the text is enclosed in quotation marks
        let mut text_parts = Vec::new();
        let mut in_quotes = false;
        let mut i = 2; // Start after character name and emotion
        
        while i < parts.len() {
            let part = parts[i];
            
            // Check for opening quote
            if !in_quotes && part.starts_with("\"") {
                in_quotes = true;
                text_parts.push(part);
            }
            // Check for closing quote
            else if in_quotes && part.ends_with("\"") {
                text_parts.push(part);
                in_quotes = false;
                i += 1; // Move past the closing quote
                break;
            }
            // Part of the quoted text
            else if in_quotes {
                text_parts.push(part);
            }
            // Not in quotes and not starting a quote, must be parameters
            else if part.ends_with(".wav") || part.ends_with(".mp3") || part.parse::<f32>().is_ok() {
                break;
            }
            // Single word with no quotes
            else {
                text_parts.push(part);
            }
            
            i += 1;
        }

        let text = if !text_parts.is_empty() {
            text_parts.join(" ").trim_matches('"').to_string()
        } else {
            "...".to_string()
        };



        // Get the remaining parts after the text
        let remaining_parts: Vec<&str> = if i < parts.len() {
            parts[i..].iter().copied().collect()
        } else {
            Vec::new()
        };

        // Get audio file (part that ends with .wav)
        let audio_path = parse_audio_path(&remaining_parts, dialogue_path);

        // Get numerical parts (excluding the audio file)
        let num_parts: Vec<&str> = remaining_parts.iter()
            .filter(|&&s| !s.ends_with(".wav") && !s.ends_with(".mp3"))
            .copied()
            .collect();

        adjust_single_displayed_character(displayed_characters, &parts[0].to_string().to_lowercase(), &parts[1], alt_outfits);

        Dialogue {
            name: if parts[0].to_string().to_lowercase() == "none" { "".to_string() } else { parts[0].to_string().to_lowercase() },
            character_emotion: parts[1].to_string(),
            text,
            image_scale: num_parts.get(0).and_then(|s| s.parse().ok()).unwrap_or(1.0),
            image_offset_x: num_parts.get(1).and_then(|s| s.parse().ok()).unwrap_or(0.0),
            image_offset_y: num_parts.get(2).and_then(|s| s.parse().ok()).unwrap_or(0.0),
            choice_menu: None,
            scene_image: None,
            audio: audio_path,
            displayed_characters: Some(displayed_characters.to_vec()),
            new_location: new_location.clone(),
            new_building: new_building.clone(),
            time,
            movie_scene: None,
            background: background.clone(),
            name_change: None,
            music_change: None,
        }
    }
}

// example of a scene dialogue line:
// $scene rainy_new_york_day rose "This is where he was born. Our hero. My hero..." 0.wav
fn parse_scene_dialogue(parts: &Vec<&str>, dialogue_path: &str, player: &Player, new_location: &Option<String>, new_building: &Option<String>, time: u8, background: Option<String>) -> Dialogue {
    if parts.len() > 2 {
        let name = parts[2];
        
        // Get text parts starting from index 3 (after $scene, scene_name, and character_name)
        let text_parts: Vec<&str> = parts[3..].iter()
            .take_while(|s| !s.ends_with(".wav") && !s.ends_with(".mp3"))
            .map(|&s| s)
            .collect();
            
        let text = if !text_parts.is_empty() {
            text_parts.join(" ").trim_matches('"').to_string()
        } else {
            "...".to_string()
        };
        
        // Replace [names]
        // Update scene image path construction
        let scene_image = parts[1];

        let scene_image_path = format!("/scenes/{}.webp", scene_image);
        println!("scene_image_path: {:?}", scene_image_path);

        
        // Get audio file (last part that ends with .wav)
        let audio_path = parse_audio_path(&parts, dialogue_path);


       
        Dialogue {
            text,
            name: if name.to_string().to_lowercase() == "none" { "".to_string() } else { name.to_string().to_lowercase() },
            character_emotion: "none".to_string(),
            image_scale: 1.0,
            image_offset_x: 0.0,
            image_offset_y: 0.0,
            choice_menu: None,
            scene_image: Some(scene_image_path),
            audio: audio_path,
            displayed_characters: None,
            new_location: new_location.clone(),
            new_building: new_building.clone(),
            time,
            movie_scene: None,
            background: background.clone(),
            name_change: None,
            music_change: None,

        }
    } else {
        // Update scene image path construction in the else block too
        let scene_image = parts[1];

        let scene_image_path = format!("/scenes/{}.webp", scene_image);
        
        Dialogue {
            text: "".to_string(),
            name: "".to_string(),
            character_emotion: "".to_string(),
            image_scale: 1.0,
            image_offset_x: 0.0,
            image_offset_y: 0.0,
            choice_menu: None,
            scene_image: Some(scene_image_path),
            audio: None,
            displayed_characters: None,
            new_location: new_location.clone(),
            new_building: new_building.clone(),
            time,
            movie_scene: None,
            background: background.clone(),
            name_change: None,
            music_change: None,
        }
    }
}

fn parse_scene_change_name(parts: &Vec<&str>, dialogue_path: &str, player: &Player, new_location: &Option<String>, new_building: &Option<String>, time: u8, background: Option<String>) -> Dialogue {
    if parts.len() > 2 {
        let name = parts[2];
        
        // Get text parts starting from index 3 (after $scene, scene_name, and character_name)
        let text_parts: Vec<&str> = parts[3..].iter()
            .take_while(|s| !s.ends_with(".wav") && !s.ends_with(".mp3"))
            .map(|&s| s)
            .collect();
            
        let text = if !text_parts.is_empty() {
            text_parts.join(" ").trim_matches('"').to_string()
        } else {
            "...".to_string()
        };
        
        // Replace [names]

        // Update scene image path construction
        let scene_image = parts[1];

        let scene_image_path = format!("/scenes/{}.webp", scene_image);
        println!("scene_image_path: {:?}", scene_image_path);

        
        // Get audio file (last part that ends with .wav)
        let audio_path = parse_audio_path(&parts, dialogue_path);


       
        Dialogue {
            text,
            name: "".to_string(),
            character_emotion: "none".to_string(),
            image_scale: 1.0,
            image_offset_x: 0.0,
            image_offset_y: 0.0,
            choice_menu: None,
            scene_image: Some(scene_image_path),
            audio: audio_path,
            displayed_characters: None,
            new_location: new_location.clone(),
            new_building: new_building.clone(),
            time,
            movie_scene: None,
            background: background.clone(),
            name_change: Some(name.to_string()),
            music_change: None,
        }
    } else {
        // Update scene image path construction in the else block too
        let scene_image = parts[1];

        let scene_image_path = format!("/scenes/{}.webp", scene_image);
        
        Dialogue {
            text: "".to_string(),
            name: "".to_string(),
            character_emotion: "".to_string(),
            image_scale: 1.0,
            image_offset_x: 0.0,
            image_offset_y: 0.0,
            choice_menu: None,
            scene_image: Some(scene_image_path),
            audio: None,
            displayed_characters: None,
            new_location: new_location.clone(),
            new_building: new_building.clone(),
            time,
            movie_scene: None,
            background: background.clone(),
            name_change: None,
            music_change: None,
        }
    }
}

fn parse_movie_dialogue(parts: &Vec<&str>, dialogue_path: &str, player: &Player, new_location: &Option<String>, new_building: &Option<String>, time: u8, background: Option<String>, movie_scenes: &mut Vec<MoviePlaying>) -> Dialogue {
    let mut double_loop_movie = false;
    let mut used_parts = parts.clone();
    for part in parts {
        if part == &"$loop" {
            double_loop_movie = true;
            if let Some(idx) = parts.iter().position(|&p| p == *part) {
                used_parts.remove(idx);
            }
            println!("Double loop movie detected");
        }
    }   
    
    if parts.len() > 2 {
        let name = parts[2];
        
        // Get text parts starting from index 3 (after $scene, scene_name, and character_name)
        let text_parts: Vec<&str> = used_parts[3..].iter()
            .take_while(|s| !s.ends_with(".wav") && !s.ends_with(".mp3"))
            .map(|&s| s)
            .collect();
            
        let text = if !text_parts.is_empty() {
            text_parts.join(" ").trim_matches('"').to_string()
        } else {
            "...".to_string()
        };
        


        // Update scene image path construction
        let scene_image = parts[1];

        let movie_path = format!("/movies/{}.webm", scene_image);


        movie_scenes.push(MoviePlaying {
                movie_paths: vec![movie_path],
                movie_index: 0,
                double_loop_movie: double_loop_movie,
                fading_into_movie: None,
                fading_alpha: 0.0,
                movie_display_type: crate::MovieDisplayType::Fullscreen,
            });

        // Get audio file (last part that ends with .wav)
        let audio_path = parse_audio_path(&parts, dialogue_path);


       
        Dialogue {
            text,
            name: if name.to_string().to_lowercase() == "none" { "".to_string() } else { name.to_string().to_lowercase() },
            character_emotion: "none".to_string(),
            image_scale: 1.0,
            image_offset_x: 0.0,
            image_offset_y: 0.0,
            choice_menu: None,
            scene_image: None,
            audio: audio_path,
            displayed_characters: None,
            new_location: new_location.clone(),
            new_building: new_building.clone(),
            time,
            movie_scene: Some(movie_scenes.len() - 1),
            background: background.clone(),
            name_change: None,
            music_change: None,
        }
    } else {
        // Update scene image path construction in the else block too
        let scene_image = parts[1];

        let movie_path = format!("/movies/{}.webm", scene_image);

            movie_scenes.push(MoviePlaying {
                movie_paths: vec![movie_path],
                movie_index: 0,
                double_loop_movie: double_loop_movie,
                fading_into_movie: None,
                fading_alpha: 0.0,
                movie_display_type: crate::MovieDisplayType::Fullscreen,
            });


        Dialogue {
            text: "".to_string(),
            name: "".to_string(),
            character_emotion: "".to_string(),
            image_scale: 1.0,
            image_offset_x: 0.0,
            image_offset_y: 0.0,
            choice_menu: None,
            scene_image: None,
            audio: None,
            displayed_characters: None,
            new_location: new_location.clone(),
            new_building: new_building.clone(),
            time,
            movie_scene: Some(movie_scenes.len() - 1),
            background: background.clone(),
            name_change: None,
            music_change: None,
        }
    }
}


fn parse_new_quest_item(parts: &Vec<&str>) -> QuestItem {
    
    let mut quest_item = QuestItem::default();
    let mut i = 0;
    while i < parts.len() {
        match parts[i] {
            "$new_quest_item" => {
                if i + 1 < parts.len() {
                    // Collect all parts between quotes into a single string
                    let mut name = String::new();
                    let mut j = i + 1;
                    
                    // Check if the first part starts with a quote
                    if parts[j].starts_with("\"") {
                        name.push_str(parts[j].trim_matches('"'));
                        j += 1;
                        
                        // Keep adding parts until we find the closing quote
                        while j < parts.len() && !parts[j-1].ends_with("\"") {
                            name.push_str(" ");
                            name.push_str(parts[j].trim_matches('"'));
                            j += 1;
                        }
                        
                        quest_item.quest_item_name = name;
                        i = j;
                        continue;
                    }
                }
                i += 2;
            }
            "$building" => {
                if i + 1 < parts.len() {
                    quest_item.building = parts[i + 1].to_string();
                }
                i += 2;
            }
            "$location" => {
                if i + 1 < parts.len() {
                    quest_item.location = parts[i + 1].to_string();
                }
                i += 2;
            }
            "$time" => {
                if i + 1 < parts.len() {
                    quest_item.time = parts[i + 1].parse().unwrap_or(0);
                }
                i += 2;
            }
            "$activator" => {
                if i + 1 < parts.len() {
                    quest_item.initiator = parts[i + 1].to_string();
                }
                i += 2;
            }
            "$required_item" => {
                if i + 1 < parts.len() {
                    // Collect all parts between quotes into a single string
                    let mut item = String::new();
                    let mut j = i + 1;
                    
                    // Check if the first part starts with a quote
                    if parts[j].starts_with("\"") {
                        item.push_str(parts[j].trim_matches('"'));
                        j += 1;
                        
                        // Keep adding parts until we find the closing quote
                        while j < parts.len() && !parts[j-1].ends_with("\"") {
                            item.push_str(" ");
                            item.push_str(parts[j].trim_matches('"'));
                            j += 1;
                        }
                        
                        // Now that j is pointing to the part after the quoted item name,
                        // get the amount from that position
                        let amount = if j < parts.len() {
                            parts[j].parse().unwrap_or(0)
                        } else {
                            0
                        };
                        
                        if quest_item.item_requirements.is_none() {
                            quest_item.item_requirements = Some(Vec::new());
                        }
                        quest_item.item_requirements.as_mut().unwrap().push(Item {
                            item: item,
                            amount: amount
                        });
                        
                        i = j + 1; // Move past both the item name and amount
                        continue;
                    }
                }
                i += 2; // If we didn't handle it above, just move past the token
            }
            
            _ => i += 1
        }
    }
    println!("quest_item parsed: {:?}", quest_item);
    quest_item
}



fn parse_new_quest(parts: &Vec<&str>) -> Quest {
    let mut quest = Quest::default();
    let mut i = 1;
    
    while i < parts.len() {
        match parts[i] {
            "$character" => {
                if i + 1 < parts.len() {
                    quest.quest_main_character = parts[i + 1].to_string().to_lowercase();
                    i += 2;
                } else {
                    i += 1;
                }
            }
            "$quest_name" => {
                if i + 1 < parts.len() {
                    let mut name = String::new();
                    let mut j = i + 1;
                    
                    // Handle quoted quest names
                    if parts[j].starts_with("\"") {
                        // Remove starting quote
                        name.push_str(parts[j].trim_start_matches('"'));
                        j += 1;
                        
                        // Keep adding parts until we find the closing quote
                        while j < parts.len() && !parts[j-1].ends_with("\"") {
                            name.push_str(" ");
                            name.push_str(parts[j]);
                            j += 1;
                        }
                        
                        // Remove ending quote if present
                        if !name.is_empty() && name.ends_with("\"") {
                            name.pop();
                        }
                        
                        quest.quest_name = name;
                        i = j;
                    } else {
                        quest.quest_name = parts[i + 1].to_string();
                        i += 2;
                    }
                } else {
                    i += 1;
                }
            }
            "$new_quest_item" => {
                let quest_item_parts: Vec<&str> = parts[i..].to_vec();
                let quest_item = parse_new_quest_item(&quest_item_parts);
                quest.quest_item.push(quest_item);
                break;
            }
            _ => i += 1,
        }
    }
    
    quest
}


fn parse_stats(parts: &Vec<&str>, player_stats: &mut PlayerStats) -> () {
    let mut i = 1;
    
    while i + 1 < parts.len() {
        let stat_name = parts[i].to_lowercase();
        let stat_value = parts[i + 1].parse::<i64>().unwrap_or(0);
        
        match stat_name.as_str() {
            "money" => player_stats.money = stat_value,
            // "health" => player_stats.health = stat_value,
            // "energy" => player_stats.energy = stat_value,
            // "intelligence" => player_stats.intelligence = stat_value,
            // "strength" => player_stats.strength = stat_value,
            // "fame" => player_stats.fame = stat_value,
            // "loyalty" => player_stats.loyalty = stat_value,
            // "infamy" => player_stats.infamy = stat_value,
            _ => {} // Skip unknown stats
        }
        
        i += 2; // Move to the next stat-value pair
    }
    
}


fn parse_items(parts: &Vec<&str>, player_item_rewards: &mut Vec<Item>) -> () {
    let mut i = 1;
    while i < parts.len() {
        // Handle quoted item names
        let mut item_name = String::new();
        let mut j = i;
        
        // Check if this part starts with a quote
        if j < parts.len() && parts[j].starts_with("\"") {
            item_name.push_str(parts[j].trim_start_matches('"'));
            j += 1;
            
            // Continue adding parts until we find the closing quote
            while j < parts.len() && !parts[j-1].ends_with("\"") {
                item_name.push_str(" ");
                item_name.push_str(parts[j]);
                j += 1;
            }
            
            // Trim any ending quote from the last part
            if !item_name.is_empty() && item_name.ends_with("\"") {
                item_name = item_name[0..item_name.len()-1].to_string();
            }
        } else {
            // Single word item name without quotes
            item_name = parts[j].to_string();
            j += 1;
        }
        
        // Get quantity
        if j < parts.len() {
            let item_quantity = parts[j].parse::<u32>().unwrap_or(1);
            
            // Check if item already exists, if so update quantity instead of adding new item
            let existing_item = player_item_rewards.iter_mut().find(|item| item.item == item_name);
            
            if let Some(existing_item) = existing_item {
                existing_item.amount += item_quantity as i32;
            } else {
                player_item_rewards.push(Item { 
                    item: item_name, 
                    amount: item_quantity as i32 
                });
            }
            
            i = j + 1;
        } else {
            // No quantity specified, default to 1
            player_item_rewards.push(Item { 
                item: item_name, 
                amount: 1 
            });
            i = j;
        }
    }
}

fn parse_disabled_gateway(parts: &Vec<&str>, disabled_gateways: &mut Vec<DisabledGateway>) -> () {
    let mut disabled_gateway = DisabledGateway::default();
    let mut i = 1; // Start at 1 to skip the first "$disabled_gateway" token
    
    while i < parts.len() {
        if i + 1 >= parts.len() {
            break;
        }
        
        match parts[i] {
            "$building" => {
                disabled_gateway.building = parts[i+1].to_string();
                i += 2;
            },
            "$location" => {
                disabled_gateway.location = parts[i+1].to_string();
                i += 2;
            },
            "$time" => {
                disabled_gateway.time = Some(parts[i+1].parse::<u8>().unwrap_or(0));
                disabled_gateway.any_time_disabled = false;
                i += 2;
            },
            "$gateway" => {
                disabled_gateway.gateway = parts[i+1].to_string();
                i += 2;
            },
            "$any_time" => {
                disabled_gateway.any_time_disabled = parts[i+1].to_lowercase() == "true";
                i += 2;
            },
            "$message" => {
                // Handle quoted messages that might span multiple tokens
                let mut message = String::new();
                let mut j = i + 1;
                
                // If part starts with a quote
                if j < parts.len() && parts[j].starts_with("\"") {
                    message.push_str(parts[j].trim_start_matches('"'));
                    j += 1;
                    
                    // Keep adding parts until we find the closing quote or reach the end
                    while j < parts.len() {
                        message.push_str(" ");
                        
                        // If this part ends with a quote, add it without the quote and break
                        if parts[j].ends_with("\"") {
                            message.push_str(parts[j].trim_end_matches('"'));
                            j += 1;
                            break;
                        } else {
                            message.push_str(parts[j]);
                            j += 1;
                        }
                    }
                } else if j < parts.len() {
                    // Single token message without quotes
                    message = parts[j].to_string();
                    j += 1;
                }
                
                disabled_gateway.message = message;
                i = j;
            },
            "$unlockable_by_item" => {
                if i + 2 < parts.len() {
                    let item_name = parts[i+1].to_string();
                    let item_quantity = parts[i+2].parse::<u32>().unwrap_or(1);
                    disabled_gateway.unlockable_by_item = Some((item_name, item_quantity));
                    i += 3;
                } else {
                    i += 1;
                }
            },
            _ => i += 1,
        }
    }
    
    // Add the configured disabled gateway to the list
    disabled_gateways.push(disabled_gateway);
}


fn parse_enable_gateway(parts: &Vec<&str>, gateways_to_disable: &mut Vec<GatewayToDisable>) -> () {
    let mut gateway_to_disable = GatewayToDisable {
        building: String::new(),
        location: String::new(),
        gateway: String::new(),
    };
    
    let mut i = 1; // Start at 1 to skip the first "$enable_gateway" token
    
    while i < parts.len() {
        if i + 1 >= parts.len() {
            break;
        }
        
        match parts[i] {
            "$building" => {
                gateway_to_disable.building = parts[i+1].to_string();
                i += 2;
            },
            "$location" => {
                gateway_to_disable.location = parts[i+1].to_string();
                i += 2;
            },
            "$gateway" => {
                gateway_to_disable.gateway = parts[i+1].to_string();
                i += 2;
            },
            _ => i += 1,
        }
    }
    
    // Only add the gateway if we have all required fields
    if !gateway_to_disable.building.is_empty() && 
       !gateway_to_disable.location.is_empty() && 
       !gateway_to_disable.gateway.is_empty() {
        gateways_to_disable.push(gateway_to_disable);
    }
}



fn parse_consequences(parts: &Vec<&str>, player: &Player) -> Vec<Consequence> {
    let mut consequences = Vec::new();
    let mut i = 0;
    while i < parts.len() {
        if i + 2 >= parts.len() {
            break;
        }
        consequences.push(Consequence {
            character: parts[i].to_string(),
            stat: parts[i+1].to_string(),
            change: parts[i+2].parse().unwrap_or(0),
        });
        i += 3;
    }
    consequences
}

fn adjust_displayed_characters(old_displayed_characters: &Vec<DisplayedCharacter>, character_parts: &Vec<&str>, alt_outfits: &HashMap<String, String>, speaking_character: Option<&str>, speaking_character_emotion: Option<&str>) -> Vec<DisplayedCharacter> {
    let mut new_displayed_characters = Vec::new();
    let old_len = old_displayed_characters.len();
    let new_len = character_parts.len();
    let mut mirrored = false;
    let mut pos_adjust = 0;
       for (i, part) in character_parts.iter().enumerate() {
        let pos = i as i8;
        if part.to_string() == "$mirror" {
            mirrored = true;
            pos_adjust += 1;
            continue;
        }
        let mut emotion = if speaking_character.is_some() && part.to_string() == speaking_character.unwrap() { speaking_character_emotion.unwrap().to_string() } else { "neutral".to_string() };

        if old_len != 0 {
            // If character exists in old_displayed_characters, use their previous emotion
            if let Some(old_char) = old_displayed_characters.iter().find(|c| c.name == part.to_string()) {
                (emotion) = match (speaking_character, speaking_character_emotion) {
                    (Some(char), Some(emotion)) if part.to_string() == char => {
                        (emotion.to_string())
                    },
                    _ => {
                        (old_char.emotion.to_string())
                    }
                };
            }
        }
        
        new_displayed_characters.push(DisplayedCharacter {
            name: part.to_string(),
            emotion: emotion.clone(), 
            image_path: format!("/characters/{}/{}/{}.webp", 
            part.to_string(), 
            alt_outfits.get(&part.to_string()).map_or("default", |s| s), 
            emotion),
            mirrored: mirrored,
        });
    }
    new_displayed_characters
}

fn adjust_single_displayed_character(displayed_characters: &mut Vec<DisplayedCharacter>, character: &str, emotion: &str, alt_outfits: &HashMap<String, String>) {

    let temp_char = if character == "mc_thoughts" {
        "mc"
    } else {
        character
    };

    if let Some(char) = displayed_characters.iter_mut().find(|c| c.name.to_lowercase() == temp_char.to_lowercase()) {
        char.emotion = emotion.to_string();
        char.image_path = format!("/characters/{}/{}/{}.webp", 
            temp_char,
            alt_outfits.get(temp_char).map_or("default", |s| s),
            emotion
        );
    }
}

fn parse_receive_message(parts: &Vec<&str>, message_rewards: &mut Vec<Message>) -> () {
    let mut i = 1;
    let mut message: Message = Message::default();
    
    // Get sender name
    if i < parts.len() {
        message.sender = parts[i].to_string();
        i += 1;
    }
    
    // Extract the message text (within quotes)
    if i < parts.len() {
        let mut text = String::new();
        let mut j = i;
        
        // If we start with a quote
        if parts[j].starts_with("\"") {
            text.push_str(parts[j].trim_start_matches('"'));
            j += 1;
            
            // Continue adding parts until we find the closing quote
            while j < parts.len() && !parts[j-1].ends_with("\"") {
                text.push_str(" ");
                text.push_str(parts[j]);
                j += 1;
            }
            
            // Remove the end quote if present
            if !text.is_empty() && text.ends_with("\"") {
                text = text[0..text.len()-1].to_string();
            }
            
            message.message = text;
            i = j;
        } else {
            message.message = parts[i].to_string();
            i += 1;
        }
    }
    
    // Get optional image path if present
    if i < parts.len() {
        message.image = Some(parts[i].to_string());
    }
    
    message_rewards.push(message);
}



pub fn replace_text_placeholders(text: &str, player: &Player) -> String {
    let mut result = text.to_string();
    for (key, value) in &player.names {
        let placeholder = format!("[{}]", key);
        result = result.replace(&placeholder, value);
    }
    result
}

pub fn replace_displayed_name(name: &str, player: &Player) -> String {
    if player.names.contains_key(name) {
        player.names.get(name).unwrap().to_string()
    } else {
        name.to_string()
    }
    

}

fn parse_audio_path(remaining_parts: &Vec<&str>, dialogue_path: &str) -> (Option<String>) {



    let audio = remaining_parts.iter()
        .find(|&&s| s.ends_with(".wav") || s.ends_with(".mp3"))
        .map(|&s| s.to_string());

    
    
    let audio_path = if let Some(audio) = audio {
        if audio.starts_with("sounds/") {
            Some(format!("/{}", audio))
        } else {
            Some(format!("{}/{}", dialogue_path.trim_start_matches("resources").trim_end_matches(".txt"), audio))
        }
    } else {
        None
    };

    audio_path
}