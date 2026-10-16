use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::default::Default;

use crate::phone_apps::messages::{receive_message_message, Message};
use crate::player::{Player, Resources};
use crate::script_ir::ConditionExpr;

#[derive(Clone, Serialize, Deserialize, Debug, Default)]
pub struct AllProgress {
    pub quests: HashMap<String, Vec<Quest>>,
    // Runtime quest-step gates keyed by (quest owner, quest id, quest item id). Keeping these
    // beside quest progress avoids baking dialogue-only parsing state into QuestItem payloads
    // that can also be embedded in phone messages.
    #[serde(with = "crate::serde_pairs")]
    pub activation_conditions: HashMap<(String, i32, i32), ConditionExpr>,
    // World staging per quest step (extra cast members, named stage position), keyed like
    // activation_conditions.
    #[serde(with = "crate::serde_pairs", default)]
    pub step_staging: HashMap<(String, i32, i32), QuestStepStaging>,
}

#[derive(Clone, Serialize, Deserialize, Debug, Default)]
pub struct QuestStepStaging {
    // Characters displayed beside the step's initiator (the initiator itself may be included;
    // it is deduplicated at display time).
    pub cast: Vec<String>,
    // Named stage position (see stage_positions.rs); None uses the configured default slot.
    pub position: Option<String>,
}

impl QuestStepStaging {
    pub fn is_empty(&self) -> bool {
        self.cast.is_empty() && self.position.is_none()
    }
}

#[derive(Clone, Serialize, Deserialize, Debug)]
pub struct Quest {
    pub quest_name: String,
    pub main_story_progress_required: i32,
    pub quest_main_character: String,
    pub quest_id: i32,
    pub quest_progress: i32,
    pub quest_item: Vec<QuestItem>,
    pub completed: bool,
    pub quest_completed_message_reward: Option<Message>,
    pub active_quest_item_id: i32,
}

impl Default for Quest {
    fn default() -> Self {
        Quest {
            quest_name: "".to_string(),
            main_story_progress_required: 0,
            quest_main_character: "".to_string(),
            quest_id: 0,
            quest_progress: 0,
            quest_item: Vec::new(),
            completed: false,
            quest_completed_message_reward: None,
            active_quest_item_id: 0,
        }
    }
}

#[derive(Clone, Serialize, Deserialize, Debug)]
pub struct QuestItem {
    pub quest_item_id: i32,
    pub quest_item_name: String,
    // Resources the player must hold (resource id -> amount) for the step to start.
    pub stats_required: Option<Resources>,
    pub item_requirements: Option<Vec<Item>>,
    pub building: String,
    pub location: String,
    pub time: u8,
    pub initiator: String,
    pub completed: bool,
}

impl Default for QuestItem {
    fn default() -> Self {
        QuestItem {
            quest_item_id: 0,
            quest_item_name: "".to_string(),
            stats_required: None,
            item_requirements: None,
            building: "".to_string(),
            location: "".to_string(),
            time: 0,
            initiator: "auto".to_string(),
            completed: false,
        }
    }
}

#[derive(Clone, Serialize, Deserialize, Debug)]
pub struct Item {
    pub item: String,
    pub amount: i32,
}

#[derive(Clone, Serialize, Deserialize, Debug)]
pub struct QuestItemInitiator {
    pub quest_id: i32,
    pub quest_item_id: i32,
    pub quest_main_character: String,
    pub initiator: String,
    pub cast: Vec<String>,
    pub position: Option<String>,
}

