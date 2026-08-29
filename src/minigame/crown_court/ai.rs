//! Opponent decision making. All difficulties share one evaluation core: candidate actions are
//! simulated on a cloned engine and scored by the resulting board delta. Difficulty changes how
//! the score is used — easy adds noise and picks loosely, normal plays greedily, hard adds card
//! economy: securing won rounds cheaply and conceding hopeless ones.

use rand::rngs::StdRng;
use rand::Rng;

use super::data::{Difficulty, Row};
use super::engine::{Engine, Phase, Side, MAX_TURNS_PER_ROUND};

const ME: Side = Side::Opponent;

#[derive(Clone, Debug, PartialEq)]
pub(super) enum AiAction {
    Pass,
    Play {
        hand: usize,
        row: Row,
        targets: Vec<usize>,
    },
    Queen {
        row: Row,
        targets: Vec<usize>,
    },
}

struct Candidate {
    action: AiAction,
    /// Board delta (my total minus the player's) after the simulated action.
    delta: i32,
    /// Printed strength invested, used by hard AI to close rounds cheaply.
    cost: i32,
}

/// Chooses the opponent's next action. Callers guarantee it is the opponent's turn with no
/// pending effect.
pub(super) fn choose(engine: &Engine, difficulty: Difficulty, rng: &mut StdRng) -> AiAction {
    debug_assert_eq!(engine.phase, Phase::Turn(ME));

    let delta_now = engine.side_total(ME) - engine.side_total(ME.other());
    let player_passed = engine.side(ME.other()).passed;
    let candidates = enumerate(engine);

    if candidates.is_empty() {
        return AiAction::Pass;
    }

    // A secured round is never played into: passing ends it while ahead.
    if player_passed && delta_now > 0 {
        return AiAction::Pass;
    }

    if player_passed {
        // Behind with the player locked out: catch up if any sequence can, otherwise concede.
        if !can_recover(engine, delta_now) {
            return AiAction::Pass;
        }
        return match difficulty {
            Difficulty::Hard => {
                // Close as cheaply as possible: the weakest play that still takes the lead.
                candidates
                    .iter()
                    .filter(|candidate| candidate.delta > 0)
                    .min_by_key(|candidate| candidate.cost)
                    .or_else(|| candidates.iter().max_by_key(|candidate| candidate.delta))
                    .map(|candidate| candidate.action.clone())
                    .unwrap_or(AiAction::Pass)
            }
            _ => best_action(&candidates, difficulty, rng),
        };
    }

    // Open round: decide between developing and strategic passing.
    match difficulty {
        Difficulty::Easy => {
            if delta_now < -14 || rng.gen_ratio(1, 12) {
                return AiAction::Pass;
            }
        }
        Difficulty::Normal => {
            if delta_now < 0 && !can_recover(engine, delta_now) {
                return AiAction::Pass;
            }
        }
        Difficulty::Hard => {
            if delta_now < 0 && !can_recover(engine, delta_now) {
                return AiAction::Pass;
            }
            // Concede an expensive first round rather than bleeding the whole hand into it.
            let invested =
                |side: Side| engine.units.iter().filter(|unit| unit.side == side).count() as i32;
            let match_point_against = engine.side(ME.other()).rounds_won == 1;
            if engine.round == 1
                && !match_point_against
                && delta_now < -10
                && invested(ME.other()) - invested(ME) >= 2
            {
                return AiAction::Pass;
            }
        }
    }

    best_action(&candidates, difficulty, rng)
}

fn best_action(candidates: &[Candidate], difficulty: Difficulty, rng: &mut StdRng) -> AiAction {
    let mut scored: Vec<(i32, &Candidate)> = candidates
        .iter()
        .map(|candidate| {
            let noise = match difficulty {
                Difficulty::Easy => rng.gen_range(-3..=3),
                Difficulty::Normal => rng.gen_range(-1..=1),
                Difficulty::Hard => 0,
            };
            (candidate.delta + noise, candidate)
        })
        .collect();
    scored.sort_by_key(|(score, _)| -*score);

    let pick = match difficulty {
        Difficulty::Easy => rng.gen_range(0..scored.len().min(3)),
        _ => 0,
    };
    scored[pick].1.action.clone()
}

