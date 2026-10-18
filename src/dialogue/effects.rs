//! What a script does to the game besides showing lines: resources, items, stat changes, quests,
//! messages, presences, gateways and the like.
//!
//! Each effect sits at one point of the script and is applied when the reader passes that point,
//! so an effect written inside one branch only happens on that branch, and a later `$if` sees
//! it. Back (rollback) restores the player as it was, which undoes effects with it. What the
//! player gained or lost is collected along the way and shown by the outcome reveal when the
//! dialogue ends.

use super::*;

/// One script effect. Built by the parser; applied by [`ScriptEffect::apply`].
#[derive(Clone, Debug)]
pub(crate) enum ScriptEffect {
    // `$stats` — resource changes, rolled when applied.
    Resources(Vec<ResourceReward>),
    // `$items`
    Items(Vec<Item>),
    // A picked choice option's stat consequences.
    Consequences(Vec<Consequence>),
    // `$receive_message`, `$receive_message_script`, `$send_message_script`
    Message(PhoneMessageReward),
    // `$get_numbers`
    PhoneNumbers(Vec<String>),
    // `$disabled_gateway` / `$enable_gateway`
    DisableGateway(DisabledGateway),
    EnableGateway(GatewayToDisable),
    // `$new_quest_item` (adds a step to the quest this dialogue belongs to) / `$new_quest_full`
    NewQuestItem(ParsedQuestItem),
    NewQuest(Box<ParsedQuest>),
    // `$unlock_app`
    UnlockApp(String),
    // `$exit_lock` / `$exit_unlock`
    ExitLock(bool),
    // `$character_activation` / `$disappear_character`
    Presence(CharacterPresence),
    RemovePresence(PresenceRemoval),
    // `$set_next_interaction` / `$interaction_offer` / `$clear_next_interaction`
    Interaction(InteractionOverride),
    ClearInteraction(InteractionClear),
    // `$time <period> [sticky]`: where the clock stands when the dialogue ends.
    SetTime { value: u8, sticky: bool },
    // `$location <building> <location> sticky`: where the player stands when it ends.
    FinalLocation { building: String, location: String },
}

/// A directive that runs when the reader arrives at a line (written between the line's `$label`
/// and the line itself, or before the first line of the script).
#[derive(Clone, Debug)]
pub(crate) enum LineOp {
    Set(VariableSet),
    Effect(Box<ScriptEffect>),
    Jump(DialogueJump),
}

/// End-of-dialogue state the script decides along the way.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub(crate) struct FlowOutcome {
    pub(crate) final_time: Option<u8>,
    pub(crate) sticky_time: bool,
    pub(crate) final_location: Option<(String, String)>,
}

/// Everything the outcome reveal will show, accumulated as effects apply.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub(crate) struct PendingOutcome {
    // Randomized rewards, each revealed with its own card.
    pub(crate) random: Vec<OutcomeEntry>,
    // Net change per resource / item / stat, for the summary.
    pub(crate) deltas: Vec<OutcomeDelta>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct OutcomeDelta {
    pub(crate) key: OutcomeKey,
    pub(crate) amount: i64,
    // Highest rarity roll among the rewards that contributed.
    pub(crate) rarity_roll: f64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) enum OutcomeKey {
    Resource(String),
    Item(String),
    Stat { character: String, stat: String },
}

impl PendingOutcome {
    fn add(&mut self, key: OutcomeKey, amount: i64, rarity_roll: f64) {
        if amount == 0 {
            return;
        }
        match self.deltas.iter_mut().find(|delta| delta.key == key) {
            Some(delta) => {
                delta.amount += amount;
                delta.rarity_roll = delta.rarity_roll.max(rarity_roll);
            }
            None => self.deltas.push(OutcomeDelta {
                key,
                amount,
                rarity_roll,
            }),
        }
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.random.is_empty() && self.deltas.iter().all(|delta| delta.amount == 0)
    }

