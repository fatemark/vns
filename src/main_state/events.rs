//! The `ggez` event loop entry points. Each one is a thin delegation into the module that owns
//! that half of the frame, so the trait impl stays a readable table of contents.

use super::*;

impl EventHandler for MainState {
    fn update(&mut self, ctx: &mut Context) -> GameResult {
        self.update_frame(ctx)
    }

    fn draw(&mut self, ctx: &mut Context) -> GameResult {
        self.draw_frame(ctx)
    }

    fn key_up_event(&mut self, ctx: &mut Context, input: KeyInput) -> GameResult {
        self.on_key_up(ctx, input)
    }

    fn key_down_event(&mut self, ctx: &mut Context, input: KeyInput, repeated: bool) -> GameResult {
        self.on_key_down(ctx, input, repeated)
    }

    fn mouse_button_down_event(
        &mut self,
        ctx: &mut Context,
        button: event::MouseButton,
        x: f32,
        y: f32,
    ) -> GameResult {
        self.on_mouse_button_down(ctx, button, x, y)
    }

    fn mouse_button_up_event(
        &mut self,
        ctx: &mut Context,
        button: event::MouseButton,
        x: f32,
        y: f32,
    ) -> GameResult {
        self.on_mouse_button_up(ctx, button, x, y)
    }

    fn text_input_event(&mut self, ctx: &mut Context, character: char) -> GameResult {
        self.on_text_input(ctx, character)
    }

    fn mouse_motion_event(
        &mut self,
        ctx: &mut Context,
        x: f32,
        y: f32,
        dx: f32,
        dy: f32,
    ) -> GameResult {
        self.on_mouse_motion(ctx, x, y, dx, dy)
    }

    fn resize_event(&mut self, _ctx: &mut Context, _w: f32, _h: f32) -> GameResult {
        self.dirty = true;
        Ok(())
    }
}
