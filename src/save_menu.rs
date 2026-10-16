use chrono::{Local, TimeZone};
use ggez::event::MouseButton;
use ggez::graphics::{self, Color, DrawParam, Image};
use ggez::input::keyboard::{KeyCode, KeyInput};
use ggez::{Context, GameResult};

use crate::dialogue::SavedDialogue;
use crate::image_cache::ImageCache;
use crate::interaction;
use crate::player::{delete_save, list_saves, sanitize_save_stem, save_game, Player, SaveSummary};
use crate::{
    draw_centralized_text_with_stroke, draw_panel, draw_text_with_stroke, GameState, GameStateType,
    PanelStyle, Shaders, StrokedText, UIChange,
};

fn slot_cols() -> usize {
    crate::game_config::get().presentation.save_grid[0]
}
fn slot_rows() -> usize {
    crate::game_config::get().presentation.save_grid[1]
}
fn slots_per_page() -> usize {
    slot_cols() * slot_rows()
}

struct SaveSlot {
    summary: SaveSummary,
    thumbnail: Option<Image>,
}

// Full-screen save/load browser. Save mode is opened from the dialogue screen with a freshly
// captured thumbnail and the dialogue snapshot to embed; load mode is opened from the main menu
// or the dialogue screen. Selecting a slot in save mode overwrites that file; "New Save" asks
// for a name (same name = same file = overwrite).
pub struct SaveMenuState {
    save_mode: bool,
    slots: Vec<SaveSlot>,
    page: usize,
    // What a save written from this menu should contain.
    dialogue_to_save: Option<SavedDialogue>,
    new_thumbnail_png: Option<Vec<u8>>,
    new_thumbnail_image: Option<Image>,
    // Where Back returns to (dialogue, world, tilemap, or the main menu).
    return_target: GameStateType,
    naming: bool,
    name_input: String,
    pending_delete: Option<usize>,
    status: Option<String>,
    requested_state: Option<GameStateType>,
    dirty: bool,
    hovered: Option<String>,
}

impl SaveMenuState {
    pub fn new(
        ctx: &mut Context,
        save_mode: bool,
        dialogue_to_save: Option<SavedDialogue>,
        new_thumbnail_png: Option<Vec<u8>>,
        return_target: GameStateType,
    ) -> GameResult<SaveMenuState> {
        let slots = list_saves()
            .into_iter()
            .map(|summary| {
                let thumbnail = summary
                    .thumbnail_png
                    .as_ref()
                    .and_then(|bytes| Image::from_bytes(ctx, bytes).ok());
                SaveSlot { summary, thumbnail }
            })
            .collect();
        let new_thumbnail_image = new_thumbnail_png
            .as_ref()
            .and_then(|bytes| Image::from_bytes(ctx, bytes).ok());
        Ok(SaveMenuState {
            save_mode,
            slots,
            page: 0,
            dialogue_to_save,
            new_thumbnail_png,
            new_thumbnail_image,
            return_target,
            naming: false,
            name_input: String::new(),
            pending_delete: None,
            status: None,
            requested_state: None,
            dirty: true,
            hovered: None,
        })
    }

    fn reload_slots(&mut self, ctx: &mut Context) {
        self.slots = list_saves()
            .into_iter()
            .map(|summary| {
                let thumbnail = summary
                    .thumbnail_png
                    .as_ref()
                    .and_then(|bytes| Image::from_bytes(ctx, bytes).ok());
                SaveSlot { summary, thumbnail }
            })
            .collect();
        self.page = self.page.min(self.page_count().saturating_sub(1));
        self.dirty = true;
    }

    fn back_target(&self) -> GameStateType {
        self.return_target.clone()
    }

    // In save mode the first tile is "New Save", shifting the file slots by one.
    fn tile_count(&self) -> usize {
        self.slots.len() + if self.save_mode { 1 } else { 0 }
    }

