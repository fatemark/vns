use ggez::graphics::{self, Color, DrawMode, DrawParam, Mesh, Rect, Text, TextFragment};
use ggez::input::keyboard::KeyCode;
use ggez::{Context, GameResult};
use rand::rngs::StdRng;
use rand::{Rng, SeedableRng};
use serde::Deserialize;
use serde_json::Value;

use super::{
    MiniGame, MiniGameAction, MiniGameContext, MiniGameOutcome, MiniGameRegistration,
    MiniGameViewport,
};

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct TrafficRunnerSettings {
    logical_width: f32,
    logical_height: f32,
    road_left: f32,
    road_width: f32,
    player_y: f32,
    player_width: f32,
    player_height: f32,
    car_width: f32,
    car_height: f32,
    start_speed: f32,
    max_speed: f32,
    speed_gain_per_second: f32,
    start_spawn_interval: f32,
    min_spawn_interval: f32,
    spawn_interval_gain: f32,
    reaction_band_bottom: f32,
}

// A line of text in the game's logical coordinates; `centered` centers it on `at`.
struct Label {
    text: String,
    at: [f32; 2],
    size: f32,
    centered: bool,
}

pub(super) const REGISTRATION: MiniGameRegistration = MiniGameRegistration {
    implementation: "traffic_runner",
    outcomes: &["game_over"],
    metrics: &["distance"],
    create,
    validate_settings,
};

fn parse_settings(value: &Value) -> Result<TrafficRunnerSettings, String> {
    serde_json::from_value(value.clone())
        .map_err(|error| format!("invalid traffic runner settings: {}", error))
}

fn validate_settings(value: &Value) -> Result<(), String> {
    let settings = parse_settings(value)?;
    let dimensions = [
        settings.logical_width,
        settings.logical_height,
        settings.road_width,
        settings.player_width,
        settings.player_height,
        settings.car_width,
        settings.car_height,
    ];
    if dimensions
        .iter()
        .any(|value| !value.is_finite() || *value <= 0.0)
    {
        return Err("logical and entity dimensions must be finite and positive".into());
    }
    if settings.road_left < 0.0
        || settings.player_y < 0.0
        || settings.reaction_band_bottom < 0.0
        || settings.road_left + settings.road_width > settings.logical_width
        || settings.player_y + settings.player_height > settings.logical_height
    {
        return Err(
            "road, player, and reaction-band positions must fit the logical viewport".into(),
        );
    }
    if settings.start_speed <= 0.0
        || settings.max_speed < settings.start_speed
        || settings.speed_gain_per_second < 0.0
    {
        return Err("speed values must define a positive ascending range".into());
    }
    if settings.min_spawn_interval <= 0.0
        || settings.start_spawn_interval < settings.min_spawn_interval
        || settings.spawn_interval_gain < 0.0
    {
        return Err("spawn intervals must define a positive descending range".into());
    }
    Ok(())
}

fn create(value: &Value) -> Result<Box<dyn MiniGame>, String> {
    let settings = parse_settings(value)?;
    validate_settings(value)?;
    Ok(Box::new(TrafficRunner::with_rng(
        settings,
        StdRng::from_entropy(),
    )))
}

#[derive(Clone, Copy, Debug)]
struct Obstacle {
    lane: usize,
    y: f32,
}

pub(crate) struct TrafficRunner {
    settings: TrafficRunnerSettings,
    player_lane: usize,
    obstacles: Vec<Obstacle>,
    elapsed: f32,
    distance: f32,
    speed: f32,
    spawn_interval: f32,
    spawn_timer: f32,
    game_over: bool,
    rng: StdRng,
}

impl TrafficRunner {
    #[cfg_attr(not(test), allow(dead_code))]
    fn with_seed(settings: TrafficRunnerSettings, seed: u64) -> Self {
        Self::with_rng(settings, StdRng::seed_from_u64(seed))
    }

