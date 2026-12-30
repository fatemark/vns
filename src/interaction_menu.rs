
use ggez::event::MouseButton;
use ggez::graphics::{self, Color, DrawParam, Drawable, Text, TextFragment};
use ggez::input::keyboard::{KeyCode, KeyInput};
use ggez::{Context, GameResult};

use crate::image_cache::ImageCache;
use crate::interactions::{consume_offer, interaction_offers, InteractionOffer};
use crate::locations::active_character_activations;
use crate::player::Player;
use crate::{GameState, GameStateType, Shaders};

pub(crate) struct InteractionMenuState {
    character: String,
    character_image_path: String,
    offers: Vec<InteractionOffer>,
    selected: usize,
    visible_start: usize,
    option_rects: Vec<(usize, graphics::Rect)>,
    requested: Option<GameStateType>,
}

impl InteractionMenuState {
    pub(crate) fn new(player: &Player, character: String) -> Self {
        let outfit = active_character_activations(player)
            .into_iter()
            .find(|activation| activation.character.eq_ignore_ascii_case(&character))
            .and_then(|activation| {
                activation
                    .displayed_characters
                    .into_iter()
                    .find(|(displayed, _)| displayed.eq_ignore_ascii_case(&character))
                    .map(|(_, outfit)| outfit)
            })
            .unwrap_or_else(|| "default".to_string());
        let mut emotion = "neutral".to_string();
        let character_image_path = crate::dialogue::get_character_image_path(
            &character.to_ascii_lowercase(),
            &outfit.to_ascii_lowercase(),
            &mut emotion,
            None,
        );
        Self {
            offers: interaction_offers(player, &character),
            character,
            character_image_path,
            selected: 0,
            visible_start: 0,
            option_rects: Vec::new(),
            requested: None,
        }
    }

    fn choose(&mut self, index: usize, player: &mut Player) {
        let Some(offer) = self.offers.get(index).cloned() else {
            return;
        };
        if matches!(&offer.launch, crate::interactions::DialogueLaunch::Leave) {
            self.requested = Some(GameStateType::World);
            return;
        }
        consume_offer(player, &offer);
        player.active_dialogue = self.character.clone();
        self.requested = Some(GameStateType::DialogueLaunch(offer.launch));
    }

    fn keep_selection_visible(&mut self) {
        const VISIBLE_OFFERS: usize = 5;
        if self.selected < self.visible_start {
            self.visible_start = self.selected;
        } else if self.selected >= self.visible_start + VISIBLE_OFFERS {
            self.visible_start = self.selected + 1 - VISIBLE_OFFERS;
        }
    }
}

impl GameState for InteractionMenuState {
    fn update(&mut self, _ctx: &mut Context, _player: &mut Player) -> GameResult {
        Ok(())
    }

