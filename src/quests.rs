use serde::{Serialize, Deserialize};
use std::collections::HashMap;
use std::default::Default;



use crate::player::{Player, PlayerStats};
use crate::phone_apps::messages::{receive_message, Message};

#[derive(Clone, Serialize, Deserialize, Debug)]
pub struct AllProgress {
    pub quests: HashMap<String, Vec<Quest>>,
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
    pub stats_required: Option<PlayerStats>,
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
pub struct QuestReward {
    pub stats_reward: PlayerStats,
    pub new_quests: Option<Vec<Quest>>,
}

#[derive(Clone, Serialize, Deserialize, Debug)]
pub struct CharacterQuestChange {
    pub love: i32,
    pub lust: i32,
    pub submissiveness: i32,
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
}

const MAX_MAIN_QUESTS: i32 = 1;

pub fn get_first_quest() -> AllProgress {
    let mut quests: HashMap<String, Vec<Quest>> = HashMap::new();
    quests.insert("main".to_string(), get_main_quest_0(0));
    

    AllProgress {
        quests: quests,
    }
}

pub fn increase_progress(player: &mut Player, quest_main_character: String, quest_id: i32, quest_item_id: i32)  {
    // Find and update the specific quest
    if let Some(quests) = player.all_quests.quests.get_mut(&quest_main_character) {
        if let Some(quest) = quests.iter_mut().find(|q| q.quest_id == quest_id) {
            // Find and complete the specific quest item by its ID
            if let Some(current_item) = quest.quest_item.iter_mut()
                .find(|item| item.quest_item_id == quest_item_id) {
                current_item.completed = true;
                // Only increase quest progress if we completed the current active item
                if quest_item_id == quest.active_quest_item_id {
                    quest.quest_progress += 1;
                }
            }
        }
    }
}


pub fn check_quest_requirements(player_stats: &PlayerStats, required_stats: Option<&PlayerStats>) -> bool {
    if required_stats.is_none() {
        return true;
    }
    let mut return_value = true;
    if required_stats.as_ref().unwrap().money > player_stats.money {
        return_value = false;
    }
    // if required_stats.as_ref().unwrap().health > player_stats.health {
    //     return_value = false;
    // }
    // if required_stats.as_ref().unwrap().energy > player_stats.energy {
    //     return_value = false;
    // }
    // if required_stats.as_ref().unwrap().intelligence > player_stats.intelligence {
    //     return_value = false;
    // }
    // if required_stats.as_ref().unwrap().strength > player_stats.strength {
    //     return_value = false;
    // }
    // if required_stats.as_ref().unwrap().fame > player_stats.fame {
    //     return_value = false;
    // }
    // if required_stats.as_ref().unwrap().loyalty > player_stats.loyalty {
    //     return_value = false;
    // }
    // if required_stats.as_ref().unwrap().infamy > player_stats.infamy {
    //     return_value = false;
    // }
    return_value
}


pub fn check_item_requirements(player_items: &Vec<Item>, required_items: Option<&Vec<Item>>) -> bool {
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

pub fn check_active_quest(player: &Player, building: &String, location: &String, time: &u8) -> Option<(QuestItemInitiator)> {
    // Check main quests first
    if let Some(main_quests) = player.all_quests.quests.get("main") {
        for quest in main_quests.iter().filter(|q| !q.completed) {
            if let Some(quest_item) = quest.quest_item.iter()
                .filter(|item| !item.completed)
                .min_by_key(|item| item.quest_item_id)
            {
                if &quest_item.building == building && 
                   &quest_item.location == location && 
                   &quest_item.time == time {
                    if check_quest_requirements(&player.player_stats, quest_item.stats_required.as_ref()) &&
                       check_item_requirements(&player.inventory, quest_item.item_requirements.as_ref()) {
                        return Some(QuestItemInitiator {
                            quest_id: quest.quest_id,
                            quest_item_id: quest_item.quest_item_id,
                            quest_main_character: "main".to_string(),
                            initiator: quest_item.initiator.clone(),
                        });
                    }
                }
            }
        }
    }

    // Check other character quests if no main quest found
    for (_, quests) in player.all_quests.quests.iter() {
        for quest in quests.iter().filter(|q| !q.completed) {
            if let Some(quest_item) = quest.quest_item.iter()
                .filter(|item| !item.completed)
                .min_by_key(|item| item.quest_item_id)
            {
                if &quest_item.building == building && 
                   &quest_item.location == location && 
                   &quest_item.time == time {
                    if check_quest_requirements(&player.player_stats, quest_item.stats_required.as_ref()) &&
                       check_item_requirements(&player.inventory, quest_item.item_requirements.as_ref()) && 
                       &player.main_story_progress >= &quest.main_story_progress_required {
                        return Some(QuestItemInitiator {
                            quest_id: quest.quest_id,
                            quest_item_id: quest_item.quest_item_id,
                            quest_main_character: quest.quest_main_character.clone(),
                            initiator: quest_item.initiator.clone(),
                        });
                    }
                }
            }
        }
    }

    None
}



pub fn get_main_quest_0(quest_id: i32) -> Vec<Quest> {
    let mut quests: Vec<Quest> = Vec::new();

    
    if quest_id == 0 {
    
    let quest_item_0 = get_quest_0();

        quests.push(Quest {
            quest_name: "A new life".to_string(),
            main_story_progress_required: 0,
            quest_main_character: "main".to_string(),
            quest_id: 0,
            quest_progress: 0,
            quest_item: quest_item_0,
            completed: false,
            quest_completed_message_reward: None,
            active_quest_item_id: 0,
        });
        quests
    } else {
        Vec::new()
    }
}





pub fn get_quest_0() -> Vec<QuestItem> {
    let mut quest0: Vec<QuestItem> = Vec::new();

    quest0.push(new_quest_item(
        0,
        "A new life".to_string(), 
        None, 
        None, 
        "school".to_string(), 
        "sophia_classroom".to_string(), 
        0, 
        "auto".to_string()));

    quest0
}

pub fn add_quest_item_to_quest(quests: &AllProgress, mut new_quest_item: QuestItem, quest_name: &str, quest_id: &i32) -> AllProgress {
    let mut quests_clone = quests.clone();
    if let Some(quests) = quests_clone.quests.get_mut(quest_name) {
        if let Some(target_quest) = quests.iter_mut().find(|q| &q.quest_id == quest_id) {
            // Find the maximum quest_item_id
            let max_id = target_quest.quest_item
                .iter()
                .map(|item| item.quest_item_id)
                .max()
                .unwrap_or(-1);
            
            // Set the new quest item's ID to max + 1
            new_quest_item.quest_item_id = max_id + 1;
            println!("new quest item in add function: {:?}", new_quest_item);
            target_quest.quest_item.push(new_quest_item);
        } else {
            println!("target quest not found in add function");
        }
    } else {
        println!("quests not found in add function");
    }
    quests_clone
}

pub fn add_quest_to_quests(quests: &mut AllProgress, mut new_quest: Quest) -> () {

    // Check if there's already a Vec<Quest> for this character
    if let Some(character_quests) = quests.quests.get_mut(&new_quest.quest_main_character) {
        // Find highest quest_id
        let max_id = character_quests
            .iter()
            .map(|quest| quest.quest_id)
            .max()
            .unwrap_or(-1);
        
        // Set new quest's ID to max + 1
        new_quest.quest_id = max_id + 1;
        
        // Add the quest
        character_quests.push(new_quest);
    } else {
        // Create new Vec<Quest> for this character
        let character = new_quest.quest_main_character.clone();
        let mut quest_vec = Vec::new();
        new_quest.quest_id = 0; // First quest for this character
        quest_vec.push(new_quest);
        quests.quests.insert(character, quest_vec);
    }
}




pub fn new_quest_item(
    quest_item_id: i32,
    quest_item_name: String, 
    quest_item_requirements: Option<Vec<Item>>,
    stats_required: Option<PlayerStats>,
    building: String,
    location: String,
    time: u8,
    initiator: String
) -> QuestItem {


    QuestItem {
        quest_item_id: quest_item_id,
        quest_item_name: quest_item_name,
        stats_required: stats_required,
        item_requirements: quest_item_requirements,
        building: building,
        location: location,
        time: time,
        initiator: initiator,
        completed: false,
    }
}

pub fn require_item(item: String, amount: i32) -> Item {
    Item {
        item: item,
        amount: amount,
    }
}

pub fn require_stat(money: i64, health: i64, energy: i64, intelligence: i64, strength: i64, fame: i64, loyalty: i64, infamy: i64, elixer: i64) -> PlayerStats {
    PlayerStats {
        money: money,
        elixer: elixer,
        ..PlayerStats::default()
        // health: health,
        // energy: energy,
        // intelligence: intelligence,
        // strength: strength,
        // fame: fame,
        // loyalty: loyalty,
        // infamy: infamy,
    }
}


pub fn get_reward(money: i64, health: i64, energy: i64, intelligence: i64, strength: i64, fame: i64, loyalty: i64, infamy: i64, elixer: i64) -> QuestReward {
    QuestReward {
        stats_reward: require_stat(money, health, energy, intelligence, strength, fame, loyalty, infamy, elixer),
        new_quests: None,
    }
}

pub fn get_quests_for_map(player: &Player) -> HashMap<String, (String, f32, f32)> {
    let mut map_quests: HashMap<String, (String, f32, f32)> = HashMap::new();

    for (_, quests) in player.all_quests.quests.iter() {
        for quest in quests.iter().filter(|q| !q.completed) {
            for quest_item in quest.quest_item.iter().filter(|item| !item.completed) {
                if map_quests.contains_key(&quest_item.building) {
                    continue;
                } else {
                    map_quests.insert(quest_item.building.clone(), (quest.quest_main_character.clone(), 0.0, 0.0));
                    break; // Only add the first incomplete quest item per quest
                }
            }
        }
    }

    map_quests
}

#[cfg(test)]
mod tests {
    use super::*;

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
}