    fn with_rng(settings: TrafficRunnerSettings, rng: StdRng) -> Self {
        let speed = settings.start_speed;
        let spawn_interval = settings.start_spawn_interval;
        Self {
            settings,
            player_lane: 1,
            obstacles: Vec::new(),
            elapsed: 0.0,
            distance: 0.0,
            speed,
            spawn_interval,
            spawn_timer: 0.0,
            game_over: false,
            rng,
        }
    }

    fn lane_center(&self, lane: usize) -> f32 {
        self.settings.road_left + (self.settings.road_width / 3.0) * (lane as f32 + 0.5)
    }

    fn player_rect(&self) -> Rect {
        Rect::new(
            self.lane_center(self.player_lane) - self.settings.player_width / 2.0,
            self.settings.player_y,
            self.settings.player_width,
            self.settings.player_height,
        )
    }

    fn obstacle_rect(&self, obstacle: Obstacle) -> Rect {
        Rect::new(
            self.lane_center(obstacle.lane) - self.settings.car_width / 2.0,
            obstacle.y,
            self.settings.car_width,
            self.settings.car_height,
        )
    }

    fn inset(rect: Rect, x: f32, y: f32) -> Rect {
        Rect::new(rect.x + x, rect.y + y, rect.w - x * 2.0, rect.h - y * 2.0)
    }

    fn overlaps(a: Rect, b: Rect) -> bool {
        a.x < b.x + b.w && a.x + a.w > b.x && a.y < b.y + b.h && a.y + a.h > b.y
    }

    fn update_difficulty(&mut self) {
        self.speed = (self.settings.start_speed
            + self.elapsed * self.settings.speed_gain_per_second)
            .min(self.settings.max_speed);
        self.spawn_interval = (self.settings.start_spawn_interval
            - self.elapsed * self.settings.spawn_interval_gain)
            .max(self.settings.min_spawn_interval);
    }

    fn safe_spawn_lanes(&self) -> Vec<usize> {
        let mut occupied = [false; 3];
        for obstacle in &self.obstacles {
            if obstacle.y >= -self.settings.car_height
                && obstacle.y <= self.settings.reaction_band_bottom
            {
                occupied[obstacle.lane] = true;
            }
        }

        (0..3)
            .filter(|candidate| {
                let mut after_spawn = occupied;
                after_spawn[*candidate] = true;
                !after_spawn.iter().all(|lane| *lane)
            })
            .collect()
    }

    fn spawn_obstacle(&mut self) {
        let lanes = self.safe_spawn_lanes();
        if !lanes.is_empty() {
            let lane = lanes[self.rng.gen_range(0..lanes.len())];
            self.obstacles.push(Obstacle {
                lane,
                y: -self.settings.car_height,
            });
        }
    }

    fn update_model(&mut self, dt: f32) {
        if self.game_over || dt <= 0.0 {
            return;
        }

        self.elapsed += dt;
        self.update_difficulty();
        self.distance += self.speed * dt / 10.0;
        self.spawn_timer += dt;

        for obstacle in &mut self.obstacles {
            obstacle.y += self.speed * dt;
        }

        let player_hitbox = Self::inset(self.player_rect(), 12.0, 10.0);
        self.game_over = self.obstacles.iter().any(|obstacle| {
            let car_hitbox = Self::inset(self.obstacle_rect(*obstacle), 14.0, 12.0);
            Self::overlaps(player_hitbox, car_hitbox)
        });

        self.obstacles.retain(|obstacle| {
            obstacle.y < self.settings.logical_height + self.settings.car_height
        });

        while self.spawn_timer >= self.spawn_interval {
            self.spawn_timer -= self.spawn_interval;
            self.spawn_obstacle();
        }
    }

    fn screen_rect(&self, viewport: MiniGameViewport, rect: Rect) -> Rect {
        let sx = viewport.width / self.settings.logical_width;
        let sy = viewport.height / self.settings.logical_height;
        Rect::new(
            viewport.offset_x + rect.x * sx,
            viewport.offset_y + rect.y * sy,
            rect.w * sx,
            rect.h * sy,
        )
    }

