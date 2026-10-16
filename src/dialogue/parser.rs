//! Script parsing: reading `.txt` dialogue scripts (with `$include` splicing) and compiling
//! them into the `Dialogue` vector and the sequence-level rewards a `DialogueSequence` holds.

use super::*;

// One physical script line after $include expansion, tagged with its origin so parse errors
// point into the file the writer actually typed it in.
pub(crate) struct SourceLine {
    file: String,
    number: usize,
    text: String,
}

// Resolve an $include target: relative to the including script's directory first, then relative
// to the dialogue root, so shared snippets can live in resources/dialogues/common/.
pub(crate) fn resolve_include_path(including_file: &str, target: &str) -> Option<String> {
    let target = target.trim();
    let sibling = Path::new(including_file)
        .parent()
        .map(|dir| dir.join(target))
        .filter(|p| p.exists());
    if let Some(path) = sibling {
        return Some(path.to_string_lossy().into_owned());
    }
    let from_root = crate::paths::game_path("dialogues").join(target);
    from_root
        .exists()
        .then(|| from_root.to_string_lossy().into_owned())
}

// Read a script into source lines, splicing `$include <path>` in place. `stack` holds the chain
// of files currently being included, which both detects cycles and caps the depth.
pub(crate) fn load_script_lines(
    file_path: &str,
    stack: &mut Vec<String>,
    out: &mut Vec<SourceLine>,
) -> Result<(), String> {
    if stack.iter().any(|open| open == file_path) {
        return Err(format!(
            "$include cycle: {} -> {}",
            stack.join(" -> "),
            file_path
        ));
    }
    if stack.len() >= 8 {
        return Err(format!(
            "$include nesting deeper than 8 files at {}",
            file_path
        ));
    }
    let contents =
        std::fs::read_to_string(file_path).map_err(|e| format!("{}: {}", file_path, e))?;
    stack.push(file_path.to_string());
    for (index, raw) in contents.lines().enumerate() {
        let trimmed = raw.trim();
        if let Some(rest) = trimmed.strip_prefix("$include") {
            if rest.is_empty() {
                return Err(format!(
                    "{}:{}: $include needs a script path",
                    file_path,
                    index + 1
                ));
            }
            if rest.starts_with(char::is_whitespace) {
                let target = rest.trim();
                let resolved = resolve_include_path(file_path, target).ok_or_else(|| {
                    format!(
                        "{}:{}: included script '{}' not found",
                        file_path,
                        index + 1,
                        target
                    )
                })?;
                load_script_lines(&resolved, stack, out)?;
                continue;
            }
        }
        out.push(SourceLine {
            file: file_path.to_string(),
            number: index + 1,
            text: raw.to_string(),
        });
    }
    stack.pop();
    Ok(())
}

// Next meaningful line (skipping blanks and comments) inside a $choices block.
pub(crate) fn next_choice_line<'a>(
    source_lines: &'a [SourceLine],
    cursor: &mut usize,
) -> Result<&'a SourceLine, String> {
    while let Some(line) = source_lines.get(*cursor) {
        *cursor += 1;
        let trimmed = line.text.trim();
        if !trimmed.is_empty() && !trimmed.starts_with("//") {
            return Ok(line);
        }
    }
    Err("Unexpected end of file inside a $choices block".to_string())
}

