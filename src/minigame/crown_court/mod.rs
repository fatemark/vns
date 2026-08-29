//! Crown & Court — the collectible card mini-game. The implementation follows the extension
//! contract in `resources/game/README.md`: everything variable lives in the configured
//! `settings` object, cards are ordinary inventory items awarded with `$items`, and story
//! integration happens through generic script variables:
//!
//! - `$set crown_court_opponent N` selects the opponent (index into the configured list).
//! - `$set crown_court_queen N` selects the Harem Queen (1-based index; 0 = configured default).
//! - The configured outcomes write `crown_court_result` (1 victory, 2 defeat, 3 draw).
//!
//! The player's deck is assembled automatically from owned card items, padded with the
//! configured loaner `starter_deck` while the collection is small.

mod ai;
mod data;
mod engine;
mod view;

use std::collections::HashMap;
use std::rc::Rc;

use ggez::event::MouseButton;
use ggez::graphics;
use ggez::input::keyboard::KeyCode;
use ggez::{Context, GameResult};
use rand::rngs::StdRng;
use rand::SeedableRng;
use serde_json::Value;

use super::{
    MiniGame, MiniGameAction, MiniGameContext, MiniGameOutcome, MiniGameRegistration,
    MiniGameViewport,
};
use crate::audio_manager::AudioCommand;
use data::{CrownCourtSettings, Difficulty, OpponentDef, DECK_SIZE, PRESTIGE_CAP};
use engine::{Engine, Event, MatchResult, Phase, Side};
use view::ViewState;

pub(super) const REGISTRATION: MiniGameRegistration = MiniGameRegistration {
    implementation: "crown_court",
    outcomes: &["victory", "defeat", "draw"],
    metrics: &["player_rounds", "opponent_rounds"],
    create,
    validate_settings,
};

const OPPONENT_VARIABLE: &str = "crown_court_opponent";
const QUEEN_VARIABLE: &str = "crown_court_queen";
const AI_TURN_DELAY: f32 = 0.9;

fn parse_settings(value: &Value) -> Result<CrownCourtSettings, String> {
    serde_json::from_value(value.clone())
        .map_err(|error| format!("invalid crown court settings: {}", error))
}

fn validate_settings(value: &Value) -> Result<(), String> {
    let settings = parse_settings(value)?;
    let errors = data::validate(&settings);
    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors.join("; "))
    }
}

fn create(value: &Value) -> Result<Box<dyn MiniGame>, String> {
    let settings = parse_settings(value)?;
    let errors = data::validate(&settings);
    if !errors.is_empty() {
        return Err(errors.join("; "));
    }
    Ok(Box::new(CrownCourt::new(
        Rc::new(settings),
        StdRng::from_entropy(),
    )))
}

pub(crate) struct CrownCourt {
    db: Rc<CrownCourtSettings>,
    engine: Option<Engine>,
    opponent: Option<OpponentDef>,
    rng: Option<StdRng>,
    ai_rng: StdRng,
    ai_timer: f32,
    view: ViewState,
    images: view::ImageCacheMap,
    /// Resolved sound-effect paths; `None` caches a missing file so it is probed once.
    sound_paths: HashMap<&'static str, Option<String>>,
    rewards_granted: bool,
}

impl CrownCourt {
    fn new(db: Rc<CrownCourtSettings>, mut rng: StdRng) -> Self {
        use rand::Rng;
        let ai_rng = StdRng::seed_from_u64(rng.gen());
        Self {
            db,
            engine: None,
            opponent: None,
            rng: Some(rng),
            ai_rng,
            ai_timer: 0.0,
            view: ViewState::default(),
            images: HashMap::new(),
            sound_paths: HashMap::new(),
            rewards_granted: false,
        }
    }

    /// Sound stems map to optional files under `resources/sounds/crown_court/`; a missing
    /// file simply mutes that effect.
    fn sound_command(&mut self, stem: &'static str) -> Option<AudioCommand> {
        let path = self.sound_paths.entry(stem).or_insert_with(|| {
            ["wav", "mp3", "ogg"].iter().find_map(|ext| {
                let file = std::path::Path::new("resources/sounds/crown_court")
                    .join(format!("{}.{}", stem, ext));
                file.exists()
                    .then(|| format!("/sounds/crown_court/{}.{}", stem, ext))
            })
        });
        path.clone().map(|path| AudioCommand::PlaySfx {
            path,
            looped: false,
            persistent: false,
        })
    }

