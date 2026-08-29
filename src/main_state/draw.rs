//! The frame: the active screen first, then everything the shell layers on top of it — the HUD,
//! the phone, the open menu, movie playback, dev overlay and modal messages.

use super::*;

pub(crate) fn draw_phone_message_notifications(
    ctx: &mut Context,
    canvas: &mut graphics::Canvas,
    image_cache: &mut ImageCache,
    phone_x: f32,
    phone_top_y: f32,
    phone_width: f32,
    phone_message_notifications_alerts: &VecDeque<(std::string::String, i16)>,
) -> GameResult {
    for (sender, remaining_time) in phone_message_notifications_alerts {
        // Calculate opacity based on remaining time (5000ms total duration)
        let opacity = if *remaining_time > 3000 {
            1.0
        } else {
            *remaining_time as f32 / 3000.0
        };

        let padding = 0.05 * phone_width;
        let icon_width = phone_width - 2.0 * padding;

        // Load and draw the notification icon
        let small_icon_path = game_config::asset(
            &game_config::get()
                .presentation
                .assets
                .phone_small_icon_template,
            &sender.to_lowercase(),
        );
        // A sender without an icon asset still gets a readable notification card.
        let mut icon_scale = icon_width / 512.0;
        if let Ok(icon) = check_image_cache(image_cache, ctx, &small_icon_path) {
            icon_scale = icon_width / icon.width() as f32;

            canvas.draw(
                icon,
                DrawParam::default()
                    .dest([phone_x + padding, phone_top_y + padding])
                    .scale([icon_scale, icon_scale])
                    .color([1.0, 1.0, 1.0, opacity]),
            );
        }

        // let message_icon = check_image_cache(image_cache, ctx, &format!("/phone_ui/home_icons/messages.png"));
        // let message_icon_scale = (phone_width * 0.25) / message_icon.as_ref().unwrap().width() as f32;
        // canvas.draw(*message_icon.as_ref().unwrap(), DrawParam::default()
        //     .dest([phone_x + padding, phone_top_y + padding + icon_width])
        //     .scale([message_icon_scale, message_icon_scale])
        //     .color([1.0, 1.0, 1.0, opacity]));

        let sender_as_string = &sender.to_string();

        canvas.set_premultiplied_text(false);

        draw_centralized_text_with_stroke(
            ctx,
            canvas,
            "New Message",
            "HostGroteskBoldExtra",
            75.0 * icon_scale,
            phone_x + phone_width * 0.5,
            phone_top_y + padding + icon_width,
            graphics::Color::new(1.0, 1.0, 1.0, opacity),
            graphics::Color::new(0.0, 0.0, 0.0, opacity),
        )?;

        draw_centralized_text_with_stroke(
            ctx,
            canvas,
            sender_as_string,
            "HostGroteskBoldExtra",
            100.0 * icon_scale,
            phone_x + phone_width * 0.5,
            phone_top_y + padding * 3.8 + icon_width,
            graphics::Color::new(1.0, 1.0, 1.0, opacity),
            graphics::Color::new(0.0, 0.0, 0.0, opacity),
        )?;
    }

    Ok(())
}