pub fn get_first_quest() -> AllProgress {
    let mut quests: HashMap<String, Vec<Quest>> = HashMap::new();
    for definition in &crate::game_config::get().quests {
        let steps: Vec<QuestItem> = definition
            .steps
            .iter()
            .map(|step| QuestItem {
                quest_item_id: step.id,
                quest_item_name: step.name.clone(),
                stats_required: step_resource_requirements(step),
                item_requirements: if step.required_items.is_empty() {
                    None
                } else {
                    Some(
                        step.required_items
                            .iter()
                            .map(|item| Item {
                                item: item.item.clone(),
                                amount: item.amount,
                            })
                            .collect(),
                    )
                },
                building: step.building.clone(),
                location: step.location.clone(),
                time: step.time,
                initiator: step.initiator.clone(),
                completed: false,
            })
            .collect();
        let active_quest_item_id = steps
            .iter()
            .map(|step: &QuestItem| step.quest_item_id)
            .min()
            .unwrap_or(0);
        quests
            .entry(definition.owner.clone())
            .or_default()
            .push(Quest {
                quest_name: definition.name.clone(),
                main_story_progress_required: definition.main_story_progress_required,
                quest_main_character: definition.owner.clone(),
                quest_id: definition.id,
                quest_progress: 0,
                quest_item: steps,
                completed: false,
                quest_completed_message_reward: definition.completion_message.as_ref().map(
                    |message| Message {
                        // Message threads are keyed by display name; the raw contact id would
                        // open a duplicate thread next to the real one.
                        sender: crate::game_config::get()
                            .characters
                            .characters
                            .iter()
                            .find(|character| character.id.eq_ignore_ascii_case(&message.contact))
                            .map(|character| character.display_name.clone())
                            .unwrap_or_else(|| message.contact.clone()),
                        message: message.text.clone(),
                        image: message.image.clone(),
                        mc_sent_message: message.sent_by_player,
                        ..Message::default()
                    },
                ),
                active_quest_item_id,
            });
    }
    for owner_quests in quests.values_mut() {
        owner_quests.sort_by_key(|quest| quest.quest_id);
    }
    let mut step_staging = HashMap::new();
    for definition in &crate::game_config::get().quests {
        for step in &definition.steps {
            let staging = QuestStepStaging {
                cast: step.cast.iter().map(|name| name.to_lowercase()).collect(),
                position: step.position.clone(),
            };
            if !staging.is_empty() {
                step_staging.insert(
                    (definition.owner.to_lowercase(), definition.id, step.id),
                    staging,
                );
            }
        }
    }
    AllProgress {
        quests,
        activation_conditions: HashMap::new(),
        step_staging,
    }
}

pub fn increase_progress(
    player: &mut Player,
    quest_main_character: String,
    quest_id: i32,
    quest_item_id: i32,
) {
    // Find and update the specific quest
    let mut completion_message: Option<Message> = None;
    if let Some(quests) = player.all_quests.quests.get_mut(&quest_main_character) {
        if let Some(quest) = quests.iter_mut().find(|q| q.quest_id == quest_id) {
            // Find and complete the specific quest item by its ID
            if let Some(current_item) = quest
                .quest_item
                .iter_mut()
                .find(|item| item.quest_item_id == quest_item_id)
            {
                current_item.completed = true;
                // Only increase quest progress if we completed the current active item
                if quest_item_id == quest.active_quest_item_id {
                    quest.quest_progress += 1;
                }
            }
            // The active step is always the lowest-id incomplete one; none left means the
            // quest is done, which fires its completion message exactly once.
            match quest
                .quest_item
                .iter()
                .filter(|item| !item.completed)
                .map(|item| item.quest_item_id)
                .min()
            {
                Some(next_item_id) => quest.active_quest_item_id = next_item_id,
                None => {
                    if !quest.completed {
                        quest.completed = true;
                        completion_message = quest.quest_completed_message_reward.clone();
                    }
                }
            }
        }
    }
    if let Some(mut message) = completion_message {
        message.timestamp = crate::phone_apps::messages::get_unix_time();
        receive_message_message(&mut player.phone_state.messages, message, false);
    }
}

// A step's resource requirements, merging the legacy money/elixer fields into the map.
fn step_resource_requirements(step: &crate::game_config::QuestStepDefinition) -> Option<Resources> {
    let mut required: Resources = step
        .required_resources
        .iter()
        .map(|(id, amount)| (id.to_ascii_lowercase(), *amount))
        .collect();
    if let Some(money) = step.required_money {
        required.entry("money".to_string()).or_insert(money);
    }
    if let Some(elixer) = step.required_elixer {
        required.entry("elixer".to_string()).or_insert(elixer);
    }
    required.retain(|_, amount| *amount > 0);
    (!required.is_empty()).then_some(required)
}

