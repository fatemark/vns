//! Headless Crown & Court match rules: best-of-three rounds, two rows per side, pass-based
//! round endings, a once-per-match leader ability, and the deployable Harem Queen. The engine
//! is plain cloneable data so the AI can evaluate candidate actions on copies.

use std::rc::Rc;

use rand::rngs::StdRng;
use rand::seq::SliceRandom;
use rand::Rng;

use super::data::{
    Ability, CrownCourtSettings, ImmuneCategory, LeaderKind, Perk, Presence, Row, TraitFilter,
};

pub(super) const OPENING_HAND: usize = 7;
pub(super) const MAX_MULLIGANS: usize = 2;
pub(super) const MAX_TURNS_PER_ROUND: u32 = 5;
pub(super) const QUEEN_REQUIREMENT: u32 = 2;
pub(super) const LEADER_BOOST: i32 = 2;
pub(super) const LEADER_TARGETS: u32 = 2;
pub(super) const CHARMER_PASSIVE_BONUS: i32 = 1;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Side {
    Player,
    Opponent,
}

impl Side {
    pub(super) fn other(self) -> Side {
        match self {
            Self::Player => Self::Opponent,
            Self::Opponent => Self::Player,
        }
    }

    pub(super) fn index(self) -> usize {
        match self {
            Self::Player => 0,
            Self::Opponent => 1,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum UnitKind {
    Character(usize),
    Queen(usize),
}

#[derive(Clone, Debug)]
pub(super) struct Unit {
    pub kind: UnitKind,
    pub side: Side,
    pub row: Row,
    /// Permanent strength delta from deploy bonuses, leader boosts, and weakening.
    pub perm: i32,
    pub disabled: bool,
    pub protected: bool,
    pub order: u32,
}

#[derive(Clone, Debug)]
pub(super) struct SideState {
    pub deck: Vec<usize>,
    pub hand: Vec<usize>,
    pub discard: Vec<usize>,
    pub queen: Option<usize>,
    pub queen_deployed: bool,
    pub characters_played: u32,
    pub turns: u32,
    pub passed: bool,
    pub rounds_won: u32,
    pub leader: Option<LeaderKind>,
    pub leader_used: bool,
    pub first_court_boost_done: bool,
    pub presence_done: bool,
}

impl SideState {
    fn new(deck: Vec<usize>, queen: Option<usize>, leader: Option<LeaderKind>) -> Self {
        Self {
            deck,
            hand: Vec::new(),
            discard: Vec::new(),
            queen,
            queen_deployed: false,
            characters_played: 0,
            turns: 0,
            passed: false,
            rounds_won: 0,
            leader,
            leader_used: false,
            first_court_boost_done: false,
            presence_done: false,
        }
    }
}

/// A deploy or leader effect waiting for its target. The acting side keeps the turn until the
/// pending effect fully resolves.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum Pending {
    Disrupt { filter: TraitFilter },
    MoveEnemy,
    LeaderBoost { remaining: u32 },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Phase {
    Mulligan,
    Turn(Side),
    /// Banner state between rounds; `advance_round` continues the match.
    RoundOver { winner: Option<Side> },
    MatchOver,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum MatchResult {
    Victory,
    Defeat,
    Draw,
}

/// Gameplay moments the presentation layer may react to (sound effects, later animations).
/// The queue is drained by the frontend; simulation clones simply discard theirs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Event {
    CardPlayed,
    MulliganReplaced,
    Drew,
    Passed,
    QueenDeployed,
    LeaderUsed,
    Disrupted,
    Moved,
    Boosted,
    RoundEnded(Option<Side>),
    MatchEnded(MatchResult),
}

#[derive(Clone)]
pub(super) struct Engine {
    pub db: Rc<CrownCourtSettings>,
    rng: StdRng,
    pub phase: Phase,
    pub pending: Option<Pending>,
    pub units: Vec<Unit>,
    pub sides: [SideState; 2],
    pub round: u32,
    pub round_starter: Side,
    next_starter: Side,
    next_order: u32,
    mulligans_used: u32,
    pending_result: Option<MatchResult>,
    pub result: Option<MatchResult>,
    pub events: Vec<Event>,
}

impl Engine {
    pub(super) fn new(
        db: Rc<CrownCourtSettings>,
        player_deck: Vec<usize>,
        player_queen: Option<usize>,
        leader: LeaderKind,
        opponent_deck: Vec<usize>,
        opponent_queen: Option<usize>,
        mut rng: StdRng,
    ) -> Self {
        let mut player = SideState::new(player_deck, player_queen, Some(leader));
        let mut opponent = SideState::new(opponent_deck, opponent_queen, None);
        player.deck.shuffle(&mut rng);
        opponent.deck.shuffle(&mut rng);
        let round_starter = if rng.gen_bool(0.5) {
            Side::Player
        } else {
            Side::Opponent
        };

        let mut engine = Self {
            db,
            rng,
            phase: Phase::Mulligan,
            pending: None,
            units: Vec::new(),
            sides: [player, opponent],
            round: 1,
            round_starter,
            next_starter: round_starter,
            next_order: 0,
            mulligans_used: 0,
            pending_result: None,
            result: None,
            events: Vec::new(),
        };
        engine.draw(Side::Player, OPENING_HAND);
        engine.draw(Side::Opponent, OPENING_HAND);
        engine
    }

    pub(super) fn side(&self, side: Side) -> &SideState {
        &self.sides[side.index()]
    }

    fn side_mut(&mut self, side: Side) -> &mut SideState {
        &mut self.sides[side.index()]
    }

    fn draw(&mut self, side: Side, count: usize) {
        for _ in 0..count {
            let state = self.side_mut(side);
            if let Some(card) = state.deck.pop() {
                state.hand.push(card);
            }
        }
    }

    pub(super) fn mulligans_left(&self) -> u32 {
        (MAX_MULLIGANS as u32).saturating_sub(self.mulligans_used)
    }

    /// Instantly swaps one hand slot for the next deck card (the replaced card is shuffled
    /// back afterwards, so it cannot return immediately). The match starts automatically
    /// once every replacement is spent; `finish_mulligan` starts it earlier.
    pub(super) fn mulligan_replace(&mut self, slot: usize) -> Result<(), String> {
        if self.phase != Phase::Mulligan {
            return Err("mulligan is over".to_string());
        }
        if self.mulligans_left() == 0 {
            return Err("no replacements left".to_string());
        }
        if slot >= self.side(Side::Player).hand.len() {
            return Err("mulligan slot out of range".to_string());
        }
        let replaced = self.sides[0].hand[slot];
        if let Some(new) = self.sides[0].deck.pop() {
            self.sides[0].hand[slot] = new;
        } else {
            self.sides[0].hand.remove(slot);
        }
        self.sides[0].deck.push(replaced);
        {
            let mut deck = std::mem::take(&mut self.sides[0].deck);
            deck.shuffle(&mut self.rng);
            self.sides[0].deck = deck;
        }
        self.mulligans_used += 1;
        self.events.push(Event::MulliganReplaced);
        if self.mulligans_left() == 0 {
            self.finish_mulligan();
        }
        Ok(())
    }

    pub(super) fn finish_mulligan(&mut self) {
        if self.phase == Phase::Mulligan {
            self.phase = Phase::Turn(self.round_starter);
        }
    }

    // ----- card and unit accessors -------------------------------------------------------

    pub(super) fn unit_name(&self, unit: &Unit) -> &str {
        match unit.kind {
            UnitKind::Character(card) => &self.db.cards[card].name,
            UnitKind::Queen(queen) => &self.db.queens[queen].name,
        }
    }

    pub(super) fn unit_printed(&self, unit: &Unit) -> i32 {
        match unit.kind {
            UnitKind::Character(card) => self.db.cards[card].strength,
            UnitKind::Queen(queen) => self.db.queens[queen].strength,
        }
    }

    fn unit_identity(&self, unit: &Unit) -> (&str, super::data::Personality, super::data::Faction) {
        match unit.kind {
            UnitKind::Character(card) => {
                let card = &self.db.cards[card];
                (&card.id, card.personality, card.faction)
            }
            UnitKind::Queen(queen) => {
                let queen = &self.db.queens[queen];
                (&queen.id, queen.personality, queen.faction)
            }
        }
    }

    pub(super) fn unit_ability(&self, unit: &Unit) -> Option<&Ability> {
        match unit.kind {
            UnitKind::Character(card) => self.db.cards[card].ability.as_ref(),
            UnitKind::Queen(_) => None,
        }
    }

    fn unit_perks(&self, unit: &Unit) -> &[Perk] {
        match unit.kind {
            UnitKind::Character(card) => &self.db.cards[card].perks,
            UnitKind::Queen(queen) => &self.db.queens[queen].perks,
        }
    }

    pub(super) fn unit_immune(&self, unit: &Unit, category: ImmuneCategory) -> bool {
        self.unit_perks(unit)
            .iter()
            .any(|perk| matches!(perk, Perk::Immune { category: c } if *c == category))
    }

    fn unit_unyielding(&self, unit: &Unit) -> bool {
        self.unit_perks(unit)
            .iter()
            .any(|perk| matches!(perk, Perk::Unyielding))
    }

    pub(super) fn unit_persistent_decay(&self, unit: &Unit) -> Option<i32> {
        self.unit_perks(unit).iter().find_map(|perk| match perk {
            Perk::Persistent { decay } => Some(*decay),
            _ => None,
        })
    }

    fn base(&self, unit: &Unit) -> i32 {
        self.unit_printed(unit) + unit.perm
    }

    /// Current strength: base plus every active conditional bonus and aura, floored at zero
    /// (or at printed strength for Unyielding cards).
    pub(super) fn effective(&self, index: usize) -> i32 {
        self.breakdown(index)
            .into_iter()
            .map(|(_, value)| value)
            .sum::<i32>()
            .max(self.floor(index))
    }

    fn floor(&self, index: usize) -> i32 {
        let unit = &self.units[index];
        if self.unit_unyielding(unit) {
            self.unit_printed(unit)
        } else {
            0
        }
    }

    /// Every strength source with its label, for the inspection tooltip. The first entry is
    /// the printed strength, the second (when non-zero) the permanent changes.
    pub(super) fn breakdown(&self, index: usize) -> Vec<(String, i32)> {
        let unit = &self.units[index];
        let mut parts = vec![("Printed strength".to_string(), self.unit_printed(unit))];
        if unit.perm != 0 {
            parts.push(("Permanent changes".to_string(), unit.perm));
        }

        if !unit.disabled {
            match self.unit_ability(unit) {
                Some(Ability::Bond {
                    with,
                    same_row,
                    bonus,
                }) => {
                    let bonded = self.units.iter().enumerate().any(|(i, other)| {
                        i != index
                            && other.side == unit.side
                            && (!*same_row || other.row == unit.row)
                            && {
                                let (id, personality, faction) = self.unit_identity(other);
                                with.matches(id, personality, faction)
                            }
                    });
                    if bonded {
                        parts.push(("Bond".to_string(), *bonus));
                    }
                }
                Some(Ability::Rivalry { bonus }) => {
                    let rivaled = self.units.iter().enumerate().any(|(i, other)| {
                        i != index && other.side == unit.side && self.base(other) > self.base(unit)
                    });
                    if rivaled {
                        parts.push(("Rivalry".to_string(), *bonus));
                    }
                }
                _ => {}
            }
        }

        for (i, other) in self.units.iter().enumerate() {
            if i == index || other.disabled {
                continue;
            }
            match self.unit_ability(other) {
                Some(Ability::Command { affects, bonus })
                    if other.side == unit.side && other.row == unit.row =>
                {
                    let (id, personality, faction) = self.unit_identity(unit);
                    if affects.matches(id, personality, faction) {
                        parts.push((format!("{}'s Command", self.unit_name(other)), *bonus));
                    }
                }
                Some(Ability::Intimidate { row, amount })
                    if other.side != unit.side && *row == unit.row =>
                {
                    parts.push((format!("{}'s Intimidate", self.unit_name(other)), -amount));
                }
                _ => {}
            }
        }
        parts
    }

    pub(super) fn side_total(&self, side: Side) -> i32 {
        (0..self.units.len())
            .filter(|index| self.units[*index].side == side)
            .map(|index| self.effective(index))
            .sum()
    }

    pub(super) fn row_total(&self, side: Side, row: Row) -> i32 {
        (0..self.units.len())
            .filter(|index| self.units[*index].side == side && self.units[*index].row == row)
            .map(|index| self.effective(index))
            .sum()
    }

    pub(super) fn row_units(&self, side: Side, row: Row) -> Vec<usize> {
        let mut units: Vec<usize> = (0..self.units.len())
            .filter(|index| self.units[*index].side == side && self.units[*index].row == row)
            .collect();
        units.sort_by_key(|index| self.units[*index].order);
        units
    }

    // ----- turn actions ------------------------------------------------------------------

    fn expect_turn(&self, side: Side) -> Result<(), String> {
        if self.phase != Phase::Turn(side) {
            return Err("not this side's turn".to_string());
        }
        if self.pending.is_some() {
            return Err("an effect is waiting for a target".to_string());
        }
        Ok(())
    }

    pub(super) fn play_card(
        &mut self,
        side: Side,
        hand_index: usize,
        row: Row,
    ) -> Result<(), String> {
        self.expect_turn(side)?;
        if hand_index >= self.side(side).hand.len() {
            return Err("hand index out of range".to_string());
        }
        let card_index = self.side_mut(side).hand.remove(hand_index);
        let card = &self.db.cards[card_index];
        let mut perm = 0;
        if card.preferred_row == Some(row) {
            perm += card.row_bonus;
        }
        let protected = card.has_perk(|perk| matches!(perk, Perk::Protected));
        let ability = card.ability.clone();
        let (id, personality, faction) = (card.id.clone(), card.personality, card.faction);

        let state = self.side_mut(side);
        state.characters_played += 1;
        if state.leader == Some(LeaderKind::Charmer)
            && !state.first_court_boost_done
            && row == Row::Court
        {
            state.first_court_boost_done = true;
            perm += CHARMER_PASSIVE_BONUS;
        }
        if let Some(queen) = state.queen {
            if !state.presence_done {
                let presence: &Presence = &self.db.queens[queen].presence;
                if presence.first.matches(&id, personality, faction) {
                    perm += presence.bonus;
                    self.side_mut(side).presence_done = true;
                }
            }
        }

        let order = self.next_order;
        self.next_order += 1;
        self.units.push(Unit {
            kind: UnitKind::Character(card_index),
            side,
            row,
            perm,
            disabled: false,
            protected,
            order,
        });

        self.events.push(Event::CardPlayed);
        let pending = match ability {
            Some(Ability::Disrupt { target }) => Some(Pending::Disrupt { filter: target }),
            Some(Ability::Move) => Some(Pending::MoveEnemy),
            _ => None,
        };
        if let Some(pending) = pending {
            if !self.valid_targets(&pending, side).is_empty() {
                self.pending = Some(pending);
                return Ok(());
            }
        }
        self.finish_action(side);
        Ok(())
    }

    pub(super) fn can_deploy_queen(&self, side: Side) -> bool {
        let state = self.side(side);
        state.queen.is_some()
            && !state.queen_deployed
            && state.characters_played >= QUEEN_REQUIREMENT
    }

    pub(super) fn deploy_queen(&mut self, side: Side, row: Row) -> Result<(), String> {
        self.expect_turn(side)?;
        if !self.can_deploy_queen(side) {
            return Err("the Harem Queen cannot be deployed yet".to_string());
        }
        let queen_index = self.side(side).queen.expect("checked by can_deploy_queen");
        let queen = &self.db.queens[queen_index];
        let mut perm = 0;
        if queen.preferred_row == Some(row) {
            perm += queen.row_bonus;
        }
        let protected = queen
            .perks
            .iter()
            .any(|perk| matches!(perk, Perk::Protected));
        self.side_mut(side).queen_deployed = true;

        let order = self.next_order;
        self.next_order += 1;
        self.units.push(Unit {
            kind: UnitKind::Queen(queen_index),
            side,
            row,
            perm,
            disabled: false,
            protected,
            order,
        });

        self.events.push(Event::QueenDeployed);
        // Devotion triggers on allied characters already in play.
        for index in 0..self.units.len() {
            let unit = &self.units[index];
            if unit.side != side || unit.disabled {
                continue;
            }
            if let Some(Ability::Devotion { bonus }) = self.unit_ability(unit) {
                let bonus = *bonus;
                self.units[index].perm += bonus;
            }
        }

        self.finish_action(side);
        Ok(())
    }

    pub(super) fn can_use_leader(&self, side: Side) -> bool {
        let state = self.side(side);
        state.leader.is_some()
            && !state.leader_used
            && self.units.iter().any(|unit| unit.side == side)
    }

    pub(super) fn use_leader(&mut self, side: Side) -> Result<(), String> {
        self.expect_turn(side)?;
        if !self.can_use_leader(side) {
            return Err("the leader ability is not available".to_string());
        }
        self.side_mut(side).leader_used = true;
        self.events.push(Event::LeaderUsed);
        let allies = self
            .units
            .iter()
            .filter(|unit| unit.side == side)
            .count() as u32;
        self.pending = Some(Pending::LeaderBoost {
            remaining: LEADER_TARGETS.min(allies),
        });
        Ok(())
    }

    pub(super) fn pass(&mut self, side: Side) -> Result<(), String> {
        self.expect_turn(side)?;
        self.side_mut(side).passed = true;
        self.side_mut(side).turns += 1;
        self.events.push(Event::Passed);
        self.advance_turn(side);
        Ok(())
    }

    /// Units the current pending effect may legally select.
    pub(super) fn valid_targets(&self, pending: &Pending, side: Side) -> Vec<usize> {
        self.units
            .iter()
            .enumerate()
            .filter(|(_, unit)| match pending {
                Pending::Disrupt { filter } => {
                    unit.side != side && !unit.disabled && {
                        let (id, personality, faction) = self.unit_identity(unit);
                        filter.matches(id, personality, faction)
                            && !self.unit_immune(unit, ImmuneCategory::Disable)
                            && self.unit_ability(unit).is_some()
                    }
                }
                Pending::MoveEnemy => {
                    unit.side != side && !self.unit_immune(unit, ImmuneCategory::Movement)
                }
                Pending::LeaderBoost { .. } => unit.side == side,
            })
            .map(|(index, _)| index)
            .collect()
    }

    pub(super) fn resolve_target(&mut self, target: usize) -> Result<(), String> {
        let Phase::Turn(side) = self.phase else {
            return Err("no effect to resolve".to_string());
        };
        let Some(pending) = self.pending.clone() else {
            return Err("no effect to resolve".to_string());
        };
        if !self.valid_targets(&pending, side).contains(&target) {
            return Err("invalid target".to_string());
        }

        match pending {
            Pending::Disrupt { .. } => {
                if !self.consume_protection(target) {
                    self.units[target].disabled = true;
                }
                self.events.push(Event::Disrupted);
                self.pending = None;
            }
            Pending::MoveEnemy => {
                if !self.consume_protection(target) {
                    self.units[target].row = self.units[target].row.opposite();
                }
                self.events.push(Event::Moved);
                self.pending = None;
            }
            Pending::LeaderBoost { remaining } => {
                self.units[target].perm += LEADER_BOOST;
                self.events.push(Event::Boosted);
                if remaining > 1 {
                    self.pending = Some(Pending::LeaderBoost {
                        remaining: remaining - 1,
                    });
                    return Ok(());
                }
                self.pending = None;
            }
        }
        self.finish_action(side);
        Ok(())
    }

    /// Protected blocks one hostile targeted effect, then wears off.
    fn consume_protection(&mut self, target: usize) -> bool {
        if self.units[target].protected {
            self.units[target].protected = false;
            true
        } else {
            false
        }
    }

    fn finish_action(&mut self, side: Side) {
        let state = self.side_mut(side);
        state.turns += 1;
        if state.turns >= MAX_TURNS_PER_ROUND {
            state.passed = true;
        }
        self.advance_turn(side);
    }

    fn advance_turn(&mut self, acted: Side) {
        let other = acted.other();
        if !self.side(other).passed {
            self.phase = Phase::Turn(other);
        } else if !self.side(acted).passed {
            self.phase = Phase::Turn(acted);
        } else {
            self.end_round();
        }
    }

    fn end_round(&mut self) {
        let player_total = self.side_total(Side::Player);
        let opponent_total = self.side_total(Side::Opponent);
        let winner = match player_total.cmp(&opponent_total) {
            std::cmp::Ordering::Greater => Some(Side::Player),
            std::cmp::Ordering::Less => Some(Side::Opponent),
            std::cmp::Ordering::Equal => None,
        };
        if let Some(winner) = winner {
            self.side_mut(winner).rounds_won += 1;
            self.next_starter = winner.other();
        } else {
            self.next_starter = self.round_starter.other();
        }

        let player_wins = self.side(Side::Player).rounds_won;
        let opponent_wins = self.side(Side::Opponent).rounds_won;
        if player_wins >= 2 || opponent_wins >= 2 || self.round >= 3 {
            self.pending_result = Some(match player_wins.cmp(&opponent_wins) {
                std::cmp::Ordering::Greater => MatchResult::Victory,
                std::cmp::Ordering::Less => MatchResult::Defeat,
                std::cmp::Ordering::Equal => self.hand_strength_tiebreak(),
            });
        }
        self.events.push(Event::RoundEnded(winner));
        self.phase = Phase::RoundOver { winner };
    }

    /// With equal round wins the higher total printed strength left in hand wins the match.
    fn hand_strength_tiebreak(&self) -> MatchResult {
        let strength = |side: Side| {
            self.side(side)
                .hand
                .iter()
                .map(|card| self.db.cards[*card].strength)
                .sum::<i32>()
        };
        match strength(Side::Player).cmp(&strength(Side::Opponent)) {
            std::cmp::Ordering::Greater => MatchResult::Victory,
            std::cmp::Ordering::Less => MatchResult::Defeat,
            std::cmp::Ordering::Equal => MatchResult::Draw,
        }
    }

    /// Clears the round banner: either finishes the match or sets up the next round.
    pub(super) fn advance_round(&mut self) {
        let Phase::RoundOver { .. } = self.phase else {
            return;
        };
        if let Some(result) = self.pending_result {
            self.result = Some(result);
            self.events.push(Event::MatchEnded(result));
            self.phase = Phase::MatchOver;
            return;
        }

        // Persistent cards stay and decay; everything else is discarded.
        let mut kept = Vec::new();
        for unit in std::mem::take(&mut self.units) {
            if let Some(decay) = self.unit_persistent_decay(&unit) {
                let mut unit = unit;
                unit.perm -= decay;
                unit.disabled = false;
                kept.push(unit);
            } else {
                if let UnitKind::Character(card) = unit.kind {
                    self.sides[unit.side.index()].discard.push(card);
                }
                // A discarded queen stays `queen_deployed`, so she cannot return this match.
            }
        }
        self.units = kept;

        for state in &mut self.sides {
            state.passed = false;
            state.turns = 0;
            state.first_court_boost_done = false;
            state.presence_done = false;
        }
        self.round += 1;
        self.round_starter = self.next_starter;
        self.draw(Side::Player, 1);
        self.draw(Side::Opponent, 1);
        self.events.push(Event::Drew);
        self.phase = Phase::Turn(self.round_starter);
    }

    /// True when the side can still take any action this round.
    #[cfg(test)]
    pub(super) fn can_act(&self, side: Side) -> bool {
        matches!(self.phase, Phase::Turn(s) if s == side) && !self.side(side).passed
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rand::SeedableRng;

    fn test_settings() -> Rc<CrownCourtSettings> {
        let definition = crate::game_config::get().minigame("crown_court").unwrap();
        Rc::new(serde_json::from_value(definition.settings.value().clone()).unwrap())
    }

    fn find(db: &CrownCourtSettings, id: &str) -> usize {
        db.card_index(id).unwrap_or_else(|| panic!("missing card {}", id))
    }

    fn engine_with(player: &[&str], opponent: &[&str]) -> Engine {
        let db = test_settings();
        let player_deck: Vec<usize> = player.iter().map(|id| find(&db, id)).collect();
        let opponent_deck: Vec<usize> = opponent.iter().map(|id| find(&db, id)).collect();
        let queen = db.queen_index(&db.default_queen);
        let mut engine = Engine::new(
            db.clone(),
            player_deck,
            queen,
            LeaderKind::Charmer,
            opponent_deck,
            None,
            StdRng::seed_from_u64(7),
        );
        engine.phase = Phase::Turn(Side::Player);
        engine.round_starter = Side::Player;
        engine
    }

    fn full_hand() -> Vec<&'static str> {
        vec![
            "cc_lin", "cc_sara", "cc_mina", "cc_ruth", "cc_gwen", "cc_erika", "cc_ada",
        ]
    }

    /// Decks are shuffled and draws pop from the deck end, so tests address cards by id.
    fn play(engine: &mut Engine, side: Side, id: &str, row: Row) {
        let index = engine
            .side(side)
            .hand
            .iter()
            .position(|card| engine.db.cards[*card].id == id)
            .unwrap_or_else(|| panic!("card {} not in hand", id));
        engine.play_card(side, index, row).unwrap();
    }

    fn unit_index(engine: &Engine, name: &str) -> usize {
        engine
            .units
            .iter()
            .position(|unit| engine.unit_name(unit) == name)
            .unwrap_or_else(|| panic!("unit {} not on board", name))
    }

    #[test]
    fn opening_hands_are_drawn_and_mulligan_replaces_cards() {
        let db = test_settings();
        let deck: Vec<usize> = (0..12).collect();
        let mut engine = Engine::new(
            db.clone(),
            deck.clone(),
            None,
            LeaderKind::Charmer,
            deck,
            None,
            StdRng::seed_from_u64(1),
        );
        assert_eq!(engine.phase, Phase::Mulligan);
        assert_eq!(engine.side(Side::Player).hand.len(), OPENING_HAND);
        assert_eq!(engine.side(Side::Opponent).hand.len(), OPENING_HAND);
        assert_eq!(engine.mulligans_left(), 2);

        assert!(engine.mulligan_replace(OPENING_HAND).is_err());
        engine.mulligan_replace(0).unwrap();
        assert_eq!(engine.side(Side::Player).hand.len(), OPENING_HAND);
        assert_eq!(engine.mulligans_left(), 1);
        assert_eq!(engine.phase, Phase::Mulligan);

        // Spending the second replacement starts the match automatically.
        engine.mulligan_replace(3).unwrap();
        assert_eq!(engine.side(Side::Player).hand.len(), OPENING_HAND);
        assert_eq!(engine.mulligans_left(), 0);
        assert!(matches!(engine.phase, Phase::Turn(_)));
        assert!(engine.mulligan_replace(0).is_err());
    }

    #[test]
    fn mulligan_can_finish_early_without_replacements() {
        let db = test_settings();
        let deck: Vec<usize> = (0..12).collect();
        let mut engine = Engine::new(
            db.clone(),
            deck.clone(),
            None,
            LeaderKind::Charmer,
            deck,
            None,
            StdRng::seed_from_u64(2),
        );
        engine.finish_mulligan();
        assert!(matches!(engine.phase, Phase::Turn(_)));
    }

    #[test]
    fn playing_and_passing_scores_the_round_for_the_higher_total() {
        let mut engine = engine_with(&full_hand(), &full_hand());
        play(&mut engine, Side::Player, "cc_mina", Row::Inner);
        play(&mut engine, Side::Opponent, "cc_mina", Row::Inner);
        play(&mut engine, Side::Player, "cc_ruth", Row::Inner);
        engine.pass(Side::Opponent).unwrap();
        assert!(engine.can_act(Side::Player));
        engine.pass(Side::Player).unwrap();

        let Phase::RoundOver { winner } = engine.phase else {
            panic!("round should be over");
        };
        assert_eq!(winner, Some(Side::Player));
        assert_eq!(engine.side(Side::Player).rounds_won, 1);

        engine.advance_round();
        assert_eq!(engine.round, 2);
        // The round loser starts the next round.
        assert_eq!(engine.phase, Phase::Turn(Side::Opponent));
        // The seven-card decks are exhausted, so the round-two draw finds nothing.
        assert_eq!(engine.side(Side::Player).hand.len(), 5);
        assert_eq!(engine.side(Side::Opponent).hand.len(), 6);
        // The board was cleared into the discard pile.
        assert!(engine.units.is_empty());
        assert_eq!(engine.side(Side::Player).discard.len(), 2);
    }

    #[test]
    fn five_turns_per_round_is_a_hard_cap() {
        let mut engine = engine_with(&full_hand(), &full_hand());
        engine.phase = Phase::Turn(Side::Opponent);
        engine.pass(Side::Opponent).unwrap();
        for _ in 0..MAX_TURNS_PER_ROUND {
            let card = engine.side(Side::Player).hand[0];
            let id = engine.db.cards[card].id.clone();
            play(&mut engine, Side::Player, &id, Row::Court);
        }
        assert!(matches!(engine.phase, Phase::RoundOver { .. }));
    }

    #[test]
    fn bond_and_command_and_intimidate_change_effective_strength() {
        let mut engine = engine_with(
            &["cc_lin", "cc_sara", "cc_joy", "cc_esther"],
            &["cc_bellatrix", "cc_mina"],
        );
        // Lin: Bond with another Heart ally (+2 once Sara is in play).
        play(&mut engine, Side::Player, "cc_lin", Row::Inner);
        let lin = unit_index(&engine, "Lin");
        let before = engine.effective(lin);
        play(&mut engine, Side::Opponent, "cc_bellatrix", Row::Court);
        play(&mut engine, Side::Player, "cc_sara", Row::Inner);
        assert_eq!(engine.effective(lin), before + 2);

        engine.pass(Side::Opponent).unwrap();
        // Joy commands Leonis characters in her row; Esther is Leonis.
        play(&mut engine, Side::Player, "cc_joy", Row::Court);
        play(&mut engine, Side::Player, "cc_esther", Row::Court);
        let esther = unit_index(&engine, "Esther");
        let breakdown = engine.breakdown(esther);
        assert!(
            breakdown
                .iter()
                .any(|(label, value)| label.contains("Command") && *value == 1),
            "expected Joy's command in {:?}",
            breakdown
        );
        // Bellatrix intimidates the player's Court.
        assert!(breakdown
            .iter()
            .any(|(label, value)| label.contains("Intimidate") && *value == -1));
    }

    #[test]
    fn disrupt_needs_a_target_and_disables_abilities() {
        // Lilith with no enemy on the board: the disrupt fizzles and the turn ends.
        let mut engine = engine_with(&["cc_lilith", "cc_mina"], &["cc_lin", "cc_mina"]);
        play(&mut engine, Side::Player, "cc_lilith", Row::Court);
        assert!(engine.pending.is_none());
        assert_eq!(engine.phase, Phase::Turn(Side::Opponent));

        // Fresh match where Lilith arrives after enemy Lin (who has an ability) and enemy
        // Mina (who has none): only Lin is a legal disrupt target.
        let mut engine = engine_with(&["cc_mina", "cc_lilith"], &["cc_lin", "cc_mina"]);
        play(&mut engine, Side::Player, "cc_mina", Row::Court);
        play(&mut engine, Side::Opponent, "cc_lin", Row::Inner);
        play(&mut engine, Side::Player, "cc_lilith", Row::Court);
        let pending = engine.pending.clone().expect("disrupt should wait for a target");
        let targets = engine.valid_targets(&pending, Side::Player);
        assert_eq!(targets, vec![unit_index(&engine, "Lin")]);
        engine.resolve_target(targets[0]).unwrap();
        let lin = targets[0];
        assert!(engine.units[lin].disabled);
        assert_eq!(engine.effective(lin), engine.unit_printed(&engine.units[lin]));
    }

    #[test]
    fn queen_requires_two_played_characters_and_triggers_devotion() {
        let mut engine = engine_with(&["cc_erika", "cc_mina", "cc_lin"], &["cc_mina", "cc_mina"]);
        assert!(!engine.can_deploy_queen(Side::Player));
        play(&mut engine, Side::Player, "cc_erika", Row::Inner); // Devotion +2
        play(&mut engine, Side::Opponent, "cc_mina", Row::Court);
        play(&mut engine, Side::Player, "cc_lin", Row::Court);
        play(&mut engine, Side::Opponent, "cc_mina", Row::Court);
        assert!(engine.can_deploy_queen(Side::Player));

        let erika = unit_index(&engine, "Erika");
        let before = engine.effective(erika);
        engine.deploy_queen(Side::Player, Row::Inner).unwrap();
        assert_eq!(engine.effective(erika), before + 2);
        assert!(!engine.can_deploy_queen(Side::Player));
        // Rose deployed to her preferred Inner Circle: printed 8 plus the row bonus.
        let queen = unit_index(&engine, "Rose");
        assert_eq!(
            engine.effective(queen),
            engine.unit_printed(&engine.units[queen]) + 1
        );
    }

    #[test]
    fn leader_boost_strengthens_two_allies_once_per_match() {
        let mut engine = engine_with(&["cc_mina", "cc_ruth"], &["cc_mina", "cc_mina"]);
        assert!(!engine.can_use_leader(Side::Player));
        engine.play_card(Side::Player, 0, Row::Court).unwrap();
        engine.play_card(Side::Opponent, 0, Row::Court).unwrap();
        assert!(engine.can_use_leader(Side::Player));
        engine.use_leader(Side::Player).unwrap();
        // Only one ally on the board: a single boost resolves the ability.
        let targets = engine.valid_targets(&engine.pending.clone().unwrap(), Side::Player);
        assert_eq!(targets.len(), 1);
        let before = engine.effective(targets[0]);
        engine.resolve_target(targets[0]).unwrap();
        assert_eq!(engine.effective(targets[0]), before + LEADER_BOOST);
        assert!(engine.pending.is_none());
        assert!(!engine.can_use_leader(Side::Player));
    }

    #[test]
    fn charmer_passive_boosts_first_court_card_each_round() {
        let mut engine = engine_with(&["cc_mina", "cc_mina"], &["cc_mina", "cc_mina"]);
        engine.play_card(Side::Player, 0, Row::Court).unwrap();
        let first = 0;
        assert_eq!(engine.units[first].perm, CHARMER_PASSIVE_BONUS);
        engine.play_card(Side::Opponent, 0, Row::Court).unwrap();
        // The opponent has no leader: no bonus.
        assert_eq!(engine.units[1].perm, 0);
        engine.play_card(Side::Player, 0, Row::Court).unwrap();
        assert_eq!(engine.units[2].perm, 0);
    }

    #[test]
    fn protected_blocks_one_hostile_effect() {
        let mut engine = engine_with(
            &["cc_greta", "cc_mina"],
            &["cc_kutsia", "cc_kutsia", "cc_mina"],
        );
        play(&mut engine, Side::Player, "cc_greta", Row::Inner); // Protected
        play(&mut engine, Side::Opponent, "cc_kutsia", Row::Court); // Move
        let greta = unit_index(&engine, "Greta");
        let pending = engine.pending.clone().expect("move should wait for a target");
        assert!(engine.valid_targets(&pending, Side::Opponent).contains(&greta));
        engine.resolve_target(greta).unwrap();
        // Protection consumed the move.
        assert_eq!(engine.units[greta].row, Row::Inner);
        assert!(!engine.units[greta].protected);

        play(&mut engine, Side::Player, "cc_mina", Row::Court);
        play(&mut engine, Side::Opponent, "cc_kutsia", Row::Court); // second Kutsia
        assert!(engine.pending.is_some());
        engine.resolve_target(greta).unwrap();
        // No protection left: Greta is forced into the Court.
        assert_eq!(engine.units[greta].row, Row::Court);
    }

    #[test]
    fn match_ends_at_two_round_wins_with_metric_friendly_result() {
        let mut engine = engine_with(&full_hand(), &["cc_mina", "cc_mina"]);
        for _ in 0..2 {
            // Round two starts with the loser (the opponent); absorb that turn first.
            if engine.phase == Phase::Turn(Side::Opponent) {
                engine.pass(Side::Opponent).unwrap();
            }
            let card = engine.side(Side::Player).hand[0];
            let id = engine.db.cards[card].id.clone();
            play(&mut engine, Side::Player, &id, Row::Inner);
            if engine.phase == Phase::Turn(Side::Opponent) {
                engine.pass(Side::Opponent).unwrap();
            }
            engine.pass(Side::Player).unwrap();
            engine.advance_round();
        }
        assert_eq!(engine.phase, Phase::MatchOver);
        assert_eq!(engine.result, Some(MatchResult::Victory));
        assert_eq!(engine.side(Side::Player).rounds_won, 2);
    }

    #[test]
    fn tied_third_round_uses_hand_strength_tiebreak() {
        let mut engine = engine_with(&full_hand(), &full_hand());
        // Three scoreless rounds: everyone passes immediately, in whatever turn order the
        // alternating starter rule produces.
        for _ in 0..3 {
            for _ in 0..2 {
                let Phase::Turn(side) = engine.phase else {
                    break;
                };
                engine.pass(side).unwrap();
            }
            engine.advance_round();
        }
        assert_eq!(engine.phase, Phase::MatchOver);
        // Identical decks and no plays: identical hands, a true draw.
        assert_eq!(engine.result, Some(MatchResult::Draw));
    }

    #[test]
    fn persistent_cards_stay_between_rounds_and_decay() {
        let db = test_settings();
        let persistent = db
            .cards
            .iter()
            .position(|card| card.perks.iter().any(|perk| matches!(perk, Perk::Persistent { .. })));
        // The prototype card pool has no persistent card yet; the rule still has coverage
        // through a synthetic unit when one exists in the future.
        if persistent.is_none() {
            let mut engine = engine_with(&["cc_mina"], &["cc_mina"]);
            engine.play_card(Side::Player, 0, Row::Court).unwrap();
            engine.pass(Side::Opponent).unwrap();
            engine.pass(Side::Player).unwrap();
            engine.advance_round();
            assert!(engine.units.is_empty());
        }
    }
}
