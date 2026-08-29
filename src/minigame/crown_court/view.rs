//! Board rendering and input for Crown & Court. The table fills the screen with a slim status
//! column on the left; there is no reserved inspection panel. Cards are played by dragging
//! them (or the Harem Queen) onto a row, and clicking any card opens an enlarged centered
//! view with the full description. Layout lives in a 1600x900 logical space that is scaled
//! into the letterboxed viewport, so drawing and hit-testing share geometry.
//!
//! Every themed visual has an optional image override under `resources/ui/crown_court/`
//! (table, row boards, rarity frames, personality/faction/perk icons, per-card art). When a
//! file is missing the drawn placeholder is used, so art can land incrementally.

use std::collections::HashMap;

use ggez::event::MouseButton;
use ggez::graphics::{self, Color, DrawMode, DrawParam, Mesh, Rect, Text, TextFragment};
use ggez::{Context, GameResult};

use super::data::{CrownCourtSettings, Faction, OpponentDef, Perk, Personality, Rarity, Row};
use super::engine::{Engine, MatchResult, Pending, Phase, Side, UnitKind};

const LW: f32 = 1600.0;
const LH: f32 = 900.0;

// Rows keep the exact aspect ratio of the painted row boards (2174x328), so their width
// follows from the row height instead of filling all horizontal space.
const BOARD_X: f32 = 402.0;
const BOARD_W: f32 = 1034.0;
const ROW_H: f32 = 156.0;
const CARD_W: f32 = 98.0;
const CARD_H: f32 = 140.0;
const HAND_CARD_W: f32 = 126.0;
const HAND_CARD_H: f32 = 180.0;
const HAND_Y: f32 = 712.0;
const DRAG_THRESHOLD: f32 = 10.0;

const PASS_BUTTON: Rect = Rect::new(24.0, 322.0, 198.0, 56.0);
const LEADER_RECT: Rect = Rect::new(20.0, 520.0, 100.0, 142.0);
const QUEEN_RECT: Rect = Rect::new(126.0, 520.0, 100.0, 142.0);
const OPP_QUEEN_RECT: Rect = Rect::new(24.0, 150.0, 86.0, 122.0);
const START_BUTTON: Rect = Rect::new(700.0, 386.0, 200.0, 62.0);
const MODAL_CARD: Rect = Rect::new(450.0, 120.0, 360.0, 512.0);
const MODAL_TEXT: Rect = Rect::new(830.0, 120.0, 320.0, 512.0);

pub(super) enum DragSource {
    Hand(usize),
    Queen,
}

pub(super) struct Drag {
    source: DragSource,
    start: (f32, f32),
    pub at: (f32, f32),
    moved: bool,
}

pub(super) enum Modal {
    HandCard(usize),
    Unit(usize),
    PlayerQueen,
    OpponentQueen,
    Leader,
}

#[derive(Default)]
pub(super) struct ViewState {
    pub drag: Option<Drag>,
    pub modal: Option<Modal>,
    pub message: Option<(String, f32)>,
    /// UI-level sound stems (buttons, modal), drained together with engine events.
    pub sfx: Vec<&'static str>,
    time: f32,
}

impl ViewState {
    pub(super) fn tick(&mut self, dt: f32) {
        self.time += dt;
        if let Some((_, remaining)) = &mut self.message {
            *remaining -= dt;
            if *remaining <= 0.0 {
                self.message = None;
            }
        }
    }

    fn notify(&mut self, text: impl Into<String>) {
        self.message = Some((text.into(), 2.6));
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum ClickResult {
    Handled,
    FinishRequested,
}

// ----- geometry ------------------------------------------------------------------------------

fn row_rect(side: Side, row: Row) -> Rect {
    let y = match (side, row) {
        // Each side keeps its Inner Circle close to itself; the two Courts face each other
        // across the center as the public front.
        (Side::Opponent, Row::Inner) => 8.0,
        (Side::Opponent, Row::Court) => 170.0,
        (Side::Player, Row::Court) => 368.0,
        (Side::Player, Row::Inner) => 530.0,
    };
    Rect::new(BOARD_X, y, BOARD_W, ROW_H)
}

fn center_bar() -> Rect {
    Rect::new(BOARD_X, 336.0, BOARD_W, 26.0)
}

/// Cards are centered in their row, so the painted row decorations stay visible at the edges
/// while the row is not yet full.
fn unit_slot(row: Rect, index: usize, count: usize) -> Rect {
    let width = count as f32 * CARD_W + count.saturating_sub(1) as f32 * 8.0;
    let start = row.x + (row.w - width) / 2.0;
    Rect::new(
        start + index as f32 * (CARD_W + 8.0),
        row.y + (ROW_H - CARD_H) / 2.0,
        CARD_W,
        CARD_H,
    )
}

fn unit_slots(engine: &Engine) -> Vec<(usize, Rect)> {
    let mut slots = Vec::new();
    for side in [Side::Opponent, Side::Player] {
        for row in [Row::Court, Row::Inner] {
            let rect = row_rect(side, row);
            let units = engine.row_units(side, row);
            let count = units.len();
            for (position, unit_index) in units.into_iter().enumerate() {
                slots.push((unit_index, unit_slot(rect, position, count)));
            }
        }
    }
    slots
}

fn hand_rects(count: usize) -> Vec<Rect> {
    let spacing = if count as f32 * (HAND_CARD_W + 12.0) > 1480.0 {
        (1480.0 - HAND_CARD_W) / (count.max(2) - 1) as f32
    } else {
        HAND_CARD_W + 12.0
    };
    let width = spacing * count.saturating_sub(1) as f32 + HAND_CARD_W;
    let start = 800.0 - width / 2.0;
    (0..count)
        .map(|index| {
            Rect::new(
                start + index as f32 * spacing,
                HAND_Y,
                HAND_CARD_W,
                HAND_CARD_H,
            )
        })
        .collect()
}

fn contains(rect: Rect, x: f32, y: f32) -> bool {
    x >= rect.x && x <= rect.x + rect.w && y >= rect.y && y <= rect.y + rect.h
}

fn to_logical(viewport: super::MiniGameViewport, x: f32, y: f32) -> (f32, f32) {
    (
        (x - viewport.offset_x) * LW / viewport.width,
        (y - viewport.offset_y) * LH / viewport.height,
    )
}

// ----- palette -------------------------------------------------------------------------------

fn rarity_color(rarity: Rarity) -> Color {
    match rarity {
        Rarity::Common => Color::new(0.62, 0.65, 0.68, 1.0),
        Rarity::Rare => Color::new(0.25, 0.55, 0.95, 1.0),
        Rarity::Epic => Color::new(0.66, 0.35, 0.95, 1.0),
        Rarity::Legendary => Color::new(0.96, 0.68, 0.15, 1.0),
    }
}

fn rarity_asset(rarity: Rarity) -> &'static str {
    match rarity {
        Rarity::Common => "/ui/crown_court/frame_common.png",
        Rarity::Rare => "/ui/crown_court/frame_rare.png",
        Rarity::Epic => "/ui/crown_court/frame_epic.png",
        Rarity::Legendary => "/ui/crown_court/frame_legendary.png",
    }
}

fn personality_color(personality: Personality) -> Color {
    match personality {
        Personality::Heart => Color::new(0.94, 0.38, 0.62, 1.0),
        Personality::Flame => Color::new(0.96, 0.45, 0.14, 1.0),
        Personality::Star => Color::new(0.98, 0.83, 0.30, 1.0),
        Personality::Moon => Color::new(0.55, 0.42, 0.95, 1.0),
    }
}

fn personality_asset(personality: Personality) -> &'static str {
    match personality {
        Personality::Heart => "/ui/crown_court/icons/personality_heart.png",
        Personality::Flame => "/ui/crown_court/icons/personality_flame.png",
        Personality::Star => "/ui/crown_court/icons/personality_star.png",
        Personality::Moon => "/ui/crown_court/icons/personality_moon.png",
    }
}

fn faction_color(faction: Faction) -> Color {
    match faction {
        Faction::Leonis => Color::new(0.79, 0.64, 0.15, 1.0),
        Faction::Draconis => Color::new(0.73, 0.15, 0.15, 1.0),
        Faction::Serpentis => Color::new(0.10, 0.52, 0.29, 1.0),
        Faction::Ursus => Color::new(0.16, 0.35, 0.75, 1.0),
        Faction::Plebeian => Color::new(0.55, 0.42, 0.25, 1.0),
        Faction::Sanctum => Color::new(0.42, 0.20, 0.62, 1.0),
    }
}

fn faction_asset(faction: Faction) -> &'static str {
    match faction {
        Faction::Leonis => "/ui/crown_court/icons/faction_leonis.png",
        Faction::Draconis => "/ui/crown_court/icons/faction_draconis.png",
        Faction::Serpentis => "/ui/crown_court/icons/faction_serpentis.png",
        Faction::Ursus => "/ui/crown_court/icons/faction_ursus.png",
        Faction::Plebeian => "/ui/crown_court/icons/faction_plebeian.png",
        Faction::Sanctum => "/ui/crown_court/icons/faction_sanctum.png",
    }
}

fn perk_visual(perk: &Perk) -> (&'static str, Color) {
    match perk {
        Perk::Protected => (
            "/ui/crown_court/icons/perk_protected.png",
            Color::new(0.35, 0.90, 0.95, 1.0),
        ),
        Perk::Unyielding => (
            "/ui/crown_court/icons/perk_unyielding.png",
            Color::new(0.92, 0.92, 0.92, 1.0),
        ),
        Perk::Persistent { .. } => (
            "/ui/crown_court/icons/perk_persistent.png",
            Color::new(0.45, 0.90, 0.45, 1.0),
        ),
        Perk::Immune { .. } => (
            "/ui/crown_court/icons/perk_immune.png",
            Color::new(0.75, 0.55, 0.98, 1.0),
        ),
    }
}