    fn page_count(&self) -> usize {
        self.tile_count().max(1).div_ceil(slots_per_page())
    }

    fn write_save(&mut self, ctx: &mut Context, player: &Player, file_stem: &str, save_name: &str) {
        let result = save_game(
            player,
            self.dialogue_to_save.clone(),
            file_stem,
            save_name,
            self.new_thumbnail_png.clone(),
        );
        self.status = Some(match result {
            Ok(()) => crate::ui_text::format("saved_status", &[("name", save_name)]),
            Err(error) => crate::ui_text::format("save_failed", &[("error", &error)]),
        });
        self.naming = false;
        self.name_input.clear();
        self.reload_slots(ctx);
    }

    fn confirm_new_save(&mut self, ctx: &mut Context, player: &Player) {
        let name = self.name_input.trim().to_string();
        if name.is_empty() {
            self.status = Some(crate::ui_text::get("save_menu_name_prompt"));
            self.dirty = true;
            return;
        }
        let stem = sanitize_save_stem(&name);
        self.write_save(ctx, player, &stem, &name);
    }

    fn handle_click(&mut self, ctx: &mut Context, id: &str, player: &mut Player) -> GameResult {
        self.dirty = true;
        match id {
            "saves:back" => self.requested_state = Some(self.back_target()),
            "saves:new" if self.save_mode => {
                self.naming = true;
                self.status = None;
            }
            "saves:delete_cancel" => self.pending_delete = None,
            "saves:delete_confirm" => {
                if let Some(index) = self.pending_delete.take() {
                    if let Some(slot) = self.slots.get(index) {
                        let save_name = slot.summary.save_name.clone();
                        match delete_save(&slot.summary.path) {
                            Ok(()) => {
                                self.status = Some(crate::ui_text::format(
                                    "save_menu_deleted",
                                    &[("name", &save_name)],
                                ));
                                self.reload_slots(ctx);
                            }
                            Err(err) => {
                                log::warn!("DELETE SAVE FAILED: {}", err);
                                self.status = Some(crate::ui_text::format(
                                    "save_menu_delete_failed",
                                    &[("name", &save_name)],
                                ));
                            }
                        }
                    }
                }
            }
            "saves:modal_blocker" => {}
            "saves:prev" => self.page = self.page.saturating_sub(1),
            "saves:next" => {
                if self.page + 1 < self.page_count() {
                    self.page += 1;
                }
            }
            _ => {
                if let Some(index) = id
                    .strip_prefix("saves:delete_")
                    .and_then(|n| n.parse::<usize>().ok())
                {
                    if index < self.slots.len() {
                        self.pending_delete = Some(index);
                        self.status = None;
                    }
                    return Ok(());
                }
                if let Some(index) = id
                    .strip_prefix("saves:slot_")
                    .and_then(|n| n.parse::<usize>().ok())
                {
                    if index >= self.slots.len() {
                        return Ok(());
                    }
                    if self.save_mode {
                        // Overwrite the clicked save, keeping its display name.
                        let stem = self.slots[index].summary.file_stem.clone();
                        let name = self.slots[index].summary.save_name.clone();
                        self.write_save(ctx, player, &stem, &name);
                    } else {
                        self.requested_state = Some(GameStateType::LoadSave(
                            self.slots[index].summary.path.clone(),
                        ));
                    }
                }
            }
        }
        Ok(())
    }
}

impl GameState for SaveMenuState {
    fn update(&mut self, _ctx: &mut Context, _player: &mut Player) -> GameResult {
        Ok(())
    }

