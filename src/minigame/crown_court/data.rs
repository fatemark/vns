//! Configuration schema for the Crown & Court card game. Everything here is deserialized from
//! the configured minigame `settings` object, so adding cards, queens, or opponents never
//! requires Rust changes. Card ids double as inventory item ids: story scripts award a card
//! with the ordinary `$items cc_sara 1` directive and the deck builder reads the collection
//! back through `MiniGameContext::item_count`.

use serde::Deserialize;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Personality {
    Heart,
    Flame,
    Star,
    Moon,
}

impl Personality {
    pub(super) fn label(self) -> &'static str {
        match self {
            Self::Heart => "Heart",
            Self::Flame => "Flame",
            Self::Star => "Star",
            Self::Moon => "Moon",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Faction {
    Leonis,
    Draconis,
    Serpentis,
    Ursus,
    Plebeian,
    Sanctum,
}

impl Faction {
    pub(super) fn label(self) -> &'static str {
        match self {
            Self::Leonis => "Leonis",
            Self::Draconis => "Draconis",
            Self::Serpentis => "Serpentis",
            Self::Ursus => "Ursus",
            Self::Plebeian => "Plebeian",
            Self::Sanctum => "Sanctum",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Rarity {
    Common,
    Rare,
    Epic,
    Legendary,
}

impl Rarity {
    pub(super) fn label(self) -> &'static str {
        match self {
            Self::Common => "Common",
            Self::Rare => "Rare",
            Self::Epic => "Epic",
            Self::Legendary => "Legendary",
        }
    }

    pub(super) fn copy_limit(self) -> u32 {
        match self {
            Self::Common | Self::Rare => 2,
            Self::Epic | Self::Legendary => 1,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Row {
    Court,
    Inner,
}

impl Row {
    pub(super) fn opposite(self) -> Row {
        match self {
            Self::Court => Self::Inner,
            Self::Inner => Self::Court,
        }
    }

    pub(super) fn label(self) -> &'static str {
        match self {
            Self::Court => "Court",
            Self::Inner => "Inner Circle",
        }
    }
}

/// Conditions combine with AND; an empty filter matches every character.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct TraitFilter {
    #[serde(default)]
    pub personality: Option<Personality>,
    #[serde(default)]
    pub faction: Option<Faction>,
    /// Card id of one named character.
    #[serde(default)]
    pub card: Option<String>,
}

impl TraitFilter {
    pub(super) fn matches(&self, id: &str, personality: Personality, faction: Faction) -> bool {
        self.personality.is_none_or(|wanted| wanted == personality)
            && self.faction.is_none_or(|wanted| wanted == faction)
            && self
                .card
                .as_ref()
                .is_none_or(|wanted| wanted.eq_ignore_ascii_case(id))
    }

    pub(super) fn describe(&self) -> String {
        let mut parts = Vec::new();
        if let Some(faction) = self.faction {
            parts.push(faction.label().to_string());
        }
        if let Some(personality) = self.personality {
            parts.push(personality.label().to_string());
        }
        if let Some(card) = &self.card {
            parts.push(format!("'{}'", card));
        }
        parts.join(" ")
    }
}

/// The prototype ability set. One card carries at most one ability plus simple perks.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub(super) enum Ability {
    /// Passive: bonus while another matching ally is in play (optionally in the same row).
    Bond {
        #[serde(default)]
        with: TraitFilter,
        #[serde(default)]
        same_row: bool,
        bonus: i32,
    },
    /// Passive: bonus while another ally has higher base Strength.
    Rivalry { bonus: i32 },
    /// Trigger: permanent bonus when the owner deploys the Harem Queen.
    Devotion { bonus: i32 },
    /// Aura: other matching allies in this row gain the bonus.
    Command {
        #[serde(default)]
        affects: TraitFilter,
        bonus: i32,
    },
    /// Aura: enemy characters in the named row lose strength while this card is in play.
    Intimidate { row: Row, amount: i32 },
    /// Deploy: disable one enemy character's ability until the end of the round.
    Disrupt {
        #[serde(default)]
        target: TraitFilter,
    },
    /// Deploy: move one enemy character to its other row.
    Move,
}

impl Ability {
    pub(super) fn describe(&self) -> String {
        let filtered = |filter: &TraitFilter| {
            let text = filter.describe();
            if text.is_empty() {
                String::new()
            } else {
                format!("{} ", text)
            }
        };
        match self {
            Self::Bond {
                with,
                same_row,
                bonus,
            } => format!(
                "Bond: gain +{} while another {}ally is {}.",
                bonus,
                filtered(with),
                if *same_row { "in this row" } else { "in play" }
            ),
            Self::Rivalry { bonus } => format!(
                "Rivalry: gain +{} while another ally has higher base Strength.",
                bonus
            ),
            Self::Devotion { bonus } => format!(
                "Devotion: when your Harem Queen is deployed, gain +{}.",
                bonus
            ),
            Self::Command { affects, bonus } => format!(
                "Command: other {}allies in this row gain +{}.",
                filtered(affects),
                bonus
            ),
            Self::Intimidate { row, amount } => format!(
                "Intimidate: enemy characters in the {} lose {}.",
                row.label(),
                amount
            ),
            Self::Disrupt { target } => format!(
                "Disrupt: on deployment, disable one enemy {}character's ability this round.",
                filtered(target)
            ),
            Self::Move => {
                "Move: on deployment, move one enemy character to its other row.".to_string()
            }
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum ImmuneCategory {
    Movement,
    Disable,
    Weaken,
}

impl ImmuneCategory {
    pub(super) fn label(self) -> &'static str {
        match self {
            Self::Movement => "movement",
            Self::Disable => "ability disabling",
            Self::Weaken => "weakening",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub(super) enum Perk {
    /// Blocks the next hostile targeted ability, then wears off.
    Protected,
    /// Cannot drop below printed Strength.
    Unyielding,
    /// Stays on the board between rounds, weakening by `decay`.
    Persistent {
        decay: i32,
    },
    Immune {
        category: ImmuneCategory,
    },
}

impl Perk {
    pub(super) fn describe(&self) -> String {
        match self {
            Self::Protected => {
                "Protected: blocks the next hostile ability aimed at this card.".to_string()
            }
            Self::Unyielding => "Unyielding: cannot drop below printed Strength.".to_string(),
            Self::Persistent { decay } => format!(
                "Persistent: stays on the board between rounds, then weakens by {}.",
                decay
            ),
            Self::Immune { category } => format!("Immune to {}.", category.label()),
        }
    }
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct CardDef {
    /// Inventory item id, e.g. `cc_sara`.
    pub id: String,
    pub name: String,
    pub title: String,
    /// File stem under `/phone_ui/calling/icons/`.
    pub portrait: String,
    pub rarity: Rarity,
    pub strength: i32,
    pub personality: Personality,
    pub faction: Faction,
    #[serde(default)]
    pub preferred_row: Option<Row>,
    /// Permanent bonus granted when deployed into the preferred row.
    #[serde(default)]
    pub row_bonus: i32,
    pub prestige: i32,
    #[serde(default)]
    pub ability: Option<Ability>,
    #[serde(default)]
    pub perks: Vec<Perk>,
}

impl CardDef {
    pub(super) fn has_perk(&self, wanted: fn(&Perk) -> bool) -> bool {
        self.perks.iter().any(wanted)
    }
}

/// The Harem Queen aura: the first matching character her side plays each round is strengthened.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Presence {
    #[serde(default)]
    pub first: TraitFilter,
    pub bonus: i32,
}

impl Presence {
    pub(super) fn describe(&self) -> String {
        let text = self.first.describe();
        format!(
            "Harem Presence: the first {}character you play each round gains +{}.",
            if text.is_empty() {
                String::new()
            } else {
                format!("{} ", text)
            },
            self.bonus
        )
    }
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct QueenDef {
    pub id: String,
    pub name: String,
    pub title: String,
    pub portrait: String,
    pub strength: i32,
    pub personality: Personality,
    pub faction: Faction,
    #[serde(default)]
    pub preferred_row: Option<Row>,
    #[serde(default)]
    pub row_bonus: i32,
    pub presence: Presence,
    #[serde(default)]
    pub perks: Vec<Perk>,
    /// Character-card version of the same woman; excluded from the deck while she reigns.
    #[serde(default)]
    pub excludes_card: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum LeaderKind {
    /// Passive: the first character played in the Court each round gains +1.
    /// Active (once per match): strengthen two allied characters by 2.
    Charmer,
}

impl LeaderKind {
    pub(super) fn passive_text(self) -> &'static str {
        match self {
            Self::Charmer => {
                "Passive: the first character you play in the Court each round gains +1."
            }
        }
    }

    pub(super) fn active_text(self) -> &'static str {
        match self {
            Self::Charmer => "Once per match: strengthen two allied characters by 2.",
        }
    }
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct LeaderDef {
    pub kind: LeaderKind,
    pub name: String,
    pub title: String,
    pub portrait: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Difficulty {
    Easy,
    Normal,
    Hard,
}

impl Difficulty {
    pub(super) fn label(self) -> &'static str {
        match self {
            Self::Easy => "Casual",
            Self::Normal => "Skilled",
            Self::Hard => "Champion",
        }
    }
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct OpponentDef {
    pub id: String,
    pub name: String,
    pub portrait: String,
    pub difficulty: Difficulty,
    /// Exactly the card ids the opponent shuffles; copy limits and the prestige cap apply.
    pub deck: Vec<String>,
    #[serde(default)]
    pub queen: Option<String>,
    /// Awarded once, on the first victory, if the player does not own a copy yet.
    #[serde(default)]
    pub reward_card: Option<String>,
    #[serde(default)]
    pub reward_money: Option<i64>,
    #[serde(default)]
    pub intro: Option<String>,
    #[serde(default)]
    pub tutorial: bool,
}

pub(super) const DECK_SIZE: usize = 16;
pub(super) const PRESTIGE_CAP: i32 = 90;

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct CrownCourtSettings {
    pub cards: Vec<CardDef>,
    pub queens: Vec<QueenDef>,
    pub leader: LeaderDef,
    /// Loaner cards that pad the player's deck while the collection is small.
    pub starter_deck: Vec<String>,
    /// Queen id used while `crown_court_queen` is 0 or out of range.
    pub default_queen: String,
    pub opponents: Vec<OpponentDef>,
}

impl CrownCourtSettings {
    pub(super) fn card_index(&self, id: &str) -> Option<usize> {
        self.cards
            .iter()
            .position(|card| card.id.eq_ignore_ascii_case(id))
    }

    pub(super) fn queen_index(&self, id: &str) -> Option<usize> {
        self.queens
            .iter()
            .position(|queen| queen.id.eq_ignore_ascii_case(id))
    }
}

fn validate_deck_list(
    settings: &CrownCourtSettings,
    deck: &[String],
    source: &str,
    check_size: bool,
    errors: &mut Vec<String>,
) {
    if check_size && deck.len() != DECK_SIZE {
        errors.push(format!(
            "{}: deck must contain exactly {} cards, found {}",
            source,
            DECK_SIZE,
            deck.len()
        ));
    }
    let mut prestige = 0;
    for id in deck {
        let Some(index) = settings.card_index(id) else {
            errors.push(format!("{}: unknown card '{}'", source, id));
            continue;
        };
        let card = &settings.cards[index];
        prestige += card.prestige;
        let copies = deck
            .iter()
            .filter(|other| other.eq_ignore_ascii_case(id))
            .count() as u32;
        if copies > card.rarity.copy_limit() {
            errors.push(format!(
                "{}: '{}' exceeds the {} copy limit of {}",
                source,
                id,
                card.rarity.label(),
                card.rarity.copy_limit()
            ));
        }
    }
    if prestige > PRESTIGE_CAP {
        errors.push(format!(
            "{}: deck prestige {} exceeds the cap of {}",
            source, prestige, PRESTIGE_CAP
        ));
    }
}

pub(super) fn validate(settings: &CrownCourtSettings) -> Vec<String> {
    let mut errors = Vec::new();

    let mut card_ids = std::collections::HashSet::new();
    for card in &settings.cards {
        if card.id.trim().is_empty() || card.name.trim().is_empty() {
            errors.push("cards need a non-empty id and name".to_string());
        }
        if !card_ids.insert(card.id.to_ascii_lowercase()) {
            errors.push(format!("duplicate card id '{}'", card.id));
        }
        if card.strength <= 0 || card.prestige <= 0 {
            errors.push(format!(
                "card '{}': strength and prestige must be positive",
                card.id
            ));
        }
        if card.portrait.trim().is_empty() {
            errors.push(format!("card '{}': portrait must not be empty", card.id));
        }
        if card.row_bonus != 0 && card.preferred_row.is_none() {
            errors.push(format!(
                "card '{}': row_bonus needs a preferred_row",
                card.id
            ));
        }
        if card.row_bonus < 0 {
            errors.push(format!(
                "card '{}': row_bonus must not be negative",
                card.id
            ));
        }
    }

    let mut queen_ids = std::collections::HashSet::new();
    for queen in &settings.queens {
        if queen.id.trim().is_empty() || queen.name.trim().is_empty() {
            errors.push("queens need a non-empty id and name".to_string());
        }
        if !queen_ids.insert(queen.id.to_ascii_lowercase()) {
            errors.push(format!("duplicate queen id '{}'", queen.id));
        }
        if queen.strength <= 0 {
            errors.push(format!("queen '{}': strength must be positive", queen.id));
        }
        if let Some(card) = &queen.excludes_card {
            if settings.card_index(card).is_none() {
                errors.push(format!(
                    "queen '{}': excludes_card '{}' is not a configured card",
                    queen.id, card
                ));
            }
        }
    }
    if settings.queens.is_empty() {
        errors.push("at least one queen is required".to_string());
    } else if settings.queen_index(&settings.default_queen).is_none() {
        errors.push(format!(
            "default_queen '{}' is not a configured queen",
            settings.default_queen
        ));
    }

    validate_deck_list(
        settings,
        &settings.starter_deck,
        "starter_deck",
        true,
        &mut errors,
    );

    if settings.opponents.is_empty() {
        errors.push("at least one opponent is required".to_string());
    }
    let mut opponent_ids = std::collections::HashSet::new();
    for opponent in &settings.opponents {
        let source = format!("opponent '{}'", opponent.id);
        if !opponent_ids.insert(opponent.id.to_ascii_lowercase()) {
            errors.push(format!("duplicate opponent id '{}'", opponent.id));
        }
        validate_deck_list(settings, &opponent.deck, &source, false, &mut errors);
        if opponent.deck.is_empty() || opponent.deck.len() > DECK_SIZE {
            errors.push(format!(
                "{}: deck must contain between 1 and {} cards",
                source, DECK_SIZE
            ));
        }
        if let Some(queen) = &opponent.queen {
            if settings.queen_index(queen).is_none() {
                errors.push(format!("{}: unknown queen '{}'", source, queen));
            }
        }
        if let Some(card) = &opponent.reward_card {
            if settings.card_index(card).is_none() {
                errors.push(format!("{}: unknown reward card '{}'", source, card));
            }
        }
        if opponent.reward_money.is_some_and(|amount| amount <= 0) {
            errors.push(format!("{}: reward_money must be positive", source));
        }
    }

    errors
}
