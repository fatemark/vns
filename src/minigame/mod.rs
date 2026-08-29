use std::collections::HashMap;

use ggez::event::MouseButton;
use ggez::graphics;
use ggez::input::keyboard::KeyCode;
use ggez::{Context, GameError, GameResult};
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::Value;

use crate::player::{add_player_items, Player};
use crate::quests::Item;

#[cfg(has_crown_court)]
pub(crate) mod crown_court;
pub(crate) mod traffic_runner;

/// The ID used by dialogue and state transitions. It identifies a configured instance, not a
/// Rust implementation, so several IDs may reuse one implementation with different settings.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) struct MiniGameId(String);

impl MiniGameId {
    pub(crate) fn configured(value: &str) -> Result<Self, String> {
        let id = value.trim().to_ascii_lowercase();
        if !is_valid_id(&id) {
            return Err(format!(
                "invalid minigame id '{}'; use lowercase letters, numbers and underscores",
                value
            ));
        }
        if crate::game_config::get().minigame(&id).is_none() {
            return Err(format!("unknown configured minigame '{}'", value));
        }
        Ok(Self(id))
    }

    #[cfg(test)]
    pub(crate) fn for_test(value: &str) -> Self {
        Self(value.to_string())
    }

    pub(crate) fn as_str(&self) -> &str {
        &self.0
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct MiniGameDefinition {
    /// Script-facing ID, for example `traffic_runner` or `traffic_runner_hard`.
    pub id: String,
    /// Rust registry ID. Several definitions may share the same implementation.
    pub implementation: String,
    /// Owned and deserialized by the registered Rust implementation.
    #[serde(default)]
    pub settings: MiniGameSettings,
    /// Engine-owned communication rules applied when the implementation emits an outcome.
    #[serde(default)]
    pub outcomes: HashMap<String, ConfiguredMiniGameOutcome>,
}

/// The compiled game-config cache is bincode, while extension definitions intentionally contain
/// JSON-shaped and tagged values. Encode the collection as one JSON string in binary formats.
#[derive(Clone, Debug, Default)]
pub(crate) struct MiniGameDefinitions(Vec<MiniGameDefinition>);

impl MiniGameDefinitions {
    pub(crate) fn new(definitions: Vec<MiniGameDefinition>) -> Self {
        Self(definitions)
    }

    pub(crate) fn as_slice(&self) -> &[MiniGameDefinition] {
        &self.0
    }

    pub(crate) fn iter(&self) -> std::slice::Iter<'_, MiniGameDefinition> {
        self.0.iter()
    }
}

impl Serialize for MiniGameDefinitions {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        if serializer.is_human_readable() {
            self.0.serialize(serializer)
        } else {
            serde_json::to_string(&self.0)
                .map_err(serde::ser::Error::custom)?
                .serialize(serializer)
        }
    }
}

impl<'de> Deserialize<'de> for MiniGameDefinitions {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        if deserializer.is_human_readable() {
            Vec::<MiniGameDefinition>::deserialize(deserializer).map(Self)
        } else {
            let encoded = String::deserialize(deserializer)?;
            serde_json::from_str(&encoded)
                .map(Self)
                .map_err(serde::de::Error::custom)
        }
    }
}

/// JSON stays ergonomic in authoring files, while the compiled bincode cache stores a canonical
/// string. `serde_json::Value` itself cannot be decoded from non-self-describing bincode data.
#[derive(Clone, Debug, Default)]
pub(crate) struct MiniGameSettings(Value);

impl MiniGameSettings {
    pub(crate) fn value(&self) -> &Value {
        &self.0
    }
}

impl Serialize for MiniGameSettings {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        if serializer.is_human_readable() {
            self.0.serialize(serializer)
        } else {
            serde_json::to_string(&self.0)
                .map_err(serde::ser::Error::custom)?
                .serialize(serializer)
        }
    }
}