    fn draw(
        &mut self,
        ctx: &mut Context,
        canvas: &mut graphics::Canvas,
        _image_cache: &mut ImageCache,
        _player: &mut Player,
        _shaders: &Shaders,
    ) -> GameResult {
        self.dirty = false;
        let window_size = ctx.gfx.window().inner_size();
        let (viewport_width, viewport_height, offset_x, offset_y) =
            self.get_scaled_dimensions(window_size.width as f32, window_size.height as f32);
        let scale = viewport_height / 1080.0;

        // Dim whatever is behind (location background from shared elements).
        let backdrop = graphics::Mesh::new_rectangle(
            ctx,
            graphics::DrawMode::fill(),
            graphics::Rect::new(
                0.0,
                0.0,
                window_size.width as f32,
                window_size.height as f32,
            ),
            Color::new(0.05, 0.04, 0.08, 0.90),
        )?;
        canvas.draw(&backdrop, DrawParam::default());

        let title = if self.save_mode {
            &crate::ui_text::get("save_menu_save_title")
        } else {
            &crate::ui_text::get("save_menu_load_title")
        };
        draw_centralized_text_with_stroke(
            ctx,
            canvas,
            title,
            StrokedText::new(
                "HostGroteskBold",
                64.0 * scale,
                Color::WHITE,
                Color::new(0.3, 0.1, 0.3, 1.0),
            ),
            [offset_x + viewport_width / 2.0, offset_y + 40.0 * scale],
        )?;

        // Back button (top left).
        let back_rect = graphics::Rect::new(
            offset_x + 40.0 * scale,
            offset_y + 40.0 * scale,
            180.0 * scale,
            64.0 * scale,
        );
        interaction::register("saves:back", back_rect);
        let back_hovered = self.hovered.as_deref() == Some("saves:back");
        draw_panel(
            ctx,
            canvas,
            back_rect,
            16.0 * scale,
            &PanelStyle::glossy(
                if back_hovered {
                    Color::new(0.45, 0.25, 0.5, 0.95)
                } else {
                    Color::new(0.25, 0.15, 0.3, 0.9)
                },
                Color::new(0.8, 0.6, 0.9, 1.0),
            ),
        )?;
        draw_centralized_text_with_stroke(
            ctx,
            canvas,
            &crate::ui_text::get("save_menu_back"),
            StrokedText::new("HostGroteskBold", 36.0 * scale, Color::WHITE, Color::BLACK),
            [back_rect.x + back_rect.w / 2.0, back_rect.y + 8.0 * scale],
        )?;

        // Slot grid.
        let grid_top = offset_y + 150.0 * scale;
        let margin_x = offset_x + 80.0 * scale;
        let gap = 30.0 * scale;
        let tile_w = (viewport_width - 160.0 * scale - gap * (slot_cols() as f32 - 1.0))
            / slot_cols() as f32;
        let thumb_h = tile_w * 9.0 / 16.0;
        let tile_h = thumb_h + 84.0 * scale;

        let first_tile = self.page * slots_per_page();
        for tile in first_tile..(first_tile + slots_per_page()).min(self.tile_count()) {
            let cell = tile - first_tile;
            let col = cell % slot_cols();
            let row = cell / slot_cols();
            let x = margin_x + col as f32 * (tile_w + gap);
            let y = grid_top + row as f32 * (tile_h + gap);
            let rect = graphics::Rect::new(x, y, tile_w, tile_h);

            // Tile 0 in save mode is "New Save"; every other tile maps to a save file.
            let slot_index = if self.save_mode {
                tile.checked_sub(1)
            } else {
                Some(tile)
            };
            let id = match slot_index {
                None => "saves:new".to_string(),
                Some(i) => format!("saves:slot_{}", i),
            };
            interaction::register(id.clone(), rect);
            let hovered = self.hovered.as_deref() == Some(id.as_str());

            draw_panel(
                ctx,
                canvas,
                rect,
                14.0 * scale,
                &PanelStyle::glossy(
                    if hovered {
                        Color::new(0.4, 0.25, 0.45, 0.95)
                    } else {
                        Color::new(0.18, 0.12, 0.22, 0.92)
                    },
                    Color::new(0.7, 0.5, 0.8, 1.0),
                ),
            )?;

            let thumb_rect = graphics::Rect::new(
                x + 10.0 * scale,
                y + 10.0 * scale,
                tile_w - 20.0 * scale,
                thumb_h - 10.0 * scale,
            );
            match slot_index {
                None => {
                    // New Save tile: show the pending capture as a preview, plus a label.
                    if let Some(preview) = &self.new_thumbnail_image {
                        canvas.draw(
                            preview,
                            DrawParam::default()
                                .dest([thumb_rect.x, thumb_rect.y])
                                .scale([
                                    thumb_rect.w / preview.width() as f32,
                                    thumb_rect.h / preview.height() as f32,
                                ]),
                        );
                    }
                    draw_centralized_text_with_stroke(
                        ctx,
                        canvas,
                        "+ New Save",
                        StrokedText::new(
                            "HostGroteskBold",
                            40.0 * scale,
                            Color::new(0.9, 1.0, 0.9, 1.0),
                            Color::BLACK,
                        ),
                        [x + tile_w / 2.0, y + thumb_h + 14.0 * scale],
                    )?;
                }
                Some(i) => {
                    let slot = &self.slots[i];
                    if let Some(thumbnail) = &slot.thumbnail {
                        canvas.draw(
                            thumbnail,
                            DrawParam::default()
                                .dest([thumb_rect.x, thumb_rect.y])
                                .scale([
                                    thumb_rect.w / thumbnail.width() as f32,
                                    thumb_rect.h / thumbnail.height() as f32,
                                ]),
                        );
                    } else {
                        let placeholder = graphics::Mesh::new_rectangle(
                            ctx,
                            graphics::DrawMode::fill(),
                            thumb_rect,
                            Color::new(0.1, 0.08, 0.14, 1.0),
                        )?;
                        canvas.draw(&placeholder, DrawParam::default());
                        draw_centralized_text_with_stroke(
                            ctx,
                            canvas,
                            &format!("{} / {}", slot.summary.building, slot.summary.location),
                            StrokedText::new(
                                "HostGroteskBoldLight",
                                28.0 * scale,
                                Color::new(0.8, 0.8, 0.85, 1.0),
                                Color::BLACK,
                            ),
                            [
                                thumb_rect.x + thumb_rect.w / 2.0,
                                thumb_rect.y + thumb_rect.h / 2.0 - 14.0 * scale,
                            ],
                        )?;
                    }

                    let when = if slot.summary.timestamp > 0 {
                        Local
                            .timestamp_opt(slot.summary.timestamp as i64, 0)
                            .single()
                            .map(|t| t.format("%b %e, %H:%M").to_string())
                            .unwrap_or_default()
                    } else {
                        String::new()
                    };
                    draw_text_with_stroke(
                        canvas,
                        &slot.summary.save_name,
                        StrokedText {
                            font: "HostGroteskBold",
                            size: 32.0 * scale,
                            stroke: 1.5 * scale,
                            fill: Color::WHITE,
                            outline: Color::BLACK,
                        },
                        [x + 14.0 * scale, y + thumb_h + 10.0 * scale],
                    )?;
                    draw_text_with_stroke(
                        canvas,
                        &when,
                        StrokedText {
                            font: "HostGroteskBoldLight",
                            size: 26.0 * scale,
                            stroke: 1.0 * scale,
                            fill: Color::new(0.75, 0.75, 0.8, 1.0),
                            outline: Color::BLACK,
                        },
                        [x + 14.0 * scale, y + thumb_h + 44.0 * scale],
                    )?;

                    let delete_id = format!("saves:delete_{}", i);
                    let delete_rect = graphics::Rect::new(
                        thumb_rect.x + thumb_rect.w - 116.0 * scale,
                        thumb_rect.y + 10.0 * scale,
                        106.0 * scale,
                        42.0 * scale,
                    );
                    interaction::register(delete_id.clone(), delete_rect);
                    let delete_hovered = self.hovered.as_deref() == Some(delete_id.as_str());
                    draw_panel(
                        ctx,
                        canvas,
                        delete_rect,
                        9.0 * scale,
                        &PanelStyle::glossy(
                            if delete_hovered {
                                Color::new(0.75, 0.12, 0.16, 0.98)
                            } else {
                                Color::new(0.52, 0.08, 0.12, 0.95)
                            },
                            Color::new(1.0, 0.55, 0.58, 1.0),
                        ),
                    )?;
                    draw_centralized_text_with_stroke(
                        ctx,
                        canvas,
                        &crate::ui_text::get("save_menu_delete"),
                        StrokedText::new(
                            "HostGroteskBold",
                            23.0 * scale,
                            Color::WHITE,
                            Color::BLACK,
                        ),
                        [
                            delete_rect.x + delete_rect.w / 2.0,
                            delete_rect.y + 5.0 * scale,
                        ],
                    )?;
                }
            }
        }

        // Pagination.
        if self.page_count() > 1 {
            let nav_y = grid_top + 2.0 * (tile_h + gap) + 10.0 * scale;
            for (id, label, dx) in [("saves:prev", "<", -120.0), ("saves:next", ">", 60.0)] {
                let rect = graphics::Rect::new(
                    offset_x + viewport_width / 2.0 + dx * scale,
                    nav_y,
                    60.0 * scale,
                    50.0 * scale,
                );
                interaction::register(id, rect);
                let hovered = self.hovered.as_deref() == Some(id);
                draw_panel(
                    ctx,
                    canvas,
                    rect,
                    10.0 * scale,
                    &PanelStyle::glossy(
                        if hovered {
                            Color::new(0.45, 0.25, 0.5, 0.95)
                        } else {
                            Color::new(0.25, 0.15, 0.3, 0.9)
                        },
                        Color::new(0.8, 0.6, 0.9, 1.0),
                    ),
                )?;
                draw_centralized_text_with_stroke(
                    ctx,
                    canvas,
                    label,
                    StrokedText::new("HostGroteskBold", 32.0 * scale, Color::WHITE, Color::BLACK),
                    [rect.x + rect.w / 2.0, rect.y + 4.0 * scale],
                )?;
            }
            draw_centralized_text_with_stroke(
                ctx,
                canvas,
                &format!("{} / {}", self.page + 1, self.page_count()),
                StrokedText::new(
                    "HostGroteskBoldLight",
                    30.0 * scale,
                    Color::WHITE,
                    Color::BLACK,
                ),
                [offset_x + viewport_width / 2.0, nav_y + 4.0 * scale],
            )?;
        }

        // Name entry overlay for a new save.
        if self.naming {
            let input_w = 700.0 * scale;
            let input_rect = graphics::Rect::new(
                offset_x + (viewport_width - input_w) / 2.0,
                offset_y + viewport_height / 2.0 - 60.0 * scale,
                input_w,
                120.0 * scale,
            );
            draw_panel(
                ctx,
                canvas,
                input_rect,
                18.0 * scale,
                &PanelStyle::glossy(
                    Color::new(0.12, 0.08, 0.16, 0.98),
                    Color::new(0.9, 0.7, 1.0, 1.0),
                ),
            )?;
            draw_centralized_text_with_stroke(
                ctx,
                canvas,
                "Save name (Enter to confirm, Esc to cancel)",
                StrokedText::new(
                    "HostGroteskBoldLight",
                    26.0 * scale,
                    Color::new(0.8, 0.8, 0.85, 1.0),
                    Color::BLACK,
                ),
                [
                    input_rect.x + input_rect.w / 2.0,
                    input_rect.y + 12.0 * scale,
                ],
            )?;
            draw_centralized_text_with_stroke(
                ctx,
                canvas,
                &format!("{}_", self.name_input),
                StrokedText::new("HostGroteskBold", 40.0 * scale, Color::WHITE, Color::BLACK),
                [
                    input_rect.x + input_rect.w / 2.0,
                    input_rect.y + 52.0 * scale,
                ],
            )?;
        }

        // Confirmation is modal: the full-screen blocker is registered after the grid so a
        // click cannot accidentally load or overwrite a save through the dialog.
        if let Some(index) = self.pending_delete {
            let blocker = graphics::Rect::new(
                0.0,
                0.0,
                window_size.width as f32,
                window_size.height as f32,
            );
            interaction::register("saves:modal_blocker", blocker);
            let shade = graphics::Mesh::new_rectangle(
                ctx,
                graphics::DrawMode::fill(),
                blocker,
                Color::new(0.0, 0.0, 0.0, 0.7),
            )?;
            canvas.draw(&shade, DrawParam::default());

            let dialog_w = 720.0 * scale;
            let dialog_h = 280.0 * scale;
            let dialog_rect = graphics::Rect::new(
                offset_x + (viewport_width - dialog_w) / 2.0,
                offset_y + (viewport_height - dialog_h) / 2.0,
                dialog_w,
                dialog_h,
            );
            draw_panel(
                ctx,
                canvas,
                dialog_rect,
                20.0 * scale,
                &PanelStyle::glossy(
                    Color::new(0.16, 0.09, 0.18, 0.99),
                    Color::new(0.95, 0.55, 0.65, 1.0),
                ),
            )?;
            let save_name = self
                .slots
                .get(index)
                .map(|slot| slot.summary.save_name.as_str())
                .unwrap_or("this save");
            draw_centralized_text_with_stroke(
                ctx,
                canvas,
                &crate::ui_text::get("save_menu_delete_confirm"),
                StrokedText::new("HostGroteskBold", 42.0 * scale, Color::WHITE, Color::BLACK),
                [
                    dialog_rect.x + dialog_rect.w / 2.0,
                    dialog_rect.y + 36.0 * scale,
                ],
            )?;
            draw_centralized_text_with_stroke(
                ctx,
                canvas,
                &format!("\"{}\" cannot be recovered.", save_name),
                StrokedText::new(
                    "HostGroteskBoldLight",
                    28.0 * scale,
                    Color::new(0.9, 0.85, 0.9, 1.0),
                    Color::BLACK,
                ),
                [
                    dialog_rect.x + dialog_rect.w / 2.0,
                    dialog_rect.y + 98.0 * scale,
                ],
            )?;

            for (id, label, x, color, hover_color, border) in [
                (
                    "saves:delete_cancel",
                    &crate::ui_text::get("save_menu_cancel"),
                    dialog_rect.x + 80.0 * scale,
                    Color::new(0.25, 0.18, 0.3, 1.0),
                    Color::new(0.35, 0.28, 0.4, 1.0),
                    Color::new(0.75, 0.65, 0.85, 1.0),
                ),
                (
                    "saves:delete_confirm",
                    &crate::ui_text::get("save_menu_delete"),
                    dialog_rect.x + 390.0 * scale,
                    Color::new(0.62, 0.08, 0.12, 1.0),
                    Color::new(0.75, 0.16, 0.2, 1.0),
                    Color::new(1.0, 0.5, 0.55, 1.0),
                ),
            ] {
                let button_rect = graphics::Rect::new(
                    x,
                    dialog_rect.y + 178.0 * scale,
                    250.0 * scale,
                    64.0 * scale,
                );
                interaction::register(id, button_rect);
                let hovered = self.hovered.as_deref() == Some(id);
                draw_panel(
                    ctx,
                    canvas,
                    button_rect,
                    14.0 * scale,
                    &PanelStyle::glossy(if hovered { hover_color } else { color }, border),
                )?;
                draw_centralized_text_with_stroke(
                    ctx,
                    canvas,
                    label,
                    StrokedText::new("HostGroteskBold", 32.0 * scale, Color::WHITE, Color::BLACK),
                    [
                        button_rect.x + button_rect.w / 2.0,
                        button_rect.y + 9.0 * scale,
                    ],
                )?;
            }
        }

        if let Some(status) = &self.status {
            draw_centralized_text_with_stroke(
                ctx,
                canvas,
                status,
                StrokedText::new(
                    "HostGroteskBold",
                    34.0 * scale,
                    Color::new(0.85, 1.0, 0.85, 1.0),
                    Color::BLACK,
                ),
                [
                    offset_x + viewport_width / 2.0,
                    offset_y + viewport_height - 70.0 * scale,
                ],
            )?;
        }

        if self.slots.is_empty() && !self.save_mode {
            draw_centralized_text_with_stroke(
                ctx,
                canvas,
                &crate::ui_text::get("save_menu_empty"),
                StrokedText::new(
                    "HostGroteskBold",
                    40.0 * scale,
                    Color::new(0.8, 0.8, 0.85, 1.0),
                    Color::BLACK,
                ),
                [
                    offset_x + viewport_width / 2.0,
                    offset_y + viewport_height / 2.0,
                ],
            )?;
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
        let hovered = interaction::hit_test(x, y).filter(|id| id.starts_with("saves:"));
        if hovered != self.hovered {
            self.hovered = hovered;
            self.dirty = true;
        }
        Ok(())
    }

    fn mouse_button_down_event(
        &mut self,
        ctx: &mut Context,
        button: MouseButton,
        x: f32,
        y: f32,
        player: &mut Player,
    ) -> GameResult {
        if button != MouseButton::Left {
            return Ok(());
        }
        // While naming, clicks outside the input cancel it.
        if self.naming {
            self.naming = false;
            self.dirty = true;
            return Ok(());
        }
        if let Some(id) = interaction::hit_test(x, y) {
            if id.starts_with("saves:") {
                return self.handle_click(ctx, &id, player);
            }
        }
        Ok(())
    }

    fn key_up_event(&mut self, _ctx: &mut Context, _input: KeyInput) -> GameResult {
        Ok(())
    }

    fn key_down_event(
        &mut self,
        ctx: &mut Context,
        input: KeyInput,
        _repeated: bool,
        player: &mut Player,
    ) -> GameResult {
        match input.keycode {
            Some(KeyCode::Escape) => {
                if self.pending_delete.is_some() {
                    self.pending_delete = None;
                } else if self.naming {
                    self.naming = false;
                } else {
                    self.requested_state = Some(self.back_target());
                }
                self.dirty = true;
            }
            Some(KeyCode::Return) if self.naming => {
                self.confirm_new_save(ctx, player);
            }
            _ => {}
        }
        Ok(())
    }

    fn text_input_event(&mut self, _ctx: &mut Context, character: char) -> GameResult {
        if !self.naming {
            return Ok(());
        }
        if character == '\r' || character == '\n' {
            return Ok(());
        }
        if character == '\u{8}' || character == '\u{7f}' {
            self.name_input.pop();
        } else if !character.is_control() && self.name_input.len() < 40 {
            self.name_input.push(character);
        }
        self.dirty = true;
        Ok(())
    }

    fn next_state(&self) -> Option<GameStateType> {
        self.requested_state.clone()
    }

    fn traits(&self) -> crate::game_state::ScreenTraits {
        crate::game_state::ScreenTraits {
            shared_background: true,
            ..Default::default()
        }
    }

    fn label(&self) -> String {
        "save_menu".to_string()
    }

    fn request_ui_change(&mut self) -> Option<UIChange> {
        Some(UIChange {
            display_message: None,
            offsets: None,
            sleep_time: None,
            updated_location_building: None,
            play_movie_from_cache: None,
            stop_playing_movie: false,
            dirty: self.dirty,
            music_change: None,
            audio_commands: Vec::new(),
            new_character_position: None,
        })
    }
}