pub fn check_quest_requirements(player: &Player, required: Option<&Resources>) -> bool {
    required.is_none_or(|required| {
        required
            .iter()
            .all(|(id, amount)| player.resource(id) >= *amount)
    })
}

pub fn check_item_requirements(player_items: &[Item], required_items: Option<&Vec<Item>>) -> bool {
    if required_items.is_none() {
        return true;
    }
    required_items.as_ref().unwrap().iter().all(|required| {
        player_items
            .iter()
            .find(|owned| owned.item.eq_ignore_ascii_case(&required.item))
            .map(|owned| owned.amount >= required.amount)
            .unwrap_or(false)
    })
}

pub fn check_active_quest(
    player: &Player,
    building: &str,
    location: &str,
    time: &u8,
) -> Option<QuestItemInitiator> {
    active_quests_at(player, building, location, time)
        .into_iter()
        .next()
}

/// Every playable quest step at a world coordinate, in deterministic priority order. Main-story
/// steps come first, followed by owner/id/item order. Callers that react to a character click
/// must additionally filter by `initiator`; merely sharing a room never starts another
/// character's quest.
pub fn active_quests_at(
    player: &Player,
    building: &str,
    location: &str,
    time: &u8,
) -> Vec<QuestItemInitiator> {
    let mut matches: Vec<(bool, String, i32, i32, QuestItemInitiator)> = Vec::new();
    for (owner, quests) in &player.all_quests.quests {
        for quest in quests.iter().filter(|quest| !quest.completed) {
            let Some(item) = quest
                .quest_item
                .iter()
                .filter(|item| !item.completed)
                .min_by_key(|item| item.quest_item_id)
            else {
                continue;
            };
            if !item.building.eq_ignore_ascii_case(building)
                || !item.location.eq_ignore_ascii_case(location)
                || item.time != *time
                || !check_quest_requirements(player, item.stats_required.as_ref())
                || !check_item_requirements(&player.inventory, item.item_requirements.as_ref())
                || !quest_activation_condition_met(player, owner, quest, item)
                || (owner != "main"
                    && player.main_story_progress < quest.main_story_progress_required)
            {
                continue;
            }
            let staging = player.all_quests.step_staging.get(&(
                owner.to_lowercase(),
                quest.quest_id,
                item.quest_item_id,
            ));
            matches.push((
                owner != "main",
                owner.to_ascii_lowercase(),
                quest.quest_id,
                item.quest_item_id,
                QuestItemInitiator {
                    quest_id: quest.quest_id,
                    quest_item_id: item.quest_item_id,
                    quest_main_character: owner.clone(),
                    initiator: item.initiator.clone(),
                    cast: staging
                        .map(|staging| staging.cast.clone())
                        .unwrap_or_default(),
                    position: staging.and_then(|staging| staging.position.clone()),
                },
            ));
        }
    }
    matches.sort_by(|a, b| (&a.0, &a.1, a.2, a.3).cmp(&(&b.0, &b.1, b.2, b.3)));
    matches.into_iter().map(|entry| entry.4).collect()
}

pub fn active_quests_for_character(player: &Player, character: &str) -> Vec<QuestItemInitiator> {
    active_quests_at(player, &player.building, &player.location, &player.time)
        .into_iter()
        .filter(|quest| quest.initiator.eq_ignore_ascii_case(character))
        .collect()
}

fn quest_activation_condition_met(
    player: &Player,
    owner: &str,
    quest: &Quest,
    quest_item: &QuestItem,
) -> bool {
    player
        .all_quests
        .activation_conditions
        .get(&(
            owner.to_lowercase(),
            quest.quest_id,
            quest_item.quest_item_id,
        ))
        .is_none_or(|condition| condition.eval(player))
}