impl MainState {
    pub(crate) fn draw_shared_elements(
        &mut self,
        ctx: &mut Context,
        canvas: &mut graphics::Canvas,
    ) -> GameResult {
        let window_size = ctx.gfx.window().inner_size();
        let window_width = window_size.width as f32;
        let window_height = window_size.height as f32;

        // Get scaled dimensions
        let (viewport_width, viewport_height, offset_x, offset_y) = self
            .current_state
            .get_scaled_dimensions(window_width, window_height);

        let _ = canvas.set_scissor_rect(graphics::Rect::new(
            offset_x,
            offset_y,
            viewport_width,
            viewport_height,
        ));

        // Clone the (Arc-like) handle so the cache can be re-borrowed for the render-target pool.
        // Never panick on a missing background: a solid fill keeps the frame alive while the
        // error screen (or any other state) draws on top.
        let background_image = match check_image_cache(&mut self.image_cache, ctx, &self.background)
        {
            Ok(image) => image.clone(),
            Err(error) => {
                let fill = graphics::Mesh::new_rectangle(
                    ctx,
                    graphics::DrawMode::fill(),
                    graphics::Rect::new(offset_x, offset_y, viewport_width, viewport_height),
                    graphics::Color::new(0.05, 0.05, 0.08, 1.0),
                )?;
                canvas.draw(&fill, DrawParam::default());
                eprintln!(
                    "draw_shared_elements: background missing, path={} — {}",
                    self.background, error
                );
                return Ok(());
            }
        };
        let background_width = background_image.width() as f32;
        let background_height = background_image.height() as f32;

        // Calculate scaling factors
        let scale_x = viewport_width / background_width as f32;
        let scale_y = viewport_height / background_height as f32;

        if self.player.building != game_config::get().world_rules.world_building {
            self.offsets = (0.0, 0.0);
        }

        // Draw background
        // If in dialogue, create blur effect using multiple semi-transparent overlays
        if self
            .current_state
            .as_any()
            .downcast_ref::<WorldState>().is_none()
        {
            draw_image_with_blur(
                ctx,
                canvas,
                &self.shaders.blur_shader,
                &self.shaders.shader_params,
                &self.shaders.shader_params_second_pass,
                &mut self.image_cache,
                &background_image,
                viewport_width / background_width,
                viewport_height / background_height,
                offset_x + self.offsets.0 * scale_x,
                offset_y + self.offsets.1 * scale_y,
            )?;
        } else {
            canvas.draw(
                &background_image,
                DrawParam::default()
                    .scale([
                        viewport_width / background_width,
                        viewport_height / background_height,
                    ])
                    .dest([
                        offset_x + self.offsets.0 * scale_x,
                        offset_y + self.offsets.1 * scale_y,
                    ])
                    .color(if self.in_dialogue {
                        graphics::Color::new(0.7, 0.7, 0.7, 1.0)
                    } else {
                        graphics::Color::new(1.0, 1.0, 1.0, 1.0)
                    }),
            );
        }

        //if let Some(world_state) = self.current_state.as_any().downcast_ref::<WorldState>() {
        // if world_state.is_hovering.is_some() {
        //     if let Some(character_name) = world_state.is_hovering.as_ref() {
        //         if let Some(character_image) = self.character_images.get(character_name) {
        //             // Glow effect parameters
        //             let glow_layers = 6;
        //             let glow_spread: f32 = 1.015;
        //             let base_opacity: f32 = 0.15;
        //             let glow_color = [1.0, 0.95, 0.8, 1.0]; // Warm glow color

        //             // Draw outer glow layers
        //             for i in (0..glow_layers).rev() {
        //                 let scale_factor = glow_spread.powf(i as f32);
        //                 let layer_opacity = base_opacity / ((i as f32 * 0.7) + 1.0);

        //                 canvas.draw(character_image, DrawParam::default()
        //                     .scale([scale_x * scale_factor, scale_y * scale_factor])
        //                     .offset([
        //                         (scale_factor - 1.0) / 2.0,
        //                         (scale_factor - 1.0) / 2.0
        //                     ])
        //                     .dest([offset_x, offset_y])
        //                     .color([glow_color[0], glow_color[1], glow_color[2], layer_opacity]));
        //             }
        //         }
        //     }
        // }

        // Draw all character images (moved to WorldState::draw)
        //}

        Ok(())
    }

    pub(crate) fn draw_top_left_stats(
        &mut self,
        ctx: &mut Context,
        canvas: &mut graphics::Canvas,
    ) -> GameResult {
        let window_size = ctx.gfx.window().inner_size();
        let window_height = window_size.height as f32;

        let (viewport_width, viewport_height, offset_x, offset_y) = self
            .current_state
            .get_scaled_dimensions(window_size.width as f32, window_height);

        let dollar_image = check_image_cache(
            &mut self.image_cache,
            ctx,
            &game_config::resource("money").icon,
        )?
        .clone();
        let rect_x = offset_x + viewport_width * 0.007;
        let rect_y = offset_y + viewport_height * 0.02;
        let rect_width = viewport_width * 0.12;
        // Resource-bar layout is independent of whichever icon asset is used. Icons and text scale
        // down from this fixed UI height rather than allowing their source dimensions to resize bars.
        let rect_height = viewport_height * 0.05;
        let bar_gap: f32 = rect_height * 0.18;
        let icon_height = rect_height * 0.8;
        let dollar_scale = icon_height / dollar_image.height() as f32;
        let dollar_image_x = rect_x + rect_height * 0.05;
        let dollar_image_y = rect_y + (rect_height - icon_height) * 0.5;
        let text_size = rect_height * 0.62;
        let text_start_x = rect_x + rect_height * 0.92;
        let text_y_offset = rect_height * 0.16;

        let dollar_rect = graphics::Rect::new(rect_x, rect_y, rect_width, rect_height);
        let money_percentage = if self.player.player_stats.max_money > 0 {
            self.player.player_stats.money as f32 / self.player.player_stats.max_money as f32
        } else {
            0.0
        };
        draw_resource_bar(
            ctx,
            canvas,
            dollar_rect,
            rect_height * 0.38,
            graphics::Color::new(0.9, 0.65, 0.0, 1.0),
            money_percentage,
        )?;

        let elixer_rect = graphics::Rect::new(
            rect_x,
            rect_y + rect_height + bar_gap,
            rect_width,
            rect_height,
        );
        let elixer_percentage = if self.player.player_stats.max_elixer > 0 {
            self.player.player_stats.elixer as f32 / self.player.player_stats.max_elixer as f32
        } else {
            0.0
        };
        draw_resource_bar(
            ctx,
            canvas,
            elixer_rect,
            rect_height * 0.38,
            {
                let color = game_config::resource("elixer").primary_color;
                graphics::Color::new(color[0], color[1], color[2], 1.0)
            },
            elixer_percentage,
        )?;

        canvas.draw(
            &dollar_image,
            DrawParam::default()
                .scale([dollar_scale, dollar_scale])
                .dest([dollar_image_x, dollar_image_y])
                .color([1.0, 1.0, 1.0, 1.0]),
        );

        let elixer_image = check_image_cache(
            &mut self.image_cache,
            ctx,
            &game_config::resource("elixer").icon,
        )?
        .clone();
        let elixer_scale = icon_height / elixer_image.height() as f32;
        let elixer_image_x = rect_x
            + (icon_height - elixer_image.width() as f32 * elixer_scale) * 0.5
            - rect_height * 0.04;
        let elixer_image_y = elixer_rect.y + (rect_height - icon_height) * 0.5;

        canvas.draw(
            &elixer_image,
            DrawParam::default()
                .scale([elixer_scale, elixer_scale])
                .dest([elixer_image_x, elixer_image_y])
                .color([1.0, 1.0, 1.0, 1.0]),
        );

        let money = "$".to_owned() + &format_number(self.player.player_stats.money);
        // let money_stats_text = graphics::Text::new(graphics::TextFragment::new(&money).scale(90.0 * &scale_x).font("HostGroteskBoldLight")); // scale text size
        // canvas.draw(&money_stats_text, DrawParam::default().color(DEFAULT_STAT_TEXT_COLOR).dest([dollar_text_start_x, dollar_image_y]));

        let elixer = "€".to_owned() + &format_number(self.player.player_stats.elixer);

        draw_text_with_stroke(
            canvas,
            &money,
            "HostGroteskBoldLight",
            text_size,
            1.0,
            text_start_x,
            dollar_rect.y + text_y_offset,
            graphics::Color::WHITE,
            graphics::Color::BLACK,
        )?;

        draw_text_with_stroke(
            canvas,
            &elixer,
            "HostGroteskBoldLight",
            text_size,
            1.0,
            text_start_x,
            elixer_rect.y + text_y_offset,
            graphics::Color::WHITE,
            graphics::Color::BLACK,
        )?;

        // let elixer_stats_text = graphics::Text::new(graphics::TextFragment::new(&elixer).scale(90.0 * &scale_x).font("HostGroteskBoldLight")); // scale text size
        // canvas.draw(&elixer_stats_text, DrawParam::default().color(DEFAULT_STAT_TEXT_COLOR).dest([dollar_text_start_x, elixer_image_y]));

        Ok(())
    }