const GOLD: Color = Color::new(0.95, 0.80, 0.35, 1.0);
const TABLE: Color = Color::new(0.045, 0.065, 0.055, 1.0);
const PANEL: Color = Color::new(0.085, 0.075, 0.055, 1.0);
const ROW_COURT: Color = Color::new(0.125, 0.105, 0.070, 1.0);
const ROW_INNER: Color = Color::new(0.075, 0.095, 0.120, 1.0);
const TEXT_DIM: Color = Color::new(0.72, 0.70, 0.62, 1.0);

/// Serif face registered from presentation.json; every string this minigame draws uses it so
/// the type matches the painted card frames instead of the phone UI grotesk.
const FONT: &str = "CrownSerif";

fn luminance(color: Color) -> f32 {
    0.299 * color.r + 0.587 * color.g + 0.114 * color.b
}

// ----- drawing helpers -----------------------------------------------------------------------

struct Ui {
    vp: super::MiniGameViewport,
}

impl Ui {
    fn sx(&self) -> f32 {
        self.vp.width / LW
    }

    fn sy(&self) -> f32 {
        self.vp.height / LH
    }

    fn rect(&self, rect: Rect) -> Rect {
        Rect::new(
            self.vp.offset_x + rect.x * self.sx(),
            self.vp.offset_y + rect.y * self.sy(),
            rect.w * self.sx(),
            rect.h * self.sy(),
        )
    }

    fn point(&self, x: f32, y: f32) -> [f32; 2] {
        [
            self.vp.offset_x + x * self.sx(),
            self.vp.offset_y + y * self.sy(),
        ]
    }

    fn fill(
        &self,
        ctx: &mut Context,
        canvas: &mut graphics::Canvas,
        rect: Rect,
        radius: f32,
        color: Color,
    ) -> GameResult {
        let mesh = Mesh::new_rounded_rectangle(
            ctx,
            DrawMode::fill(),
            self.rect(rect),
            radius * self.sy(),
            color,
        )?;
        canvas.draw(&mesh, DrawParam::default());
        Ok(())
    }

    fn stroke(
        &self,
        ctx: &mut Context,
        canvas: &mut graphics::Canvas,
        rect: Rect,
        radius: f32,
        width: f32,
        color: Color,
    ) -> GameResult {
        let mesh = Mesh::new_rounded_rectangle(
            ctx,
            DrawMode::stroke(width * self.sy()),
            self.rect(rect),
            radius * self.sy(),
            color,
        )?;
        canvas.draw(&mesh, DrawParam::default());
        Ok(())
    }

    fn circle(
        &self,
        ctx: &mut Context,
        canvas: &mut graphics::Canvas,
        x: f32,
        y: f32,
        radius: f32,
        color: Color,
    ) -> GameResult {
        let mesh = Mesh::new_circle(
            ctx,
            DrawMode::fill(),
            self.point(x, y),
            radius * self.sy(),
            0.4,
            color,
        )?;
        canvas.draw(&mesh, DrawParam::default());
        Ok(())
    }

    /// Stroke-only circle, for medallion-style rings around drawn discs.
    #[allow(clippy::too_many_arguments)]
    fn ring(
        &self,
        ctx: &mut Context,
        canvas: &mut graphics::Canvas,
        x: f32,
        y: f32,
        radius: f32,
        width: f32,
        color: Color,
    ) -> GameResult {
        let mesh = Mesh::new_circle(
            ctx,
            DrawMode::stroke(width * self.sy()),
            self.point(x, y),
            radius * self.sy(),
            0.4,
            color,
        )?;
        canvas.draw(&mesh, DrawParam::default());
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    fn text(
        &self,
        ctx: &mut Context,
        canvas: &mut graphics::Canvas,
        value: &str,
        x: f32,
        y: f32,
        size: f32,
        color: Color,
        centered: bool,
        wrap_width: Option<f32>,
    ) -> GameResult<f32> {
        let mut text = Text::new(
            TextFragment::new(value)
                .color(color)
                .font(FONT)
                .scale(size * self.sy()),
        );
        if let Some(width) = wrap_width {
            text.set_bounds([width * self.sx(), f32::INFINITY]);
        }
        let measured = text.measure(ctx)?;
        let mut point = self.point(x, y);
        if centered {
            point[0] -= measured.x / 2.0;
        }
        // Bright text over the painted table gets a soft drop shadow for depth and contrast;
        // dark ink (numbers on parchment medallions) stays flat like print.
        if luminance(color) > 0.45 {
            let mut shadow = Text::new(
                TextFragment::new(value)
                    .color(Color::new(0.0, 0.0, 0.0, 0.6 * color.a))
                    .font(FONT)
                    .scale(size * self.sy()),
            );
            if let Some(width) = wrap_width {
                shadow.set_bounds([width * self.sx(), f32::INFINITY]);
            }
            let offset = (size * 0.06).clamp(1.0, 2.2) * self.sy();
            canvas.draw(
                &shadow,
                DrawParam::default().dest([point[0] + offset, point[1] + offset]),
            );
        }
        canvas.draw(&text, DrawParam::default().dest(point));
        Ok(measured.y / self.sy())
    }

    /// Text centered on both axes around a point, for numbers in medallions and chips.
    #[allow(clippy::too_many_arguments)]
    fn text_centered(
        &self,
        ctx: &mut Context,
        canvas: &mut graphics::Canvas,
        value: &str,
        cx: f32,
        cy: f32,
        size: f32,
        color: Color,
    ) -> GameResult {
        let text = Text::new(
            TextFragment::new(value)
                .color(color)
                .font(FONT)
                .scale(size * self.sy()),
        );
        let measured = text.measure(ctx)?;
        let point = self.point(cx, cy);
        let dest = [point[0] - measured.x / 2.0, point[1] - measured.y / 2.0];
        if luminance(color) > 0.45 {
            let shadow = Text::new(
                TextFragment::new(value)
                    .color(Color::new(0.0, 0.0, 0.0, 0.6 * color.a))
                    .font(FONT)
                    .scale(size * self.sy()),
            );
            let offset = (size * 0.06).clamp(1.0, 2.2) * self.sy();
            canvas.draw(
                &shadow,
                DrawParam::default().dest([dest[0] + offset, dest[1] + offset]),
            );
        }
        canvas.draw(&text, DrawParam::default().dest(dest));
        Ok(())
    }

    /// Strength numbers: centered, faux-bold (three sub-pixel passes) so the serif digits
    /// carry enough weight to read at hand-card size.
    #[allow(clippy::too_many_arguments)]
    fn number_centered(
        &self,
        ctx: &mut Context,
        canvas: &mut graphics::Canvas,
        value: &str,
        cx: f32,
        cy: f32,
        size: f32,
        color: Color,
    ) -> GameResult {
        self.text_centered(ctx, canvas, value, cx, cy, size, color)?;
        self.text_centered(ctx, canvas, value, cx + 0.5, cy, size, color)?;
        self.text_centered(ctx, canvas, value, cx, cy + 0.5, size, color)?;
        Ok(())
    }

    /// Name text on card plates: centered on both axes, shrunk to fit `max_w`, and drawn
    /// twice with a sub-pixel offset for weight so small cards stay legible.
    #[allow(clippy::too_many_arguments)]
    fn text_fit_centered(
        &self,
        ctx: &mut Context,
        canvas: &mut graphics::Canvas,
        value: &str,
        cx: f32,
        cy: f32,
        size: f32,
        max_w: f32,
        color: Color,
    ) -> GameResult {
        let probe = Text::new(TextFragment::new(value).font(FONT).scale(size * self.sy()));
        let measured = probe.measure(ctx)?;
        let mut size = size;
        let max_px = max_w * self.sx();
        if measured.x > max_px && measured.x > 0.0 {
            size *= max_px / measured.x;
        }
        self.text_centered(ctx, canvas, value, cx, cy, size, color)?;
        self.text_centered(ctx, canvas, value, cx + 0.5, cy, size, color)?;
        Ok(())
    }
}

pub(super) type ImageCacheMap = HashMap<String, Option<graphics::Image>>;

/// Lazily loaded images by resource path; `None` caches a missing file so drawn placeholders
/// render without retrying every frame.
fn image_at<'a>(
    images: &'a mut ImageCacheMap,
    ctx: &mut Context,
    path: &str,
) -> Option<&'a graphics::Image> {
    images
        .entry(path.to_string())
        .or_insert_with(|| graphics::Image::from_path(ctx, path).ok())
        .as_ref()
}

fn draw_image_stretch(
    images: &mut ImageCacheMap,
    ctx: &mut Context,
    canvas: &mut graphics::Canvas,
    ui: &Ui,
    rect: Rect,
    path: &str,
) -> bool {
    if let Some(image) = image_at(images, ctx, path) {
        let target = ui.rect(rect);
        canvas.draw(
            image,
            DrawParam::default().dest([target.x, target.y]).scale([
                target.w / image.width() as f32,
                target.h / image.height() as f32,
            ]),
        );
        true
    } else {
        false
    }
}

/// The largest rect of `aspect` (w/h) that fits inside `rect`, centered — images drawn into it
/// keep their proportions instead of being stretched.
fn fit_rect(rect: Rect, aspect: f32) -> Rect {
    let (w, h) = if rect.w / rect.h > aspect {
        (rect.h * aspect, rect.h)
    } else {
        (rect.w, rect.w / aspect)
    };
    Rect::new(
        rect.x + (rect.w - w) / 2.0,
        rect.y + (rect.h - h) / 2.0,
        w,
        h,
    )
}

