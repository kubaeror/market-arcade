//! Read models and preference updates for VAULT730 games.

use std::collections::BTreeMap;

use domain::games::{GAME_HISTORY_LIMIT, GameCaseFamily, PoolType};
use serde::{Deserialize, Serialize};

use crate::error::WorldError;
use crate::games::state::{
    GamesPreferences, ProfileGameStats, SeasonProgress, validate_preferences_shape,
};
use crate::games::value::is_games_eligible_sku;
use crate::progression::time::day_index;
use crate::world::World;

/// Default page size for [`World::game_history`].
const GAME_HISTORY_DEFAULT_LIMIT: usize = 20;
/// Maximum page size for history and feed reads.
const GAME_PAGE_MAX_LIMIT: usize = 50;

/// Bounded new-first per-profile game history page.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GameHistoryPage {
    /// Stored history records in requested slice order (newest first).
    pub items: Vec<crate::games::state::GameRecord>,
    /// Cursor for the next page (`o:<offset>`) when more records remain.
    pub next_cursor: Option<String>,
    /// Total stored history records for the profile (bounded at 50).
    pub total: usize,
}

/// Read-model copy of lifetime fixed-size per-profile game stats.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct ProfileGameStatsView {
    /// Total cases opened counting bulk qty.
    pub cases_opened: u64,
    /// Total case-open requests.
    pub case_open_requests: u64,
    /// Lifetime case spend in cents.
    pub case_spend_cents: i64,
    /// Lifetime estimated intrinsic prize value from cases.
    pub case_prize_value_cents: i64,
    /// Upgrader attempts (single/plan).
    pub upgrade_attempts: u64,
    /// Upgrader terminal wins.
    pub upgrade_wins: u64,
    /// Multi-step plan terminal wins.
    pub upgrade_plan_wins: u64,
    /// Upgrader stake intrinsic value in cents.
    pub upgrade_staked_value_cents: i64,
    /// Upgrader target expected intrinsic value in cents.
    pub upgrade_target_expected_value_cents: i64,
    /// Upgrader delivered intrinsic value in cents.
    pub upgrade_delivered_value_cents: i64,
    /// Battles played in Highest mode.
    pub battles_played_highest: u64,
    /// Battles played in Underdog mode.
    pub battles_played_underdog: u64,
    /// Battle wins in Highest mode.
    pub battles_won_highest: u64,
    /// Battle wins in Underdog mode.
    pub battles_won_underdog: u64,
    /// Battle entry spend in cents.
    pub battle_entry_spend_cents: i64,
    /// Battle prize intrinsic value in cents.
    pub battle_prize_value_cents: i64,
    /// Largest single outcome value in cents.
    pub largest_single_pull_value_cents: i64,
    /// World time (ms) of the largest single pull.
    pub largest_single_pull_at_ms: i64,
    /// Largest Upgrader delivered value in cents.
    pub largest_upgrade_value_cents: i64,
    /// World time (ms) of the largest Upgrader win value.
    pub largest_upgrade_value_at_ms: i64,
    /// Best Upgrader delivered/stake multiplier in bps.
    pub best_upgrade_multiplier_bps: i64,
    /// World time (ms) of the best Upgrader multiplier.
    pub best_upgrade_multiplier_at_ms: i64,
    /// World time (ms) of the latest battle win.
    pub last_battle_win_at_ms: i64,
    /// World time (ms) of the latest underdog battle win.
    pub last_underdog_win_at_ms: i64,
    /// Total knife-only cases opened.
    pub knife_only_cases_opened: u64,
    /// Counts keyed by case family enum name.
    pub family_counts: BTreeMap<String, u64>,
    /// Counts keyed by pool type enum name.
    pub pool_type_counts: BTreeMap<String, u64>,
}

