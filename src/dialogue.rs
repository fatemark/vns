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
    dialogue_box: Image,
    current_scene: usize,
    current_dialogue_sequence: Option<DialogueSequence>,
    current_dialogue_index: usize,
    dialogue_file_path: String,
    buttons: Vec<Button>,
    current_character_images: Option<HashMap<String, Image>>,
    preloaded_images: HashMap<String, Image>,
    image_load_queue: Vec<String>,
    player: Player,
    should_transition_to_world: bool,
    dev_mode: bool,
    draw_scene_image: bool,
    current_audio: Option<audio::Source>,
    quest_character: String,
    play_quest_dialogue: bool,
    alt_outfits: HashMap<String, String>,
    current_displayed_characters: Vec<CurrentDisplayedCharacter>,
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
    displayed_characters: Option<Vec<DisplayedCharacter>>,
}

#[derive(Clone, Debug)]
struct DisplayedCharacter {
    name: String,
    emotion: String,
    image_path: String,
    mirrored: bool,
}

struct CurrentDisplayedCharacter {
    character: DisplayedCharacter,
    x_position: f32,
    old_x_position: Option<f32>,
    fading: Option<f32>,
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
        let mut displayed_characters = Vec::new();

        while let Some(line_result) = lines.next() {
            let line = line_result.map_err(|e| ggez::GameError::ResourceLoadError(e.to_string()))?;
            // Skip empty lines and comments
            println!("line: {:?}", line);
            println!("displayed_characters: {:?}", displayed_characters);

            if line.trim().is_empty() || line.starts_with("//") {
                continue;
            }

            // Split the line into parts
            let parts: Vec<&str> = line.split_whitespace().collect();
            // Skip if we don't have at least a name and emotion
            if parts.len() == 1 {
                continue;
            }

            let mut alt_outfits = HashMap::new();
            let mut speaking_character = String::new();
            let mut speaking_character_emotion = String::new();
            if line.starts_with("$characters") {
                displayed_characters = adjust_displayed_characters(&displayed_characters, &parts[1..].to_vec(), &alt_outfits, None, None);
                continue;
            }


            // Check if the line starts with $choices
            if line.starts_with("$choices") {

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
                    let choice_dialogue = parse_dialogue(&choice_parts, &player, &file_path, &mut choice_display_characters, &alt_outfits);
    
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
                    let response_dialogue = parse_dialogue(&response_parts, &player, &file_path, &mut choice_display_characters, &alt_outfits);
    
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
                    displayed_characters: None,
                });
            } else if line.starts_with("$scene") {
                let dialogue = parse_scene_dialogue(&parts, &file_path, &player);
                dialogues.push(dialogue);
            } else {
                // Normal dialogue
                let dialogue = parse_dialogue(&parts, &player, &file_path, &mut displayed_characters, &alt_outfits);
                dialogues.push(dialogue);
            }
        

        }

        Ok(DialogueSequence { 
            dialogues: dialogues.clone(),
            initial_dialogues: dialogues
        })
    }
}

impl DialogueState {

    pub fn new(ctx: &mut Context, mut player: Player, dialogue_box: Image) -> GameResult<DialogueState> {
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
            dialogue_box,
            current_scene: 0,
            current_dialogue_sequence: Some(initial_dialogue),
            current_dialogue_index: 0,
            dialogue_file_path: dialogue_path,
            buttons,
            current_character_images: initial_character_images,
            preloaded_images,
            image_load_queue: Vec::new(),
            player,
            should_transition_to_world: false,
            dev_mode,
            draw_scene_image: false,
            current_audio: None,
            quest_character,
            play_quest_dialogue,
            alt_outfits: HashMap::new(),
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

    

    fn advance_dialogue(&mut self, ctx: &mut Context) -> GameResult {
        if let Some(dialogue_sequence) = &self.current_dialogue_sequence {
            self.current_dialogue_index += 1;
            if self.current_dialogue_index >= dialogue_sequence.dialogues.len() {
                self.current_dialogue_sequence = None;
                self.dialogue = None;
                self.current_dialogue_index = 0;
                self.current_character_images = None;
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

                // Update current_character_images based on displayed_characters
                if let Some(displayed_chars) = &current_dialogue.displayed_characters {
                    println!("displayed_chars: {:?}", displayed_chars);
                    let mut new_images = HashMap::new();
                    for character in displayed_chars {
                        // Try to get from preloaded images first
                        if let Some(image) = self.preloaded_images.get(&character.image_path) {
                            new_images.insert(character.image_path.clone(), image.clone());
                        } else if !self.image_load_queue.contains(&character.image_path) {
                            // If not preloaded, add to queue for future loading
                            self.image_load_queue.push(character.image_path.clone());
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
                        let image_width: f32 = image.width() as f32;
                        
                        let image_scale = target_height / image_height;
                        let scaled_width = image_width * image_scale;
                
                        // Center position
                        let x = offset_x + (viewport_width - scaled_width) / 2.0;
                        

                    }
                } else {
                    // Handle left side characters
                    if !left_chars.is_empty() {
                        let spacing = viewport_width * 0.4 / left_chars.len() as f32; // Use 40% of viewport for left side
                        for (i, character) in left_chars.iter().enumerate() {
                            if let Some(image) = character_images.get(&character.image_path) {

                
                                let x = offset_x + (i as f32 * spacing);
                                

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
                
                                // Adjust x position to ensure the rightmost character is fully visible
                                let x = offset_x + viewport_width - scaled_width - (i as f32 * spacing);
                                let y = offset_y + viewport_height - scaled_height;
                                
                                canvas.draw(image, DrawParam::default()
                                    .scale([-image_scale, image_scale])
                                    .dest([x + scaled_width, y]));
                            }
                        }
                    }
                }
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
        let scale_x = viewport_width / BACKGROUND_WIDTH as f32;
        let scale_y = viewport_height / BACKGROUND_HEIGHT as f32;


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
        


        // draw characters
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
                        
                        let draw_param = DrawParam::default()
                            .scale([
                                if character.mirrored { -image_scale } else { image_scale },
                                image_scale
                            ])
                            .dest([
                                if character.mirrored { x + scaled_width } else { x },
                                y
                            ]);
                        
                        canvas.draw(image, draw_param);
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
                                
                                canvas.draw(image, DrawParam::default()
                                    .scale([image_scale, image_scale])
                                    .dest([x, y]));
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
                
                                // Adjust x position to ensure the rightmost character is fully visible
                                let x = offset_x + viewport_width - scaled_width - (i as f32 * spacing);
                                let y = offset_y + viewport_height - scaled_height;
                                
                                canvas.draw(image, DrawParam::default()
                                    .scale([-image_scale, image_scale])
                                    .dest([x + scaled_width, y]));
                            }
                        }
                    }
                }
            }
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
                