    // Dev overlay: a hint line normally, the full state-specific shortcut list while CTRL is held.
    pub(crate) fn draw_dev_overlay(
        &mut self,
        ctx: &mut Context,
        canvas: &mut graphics::Canvas,
    ) -> GameResult {
        let ctrl_held = ctx.keyboard.is_key_pressed(KeyCode::LControl)
            || ctx.keyboard.is_key_pressed(KeyCode::RControl);

        let mut lines: Vec<String> = Vec::new();
        if !ctrl_held {
            lines.push("DEV  |  hold CTRL for dev shortcuts".to_string());
        } else {
            lines.push("DEV SHORTCUTS".to_string());
            if let Some(tilemap) = self.current_state.as_any().downcast_ref::<TileMapState>() {
                lines.push(format!(
                    "Tile edit speed: {:.3}x",
                    tilemap.tile_edit_step_multiplier()
                ));
                lines.push("Shift +/-: halve/double tile edit speed".to_string());
                lines.push("Shift+W/S: scale hovered tile type".to_string());
                lines.push("Shift+arrows: nudge hovered tile type".to_string());
                lines.push("Ctrl+S: save tile settings".to_string());
                lines.push("Ctrl+M: export map to JSON".to_string());
                lines.push("Ctrl+L: reload map from JSON".to_string());
            } else if self.current_state.as_any().is::<DialogueState>() {
                lines.push("W/S: scale character image".to_string());
                lines.push("arrows: move character image".to_string());
                lines.push("script hot reload: save the .txt (auto)".to_string());
            } else if self.current_state.as_any().is::<WorldState>() {
                lines.push("arrows: move selected character or gateway".to_string());
                lines.push("WASD: resize (A/D width, W/S height)".to_string());
                lines.push("G: add arrow gateway at cursor".to_string());
                lines.push("Q/E: rotate arrow, Del: delete arrow".to_string());
                lines.push("Ctrl+S: save positions".to_string());
                lines.push("Ctrl+Shift+S: save + sync arrows to day/night".to_string());
                lines.push("Esc: deselect".to_string());
            } else if let Some(minigame) =
                self.current_state.as_any().downcast_ref::<MiniGameState>()
            {
                lines.push(if minigame.allows_escape_to_world() {
                    "Esc: leave minigame early"
                } else {
                    "Esc: disabled for this minigame"
                }
                .to_string());
            }
            lines.push("F8: launch traffic runner".to_string());
            lines.push("Ctrl+click settings icon: preferences".to_string());
        }

        let window_size = ctx.gfx.window().inner_size();
        let (_vw, viewport_height, offset_x, offset_y) = self
            .current_state
            .get_scaled_dimensions(window_size.width as f32, window_size.height as f32);
        let text_size = (viewport_height * 0.022).max(14.0);
        let line_gap = text_size * 1.25;
        let x = offset_x + text_size * 0.8;
        let mut y = offset_y + viewport_height - line_gap * (lines.len() as f32) - text_size;

        let bg = graphics::Mesh::new_rounded_rectangle(
            ctx,
            graphics::DrawMode::fill(),
            graphics::Rect::new(
                x - text_size * 0.4,
                y - text_size * 0.4,
                text_size * 22.0,
                line_gap * lines.len() as f32 + text_size * 0.6,
            ),
            6.0,
            Color::new(0.0, 0.0, 0.0, 0.55),
        )?;
        canvas.draw(&bg, DrawParam::default());

        for line in lines {
            draw_text_with_stroke(
                canvas,
                &line,
                "HostGroteskBoldRegular",
                text_size,
                0.8,
                x,
                y,
                Color::new(0.6, 1.0, 0.6, 1.0),
                Color::new(0.0, 0.0, 0.0, 1.0),
            )?;
            y += line_gap;
        }
        Ok(())
    }