    /// The reveal for everything collected: randomized cards first, then the summary.
    pub(crate) fn into_reveal(self) -> Option<OutcomeReveal> {
        if self.is_empty() {
            return None;
        }
        let mut rng = rand::thread_rng();
        let summary = self
            .deltas
            .iter()
            .filter(|delta| delta.amount != 0)
            .map(|delta| {
                let (label, icon, accent) = outcome_presentation(&delta.key);
                let rarity = crate::game_config::reward_rarity(delta.rarity_roll);
                OutcomeEntry {
                    label,
                    amount: delta.amount,
                    icon,
                    accent,
                    rarity: rarity.id.clone(),
                    rarity_color: rarity.color,
                    spin: rng.gen_range(-0.32..0.32),
                }
            })
            .collect();
        Some(OutcomeReveal::new(self.random, summary))
    }
}

// Label, icon and accent color an outcome card uses.
fn outcome_presentation(key: &OutcomeKey) -> (String, String, [f32; 4]) {
    let presentation = &crate::game_config::get().presentation;
    match key {
        OutcomeKey::Resource(id) => {
            let resource = crate::game_config::find_resource(id);
            (
                crate::game_config::display_name(id),
                resource
                    .map(|resource| resource.icon.clone())
                    .unwrap_or_default(),
                resource.map_or([1.0, 1.0, 1.0, 1.0], |resource| resource.primary_color),
            )
        }
        OutcomeKey::Item(name) => {
            let item = presentation
                .inventory_items
                .iter()
                .find(|item| item.id.eq_ignore_ascii_case(name));
            (
                item.map_or_else(|| name.clone(), |item| item.name.clone()),
                item.map(|item| item.icon.clone())
                    .unwrap_or_else(|| presentation.assets.outcome_item_icon.clone()),
                [0.82, 0.72, 0.48, 1.0],
            )
        }
        OutcomeKey::Stat { character, stat } => (
            format!(
                "{} · {}",
                crate::game_config::character(character)
                    .map_or_else(|| character.clone(), |c| c.display_name.clone()),
                crate::game_config::display_name(stat)
            ),
            crate::game_config::asset(&presentation.assets.stat_icon_template, stat),
            crate::game_config::stat(stat).map_or([1.0, 1.0, 1.0, 1.0], |stat| stat.color),
        ),
    }
}

/// What the effects of one dialogue need to know about it.
pub(crate) struct EffectContext<'a> {
    // (quest owner, quest id) when this is a quest dialogue; `$new_quest_item` adds to it.
    pub(crate) quest: Option<(&'a str, i32)>,
    pub(crate) outcome: &'a mut PendingOutcome,
    pub(crate) flow: &'a mut FlowOutcome,
}

