//! Phone apps with their own screens: the quest tracker and the bank ledger.

use super::*;

impl MainState {
    // The display name shown on quest cards: the player's own name for "main" quests,
    // otherwise the owning character, capitalized.
    pub(crate) fn quest_owner_display_name(&self, character: &str) -> String {
        let name = if character == "main" {
            self.player
                .names
                .get(game_config::player_speaker())
                .cloned()
                .unwrap_or_else(|| crate::ui_text::get("you"))
        } else {
            character.to_string()
        };
        let mut chars = name.chars();
        match chars.next() {
            Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
            None => String::new(),
        }
    }

    // Quest app (the phone's "Progress" icon). Two-level navigation: a tabbed list of
    // active/completed quests, and a per-quest detail view with current / upcoming / finished
    // steps. All clickable regions are recorded into progress_hit_map in screen coordinates so
    // the hover and click handlers share this exact layout instead of re-deriving it.
    pub(crate) fn draw_quest_app(
        &mut self,
        ctx: &mut Context,
        canvas: &mut graphics::Canvas,
        area: AppArea,
    ) -> GameResult {
        let AppArea {
            offset_x,
            offset_y,
            scale_x,
            scale_y,
            window_width,
        } = area;
        // Layout anchors in logical (4000x2250) coordinates, matching the phone screen area.
        const CONTENT_X: f32 = 1545.0;
        const CONTENT_W: f32 = 910.0;
        const TITLE_Y: f32 = 195.0;
        const TABS_Y: f32 = 330.0;
        const TABS_H: f32 = 105.0;
        const VIEW_TOP: f32 = 490.0;
        const VIEW_BOTTOM: f32 = 1880.0;
        const LIST_TOP: f32 = 520.0;
        const TEXT_X: f32 = 1900.0;

        let ink = Color::new(0.13, 0.13, 0.16, 1.0);
        let sub_ink = Color::new(0.45, 0.45, 0.50, 1.0);
        let accent = Color::new(0.25, 0.45, 0.90, 1.0);
        let green = Color::new(0.20, 0.62, 0.34, 1.0);
        let card_border = Color::new(0.80, 0.80, 0.84, 1.0);

        let sx = |x: f32| offset_x + x * scale_x;
        let sy = |y: f32| offset_y + y * scale_y;

        self.progress_hit_map.clear();

        // ---- Gather everything we need from the player up front (owned data), so the draw
        // pass below can freely borrow self.image_cache / self.progress_hit_map mutably.
        let selected = self.progress_selected_quest.clone();
        let tab = self.progress_tab;

        let mut owners: Vec<&String> = self.player.all_quests.quests.keys().collect();
        owners.sort_by_key(|owner| (owner.as_str() != "main", owner.to_lowercase()));

        // (owner, quest_id, icon_id, owner display name, quest name, objective, done, total)
        struct QuestCard {
            owner: String,
            quest_id: i32,
            icon_id: String,
            owner_name: String,
            quest_name: String,
            objective: String,
            done: usize,
            total: usize,
        }

        let mut active_count = 0usize;
        let mut completed_count = 0usize;
        let mut cards: Vec<QuestCard> = Vec::new();
        for owner in &owners {
            // The main story is linear: only its next quest is shown, so future chapters stay
            // hidden. Side quests instead unlock via story progress (mirrors check_active_quest).
            let next_main_quest = if owner.as_str() == "main" {
                self.player.all_quests.quests[*owner]
                    .iter()
                    .filter(|q| !q.completed)
                    .map(|q| q.quest_id)
                    .min()
            } else {
                None
            };
            for quest in &self.player.all_quests.quests[*owner] {
                if quest.completed {
                    completed_count += 1;
                } else {
                    if owner.as_str() == "main" {
                        if Some(quest.quest_id) != next_main_quest {
                            continue;
                        }
                    } else if self.player.main_story_progress < quest.main_story_progress_required {
                        continue;
                    }
                    active_count += 1;
                }
                if quest.completed != (tab == QuestTab::Completed) {
                    continue;
                }
                let done = quest.quest_item.iter().filter(|i| i.completed).count();
                let objective = quest
                    .quest_item
                    .iter()
                    .filter(|i| !i.completed)
                    .min_by_key(|i| i.quest_item_id)
                    .map(|i| i.quest_item_name.clone())
                    .unwrap_or_default();
                cards.push(QuestCard {
                    owner: (*owner).clone(),
                    quest_id: quest.quest_id,
                    icon_id: if owner.as_str() == "main" {
                        game_config::player_speaker().to_string()
                    } else {
                        owner.to_lowercase()
                    },
                    owner_name: self.quest_owner_display_name(owner),
                    quest_name: quest.quest_name.clone(),
                    objective,
                    done,
                    total: quest.quest_item.len(),
                });
            }
        }

        // Detail data for the selected quest, if any.
        struct QuestDetail {
            icon_id: String,
            owner_name: String,
            quest_name: String,
            done: usize,
            total: usize,
            current: Option<(String, Vec<String>)>,
            upcoming: Vec<String>,
            finished: Vec<String>,
        }
        let detail: Option<QuestDetail> = selected.as_ref().and_then(|(owner, quest_id)| {
            let quest = self
                .player
                .all_quests
                .quests
                .get(owner)?
                .iter()
                .find(|q| q.quest_id == *quest_id)?;
            let mut items = quest.quest_item.clone();
            items.sort_by_key(|item| item.quest_item_id);
            let current_id = items
                .iter()
                .filter(|item| !item.completed)
                .map(|item| item.quest_item_id)
                .min();
            let current = current_id.and_then(|id| {
                let item = items.iter().find(|item| item.quest_item_id == id)?;
                let mut lines = Vec::new();
                lines.push(crate::ui_text::format(
                    "quest_time",
                    &[("time", &game_config::time_period_name(item.time))],
                ));
                if let Some(required) = &item.stats_required {
                    for (id, amount) in required.iter().filter(|(_, amount)| **amount > 0) {
                        let symbol = game_config::find_resource(id)
                            .map(|resource| resource.symbol.as_str())
                            .unwrap_or("");
                        lines.push(crate::ui_text::format(
                            "quest_resource_needed",
                            &[
                                ("resource", &game_config::display_name(id)),
                                ("amount", &format!("{}{}", symbol, format_number(*amount))),
                            ],
                        ));
                    }
                }
                if let Some(required) = &item.item_requirements {
                    for req in required {
                        if req.amount > 1 {
                            lines.push(crate::ui_text::format(
                                "quest_bring_many",
                                &[("item", &req.item), ("amount", &req.amount.to_string())],
                            ));
                        } else {
                            lines.push(crate::ui_text::format(
                                "quest_bring",
                                &[("item", &req.item)],
                            ));
                        }
                    }
                }
                Some((item.quest_item_name.clone(), lines))
            });
            Some(QuestDetail {
                icon_id: if owner == "main" {
                    game_config::player_speaker().to_string()
                } else {
                    owner.to_lowercase()
                },
                owner_name: self.quest_owner_display_name(owner),
                quest_name: quest.quest_name.clone(),
                done: items.iter().filter(|item| item.completed).count(),
                total: items.len(),
                current,
                upcoming: items
                    .iter()
                    .filter(|item| !item.completed && Some(item.quest_item_id) != current_id)
                    .map(|item| item.quest_item_name.clone())
                    .collect(),
                finished: items
                    .iter()
                    .filter(|item| item.completed)
                    .map(|item| item.quest_item_name.clone())
                    .collect(),
            })
        });

        // ---- Fixed header (drawn unclipped).
        let mut card_style = PanelStyle::glossy(Color::WHITE, card_border);
        card_style.border_width = 2.0;
        card_style.gloss = 0.05;
        card_style.shadow_alpha = 0.16;
        card_style.shadow_offset = 5.0 * scale_y;

        let draw_label = |canvas: &mut graphics::Canvas,
                          text: &str,
                          font: &str,
                          size: f32,
                          x: f32,
                          y: f32,
                          color: Color| {
            let text = graphics::Text::new(
                graphics::TextFragment::new(text)
                    .scale(size * scale_x)
                    .font(font),
            );
            canvas.draw(&text, DrawParam::default().color(color).dest([x, y]));
        };

        if let Some(detail) = &detail {
            // Detail header: quest name, owner, overall progress.
            draw_label(
                canvas,
                &truncate_chars(&detail.quest_name, 22),
                "HostGroteskBoldExtra",
                76.0,
                sx(CONTENT_X),
                sy(TITLE_Y),
                ink,
            );
            draw_label(
                canvas,
                &detail.owner_name,
                "HostGroteskBoldLight",
                44.0,
                sx(CONTENT_X),
                sy(TITLE_Y + 95.0),
                sub_ink,
            );

            let small_icon_path = game_config::asset(
                &game_config::get()
                    .presentation
                    .assets
                    .phone_small_icon_template,
                &detail.icon_id,
            );
            if let Ok(icon) = check_image_cache(&mut self.image_cache, ctx, &small_icon_path) {
                let icon_h = icon.height() as f32;
                let icon_scale = (130.0 * scale_y) / icon_h.max(1.0);
                let icon_w = icon.width() as f32 * icon_scale;
                canvas.draw(
                    icon,
                    DrawParam::default()
                        .dest([sx(CONTENT_X + CONTENT_W) - icon_w, sy(TITLE_Y - 10.0)])
                        .scale([icon_scale, icon_scale]),
                );
            }

            let bar_rect = graphics::Rect::new(
                sx(CONTENT_X),
                sy(TABS_Y + 40.0),
                CONTENT_W * 0.78 * scale_x,
                30.0 * scale_y,
            );
            let percentage = if detail.total > 0 {
                detail.done as f32 / detail.total as f32
            } else {
                0.0
            };
            let bar_color = if detail.done == detail.total {
                green
            } else {
                accent
            };
            draw_resource_bar(ctx, canvas, bar_rect, 15.0 * scale_y, bar_color, percentage)?;
            draw_label(
                canvas,
                &format!("{}/{}", detail.done, detail.total),
                "HostGroteskBoldRegular",
                44.0,
                sx(CONTENT_X + CONTENT_W * 0.78 + 30.0),
                sy(TABS_Y + 22.0),
                ink,
            );
        } else {
            draw_label(
                canvas,
                &crate::ui_text::get("quests_title"),
                "HostGroteskBoldExtra",
                84.0,
                sx(CONTENT_X),
                sy(TITLE_Y),
                ink,
            );

            // Segmented Active/Completed control.
            let seg_w = (CONTENT_W - 20.0) / 2.0;
            let tabs = [
                (
                    QuestTab::Active,
                    crate::ui_text::format("quest_tab_active", &[("n", &active_count.to_string())]),
                    0.0,
                ),
                (
                    QuestTab::Completed,
                    crate::ui_text::format(
                        "quest_tab_done",
                        &[("n", &completed_count.to_string())],
                    ),
                    seg_w + 20.0,
                ),
            ];
            for (seg_tab, label, dx) in tabs {
                let rect = graphics::Rect::new(
                    sx(CONTENT_X + dx),
                    sy(TABS_Y),
                    seg_w * scale_x,
                    TABS_H * scale_y,
                );
                let selected_tab = tab == seg_tab;
                let hovered = self.progress_hover == Some(QuestHit::Tab(seg_tab));
                let mut style = PanelStyle::glossy(
                    if selected_tab {
                        ink
                    } else if hovered {
                        Color::new(0.88, 0.92, 1.0, 1.0)
                    } else {
                        Color::WHITE
                    },
                    if selected_tab { ink } else { card_border },
                );
                style.border_width = 2.0;
                style.gloss = 0.08;
                style.shadow_alpha = if selected_tab { 0.22 } else { 0.10 };
                style.shadow_offset = 4.0 * scale_y;
                draw_panel(ctx, canvas, rect, 24.0 * scale_y, &style)?;
                draw_centralized_text_with_stroke(
                    ctx,
                    canvas,
                    &label,
                    StrokedText::new(
                        "HostGroteskBoldRegular",
                        46.0 * scale_x,
                        if selected_tab { Color::WHITE } else { ink },
                        if selected_tab { Color::WHITE } else { ink },
                    ),
                    [rect.x + rect.w / 2.0, rect.y + rect.h * 0.24],
                )?;
                self.progress_hit_map.push((rect, QuestHit::Tab(seg_tab)));
            }
        }

        // ---- Scrollable area.
        let view_top = sy(VIEW_TOP);
        let view_bottom = sy(VIEW_BOTTOM);
        let _ = canvas.set_scissor_rect(graphics::Rect::new(
            0.0,
            view_top,
            window_width,
            (view_bottom - view_top).max(1.0),
        ));

        // Content height (logical units) for scroll clamping.
        let content_height = if let Some(detail) = &detail {
            let mut h = 0.0;
            if let Some((_, lines)) = &detail.current {
                h += 70.0 + 150.0 + lines.len() as f32 * 52.0 + 40.0;
            }
            if !detail.upcoming.is_empty() {
                h += 70.0 + detail.upcoming.len() as f32 * 158.0 + 20.0;
            }
            if !detail.finished.is_empty() {
                h += 70.0 + detail.finished.len() as f32 * 158.0;
            }
            h
        } else {
            cards.len() as f32 * 336.0
        };
        let max_scroll = (content_height - (VIEW_BOTTOM - LIST_TOP)).max(0.0);
        self.dragging_state.y_offset = self.dragging_state.y_offset.clamp(-max_scroll, 0.0);

        let mut cursor = LIST_TOP + self.dragging_state.y_offset;

        if let Some(detail) = &detail {
            // Section: what to do right now.
            if let Some((step_name, lines)) = &detail.current {
                draw_label(
                    canvas,
                    &crate::ui_text::get("quest_current_step"),
                    "HostGroteskBoldRegular",
                    38.0,
                    sx(CONTENT_X),
                    sy(cursor),
                    sub_ink,
                );
                cursor += 70.0;
                let card_h = 150.0 + lines.len() as f32 * 52.0;
                let rect = graphics::Rect::new(
                    sx(CONTENT_X),
                    sy(cursor),
                    CONTENT_W * scale_x,
                    card_h * scale_y,
                );
                let mut style = card_style.clone();
                style.border_color = accent;
                style.border_width = 3.0;
                draw_panel(ctx, canvas, rect, 24.0 * scale_y, &style)?;
                // Accent ribbon along the left edge marks this as the actionable card.
                let ribbon = graphics::Mesh::new_rounded_rectangle(
                    ctx,
                    graphics::DrawMode::fill(),
                    graphics::Rect::new(
                        rect.x + 10.0 * scale_x,
                        rect.y + 18.0 * scale_y,
                        14.0 * scale_x,
                        rect.h - 36.0 * scale_y,
                    ),
                    7.0 * scale_x,
                    accent,
                )?;
                canvas.draw(&ribbon, DrawParam::default());
                draw_label(
                    canvas,
                    &truncate_chars(step_name, 30),
                    "HostGroteskBoldExtra",
                    52.0,
                    sx(CONTENT_X + 60.0),
                    sy(cursor + 35.0),
                    ink,
                );
                for (i, line) in lines.iter().enumerate() {
                    draw_label(
                        canvas,
                        line,
                        "HostGroteskBoldLight",
                        42.0,
                        sx(CONTENT_X + 60.0),
                        sy(cursor + 115.0 + i as f32 * 52.0),
                        sub_ink,
                    );
                }
                cursor += card_h + 40.0;
            }

            // Section: later steps, names only and dimmed.
            if !detail.upcoming.is_empty() {
                draw_label(
                    canvas,
                    &crate::ui_text::get("quest_upcoming"),
                    "HostGroteskBoldRegular",
                    38.0,
                    sx(CONTENT_X),
                    sy(cursor),
                    sub_ink,
                );
                cursor += 70.0;
                for name in &detail.upcoming {
                    let rect = graphics::Rect::new(
                        sx(CONTENT_X),
                        sy(cursor),
                        CONTENT_W * scale_x,
                        140.0 * scale_y,
                    );
                    let mut style = card_style.clone();
                    style.base_color = Color::new(0.965, 0.965, 0.975, 1.0);
                    style.shadow_alpha = 0.08;
                    draw_panel(ctx, canvas, rect, 22.0 * scale_y, &style)?;
                    draw_label(
                        canvas,
                        &truncate_chars(name, 34),
                        "HostGroteskBoldLight",
                        46.0,
                        sx(CONTENT_X + 45.0),
                        sy(cursor + 40.0),
                        Color::new(0.60, 0.60, 0.65, 1.0),
                    );
                    cursor += 158.0;
                }
                cursor += 20.0;
            }

            // Section: what has already been done.
            if !detail.finished.is_empty() {
                draw_label(
                    canvas,
                    &crate::ui_text::get("quest_completed_heading"),
                    "HostGroteskBoldRegular",
                    38.0,
                    sx(CONTENT_X),
                    sy(cursor),
                    sub_ink,
                );
                cursor += 70.0;
                for name in &detail.finished {
                    let rect = graphics::Rect::new(
                        sx(CONTENT_X),
                        sy(cursor),
                        CONTENT_W * scale_x,
                        140.0 * scale_y,
                    );
                    let mut style = card_style.clone();
                    style.border_color = Color::new(0.72, 0.86, 0.76, 1.0);
                    style.shadow_alpha = 0.08;
                    draw_panel(ctx, canvas, rect, 22.0 * scale_y, &style)?;
                    draw_check_circle(
                        ctx,
                        canvas,
                        sx(CONTENT_X + 70.0),
                        sy(cursor + 70.0),
                        34.0 * scale_y,
                        green,
                    )?;
                    draw_label(
                        canvas,
                        &truncate_chars(name, 30),
                        "HostGroteskBoldLight",
                        46.0,
                        sx(CONTENT_X + 135.0),
                        sy(cursor + 40.0),
                        sub_ink,
                    );
                    cursor += 158.0;
                }
            }
        } else if cards.is_empty() {
            let message = if tab == QuestTab::Active {
                &crate::ui_text::get("no_active_quests_now")
            } else {
                &crate::ui_text::get("no_completed_quests")
            };
            draw_label(
                canvas,
                message,
                "HostGroteskBoldLight",
                48.0,
                sx(CONTENT_X + 100.0),
                sy(LIST_TOP + 200.0),
                sub_ink,
            );
        } else {
            for card in &cards {
                const CARD_H: f32 = 310.0;
                if cursor + CARD_H < VIEW_TOP - 60.0 {
                    cursor += 336.0;
                    continue;
                }
                if cursor > VIEW_BOTTOM + 60.0 {
                    break;
                }

                let hit = QuestHit::Quest(card.owner.clone(), card.quest_id);
                let hovered = self.progress_hover == Some(hit.clone());
                let rect = graphics::Rect::new(
                    sx(CONTENT_X),
                    sy(cursor),
                    CONTENT_W * scale_x,
                    CARD_H * scale_y,
                );

                let mut style = card_style.clone();
                if hovered {
                    style.base_color = Color::new(0.90, 0.94, 1.0, 1.0);
                    style.border_color = accent;
                    style.border_width = 3.0;
                }
                draw_panel(ctx, canvas, rect, 24.0 * scale_y, &style)?;

                // Character portrait on the left.
                let small_icon_path = game_config::asset(
                    &game_config::get()
                        .presentation
                        .assets
                        .phone_small_icon_template,
                    &card.icon_id,
                );
                if let Ok(icon) = check_image_cache(&mut self.image_cache, ctx, &small_icon_path) {
                    let icon_h = icon.height() as f32;
                    let icon_scale = ((CARD_H - 40.0) * scale_y) / icon_h.max(1.0);
                    canvas.draw(
                        icon,
                        DrawParam::default()
                            .dest([sx(CONTENT_X + 25.0), sy(cursor + 20.0)])
                            .scale([icon_scale, icon_scale]),
                    );
                }

                draw_label(
                    canvas,
                    &truncate_chars(&card.quest_name, 22),
                    "HostGroteskBoldExtra",
                    54.0,
                    sx(TEXT_X),
                    sy(cursor + 28.0),
                    ink,
                );
                draw_label(
                    canvas,
                    &card.owner_name,
                    "HostGroteskBoldLight",
                    42.0,
                    sx(TEXT_X),
                    sy(cursor + 98.0),
                    sub_ink,
                );

                if tab == QuestTab::Active {
                    draw_label(
                        canvas,
                        &truncate_chars(&card.objective, 26),
                        "HostGroteskLightItalic",
                        42.0,
                        sx(TEXT_X),
                        sy(cursor + 158.0),
                        Color::new(0.30, 0.30, 0.35, 1.0),
                    );
                    let bar_rect = graphics::Rect::new(
                        sx(TEXT_X),
                        sy(cursor + 238.0),
                        410.0 * scale_x,
                        28.0 * scale_y,
                    );
                    let percentage = if card.total > 0 {
                        card.done as f32 / card.total as f32
                    } else {
                        0.0
                    };
                    draw_resource_bar(ctx, canvas, bar_rect, 14.0 * scale_y, accent, percentage)?;
                    draw_label(
                        canvas,
                        &format!("{}/{}", card.done, card.total),
                        "HostGroteskBoldRegular",
                        40.0,
                        sx(TEXT_X + 440.0),
                        sy(cursor + 226.0),
                        sub_ink,
                    );
                } else {
                    draw_check_circle(
                        ctx,
                        canvas,
                        sx(TEXT_X + 40.0),
                        sy(cursor + 205.0),
                        36.0 * scale_y,
                        green,
                    )?;
                    draw_label(
                        canvas,
                        &crate::ui_text::get("quest_completed"),
                        "HostGroteskBoldRegular",
                        42.0,
                        sx(TEXT_X + 105.0),
                        sy(cursor + 175.0),
                        green,
                    );
                }

                // Clickable region, clipped to the visible scroll window.
                let top = rect.y.max(view_top);
                let bottom = (rect.y + rect.h).min(view_bottom);
                if bottom > top {
                    self.progress_hit_map
                        .push((graphics::Rect::new(rect.x, top, rect.w, bottom - top), hit));
                }

                cursor += 336.0;
            }
        }

        canvas.set_default_scissor_rect();
        Ok(())
    }