    fn draw(
        &mut self,
        ctx: &mut Context,
        canvas: &mut graphics::Canvas,
        image_cache: &mut ImageCache,
        _player: &mut Player,
        _shaders: &Shaders,
    ) -> GameResult {
        let size = ctx.gfx.window().inner_size();
        let (w, h, ox, oy) = self.get_scaled_dimensions(size.width as f32, size.height as f32);

        // Keep the blurred location visible, matching regular dialogue choices rather than
        // presenting a separate full-screen menu.
        let scrim = graphics::Mesh::new_rectangle(
            ctx,
            graphics::DrawMode::fill(),
            graphics::Rect::new(ox, oy, w, h),
            Color::from_rgba(0, 0, 0, 72),
        )?;
        canvas.draw(&scrim, DrawParam::default());

        // Use the same dialogue portrait assets and height metadata as ordinary conversations.
        // The clicked character stays on the left while topics occupy the right half.
        if let Ok(image) = crate::check_image_cache(image_cache, ctx, &self.character_image_path) {
            let natural_w = image.width() as f32;
            let natural_h = image.height() as f32;
            let height_ratio = crate::dialogue::CHARACTER_HEIGHTS
                .ratio_to_default(&self.character)
                .clamp(0.8, 1.15);
            let height_scale = h * 0.9 * height_ratio / natural_h;
            let width_scale = w * 0.4 / natural_w;
            let scale = height_scale.min(width_scale);
            let drawn_w = natural_w * scale;
            let drawn_h = natural_h * scale;
            canvas.draw(
                image,
                DrawParam::default().scale([scale, scale]).dest([
                    ox + w * 0.035 + (w * 0.38 - drawn_w) * 0.5,
                    oy + h - drawn_h,
                ]),
            );
        }

        let config = crate::game_config::get();
        let theme = &config.presentation.ui_theme;
        let ui_font = config.presentation.stats_font.as_str();
        let display_name = config
            .characters
            .characters
            .iter()
            .find(|definition| definition.id.eq_ignore_ascii_case(&self.character))
            .map(|definition| definition.display_name.as_str())
            .unwrap_or(&self.character);

        self.option_rects.clear();
        let option_w = w * 0.48;
        let option_h = h * 0.072;
        let spacing = h * 0.016;
        let visible_count = self.offers.len().saturating_sub(self.visible_start).min(5);
        let total_height =
            visible_count as f32 * option_h + visible_count.saturating_sub(1) as f32 * spacing;
        let start_y = oy + (h - total_height) * 0.52;

        // Clean header with gold accent rule directly above the choice stack
        let title_y = (start_y - h * 0.095).max(oy + h * 0.10);
        let title = Text::new(
            TextFragment::new(crate::ui_text::format("talk_to", &[("name", display_name)]))
                .scale(h * 0.038)
                .font(ui_font)
                .color(Color::from(theme.accent_color)),
        );
        canvas.draw(
            &title,
            DrawParam::default()
                .dest([ox + w * 0.45 + 1.5, title_y + 2.0])
                .color(Color::new(0.0, 0.0, 0.0, 0.72)),
        );
        canvas.draw(&title, DrawParam::default().dest([ox + w * 0.45, title_y]));
        let rule = graphics::Mesh::new_rectangle(
            ctx,
            graphics::DrawMode::fill(),
            graphics::Rect::new(ox + w * 0.45, title_y + h * 0.052, option_w * 0.45, 2.0),
            Color::new(theme.accent_color[0], theme.accent_color[1], theme.accent_color[2], 0.55),
        )?;
        canvas.draw(&rule, DrawParam::default());

        for (row, (index, offer)) in self
            .offers
            .iter()
            .enumerate()
            .skip(self.visible_start)
            .take(5)
            .enumerate()
        {
            let is_selected = index == self.selected;
            let rect = graphics::Rect::new(
                ox + w * 0.45,
                start_y + row as f32 * (option_h + spacing),
                option_w,
                option_h,
            );
            self.option_rects.push((index, rect));
            crate::interaction::register(format!("interaction:topic_{}", index), rect);

            let rad = (option_h * 0.24).min(14.0);
            crate::ui_draw::draw_soft_shadow(
                ctx,
                canvas,
                rect,
                rad,
                4.0,
                8.0,
                if is_selected { 0.48 } else { 0.30 },
            )?;
            let fill = if is_selected {
                Color::from(theme.card_hover_color)
            } else {
                Color::from(theme.card_color)
            };
            let panel = graphics::Mesh::new_rounded_rectangle(
                ctx,
                graphics::DrawMode::fill(),
                rect,
                rad,
                fill,
            )?;
            canvas.draw(&panel, DrawParam::default());

            let stroke = graphics::Mesh::new_rounded_rectangle(
                ctx,
                graphics::DrawMode::stroke(if is_selected { 2.0 } else { 1.3 }),
                rect,
                rad,
                if is_selected {
                    Color::from(theme.card_hover_border_color)
                } else {
                    Color::from(theme.card_border_color)
                },
            )?;
            canvas.draw(&stroke, DrawParam::default());

            if is_selected {
                let bar = graphics::Mesh::new_rounded_rectangle(
                    ctx,
                    graphics::DrawMode::fill(),
                    graphics::Rect::new(
                        rect.x + 7.0,
                        rect.y + rect.h * 0.22,
                        4.0,
                        rect.h * 0.56,
                    ),
                    2.0,
                    Color::from(theme.accent_color),
                )?;
                canvas.draw(&bar, DrawParam::default());
            }

            let max_text_width = rect.w - w * 0.055;
            let mut display_label = offer.label.trim().trim_matches('"').to_string();
            let text_col = if is_selected {
                Color::from(theme.accent_color)
            } else {
                Color::from(theme.text_primary)
            };
            let font_px = h * 0.029;
            let mut text = Text::new(
                TextFragment::new(&display_label)
                    .scale(font_px)
                    .font(ui_font)
                    .color(text_col),
            );
            if text.dimensions(ctx).map_or(0.0, |dimensions| dimensions.w) > max_text_width {
                while !display_label.is_empty() {
                    display_label.pop();
                    let candidate = format!("{}…", display_label);
                    text = Text::new(
                        TextFragment::new(candidate)
                            .scale(font_px)
                            .font(ui_font)
                            .color(text_col),
                    );
                    if text.dimensions(ctx).map_or(0.0, |dimensions| dimensions.w) <= max_text_width
                    {
                        break;
                    }
                }
            }
            let text_h = text.dimensions(ctx).map_or(0.0, |dimensions| dimensions.h);
            let tx = rect.x + w * 0.022;
            let ty = rect.y + (rect.h - text_h) / 2.0 - 0.8;
            canvas.draw(
                &text,
                DrawParam::default()
                    .dest([tx + 1.0, ty + 1.4])
                    .color(Color::new(0.0, 0.0, 0.0, 0.65)),
            );
            canvas.draw(&text, DrawParam::default().dest([tx, ty]));
        }
        let hint = Text::new(
            TextFragment::new(if self.offers.len() > 5 {
                "Click or Up/Down: more topics   •   Enter: select   •   Esc: leave"
            } else {
                "Click or Enter: select   •   Esc: leave"
            })
            .scale(h * 0.020)
            .font(ui_font)
            .color(Color::from(theme.text_secondary)),
        );
        canvas.draw(
            &hint,
            DrawParam::default().dest([ox + w * 0.45, start_y + total_height + h * 0.032]),
        );
        Ok(())
    }