impl From<&ProfileGameStats> for ProfileGameStatsView {
    fn from(stats: &ProfileGameStats) -> Self {
        let family_counts = GameCaseFamily::ALL
            .into_iter()
            .enumerate()
            .map(|(index, family)| {
                (
                    family.as_str().to_string(),
                    stats.family_counts.get(index).copied().unwrap_or(0),
                )
            })
            .collect();
        let pool_type_counts = PoolType::ALL
            .into_iter()
            .enumerate()
            .map(|(index, pool_type)| {
                (
                    pool_type.as_str().to_string(),
                    stats.pool_type_counts.get(index).copied().unwrap_or(0),
                )
            })
            .collect();
        Self {
            cases_opened: stats.cases_opened,
            case_open_requests: stats.case_open_requests,
            case_spend_cents: stats.case_spend_cents,
            case_prize_value_cents: stats.case_prize_value_cents,
            upgrade_attempts: stats.upgrade_attempts,
            upgrade_wins: stats.upgrade_wins,
            upgrade_plan_wins: stats.upgrade_plan_wins,
            upgrade_staked_value_cents: stats.upgrade_staked_value_cents,
            upgrade_target_expected_value_cents: stats.upgrade_target_expected_value_cents,
            upgrade_delivered_value_cents: stats.upgrade_delivered_value_cents,
            battles_played_highest: stats.battles_played_highest,
            battles_played_underdog: stats.battles_played_underdog,
            battles_won_highest: stats.battles_won_highest,
            battles_won_underdog: stats.battles_won_underdog,
            battle_entry_spend_cents: stats.battle_entry_spend_cents,
            battle_prize_value_cents: stats.battle_prize_value_cents,
            largest_single_pull_value_cents: stats.largest_single_pull_value_cents,
            largest_single_pull_at_ms: stats.largest_single_pull_at_ms,
            largest_upgrade_value_cents: stats.largest_upgrade_value_cents,
            largest_upgrade_value_at_ms: stats.largest_upgrade_value_at_ms,
            best_upgrade_multiplier_bps: stats.best_upgrade_multiplier_bps,
            best_upgrade_multiplier_at_ms: stats.best_upgrade_multiplier_at_ms,
            last_battle_win_at_ms: stats.last_battle_win_at_ms,
            last_underdog_win_at_ms: stats.last_underdog_win_at_ms,
            knife_only_cases_opened: stats.knife_only_cases_opened,
            family_counts,
            pool_type_counts,
        }
    }
}

/// Read-model copy of current-season progression counters and claims.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct SeasonProgressView {
    /// Season number (`day_index / 30`).
    pub season_number: u64,
    /// Season cycle index (`season_number % 4`).
    pub season_index: u32,
    /// Season XP.
    pub xp: u64,
    /// Cases opened in this season (counting bulk qty).
    pub cases_opened: u64,
    /// Knife-only cases opened in this season.
    pub knife_only_cases_opened: u64,
    /// Upgrader terminal wins in this season.
    pub upgrade_wins: u64,
    /// Battle wins in this season.
    pub battle_wins: u64,
    /// Underdog battle wins in this season.
    pub underdog_wins: u64,
    /// Largest single outcome value in this season.
    pub largest_pull_value_cents: i64,
    /// World time (ms) of the season's largest pull.
    pub largest_pull_at_ms: i64,
    /// Largest Upgrader delivered value in this season.
    pub largest_upgrade_value_cents: i64,
    /// Best Upgrader multiplier in this season (bps).
    pub largest_upgrade_multiplier_bps: i64,
    /// World time (ms) of the best season Upgrader win.
    pub largest_upgrade_at_ms: i64,
    /// Number of claimed pass tiers.
    pub claimed_tier_count: u32,
    /// Number of claimed season missions.
    pub claimed_mission_count: u32,
    /// World time (ms) of the last XP change.
    pub xp_at_ms: i64,
    /// World time (ms) of the last battle win.
    pub last_battle_win_at_ms: i64,
    /// World time (ms) of the last underdog battle win.
    pub last_underdog_win_at_ms: i64,
    /// World time (ms) of the last Upgrader win.
    pub last_upgrade_win_at_ms: i64,
}

impl From<&SeasonProgress> for SeasonProgressView {
    fn from(season: &SeasonProgress) -> Self {
        Self {
            season_number: season.season_number,
            season_index: season.season_index,
            xp: season.xp,
            cases_opened: season.cases_opened,
            knife_only_cases_opened: season.knife_only_cases_opened,
            upgrade_wins: season.upgrade_wins,
            battle_wins: season.battle_wins,
            underdog_wins: season.underdog_wins,
            largest_pull_value_cents: season.largest_pull_value_cents,
            largest_pull_at_ms: season.largest_pull_at_ms,
            largest_upgrade_value_cents: season.largest_upgrade_value_cents,
            largest_upgrade_multiplier_bps: season.largest_upgrade_multiplier_bps,
            largest_upgrade_at_ms: season.largest_upgrade_at_ms,
            claimed_tier_count: u32::from(season.claimed_tiers_mask.count_ones()),
            claimed_mission_count: u32::from(season.claimed_missions_mask.count_ones()),
            xp_at_ms: season.xp_at_ms,
            last_battle_win_at_ms: season.last_battle_win_at_ms,
            last_underdog_win_at_ms: season.last_underdog_win_at_ms,
            last_upgrade_win_at_ms: season.last_upgrade_win_at_ms,
        }
    }
}

