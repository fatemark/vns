//! Everything that puts the dialogue screen on the canvas: the dialogue box and its tagged
//! text layout, the cast sprites, the bottom button row and the randomized-outcome reveal.

use super::*;

pub(crate) fn draw_random_outcome_reveal(
    ctx: &mut Context,
    canvas: &mut graphics::Canvas,
    image_cache: &mut ImageCache,
    reveal: &OutcomeReveal,
    viewport: Viewport,
) -> GameResult {
    let Viewport {
        width: viewport_width,
        height: viewport_height,
        offset_x,
        offset_y,
    } = viewport;
    let panel = graphics::Rect::new(
        offset_x + viewport_width * 0.29,
        offset_y + viewport_height * 0.17,
        viewport_width * 0.42,
        viewport_height * 0.66,
    );
    let panel_mesh = graphics::Mesh::new_rounded_rectangle(
        ctx,
        graphics::DrawMode::fill(),
        panel,
        viewport_height * 0.025,
        graphics::Color::new(0.035, 0.045, 0.075, 0.98),
    )?;
    canvas.draw(&panel_mesh, DrawParam::default());

    let border_color = reveal
        .current_random_entry()
        .filter(|_| reveal.phase == OutcomeRevealPhase::Revealed)
        .map_or(graphics::Color::new(0.85, 0.76, 0.48, 0.72), |entry| {
            configured_color(entry.rarity_color, 0.95)
        });
    let border = graphics::Mesh::new_rounded_rectangle(
        ctx,
        graphics::DrawMode::stroke((viewport_height * 0.0025).max(2.0)),
        panel,
        viewport_height * 0.025,
        border_color,
    )?;
    canvas.draw(&border, DrawParam::default());

    let title = graphics::Text::new(
        graphics::TextFragment::new(crate::ui_text::get("reward_random_title"))
            .font("HostGroteskBoldExtra")
            .scale((viewport_height * 0.047).max(25.0)),
    );
    let title_width = title.dimensions(ctx).map_or(0.0, |dimensions| dimensions.w);
    canvas.draw(
        &title,
        DrawParam::default()
            .dest([
                panel.x + (panel.w - title_width) * 0.5,
                panel.y + panel.h * 0.065,
            ])
            .color(graphics::Color::new(1.0, 0.91, 0.68, 1.0)),
    );

    let counter = graphics::Text::new(
        graphics::TextFragment::new(format!(
            "{} of {}",
            reveal.random_index + 1,
            reveal.random_entries.len()
        ))
        .font("HostGroteskBoldRegular")
        .scale((viewport_height * 0.019).max(12.0)),
    );
    let counter_width = counter
        .dimensions(ctx)
        .map_or(0.0, |dimensions| dimensions.w);
    canvas.draw(
        &counter,
        DrawParam::default()
            .dest([
                panel.x + (panel.w - counter_width) * 0.5,
                panel.y + panel.h * 0.16,
            ])
            .color(graphics::Color::new(0.78, 0.8, 0.9, 0.82)),
    );

    let center = [panel.x + panel.w * 0.5, panel.y + panel.h * 0.49];
    let reward_size = panel.h * 0.22;
    let hint_text = match reveal.phase {
        OutcomeRevealPhase::ReadyToOpen => {
            let glow = graphics::Mesh::new_circle(
                ctx,
                graphics::DrawMode::fill(),
                center,
                reward_size * 0.92,
                2.0,
                graphics::Color::new(1.0, 0.73, 0.24, 0.08),
            )?;
            canvas.draw(&glow, DrawParam::default());

            let chest = graphics::Rect::new(
                center[0] - reward_size * 0.62,
                center[1] - reward_size * 0.28,
                reward_size * 1.24,
                reward_size * 0.72,
            );
            let chest_mesh = graphics::Mesh::new_rounded_rectangle(
                ctx,
                graphics::DrawMode::fill(),
                chest,
                reward_size * 0.09,
                graphics::Color::new(0.43, 0.19, 0.08, 1.0),
            )?;
            canvas.draw(&chest_mesh, DrawParam::default());
            let lid = graphics::Mesh::new_rounded_rectangle(
                ctx,
                graphics::DrawMode::fill(),
                graphics::Rect::new(
                    chest.x - reward_size * 0.04,
                    chest.y - reward_size * 0.22,
                    chest.w + reward_size * 0.08,
                    reward_size * 0.31,
                ),
                reward_size * 0.09,
                graphics::Color::new(0.66, 0.33, 0.11, 1.0),
            )?;
            canvas.draw(&lid, DrawParam::default());
            let ribbon = graphics::Mesh::new_rectangle(
                ctx,
                graphics::DrawMode::fill(),
                graphics::Rect::new(
                    center[0] - reward_size * 0.09,
                    chest.y - reward_size * 0.22,
                    reward_size * 0.18,
                    chest.h + reward_size * 0.31,
                ),
                graphics::Color::new(0.96, 0.72, 0.22, 1.0),
            )?;
            canvas.draw(&ribbon, DrawParam::default());
            let lock = graphics::Mesh::new_rounded_rectangle(
                ctx,
                graphics::DrawMode::fill(),
                graphics::Rect::new(
                    center[0] - reward_size * 0.14,
                    center[1] - reward_size * 0.02,
                    reward_size * 0.28,
                    reward_size * 0.25,
                ),
                reward_size * 0.04,
                graphics::Color::new(1.0, 0.8, 0.3, 1.0),
            )?;
            canvas.draw(&lock, DrawParam::default());
            &crate::ui_text::get("reward_open_hint")
        }
        OutcomeRevealPhase::Spinning => {
            let tiers = &crate::game_config::get().presentation.rarity_tiers;
            let radius = reward_size * 0.83;
            for ring in 0..3 {
                let mesh = graphics::Mesh::new_circle(
                    ctx,
                    graphics::DrawMode::stroke((viewport_height * 0.002).max(1.5)),
                    center,
                    radius * (1.0 - ring as f32 * 0.18),
                    2.0,
                    graphics::Color::new(0.6, 0.68, 0.95, 0.28 - ring as f32 * 0.05),
                )?;
                canvas.draw(&mesh, DrawParam::default());
            }
            let dot_count = tiers.len().max(8);
            for index in 0..dot_count {
                let angle =
                    reveal.elapsed * 9.0 + index as f32 / dot_count as f32 * std::f32::consts::TAU;
                let color = tiers[index % tiers.len()].color;
                let dot_center = [
                    center[0] + angle.cos() * radius,
                    center[1] + angle.sin() * radius,
                ];
                let dot = graphics::Mesh::new_circle(
                    ctx,
                    graphics::DrawMode::fill(),
                    dot_center,
                    reward_size * 0.055,
                    1.0,
                    configured_color(color, 0.95),
                )?;
                canvas.draw(&dot, DrawParam::default());
            }
            let core = graphics::Mesh::new_rounded_rectangle(
                ctx,
                graphics::DrawMode::fill(),
                graphics::Rect::new(
                    -reward_size * 0.27,
                    -reward_size * 0.27,
                    reward_size * 0.54,
                    reward_size * 0.54,
                ),
                reward_size * 0.1,
                graphics::Color::new(0.92, 0.76, 0.3, 0.94),
            )?;
            canvas.draw(
                &core,
                DrawParam::default()
                    .dest(center)
                    .rotation(reveal.elapsed * -6.5),
            );
            &crate::ui_text::get("reward_spinning_hint")
        }
        OutcomeRevealPhase::Revealed => {
            let entry = reveal
                .current_random_entry()
                .expect("revealed random reward is missing");
            let card = graphics::Rect::new(
                panel.x + panel.w * 0.12,
                panel.y + panel.h * 0.29,
                panel.w * 0.76,
                panel.h * 0.43,
            );
            let card_mesh = graphics::Mesh::new_rounded_rectangle(
                ctx,
                graphics::DrawMode::fill(),
                card,
                card.h * 0.08,
                graphics::Color::new(0.075, 0.09, 0.14, 0.98),
            )?;
            canvas.draw(&card_mesh, DrawParam::default());
            let card_border = graphics::Mesh::new_rounded_rectangle(
                ctx,
                graphics::DrawMode::stroke((viewport_height * 0.003).max(2.0)),
                card,
                card.h * 0.08,
                configured_color(entry.rarity_color, 1.0),
            )?;
            canvas.draw(&card_border, DrawParam::default());

            let icon_size = card.h * 0.35;
            if let Ok(image) = check_image_cache(image_cache, ctx, &entry.icon) {
                let scale = icon_size / image.width().max(image.height()) as f32;
                canvas.draw(
                    image,
                    DrawParam::default()
                        .dest([card.x + card.w * 0.5, card.y + card.h * 0.24])
                        .offset([0.5, 0.5])
                        .scale([scale, scale]),
                );
            }

            let label = graphics::Text::new(
                graphics::TextFragment::new(entry.label.as_str())
                    .font("HostGroteskBold")
                    .scale((card.h * 0.105).max(14.0)),
            );
            let label_width = label.dimensions(ctx).map_or(0.0, |dimensions| dimensions.w);
            canvas.draw(
                &label,
                DrawParam::default()
                    .dest([
                        card.x + (card.w - label_width) * 0.5,
                        card.y + card.h * 0.48,
                    ])
                    .color(graphics::Color::WHITE),
            );

            let amount_label = if entry.amount > 0 {
                format!("+{}", entry.amount)
            } else {
                entry.amount.to_string()
            };
            let amount = graphics::Text::new(
                graphics::TextFragment::new(amount_label)
                    .font("HostGroteskBoldExtra")
                    .scale((card.h * 0.18).max(22.0)),
            );
            let amount_width = amount
                .dimensions(ctx)
                .map_or(0.0, |dimensions| dimensions.w);
            canvas.draw(
                &amount,
                DrawParam::default()
                    .dest([
                        card.x + (card.w - amount_width) * 0.5,
                        card.y + card.h * 0.61,
                    ])
                    .color(if entry.amount >= 0 {
                        graphics::Color::new(0.43, 1.0, 0.64, 1.0)
                    } else {
                        graphics::Color::new(1.0, 0.4, 0.48, 1.0)
                    }),
            );

            let rarity = graphics::Text::new(
                graphics::TextFragment::new(entry.rarity.to_ascii_uppercase())
                    .font("HostGroteskBoldRegular")
                    .scale((card.h * 0.075).max(11.0)),
            );
            let rarity_width = rarity
                .dimensions(ctx)
                .map_or(0.0, |dimensions| dimensions.w);
            canvas.draw(
                &rarity,
                DrawParam::default()
                    .dest([
                        card.x + (card.w - rarity_width) * 0.5,
                        card.y + card.h * 0.84,
                    ])
                    .color(configured_color(entry.rarity_color, 1.0)),
            );
            &crate::ui_text::get("reward_collect_hint")
        }
        OutcomeRevealPhase::Summary => unreachable!(),
    };

    let hint = graphics::Text::new(
        graphics::TextFragment::new(hint_text)
            .font("HostGroteskBoldRegular")
            .scale((viewport_height * 0.021).max(13.0)),
    );
    let hint_width = hint.dimensions(ctx).map_or(0.0, |dimensions| dimensions.w);
    canvas.draw(
        &hint,
        DrawParam::default()
            .dest([
                panel.x + (panel.w - hint_width) * 0.5,
                panel.y + panel.h * 0.9,
            ])
            .color(graphics::Color::new(1.0, 1.0, 1.0, 0.72)),
    );
    Ok(())
}