/// Contain-fit: the whole image, aspect preserved, centered in `rect`.
fn draw_image_fit(
    images: &mut ImageCacheMap,
    ctx: &mut Context,
    canvas: &mut graphics::Canvas,
    ui: &Ui,
    rect: Rect,
    path: &str,
) -> bool {
    if let Some(image) = image_at(images, ctx, path) {
        let aspect = image.width() as f32 / image.height() as f32;
        let target = ui.rect(fit_rect(rect, aspect));
        canvas.draw(
            image,
            DrawParam::default().dest([target.x, target.y]).scale([
                target.w / image.width() as f32,
                target.h / image.height() as f32,
            ]),
        );
        true
    } else {
        false
    }
}

/// Cover-crop: fills `rect` completely, cropping the overflow instead of stretching.
/// `v_bias` picks the kept vertical band (0 = top, 0.5 = center) — portraits keep faces by
/// biasing toward the top.
fn draw_image_cover(
    images: &mut ImageCacheMap,
    ctx: &mut Context,
    canvas: &mut graphics::Canvas,
    ui: &Ui,
    rect: Rect,
    path: &str,
    v_bias: f32,
) -> bool {
    if let Some(image) = image_at(images, ctx, path) {
        let (iw, ih) = (image.width() as f32, image.height() as f32);
        let target = ui.rect(rect);
        let scale = (target.w / iw).max(target.h / ih);
        let src_w = target.w / (iw * scale);
        let src_h = target.h / (ih * scale);
        let src = Rect::new((1.0 - src_w) / 2.0, (1.0 - src_h) * v_bias, src_w, src_h);
        canvas.draw(
            image,
            DrawParam::default()
                .src(src)
                .dest([target.x, target.y])
                .scale([target.w / (iw * src_w), target.h / (ih * src_h)]),
        );
        true
    } else {
        false
    }
}

/// Visible-glyph box of each icon file (normalized src rect), measured from the alpha channel.
/// Icons ship with different amounts of transparent padding; cropping to the glyph lets the
/// renderer center and size them by what the player actually sees.
fn icon_content(path: &str) -> Rect {
    match path {
        "/ui/crown_court/icons/personality_heart.png" => Rect::new(0.001, 0.035, 0.996, 0.922),
        "/ui/crown_court/icons/personality_flame.png" => Rect::new(0.151, 0.004, 0.701, 0.991),
        "/ui/crown_court/icons/personality_moon.png" => Rect::new(0.041, 0.005, 0.917, 0.991),
        "/ui/crown_court/icons/personality_star.png" => Rect::new(0.000, 0.016, 0.997, 0.964),
        "/ui/crown_court/icons/faction_leonis.png" => Rect::new(0.106, 0.002, 0.790, 0.996),
        "/ui/crown_court/icons/faction_draconis.png" => Rect::new(0.113, 0.005, 0.773, 0.992),
        "/ui/crown_court/icons/faction_serpentis.png" => Rect::new(0.109, 0.002, 0.781, 0.995),
        "/ui/crown_court/icons/faction_ursus.png" => Rect::new(0.109, 0.003, 0.780, 0.996),
        "/ui/crown_court/icons/faction_plebeian.png" => Rect::new(0.116, 0.003, 0.766, 0.994),
        "/ui/crown_court/icons/faction_sanctum.png" => Rect::new(0.116, 0.004, 0.767, 0.995),
        _ => Rect::new(0.0, 0.0, 1.0, 1.0),
    }
}

/// Draws an icon's visible glyph contain-fitted into a box centered on (cx, cy) — never
/// stretched, and centered by the glyph rather than the file.
#[allow(clippy::too_many_arguments)]
fn draw_icon(
    images: &mut ImageCacheMap,
    ctx: &mut Context,
    canvas: &mut graphics::Canvas,
    ui: &Ui,
    cx: f32,
    cy: f32,
    box_w: f32,
    box_h: f32,
    path: &str,
) -> bool {
    if let Some(image) = image_at(images, ctx, path) {
        let content = icon_content(path);
        let (iw, ih) = (
            image.width() as f32 * content.w,
            image.height() as f32 * content.h,
        );
        let aspect = iw / ih;
        let (w, h) = if box_w / box_h > aspect {
            (box_h * aspect, box_h)
        } else {
            (box_w, box_w / aspect)
        };
        let target = ui.rect(Rect::new(cx - w / 2.0, cy - h / 2.0, w, h));
        canvas.draw(
            image,
            DrawParam::default()
                .src(content)
                .dest([target.x, target.y])
                .scale([target.w / iw, target.h / ih]),
        );
        true
    } else {
        false
    }
}

// ----- card visuals --------------------------------------------------------------------------

/// Card layout anchors as fractions of the card rect, measured from the painted frames:
/// corner medallions up top (strength left, personality right) and a parchment name plate
/// below. Each frame is measured individually because the sets differ slightly.
const ART_WINDOW: (f32, f32, f32, f32) = (0.055, 0.03, 0.89, 0.70);
/// Below this width the painted medallions are too small to hold a number, so a drawn badge
/// overlays the frame corner instead.
const MEDALLION_MIN_CARD_W: f32 = 110.0;

struct FrameAnchors {
    /// Strength medallion center (fractions of card width/height) and radius (of width).
    left: (f32, f32),
    left_r: f32,
    /// Personality medallion center and radius — measured separately because several frames
    /// paint the two corners at slightly different positions and sizes.
    right: (f32, f32),
    right_r: f32,
    /// Vertical center of the name plate, as a fraction of card height.
    name_cy: f32,
}