impl DialogueSequence {
    pub fn from_file(
        file_path: &str,
        player: &Player,
        movie_scenes: &mut Vec<MoviePlaying>,
    ) -> GameResult<DialogueSequence> {
        // Read the whole script (with $include expansion) up front: choice groups need
        // lookahead, and error messages need per-file line numbers.
        let mut include_stack: Vec<String> = Vec::new();
        let mut source_lines: Vec<SourceLine> = Vec::new();
        load_script_lines(file_path, &mut include_stack, &mut source_lines)
            .map_err(ggez::GameError::ResourceLoadError)?;

        let mut seen_source_files = std::collections::HashSet::from([file_path.to_string()]);
        let mut source_files = vec![file_path.to_string()];
        source_files.extend(
            source_lines
                .iter()
                .filter(|&line| seen_source_files.insert(line.file.clone()))
                .map(|line| line.file.clone()),
        );

        let mut dialogues: Vec<Dialogue> = Vec::new();
        let mut displayed_characters: Vec<DisplayedCharacter> = Vec::new();

        let mut new_location: Option<String> = Some(player.location.clone());
        let mut new_building: Option<String> = Some(player.building.clone());

        let mut time = player.time;
        let mut alt_outfits = HashMap::new();
        let mut character_height_factors: HashMap<String, f32> = HashMap::new();

        let mut background: Option<String> = None;
        let mut music_change: Option<MusicType> = None;
        let mut ambience_enabled = true;
        let mut ambience_sound_override: Option<String> = None;
        let mut props: Option<Vec<String>> = None;
        let mut name_reveal: Vec<String> = Vec::new();
        let mut aliases: HashMap<String, String> = HashMap::new();
        let mut playing_audio: Option<AudioCommand> = None;
        let mut persistent_audio: bool = false;
        let mut dialogue_box_style = DialogueBoxStyle::DRAWN;
        // $label waiting to be attached to the next dialogue that gets parsed.
        let mut pending_label: Option<String> = None;
        let mut label_marker: usize = 0;
        // Where directives land. After a line (and no `$label` since), they attach to that line
        // and run when the reader leaves it. After a `$label`, or before the first line, they
        // are held here and become the next line's `on_enter`, so they run whenever the reader
        // arrives there — including by a jump to the label.
        let mut pending_enter: Vec<LineOp> = Vec::new();
        // The most recent line directives attach to; for a choice menu that is the menu itself
        // (its directives are copied onto every option's response when the script is lowered).
        let mut attach_target: Option<usize> = None;
        let mut attach_marker: usize = 0;

        // Per-line ParseContext from the running parse state. A macro (not a closure) because it
        // must take `playing_audio` while other fields are being borrowed.
        macro_rules! line_ctx {
            () => {
                ParseContext {
                    dialogue_path: file_path,
                    new_location: &new_location,
                    new_building: &new_building,
                    time,
                    background: background.clone(),
                    props: props.clone(),
                    name_reveal: if !name_reveal.is_empty() {
                        Some(name_reveal.clone())
                    } else {
                        None
                    },
                    input_audio: if persistent_audio {
                        playing_audio.clone()
                    } else {
                        playing_audio.take()
                    },
                    alt_outfits: &alt_outfits,
                    aliases: &aliases,
                    dialogue_box_style,
                    ambience_enabled,
                    ambience_sound_override: ambience_sound_override.clone(),
                }
            };
        }

        let mut cursor: usize = 0;
        while cursor < source_lines.len() {
            let source_line = &source_lines[cursor];
            cursor += 1;

            // A line was parsed since the last directive: it receives the pending label and
            // arrival directives, and becomes the line later directives attach to.
            if dialogues.len() > attach_marker {
                if pending_label.is_some() && dialogues.len() > label_marker {
                    dialogues[label_marker].label = pending_label.take();
                }
                dialogues[attach_marker].on_enter.append(&mut pending_enter);
                attach_target = Some(attach_marker);
            }
            label_marker = dialogues.len();
            attach_marker = dialogues.len();

            let line = source_line.text.trim_start();
            // Skip empty lines and comments
            if line.is_empty() || line.starts_with("//") {
                continue;
            }

            // Split the line into tokens (quoted text stays a single token, spacing preserved).
            let tokens = tokenize_line(line).map_err(|error| {
                ggez::GameError::CustomError(format!(
                    "{}:{}: {}",
                    source_line.file, source_line.number, error
                ))
            })?;
            let parts: Vec<&str> = tokens.iter().map(String::as_str).collect();
            if parts.is_empty() {
                continue;
            }
            let instruction = compile_instruction(&parts).map_err(|error| {
                ggez::GameError::CustomError(format!(
                    "{}:{}: {}",
                    source_line.file, source_line.number, error
                ))
            })?;

            // Place a directive: on the line it follows (run when leaving it), or — after a
            // `$label` or before the first line — on the next line (run when arriving there).
            macro_rules! place {
                ($op:expr) => {{
                    let op: LineOp = $op;
                    match attach_target.filter(|_| pending_label.is_none()) {
                        Some(index) => {
                            let line = &mut dialogues[index];
                            match op {
                                LineOp::Jump(jump) => line.jumps.push(jump),
                                other => line.on_leave.push(other),
                            }
                        }
                        None => pending_enter.push(op),
                    }
                }};
            }
            macro_rules! attach_to_previous {
                ($jump:expr) => {
                    place!(LineOp::Jump($jump))
                };
            }
            macro_rules! effect {
                ($effect:expr) => {
                    place!(LineOp::Effect(Box::new($effect)))
                };
            }

            match instruction {
                // Directives that only mutate parse state: handled here, no dialogue pushed.
                ScriptInstruction::Return => {
                    attach_to_previous!(DialogueJump {
                        target: FlowTarget::Return,
                        condition: None,
                    });
                    continue;
                }
                ScriptInstruction::ExitLock => {
                    effect!(ScriptEffect::ExitLock(true));
                    continue;
                }
                ScriptInstruction::ExitUnlock => {
                    effect!(ScriptEffect::ExitLock(false));
                    continue;
                }
                ScriptInstruction::BackgroundClear => {
                    background = None;
                    continue;
                }
                ScriptInstruction::PropsClear => {
                    props = None;
                    continue;
                }
                ScriptInstruction::AliasClear => {
                    aliases.clear();
                    continue;
                }
                ScriptInstruction::ClearSound => {
                    playing_audio = Some(AudioCommand::StopSfx);
                    persistent_audio = false;
                    continue;
                }
                ScriptInstruction::SetAmbienceDefault => {
                    ambience_sound_override = None;
                    continue;
                }
                ScriptInstruction::Music(music) => {
                    music_change = Some(music);
                    continue;
                }
                ScriptInstruction::Ambience(enabled) => {
                    ambience_enabled = enabled;
                    continue;
                }
                ScriptInstruction::SetAmbienceSound(path) => {
                    ambience_sound_override = Some(path);
                    continue;
                }
                ScriptInstruction::Height { character, factor } => {
                    character_height_factors.insert(character.clone(), factor);
                    set_displayed_character_height_factor(
                        &mut displayed_characters,
                        &character,
                        factor,
                    );
                    continue;
                }
                ScriptInstruction::HeightReset(character) => {
                    character_height_factors.remove(&character);
                    set_displayed_character_height_factor(
                        &mut displayed_characters,
                        &character,
                        1.0,
                    );
                    continue;
                }
                ScriptInstruction::DialogueBox(style) => {
                    dialogue_box_style = style;
                    continue;
                }
                ScriptInstruction::CharacterActivation => {
                    let building = parts[1].to_ascii_lowercase();
                    let location = parts[2].to_ascii_lowercase();
                    let character = parts[4].to_ascii_lowercase();
                    let initial_time = parts[3].parse::<u8>().unwrap_or(0);
                    let mut activation = CharacterActivation {
                        character: character.clone(),
                        displayed_characters: vec![(character.clone(), "default".to_string())],
                        time: initial_time,
                        days: None,
                        position: None,
                    };
                    let mut times = vec![initial_time];
                    let mut dialogue_id = None;
                    let mut priority = 0;
                    let mut condition = None;
                    let mut id =
                        format!("{}:{}:{}:{}", building, location, character, initial_time);
                    let mut i = 5;
                    while i < parts.len() {
                        match parts[i] {
                            "$days" => {
                                let mut days = Vec::new();
                                i += 1;
                                while i < parts.len() && !parts[i].starts_with('$') {
                                    days.push(parse_weekday(parts[i], "activation")?);
                                    i += 1;
                                }
                                activation.days = Some(days);
                            }
                            "$times" => {
                                times.clear();
                                i += 1;
                                while i < parts.len() && !parts[i].starts_with('$') {
                                    let value = parts[i].parse::<u8>().map_err(|_| {
                                        ggez::GameError::CustomError(format!(
                                            "invalid activation time '{}'",
                                            parts[i]
                                        ))
                                    })?;
                                    if !crate::game_config::is_valid_time(value) {
                                        return Err(ggez::GameError::CustomError(format!(
                                            "invalid activation time '{}' (outside tuning.json time_period_count)",
                                            value
                                        )));
                                    }
                                    times.push(value);
                                    i += 1;
                                }
                            }
                            "$outfit" if i + 1 < parts.len() => {
                                activation.displayed_characters =
                                    vec![(character.clone(), parts[i + 1].to_string())];
                                i += 2;
                            }
                            "$characters" => {
                                activation.displayed_characters = displayed_characters
                                    .iter()
                                    .map(|shown| {
                                        (
                                            shown.name.to_ascii_lowercase(),
                                            alt_outfits
                                                .get(&shown.name.to_ascii_lowercase())
                                                .cloned()
                                                .unwrap_or_else(|| "default".to_string()),
                                        )
                                    })
                                    .collect();
                                i += 1;
                            }
                            "$dialogue" if i + 1 < parts.len() => {
                                dialogue_id = Some(parts[i + 1].to_string());
                                i += 2;
                            }
                            "$priority" if i + 1 < parts.len() => {
                                priority = parts[i + 1].parse::<i32>().map_err(|_| {
                                    ggez::GameError::CustomError(format!(
                                        "invalid presence priority '{}'",
                                        parts[i + 1]
                                    ))
                                })?;
                                i += 2;
                            }
                            "$id" if i + 1 < parts.len() => {
                                id = parts[i + 1].to_ascii_lowercase();
                                i += 2;
                            }
                            "$at" if i + 1 < parts.len() => {
                                let name = parts[i + 1].to_ascii_lowercase();
                                if !crate::stage_positions::contains(&name) {
                                    return Err(ggez::GameError::CustomError(format!(
                                        "unknown stage position '{}' (see {})",
                                        name,
                                        crate::stage_positions::config_path().display()
                                    )));
                                }
                                activation.position = Some(name);
                                i += 2;
                            }
                            "$requires" => {
                                let (parsed, end) = parse_condition_expr(&parts, i + 1)
                                    .map_err(ggez::GameError::CustomError)?;
                                if parsed.contains_chance() {
                                    return Err(ggez::GameError::CustomError(
                                        "presence $requires cannot use chance".to_string(),
                                    ));
                                }
                                condition = Some(parsed);
                                i = end;
                            }
                            flag => {
                                return Err(ggez::GameError::CustomError(format!(
                                    "unknown character activation flag '{}'",
                                    flag
                                )));
                            }
                        }
                    }
                    if times.is_empty() {
                        return Err(ggez::GameError::CustomError(
                            "$times requires at least one time".to_string(),
                        ));
                    }
                    effect!(ScriptEffect::Presence(CharacterPresence {
                        id,
                        character,
                        displayed_characters: activation.displayed_characters,
                        building,
                        location,
                        times,
                        days: activation.days,
                        dialogue_id,
                        priority,
                        condition,
                        position: activation.position,
                    }));
                    continue;
                }
                ScriptInstruction::SetNextInteraction => {
                    let character = parts[1].to_ascii_lowercase();
                    let dialogue_id = parts[2].to_string();
                    let mut building = None;
                    let mut location = None;
                    let mut label = "Talk".to_string();
                    let mut priority = 50;
                    let mut repeat = InteractionRepeat::Once;
                    let mut id = None;
                    let mut condition = None;
                    let mut i = 3;
                    while i < parts.len() {
                        match parts[i] {
                            "$building" if i + 1 < parts.len() => {
                                building = Some(parts[i + 1].to_ascii_lowercase());
                                i += 2;
                            }
                            "$location" if i + 1 < parts.len() => {
                                location = Some(parts[i + 1].to_ascii_lowercase());
                                i += 2;
                            }
                            "$label" if i + 1 < parts.len() => {
                                label = parts[i + 1].to_string();
                                i += 2;
                            }
                            "$priority" if i + 1 < parts.len() => {
                                priority = parts[i + 1].parse::<i32>().map_err(|_| {
                                    ggez::GameError::CustomError(format!(
                                        "invalid interaction priority '{}'",
                                        parts[i + 1]
                                    ))
                                })?;
                                i += 2;
                            }
                            "$id" if i + 1 < parts.len() => {
                                id = Some(parts[i + 1].to_ascii_lowercase());
                                i += 2;
                            }
                            "$once" => {
                                repeat = InteractionRepeat::Once;
                                i += 1;
                            }
                            "$persistent" => {
                                repeat = InteractionRepeat::Persistent;
                                i += 1;
                            }
                            "$requires" => {
                                let (parsed, end) = parse_condition_expr(&parts, i + 1)
                                    .map_err(ggez::GameError::CustomError)?;
                                if parsed.contains_chance() {
                                    return Err(ggez::GameError::CustomError(
                                        "interaction $requires cannot use chance".to_string(),
                                    ));
                                }
                                condition = Some(parsed);
                                i = end;
                            }
                            flag => {
                                return Err(ggez::GameError::CustomError(format!(
                                    "unknown $set_next_interaction flag '{}'",
                                    flag
                                )));
                            }
                        }
                    }
                    let building = building.expect("compile requires $building");
                    let location = location.expect("compile requires $location");
                    crate::interactions::dialogue_id_path(&dialogue_id)
                        .map_err(ggez::GameError::CustomError)?;
                    effect!(ScriptEffect::Interaction(InteractionOverride {
                        id: id
                            .unwrap_or_else(|| format!("{}:{}:{}", building, location, character)),
                        character,
                        dialogue_id,
                        label,
                        building,
                        location,
                        priority,
                        repeat,
                        times: None,
                        days: None,
                        condition,
                    }));
                    continue;
                }
                ScriptInstruction::ClearNextInteraction => {
                    let character = parts[1].to_ascii_lowercase();
                    let building = parts
                        .windows(2)
                        .find(|pair| pair[0] == "$building")
                        .map(|pair| pair[1].to_ascii_lowercase())
                        .expect("compile requires $building");
                    let location = parts
                        .windows(2)
                        .find(|pair| pair[0] == "$location")
                        .map(|pair| pair[1].to_ascii_lowercase())
                        .expect("compile requires $location");
                    effect!(ScriptEffect::ClearInteraction(InteractionClear {
                        character,
                        building,
                        location,
                    }));
                    continue;
                }
                ScriptInstruction::InteractionOffer => {
                    let id = parts[1].to_ascii_lowercase();
                    let character = parts[2].to_ascii_lowercase();
                    let dialogue_id = parts[3].to_string();
                    let mut label = None;
                    let mut building = None;
                    let mut location = None;
                    let mut times = None;
                    let mut days = None;
                    let mut priority = 25;
                    let mut repeat = InteractionRepeat::Persistent;
                    let mut condition = None;
                    let mut i = 4;
                    while i < parts.len() {
                        match parts[i] {
                            "$label" if i + 1 < parts.len() => {
                                label = Some(parts[i + 1].to_string());
                                i += 2;
                            }
                            "$building" if i + 1 < parts.len() => {
                                building = Some(parts[i + 1].to_ascii_lowercase());
                                i += 2;
                            }
                            "$location" if i + 1 < parts.len() => {
                                location = Some(parts[i + 1].to_ascii_lowercase());
                                i += 2;
                            }
                            "$times" => {
                                let mut values = Vec::new();
                                i += 1;
                                while i < parts.len() && !parts[i].starts_with('$') {
                                    let value = parts[i].parse::<u8>().map_err(|_| {
                                        ggez::GameError::CustomError(format!(
                                            "invalid interaction time '{}'",
                                            parts[i]
                                        ))
                                    })?;
                                    if !crate::game_config::is_valid_time(value) {
                                        return Err(ggez::GameError::CustomError(format!(
                                            "invalid interaction time '{}' (outside tuning.json time_period_count)",
                                            value
                                        )));
                                    }
                                    values.push(value);
                                    i += 1;
                                }
                                times = Some(values);
                            }
                            "$days" => {
                                let mut values = Vec::new();
                                i += 1;
                                while i < parts.len() && !parts[i].starts_with('$') {
                                    values.push(parse_weekday(parts[i], "interaction")?);
                                    i += 1;
                                }
                                days = Some(values);
                            }
                            "$priority" if i + 1 < parts.len() => {
                                priority = parts[i + 1].parse::<i32>().map_err(|_| {
                                    ggez::GameError::CustomError(format!(
                                        "invalid interaction priority '{}'",
                                        parts[i + 1]
                                    ))
                                })?;
                                i += 2;
                            }
                            "$once" => {
                                repeat = InteractionRepeat::Once;
                                i += 1;
                            }
                            "$persistent" => {
                                repeat = InteractionRepeat::Persistent;
                                i += 1;
                            }
                            "$requires" => {
                                let (parsed, end) = parse_condition_expr(&parts, i + 1)
                                    .map_err(ggez::GameError::CustomError)?;
                                if parsed.contains_chance() {
                                    return Err(ggez::GameError::CustomError(
                                        "interaction $requires cannot use chance".to_string(),
                                    ));
                                }
                                condition = Some(parsed);
                                i = end;
                            }
                            flag => {
                                return Err(ggez::GameError::CustomError(format!(
                                    "unknown $interaction_offer flag '{}'",
                                    flag
                                )));
                            }
                        }
                    }
                    crate::interactions::dialogue_id_path(&dialogue_id)
                        .map_err(ggez::GameError::CustomError)?;
                    effect!(ScriptEffect::Interaction(InteractionOverride {
                        id,
                        character,
                        dialogue_id,
                        label: label.expect("compile requires $label"),
                        building: building.expect("compile requires $building"),
                        location: location.expect("compile requires $location"),
                        priority,
                        repeat,
                        times,
                        days,
                        condition,
                    }));
                    continue;
                }
                ScriptInstruction::DisappearCharacter(character) => {
                    if let Some(id_index) = parts.iter().position(|part| *part == "$id") {
                        let id = parts.get(id_index + 1).ok_or_else(|| {
                            ggez::GameError::CustomError(
                                "$disappear_character $id requires a value".to_string(),
                            )
                        })?;
                        effect!(ScriptEffect::RemovePresence(PresenceRemoval::Id(
                            id.to_ascii_lowercase()
                        )));
                    } else if let (Some(building), Some(location)) = (
                        parts
                            .windows(2)
                            .find(|pair| pair[0] == "$building")
                            .map(|pair| pair[1].to_ascii_lowercase()),
                        parts
                            .windows(2)
                            .find(|pair| pair[0] == "$location")
                            .map(|pair| pair[1].to_ascii_lowercase()),
                    ) {
                        effect!(ScriptEffect::RemovePresence(PresenceRemoval::Scoped {
                            character,
                            building,
                            location,
                        }));
                    } else {
                        effect!(ScriptEffect::RemovePresence(PresenceRemoval::Character(
                            character
                        )));
                    }
                    continue;
                }
                ScriptInstruction::UnlockApp(app) => {
                    effect!(ScriptEffect::UnlockApp(app));
                    continue;
                }
                ScriptInstruction::Sound {
                    path,
                    looped,
                    persistent,
                } => {
                    persistent_audio = persistent;
                    playing_audio = Some(AudioCommand::PlaySfx {
                        path: format!("/sounds/{}", path),
                        looped,
                        persistent,
                    });
                    continue;
                }
                ScriptInstruction::Stats => {
                    let rewards = parse_stats(&parts).map_err(|error| {
                        ggez::GameError::CustomError(format!(
                            "{}:{}: {}",
                            source_line.file, source_line.number, error
                        ))
                    })?;
                    effect!(ScriptEffect::Resources(rewards));
                    continue;
                }
                ScriptInstruction::NameReveal(names) => {
                    name_reveal.extend(names);
                    continue;
                }
                ScriptInstruction::Label(name) => {
                    pending_label = Some(name);
                    continue;
                }
                ScriptInstruction::Jump(target) => {
                    attach_to_previous!(DialogueJump {
                        target: FlowTarget::Label(target),
                        condition: None,
                    });
                    continue;
                }
                ScriptInstruction::Call(target) => {
                    attach_to_previous!(DialogueJump {
                        target: FlowTarget::Call(target),
                        condition: None,
                    });
                    continue;
                }
                ScriptInstruction::If(jump) => {
                    attach_to_previous!(jump);
                    continue;
                }
                ScriptInstruction::Set(set) => {
                    place!(LineOp::Set(set));
                    continue;
                }
                ScriptInstruction::Alias { character, alias } => {
                    aliases.insert(character, alias);
                    continue;
                }
                ScriptInstruction::Props(prop) => {
                    props.get_or_insert_with(Vec::new).push(prop);
                    continue;
                }
                ScriptInstruction::ReceiveMessage => {
                    effect!(ScriptEffect::Message(parse_receive_message(&parts)));
                    continue;
                }
                ScriptInstruction::ReceiveMessageScript(id) => {
                    validate_message_script(&id).map_err(|error| {
                        ggez::GameError::CustomError(format!(
                            "{}:{}: {}",
                            source_line.file, source_line.number, error
                        ))
                    })?;
                    effect!(ScriptEffect::Message(PhoneMessageReward::IncomingScript(
                        id
                    )));
                    continue;
                }
                ScriptInstruction::SendMessageScript(id) => {
                    validate_message_script(&id).map_err(|error| {
                        ggez::GameError::CustomError(format!(
                            "{}:{}: {}",
                            source_line.file, source_line.number, error
                        ))
                    })?;
                    effect!(ScriptEffect::Message(PhoneMessageReward::OutgoingScript(
                        id
                    )));
                    continue;
                }
                ScriptInstruction::GetNumbers(numbers) => {
                    effect!(ScriptEffect::PhoneNumbers(numbers));
                    continue;
                }
                ScriptInstruction::Items => {
                    effect!(ScriptEffect::Items(parse_items(&parts)));
                    continue;
                }
                ScriptInstruction::DisabledGateway => {
                    effect!(ScriptEffect::DisableGateway(parse_disabled_gateway(&parts)));
                    continue;
                }
                ScriptInstruction::EnableGateway => {
                    if let Some(gateway) = parse_enable_gateway(&parts) {
                        effect!(ScriptEffect::EnableGateway(gateway));
                    }
                    continue;
                }
                ScriptInstruction::Background(image) => {
                    background = Some(image);
                    continue;
                }
                ScriptInstruction::Time { value, sticky } => {
                    time = value;
                    effect!(ScriptEffect::SetTime { value, sticky });
                    continue;
                }
                ScriptInstruction::Outfits(pairs) => {
                    alt_outfits = pairs.into_iter().collect();
                    continue;
                }
                ScriptInstruction::NewQuestFull => {
                    let quest = parse_new_quest(&parts).map_err(|error| {
                        ggez::GameError::CustomError(format!(
                            "{}:{}: {}",
                            source_line.file, source_line.number, error
                        ))
                    })?;
                    effect!(ScriptEffect::NewQuest(Box::new(quest)));
                    continue;
                }
                ScriptInstruction::Characters(list) => {
                    displayed_characters = adjust_displayed_characters(
                        &displayed_characters,
                        &list,
                        &alt_outfits,
                        &character_height_factors,
                        None,
                        None,
                    );
                    continue;
                }
                ScriptInstruction::ChangeEmotion { character, emotion } => {
                    adjust_single_displayed_character(
                        &mut displayed_characters,
                        &character,
                        &emotion,
                        &alt_outfits,
                        &aliases,
                    );
                    continue;
                }
                ScriptInstruction::Location {
                    building,
                    location,
                    sticky,
                } => {
                    new_building = Some(building);
                    if let Some(location) = location {
                        new_location = Some(location);
                    }
                    if sticky {
                        effect!(ScriptEffect::FinalLocation {
                            building: new_building.clone().unwrap(),
                            location: new_location.clone().unwrap(),
                        });
                    }
                    continue;
                }
                ScriptInstruction::Cutaway(text) => {
                    let building = new_building.as_deref().ok_or_else(|| {
                        ggez::GameError::CustomError(format!(
                            "{}:{}: $cutaway needs a current building",
                            source_line.file, source_line.number
                        ))
                    })?;
                    let art = crate::game_config::art_variant(
                        time,
                        building,
                        &player.day_background_overrides,
                    );
                    let facade = resolve_cutaway_facade(building, art).ok_or_else(|| {
                        ggez::GameError::CustomError(format!(
                            "{}:{}: no facade image found for building '{}'",
                            source_line.file, source_line.number, building
                        ))
                    })?;
                    let input_audio = if persistent_audio {
                        playing_audio.clone()
                    } else {
                        playing_audio.take()
                    };
                    dialogues.push(Dialogue {
                        name: crate::game_config::get().characters.narrator.clone(),
                        character_emotion: String::new(),
                        text,
                        image_scale: 1.0,
                        image_offset_x: 0.0,
                        image_offset_y: 0.0,
                        dialogue_box_style,
                        choice_menu: None,
                        scene_image: Some(facade),
                        cutaway: true,
                        audio: input_audio.into_iter().collect(),
                        displayed_characters: None,
                        new_location: new_location.clone(),
                        new_building: new_building.clone(),
                        time,
                        movie_scene: None,
                        background: None,
                        name_change: None,
                        word_change: None,
                        music_change: None,
                        ambience_enabled,
                        ambience_sound_override: ambience_sound_override.clone(),
                        props: None,
                        name_reveal: None,
                        label: None,
                        jumps: Vec::new(),
                        on_leave: Vec::new(),
                        handoff: None,
                        on_enter: Vec::new(),
                        option_of: None,
                    });
                    name_reveal.clear();
                    continue;
                }

                // Lines that produce a dialogue entry (or quest item) fall through to the
                // music-attach tail below.
                ScriptInstruction::Say => {
                    let dialogue = parse_dialogue(
                        &parts,
                        line_ctx!(),
                        &mut displayed_characters,
                        movie_scenes,
                    );
                    name_reveal.clear();
                    dialogues.push(dialogue);
                }
                ScriptInstruction::Choices(choice_count) => {
                    let mut choices_in_menu = Vec::new();

                    // Error prefix for a line inside this $choices block.
                    macro_rules! choice_error {
                        ($line:expr, $prefix:expr, $error:expr) => {
                            ggez::GameError::CustomError(format!(
                                "{}:{}: {}{}",
                                $line.file, $line.number, $prefix, $error
                            ))
                        };
                    }

                    // Process each choice group: [$if <expr>] choice line, response line,
                    // consequence line (triples, or "none") with an optional trailing $jump.
                    for _ in 0..choice_count {
                        let mut choice_display_characters = displayed_characters.clone();

                        let mut choice_source = next_choice_line(&source_lines, &mut cursor)
                            .map_err(ggez::GameError::ResourceLoadError)?;
                        let mut choice_tokens = tokenize_line(choice_source.text.trim_start())
                            .map_err(|e| choice_error!(choice_source, "", e))?;

                        // Optional gates before the choice line: `$if <expr>` hides the option
                        // while the condition fails, `$if_locked <expr>` shows it greyed out
                        // and unselectable instead. An option may carry both.
                        let mut condition = None;
                        let mut locked_condition = None;
                        while let Some(gate) = choice_tokens
                            .first()
                            .map(String::as_str)
                            .filter(|first| matches!(*first, "$if" | "$if_locked"))
                        {
                            let gate_parts: Vec<&str> =
                                choice_tokens.iter().map(String::as_str).collect();
                            let (expr, end) =
                                parse_condition_expr(&gate_parts, 1).map_err(|e| {
                                    choice_error!(choice_source, "invalid choice condition: ", e)
                                })?;
                            if end != gate_parts.len() {
                                return Err(choice_error!(
                                    choice_source,
                                    "invalid choice condition: ",
                                    format!(
                                        "unexpected token '{}' (a gate takes no jump; put $jump on the consequence line)",
                                        gate_parts[end]
                                    )
                                ));
                            }
                            if gate == "$if" {
                                condition = Some(expr);
                            } else {
                                locked_condition = Some(expr);
                            }
                            choice_source = next_choice_line(&source_lines, &mut cursor)
                                .map_err(ggez::GameError::ResourceLoadError)?;
                            choice_tokens = tokenize_line(choice_source.text.trim_start())
                                .map_err(|e| choice_error!(choice_source, "", e))?;
                        }

                        let choice_parts: Vec<&str> =
                            choice_tokens.iter().map(String::as_str).collect();
                        compile_instruction(&choice_parts).map_err(|error| {
                            choice_error!(choice_source, "invalid choice: ", error)
                        })?;
                        let choice_dialogue = parse_dialogue(
                            &choice_parts,
                            line_ctx!(),
                            &mut choice_display_characters,
                            movie_scenes,
                        );
                        name_reveal.clear();

                        let response_source = next_choice_line(&source_lines, &mut cursor)
                            .map_err(ggez::GameError::ResourceLoadError)?;
                        let response_tokens = tokenize_line(response_source.text.trim_start())
                            .map_err(|e| choice_error!(response_source, "", e))?;
                        let response_parts: Vec<&str> =
                            response_tokens.iter().map(String::as_str).collect();
                        compile_instruction(&response_parts).map_err(|error| {
                            choice_error!(response_source, "invalid choice response: ", error)
                        })?;
                        let response_dialogue = parse_dialogue(
                            &response_parts,
                            line_ctx!(),
                            &mut choice_display_characters,
                            movie_scenes,
                        );
                        name_reveal.clear();

                        let consequence_source = next_choice_line(&source_lines, &mut cursor)
                            .map_err(ggez::GameError::ResourceLoadError)?;
                        let consequence_tokens =
                            tokenize_line(consequence_source.text.trim_start())
                                .map_err(|e| choice_error!(consequence_source, "", e))?;
                        let mut consequence_parts: Vec<&str> =
                            consequence_tokens.iter().map(String::as_str).collect();

                        // Optional trailing "$jump <label>": picking this option routes there
                        // after its response line.
                        let mut option_jump = None;
                        if consequence_parts.len() >= 2
                            && consequence_parts[consequence_parts.len() - 2] == "$jump"
                        {
                            option_jump =
                                Some(consequence_parts[consequence_parts.len() - 1].to_string());
                            consequence_parts.truncate(consequence_parts.len() - 2);
                        }

                        validate_consequence_instruction(&consequence_parts)
                            .map_err(|error| choice_error!(consequence_source, "", error))?;
                        let consequences = if consequence_parts == ["none"] {
                            Vec::new()
                        } else {
                            parse_consequences(&consequence_parts)
                        };

                        choices_in_menu.push(ParsedChoice {
                            choice_dialogue,
                            response_dialogue,
                            consequences,
                            condition,
                            locked_condition,
                            jump: option_jump,
                        });
                    }

                    // The menu, then each option as two ordinary lines: the picked line (which
                    // applies the option's consequences when the reader arrives) and the
                    // response (which continues after the menu, see `lower_choice_menus`).
                    let menu_index = dialogues.len();
                    let mut options = Vec::with_capacity(choices_in_menu.len());
                    let mut option_lines = Vec::with_capacity(choices_in_menu.len() * 2);
                    for (option, parsed) in choices_in_menu.into_iter().enumerate() {
                        let line = menu_index + 1 + option * 2;
                        options.push(ChoiceOption {
                            text: parsed.choice_dialogue.text.clone(),
                            line,
                            condition: parsed.condition,
                            locked_condition: parsed.locked_condition,
                        });
                        let mut choice_line = parsed.choice_dialogue;
                        choice_line.option_of = Some(OptionSlot {
                            menu: menu_index,
                            option,
                            step: 0,
                        });
                        if !parsed.consequences.is_empty() {
                            choice_line.on_enter.push(LineOp::Effect(Box::new(
                                ScriptEffect::Consequences(parsed.consequences),
                            )));
                        }
                        let mut response_line = parsed.response_dialogue;
                        response_line.option_of = Some(OptionSlot {
                            menu: menu_index,
                            option,
                            step: 1,
                        });
                        if let Some(target) = parsed.jump {
                            response_line.jumps.push(DialogueJump {
                                target: FlowTarget::Label(target),
                                condition: None,
                            });
                        }
                        option_lines.push(choice_line);
                        option_lines.push(response_line);
                    }

                    dialogues.push(Dialogue {
                        name: String::new(),
                        character_emotion: String::new(),
                        text: String::new(),
                        image_scale: 0.0,
                        image_offset_x: 0.0,
                        image_offset_y: 0.0,
                        dialogue_box_style,
                        choice_menu: Some(ChoiceMenu { choices: options }),
                        scene_image: None,
                        cutaway: false,
                        audio: Vec::new(),
                        displayed_characters: None,
                        new_location: new_location.clone(),
                        new_building: new_building.clone(),
                        time,
                        movie_scene: None,
                        background: background.clone(),
                        name_change: None,
                        word_change: None,
                        music_change: None,
                        ambience_enabled,
                        ambience_sound_override: ambience_sound_override.clone(),
                        props: props.clone(),
                        name_reveal: None,
                        label: None,
                        jumps: Vec::new(),
                        on_leave: Vec::new(),
                        handoff: None,
                        on_enter: Vec::new(),
                        option_of: None,
                    });
                    dialogues.extend(option_lines);
                }
                ScriptInstruction::Scene => {
                    let dialogue = parse_scene_dialogue(&parts, line_ctx!());
                    name_reveal.clear();
                    dialogues.push(dialogue);
                }
                ScriptInstruction::Movie => {
                    let dialogue = parse_movie_dialogue(&parts, line_ctx!(), movie_scenes);
                    name_reveal.clear();
                    dialogues.push(dialogue);
                }
                ScriptInstruction::Minigame(game) => {
                    let dialogue = parse_handoff_dialogue(Handoff::MiniGame(game), line_ctx!());
                    name_reveal.clear();
                    dialogues.push(dialogue);
                }
                ScriptInstruction::Screen(name) => {
                    let dialogue = parse_handoff_dialogue(Handoff::Screen(name), line_ctx!());
                    name_reveal.clear();
                    dialogues.push(dialogue);
                }
                ScriptInstruction::NewQuestItem => {
                    let quest_item = parse_new_quest_item(&parts).map_err(|error| {
                        ggez::GameError::CustomError(format!(
                            "{}:{}: {}",
                            source_line.file, source_line.number, error
                        ))
                    })?;
                    effect!(ScriptEffect::NewQuestItem(quest_item));
                }
                ScriptInstruction::ChangeName => {
                    let dialogue = parse_scene_text_change(&parts, line_ctx!(), false);
                    name_reveal.clear();
                    dialogues.push(dialogue);
                }
                ScriptInstruction::ChangeWord => {
                    let dialogue = parse_scene_text_change(&parts, line_ctx!(), true);
                    name_reveal.clear();
                    dialogues.push(dialogue);
                }
            }

            // A pending `$music` belongs to the line this instruction produced (for a choice
            // block, the menu rather than its option lines).
            if dialogues.len() > attach_marker && music_change.is_some() {
                dialogues[attach_marker].music_change = music_change.take();
            }
        }

        // The final instruction's line still needs its label and arrival directives.
        if dialogues.len() > attach_marker {
            if pending_label.is_some() && dialogues.len() > label_marker {
                dialogues[label_marker].label = pending_label.take();
            }
            dialogues[attach_marker].on_enter.append(&mut pending_enter);
        }
        if let Some(label) = &pending_label {
            log::warn!(
                "{}: $label {} at the end of the script has no line to mark",
                file_path,
                label
            );
        }
        if !pending_enter.is_empty() {
            // Directives after a trailing $label (or in a script without lines) can never run;
            // keep them on the last line so they are not silently dropped.
            match dialogues.last_mut() {
                Some(last) => {
                    for op in pending_enter.drain(..) {
                        match op {
                            LineOp::Jump(jump) => last.jumps.push(jump),
                            other => last.on_leave.push(other),
                        }
                    }
                }
                None => pending_enter.clear(),
            }
        }

        lower_choice_menus(&mut dialogues);

        Ok(DialogueSequence {
            dialogues,
            source_files,
        })
    }
}