pub(crate) fn draw_outcome_reveal(
    ctx: &mut Context,
    canvas: &mut graphics::Canvas,
    image_cache: &mut ImageCache,
    reveal: &OutcomeReveal,
    viewport: Viewport,
) -> GameResult {
    let Viewport {
        width: viewport_width,
        height: viewport_height,
        offset_x,
        offset_y,
    } = viewport;
    let scrim = graphics::Mesh::new_rectangle(
        ctx,
        graphics::DrawMode::fill(),
        graphics::Rect::new(offset_x, offset_y, viewport_width, viewport_height),
        graphics::Color::new(0.015, 0.02, 0.035, 0.72),
    )?;
    canvas.draw(&scrim, DrawParam::default());

    if reveal.phase != OutcomeRevealPhase::Summary {
        return draw_random_outcome_reveal(ctx, canvas, image_cache, reveal, viewport);
    }

    let columns = if reveal.summary_entries.len() > 5 {
        2
    } else {
        1
    };
    let rows = reveal.summary_entries.len().div_ceil(columns);
    let panel_width = viewport_width * if columns == 2 { 0.74 } else { 0.48 };
    let row_height = (viewport_height * 0.105)
        .min(viewport_height * 0.64 / rows.max(1) as f32)
        .max(54.0);
    let panel_height =
        (viewport_height * 0.17 + row_height * rows as f32).min(viewport_height * 0.86);
    let panel = graphics::Rect::new(
        offset_x + (viewport_width - panel_width) * 0.5,
        offset_y + (viewport_height - panel_height) * 0.5,
        panel_width,
        panel_height,
    );
    let panel_mesh = graphics::Mesh::new_rounded_rectangle(
        ctx,
        graphics::DrawMode::fill(),
        panel,
        viewport_height * 0.025,
        graphics::Color::new(0.035, 0.045, 0.075, 0.96),
    )?;
    canvas.draw(&panel_mesh, DrawParam::default());
    let panel_stroke = graphics::Mesh::new_rounded_rectangle(
        ctx,
        graphics::DrawMode::stroke((viewport_height * 0.002).max(2.0)),
        panel,
        viewport_height * 0.025,
        graphics::Color::new(0.85, 0.76, 0.48, 0.72),
    )?;
    canvas.draw(&panel_stroke, DrawParam::default());

    let title_size = (viewport_height * 0.046).max(24.0);
    let title = graphics::Text::new(
        graphics::TextFragment::new(crate::ui_text::get("reward_summary_title"))
            .font("HostGroteskBoldExtra")
            .scale(title_size),
    );
    let title_width = title.dimensions(ctx).map_or(0.0, |dimensions| dimensions.w);
    canvas.draw(
        &title,
        DrawParam::default()
            .dest([
                panel.x + (panel.w - title_width) * 0.5,
                panel.y + panel.h * 0.055,
            ])
            .color(graphics::Color::new(1.0, 0.91, 0.68, 1.0)),
    );

    let gap = panel.w * 0.018;
    let content_x = panel.x + panel.w * 0.045;
    let content_width = panel.w * 0.91;
    let card_width = (content_width - gap * (columns - 1) as f32) / columns as f32;
    let content_y = panel.y + panel.h * 0.19;
    for (index, entry) in reveal.summary_entries.iter().enumerate() {
        let local_time = reveal.elapsed - index as f32 * 0.11;
        let progress = (local_time / 0.38).clamp(0.0, 1.0);
        if progress <= 0.0 {
            continue;
        }
        let eased = 1.0 - (1.0 - progress).powi(3);
        let column = index % columns;
        let row = index / columns;
        let card = graphics::Rect::new(
            content_x + column as f32 * (card_width + gap),
            content_y + row as f32 * row_height + (1.0 - eased) * row_height * 0.35,
            card_width,
            row_height * 0.82,
        );
        let card_mesh = graphics::Mesh::new_rounded_rectangle(
            ctx,
            graphics::DrawMode::fill(),
            card,
            card.h * 0.18,
            graphics::Color::new(0.08, 0.095, 0.14, 0.94 * eased),
        )?;
        canvas.draw(&card_mesh, DrawParam::default());
        let rarity_stroke = graphics::Mesh::new_rounded_rectangle(
            ctx,
            graphics::DrawMode::stroke((viewport_height * 0.0015).max(1.5)),
            card,
            card.h * 0.18,
            configured_color(entry.rarity_color, eased),
        )?;
        canvas.draw(&rarity_stroke, DrawParam::default());

        let accent = graphics::Mesh::new_rounded_rectangle(
            ctx,
            graphics::DrawMode::fill(),
            graphics::Rect::new(card.x, card.y, card.w * 0.012, card.h),
            card.h * 0.08,
            configured_color(entry.accent, eased),
        )?;
        canvas.draw(&accent, DrawParam::default());

        let icon_size = card.h * 0.62;
        if let Ok(image) = check_image_cache(image_cache, ctx, &entry.icon) {
            let scale = icon_size / image.width().max(image.height()) as f32;
            canvas.draw(
                image,
                DrawParam::default()
                    .dest([
                        card.x + card.w * 0.045 + icon_size * 0.5,
                        card.y + card.h * 0.5,
                    ])
                    .offset([0.5, 0.5])
                    .rotation(entry.spin * (1.0 - eased))
                    .scale([scale * (0.72 + eased * 0.28), scale * (0.72 + eased * 0.28)])
                    .color(graphics::Color::new(1.0, 1.0, 1.0, eased)),
            );
        }

        let label_size = (card.h * 0.25).max(13.0);
        let label = graphics::Text::new(
            graphics::TextFragment::new(entry.label.as_str())
                .font("HostGroteskBold")
                .scale(label_size),
        );
        canvas.draw(
            &label,
            DrawParam::default()
                .dest([card.x + card.w * 0.19, card.y + card.h * 0.2])
                .color(graphics::Color::new(1.0, 1.0, 1.0, eased)),
        );

        let rarity_text = graphics::Text::new(
            graphics::TextFragment::new(entry.rarity.to_ascii_uppercase())
                .font("HostGroteskBoldRegular")
                .scale((card.h * 0.16).max(10.0)),
        );
        canvas.draw(
            &rarity_text,
            DrawParam::default()
                .dest([card.x + card.w * 0.19, card.y + card.h * 0.57])
                .color(configured_color(entry.rarity_color, eased)),
        );

        let amount_label = if entry.amount > 0 {
            format!("+{}", entry.amount)
        } else {
            entry.amount.to_string()
        };
        let amount = graphics::Text::new(
            graphics::TextFragment::new(amount_label)
                .font("HostGroteskBoldExtra")
                .scale((card.h * 0.36).max(18.0)),
        );
        let amount_width = amount
            .dimensions(ctx)
            .map_or(0.0, |dimensions| dimensions.w);
        let amount_color = if entry.amount >= 0 {
            graphics::Color::new(0.43, 1.0, 0.64, eased)
        } else {
            graphics::Color::new(1.0, 0.4, 0.48, eased)
        };
        canvas.draw(
            &amount,
            DrawParam::default()
                .dest([
                    card.x + card.w - amount_width - card.w * 0.045,
                    card.y + card.h * 0.3,
                ])
                .color(amount_color),
        );
    }

    let hint = graphics::Text::new(
        graphics::TextFragment::new(crate::ui_text::get("reward_continue_hint"))
            .font("HostGroteskBoldRegular")
            .scale((viewport_height * 0.018).max(12.0)),
    );
    let hint_width = hint.dimensions(ctx).map_or(0.0, |dimensions| dimensions.w);
    canvas.draw(
        &hint,
        DrawParam::default()
            .dest([
                panel.x + (panel.w - hint_width) * 0.5,
                panel.y + panel.h * 0.93,
            ])
            .color(graphics::Color::new(1.0, 1.0, 1.0, 0.52)),
    );
    Ok(())
}

// One word (or partial word at a {tag} boundary) placed by layout_tagged_text.
pub(crate) struct TaggedPiece {
    x: f32,
    line: usize,
    text: String,
    color: Option<(u8, u8, u8)>,
    effect: TextEffect,
    // Global character index (across all segments, spaces included) of the first char, used to
    // clip against the typewriter reveal — the same coordinates script_text::visible_chars uses.
    start_char: usize,
}

pub(crate) struct TaggedLayout {
    pieces: Vec<TaggedPiece>,
    line_height: f32,
    width: f32,
    height: f32,
    font: String,
    font_size: f32,
}

pub(crate) fn measure_text_width(ctx: &Context, text: &str, font: &str, size: f32) -> f32 {
    if text.is_empty() {
        return 0.0;
    }
    graphics::Text::new(graphics::TextFragment::new(text).scale(size).font(font))
        .dimensions(ctx)
        .map(|d| d.w)
        .unwrap_or(0.0)
}

