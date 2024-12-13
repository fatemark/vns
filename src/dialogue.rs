use ggez::{Context, GameResult};
use ggez::graphics::{self, DrawParam, Image, Drawable};
use ggez::input::keyboard::KeyCode;
use ggez::audio::{self, SoundSource};
use std::fs::File;
use std::path::Path;
use std::collections::HashMap;
use ggez::input::keyboard::KeyInput;
use ggez::event::{self, EventHandler};
use std::any::Any;



use crate::constants::{BACKGROUND_WIDTH, BACKGROUND_HEIGHT};
use crate::{GameState, MainState, ScaledDrawing, GameStateType, UIChange};
use crate::player::Player;
use crate::quests::{check_active_quest, increase_progress};


const MAX_CACHED_IMAGES: usize = 30;

pub struct DialogueState {
    dialogue: Option<String>,
    current_scene: usize,
    current_dialogue_sequence: Option<DialogueSequence>,
    current_dialogue_index: usize,
    dialogue_file_path: String,
    characters: std::collections::HashMap<String, Character>,
    buttons: Vec<Button>,
    current_character_image: Option<Image>,
    preloaded_images: HashMap<String, Image>,
    image_load_queue: Vec<String>,
    player: Player,
    should_transition_to_world: bool,
    dev_mode: bool,
    draw_scene_image: bool,
    current_audio: Option<audio::Source>,
    quest_character: String,
    play_quest_dialogue: bool,
}





#[derive(Clone)]
struct DialogueSequence {
    dialogues: Vec<Dialogue>,
    initial_dialogues: Vec<Dialogue>,
}


#[derive(Clone)]
struct Dialogue {
    text: String,
    name: String,
    character_emotion: String,
    image_scale: f32,
    image_offset_x: f32,
    image_offset_y: f32,
    choice_menu: Option<ChoiceMenu>,
    scene_image: Option<String>,
    audio: Option<String>,
}



#[derive(Clone)]
struct ChoiceMenu {
    choices: Vec<ChoiceOption>,
}

#[derive(Clone)]
struct ChoiceOption {
    choice_dialogue: Dialogue,
    response_dialogue: Dialogue,
    consequences: Vec<Consequence>,
}

#[derive(Clone)]
struct Consequence {
    character: String,
    stat: String,
    change: i32,
}

struct Character {
    name: String,
    color: [f32; 4],
}

struct Button {
    text: String,
    rect: graphics::Rect,
    action: ButtonAction,
}

enum ButtonAction {
    Back,
    Save,
}


impl DialogueSequence {
    pub fn from_file(file_path: &str, player: &Player) -> GameResult<DialogueSequence> {
        use std::fs::File;
        use std::io::{BufRead, BufReader};

        let file = File::open(file_path).map_err(|e| ggez::GameError::ResourceLoadError(e.to_string()))?;
        
        let reader = BufReader::new(file);
        let mut dialogues = Vec::new();

        let mut lines = reader.lines();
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
                continue;
            }


            // Check if the line starts with $choices
            if line.starts_with("$choices") {
                let choice_count = parts[1].parse::<usize>().unwrap_or(0);
                let mut choices_in_menu = Vec::new();
                
                // Process each choice group
                for _ in 0..choice_count {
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
                    let choice_dialogue = parse_dialogue(&choice_parts, &player, &file_path);
    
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
                    let response_dialogue = parse_dialogue(&response_parts, &player, &file_path);
    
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
                        consequences 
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
                });
            } else if line.starts_with("$scene") {
                dialogues.push(parse_scene_dialogue(&parts, &file_path, &player));
            } else {
                // Normal dialogue
                dialogues.push(parse_dialogue(&parts, player, &file_path));
            }
        

        }

        Ok(DialogueSequence { 
            dialogues: dialogues.clone(),
            initial_dialogues: dialogues
        })
    }
}

impl DialogueState {