    // Bank app: a fixed account card (balance plus capacity, since money is clamped to
    // max_money) above a scrollable ledger of recent transactions from player.bank_history.
    pub(crate) fn draw_bank_app(
        &mut self,
        ctx: &mut Context,
        canvas: &mut graphics::Canvas,
        area: AppArea,
    ) -> GameResult {
        let AppArea {
            offset_x,
            offset_y,
            scale_x,
            scale_y,
            window_width,
        } = area;
        const CONTENT_X: f32 = 1545.0;
        const CONTENT_W: f32 = 910.0;
        const TITLE_Y: f32 = 195.0;
        const CARD_Y: f32 = 330.0;
        const CARD_H: f32 = 470.0;
        const SECTION_Y: f32 = 870.0;
        const VIEW_TOP: f32 = 950.0;
        const VIEW_BOTTOM: f32 = 1880.0;
        const ROW_H: f32 = 150.0;
        const ROW_STEP: f32 = 170.0;

        let ink = Color::new(0.13, 0.13, 0.16, 1.0);
        let sub_ink = Color::new(0.45, 0.45, 0.50, 1.0);
        let gold = Color::new(0.90, 0.76, 0.42, 1.0);
        let earn_green = Color::new(0.15, 0.55, 0.30, 1.0);
        let spend_red = Color::new(0.72, 0.18, 0.18, 1.0);

        let sx = |x: f32| offset_x + x * scale_x;
        let sy = |y: f32| offset_y + y * scale_y;

        let draw_label = |canvas: &mut graphics::Canvas,
                          text: &str,
                          font: &str,
                          size: f32,
                          x: f32,
                          y: f32,
                          color: Color| {
            let text = graphics::Text::new(
                graphics::TextFragment::new(text)
                    .scale(size * scale_x)
                    .font(font),
            );
            canvas.draw(&text, DrawParam::default().color(color).dest([x, y]));
        };

        // ---- Fixed header.
        draw_label(
            canvas,
            &crate::ui_text::get("bank_app_title"),
            "HostGroteskBoldExtra",
            84.0,
            sx(CONTENT_X),
            sy(TITLE_Y),
            ink,
        );

        // Account card.
        let card_rect = graphics::Rect::new(
            sx(CONTENT_X),
            sy(CARD_Y),
            CONTENT_W * scale_x,
            CARD_H * scale_y,
        );
        let mut card_style = PanelStyle::glossy(Color::new(0.10, 0.13, 0.22, 1.0), gold);
        card_style.border_width = 3.0;
        card_style.gloss = 0.14;
        card_style.shadow_alpha = 0.30;
        card_style.shadow_offset = 8.0 * scale_y;
        draw_panel(ctx, canvas, card_rect, 34.0 * scale_y, &card_style)?;

        draw_label(
            canvas,
            &crate::ui_text::get("bank_title"),
            "HostGroteskBoldRegular",
            42.0,
            sx(CONTENT_X + 45.0),
            sy(CARD_Y + 35.0),
            gold,
        );

        let bank = game_config::bank_resource().and_then(game_config::find_resource);
        let money_icon_path = bank
            .map(|resource| resource.icon.clone())
            .unwrap_or_default();
        let symbol = bank
            .map(|resource| resource.symbol.clone())
            .unwrap_or_default();
        let balance = bank.map_or(0, |resource| self.player.resource(&resource.id));
        let (_, limit) = bank.map_or((0, i64::MAX), |resource| {
            game_config::resource_limits(&resource.id)
        });
        if let Ok(icon) = check_image_cache(&mut self.image_cache, ctx, &money_icon_path) {
            let icon_h = icon.height() as f32;
            let icon_scale = (95.0 * scale_y) / icon_h.max(1.0);
            let icon_w = icon.width() as f32 * icon_scale;
            canvas.draw(
                icon,
                DrawParam::default()
                    .dest([sx(CONTENT_X + CONTENT_W - 45.0) - icon_w, sy(CARD_Y + 30.0)])
                    .scale([icon_scale, icon_scale]),
            );
        }

        draw_label(
            canvas,
            &crate::ui_text::get("bank_balance"),
            "HostGroteskBoldLight",
            34.0,
            sx(CONTENT_X + 45.0),
            sy(CARD_Y + 135.0),
            Color::new(1.0, 1.0, 1.0, 0.55),
        );
        draw_label(
            canvas,
            &format!("{}{}", symbol, format_number(balance)),
            "HostGroteskBoldExtra",
            96.0,
            sx(CONTENT_X + 45.0),
            sy(CARD_Y + 175.0),
            Color::WHITE,
        );

        // The account has a hard capacity; show how close the balance is to it.
        let bar_rect = graphics::Rect::new(
            sx(CONTENT_X + 45.0),
            sy(CARD_Y + 320.0),
            540.0 * scale_x,
            26.0 * scale_y,
        );
        let capacity = if limit > 0 && limit != i64::MAX {
            (balance as f64 / limit as f64).clamp(0.0, 1.0) as f32
        } else {
            0.0
        };
        draw_resource_bar(ctx, canvas, bar_rect, 13.0 * scale_y, gold, capacity)?;
        let limit_text = if limit == i64::MAX {
            String::new()
        } else {
            crate::ui_text::format(
                "bank_limit",
                &[("amount", &format!("{}{}", symbol, format_number(limit)))],
            )
        };
        draw_label(
            canvas,
            &limit_text,
            "HostGroteskBoldLight",
            36.0,
            sx(CONTENT_X + 615.0),
            sy(CARD_Y + 310.0),
            Color::new(1.0, 1.0, 1.0, 0.75),
        );

        draw_label(
            canvas,
            &self
                .player
                .names
                .get(game_config::player_speaker())
                .map(String::as_str)
                .unwrap_or(&crate::ui_text::get("bank_account_holder"))
                .to_uppercase(),
            "HostGroteskBoldLight",
            40.0,
            sx(CONTENT_X + 45.0),
            sy(CARD_Y + 385.0),
            Color::new(1.0, 1.0, 1.0, 0.85),
        );

        draw_label(
            canvas,
            &crate::ui_text::get("bank_history"),
            "HostGroteskBoldRegular",
            38.0,
            sx(CONTENT_X),
            sy(SECTION_Y),
            sub_ink,
        );

        // ---- Scrollable ledger, newest first.
        let view_top = sy(VIEW_TOP);
        let view_bottom = sy(VIEW_BOTTOM);
        let _ = canvas.set_scissor_rect(graphics::Rect::new(
            0.0,
            view_top,
            window_width,
            (view_bottom - view_top).max(1.0),
        ));

        let history = &self.player.bank_history;
        let content_height = history.len() as f32 * ROW_STEP;
        let max_scroll = (content_height - (VIEW_BOTTOM - VIEW_TOP)).max(0.0);
        self.dragging_state.y_offset = self.dragging_state.y_offset.clamp(-max_scroll, 0.0);

        let mut row_style = PanelStyle::glossy(Color::WHITE, Color::new(0.80, 0.80, 0.84, 1.0));
        row_style.border_width = 2.0;
        row_style.gloss = 0.04;
        row_style.shadow_alpha = 0.10;
        row_style.shadow_offset = 4.0 * scale_y;

        if history.is_empty() {
            draw_label(
                canvas,
                &crate::ui_text::get("bank_no_history"),
                "HostGroteskBoldRegular",
                48.0,
                sx(CONTENT_X + 40.0),
                sy(VIEW_TOP + 60.0),
                sub_ink,
            );
            draw_label(
                canvas,
                &crate::ui_text::get("bank_no_history_hint"),
                "HostGroteskBoldLight",
                40.0,
                sx(CONTENT_X + 40.0),
                sy(VIEW_TOP + 130.0),
                Color::new(0.60, 0.60, 0.65, 1.0),
            );
        } else {
            let mut cursor = VIEW_TOP + 10.0 + self.dragging_state.y_offset;
            for transaction in history.iter().rev() {
                if cursor + ROW_H < VIEW_TOP - 40.0 {
                    cursor += ROW_STEP;
                    continue;
                }
                if cursor > VIEW_BOTTOM + 40.0 {
                    break;
                }

                let rect = graphics::Rect::new(
                    sx(CONTENT_X),
                    sy(cursor),
                    CONTENT_W * scale_x,
                    ROW_H * scale_y,
                );
                draw_panel(ctx, canvas, rect, 20.0 * scale_y, &row_style)?;

                draw_label(
                    canvas,
                    &truncate_chars(&transaction.label, 24),
                    "HostGroteskBoldRegular",
                    46.0,
                    sx(CONTENT_X + 40.0),
                    sy(cursor + 22.0),
                    ink,
                );
                let time_label = game_config::time_period_name(transaction.time);
                draw_label(
                    canvas,
                    &crate::ui_text::format(
                        "bank_transaction_time",
                        &[
                            ("day", &(transaction.day as u32 + 1).to_string()),
                            ("time", &time_label),
                        ],
                    ),
                    "HostGroteskBoldLight",
                    34.0,
                    sx(CONTENT_X + 40.0),
                    sy(cursor + 86.0),
                    sub_ink,
                );

                // Right-aligned signed amount, colored by direction.
                let (amount_text, amount_color) = if transaction.amount >= 0 {
                    (
                        format!("+${}", format_number(transaction.amount)),
                        earn_green,
                    )
                } else {
                    (
                        format!("-${}", format_number(-transaction.amount)),
                        spend_red,
                    )
                };
                let amount = graphics::Text::new(
                    graphics::TextFragment::new(amount_text)
                        .scale(52.0 * scale_x)
                        .font("HostGroteskBoldExtra"),
                );
                let amount_width = amount
                    .dimensions(ctx)
                    .map(|dimensions| dimensions.w)
                    .unwrap_or(0.0);
                canvas.draw(
                    &amount,
                    DrawParam::default().color(amount_color).dest([
                        sx(CONTENT_X + CONTENT_W - 40.0) - amount_width,
                        sy(cursor + 45.0),
                    ]),
                );

                cursor += ROW_STEP;
            }
        }

        canvas.set_default_scissor_rect();
        Ok(())
    }
}
