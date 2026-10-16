use ggez::event::MouseButton;
use ggez::graphics;
use ggez::input::keyboard::{KeyCode, KeyInput};
use ggez::{Context, GameResult};

use crate::image_cache::ImageCache;
use crate::minigame::{
    apply_outcome, apply_runtime_commands, create, MiniGame, MiniGameAction, MiniGameContext,
    MiniGameDefinition, MiniGameId, MiniGameViewport,
};
use crate::player::Player;
use crate::{GameState, GameStateType, Shaders, UIChange};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MiniGameOptions {
    pub allow_escape_to_world: bool,
    pub return_to: MiniGameReturnTarget,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum MiniGameReturnTarget {
    #[default]
    World,
    Dialogue,
}

pub(crate) struct MiniGameState {
    id: MiniGameId,
    definition: MiniGameDefinition,
    game: Box<dyn MiniGame>,
    options: MiniGameOptions,
    requested_state: Option<GameStateType>,
}

impl MiniGameState {
    pub(crate) fn new(id: MiniGameId, options: MiniGameOptions) -> GameResult<Self> {
        let definition = crate::game_config::get()
            .minigame(id.as_str())
            .cloned()
            .ok_or_else(|| {
                ggez::GameError::CustomError(format!(
                    "configured minigame '{}' disappeared after validation",
                    id.as_str()
                ))
            })?;
        let game = create(&definition)?;

        Ok(Self {
            id,
            definition,
            game,
            options,
            requested_state: None,
        })
    }

    pub(crate) fn id(&self) -> &str {
        self.id.as_str()
    }

    pub(crate) fn allows_escape_to_world(&self) -> bool {
        self.options.allow_escape_to_world
    }

    fn return_state(&self) -> GameStateType {
        match self.options.return_to {
            MiniGameReturnTarget::World => GameStateType::World,
            MiniGameReturnTarget::Dialogue => GameStateType::Dialogue,
        }
    }

    fn apply_action(&mut self, action: MiniGameAction, player: &mut Player) -> GameResult {
        if let MiniGameAction::Finish(outcome) = action {
            apply_outcome(&self.definition, &outcome, player)?;
            self.requested_state = Some(self.return_state());
        }
        Ok(())
    }

    fn handle_keycode(
        &mut self,
        keycode: KeyCode,
        repeated: bool,
        player: &mut Player,
    ) -> GameResult {
        if keycode == KeyCode::Escape {
            if self.options.allow_escape_to_world {
                self.requested_state = Some(self.return_state());
            }
            return Ok(());
        }

        let (action, commands) = {
            let mut context = MiniGameContext::new(player);
            let action = self.game.key_down(keycode, repeated, &mut context)?;
            (action, context.into_commands())
        };
        apply_runtime_commands(player, commands)?;
        self.apply_action(action, player)
    }

    fn viewport(&self, ctx: &Context) -> MiniGameViewport {
        let size = ctx.gfx.window().inner_size();
        let (width, height, offset_x, offset_y) =
            self.get_scaled_dimensions(size.width as f32, size.height as f32);
        MiniGameViewport {
            width,
            height,
            offset_x,
            offset_y,
        }
    }
}

impl GameState for MiniGameState {
    fn update(&mut self, ctx: &mut Context, player: &mut Player) -> GameResult {
        let (action, commands) = {
            let mut context = MiniGameContext::new(player);
            let action = self.game.update(ctx, &mut context)?;
            (action, context.into_commands())
        };
        apply_runtime_commands(player, commands)?;
        self.apply_action(action, player)
    }

    fn draw(
        &mut self,
        ctx: &mut Context,
        canvas: &mut graphics::Canvas,
        _image_cache: &mut ImageCache,
        _player: &mut Player,
        _shaders: &Shaders,
    ) -> GameResult {
        let viewport = self.viewport(ctx);
        self.game.draw(ctx, canvas, viewport)
    }

    fn key_up_event(&mut self, _ctx: &mut Context, _input: KeyInput) -> GameResult {
        Ok(())
    }

    fn key_down_event(
        &mut self,
        _ctx: &mut Context,
        input: KeyInput,
        repeated: bool,
        player: &mut Player,
    ) -> GameResult {
        if let Some(keycode) = input.keycode {
            self.handle_keycode(keycode, repeated, player)?;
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
        let viewport = self.viewport(ctx);
        let (action, commands) = {
            let mut context = MiniGameContext::new(player);
            let action = self
                .game
                .mouse_button_down(button, x, y, viewport, &mut context)?;
            (action, context.into_commands())
        };
        apply_runtime_commands(player, commands)?;
        self.apply_action(action, player)
    }

    fn mouse_button_up_event(
        &mut self,
        ctx: &mut Context,
        button: MouseButton,
        x: f32,
        y: f32,
        player: &mut Player,
    ) -> GameResult {
        let viewport = self.viewport(ctx);
        let (action, commands) = {
            let mut context = MiniGameContext::new(player);
            let action = self
                .game
                .mouse_button_up(button, x, y, viewport, &mut context)?;
            (action, context.into_commands())
        };
        apply_runtime_commands(player, commands)?;
        self.apply_action(action, player)
    }

    fn text_input_event(&mut self, _ctx: &mut Context, _character: char) -> GameResult {
        Ok(())
    }

    fn next_state(&self) -> Option<GameStateType> {
        self.requested_state.clone()
    }

    fn label(&self) -> String {
        format!("minigame:{}", self.id())
    }

    fn dev_shortcuts(&self) -> Vec<String> {
        vec![if self.allows_escape_to_world() {
            "Esc: leave minigame early"
        } else {
            "Esc: disabled for this minigame"
        }
        .to_string()]
    }

    fn request_ui_change(&mut self) -> Option<UIChange> {
        Some(UIChange {
            display_message: None,
            offsets: None,
            sleep_time: None,
            updated_location_building: None,
            play_movie_from_cache: None,
            stop_playing_movie: false,
            dirty: true,
            music_change: None,
            audio_commands: self.game.take_audio_commands(),
            new_character_position: None,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn state(options: MiniGameOptions) -> MiniGameState {
        MiniGameState::new(MiniGameId::for_test("traffic_runner"), options).unwrap()
    }

    #[test]
    fn escape_is_disabled_by_default() {
        let mut state = state(MiniGameOptions::default());
        let mut player = crate::player::default_player();
        state
            .handle_keycode(KeyCode::Escape, false, &mut player)
            .unwrap();
        assert!(state.next_state().is_none());
    }

    #[test]
    fn escape_can_be_enabled_by_launch_options() {
        let mut state = state(MiniGameOptions {
            allow_escape_to_world: true,
            ..MiniGameOptions::default()
        });
        let mut player = crate::player::default_player();
        state
            .handle_keycode(KeyCode::Escape, false, &mut player)
            .unwrap();
        assert!(matches!(state.next_state(), Some(GameStateType::World)));
    }

    #[test]
    fn completion_returns_to_world_and_applies_configured_effects() {
        let mut state = state(MiniGameOptions::default());
        let mut player = crate::player::default_player();
        state
            .apply_action(
                MiniGameAction::Finish(
                    crate::minigame::MiniGameOutcome::new("game_over").with_metric("distance", 123),
                ),
                &mut player,
            )
            .unwrap();
        assert!(matches!(state.next_state(), Some(GameStateType::World)));
        assert_eq!(
            player.script_variables.get("traffic_runner_distance"),
            Some(&123)
        );
    }

    #[test]
    fn completion_can_return_to_dialogue() {
        let mut state = state(MiniGameOptions {
            return_to: MiniGameReturnTarget::Dialogue,
            ..MiniGameOptions::default()
        });
        let mut player = crate::player::default_player();
        state
            .apply_action(
                MiniGameAction::Finish(
                    crate::minigame::MiniGameOutcome::new("game_over").with_metric("distance", 1),
                ),
                &mut player,
            )
            .unwrap();
        assert!(matches!(state.next_state(), Some(GameStateType::Dialogue)));
    }
}