/// Measured per frame image (largest circle inscribed in each corner's light parchment area,
/// via distance transform); the fallback values fit the drawn placeholder card too.
fn frame_anchors(frame_asset: &str) -> FrameAnchors {
    let (left, left_r, right, right_r, name_cy) = match frame_asset {
        "/ui/crown_court/frame_common.png" => {
            ((0.1241, 0.0781), 0.0730, (0.8759, 0.0767), 0.0726, 0.836)
        }
        "/ui/crown_court/frame_rare.png" => {
            ((0.1241, 0.0796), 0.0639, (0.8739, 0.0796), 0.0608, 0.840)
        }
        "/ui/crown_court/frame_epic.png" => {
            ((0.1360, 0.0900), 0.0712, (0.8611, 0.0900), 0.0704, 0.845)
        }
        "/ui/crown_court/frame_legendary.png" => {
            ((0.1302, 0.0854), 0.0687, (0.8631, 0.0854), 0.0676, 0.856)
        }
        "/ui/crown_court/frame_harem_queen.png" => {
            ((0.1280, 0.0886), 0.0665, (0.8730, 0.0886), 0.0664, 0.842)
        }
        "/ui/crown_court/frame_leader.png" => {
            ((0.1282, 0.0901), 0.0651, (0.8689, 0.0901), 0.0651, 0.842)
        }
        _ => ((0.124, 0.081), 0.066, (0.876, 0.081), 0.066, 0.852),
    };
    FrameAnchors {
        left,
        left_r,
        right,
        right_r,
        name_cy,
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Tone {
    Normal,
    Boosted,
    Weakened,
}

impl Tone {
    /// Ink colors for numbers written on parchment — muted, "dipped quill" shades that sit in
    /// the painted style instead of neon UI green/red.
    fn ink(self) -> Color {
        match self {
            Self::Normal => Color::new(0.14, 0.10, 0.06, 1.0),
            Self::Boosted => Color::new(0.07, 0.34, 0.13, 1.0),
            Self::Weakened => Color::new(0.55, 0.10, 0.08, 1.0),
        }
    }
}

struct CardVisual<'a> {
    name: &'a str,
    /// Preferred art path, then fallback path; both optional files.
    art: [String; 2],
    frame_asset: &'static str,
    frame: Color,
    strength: Option<i32>,
    tone: Tone,
    personality: Option<Personality>,
    faction: Option<Faction>,
    perks: &'a [Perk],
    protected_active: bool,
    disabled: bool,
    border: Option<Color>,
}

fn character_art(card: &super::data::CardDef) -> [String; 2] {
    [
        format!("/ui/crown_court/card_art/{}.png", card.id),
        format!("/phone_ui/calling/icons/{}.png", card.portrait),
    ]
}

fn queen_art(queen: &super::data::QueenDef) -> [String; 2] {
    [
        format!("/ui/crown_court/card_art/{}.png", queen.id),
        format!("/phone_ui/calling/icons/{}.png", queen.portrait),
    ]
}

#[allow(clippy::too_many_arguments)]
fn draw_card(
    ctx: &mut Context,
    canvas: &mut graphics::Canvas,
    ui: &Ui,
    images: &mut ImageCacheMap,
    rect: Rect,
    visual: &CardVisual<'_>,
) -> GameResult {
    // The frame is never stretched off-aspect: the card shrinks (sub-pixel) to the frame's
    // proportions and every anchor below uses the fitted rect so overlays stay aligned.
    let rect = match image_at(images, ctx, visual.frame_asset) {
        Some(image) => fit_rect(rect, image.width() as f32 / image.height() as f32),
        None => rect,
    };
    let large = rect.w >= MEDALLION_MIN_CARD_W;
    let has_frame = image_at(images, ctx, visual.frame_asset).is_some();
    let anchors = frame_anchors(visual.frame_asset);

    if has_frame {
        // Art sits behind the frame; the opaque ornament and plate crop it naturally.
        let art = Rect::new(
            rect.x + rect.w * ART_WINDOW.0,
            rect.y + rect.h * ART_WINDOW.1,
            rect.w * ART_WINDOW.2,
            rect.h * ART_WINDOW.3,
        );
        let drew = draw_image_cover(images, ctx, canvas, ui, art, &visual.art[0], 0.35)
            || draw_image_cover(images, ctx, canvas, ui, art, &visual.art[1], 0.35);
        if !drew {
            ui.fill(ctx, canvas, art, 5.0, Color::new(0.16, 0.16, 0.19, 1.0))?;
            ui.circle(
                ctx,
                canvas,
                art.x + art.w / 2.0,
                art.y + art.h * 0.45,
                art.w * 0.2,
                Color::new(0.30, 0.30, 0.34, 1.0),
            )?;
        }
        draw_image_stretch(images, ctx, canvas, ui, rect, visual.frame_asset);
    } else {
        ui.fill(ctx, canvas, rect, 7.0, Color::new(0.10, 0.10, 0.11, 1.0))?;
        let art = Rect::new(rect.x + 3.0, rect.y + 3.0, rect.w - 6.0, rect.h * 0.72);
        let drew = draw_image_cover(images, ctx, canvas, ui, art, &visual.art[0], 0.35)
            || draw_image_cover(images, ctx, canvas, ui, art, &visual.art[1], 0.35);
        if !drew {
            ui.fill(ctx, canvas, art, 5.0, Color::new(0.16, 0.16, 0.19, 1.0))?;
            ui.circle(
                ctx,
                canvas,
                art.x + art.w / 2.0,
                art.y + art.h * 0.45,
                art.w * 0.2,
                Color::new(0.30, 0.30, 0.34, 1.0),
            )?;
        }
        // Placeholder name plate tinted by faction.
        let strip = Rect::new(
            rect.x + 3.0,
            rect.y + rect.h * 0.755,
            rect.w - 6.0,
            rect.h * 0.20,
        );
        let mut strip_color = visual
            .faction
            .map(faction_color)
            .unwrap_or(Color::new(0.25, 0.23, 0.20, 1.0));
        strip_color.a = 0.85;
        ui.fill(ctx, canvas, strip, 4.0, strip_color)?;
        ui.stroke(ctx, canvas, rect, 7.0, 2.4, visual.frame)?;
    }

    if let Some(border) = visual.border {
        let glow = Rect::new(rect.x - 3.0, rect.y - 3.0, rect.w + 6.0, rect.h + 6.0);
        ui.stroke(ctx, canvas, glow, 9.0, 3.0, border)?;
    }

    // Name centered on the plate; larger and doubled for weight so small cards stay clear.
    let name_color = if has_frame {
        Color::new(0.07, 0.05, 0.03, 1.0)
    } else {
        Color::WHITE
    };
    let name_size = (rect.h * 0.07).clamp(11.0, 30.0);
    ui.text_fit_centered(
        ctx,
        canvas,
        visual.name,
        rect.x + rect.w / 2.0,
        rect.y + rect.h * anchors.name_cy,
        name_size,
        rect.w * 0.72,
        name_color,
    )?;

    // Strength: inked into the painted medallion when it is big enough, otherwise a drawn
    // parchment badge styled to match the medallions.
    if let Some(strength) = visual.strength {
        let two_digits = strength.abs() >= 10;
        if has_frame && large {
            let radius = rect.w * anchors.left_r;
            let size = radius * if two_digits { 1.7 } else { 2.1 };
            ui.number_centered(
                ctx,
                canvas,
                &strength.to_string(),
                rect.x + rect.w * anchors.left.0,
                rect.y + rect.h * anchors.left.1,
                size,
                visual.tone.ink(),
            )?;
        } else {
            let radius = (rect.w * 0.17).clamp(11.0, 24.0);
            let (cx, cy) = (rect.x + radius + 3.0, rect.y + radius + 3.0);
            ui.circle(
                ctx,
                canvas,
                cx,
                cy,
                radius,
                Color::new(0.90, 0.84, 0.70, 1.0),
            )?;
            ui.ring(
                ctx,
                canvas,
                cx,
                cy,
                radius,
                2.0,
                Color::new(0.24, 0.17, 0.10, 0.95),
            )?;
            ui.number_centered(
                ctx,
                canvas,
                &strength.to_string(),
                cx,
                cy,
                radius * if two_digits { 1.25 } else { 1.55 },
                visual.tone.ink(),
            )?;
        }
    }

    // Personality gem centered in the right medallion (or a top-right badge on small cards);
    // the glyph is bbox-cropped so it sits truly centered in the painted circle.
    if let Some(personality) = visual.personality {
        let (box_side, cx, cy) = if has_frame && large {
            (
                rect.w * anchors.right_r * 2.0 * 0.86,
                rect.x + rect.w * anchors.right.0,
                rect.y + rect.h * anchors.right.1,
            )
        } else {
            let side = (rect.w * 0.22).clamp(12.0, 26.0);
            let (cx, cy) = (
                rect.x + rect.w - side / 2.0 - 4.0,
                rect.y + side / 2.0 + 4.0,
            );
            ui.circle(
                ctx,
                canvas,
                cx,
                cy,
                side * 0.62,
                Color::new(0.0, 0.0, 0.0, 0.55),
            )?;
            (side, cx, cy)
        };
        if !draw_icon(
            images,
            ctx,
            canvas,
            ui,
            cx,
            cy,
            box_side,
            box_side,
            personality_asset(personality),
        ) {
            ui.circle(
                ctx,
                canvas,
                cx,
                cy,
                box_side * 0.4,
                personality_color(personality),
            )?;
        }
    }

    // Faction crest, large on the right above the name plate — the crests carry the most
    // detailed art on the card, so they get real estate instead of badge size.
    let badge_line_y = rect.y + rect.h * 0.645;
    if let Some(faction) = visual.faction {
        let crest_h = rect.w * 0.30;
        let (cx, cy) = (rect.x + rect.w * 0.82, rect.y + rect.h * 0.615);
        if !draw_icon(
            images,
            ctx,
            canvas,
            ui,
            cx,
            cy,
            crest_h,
            crest_h,
            faction_asset(faction),
        ) {
            let side = crest_h * 0.78;
            ui.fill(
                ctx,
                canvas,
                Rect::new(cx - side / 2.0, cy - crest_h / 2.0, side, crest_h),
                3.0,
                faction_color(faction),
            )?;
        }
    }

    // Perk badges in a row just above the plate.
    let badge = (rect.w * 0.12).clamp(9.0, 34.0);
    let mut badge_x = rect.x + rect.w * 0.085;
    let badge_y = badge_line_y;
    for perk in visual.perks {
        // The Protected badge reflects the live charge on board cards.
        if matches!(perk, Perk::Protected) && !visual.protected_active {
            continue;
        }
        let (asset, color) = perk_visual(perk);
        let slot = Rect::new(badge_x, badge_y, badge, badge);
        if !draw_icon(
            images,
            ctx,
            canvas,
            ui,
            slot.x + badge / 2.0,
            slot.y + badge / 2.0,
            badge,
            badge,
            asset,
        ) {
            ui.fill(ctx, canvas, slot, 3.0, Color::new(0.0, 0.0, 0.0, 0.75))?;
            ui.fill(
                ctx,
                canvas,
                Rect::new(slot.x + 2.5, slot.y + 2.5, slot.w - 5.0, slot.h - 5.0),
                2.0,
                color,
            )?;
        }
        badge_x += badge + 3.0;
    }

    if visual.disabled {
        let mut shade = Color::BLACK;
        shade.a = 0.55;
        ui.fill(ctx, canvas, rect, 7.0, shade)?;
        let silenced_side = rect.w * 0.44;
        if !draw_icon(
            images,
            ctx,
            canvas,
            ui,
            rect.x + rect.w * 0.5,
            rect.y + rect.h * 0.34 + silenced_side / 2.0,
            silenced_side,
            silenced_side,
            "/ui/crown_court/icons/status_silenced.png",
        ) {
            ui.text(
                ctx,
                canvas,
                "SILENCED",
                rect.x + rect.w / 2.0,
                rect.y + rect.h * 0.42,
                (rect.w * 0.16).min(14.0),
                Color::new(0.95, 0.35, 0.30, 1.0),
                true,
                None,
            )?;
        }
    }
    Ok(())
}

fn unit_visual<'a>(engine: &'a Engine, index: usize) -> CardVisual<'a> {
    let unit = &engine.units[index];
    let effective = engine.effective(index);
    let printed = engine.unit_printed(unit);
    let tone = match effective.cmp(&printed) {
        std::cmp::Ordering::Greater => Tone::Boosted,
        std::cmp::Ordering::Less => Tone::Weakened,
        std::cmp::Ordering::Equal => Tone::Normal,
    };
    match unit.kind {
        UnitKind::Character(card) => {
            let card = &engine.db.cards[card];
            CardVisual {
                name: &card.name,
                art: character_art(card),
                frame_asset: rarity_asset(card.rarity),
                frame: rarity_color(card.rarity),
                strength: Some(effective),
                tone,
                personality: Some(card.personality),
                faction: Some(card.faction),
                perks: &card.perks,
                protected_active: unit.protected,
                disabled: unit.disabled,
                border: None,
            }
        }
        UnitKind::Queen(queen) => {
            let queen = &engine.db.queens[queen];
            CardVisual {
                name: &queen.name,
                art: queen_art(queen),
                frame_asset: "/ui/crown_court/frame_harem_queen.png",
                frame: GOLD,
                strength: Some(effective),
                tone,
                personality: Some(queen.personality),
                faction: Some(queen.faction),
                perks: &queen.perks,
                protected_active: unit.protected,
                disabled: unit.disabled,
                border: None,
            }
        }
    }
}

fn card_def_visual<'a>(
    engine: &'a Engine,
    card_index: usize,
    border: Option<Color>,
) -> CardVisual<'a> {
    let card = &engine.db.cards[card_index];
    CardVisual {
        name: &card.name,
        art: character_art(card),
        frame_asset: rarity_asset(card.rarity),
        frame: rarity_color(card.rarity),
        strength: Some(card.strength),
        tone: Tone::Normal,
        personality: Some(card.personality),
        faction: Some(card.faction),
        perks: &card.perks,
        protected_active: card
            .perks
            .iter()
            .any(|perk| matches!(perk, Perk::Protected)),
        disabled: false,
        border,
    }
}