/// Whether the remaining turns and hand can plausibly cover the current deficit.
fn can_recover(engine: &Engine, delta_now: i32) -> bool {
    if delta_now >= 0 {
        return true;
    }
    let state = engine.side(ME);
    let remaining_turns = (MAX_TURNS_PER_ROUND - state.turns) as usize;
    let mut strengths: Vec<i32> = state
        .hand
        .iter()
        .map(|card| engine.db.cards[*card].strength + 2)
        .collect();
    if engine.can_deploy_queen(ME) {
        if let Some(queen) = state.queen {
            strengths.push(engine.db.queens[queen].strength + 1);
        }
    }
    strengths.sort_unstable_by_key(|strength| -*strength);
    let potential: i32 = strengths.iter().take(remaining_turns).sum();
    potential >= -delta_now
}

fn enumerate(engine: &Engine) -> Vec<Candidate> {
    let mut candidates = Vec::new();
    let hand = &engine.side(ME).hand;

    for hand_index in 0..hand.len() {
        // Identical copies produce identical candidates; simulate the first only.
        if hand[..hand_index].contains(&hand[hand_index]) {
            continue;
        }
        for row in [Row::Court, Row::Inner] {
            if let Some(candidate) = simulate(engine, hand_index, row, false) {
                candidates.push(candidate);
            }
        }
    }

    if queen_timing_allows(engine) {
        for row in [Row::Court, Row::Inner] {
            if let Some(candidate) = simulate(engine, 0, row, true) {
                candidates.push(candidate);
            }
        }
    }
    candidates
}

/// The queen is held back in round one unless she immediately steals a round the player has
/// already passed on. Every difficulty shares this restraint so casual matches stay winnable.
fn queen_timing_allows(engine: &Engine) -> bool {
    if !engine.can_deploy_queen(ME) {
        return false;
    }
    if engine.round >= 2 {
        return true;
    }
    let behind = engine.side_total(ME) < engine.side_total(ME.other());
    engine.side(ME.other()).passed && behind
}

