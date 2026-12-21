//! Recurring quest pools: weekly missions (21), daily contracts (30),
//! path job boards (8 per path), Armory challenges (14) and Legacy
//! contracts (10).

use super::{
    Quest, cash, credits_reward, filter_article, filter_category, filter_container_kind,
    filter_event, filter_promo, filter_source, filter_sticker_count, filter_venue, loot_sku, obj,
    obj_filter, obj_filter_value, obj_value, q, title_reward, trust_reward, xp,
};
use crate::content::quests::filter_rarity;

/// Weekly mission pool row: id, family, title, description, objectives, rewards, weight.
type WeeklyRow = (
    &'static str,
    &'static str,
    &'static str,
    &'static str,
    Vec<super::Objective>,
    Vec<super::Reward>,
    u64,
);
/// Daily contract pool row: id, giver, title, description, objectives, rewards.
type DailyRow = (
    &'static str,
    &'static str,
    &'static str,
    &'static str,
    Vec<super::Objective>,
    Vec<super::Reward>,
);
/// Path job pool row: id, path, giver, title, description, objectives, rewards.
type JobRow = (
    &'static str,
    &'static str,
    &'static str,
    &'static str,
    &'static str,
    Vec<super::Objective>,
    Vec<super::Reward>,
);
/// Armory challenge / Legacy contract pool row: id, title, description, objectives, rewards.
type ChallengeRow = (
    &'static str,
    &'static str,
    &'static str,
    Vec<super::Objective>,
    Vec<super::Reward>,
);

#[path = "quests_pools/armory.rs"]
mod armory;
#[path = "quests_pools/daily.rs"]
mod daily;
#[path = "quests_pools/jobs.rs"]
mod jobs;
#[path = "quests_pools/legacy.rs"]
mod legacy;
#[path = "quests_pools/weekly.rs"]
mod weekly;

pub(super) fn weekly_missions() -> Vec<Quest> {
    weekly::weekly_missions()
}
pub(super) fn daily_contracts() -> Vec<Quest> {
    daily::daily_contracts()
}
pub(super) fn jobs() -> Vec<Quest> {
    jobs::jobs()
}
pub(super) fn armory_challenges() -> Vec<Quest> {
    armory::armory_challenges()
}
pub(super) fn legacy_contracts() -> Vec<Quest> {
    legacy::legacy_contracts()
}
