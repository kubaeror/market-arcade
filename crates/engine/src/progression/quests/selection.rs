//! Pure, deterministic quest pool selection and prerequisite evaluation.
//!
//! Weekly missions, daily contracts, path jobs and Armory challenges are
//! selected from weighted template pools using streams derived from the world
//! seed and the current cycle index. Selection never mutates the world, so
//! GET endpoints stay pure; persisted state only records quest lifecycle.

use std::collections::BTreeMap;

use domain::content::QuestDef;
use domain::enums::ContactId;
use domain::rng::StreamRng;

use super::super::paths::campaign_progress;
use super::super::state::QuestStatus;
use super::super::time::{
    RESET_GROUP_ARMORY, RESET_GROUP_WEEKLY, day_index, period_key, rotation_index, week_index,
};
use crate::world::World;

/// Weekly mission selection count (one Trading, one Market Work, one Wildcard).
pub const WEEKLY_MISSION_COUNT: usize = 3;
/// Daily contract offer count per game day.
pub const DAILY_CONTRACT_COUNT: usize = 2;
/// Path job board offers per active path per week.
pub const JOB_BOARD_COUNT: usize = 3;
/// Armory challenges available per rotation.
pub const ARMORY_CHALLENGE_COUNT: usize = 6;

/// One quest currently visible/selected for a profile.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SelectedQuest {
    /// Quest id.
    pub quest_id: String,
    /// Auto-active quests start automatically; board quests must be accepted.
    pub auto_active: bool,
    /// Expected reset period key for the current cycle.
    pub period_key: Option<String>,
}

/// Pure selection result for a profile at the current world time.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct QuestSelection {
    /// Selected quests keyed by quest id.
    pub entries: BTreeMap<String, SelectedQuest>,
}

fn fnv1a(bytes: &[u8]) -> u64 {
    let mut hash: u64 = 0xCBF2_9CE4_8422_2325u64;
    for byte in bytes {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01B3);
    }
    hash
}

fn weighted_pick<'a>(rng: &mut StreamRng, pool: &[&'a QuestDef]) -> Option<&'a QuestDef> {
    let total: u64 = pool
        .iter()
        .map(|quest| quest.weight_bps.max(1))
        .fold(0u64, u64::saturating_add);
    if total == 0 {
        return None;
    }
    let roll = rng.below(total);
    let mut cursor = 0u64;
    for quest in pool {
        cursor = cursor.saturating_add(quest.weight_bps.max(1));
        if roll < cursor {
            return Some(quest);
        }
    }
    pool.last().copied()
}

fn pick_n<'a>(
    seed: u64,
    label: &str,
    salt: u64,
    pool: Vec<&'a QuestDef>,
    count: usize,
) -> Vec<&'a QuestDef> {
    let mut rng = StreamRng::derive(seed, label, salt);
    let mut remaining = pool;
    let mut picked = Vec::with_capacity(count);
    while picked.len() < count && !remaining.is_empty() {
        let Some(choice) = weighted_pick(&mut rng, &remaining) else {
            break;
        };
        remaining.retain(|quest| quest.id != choice.id);
        picked.push(choice);
    }
    picked
}

/// Whether all quest prerequisites (completed quests, flags, trust) are met.
#[must_use]
pub fn prerequisites_met(world: &World, profile_id: &str, quest: &QuestDef) -> bool {
    let Some(profile) = world.profile(profile_id) else {
        return false;
    };
    let Some(progression) = world.player_progression(profile_id) else {
        return quest.prerequisites.quests.is_empty()
            && quest.prerequisites.flags.is_empty()
            && quest.prerequisites.trust.is_empty();
    };
    for required in &quest.prerequisites.quests {
        let done = progression.quests.get(required).is_some_and(|record| {
            matches!(record.status, QuestStatus::Completed | QuestStatus::Claimed)
        });
        if !done {
            return false;
        }
    }
    for flag in &quest.prerequisites.flags {
        if !profile.flags.contains(flag) {
            return false;
        }
    }
    for trust in &quest.prerequisites.trust {
        let Ok(contact) = ContactId::parse(&trust.contact) else {
            return false;
        };
        let state = profile.contacts.get(&contact).copied();
        if state.is_none_or(|state| !state.unlocked || state.level < trust.min_level) {
            return false;
        }
    }
    if quest.requires_active_path {
        let active = progression.active_path.as_deref();
        if active.is_none() || active != quest.path.as_deref() {
            return false;
        }
    }
    true
}

/// Returns whether a quest with choices has any choice left to make.
#[must_use]
pub fn needs_choice(quest: &QuestDef) -> bool {
    !quest.choices.is_empty()
}