#[cfg_attr(not(test), allow(dead_code))]
pub fn add_quest_item_to_quest(
    quests: &AllProgress,
    new_quest_item: QuestItem,
    quest_name: &str,
    quest_id: &i32,
) -> AllProgress {
    add_quest_item_to_quest_with_condition(quests, new_quest_item, quest_name, quest_id, None, None)
}

pub fn add_quest_item_to_quest_with_condition(
    quests: &AllProgress,
    mut new_quest_item: QuestItem,
    quest_name: &str,
    quest_id: &i32,
    activation_condition: Option<ConditionExpr>,
    staging: Option<QuestStepStaging>,
) -> AllProgress {
    let mut quests_clone = quests.clone();
    let mut activation_key = None;
    if let Some(quests) = quests_clone.quests.get_mut(quest_name) {
        if let Some(target_quest) = quests.iter_mut().find(|q| &q.quest_id == quest_id) {
            // Find the maximum quest_item_id
            let max_id = target_quest
                .quest_item
                .iter()
                .map(|item| item.quest_item_id)
                .max()
                .unwrap_or(-1);

            // Set the new quest item's ID to max + 1
            new_quest_item.quest_item_id = max_id + 1;
            activation_key = Some((
                quest_name.to_lowercase(),
                *quest_id,
                new_quest_item.quest_item_id,
            ));
            log::debug!("new quest item in add function: {:?}", new_quest_item);
            target_quest.quest_item.push(new_quest_item);
            // An incomplete step on a quest flagged completed would never activate
            // (check_active_quest skips completed quests), so adding one reopens the
            // quest and re-derives the active step.
            target_quest.completed = false;
            if let Some(next_item_id) = target_quest
                .quest_item
                .iter()
                .filter(|item| !item.completed)
                .map(|item| item.quest_item_id)
                .min()
            {
                target_quest.active_quest_item_id = next_item_id;
            }
        } else {
            log::warn!("target quest not found in add function");
        }
    } else {
        log::warn!("quests not found in add function");
    }
    if let Some(key) = activation_key {
        if let Some(condition) = activation_condition {
            quests_clone
                .activation_conditions
                .insert(key.clone(), condition);
        }
        if let Some(staging) = staging.filter(|staging| !staging.is_empty()) {
            quests_clone.step_staging.insert(key, staging);
        }
    }
    quests_clone
}

#[allow(dead_code)] // Legacy wrapper around the condition-aware quest insertion API.
pub fn add_quest_to_quests(quests: &mut AllProgress, new_quest: Quest) {
    add_quest_to_quests_with_condition(quests, new_quest, None, None)
}

pub fn add_quest_to_quests_with_condition(
    quests: &mut AllProgress,
    mut new_quest: Quest,
    activation_condition: Option<ConditionExpr>,
    staging: Option<QuestStepStaging>,
) {
    let character = new_quest.quest_main_character.clone();
    // Check if there's already a Vec<Quest> for this character
    let activation_key = if let Some(character_quests) = quests.quests.get_mut(&character) {
        // Find highest quest_id
        let max_id = character_quests
            .iter()
            .map(|quest| quest.quest_id)
            .max()
            .unwrap_or(-1);

        // Set new quest's ID to max + 1
        new_quest.quest_id = max_id + 1;
        let key = new_quest.quest_item.first().map(|item| {
            (
                character.to_lowercase(),
                new_quest.quest_id,
                item.quest_item_id,
            )
        });

        // Add the quest
        character_quests.push(new_quest);
        key
    } else {
        // Create new Vec<Quest> for this character
        let mut quest_vec = Vec::new();
        new_quest.quest_id = 0; // First quest for this character
        let key = new_quest.quest_item.first().map(|item| {
            (
                character.to_lowercase(),
                new_quest.quest_id,
                item.quest_item_id,
            )
        });
        quest_vec.push(new_quest);
        quests.quests.insert(character.clone(), quest_vec);
        key
    };
    if let Some(key) = activation_key {
        if let Some(condition) = activation_condition {
            quests.activation_conditions.insert(key.clone(), condition);
        }
        if let Some(staging) = staging.filter(|staging| !staging.is_empty()) {
            quests.step_staging.insert(key, staging);
        }
    }
}