    fn screen_point(&self, viewport: MiniGameViewport, x: f32, y: f32) -> [f32; 2] {
        [
            viewport.offset_x + x * viewport.width / self.settings.logical_width,
            viewport.offset_y + y * viewport.height / self.settings.logical_height,
        ]
    }

    fn draw_rect(
        &self,
        ctx: &mut Context,
        canvas: &mut graphics::Canvas,
        viewport: MiniGameViewport,
        rect: Rect,
        color: Color,
    ) -> GameResult {
        let mesh = Mesh::new_rectangle(
            ctx,
            DrawMode::fill(),
            self.screen_rect(viewport, rect),
            color,
        )?;
        canvas.draw(&mesh, DrawParam::default());
        Ok(())
    }

    fn draw_text(
        &self,
        ctx: &mut Context,
        canvas: &mut graphics::Canvas,
        viewport: MiniGameViewport,
        label: Label,
    ) -> GameResult {
        let scale = viewport.height / self.settings.logical_height;
        let text = Text::new(
            TextFragment::new(label.text)
                .color(Color::WHITE)
                .scale(label.size * scale),
        );
        let mut point = self.screen_point(viewport, label.at[0], label.at[1]);
        if label.centered {
            let measured = text.measure(ctx)?;
            point[0] -= measured.x / 2.0;
        }
        canvas.draw(&text, DrawParam::default().dest(point));
        Ok(())
    }

    fn draw_car(
        &self,
        ctx: &mut Context,
        canvas: &mut graphics::Canvas,
        viewport: MiniGameViewport,
        obstacle: Obstacle,
    ) -> GameResult {
        let rect = self.obstacle_rect(obstacle);
        let colors = [
            Color::new(0.90, 0.20, 0.18, 1.0),
            Color::new(0.16, 0.52, 0.92, 1.0),
            Color::new(0.95, 0.65, 0.12, 1.0),
        ];
        self.draw_rect(ctx, canvas, viewport, rect, colors[obstacle.lane])?;
        self.draw_rect(
            ctx,
            canvas,
            viewport,
            Rect::new(rect.x + 17.0, rect.y + 34.0, rect.w - 34.0, 48.0),
            Color::new(0.10, 0.20, 0.28, 1.0),
        )?;
        for wheel_x in [rect.x - 8.0, rect.x + rect.w - 4.0] {
            self.draw_rect(
                ctx,
                canvas,
                viewport,
                Rect::new(wheel_x, rect.y + 32.0, 12.0, 42.0),
                Color::new(0.04, 0.04, 0.05, 1.0),
            )?;
            self.draw_rect(
                ctx,
                canvas,
                viewport,
                Rect::new(wheel_x, rect.y + rect.h - 72.0, 12.0, 42.0),
                Color::new(0.04, 0.04, 0.05, 1.0),
            )?;
        }
        Ok(())
    }

    fn draw_runner(
        &self,
        ctx: &mut Context,
        canvas: &mut graphics::Canvas,
        viewport: MiniGameViewport,
    ) -> GameResult {
        let rect = self.player_rect();
        let center_x = rect.x + rect.w / 2.0;
        let scale = viewport.height / self.settings.logical_height;
        let head = Mesh::new_circle(
            ctx,
            DrawMode::fill(),
            self.screen_point(viewport, center_x, rect.y + 18.0),
            17.0 * scale,
            0.5,
            Color::new(0.95, 0.72, 0.52, 1.0),
        )?;
        canvas.draw(&head, DrawParam::default());
        self.draw_rect(
            ctx,
            canvas,
            viewport,
            Rect::new(center_x - 23.0, rect.y + 37.0, 46.0, 50.0),
            Color::new(0.28, 0.85, 0.48, 1.0),
        )?;
        let limb_color = Color::new(0.96, 0.78, 0.56, 1.0);
        for points in [
            [
                (center_x - 18.0, rect.y + 48.0),
                (center_x - 37.0, rect.y + 77.0),
            ],
            [
                (center_x + 18.0, rect.y + 48.0),
                (center_x + 38.0, rect.y + 70.0),
            ],
            [
                (center_x - 13.0, rect.y + 84.0),
                (center_x - 30.0, rect.y + 114.0),
            ],
            [
                (center_x + 13.0, rect.y + 84.0),
                (center_x + 30.0, rect.y + 114.0),
            ],
        ] {
            let line = Mesh::new_line(
                ctx,
                &[
                    self.screen_point(viewport, points[0].0, points[0].1),
                    self.screen_point(viewport, points[1].0, points[1].1),
                ],
                10.0 * scale,
                limb_color,
            )?;
            canvas.draw(&line, DrawParam::default());
        }
        Ok(())
    }
}