impl ScriptEffect {
    pub(crate) fn apply(&self, player: &mut Player, cx: &mut EffectContext) {
        // Rolls come from the player's script RNG (so Back replays them) via a copy, because the
        // arms below also change the player; the advanced copy is written back at the end.
        let rng_state = player.script_rng.clone();
        let mut rng = &rng_state;
        match self {
            ScriptEffect::Resources(rewards) => {
                for reward in rewards {
                    let rolled = roll_reward(
                        &mut rng,
                        reward.amount,
                        &reward.randomization,
                        resource_random_defaults(&reward.id),
                    );
                    let applied = player.change_resource(&reward.id, rolled.amount);
                    if crate::game_config::is_bank_resource(&reward.id) {
                        let label = cx
                            .quest
                            .and_then(|(owner, _)| crate::game_config::character(owner))
                            .map(|character| character.display_name.clone())
                            .unwrap_or_else(|| crate::ui_text::get("bank_story_label"));
                        player.record_bank_transaction(applied, &label);
                    }
                    if rolled.randomized {
                        cx.outcome.random.push(random_entry(
                            OutcomeKey::Resource(reward.id.clone()),
                            rolled.amount,
                            rolled.rarity_roll,
                            &mut rng,
                        ));
                    }
                    cx.outcome.add(
                        OutcomeKey::Resource(reward.id.to_ascii_lowercase()),
                        applied,
                        rolled.rarity_roll,
                    );
                }
            }
            ScriptEffect::Items(items) => {
                for item in items {
                    let count = |player: &Player| {
                        player
                            .inventory
                            .iter()
                            .find(|owned| owned.item.eq_ignore_ascii_case(&item.item))
                            .map_or(0, |owned| owned.amount)
                    };
                    let before = count(player);
                    add_player_items(&mut player.inventory, std::slice::from_ref(item));
                    let applied = (count(player) - before) as i64;
                    cx.outcome
                        .add(OutcomeKey::Item(item.item.clone()), applied, 0.0);
                }
            }
            ScriptEffect::Consequences(consequences) => {
                let mut resolved = Vec::with_capacity(consequences.len());
                let mut rolls = Vec::with_capacity(consequences.len());
                for consequence in consequences {
                    let rolled = roll_reward(
                        &mut rng,
                        consequence.change as i64,
                        &consequence.randomization,
                        stat_random_defaults(&consequence.stat),
                    );
                    if rolled.randomized {
                        let character = crate::game_config::character_id(&consequence.character)
                            .unwrap_or_else(|| consequence.character.to_ascii_lowercase());
                        cx.outcome.random.push(random_entry(
                            OutcomeKey::Stat {
                                character,
                                stat: consequence.stat.to_ascii_lowercase(),
                            },
                            rolled.amount,
                            rolled.rarity_roll,
                            &mut rng,
                        ));
                    }
                    rolls.push(rolled.rarity_roll);
                    resolved.push(Consequence {
                        character: consequence.character.clone(),
                        stat: consequence.stat.clone(),
                        change: rolled.amount.clamp(i32::MIN as i64, i32::MAX as i64) as i32,
                        randomization: RewardRandomization::Absolute,
                    });
                }
                let applied = apply_consequences(&mut player.character_stats, &resolved);
                for (((character, stat), delta), roll) in applied.into_iter().zip(rolls) {
                    cx.outcome
                        .add(OutcomeKey::Stat { character, stat }, delta as i64, roll);
                }
            }
            ScriptEffect::Message(reward) => match reward {
                PhoneMessageReward::Simple(message) => receive_message(&mut player.phone_state.messages, message.sender.clone(), message.message.clone(), MessageExtras { image: message.image.clone(), ..Default::default() }),
                PhoneMessageReward::IncomingScript(id) | PhoneMessageReward::OutgoingScript(id) => {
                    if let Err(error) = trigger_message_script(player, id) {
                        log::error!("message script '{}' failed: {}", id, error);
                    }
                }
            },
            ScriptEffect::PhoneNumbers(characters) => {
                for character in characters {
                    set_number_true(character, &mut player.character_stats);
                }
            }
            ScriptEffect::DisableGateway(gateway) => add_disabled_gateway(player, gateway.clone()),
            ScriptEffect::EnableGateway(gateway) => remove_disabled_gateway(
                player,
                &gateway.building,
                &gateway.location,
                &gateway.gateway,
            ),
            ScriptEffect::NewQuestItem(quest_item) => match cx.quest {
                Some((owner, quest_id)) => {
                    player.all_quests = add_quest_item_to_quest_with_condition(
                        &player.all_quests,
                        quest_item.item.clone(),
                        owner,
                        &quest_id,
                        quest_item.activation_condition.clone(),
                        quest_item.staging.clone(),
                    );
                }
                None => log::warn!(
                    "$new_quest_item '{}' ignored: this dialogue is not part of a quest (use $new_quest_full)",
                    quest_item.item.quest_item_name
                ),
            },
            ScriptEffect::NewQuest(quest) => add_quest_to_quests_with_condition(
                &mut player.all_quests,
                quest.quest.clone(),
                quest.activation_condition.clone(),
                quest.staging.clone(),
            ),
            ScriptEffect::UnlockApp(app) => {
                player.phone_state.apps_inaccessable.remove(app);
            }
            ScriptEffect::ExitLock(locked) => player.exit_lock = *locked,
            ScriptEffect::Presence(presence) => {
                player
                    .character_presences
                    .insert(presence.id.clone(), presence.clone());
            }
            ScriptEffect::RemovePresence(removal) => remove_presence(player, removal),
            ScriptEffect::Interaction(interaction) => {
                player
                    .interaction_overrides
                    .insert(interaction.id.clone(), interaction.clone());
            }
            ScriptEffect::ClearInteraction(clear) => {
                player.interaction_overrides.retain(|_, interaction| {
                    !(interaction.character.eq_ignore_ascii_case(&clear.character)
                        && interaction.building.eq_ignore_ascii_case(&clear.building)
                        && interaction.location.eq_ignore_ascii_case(&clear.location))
                });
            }
            ScriptEffect::SetTime { value, sticky } => {
                cx.flow.final_time = Some(*value);
                cx.flow.sticky_time = *sticky;
            }
            ScriptEffect::FinalLocation { building, location } => {
                cx.flow.final_location = Some((building.clone(), location.clone()));
            }
        }
        player.script_rng = rng_state;
    }