fn queen_visual<'a>(queen: &'a super::data::QueenDef, border: Option<Color>) -> CardVisual<'a> {
    CardVisual {
        name: &queen.name,
        art: queen_art(queen),
        frame_asset: "/ui/crown_court/frame_harem_queen.png",
        frame: GOLD,
        strength: Some(queen.strength),
        tone: Tone::Normal,
        personality: Some(queen.personality),
        faction: Some(queen.faction),
        perks: &queen.perks,
        protected_active: queen
            .perks
            .iter()
            .any(|perk| matches!(perk, Perk::Protected)),
        disabled: false,
        border,
    }
}

fn leader_visual<'a>(db: &'a CrownCourtSettings, border: Option<Color>) -> CardVisual<'a> {
    CardVisual {
        name: &db.leader.name,
        art: [
            "/ui/crown_court/card_art/leader.png".to_string(),
            format!("/phone_ui/calling/icons/{}.png", db.leader.portrait),
        ],
        frame_asset: "/ui/crown_court/frame_leader.png",
        frame: GOLD,
        strength: None,
        tone: Tone::Normal,
        personality: None,
        faction: None,
        perks: &[],
        protected_active: false,
        disabled: false,
        border,
    }
}

// ----- modal ---------------------------------------------------------------------------------

fn modal_lines(engine: &Engine, db: &CrownCourtSettings, modal: &Modal) -> Vec<(String, Color)> {
    let mut lines: Vec<(String, Color)> = Vec::new();
    let mut character = |card: &super::data::CardDef| {
        lines.push((format!("{} — {}", card.name, card.title), GOLD));
        lines.push((
            format!(
                "{} | {} | {} | Prestige {}",
                card.rarity.label(),
                card.faction.label(),
                card.personality.label(),
                card.prestige
            ),
            TEXT_DIM,
        ));
        if let Some(row) = card.preferred_row {
            let bonus = if card.row_bonus > 0 {
                format!(" (+{} when deployed there)", card.row_bonus)
            } else {
                String::new()
            };
            lines.push((format!("Prefers the {}{}", row.label(), bonus), TEXT_DIM));
        }
        if let Some(ability) = &card.ability {
            lines.push((ability.describe(), Color::WHITE));
        }
        for perk in &card.perks {
            lines.push((perk.describe(), Color::new(0.65, 0.85, 0.95, 1.0)));
        }
    };

    match modal {
        Modal::HandCard(index) => {
            if let Some(card_index) = engine.side(Side::Player).hand.get(*index) {
                character(&engine.db.cards[*card_index]);
                lines.push((String::new(), TEXT_DIM));
                lines.push((
                    "Drag this card onto one of your rows to play it.".into(),
                    TEXT_DIM,
                ));
            }
        }
        Modal::Unit(index) => {
            let unit = &engine.units[*index];
            match unit.kind {
                UnitKind::Character(card_index) => character(&engine.db.cards[card_index]),
                UnitKind::Queen(queen_index) => {
                    let queen = &engine.db.queens[queen_index];
                    lines.push((format!("{} — {}", queen.name, queen.title), GOLD));
                    lines.push((
                        format!(
                            "Harem Queen | {} | {}",
                            queen.faction.label(),
                            queen.personality.label()
                        ),
                        TEXT_DIM,
                    ));
                    lines.push((queen.presence.describe(), Color::WHITE));
                    for perk in &queen.perks {
                        lines.push((perk.describe(), Color::new(0.65, 0.85, 0.95, 1.0)));
                    }
                }
            }
            if unit.disabled {
                lines.push((
                    "Ability disabled this round.".into(),
                    Color::new(0.95, 0.4, 0.35, 1.0),
                ));
            }
            if unit.protected {
                lines.push((
                    "Protected is active.".into(),
                    Color::new(0.35, 0.9, 0.95, 1.0),
                ));
            }
            lines.push((
                format!("Current strength: {}", engine.effective(*index)),
                GOLD,
            ));
            for (source, value) in engine.breakdown(*index) {
                lines.push((format!("  {:+}  {}", value, source), TEXT_DIM));
            }
        }
        Modal::PlayerQueen | Modal::OpponentQueen => {
            let side = if matches!(modal, Modal::PlayerQueen) {
                Side::Player
            } else {
                Side::Opponent
            };
            if let Some(queen_index) = engine.side(side).queen {
                let queen = &engine.db.queens[queen_index];
                lines.push((format!("{} — {}", queen.name, queen.title), GOLD));
                lines.push((
                    format!(
                        "Harem Queen | {} | {}",
                        queen.faction.label(),
                        queen.personality.label()
                    ),
                    TEXT_DIM,
                ));
                lines.push((queen.presence.describe(), Color::WHITE));
                for perk in &queen.perks {
                    lines.push((perk.describe(), Color::new(0.65, 0.85, 0.95, 1.0)));
                }
                lines.push((String::new(), TEXT_DIM));
                if side == Side::Player {
                    lines.push((
                        "Deployable once per match, after you play two characters. Drag her onto a row.".into(),
                        TEXT_DIM,
                    ));
                }
            }
        }
        Modal::Leader => {
            let leader = &db.leader;
            lines.push((format!("{} — {}", leader.name, leader.title), GOLD));
            lines.push(("Leader".into(), TEXT_DIM));
            lines.push((leader.kind.passive_text().into(), Color::WHITE));
            lines.push((leader.kind.active_text().into(), Color::WHITE));
        }
    }
    lines
}

fn modal_visual<'a>(
    engine: &'a Engine,
    db: &'a CrownCourtSettings,
    modal: &Modal,
) -> Option<CardVisual<'a>> {
    match modal {
        Modal::HandCard(index) => engine
            .side(Side::Player)
            .hand
            .get(*index)
            .map(|card_index| card_def_visual(engine, *card_index, None)),
        Modal::Unit(index) => Some(unit_visual(engine, *index)),
        Modal::PlayerQueen => engine
            .side(Side::Player)
            .queen
            .map(|queen| queen_visual(&db.queens[queen], None)),
        Modal::OpponentQueen => engine
            .side(Side::Opponent)
            .queen
            .map(|queen| queen_visual(&db.queens[queen], None)),
        Modal::Leader => Some(leader_visual(db, None)),
    }
}

fn draw_modal(
    ctx: &mut Context,
    canvas: &mut graphics::Canvas,
    ui: &Ui,
    engine: &Engine,
    db: &CrownCourtSettings,
    images: &mut ImageCacheMap,
    modal: &Modal,
) -> GameResult {
    let mut shade = Color::BLACK;
    shade.a = 0.78;
    ui.fill(ctx, canvas, Rect::new(0.0, 0.0, LW, LH), 0.0, shade)?;

    if let Some(visual) = modal_visual(engine, db, modal) {
        draw_card(ctx, canvas, ui, images, MODAL_CARD, &visual)?;
    }
    ui.fill(ctx, canvas, MODAL_TEXT, 10.0, PANEL)?;
    ui.stroke(
        ctx,
        canvas,
        MODAL_TEXT,
        10.0,
        1.5,
        Color::new(0.35, 0.30, 0.18, 1.0),
    )?;
    let mut y = MODAL_TEXT.y + 16.0;
    for (line, color) in modal_lines(engine, db, modal) {
        if line.is_empty() {
            y += 10.0;
            continue;
        }
        let height = ui.text(
            ctx,
            canvas,
            &line,
            MODAL_TEXT.x + 16.0,
            y,
            19.0,
            color,
            false,
            Some(MODAL_TEXT.w - 32.0),
        )?;
        y += height + 7.0;
        if y > MODAL_TEXT.y + MODAL_TEXT.h - 24.0 {
            break;
        }
    }
    ui.text(
        ctx,
        canvas,
        "Click anywhere to close",
        800.0,
        MODAL_CARD.y + MODAL_CARD.h + 26.0,
        20.0,
        TEXT_DIM,
        true,
        None,
    )?;
    Ok(())
}

// ----- main draw -----------------------------------------------------------------------------

