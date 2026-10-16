//! The in-game phone: its frame and drag behaviour, the messages app and the calling app.

use super::*;

pub(crate) struct PhoneBookImage {
    pub(crate) name: String,
    pub(crate) col_x: f32,
    pub(crate) row_y: f32,
}

pub(crate) fn check_phone_book_images(
    phone_book_images: &mut HashMap<usize, Vec<PhoneBookImage>>,
    character_stats: &AllCharacterStats,
    _ctx: &mut Context,
) {
    phone_book_images.clear();

    let phonebook_columns = game_config::get().presentation.phonebook_grid[0];
    let total_phone_book = phonebook_columns * game_config::get().presentation.phonebook_grid[1];

    // characters.json order, so the phone book does not reshuffle between runs. Entries carry
    // the display name, which the calling app shows and selects by.
    for (i, name) in character_stats
        .contacts()
        .into_iter()
        .map(|stats| &stats.character)
        .enumerate()
    {
        // Calculate row and column within the current page
        let row = (i % total_phone_book) / phonebook_columns;
        let col = (i % total_phone_book) % phonebook_columns;

        // Calculate page number
        let page = i / total_phone_book;

        let col_x = col as f32;
        let row_y = row as f32;

        let page_numbers = phone_book_images.get_mut(&page);
        if let Some(existing_page) = page_numbers {
            existing_page.push(PhoneBookImage {
                name: name.clone(),
                col_x,
                row_y,
            });
        } else {
            phone_book_images.insert(
                page,
                vec![PhoneBookImage {
                    name: name.clone(),
                    col_x,
                    row_y,
                }],
            );
        }
    }
}