impl MiniGame for TrafficRunner {
    fn update(
        &mut self,
        ctx: &mut Context,
        _player: &mut MiniGameContext<'_>,
    ) -> GameResult<MiniGameAction> {
        self.update_model(ctx.time.delta().as_secs_f32().min(0.1));
        Ok(MiniGameAction::None)
    }

    fn draw(
        &mut self,
        ctx: &mut Context,
        canvas: &mut graphics::Canvas,
        viewport: MiniGameViewport,
    ) -> GameResult {
        self.draw_rect(
            ctx,
            canvas,
            viewport,
            Rect::new(
                0.0,
                0.0,
                self.settings.logical_width,
                self.settings.logical_height,
            ),
            Color::new(0.05, 0.18, 0.11, 1.0),
        )?;
        self.draw_rect(
            ctx,
            canvas,
            viewport,
            Rect::new(
                self.settings.road_left,
                0.0,
                self.settings.road_width,
                self.settings.logical_height,
            ),
            Color::new(0.12, 0.14, 0.16, 1.0),
        )?;

        let dash_offset = (self.distance * 2.0) % 150.0;
        for divider in 1..3 {
            let x =
                self.settings.road_left + (self.settings.road_width / 3.0) * divider as f32 - 5.0;
            let mut y = -150.0 + dash_offset;
            while y < self.settings.logical_height {
                self.draw_rect(
                    ctx,
                    canvas,
                    viewport,
                    Rect::new(x, y, 10.0, 78.0),
                    Color::new(0.92, 0.90, 0.72, 0.9),
                )?;
                y += 150.0;
            }
        }

        for obstacle in &self.obstacles {
            self.draw_car(ctx, canvas, viewport, *obstacle)?;
        }
        self.draw_runner(ctx, canvas, viewport)?;

        self.draw_text(
            ctx,
            canvas,
            viewport,
            Label {
                text: format!("Distance  {:05.0} m", self.distance),
                at: [55.0, 38.0],
                size: 34.0,
                centered: false,
            },
        )?;
        self.draw_text(
            ctx,
            canvas,
            viewport,
            Label {
                text: "A/D or arrows to change lanes".into(),
                at: [55.0, 84.0],
                size: 22.0,
                centered: false,
            },
        )?;

        if self.game_over {
            self.draw_rect(
                ctx,
                canvas,
                viewport,
                Rect::new(350.0, 280.0, 900.0, 340.0),
                Color::new(0.02, 0.02, 0.03, 0.92),
            )?;
            self.draw_text(
                ctx,
                canvas,
                viewport,
                Label {
                    text: crate::ui_text::get("minigame_run_over"),
                    at: [800.0, 330.0],
                    size: 62.0,
                    centered: true,
                },
            )?;
            self.draw_text(
                ctx,
                canvas,
                viewport,
                Label {
                    text: format!("Final distance: {:.0} m", self.distance),
                    at: [800.0, 430.0],
                    size: 38.0,
                    centered: true,
                },
            )?;
            self.draw_text(
                ctx,
                canvas,
                viewport,
                Label {
                    text: crate::ui_text::get("minigame_return_hint"),
                    at: [800.0, 525.0],
                    size: 28.0,
                    centered: true,
                },
            )?;
        }

        Ok(())
    }

