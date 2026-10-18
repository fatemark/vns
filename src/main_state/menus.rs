//! The shell's own panels: the inventory grid and the preferences/settings menu.

use super::*;

// Clickable rows in the preferences panel; rects are recomputed each draw.
// (The volume slider is a ui::Slider field, not a row.)
#[derive(Clone, PartialEq)]
pub(crate) enum SettingsMenuItem {
    Save,
    QuickSave,
    Load,
    QuickLoad,
    Menu,
    ToggleSkipStopsAtChoices,
    ToggleSkipStopsAtMovies,
    ToggleSkipStopsAtUnseen,
    CycleLanguage,
    ToggleFullscreen,
    ToggleAutoAdvance,
    Close,
}

pub(crate) const INVENTORY_ITEMS_PER_PAGE: usize = 6;

pub(crate) fn text_scale_to_norm(scale: f32) -> f32 {
    ((scale - settings::TEXT_SCALE_MIN) / (settings::TEXT_SCALE_MAX - settings::TEXT_SCALE_MIN))
        .clamp(0.0, 1.0)
}

pub(crate) fn norm_to_text_scale(norm: f32) -> f32 {
    settings::TEXT_SCALE_MIN
        + norm.clamp(0.0, 1.0) * (settings::TEXT_SCALE_MAX - settings::TEXT_SCALE_MIN)
}