fn simulate(engine: &Engine, hand_index: usize, row: Row, queen: bool) -> Option<Candidate> {
    let mut sim = engine.clone();
    let cost;
    if queen {
        let queen_index = sim.side(ME).queen?;
        cost = sim.db.queens[queen_index].strength + 4;
        sim.deploy_queen(ME, row).ok()?;
    } else {
        let card_index = *sim.side(ME).hand.get(hand_index)?;
        cost = sim.db.cards[card_index].strength;
        sim.play_card(ME, hand_index, row).ok()?;
    }

    // Deploy effects resolve greedily: try every target and keep the best board delta.
    let mut targets = Vec::new();
    while let Some(pending) = sim.pending.clone() {
        let options = sim.valid_targets(&pending, ME);
        let mut best: Option<(i32, usize, Engine)> = None;
        for target in options {
            let mut attempt = sim.clone();
            if attempt.resolve_target(target).is_err() {
                continue;
            }
            let delta = attempt.side_total(ME) - attempt.side_total(ME.other());
            if best
                .as_ref()
                .is_none_or(|(previous, _, _)| delta > *previous)
            {
                best = Some((delta, target, attempt));
            }
        }
        let (_, target, next) = best?;
        targets.push(target);
        sim = next;
    }

    let delta = sim.side_total(ME) - sim.side_total(ME.other());
    let action = if queen {
        AiAction::Queen { row, targets }
    } else {
        AiAction::Play {
            hand: hand_index,
            row,
            targets,
        }
    };
    Some(Candidate {
        action,
        delta,
        cost,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::minigame::crown_court::data::LeaderKind;
    use crate::minigame::crown_court::engine::{Unit, UnitKind};
    use rand::SeedableRng;
    use std::rc::Rc;

    fn engine_with(player: &[&str], opponent: &[&str]) -> Engine {
        let definition = crate::game_config::get().minigame("crown_court").unwrap();
        let db: Rc<crate::minigame::crown_court::data::CrownCourtSettings> =
            Rc::new(serde_json::from_value(definition.settings.value().clone()).unwrap());
        let player_deck: Vec<usize> = player.iter().map(|id| db.card_index(id).unwrap()).collect();
        let opponent_deck: Vec<usize> = opponent
            .iter()
            .map(|id| db.card_index(id).unwrap())
            .collect();
        let mut engine = Engine::new(
            db,
            player_deck,
            None,
            LeaderKind::Charmer,
            opponent_deck,
            None,
            StdRng::seed_from_u64(11),
        );
        engine.finish_mulligan();
        engine
    }

    fn apply(engine: &mut Engine, action: AiAction) {
        match action {
            AiAction::Pass => engine.pass(ME).unwrap(),
            AiAction::Play { hand, row, targets } => {
                engine.play_card(ME, hand, row).unwrap();
                for target in targets {
                    engine.resolve_target(target).unwrap();
                }
            }
            AiAction::Queen { row, targets } => {
                engine.deploy_queen(ME, row).unwrap();
                for target in targets {
                    engine.resolve_target(target).unwrap();
                }
            }
        }
    }

    #[test]
    fn ai_passes_when_ahead_and_player_passed() {
        let mut engine = engine_with(&["cc_mina"], &["cc_mina", "cc_ruth"]);
        engine.phase = Phase::Turn(Side::Player);
        engine.pass(Side::Player).unwrap();
        assert_eq!(engine.phase, Phase::Turn(ME));

        let mut rng = StdRng::seed_from_u64(1);
        // Tied at zero: the AI develops instead of passing into a lost tie.
        let action = choose(&engine, Difficulty::Normal, &mut rng);
        assert_ne!(action, AiAction::Pass);
        apply(&mut engine, action);
        assert_eq!(engine.phase, Phase::Turn(ME));
        // Ahead with the player locked out: the round is secured by passing.
        let action = choose(&engine, Difficulty::Normal, &mut rng);
        assert_eq!(action, AiAction::Pass);
    }

    #[test]
    fn ai_stacks_command_synergy_in_one_row() {
        // Joy commands Leonis characters in her row; the AI should stack Esther with her.
        let mut engine = engine_with(&["cc_mina"], &["cc_joy", "cc_esther"]);
        engine.phase = Phase::Turn(ME);
        let mut rng = StdRng::seed_from_u64(2);
        let first = choose(&engine, Difficulty::Hard, &mut rng);
        apply(&mut engine, first);
        assert_eq!(engine.phase, Phase::Turn(Side::Player));
        engine.play_card(Side::Player, 0, Row::Court).unwrap();
        assert_eq!(engine.phase, Phase::Turn(ME));

        let second = choose(&engine, Difficulty::Hard, &mut rng);
        let AiAction::Play {
            row: second_row, ..
        } = &second
        else {
            panic!("expected a play, got {:?}", second);
        };
        let second_row = *second_row;
        apply(&mut engine, second);
        // Both AI units share one row, activating the command aura.
        let rows: Vec<Row> = engine
            .units
            .iter()
            .filter(|unit| unit.side == ME)
            .map(|unit| unit.row)
            .collect();
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0], second_row);
        assert_eq!(rows[0], rows[1]);
    }

    #[test]
    fn ai_concedes_a_lost_round_instead_of_bleeding_cards() {
        // The player passed with a massive board; one weak card cannot recover.
        let mut engine = engine_with(&["cc_joy"], &["cc_trucy"]);
        let strong = engine.db.card_index("cc_joy").unwrap();
        for order in 0..4 {
            engine.units.push(Unit {
                kind: UnitKind::Character(strong),
                side: Side::Player,
                row: Row::Court,
                perm: 0,
                disabled: false,
                protected: false,
                order,
            });
        }
        engine.sides[Side::Player.index()].passed = true;
        engine.phase = Phase::Turn(ME);

        let mut rng = StdRng::seed_from_u64(3);
        let action = choose(&engine, Difficulty::Hard, &mut rng);
        assert_eq!(action, AiAction::Pass);
    }

    #[test]
    fn ai_actions_are_always_legal_across_a_full_match() {
        for seed in 0..8 {
            let mut engine = engine_with(
                &[
                    "cc_lin", "cc_sara", "cc_mina", "cc_gwen", "cc_ruth", "cc_ada", "cc_erika",
                ],
                &[
                    "cc_joy",
                    "cc_esther",
                    "cc_gwen",
                    "cc_greta",
                    "cc_erika",
                    "cc_ruth",
                    "cc_mina",
                ],
            );
            let mut rng = StdRng::seed_from_u64(seed);
            let mut guard = 0;
            loop {
                guard += 1;
                assert!(guard < 200, "match did not terminate");
                match engine.phase {
                    Phase::Turn(Side::Player) => {
                        // A simple scripted player: play first card to the court, else pass.
                        if !engine.side(Side::Player).hand.is_empty()
                            && engine.side(Side::Player).turns < 3
                        {
                            engine.play_card(Side::Player, 0, Row::Court).unwrap();
                            while let Some(pending) = engine.pending.clone() {
                                let targets = engine.valid_targets(&pending, Side::Player);
                                engine.resolve_target(targets[0]).unwrap();
                            }
                        } else {
                            engine.pass(Side::Player).unwrap();
                        }
                    }
                    Phase::Turn(Side::Opponent) => {
                        let difficulty = match seed % 3 {
                            0 => Difficulty::Easy,
                            1 => Difficulty::Normal,
                            _ => Difficulty::Hard,
                        };
                        let action = choose(&engine, difficulty, &mut rng);
                        apply(&mut engine, action);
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