    /// The match starts on the first callback that can see the player: the opponent and queen
    /// come from script variables, the deck from the owned card items.
    fn ensure_started(&mut self, player: &MiniGameContext<'_>) {
        if self.engine.is_some() {
            return;
        }
        let rng = self.rng.take().unwrap_or_else(StdRng::from_entropy);

        let opponent_index = usize::try_from(player.script_variable(OPPONENT_VARIABLE))
            .ok()
            .filter(|index| *index < self.db.opponents.len())
            .unwrap_or(0);
        let opponent = self.db.opponents[opponent_index].clone();

        let queen_choice = player.script_variable(QUEEN_VARIABLE);
        let queen_index = usize::try_from(queen_choice)
            .ok()
            .filter(|value| (1..=self.db.queens.len()).contains(value))
            .map(|value| value - 1)
            .or_else(|| self.db.queen_index(&self.db.default_queen));

        let player_deck = self.build_player_deck(player, queen_index);
        let opponent_deck: Vec<usize> = opponent
            .deck
            .iter()
            .filter_map(|id| self.db.card_index(id))
            .collect();
        let opponent_queen = opponent
            .queen
            .as_ref()
            .and_then(|id| self.db.queen_index(id));

        self.engine = Some(Engine::new(
            self.db.clone(),
            player_deck,
            queen_index,
            self.db.leader.kind,
            opponent_deck,
            opponent_queen,
            rng,
        ));
        self.opponent = Some(opponent);
    }

    /// Owned cards first (best prestige first, respecting copy limits and the prestige cap),
    /// then loaner cards from the configured starter deck until the deck is full.
    fn build_player_deck(
        &self,
        player: &MiniGameContext<'_>,
        queen_index: Option<usize>,
    ) -> Vec<usize> {
        let excluded: Option<&str> = queen_index
            .and_then(|index| self.db.queens[index].excludes_card.as_deref());
        let is_excluded = |id: &str| excluded.is_some_and(|blocked| blocked.eq_ignore_ascii_case(id));

        let mut deck: Vec<usize> = Vec::new();
        let mut prestige = 0;
        let push_copy = |deck: &mut Vec<usize>, prestige: &mut i32, index: usize| -> bool {
            let card = &self.db.cards[index];
            if deck.len() >= DECK_SIZE
                || is_excluded(&card.id)
                || *prestige + card.prestige > PRESTIGE_CAP
            {
                return false;
            }
            let copies = deck.iter().filter(|other| **other == index).count() as u32;
            if copies >= card.rarity.copy_limit() {
                return false;
            }
            deck.push(index);
            *prestige += card.prestige;
            true
        };

        let mut owned: Vec<(usize, u32)> = self
            .db
            .cards
            .iter()
            .enumerate()
            .filter_map(|(index, card)| {
                let count = player.item_count(&card.id).clamp(0, i64::from(u32::MAX)) as u32;
                (count > 0).then_some((index, count.min(card.rarity.copy_limit())))
            })
            .collect();
        owned.sort_by_key(|(index, _)| -self.db.cards[*index].prestige);
        for (index, copies) in owned {
            for _ in 0..copies {
                push_copy(&mut deck, &mut prestige, index);
            }
        }

        for id in &self.db.starter_deck {
            if deck.len() >= DECK_SIZE {
                break;
            }
            if let Some(index) = self.db.card_index(id) {
                push_copy(&mut deck, &mut prestige, index);
            }
        }
        deck
    }

    fn difficulty(&self) -> Difficulty {
        self.opponent
            .as_ref()
            .map(|opponent| opponent.difficulty)
            .unwrap_or(Difficulty::Easy)
    }

