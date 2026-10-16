use std::path::{Component, Path};

use crate::player::{InteractionRepeat, Player};
use crate::quests::{active_quests_for_character, QuestItemInitiator};

#[derive(Clone, Debug)]
pub enum DialogueLaunch {
    Quest(QuestItemInitiator),
    DialogueId(String),
    Ambient(String),
    // A script file by path (extensions and tools start arbitrary scripts this way).
    Script(String),
    Leave,
}

#[derive(Clone, Debug)]
pub(crate) struct InteractionOffer {
    pub id: String,
    pub label: String,
    pub priority: i32,
    pub launch: DialogueLaunch,
    pub consume_override: Option<String>,
}

fn quest_label(player: &Player, selected: &QuestItemInitiator) -> String {
    player
        .all_quests
        .quests
        .get(&selected.quest_main_character)
        .into_iter()
        .flat_map(|quests| quests.iter())
        .find(|quest| quest.quest_id == selected.quest_id)
        .and_then(|quest| {
            quest
                .quest_item
                .iter()
                .find(|item| item.quest_item_id == selected.quest_item_id)
        })
        .map(|item| format!("Continue: {}", item.quest_item_name))
        .unwrap_or_else(|| crate::ui_text::get("continue_quest"))
}

pub(crate) fn interaction_offers(player: &Player, character: &str) -> Vec<InteractionOffer> {
    let mut offers = Vec::new();

    for quest in active_quests_for_character(player, character) {
        offers.push(InteractionOffer {
            id: format!(
                "quest:{}:{}:{}",
                quest.quest_main_character, quest.quest_id, quest.quest_item_id
            ),
            label: quest_label(player, &quest),
            priority: 100,
            launch: DialogueLaunch::Quest(quest),
            consume_override: None,
        });
    }

    for interaction in player
        .interaction_overrides
        .values()
        .filter(|interaction| interaction.matches(player, character))
    {
        offers.push(InteractionOffer {
            id: interaction.id.clone(),
            label: interaction.label.clone(),
            priority: interaction.priority,
            launch: DialogueLaunch::DialogueId(interaction.dialogue_id.clone()),
            consume_override: (interaction.repeat == InteractionRepeat::Once)
                .then(|| interaction.id.clone()),
        });
    }

    let active_presence = player
        .character_presences
        .values()
        .filter(|presence| {
            presence.is_active(player) && presence.character.eq_ignore_ascii_case(character)
        })
        .max_by(|a, b| (a.priority, &a.id).cmp(&(b.priority, &b.id)));
    let legacy_presence_active =
        player
            .character_activations
            .iter()
            .any(|((building, location), activation)| {
                building.eq_ignore_ascii_case(&player.building)
                    && location.eq_ignore_ascii_case(&player.location)
                    && activation.time == player.time
                    && activation
                        .days
                        .as_ref()
                        .is_none_or(|days| days.contains(&player.day_of_the_week))
                    && (activation.character.eq_ignore_ascii_case(character)
                        || activation
                            .displayed_characters
                            .iter()
                            .any(|(displayed, _)| displayed.eq_ignore_ascii_case(character)))
            });
    // Quest initiators can be visible without an ambient presence. In that case, offering Talk
    // would bypass the story flag on the presence and expose location dialogue too early.
    if active_presence.is_some() || legacy_presence_active {
        offers.push(InteractionOffer {
            id: format!("ambient:{}", character.to_ascii_lowercase()),
            label: crate::ui_text::get("talk"),
            priority: 0,
            launch: active_presence
                .and_then(|presence| presence.dialogue_id.clone())
                .map(DialogueLaunch::DialogueId)
                .unwrap_or_else(|| DialogueLaunch::Ambient(character.to_ascii_lowercase())),
            consume_override: None,
        });
    }
    offers.push(InteractionOffer {
        id: "leave".to_string(),
        label: crate::ui_text::get("leave"),
        priority: i32::MIN,
        launch: DialogueLaunch::Leave,
        consume_override: None,
    });

    offers.sort_by(|a, b| b.priority.cmp(&a.priority).then_with(|| a.id.cmp(&b.id)));
    offers
}