    pub fn new(ctx: &mut Context, mut player: Player) -> GameResult<DialogueState> {
        // Get command line arguments


        let dev_mode = player.dev_mode;
        let quest_dialogue = check_active_quest(&player, &player.building, &player.location, &player.time);
        println!("building: {:?}, location: {:?}, time: {:?}", player.building, player.location, player.time);
        let mut play_quest_dialogue = false;
        let mut quest_character = String::new();
        if quest_dialogue.is_some() {
            player.in_quest_story_quest_id = Some(quest_dialogue.as_ref().unwrap().0);
            player.in_quest_story_progress = Some(quest_dialogue.as_ref().unwrap().1);
            quest_character = quest_dialogue.as_ref().unwrap().2.clone();
            play_quest_dialogue = true;
        }


        // Load location specific dialogue sequence from file
        
        
        let mut dialogue_path = String::new();

        let (dialogue_path, initial_dialogue) = if quest_character == "main" {
            let main_story_quests = player.all_quests.quests.get("main").unwrap();
            let current_quest_item_id = main_story_quests.get(player.main_story_progress as usize).unwrap().active_quest_item_id;
            dialogue_path = format!("resources/dialogues/main/{}/{}.txt", &player.main_story_progress, &current_quest_item_id);
            (dialogue_path.clone(), DialogueSequence::from_file(&dialogue_path, &player)?)
            
        } else if play_quest_dialogue {

            dialogue_path = format!("resources/dialogues/quest/{}/{}/{}.txt", &quest_character, &player.in_quest_story_quest_id.unwrap(), &player.in_quest_story_progress.unwrap());
            println!("dialogue_path: {:?}", dialogue_path);
            (dialogue_path.clone(), DialogueSequence::from_file(&dialogue_path, &player)?)
        } else {
            println!("active dialogue: {:?}", player.active_dialogue);
            let progress = player.character_stats.characters.get(&player.active_dialogue).unwrap().character_progress;
            dialogue_path = format!("resources/dialogues/location_dialogue/{}/{}/{}.txt", &player.location.to_lowercase(), &player.active_dialogue.to_lowercase(), progress);
            (dialogue_path.clone(), DialogueSequence::from_file(&dialogue_path, &player)?)
        };


            

        // Get initial character image from first dialogue if available
        let initial_character = if !initial_dialogue.dialogues.is_empty() {
            let first_dialogue = &initial_dialogue.dialogues[0];
            if first_dialogue.character_emotion.to_lowercase() != "none" && !first_dialogue.character_emotion.is_empty() {
                let image_path = format!("/characters/{}/{}.png",
                    if first_dialogue.name == "mc_thoughts" { "mc" } else { &first_dialogue.name }.to_lowercase(),
                    first_dialogue.character_emotion.to_lowercase());
                
                Image::from_path(ctx, Path::new(&image_path)).ok()
            } else {
                None
            }
        } else {
            None
        };

        

        let characters = load_characters()?;
    

        let buttons = vec![
            Button {
                text: "Back".to_string(),
                rect: graphics::Rect::new(0.0, 0.0, 100.0, 40.0), // Position will be set in draw
                action: ButtonAction::Back,
            },
            Button {
                text: "Save".to_string(),
                rect: graphics::Rect::new(0.0, 0.0, 100.0, 40.0), // Position will be set in draw
                action: ButtonAction::Save,
            },
        ];

        let preloaded_images = HashMap::new();

        let mut state = DialogueState {
            dialogue: Some(initial_dialogue.dialogues[0].text.clone()),
            current_scene: 0,
            current_dialogue_sequence: Some(initial_dialogue),
            current_dialogue_index: 0,
            dialogue_file_path: dialogue_path,
            characters,
            buttons,
            current_character_image: initial_character,
            preloaded_images,
            image_load_queue: Vec::new(),
            player,
            should_transition_to_world: false,
            dev_mode,
            draw_scene_image: false,
            current_audio: None,
            quest_character,
            play_quest_dialogue,
        };
        // Preload initial images
        if let Some(dialogue_sequence) = &state.current_dialogue_sequence {
            state.preload_images(ctx, state.current_dialogue_index)?;
        }

        // Play initial audio if present
        if let Some(dialogue_sequence) = &state.current_dialogue_sequence {
            if let Some(audio_path) = &dialogue_sequence.dialogues[0].audio {
                match audio::Source::new(ctx, format!("{}", audio_path)) {
                    Ok(mut audio) => {
                        audio.set_volume(1.8);
                        audio.play(ctx)?;
                        state.current_audio = Some(audio);
                    },
                    Err(e) => println!("Failed to load initial audio {}: {}", audio_path, e)
                }
            }
        }

        Ok(state)
    }