// A `$days` value: a weekday index below tuning.json `days_per_week`.
fn parse_weekday(token: &str, context: &str) -> GameResult<u8> {
    let days_per_week = crate::game_config::get().tuning.days_per_week;
    match token.parse::<u8>() {
        Ok(day) if day < days_per_week => Ok(day),
        _ => Err(ggez::GameError::CustomError(format!(
            "invalid {} day '{}' (expected 0..{}, see tuning.json days_per_week)",
            context,
            token,
            days_per_week.saturating_sub(1)
        ))),
    }
}

// One choice group as written, before it is lowered into lines.
struct ParsedChoice {
    choice_dialogue: Dialogue,
    response_dialogue: Dialogue,
    consequences: Vec<Consequence>,
    condition: Option<ConditionExpr>,
    locked_condition: Option<ConditionExpr>,
    jump: Option<String>,
}

// Directives written after a `$choices` block attach to the menu line, but a menu is never left
// like a normal line — the reader leaves through one option's response. Copy them onto every
// response (after the option's own `$jump`), then add a final jump past the option lines so the
// story continues after the block.
fn lower_choice_menus(dialogues: &mut [Dialogue]) {
    for menu_index in 0..dialogues.len() {
        let Some(option_count) = dialogues[menu_index]
            .choice_menu
            .as_ref()
            .map(|menu| menu.choices.len())
        else {
            continue;
        };
        let jumps = std::mem::take(&mut dialogues[menu_index].jumps);
        let on_leave = std::mem::take(&mut dialogues[menu_index].on_leave);
        let after_block = menu_index + 1 + option_count * 2;
        for option in 0..option_count {
            let response = &mut dialogues[menu_index + 2 + option * 2];
            response.on_leave.extend(on_leave.iter().cloned());
            response.jumps.extend(jumps.iter().cloned());
            response.jumps.push(DialogueJump {
                target: FlowTarget::Index(after_block),
                condition: None,
            });
        }
    }
}