impl MainState {
    pub(crate) fn draw_messages_app(
        &mut self,
        ctx: &mut Context,
        canvas: &mut graphics::Canvas,
        screen: PhoneScreen,
    ) -> GameResult {
        let PhoneScreen {
            scale: phone_scale,
            x: phone_x,
            y: phone_top_y,
            width: phone_width,
            height: phone_screen_height,
        } = screen;
        // Start masked drawing

        // Keep the cache incremental: scripted replies can append images while the phone app is
        // already open, so a one-time initialization would never discover them.
        {
            let mut images = self
                .phone_messages_state
                .messages_images
                .take()
                .unwrap_or_default();

            // Helper function to load image if not already loaded
            let mut load_image_if_needed = |sender: &str, image_path: &str| -> GameResult<()> {
                let full_path = format!("{}/{}", sender, image_path);
                if let std::collections::hash_map::Entry::Vacant(entry) = images.entry(full_path) {
                    let image = Image::from_path(ctx, format!("/messages_images/{}", entry.key()))?;
                    entry.insert(image);
                }
                Ok(())
            };

            // Load images from all messages
            for messages_by_sender in self.player.phone_state.messages.messages.values() {
                // Check received messages
                for message in &messages_by_sender.messages {
                    if let Some(image_path) = &message.image {
                        load_image_if_needed(&message.sender.to_lowercase(), image_path)?;
                    }
                }
            }

            self.phone_messages_state.messages_images = Some(images);
        }

        if self
            .phone_messages_state
            .entered_messages_by_sender
            .is_none()
        {
            let mut visible_message_locations: Vec<(f32, f32, f32, f32, usize)> = Vec::new();

            // Display messages
            for (i, (name, message)) in self.player.phone_state.messages.messages.iter().enumerate()
            {
                // Calculate vertical offset for each message (adjust 150.0 to change spacing)

                let last_message = message.messages.last().unwrap();

                let message_height = 0.17 * phone_screen_height;

                let message_x = phone_x + 0.1 * phone_width;

                let y_offset = (message_height) * i as f32 + self.dragging_state.y_offset;

                if y_offset + message_height < 0.0 {
                    continue; // Skip drawing messages above the visible area
                }
                if y_offset - message_height > phone_screen_height {
                    break; // Stop drawing further messages if we've exceeded the visible area
                }

                let message_y = phone_top_y + y_offset;

                if let Some(hover) = self.phone_messages_state.hovering_read_unread_message {
                    if i == hover {
                        let highlight_rect = graphics::Mesh::new_rounded_rectangle(
                            ctx,
                            graphics::DrawMode::Fill(graphics::FillOptions::DEFAULT),
                            graphics::Rect::new(
                                message_x - phone_width * 0.05,
                                message_y,
                                phone_width * 0.9,
                                message_height,
                            ),
                            0.0, // rounded corner radius
                            graphics::Color::new(0.3, 0.3, 0.3, 1.0),
                        )?;
                        canvas.draw(&highlight_rect, DrawParam::default());
                    }
                }
                visible_message_locations.push((
                    message_x - phone_width * 0.05,
                    message_x + phone_width * 0.9,
                    message_y,
                    message_y + message_height,
                    i,
                ));

                let points = [
                    [message_x + phone_width * 0.1, message_y],
                    [message_x + phone_width * 0.85, message_y],
                ];
                let line = graphics::Mesh::new_line(
                    &ctx.gfx,
                    &points,
                    1.0,
                    graphics::Color::new(0.3, 0.3, 0.3, 0.8),
                )?;
                canvas.draw(&line, DrawParam::default());

                canvas.set_premultiplied_text(false);

                // Load and draw the message icon
                let small_icon_path = game_config::asset(
                    &game_config::get()
                        .presentation
                        .assets
                        .phone_small_icon_template,
                    &name.to_lowercase(),
                );
                // Load and draw the notification icon. A missing per-character icon leaves a
                // blank slot instead of crashing the draw.
                let padding_y = 0.05 * message_height;
                let mut icon_width = message_height - 2.0 * padding_y;
                if let Ok(icon) = check_image_cache(&mut self.image_cache, ctx, &small_icon_path) {
                    let icon_scale = (message_height - 2.0 * padding_y) / icon.height() as f32;
                    icon_width = icon.width() as f32 * icon_scale;

                    canvas.draw(
                        icon,
                        DrawParam::default()
                            .dest([message_x + 0.1 * icon_width, message_y + padding_y])
                            .scale([icon_scale, icon_scale])
                            .color([1.0, 1.0, 1.0, 1.0]),
                    );
                }

                if !message.read {
                    let circle = graphics::Mesh::new_circle(
                        ctx,
                        graphics::DrawMode::Fill(graphics::FillOptions::DEFAULT),
                        [
                            message_x - icon_width * 0.05,
                            message_y + message_height * 0.5 - 10.0 * phone_scale,
                        ],
                        20.0 * phone_scale,
                        0.05,
                        graphics::Color::new(0.5, 0.5, 1.0, 0.9),
                    )?;
                    canvas.draw(&circle, DrawParam::default());
                    let circle_stroke = graphics::Mesh::new_circle(
                        ctx,
                        graphics::DrawMode::Stroke(
                            graphics::StrokeOptions::default().with_line_width(1.0),
                        ),
                        [
                            message_x - icon_width * 0.05,
                            message_y + message_height * 0.5 - 10.0 * phone_scale,
                        ],
                        20.0 * phone_scale,
                        0.05,
                        graphics::Color::new(0.0, 0.0, 0.0, 0.9),
                    )?;
                    canvas.draw(&circle_stroke, DrawParam::default());
                }

                // draw sender name in message preview
                let title_text = graphics::Text::new(
                    graphics::TextFragment::new(name.to_string())
                        .scale(70.0 * phone_scale)
                        .font("HostGroteskBoldExtra"),
                );

                canvas.draw(
                    &title_text,
                    DrawParam::default()
                        .color(graphics::Color::WHITE)
                        .dest([message_x + icon_width * 1.2, message_y]),
                );

                let title = replace_text_placeholders(&last_message.message, &self.player);

                // Draw message title
                let truncated_message_text = truncate_chars(&title, 22);

                let message_text = graphics::Text::new(
                    graphics::TextFragment::new(truncated_message_text)
                        .scale(70.0 * phone_scale)
                        .font("HostGroteskLightItalic"),
                );

                canvas.draw(
                    &message_text,
                    DrawParam::default()
                        .color(graphics::Color::new(0.8, 0.8, 0.8, 0.8))
                        .dest([message_x + icon_width * 1.2, message_y + 80.0 * phone_scale]),
                );
            }

            self.phone_messages_state.messages_locations = visible_message_locations;
        } else {
            // draw this message exchange
            if let Some(messages_by_sender) = &self.phone_messages_state.entered_messages_by_sender
            {
                // Combine and sort all messages
                let mut all_messages: Vec<(&Message, bool, bool)> = Vec::new();

                // // Add received messages (is_sent_by_mc = false)
                for message in &messages_by_sender.messages {
                    all_messages.push((message, message.mc_sent_message, false));
                }

                let real_message_count = all_messages.len();

                if self.phone_messages_state.optional_responses.is_some() {
                    for response in self
                        .phone_messages_state
                        .optional_responses
                        .as_ref()
                        .unwrap()
                    {
                        all_messages.push((&response.message, true, response.locked));
                    }
                }

                let mut response_detects: Vec<RectDetect> = Vec::new();
                let mut messagecount = 0;
                let mut response_count: i8 = 0;

                let name_title_height = 350.0 * phone_scale;
                // Draw messages
                let mut current_y = name_title_height + self.dragging_state.y_offset;

                for (message, is_sent_by_mc, response_locked) in all_messages {
                    let is_response: bool = messagecount >= real_message_count;
                    // Calculate text dimensions
                    let x_padding = 0.07 * phone_width;
                    let response_offset = 0.1 * phone_width;
                    let max_text_width = phone_width - 2.0 * x_padding - response_offset;

                    // Build mixed text+emoji layout with wrapping
                    let font_name = "HostGroteskBoldExtra";
                    let font_scale = 40.0 * phone_scale; // keep prior scaling behavior
                    let emoji_target_px = 40.0 * phone_scale; // match text height visually

                    // Helper: basic emoji detection (single codepoint emojis)
                    let is_emoji_char = |ch: char| -> bool {
                        let c = ch as u32;
                        (0x1F300..=0x1FAFF).contains(&c) // Misc Symbols & Pictographs, Supplemental Symbols & Pictographs
                                || (0x1F900..=0x1F9FF).contains(&c) // Supplemental Symbols
                                || (0x2600..=0x27BF).contains(&c)   // Misc symbols, dingbats
                                || (0x1F1E6..=0x1F1FF).contains(&c) // Regional indicator symbols
                                || c == 0xFE0F // VS16
                    };

                    // Tokenize into segments (Text or Emoji image name): accumulate text runs
                    enum Seg {
                        Txt(String),
                        Emoji(String), // hex filename without extension
                        Newline,
                    }
                    let mut segs: Vec<Seg> = Vec::new();
                    let mut current = String::new();

                    let message_for_display =
                        replace_text_placeholders(&message.message, &self.player);
                    log::trace!("Rendering message: {}", message_for_display);

                    for ch in message_for_display.chars() {
                        if ch == '~' {
                            // force line break
                            if !current.is_empty() {
                                segs.push(Seg::Txt(std::mem::take(&mut current)));
                            }
                            segs.push(Seg::Newline);
                            continue;
                        }
                        if is_emoji_char(ch) {
                            if !current.is_empty() {
                                segs.push(Seg::Txt(std::mem::take(&mut current)));
                            }
                            let hex = format!("{:x}", ch as u32);
                            segs.push(Seg::Emoji(hex));
                        } else {
                            current.push(ch);
                        }
                    }
                    if !current.is_empty() {
                        segs.push(Seg::Txt(current));
                    }

                    // Layout into lines with wrapping
                    struct Item {
                        kind: u8, // 0=text, 1=emoji
                        x_unscaled: f32,
                        text: Option<graphics::Text>,
                        emoji_key: Option<String>, // "/emojis/<hex>.png"
                        emoji_scale: f32,
                    }
                    struct Line {
                        items: Vec<Item>,
                        height_unscaled: f32,
                    }

                    let mut lines: Vec<Line> = vec![Line {
                        items: Vec::new(),
                        height_unscaled: 0.0,
                    }];
                    let mut cursor_x_unscaled = 0.0f32;

                    let split_words = |s: &str| -> Vec<String> {
                        let mut out = Vec::new();
                        let mut buf = String::new();
                        for ch in s.chars() {
                            if ch.is_whitespace() {
                                if !buf.is_empty() {
                                    out.push(std::mem::take(&mut buf));
                                }
                                // Push an empty string to represent a space, which can be handled by the caller.
                                //    out.push(String::new());
                            } else {
                                buf.push(ch);
                            }
                        }
                        if !buf.is_empty() {
                            out.push(buf);
                        }
                        out
                    };

                    for seg in segs {
                        match seg {
                            Seg::Newline => {
                                // finalize current line
                                if lines.last().map(|l| l.items.is_empty()).unwrap_or(true) {
                                    // keep empty line with height from font
                                    let t = graphics::Text::new(
                                        graphics::TextFragment::new(" ")
                                            .scale(font_scale)
                                            .font(font_name),
                                    );
                                    let dims = t
                                        .dimensions(ctx)
                                        .unwrap_or(graphics::Rect::new(0.0, 0.0, 0.0, 0.0));
                                    let h_unscaled = dims.h; // follow existing code's vertical conversion
                                    lines.last_mut().unwrap().height_unscaled =
                                        lines.last().unwrap().height_unscaled.max(h_unscaled);
                                }
                                lines.push(Line {
                                    items: Vec::new(),
                                    height_unscaled: 0.0,
                                });
                                cursor_x_unscaled = 0.0;
                            }
                            Seg::Txt(s) => {
                                log::trace!("Word chunk: '{}'", s);

                                for token in split_words(&s) {
                                    log::trace!("Word token: '{}'", token);

                                    let t: graphics::Text = graphics::Text::new(
                                        graphics::TextFragment::new(token.clone())
                                            .scale(font_scale)
                                            .font(font_name),
                                    );
                                    let dims = t
                                        .dimensions(ctx)
                                        .unwrap_or(graphics::Rect::new(0.0, 0.0, 0.0, 0.0));
                                    let w_unscaled = if phone_scale != 0.0 {
                                        dims.w / phone_scale
                                    } else {
                                        dims.w
                                    };
                                    let h_unscaled = if phone_scale != 0.0 {
                                        1.2 * dims.h / phone_scale
                                    } else {
                                        dims.h
                                    };
                                    // wrap if needed
                                    if (cursor_x_unscaled + w_unscaled) * phone_scale
                                        + 0.04 * phone_width
                                        > max_text_width
                                    {
                                        // new line
                                        if lines.last().unwrap().items.is_empty() {
                                            lines.last_mut().unwrap().height_unscaled = lines
                                                .last()
                                                .unwrap()
                                                .height_unscaled
                                                .max(h_unscaled);
                                        }
                                        lines.push(Line {
                                            items: Vec::new(),
                                            height_unscaled: 0.0,
                                        });
                                        cursor_x_unscaled = 0.0;
                                    }
                                    let line = lines.last_mut().unwrap();
                                    line.height_unscaled = line.height_unscaled.max(h_unscaled);
                                    line.items.push(Item {
                                        kind: 0,
                                        x_unscaled: cursor_x_unscaled,
                                        text: Some(t),
                                        emoji_key: None,
                                        emoji_scale: 1.0,
                                    });
                                    cursor_x_unscaled += w_unscaled + 7.0 / phone_scale;
                                }
                            }
                            Seg::Emoji(hex) => {
                                let key = format!("/fonts/twemoji/assets/72x72/{}.png", hex);
                                if let Some(img) = self.image_cache.try_get_or_load(ctx, &key) {
                                    let scale = emoji_target_px / img.height() as f32;
                                    let w_scaled = img.width() as f32 * scale;
                                    let h_scaled = img.height() as f32 * scale;
                                    let w_unscaled = if phone_scale != 0.0 {
                                        w_scaled / phone_scale
                                    } else {
                                        w_scaled
                                    };
                                    let h_unscaled = if phone_scale != 0.0 {
                                        h_scaled / phone_scale
                                    } else {
                                        h_scaled
                                    };
                                    // wrap if needed
                                    if cursor_x_unscaled + w_unscaled > max_text_width {
                                        lines.push(Line {
                                            items: Vec::new(),
                                            height_unscaled: 0.0,
                                        });
                                        cursor_x_unscaled = 0.0;
                                    }
                                    let line = lines.last_mut().unwrap();
                                    line.height_unscaled = line.height_unscaled.max(h_unscaled);
                                    line.items.push(Item {
                                        kind: 1,
                                        x_unscaled: cursor_x_unscaled,
                                        text: None,
                                        emoji_key: Some(key.clone()),
                                        emoji_scale: scale,
                                    });
                                    cursor_x_unscaled += w_unscaled;
                                }
                            }
                        }
                    }

                    // Compute total content height (unscaled)
                    let content_height_unscaled: f32 = lines
                        .iter()
                        .map(|l| {
                            if l.height_unscaled > 0.0 {
                                l.height_unscaled
                            } else {
                                (emoji_target_px / phone_scale).max(1.0)
                            }
                        })
                        .sum();

                    // Calculate rectangle dimensions and position
                    let padding = 0.02 * phone_width; // Padding inside bubble (unscaled)
                    let rect_height = if is_response {
                        content_height_unscaled + padding * 2.0
                    } else {
                        content_height_unscaled + padding * 3.5
                    }; // Extra space for time if not optional response

                    let rect_x: f32 = if !is_sent_by_mc {
                        x_padding // Right align for sent messages
                    } else if is_response {
                        x_padding + response_offset / 2.0 // Right align for sent messages
                    } else {
                        x_padding + response_offset
                    };

                    let message_x_start = phone_x + rect_x;
                    let message_x_end = message_x_start + max_text_width;
                    let message_y_start = phone_top_y + current_y;
                    let message_y_end = message_y_start + rect_height * phone_scale;

                    // Create and draw message bubble
                    let stroke = graphics::Mesh::new_rounded_rectangle(
                        ctx,
                        graphics::DrawMode::Stroke(
                            graphics::StrokeOptions::default().with_line_width(3.0),
                        ),
                        graphics::Rect::new(
                            message_x_start,
                            message_y_start,
                            max_text_width,
                            rect_height * phone_scale,
                        ),
                        20.0, // corner radius
                        graphics::Color::new(0.3, 0.3, 0.3, 1.0),
                    )?;

                    if is_response && !response_locked {
                        response_detects.push(RectDetect {
                            x: phone_x + rect_x,
                            x_end: message_x_end,
                            y: phone_top_y + current_y,
                            y_end: message_y_end,
                            response_index: response_count as usize,
                        });
                    }

                    // Draw fill rectangle
                    let fill = graphics::Mesh::new_rounded_rectangle(
                        ctx,
                        graphics::DrawMode::Fill(graphics::FillOptions::DEFAULT),
                        graphics::Rect::new(
                            message_x_start,
                            message_y_start,
                            max_text_width,
                            rect_height * phone_scale,
                        ),
                        20.0, // corner radius
                        if messagecount >= real_message_count {
                            if response_locked {
                                graphics::Color::new(0.42, 0.42, 0.42, 1.0)
                            } else if self.phone_messages_state.optional_response_hover.is_some()
                                && response_count
                                    == self.phone_messages_state.optional_response_hover.unwrap()
                            {
                                graphics::Color::new(0.2, 0.8, 0.8, 1.0) // Slightly darker gray on hover
                            } else {
                                graphics::Color::new(0.9, 0.9, 0.9, 1.0) // Light gray for optional responses
                            }
                        } else if is_sent_by_mc {
                            graphics::Color::new(0.0, 0.5, 1.0, 1.0) //  blue for sent
                        } else {
                            graphics::Color::new(0.2, 0.2, 0.2, 1.0) // Light pink for received
                        },
                    )?;

                    // Draw both meshes
                    canvas.draw(&fill, DrawParam::default());
                    canvas.draw(&stroke, DrawParam::default());

                    // Draw laid out content
                    let mut y_accum_unscaled = padding; // start after top padding
                    for line in &lines {
                        let line_h = if line.height_unscaled > 0.0 {
                            line.height_unscaled
                        } else {
                            (emoji_target_px / phone_scale).max(1.0)
                        };
                        for item in &line.items {
                            let dest_x = message_x_start + padding + item.x_unscaled * phone_scale; //(rect_x + padding + item.x_unscaled) * phone_scale * 0.95;
                            let dest_y = phone_top_y + current_y + (y_accum_unscaled) * phone_scale;
                            match item.kind {
                                0 => {
                                    if let Some(t) = &item.text {
                                        canvas.draw(
                                            t,
                                            DrawParam::default().dest([dest_x, dest_y]).color(
                                                if is_response {
                                                    if response_locked {
                                                        graphics::Color::new(0.68, 0.68, 0.68, 1.0)
                                                    } else {
                                                        graphics::Color::BLACK
                                                    }
                                                } else {
                                                    graphics::Color::WHITE
                                                },
                                            ),
                                        );
                                    }
                                }
                                _ => {
                                    if let Some(key) = &item.emoji_key {
                                        if let Some(img) = self.image_cache.peek(key) {
                                            canvas.draw(
                                                img,
                                                DrawParam::default()
                                                    .dest([dest_x, dest_y])
                                                    .scale([item.emoji_scale, item.emoji_scale]),
                                            );
                                        }
                                    }
                                }
                            }
                        }
                        y_accum_unscaled += line_h;
                    }

                    if !is_response {
                        current_y += rect_height * phone_scale + phone_screen_height * 0.01; //rect_height + 15.0 *; // Add spacing between messages

                        // Draw message image if present
                        if let Some(image_path) = &message.image {
                            let full_path =
                                format!("{}/{}", message.sender.to_lowercase(), image_path);
                            if let Some(images) = &self.phone_messages_state.messages_images {
                                if let Some(message_image) = images.get(&full_path) {
                                    let image_scale = 0.5 * phone_scale; // Adjust scale as needed
                                    let scaled_height = message_image.height() as f32 * image_scale;

                                    canvas.draw(
                                        message_image,
                                        DrawParam::default()
                                            .scale([image_scale, image_scale])
                                            .dest([
                                                if is_sent_by_mc {
                                                    phone_x
                                                        + (rect_x + max_text_width
                                                            - padding
                                                            - message_image.width() as f32
                                                                * image_scale)
                                                            * phone_scale
                                                            * 0.98
                                                } else {
                                                    phone_x
                                                        + (rect_x + padding) * phone_scale * 0.92
                                                },
                                                phone_top_y + current_y * phone_scale,
                                            ]),
                                    );

                                    current_y += scaled_height + 10.0; // Add image height plus spacing
                                }
                            }
                        }
                    } else {
                        current_y += rect_height * phone_scale + phone_screen_height * 0.005; // Add spacing between messages
                        response_count += 1;
                    }

                    messagecount += 1;
                    if messagecount == real_message_count {
                        current_y += 70.0; // Extra space after real messages
                    }
                }

                if response_detects.is_empty() {
                    self.phone_messages_state.optional_responses_detect = None;
                } else {
                    self.phone_messages_state.optional_responses_detect = Some(response_detects);
                }

                let sender_name = if let Some(entered_messages_by_sender_name) =
                    &self.phone_messages_state.entered_messages_by_sender_name
                {
                    entered_messages_by_sender_name
                } else {
                    &"?".to_string()
                };

                let top_name_rect = graphics::Mesh::new_rounded_rectangle(
                    ctx,
                    graphics::DrawMode::Fill(graphics::FillOptions::DEFAULT),
                    graphics::Rect::new(
                        phone_x + 0.05 * phone_width,
                        phone_top_y,
                        phone_width * 0.9,
                        name_title_height * 0.95,
                    ),
                    0.0,
                    graphics::Color::new(0.1, 0.1, 0.1, 1.0),
                )?;
                canvas.draw(&top_name_rect, DrawParam::default());

                let sender_text = graphics::Text::new(
                    graphics::TextFragment::new(sender_name)
                        .scale(90.0 * phone_scale)
                        .font("MeowScript")
                        .color(graphics::Color::new(1.0, 1.0, 1.0, 1.0)),
                );
                let text_dims = sender_text.dimensions(ctx).unwrap();

                let small_icon_path = game_config::asset(
                    &game_config::get()
                        .presentation
                        .assets
                        .phone_small_icon_template,
                    &sender_name.to_lowercase(),
                );
                // Contact portrait above the name; skipped (not fatal) if the asset is missing.
                let icon_height = name_title_height - text_dims.h;
                if let Ok(icon) = check_image_cache(&mut self.image_cache, ctx, &small_icon_path) {
                    let icon_scale = icon_height / icon.height() as f32;
                    let icon_x = phone_x + (phone_width - icon_scale * icon.width() as f32) * 0.5;
                    canvas.draw(
                        icon,
                        DrawParam::default()
                            .scale([icon_scale, icon_scale])
                            .dest([icon_x, phone_top_y]),
                    );
                }

                let rect_width = text_dims.w * 1.5; // Width of the name rectangle
                let rect_x = phone_x + phone_width * 0.5 - rect_width * 0.5; // X position of rectangle

                // Calculate center position for text
                let text_x = rect_x + (rect_width - text_dims.w) * 0.5;
                let text_y = phone_top_y + 0.95 * icon_height;

                // canvas.draw(&name_rect, DrawParam::default());
                canvas.draw(
                    &sender_text,
                    DrawParam::default()
                        .color(graphics::Color::WHITE)
                        .dest([text_x, text_y]),
                );
            }
        }

        Ok(())
    }