    pub(crate) fn draw_ui(
        &mut self,
        ctx: &mut Context,
        canvas: &mut graphics::Canvas,
    ) -> GameResult {
        let window_size = ctx.gfx.window().inner_size();
        let window_width = window_size.width as f32;
        let window_height = window_size.height as f32;

        // Get scaled dimensions
        let (viewport_width, viewport_height, offset_x, offset_y) = self
            .current_state
            .get_scaled_dimensions(window_width, window_height);

        // Calculate scaling factors
        let scale_x = viewport_width / background_width();
        let scale_y = viewport_height / background_height();

        self.draw_top_left_stats(ctx, canvas)?;

        let phone_background_path = game_config::asset(
            &game_config::get()
                .presentation
                .assets
                .phone_background_template,
            &self.player.phone_state.active_background,
        );
        let phone_background_image =
            check_image_cache(&mut self.image_cache, ctx, &phone_background_path);

        let phone_scale = if self.phone_state_config.in_phone {
            scale_x * 1.15
        } else {
            scale_x * 0.3
        };
        let phone_offset_y = if self.phone_state_config.in_phone {
            offset_y - 0.06 * viewport_height
        } else {
            offset_y + viewport_height * 0.73
        };

        let width = phone_background_image.as_ref().unwrap().width() as f32 * phone_scale;
        let phone_x = if self.phone_state_config.in_phone {
            offset_x + 0.5 * viewport_width - width * 0.5
        } else {
            offset_x + width * 0.02
        };

        if !self.phone_state_config.in_phone {
            self.phone_state_config.phone.position = None;
            self.phone_state_config.phone.small_phone_position = Some(PhoneLocation {
                x: phone_x,
                y: phone_offset_y,
                width,
                height: phone_background_image.as_ref().unwrap().height() as f32 * phone_scale,
            });
        } else {
            self.phone_state_config.phone.small_phone_position = None;
            self.phone_state_config.phone.position = Some(PhoneLocation {
                x: phone_x,
                y: phone_offset_y,
                width,
                height: phone_background_image.as_ref().unwrap().height() as f32 * phone_scale,
            });
        }

        let hovered =
            !self.phone_state_config.in_phone && self.phone_state_config.small_phone_hover;

        let mut draw_background = true;
        if let Some(in_app) = self.phone_state_config.in_app.clone() {
            let background_color = match &in_app {
                PhoneApp::Bank => graphics::Color::new(0.93, 0.94, 0.96, 1.0).into(),
                PhoneApp::Messages => graphics::Color::new(0.0, 0.0, 0.0, 1.0).into(),
                PhoneApp::Calling => graphics::Color::new(0.85, 0.85, 0.85, 0.7).into(),
                PhoneApp::Gallery => graphics::Color::new(0.95, 0.95, 0.95, 1.0).into(),
                PhoneApp::Save => None,
                PhoneApp::Progress => graphics::Color::new(0.95, 0.95, 0.95, 1.0).into(),
                PhoneApp::MeatMarket => None,
                PhoneApp::SlaveTok => None,
            };
            if background_color.is_some() && background_color.unwrap().a == 1.0 {
                draw_background = false;
            }

            if let Some(color) = background_color {
                let background_rect = graphics::Mesh::new_rectangle(
                    ctx,
                    graphics::DrawMode::Fill(graphics::FillOptions::DEFAULT),
                    graphics::Rect::new(
                        phone_x + 0.05 * width,
                        0.08 * viewport_height + offset_y,
                        width * 0.91,
                        0.8 * viewport_height,
                    ),
                    color,
                )?;

                if draw_background {
                    canvas.draw(
                        *phone_background_image.as_ref().unwrap(),
                        DrawParam::new()
                            .scale([phone_scale, phone_scale])
                            .dest([phone_x, phone_offset_y])
                            .color([1.0, 1.0, 1.0, 1.0]),
                    );
                }

                canvas.draw(&background_rect, DrawParam::default());
            }
        } else {
            canvas.draw(
                *phone_background_image.as_ref().unwrap(),
                DrawParam::new()
                    .scale([phone_scale, phone_scale])
                    .dest([phone_x, phone_offset_y])
                    .color([1.0, 1.0, 1.0, 1.0]),
            );
        }
        let phone_top_y = phone_offset_y + 0.04 * viewport_height;

        if !self.phone_message_notifications_alerts.is_empty() {
            draw_phone_message_notifications(
                ctx,
                canvas,
                &mut self.image_cache,
                phone_x,
                phone_top_y,
                width,
                &self.phone_message_notifications_alerts,
            )?;
        }

        let phone_image = check_image_cache(
            &mut self.image_cache,
            ctx,
            &game_config::get().presentation.assets.phone_frame,
        );

        draw_image_with_optional_hover(
            canvas,
            &self.shaders.glow_shader,
            phone_image.as_ref().unwrap(),
            phone_scale,
            phone_scale,
            phone_x,
            phone_offset_y,
            hovered,
            5.0,
            graphics::Color::new(1.0, 1.0, 1.0, 1.0),
            graphics::Color::new(1.2, 1.2, 1.2, 1.0),
        );

        if self.phone_state_config.in_app.is_none()
            && self.phone_message_notifications_alerts.is_empty()
        {
            let app_scale = phone_scale;
            let app_width = app_scale * 256.0;
            let mid_padding = app_width * 0.08;

            let side_padding = (width - 2.0 * mid_padding - 3.0 * app_width) * 0.5;

            let mut home_app_hover_map: Vec<(f32, f32, f32, f32, usize)> = Vec::new();
            let mut app_x = side_padding + phone_x;
            let mut app_y = phone_offset_y + 360.0 * phone_scale;
            for (i, app_icon) in game_config::get()
                .presentation
                .phone_apps
                .iter()
                .enumerate()
            {
                let app_path = game_config::asset(
                    &game_config::get()
                        .presentation
                        .assets
                        .phone_app_icon_template,
                    app_icon,
                );
                let app_image = check_image_cache(&mut self.image_cache, ctx, &app_path);
                if i > 0 && i % 3 == 0 {
                    app_x = side_padding + phone_x;
                    app_y += app_width + mid_padding;
                }

                let app_hovered = self.phone_state_config.phone_button_hover.is_some()
                    && self.phone_state_config.phone_button_hover.as_ref().unwrap() == &i;

                draw_image_with_optional_hover(
                    canvas,
                    &self.shaders.glow_shader,
                    app_image.as_ref().unwrap(),
                    app_scale,
                    app_scale,
                    app_x,
                    app_y,
                    app_hovered,
                    10.0,
                    graphics::Color::new(1.0, 1.0, 1.0, 1.0),
                    graphics::Color::new(1.2, 1.2, 1.2, 1.0),
                );

                home_app_hover_map.push((app_x, app_x + app_width, app_y, app_y + app_width, i));
                app_x += app_width + mid_padding;
            }

            self.phone_state_config.home_app_hover_map = home_app_hover_map;
        }

        let home_x = phone_x + width * 0.5 - 256.0 * phone_scale * 0.5;
        let home_y = phone_offset_y + 0.9 * viewport_height;

        let forward_x = phone_x + width * 0.645;
        let back_x = phone_x + width * 0.105;

        let arrows_y = phone_offset_y + 0.898 * viewport_height;

        self.phone_state_config
            .phone_physical_buttons_state
            .phone_physical_buttons_locations = vec![
            (
                PhysicalButtons::Home,
                PhoneLocation {
                    x: home_x,
                    width: 256.0 * phone_scale,
                    y: home_y,
                    height: 128.0 * phone_scale,
                },
            ),
            (
                PhysicalButtons::Forward,
                PhoneLocation {
                    x: forward_x,
                    width: 256.0 * phone_scale,
                    y: arrows_y,
                    height: 128.0 * phone_scale,
                },
            ),
            (
                PhysicalButtons::Back,
                PhoneLocation {
                    x: back_x,
                    width: 256.0 * phone_scale,
                    y: arrows_y,
                    height: 128.0 * phone_scale,
                },
            ),
        ];

        if let Some(hover) = &self
            .phone_state_config
            .phone_physical_buttons_state
            .phone_physical_button_hover
        {
            match hover {
                PhysicalButtons::Home => {
                    // draw home button hover
                    let home_button_image = check_image_cache(
                        &mut self.image_cache,
                        ctx,
                        &game_config::get().presentation.assets.phone_home_button,
                    );
                    draw_image_with_optional_hover(
                        canvas,
                        &self.shaders.glow_shader,
                        home_button_image.as_ref().unwrap(),
                        phone_scale,
                        phone_scale,
                        home_x,
                        home_y,
                        true,
                        3.0,
                        graphics::Color::new(1.0, 1.0, 1.0, 1.0),
                        graphics::Color::new(1.2, 1.2, 1.2, 1.0),
                    );
                }
                PhysicalButtons::Forward => {
                    // draw forward button hover
                    let forward_button_image = check_image_cache(
                        &mut self.image_cache,
                        ctx,
                        &game_config::get().presentation.assets.phone_forward_button,
                    );
                    draw_image_with_optional_hover(
                        canvas,
                        &self.shaders.glow_shader,
                        forward_button_image.as_ref().unwrap(),
                        phone_scale,
                        phone_scale,
                        forward_x,
                        arrows_y,
                        true,
                        5.0,
                        graphics::Color::new(1.0, 1.0, 1.0, 1.0),
                        graphics::Color::new(1.2, 1.2, 1.2, 1.0),
                    );
                }
                PhysicalButtons::Back => {
                    // draw back button hover
                    let back_button_image = check_image_cache(
                        &mut self.image_cache,
                        ctx,
                        &game_config::get().presentation.assets.phone_back_button,
                    );
                    draw_image_with_optional_hover(
                        canvas,
                        &self.shaders.glow_shader,
                        back_button_image.as_ref().unwrap(),
                        phone_scale,
                        phone_scale,
                        back_x,
                        arrows_y,
                        true,
                        5.0,
                        graphics::Color::new(1.0, 1.0, 1.0, 1.0),
                        graphics::Color::new(1.2, 1.2, 1.2, 1.0),
                    );
                }
            }
        }

        // // draw phone message notifications alerts if not in_phone
        // if !self.phone_state_config.in_phone{
        //     // Draw message notifications
        //     draw_phone_message_notifications(ctx, canvas, &mut self.image_cache, &self.phone_state_config.phone.small_phone_position, &self.player.phone_state.message_notifications)?;
        // }

        let top_right_ui = &game_config::get().presentation.top_right_ui;
        for (i, ui_top_right) in top_right_ui.iter().enumerate() {
            let icon_id = if ui_top_right == "time" {
                game_config::get()
                    .presentation
                    .time_period_icons
                    .get(self.player.time as usize)
                    .or_else(|| game_config::get().presentation.time_period_icons.first())
                    .map(String::as_str)
                    .unwrap_or("time")
            } else {
                ui_top_right
            };
            let icon_path = game_config::asset(
                &game_config::get()
                    .presentation
                    .assets
                    .top_right_icon_template,
                icon_id,
            );
            let image = check_image_cache(&mut self.image_cache, ctx, &icon_path);

            if let Ok(image) = image {
                canvas.draw(
                    image,
                    DrawParam::default()
                        .scale([scale_x * 0.7, scale_y * 0.7])
                        .dest([
                            offset_x + viewport_width
                                - (top_right_ui.len() - i) as f32 * viewport_width * 0.05,
                            offset_y + 0.005 * viewport_height,
                        ])
                        .color(
                            if self.top_right_ui_hover.is_some()
                                && self.top_right_ui_hover.unwrap() == i
                            {
                                [1.3, 1.3, 1.3, 1.0]
                            } else {
                                [1.0, 1.0, 1.0, 1.0]
                            },
                        ),
                );
            }

            // Hit region (same bounds the old hover check used); the drawn image above is just
            // this owner's visual.
            let slot_x =
                offset_x + viewport_width - (top_right_ui.len() - i) as f32 * viewport_width * 0.05;
            interaction::register(
                format!("ui:{}", ui_top_right),
                graphics::Rect::new(
                    slot_x,
                    0.0,
                    viewport_width * 0.05,
                    offset_y + 0.09 * viewport_height,
                ),
            );
        }

        // Handle drawing for in_app home screen
        if let Some(in_app) = self.phone_state_config.in_app.clone() {
            let _ = canvas.set_scissor_rect(graphics::Rect::new(
                0.0,
                offset_y + 0.106 * viewport_height, // Top boundary
                phone_x + width,
                offset_y + 0.718 * viewport_height, // Height (adjusted for top and bottom margins)
            ));

            if in_app == PhoneApp::Calling {
                self.draw_calling_app(
                    ctx,
                    canvas,
                    phone_scale,
                    phone_x,
                    offset_y + 0.11 * viewport_height,
                    width,
                    0.608 * viewport_height,
                )?;
            }

            if in_app == PhoneApp::Messages {
                self.draw_messages_app(
                    ctx,
                    canvas,
                    phone_scale,
                    phone_x,
                    offset_y + 0.104 * viewport_height,
                    width,
                    0.612 * viewport_height,
                )?;
            }

            canvas.set_default_scissor_rect();

            if in_app == PhoneApp::Progress {
                self.draw_quest_app(
                    ctx,
                    canvas,
                    offset_x,
                    offset_y,
                    scale_x,
                    scale_y,
                    window_width,
                )?;
            }

            if in_app == PhoneApp::Bank {
                self.draw_bank_app(
                    ctx,
                    canvas,
                    offset_x,
                    offset_y,
                    scale_x,
                    scale_y,
                    window_width,
                )?;
            }
        }

        if self.phone_state_config.in_phone && self.saving_player_alpha > 0.0 {
            canvas.draw(
                &self.phone_quick_save,
                DrawParam::default()
                    .scale([scale_x, scale_y])
                    .dest([offset_x, offset_y])
                    .color([1.0, 1.0, 1.0, self.saving_player_alpha]),
            );
        }

        let _ = canvas.set_scissor_rect(graphics::Rect::new(0.0, 0.0, window_width, window_height));

        Ok(())
    }