impl<'de> Deserialize<'de> for MiniGameSettings {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        if deserializer.is_human_readable() {
            Value::deserialize(deserializer).map(Self)
        } else {
            let encoded = String::deserialize(deserializer)?;
            serde_json::from_str(&encoded)
                .map(Self)
                .map_err(serde::de::Error::custom)
        }
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ConfiguredMiniGameOutcome {
    #[serde(default)]
    pub effects: Vec<MiniGameEffect>,
}

/// Generic effects are the stable boundary between a mini-game and story systems. Adding a new
/// mini-game does not require dialogue or main-state code to understand its private result type.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub(crate) enum MiniGameEffect {
    SetVariable { name: String, value: MiniGameValue },
    AddItem { item: String, amount: MiniGameValue },
}

/// A configured effect may use a fixed number or a numeric metric emitted by the mini-game.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(untagged)]
pub(crate) enum MiniGameValue {
    Fixed(i64),
    Metric {
        metric: String,
        #[serde(default = "one_i64")]
        multiplier: i64,
        #[serde(default)]
        offset: i64,
    },
}

fn one_i64() -> i64 {
    1
}

impl MiniGameValue {
    fn resolve(&self, outcome: &MiniGameOutcome) -> Result<i64, String> {
        match self {
            Self::Fixed(value) => Ok(*value),
            Self::Metric {
                metric,
                multiplier,
                offset,
            } => {
                let value = outcome.metrics.get(metric).ok_or_else(|| {
                    format!(
                        "outcome '{}' did not provide configured metric '{}'",
                        outcome.name, metric
                    )
                })?;
                value
                    .checked_mul(*multiplier)
                    .and_then(|value| value.checked_add(*offset))
                    .ok_or_else(|| {
                        format!("configured metric calculation for '{}' overflowed", metric)
                    })
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct MiniGameOutcome {
    pub name: String,
    pub metrics: HashMap<String, i64>,
}

impl MiniGameOutcome {
    pub(crate) fn new(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            metrics: HashMap::new(),
        }
    }

    pub(crate) fn with_metric(mut self, name: impl Into<String>, value: i64) -> Self {
        self.metrics.insert(name.into(), value);
        self
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum MiniGameAction {
    None,
    Finish(MiniGameOutcome),
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct MiniGameViewport {
    pub width: f32,
    pub height: f32,
    pub offset_x: f32,
    pub offset_y: f32,
}

#[derive(Clone, Debug)]
#[cfg_attr(not(test), allow(dead_code))]
pub(crate) enum MiniGameCommand {
    ChangeItem {
        item: String,
        amount: i32,
    },
    ChangeResource {
        resource: String,
        amount: i64,
        label: String,
    },
    ChangeCharacterStat {
        character: String,
        stat: String,
        amount: i32,
    },
    SetVariable {
        name: String,
        value: i64,
    },
}

/// Read-only access to the live player plus a validated command queue. Query helpers include
/// changes already queued during the current callback, preventing repeated spends from underflowing
/// before MainState commits the batch.
pub(crate) struct MiniGameContext<'a> {
    player: &'a Player,
    commands: Vec<MiniGameCommand>,
}

#[cfg_attr(not(test), allow(dead_code))]
impl<'a> MiniGameContext<'a> {
    pub(crate) fn new(player: &'a Player) -> Self {
        Self {
            player,
            commands: Vec::new(),
        }
    }

    /// Full immutable access supports game-specific reads without exposing save mutation.
    pub(crate) fn player(&self) -> &Player {
        self.player
    }

    pub(crate) fn item_count(&self, item: &str) -> i64 {
        let owned = self
            .player
            .inventory
            .iter()
            .filter(|owned| owned.item.eq_ignore_ascii_case(item))
            .map(|owned| i64::from(owned.amount))
            .sum::<i64>();
        let queued = self
            .commands
            .iter()
            .filter_map(|command| match command {
                MiniGameCommand::ChangeItem {
                    item: queued_item,
                    amount,
                } if queued_item.eq_ignore_ascii_case(item) => Some(i64::from(*amount)),
                _ => None,
            })
            .sum::<i64>();
        owned + queued
    }

    pub(crate) fn give_item(&mut self, item: impl Into<String>, amount: i32) -> GameResult {
        let item = item.into();
        if item.trim().is_empty() || amount <= 0 {
            return Err(GameError::CustomError(
                "minigame item rewards need a non-empty id and positive amount".into(),
            ));
        }
        let next = self
            .item_count(&item)
            .checked_add(i64::from(amount))
            .ok_or_else(|| GameError::CustomError("minigame item amount overflowed".into()))?;
        i32::try_from(next).map_err(|_| {
            GameError::CustomError(format!("minigame item '{}' exceeds the i32 limit", item))
        })?;
        self.commands
            .push(MiniGameCommand::ChangeItem { item, amount });
        Ok(())
    }

    /// Returns false without queuing anything when the player lacks the requested amount.
    pub(crate) fn try_consume_item(&mut self, item: &str, amount: i32) -> GameResult<bool> {
        if item.trim().is_empty() || amount <= 0 {
            return Err(GameError::CustomError(
                "minigame item consumption needs a non-empty id and positive amount".into(),
            ));
        }
        if self.item_count(item) < i64::from(amount) {
            return Ok(false);
        }
        self.commands.push(MiniGameCommand::ChangeItem {
            item: item.to_string(),
            amount: -amount,
        });
        Ok(true)
    }

    pub(crate) fn resource_amount(&self, resource: &str) -> GameResult<i64> {
        let resource = resource.to_ascii_lowercase();
        let owned = match resource.as_str() {
            "money" => self.player.player_stats.money,
            "elixer" => self.player.player_stats.elixer,
            _ => {
                return Err(GameError::CustomError(format!(
                    "minigame requested unknown player resource '{}'",
                    resource
                )))
            }
        };
        let queued = self
            .commands
            .iter()
            .filter_map(|command| match command {
                MiniGameCommand::ChangeResource {
                    resource: queued_resource,
                    amount,
                    ..
                } if queued_resource == &resource => Some(*amount),
                _ => None,
            })
            .sum::<i64>();
        owned
            .checked_add(queued)
            .ok_or_else(|| GameError::CustomError("minigame resource amount overflowed".into()))
    }

    /// Queues an exact resource delta. Out-of-range changes return false and do not partially
    /// apply; positive rewards therefore cannot silently overflow configured maxima either.
    pub(crate) fn try_change_resource(
        &mut self,
        resource: &str,
        amount: i64,
        label: impl Into<String>,
    ) -> GameResult<bool> {
        let resource = resource.to_ascii_lowercase();
        let current = self.resource_amount(&resource)?;
        let maximum = match resource.as_str() {
            "money" => self.player.player_stats.max_money,
            "elixer" => self.player.player_stats.max_elixer,
            _ => unreachable!("resource_amount checked the id"),
        };
        let Some(next) = current.checked_add(amount) else {
            return Ok(false);
        };
        if next < 0 || next > maximum.max(0) {
            return Ok(false);
        }
        self.commands.push(MiniGameCommand::ChangeResource {
            resource,
            amount,
            label: label.into(),
        });
        Ok(true)
    }

    pub(crate) fn character_stat(&self, character: &str, stat: &str) -> GameResult<i32> {
        let stats = self
            .player
            .character_stats
            .characters
            .iter()
            .find(|(name, _)| name.eq_ignore_ascii_case(character))
            .map(|(_, stats)| stats)
            .ok_or_else(|| {
                GameError::CustomError(format!(
                    "minigame requested unknown character '{}'",
                    character
                ))
            })?;
        let stat = stat.to_ascii_lowercase();
        let owned = match stat.as_str() {
            "love" => stats.change_stats.love,
            "lust" => stats.change_stats.lust,
            "energy" => stats.change_stats.energy,
            "submissiveness" => stats.change_stats.submissiveness,
            _ => {
                return Err(GameError::CustomError(format!(
                    "minigame requested unknown character stat '{}'",
                    stat
                )))
            }
        };
        let queued = self
            .commands
            .iter()
            .filter_map(|command| match command {
                MiniGameCommand::ChangeCharacterStat {
                    character: queued_character,
                    stat: queued_stat,
                    amount,
                } if queued_character.eq_ignore_ascii_case(character) && queued_stat == &stat => {
                    Some(i64::from(*amount))
                }
                _ => None,
            })
            .try_fold(0_i64, |total, amount| total.checked_add(amount))
            .ok_or_else(|| {
                GameError::CustomError("minigame character stat amount overflowed".into())
            })?;
        let projected = i64::from(owned).checked_add(queued).ok_or_else(|| {
            GameError::CustomError("minigame character stat amount overflowed".into())
        })?;
        i32::try_from(projected)
            .map_err(|_| GameError::CustomError("minigame character stat amount overflowed".into()))
    }

    pub(crate) fn try_change_character_stat(
        &mut self,
        character: &str,
        stat: &str,
        amount: i32,
    ) -> GameResult<bool> {
        let stat = stat.to_ascii_lowercase();
        let current = self.character_stat(character, &stat)?;
        let Some(next) = current.checked_add(amount) else {
            return Ok(false);
        };
        if !(0..=100).contains(&next) {
            return Ok(false);
        }
        self.commands.push(MiniGameCommand::ChangeCharacterStat {
            character: character.to_string(),
            stat,
            amount,
        });
        Ok(true)
    }

    pub(crate) fn script_variable(&self, name: &str) -> i64 {
        self.commands
            .iter()
            .rev()
            .find_map(|command| match command {
                MiniGameCommand::SetVariable {
                    name: queued_name,
                    value,
                } if queued_name.eq_ignore_ascii_case(name) => Some(*value),
                _ => None,
            })
            .unwrap_or_else(|| {
                self.player
                    .script_variables
                    .get(&name.to_ascii_lowercase())
                    .copied()
                    .unwrap_or(0)
            })
    }

    pub(crate) fn set_script_variable(&mut self, name: &str, value: i64) -> GameResult {
        if !is_valid_variable_name(name) {
            return Err(GameError::CustomError(format!(
                "minigame requested invalid script variable '{}'",
                name
            )));
        }
        self.commands.push(MiniGameCommand::SetVariable {
            name: name.to_ascii_lowercase(),
            value,
        });
        Ok(())
    }

    pub(crate) fn into_commands(self) -> Vec<MiniGameCommand> {
        self.commands
    }
}

pub(crate) fn apply_runtime_commands(
    player: &mut Player,
    commands: Vec<MiniGameCommand>,
) -> GameResult {
    for command in commands {
        match command {
            MiniGameCommand::ChangeItem { item, amount } => {
                add_player_items(&mut player.inventory, &[Item { item, amount }])
            }
            MiniGameCommand::ChangeResource {
                resource,
                amount,
                label,
            } => match resource.as_str() {
                "money" => {
                    player.player_stats.money = player
                        .player_stats
                        .money
                        .checked_add(amount)
                        .ok_or_else(|| {
                            GameError::CustomError("minigame money change overflowed".into())
                        })?;
                    player.record_bank_transaction(amount, &label);
                }
                "elixer" => {
                    player.player_stats.elixer = player
                        .player_stats
                        .elixer
                        .checked_add(amount)
                        .ok_or_else(|| {
                            GameError::CustomError("minigame elixer change overflowed".into())
                        })?;
                }
                _ => unreachable!("MiniGameContext validates resource ids"),
            },
            MiniGameCommand::ChangeCharacterStat {
                character,
                stat,
                amount,
            } => {
                let stats = player
                    .character_stats
                    .characters
                    .iter_mut()
                    .find(|(name, _)| name.eq_ignore_ascii_case(&character))
                    .map(|(_, stats)| stats)
                    .ok_or_else(|| {
                        GameError::CustomError(format!(
                            "minigame character '{}' disappeared before commit",
                            character
                        ))
                    })?;
                let target = match stat.as_str() {
                    "love" => &mut stats.change_stats.love,
                    "lust" => &mut stats.change_stats.lust,
                    "energy" => &mut stats.change_stats.energy,
                    "submissiveness" => &mut stats.change_stats.submissiveness,
                    _ => unreachable!("MiniGameContext validates character stat ids"),
                };
                *target = target.checked_add(amount).ok_or_else(|| {
                    GameError::CustomError("minigame character stat change overflowed".into())
                })?;
            }
            MiniGameCommand::SetVariable { name, value } => {
                player.script_variables.insert(name, value);
            }
        }
    }
    Ok(())
}

pub(crate) trait MiniGame {
    /// Returning an action from update allows timer-driven games to finish without faking input.
    fn update(
        &mut self,
        ctx: &mut Context,
        player: &mut MiniGameContext<'_>,
    ) -> GameResult<MiniGameAction>;
    fn draw(
        &mut self,
        ctx: &mut Context,
        canvas: &mut graphics::Canvas,
        viewport: MiniGameViewport,
    ) -> GameResult;
    fn key_down(
        &mut self,
        keycode: KeyCode,
        repeated: bool,
        player: &mut MiniGameContext<'_>,
    ) -> GameResult<MiniGameAction>;

    fn mouse_button_down(
        &mut self,
        _button: MouseButton,
        _x: f32,
        _y: f32,
        _viewport: MiniGameViewport,
        _player: &mut MiniGameContext<'_>,
    ) -> GameResult<MiniGameAction> {
        Ok(MiniGameAction::None)
    }

    /// Completes a press; games with drag-and-drop resolve their drops here.
    fn mouse_button_up(
        &mut self,
        _button: MouseButton,
        _x: f32,
        _y: f32,
        _viewport: MiniGameViewport,
        _player: &mut MiniGameContext<'_>,
    ) -> GameResult<MiniGameAction> {
        Ok(MiniGameAction::None)
    }

    /// Sound effects queued since the last call, routed through the engine's audio pipeline.
    fn take_audio_commands(&mut self) -> Vec<crate::audio_manager::AudioCommand> {
        Vec::new()
    }
}

pub(crate) struct MiniGameRegistration {
    pub implementation: &'static str,
    pub outcomes: &'static [&'static str],
    pub metrics: &'static [&'static str],
    pub create: fn(&Value) -> Result<Box<dyn MiniGame>, String>,
    pub validate_settings: fn(&Value) -> Result<(), String>,
}

/// This is the only list a new Rust implementation joins. Configured variants need no Rust edits.
#[cfg(has_crown_court)]
const REGISTRATIONS: &[MiniGameRegistration] =
    &[traffic_runner::REGISTRATION, crown_court::REGISTRATION];
#[cfg(not(has_crown_court))]
const REGISTRATIONS: &[MiniGameRegistration] = &[traffic_runner::REGISTRATION];

fn registration(implementation: &str) -> Option<&'static MiniGameRegistration> {
    REGISTRATIONS
        .iter()
        .find(|entry| entry.implementation == implementation)
}

pub(crate) fn create(definition: &MiniGameDefinition) -> GameResult<Box<dyn MiniGame>> {
    let entry = registration(&definition.implementation).ok_or_else(|| {
        GameError::CustomError(format!(
            "minigame '{}' uses unregistered implementation '{}'",
            definition.id, definition.implementation
        ))
    })?;
    (entry.create)(definition.settings.value()).map_err(GameError::CustomError)
}

pub(crate) fn apply_outcome(
    definition: &MiniGameDefinition,
    outcome: &MiniGameOutcome,
    player: &mut Player,
) -> GameResult {
    let Some(configured) = definition.outcomes.get(&outcome.name) else {
        return Ok(());
    };

    for effect in &configured.effects {
        match effect {
            MiniGameEffect::SetVariable { name, value } => {
                let value = value.resolve(outcome).map_err(GameError::CustomError)?;
                player
                    .script_variables
                    .insert(name.to_ascii_lowercase(), value);
            }
            MiniGameEffect::AddItem { item, amount } => {
                let amount = amount.resolve(outcome).map_err(GameError::CustomError)?;
                let amount = i32::try_from(amount).map_err(|_| {
                    GameError::CustomError(format!(
                        "configured item change for '{}' is outside the i32 range",
                        item
                    ))
                })?;
                add_player_items(
                    &mut player.inventory,
                    &[Item {
                        item: item.clone(),
                        amount,
                    }],
                );
            }
        }
    }
    Ok(())
}

pub(crate) fn validate_definitions(
    definitions: &[MiniGameDefinition],
    declared_variables: &HashMap<String, i64>,
    errors: &mut Vec<String>,
) {
    let mut ids = std::collections::HashSet::new();
    for definition in definitions {
        let source = format!("minigame '{}'", definition.id);
        if !is_valid_id(&definition.id) {
            errors.push(format!(
                "{}: id must use lowercase letters, numbers and underscores",
                source
            ));
        }
        if !ids.insert(definition.id.clone()) {
            errors.push(format!("{}: duplicate configured id", source));
        }

        let Some(entry) = registration(&definition.implementation) else {
            errors.push(format!(
                "{}: implementation '{}' is not registered",
                source, definition.implementation
            ));
            continue;
        };
        if let Err(error) = (entry.validate_settings)(definition.settings.value()) {
            errors.push(format!("{} settings: {}", source, error));
        }

        for (outcome_name, outcome) in &definition.outcomes {
            if !entry.outcomes.contains(&outcome_name.as_str()) {
                errors.push(format!(
                    "{}: implementation '{}' does not emit outcome '{}'",
                    source, definition.implementation, outcome_name
                ));
            }
            for effect in &outcome.effects {
                let value = match effect {
                    MiniGameEffect::SetVariable { name, value } => {
                        if !is_valid_variable_name(name) {
                            errors.push(format!(
                                "{} outcome '{}': invalid script variable '{}'",
                                source, outcome_name, name
                            ));
                        } else if !declared_variables.contains_key(name) {
                            errors.push(format!(
                                "{} outcome '{}': script variable '{}' must be declared in new_game.json",
                                source, outcome_name, name
                            ));
                        }
                        value
                    }
                    MiniGameEffect::AddItem { item, amount } => {
                        if item.trim().is_empty() {
                            errors.push(format!(
                                "{} outcome '{}': item cannot be empty",
                                source, outcome_name
                            ));
                        }
                        amount
                    }
                };
                if let MiniGameValue::Metric { metric, .. } = value {
                    if !entry.metrics.contains(&metric.as_str()) {
                        errors.push(format!(
                            "{} outcome '{}': implementation '{}' does not emit metric '{}'",
                            source, outcome_name, definition.implementation, metric
                        ));
                    }
                }
            }
        }
    }
}

fn is_valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.chars().all(|character| {
            character.is_ascii_lowercase() || character.is_ascii_digit() || character == '_'
        })
        && id
            .chars()
            .next()
            .is_some_and(|character| !character.is_ascii_digit())
}

fn is_valid_variable_name(name: &str) -> bool {
    name == name.to_ascii_lowercase()
        && !name.is_empty()
        && name.chars().next().is_some_and(|c| !c.is_ascii_digit())
        && name
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_' || c == '.')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn configured_outcome_can_set_a_variable_and_add_an_item() {
        let definition: MiniGameDefinition = serde_json::from_str(
            r#"{
                "id":"test_runner",
                "implementation":"traffic_runner",
                "settings":{},
                "outcomes":{
                    "game_over":{"effects":[
                        {"type":"set_variable","name":"runner_score","value":{"metric":"distance"}},
                        {"type":"add_item","item":"Token","amount":2}
                    ]}
                }
            }"#,
        )
        .unwrap();
        let mut player = crate::player::default_player();
        apply_outcome(
            &definition,
            &MiniGameOutcome::new("game_over").with_metric("distance", 42),
            &mut player,
        )
        .unwrap();

