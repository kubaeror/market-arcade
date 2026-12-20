//! Titles and achievements evaluated from progression milestones, with
//! notification/journal and Gazette hooks.
//!
//! The 26 title ids live in `events.json`. Engine milestones implemented here
//! cover the gameplay achievements; awards, league titles, certificates and
//! rival titles are granted by Tasks 9/10 through [`World::award_title`].

use super::contacts;
use super::quests::rewards::grant_title;
use super::state::QuestStatus;
use crate::world::World;

/// Milestone achievements evaluated automatically from profile state.
const MILESTONE_TITLES: [&str; 12] = [
    "title_first_flip",
    "title_ten_into_one",
    "title_knife_night",
    "title_cornered",
    "title_sticker_artisan",
    "title_quiet_hand",
    "title_ghost_protocol",
    "title_liquidator",
    "title_armory_regular",
    "title_vault_files_solved",
    "title_vault_legend",
    "title_corner_king",
];

fn quest_completed_or_claimed(world: &World, profile_id: &str, quest_id: &str) -> bool {
    world
        .player_progression(profile_id)
        .and_then(|state| state.quests.get(quest_id))
        .is_some_and(|record| {
            matches!(record.status, QuestStatus::Completed | QuestStatus::Claimed)
        })
}

/// Checks one milestone title condition.
fn milestone_met(world: &World, profile_id: &str, title_id: &str) -> bool {
    let Some(state) = world.player_progression(profile_id) else {
        return false;
    };
    let stats_ref = &state.stats;
    match title_id {
        "title_first_flip" => stats_ref.realized_profit_cents >= 100,
        "title_ten_into_one" => stats_ref.trade_up_count >= 1,
        "title_knife_night" => stats_ref.covert_trade_up_count >= 1,
        "title_cornered" => {
            stats_ref.max_float_share_bps >= 5_000
                || contacts::profile_max_float_share_bps(world, profile_id) >= 5_000
        }
        "title_sticker_artisan" => stats_ref.sticker_craft_4x,
        "title_quiet_hand" => {
            stats_ref.quiet_trade_count >= 10 && stats_ref.quiet_leaked_count == 0
        }
        "title_ghost_protocol" => {
            stats_ref.quiet_volume_cents >= 100_000 && stats_ref.quiet_leaked_count == 0
        }
        "title_liquidator" => stats_ref.liquidation_lot_buy_count >= 1,
        "title_armory_regular" => state
            .armory
            .rotation_stats
            .values()
            .any(|rotation| rotation.credits_earned >= 40 && rotation.redemptions >= 1),
        "title_vault_files_solved" => {
            let chapter12: Vec<&domain::content::QuestDef> = world
                .progression
                .content
                .quests
                .values()
                .filter(|quest| quest.category == "campaign" && quest.chapter == Some(12))
                .collect();
            !chapter12.is_empty()
                && chapter12
                    .iter()
                    .all(|quest| quest_completed_or_claimed(world, profile_id, &quest.id))
        }
        "title_vault_legend" => world
            .profile(profile_id)
            .is_some_and(|profile| profile.net_worth_cents() >= 1_000_000),
        "title_corner_king" => quest_completed_or_claimed(world, profile_id, "legacy_9"),
        _ => false,
    }
}

/// Evaluates milestone titles/achievements for `profile_id`, granting new
/// ones with notification/journal/Gazette hooks. Idempotent.
pub fn evaluate_achievements(world: &mut World, profile_id: &str, now_ms: i64) {
    if world.profile(profile_id).is_none() {
        return;
    }
    let share = contacts::profile_max_float_share_bps(world, profile_id);
    if let Some(state) = world.player_progression_mut(profile_id) {
        state.stats.max_float_share_bps = state.stats.max_float_share_bps.max(share);
    }
    for title_id in MILESTONE_TITLES {
        if milestone_met(world, profile_id, title_id) {
            let already = world
                .profile(profile_id)
                .is_some_and(|profile| profile.titles.iter().any(|title| title == title_id));
            if !already {
                grant_title(world, profile_id, title_id, now_ms);
            }
        }
    }
}

impl World {
    /// Public award hook for Task 9/10 systems (league champion, Vault Awards,
    /// rival challenges, certificates, cycle calls). Idempotent.
    pub fn award_title(&mut self, profile_id: &str, title_id: &str, now_ms: i64) -> bool {
        if self.profile(profile_id).is_none() {
            return false;
        }
        grant_title(self, profile_id, title_id, now_ms)
    }
}