    pub(crate) fn draw_movie(
        &mut self,
        ctx: &mut Context,
        canvas: &mut graphics::Canvas,
    ) -> GameResult {
        if let Some(current_movie) = &self.movie_playing_state.current_movie {
            if let Some(movie) = self
                .movie_playing_state
                .movies
                .get_mut(current_movie.current_path())
            {
                if self.movie_playing_state.update_movie_after_reverse_flag
                    && !movie.is_currently_reversing
                {
                    movie.configure(current_movie.options());
                    self.movie_playing_state.update_movie_after_reverse_flag = false;
                }
            }

            let window_size = ctx.gfx.window().inner_size();
            let (viewport_width, viewport_height, offset_x, offset_y) = self
                .current_state
                .get_scaled_dimensions(window_size.width as f32, window_size.height as f32);
            current_movie.draw(
                canvas,
                &self.movie_playing_state.movies,
                MovieViewport::new(viewport_width, viewport_height, offset_x, offset_y),
            );
        };

        Ok(())
    }

    pub(crate) fn draw_display_message(
        &mut self,
        ctx: &mut Context,
        canvas: &mut graphics::Canvas,
    ) -> GameResult {
        if let Some((message, fade_duration, alpha_fade_ratio, time_before_fade)) =
            &mut self.phone_state_config.message
        {
            let (viewport_width, viewport_height, offset_x, offset_y) =
                self.current_state.get_scaled_dimensions(
                    ctx.gfx.window().inner_size().width as f32,
                    ctx.gfx.window().inner_size().height as f32,
                );

            let alpha = *fade_duration * *alpha_fade_ratio;

            // Scale box height based on viewport
            let box_height = viewport_height * 0.2; // 20% of viewport height

            let dialogue_box = graphics::Mesh::new_rectangle(
                ctx,
                graphics::DrawMode::fill(),
                graphics::Rect::new(
                    offset_x,
                    offset_y + viewport_height - box_height,
                    viewport_width,
                    box_height,
                ),
                graphics::Color::from_rgba(0, 0, 0, (255.0 * alpha) as u8),
            )?;
            canvas.draw(&dialogue_box, DrawParam::default());

            // Scale text size based on viewport height
            let text_scale = viewport_height * 0.03; // 3% of viewport height
            let text =
                graphics::Text::new(graphics::TextFragment::new(message.clone()).scale(text_scale));

            // Center text in dialogue box
            let text_dims = text.dimensions(ctx);
            let text_x = offset_x + (viewport_width - text_dims.unwrap().w) / 2.0;
            let text_y = offset_y + viewport_height - (box_height + text_dims.unwrap().h) / 2.0;

            canvas.set_premultiplied_text(false);

            canvas.draw(
                &text,
                DrawParam::default()
                    .dest([text_x, text_y])
                    .color([1.0, 1.0, 1.0, alpha]),
            );

            if *time_before_fade <= 0.0 {
                *fade_duration -= ctx.time.delta().as_millis() as f32;
            }
            println!("⏳ Phone message duration remaining: {} ms", *fade_duration);
        }

        Ok(())
    }