    /// Grants victory rewards exactly once, then reports the configured outcome.
    fn finish(&mut self, player: &mut MiniGameContext<'_>) -> GameResult<MiniGameAction> {
        let Some(engine) = &self.engine else {
            return Ok(MiniGameAction::None);
        };
        let Some(result) = engine.result else {
            return Ok(MiniGameAction::None);
        };

        if result == MatchResult::Victory && !self.rewards_granted {
            self.rewards_granted = true;
            if let Some(opponent) = &self.opponent {
                if let Some(reward) = &opponent.reward_card {
                    if player.item_count(reward) == 0 {
                        player.give_item(reward.clone(), 1)?;
                    }
                }
                if let Some(amount) = opponent.reward_money {
                    player.try_change_resource("money", amount, "Crown & Court winnings")?;
                }
            }
        }

        let name = match result {
            MatchResult::Victory => "victory",
            MatchResult::Defeat => "defeat",
            MatchResult::Draw => "draw",
        };
        let outcome = MiniGameOutcome::new(name)
            .with_metric(
                "player_rounds",
                i64::from(engine.side(Side::Player).rounds_won),
            )
            .with_metric(
                "opponent_rounds",
                i64::from(engine.side(Side::Opponent).rounds_won),
            );
        Ok(MiniGameAction::Finish(outcome))
    }

    fn run_ai_turn(&mut self) {
        let difficulty = self.difficulty();
        let Some(engine) = &mut self.engine else {
            return;
        };
        if engine.phase != Phase::Turn(Side::Opponent) || engine.pending.is_some() {
            return;
        }
        let action = ai::choose(engine, difficulty, &mut self.ai_rng);
        let applied = match action {
            ai::AiAction::Pass => engine.pass(Side::Opponent),
            ai::AiAction::Play { hand, row, targets } => {
                engine.play_card(Side::Opponent, hand, row).and_then(|()| {
                    targets
                        .into_iter()
                        .try_for_each(|target| engine.resolve_target(target))
                })
            }
            ai::AiAction::Queen { row, targets } => {
                engine.deploy_queen(Side::Opponent, row).and_then(|()| {
                    targets
                        .into_iter()
                        .try_for_each(|target| engine.resolve_target(target))
                })
            }
        };
        // The AI only produces simulated-legal actions; passing is the safe recovery if the
        // engine still rejects one.
        if applied.is_err() {
            let _ = engine.pass(Side::Opponent);
        }
    }
}

impl MiniGame for CrownCourt {
    fn update(
        &mut self,
        ctx: &mut Context,
        player: &mut MiniGameContext<'_>,
    ) -> GameResult<MiniGameAction> {
        self.ensure_started(player);
        let dt = ctx.time.delta().as_secs_f32().min(0.1);
        self.view.tick(dt);

        if let Some(engine) = &self.engine {
            if engine.phase == Phase::Turn(Side::Opponent) && engine.pending.is_none() {
                self.ai_timer += dt;
                if self.ai_timer >= AI_TURN_DELAY {
                    self.ai_timer = 0.0;
                    self.run_ai_turn();
                }
            } else {
                self.ai_timer = 0.0;
            }
        }
        Ok(MiniGameAction::None)
    }

    fn draw(
        &mut self,
        ctx: &mut Context,
        canvas: &mut graphics::Canvas,
        viewport: MiniGameViewport,
    ) -> GameResult {
        let Some(engine) = &self.engine else {
            return Ok(());
        };
        view::draw(
            ctx,
            canvas,
            viewport,
            engine,
            self.opponent.as_ref(),
            &self.db,
            &mut self.view,
            &mut self.images,
        )
    }

    fn key_down(
        &mut self,
        keycode: KeyCode,
        repeated: bool,
        player: &mut MiniGameContext<'_>,
    ) -> GameResult<MiniGameAction> {
        if repeated {
            return Ok(MiniGameAction::None);
        }
        let Some(engine) = &mut self.engine else {
            return Ok(MiniGameAction::None);
        };
        match keycode {
            KeyCode::Return | KeyCode::Space => match engine.phase {
                Phase::Mulligan => engine.finish_mulligan(),
                Phase::RoundOver { .. } => engine.advance_round(),
                Phase::MatchOver => return self.finish(player),
                Phase::Turn(_) => {}
            },
            _ => {}
        }
        Ok(MiniGameAction::None)
    }