// Word-wrap styled segments into positioned pieces. Only used for text with {tags} or while
// the typewriter reveal is on — plain text at instant speed keeps ggez's own wrapping.
pub(crate) fn layout_tagged_text(
    ctx: &Context,
    segments: &[TextSegment],
    font: &str,
    font_size: f32,
    max_width: f32,
) -> TaggedLayout {
    enum Atom {
        Word {
            text: String,
            color: Option<(u8, u8, u8)>,
            effect: TextEffect,
            start_char: usize,
        },
        Space,
    }

    let mut atoms = Vec::new();
    let mut global_char = 0usize;
    for segment in segments {
        let mut word = String::new();
        let mut word_start = 0usize;
        for c in segment.text.chars() {
            if c == ' ' {
                if !word.is_empty() {
                    atoms.push(Atom::Word {
                        text: std::mem::take(&mut word),
                        color: segment.color,
                        effect: segment.effect,
                        start_char: word_start,
                    });
                }
                atoms.push(Atom::Space);
                global_char += 1;
            } else {
                if word.is_empty() {
                    word_start = global_char;
                }
                word.push(c);
                global_char += 1;
            }
        }
        if !word.is_empty() {
            atoms.push(Atom::Word {
                text: word,
                color: segment.color,
                effect: segment.effect,
                start_char: word_start,
            });
        }
    }

    let line_height = graphics::Text::new(
        graphics::TextFragment::new("Ay")
            .scale(font_size)
            .font(font),
    )
    .dimensions(ctx)
    .map(|d| d.h)
    .unwrap_or(font_size * 1.2);
    let space_width = (measure_text_width(ctx, "a a", font, font_size)
        - 2.0 * measure_text_width(ctx, "a", font, font_size))
    .max(font_size * 0.15);

    let mut pieces = Vec::new();
    let mut cursor_x = 0.0f32;
    let mut line = 0usize;
    let mut width = 0.0f32;
    for atom in atoms {
        match atom {
            Atom::Space => {
                // Leading spaces after a wrap are dropped, like ggez's own wrapping does.
                if cursor_x > 0.0 {
                    cursor_x += space_width;
                }
            }
            Atom::Word {
                text,
                color,
                effect,
                start_char,
            } => {
                let word_width = measure_text_width(ctx, &text, font, font_size);
                if cursor_x > 0.0 && cursor_x + word_width > max_width {
                    cursor_x = 0.0;
                    line += 1;
                }
                pieces.push(TaggedPiece {
                    x: cursor_x,
                    line,
                    text,
                    color,
                    effect,
                    start_char,
                });
                cursor_x += word_width;
                width = width.max(cursor_x);
            }
        }
    }

    TaggedLayout {
        pieces,
        line_height,
        width,
        height: (line + 1) as f32 * line_height,
        font: font.to_string(),
        font_size,
    }
}

// Draw a laid-out styled line clipped to the first `visible_chars` characters (typewriter
// reveal), with the theme's text relief (stroke, shadow or bare). Shake/wave pieces render
// per character.
#[allow(clippy::too_many_arguments)]
pub(crate) fn draw_tagged_dialogue_text(
    ctx: &Context,
    canvas: &mut graphics::Canvas,
    layout: &TaggedLayout,
    origin: [f32; 2],
    stroke_size: f32,
    text_style: crate::game_config::DialogueTextStyle,
    alpha: f32,
    time: f32,
    visible_chars: usize,
) -> GameResult {
    let stroke_offsets = [
        (stroke_size, 0.0),
        (-stroke_size, 0.0),
        (0.0, stroke_size),
        (0.0, -stroke_size),
        (stroke_size, stroke_size),
        (-stroke_size, stroke_size),
        (stroke_size, -stroke_size),
        (-stroke_size, -stroke_size),
    ];
    let shake_amp = layout.font_size * 0.05;
    let wave_amp = layout.font_size * 0.14;

    canvas.set_premultiplied_text(false);
    let draw_run =
        |canvas: &mut graphics::Canvas, text: &str, pos: [f32; 2], fill: graphics::Color| {
            let run = graphics::Text::new(
                graphics::TextFragment::new(text)
                    .scale(layout.font_size)
                    .font(layout.font.as_str()),
            );
            match text_style {
                crate::game_config::DialogueTextStyle::Stroked => {
                    for (dx, dy) in stroke_offsets.iter() {
                        canvas.draw(
                            &run,
                            DrawParam::default()
                                .dest([pos[0] + dx, pos[1] + dy])
                                .color(graphics::Color::new(0.0, 0.0, 0.0, alpha)),
                        );
                    }
                }
                crate::game_config::DialogueTextStyle::Shadow {
                    offset_ratio,
                    alpha: shadow_alpha,
                } => {
                    let shadow = layout.font_size * offset_ratio;
                    canvas.draw(
                        &run,
                        DrawParam::default()
                            .dest([pos[0] + shadow, pos[1] + shadow])
                            .color(graphics::Color::new(0.0, 0.0, 0.0, shadow_alpha * alpha)),
                    );
                }
                crate::game_config::DialogueTextStyle::Plain => {}
            }
            canvas.draw(&run, DrawParam::default().dest(pos).color(fill));
        };

    for piece in &layout.pieces {
        if piece.start_char >= visible_chars {
            break;
        }
        let piece_len = piece.text.chars().count();
        let shown = (visible_chars - piece.start_char).min(piece_len);
        let full = shown == piece_len;
        let visible_text: std::borrow::Cow<str> = if full {
            std::borrow::Cow::Borrowed(&piece.text)
        } else {
            std::borrow::Cow::Owned(piece.text.chars().take(shown).collect())
        };
        if visible_text.is_empty() {
            continue;
        }
        let base = [
            origin[0] + piece.x,
            origin[1] + piece.line as f32 * layout.line_height,
        ];
        let fill = piece
            .color
            .map(|(r, g, b)| {
                graphics::Color::new(r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0, alpha)
            })
            .unwrap_or(graphics::Color::new(1.0, 1.0, 1.0, alpha));

        match piece.effect {
            TextEffect::None => draw_run(canvas, &visible_text, base, fill),
            TextEffect::Shake | TextEffect::Wave => {
                let mut char_x = 0.0f32;
                for (k, c) in visible_text.chars().enumerate() {
                    let char_text = c.to_string();
                    let char_width =
                        measure_text_width(ctx, &char_text, &layout.font, layout.font_size);
                    let char_index = (piece.start_char + k) as f32;
                    let (dx, dy) = match piece.effect {
                        TextEffect::Shake => (
                            (time * 91.0 + char_index * 13.7).sin() * shake_amp,
                            (time * 83.0 + char_index * 7.3).cos() * shake_amp,
                        ),
                        _ => (
                            0.0,
                            (time * 6.0 + (piece.x + char_x) * 0.045).sin() * wave_amp,
                        ),
                    };
                    draw_run(
                        canvas,
                        &char_text,
                        [base[0] + char_x + dx, base[1] + dy],
                        fill,
                    );
                    char_x += char_width;
                }
            }
        }
    }
    canvas.set_premultiplied_text(true);
    Ok(())
}

// Indices of the menu options whose $if gate currently passes. Falls back to every option when
// all gates fail so the player is never stuck on an empty menu. The returned indices are the
// real (unfiltered) option indices — the ones recorded in choices_history and save files.
// Visible options whose $if_locked gate also passes — the pool skip's random pick and any
// automated selection may choose from.
pub(crate) fn selectable_option_indices(menu: &ChoiceMenu, player: &Player) -> Vec<usize> {
    let selectable: Vec<usize> = visible_option_indices(menu, player)
        .into_iter()
        .filter(|&index| !option_locked(&menu.choices[index], player))
        .collect();
    if selectable.is_empty() {
        log::warn!(
            "script warning: every visible option in this choice menu is locked; allowing all"
        );
        visible_option_indices(menu, player)
    } else {
        selectable
    }
}

pub(crate) fn visible_option_indices(menu: &ChoiceMenu, player: &Player) -> Vec<usize> {
    let visible: Vec<usize> = menu
        .choices
        .iter()
        .enumerate()
        .filter(|(_, option)| option.condition.as_ref().is_none_or(|c| c.eval(player)))
        .map(|(index, _)| index)
        .collect();
    if visible.is_empty() {
        log::warn!("script warning: every option in this choice menu is hidden; showing all");
        (0..menu.choices.len()).collect()
    } else {
        visible
    }
}

fn color4(color: [f32; 4]) -> graphics::Color {
    graphics::Color::new(color[0], color[1], color[2], color[3])
}

struct RectBackgroundFrame {
    dialogue_y: f32,
    dialogue_height: f32,
    dialogue_height_ratio: f32,
    window_width: f32,
    window_height: f32,
    viewport_width: f32,
    viewport_height: f32,
    offset_x: f32,
}

#[allow(clippy::too_many_arguments)]
fn draw_rect_background(
    ctx: &mut Context,
    canvas: &mut graphics::Canvas,
    frame: &RectBackgroundFrame,
    color: [f32; 4],
    corner_radius_ratio: f32,
    inset_x_ratio: f32,
    full_window: bool,
    top_border: &Option<crate::game_config::DialogueRectBorder>,
) -> GameResult {
    // The classic drawn style spans the whole window (through letterbox bars) and sizes its
    // height off the window, so the built-in keeps rendering byte-identically.
    let (rect_x, rect_w, rect_h) = if full_window {
        (
            0.0,
            frame.window_width,
            frame.window_height * frame.dialogue_height_ratio,
        )
    } else {
        let inset = frame.viewport_width * inset_x_ratio;
        (
            frame.offset_x + inset,
            frame.viewport_width - 2.0 * inset,
            frame.dialogue_height,
        )
    };
    let rect = graphics::Rect::new(rect_x, frame.dialogue_y, rect_w, rect_h);
    let fill = color4(color);
    let mesh = if corner_radius_ratio > 0.0 {
        graphics::Mesh::new_rounded_rectangle(
            ctx,
            graphics::DrawMode::fill(),
            rect,
            (rect_h * corner_radius_ratio).min(rect_h * 0.5),
            fill,
        )?
    } else {
        graphics::Mesh::new_rectangle(ctx, graphics::DrawMode::fill(), rect, fill)?
    };
    canvas.draw(&mesh, DrawParam::default());

    if let Some(border) = top_border {
        let (border_x, border_w) = if full_window {
            (frame.offset_x, frame.window_width - 2.0 * frame.offset_x)
        } else {
            (rect_x, rect_w)
        };
        let border_mesh = graphics::Mesh::new_rectangle(
            ctx,
            graphics::DrawMode::fill(),
            graphics::Rect::new(
                border_x,
                frame.dialogue_y,
                border_w,
                frame.viewport_height * border.height_ratio,
            ),
            color4(border.color),
        )?;
        canvas.draw(&border_mesh, DrawParam::default());
    }
    Ok(())
}