// Everything a single script line needs from the surrounding parse state. Immutable borrows
// for the long-lived maps, owned values for the per-line state (each line builds its own
// context). Replaces the 10+ positional arguments the parse_* functions used to take.
pub(crate) struct ParseContext<'a> {
    pub(crate) dialogue_path: &'a str,
    pub(crate) new_location: &'a Option<String>,
    pub(crate) new_building: &'a Option<String>,
    pub(crate) time: u8,
    pub(crate) background: Option<String>,
    pub(crate) props: Option<Vec<String>>,
    pub(crate) name_reveal: Option<Vec<String>>,
    pub(crate) input_audio: Option<AudioCommand>,
    pub(crate) alt_outfits: &'a HashMap<String, String>,
    pub(crate) aliases: &'a HashMap<String, String>,
    pub(crate) dialogue_box_style: DialogueBoxStyle,
    pub(crate) ambience_enabled: bool,
    pub(crate) ambience_sound_override: Option<String>,
}

pub(crate) fn parse_dialogue(
    parts: &[&str],
    ctx: ParseContext,
    displayed_characters: &mut [DisplayedCharacter],
    movie_scenes: &mut Vec<MoviePlaying>,
) -> Dialogue {
    if parts[0] == "$movie" {
        return parse_movie_dialogue(parts, ctx, movie_scenes);
    } else if parts[0] == "$scene" {
        return parse_scene_dialogue(parts, ctx);
    }
    let ParseContext {
        dialogue_path,
        new_location,
        new_building,
        time,
        background,
        props,
        name_reveal,
        input_audio,
        alt_outfits,
        aliases,
        dialogue_box_style,
        ambience_enabled,
        ambience_sound_override,
    } = ctx;
    // Extract the dialogue text. The tokenizer hands quoted text over as a single token
    // (spacing preserved), so this is either that token or a run of bare words up to the
    // first parameter-looking token.
    {
        let mut text_parts: Vec<&str> = Vec::new();
        let mut i = 2; // Start after character name and emotion

        while i < parts.len() {
            let part = parts[i];
            if part.starts_with('"') {
                // The whole quoted text in one token; parameters follow.
                text_parts.push(unquote(part));
                i += 1;
                break;
            } else if part.ends_with(".wav")
                || part.ends_with(".mp3")
                || part.parse::<f32>().is_ok()
            {
                // Parameters begin
                break;
            } else {
                // Unquoted word
                text_parts.push(part);
            }
            i += 1;
        }

        let text = text_parts.join(" ");

        // Get the remaining parts after the text
        let remaining_parts: Vec<&str> = if i < parts.len() {
            parts[i..].to_vec()
        } else {
            Vec::new()
        };

        // Get audio file (part that ends with .wav)
        let audio_path = parse_audio_path(&remaining_parts, dialogue_path);

        // Get numerical parts (excluding the audio file)
        let num_parts: Vec<&str> = remaining_parts
            .iter()
            .filter(|&&s| !s.ends_with(".wav") && !s.ends_with(".mp3"))
            .copied()
            .collect();

        adjust_single_displayed_character(
            displayed_characters,
            &parts[0].to_string().to_lowercase(),
            parts[1],
            alt_outfits,
            aliases,
        );

        Dialogue {
            name: if parts[0].to_string().to_lowercase() == "none" {
                "".to_string()
            } else {
                parts[0].to_string().to_lowercase()
            },
            character_emotion: parts[1].to_string(),
            text,
            image_scale: num_parts
                .first()
                .and_then(|s| s.parse().ok())
                .unwrap_or(1.0),
            image_offset_x: num_parts.get(1).and_then(|s| s.parse().ok()).unwrap_or(0.0),
            image_offset_y: num_parts.get(2).and_then(|s| s.parse().ok()).unwrap_or(0.0),
            dialogue_box_style,
            choice_menu: None,
            scene_image: None,
            cutaway: false,
            audio: line_audio_commands(input_audio, audio_path),
            displayed_characters: Some(displayed_characters.to_vec()),
            new_location: new_location.clone(),
            new_building: new_building.clone(),
            time,
            movie_scene: None,
            background: background.clone(),
            name_change: None,
            word_change: None,
            music_change: None,
            ambience_enabled,
            ambience_sound_override,
            props,
            name_reveal,
            label: None,
            jumps: Vec::new(),
            on_leave: Vec::new(),
            handoff: None,
            on_enter: Vec::new(),
            option_of: None,
        }
    }
}