#[allow(clippy::too_many_arguments)]
pub(super) fn draw(
    ctx: &mut Context,
    canvas: &mut graphics::Canvas,
    viewport: super::MiniGameViewport,
    engine: &Engine,
    opponent: Option<&OpponentDef>,
    db: &CrownCourtSettings,
    view: &mut ViewState,
    images: &mut ImageCacheMap,
) -> GameResult {
    let ui = Ui { vp: viewport };
    let mouse = ctx.mouse.position();
    let (mx, my) = to_logical(viewport, mouse.x, mouse.y);

    // Drag position follows the polled cursor; the threshold separates clicks from drags.
    if let Some(drag) = &mut view.drag {
        drag.at = (mx, my);
        let (sx, sy) = drag.start;
        if ((mx - sx).powi(2) + (my - sy).powi(2)).sqrt() > DRAG_THRESHOLD {
            drag.moved = true;
        }
    }

    if !draw_image_cover(
        images,
        ctx,
        canvas,
        &ui,
        Rect::new(0.0, 0.0, LW, LH),
        "/ui/crown_court/table.png",
        0.5,
    ) {
        ui.fill(ctx, canvas, Rect::new(0.0, 0.0, LW, LH), 0.0, TABLE)?;
    }
    ui.fill(ctx, canvas, Rect::new(8.0, 8.0, 230.0, 884.0), 10.0, PANEL)?;

    let dragging_playable = view.drag.as_ref().is_some_and(|drag| drag.moved)
        && engine.phase == Phase::Turn(Side::Player)
        && engine.pending.is_none();

    for side in [Side::Opponent, Side::Player] {
        for row in [Row::Court, Row::Inner] {
            let rect = row_rect(side, row);
            let asset = if row == Row::Court {
                "/ui/crown_court/row_court.png"
            } else {
                "/ui/crown_court/row_inner.png"
            };
            if !draw_image_fit(images, ctx, canvas, &ui, rect, asset) {
                let base = if row == Row::Court {
                    ROW_COURT
                } else {
                    ROW_INNER
                };
                ui.fill(ctx, canvas, rect, 8.0, base)?;
            }
            // Ink on the parchment row boards; the drawn fallback rows are dark, so pick per
            // background.
            let label_color = if image_at(images, ctx, asset).is_some() {
                Color::new(0.38, 0.28, 0.16, 0.9)
            } else {
                TEXT_DIM
            };
            ui.text(
                ctx,
                canvas,
                row.label(),
                rect.x + 66.0,
                rect.y + 12.0,
                13.0,
                label_color,
                false,
                None,
            )?;
            let total = engine.row_total(side, row);
            ui.circle(
                ctx,
                canvas,
                rect.x + 34.0,
                rect.y + ROW_H / 2.0,
                18.0,
                Color::new(0.05, 0.03, 0.01, 0.72),
            )?;
            ui.ring(
                ctx,
                canvas,
                rect.x + 34.0,
                rect.y + ROW_H / 2.0,
                18.0,
                1.8,
                Color::new(0.78, 0.62, 0.28, 0.9),
            )?;
            ui.number_centered(
                ctx,
                canvas,
                &total.to_string(),
                rect.x + 34.0,
                rect.y + ROW_H / 2.0,
                23.0,
                Color::new(0.96, 0.90, 0.72, 1.0),
            )?;

            // Drop-target glow while dragging.
            if dragging_playable && side == Side::Player {
                let pulse = 0.5 + 0.35 * (view.time * 4.0).sin();
                let color = if contains(rect, mx, my) {
                    Color::new(0.55, 0.95, 0.45, 0.95)
                } else {
                    Color::new(0.95, 0.8, 0.35, pulse)
                };
                ui.stroke(ctx, canvas, rect, 8.0, 2.5, color)?;
            }
        }
    }

    // Units, with target highlighting while an effect waits.
    let targets = engine
        .pending
        .as_ref()
        .filter(|_| engine.phase == Phase::Turn(Side::Player))
        .map(|pending| engine.valid_targets(pending, Side::Player))
        .unwrap_or_default();
    for (unit_index, rect) in unit_slots(engine) {
        let mut visual = unit_visual(engine, unit_index);
        if targets.contains(&unit_index) {
            let pulse = 0.6 + 0.4 * (view.time * 5.0).sin();
            visual.border = Some(Color::new(0.95, 0.85, 0.30, pulse));
        }
        draw_card(ctx, canvas, &ui, images, rect, &visual)?;
    }

    draw_center_bar(ctx, canvas, &ui, engine)?;
    draw_side_panel(ctx, canvas, &ui, engine, opponent, db, images)?;
    draw_hand(ctx, canvas, &ui, engine, view, images)?;
    draw_controls(ctx, canvas, &ui, engine, db, view, images)?;

    if let Some((message, _)) = &view.message {
        ui.text(
            ctx,
            canvas,
            message,
            800.0,
            690.0,
            20.0,
            Color::new(0.95, 0.75, 0.4, 1.0),
            true,
            None,
        )?;
    } else if let Some(hint) = tutorial_hint(engine, opponent, view) {
        ui.text(ctx, canvas, &hint, 800.0, 690.0, 18.0, TEXT_DIM, true, None)?;
    }

    // The dragged card rides the cursor above everything on the table.
    if let Some(drag) = &view.drag {
        if drag.moved {
            let rect = Rect::new(
                drag.at.0 - HAND_CARD_W / 2.0,
                drag.at.1 - HAND_CARD_H / 2.0,
                HAND_CARD_W,
                HAND_CARD_H,
            );
            let visual = match drag.source {
                DragSource::Hand(index) => engine
                    .side(Side::Player)
                    .hand
                    .get(index)
                    .map(|card| card_def_visual(engine, *card, Some(GOLD))),
                DragSource::Queen => engine
                    .side(Side::Player)
                    .queen
                    .map(|queen| queen_visual(&db.queens[queen], Some(GOLD))),
            };
            if let Some(visual) = visual {
                draw_card(ctx, canvas, &ui, images, rect, &visual)?;
            }
        }
    }

    match engine.phase {
        Phase::Mulligan => draw_mulligan(ctx, canvas, &ui, engine, opponent)?,
        Phase::RoundOver { winner } => draw_round_over(ctx, canvas, &ui, engine, winner)?,
        Phase::MatchOver => draw_match_over(ctx, canvas, &ui, engine, opponent)?,
        Phase::Turn(_) => {}
    }

    if let Some(modal) = &view.modal {
        draw_modal(ctx, canvas, &ui, engine, db, images, modal)?;
    }

    register_dev_owners(&ui, engine, view);
    Ok(())
}

/// Registers every interactive element with the interaction layer each frame, so the dev API
/// (`--dev-api`) can `list` them and drive the match: `click cc:hand_0` inspects a card,
/// `drag cc:hand_0 cc:row_inner` plays it, `drag cc:queen cc:row_court` deploys the queen,
/// `click cc:pass` / `cc:start` / `cc:continue` push the flow along.
fn register_dev_owners(ui: &Ui, engine: &Engine, view: &ViewState) {
    use crate::interaction;
    let reg = |id: String, rect: Rect| interaction::register(id, ui.rect(rect));
    if view.modal.is_some() {
        // Any click closes the modal; expose one obvious target for it.
        reg("cc:modal_close".into(), Rect::new(0.0, 0.0, LW, LH));
        return;
    }
    match engine.phase {
        Phase::Mulligan => {
            for (index, rect) in hand_rects(engine.side(Side::Player).hand.len())
                .into_iter()
                .enumerate()
            {
                reg(format!("cc:hand_{}", index), rect);
            }
            reg("cc:start".into(), START_BUTTON);
        }
        Phase::RoundOver { .. } => reg("cc:continue".into(), Rect::new(0.0, 0.0, LW, LH)),
        Phase::MatchOver => reg("cc:finish".into(), Rect::new(0.0, 0.0, LW, LH)),
        Phase::Turn(_) => {
            for (index, rect) in hand_rects(engine.side(Side::Player).hand.len())
                .into_iter()
                .enumerate()
            {
                reg(format!("cc:hand_{}", index), rect);
            }
            reg("cc:row_court".into(), row_rect(Side::Player, Row::Court));
            reg("cc:row_inner".into(), row_rect(Side::Player, Row::Inner));
            for (unit_index, rect) in unit_slots(engine) {
                reg(format!("cc:unit_{}", unit_index), rect);
            }
            reg("cc:pass".into(), PASS_BUTTON);
            reg("cc:leader".into(), LEADER_RECT);
            if engine.side(Side::Player).queen.is_some() {
                reg("cc:queen".into(), QUEEN_RECT);
            }
            if engine.side(Side::Opponent).queen.is_some() {
                reg("cc:opp_queen".into(), OPP_QUEEN_RECT);
            }
        }
    }
}

fn draw_center_bar(
    ctx: &mut Context,
    canvas: &mut graphics::Canvas,
    ui: &Ui,
    engine: &Engine,
) -> GameResult {
    // The mulligan overlay writes its instructions across this area.
    if engine.phase == Phase::Mulligan {
        return Ok(());
    }
    let bar = center_bar();
    ui.fill(ctx, canvas, bar, 6.0, Color::new(0.0, 0.0, 0.0, 0.55))?;
    let text = if engine.pending.is_some() && engine.phase == Phase::Turn(Side::Player) {
        match engine.pending {
            Some(Pending::LeaderBoost { remaining }) => {
                format!(
                    "Leader ability: click an ally to strengthen ({} left)",
                    remaining
                )
            }
            Some(Pending::Disrupt { .. }) => "Click an enemy card to silence it".to_string(),
            Some(Pending::MoveEnemy) => "Click an enemy card to move it".to_string(),
            None => String::new(),
        }
    } else {
        let (player, opponent) = (
            engine.side_total(Side::Player),
            engine.side_total(Side::Opponent),
        );
        let status = match engine.phase {
            Phase::Turn(Side::Opponent) => "  |  opponent is thinking...",
            Phase::Turn(Side::Player) => "  |  your turn",
            _ => "",
        };
        format!(
            "Round {}   You {}  —  {} Opponent{}",
            engine.round, player, opponent, status
        )
    };
    ui.text(
        ctx,
        canvas,
        &text,
        919.0,
        bar.y + 6.0,
        20.0,
        GOLD,
        true,
        None,
    )?;
    Ok(())
}

fn draw_gems(
    ctx: &mut Context,
    canvas: &mut graphics::Canvas,
    ui: &Ui,
    x: f32,
    y: f32,
    won: u32,
) -> GameResult {
    for index in 0..2 {
        let color = if index < won {
            Color::new(0.90, 0.25, 0.30, 1.0)
        } else {
            Color::new(0.25, 0.25, 0.28, 1.0)
        };
        ui.circle(ctx, canvas, x + index as f32 * 30.0, y, 11.0, color)?;
    }
    Ok(())
}