// A gradient rising from the bottom edge so text fades into the scene with no hard box line.
// Alpha follows t^curve from top to bottom; the quad is subdivided into strips because vertex
// interpolation alone can only do a linear ramp.
#[allow(clippy::too_many_arguments)]
fn draw_scrim_background(
    ctx: &mut Context,
    canvas: &mut graphics::Canvas,
    color: [f32; 4],
    height_ratio: f32,
    curve: f32,
    viewport_width: f32,
    viewport_height: f32,
    offset_x: f32,
    offset_y: f32,
) -> GameResult {
    const STRIPS: u32 = 16;
    let height = (viewport_height * height_ratio).max(1.0);
    let top_y = offset_y + viewport_height - height;
    let right_x = offset_x + viewport_width;
    let curve = curve.max(0.01);

    let mut vertices = Vec::with_capacity((STRIPS as usize + 1) * 2);
    for row in 0..=STRIPS {
        let t = row as f32 / STRIPS as f32;
        let row_color = [color[0], color[1], color[2], color[3] * t.powf(curve)];
        let y = top_y + height * t;
        vertices.push(graphics::Vertex {
            position: [offset_x, y],
            uv: [0.0, t],
            color: row_color,
        });
        vertices.push(graphics::Vertex {
            position: [right_x, y],
            uv: [1.0, t],
            color: row_color,
        });
    }
    let mut indices = Vec::with_capacity(STRIPS as usize * 6);
    for row in 0..STRIPS {
        let top_left = row * 2;
        indices.extend_from_slice(&[
            top_left,
            top_left + 1,
            top_left + 2,
            top_left + 2,
            top_left + 1,
            top_left + 3,
        ]);
    }
    let mesh = graphics::Mesh::from_data(
        ctx,
        graphics::MeshData {
            vertices: &vertices,
            indices: &indices,
        },
    );
    canvas.draw(&mesh, DrawParam::default());
    Ok(())
}

pub(crate) fn draw_displayed_characters(
    ctx: &Context,
    canvas: &mut graphics::Canvas,
    current_dialogue: &Dialogue,
    last_displayed_characters_fading: Option<f32>,
    last_displayed_characters: &Option<Vec<DisplayedCharacter>>,
    image_cache: &mut ImageCache,
    viewport: Viewport,
) {
    let Viewport {
        width: viewport_width,
        height: viewport_height,
        offset_x,
        offset_y,
    } = viewport;
    let Some(displayed_chars) = &current_dialogue.displayed_characters else {
        return;
    };

    let image_sizes = displayed_character_image_sizes(ctx, image_cache, displayed_chars);
    let layout = layout_displayed_characters(
        displayed_chars,
        &image_sizes,
        viewport_width,
        viewport_height,
        offset_x,
        offset_y,
    );

    // While a line transition is running, lay the previous cast out with its own composition so a
    // character that stayed on stage can be interpolated from the slot it used to occupy. Without
    // this, dropping or adding a cast member snaps everyone else to their new slot.
    let previous_cast = last_displayed_characters
        .as_ref()
        .filter(|_| last_displayed_characters_fading.is_some())
        .map(|previous_chars| {
            let previous_sizes = displayed_character_image_sizes(ctx, image_cache, previous_chars);
            let previous_layout = layout_displayed_characters(
                previous_chars,
                &previous_sizes,
                viewport_width,
                viewport_height,
                offset_x,
                offset_y,
            );
            (previous_chars, previous_layout)
        });

    let fade_progress = last_displayed_characters_fading
        .unwrap_or(1.0)
        .clamp(0.0, 1.0);
    let move_progress = displayed_character_move_progress(fade_progress);
    let baseline_y = offset_y + viewport_height;

    // Characters the new `$characters` line dropped fade out where they stood, underneath the
    // cast that is still on stage sliding into its new layout.
    if let Some((previous_chars, previous_layout)) = &previous_cast {
        for &index in &previous_layout.draw_order {
            let previous_character = &previous_chars[index];
            if displayed_chars
                .iter()
                .any(|character| character.name == previous_character.name)
            {
                continue;
            }
            let Some(placement) = previous_layout.placement(index) else {
                continue;
            };
            if let Ok(image) = check_image_cache(image_cache, ctx, &previous_character.image_path) {
                canvas.draw(
                    image,
                    DrawParam::default()
                        .scale([
                            if previous_character.mirrored {
                                -placement.image_scale
                            } else {
                                placement.image_scale
                            },
                            placement.image_scale,
                        ])
                        .dest([placement.dest_x, placement.dest_y])
                        .color([1.0, 1.0, 1.0, 1.0 - fade_progress]),
                );
            }
        }
    }

    for &index in &layout.draw_order {
        let character = &displayed_chars[index];
        let Some(placement) = layout.placement(index) else {
            continue;
        };

        let mut alpha = fade_progress;
        let mut dest_x = placement.dest_x;
        // The sprite this character is cross-fading out of, when its look changed this line.
        let mut outgoing: Option<&DisplayedCharacter> = None;

        if let Some((previous_chars, previous_layout)) = &previous_cast {
            if let Some(previous_index) = previous_chars
                .iter()
                .position(|previous| previous.name == character.name)
            {
                if displayed_character_visual_matches(&previous_chars[previous_index], character) {
                    // Same sprite as last line: nothing to dissolve, it only moves.
                    alpha = 1.0;
                } else {
                    outgoing = Some(&previous_chars[previous_index]);
                }
                if let Some(previous_placement) = previous_layout.placement(previous_index) {
                    // Mirrored sprites use their right edge as DrawParam's anchor, while normal
                    // sprites use their left edge. The helper interpolates their visual centers
                    // when the orientation changes so the sprite does not jump by its own width.
                    dest_x = interpolated_character_dest_x(
                        previous_placement,
                        previous_chars[previous_index].mirrored,
                        placement,
                        character.mirrored,
                        move_progress,
                    );
                }
            }
        }

        match check_image_cache(image_cache, ctx, &character.image_path) {
            Ok(image) => {
                canvas.draw(
                    image,
                    DrawParam::default()
                        .scale([
                            if character.mirrored {
                                -placement.image_scale
                            } else {
                                placement.image_scale
                            },
                            placement.image_scale,
                        ])
                        .dest([dest_x, placement.dest_y])
                        .color([1.0, 1.0, 1.0, alpha]),
                );
            }
            Err(error) => {
                log::warn!(
                    "Error loading character image {}: {}",
                    character.image_path,
                    error
                );
                continue;
            }
        }

        // The outgoing sprite rides along with the incoming one so a simultaneous move and
        // emotion change stays a single figure instead of two drifting apart.
        if let Some(previous_character) = outgoing {
            match check_image_cache(image_cache, ctx, &previous_character.image_path) {
                Ok(image) => {
                    let image_height = image.height() as f32;
                    let (previous_scale, previous_dest) = displayed_character_cross_fade_transform(
                        previous_character,
                        character,
                        viewport_height * 0.85,
                        image_height,
                        dest_x,
                        baseline_y,
                    );
                    canvas.draw(
                        image,
                        DrawParam::default()
                            .scale(previous_scale)
                            .dest(previous_dest)
                            .color([1.0, 1.0, 1.0, 1.0 - alpha]),
                    );
                }
                Err(error) => {
                    log::warn!(
                        "Error loading character image {}: {}",
                        previous_character.image_path,
                        error
                    );
                }
            }
        }
    }
}

pub(crate) fn get_character_image_path(
    name: &str,
    outfit: &str,
    emotion: &mut String,
    old_emotion: Option<&str>,
) -> String {
    let mut image_path = format!("/characters/{}/{}/{}.webp", name, outfit, emotion);
    if name.contains("/") {
        return format!("/characters/{}.webp", name);
    }

    let check_path = crate::paths::game_path(&image_path);
    if !check_path.exists() {
        let mut found_alternative = false;

        // Check for alternative emotions in the same group
        if let Some(alternatives) = EMOTIONS_MAP.get(emotion.as_str()) {
            for alt_emotion in alternatives {
                let alt_path = format!("/characters/{}/{}/{}.webp", name, outfit, alt_emotion);
                let alt_check_path = crate::paths::game_path(&alt_path);

                if alt_check_path.exists() {
                    *emotion = alt_emotion.to_string();
                    image_path = alt_path;
                    found_alternative = true;
                    break;
                }
            }
        }

        if !found_alternative {
            *emotion = "neutral".to_string();
            image_path = format!("/characters/{}/{}/{}.webp", name, outfit, emotion);
        }
    }

    if let Some(old) = old_emotion {
        if old == emotion.as_str() && old == "neutral" {
            let alt_path = format!("/characters/{}/{}/{}.webp", name, outfit, "speaking");
            let alt_check_path = crate::paths::game_path(&alt_path);
            if alt_check_path.exists() {
                image_path = alt_path;
                *emotion = "speaking".to_string();
                return image_path;
            }
        } else if old == emotion.as_str() && old == "speaking" {
            *emotion = "neutral".to_string();
            image_path = format!("/characters/{}/{}/{}.webp", name, outfit, "neutral");
            return image_path;
        }
    }

    image_path
}

// Every emotion that exists as a sprite for at least one character
// (resources/characters/<name>/<outfit>/<emotion>.webp). This is the game's de-facto emotion
// vocabulary; a scripted emotion outside it (and outside EMOTIONS_MAP) is almost surely a typo.