pub fn get_quests_for_map(player: &Player) -> HashMap<String, (String, f32, f32)> {
    let mut map_quests: HashMap<String, (String, f32, f32)> = HashMap::new();

    for (owner, quests) in player.all_quests.quests.iter() {
        for quest in quests.iter().filter(|q| !q.completed) {
            // A marker must point at the step the player can actually do next, and only for
            // quests the story has unlocked (mirrors check_active_quest).
            if owner != "main" && player.main_story_progress < quest.main_story_progress_required {
                continue;
            }
            if let Some(active_item) = quest
                .quest_item
                .iter()
                .filter(|item| !item.completed)
                .min_by_key(|item| item.quest_item_id)
            {
                if !quest_activation_condition_met(player, owner, quest, active_item) {
                    continue;
                }
                map_quests
                    .entry(active_item.building.clone())
                    .or_insert_with(|| (quest.quest_main_character.clone(), 0.0, 0.0));
            }
        }
    }

    map_quests
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::script_ir::parse_condition_expr;

    #[test]
    fn item_requirements_enforce_quantity_case_insensitively() {
        let owned = vec![Item {
            item: "Rose".to_string(),
            amount: 2,
        }];
        let enough = vec![Item {
            item: "rose".to_string(),
            amount: 2,
        }];
        let too_many = vec![Item {
            item: "rose".to_string(),
            amount: 3,
        }];

        assert!(check_item_requirements(&owned, Some(&enough)));
        assert!(!check_item_requirements(&owned, Some(&too_many)));
    }

    #[test]
    fn resource_requirements_compare_every_listed_resource() {
        let mut player = crate::player::default_player();
        player.set_resource("money", 100);
        player.set_resource("elixer", 5);
        let need = |pairs: &[(&str, i64)]| -> Resources {
            pairs
                .iter()
                .map(|(id, amount)| (id.to_string(), *amount))
                .collect()
        };

        assert!(check_quest_requirements(&player, None));
        assert!(check_quest_requirements(
            &player,
            Some(&need(&[("money", 100), ("elixer", 5)]))
        ));
        assert!(!check_quest_requirements(
            &player,
            Some(&need(&[("money", 101)]))
        ));
        assert!(!check_quest_requirements(
            &player,
            Some(&need(&[("elixer", 6)]))
        ));
    }

    #[test]
    fn step_added_before_completion_keeps_quest_open() {
        // Mirrors a script's $new_quest_item on a single-step quest: the new step is
        // added first, then the played step completes. The quest must stay open with
        // the new step active instead of being marked completed.
        let mut player = crate::player::default_player();
        player.all_quests.quests.insert(
            "main".to_string(),
            vec![Quest {
                quest_name: "A new life".to_string(),
                quest_main_character: "main".to_string(),
                quest_item: vec![QuestItem {
                    quest_item_id: 0,
                    ..QuestItem::default()
                }],
                ..Quest::default()
            }],
        );

        player.all_quests = add_quest_item_to_quest(
            &player.all_quests,
            QuestItem {
                quest_item_name: "I wonder how Mina is doing".to_string(),
                building: "mina_home".to_string(),
                location: "living_room".to_string(),
                time: 2,
                initiator: "mina".to_string(),
                ..QuestItem::default()
            },
            "main",
            &0,
        );
        increase_progress(&mut player, "main".to_string(), 0, 0);

        let quest = &player.all_quests.quests["main"][0];
        assert!(!quest.completed);
        assert_eq!(quest.active_quest_item_id, 1);
        let found = check_active_quest(&player, "mina_home", "living_room", &2)
            .expect("new step should activate");
        assert_eq!(found.quest_item_id, 1);
        assert_eq!(found.initiator, "mina");
    }

    #[test]
    fn adding_step_to_completed_quest_reopens_it() {
        let mut player = crate::player::default_player();
        player.all_quests.quests.insert(
            "main".to_string(),
            vec![Quest {
                quest_main_character: "main".to_string(),
                quest_item: vec![QuestItem {
                    quest_item_id: 0,
                    completed: true,
                    ..QuestItem::default()
                }],
                completed: true,
                active_quest_item_id: 0,
                ..Quest::default()
            }],
        );

        player.all_quests =
            add_quest_item_to_quest(&player.all_quests, QuestItem::default(), "main", &0);

        let quest = &player.all_quests.quests["main"][0];
        assert!(!quest.completed);
        assert_eq!(quest.active_quest_item_id, 1);
    }

    #[test]
    fn gated_step_activates_only_after_its_variable_becomes_true() {
        let mut player = crate::player::default_player();
        player.all_quests.quests.insert(
            "main".to_string(),
            vec![Quest {
                quest_main_character: "main".to_string(),
                quest_id: 6,
                quest_item: vec![QuestItem {
                    quest_item_id: 2,
                    building: "school".to_string(),
                    location: "sports_field".to_string(),
                    time: 1,
                    ..QuestItem::default()
                }],
                ..Quest::default()
            }],
        );
        let (condition, end) =
            parse_condition_expr(&["var", "rose_in_xes", "==", "true"], 0).unwrap();
        assert_eq!(end, 4);
        player
            .all_quests
            .activation_conditions
            .insert(("main".to_string(), 6, 2), condition);

        let building = "school".to_string();
        let location = "sports_field".to_string();
        assert!(check_active_quest(&player, &building, &location, &1).is_none());
        assert!(!get_quests_for_map(&player).contains_key("school"));

        player.script_variables.insert("rose_in_xes".to_string(), 1);
        let active = check_active_quest(&player, &building, &location, &1)
            .expect("quest step should activate when rose_in_xes becomes true");
        assert_eq!(active.quest_id, 6);
        assert_eq!(active.quest_item_id, 2);
        assert!(get_quests_for_map(&player).contains_key("school"));
    }

    #[test]
    fn completing_all_steps_finishes_quest_and_sends_reward_once() {
        let mut player = crate::player::default_player();
        player.all_quests.quests.insert(
            "tester".to_string(),
            vec![Quest {
                quest_name: "Test quest".to_string(),
                quest_main_character: "tester".to_string(),
                quest_item: vec![
                    QuestItem {
                        quest_item_id: 0,
                        ..QuestItem::default()
                    },
                    QuestItem {
                        quest_item_id: 1,
                        ..QuestItem::default()
                    },
                ],
                quest_completed_message_reward: Some(Message {
                    sender: "TestSender".to_string(),
                    message: "You did it!".to_string(),
                    ..Message::default()
                }),
                ..Quest::default()
            }],
        );

        increase_progress(&mut player, "tester".to_string(), 0, 0);
        {
            let quest = &player.all_quests.quests["tester"][0];
            assert!(!quest.completed);
            assert_eq!(quest.active_quest_item_id, 1);
            assert_eq!(quest.quest_progress, 1);
        }
        assert!(!player
            .phone_state
            .messages
            .messages
            .contains_key("TestSender"));

        increase_progress(&mut player, "tester".to_string(), 0, 1);
        let quest = &player.all_quests.quests["tester"][0];
        assert!(quest.completed);
        assert_eq!(quest.quest_progress, 2);
        let thread = &player.phone_state.messages.messages["TestSender"];
        assert_eq!(thread.messages.last().unwrap().message, "You did it!");
        assert!(!thread.read);
        let message_count = thread.messages.len();

        // Re-completing the last step must not resend the reward.
        increase_progress(&mut player, "tester".to_string(), 0, 1);
        assert_eq!(
            player.phone_state.messages.messages["TestSender"]
                .messages
                .len(),
            message_count
        );
    }
}