/// Lifetime + derived current-season games stats view.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GameStatsView {
    /// Lifetime stats.
    pub lifetime: ProfileGameStatsView,
    /// Derived current-season stats.
    pub season: SeasonProgressView,
    /// Maximum stored history records per profile.
    pub history_limit: usize,
}

/// Bounded new-first public live-drop feed page.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GameFeedPage {
    /// Feed entries newest first.
    pub items: Vec<crate::games::state::GameFeedEntry>,
    /// Total stored feed entries (bounded at 50).
    pub total: usize,
}

fn ensure_active_profile(world: &World, profile_id: &str) -> Result<(), WorldError> {
    let profile = world
        .profile(profile_id)
        .ok_or(WorldError::ProfileNotFound)?;
    if profile.retired {
        return Err(WorldError::ProfileRetired);
    }
    Ok(())
}

fn parse_history_offset(cursor: &str) -> Result<usize, WorldError> {
    let Some(digits) = cursor.strip_prefix("o:") else {
        return Err(WorldError::InvalidGameRequest(format!(
            "history cursor must match o:<nonnegative integer>, got `{cursor}`"
        )));
    };
    if digits.is_empty() || !digits.bytes().all(|byte| byte.is_ascii_digit()) {
        return Err(WorldError::InvalidGameRequest(format!(
            "history cursor must match o:<nonnegative integer>, got `{cursor}`"
        )));
    }
    digits.parse::<usize>().map_err(|_| {
        WorldError::InvalidGameRequest(format!("history cursor offset overflow: `{cursor}`"))
    })
}

impl World {
    /// Reads one bounded page of the profile's newest-first game history.
    ///
    /// # Errors
    ///
    /// Returns [`WorldError::ProfileNotFound`]/[`WorldError::ProfileRetired`]
    /// for missing/retired profiles and [`WorldError::InvalidGameRequest`] for
    /// invalid limit or cursor values.
    pub fn game_history(
        &self,
        profile_id: &str,
        cursor: Option<&str>,
        limit: Option<usize>,
    ) -> Result<GameHistoryPage, WorldError> {
        ensure_active_profile(self, profile_id)?;
        let limit = limit.unwrap_or(GAME_HISTORY_DEFAULT_LIMIT);
        if limit == 0 || limit > GAME_PAGE_MAX_LIMIT {
            return Err(WorldError::InvalidGameRequest(format!(
                "history limit must be in 1..={GAME_PAGE_MAX_LIMIT}, got {limit}"
            )));
        }
        let offset = match cursor {
            Some(cursor) => parse_history_offset(cursor)?,
            None => 0,
        };
        let history = self
            .games
            .profile(profile_id)
            .map_or(&[][..], |profile| profile.history.as_slice());
        let total = history.len();
        if offset >= total {
            return Ok(GameHistoryPage {
                items: Vec::new(),
                next_cursor: None,
                total,
            });
        }
        let end = offset.saturating_add(limit).min(total);
        let items = history[offset..end].to_vec();
        let next_cursor = (end < total).then(|| format!("o:{end}"));
        Ok(GameHistoryPage {
            items,
            next_cursor,
            total,
        })
    }