    // Update the preload_images method
    fn preload_images(&mut self, ctx: &mut Context, current_index: usize) -> GameResult {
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
                if dialogue.character_emotion.to_lowercase() != "none" && !dialogue.character_emotion.is_empty() {
                    let image_path = format!("/characters/{}/{}.png",
                        if dialogue.name == "mc_thoughts" { "mc" } else { &dialogue.name }.to_lowercase(),
                        dialogue.character_emotion.to_lowercase());
    
                    if !self.preloaded_images.contains_key(&image_path) && !self.image_load_queue.contains(&image_path) {
                        if i < priority_end {
                            priority_queue.push(image_path);
                        } else {
                            normal_queue.push(image_path);
                        }
                    }
                }
                if dialogue.scene_image.is_some() &&
                 !self.preloaded_images.contains_key(&dialogue.scene_image.as_ref().unwrap().to_string()) &&
                 !self.image_load_queue.contains(&dialogue.scene_image.as_ref().unwrap().to_string()) {
                    if i < priority_end {
                        priority_queue.push(dialogue.scene_image.as_ref().unwrap().to_string());
                    } else {
                        normal_queue.push(dialogue.scene_image.as_ref().unwrap().to_string());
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
                    if dialogue.character_emotion.to_lowercase() != "none" && !dialogue.character_emotion.is_empty() {
                        let expected_path = format!("/characters/{}/{}.png",
                            if dialogue.name == "mc_thoughts" { "mc" } else { &dialogue.name }.to_lowercase(),
                            dialogue.character_emotion.to_lowercase());
                        if image_path == &expected_path {
                            return true;
                        }
                    }
                    if dialogue.scene_image.is_some() {
                        let expected_path = dialogue.scene_image.as_ref().unwrap().to_string();
                        if image_path == &expected_path {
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
    fn go_back_dialogue(&mut self, ctx: &mut Context) -> GameResult {
        if let Some(dialogue_sequence) = &self.current_dialogue_sequence {
            if self.current_dialogue_index > 0 {
                self.current_dialogue_index -= 1;
                let current_dialogue = &dialogue_sequence.dialogues[self.current_dialogue_index];
                self.dialogue = Some(current_dialogue.text.clone());
                


            // Play audio if present
            if let Some(audio_path) = &current_dialogue.audio {
                println!("playing audio: {:?}", audio_path);
                // Stop previous audio if it exists
                if let Some(current_audio) = &mut self.current_audio {
                    current_audio.stop(ctx)?;
                }
                
                match audio::Source::new(ctx, format!("{}", audio_path)) {
                    Ok(mut audio) => {
                        audio.set_volume(1.8);
                        audio.play(ctx)?;
                        self.current_audio = Some(audio);
                    },
                    Err(e) => println!("Failed to load audio {}: {}", audio_path, e)
                    }
                }

                if current_dialogue.character_emotion.to_lowercase() != "none" && !current_dialogue.character_emotion.is_empty() {
                    let image_path = format!("/characters/{}/{}.png", 
                        if current_dialogue.name == "mc_thoughts" { "mc" } else { &current_dialogue.name }.to_lowercase(),
                        current_dialogue.character_emotion.to_lowercase());
                    
                    // Use preloaded image if available
                    self.current_character_image = self.preloaded_images.get(&image_path).cloned();
                    
                } else {
                    self.current_character_image = None;
                }
            }
        }
        Ok(())
    }

    

    fn advance_dialogue(&mut self, ctx: &mut Context) -> GameResult {
        if let Some(dialogue_sequence) = &self.current_dialogue_sequence {
            self.current_dialogue_index += 1;
            if self.current_dialogue_index >= dialogue_sequence.dialogues.len() {
                self.current_dialogue_sequence = None;
                self.dialogue = None;
                self.current_dialogue_index = 0;
                self.current_character_image = None;
                self.image_load_queue.clear();
                self.preloaded_images.clear();

                if self.play_quest_dialogue {
                    self.player = increase_progress(self.player.clone(), self.quest_character.clone());
                    self.player.in_quest_story_quest_id = None;
                    self.player.in_quest_story_progress = None;
                }

                self.should_transition_to_world = true;
                self.player.in_dialogue = false;
            } else {
                let current_dialogue = &dialogue_sequence.dialogues[self.current_dialogue_index];
                self.dialogue = Some(current_dialogue.text.clone());
                
            // Play audio if present
            if let Some(audio_path) = &current_dialogue.audio {
                println!("playing audio: {:?}", audio_path);
                // Stop previous audio if it exists
                if let Some(current_audio) = &mut self.current_audio {
                    current_audio.stop(ctx)?;
                }
                
                match audio::Source::new(ctx, format!("{}", audio_path)) {
                    Ok(mut audio) => {
                        audio.set_volume(1.8);
                        audio.play(ctx)?;
                        self.current_audio = Some(audio);
                    },
                    Err(e) => println!("Failed to load audio {}: {}", audio_path, e)
                }
            }

                // Only attempt to load an image if character_emotion is not "none" and not empty
                if current_dialogue.character_emotion.to_lowercase() != "none" && !current_dialogue.character_emotion.is_empty() {
                    let image_path = format!("/characters/{}/{}.png", 
                        if current_dialogue.name == "mc_thoughts" { "mc" } else { &current_dialogue.name }.to_lowercase(),
                        current_dialogue.character_emotion.to_lowercase());
                    
                    // Try to get from preloaded images first
                    self.current_character_image = self.preloaded_images.get(&image_path).cloned();
                    
                    // If not preloaded, add to queue for future loading
                    if self.current_character_image.is_none() && !self.image_load_queue.contains(&image_path) {
                        self.image_load_queue.push(image_path);
                    }
                } else {
                    // If character_emotion is "none" or empty, don't show any image
                    self.current_character_image = None;
                }
            }
        }
        Ok(())
    }
    
}



fn load_characters() -> GameResult<std::collections::HashMap<String, Character>> {
    use std::fs::File;
    use serde_json::Value;
    let mut characters = std::collections::HashMap::new();
    
    println!("Starting character loading...");
    
    for entry in walkdir::WalkDir::new("resources/characters")
        .into_iter()
        .filter_map(|e| e.ok()) {
        if entry.file_name() == "info.json" {
            let character_name = entry.path().parent()
                .and_then(|p| p.file_name())
                .and_then(|n| n.to_str())
                .ok_or_else(|| ggez::GameError::ResourceLoadError(
                    "Failed to get character name from directory".to_string()
                ))?;
            
            println!("Found info.json for character: {} at {:?}", character_name, entry.path());
            
            let file = File::open(entry.path()).map_err(|e| {
                println!("Error opening file: {}", e);
                ggez::GameError::ResourceLoadError(e.to_string())
            })?;
            
            let value: Value = serde_json::from_reader(file).map_err(|e| {
                println!("Error parsing JSON: {}", e);
                ggez::GameError::ResourceLoadError(e.to_string())
            })?;
            
            println!("Loaded JSON content: {}", value);
            
            // Get color from JSON, with more detailed error handling
            let color = if let Some(color_array) = value.get("color").and_then(|c| c.as_array()) {
                println!("Found color array: {:?}", color_array);
                let mut color_values = [1.0, 1.0, 1.0, 1.0]; // Default white color
                for (i, v) in color_array.iter().enumerate() {
                    if i >= 4 { break; }
                    if let Some(num) = v.as_f64() {
                        color_values[i] = num as f32;
                    } else {
                        println!("Warning: Invalid color value at index {}: {:?}", i, v);
                    }
                }
                color_values
            } else {
                println!("Warning: No valid color array found for {}", character_name);
                [1.0, 1.0, 1.0, 1.0]
            };
            
            println!("Final color values for {}: {:?}", character_name, color);
            
            characters.insert(character_name.to_string(), Character {
                name: character_name.to_string(),
                color,
            });
            
            println!("Successfully added character: {} with color {:?}", character_name, color);
        }
    }
    
    println!("Finished loading characters. Found {} characters:", characters.len());
    for (name, character) in &characters {
        println!("  - {}: {:?}", name, character.color);
    }
    
    Ok(characters)
}



impl GameState for DialogueState {
    fn update(&mut self, ctx: &mut Context) -> GameResult {
        if  self.dev_mode {
            self.update_current_dialogue(ctx)?;
        }

            // // Print preloaded images count and queue length
            // println!("Preloaded images: {} | Queue length: {}", 
            // self.preloaded_images.len(), 
            // self.image_load_queue.len()
            // );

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
                          // println!("Failed to load image in fn update {}: {}", image_path, e);
                        }
                    }
                } else {
                  // println!("Image {} does not exist in fn update", image_path);
                }
            }
        }

        while self.preloaded_images.len() > MAX_CACHED_IMAGES {
            if let Some((oldest_key, _)) = self.preloaded_images.iter().next().map(|(k, v)| (k.clone(), v)) {
                self.preloaded_images.remove(&oldest_key);
            }
        }
        
        Ok(())
    }