fn draw_side_panel(
    ctx: &mut Context,
    canvas: &mut graphics::Canvas,
    ui: &Ui,
    engine: &Engine,
    opponent: Option<&OpponentDef>,
    db: &CrownCourtSettings,
    images: &mut ImageCacheMap,
) -> GameResult {
    let name = opponent.map(|def| def.name.as_str()).unwrap_or("Opponent");
    let difficulty = opponent.map(|def| def.difficulty.label()).unwrap_or("");
    if let Some(def) = opponent {
        draw_image_cover(
            images,
            ctx,
            canvas,
            ui,
            Rect::new(24.0, 20.0, 56.0, 56.0),
            &format!("/phone_ui/calling/icons/{}.png", def.portrait),
            0.35,
        );
    }
    ui.text(
        ctx,
        canvas,
        name,
        92.0,
        22.0,
        22.0,
        Color::WHITE,
        false,
        None,
    )?;
    ui.text(
        ctx, canvas, difficulty, 92.0, 50.0, 16.0, TEXT_DIM, false, None,
    )?;
    let opp = engine.side(Side::Opponent);
    ui.text(
        ctx,
        canvas,
        &format!("Hand {}   Deck {}", opp.hand.len(), opp.deck.len()),
        24.0,
        88.0,
        17.0,
        TEXT_DIM,
        false,
        None,
    )?;
    draw_gems(ctx, canvas, ui, 40.0, 124.0, opp.rounds_won)?;
    if opp.passed {
        ui.text(
            ctx,
            canvas,
            "PASSED",
            120.0,
            112.0,
            20.0,
            Color::new(0.95, 0.5, 0.3, 1.0),
            false,
            None,
        )?;
    }
    if let Some(queen_index) = opp.queen {
        let queen = &db.queens[queen_index];
        draw_card(
            ctx,
            canvas,
            ui,
            images,
            OPP_QUEEN_RECT,
            &queen_visual(queen, None),
        )?;
        if opp.queen_deployed {
            let mut shade = Color::BLACK;
            shade.a = 0.6;
            ui.fill(ctx, canvas, OPP_QUEEN_RECT, 7.0, shade)?;
        }
        ui.text(
            ctx,
            canvas,
            &format!("Their total  {}", engine.side_total(Side::Opponent)),
            118.0,
            190.0,
            18.0,
            TEXT_DIM,
            false,
            None,
        )?;
    } else {
        ui.text(
            ctx,
            canvas,
            &format!("Their total  {}", engine.side_total(Side::Opponent)),
            24.0,
            170.0,
            18.0,
            TEXT_DIM,
            false,
            None,
        )?;
    }

    let me = engine.side(Side::Player);
    ui.text(
        ctx,
        canvas,
        "You",
        24.0,
        352.0,
        22.0,
        Color::WHITE,
        false,
        None,
    )?;
    ui.text(
        ctx,
        canvas,
        &format!("Hand {}   Deck {}", me.hand.len(), me.deck.len()),
        24.0,
        382.0,
        17.0,
        TEXT_DIM,
        false,
        None,
    )?;
    draw_gems(ctx, canvas, ui, 40.0, 420.0, me.rounds_won)?;
    if me.passed {
        ui.text(
            ctx,
            canvas,
            "PASSED",
            120.0,
            410.0,
            20.0,
            Color::new(0.95, 0.5, 0.3, 1.0),
            false,
            None,
        )?;
    }
    ui.text(
        ctx,
        canvas,
        &format!("Total  {}", engine.side_total(Side::Player)),
        24.0,
        444.0,
        24.0,
        GOLD,
        false,
        None,
    )?;
    Ok(())
}

fn draw_hand(
    ctx: &mut Context,
    canvas: &mut graphics::Canvas,
    ui: &Ui,
    engine: &Engine,
    view: &ViewState,
    images: &mut ImageCacheMap,
) -> GameResult {
    let hand = &engine.side(Side::Player).hand;
    let dragged = view.drag.as_ref().and_then(|drag| match drag.source {
        DragSource::Hand(index) if drag.moved => Some(index),
        _ => None,
    });
    for (index, rect) in hand_rects(hand.len()).into_iter().enumerate() {
        if dragged == Some(index) {
            // The dragged card is rendered at the cursor; leave a ghost slot behind.
            ui.stroke(ctx, canvas, rect, 7.0, 1.5, Color::new(0.5, 0.5, 0.5, 0.5))?;
            continue;
        }
        let visual = card_def_visual(engine, hand[index], None);
        draw_card(ctx, canvas, ui, images, rect, &visual)?;
    }
    Ok(())
}

fn draw_controls(
    ctx: &mut Context,
    canvas: &mut graphics::Canvas,
    ui: &Ui,
    engine: &Engine,
    db: &CrownCourtSettings,
    view: &ViewState,
    images: &mut ImageCacheMap,
) -> GameResult {
    // Leader.
    let usable = engine.phase == Phase::Turn(Side::Player)
        && engine.pending.is_none()
        && engine.can_use_leader(Side::Player);
    let used = engine.side(Side::Player).leader_used;
    let border = usable.then(|| {
        let pulse = 0.55 + 0.35 * (view.time * 4.0).sin();
        Color::new(0.95, 0.85, 0.30, pulse)
    });
    draw_card(
        ctx,
        canvas,
        ui,
        images,
        LEADER_RECT,
        &leader_visual(db, border),
    )?;
    if used {
        let mut shade = Color::BLACK;
        shade.a = 0.6;
        ui.fill(ctx, canvas, LEADER_RECT, 7.0, shade)?;
    }
    ui.text(
        ctx,
        canvas,
        if used { "Leader (used)" } else { "Leader" },
        LEADER_RECT.x + LEADER_RECT.w / 2.0,
        LEADER_RECT.y + LEADER_RECT.h + 6.0,
        15.0,
        TEXT_DIM,
        true,
        None,
    )?;

    // Queen: draggable to a row when ready.
    if let Some(queen_index) = engine.side(Side::Player).queen {
        let queen = &db.queens[queen_index];
        let deployed = engine.side(Side::Player).queen_deployed;
        let ready = engine.phase == Phase::Turn(Side::Player)
            && engine.pending.is_none()
            && engine.can_deploy_queen(Side::Player);
        let border = if ready {
            let pulse = 0.55 + 0.35 * (view.time * 4.0).sin();
            Some(Color::new(0.95, 0.85, 0.30, pulse))
        } else {
            None
        };
        let mut visual = queen_visual(queen, border);
        if deployed {
            visual.strength = None;
        }
        draw_card(ctx, canvas, ui, images, QUEEN_RECT, &visual)?;
        if deployed {
            let mut shade = Color::BLACK;
            shade.a = 0.6;
            ui.fill(ctx, canvas, QUEEN_RECT, 7.0, shade)?;
        }
        ui.text(
            ctx,
            canvas,
            if deployed {
                "Queen (deployed)"
            } else {
                "Harem Queen"
            },
            QUEEN_RECT.x + QUEEN_RECT.w / 2.0,
            QUEEN_RECT.y + QUEEN_RECT.h + 6.0,
            15.0,
            TEXT_DIM,
            true,
            None,
        )?;
    }

    // Pass button.
    let can_pass = engine.phase == Phase::Turn(Side::Player) && engine.pending.is_none();
    let color = if can_pass {
        Color::new(0.55, 0.16, 0.16, 1.0)
    } else {
        Color::new(0.22, 0.20, 0.20, 1.0)
    };
    ui.fill(ctx, canvas, PASS_BUTTON, 10.0, color)?;
    ui.stroke(
        ctx,
        canvas,
        PASS_BUTTON,
        10.0,
        2.0,
        if can_pass { GOLD } else { TEXT_DIM },
    )?;
    ui.text(
        ctx,
        canvas,
        "PASS",
        PASS_BUTTON.x + PASS_BUTTON.w / 2.0,
        PASS_BUTTON.y + 14.0,
        28.0,
        Color::WHITE,
        true,
        None,
    )?;
    Ok(())
}

fn tutorial_hint(
    engine: &Engine,
    opponent: Option<&OpponentDef>,
    view: &ViewState,
) -> Option<String> {
    if !opponent.is_some_and(|def| def.tutorial) {
        return None;
    }
    let hint = match engine.phase {
        Phase::Mulligan => "Click a card to swap it for a fresh one, or press Start.",
        Phase::Turn(Side::Player) => {
            if engine.pending.is_some() {
                "Click a glowing card to target it."
            } else if view.drag.as_ref().is_some_and(|drag| drag.moved) {
                "Drop the card on your Inner Circle (bottom) or your Court."
            } else if engine.can_deploy_queen(Side::Player) {
                "Drag a card or your glowing Harem Queen onto a row. Click a card to inspect it."
            } else {
                "Drag a card from your hand onto a row. Click a card to inspect it. Passing ends your round."
            }
        }
        Phase::Turn(Side::Opponent) => "The opponent is taking a turn.",
        Phase::RoundOver { .. } | Phase::MatchOver => return None,
    };
    Some(hint.to_string())
}