pub(crate) fn display_item_name(id: &str) -> String {
    id.split(['_', '-'])
        .filter(|word| !word.is_empty())
        .map(|word| {
            let mut characters = word.chars();
            match characters.next() {
                Some(first) => first.to_uppercase().collect::<String>() + characters.as_str(),
                None => String::new(),
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

// Normalized slider value <-> auto-advance seconds / text speed (chars per second).
pub(crate) fn auto_delay_to_norm(seconds: f32) -> f32 {
    let tuning = &game_config::get().tuning;
    ((seconds - tuning.auto_delay_min) / (tuning.auto_delay_max - tuning.auto_delay_min))
        .clamp(0.0, 1.0)
}
pub(crate) fn norm_to_auto_delay(norm: f32) -> f32 {
    let tuning = &game_config::get().tuning;
    tuning.auto_delay_min + norm.clamp(0.0, 1.0) * (tuning.auto_delay_max - tuning.auto_delay_min)
}

impl MainState {
    pub(crate) fn draw_inventory_menu(
        &mut self,
        ctx: &mut Context,
        canvas: &mut graphics::Canvas,
    ) -> GameResult {
        let window_size = ctx.gfx.window().inner_size();
        let (viewport_width, viewport_height, offset_x, offset_y) = self
            .current_state
            .get_scaled_dimensions(window_size.width as f32, window_size.height as f32);

        let dim = graphics::Mesh::new_rectangle(
            ctx,
            graphics::DrawMode::fill(),
            graphics::Rect::new(offset_x, offset_y, viewport_width, viewport_height),
            Color::new(0.035, 0.018, 0.055, 0.64),
        )?;
        canvas.draw(&dim, DrawParam::default());

        let panel_w = viewport_width * 0.78;
        let panel_h = viewport_height * 0.76;
        let panel_x = offset_x + (viewport_width - panel_w) * 0.5;
        let panel_y = offset_y + (viewport_height - panel_h) * 0.5;
        let panel_rect = graphics::Rect::new(panel_x, panel_y, panel_w, panel_h);
        let mut panel_style = PanelStyle::glossy(
            Color::new(0.105, 0.065, 0.145, 0.98),
            Color::new(0.91, 0.68, 0.84, 0.96),
        );
        panel_style.gloss = 0.12;
        panel_style.shadow_alpha = 0.58;
        panel_style.shadow_offset = viewport_height * 0.012;
        draw_panel(
            ctx,
            canvas,
            panel_rect,
            viewport_height * 0.025,
            &panel_style,
        )?;
        interaction::register("inventory:panel", panel_rect);

        let pad = panel_w * 0.035;
        let title_size = viewport_height * 0.055;
        draw_text_with_stroke(
            canvas,
            &crate::ui_text::get("inventory_title"),
            StrokedText {
                font: "HostGroteskBoldExtra",
                size: title_size,
                stroke: title_size * 0.035,
                fill: Color::new(1.0, 0.91, 0.68, 1.0),
                outline: Color::new(0.12, 0.04, 0.14, 1.0),
            },
            [panel_x + pad, panel_y + pad * 0.48],
        )?;

        let inventory: Vec<_> = self
            .player
            .inventory
            .iter()
            .filter(|item| item.amount > 0)
            .cloned()
            .collect();
        let item_word = if inventory.len() == 1 {
            "item"
        } else {
            "items"
        };
        draw_text_with_stroke(
            canvas,
            &format!("{} {} carried", inventory.len(), item_word),
            StrokedText {
                font: "HostGroteskBoldRegular",
                size: viewport_height * 0.025,
                stroke: 1.0,
                fill: Color::new(0.88, 0.80, 0.91, 1.0),
                outline: Color::new(0.08, 0.03, 0.10, 1.0),
            },
            [panel_x + pad, panel_y + pad * 0.48 + title_size * 1.08],
        )?;

        let close_size = viewport_height * 0.064;
        let close_rect = graphics::Rect::new(
            panel_x + panel_w - pad - close_size,
            panel_y + pad * 0.58,
            close_size,
            close_size,
        );
        let close_hovered = interaction::is_hovered("inventory:close");
        let mut close_style = PanelStyle::glossy(
            if close_hovered {
                Color::new(0.72, 0.18, 0.29, 1.0)
            } else {
                Color::new(0.30, 0.17, 0.36, 0.98)
            },
            if close_hovered {
                Color::new(1.0, 0.70, 0.76, 1.0)
            } else {
                Color::new(0.84, 0.67, 0.88, 0.95)
            },
        );
        close_style.border_width = if close_hovered { 3.0 } else { 2.0 };
        close_style.shadow_offset = if close_hovered { 6.0 } else { 3.0 };
        draw_panel(ctx, canvas, close_rect, close_size * 0.28, &close_style)?;
        draw_centralized_text_with_stroke(
            ctx,
            canvas,
            "X",
            StrokedText::new(
                "HostGroteskBoldRegular",
                close_size * 0.48,
                Color::WHITE,
                Color::BLACK,
            ),
            [
                close_rect.x + close_rect.w * 0.5,
                close_rect.y + close_rect.h * 0.16,
            ],
        )?;
        interaction::register("inventory:close", close_rect);

        let page_count = inventory.len().max(1).div_ceil(INVENTORY_ITEMS_PER_PAGE);
        self.inventory_page = self.inventory_page.min(page_count.saturating_sub(1));

        if inventory.is_empty() {
            draw_centralized_text_with_stroke(
                ctx,
                canvas,
                &crate::ui_text::get("inventory_empty"),
                StrokedText::new(
                    "HostGroteskBoldRegular",
                    viewport_height * 0.043,
                    Color::new(0.90, 0.82, 0.93, 1.0),
                    Color::new(0.08, 0.03, 0.10, 1.0),
                ),
                [panel_x + panel_w * 0.5, panel_y + panel_h * 0.46],
            )?;
        } else {
            let columns = 3usize;
            let rows = 2usize;
            let gap_x = panel_w * 0.018;
            let gap_y = panel_h * 0.027;
            let grid_x = panel_x + pad;
            let grid_y = panel_y + panel_h * 0.225;
            let grid_w = panel_w - pad * 2.0;
            let grid_h = panel_h * 0.625;
            let card_w = (grid_w - gap_x * (columns - 1) as f32) / columns as f32;
            let card_h = (grid_h - gap_y * (rows - 1) as f32) / rows as f32;
            let start = self.inventory_page * INVENTORY_ITEMS_PER_PAGE;

            for (page_index, item) in inventory
                .iter()
                .skip(start)
                .take(INVENTORY_ITEMS_PER_PAGE)
                .enumerate()
            {
                let column = page_index % columns;
                let row = page_index / columns;
                let rect = graphics::Rect::new(
                    grid_x + column as f32 * (card_w + gap_x),
                    grid_y + row as f32 * (card_h + gap_y),
                    card_w,
                    card_h,
                );
                let owner_id = format!("inventory:item:{}", start + page_index);
                let hovered = interaction::is_hovered(&owner_id);
                let mut card_style = PanelStyle::glossy(
                    if hovered {
                        Color::new(0.32, 0.19, 0.39, 1.0)
                    } else {
                        Color::new(0.21, 0.13, 0.27, 0.98)
                    },
                    if hovered {
                        Color::new(1.0, 0.81, 0.91, 1.0)
                    } else {
                        Color::new(0.66, 0.50, 0.72, 0.92)
                    },
                );
                card_style.border_width = if hovered { 3.0 } else { 2.0 };
                card_style.gloss = if hovered { 0.18 } else { 0.10 };
                card_style.shadow_offset = if hovered { 7.0 } else { 4.0 };
                draw_panel(ctx, canvas, rect, card_h * 0.075, &card_style)?;
                interaction::register(owner_id, rect);

                let metadata = game_config::get()
                    .presentation
                    .inventory_items
                    .iter()
                    .find(|entry| entry.id.eq_ignore_ascii_case(&item.item));
                let name = metadata
                    .map(|entry| entry.name.clone())
                    .unwrap_or_else(|| display_item_name(&item.item));
                let description = metadata
                    .map(|entry| entry.description.clone())
                    .unwrap_or_else(|| crate::ui_text::get("inventory_item_default_description"));

                let inner_pad = card_h * 0.065;
                let icon_size = card_h - inner_pad * 2.0;
                let icon_rect = graphics::Rect::new(
                    rect.x + inner_pad,
                    rect.y + inner_pad,
                    icon_size,
                    icon_size,
                );
                let mut icon_style = PanelStyle::glossy(
                    Color::new(0.96, 0.82, 0.82, 1.0),
                    Color::new(1.0, 0.91, 0.82, 0.95),
                );
                icon_style.border_width = 2.0;
                icon_style.gloss = 0.08;
                icon_style.shadow_alpha = 0.24;
                icon_style.shadow_offset = 3.0;
                draw_panel(ctx, canvas, icon_rect, icon_size * 0.11, &icon_style)?;

                if let Some(icon_path) = metadata.map(|entry| entry.icon.clone()) {
                    if let Some(image) = self.image_cache.try_get_or_load(ctx, &icon_path).cloned()
                    {
                        let image_pad = icon_size * 0.035;
                        let image_area_w = icon_rect.w - image_pad * 2.0;
                        let image_area_h = icon_rect.h - image_pad * 2.0;
                        let image_scale = (image_area_w / image.width() as f32)
                            .min(image_area_h / image.height() as f32);
                        let image_w = image.width() as f32 * image_scale;
                        let image_h = image.height() as f32 * image_scale;
                        canvas.draw(
                            &image,
                            DrawParam::default()
                                .scale([image_scale, image_scale])
                                .dest([
                                    icon_rect.x + image_pad + (image_area_w - image_w) * 0.5,
                                    icon_rect.y + image_pad + (image_area_h - image_h) * 0.5,
                                ]),
                        );
                    }
                }

                let badge_size = card_h * 0.18;
                let badge_rect = graphics::Rect::new(
                    icon_rect.x + icon_rect.w - badge_size * 0.78,
                    icon_rect.y - badge_size * 0.18,
                    badge_size,
                    badge_size,
                );
                let mut badge_style = PanelStyle::glossy(
                    Color::new(0.76, 0.30, 0.50, 1.0),
                    Color::new(1.0, 0.78, 0.84, 1.0),
                );
                badge_style.border_width = 2.0;
                badge_style.shadow_offset = 3.0;
                draw_panel(ctx, canvas, badge_rect, badge_size * 0.5, &badge_style)?;
                draw_centralized_text_with_stroke(
                    ctx,
                    canvas,
                    &format!("x{}", item.amount),
                    StrokedText::new(
                        "HostGroteskBoldExtra",
                        badge_size * 0.43,
                        Color::WHITE,
                        Color::new(0.16, 0.04, 0.12, 1.0),
                    ),
                    [
                        badge_rect.x + badge_rect.w * 0.5,
                        badge_rect.y + badge_rect.h * 0.22,
                    ],
                )?;

                let text_x = icon_rect.x + icon_rect.w + inner_pad * 1.25;
                let text_w = rect.x + rect.w - inner_pad - text_x;
                draw_text_with_stroke(
                    canvas,
                    &name,
                    StrokedText {
                        font: "HostGroteskBoldExtra",
                        size: card_h * 0.14,
                        stroke: 1.0,
                        fill: if hovered {
                            Color::new(1.0, 0.91, 0.70, 1.0)
                        } else {
                            Color::WHITE
                        },
                        outline: Color::new(0.08, 0.02, 0.10, 1.0),
                    },
                    [text_x, rect.y + card_h * 0.23],
                )?;
                let mut description_text = graphics::Text::new(
                    graphics::TextFragment::new(description)
                        .scale(card_h * 0.087)
                        .font("HostGroteskBoldRegular"),
                );
                description_text
                    .set_bounds([text_w.max(1.0), card_h * 0.45])
                    .set_layout(graphics::TextLayout::top_left());
                canvas.draw(
                    &description_text,
                    DrawParam::default()
                        .dest([text_x, rect.y + card_h * 0.43])
                        .color(Color::new(0.88, 0.81, 0.91, 1.0)),
                );
            }
        }

        if page_count > 1 {
            let nav_y = panel_y + panel_h * 0.895;
            let nav_h = viewport_height * 0.055;
            let nav_w = panel_w * 0.12;
            for (id, label, x, enabled) in [
                (
                    "inventory:prev",
                    &crate::ui_text::get("page_previous"),
                    panel_x + pad,
                    self.inventory_page > 0,
                ),
                (
                    "inventory:next",
                    &crate::ui_text::get("page_next"),
                    panel_x + panel_w - pad - nav_w,
                    self.inventory_page + 1 < page_count,
                ),
            ] {
                let rect = graphics::Rect::new(x, nav_y, nav_w, nav_h);
                let hovered = enabled && interaction::is_hovered(id);
                let mut style = PanelStyle::glossy(
                    if hovered {
                        Color::new(0.49, 0.27, 0.57, 1.0)
                    } else if enabled {
                        Color::new(0.29, 0.18, 0.35, 1.0)
                    } else {
                        Color::new(0.16, 0.12, 0.18, 0.78)
                    },
                    if enabled {
                        Color::new(0.84, 0.68, 0.90, 0.95)
                    } else {
                        Color::new(0.38, 0.32, 0.40, 0.8)
                    },
                );
                style.border_width = if hovered { 3.0 } else { 2.0 };
                draw_panel(ctx, canvas, rect, nav_h * 0.28, &style)?;
                draw_centralized_text_with_stroke(
                    ctx,
                    canvas,
                    label,
                    StrokedText::new(
                        "HostGroteskBoldRegular",
                        nav_h * 0.42,
                        if enabled {
                            Color::WHITE
                        } else {
                            Color::new(0.52, 0.48, 0.54, 1.0)
                        },
                        Color::BLACK,
                    ),
                    [rect.x + rect.w * 0.5, rect.y + rect.h * 0.20],
                )?;
                if enabled {
                    interaction::register(id, rect);
                }
            }
            draw_centralized_text_with_stroke(
                ctx,
                canvas,
                &crate::ui_text::format(
                    "page_of",
                    &[
                        ("page", &(self.inventory_page + 1).to_string()),
                        ("pages", &page_count.to_string()),
                    ],
                ),
                StrokedText::new(
                    "HostGroteskBoldRegular",
                    nav_h * 0.40,
                    Color::new(0.87, 0.80, 0.90, 1.0),
                    Color::BLACK,
                ),
                [panel_x + panel_w * 0.5, nav_y + nav_h * 0.20],
            )?;
        }

        Ok(())
    }

    pub(crate) fn handle_inventory_menu_click(&mut self, x: f32, y: f32) {
        let page_count = self
            .player
            .inventory
            .iter()
            .filter(|item| item.amount > 0)
            .count()
            .max(1)
            .div_ceil(INVENTORY_ITEMS_PER_PAGE);
        match interaction::hit_test(x, y).as_deref() {
            Some("inventory:close") => {
                self.inventory_menu_open = false;
                self.time_click_cooldown = 0.5;
            }
            Some("inventory:prev") => {
                self.inventory_page = self.inventory_page.saturating_sub(1);
            }
            Some("inventory:next") => {
                self.inventory_page = (self.inventory_page + 1).min(page_count - 1);
            }
            Some(id) if id.starts_with("inventory:") => {}
            _ => {
                self.inventory_menu_open = false;
                self.time_click_cooldown = 0.5;
            }
        }
        self.dirty = true;
    }

    // Preferences and game actions panel. Rects for hit-testing are rebuilt every draw into
    // settings_menu_items.
    pub(crate) fn draw_settings_menu(
        &mut self,
        ctx: &mut Context,
        canvas: &mut graphics::Canvas,
    ) -> GameResult {
        let window_size = ctx.gfx.window().inner_size();
        let (viewport_width, viewport_height, offset_x, offset_y) = self
            .current_state
            .get_scaled_dimensions(window_size.width as f32, window_size.height as f32);

        let panel_w = viewport_width * 0.38;
        let row_h = viewport_height * 0.044;
        let pad = row_h * 0.5;
        // Preferences, audio buses and save/load/menu actions; the developer-only skip toggle
        // adds a row.
        let developer = self.player.dev_mode || self.player.dialogue_dev_mode;
        let rows = 18.4
            + if developer { 1.15 } else { 0.0 }
            + if self.languages.is_empty() { 0.0 } else { 1.15 };
        let panel_h = pad * 2.0 + row_h * (rows + 0.5);
        let panel_x = offset_x + (viewport_width - panel_w) * 0.5;
        let panel_y = offset_y + (viewport_height - panel_h) * 0.5;

        // Dim the scene behind the panel.
        let dim = graphics::Mesh::new_rectangle(
            ctx,
            graphics::DrawMode::fill(),
            graphics::Rect::new(offset_x, offset_y, viewport_width, viewport_height),
            Color::new(0.0, 0.0, 0.0, 0.45),
        )?;
        canvas.draw(&dim, DrawParam::default());

        let panel_rect = graphics::Rect::new(panel_x, panel_y, panel_w, panel_h);
        let mut panel_style = PanelStyle::glossy(
            Color::new(0.10, 0.07, 0.13, 0.94),
            Color::new(0.78, 0.66, 0.88, 0.95),
        );
        panel_style.gloss = 0.10;
        panel_style.shadow_alpha = 0.48;
        panel_style.shadow_offset = row_h * 0.12;
        draw_panel(ctx, canvas, panel_rect, row_h * 0.35, &panel_style)?;

        self.settings_menu_items.clear();
        let s = settings::settings();
        let text_size = row_h * 0.52;
        let mut y = panel_y + pad;

        // Title row + close button.
        draw_text_with_stroke(
            canvas,
            &crate::ui_text::get("settings_title"),
            StrokedText {
                font: "HostGroteskBoldRegular",
                size: text_size * 1.25,
                stroke: 1.0,
                fill: Color::new(1.0, 1.0, 1.0, 1.0),
                outline: Color::new(0.0, 0.0, 0.0, 1.0),
            },
            [panel_x + pad, y],
        )?;
        let close_size = row_h * 0.7;
        let close_rect = graphics::Rect::new(
            panel_x + panel_w - pad - close_size,
            y,
            close_size,
            close_size,
        );
        let close_hovered = interaction::is_hovered("settings:close");
        let mut close_style = PanelStyle::glossy(
            if close_hovered {
                Color::new(0.68, 0.12, 0.18, 1.0)
            } else {
                Color::new(0.25, 0.16, 0.30, 0.92)
            },
            if close_hovered {
                Color::new(1.0, 0.58, 0.62, 1.0)
            } else {
                Color::new(0.72, 0.62, 0.82, 0.9)
            },
        );
        close_style.border_width = if close_hovered { 3.0 } else { 2.0 };
        close_style.shadow_offset = if close_hovered { 5.0 } else { 3.0 };
        draw_panel(ctx, canvas, close_rect, close_size * 0.28, &close_style)?;
        draw_centralized_text_with_stroke(
            ctx,
            canvas,
            "X",
            StrokedText::new(
                "HostGroteskBoldRegular",
                text_size * 1.05,
                Color::WHITE,
                Color::BLACK,
            ),
            [
                close_rect.x + close_rect.w / 2.0,
                close_rect.y + close_size * 0.06,
            ],
        )?;
        self.settings_menu_items
            .push((close_rect, SettingsMenuItem::Close));
        interaction::register("settings:close", close_rect);
        y += row_h * 1.3;

        let track_x = panel_x + panel_w * 0.45;
        let track_w = panel_w - (track_x - panel_x) - pad;
        let slider_h = row_h * 0.55;
        for (label, owner_id, slider) in [
            (
                &crate::ui_text::get("settings_master_volume"),
                "settings:master_volume",
                &mut self.master_volume_slider,
            ),
            (
                &crate::ui_text::get("settings_music_volume"),
                "settings:volume",
                &mut self.music_volume_slider,
            ),
            (
                &crate::ui_text::get("settings_voice_volume"),
                "settings:voice_volume",
                &mut self.voice_volume_slider,
            ),
            (
                &crate::ui_text::get("settings_sfx_volume"),
                "settings:sfx_volume",
                &mut self.sfx_volume_slider,
            ),
        ] {
            draw_text_with_stroke(
                canvas,
                label,
                StrokedText {
                    font: "HostGroteskBoldRegular",
                    size: text_size,
                    stroke: 1.0,
                    fill: Color::WHITE,
                    outline: Color::BLACK,
                },
                [panel_x + pad, y],
            )?;
            let slider_rect =
                graphics::Rect::new(track_x, y + (row_h - slider_h) * 0.4, track_w, slider_h);
            slider.set_rect(slider_rect);
            slider.draw(ctx, canvas)?;
            interaction::register(owner_id, slider_rect);
            y += row_h * 1.15;
        }

        // Auto-advance delay slider row.
        draw_text_with_stroke(
            canvas,
            &crate::ui_text::format(
                "settings_auto_delay_value",
                &[(
                    "seconds",
                    &format!("{:.1}", norm_to_auto_delay(self.auto_delay_slider.value())),
                )],
            ),
            StrokedText {
                font: "HostGroteskBoldRegular",
                size: text_size,
                stroke: 1.0,
                fill: Color::new(1.0, 1.0, 1.0, 1.0),
                outline: Color::new(0.0, 0.0, 0.0, 1.0),
            },
            [panel_x + pad, y],
        )?;
        let slider_rect =
            graphics::Rect::new(track_x, y + (row_h - slider_h) * 0.4, track_w, slider_h);
        self.auto_delay_slider.set_rect(slider_rect);
        self.auto_delay_slider.draw(ctx, canvas)?;
        interaction::register("settings:auto_delay", slider_rect);
        y += row_h * 1.15;

        // Text speed slider row (0 = instant).
        let text_speed = self.text_speed_slider.value() * game_config::get().tuning.text_speed_max;
        let text_speed_label = if text_speed < 1.0 {
            crate::ui_text::get("settings_text_speed_instant")
        } else {
            crate::ui_text::format(
                "settings_text_speed_value",
                &[("speed", &format!("{:.0}", text_speed))],
            )
        };
        draw_text_with_stroke(
            canvas,
            &text_speed_label,
            StrokedText {
                font: "HostGroteskBoldRegular",
                size: text_size,
                stroke: 1.0,
                fill: Color::new(1.0, 1.0, 1.0, 1.0),
                outline: Color::new(0.0, 0.0, 0.0, 1.0),
            },
            [panel_x + pad, y],
        )?;
        let slider_rect =
            graphics::Rect::new(track_x, y + (row_h - slider_h) * 0.4, track_w, slider_h);
        self.text_speed_slider.set_rect(slider_rect);
        self.text_speed_slider.draw(ctx, canvas)?;
        interaction::register("settings:text_speed", slider_rect);
        y += row_h * 1.15;

        // Dialogue text size slider row.
        draw_text_with_stroke(
            canvas,
            &crate::ui_text::format(
                "settings_text_size_value",
                &[(
                    "percent",
                    &format!(
                        "{:.0}",
                        norm_to_text_scale(self.text_scale_slider.value()) * 100.0
                    ),
                )],
            ),
            StrokedText {
                font: "HostGroteskBoldRegular",
                size: text_size,
                stroke: 1.0,
                fill: Color::new(1.0, 1.0, 1.0, 1.0),
                outline: Color::new(0.0, 0.0, 0.0, 1.0),
            },
            [panel_x + pad, y],
        )?;
        let slider_rect =
            graphics::Rect::new(track_x, y + (row_h - slider_h) * 0.4, track_w, slider_h);
        self.text_scale_slider.set_rect(slider_rect);
        self.text_scale_slider.draw(ctx, canvas)?;
        interaction::register("settings:text_size", slider_rect);
        y += row_h * 1.15;

        // Language row (only when the game ships translations): a click picks the next one.
        if !self.languages.is_empty() {
            let row_rect = graphics::Rect::new(panel_x + pad, y, panel_w - 2.0 * pad, row_h);
            let hovered = interaction::is_hovered("settings:language");
            let name = crate::i18n::current_language()
                .map(|language| crate::i18n::language_name(&language))
                .unwrap_or_else(|| crate::ui_text::get("language_original"));
            draw_text_with_stroke(
                canvas,
                &crate::ui_text::format("settings_language", &[("name", &name)]),
                StrokedText {
                    font: "HostGroteskBoldRegular",
                    size: text_size,
                    stroke: 1.0,
                    fill: if hovered {
                        Color::new(1.0, 0.94, 0.68, 1.0)
                    } else {
                        Color::WHITE
                    },
                    outline: Color::BLACK,
                },
                [panel_x + pad, y],
            )?;
            self.settings_menu_items
                .push((row_rect, SettingsMenuItem::CycleLanguage));
            interaction::register("settings:language", row_rect);
            y += row_h * 1.15;
        }

        // Toggle rows. Skip never picks a story choice for a player, so "stops at choices" is
        // only offered to developers.
        let mut toggles = Vec::new();
        if developer {
            toggles.push((
                crate::ui_text::get("settings_skip_choices"),
                s.skip_stops_at_choices,
                SettingsMenuItem::ToggleSkipStopsAtChoices,
                "settings:skip_choices",
            ));
        }
        toggles.extend([
            (
                crate::ui_text::get("settings_skip_unseen"),
                s.skip_stops_at_unseen,
                SettingsMenuItem::ToggleSkipStopsAtUnseen,
                "settings:skip_unseen",
            ),
            (
                crate::ui_text::get("settings_skip_movies"),
                s.skip_stops_at_movies,
                SettingsMenuItem::ToggleSkipStopsAtMovies,
                "settings:skip_movies",
            ),
            (
                crate::ui_text::get("settings_auto_advance"),
                s.auto_advance,
                SettingsMenuItem::ToggleAutoAdvance,
                "settings:auto_advance",
            ),
            (
                crate::ui_text::get("settings_fullscreen"),
                s.fullscreen,
                SettingsMenuItem::ToggleFullscreen,
                "settings:fullscreen",
            ),
        ]);
        for (label, on, item, owner_id) in toggles {
            let label = &label;
            let row_rect = graphics::Rect::new(panel_x + pad, y, panel_w - 2.0 * pad, row_h);
            draw_text_with_stroke(
                canvas,
                label,
                StrokedText {
                    font: "HostGroteskBoldRegular",
                    size: text_size,
                    stroke: 1.0,
                    fill: Color::WHITE,
                    outline: Color::BLACK,
                },
                [panel_x + pad, y],
            )?;
            let box_size = row_h * 0.6;
            let base_box_rect = graphics::Rect::new(
                panel_x + panel_w - pad - box_size,
                y + row_h * 0.08,
                box_size,
                box_size,
            );
            let hovered = interaction::is_hovered(owner_id);
            let grow = if hovered { box_size * 0.08 } else { 0.0 };
            let box_rect = graphics::Rect::new(
                base_box_rect.x - grow,
                base_box_rect.y - grow,
                base_box_rect.w + grow * 2.0,
                base_box_rect.h + grow * 2.0,
            );
            let mut check_style = PanelStyle::glossy(
                if on {
                    if hovered {
                        Color::new(1.0, 0.80, 0.30, 1.0)
                    } else {
                        Color::new(0.9, 0.68, 0.24, 1.0)
                    }
                } else if hovered {
                    Color::new(0.32, 0.24, 0.38, 1.0)
                } else {
                    Color::new(0.16, 0.11, 0.20, 0.92)
                },
                if hovered {
                    Color::WHITE
                } else {
                    Color::new(0.85, 0.78, 0.92, 0.9)
                },
            );
            check_style.border_width = if hovered { 3.0 } else { 2.0 };
            check_style.shadow_alpha = if hovered { 0.42 } else { 0.22 };
            check_style.shadow_offset = if hovered { 5.0 } else { 3.0 };
            draw_panel(ctx, canvas, box_rect, box_rect.w * 0.24, &check_style)?;
            if on {
                let check = graphics::Mesh::new_line(
                    ctx,
                    &[
                        [
                            box_rect.x + box_rect.w * 0.22,
                            box_rect.y + box_rect.h * 0.53,
                        ],
                        [
                            box_rect.x + box_rect.w * 0.43,
                            box_rect.y + box_rect.h * 0.74,
                        ],
                        [
                            box_rect.x + box_rect.w * 0.80,
                            box_rect.y + box_rect.h * 0.28,
                        ],
                    ],
                    if hovered { 4.5 } else { 3.5 },
                    Color::new(0.15, 0.08, 0.18, 1.0),
                )?;
                canvas.draw(&check, DrawParam::default());
            }
            // Keep the whole row clickable, but limit hover ownership to the checkbox itself.
            self.settings_menu_items.push((row_rect, item));
            interaction::register(owner_id, base_box_rect);
            y += row_h * 1.15;
        }

        // Game actions are shared here so they are reachable from World, Tilemap, and any other
        // gameplay state that uses the top-right settings overlay.
        y += row_h * 0.1;
        let action_gap = row_h * 0.25;
        let action_h = row_h * 0.78;
        let action_w = (panel_w - pad * 2.0 - action_gap) / 2.0;
        for (left, right) in [
            (
                (
                    &crate::ui_text::get("menu_save"),
                    SettingsMenuItem::Save,
                    "settings:save",
                ),
                (
                    &crate::ui_text::get("menu_quick_save"),
                    SettingsMenuItem::QuickSave,
                    "settings:quick_save",
                ),
            ),
            (
                (
                    &crate::ui_text::get("menu_load"),
                    SettingsMenuItem::Load,
                    "settings:load",
                ),
                (
                    &crate::ui_text::get("menu_quick_load"),
                    SettingsMenuItem::QuickLoad,
                    "settings:quick_load",
                ),
            ),
        ] {
            for (column, (label, item, owner_id)) in [left, right].into_iter().enumerate() {
                let hovered = interaction::is_hovered(owner_id);
                let rect = graphics::Rect::new(
                    panel_x + pad + column as f32 * (action_w + action_gap),
                    y,
                    action_w,
                    action_h,
                );
                let mut button_style = PanelStyle::glossy(
                    if hovered {
                        Color::new(0.46, 0.28, 0.55, 1.0)
                    } else {
                        Color::new(0.27, 0.17, 0.32, 0.96)
                    },
                    if hovered {
                        Color::new(0.98, 0.82, 1.0, 1.0)
                    } else {
                        Color::new(0.68, 0.53, 0.78, 0.9)
                    },
                );
                button_style.border_width = if hovered { 3.0 } else { 2.0 };
                button_style.gloss = if hovered { 0.24 } else { 0.13 };
                button_style.shadow_alpha = if hovered { 0.48 } else { 0.28 };
                button_style.shadow_offset = if hovered { 6.0 } else { 4.0 };
                draw_panel(ctx, canvas, rect, action_h * 0.25, &button_style)?;
                draw_centralized_text_with_stroke(
                    ctx,
                    canvas,
                    label,
                    StrokedText::new(
                        "HostGroteskBoldRegular",
                        text_size * 0.88,
                        if hovered {
                            Color::new(1.0, 0.94, 0.68, 1.0)
                        } else {
                            Color::WHITE
                        },
                        Color::BLACK,
                    ),
                    [rect.x + rect.w / 2.0, rect.y + action_h * 0.13],
                )?;
                self.settings_menu_items.push((rect, item));
                interaction::register(owner_id, rect);
            }
            y += action_h + row_h * 0.18;
        }

        let menu_rect = graphics::Rect::new(panel_x + pad, y, panel_w - pad * 2.0, action_h);
        let menu_hovered = interaction::is_hovered("settings:menu");
        let mut menu_style = PanelStyle::glossy(
            if menu_hovered {
                Color::new(0.64, 0.18, 0.24, 1.0)
            } else {
                Color::new(0.38, 0.14, 0.18, 0.96)
            },
            if menu_hovered {
                Color::new(1.0, 0.68, 0.72, 1.0)
            } else {
                Color::new(0.78, 0.42, 0.48, 0.95)
            },
        );
        menu_style.border_width = if menu_hovered { 3.0 } else { 2.0 };
        menu_style.gloss = if menu_hovered { 0.22 } else { 0.12 };
        menu_style.shadow_alpha = if menu_hovered { 0.5 } else { 0.3 };
        menu_style.shadow_offset = if menu_hovered { 6.0 } else { 4.0 };
        draw_panel(ctx, canvas, menu_rect, action_h * 0.25, &menu_style)?;
        draw_centralized_text_with_stroke(
            ctx,
            canvas,
            &crate::ui_text::get("menu_main_menu"),
            StrokedText::new(
                "HostGroteskBoldRegular",
                text_size * 0.88,
                if menu_hovered {
                    Color::new(1.0, 0.92, 0.65, 1.0)
                } else {
                    Color::WHITE
                },
                Color::BLACK,
            ),
            [
                menu_rect.x + menu_rect.w / 2.0,
                menu_rect.y + action_h * 0.13,
            ],
        )?;
        self.settings_menu_items
            .push((menu_rect, SettingsMenuItem::Menu));
        interaction::register("settings:menu", menu_rect);

        Ok(())
    }

    pub(crate) fn handle_settings_menu_click(
        &mut self,
        ctx: &mut Context,
        x: f32,
        y: f32,
    ) -> GameResult {
        // Slider first: a hit snaps the value to the click point and starts a drag
        // (mouse_motion/mouse_up continue it; the value persists on release).
        if self.master_volume_slider.mouse_down(x, y)
            || self.music_volume_slider.mouse_down(x, y)
            || self.voice_volume_slider.mouse_down(x, y)
            || self.sfx_volume_slider.mouse_down(x, y)
        {
            self.apply_audio_slider_values();
            return Ok(());
        }
        if self.auto_delay_slider.mouse_down(x, y)
            || self.text_speed_slider.mouse_down(x, y)
            || self.text_scale_slider.mouse_down(x, y)
        {
            self.dirty = true;
            return Ok(());
        }

        let mut clicked: Option<(graphics::Rect, SettingsMenuItem)> = None;
        for (rect, item) in &self.settings_menu_items {
            if rect.contains([x, y]) {
                clicked = Some((*rect, item.clone()));
                break;
            }
        }
        match clicked {
            Some((_, SettingsMenuItem::Save)) => {
                self.settings_menu_open = false;
                let dialogue = self.save_snapshot();
                self.pending_capture = Some(CaptureRequest::OpenSaveMenu { dialogue });
            }
            Some((_, SettingsMenuItem::QuickSave)) => {
                self.settings_menu_open = false;
                let dialogue = self.save_snapshot();
                self.pending_capture = Some(CaptureRequest::QuickSave { dialogue });
            }
            Some((_, SettingsMenuItem::Load)) => {
                self.settings_menu_open = false;
                if let Some(snapshot) = self.save_snapshot() {
                    self.dialogue_resume = Some(snapshot);
                }
                self.transition_state(ctx, GameStateType::SaveLoadMenu { save_mode: false })?;
            }
            Some((_, SettingsMenuItem::QuickLoad)) => {
                self.settings_menu_open = false;
                self.ask_quick_load(ctx)?;
            }
            Some((_, SettingsMenuItem::Menu)) => {
                self.settings_menu_open = false;
                self.ask_return_to_title();
            }
            Some((_, SettingsMenuItem::ToggleSkipStopsAtChoices)) => {
                settings::update_settings(|s| s.skip_stops_at_choices = !s.skip_stops_at_choices);
            }
            Some((_, SettingsMenuItem::ToggleSkipStopsAtMovies)) => {
                settings::update_settings(|s| s.skip_stops_at_movies = !s.skip_stops_at_movies);
            }
            Some((_, SettingsMenuItem::ToggleSkipStopsAtUnseen)) => {
                settings::update_settings(|s| s.skip_stops_at_unseen = !s.skip_stops_at_unseen);
            }
            Some((_, SettingsMenuItem::CycleLanguage)) => {
                // Original, then each shipped language in turn. UI text switches now; scripts
                // switch from the next scene on.
                let current = crate::i18n::current_language();
                let next = match current
                    .as_ref()
                    .and_then(|language| self.languages.iter().position(|known| known == language))
                {
                    None => self.languages.first().cloned(),
                    Some(index) => self.languages.get(index + 1).cloned(),
                };
                settings::update_settings(|s| s.language = next);
                crate::ui_text::reload();
            }
            Some((_, SettingsMenuItem::ToggleAutoAdvance)) => {
                settings::update_settings(|s| s.auto_advance = !s.auto_advance);
            }
            Some((_, SettingsMenuItem::ToggleFullscreen)) => {
                let fullscreen = !settings::settings().fullscreen;
                settings::update_settings(|s| s.fullscreen = fullscreen);
                let mode = if fullscreen {
                    ggez::conf::FullscreenType::Desktop
                } else {
                    ggez::conf::FullscreenType::Windowed
                };
                let _ = ctx.gfx.set_fullscreen(mode);
            }
            Some((_, SettingsMenuItem::Close)) => {
                self.settings_menu_open = false;
                // Without a cooldown, a click that lands on the settings icon closes the panel
                // here and instantly reopens it via the polled click check in mouse_motion.
                self.time_click_cooldown = 0.5;
            }
            None => {
                // Click outside the panel closes it.
                self.settings_menu_open = false;
                self.time_click_cooldown = 0.5;
            }
        }
        self.dirty = true;
        Ok(())
    }

    pub(crate) fn apply_audio_slider_values(&mut self) {
        let mut values = settings::settings();
        values.master_volume = self.master_volume_slider.value();
        values.music_volume = self.music_volume_slider.value();
        values.voice_volume = self.voice_volume_slider.value();
        values.sfx_volume = self.sfx_volume_slider.value();
        self.audio_manager.set_volumes(&values);
    }
}