        assert_eq!(player.script_variables.get("runner_score"), Some(&42));
        assert_eq!(
            player
                .inventory
                .iter()
                .find(|item| item.item == "Token")
                .map(|item| item.amount),
            Some(2)
        );
    }

    #[test]
    fn configured_variants_can_share_one_rust_implementation() {
        let base = crate::game_config::get()
            .minigame("traffic_runner")
            .unwrap()
            .clone();
        let mut hard = base.clone();
        hard.id = "traffic_runner_hard".into();
        hard.settings.0["start_speed"] = serde_json::json!(500.0);

        let mut errors = Vec::new();
        validate_definitions(
            &[base, hard],
            &crate::game_config::get().new_game.script_variables,
            &mut errors,
        );
        assert!(errors.is_empty(), "{}", errors.join("\n"));
    }

    #[test]
    fn validation_catches_unknown_result_channels() {
        let mut definition = crate::game_config::get()
            .minigame("traffic_runner")
            .unwrap()
            .clone();
        definition.outcomes.insert(
            "victory".into(),
            ConfiguredMiniGameOutcome {
                effects: vec![MiniGameEffect::SetVariable {
                    name: "undeclared_score".into(),
                    value: MiniGameValue::Metric {
                        metric: "coins".into(),
                        multiplier: 1,
                        offset: 0,
                    },
                }],
            },
        );

        let mut errors = Vec::new();
        validate_definitions(
            &[definition],
            &crate::game_config::get().new_game.script_variables,
            &mut errors,
        );
        let errors = errors.join("\n");
        assert!(errors.contains("does not emit outcome 'victory'"));
        assert!(errors.contains("must be declared in new_game.json"));
        assert!(errors.contains("does not emit metric 'coins'"));
    }

    fn settle_card_game(player: &mut Player, won: bool, opponent_card: &str) {
        let commands = {
            let mut context = MiniGameContext::new(player);
            // A real extension chooses this at runtime from the opponent's configured deck.
            if won {
                context.give_item(opponent_card, 1).unwrap();
            }
            context.into_commands()
        };
        apply_runtime_commands(player, commands).unwrap();
    }

    #[test]
    fn card_game_can_read_collection_and_award_dynamic_opponent_card_only_on_win() {
        let mut player = crate::player::default_player();
        player.inventory.push(Item {
            item: "Starter Knight".into(),
            amount: 2,
        });

        let context = MiniGameContext::new(&player);
        assert_eq!(context.item_count("starter knight"), 2);
        assert_eq!(
            context
                .player()
                .inventory
                .iter()
                .find(|item| item.item == "Starter Knight")
                .map(|item| item.amount),
            Some(2)
        );

        settle_card_game(&mut player, false, "Opponent Dragon");
        assert_eq!(
            player
                .inventory
                .iter()
                .find(|item| item.item == "Opponent Dragon")
                .map(|item| item.amount),
            None
        );

        settle_card_game(&mut player, true, "Opponent Dragon");
        assert_eq!(
            player
                .inventory
                .iter()
                .find(|item| item.item == "Opponent Dragon")
                .map(|item| item.amount),
            Some(1)
        );
    }

    #[test]
    fn runtime_spends_include_queued_changes_and_never_underflow() {
        let mut player = crate::player::default_player();
        player.inventory.push(Item {
            item: "Game Ticket".into(),
            amount: 1,
        });
        let character = player
            .character_stats
            .characters
            .keys()
            .next()
            .unwrap()
            .clone();
        let love = player.character_stats.characters[&character]
            .change_stats
            .love;

        let commands = {
            let mut context = MiniGameContext::new(&player);
            assert!(!context.try_consume_item("game ticket", 2).unwrap());
            assert!(context.try_consume_item("game ticket", 1).unwrap());
            assert_eq!(context.item_count("Game Ticket"), 0);
            assert!(!context.try_consume_item("Game Ticket", 1).unwrap());

            let money = context.resource_amount("money").unwrap();
            assert!(!context
                .try_change_resource("money", -(money + 1), "Card-game entry")
                .unwrap());
            assert!(context
                .try_change_resource("money", -money, "Card-game entry")
                .unwrap());
            assert!(!context
                .try_change_resource("money", -1, "Card-game entry")
                .unwrap());

            if love == 0 {
                assert!(!context
                    .try_change_character_stat(&character, "love", -1)
                    .unwrap());
            }
            context
                .set_script_variable("last_card_game_result", 1)
                .unwrap();
            assert_eq!(context.script_variable("last_card_game_result"), 1);
            context.into_commands()
        };

        apply_runtime_commands(&mut player, commands).unwrap();
        assert!(player
            .inventory
            .iter()
            .all(|item| !item.item.eq_ignore_ascii_case("game ticket")));
        assert_eq!(player.script_variables["last_card_game_result"], 1);
    }
}