fn draw_mulligan(
    ctx: &mut Context,
    canvas: &mut graphics::Canvas,
    ui: &Ui,
    engine: &Engine,
    opponent: Option<&OpponentDef>,
) -> GameResult {
    // Dim only the board; the real hand below stays bright and clickable.
    let mut shade = Color::BLACK;
    shade.a = 0.62;
    ui.fill(
        ctx,
        canvas,
        Rect::new(0.0, 0.0, LW, HAND_Y - 12.0),
        0.0,
        shade,
    )?;

    // The bright row boards fight the overlay text without a backdrop of their own.
    let backdrop = Rect::new(330.0, 132.0, 940.0, 176.0);
    ui.fill(ctx, canvas, backdrop, 12.0, Color::new(0.0, 0.0, 0.0, 0.78))?;

    ui.text(
        ctx,
        canvas,
        "Opening hand",
        800.0,
        150.0,
        46.0,
        GOLD,
        true,
        None,
    )?;
    if let Some(intro) = opponent.and_then(|def| def.intro.as_deref()) {
        ui.text(ctx, canvas, intro, 800.0, 218.0, 22.0, TEXT_DIM, true, None)?;
    }
    ui.text(
        ctx,
        canvas,
        &format!(
            "Click a card below to swap it — {} swap{} left.",
            engine.mulligans_left(),
            if engine.mulligans_left() == 1 {
                ""
            } else {
                "s"
            }
        ),
        800.0,
        266.0,
        24.0,
        Color::WHITE,
        true,
        None,
    )?;

    ui.fill(
        ctx,
        canvas,
        START_BUTTON,
        10.0,
        Color::new(0.16, 0.42, 0.20, 1.0),
    )?;
    ui.stroke(ctx, canvas, START_BUTTON, 10.0, 2.0, GOLD)?;
    ui.text(
        ctx,
        canvas,
        "START",
        START_BUTTON.x + START_BUTTON.w / 2.0,
        START_BUTTON.y + 15.0,
        28.0,
        Color::WHITE,
        true,
        None,
    )?;
    Ok(())
}

fn draw_overlay_background(
    ctx: &mut Context,
    canvas: &mut graphics::Canvas,
    ui: &Ui,
) -> GameResult {
    let mut shade = Color::BLACK;
    shade.a = 0.72;
    ui.fill(ctx, canvas, Rect::new(0.0, 0.0, LW, LH), 0.0, shade)
}

fn draw_round_over(
    ctx: &mut Context,
    canvas: &mut graphics::Canvas,
    ui: &Ui,
    engine: &Engine,
    winner: Option<Side>,
) -> GameResult {
    draw_overlay_background(ctx, canvas, ui)?;
    let title = match winner {
        Some(Side::Player) => "You won the round!",
        Some(Side::Opponent) => "The opponent takes the round.",
        None => "The round is tied.",
    };
    ui.text(ctx, canvas, title, 800.0, 360.0, 52.0, GOLD, true, None)?;
    ui.text(
        ctx,
        canvas,
        &format!(
            "Rounds  You {} — {} Opponent",
            engine.side(Side::Player).rounds_won,
            engine.side(Side::Opponent).rounds_won
        ),
        800.0,
        440.0,
        28.0,
        Color::WHITE,
        true,
        None,
    )?;
    ui.text(
        ctx,
        canvas,
        "Click or press Enter to continue",
        800.0,
        500.0,
        22.0,
        TEXT_DIM,
        true,
        None,
    )?;
    Ok(())
}

fn draw_match_over(
    ctx: &mut Context,
    canvas: &mut graphics::Canvas,
    ui: &Ui,
    engine: &Engine,
    opponent: Option<&OpponentDef>,
) -> GameResult {
    draw_overlay_background(ctx, canvas, ui)?;
    let (title, color) = match engine.result {
        Some(MatchResult::Victory) => ("VICTORY", Color::new(0.45, 0.95, 0.45, 1.0)),
        Some(MatchResult::Defeat) => ("DEFEAT", Color::new(0.95, 0.40, 0.35, 1.0)),
        _ => ("A DRAW", GOLD),
    };
    ui.text(ctx, canvas, title, 800.0, 330.0, 68.0, color, true, None)?;
    ui.text(
        ctx,
        canvas,
        &format!(
            "Rounds  You {} — {} Opponent",
            engine.side(Side::Player).rounds_won,
            engine.side(Side::Opponent).rounds_won
        ),
        800.0,
        430.0,
        28.0,
        Color::WHITE,
        true,
        None,
    )?;
    if engine.result == Some(MatchResult::Victory) {
        if let Some(reward) = opponent.and_then(|def| def.reward_card.as_deref()) {
            ui.text(
                ctx,
                canvas,
                &format!("New card earned: {}", reward),
                800.0,
                480.0,
                24.0,
                GOLD,
                true,
                None,
            )?;
        }
    }
    ui.text(
        ctx,
        canvas,
        "Click or press Enter to return",
        800.0,
        540.0,
        22.0,
        TEXT_DIM,
        true,
        None,
    )?;
    Ok(())
}

// ----- input ---------------------------------------------------------------------------------

pub(super) fn handle_mouse_down(
    engine: &mut Engine,
    view: &mut ViewState,
    button: MouseButton,
    x: f32,
    y: f32,
    viewport: super::MiniGameViewport,
) -> ClickResult {
    let (x, y) = to_logical(viewport, x, y);

    if button == MouseButton::Right {
        view.drag = None;
        if view.modal.take().is_some() {
            view.sfx.push("ui_click");
        }
        return ClickResult::Handled;
    }
    if button != MouseButton::Left {
        return ClickResult::Handled;
    }

    // An open modal swallows the click that closes it.
    if view.modal.take().is_some() {
        view.sfx.push("ui_click");
        return ClickResult::Handled;
    }

    match engine.phase {
        Phase::Mulligan => {
            for (index, rect) in hand_rects(engine.side(Side::Player).hand.len())
                .into_iter()
                .enumerate()
                .rev()
            {
                if contains(rect, x, y) {
                    if let Err(error) = engine.mulligan_replace(index) {
                        view.notify(error);
                    }
                    return ClickResult::Handled;
                }
            }
            if contains(START_BUTTON, x, y) {
                view.sfx.push("ui_click");
                engine.finish_mulligan();
            }
        }
        Phase::RoundOver { .. } => engine.advance_round(),
        Phase::MatchOver => return ClickResult::FinishRequested,
        Phase::Turn(turn_side) => {
            // Target picking has priority while an effect waits.
            if turn_side == Side::Player {
                if let Some(pending) = engine.pending.clone() {
                    let targets = engine.valid_targets(&pending, Side::Player);
                    for (unit_index, rect) in unit_slots(engine) {
                        if contains(rect, x, y) && targets.contains(&unit_index) {
                            if let Err(error) = engine.resolve_target(unit_index) {
                                view.notify(error);
                            }
                            return ClickResult::Handled;
                        }
                    }
                    return ClickResult::Handled;
                }
            }

            // Hand: press starts a drag; releasing without movement opens the inspection.
            for (index, rect) in hand_rects(engine.side(Side::Player).hand.len())
                .into_iter()
                .enumerate()
                .rev()
            {
                if contains(rect, x, y) {
                    view.drag = Some(Drag {
                        source: DragSource::Hand(index),
                        start: (x, y),
                        at: (x, y),
                        moved: false,
                    });
                    return ClickResult::Handled;
                }
            }

            if contains(PASS_BUTTON, x, y) {
                if turn_side == Side::Player {
                    view.sfx.push("ui_click");
                    if let Err(error) = engine.pass(Side::Player) {
                        view.notify(error);
                    }
                } else {
                    view.notify("Wait for your turn.");
                }
                return ClickResult::Handled;
            }

            if contains(LEADER_RECT, x, y) {
                if turn_side == Side::Player && engine.can_use_leader(Side::Player) {
                    view.sfx.push("ui_click");
                    if let Err(error) = engine.use_leader(Side::Player) {
                        view.notify(error);
                    }
                } else {
                    view.sfx.push("ui_click");
                    view.modal = Some(Modal::Leader);
                }
                return ClickResult::Handled;
            }

            if contains(QUEEN_RECT, x, y) && engine.side(Side::Player).queen.is_some() {
                if turn_side == Side::Player && engine.can_deploy_queen(Side::Player) {
                    view.drag = Some(Drag {
                        source: DragSource::Queen,
                        start: (x, y),
                        at: (x, y),
                        moved: false,
                    });
                } else {
                    view.sfx.push("ui_click");
                    view.modal = Some(Modal::PlayerQueen);
                }
                return ClickResult::Handled;
            }

            if contains(OPP_QUEEN_RECT, x, y) && engine.side(Side::Opponent).queen.is_some() {
                view.sfx.push("ui_click");
                view.modal = Some(Modal::OpponentQueen);
                return ClickResult::Handled;
            }

            for (unit_index, rect) in unit_slots(engine) {
                if contains(rect, x, y) {
                    view.sfx.push("ui_click");
                    view.modal = Some(Modal::Unit(unit_index));
                    return ClickResult::Handled;
                }
            }
        }
    }
    ClickResult::Handled
}

pub(super) fn handle_mouse_up(
    engine: &mut Engine,
    view: &mut ViewState,
    button: MouseButton,
    x: f32,
    y: f32,
    viewport: super::MiniGameViewport,
) -> ClickResult {
    if button != MouseButton::Left {
        return ClickResult::Handled;
    }
    let Some(drag) = view.drag.take() else {
        return ClickResult::Handled;
    };
    let (x, y) = to_logical(viewport, x, y);

    // `moved` tracks the polled cursor between frames; the release distance also counts so
    // synthesized down/up pairs (dev-api `drag`) work without real cursor motion.
    let released_away = {
        let (sx, sy) = drag.start;
        ((x - sx).powi(2) + (y - sy).powi(2)).sqrt() > DRAG_THRESHOLD
    };
    if !drag.moved && !released_away {
        // A stationary press-and-release is a click: open the enlarged card.
        view.sfx.push("ui_click");
        view.modal = Some(match drag.source {
            DragSource::Hand(index) => Modal::HandCard(index),
            DragSource::Queen => Modal::PlayerQueen,
        });
        return ClickResult::Handled;
    }

    for row in [Row::Court, Row::Inner] {
        if !contains(row_rect(Side::Player, row), x, y) {
            continue;
        }
        let result = match drag.source {
            DragSource::Hand(index) => engine.play_card(Side::Player, index, row),
            DragSource::Queen => engine.deploy_queen(Side::Player, row),
        };
        if let Err(error) = result {
            view.notify(error);
        }
        return ClickResult::Handled;
    }
    ClickResult::Handled
}