pub(crate) fn consume_offer(player: &mut Player, offer: &InteractionOffer) {
    if let Some(id) = &offer.consume_override {
        player.interaction_overrides.remove(id);
    }
}

fn safe_dialogue_id(id: &str) -> bool {
    !id.is_empty()
        && !Path::new(id).is_absolute()
        && Path::new(id)
            .components()
            .all(|component| matches!(component, Component::Normal(_)))
}

pub(crate) fn dialogue_id_path(id: &str) -> Result<String, String> {
    if !safe_dialogue_id(id) {
        return Err(format!("unsafe dialogue id '{}'", id));
    }
    let id = id.trim_end_matches(".txt");
    let candidates = [
        crate::paths::game_path(format!("dialogues/interactions/{}.txt", id)),
        crate::paths::game_path(format!("dialogues/{}.txt", id)),
    ];
    candidates
        .into_iter()
        .find(|path| path.exists())
        .map(|path| path.to_string_lossy().into_owned())
        .ok_or_else(|| format!("dialogue id '{}' does not resolve to an authored file", id))
}

pub(crate) fn ambient_dialogue_path(player: &Player, character: &str) -> String {
    ambient_dialogue_candidates(player, character)
        .into_iter()
        .find(|path| Path::new(path).exists())
        .unwrap_or_else(|| crate::paths::game_path_string("dialogues/default.txt"))
}