pub(crate) fn parse_handoff_dialogue(handoff: Handoff, ctx: ParseContext) -> Dialogue {
    let ParseContext {
        new_location,
        new_building,
        time,
        background,
        props,
        name_reveal,
        input_audio,
        dialogue_box_style,
        ambience_enabled,
        ambience_sound_override,
        ..
    } = ctx;
    Dialogue {
        text: String::new(),
        name: String::new(),
        character_emotion: String::new(),
        image_scale: 1.0,
        image_offset_x: 0.0,
        image_offset_y: 0.0,
        dialogue_box_style,
        choice_menu: None,
        scene_image: None,
        cutaway: false,
        audio: input_audio.into_iter().collect(),
        displayed_characters: None,
        new_location: new_location.clone(),
        new_building: new_building.clone(),
        time,
        movie_scene: None,
        background,
        name_change: None,
        word_change: None,
        music_change: None,
        ambience_enabled,
        ambience_sound_override,
        props,
        name_reveal,
        label: None,
        jumps: Vec::new(),
        on_leave: Vec::new(),
        handoff: Some(handoff),
        on_enter: Vec::new(),
        option_of: None,
    }
}

// example of a scene dialogue line:
// $scene rainy_new_york_day rose "This is where he was born. Our hero. My hero..." 0.wav
pub(crate) fn parse_scene_dialogue(parts: &[&str], ctx: ParseContext) -> Dialogue {
    let ParseContext {
        dialogue_path,
        new_location,
        new_building,
        time,
        background,
        props,
        name_reveal,
        input_audio,
        dialogue_box_style,
        ambience_enabled,
        ambience_sound_override,
        ..
    } = ctx;
    // The optional payload begins with a speaker name. An audio file directly after the scene
    // path is instead a command-only scene (`$scene <image> <audio>`), so it must not become an
    // unknown speaker with synthesized `...` dialogue.
    if parts
        .get(2)
        .is_some_and(|part| !part.ends_with(".wav") && !part.ends_with(".mp3"))
    {
        let name = parts[2];

        // Get text parts starting from index 3 (after $scene, scene_name, and character_name)
        let text_parts: Vec<&str> = parts[3..]
            .iter()
            .take_while(|s| !s.ends_with(".wav") && !s.ends_with(".mp3"))
            .copied()
            .collect();

        let text = if text_parts.is_empty() {
            "...".to_string()
        } else if text_parts[0].starts_with('"') {
            // Quoted text arrives as a single token from the tokenizer.
            unquote(text_parts[0]).to_string()
        } else {
            text_parts.join(" ")
        };

        // Replace [names]
        // Update scene image path construction
        let scene_image = parts[1];

        let scene_image_path = format!("/scenes/{}.webp", scene_image);

        // Get audio file (last part that ends with .wav)
        let audio_path = parse_audio_path(parts, dialogue_path);

        Dialogue {
            text,
            name: if name.to_string().to_lowercase() == "none" {
                "".to_string()
            } else {
                name.to_string().to_lowercase()
            },
            character_emotion: "none".to_string(),
            image_scale: 1.0,
            image_offset_x: 0.0,
            image_offset_y: 0.0,
            dialogue_box_style,
            choice_menu: None,
            scene_image: Some(scene_image_path),
            cutaway: false,
            audio: line_audio_commands(input_audio, audio_path),
            displayed_characters: None,
            new_location: new_location.clone(),
            new_building: new_building.clone(),
            time,
            movie_scene: None,
            background: background.clone(),
            name_change: None,
            word_change: None,
            music_change: None,
            ambience_enabled,
            ambience_sound_override,
            props,
            name_reveal,
            label: None,
            jumps: Vec::new(),
            on_leave: Vec::new(),
            handoff: None,
            on_enter: Vec::new(),
            option_of: None,
        }
    } else {
        // Update scene image path construction in the else block too
        let scene_image = parts[1];

        let scene_image_path = format!("/scenes/{}.webp", scene_image);

        let audio_path = parse_audio_path(parts, dialogue_path);

        Dialogue {
            text: "".to_string(),
            name: "".to_string(),
            character_emotion: "".to_string(),
            image_scale: 1.0,
            image_offset_x: 0.0,
            image_offset_y: 0.0,
            dialogue_box_style,
            choice_menu: None,
            scene_image: Some(scene_image_path),
            cutaway: false,
            audio: line_audio_commands(input_audio, audio_path),
            displayed_characters: None,
            new_location: new_location.clone(),
            new_building: new_building.clone(),
            time,
            movie_scene: None,
            background: background.clone(),
            name_change: None,
            word_change: None,
            music_change: None,
            ambience_enabled,
            ambience_sound_override,
            props,
            name_reveal,
            label: None,
            jumps: Vec::new(),
            on_leave: Vec::new(),
            handoff: None,
            on_enter: Vec::new(),
            option_of: None,
        }
    }
}