    /// The most this effect can take away from each resource (negative amounts), for the
    /// up-front affordability check.
    pub(crate) fn worst_case_costs(&self) -> Vec<(String, i64)> {
        match self {
            ScriptEffect::Resources(rewards) => rewards
                .iter()
                .map(|reward| {
                    (
                        reward.id.to_ascii_lowercase(),
                        lowest_possible_reward(
                            reward.amount,
                            &reward.randomization,
                            resource_random_defaults(&reward.id),
                        ),
                    )
                })
                .filter(|(_, amount)| *amount < 0)
                .collect(),
            _ => Vec::new(),
        }
    }
}

fn random_entry(
    key: OutcomeKey,
    amount: i64,
    rarity_roll: f64,
    rng: &mut impl Rng,
) -> OutcomeEntry {
    let (label, icon, accent) = outcome_presentation(&key);
    let rarity = crate::game_config::reward_rarity(rarity_roll);
    OutcomeEntry {
        label,
        amount,
        icon,
        accent,
        rarity: rarity.id.clone(),
        rarity_color: rarity.color,
        spin: rng.gen_range(-0.32..0.32),
    }
}

fn matches_character(name: &str, character: &str, displayed: &[(String, String)]) -> bool {
    name.eq_ignore_ascii_case(character)
        || displayed
            .iter()
            .any(|(shown, _)| shown.eq_ignore_ascii_case(name))
}

fn remove_presence(player: &mut Player, removal: &PresenceRemoval) {
    player
        .character_activations
        .retain(|(building, location), activation| match removal {
            PresenceRemoval::Character(name) => !matches_character(
                name,
                &activation.character,
                &activation.displayed_characters,
            ),
            PresenceRemoval::Scoped {
                character,
                building: removed_building,
                location: removed_location,
            } => {
                !(building.eq_ignore_ascii_case(removed_building)
                    && location.eq_ignore_ascii_case(removed_location)
                    && matches_character(
                        character,
                        &activation.character,
                        &activation.displayed_characters,
                    ))
            }
            PresenceRemoval::Id(_) => true,
        });
    player
        .character_presences
        .retain(|id, presence| match removal {
            PresenceRemoval::Character(name) => {
                !matches_character(name, &presence.character, &presence.displayed_characters)
            }
            PresenceRemoval::Scoped {
                character,
                building,
                location,
            } => {
                !(presence.building.eq_ignore_ascii_case(building)
                    && presence.location.eq_ignore_ascii_case(location)
                    && matches_character(
                        character,
                        &presence.character,
                        &presence.displayed_characters,
                    ))
            }
            PresenceRemoval::Id(removed) => !id.eq_ignore_ascii_case(removed),
        });
}