                // Calculate dialogue box dimensions
                let dialogue_height = viewport_height * 0.23; // 25% of viewport height
                let dialogue_y = offset_y + viewport_height - dialogue_height;

                // Draw dialogue box
                canvas.draw(&self.dialogue_box, DrawParam::default()
                .scale([scale_x, scale_y])
                .dest([offset_x, offset_y])
                .color([1.0, 1.0, 1.0, 1.0 ]));



                // Calculate font sizes based on viewport height
                let name_font_size = viewport_height * 0.06; // 4% of viewport height
                let text_font_size = viewport_height * 0.03; // 3% of viewport height

                // Get character color
                let character_color = self.player.character_stats.characters
                    .get(&current_dialogue.name)
                    .map(|c| {
                        graphics::Color::from_rgba(
                            (c.color[0]) as u8,
                            (c.color[1]) as u8,
                            (c.color[2]) as u8,
                            (c.color[3]) as u8
                        )
                    })
                    .unwrap_or_else(|| graphics::Color::WHITE);

                // Format name
                let mut displayed_name = current_dialogue.name.replace("mc_thoughts", &(self.player.name.clone() + " thinking"));
                displayed_name = displayed_name.replace("mc", &self.player.name);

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
                
                // Draw stroke with partial transparency for smoother look
                for (dx, dy) in stroke_offsets.iter() {
                    canvas.draw(&name_text, DrawParam::default()
                        .dest([offset_x + 30.0 + dx, dialogue_y + 10.0 + dy])
                        .color(graphics::Color::new(0.0, 0.0, 0.0, 0.8)));
                }
                
                // Draw main name text
                canvas.draw(&name_text, DrawParam::default()
                    .dest([offset_x + 30.0, dialogue_y + 10.0])
                    .color(character_color));

                let display_text = &current_dialogue.text;
                let text = graphics::Text::new(graphics::TextFragment::new(display_text).scale(text_font_size));
                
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
                
                for (dx, dy) in dialogue_stroke_offsets.iter() {
                    canvas.draw(&text, DrawParam::default()
                        .dest([offset_x + 30.0 + dx, dialogue_y + 70.0 + dy])
                        .color(graphics::Color::BLACK));
                }
                
                // Draw main dialogue text
                canvas.draw(&text, DrawParam::default()
                    .dest([offset_x + 30.0, dialogue_y + 70.0]));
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



fn parse_dialogue(parts: &Vec<&str>, player: &Player, dialogue_path: &str, displayed_characters: &mut Vec<DisplayedCharacter>, alt_outfits: &HashMap<String, String>) -> Dialogue {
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


    adjust_single_displayed_character(displayed_characters, &parts[0], &parts[1], alt_outfits);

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
        displayed_characters: Some(displayed_characters.to_vec()),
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
            displayed_characters: None,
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
            displayed_characters: None,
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
            image_path: format!("/characters/{}/{}/{}.png", 
            part.to_string(), 
            alt_outfits.get(&part.to_string()).map_or("default", |s| s), 
            emotion),
            mirrored: mirrored,
        });
    }

    new_displayed_characters
}

fn adjust_single_displayed_character(displayed_characters: &mut Vec<DisplayedCharacter>, character: &str, emotion: &str, alt_outfits: &HashMap<String, String>) {
    if let Some(char) = displayed_characters.iter_mut().find(|c| c.name == character) {
        char.emotion = emotion.to_string();
        char.image_path = format!("/characters/{}/{}/{}.png", 
            character,
            alt_outfits.get(character).map_or("default", |s| s),
            emotion
        );
    }
}