    // One rendered frame. Called by the `EventHandler::draw` impl.
    pub(crate) fn draw_frame(&mut self, ctx: &mut Context) -> GameResult {
        // The startup splash owns the whole frame; no captures can be pending while it runs.
        if self.splash.is_some() {
            return self.draw_splash_frame(ctx);
        }

        // Complete last frame's capture: its GPU commands were submitted when that frame
        // ended, so the pixels are readable now.
        if let Some((target, request)) = self.pending_readback.take() {
            let thumbnail = match target.to_pixels(ctx) {
                Ok(pixels) => {
                    make_thumbnail_png(pixels, target.width(), target.height(), target.format())
                }
                Err(err) => {
                    println!("thumbnail capture failed: {}", err);
                    None
                }
            };
            match request {
                CaptureRequest::QuickSave { dialogue } => {
                    player::save_game(
                        &self.player,
                        dialogue,
                        player::QUICKSAVE_STEM,
                        "Quick Save",
                        thumbnail,
                    );
                    self.saving_player_alpha = 1.0;
                    self.dirty = true;
                }
                CaptureRequest::AutoSave { dialogue } => {
                    let stem = self.player.save.to_string();
                    player::save_game(&self.player, dialogue, &stem, "Autosave", thumbnail);
                    self.dirty = true;
                }
                CaptureRequest::OpenSaveMenu { dialogue } => {
                    self.captured_thumbnail = thumbnail;
                    self.dialogue_resume = dialogue;
                    self.transition_state(ctx, GameStateType::SaveLoadMenu { save_mode: true })?;
                }
            }
        }

        if self.dirty || self.player.dev_mode {
            //   println!("Redrawing screen...");

            // When a save wants a screenshot, render this frame into an offscreen target
            // instead, blit it to the real frame, and hand the pixels to the save.
            let capture_target = if self.pending_capture.is_some() {
                // A dedicated texture, NOT image_cache.acquire_render_target: that pool is
                // recycled by the glass/scene effects inside this same frame, which would
                // clobber the capture.
                let window_size = ctx.gfx.window().inner_size();
                Some(graphics::Image::new_canvas_image(
                    ctx,
                    ctx.gfx.surface_format(),
                    window_size.width.max(1),
                    window_size.height.max(1),
                    1,
                ))
            } else {
                None
            };

            let mut canvas = match &capture_target {
                Some(target) => graphics::Canvas::from_image(ctx, target.clone(), Color::BLACK),
                None => graphics::Canvas::from_frame(ctx, None),
            };

            self.dirty = false;
            self.image_cache.mark_frame_drawn();
            interaction::start_frame_registration();
            let state_name = if self.current_state.as_any().is::<HomePageState>() {
                "homepage".to_string()
            } else if self.current_state.as_any().is::<WorldState>() {
                "world".to_string()
            } else if self.current_state.as_any().is::<ErrorDisplayState>() {
                "resource_error".to_string()
            } else if let Some(dialogue_state) =
                self.current_state.as_any().downcast_ref::<DialogueState>()
            {
                let (index, total, on_choice) = dialogue_state.position_summary();
                format!(
                    "dialogue idx={}/{}{}",
                    index,
                    total,
                    if on_choice { " choice" } else { "" }
                )
            } else if self.current_state.as_any().is::<TileMapState>() {
                "tilemap".to_string()
            } else if self.current_state.as_any().is::<save_menu::SaveMenuState>() {
                "save_menu".to_string()
            } else if let Some(minigame) =
                self.current_state.as_any().downcast_ref::<MiniGameState>()
            {
                format!("minigame:{}", minigame.id())
            } else {
                "other".to_string()
            };
            interaction::set_state_label(format!(
                "{}{}{}{}{}",
                state_name,
                if self.settings_menu_open {
                    " +settings"
                } else {
                    ""
                },
                if self.inventory_menu_open {
                    " +inventory"
                } else {
                    ""
                },
                if self.movie_playing_state.playing_movie {
                    " +movie"
                } else {
                    ""
                },
                if self.outcome_reveal.is_some() {
                    " +reward"
                } else {
                    ""
                },
            ));

            canvas.set_default_shader();

            // If we have an active movie, only draw the movie frames
            // if self.play_movie_dialogue.is_some() && !self.movie_frames.is_empty() {
            //     self.draw_movie(ctx, &mut canvas)?;
            //     canvas.finish(ctx)?;
            //     return Ok(());
            // }

            // Rest of draw logic only runs if no movie is playing
            // ... existing draw code ...

            if !self.movie_playing_state.playing_movie
                && !self.current_state.as_any().is::<TileMapState>()
                && !self.current_state.as_any().is::<MiniGameState>()
                && !self.current_state.as_any().is::<ErrorDisplayState>()
            {
                self.draw_shared_elements(ctx, &mut canvas)?;
            }

            if self.movie_playing_state.playing_movie {
                self.draw_movie(ctx, &mut canvas)?;
            }

            self.current_state.draw(
                ctx,
                &mut canvas,
                &mut self.image_cache,
                &mut self.player,
                &self.shaders,
            )?;

            if !self.current_state.as_any().is::<HomePageState>()
                && !self.current_state.as_any().is::<DialogueState>()
                && !self.current_state.as_any().is::<InteractionMenuState>()
                && !self.current_state.as_any().is::<save_menu::SaveMenuState>()
                && !self.current_state.as_any().is::<MiniGameState>()
                && !self.current_state.as_any().is::<ErrorDisplayState>()
            {
                self.draw_ui(ctx, &mut canvas)?;
            }

            if self.current_state.as_any().is::<WorldState>()
                || self.current_state.as_any().is::<TileMapState>()
            {
                self.draw_display_message(ctx, &mut canvas)?;
            }

            if self.settings_menu_open {
                self.draw_settings_menu(ctx, &mut canvas)?;
            }

            if self.inventory_menu_open {
                self.draw_inventory_menu(ctx, &mut canvas)?;
            }

            if let Some(reveal) = &self.outcome_reveal {
                let window_size = ctx.gfx.window().inner_size();
                let (viewport_width, viewport_height, offset_x, offset_y) = self
                    .current_state
                    .get_scaled_dimensions(window_size.width as f32, window_size.height as f32);
                interaction::register(
                    "reward:advance",
                    graphics::Rect::new(offset_x, offset_y, viewport_width, viewport_height),
                );
                dialogue::draw_outcome_reveal(
                    ctx,
                    &mut canvas,
                    &mut self.image_cache,
                    reveal,
                    viewport_width,
                    viewport_height,
                    offset_x,
                    offset_y,
                )?;
            }

            if self.player.dev_mode {
                self.draw_dev_overlay(ctx, &mut canvas)?;
            }

            canvas.finish(ctx)?;

            if let Some(target) = capture_target {
                // Show the captured frame so the player never sees a black flash.
                let mut frame_canvas = graphics::Canvas::from_frame(ctx, None);
                frame_canvas.draw(&target, DrawParam::default());
                frame_canvas.finish(ctx)?;

                // The render commands for `target` are only submitted when ggez ends this
                // frame, so reading the pixels now would return an empty texture. Park the
                // image and finish the request at the start of the next draw.
                if let Some(request) = self.pending_capture.take() {
                    self.pending_readback = Some((target, request));
                    self.dirty = true;
                }
            }

            // Commit this frame's interaction owners so hover/click/dev-api queries see exactly
            // what was just drawn (and they persist correctly once the game goes idle).
            interaction::commit_frame();
        }

        Ok(())
    }
}