    fn key_down(
        &mut self,
        keycode: KeyCode,
        repeated: bool,
        _player: &mut MiniGameContext<'_>,
    ) -> GameResult<MiniGameAction> {
        if repeated {
            return Ok(MiniGameAction::None);
        }
        if self.game_over {
            return Ok(if matches!(keycode, KeyCode::Return | KeyCode::Space) {
                MiniGameAction::Finish(
                    MiniGameOutcome::new("game_over")
                        .with_metric("distance", self.distance.round() as i64),
                )
            } else {
                MiniGameAction::None
            });
        }

        match keycode {
            KeyCode::Left | KeyCode::A => self.player_lane = self.player_lane.saturating_sub(1),
            KeyCode::Right | KeyCode::D => self.player_lane = (self.player_lane + 1).min(2),
            _ => {}
        }
        Ok(MiniGameAction::None)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_settings() -> TrafficRunnerSettings {
        let definition = crate::game_config::get()
            .minigame("traffic_runner")
            .unwrap();
        parse_settings(definition.settings.value()).unwrap()
    }

    fn test_game(seed: u64) -> TrafficRunner {
        TrafficRunner::with_seed(test_settings(), seed)
    }

    fn press(game: &mut TrafficRunner, keycode: KeyCode, repeated: bool) -> MiniGameAction {
        let player = crate::player::default_player();
        let mut context = MiniGameContext::new(&player);
        game.key_down(keycode, repeated, &mut context).unwrap()
    }

    #[test]
    fn lane_movement_is_clamped() {
        let mut game = test_game(1);
        press(&mut game, KeyCode::Left, false);
        press(&mut game, KeyCode::Left, false);
        assert_eq!(game.player_lane, 0);
        press(&mut game, KeyCode::Right, false);
        press(&mut game, KeyCode::Right, false);
        press(&mut game, KeyCode::Right, false);
        assert_eq!(game.player_lane, 2);
    }

    #[test]
    fn repeated_keys_do_not_move_multiple_lanes() {
        let mut game = test_game(2);
        press(&mut game, KeyCode::Left, true);
        assert_eq!(game.player_lane, 1);
    }

    #[test]
    fn obstacles_move_and_are_cleaned_up() {
        let mut game = test_game(3);
        game.obstacles.push(Obstacle { lane: 0, y: 0.0 });
        game.obstacles.push(Obstacle {
            lane: 2,
            y: game.settings.logical_height + game.settings.car_height - 1.0,
        });
        game.update_model(0.1);
        assert_eq!(game.obstacles.len(), 1);
        assert!(game.obstacles[0].y > 0.0);
    }

    #[test]
    fn collision_freezes_until_acknowledged() {
        let mut game = test_game(4);
        game.obstacles.push(Obstacle {
            lane: 1,
            y: game.settings.player_y,
        });
        game.update_model(0.01);
        assert!(game.game_over);
        assert_eq!(press(&mut game, KeyCode::Left, false), MiniGameAction::None);
        assert_eq!(
            press(&mut game, KeyCode::Return, false),
            MiniGameAction::Finish(MiniGameOutcome::new("game_over").with_metric("distance", 0))
        );
    }

    #[test]
    fn non_overlapping_car_does_not_collide() {
        let mut game = test_game(5);
        game.obstacles.push(Obstacle {
            lane: 0,
            y: game.settings.player_y,
        });
        game.update_model(0.01);
        assert!(!game.game_over);
    }

    #[test]
    fn score_and_difficulty_progress_with_caps() {
        let mut game = test_game(6);
        game.update_model(0.5);
        assert!(game.distance > 0.0);
        game.elapsed = 10_000.0;
        game.update_difficulty();
        assert_eq!(game.speed, game.settings.max_speed);
        assert_eq!(game.spawn_interval, game.settings.min_spawn_interval);
    }

    #[test]
    fn spawning_never_completes_a_three_lane_wall() {
        let mut game = test_game(7);
        game.obstacles.push(Obstacle { lane: 0, y: 0.0 });
        game.obstacles.push(Obstacle { lane: 1, y: 0.0 });
        game.spawn_obstacle();
        assert!(!game.obstacles.iter().any(|obstacle| obstacle.lane == 2));
    }
}
