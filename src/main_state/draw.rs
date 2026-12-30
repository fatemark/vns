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
        if let Ok(icon) = check_image_cache(image_cache, ctx, &small_icon_path) {
            let icon_scale = icon_width / icon.width() as f32;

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

        let sender_display = game_config::get()
            .characters
            .characters
            .iter()
            .find(|c| c.id.eq_ignore_ascii_case(sender))
            .map(|c| c.display_name.clone())
            .unwrap_or_else(|| crate::locations::humanize_slug(sender));

        canvas.set_premultiplied_text(false);

        let label_size = (phone_width * 0.125).clamp(11.0, 34.0);
        let name_size = (phone_width * 0.165).clamp(13.0, 46.0);
        let text_top = phone_top_y + padding * 1.4 + icon_width;

        draw_centralized_text_with_stroke(
            ctx,
            canvas,
            &crate::ui_text::get("new_message"),
            StrokedText::new(
                "HostGroteskBold",
                label_size,
                graphics::Color::new(0.96, 0.86, 0.58, opacity),
                graphics::Color::new(0.0, 0.0, 0.0, opacity),
            ),
            [phone_x + phone_width * 0.5, text_top],
        )?;

        draw_centralized_text_with_stroke(
            ctx,
            canvas,
            &sender_display,
            StrokedText::new(
                "HostGroteskBoldExtra",
                name_size,
                graphics::Color::new(1.0, 1.0, 1.0, opacity),
                graphics::Color::new(0.0, 0.0, 0.0, opacity),
            ),
            [phone_x + phone_width * 0.5, text_top + label_size * 1.18],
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
                log::warn!(
                    "draw_shared_elements: background missing, path={} — {}",
                    self.background,
                    error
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

        // The background is blurred behind screens that sit on top of a location (dialogue,
        // menus) and drawn sharp for screens that show the location itself.
        if !self.current_state.traits().sharp_background {
            draw_image_with_blur(
                ctx,
                canvas,
                &mut self.shaders,
                &mut self.image_cache,
                &background_image,
                [
                    viewport_width / background_width,
                    viewport_height / background_height,
                ],
                [
                    offset_x + self.offsets.0 * scale_x,
                    offset_y + self.offsets.1 * scale_y,
                ],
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

        let rect_x = offset_x + viewport_width * 0.007;
        let rect_y = offset_y + viewport_height * 0.02;
        let rect_width = viewport_width * 0.12;
        // Resource-bar layout is independent of whichever icon asset is used. Icons and text scale
        // down from this fixed UI height rather than allowing their source dimensions to resize bars.
        let rect_height = viewport_height * 0.05;
        let bar_gap: f32 = rect_height * 0.18;
        let icon_height = rect_height * 0.8;
        let text_size = rect_height * 0.62;
        let text_start_x = rect_x + rect_height * 0.92;
        let text_y_offset = rect_height * 0.16;
        let font = game_config::get().presentation.stats_font.clone();

        // One bar or compact chip per resource marked `hud` in presentation.json.
        let hud_resources: Vec<&game_config::ResourcePresentation> = game_config::get()
            .presentation
            .resources
            .iter()
            .filter(|resource| resource.hud)
            .collect();

        if game_config::get().presentation.ui_theme.hud_style
            == game_config::HudPresentationStyle::CompactChips
        {
            let theme = &game_config::get().presentation.ui_theme;
            let chip_h = (viewport_height * 0.040).clamp(28.0, 46.0);
            let chip_gap = (viewport_width * 0.0055).max(7.0);
            let mut cur_x = offset_x + viewport_width * 0.012;
            let chip_y = offset_y + viewport_height * 0.015;
            let text_px = (chip_h * 0.46).max(12.0);
            let icon_sz = chip_h * 0.60;

            for resource in hud_resources {
                let amount = self.player.resource(&resource.id);
                let val_str = format!("{}{}", resource.symbol.trim_end(), if resource.symbol.is_empty() {
                    format_number(amount)
                } else {
                    format!(" {}", format_number(amount))
                });
                let vt = graphics::Text::new(
                    graphics::TextFragment::new(val_str.as_str())
                        .font(font.clone())
                        .scale(text_px),
                );
                let vd = vt.measure(ctx)?;
                let pad_x = (chip_h * 0.28).max(9.0);
                let chip_w = pad_x + icon_sz + 7.0 + vd.x + pad_x;
                let rect = graphics::Rect::new(cur_x, chip_y, chip_w, chip_h);
                let rad = chip_h * 0.5;

                draw_soft_shadow(ctx, canvas, rect, rad, 3.5, 6.0, 0.34)?;
                let bg = graphics::Mesh::new_rounded_rectangle(
                    ctx,
                    graphics::DrawMode::fill(),
                    rect,
                    rad,
                    graphics::Color::new(0.05, 0.08, 0.14, 0.80),
                )?;
                canvas.draw(&bg, DrawParam::default());

                // Bounded vitality resources (like Stamina 0..100) get a subtle bottom gauge bar.
                let (minimum, maximum) = game_config::resource_limits(&resource.id);
                if maximum != i64::MAX && maximum > minimum && (maximum - minimum) <= 10_000 {
                    let fill_pct =
                        ((amount - minimum) as f64 / (maximum - minimum) as f64).clamp(0.0, 1.0)
                            as f32;
                    let track_w = (chip_w - rad * 1.1).max(12.0);
                    let track_x = cur_x + (chip_w - track_w) * 0.5;
                    let track_y = chip_y + chip_h - 4.5;
                    let tr = graphics::Mesh::new_rounded_rectangle(
                        ctx,
                        graphics::DrawMode::fill(),
                        graphics::Rect::new(track_x, track_y, track_w, 2.4),
                        1.2,
                        graphics::Color::new(1.0, 1.0, 1.0, 0.14),
                    )?;
                    canvas.draw(&tr, DrawParam::default());
                    if fill_pct > 0.0 {
                        let c = resource.primary_color;
                        let fr = graphics::Mesh::new_rounded_rectangle(
                            ctx,
                            graphics::DrawMode::fill(),
                            graphics::Rect::new(track_x, track_y, (track_w * fill_pct).max(2.4), 2.4),
                            1.2,
                            graphics::Color::new(c[0], c[1], c[2], 0.95),
                        )?;
                        canvas.draw(&fr, DrawParam::default());
                    }
                }

                let rim = graphics::Mesh::new_rounded_rectangle(
                    ctx,
                    graphics::DrawMode::stroke(1.2),
                    rect,
                    rad,
                    graphics::Color::from(theme.panel_border_color),
                )?;
                canvas.draw(&rim, DrawParam::default());

                if let Ok(icon) = check_image_cache(&mut self.image_cache, ctx, &resource.icon) {
                    let icon = icon.clone();
                    let s = icon_sz / icon.height().max(icon.width()).max(1) as f32;
                    let iw = icon.width() as f32 * s;
                    let ih = icon.height() as f32 * s;
                    canvas.draw(
                        &icon,
                        DrawParam::default().scale([s, s]).dest([
                            cur_x + pad_x + (icon_sz - iw) * 0.5,
                            chip_y + (chip_h - ih) * 0.5,
                        ]),
                    );
                }

                let tx = cur_x + pad_x + icon_sz + 7.0;
                let ty = chip_y + (chip_h - vd.y) * 0.5 - 0.8;
                canvas.draw(
                    &vt,
                    DrawParam::default()
                        .dest([tx + 1.0, ty + 1.3])
                        .color(graphics::Color::new(0.0, 0.0, 0.0, 0.72)),
                );
                canvas.draw(
                    &vt,
                    DrawParam::default()
                        .dest([tx, ty])
                        .color(graphics::Color::from(theme.text_primary)),
                );

                cur_x += chip_w + chip_gap;
            }
            return Ok(());
        }
        for (row, resource) in hud_resources.into_iter().enumerate() {
            let bar = graphics::Rect::new(
                rect_x,
                rect_y + row as f32 * (rect_height + bar_gap),
                rect_width,
                rect_height,
            );
            let amount = self.player.resource(&resource.id);
            let (minimum, maximum) = game_config::resource_limits(&resource.id);
            let fill = if maximum != i64::MAX && maximum > minimum {
                ((amount - minimum) as f64 / (maximum - minimum) as f64).clamp(0.0, 1.0) as f32
            } else {
                0.0
            };
            let color = resource.primary_color;
            draw_resource_bar(
                ctx,
                canvas,
                bar,
                rect_height * 0.38,
                graphics::Color::new(color[0], color[1], color[2], 1.0),
                fill,
            )?;

            let icon = check_image_cache(&mut self.image_cache, ctx, &resource.icon)?.clone();
            let icon_scale = icon_height / icon.height() as f32;
            let icon_x = rect_x
                + (icon_height - icon.width() as f32 * icon_scale) * 0.5
                + rect_height * 0.05;
            let icon_y = bar.y + (rect_height - icon_height) * 0.5;
            canvas.draw(
                &icon,
                DrawParam::default()
                    .scale([icon_scale, icon_scale])
                    .dest([icon_x, icon_y])
                    .color([1.0, 1.0, 1.0, 1.0]),
            );

            draw_text_with_stroke(
                canvas,
                &format!("{}{}", resource.symbol, format_number(amount)),
                StrokedText {
                    font: &font,
                    size: text_size,
                    stroke: 1.0,
                    fill: graphics::Color::WHITE,
                    outline: graphics::Color::BLACK,
                },
                [text_start_x, bar.y + text_y_offset],
            )?;
        }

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
            lines.extend(self.current_state.dev_shortcuts());
            if !game_config::get().new_game.enabled_game_modes.is_empty() {
                lines.push("F8: launch the first enabled minigame".to_string());
            }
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
                StrokedText {
                    font: "HostGroteskBoldRegular",
                    size: text_size,
                    stroke: 0.8,
                    fill: Color::new(0.6, 1.0, 0.6, 1.0),
                    outline: Color::new(0.0, 0.0, 0.0, 1.0),
                },
                [x, y],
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

        // Games without a phone (presentation.json `phone.enabled: false`) only get the HUD.
        if !game_config::phone_enabled() {
            self.draw_top_right_ui(
                ctx,
                canvas,
                (viewport_width, viewport_height, offset_x, offset_y),
            );
            return Ok(());
        }

        // Compact phone button mode when minimized (eliminates the corner phone bezel).
        if !self.phone_state_config.in_phone
            && game_config::get().presentation.ui_theme.minimized_phone_style
                == game_config::MinimizedPhoneStyle::Button
        {
            let theme = &game_config::get().presentation.ui_theme;
            let font = game_config::get().presentation.stats_font.clone();
            let btn_h = (viewport_height * 0.052).clamp(38.0, 58.0);
            let label_opt = theme
                .minimized_phone_label
                .as_deref()
                .filter(|s| !s.is_empty());
            let label_measured = if let Some(lbl) = label_opt {
                let lt = graphics::Text::new(
                    graphics::TextFragment::new(lbl)
                        .font(font.clone())
                        .scale((btn_h * 0.34).max(12.0)),
                );
                let ld = lt.measure(ctx)?;
                Some((lt, ld))
            } else {
                None
            };
            let btn_w = match &label_measured {
                Some((_, ld)) => btn_h + ld.x + 16.0,
                None => btn_h,
            };
            let btn_x = offset_x + viewport_width * 0.014;
            let btn_y = offset_y + viewport_height - viewport_height * 0.022 - btn_h;
            let btn_rect = graphics::Rect::new(btn_x, btn_y, btn_w, btn_h);
            let btn_rad = btn_h * 0.5;

            self.phone_state_config.phone.position = None;
            self.phone_state_config.phone.small_phone_position = Some(PhoneLocation {
                x: btn_x,
                y: btn_y,
                width: btn_w,
                height: btn_h,
            });
            interaction::register("ui:phone", btn_rect);

            let hovered =
                self.phone_state_config.small_phone_hover || interaction::is_hovered("ui:phone");
            let has_unread = !self.phone_message_notifications_alerts.is_empty()
                || self
                    .player
                    .phone_state
                    .messages
                    .messages
                    .values()
                    .any(|m| !m.read);

            draw_soft_shadow(
                ctx,
                canvas,
                btn_rect,
                btn_rad,
                4.0,
                8.0,
                if hovered { 0.50 } else { 0.38 },
            )?;
            let bg = graphics::Mesh::new_rounded_rectangle(
                ctx,
                graphics::DrawMode::fill(),
                btn_rect,
                btn_rad,
                if hovered {
                    graphics::Color::new(0.18, 0.15, 0.09, 0.92)
                } else {
                    graphics::Color::new(0.05, 0.08, 0.14, 0.86)
                },
            )?;
            let rim = graphics::Mesh::new_rounded_rectangle(
                ctx,
                graphics::DrawMode::stroke(if hovered { 1.8 } else { 1.3 }),
                btn_rect,
                btn_rad,
                if hovered || has_unread {
                    graphics::Color::from(theme.accent_color)
                } else {
                    graphics::Color::from(theme.panel_border_color)
                },
            )?;
            canvas.draw(&bg, DrawParam::default());
            canvas.draw(&rim, DrawParam::default());

            // Draw primary phone app icon inside left medallion
            let icon_app = game_config::get()
                .presentation
                .phone_apps
                .first()
                .map(String::as_str)
                .unwrap_or("messages");
            let app_icon_path = game_config::asset(
                &game_config::get().presentation.assets.phone_app_icon_template,
                icon_app,
            );
            let icx = btn_x + btn_h * 0.5;
            let icy = btn_y + btn_h * 0.5;
            if let Ok(icon_img) = check_image_cache(&mut self.image_cache, ctx, &app_icon_path) {
                let icon_img = icon_img.clone();
                let target_sz = btn_h * 0.56;
                let s = target_sz / icon_img.width().max(icon_img.height()).max(1) as f32;
                let iw = icon_img.width() as f32 * s;
                let ih = icon_img.height() as f32 * s;
                canvas.draw(
                    &icon_img,
                    DrawParam::default()
                        .scale([s, s])
                        .dest([icx - iw * 0.5, icy - ih * 0.5]),
                );
            }

            if let Some((lt, ld)) = &label_measured {
                let lx = btn_x + btn_h + 1.0;
                let ly = icy - ld.y * 0.5 - 0.6;
                canvas.draw(
                    lt,
                    DrawParam::default()
                        .dest([lx + 1.0, ly + 1.3])
                        .color(graphics::Color::new(0.0, 0.0, 0.0, 0.72)),
                );
                canvas.draw(
                    lt,
                    DrawParam::default().dest([lx, ly]).color(if hovered {
                        graphics::Color::from(theme.accent_color)
                    } else {
                        graphics::Color::from(theme.text_primary)
                    }),
                );
            }

            if has_unread {
                let dot_pos = [btn_x + btn_w - 6.0, btn_y + 6.0];
                let halo = graphics::Mesh::new_circle(
                    ctx,
                    graphics::DrawMode::fill(),
                    dot_pos,
                    8.0,
                    0.35,
                    graphics::Color::new(1.0, 0.78, 0.20, 0.35),
                )?;
                let dot = graphics::Mesh::new_circle(
                    ctx,
                    graphics::DrawMode::fill(),
                    dot_pos,
                    5.0,
                    0.35,
                    graphics::Color::new(1.0, 0.78, 0.20, 1.0),
                )?;
                let drim = graphics::Mesh::new_circle(
                    ctx,
                    graphics::DrawMode::stroke(1.2),
                    dot_pos,
                    5.0,
                    0.35,
                    graphics::Color::WHITE,
                )?;
                canvas.draw(&halo, DrawParam::default());
                canvas.draw(&dot, DrawParam::default());
                canvas.draw(&drim, DrawParam::default());
            }

            // Sleek floating message toast right beside the minimized phone button
            if let Some((sender, remaining_time)) = self.phone_message_notifications_alerts.front()
            {
                let opacity = if *remaining_time > 3000 {
                    1.0
                } else {
                    (*remaining_time as f32 / 3000.0).clamp(0.0, 1.0)
                };
                let sender_display = game_config::get()
                    .characters
                    .characters
                    .iter()
                    .find(|c| c.id.eq_ignore_ascii_case(sender))
                    .map(|c| c.display_name.clone())
                    .unwrap_or_else(|| crate::locations::humanize_slug(sender));
                let toast_msg =
                    format!("{}: {}", crate::ui_text::get("new_message"), sender_display);
                let tt = graphics::Text::new(
                    graphics::TextFragment::new(toast_msg)
                        .font(font)
                        .scale((btn_h * 0.32).max(12.0)),
                );
                let td = tt.measure(ctx)?;
                let th = (btn_h * 0.78).max(td.y + 10.0);
                let tw = td.x + 24.0;
                let trect =
                    graphics::Rect::new(btn_x + btn_w + 10.0, icy - th * 0.5, tw, th);
                let tbg = graphics::Mesh::new_rounded_rectangle(
                    ctx,
                    graphics::DrawMode::fill(),
                    trect,
                    th * 0.5,
                    graphics::Color::new(0.06, 0.09, 0.16, 0.88 * opacity),
                )?;
                let trim = graphics::Mesh::new_rounded_rectangle(
                    ctx,
                    graphics::DrawMode::stroke(1.2),
                    trect,
                    th * 0.5,
                    graphics::Color::new(0.96, 0.82, 0.46, 0.65 * opacity),
                )?;
                canvas.draw(&tbg, DrawParam::default());
                canvas.draw(&trim, DrawParam::default());
                canvas.draw(
                    &tt,
                    DrawParam::default()
                        .dest([trect.x + 12.0, icy - td.y * 0.5 - 0.6])
                        .color(graphics::Color::new(1.0, 0.94, 0.74, opacity)),
                );
            }

            self.draw_top_right_ui(
                ctx,
                canvas,
                (viewport_width, viewport_height, offset_x, offset_y),
            );
            let _ =
                canvas.set_scissor_rect(graphics::Rect::new(0.0, 0.0, window_width, window_height));
            return Ok(());
        }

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
                PhoneApp::Placeholder(_) => None,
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
            [phone_scale, phone_scale],
            [phone_x, phone_offset_y],
            hovered,
            HoverGlow {
                size: 5.0,
                base: graphics::Color::new(1.0, 1.0, 1.0, 1.0),
                hover: graphics::Color::new(1.2, 1.2, 1.2, 1.0),
            },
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
                    [app_scale, app_scale],
                    [app_x, app_y],
                    app_hovered,
                    HoverGlow {
                        size: 10.0,
                        base: graphics::Color::new(1.0, 1.0, 1.0, 1.0),
                        hover: graphics::Color::new(1.2, 1.2, 1.2, 1.0),
                    },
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
                        [phone_scale, phone_scale],
                        [home_x, home_y],
                        true,
                        HoverGlow {
                            size: 3.0,
                            base: graphics::Color::new(1.0, 1.0, 1.0, 1.0),
                            hover: graphics::Color::new(1.2, 1.2, 1.2, 1.0),
                        },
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
                        [phone_scale, phone_scale],
                        [forward_x, arrows_y],
                        true,
                        HoverGlow {
                            size: 5.0,
                            base: graphics::Color::new(1.0, 1.0, 1.0, 1.0),
                            hover: graphics::Color::new(1.2, 1.2, 1.2, 1.0),
                        },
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
                        [phone_scale, phone_scale],
                        [back_x, arrows_y],
                        true,
                        HoverGlow {
                            size: 5.0,
                            base: graphics::Color::new(1.0, 1.0, 1.0, 1.0),
                            hover: graphics::Color::new(1.2, 1.2, 1.2, 1.0),
                        },
                    );
                }
            }
        }

        // // draw phone message notifications alerts if not in_phone
        // if !self.phone_state_config.in_phone{
        //     // Draw message notifications
        //     draw_phone_message_notifications(ctx, canvas, &mut self.image_cache, &self.phone_state_config.phone.small_phone_position, &self.player.phone_state.message_notifications)?;
        // }

        self.draw_top_right_ui(
            ctx,
            canvas,
            (viewport_width, viewport_height, offset_x, offset_y),
        );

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
                    PhoneScreen {
                        scale: phone_scale,
                        x: phone_x,
                        y: offset_y + 0.11 * viewport_height,
                        width,
                        height: 0.608 * viewport_height,
                    },
                )?;
            }

            if in_app == PhoneApp::Messages {
                self.draw_messages_app(
                    ctx,
                    canvas,
                    PhoneScreen {
                        scale: phone_scale,
                        x: phone_x,
                        y: offset_y + 0.104 * viewport_height,
                        width,
                        height: 0.612 * viewport_height,
                    },
                )?;
            }

            canvas.set_default_scissor_rect();

            if in_app == PhoneApp::Progress {
                self.draw_quest_app(
                    ctx,
                    canvas,
                    AppArea {
                        offset_x,
                        offset_y,
                        scale_x,
                        scale_y,
                        window_width,
                    },
                )?;
            }

            if in_app == PhoneApp::Bank {
                self.draw_bank_app(
                    ctx,
                    canvas,
                    AppArea {
                        offset_x,
                        offset_y,
                        scale_x,
                        scale_y,
                        window_width,
                    },
                )?;
            }
        }

        if self.phone_state_config.in_phone && self.saving_player_alpha > 0.0 {
            let quick_save = check_image_cache(
                &mut self.image_cache,
                ctx,
                &game_config::get().presentation.assets.phone_quick_save,
            )?
            .clone();
            canvas.draw(
                &quick_save,
                DrawParam::default()
                    .scale([scale_x, scale_y])
                    .dest([offset_x, offset_y])
                    .color([1.0, 1.0, 1.0, self.saving_player_alpha]),
            );
        }

        let _ = canvas.set_scissor_rect(graphics::Rect::new(0.0, 0.0, window_width, window_height));

        Ok(())
    }

    // The top-right icon row (bag, map, time, settings...).
    pub(crate) fn draw_top_right_ui(
        &mut self,
        ctx: &mut Context,
        canvas: &mut graphics::Canvas,
        viewport: (f32, f32, f32, f32),
    ) {
        let (viewport_width, viewport_height, offset_x, offset_y) = viewport;
        let scale_x = viewport_width / background_width();
        let scale_y = viewport_height / background_height();
        let top_right_ui = &game_config::get().presentation.top_right_ui;
        if top_right_ui.is_empty() {
            return;
        }

        let slot_w = viewport_width * 0.0265;
        let strip_pad_x = viewport_width * 0.0055;
        let strip_h = viewport_height * 0.045;
        let strip_w = top_right_ui.len() as f32 * slot_w + strip_pad_x * 2.0;
        let strip_x = offset_x + viewport_width - strip_w - viewport_width * 0.012;
        let strip_y = offset_y + viewport_height * 0.015;
        let strip_rect = graphics::Rect::new(strip_x, strip_y, strip_w, strip_h);
        let strip_radius = strip_h * 0.5;

        let _ = draw_soft_shadow(
            ctx,
            canvas,
            strip_rect,
            strip_radius,
            viewport_height * 0.005,
            viewport_height * 0.008,
            0.34,
        );
        if let Ok(bg) = graphics::Mesh::new_rounded_rectangle(
            ctx,
            graphics::DrawMode::fill(),
            strip_rect,
            strip_radius,
            graphics::Color::new(0.05, 0.08, 0.15, 0.72),
        ) {
            canvas.draw(&bg, DrawParam::default());
        }
        if let Ok(rim) = graphics::Mesh::new_rounded_rectangle(
            ctx,
            graphics::DrawMode::stroke(1.2),
            strip_rect,
            strip_radius,
            graphics::Color::new(0.96, 0.86, 0.64, 0.30),
        ) {
            canvas.draw(&rim, DrawParam::default());
        }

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
            let slot_x = strip_x + strip_pad_x + i as f32 * slot_w;
            let cx = slot_x + slot_w * 0.5;
            let cy = strip_y + strip_h * 0.5;
            let is_hovered = self.top_right_ui_hover == Some(i);

            let medallion_col = if is_hovered {
                graphics::Color::new(1.0, 0.86, 0.48, 0.26)
            } else {
                graphics::Color::new(1.0, 1.0, 1.0, 0.10)
            };
            if let Ok(halo) = graphics::Mesh::new_circle(
                ctx,
                graphics::DrawMode::fill(),
                [cx, cy],
                strip_h * 0.38,
                0.35,
                medallion_col,
            ) {
                canvas.draw(&halo, DrawParam::default());
            }

            let image = check_image_cache(&mut self.image_cache, ctx, &icon_path);
            if let Ok(image) = image {
                let target_px = strip_h * 0.54;
                let max_dim = (image.width().max(image.height())).max(1) as f32;
                let s = (target_px / max_dim).min(scale_x.max(scale_y) * 0.68);
                let iw = image.width() as f32 * s;
                let ih = image.height() as f32 * s;
                canvas.draw(
                    image,
                    DrawParam::default()
                        .scale([s, s])
                        .dest([cx - iw * 0.5, cy - ih * 0.5])
                        .color(if is_hovered {
                            [1.45, 1.38, 1.22, 1.0]
                        } else {
                            [1.25, 1.25, 1.28, 0.98]
                        }),
                );
            }

            interaction::register(
                format!("ui:{}", ui_top_right),
                graphics::Rect::new(slot_x, strip_y, slot_w, strip_h),
            );
        }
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

    // A save that could not be written is told to the player instead of being lost silently.
    pub(crate) fn report_save_result(&mut self, result: Result<(), String>) {
        if let Err(error) = result {
            log::error!("save failed: {}", error);
            self.show_message(crate::ui_text::format("save_failed", &[("error", &error)]));
        }
    }

    // The fading message box at the bottom of the screen.
    pub(crate) fn show_message(&mut self, message: String) {
        self.phone_state_config.message = Some((message, 2000.0, 1.0 / 2000.0, 2000.0));
        self.dirty = true;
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
            log::trace!("⏳ Phone message duration remaining: {} ms", *fade_duration);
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
            if let CaptureRequest::DevScreenshot { path } = request {
                match target.to_pixels(ctx) {
                    Ok(pixels) => {
                        if let Err(err) = save_full_screenshot_png(
                            pixels,
                            target.width(),
                            target.height(),
                            target.format(),
                            &path,
                        ) {
                            log::warn!("dev screenshot save failed: {}", err);
                        }
                    }
                    Err(err) => log::warn!("dev screenshot readback failed: {}", err),
                }
            } else {
                let thumbnail = match target.to_pixels(ctx) {
                    Ok(pixels) => {
                        make_thumbnail_png(pixels, target.width(), target.height(), target.format())
                    }
                    Err(err) => {
                        log::warn!("thumbnail capture failed: {}", err);
                        None
                    }
                };
                match request {
                    CaptureRequest::QuickSave { dialogue } => {
                        let result = player::save_game(
                            &self.player,
                            dialogue,
                            player::QUICKSAVE_STEM,
                            &crate::ui_text::get("menu_quick_save"),
                            thumbnail,
                        );
                        self.report_save_result(result);
                        self.saving_player_alpha = 1.0;
                        self.dirty = true;
                    }
                    CaptureRequest::AutoSave { dialogue } => {
                        let stem = self.player.save.to_string();
                        let result = player::save_game(
                            &self.player,
                            dialogue,
                            &stem,
                            &crate::ui_text::get("autosave_name"),
                            thumbnail,
                        );
                        self.report_save_result(result);
                        self.dirty = true;
                    }
                    CaptureRequest::OpenSaveMenu { dialogue } => {
                        self.captured_thumbnail = thumbnail;
                        self.dialogue_resume = dialogue;
                        self.transition_state(
                            ctx,
                            GameStateType::SaveLoadMenu { save_mode: true },
                        )?;
                    }
                    CaptureRequest::DevScreenshot { .. } => unreachable!(),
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
            let state_name = self.current_state.label();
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

            let traits = self.current_state.traits();
            if !self.movie_playing_state.playing_movie && traits.shared_background {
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

            if traits.hud {
                self.draw_ui(ctx, &mut canvas)?;
            }

            if traits.messages {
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
                    Viewport::new(viewport_width, viewport_height, offset_x, offset_y),
                )?;
            }

            if let Some(confirm) = &self.confirm {
                let window_size = ctx.gfx.window().inner_size();
                let (viewport_width, viewport_height, offset_x, offset_y) = self
                    .current_state
                    .get_scaled_dimensions(window_size.width as f32, window_size.height as f32);
                let cancel = crate::ui_text::get("save_menu_cancel");
                let mut buttons = Vec::new();
                if confirm.action.is_some() {
                    buttons.push(ConfirmButton {
                        id: "confirm:no",
                        label: &cancel,
                        danger: false,
                    });
                }
                buttons.push(ConfirmButton {
                    id: "confirm:yes",
                    label: &confirm.confirm_label,
                    danger: confirm.action.is_some(),
                });
                draw_confirm_dialog(
                    ctx,
                    &mut canvas,
                    Viewport::new(viewport_width, viewport_height, offset_x, offset_y),
                    "confirm:blocker",
                    &confirm.title,
                    &confirm.detail,
                    &buttons,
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