    fn mouse_button_down(
        &mut self,
        button: MouseButton,
        x: f32,
        y: f32,
        viewport: MiniGameViewport,
        player: &mut MiniGameContext<'_>,
    ) -> GameResult<MiniGameAction> {
        self.ensure_started(player);
        let Some(engine) = &mut self.engine else {
            return Ok(MiniGameAction::None);
        };
        let click = view::handle_mouse_down(engine, &mut self.view, button, x, y, viewport);
        if click == view::ClickResult::FinishRequested {
            return self.finish(player);
        }
        Ok(MiniGameAction::None)
    }

    fn mouse_button_up(
        &mut self,
        button: MouseButton,
        x: f32,
        y: f32,
        viewport: MiniGameViewport,
        _player: &mut MiniGameContext<'_>,
    ) -> GameResult<MiniGameAction> {
        let Some(engine) = &mut self.engine else {
            return Ok(MiniGameAction::None);
        };
        view::handle_mouse_up(engine, &mut self.view, button, x, y, viewport);
        Ok(MiniGameAction::None)
    }

    fn take_audio_commands(&mut self) -> Vec<AudioCommand> {
        let mut stems: Vec<&'static str> = self.view.sfx.drain(..).collect();
        if let Some(engine) = &mut self.engine {
            for event in engine.events.drain(..) {
                let stem = match event {
                    Event::CardPlayed => "card_play",
                    Event::MulliganReplaced => "card_replace",
                    Event::Drew => "draw",
                    Event::Passed => "pass",
                    Event::QueenDeployed => "queen_deploy",
                    Event::LeaderUsed => "leader",
                    Event::Disrupted => "disrupt",
                    Event::Moved => "move",
                    Event::Boosted => "boost",
                    Event::RoundEnded(Some(Side::Player)) => "round_win",
                    Event::RoundEnded(Some(Side::Opponent)) => "round_lose",
                    Event::MatchEnded(MatchResult::Victory) => "match_win",
                    Event::MatchEnded(MatchResult::Defeat) => "match_lose",
                    Event::RoundEnded(None) | Event::MatchEnded(MatchResult::Draw) => continue,
                };
                stems.push(stem);
            }
        }
        stems
            .into_iter()
            .filter_map(|stem| self.sound_command(stem))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::player::default_player;
    use crate::quests::Item;

    fn settings() -> Rc<CrownCourtSettings> {
        let definition = crate::game_config::get().minigame("crown_court").unwrap();
        Rc::new(parse_settings(definition.settings.value()).unwrap())
    }

    #[test]
    fn configured_settings_validate() {
        let definition = crate::game_config::get().minigame("crown_court").unwrap();
        validate_settings(definition.settings.value()).unwrap();
    }

    #[test]
    fn player_deck_pads_with_starter_cards_and_respects_copy_limits() {
        let db = settings();
        let game = CrownCourt::new(db.clone(), StdRng::seed_from_u64(1));
        let mut player = default_player();
        // Own five copies of one epic and two commons: the epic is capped at one copy.
        let epic = db
            .cards
            .iter()
            .find(|card| card.rarity == data::Rarity::Epic)
            .unwrap();
        player.inventory.push(Item {
            item: epic.id.clone(),
            amount: 5,
        });
        let context = MiniGameContext::new(&player);
        let deck = game.build_player_deck(&context, None);

        assert_eq!(deck.len(), DECK_SIZE);
        let epic_index = db.card_index(&epic.id).unwrap();
        let epic_copies = deck.iter().filter(|index| **index == epic_index).count();
        assert_eq!(epic_copies, 1);
        let prestige: i32 = deck.iter().map(|index| db.cards[*index].prestige).sum();
        assert!(prestige <= PRESTIGE_CAP, "prestige {} over cap", prestige);
    }

    #[test]
    fn reigning_queen_excludes_her_own_character_card() {
        let db = settings();
        let queen_index = db
            .queens
            .iter()
            .position(|queen| queen.excludes_card.is_some())
            .expect("a queen with a character-card version exists");
        let excluded = db.queens[queen_index].excludes_card.clone().unwrap();
        let game = CrownCourt::new(db.clone(), StdRng::seed_from_u64(2));
        let mut player = default_player();
        player.inventory.push(Item {
            item: excluded.clone(),
            amount: 1,
        });
        let context = MiniGameContext::new(&player);
        let deck = game.build_player_deck(&context, Some(queen_index));
        let excluded_index = db.card_index(&excluded).unwrap();
        assert!(!deck.contains(&excluded_index));
    }

    #[test]
    fn victory_awards_the_opponent_reward_card_once() {
        let db = settings();
        let opponent = db
            .opponents
            .iter()
            .find(|opponent| opponent.reward_card.is_some())
            .expect("an opponent with a reward card exists")
            .clone();
        let reward = opponent.reward_card.clone().unwrap();

        let mut game = CrownCourt::new(db.clone(), StdRng::seed_from_u64(3));
        let player = default_player();
        {
            let context = MiniGameContext::new(&player);
            game.ensure_started(&context);
        }
        game.opponent = Some(opponent);
        let engine = game.engine.as_mut().unwrap();
        engine.result = Some(MatchResult::Victory);
        engine.phase = Phase::MatchOver;

        let mut player = default_player();
        let commands = {
            let mut context = MiniGameContext::new(&player);
            let action = game.finish(&mut context).unwrap();
            assert!(matches!(action, MiniGameAction::Finish(_)));
            context.into_commands()
        };
        crate::minigame::apply_runtime_commands(&mut player, commands).unwrap();
        assert_eq!(
            player
                .inventory
                .iter()
                .find(|item| item.item.eq_ignore_ascii_case(&reward))
                .map(|item| item.amount),
            Some(1)
        );

        // A second finish call (or a rematch in the same instance) does not duplicate it.
        let commands = {
            let mut context = MiniGameContext::new(&player);
            game.finish(&mut context).unwrap();
            context.into_commands()
        };
        assert!(commands.is_empty());
    }

    #[test]
    fn full_match_against_every_difficulty_reaches_an_outcome() {
        use data::Row;
        let db = settings();
        for (index, opponent) in db.opponents.iter().enumerate() {
            let mut game = CrownCourt::new(db.clone(), StdRng::seed_from_u64(index as u64));
            let mut player = default_player();
            player.script_variables.insert(
                OPPONENT_VARIABLE.to_string(),
                i64::try_from(index).unwrap(),
            );
            let context = MiniGameContext::new(&player);
            game.ensure_started(&context);
            assert_eq!(game.opponent.as_ref().unwrap().id, opponent.id);

            let engine = game.engine.as_mut().unwrap();
            engine.finish_mulligan();
            let mut guard = 0;
            loop {
                guard += 1;
                assert!(guard < 300, "match against '{}' did not end", opponent.id);
                match engine.phase {
                    Phase::Turn(Side::Player) => {
                        if !engine.side(Side::Player).hand.is_empty()
                            && engine.side(Side::Player).turns < 4
                        {
                            engine.play_card(Side::Player, 0, Row::Inner).unwrap();
                            while let Some(pending) = engine.pending.clone() {
                                let targets = engine.valid_targets(&pending, Side::Player);
                                engine.resolve_target(targets[0]).unwrap();
                            }
                        } else {
                            engine.pass(Side::Player).unwrap();
                        }
                    }
                    Phase::Turn(Side::Opponent) => {
                        let action =
                            ai::choose(engine, opponent.difficulty, &mut StdRng::seed_from_u64(9));
                        match action {
                            ai::AiAction::Pass => engine.pass(Side::Opponent).unwrap(),
                            ai::AiAction::Play { hand, row, targets } => {
                                engine.play_card(Side::Opponent, hand, row).unwrap();
                                for target in targets {
                                    engine.resolve_target(target).unwrap();
                                }
                            }
                            ai::AiAction::Queen { row, targets } => {
                                engine.deploy_queen(Side::Opponent, row).unwrap();
                                for target in targets {
                                    engine.resolve_target(target).unwrap();
                                }
                            }
                        }
                    }
                    Phase::RoundOver { .. } => engine.advance_round(),
                    Phase::MatchOver => break,
                    Phase::Mulligan => unreachable!(),
                }
            }
            assert!(engine.result.is_some());
        }
    }
}