// Where a character's ambient talk may live, most specific first.
fn ambient_dialogue_candidates(player: &Player, character: &str) -> Vec<String> {
    let progress = player
        .character_stats
        .find(character)
        .map(|stats| stats.character_progress)
        .unwrap_or(0);
    let building = player.building.to_ascii_lowercase();
    let location = player.location.to_ascii_lowercase();
    let character = character.to_ascii_lowercase();
    vec![
        crate::paths::game_path_string(format!(
            "dialogues/location_dialogue/{}/{}/{}/{}.txt",
            building, location, character, progress
        )),
        crate::paths::game_path_string(format!(
            "dialogues/location_dialogue/{}/{}/{}/0.txt",
            building, location, character
        )),
        crate::paths::game_path_string(format!(
            "dialogues/location_dialogue/{}/{}/{}.txt",
            location, character, progress
        )),
        crate::paths::game_path_string(format!(
            "dialogues/location_dialogue/{}/{}/0.txt",
            location, character
        )),
        // Older layouts kept scripts at location_dialogue/<character>/<progress>. They stay a
        // last-resort fallback so newer scoped dialogue always wins.
        crate::paths::game_path_string(format!(
            "dialogues/location_dialogue/{}/{}.txt",
            character, progress
        )),
        crate::paths::game_path_string(format!("dialogues/location_dialogue/{}/0.txt", character)),
        crate::paths::game_path_string(format!("dialogues/character/{}/default.txt", character)),
        crate::paths::game_path_string("dialogues/default.txt"),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::player::{InteractionOverride, InteractionRepeat};
    use crate::quests::{Quest, QuestItem};

    #[test]
    fn unsafe_dialogue_ids_are_rejected() {
        assert!(dialogue_id_path("../secret").is_err());
        assert!(dialogue_id_path("/absolute").is_err());
    }

    #[test]
    fn ambient_progress_lookup_is_case_insensitive() {
        let mut player = crate::player::default_player();
        player.building = "Cottage".to_string();
        player.location = "FACADE".to_string();
        assert!(ambient_dialogue_path(&player, "Ava").ends_with("cottage/facade/ava/0.txt"));
    }

    #[test]
    fn character_only_legacy_dialogue_remains_reachable() {
        let mut player = crate::player::default_player();
        player.building = "cottage".to_string();
        player.location = "den".to_string();
        let candidates = ambient_dialogue_candidates(&player, "Finn");
        let scoped = candidates
            .iter()
            .position(|path| path.ends_with("location_dialogue/cottage/den/finn/0.txt"))
            .unwrap();
        let legacy = candidates
            .iter()
            .position(|path| path.ends_with("location_dialogue/finn/0.txt"))
            .unwrap();
        assert!(scoped < legacy);
        // Nothing authored for Finn here: the generic line is used.
        assert!(ambient_dialogue_path(&player, "Finn").ends_with("dialogues/default.txt"));
    }

    #[test]
    fn living_room_override_is_also_scoped_by_building() {
        let mut player = crate::player::default_player();
        player.building = "mina_home".to_string();
        player.location = "living_room".to_string();
        player.interaction_overrides.insert(
            "mina-followup".to_string(),
            InteractionOverride {
                id: "mina-followup".to_string(),
                character: "mina".to_string(),
                dialogue_id: "default".to_string(),
                label: "Follow up".to_string(),
                building: "mina_home".to_string(),
                location: "living_room".to_string(),
                priority: 50,
                repeat: InteractionRepeat::Once,
                times: None,
                days: None,
                condition: None,
            },
        );
        assert_eq!(interaction_offers(&player, "mina").len(), 2);

        player.building = "susie_home".to_string();
        assert_eq!(interaction_offers(&player, "mina").len(), 1);
    }

    #[test]
    fn quest_only_character_does_not_bypass_ambient_presence_gate() {
        let mut player = crate::player::default_player();
        player.building = "mina_home".to_string();
        player.location = "living_room".to_string();
        player.time = 2;
        player.all_quests.quests.clear();
        player.all_quests.quests.insert(
            "mina".to_string(),
            vec![Quest {
                quest_main_character: "mina".to_string(),
                quest_id: 3,
                quest_item: vec![QuestItem {
                    quest_item_id: 0,
                    quest_item_name: "Ask Mina".to_string(),
                    building: player.building.clone(),
                    location: player.location.clone(),
                    time: player.time,
                    initiator: "mina".to_string(),
                    ..QuestItem::default()
                }],
                ..Quest::default()
            }],
        );

        let mina_offers = interaction_offers(&player, "mina");
        assert_eq!(mina_offers.len(), 2);
        assert!(matches!(mina_offers[0].launch, DialogueLaunch::Quest(_)));
        assert!(matches!(mina_offers[1].launch, DialogueLaunch::Leave));
        assert_eq!(interaction_offers(&player, "susie").len(), 1);
    }

    #[test]
    fn ambient_talk_is_hidden_until_its_persistent_flag_is_set() {
        let mut player = crate::player::default_player();
        player.building = "susie_home".to_string();
        player.location = "guest_room".to_string();
        player.time = 2;
        let (condition, _) =
            crate::script_ir::parse_condition_expr(&["var", "rose_in_xes", "==", "true"], 0)
                .unwrap();
        player.character_presences.insert(
            "ambient-rose".to_string(),
            crate::player::CharacterPresence {
                id: "ambient-rose".to_string(),
                character: "rose".to_string(),
                displayed_characters: vec![("rose".to_string(), "default".to_string())],
                building: player.building.clone(),
                location: player.location.clone(),
                times: vec![player.time],
                days: None,
                dialogue_id: None,
                priority: 0,
                condition: Some(condition),
                position: None,
            },
        );

        assert_eq!(interaction_offers(&player, "rose").len(), 1);
        player.script_variables.insert("rose_in_xes".to_string(), 1);
        let offers = interaction_offers(&player, "rose");
        assert_eq!(offers.len(), 2);
        assert!(matches!(offers[0].launch, DialogueLaunch::Ambient(_)));
    }

    #[test]
    fn legacy_presence_still_offers_ambient_talk() {
        let mut player = crate::player::default_player();
        player.building = "school".to_string();
        player.location = "computer_lab".to_string();
        player.time = 1;
        player.character_activations.insert(
            (player.building.clone(), player.location.clone()),
            crate::player::CharacterActivation {
                character: "melissa".to_string(),
                displayed_characters: vec![("melissa".to_string(), "default".to_string())],
                time: player.time,
                days: None,
                position: None,
            },
        );

        let offers = interaction_offers(&player, "melissa");
        assert_eq!(offers.len(), 2);
        assert!(matches!(offers[0].launch, DialogueLaunch::Ambient(_)));
    }
}