pub(crate) fn parse_scene_text_change(
    parts: &Vec<&str>,
    ctx: ParseContext,
    changes_word: bool,
) -> Dialogue {
    let ParseContext {
        dialogue_path,
        new_location,
        new_building,
        time,
        background,
        props,
        name_reveal,
        input_audio,
        dialogue_box_style,
        ambience_enabled,
        ambience_sound_override,
        ..
    } = ctx;
    if parts.len() > 2 {
        let name = parts[2];

        // Get text parts starting from index 3 (after $scene, scene_name, and character_name)
        let text_parts: Vec<&str> = parts[3..]
            .iter()
            .take_while(|s| !s.ends_with(".wav") && !s.ends_with(".mp3"))
            .copied()
            .collect();

        let text = if text_parts.is_empty() {
            "...".to_string()
        } else if text_parts[0].starts_with('"') {
            // Quoted text arrives as a single token from the tokenizer.
            unquote(text_parts[0]).to_string()
        } else {
            text_parts.join(" ")
        };

        // Replace [names]

        // Update scene image path construction
        let scene_image = parts[1];

        let scene_image_path = format!("/scenes/{}.webp", scene_image);

        // Get audio file (last part that ends with .wav)
        let audio_path = parse_audio_path(parts, dialogue_path);

        Dialogue {
            text,
            name: "".to_string(),
            character_emotion: "none".to_string(),
            image_scale: 1.0,
            image_offset_x: 0.0,
            image_offset_y: 0.0,
            dialogue_box_style,
            choice_menu: None,
            scene_image: Some(scene_image_path),
            cutaway: false,
            audio: line_audio_commands(input_audio, audio_path),
            displayed_characters: None,
            new_location: new_location.clone(),
            new_building: new_building.clone(),
            time,
            movie_scene: None,
            background: background.clone(),
            name_change: (!changes_word).then(|| name.to_string()),
            word_change: changes_word.then(|| name.to_string()),
            music_change: None,
            ambience_enabled,
            ambience_sound_override,
            props,
            name_reveal,
            label: None,
            jumps: Vec::new(),
            on_leave: Vec::new(),
            handoff: None,
            on_enter: Vec::new(),
            option_of: None,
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
            dialogue_box_style,
            choice_menu: None,
            scene_image: Some(scene_image_path),
            cutaway: false,
            audio: input_audio.into_iter().collect(),
            displayed_characters: None,
            new_location: new_location.clone(),
            new_building: new_building.clone(),
            time,
            movie_scene: None,
            background: background.clone(),
            name_change: None,
            word_change: None,
            music_change: None,
            ambience_enabled,
            ambience_sound_override,
            props,
            name_reveal,
            label: None,
            jumps: Vec::new(),
            on_leave: Vec::new(),
            handoff: None,
            on_enter: Vec::new(),
            option_of: None,
        }
    }
}