    fn key_up_event(&mut self, _ctx: &mut Context, _input: KeyInput) -> GameResult {
        Ok(())
    }

    fn key_down_event(
        &mut self,
        _ctx: &mut Context,
        input: KeyInput,
        _repeated: bool,
        player: &mut Player,
    ) -> GameResult {
        match input.keycode {
            Some(KeyCode::Up) if !self.offers.is_empty() => {
                self.selected = self
                    .selected
                    .checked_sub(1)
                    .unwrap_or(self.offers.len() - 1);
                self.keep_selection_visible();
            }
            Some(KeyCode::Down) if !self.offers.is_empty() => {
                self.selected = (self.selected + 1) % self.offers.len();
                self.keep_selection_visible();
            }
            Some(KeyCode::Return) | Some(KeyCode::Space) => self.choose(self.selected, player),
            Some(KeyCode::Escape) => self.requested = Some(GameStateType::World),
            _ => {}
        }
        Ok(())
    }

    fn mouse_button_down_event(
        &mut self,
        _ctx: &mut Context,
        button: MouseButton,
        x: f32,
        y: f32,
        player: &mut Player,
    ) -> GameResult {
        if button == MouseButton::Left {
            if let Some((index, _)) = self
                .option_rects
                .iter()
                .find(|(_, rect)| rect.contains([x, y]))
            {
                self.choose(*index, player);
            }
        }
        Ok(())
    }

    fn mouse_motion_event(
        &mut self,
        _ctx: &mut Context,
        x: f32,
        y: f32,
        _dx: f32,
        _dy: f32,
    ) -> GameResult {
        if let Some((index, _)) = self
            .option_rects
            .iter()
            .find(|(_, rect)| rect.contains([x, y]))
        {
            self.selected = *index;
        }
        Ok(())
    }

    fn text_input_event(&mut self, _ctx: &mut Context, _character: char) -> GameResult {
        Ok(())
    }

    fn next_state(&self) -> Option<GameStateType> {
        self.requested.clone()
    }

    fn traits(&self) -> crate::game_state::ScreenTraits {
        crate::game_state::ScreenTraits {
            shared_background: true,
            location_ambience: true,
            ..Default::default()
        }
    }

    fn label(&self) -> String {
        "interaction_menu".to_string()
    }

}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn menu_portrait_uses_the_clicked_characters_active_outfit() {
        let mut player = crate::player::default_player();
        player.building = "mina_home".to_string();
        player.location = "living_room".to_string();
        player.time = 2;
        player.character_activations.insert(
            (player.building.clone(), player.location.clone()),
            crate::player::CharacterActivation {
                character: "mina".to_string(),
                displayed_characters: vec![("mina".to_string(), "nude".to_string())],
                time: player.time,
                days: None,
                position: None,
            },
        );

        let menu = InteractionMenuState::new(&player, "Mina".to_string());

        assert!(menu
            .character_image_path
            .ends_with("/characters/mina/nude/neutral.webp"));
    }
}
