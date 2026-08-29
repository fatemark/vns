use ggez::graphics::{self, Color, DrawParam};
use ggez::{Context, GameResult};

// A click-and-drag slider usable anywhere (settings, bidding, gifts...). The owner keeps it as
// a field (drag state must survive frames), positions it every draw with set_rect, and forwards
// mouse_down / mouse_motion / mouse_up. Value is normalized 0..1; map it to whatever range the
// caller needs. For Vertical, the top of the rect is 1.0.
#[derive(Clone, Copy, PartialEq)]
pub enum SliderOrientation {
    Horizontal,
    #[allow(dead_code)] // The reusable slider supports vertical layouts not used by the stock UI.
    Vertical,
}

pub struct Slider {
    rect: graphics::Rect,
    orientation: SliderOrientation,
    value: f32,
    dragging: bool,
    pub track_color: Color,
    pub fill_color: Color,
    pub knob_color: Color,
}

impl Slider {
    pub fn new(orientation: SliderOrientation, initial_value: f32) -> Self {
        Slider {
            rect: graphics::Rect::new(0.0, 0.0, 1.0, 1.0),
            orientation,
            value: initial_value.clamp(0.0, 1.0),
            dragging: false,
            track_color: Color::new(1.0, 1.0, 1.0, 0.25),
            fill_color: Color::new(0.9, 0.75, 0.35, 1.0),
            knob_color: Color::new(1.0, 1.0, 1.0, 1.0),
        }
    }

    // The full interactive area; the track is drawn centered inside it, so give the rect the
    // cross-axis size you want the grab target (and knob) to have.
    pub fn set_rect(&mut self, rect: graphics::Rect) {
        self.rect = rect;
    }

    pub fn value(&self) -> f32 {
        self.value
    }

    pub fn set_value(&mut self, value: f32) {
        self.value = value.clamp(0.0, 1.0);
    }

    #[allow(dead_code)] // Exposed for front ends that need to coordinate drag capture.
    pub fn is_dragging(&self) -> bool {
        self.dragging
    }

    fn value_from_point(&self, x: f32, y: f32) -> f32 {
        match self.orientation {
            SliderOrientation::Horizontal => ((x - self.rect.x) / self.rect.w).clamp(0.0, 1.0),
            SliderOrientation::Vertical => (1.0 - (y - self.rect.y) / self.rect.h).clamp(0.0, 1.0),
        }
    }

    // Returns true when the press hit the slider: the value snaps to the click point and a drag
    // begins. The caller should treat the click as consumed.
    pub fn mouse_down(&mut self, x: f32, y: f32) -> bool {
        if self.rect.contains([x, y]) {
            self.dragging = true;
            self.value = self.value_from_point(x, y);
            true
        } else {
            false
        }
    }

    // Returns true when the value changed (caller should re-apply/redraw). Points outside the
    // rect still track while dragging, clamped to the ends.
    pub fn mouse_motion(&mut self, x: f32, y: f32) -> bool {
        if !self.dragging {
            return false;
        }
        let value = self.value_from_point(x, y);
        if (value - self.value).abs() > f32::EPSILON {
            self.value = value;
            true
        } else {
            false
        }
    }

    // Returns true when a drag just ended — the moment to persist the final value.
    pub fn mouse_up(&mut self) -> bool {
        let was_dragging = self.dragging;
        self.dragging = false;
        was_dragging
    }

    pub fn draw(&self, ctx: &mut Context, canvas: &mut graphics::Canvas) -> GameResult {
        let (track_rect, fill_rect, knob_center, knob_radius) = match self.orientation {
            SliderOrientation::Horizontal => {
                let track_h = (self.rect.h * 0.35).max(4.0);
                let track_y = self.rect.y + (self.rect.h - track_h) * 0.5;
                let knob_radius = self.rect.h * 0.5;
                let knob_x = self.rect.x + self.rect.w * self.value;
                (
                    graphics::Rect::new(self.rect.x, track_y, self.rect.w, track_h),
                    graphics::Rect::new(
                        self.rect.x,
                        track_y,
                        (self.rect.w * self.value).max(track_h),
                        track_h,
                    ),
                    [knob_x, self.rect.y + self.rect.h * 0.5],
                    knob_radius,
                )
            }
            SliderOrientation::Vertical => {
                let track_w = (self.rect.w * 0.35).max(4.0);
                let track_x = self.rect.x + (self.rect.w - track_w) * 0.5;
                let knob_radius = self.rect.w * 0.5;
                let fill_h = (self.rect.h * self.value).max(track_w);
                let knob_y = self.rect.y + self.rect.h * (1.0 - self.value);
                (
                    graphics::Rect::new(track_x, self.rect.y, track_w, self.rect.h),
                    // Fill grows upward from the bottom.
                    graphics::Rect::new(
                        track_x,
                        self.rect.y + self.rect.h - fill_h,
                        track_w,
                        fill_h,
                    ),
                    [self.rect.x + self.rect.w * 0.5, knob_y],
                    knob_radius,
                )
            }
        };

        let corner = match self.orientation {
            SliderOrientation::Horizontal => track_rect.h * 0.5,
            SliderOrientation::Vertical => track_rect.w * 0.5,
        };

        let track = graphics::Mesh::new_rounded_rectangle(
            ctx,
            graphics::DrawMode::fill(),
            track_rect,
            corner,
            self.track_color,
        )?;
        canvas.draw(&track, DrawParam::default());

        let fill = graphics::Mesh::new_rounded_rectangle(
            ctx,
            graphics::DrawMode::fill(),
            fill_rect,
            corner,
            self.fill_color,
        )?;
        canvas.draw(&fill, DrawParam::default());

        let knob = graphics::Mesh::new_circle(
            ctx,
            graphics::DrawMode::fill(),
            knob_center,
            knob_radius,
            0.5,
            self.knob_color,
        )?;
        canvas.draw(&knob, DrawParam::default());
        let knob_ring = graphics::Mesh::new_circle(
            ctx,
            graphics::DrawMode::stroke(2.0),
            knob_center,
            knob_radius,
            0.5,
            Color::new(0.0, 0.0, 0.0, 0.35),
        )?;
        canvas.draw(&knob_ring, DrawParam::default());

        Ok(())
    }
}