    pub(crate) fn draw_calling_app(
        &mut self,
        ctx: &mut Context,
        canvas: &mut graphics::Canvas,
        screen: PhoneScreen,
    ) -> GameResult {
        let PhoneScreen {
            x: phone_x,
            y: y_offset,
            width: phone_width,
            height: view_height,
            ..
        } = screen;
        let w = phone_width;
        let ink = Color::new(0.13, 0.13, 0.16, 1.0);
        let sub_ink = Color::new(0.45, 0.45, 0.50, 1.0);
        let card_border = Color::new(0.80, 0.80, 0.84, 1.0);

        if let Some(character) = self.selected_phone_book_character.clone() {
            // ---- Gather owned data up front so the draw pass below can freely borrow the
            // image cache.
            let stats = self
                .player
                .character_stats
                .find(&character)
                .cloned()
                .unwrap_or_default();
            let name_color = graphics::Color::from_rgba(
                stats.color[0] as u8,
                stats.color[1] as u8,
                stats.color[2] as u8,
                255,
            );
            let bio = game_config::character(&character)
                .and_then(|definition| definition.bio.clone())
                .unwrap_or_else(|| crate::ui_text::get("no_notes"));

            // Active quests owned by this character (same visibility rule as the quest app).
            // Quests are owned by character id.
            let character_lower =
                game_config::character_id(&character).unwrap_or_else(|| character.to_lowercase());
            let mut active_quests: Vec<(String, Option<(String, u8)>)> = Vec::new();
            for (owner, quests) in &self.player.all_quests.quests {
                if owner.to_lowercase() != character_lower {
                    continue;
                }
                for quest in quests {
                    if quest.completed
                        || self.player.main_story_progress < quest.main_story_progress_required
                    {
                        continue;
                    }
                    let next = quest
                        .quest_item
                        .iter()
                        .filter(|item| !item.completed)
                        .min_by_key(|item| item.quest_item_id)
                        .map(|item| (item.quest_item_name.clone(), item.time));
                    active_quests.push((quest.quest_name.clone(), next));
                }
            }

            let mut card_style = PanelStyle::glossy(Color::WHITE, card_border);
            card_style.border_width = 2.0;
            card_style.gloss = 0.05;
            card_style.shadow_alpha = 0.16;
            card_style.shadow_offset = 0.008 * w;

            // The phone frame's screen cutout spans 5.1%..95.1% of the frame width; keep the
            // cards (plus their border/shadow) safely inside it.
            let x0 = phone_x + 0.075 * w;
            let inner_w = 0.85 * w;
            let mut y = y_offset + 0.025 * w;

            // ---- Header card: portrait, name, quality, job, story progress and notes.
            let header_h = 0.40 * w;
            draw_panel(
                ctx,
                canvas,
                graphics::Rect::new(x0, y, inner_w, header_h),
                0.03 * w,
                &card_style,
            )?;

            let portrait = 0.32 * w;
            let portrait_x = x0 + 0.03 * w;
            let portrait_y = y + 0.04 * w;
            let contact_icon = game_config::asset(
                &game_config::get()
                    .presentation
                    .assets
                    .phone_contact_icon_template,
                &character.to_lowercase(),
            );
            // Contact portrait; a missing asset leaves the frame empty instead of crashing.
            if let Ok(phone_image) = check_image_cache(&mut self.image_cache, ctx, &contact_icon) {
                let icon_scale = portrait / 512.0;
                canvas.draw(
                    phone_image,
                    DrawParam::default()
                        .scale([icon_scale, icon_scale])
                        .dest([portrait_x, portrait_y]),
                );
            }
            let portrait_frame = graphics::Mesh::new_rounded_rectangle(
                ctx,
                graphics::DrawMode::Stroke(graphics::StrokeOptions::default().with_line_width(2.0)),
                graphics::Rect::new(portrait_x, portrait_y, portrait, portrait),
                0.02 * w,
                card_border,
            )?;
            canvas.draw(&portrait_frame, DrawParam::default());

            let col_x = portrait_x + portrait + 0.035 * w;
            let col_w = x0 + inner_w - 0.03 * w - col_x;

            draw_text_with_stroke(
                canvas,
                &character,
                StrokedText {
                    font: "HostGroteskBoldExtra",
                    size: 0.065 * w,
                    stroke: 0.0016 * w,
                    fill: name_color,
                    outline: Color::new(0.15, 0.15, 0.18, 1.0),
                },
                [col_x, y + 0.03 * w],
            )?;

            // Quality pips; characters without a quality rating simply skip the row.
            if let Some(quality) = stats.quality {
                for i in 0..5u8 {
                    let center = [col_x + 0.016 * w + i as f32 * 0.042 * w, y + 0.135 * w];
                    let pip = if i < quality {
                        graphics::Mesh::new_circle(
                            ctx,
                            graphics::DrawMode::fill(),
                            center,
                            0.014 * w,
                            0.5,
                            Color::new(1.0, 0.72, 0.2, 1.0),
                        )?
                    } else {
                        graphics::Mesh::new_circle(
                            ctx,
                            graphics::DrawMode::Stroke(
                                graphics::StrokeOptions::default().with_line_width(2.0),
                            ),
                            center,
                            0.014 * w,
                            0.5,
                            Color::new(0.75, 0.75, 0.78, 1.0),
                        )?
                    };
                    canvas.draw(&pip, DrawParam::default());
                }
            }

            let job = stats
                .working
                .clone()
                .unwrap_or_else(|| crate::ui_text::get("not_working"));
            let info_lines = [
                format!("{}: {}", crate::ui_text::get("job"), job),
                format!(
                    "{}: {}",
                    crate::ui_text::get("story_progress"),
                    stats.character_progress
                ),
            ];
            for (i, line) in info_lines.iter().enumerate() {
                let info_text = graphics::Text::new(
                    graphics::TextFragment::new(line.as_str())
                        .scale(0.036 * w)
                        .font("HostGroteskBoldRegular"),
                );
                canvas.draw(
                    &info_text,
                    DrawParam::default()
                        .color(ink)
                        .dest([col_x, y + 0.165 * w + i as f32 * 0.048 * w]),
                );
            }

            let mut bio_text = graphics::Text::new(
                graphics::TextFragment::new(bio.as_str())
                    .scale(0.03 * w)
                    .font("HostGroteskBoldRegular"),
            );
            bio_text.set_bounds([col_w, header_h - 0.30 * w]);
            canvas.draw(
                &bio_text,
                DrawParam::default()
                    .color(sub_ink)
                    .dest([col_x, y + 0.27 * w]),
            );
            y += header_h + 0.025 * w;

            // ---- Relationship card: one bar per configured stat.
            let configured_stats = &game_config::get().presentation.stats;
            let row_h = 0.055 * w;
            let row_gap = 0.028 * w;
            let stats_h = 0.075 * w + configured_stats.len() as f32 * (row_h + row_gap) - row_gap;
            draw_panel(
                ctx,
                canvas,
                graphics::Rect::new(x0, y, inner_w, stats_h),
                0.03 * w,
                &card_style,
            )?;

            let icon_x = x0 + 0.035 * w;
            let bar_x = x0 + 0.15 * w;
            let bar_w = x0 + inner_w - 0.04 * w - bar_x;
            for (i, stat) in configured_stats.iter().enumerate() {
                let value = stats.stat(&stat.id);
                let row_y = y + 0.04 * w + i as f32 * (row_h + row_gap);

                let stat_icon = game_config::asset(
                    &game_config::get().presentation.assets.stat_icon_template,
                    &stat.id.to_lowercase(),
                );
                if let Ok(image) = check_image_cache(&mut self.image_cache, ctx, &stat_icon) {
                    let icon_h = row_h * 1.3;
                    let image_scale = icon_h / image.height() as f32;
                    canvas.draw(
                        image,
                        DrawParam::default()
                            .scale([image_scale, image_scale])
                            .dest([icon_x, row_y - row_h * 0.15]),
                    );
                }

                let mut fill_color = graphics::Color::from(stat.color);
                fill_color.a = 1.0;
                let fill_color = if value <= 10 {
                    graphics::Color::new(0.85, 0.10, 0.10, 1.0)
                } else if value >= 90 {
                    graphics::Color::new(0.15, 0.70, 0.30, 1.0)
                } else {
                    fill_color
                };
                draw_resource_bar(
                    ctx,
                    canvas,
                    graphics::Rect::new(bar_x, row_y, bar_w, row_h),
                    row_h * 0.5,
                    fill_color,
                    value as f32 / 100.0,
                )?;

                let value_label = format!("{} %", value);
                let value_text = graphics::Text::new(
                    graphics::TextFragment::new(value_label.as_str())
                        .scale(row_h * 0.75)
                        .font("HostGroteskBoldRegular"),
                );
                let value_dims = value_text
                    .dimensions(ctx)
                    .unwrap_or(graphics::Rect::new(0.0, 0.0, 0.0, 0.0));
                draw_text_with_stroke(
                    canvas,
                    &value_label,
                    StrokedText {
                        font: "HostGroteskBoldRegular",
                        size: row_h * 0.75,
                        stroke: row_h * 0.03,
                        fill: graphics::Color::WHITE,
                        outline: Color::new(0.10, 0.10, 0.12, 1.0),
                    },
                    [
                        bar_x + bar_w - value_dims.w - 0.025 * w,
                        row_y + (row_h - value_dims.h) * 0.5,
                    ],
                )?;
            }
            y += stats_h + 0.025 * w;

            // ---- Quest card fills whatever space is left inside the phone screen.
            let quests_h = y_offset + view_height - 0.015 * w - y;
            if quests_h > 0.12 * w {
                draw_panel(
                    ctx,
                    canvas,
                    graphics::Rect::new(x0, y, inner_w, quests_h),
                    0.03 * w,
                    &card_style,
                )?;
                let title_text = graphics::Text::new(
                    graphics::TextFragment::new(crate::ui_text::get("quests_title"))
                        .scale(0.042 * w)
                        .font("HostGroteskBoldExtra"),
                );
                canvas.draw(
                    &title_text,
                    DrawParam::default()
                        .color(ink)
                        .dest([x0 + 0.035 * w, y + 0.025 * w]),
                );

                let list_x = x0 + 0.035 * w;
                let mut row_y = y + 0.095 * w;
                if active_quests.is_empty() {
                    let none_text = graphics::Text::new(
                        graphics::TextFragment::new(crate::ui_text::get("no_active_quests"))
                            .scale(0.034 * w)
                            .font("HostGroteskBoldRegular"),
                    );
                    canvas.draw(
                        &none_text,
                        DrawParam::default().color(sub_ink).dest([list_x, row_y]),
                    );
                } else {
                    let entry_h = 0.095 * w;
                    let visible = (((quests_h - 0.095 * w) / entry_h).floor() as usize).max(1);
                    for (quest_name, next) in active_quests.iter().take(visible) {
                        let quest_text = graphics::Text::new(
                            graphics::TextFragment::new(quest_name.as_str())
                                .scale(0.036 * w)
                                .font("HostGroteskBoldRegular"),
                        );
                        canvas.draw(
                            &quest_text,
                            DrawParam::default().color(ink).dest([list_x, row_y]),
                        );
                        if let Some((objective, time)) = next {
                            let time_name = game_config::time_period_name(*time);
                            let objective_line = format!(
                                "{}: {} - {}",
                                crate::ui_text::get("quest_next"),
                                objective,
                                time_name
                            );
                            let objective_text = graphics::Text::new(
                                graphics::TextFragment::new(objective_line.as_str())
                                    .scale(0.030 * w)
                                    .font("HostGroteskBoldRegular"),
                            );
                            canvas.draw(
                                &objective_text,
                                DrawParam::default()
                                    .color(sub_ink)
                                    .dest([list_x + 0.015 * w, row_y + 0.045 * w]),
                            );
                        }
                        row_y += entry_h;
                    }
                    if active_quests.len() > visible {
                        let more_line = crate::ui_text::format(
                            "more_quests",
                            &[("n", &(active_quests.len() - visible).to_string())],
                        );
                        let more_text = graphics::Text::new(
                            graphics::TextFragment::new(more_line.as_str())
                                .scale(0.030 * w)
                                .font("HostGroteskBoldRegular"),
                        );
                        canvas.draw(
                            &more_text,
                            DrawParam::default().color(sub_ink).dest([list_x, row_y]),
                        );
                    }
                }
            }
        } else {
            let icon_scale = 0.775 * (phone_width)
                / (game_config::get().presentation.phonebook_grid[0] as f32 * 512.0);
            let icon_width = 512.0 * icon_scale;
            let icon_height = 512.0 * icon_scale;
            let padding_x: f32 = (phone_width - 2.0 * icon_width) * 0.3333;
            // Calculate dimensions for the name rectangle
            let label_width = 512.0 * icon_scale;
            let label_height = 60.0 * icon_scale;

            let padding_y: f32 = 0.5 * label_height;

            // Characters with a quest the player can currently act on get a badge on their
            // portrait (same visibility rule as the quest app).
            let mut quest_owners: std::collections::HashSet<String> =
                std::collections::HashSet::new();
            for (owner, quests) in &self.player.all_quests.quests {
                if owner == "main" {
                    continue;
                }
                if quests.iter().any(|quest| {
                    !quest.completed
                        && self.player.main_story_progress >= quest.main_story_progress_required
                }) {
                    quest_owners.insert(owner.to_lowercase());
                }
            }

            let mut phone_book_page_map: Vec<(f32, f32, f32, f32, String)> = Vec::new();

            let phone_book_images = self.phone_book_images.get(&self.calling_active_page);
            if let Some(page) = phone_book_images {
                for phone_book_image in page.iter() {
                    let scaled_offset_x =
                        phone_book_image.col_x * (icon_width + padding_x) + padding_x;
                    let scaled_offset_y =
                        phone_book_image.row_y * (512.0 * icon_scale + label_height + padding_y);

                    let contact_icon = game_config::asset(
                        &game_config::get()
                            .presentation
                            .assets
                            .phone_contact_icon_template,
                        &phone_book_image.name.to_lowercase(),
                    );
                    // Draw hover image if applicable. A contact with a missing icon asset
                    // still gets its name label below instead of crashing the phone book.
                    let hover = self.phone_book_hover.is_some()
                        && self.phone_book_hover.as_ref().unwrap() == &phone_book_image.name;
                    if let Ok(phone_image) =
                        check_image_cache(&mut self.image_cache, ctx, &contact_icon)
                    {
                        draw_image_with_optional_hover(
                            canvas,
                            &self.shaders.glow_shader,
                            phone_image,
                            [icon_scale, icon_scale],
                            [phone_x + scaled_offset_x, y_offset + scaled_offset_y],
                            hover,
                            HoverGlow {
                                size: 20.0 * icon_scale,
                                base: graphics::Color::new(1.0, 1.0, 1.0, 1.0),
                                hover: graphics::Color::new(1.2, 1.2, 1.2, 1.0),
                            },
                        );
                    }

                    // Quest badge in the portrait's top-right corner.
                    if quest_owners.contains(&phone_book_image.name.to_lowercase()) {
                        let badge_r = 0.085 * icon_width;
                        let badge_cx = phone_x + scaled_offset_x + icon_width - badge_r;
                        let badge_cy = y_offset + scaled_offset_y + badge_r;
                        let badge = graphics::Mesh::new_circle(
                            ctx,
                            graphics::DrawMode::fill(),
                            [badge_cx, badge_cy],
                            badge_r,
                            0.5,
                            graphics::Color::new(1.0, 0.72, 0.2, 1.0),
                        )?;
                        canvas.draw(&badge, DrawParam::default());
                        let badge_ring = graphics::Mesh::new_circle(
                            ctx,
                            graphics::DrawMode::Stroke(
                                graphics::StrokeOptions::default().with_line_width(2.0),
                            ),
                            [badge_cx, badge_cy],
                            badge_r,
                            0.5,
                            graphics::Color::new(0.25, 0.18, 0.02, 1.0),
                        )?;
                        canvas.draw(&badge_ring, DrawParam::default());
                        let mark = graphics::Text::new(
                            graphics::TextFragment::new("!")
                                .scale(badge_r * 1.5)
                                .font("HostGroteskBoldExtra"),
                        );
                        let mark_dims = mark
                            .dimensions(ctx)
                            .unwrap_or(graphics::Rect::new(0.0, 0.0, 0.0, 0.0));
                        canvas.draw(
                            &mark,
                            DrawParam::default()
                                .color(graphics::Color::WHITE)
                                .dest([badge_cx - mark_dims.w * 0.5, badge_cy - mark_dims.h * 0.5]),
                        );
                    }

                    // Name label tinted with the character's dialogue color (darkened so the
                    // white text stays readable).
                    let label_rgb = crate::progress::check_color(
                        &phone_book_image.name,
                        &self.player.character_stats,
                    );
                    let label_color = graphics::Color::new(
                        label_rgb[0] / 255.0 * 0.55,
                        label_rgb[1] / 255.0 * 0.55,
                        label_rgb[2] / 255.0 * 0.55,
                        0.92,
                    );

                    let name_rect_y = y_offset + scaled_offset_y + icon_height + padding_y * 0.5;
                    let name_rect = graphics::Mesh::new_rounded_rectangle(
                        ctx,
                        graphics::DrawMode::Fill(graphics::FillOptions::DEFAULT),
                        graphics::Rect::new(
                            phone_x + scaled_offset_x,
                            name_rect_y, // Position just below the image
                            label_width,
                            label_height,
                        ),
                        5.0, // rounded corner radius
                        label_color,
                    )?;
                    canvas.draw(&name_rect, DrawParam::default());

                    // Add stroke around the rectangle
                    let name_rect_stroke = graphics::Mesh::new_rounded_rectangle(
                        ctx,
                        graphics::DrawMode::Stroke(
                            graphics::StrokeOptions::default().with_line_width(2.0),
                        ),
                        graphics::Rect::new(
                            phone_x + scaled_offset_x,
                            name_rect_y, // Position just below the image
                            label_width,
                            label_height,
                        ),
                        5.0,                                      // rounded corner radius
                        graphics::Color::new(0.2, 0.2, 0.2, 1.0), // Dark stroke
                    )?;
                    canvas.draw(&name_rect_stroke, DrawParam::default());

                    // Draw the contact name inside the rectangle
                    let contact_name = graphics::Text::new(
                        graphics::TextFragment::new(&phone_book_image.name)
                            .scale(64.0 * icon_scale)
                            .font("HostGroteskBoldRegular"),
                    );

                    // Get text dimensions to center it in the rect
                    let text_dims = contact_name
                        .dimensions(ctx)
                        .unwrap_or(graphics::Rect::new(0.0, 0.0, 0.0, 0.0));

                    canvas.draw(
                        &contact_name,
                        DrawParam::default().color(graphics::Color::WHITE).dest([
                            phone_x + scaled_offset_x + (label_width - text_dims.w) / 2.0,
                            name_rect_y + (label_height - text_dims.h) / 2.0,
                        ]),
                    );

                    phone_book_page_map.push((
                        phone_x + scaled_offset_x,
                        phone_x + scaled_offset_x + icon_width,
                        y_offset + scaled_offset_y,
                        name_rect_y + label_height,
                        phone_book_image.name.clone(),
                    ));
                }
                self.phone_state_config
                    .calling_app_config
                    .phone_book_page_map = phone_book_page_map;
            }

            // Page indicator, only when the phone book spans multiple pages.
            let total_pages = self.phone_book_images.len();
            if total_pages > 1 {
                let page_label = format!("{} / {}", self.calling_active_page + 1, total_pages);
                let page_text = graphics::Text::new(
                    graphics::TextFragment::new(page_label.as_str())
                        .scale(44.0 * icon_scale)
                        .font("HostGroteskBoldRegular"),
                );
                let page_dims = page_text
                    .dimensions(ctx)
                    .unwrap_or(graphics::Rect::new(0.0, 0.0, 0.0, 0.0));
                let pill_h = 64.0 * icon_scale;
                let pill_w = page_dims.w + pill_h;
                let pill_x = phone_x + (phone_width - pill_w) * 0.5;
                let pill_y = y_offset + view_height - pill_h * 1.4;
                let pill = graphics::Mesh::new_rounded_rectangle(
                    ctx,
                    graphics::DrawMode::Fill(graphics::FillOptions::DEFAULT),
                    graphics::Rect::new(pill_x, pill_y, pill_w, pill_h),
                    pill_h * 0.5,
                    graphics::Color::new(0.15, 0.15, 0.20, 0.85),
                )?;
                canvas.draw(&pill, DrawParam::default());
                canvas.draw(
                    &page_text,
                    DrawParam::default().color(graphics::Color::WHITE).dest([
                        pill_x + (pill_w - page_dims.w) * 0.5,
                        pill_y + (pill_h - page_dims.h) * 0.5,
                    ]),
                );
            }
        }

        Ok(())
    }