impl DialogueState {
    pub(crate) fn draw_bottom_buttons(
        &mut self,
        ctx: &mut Context,
        canvas: &mut graphics::Canvas,
        viewport_width: f32,
        viewport_height: f32,
        offset_x: f32,
        offset_y: f32,
    ) -> GameResult {
        let scale_x = viewport_width / background_width();
        let scale_y = viewport_height / background_height();
        let button_width = 250.0 * scale_x;
        let button_height = 70.0 * scale_y;
        let button_spacing = 10.0 * scale_x;
        let total_button_width =
            self.buttons.len() as f32 * (button_width + button_spacing) - button_spacing;
        let start_x = offset_x + (viewport_width - total_button_width) / 2.0;
        let button_y = offset_y + viewport_height - button_height - (20.0 * scale_y);

        let auto_advance_on = crate::settings::settings().auto_advance;
        for (i, button) in self.buttons.iter_mut().enumerate() {
            let button_x = start_x + i as f32 * (button_width + button_spacing);
            button.rect.x = button_x;
            button.rect.y = button_y;
            button.rect.w = button_width;
            button.rect.h = button_height;

            crate::interaction::register(
                format!(
                    "dialogue:btn_{}",
                    button.text.to_lowercase().replace(' ', "_")
                ),
                button.rect,
            );

            let active = button.action == ButtonAction::Auto && auto_advance_on;
            let (fill_col, border_col, text_color) = if active {
                (
                    graphics::Color::new(0.24, 0.18, 0.07, 0.92),
                    graphics::Color::new(0.98, 0.84, 0.44, 0.90),
                    graphics::Color::new(1.0, 0.90, 0.58, 1.0),
                )
            } else if button.hovered {
                (
                    graphics::Color::new(0.14, 0.17, 0.26, 0.92),
                    graphics::Color::new(0.96, 0.82, 0.48, 0.82),
                    graphics::Color::new(1.0, 0.94, 0.76, 1.0),
                )
            } else {
                (
                    graphics::Color::new(0.05, 0.07, 0.12, 0.76),
                    graphics::Color::new(0.86, 0.78, 0.56, 0.24),
                    graphics::Color::new(0.88, 0.86, 0.82, 0.92),
                )
            };

            let rad = (button.rect.h * 0.5).max(4.0);
            let button_mesh = graphics::Mesh::new_rounded_rectangle(
                ctx,
                graphics::DrawMode::fill(),
                button.rect,
                rad,
                fill_col,
            )?;
            let rim_mesh = graphics::Mesh::new_rounded_rectangle(
                ctx,
                graphics::DrawMode::stroke(1.1),
                button.rect,
                rad,
                border_col,
            )?;
            canvas.draw(&button_mesh, DrawParam::default());
            canvas.draw(&rim_mesh, DrawParam::default());

            let font_name = &crate::game_config::get().presentation.stats_font;
            let text = graphics::Text::new(
                graphics::TextFragment::new(&button.text)
                    .font(font_name)
                    .scale(33.0 * scale_y),
            );
            let text_dims = text.dimensions(ctx).unwrap();
            canvas.draw(
                &text,
                DrawParam::default()
                    .dest([
                        button_x + (button.rect.w - text_dims.w) / 2.0,
                        button_y + (button.rect.h - text_dims.h) / 2.0 - 0.8,
                    ])
                    .color(text_color),
            );
        }
        Ok(())
    }