    fn draw(&mut self, ctx: &mut Context, canvas: &mut graphics::Canvas) -> GameResult {
        
        // Get window size
        let window_size = ctx.gfx.window().inner_size();
        let window_width = window_size.width as f32;
        let window_height = window_size.height as f32;
        
        // Calculate viewport dimensions and offsets
        let (viewport_width, viewport_height, offset_x, offset_y) = 
            self.get_scaled_dimensions(window_width, window_height);
        


        self.draw_scene_image = false;
        // Draw scene image if present
        if let Some(dialogue_sequence) = &self.current_dialogue_sequence {
            let current_dialogue = &dialogue_sequence.dialogues[self.current_dialogue_index];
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

        // Adjust other drawing coordinates based on the viewport
        // Draw character (adjust position based on viewport)
        // if let (Some(dialogue_sequence), Some(character_image)) = (&self.current_dialogue_sequence, &self.current_character_image) {
        //     let current_dialogue = &dialogue_sequence.dialogues[self.current_dialogue_index];
        //     canvas.draw(character_image, DrawParam::default()
        //         .scale([scale_x * current_dialogue.image_scale, scale_y * current_dialogue.image_scale])
        //         .dest([
        //             offset_x + current_dialogue.image_offset_x,
        //             offset_y + current_dialogue.image_offset_y
        //         ]));
        // }
        

        if let (Some(dialogue_sequence), Some(character_image)) = (&self.current_dialogue_sequence, &self.current_character_image) {
            // Get image dimensions
            let image_width = character_image.width() as f32;
            let image_height = character_image.height() as f32;
            
            // Calculate target height (3/4 of viewport height)
            let target_height = viewport_height * 1.0;  // This will make the image start 1/4 from top

            // Calculate scale to fit height
            let image_scale = target_height / image_height;
            
            // Calculate scaled dimensions
            let scaled_width = image_width * image_scale;
            let scaled_height = image_height * image_scale;
            
            // Center horizontally and align bottom with viewport bottom
            let x = offset_x + (viewport_width - scaled_width) / 2.0;
            let y = offset_y + viewport_height - scaled_height;
            
            canvas.draw(character_image, DrawParam::default()
                .scale([image_scale, image_scale])
                .dest([x, y]));
        }


        // Draw dialogue box (adjust position based on viewport)
        if let Some(dialogue_sequence) = &self.current_dialogue_sequence {
            let current_dialogue = &dialogue_sequence.dialogues[self.current_dialogue_index];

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
            } else {
                // Original dialogue box drawing code
                let dialogue_box = graphics::Mesh::new_rectangle(
                    ctx,
                    graphics::DrawMode::fill(),
                    graphics::Rect::new(
                        offset_x,
                        offset_y + viewport_height - 150.0,
                        viewport_width,
                        150.0
                    ),
                    graphics::Color::from_rgba(0, 0, 0, 200),
                )?;
                canvas.draw(&dialogue_box, DrawParam::default());

                // ... rest of existing dialogue drawing code ...
            }
        }

        // Draw character name and dialogue text
        if let Some(dialogue_sequence) = &self.current_dialogue_sequence {
            let current_dialogue = &dialogue_sequence.dialogues[self.current_dialogue_index];



            

            // Get character color from the characters HashMap
            let character_color = self.characters
                .get(&current_dialogue.name.to_lowercase())
                .map(|c| {
                    graphics::Color::from_rgba(
                        (c.color[0]) as u8,
                        (c.color[1]) as u8,
                        (c.color[2]) as u8,
                        (c.color[3]) as u8
                    )
                })
                .unwrap_or_else(|| {
                    graphics::Color::WHITE
                });

            
            let mut displayed_name = current_dialogue.name.replace("mc_thoughts", &(self.player.name.clone() + " thinking"));
            displayed_name = displayed_name.replace("mc", &self.player.name);
            
            // Draw character name with the character's color
            let name_text = graphics::Text::new(graphics::TextFragment::new(&displayed_name).scale(28.0));
            canvas.draw(&name_text, DrawParam::default()
                .dest([offset_x + 30.0, offset_y + viewport_height - 145.0])
                .color(character_color));
            
            // Draw dialogue text, showing edited text if in editing mode
            let display_text = &current_dialogue.text;
            
            let text = graphics::Text::new(graphics::TextFragment::new(display_text).scale(20.0));
            canvas.draw(&text, DrawParam::default()
                .dest([offset_x + 30.0, offset_y + viewport_height - 115.0]));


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
        let button_spacing = 10.0;
        let total_button_width = self.buttons.len() as f32 * (100.0 + button_spacing) - button_spacing;
        let start_x = offset_x + (viewport_width - total_button_width) / 2.0;
        let button_y = offset_y + viewport_height - 40.0;

        for (i, button) in self.buttons.iter_mut().enumerate() {
            let button_x = start_x + i as f32 * (100.0 + button_spacing);
            button.rect.x = button_x;
            button.rect.y = button_y;

            let button_mesh = graphics::Mesh::new_rectangle(
                ctx,
                graphics::DrawMode::fill(),
                button.rect,
                graphics::Color::from_rgba(50, 50, 50, 200),
            )?;
            canvas.draw(&button_mesh, DrawParam::default());

            let text = graphics::Text::new(graphics::TextFragment::new(&button.text).scale(20.0));
            let text_dims = text.dimensions(ctx).unwrap();
            canvas.draw(&text, DrawParam::default()
                .dest([
                    button_x + (button.rect.w - text_dims.w) / 2.0,
                    button_y + (button.rect.h - text_dims.h) / 2.0,
                ]));
        }

        Ok(())
    }



    fn key_down_event(&mut self, ctx: &mut Context, input: KeyInput, _repeated: bool) -> GameResult {
        match input.keycode {
            Some(KeyCode::Space) => {
                // Only advance if current dialogue is not a choice menu
                if let Some(dialogue_sequence) = &self.current_dialogue_sequence {
                    let current_dialogue = &dialogue_sequence.dialogues[self.current_dialogue_index];
                    if current_dialogue.choice_menu.is_none() {
                        self.advance_dialogue(ctx)?;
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
        y: f32
    ) -> GameResult {
        let window_size = ctx.gfx.window().inner_size();
        let (viewport_width, viewport_height, offset_x, offset_y) = 
            self.get_scaled_dimensions(window_size.width as f32, window_size.height as f32);

        // Check button clicks (always available)
        for btn in &self.buttons {
            if btn.rect.contains([x, y]) {
                match btn.action {
                    ButtonAction::Back => self.go_back_dialogue(ctx)?,
                    ButtonAction::Save => { /* TODO: Implement save functionality */ },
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
                            
                            // Update the character image for the choice dialogue
                            if choice_dialogue.character_emotion.to_lowercase() != "none" && !choice_dialogue.character_emotion.is_empty() {
                                let image_path = format!("/characters/{}/{}.png",
                                    if choice_dialogue.name == "mc_thoughts" { "mc" } else { &choice_dialogue.name }.to_lowercase(),
                                    choice_dialogue.character_emotion.to_lowercase());
                                
                                // Use preloaded image if available
                                self.current_character_image = self.preloaded_images.get(&image_path).cloned();
                                
                                // If image wasn't preloaded, load it directly
                                if self.current_character_image.is_none() {
                                  //  println!("Image not found in preloaded images, loading: {}", image_path);
                                    match Image::from_path(ctx, Path::new(&image_path)) {
                                        Ok(image) => self.current_character_image = Some(image),
                                        Err(e) =>  println!("Failed to load image {}: {}", image_path, e)
                                    }
                                }
                            } else {
                                self.current_character_image = None;
                            }
                            
                            // Handle consequences
                            for consequence in selected_choice.consequences {
                                // Handle consequences
                            }
                        }
                        return Ok(());
                    }
                }
            } else {
                self.advance_dialogue(ctx)?;
            }
        }


        Ok(())
    }

    fn text_input_event(&mut self, _ctx: &mut Context, character: char) -> GameResult {
        Ok(())
    }

    
    fn next_state(&self) -> Option<GameStateType> {
        // Add your state transition logic here
        // For example:
        if self.should_transition_to_world {
            Some(GameStateType::World)
        } else {
            None
        }
    }

    fn get_player(&self) -> Player {
        self.player.clone()
    }

    fn as_any(&self) -> &dyn Any {
        self
    }

    fn request_ui_change(&self) -> Option<UIChange> {
        // Example: Return Some(UIChange) when you want to change the UI
        Some(UIChange {
            in_phone: Some(false),
            small_phone_hover: Some(false),
            phone_button_hover: None,
            in_app: None,
            back_button_click: None,
            forward_button_click: None,
            offsets: None,
            sleep_time: None,
        })
    }
}



fn parse_dialogue(parts: &Vec<&str>, player: &Player, dialogue_path: &str) -> Dialogue {
    // Reconstruct the dialogue text which might contain spaces
    let text_parts: Vec<&str> = parts[2..].iter()
        .take_while(|s| {
            // Continue taking parts until we find either:
            // 1. A pure number (for scale/offset)
            // 2. A .wav file
            !s.parse::<f32>().is_ok() && !s.ends_with(".wav")
        })
        .map(|&s| s)
        .collect();

    let mut text = if !text_parts.is_empty() {
        text_parts.join(" ").trim_matches('"').to_string()
    } else {
        "...".to_string()
    };

    // Replace [mc] with player name
    text = text.replace("[mc]", &player.name);

    // Get the remaining numerical values with defaults
    let remaining_parts: Vec<&str> = parts[2 + text_parts.len()..].iter().copied().collect();

    // Get audio file (last part that ends with .wav)
    let audio = remaining_parts.iter()
        .find(|&&s| s.ends_with(".wav"))
        .map(|&s| s.to_string());
    let audio_path = if let Some(audio) = audio {
        Some(format!("{}/{}", dialogue_path.trim_start_matches("resources").trim_end_matches(".txt"), audio))
    } else {
        None
    };


    // Get numerical parts (excluding the audio file)
    let num_parts: Vec<&str> = remaining_parts.iter()
        .filter(|&&s| !s.ends_with(".wav"))
        .copied()
        .collect();

    Dialogue {
        name: parts[0].to_string(),
        character_emotion: parts[1].to_string(),
        text,
        image_scale: num_parts.get(0).and_then(|s| s.parse().ok()).unwrap_or(1.0),
        image_offset_x: num_parts.get(1).and_then(|s| s.parse().ok()).unwrap_or(0.0),
        image_offset_y: num_parts.get(2).and_then(|s| s.parse().ok()).unwrap_or(0.0),
        choice_menu: None,
        scene_image: None,
        audio: audio_path,
    }
}

// example of a scene dialogue line:
// $scene rainy_new_york_day rose "This is where he was born. Our hero. My hero..." 0.wav
fn parse_scene_dialogue(parts: &Vec<&str>, dialogue_path: &str, player: &Player) -> Dialogue {
    if parts.len() > 2 {
        let name = parts[2];
        
        // Get text parts starting from index 3 (after $scene, scene_name, and character_name)
        let text_parts: Vec<&str> = parts[3..].iter()
            .take_while(|s| !s.ends_with(".wav"))
            .map(|&s| s)
            .collect();
            
        let mut text = if !text_parts.is_empty() {
            text_parts.join(" ").trim_matches('"').to_string()
        } else {
            "...".to_string()
        };
        
        // Replace [mc] with player name
        text = text.replace("[mc]", &player.name);

        // Get audio file (last part that ends with .wav)
        let audio = parts.iter()
            .find(|&&s| s.ends_with(".wav"))
            .map(|&s| s.to_string());

        // Update scene image path construction
        let scene_image = parts[1];
        println!("{}", dialogue_path);
        
        let scene_image_path = format!("{}/{}.webp", dialogue_path.trim_start_matches("resources").trim_end_matches(".txt"), scene_image);
        let audio_path = format!("{}/{}", dialogue_path.trim_start_matches("resources").trim_end_matches(".txt"), audio.unwrap());

       
        Dialogue {
            text,
            name: name.to_string(),
            character_emotion: "none".to_string(),
            image_scale: 1.0,
            image_offset_x: 0.0,
            image_offset_y: 0.0,
            choice_menu: None,
            scene_image: Some(scene_image_path),
            audio: Some(audio_path),
        }
    } else {
        // Update scene image path construction in the else block too
        let scene_image = if parts.len() > 1 { parts[1] } else { "none" };
        let scene_image_path = format!("/dialogues/main/0/0/{}.png", scene_image);
        
        Dialogue {
            text: "none".to_string(),
            name: "none".to_string(),
            character_emotion: "none".to_string(),
            image_scale: 1.0,
            image_offset_x: 0.0,
            image_offset_y: 0.0,
            choice_menu: None,
            scene_image: Some(scene_image_path),
            audio: None,
        }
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