    pub(crate) fn phone_mouse_button_down(&mut self, button: event::MouseButton) -> GameResult {
        if button == MouseButton::Left {
            self.phone_state_config.message = None;
        }

        // handle small phone click
        if button == MouseButton::Left && self.phone_state_config.small_phone_hover {
            self.phone_state_config.in_phone = true;
            self.phone_message_notifications_alerts.clear();
            self.phone_message_notifications_first_draw.clear();

            return Ok(());
        }

        if button == MouseButton::Left
            && !self.phone_state_config.phone_hover
            && self.phone_state_config.in_phone
        {
            self.phone_state_config.in_phone = false;
            self.phone_state_config.in_app = None;
        }

        if button == MouseButton::Left && self.phone_state_config.in_phone {
            // Check for phone button selection
            if self.phone_state_config.in_app.is_none() {
                if let Some(hover) = self.phone_state_config.phone_button_hover {
                    let app_id = &game_config::get().presentation.phone_apps[hover];
                    if self
                        .player
                        .phone_state
                        .apps_inaccessable
                        .contains_key(app_id)
                    {
                        self.phone_state_config.message = Some((
                            self.player
                                .phone_state
                                .apps_inaccessable
                                .get(app_id)
                                .unwrap()
                                .to_string(),
                            3000.0,
                            1.0 / 3000.0,
                            1000.0,
                        ));
                        return Ok(());
                    }
                    // Use .get().cloned() to avoid moving out of the const array
                    self.phone_state_config.in_app = PhoneApp::from_config_id(app_id);
                    self.dragging_state.y_offset = 0.0;
                }

                if let Some(hover) = &self
                    .phone_state_config
                    .phone_physical_buttons_state
                    .phone_physical_button_hover
                {
                    if hover == &PhysicalButtons::Home || hover == &PhysicalButtons::Back {
                        if self.phone_state_config.in_phone {
                            self.phone_state_config.in_phone = false;
                            self.phone_message_notifications_alerts.clear();
                            self.phone_message_notifications_first_draw.clear();
                        } else {
                            self.dragging_state.y_offset = 0.0;
                        }
                    }
                }
            } else if let Some(hover) = &self
                .phone_state_config
                .phone_physical_buttons_state
                .phone_physical_button_hover
            {
                match hover {
                    PhysicalButtons::Back => {
                        if self.phone_state_config.in_phone
                            && self.phone_state_config.in_app.is_some()
                        {
                            if self.phone_state_config.in_app == Some(PhoneApp::Calling) {
                                if self.selected_phone_book_character.is_some() {
                                    self.selected_phone_book_character = None;
                                } else if self.calling_active_page > 0 {
                                    self.calling_active_page -= 1;
                                } else {
                                    self.phone_state_config.in_app = None;
                                }
                            } else if self.phone_state_config.in_app == Some(PhoneApp::Messages) {
                                if self
                                    .phone_messages_state
                                    .entered_messages_by_sender_name
                                    .is_none()
                                {
                                    self.phone_state_config.in_app = None;
                                }

                                self.phone_messages_state.entered_messages_by_sender = None;
                                self.phone_messages_state.entered_messages_by_sender_name = None;
                                self.dragging_state.y_offset = 0.0;
                            } else if self.phone_state_config.in_app == Some(PhoneApp::Progress) {
                                self.dragging_state.y_offset = 0.0;
                                self.progress_hover = None;

                                if self.progress_selected_quest.is_some() {
                                    self.progress_selected_quest = None;
                                } else {
                                    self.phone_state_config.in_app = None;
                                }
                            } else {
                                self.phone_state_config.in_app = None;
                            }
                        }
                    }

                    PhysicalButtons::Forward => {
                        if self.phone_state_config.in_phone
                            && self.phone_state_config.in_app.is_some()
                        {
                            if self.phone_state_config.in_app == Some(PhoneApp::Calling)
                                && self.selected_phone_book_character.is_none()
                            {
                                let last_page = self.phone_book_images.len().saturating_sub(1);
                                if self.calling_active_page < last_page {
                                    self.calling_active_page += 1;
                                }
                            }
                            self.dragging_state.y_offset = 0.0;
                        }
                    }
                    PhysicalButtons::Home => {
                        self.phone_state_config.in_app = None;
                    }
                }
            }
        }

        Ok(())
    }
}