    /// Reads lifetime stats and the derived current-season view without
    /// mutating persisted state.
    ///
    /// # Errors
    ///
    /// Returns [`WorldError::ProfileNotFound`] or [`WorldError::ProfileRetired`].
    pub fn game_stats(&self, profile_id: &str) -> Result<GameStatsView, WorldError> {
        ensure_active_profile(self, profile_id)?;
        let stored = self.games.profile(profile_id);
        let stats = stored.map_or_else(ProfileGameStats::default, |p| p.stats.clone());
        let current_season = day_index(self.world_time_ms) / domain::games::GAME_SEASON_DAYS;
        let season_view = if let Some(season) = stored.map(|p| &p.season)
            && season.season_number == current_season
        {
            SeasonProgressView::from(season)
        } else {
            SeasonProgressView {
                season_number: current_season,
                season_index: u32::try_from(current_season % 4).unwrap_or(0),
                ..SeasonProgressView::default()
            }
        };
        Ok(GameStatsView {
            lifetime: ProfileGameStatsView::from(&stats),
            season: season_view,
            history_limit: GAME_HISTORY_LIMIT,
        })
    }

    /// Reads the bounded global live-drop feed, newest first.
    ///
    /// # Errors
    ///
    /// Returns [`WorldError::InvalidGameRequest`] when `limit` is outside
    /// `1..=50`.
    pub fn game_feed(&self, limit: Option<usize>) -> Result<GameFeedPage, WorldError> {
        let limit = limit.unwrap_or(GAME_PAGE_MAX_LIMIT);
        if limit == 0 || limit > GAME_PAGE_MAX_LIMIT {
            return Err(WorldError::InvalidGameRequest(format!(
                "feed limit must be in 1..={GAME_PAGE_MAX_LIMIT}, got {limit}"
            )));
        }
        let total = self.games.feed.len();
        let items = self
            .games
            .feed
            .iter()
            .take(limit)
            .cloned()
            .collect();
        Ok(GameFeedPage { items, total })
    }

    /// Reads stored per-profile game preferences (defaults when never saved).
    ///
    /// # Errors
    ///
    /// Returns [`WorldError::ProfileNotFound`] or [`WorldError::ProfileRetired`].
    pub fn game_preferences(&self, profile_id: &str) -> Result<GamesPreferences, WorldError> {
        ensure_active_profile(self, profile_id)?;
        Ok(self
            .games
            .profile(profile_id)
            .map_or_else(GamesPreferences::default, |profile| {
                profile.preferences.clone()
            }))
    }

    /// Applies a bounded preferences patch, bumping revision but not serial.
    ///
    /// # Errors
    ///
    /// Returns [`WorldError::ProfileNotFound`]/[`WorldError::ProfileRetired`],
    /// [`WorldError::GamesUnavailable`] without an attached artifact, or
    /// [`WorldError::InvalidGamePreferences`] for invalid bounds/references.
    pub fn update_game_preferences(
        &mut self,
        profile_id: &str,
        patch: &crate::games::state::GamePreferencesPatch,
    ) -> Result<GamesPreferences, WorldError> {
        ensure_active_profile(self, profile_id)?;
        if !self.games_catalog.is_available() {
            return Err(WorldError::GamesUnavailable);
        }
        let mut updated = self
            .games
            .profile(profile_id)
            .map_or_else(GamesPreferences::default, |profile| {
                profile.preferences.clone()
            });
        if let Some(cases) = &patch.favorite_case_ids {
            updated.favorite_case_ids.clone_from(cases);
        }
        if let Some(targets) = &patch.favorite_target_skus {
            updated.favorite_target_skus.clone_from(targets);
        }
        if let Some(instant_resolve) = patch.instant_resolve {
            updated.instant_resolve = instant_resolve;
        }
        if let Some(mode) = patch.default_battle_mode {
            updated.default_battle_mode = mode;
        }
        if let Some(threshold) = patch.auto_sell_threshold_cents {
            updated.auto_sell_threshold_cents = threshold;
        }
        validate_preferences_shape(&updated)?;
        if let Some(cases) = &patch.favorite_case_ids {
            for case_id in cases {
                if self.games_catalog.case(case_id).is_none() {
                    return Err(WorldError::InvalidGamePreferences(format!(
                        "unknown favorite game case `{case_id}`"
                    )));
                }
            }
        }
        if let Some(targets) = &patch.favorite_target_skus {
            for sku in targets {
                if !is_games_eligible_sku(self, sku) {
                    return Err(WorldError::InvalidGamePreferences(format!(
                        "invalid favorite target SKU `{sku}`"
                    )));
                }
            }
        }
        let revision = self.revision.saturating_add(1);
        self.games
            .profile_mut_or_insert(profile_id)
            .preferences
            .clone_from(&updated);
        self.revision = revision;
        Ok(updated)
    }
}