/// Computes the visible/selected quest pool for a profile (pure).
#[must_use]
#[allow(clippy::too_many_lines)]
pub fn select_quests(world: &World, profile_id: &str) -> QuestSelection {
    let mut selection = QuestSelection::default();
    let Some(profile) = world.profile(profile_id) else {
        return selection;
    };
    let progression = world
        .player_progression(profile_id)
        .cloned()
        .unwrap_or_default();
    let content = &world.progression.content;
    let rotation_weeks = world.rules.armory.rotation_weeks;
    let now = world.world_time_ms;
    let mut add = |quest: &QuestDef, auto_active: bool| {
        let key = period_key(quest.reset_group.as_deref(), now, rotation_weeks);
        selection.entries.insert(
            quest.id.clone(),
            SelectedQuest {
                quest_id: quest.id.clone(),
                auto_active,
                period_key: key,
            },
        );
    };

    let progress = campaign_progress(world, profile_id);
    let current_chapter = progress.current_chapter;
    let active_path = progression.active_path.as_deref();

    // Campaign quests of the current chapter for the active path.
    for quest in content.quests.values() {
        if quest.category != "campaign" || quest.chapter != Some(current_chapter) {
            continue;
        }
        if current_chapter >= 13 {
            if active_path.is_none() || quest.path.as_deref() != active_path {
                continue;
            }
        } else if quest.path.is_some() {
            continue;
        }
        if prerequisites_met(world, profile_id, quest) {
            add(quest, true);
        }
    }

    // Contact questlines auto-activate once the contact is unlocked.
    for quest in content.quests.values() {
        if quest.category != "contact" {
            continue;
        }
        let Some(contact_id) = quest.contact_questline.as_deref() else {
            continue;
        };
        let Ok(contact) = ContactId::parse(contact_id) else {
            continue;
        };
        let unlocked = profile
            .contacts
            .get(&contact)
            .is_some_and(|state| state.unlocked);
        if unlocked && prerequisites_met(world, profile_id, quest) {
            add(quest, true);
        }
    }

    // Weekly missions: one per family, deterministic for the current week.
    let week = week_index(now);
    let weekly_pool: Vec<&QuestDef> = content
        .quests
        .values()
        .filter(|quest| {
            quest.category == "weekly" && quest.reset_group.as_deref() == Some(RESET_GROUP_WEEKLY)
        })
        .collect();
    let families = ["Trading", "Market Work", "Wildcard"];
    for (family_index, family) in families.iter().enumerate() {
        let pool: Vec<&QuestDef> = weekly_pool
            .iter()
            .copied()
            .filter(|quest| quest.weekly_family() == Some(*family))
            .collect();
        if pool.is_empty() {
            continue;
        }
        let salt = week
            .wrapping_mul(16)
            .wrapping_add(u64::try_from(family_index).unwrap_or(0));
        for quest in pick_n(world.seed, "progression_weekly", salt, pool, 1) {
            if prerequisites_met(world, profile_id, quest) {
                add(quest, true);
            }
        }
    }

    // Daily contracts: deterministic offers for the current game day.
    let day = day_index(now);
    let daily_pool: Vec<&QuestDef> = content
        .quests
        .values()
        .filter(|quest| quest.category == "daily")
        .collect();
    for quest in pick_n(
        world.seed,
        "progression_daily",
        day,
        daily_pool,
        DAILY_CONTRACT_COUNT,
    ) {
        if prerequisites_met(world, profile_id, quest) {
            add(quest, false);
        }
    }

    // Path jobs: three rotating offers for the active declared path.
    if let Some(path) = active_path {
        let job_pool: Vec<&QuestDef> = content
            .quests
            .values()
            .filter(|quest| {
                quest.category == "job"
                    && quest.path.as_deref() == Some(path)
                    && quest.reset_group.as_deref() == Some(RESET_GROUP_WEEKLY)
            })
            .collect();
        let salt = week
            .wrapping_mul(32)
            .wrapping_add(fnv1a(path.as_bytes()) % 32);
        for quest in pick_n(
            world.seed,
            "progression_jobs",
            salt,
            job_pool,
            JOB_BOARD_COUNT,
        ) {
            if prerequisites_met(world, profile_id, quest) {
                add(quest, false);
            }
        }
    }

    // Armory challenges: deterministic set per 4-week rotation.
    let rotation = rotation_index(now, rotation_weeks);
    let armory_pool: Vec<&QuestDef> = content
        .quests
        .values()
        .filter(|quest| {
            quest.category == "armory" && quest.reset_group.as_deref() == Some(RESET_GROUP_ARMORY)
        })
        .collect();
    for quest in pick_n(
        world.seed,
        "progression_armory",
        u64::from(rotation),
        armory_pool,
        ARMORY_CHALLENGE_COUNT,
    ) {
        if prerequisites_met(world, profile_id, quest) {
            add(quest, false);
        }
    }

    // Legacy contracts unlock after any path finale is completed.
    if progress.legacy_unlocked {
        for quest in content.quests.values() {
            if quest.category == "legacy" && prerequisites_met(world, profile_id, quest) {
                add(quest, false);
            }
        }
    }

    selection
}

/// Expected period key for a definition at the current time.
#[must_use]
pub fn expected_period_key(world: &World, quest: &QuestDef) -> Option<String> {
    period_key(
        quest.reset_group.as_deref(),
        world.world_time_ms,
        world.rules.armory.rotation_weeks,
    )
}

/// Whether a persisted record still belongs to the current reset cycle.
#[must_use]
pub fn record_in_current_period(
    world: &World,
    quest: &QuestDef,
    record: &super::super::state::QuestRecord,
) -> bool {
    match expected_period_key(world, quest) {
        Some(expected) => record.period_key.as_deref() == Some(expected.as_str()),
        None => true,
    }
}