    // The whole dialogue screen for one frame. Called by the `GameState::draw` impl.
    pub(crate) fn draw_screen(
        &mut self,
        ctx: &mut Context,
        canvas: &mut graphics::Canvas,
        image_cache: &mut ImageCache,
        player: &mut Player,
        shaders: &Shaders,
    ) -> GameResult {
        // Get window size
        let window_size = ctx.gfx.window().inner_size();
        let window_width = window_size.width as f32;
        let window_height = window_size.height as f32;

        // Calculate viewport dimensions and offsets
        let (viewport_width, viewport_height, offset_x, offset_y) =
            self.get_scaled_dimensions(window_width, window_height);

        if self.dialogue_layout_dev_mode {
            self.dialogue_dev_name_rect = None;
            self.dialogue_dev_text_rect = None;
        }

        if let Some(background) = &self.background {
            log::trace!("Attempting to draw background: {}", background);
            match check_image_cache(
                image_cache,
                ctx,
                &format!("/backgrounds/{}.webp", background),
            ) {
                Ok(img) => {
                    log::trace!("Successfully loaded background image");
                    let scale_background = viewport_width / img.width() as f32;
                    canvas.draw(
                        img,
                        DrawParam::default()
                            .scale([scale_background, scale_background])
                            .dest([offset_x, offset_y]),
                    );
                }
                Err(e) => {
                    log::warn!(
                        "Failed to load background image {}: {}",
                        &format!("/backgrounds/{}.webp", background),
                        e
                    );
                    return Ok(());
                }
            }
        }

        let scale_x = viewport_width / background_width();

        canvas.set_shader(&shaders.erosion_shader);
        // draw_displayed_characters(ctx, canvas, self, image_cache, viewport_width, viewport_height, offset_x, offset_y);
        canvas.set_default_shader();

        // Draw dialogue box (adjust position based on viewport)
        if let Some(dialogue_sequence) = &self.current_dialogue_sequence {
            let displayed_dialogue_index = dialogue_index_during_fade(
                self.current_dialogue_index,
                self.transition_from_dialogue_index,
                self.scene_fade,
                self.dialogue_text_fade,
            );
            let current_dialogue = &dialogue_sequence.dialogues[displayed_dialogue_index];

            if let Some(props) = &current_dialogue.props {
                for prop in props {
                    match check_image_cache(image_cache, ctx, &format!("/props/{}.webp", prop)) {
                        Ok(img) => {
                            log::trace!("Successfully loaded prop image for : {}", prop);
                            let prop_scale = viewport_height / img.height() as f32;
                            canvas.draw(
                                img,
                                DrawParam::default()
                                    .scale([prop_scale, prop_scale])
                                    .dest([offset_x, offset_y]),
                            );
                        }
                        Err(e) => {
                            log::warn!(
                                "Failed to load prop image {}: {}",
                                &format!("/props/{}.webp", prop),
                                e
                            );
                            return Ok(());
                        }
                    }
                }
            }

            draw_displayed_characters(
                ctx,
                canvas,
                current_dialogue,
                self.last_displayed_characters_fading,
                &self.last_displayed_characters,
                image_cache,
                Viewport::new(viewport_width, viewport_height, offset_x, offset_y),
            );

            if let Some(scene_image_path) = &current_dialogue.scene_image {
                // Try to get from preloaded images first
                //  println!("scene_image_path drawing: {:?}", scene_image_path);

                //  let scene_image = check_image_cache(image_cache, ctx, scene_image_path)?;
                match check_image_cache(image_cache, ctx, scene_image_path) {
                    Ok(scene_image) => {
                        let (scene_scale_x, scene_scale_y, scene_x, scene_y) = if current_dialogue
                            .cutaway
                        {
                            let zoom = crate::game_config::get().presentation.cutaway.facade_zoom;
                            let cover = (viewport_width / scene_image.width() as f32)
                                .max(viewport_height / scene_image.height() as f32)
                                * zoom;
                            let width = scene_image.width() as f32 * cover;
                            let height = scene_image.height() as f32 * cover;
                            (
                                cover,
                                cover,
                                offset_x + (viewport_width - width) * 0.5,
                                offset_y + (viewport_height - height) * 0.5,
                            )
                        } else {
                            (
                                viewport_width / scene_image.width() as f32,
                                viewport_height / scene_image.height() as f32,
                                offset_x,
                                offset_y,
                            )
                        };

                        canvas.draw(
                            scene_image,
                            DrawParam::default()
                                .scale([scene_scale_x, scene_scale_y])
                                .dest([scene_x, scene_y]),
                        );
                    }
                    Err(e) => {
                        log::warn!("Failed to load scene image {}: {}", scene_image_path, e);
                    }
                }
                //  println!("draw_scene_image in dialogue.rs: {:?}", self.draw_scene_image);
            }

            if current_dialogue.cutaway {
                let config = &crate::game_config::get().presentation.cutaway;
                let scrim = graphics::Mesh::new_rectangle(
                    ctx,
                    graphics::DrawMode::fill(),
                    graphics::Rect::new(offset_x, offset_y, viewport_width, viewport_height),
                    graphics::Color::new(0.0, 0.0, 0.0, config.overlay_alpha),
                )?;
                canvas.draw(&scrim, DrawParam::default());
            }

            // A non-choice line advances on a click anywhere; expose that as a full-viewport owner
            // (registered before the buttons, which draw on top and so win the hit-test).
            if current_dialogue.choice_menu.is_none() {
                crate::interaction::register(
                    "dialogue:advance",
                    graphics::Rect::new(offset_x, offset_y, viewport_width, viewport_height),
                );
            }

            // Check if we have a choice menu
            self.choice_hover_rects.clear();
            if let Some(choice_menu) = &current_dialogue.choice_menu {
                // Draw choice options instead of normal dialogue — only the ones whose $if
                // gate passes. Row position is the on-screen ordinal; `i` stays the real
                // option index so hover/click/save coordinates all agree.
                let choices = &choice_menu.choices;
                let visible = visible_option_indices(choice_menu, player);

                // Scale dimensions based on viewport
                let choice_height = viewport_height * 0.08;
                let spacing = viewport_height * 0.02;
                let total_height = visible.len() as f32 * (choice_height + spacing);
                let start_y = offset_y + (viewport_height - total_height) / 2.0;
                let font_size = viewport_height
                    * 0.04
                    * crate::settings::settings().text_scale.clamp(
                        crate::settings::TEXT_SCALE_MIN,
                        crate::settings::TEXT_SCALE_MAX,
                    );

                for (row, (i, choice)) in visible
                    .iter()
                    .map(|&index| (index, &choices[index]))
                    .enumerate()
                {
                    let choice_y = start_y + row as f32 * (choice_height + spacing);
                    let rect = graphics::Rect::new(
                        offset_x + 0.05 * viewport_width,
                        choice_y,
                        viewport_width - 0.1 * viewport_width,
                        choice_height,
                    );
                    crate::interaction::register(format!("dialogue:choice_{}", i), rect);
                    self.choice_hover_rects.push((i, rect));

                    let locked = option_locked(choice, player);
                    let is_hovered = !locked && self.selected_choice_index == Some(i);

                    let theme = &crate::game_config::get().presentation.ui_theme;
                    let fill_color = if locked {
                        graphics::Color::new(0.04, 0.05, 0.08, 0.62)
                    } else if is_hovered {
                        graphics::Color::from(theme.card_hover_color)
                    } else {
                        graphics::Color::from(theme.card_color)
                    };
                    let rad = (rect.h * 0.24).clamp(6.0, 14.0);
                    crate::ui_draw::draw_soft_shadow(
                        ctx,
                        canvas,
                        rect,
                        rad,
                        4.0,
                        7.0,
                        if is_hovered { 0.45 } else { 0.28 },
                    )?;

                    let choice_box = graphics::Mesh::new_rounded_rectangle(
                        ctx,
                        graphics::DrawMode::fill(),
                        rect,
                        rad,
                        fill_color,
                    )?;
                    canvas.draw(&choice_box, DrawParam::default());

                    let stroke_box = graphics::Mesh::new_rounded_rectangle(
                        ctx,
                        graphics::DrawMode::stroke(if is_hovered { 2.0 } else { 1.3 }),
                        rect,
                        rad,
                        if locked {
                            graphics::Color::new(0.45, 0.45, 0.48, 0.42)
                        } else if is_hovered {
                            graphics::Color::from(theme.card_hover_border_color)
                        } else {
                            graphics::Color::from(theme.card_border_color)
                        },
                    )?;
                    canvas.draw(&stroke_box, DrawParam::default());

                    if is_hovered {
                        let accent = graphics::Mesh::new_rounded_rectangle(
                            ctx,
                            graphics::DrawMode::fill(),
                            graphics::Rect::new(
                                rect.x + 6.0,
                                rect.y + rect.h * 0.20,
                                4.0,
                                rect.h * 0.60,
                            ),
                            2.0,
                            graphics::Color::from(theme.accent_color),
                        )?;
                        canvas.draw(&accent, DrawParam::default());
                    }

                    // A small dot marks options the player has picked in ANY playthrough, so
                    // replays can see which branches are still unexplored.
                    if crate::seen_history::is_choice_picked(crate::seen_history::choice_id(
                        &self.dialogue_file_path,
                        &choice.text,
                    )) {
                        let marker = graphics::Mesh::new_circle(
                            ctx,
                            graphics::DrawMode::fill(),
                            [rect.x + rect.w - 14.0, rect.y + 14.0],
                            5.0,
                            0.5,
                            graphics::Color::from_rgba(120, 190, 255, 220),
                        )?;
                        canvas.draw(&marker, DrawParam::default());
                    }

                    // Draw choice text with truncation
                    let max_text_width = rect.w - (viewport_width * 0.05); // Padding
                    let full_text = crate::script_text::strip_text_tags(
                        &replace_text_placeholders(&choice.text, player),
                    );
                    let mut display_text = full_text.clone();
                    let text_color = if locked {
                        graphics::Color::from_rgba(150, 150, 150, 255)
                    } else {
                        graphics::Color::WHITE
                    };

                    let mut text = graphics::Text::new(
                        graphics::TextFragment::new(&display_text)
                            .scale(font_size)
                            .font("acme-regular")
                            .color(text_color),
                    );

                    if text.dimensions(ctx).unwrap().w > max_text_width {
                        while !display_text.is_empty() {
                            display_text.pop();
                            let candidate = format!("{}...", display_text);
                            text = graphics::Text::new(
                                graphics::TextFragment::new(&candidate)
                                    .scale(font_size)
                                    .font("acme-regular")
                                    .color(text_color),
                            );
                            if text.dimensions(ctx).unwrap().w <= max_text_width {
                                break;
                            }
                        }
                    }

                    // Center text vertically
                    let text_height = text.dimensions(ctx).unwrap().h;
                    let text_y = choice_y + (choice_height - text_height) / 2.0;

                    canvas.draw(
                        &text,
                        DrawParam::default().dest([rect.x + viewport_width * 0.025, text_y]),
                    );
                }
            } else if !current_dialogue.text.is_empty() {
                let developer_config = crate::settings::developer_config();
                let requested_style = current_dialogue.dialogue_box_style;
                // Image-backed themes resolve their asset up front so a load failure can drop
                // the line back to the drawn built-in before any layout decisions are made.
                let box_image_path = match &requested_style.theme().background {
                    crate::game_config::DialogueThemeBackground::Image { path, .. } => {
                        Some(match path {
                            Some(path) => path.clone(),
                            None => {
                                let box_type =
                                    CHARACTER_HEIGHTS.dialogue_box(&current_dialogue.name);
                                crate::game_config::get()
                                    .presentation
                                    .dialogue_boxes
                                    .get(box_type)
                                    .or_else(|| {
                                        crate::game_config::get().presentation.dialogue_boxes.get(
                                            &crate::game_config::get()
                                                .characters
                                                .default_dialogue_box,
                                        )
                                    })
                                    .cloned()
                                    .unwrap_or_default()
                            }
                        })
                    }
                    _ => None,
                };
                let box_image = box_image_path
                    .as_ref()
                    .and_then(|path| image_cache.try_get_or_load(ctx, path).cloned());
                let effective_style =
                    effective_dialogue_box_style(requested_style, box_image.is_some());
                if effective_style != requested_style {
                    log::warn!(
                        "missing dialogue box image '{}'; using drawn dialogue style",
                        box_image_path.as_deref().unwrap_or_default()
                    );
                }
                let theme = effective_style.theme();
                let dialogue_config =
                    configured_dialogue_layout(&developer_config, effective_style);

                let color = check_color(&current_dialogue.name, &player.character_stats);
                let character_color = graphics::Color::from_rgba(
                    color[0] as u8,
                    color[1] as u8,
                    color[2] as u8,
                    dialogue_config.name_color_alpha,
                );

                // Calculate dialogue box dimensions. A rect background with a bottom margin
                // lifts the whole dialogue area (box and text) off the bottom edge.
                let dialogue_height = viewport_height * dialogue_config.dialogue_height_ratio;
                let bottom_margin = match &theme.background {
                    crate::game_config::DialogueThemeBackground::Rect {
                        bottom_margin_ratio,
                        ..
                    } => viewport_height * bottom_margin_ratio,
                    _ => 0.0,
                };
                let dialogue_y = offset_y + viewport_height - dialogue_height - bottom_margin;

                let dialogue_x = dialogue_config.logical_x_offset * scale_x + offset_x;

                // Padding as a percentage of dialogue box height
                let name_padding_left = viewport_width * dialogue_config.name_padding_left_ratio;
                let text_padding_left = viewport_width * dialogue_config.text_padding_left_ratio;
                let padding_top_name = dialogue_height * dialogue_config.name_top_offset_ratio;
                let padding_top_text = dialogue_height * dialogue_config.text_top_offset_ratio;

                match &theme.background {
                    crate::game_config::DialogueThemeBackground::None => {}
                    crate::game_config::DialogueThemeBackground::Rect {
                        color,
                        corner_radius_ratio,
                        inset_x_ratio,
                        bottom_margin_ratio: _,
                        full_window,
                        top_border,
                    } => {
                        draw_rect_background(
                            ctx,
                            canvas,
                            &RectBackgroundFrame {
                                dialogue_y,
                                dialogue_height,
                                dialogue_height_ratio: dialogue_config.dialogue_height_ratio,
                                window_width,
                                window_height,
                                viewport_width,
                                viewport_height,
                                offset_x,
                            },
                            *color,
                            *corner_radius_ratio,
                            *inset_x_ratio,
                            *full_window,
                            top_border,
                        )?;
                    }
                    crate::game_config::DialogueThemeBackground::Image {
                        alpha,
                        x_offset_ratio,
                        y_offset_ratio,
                        width_ratio,
                        height_ratio,
                        ..
                    } => {
                        if let Some(image) = box_image.as_ref() {
                            canvas.draw(
                                image,
                                DrawParam::default()
                                    .dest([
                                        offset_x + viewport_width * x_offset_ratio,
                                        offset_y + viewport_height * y_offset_ratio,
                                    ])
                                    .scale([
                                        viewport_width * width_ratio / image.width() as f32,
                                        viewport_height * height_ratio / image.height() as f32,
                                    ])
                                    .color(graphics::Color::new(1.0, 1.0, 1.0, *alpha)),
                            );
                        }
                    }
                    crate::game_config::DialogueThemeBackground::Scrim {
                        color,
                        height_ratio,
                        curve,
                    } => {
                        draw_scrim_background(
                            ctx,
                            canvas,
                            *color,
                            *height_ratio,
                            *curve,
                            viewport_width,
                            viewport_height,
                            offset_x,
                            offset_y,
                        )?;
                    }
                }

                // Calculate font sizes based on viewport height and the player's text size.
                let text_scale = crate::settings::settings().text_scale.clamp(
                    crate::settings::TEXT_SCALE_MIN,
                    crate::settings::TEXT_SCALE_MAX,
                );
                let name_font_size =
                    viewport_height * dialogue_config.name_font_size_ratio * text_scale;
                let text_font_size =
                    viewport_height * dialogue_config.text_font_size_ratio * text_scale;

                // Format name
                // During a fade the dialogue being drawn can be the previous line. Base name-entry
                // rendering on that line, not on `self.changing_name` (which already describes the
                // next line), so a committed name never flashes as an unknown character (`?`).
                let drawing_name_change = current_dialogue.name_change.is_some();
                let drawing_word_change = current_dialogue.word_change.is_some();
                let mut displayed_name = if drawing_word_change {
                    current_dialogue.name.clone()
                } else {
                    dialogue_box_display_name(&current_dialogue.name, drawing_name_change, player)
                };

                let mut input_cursor_appended = false;
                if self.display_input_cursor
                    && self.changing_name
                    && (drawing_name_change || drawing_word_change)
                    && (self.scene_fade.is_none()
                        || self.scene_fade.is_some() && self.scene_fade.unwrap() >= 1.0)
                {
                    displayed_name.push('|');
                    input_cursor_appended = true;
                }

                // Scale stroke size with font size
                let stroke_size = name_font_size * dialogue_config.name_stroke_size_ratio;
                let stroke_offsets = [
                    (stroke_size, 0.0),
                    (-stroke_size, 0.0),
                    (0.0, stroke_size),
                    (0.0, -stroke_size),
                    (stroke_size, stroke_size),
                    (-stroke_size, stroke_size),
                    (stroke_size, -stroke_size),
                    (-stroke_size, -stroke_size),
                ];

                let mut center_text = true;

                // A hidden name still means a speaking character: the text keeps its usual
                // left-aligned position, only the label is skipped.
                let is_input_line = drawing_name_change || drawing_word_change;
                if !crate::game_config::is_narrator(&displayed_name)
                    && !crate::game_config::is_player_thought(&displayed_name)
                {
                    center_text = false;
                    let name_hidden = matches!(
                        theme.name_style,
                        crate::game_config::DialogueNameStyle::Hidden
                    );
                    // Text input always shows its field, even in themes that hide the name.
                    if !name_hidden || is_input_line {
                        let name_text = graphics::Text::new(
                            graphics::TextFragment::new(&displayed_name)
                                .scale(name_font_size)
                                .font(dialogue_config.name_font.as_str()),
                        );
                        let name_x = dialogue_x + name_padding_left;
                        let name_y = dialogue_y + padding_top_name;
                        let name_dimensions = name_text.dimensions(ctx);
                        if self.dialogue_layout_dev_mode {
                            if let Some(dimensions) = name_dimensions {
                                let rect = graphics::Rect::new(
                                    name_x - 6.0,
                                    name_y - 6.0,
                                    dimensions.w + 12.0,
                                    dimensions.h + 12.0,
                                );
                                self.dialogue_dev_name_rect = Some(rect);
                                crate::interaction::register("dialogue:dev_name", rect);
                            }
                        }

                        let draw_name_stroke = |canvas: &mut graphics::Canvas| {
                            for (dx, dy) in stroke_offsets.iter() {
                                canvas.draw(
                                    &name_text,
                                    DrawParam::default().dest([name_x + dx, name_y + dy]).color(
                                        graphics::Color::new(
                                            0.0,
                                            0.0,
                                            0.0,
                                            dialogue_config.name_stroke_alpha,
                                        ),
                                    ),
                                );
                            }
                        };
                        // The character's own rgb at the style's alpha, for plates and lines.
                        let character_accent = |alpha: f32| {
                            graphics::Color::new(
                                color[0] / 255.0,
                                color[1] / 255.0,
                                color[2] / 255.0,
                                alpha,
                            )
                        };

                        if is_input_line {
                            // $change_name / $change_word: the name slot becomes a text field.
                            // A stable minimum width and a bordered dark backing make it read
                            // as "type here" from the first frame, in every theme — sizing it
                            // to the typed text alone leaves an unreadable sliver around the
                            // bare cursor. Lifted slightly so the field's visible bottom
                            // border clears the prompt text in layouts that tuck the name
                            // close to the text rows.
                            let name_y = name_y - viewport_height * 0.02;
                            // Blink-independent metrics: the buffer without the cursor plus a
                            // constant cursor slot for width, and a fixed font probe for
                            // height. Measuring the live text (which gains and loses the
                            // cursor glyph, and measures as nothing when empty) resized the
                            // field on every blink tick.
                            let name_font = dialogue_config.name_font.as_str();
                            let buffer = if input_cursor_appended {
                                &displayed_name[..displayed_name.len() - 1]
                            } else {
                                displayed_name.as_str()
                            };
                            let buffer_w = if buffer.is_empty() {
                                0.0
                            } else {
                                measure_text_width(ctx, buffer, name_font, name_font_size)
                            };
                            let cursor_w = measure_text_width(ctx, "|", name_font, name_font_size);
                            let text_h = graphics::Text::new(
                                graphics::TextFragment::new("Ag")
                                    .scale(name_font_size)
                                    .font(name_font),
                            )
                            .dimensions(ctx)
                            .map(|probe| probe.h)
                            .unwrap_or(name_font_size * 1.2);
                            let pad_x = viewport_width * 0.014;
                            let pad_y = viewport_height * 0.007;
                            let field = graphics::Rect::new(
                                name_x - pad_x,
                                name_y - pad_y,
                                (buffer_w + cursor_w + 2.0 * pad_x).max(viewport_width * 0.14),
                                text_h + 2.0 * pad_y,
                            );
                            let radius = field.h * 0.3;
                            let backing = graphics::Mesh::new_rounded_rectangle(
                                ctx,
                                graphics::DrawMode::fill(),
                                field,
                                radius,
                                graphics::Color::new(0.04, 0.05, 0.09, 0.88),
                            )?;
                            canvas.draw(&backing, DrawParam::default());
                            let border = graphics::Mesh::new_rounded_rectangle(
                                ctx,
                                graphics::DrawMode::stroke(2.0),
                                field,
                                radius,
                                graphics::Color::new(1.0, 1.0, 1.0, 0.55),
                            )?;
                            canvas.draw(&border, DrawParam::default());
                            canvas.draw(
                                &name_text,
                                DrawParam::default()
                                    .dest([name_x, name_y])
                                    .color(graphics::Color::WHITE),
                            );
                        } else {
                            match &theme.name_style {
                                crate::game_config::DialogueNameStyle::Hidden => unreachable!(),
                                crate::game_config::DialogueNameStyle::Stroked => {
                                    draw_name_stroke(canvas);
                                    canvas.draw(
                                        &name_text,
                                        DrawParam::default()
                                            .dest([name_x, name_y])
                                            .color(character_color),
                                    );
                                }
                                crate::game_config::DialogueNameStyle::Plain => {
                                    canvas.draw(
                                        &name_text,
                                        DrawParam::default()
                                            .dest([name_x, name_y])
                                            .color(character_color),
                                    );
                                }
                                crate::game_config::DialogueNameStyle::Plate {
                                    use_character_color,
                                    color: plate_color,
                                    text_color,
                                    corner_radius_ratio,
                                    padding_x_ratio,
                                    padding_y_ratio,
                                } => {
                                    if let Some(dimensions) = name_dimensions {
                                        let pad_x = viewport_width * padding_x_ratio;
                                        let pad_y = viewport_height * padding_y_ratio;
                                        let rect = graphics::Rect::new(
                                            name_x - pad_x,
                                            name_y - pad_y,
                                            dimensions.w + 2.0 * pad_x,
                                            dimensions.h + 2.0 * pad_y,
                                        );
                                        // Character colors are pastel (and white for unknown
                                        // speakers); darken the plate so its light text stays
                                        // readable while the hue keeps identifying the speaker.
                                        let fill = if *use_character_color {
                                            graphics::Color::new(
                                                color[0] / 255.0 * 0.45,
                                                color[1] / 255.0 * 0.45,
                                                color[2] / 255.0 * 0.45,
                                                plate_color[3],
                                            )
                                        } else {
                                            color4(*plate_color)
                                        };
                                        let plate = graphics::Mesh::new_rounded_rectangle(
                                            ctx,
                                            graphics::DrawMode::fill(),
                                            rect,
                                            (rect.h * corner_radius_ratio).min(rect.h * 0.5),
                                            fill,
                                        )?;
                                        canvas.draw(&plate, DrawParam::default());
                                    }
                                    canvas.draw(
                                        &name_text,
                                        DrawParam::default()
                                            .dest([name_x, name_y])
                                            .color(color4(*text_color)),
                                    );
                                }
                                crate::game_config::DialogueNameStyle::Underline {
                                    use_character_color,
                                    color: line_color,
                                    thickness_ratio,
                                    gap_ratio,
                                    extend_ratio,
                                } => {
                                    draw_name_stroke(canvas);
                                    canvas.draw(
                                        &name_text,
                                        DrawParam::default()
                                            .dest([name_x, name_y])
                                            .color(character_color),
                                    );
                                    if let Some(dimensions) = name_dimensions {
                                        let extend = viewport_width * extend_ratio;
                                        let line = graphics::Mesh::new_rectangle(
                                            ctx,
                                            graphics::DrawMode::fill(),
                                            graphics::Rect::new(
                                                name_x - extend,
                                                name_y + dimensions.h + name_font_size * gap_ratio,
                                                dimensions.w + 2.0 * extend,
                                                (name_font_size * thickness_ratio).max(1.0),
                                            ),
                                            if *use_character_color {
                                                character_accent(line_color[3])
                                            } else {
                                                color4(*line_color)
                                            },
                                        )?;
                                        canvas.draw(&line, DrawParam::default());
                                    }
                                }
                            }
                        }
                    }
                }

                let (display_text, font) =
                    if !crate::game_config::is_player_thought(&displayed_name) {
                        (
                            replace_text_placeholders(&current_dialogue.text, player),
                            dialogue_config.text_font.as_str(),
                        )
                    } else {
                        (
                            format!(
                                "~{}~",
                                replace_text_placeholders(&current_dialogue.text, player)
                            ),
                            dialogue_config.thought_font.as_str(),
                        )
                    };

                // Define the max width for dialogue text (adjust based on your dialogue box size)
                let max_text_width = viewport_width * dialogue_config.text_max_width_ratio;

                // Draw black stroke for dialogue text (smaller offset)
                let stroke_size = text_font_size * dialogue_config.text_stroke_size_ratio;
                let text_alpha = if let Some(fade) = self.dialogue_text_fade {
                    (fade - 1.0).abs()
                } else {
                    1.0
                };

                // {tags} and the typewriter reveal need per-word layout; plain text at instant
                // speed keeps the original single-Text path byte for byte.
                let text_speed = crate::settings::settings().text_speed;
                let use_styled_path =
                    crate::script_text::has_text_tags(&display_text) || text_speed > 0.0;

                if !use_styled_path {
                    // Create text with appropriate wrapping
                    let mut text = graphics::Text::new(
                        graphics::TextFragment::new(display_text)
                            .scale(text_font_size)
                            .font(font),
                    );
                    let text = text
                        .set_bounds([max_text_width, f32::INFINITY])
                        .set_layout(graphics::TextLayout::top_left());

                    let dialogue_stroke_offsets = [
                        (stroke_size, 0.0),
                        (-stroke_size, 0.0),
                        (0.0, stroke_size),
                        (0.0, -stroke_size),
                        (stroke_size, stroke_size),
                        (-stroke_size, stroke_size),
                        (stroke_size, -stroke_size),
                        (-stroke_size, -stroke_size),
                    ];

                    let text_x = if center_text {
                        let dimensions = text.dimensions(ctx);
                        offset_x
                            + (viewport_width - dimensions.unwrap().w as f32) * 0.5
                            + viewport_width * dialogue_config.centered_text_x_offset_ratio
                    } else {
                        dialogue_x + text_padding_left
                    };
                    let text_y = dialogue_y + padding_top_text;
                    if self.dialogue_layout_dev_mode {
                        if let Some(dimensions) = text.dimensions(ctx) {
                            let rect = graphics::Rect::new(
                                text_x - 6.0,
                                text_y - 6.0,
                                dimensions.w + 12.0,
                                dimensions.h + 12.0,
                            );
                            self.dialogue_dev_text_rect = Some(rect);
                            crate::interaction::register("dialogue:dev_text", rect);
                        }
                    }

                    canvas.set_premultiplied_text(false);
                    // Text relief per theme: stroke, drop shadow, or bare fill.
                    match theme.text_style {
                        crate::game_config::DialogueTextStyle::Stroked => {
                            for (dx, dy) in dialogue_stroke_offsets.iter() {
                                canvas.draw(
                                    text,
                                    DrawParam::default()
                                        .dest([text_x + dx, text_y + dy])
                                        .color(graphics::Color::new(0.0, 0.0, 0.0, text_alpha)),
                                );
                            }
                        }
                        crate::game_config::DialogueTextStyle::Shadow {
                            offset_ratio,
                            alpha,
                        } => {
                            let shadow = text_font_size * offset_ratio;
                            canvas.draw(
                                text,
                                DrawParam::default()
                                    .dest([text_x + shadow, text_y + shadow])
                                    .color(graphics::Color::new(0.0, 0.0, 0.0, alpha * text_alpha)),
                            );
                        }
                        crate::game_config::DialogueTextStyle::Plain => {}
                    }
                    canvas.draw(
                        text,
                        DrawParam::default()
                            .dest([text_x, text_y])
                            .color(graphics::Color::new(1.0, 1.0, 1.0, text_alpha)),
                    );

                    canvas.set_premultiplied_text(true);
                } else {
                    let segments = crate::script_text::parse_text_tags(&display_text);
                    let layout =
                        layout_tagged_text(ctx, &segments, font, text_font_size, max_text_width);

                    let text_x = if center_text {
                        offset_x
                            + (viewport_width - layout.width) * 0.5
                            + viewport_width * dialogue_config.centered_text_x_offset_ratio
                    } else {
                        dialogue_x + text_padding_left
                    };
                    let text_y = dialogue_y + padding_top_text;
                    if self.dialogue_layout_dev_mode {
                        let rect = graphics::Rect::new(
                            text_x - 6.0,
                            text_y - 6.0,
                            layout.width + 12.0,
                            layout.height + 12.0,
                        );
                        self.dialogue_dev_text_rect = Some(rect);
                        crate::interaction::register("dialogue:dev_text", rect);
                    }

                    let visible_chars = if text_speed > 0.0 && !self.reveal_skip {
                        crate::script_text::visible_chars(
                            &segments,
                            text_speed,
                            self.reveal_elapsed,
                        )
                    } else {
                        usize::MAX
                    };
                    draw_tagged_dialogue_text(
                        ctx,
                        canvas,
                        &layout,
                        [text_x, text_y],
                        stroke_size,
                        theme.text_style,
                        text_alpha,
                        ctx.time.time_since_start().as_secs_f32(),
                        visible_chars,
                    )?;
                }
            }
        }

        if self.dialogue_layout_dev_mode {
            for (element, rect) in [
                (DialogueDevSelection::Name, self.dialogue_dev_name_rect),
                (DialogueDevSelection::Text, self.dialogue_dev_text_rect),
            ] {
                if let Some(rect) = rect {
                    let selected = self.dialogue_dev_selection == Some(element);
                    let outline = graphics::Mesh::new_rectangle(
                        ctx,
                        graphics::DrawMode::stroke(if selected { 4.0 } else { 2.0 }),
                        rect,
                        if selected {
                            graphics::Color::from_rgba(255, 220, 40, 255)
                        } else {
                            graphics::Color::from_rgba(50, 220, 255, 190)
                        },
                    )?;
                    canvas.draw(&outline, DrawParam::default());
                }
            }

            let config = crate::settings::developer_config();
            let active_style = self
                .current_dialogue_sequence
                .as_ref()
                .and_then(|sequence| sequence.dialogues.get(self.current_dialogue_index))
                .map(|dialogue| dialogue.dialogue_box_style)
                .unwrap_or(DialogueBoxStyle::DRAWN);
            let style_label = active_style.name().to_ascii_uppercase();
            let active_layout = configured_dialogue_layout(&config, active_style);
            let selected = match self.dialogue_dev_selection {
                Some(DialogueDevSelection::Name) => "NAME",
                Some(DialogueDevSelection::Text) => "TEXT",
                None => "NONE",
            };
            let info = format!(
                "DIALOGUE LAYOUT DEV | Style: {} | Selected: {}\nClick + drag name/text | Arrows: move | W/S: font +/- | Esc: deselect\nName size: {:.4} | Text size: {:.4}",
                style_label,
                selected,
                active_layout.name_font_size_ratio,
                active_layout.text_font_size_ratio,
            );
            let info_text = graphics::Text::new(
                graphics::TextFragment::new(info)
                    .scale((viewport_height * 0.02).max(14.0))
                    .font("HostGroteskBoldRegular"),
            );
            let info_dimensions = info_text.dimensions(ctx).unwrap();
            let info_x = offset_x + 12.0;
            let info_y = offset_y + 12.0;
            let info_bg = graphics::Mesh::new_rounded_rectangle(
                ctx,
                graphics::DrawMode::fill(),
                graphics::Rect::new(
                    info_x - 8.0,
                    info_y - 6.0,
                    info_dimensions.w + 16.0,
                    info_dimensions.h + 12.0,
                ),
                6.0,
                graphics::Color::from_rgba(0, 0, 0, 205),
            )?;
            canvas.draw(&info_bg, DrawParam::default());
            canvas.draw(
                &info_text,
                DrawParam::default()
                    .dest([info_x, info_y])
                    .color(graphics::Color::WHITE),
            );
        }

        // Draw dev mode info if enabled
        if self.dev_mode {
            if let Some(dialogue_sequence) = &self.current_dialogue_sequence {
                let current_dialogue = &dialogue_sequence.dialogues[self.current_dialogue_index];
                let dev_info = format!(
                    "DEV MODE - Scale: {:.2} | Offset: ({:.1}, {:.1})",
                    current_dialogue.image_scale,
                    current_dialogue.image_offset_x,
                    current_dialogue.image_offset_y
                );
                let dev_text = graphics::Text::new(dev_info);
                let dev_y = if self.dialogue_layout_dev_mode {
                    100.0
                } else {
                    10.0
                };
                canvas.draw(&dev_text, DrawParam::default().dest([10.0, dev_y]));
            }
        }

        self.draw_bottom_buttons(
            ctx,
            canvas,
            viewport_width,
            viewport_height,
            offset_x,
            offset_y,
        )?;

        if let Some(fade) = self.scene_fade {
            let full_screen_rect = graphics::Mesh::new_rectangle(
                ctx,
                graphics::DrawMode::fill(),
                graphics::Rect::new(offset_x, offset_y, viewport_width, viewport_height),
                // graphics::Color::from_rgba(0, 0, 0, (255.0 * 3.0 * (fade - 0.5 * fade.powf(2.0))) as u8),
                graphics::Color::from_rgba(0, 0, 0, (255.0 * (1.0 - (fade - 1.0).abs())) as u8),
            )?;
            canvas.draw(&full_screen_rect, DrawParam::default());
        }

        // Dialogue history overlay: newest entries at the bottom, Up/Down (or PageUp/PageDown)
        // to scroll, any click / Escape / L to close.
        if self.backlog_open {
            let dim = graphics::Mesh::new_rectangle(
                ctx,
                graphics::DrawMode::fill(),
                graphics::Rect::new(offset_x, offset_y, viewport_width, viewport_height),
                graphics::Color::from_rgba(10, 8, 14, 235),
            )?;
            canvas.draw(&dim, DrawParam::default());

            let title_size = viewport_height * 0.035;
            let entry_size = viewport_height * 0.028;
            let margin_x = offset_x + viewport_width * 0.08;
            let max_w = viewport_width * 0.84;

            let title = graphics::Text::new(
                graphics::TextFragment::new(crate::ui_text::get("history"))
                    .scale(title_size)
                    .font("HostGroteskBoldRegular"),
            );
            canvas.draw(
                &title,
                DrawParam::default().dest([margin_x, offset_y + viewport_height * 0.03]),
            );
            let hint_label = if self.backlog.is_empty() {
                crate::ui_text::get("history_empty")
            } else if self.backlog_scroll > 0 {
                format!(
                    "{} lines up · Up/Down scroll · click to close",
                    self.backlog_scroll
                )
            } else {
                "Up/Down scroll · click to close".to_string()
            };
            let hint = graphics::Text::new(
                graphics::TextFragment::new(hint_label)
                    .scale(entry_size * 0.8)
                    .font("HostGroteskBoldRegular"),
            );
            let hint_w = hint.dimensions(ctx).map(|d| d.w).unwrap_or(0.0);
            canvas.draw(
                &hint,
                DrawParam::default()
                    .dest([
                        offset_x + viewport_width * 0.92 - hint_w,
                        offset_y + viewport_height * 0.035,
                    ])
                    .color(graphics::Color::from_rgba(255, 255, 255, 140)),
            );

            let bottom = offset_y + viewport_height * 0.95;
            let top_limit = offset_y + viewport_height * 0.09;
            let mut y = bottom;
            let end = self.backlog.len().saturating_sub(self.backlog_scroll);
            for (name, text) in self.backlog[..end].iter().rev() {
                let mut entry = graphics::Text::default();
                if !name.is_empty() {
                    entry.add(
                        graphics::TextFragment::new(format!("{}: ", name))
                            .scale(entry_size)
                            .font("HostGroteskBoldRegular")
                            .color(graphics::Color::from_rgba(255, 210, 120, 255)),
                    );
                }
                entry.add(
                    graphics::TextFragment::new(text.as_str())
                        .scale(entry_size)
                        .color(graphics::Color::WHITE),
                );
                entry
                    .set_bounds([max_w, f32::INFINITY])
                    .set_layout(graphics::TextLayout::top_left());
                let entry_h = entry.dimensions(ctx).map(|d| d.h).unwrap_or(entry_size);
                y -= entry_h + entry_size * 0.55;
                if y < top_limit {
                    break;
                }
                canvas.set_premultiplied_text(false);
                canvas.draw(&entry, DrawParam::default().dest([margin_x, y]));
                canvas.set_premultiplied_text(true);
            }
        }

        // Hot-reload parse errors: show the failure prominently instead of silently keeping the
        // stale script (the writer is mid-edit; the old version stays live until the file parses).
        if let Some(error) = &self.script_error {
            let text_size = (viewport_height * 0.025).max(14.0);
            let error_bg = graphics::Mesh::new_rounded_rectangle(
                ctx,
                graphics::DrawMode::fill(),
                graphics::Rect::new(
                    offset_x + 10.0,
                    offset_y + 10.0,
                    viewport_width - 20.0,
                    text_size * 3.4,
                ),
                8.0,
                graphics::Color::new(0.55, 0.05, 0.05, 0.9),
            )?;
            canvas.draw(&error_bg, DrawParam::default());
            let error_text = graphics::Text::new(
                graphics::TextFragment::new(format!(
                    "SCRIPT ERROR (old version still running)\n{}",
                    error
                ))
                .scale(text_size)
                .font("HostGroteskBoldRegular"),
            );
            canvas.draw(
                &error_text,
                DrawParam::default()
                    .dest([offset_x + 24.0, offset_y + 18.0])
                    .color(graphics::Color::new(1.0, 1.0, 1.0, 1.0)),
            );
        }

        Ok(())
    }
}