pub(crate) fn parse_movie_dialogue(
    parts: &[&str],
    ctx: ParseContext,
    movie_scenes: &mut Vec<MoviePlaying>,
) -> Dialogue {
    let ParseContext {
        dialogue_path,
        new_location,
        new_building,
        time,
        background,
        props,
        name_reveal,
        input_audio,
        dialogue_box_style,
        ambience_enabled,
        ambience_sound_override,
        ..
    } = ctx;
    let mut movie_paths = vec![resolve_movie_asset_path(parts[1])];
    let mut movie_options = crate::MovieOptions::default();
    let mut movie_audio = None;

    // Compile modifiers and `+ next/movie` paths independently from speaker/text. This permits
    // modifiers before or after the dialogue payload without changing who the speaker is.
    let mut content_parts = Vec::new();
    let mut i = 2;
    while i < parts.len() {
        match parts[i] {
            "+" if i + 1 < parts.len() => {
                movie_paths.push(resolve_movie_asset_path(parts[i + 1]));
                i += 2;
            }
            "$no_loop" => {
                // Historical compatibility: `$no_loop` disabled ping-pong, while the ordered
                // sequence itself continued from its first clip after reaching the end.
                movie_options.end_behavior = crate::MovieEndBehavior::Loop;
                i += 1;
            }
            "$limit" if i + 1 < parts.len() => {
                movie_options.max_duration_seconds = parts[i + 1].parse::<f32>().ok();
                i += 2;
            }
            "$movie_audio" | "$movie_audio_loop" if i + 1 < parts.len() => {
                movie_audio = Some(MovieAudioTrack {
                    path: format!("/sounds/{}", parts[i + 1]),
                    looped: parts[i] == "$movie_audio_loop",
                });
                i += 2;
            }
            part => {
                content_parts.push(part);
                i += 1;
            }
        }
    }
    let mut movie_playing = MoviePlaying::new(movie_paths, movie_options)
        .expect("validated movie directive must produce a valid movie player");
    movie_playing.set_audio(movie_audio);
    movie_scenes.push(movie_playing);

    if !content_parts.is_empty() {
        let name = content_parts[0];

        // Get text parts starting from index 3 (after $scene, scene_name, and character_name)
        let text_parts: Vec<&str> = content_parts[1..]
            .iter()
            .take_while(|s| !s.ends_with(".wav") && !s.ends_with(".mp3"))
            .copied()
            .collect();

        let text = if text_parts.is_empty() {
            "...".to_string()
        } else if text_parts[0].starts_with('"') {
            // Quoted text arrives as a single token from the tokenizer.
            unquote(text_parts[0]).to_string()
        } else {
            text_parts.join(" ")
        };

        // Get audio file (last part that ends with .wav)
        let audio_path = parse_audio_path(&content_parts, dialogue_path);

        Dialogue {
            text,
            name: if name.to_string().to_lowercase() == "none" {
                "".to_string()
            } else {
                name.to_string().to_lowercase()
            },
            character_emotion: "none".to_string(),
            image_scale: 1.0,
            image_offset_x: 0.0,
            image_offset_y: 0.0,
            dialogue_box_style,
            choice_menu: None,
            scene_image: None,
            cutaway: false,
            audio: line_audio_commands(input_audio, audio_path),
            displayed_characters: None,
            new_location: new_location.clone(),
            new_building: new_building.clone(),
            time,
            movie_scene: Some(movie_scenes.len() - 1),
            background: background.clone(),
            name_change: None,
            word_change: None,
            music_change: None,
            ambience_enabled,
            ambience_sound_override,
            props,
            name_reveal,
            label: None,
            jumps: Vec::new(),
            on_leave: Vec::new(),
            handoff: None,
            on_enter: Vec::new(),
            option_of: None,
        }
    } else {
        Dialogue {
            text: "".to_string(),
            name: "".to_string(),
            character_emotion: "".to_string(),
            image_scale: 1.0,
            image_offset_x: 0.0,
            image_offset_y: 0.0,
            dialogue_box_style,
            choice_menu: None,
            scene_image: None,
            cutaway: false,
            audio: input_audio.into_iter().collect(),
            displayed_characters: None,
            new_location: new_location.clone(),
            new_building: new_building.clone(),
            time,
            movie_scene: Some(movie_scenes.len() - 1),
            background: background.clone(),
            name_change: None,
            word_change: None,
            music_change: None,
            ambience_enabled,
            ambience_sound_override,
            props,
            name_reveal,
            label: None,
            jumps: Vec::new(),
            on_leave: Vec::new(),
            handoff: None,
            on_enter: Vec::new(),
            option_of: None,
        }
    }
}

/// Dialogue scripts intentionally omit movie extensions. Prefer WebM when both encodings exist,
/// but use an existing MP4 instead of manufacturing a missing WebM path.
pub(crate) fn resolve_movie_asset_path(stem: &str) -> String {
    for extension in ["webm", "mp4"] {
        let runtime_path = format!("/movies/{}.{}", stem, extension);
        if crate::paths::game_path(&runtime_path).is_file() {
            return runtime_path;
        }
    }
    // Keep the historical path for a genuinely missing asset so diagnostics remain stable.
    format!("/movies/{}.webm", stem)
}

pub(crate) fn parse_new_quest_item(parts: &[&str]) -> Result<ParsedQuestItem, String> {
    let mut quest_item = QuestItem::default();
    let mut activation_condition = None;
    let mut staging = crate::quests::QuestStepStaging::default();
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
                        while j < parts.len() && !parts[j - 1].ends_with("\"") {
                            name.push(' ');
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
                // One or more character names: the first is the click target and dialogue
                // owner, the rest stand beside it as the step's cast. Names can be separate
                // arguments or use the compact `rose_susie` form.
                let mut names = Vec::new();
                let mut j = i + 1;
                while j < parts.len() && !parts[j].starts_with('$') {
                    names.extend(
                        parts[j]
                            .split('_')
                            .filter(|name| !name.is_empty())
                            .map(str::to_lowercase),
                    );
                    j += 1;
                }
                if names.is_empty() {
                    return Err("$activator requires at least one character".to_string());
                }
                quest_item.initiator = names[0].clone();
                if names.len() > 1 {
                    staging.cast = names;
                }
                i = j;
            }
            "$at" => {
                if i + 1 >= parts.len() || parts[i + 1].starts_with('$') {
                    return Err("$at requires a stage position name".to_string());
                }
                let name = parts[i + 1].to_lowercase();
                if !crate::stage_positions::contains(&name) {
                    return Err(format!(
                        "unknown stage position '{}' (see {})",
                        name,
                        crate::stage_positions::config_path().display()
                    ));
                }
                staging.position = Some(name);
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
                        while j < parts.len() && !parts[j - 1].ends_with("\"") {
                            item.push(' ');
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
                        quest_item
                            .item_requirements
                            .as_mut()
                            .unwrap()
                            .push(Item { item, amount });

                        i = j + 1; // Move past both the item name and amount
                        continue;
                    }
                }
                i += 2; // If we didn't handle it above, just move past the token
            }

            "$requires" => {
                if activation_condition.is_some() {
                    return Err("$new_quest_item accepts only one $requires expression".to_string());
                }
                let (condition, end) = parse_condition_expr(parts, i + 1)
                    .map_err(|error| format!("invalid quest activation condition: {}", error))?;
                if condition.contains_chance() {
                    return Err(
                        "quest activation conditions cannot use chance because they are evaluated repeatedly"
                            .to_string(),
                    );
                }
                if end != parts.len() {
                    return Err(format!(
                        "$requires must be the final quest-item field; unexpected token '{}'",
                        parts[end]
                    ));
                }
                activation_condition = Some(condition);
                i = end;
            }

            _ => i += 1,
        }
    }
    Ok(ParsedQuestItem {
        item: quest_item,
        activation_condition,
        staging: if staging.is_empty() {
            None
        } else {
            Some(staging)
        },
    })
}

