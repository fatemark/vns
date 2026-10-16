use rand::Rng;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct OutcomeEntry {
    pub label: String,
    pub amount: i64,
    pub icon: String,
    pub accent: [f32; 4],
    pub rarity: String,
    pub rarity_color: [f32; 4],
    pub spin: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum OutcomeRevealPhase {
    ReadyToOpen,
    Spinning,
    Revealed,
    Summary,
}

/// A modal reward presentation that can be handed off by any game state.
///
/// MainState owns the reveal after the source state transitions, so the destination state keeps
/// drawing and supplies the background beneath it.
#[derive(Clone, Debug)]
pub struct OutcomeReveal {
    pub(crate) random_entries: Vec<OutcomeEntry>,
    pub(crate) summary_entries: Vec<OutcomeEntry>,
    pub(crate) random_index: usize,
    pub(crate) phase: OutcomeRevealPhase,
    pub(crate) elapsed: f32,
    pub(crate) animation_duration: f32,
}

impl OutcomeReveal {
    pub(crate) const SPIN_DURATION: f32 = 1.65;

    pub(crate) fn new(
        random_entries: Vec<OutcomeEntry>,
        summary_entries: Vec<OutcomeEntry>,
    ) -> Self {
        let animation_duration = (1.6 + summary_entries.len() as f32 * 0.18).min(3.8);
        let phase = if random_entries.is_empty() {
            OutcomeRevealPhase::Summary
        } else {
            OutcomeRevealPhase::ReadyToOpen
        };
        Self {
            random_entries,
            summary_entries,
            random_index: 0,
            phase,
            elapsed: 0.0,
            animation_duration,
        }
    }

    pub(crate) fn current_random_entry(&self) -> Option<&OutcomeEntry> {
        self.random_entries.get(self.random_index)
    }

    // Returns true once the entire outcome flow should close.
    pub(crate) fn advance(&mut self) -> bool {
        match self.phase {
            OutcomeRevealPhase::ReadyToOpen => {
                self.phase = OutcomeRevealPhase::Spinning;
                self.elapsed = 0.0;
                false
            }
            // A second click/key press skips the roll animation but still shows its result.
            OutcomeRevealPhase::Spinning => {
                self.phase = OutcomeRevealPhase::Revealed;
                self.elapsed = 0.0;
                false
            }
            OutcomeRevealPhase::Revealed => {
                self.random_index += 1;
                self.elapsed = 0.0;
                if self.random_index < self.random_entries.len() {
                    self.phase = OutcomeRevealPhase::ReadyToOpen;
                    false
                } else if self.summary_entries.is_empty() {
                    true
                } else {
                    self.phase = OutcomeRevealPhase::Summary;
                    false
                }
            }
            OutcomeRevealPhase::Summary => true,
        }
    }

    pub(crate) fn update(&mut self, delta_seconds: f32) -> bool {
        match self.phase {
            OutcomeRevealPhase::Spinning => {
                self.elapsed += delta_seconds;
                if self.elapsed >= Self::SPIN_DURATION {
                    self.elapsed = 0.0;
                    self.phase = OutcomeRevealPhase::Revealed;
                }
                true
            }
            OutcomeRevealPhase::Summary => {
                let was_animating = self.elapsed < self.animation_duration;
                self.elapsed = (self.elapsed + delta_seconds).min(self.animation_duration);
                was_animating
            }
            OutcomeRevealPhase::ReadyToOpen | OutcomeRevealPhase::Revealed => false,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct RewardRandomSettings {
    pub range: [f64; 2],
    pub curve: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum RewardRandomization {
    Inherit,
    Absolute,
    Random(Option<RewardRandomSettings>),
}

#[derive(Clone, Debug)]
pub(crate) struct ResourceReward {
    pub id: String,
    pub amount: i64,
    pub randomization: RewardRandomization,
}

#[derive(Clone, Debug)]
pub struct Consequence {
    pub character: String,
    pub stat: String,
    pub change: i32,
    pub(crate) randomization: RewardRandomization,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct RewardRandomDefaults {
    pub random_by_default: bool,
    pub range: [f64; 2],
    pub curve: f64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct RolledReward {
    pub amount: i64,
    // Position within the configured value range after the chance curve. Absolute rewards use 0.
    pub rarity_roll: f64,
    pub randomized: bool,
}

fn validate_settings(settings: &RewardRandomSettings, context: &str) -> Result<(), String> {
    if !settings.range[0].is_finite()
        || !settings.range[1].is_finite()
        || settings.range[0] < 0.0
        || settings.range[1] < settings.range[0]
    {
        return Err(format!(
            "{} random range must contain non-negative ascending multipliers",
            context
        ));
    }
    if !settings.curve.is_finite() || settings.curve <= 0.0 {
        return Err(format!(
            "{} random curve must be greater than zero",
            context
        ));
    }
    Ok(())
}

// Parses one reward payload, starting immediately after its resource/stat name:
//   100                              (inherit presentation default)
//   absolute 100                     (force exact)
//   random 100                       (force random with presentation settings)
//   random 100 0.75 1.35 2.0         (force random and override range/curve)
pub(crate) fn parse_reward_value(
    parts: &[&str],
    start: usize,
    context: &str,
) -> Result<(i64, RewardRandomization, usize), String> {
    let token = parts
        .get(start)
        .ok_or_else(|| format!("{} needs a value", context))?;
    match token.to_ascii_lowercase().as_str() {
        "absolute" => {
            let value = parts
                .get(start + 1)
                .ok_or_else(|| format!("{} absolute needs a value", context))?
                .parse::<i64>()
                .map_err(|_| format!("invalid {} value '{}'", context, parts[start + 1]))?;
            Ok((value, RewardRandomization::Absolute, start + 2))
        }
        "random" => {
            let value = parts
                .get(start + 1)
                .ok_or_else(|| format!("{} random needs a value", context))?
                .parse::<i64>()
                .map_err(|_| format!("invalid {} value '{}'", context, parts[start + 1]))?;
            let override_values = parts.get(start + 2..start + 5).and_then(|tokens| {
                let min = tokens[0].parse::<f64>().ok()?;
                let max = tokens[1].parse::<f64>().ok()?;
                let curve = tokens[2].parse::<f64>().ok()?;
                Some((min, max, curve))
            });
            if let Some((min, max, curve)) = override_values {
                let settings = RewardRandomSettings {
                    range: [min, max],
                    curve,
                };
                validate_settings(&settings, context)?;
                Ok((
                    value,
                    RewardRandomization::Random(Some(settings)),
                    start + 5,
                ))
            } else {
                Ok((value, RewardRandomization::Random(None), start + 2))
            }
        }
        _ => {
            let value = token
                .parse::<i64>()
                .map_err(|_| format!("invalid {} value '{}'", context, token))?;
            Ok((value, RewardRandomization::Inherit, start + 1))
        }
    }
}

fn effective_settings(
    mode: &RewardRandomization,
    defaults: RewardRandomDefaults,
) -> Option<RewardRandomSettings> {
    match mode {
        RewardRandomization::Absolute => None,
        RewardRandomization::Inherit if !defaults.random_by_default => None,
        RewardRandomization::Inherit | RewardRandomization::Random(None) => {
            Some(RewardRandomSettings {
                range: defaults.range,
                curve: defaults.curve,
            })
        }
        RewardRandomization::Random(Some(settings)) => Some(settings.clone()),
    }
}

pub(crate) fn roll_reward<R: Rng + ?Sized>(
    rng: &mut R,
    base: i64,
    mode: &RewardRandomization,
    defaults: RewardRandomDefaults,
) -> RolledReward {
    let Some(settings) = effective_settings(mode, defaults) else {
        return RolledReward {
            amount: base,
            rarity_roll: 0.0,
            randomized: false,
        };
    };
    let curved_roll = rng.gen::<f64>().powf(settings.curve);
    let multiplier = settings.range[0] + (settings.range[1] - settings.range[0]) * curved_roll;
    RolledReward {
        amount: (base as f64 * multiplier).round() as i64,
        rarity_roll: curved_roll,
        randomized: true,
    }
}

pub(crate) fn lowest_possible_reward(
    base: i64,
    mode: &RewardRandomization,
    defaults: RewardRandomDefaults,
) -> i64 {
    let Some(settings) = effective_settings(mode, defaults) else {
        return base;
    };
    let multiplier = if base < 0 {
        settings.range[1]
    } else {
        settings.range[0]
    };
    (base as f64 * multiplier).round() as i64
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::player::add_player_items;
    use crate::quests::Item;
    use rand::rngs::StdRng;
    use rand::SeedableRng;

    fn defaults(random: bool) -> RewardRandomDefaults {
        RewardRandomDefaults {
            random_by_default: random,
            range: [0.5, 1.5],
            curve: 2.0,
        }
    }

    fn outcome_entry(label: &str) -> OutcomeEntry {
        OutcomeEntry {
            label: label.to_string(),
            amount: 1,
            icon: String::new(),
            accent: [1.0; 4],
            rarity: "common".to_string(),
            rarity_color: [1.0; 4],
            spin: 0.0,
        }
    }

    #[test]
    fn active_input_skips_the_random_reward_animation() {
        let mut reveal = OutcomeReveal::new(vec![outcome_entry("Money")], Vec::new());

        assert!(!reveal.advance());
        assert_eq!(reveal.phase, OutcomeRevealPhase::Spinning);
        assert!(!reveal.advance());
        assert_eq!(reveal.phase, OutcomeRevealPhase::Revealed);
        assert_eq!(reveal.elapsed, 0.0);
    }

    #[test]
    fn parses_inherit_absolute_and_random_forms() {
        assert_eq!(
            parse_reward_value(&["100"], 0, "money").unwrap(),
            (100, RewardRandomization::Inherit, 1)
        );
        assert_eq!(
            parse_reward_value(&["absolute", "100"], 0, "money").unwrap(),
            (100, RewardRandomization::Absolute, 2)
        );
        assert_eq!(
            parse_reward_value(&["random", "100"], 0, "money").unwrap(),
            (100, RewardRandomization::Random(None), 2)
        );
        assert!(matches!(
            parse_reward_value(&["random", "100", "0.8", "1.2", "1.5"], 0, "money").unwrap(),
            (100, RewardRandomization::Random(Some(_)), 5)
        ));
    }

    #[test]
    fn absolute_overrides_a_random_default() {
        let mut rng = StdRng::seed_from_u64(7);
        assert_eq!(
            roll_reward(
                &mut rng,
                100,
                &RewardRandomization::Absolute,
                defaults(true)
            ),
            RolledReward {
                amount: 100,
                rarity_roll: 0.0,
                randomized: false,
            }
        );
    }

    #[test]
    fn forced_random_uses_dialogue_overrides_and_keeps_loss_sign() {
        let mut rng = StdRng::seed_from_u64(9);
        let mode = RewardRandomization::Random(Some(RewardRandomSettings {
            range: [2.0, 2.0],
            curve: 1.0,
        }));
        assert_eq!(
            roll_reward(&mut rng, -25, &mode, defaults(false)).amount,
            -50
        );
        assert_eq!(lowest_possible_reward(-25, &mode, defaults(false)), -50);
    }

    #[test]
    fn item_losses_are_clamped_and_empty_stacks_are_removed() {
        let mut inventory = vec![Item {
            item: "Key".to_string(),
            amount: 2,
        }];
        add_player_items(
            &mut inventory,
            &[Item {
                    item: "Key".to_string(),
                    amount: -5,
                },
                Item {
                    item: "Missing".to_string(),
                    amount: -1,
                }],
        );
        assert!(inventory.is_empty());
    }
}
