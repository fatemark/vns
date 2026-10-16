//! Compiles a game crate's view of the engine: everything here uses only the public API.

use vns::ggez::event::MouseButton;
use vns::ggez::graphics::Canvas;
use vns::ggez::input::keyboard::{KeyCode, KeyInput};
use vns::ggez::{Context, GameResult};
use vns::{
    DialogueLaunch, Engine, GameState, GameStateType, ImageCache, MiniGame, MiniGameAction,
    MiniGameContext, MiniGameOutcome, MiniGameRegistration, MiniGameViewport, Player, ScreenTraits,
    Shaders,
};

struct Coin;

impl MiniGame for Coin {
    fn update(
        &mut self,
        _ctx: &mut Context,
        player: &mut MiniGameContext<'_>,
    ) -> GameResult<MiniGameAction> {
        let score = player.script_variable("coin_flips");
        Ok(MiniGameAction::Finish(
            MiniGameOutcome::new("done").with_metric("score", score),
        ))
    }

    fn draw(
        &mut self,
        _ctx: &mut Context,
        _canvas: &mut Canvas,
        _viewport: MiniGameViewport,
    ) -> GameResult {
        Ok(())
    }

    fn key_down(
        &mut self,
        _keycode: KeyCode,
        _repeated: bool,
        _player: &mut MiniGameContext<'_>,
    ) -> GameResult<MiniGameAction> {
        Ok(MiniGameAction::None)
    }
}

const COIN: MiniGameRegistration = MiniGameRegistration {
    implementation: "coin",
    outcomes: &["done"],
    metrics: &["score"],
    create: |_settings| Ok(Box::new(Coin)),
    validate_settings: |_settings| Ok(()),
};

/// A screen that immediately hands over to a dialogue script.
struct Journal {
    next: Option<GameStateType>,
}

impl GameState for Journal {
    fn traits(&self) -> ScreenTraits {
        ScreenTraits {
            hud: true,
            ..ScreenTraits::default()
        }
    }
    fn update(&mut self, _ctx: &mut Context, _player: &mut Player) -> GameResult {
        Ok(())
    }
    fn draw(
        &mut self,
        _ctx: &mut Context,
        _canvas: &mut Canvas,
        _image_cache: &mut ImageCache,
        _player: &mut Player,
        _shaders: &Shaders,
    ) -> GameResult {
        Ok(())
    }
    fn key_up_event(&mut self, _ctx: &mut Context, _input: KeyInput) -> GameResult {
        Ok(())
    }
    fn key_down_event(
        &mut self,
        _ctx: &mut Context,
        _input: KeyInput,
        _repeated: bool,
        _player: &mut Player,
    ) -> GameResult {
        Ok(())
    }
    fn mouse_button_down_event(
        &mut self,
        _ctx: &mut Context,
        _button: MouseButton,
        _x: f32,
        _y: f32,
        _player: &mut Player,
    ) -> GameResult {
        self.next = Some(GameStateType::DialogueLaunch(DialogueLaunch::Script(
            "resources/dialogues/journal.txt".to_string(),
        )));
        Ok(())
    }
    fn text_input_event(&mut self, _ctx: &mut Context, _character: char) -> GameResult {
        Ok(())
    }
    fn next_state(&self) -> Option<GameStateType> {
        self.next.clone()
    }
}

fn journal(_ctx: &mut Context, _player: &mut Player) -> GameResult<Box<dyn GameState>> {
    Ok(Box::new(Journal { next: None }))
}

fn hex_map(
    _ctx: &mut Context,
    _images: &mut ImageCache,
    _player: &Player,
    _settings: &serde_json::Value,
) -> GameResult<Box<dyn GameState>> {
    Ok(Box::new(Journal {
        next: Some(GameStateType::World),
    }))
}

#[test]
fn a_game_crate_can_register_every_extension() {
    // Building the engine is enough here; run() would open a window.
    let _engine = Engine::new()
        .minigame(COIN)
        .overworld("hex_map", hex_map, |settings| {
            settings
                .get("size")
                .map(|_| ())
                .ok_or_else(|| "size is required".to_string())
        })
        .screen("journal", journal);
}