pub(crate) fn parse_new_quest(parts: &[&str]) -> Result<ParsedQuest, String> {
    let mut quest = Quest::default();
    let mut activation_condition = None;
    let mut staging = None;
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
                        while j < parts.len() && !parts[j - 1].ends_with("\"") {
                            name.push(' ');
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
                let parsed = parse_new_quest_item(&quest_item_parts)?;
                activation_condition = parsed.activation_condition;
                staging = parsed.staging;
                quest.quest_item.push(parsed.item);
                break;
            }
            _ => i += 1,
        }
    }

    Ok(ParsedQuest {
        quest,
        activation_condition,
        staging,
    })
}

pub(crate) fn resource_random_defaults(id: &str) -> RewardRandomDefaults {
    let presentation = crate::game_config::get()
        .presentation
        .resources
        .iter()
        .find(|resource| resource.id.eq_ignore_ascii_case(id))
        .unwrap_or_else(|| panic!("validated resource '{}' is missing", id));
    RewardRandomDefaults {
        random_by_default: presentation.random_by_default,
        range: presentation.random_range,
        curve: presentation.chance_curve,
    }
}

pub(crate) fn stat_random_defaults(id: &str) -> RewardRandomDefaults {
    crate::game_config::stat(id).map_or(
        RewardRandomDefaults {
            // Legacy scripts contain ignored stats such as fame/loyalty. Keep those exact so
            // old content remains loadable; apply_consequences will continue warning/ignoring it.
            random_by_default: false,
            range: [1.0, 1.0],
            curve: 1.0,
        },
        |presentation| RewardRandomDefaults {
            random_by_default: presentation.random_by_default,
            range: presentation.random_range,
            curve: presentation.chance_curve,
        },
    )
}

pub(crate) fn parse_stats(parts: &[&str]) -> Result<Vec<ResourceReward>, String> {
    let mut rewards = Vec::new();
    let mut i = 1;

    while i < parts.len() {
        let id = parts[i].to_ascii_lowercase();
        let (amount, randomization, next) =
            parse_reward_value(parts, i + 1, &format!("{} reward", id))?;
        rewards.push(ResourceReward {
            id,
            amount,
            randomization,
        });
        i = next;
    }

    Ok(rewards)
}

pub(crate) fn parse_items(parts: &[&str]) -> Vec<Item> {
    let mut player_item_rewards: Vec<Item> = Vec::new();
    let mut i = 1;
    while i < parts.len() {
        let item_name = unquote(parts[i]).to_string();
        let (item_quantity, next) = if let Some(quantity) = parts.get(i + 1) {
            match quantity.parse::<i32>() {
                Ok(value) => (value, i + 2),
                Err(_) => (1, i + 1),
            }
        } else {
            (1, i + 1)
        };

        if let Some(existing_item) = player_item_rewards
            .iter_mut()
            .find(|item| item.item == item_name)
        {
            existing_item.amount += item_quantity;
        } else {
            player_item_rewards.push(Item {
                item: item_name,
                amount: item_quantity,
            });
        }
        i = next;
    }
    player_item_rewards
}

pub(crate) fn parse_disabled_gateway(parts: &[&str]) -> DisabledGateway {
    let mut disabled_gateway = DisabledGateway::default();
    let mut i = 1; // Start at 1 to skip the first "$disabled_gateway" token

    while i < parts.len() {
        if i + 1 >= parts.len() {
            break;
        }

        match parts[i] {
            "$building" => {
                disabled_gateway.building = parts[i + 1].to_string();
                i += 2;
            }
            "$location" => {
                disabled_gateway.location = parts[i + 1].to_string();
                i += 2;
            }
            "$time" => {
                disabled_gateway.time = Some(parts[i + 1].parse::<u8>().unwrap_or(0));
                disabled_gateway.any_time_disabled = false;
                i += 2;
            }
            "$gateway" => {
                disabled_gateway.gateway = parts[i + 1].to_string();
                i += 2;
            }
            "$any_time" => {
                disabled_gateway.any_time_disabled = parts[i + 1].to_lowercase() == "true";
                i += 2;
            }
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
                        message.push(' ');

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
            }
            "$unlockable_by_item" => {
                if i + 2 < parts.len() {
                    let item_name = parts[i + 1].to_string();
                    let item_quantity = parts[i + 2].parse::<u32>().unwrap_or(1);
                    disabled_gateway.unlockable_by_item = Some((item_name, item_quantity));
                    i += 3;
                } else {
                    i += 1;
                }
            }
            _ => i += 1,
        }
    }

    disabled_gateway
}

pub(crate) fn parse_enable_gateway(parts: &[&str]) -> Option<GatewayToDisable> {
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
                gateway_to_disable.building = parts[i + 1].to_string();
                i += 2;
            }
            "$location" => {
                gateway_to_disable.location = parts[i + 1].to_string();
                i += 2;
            }
            "$gateway" => {
                gateway_to_disable.gateway = parts[i + 1].to_string();
                i += 2;
            }
            _ => i += 1,
        }
    }

    // Only a fully specified gateway can be re-enabled.
    (!gateway_to_disable.building.is_empty()
        && !gateway_to_disable.location.is_empty()
        && !gateway_to_disable.gateway.is_empty())
    .then_some(gateway_to_disable)
}

pub(crate) fn parse_consequences(parts: &[&str]) -> Vec<Consequence> {
    let mut consequences = Vec::new();
    let mut i = 0;
    while i < parts.len() {
        if i + 2 >= parts.len() {
            break;
        }
        let Ok((change, randomization, next)) = parse_reward_value(
            parts,
            i + 2,
            &format!("{} {} consequence", parts[i], parts[i + 1]),
        ) else {
            break;
        };
        consequences.push(Consequence {
            character: parts[i].to_string(),
            stat: parts[i + 1].to_string(),
            change: i32::try_from(change).unwrap_or(0),
            randomization,
        });
        i = next;
    }
    consequences
}

pub(crate) fn parse_receive_message(parts: &[&str]) -> PhoneMessageReward {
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
            while j < parts.len() && !parts[j - 1].ends_with("\"") {
                text.push(' ');
                text.push_str(parts[j]);
                j += 1;
            }

            // Remove the end quote if present
            if !text.is_empty() && text.ends_with("\"") {
                text = text[0..text.len() - 1].to_string();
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

    PhoneMessageReward::Simple(Box::new(message))
}

// The numeric value behind a [placeholder] that isn't a character name: the money/elixer

pub(crate) fn voice_command(path: String) -> AudioCommand {
    AudioCommand::PlayVoice {
        path,
        looped: false,
        persistent: false,
    }
}

pub(crate) fn line_audio_commands(
    pending: Option<AudioCommand>,
    voice_path: Option<String>,
) -> Vec<AudioCommand> {
    pending
        .into_iter()
        .chain(voice_path.map(voice_command))
        .collect()
}

pub(crate) fn parse_audio_path(remaining_parts: &[&str], dialogue_path: &str) -> Option<String> {
    let audio = remaining_parts
        .iter()
        .find(|&&s| s.ends_with(".wav") || s.ends_with(".mp3"))
        .map(|&s| s.to_string());

    let audio_path = if let Some(audio) = audio {
        if audio.starts_with("sounds/") {
            Some(format!("/{}", audio))
        } else {
            // Voice files live beside the script's runtime path: dialogues/a/b.txt plays
            // /dialogues/a/b/<audio>.
            // (Scripts outside the game root keep their path minus a legacy `resources`.)
            let script_runtime = crate::paths::runtime_path(Path::new(dialogue_path))
                .unwrap_or_else(|| dialogue_path.trim_start_matches("resources").to_string());
            Some(format!(
                "{}/{}",
                script_runtime.trim_end_matches(".txt"),
                audio
            ))
        }
    } else {
        None
    };

    audio_path
}
