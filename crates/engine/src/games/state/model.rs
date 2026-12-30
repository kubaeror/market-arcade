use std::collections::BTreeMap;

use domain::games::{
    BattleMode, GAME_FEED_LIMIT, GAME_HISTORY_LIMIT, GAME_HISTORY_RECORD_MAX_BYTES, GameCaseFamily,
    GameCaseRarity, PoolType,
};
use serde::{Deserialize, Serialize};

use crate::games::prizes::OutcomeKind;
use crate::sim::bots::BotsState;

use super::codec::CompactOutcome;

/// Maximum number of persisted bot battle-stat entries (bounded map).
pub(super) const GAME_BOT_STATS_MAX: usize = 512;
/// Maximum number of persisted isolated NPC game-actor states. Sized above the
/// 1k/2k simulation population target; stale actors are pruned on every game
/// write and retirement sweep, and a full map deterministically evicts the
/// least-recently-active actor instead of aborting game execution.
pub const GAME_NPC_ACTORS_MAX: usize = 4096;
/// Maximum compact history records retained per isolated NPC game actor.
pub const GAME_NPC_HISTORY_LIMIT: usize = 10;
/// Maximum length in characters of a favorite case id or target SKU.
pub(super) const GAME_PREFERENCE_STRING_MAX_CHARS: usize = 64;

const fn games_serial_one() -> u64 {
    1
}

/// Bounded persisted VAULT730 games state.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GamesState {
    /// Next global game mutation serial (starts at 1).
    #[serde(default = "games_serial_one")]
    pub next_serial: u64,
    /// Per-profile bounded history, stats, preferences and progression.
    #[serde(default)]
    pub profiles: BTreeMap<String, ProfileGamesState>,
    /// Bounded global live-drop feed, newest first (max 50).
    #[serde(default)]
    pub feed: Vec<GameFeedEntry>,
    /// Bounded battle stats for bots that participated in player battles.
    #[serde(default)]
    pub bot_stats: BTreeMap<String, BotGameStats>,
    /// Isolated bounded records/stats for autonomous agent game actors
    /// (omitted when empty for legacy snapshot compatibility).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub npc_actors: BTreeMap<String, NpcGameActorState>,
}

impl Default for GamesState {
    fn default() -> Self {
        Self {
            next_serial: 1,
            profiles: BTreeMap::new(),
            feed: Vec::new(),
            bot_stats: BTreeMap::new(),
            npc_actors: BTreeMap::new(),
        }
    }
}

impl GamesState {
    /// Whether the state carries no persisted games data (snapshots omit it).
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.next_serial <= 1
            && self.profiles.is_empty()
            && self.feed.is_empty()
            && self.bot_stats.is_empty()
            && self.npc_actors.is_empty()
    }

    /// Looks up a profile's games state.
    #[must_use]
    pub fn profile(&self, profile_id: &str) -> Option<&ProfileGamesState> {
        self.profiles.get(profile_id)
    }

    /// Looks up or creates a profile's games state.
    pub fn profile_mut_or_insert(&mut self, profile_id: &str) -> &mut ProfileGamesState {
        self.profiles.entry(profile_id.to_string()).or_default()
    }

    /// Pushes a history record newest-first, trimming to the 50-record cap.
    ///
    /// Returns `false` without inserting when the compact record exceeds the
    /// 12 KiB serialized record budget.
    pub fn push_history(&mut self, profile_id: &str, record: GameRecord) -> bool {
        if record.serialized_len() > GAME_HISTORY_RECORD_MAX_BYTES {
            return false;
        }
        let profile = self.profile_mut_or_insert(profile_id);
        profile.history.insert(0, record);
        profile.history.truncate(GAME_HISTORY_LIMIT);
        true
    }

    /// Looks up an isolated autonomous NPC actor's games state.
    #[must_use]
    pub fn npc_state(&self, actor_id: &str) -> Option<&NpcGameActorState> {
        self.npc_actors.get(actor_id)
    }

    /// Looks up or creates an isolated autonomous NPC actor's games state.
    ///
    /// The actor map is hard-bounded to [`GAME_NPC_ACTORS_MAX`]. When a new
    /// actor would exceed the bound, the deterministic least-recently-active
    /// entry (lowest latest history serial, then actor id) is evicted so real
    /// game execution never fails because of bounded NPC bookkeeping.
    pub fn npc_state_mut_or_insert(&mut self, actor_id: &str) -> &mut NpcGameActorState {
        if !self.npc_actors.contains_key(actor_id) && self.npc_actors.len() >= GAME_NPC_ACTORS_MAX {
            let victim = self
                .npc_actors
                .iter()
                .min_by(|(left_id, left), (right_id, right)| {
                    left.latest_history_serial()
                        .cmp(&right.latest_history_serial())
                        .then_with(|| left_id.cmp(right_id))
                })
                .map(|(id, _)| id.clone());
            if let Some(victim) = victim {
                self.npc_actors.remove(&victim);
            }
        }
        self.npc_actors.entry(actor_id.to_string()).or_default()
    }

    /// Pushes an isolated NPC history record newest-first, trimming to the
    /// bounded NPC history cap. Returns `false` only when the record itself
    /// exceeds the serialized record budget; actor-map bounds evict the
    /// least-recently-active actor instead of failing game execution.
    pub fn push_npc_history(&mut self, actor_id: &str, record: GameRecord) -> bool {
        if record.serialized_len() > GAME_HISTORY_RECORD_MAX_BYTES {
            return false;
        }
        let actor = self.npc_state_mut_or_insert(actor_id);
        actor.history.insert(0, record);
        actor.history.truncate(GAME_NPC_HISTORY_LIMIT);
        true
    }

    /// Removes isolated NPC records for actors that are no longer active, then
    /// ensures `actor_id` has an isolated state within the hard bound.
    pub fn ensure_npc_actor_for_write(
        &mut self,
        actor_id: &str,
        bots: &BotsState,
    ) -> &mut NpcGameActorState {
        self.prune_inactive_npc_actors(bots);
        self.npc_state_mut_or_insert(actor_id)
    }

    /// Removes isolated NPC records for actors that are no longer active.
    pub fn prune_inactive_npc_actors(&mut self, bots: &BotsState) {
        self.npc_actors.retain(|actor_id, _| {
            bots.bots
                .values()
                .any(|bot| bot.is_active() && bot.actor_id == *actor_id)
        });
    }

    /// Pushes a global live-feed entry newest-first, trimming to the 50-entry cap.
    pub fn push_feed(&mut self, entry: GameFeedEntry) {
        self.feed.insert(0, entry);
        self.feed.truncate(GAME_FEED_LIMIT);
    }

    /// Updates bounded battle stats for one participating bot firm.
    ///
    /// Season counters/timestamps reset when the stored season differs from
    /// `world_time_ms`'s season. New entries are skipped when the fixed-size
    /// map is already at its cap.
    pub fn record_bot_battle(
        &mut self,
        bot_id: &str,
        mode: BattleMode,
        won: bool,
        world_time_ms: i64,
    ) {
        let season_number = crate::games::progression::current_season_number(world_time_ms);
        if !self.bot_stats.contains_key(bot_id) && self.bot_stats.len() >= GAME_BOT_STATS_MAX {
            return;
        }
        let stats = self
            .bot_stats
            .entry(bot_id.to_string())
            .or_insert_with(|| BotGameStats {
                bot_id: bot_id.to_string(),
                season_number,
                ..BotGameStats::default()
            });
        if stats.season_number != season_number {
            stats.season_number = season_number;
            stats.season_battles_played = 0;
            stats.season_battle_wins = 0;
            stats.season_underdog_wins = 0;
            stats.season_last_battle_win_at_ms = 0;
            stats.season_last_underdog_win_at_ms = 0;
        }
        stats.battles_played = stats.battles_played.saturating_add(1);
        stats.season_battles_played = stats.season_battles_played.saturating_add(1);
        if won {
            stats.battle_wins = stats.battle_wins.saturating_add(1);
            stats.last_battle_win_at_ms = world_time_ms;
            stats.season_battle_wins = stats.season_battle_wins.saturating_add(1);
            stats.season_last_battle_win_at_ms = world_time_ms;
            if mode == BattleMode::Underdog {
                stats.underdog_wins = stats.underdog_wins.saturating_add(1);
                stats.last_underdog_win_at_ms = world_time_ms;
                stats.season_underdog_wins = stats.season_underdog_wins.saturating_add(1);
                stats.season_last_underdog_win_at_ms = world_time_ms;
            }
        }
    }

    /// Removes profile game state and profile-authored feed entries.
    ///
    /// Bot stats are keyed separately and left for [`Self::prune_inactive_bot_stats`].
    pub fn cleanup_profile(&mut self, profile_id: &str) {
        self.profiles.remove(profile_id);
        self.feed
            .retain(|entry| !(entry.actor_id == profile_id && entry.actor_kind == "profile"));
    }

    /// Retains bot battle stats only for existing active, non-analyst bots.
    pub fn prune_inactive_bot_stats(&mut self, bots: &BotsState) {
        self.bot_stats.retain(|bot_id, _| {
            bots.bots
                .get(bot_id)
                .is_some_and(|bot| bot.is_active() && !bot.is_analyst)
        });
    }
}

/// Per-profile bounded games state.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct ProfileGamesState {
    /// Compact history records, newest first (max 50).
    #[serde(default)]
    pub history: Vec<GameRecord>,
    /// Lifetime fixed-size stats.
    #[serde(default)]
    pub stats: ProfileGameStats,
    /// Bounded preferences/favorites.
    #[serde(default)]
    pub preferences: GamesPreferences,
    /// Current persisted season progression.
    #[serde(default)]
    pub season: SeasonProgress,
    /// Game-owned lifetime achievement id -> earned world time (ms).
    #[serde(default)]
    pub achievements: BTreeMap<String, i64>,
    /// Game-owned cosmetic title id -> granted world time (ms).
    #[serde(default)]
    pub titles: BTreeMap<String, i64>,
}

/// Isolated bounded games records/stats for one autonomous NPC actor.
///
/// NPC actors deliberately have no preferences, season progression,
/// achievements, titles, leaderboard participation or player feed entries.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct NpcGameActorState {
    /// Compact history records, newest first (bounded at 10).
    #[serde(default)]
    pub history: Vec<GameRecord>,
    /// Lifetime fixed-size actor stats (isolated from player profiles).
    #[serde(default)]
    pub stats: ProfileGameStats,
}

impl NpcGameActorState {
    /// Latest persisted history serial for deterministic LRU eviction.
    #[must_use]
    pub fn latest_history_serial(&self) -> u64 {
        self.history
            .iter()
            .map(GameRecord::serial)
            .max()
            .unwrap_or(0)
    }
}

impl ProfileGamesState {
    /// Ensures the persisted current-season view matches `season_number`,
    /// resetting season counters/claims only on mutating writes.
    pub fn ensure_season(&mut self, season_number: u64) {
        if self.season.season_number != season_number {
            self.season.reset_for(season_number);
        }
    }

    /// Updates lifetime stats and current-season counters for one case-open
    /// request (all counters count bulk `qty`).
    pub fn record_case_open(
        &mut self,
        family: GameCaseFamily,
        pool_type: PoolType,
        qty: u32,
        total_cost_cents: i64,
        outcome_values: &[i64],
        world_time_ms: i64,
    ) {
        crate::games::progression::ensure_current_season_on_write(self, world_time_ms);
        let total_value_cents: i64 = outcome_values
            .iter()
            .fold(0_i64, |acc, value| acc.saturating_add(*value));
        self.stats.record_case_open(
            family,
            pool_type,
            qty,
            total_cost_cents,
            total_value_cents,
            outcome_values,
            world_time_ms,
        );
        self.season.record_case_open(
            qty,
            pool_type == PoolType::KnifeOnly,
            outcome_values,
            world_time_ms,
        );
    }

    /// Updates lifetime stats, pulls, timestamps and season progression for
    /// one Case Battle result.
    ///
    /// Applies season-on-write rollover. On a player loss only lifetime
    /// played/spend counters update; season XP, win counters/timestamps and
    /// largest-pull fields stay unchanged.
    #[allow(clippy::too_many_arguments)]
    pub fn record_battle(
        &mut self,
        mode: BattleMode,
        won: bool,
        entry_fee_cents: i64,
        outcome_values: &[i64],
        total_outcome_value_cents: i64,
        world_time_ms: i64,
    ) {
        crate::games::progression::ensure_current_season_on_write(self, world_time_ms);
        self.stats.record_battle(
            mode,
            won,
            entry_fee_cents,
            outcome_values,
            total_outcome_value_cents,
            world_time_ms,
        );
        if won {
            self.season.record_battle_win(mode, world_time_ms);
            self.season.record_xp(10, world_time_ms);
            for &value in outcome_values {
                self.season.record_pull(value, world_time_ms);
            }
        }
    }

    /// Updates lifetime stats, pulls, timestamps and season progression for
    /// one Upgrader attempt.
    ///
    /// Applies season-on-write rollover. A loss updates only lifetime attempt
    /// counters and never touches season XP/timestamps/best fields.
    #[allow(clippy::too_many_arguments)]
    pub fn record_upgrade(
        &mut self,
        initial_stake_value_cents: i64,
        plan_step_count: usize,
        won: bool,
        terminal_target_expected_value_cents: i64,
        delivered_actual_value_cents: i64,
        world_time_ms: i64,
    ) {
        crate::games::progression::ensure_current_season_on_write(self, world_time_ms);
        self.stats.record_upgrade(
            initial_stake_value_cents,
            plan_step_count,
            won,
            terminal_target_expected_value_cents,
            delivered_actual_value_cents,
            world_time_ms,
        );
        if won {
            let multiplier_bps = if initial_stake_value_cents > 0 {
                i128::from(delivered_actual_value_cents)
                    .checked_mul(10_000)
                    .and_then(|value| value.checked_div(i128::from(initial_stake_value_cents)))
                    .and_then(|value| i64::try_from(value).ok())
                    .unwrap_or(i64::MAX)
            } else {
                0
            };
            self.season.record_xp(5, world_time_ms);
            self.season.record_upgrade_win(
                delivered_actual_value_cents,
                multiplier_bps,
                world_time_ms,
            );
            self.season
                .record_pull(delivered_actual_value_cents, world_time_ms);
        }
    }
}

/// Fixed-size lifetime per-profile game stats.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct ProfileGameStats {
    /// Total cases opened counting bulk qty.
    #[serde(default)]
    pub cases_opened: u64,
    /// Total case-open requests.
    #[serde(default)]
    pub case_open_requests: u64,
    /// Lifetime case spend in cents.
    #[serde(default)]
    pub case_spend_cents: i64,
    /// Lifetime estimated intrinsic prize value from cases.
    #[serde(default)]
    pub case_prize_value_cents: i64,
    /// Upgrader attempts (single/plan).
    #[serde(default)]
    pub upgrade_attempts: u64,
    /// Upgrader terminal wins.
    #[serde(default)]
    pub upgrade_wins: u64,
    /// Multi-step plan terminal wins.
    #[serde(default)]
    pub upgrade_plan_wins: u64,
    /// Upgrader stake intrinsic value in cents.
    #[serde(default)]
    pub upgrade_staked_value_cents: i64,
    /// Upgrader target expected intrinsic value in cents.
    #[serde(default)]
    pub upgrade_target_expected_value_cents: i64,
    /// Upgrader delivered intrinsic value in cents.
    #[serde(default)]
    pub upgrade_delivered_value_cents: i64,
    /// Battles played in Highest mode.
    #[serde(default)]
    pub battles_played_highest: u64,
    /// Battles played in Underdog mode.
    #[serde(default)]
    pub battles_played_underdog: u64,
    /// Battle wins in Highest mode.
    #[serde(default)]
    pub battles_won_highest: u64,
    /// Battle wins in Underdog mode.
    #[serde(default)]
    pub battles_won_underdog: u64,
    /// Battle entry spend in cents.
    #[serde(default)]
    pub battle_entry_spend_cents: i64,
    /// Battle prize intrinsic value in cents.
    #[serde(default)]
    pub battle_prize_value_cents: i64,
    /// Largest single outcome value in cents.
    #[serde(default)]
    pub largest_single_pull_value_cents: i64,
    /// World time (ms) of the largest single pull.
    #[serde(default)]
    pub largest_single_pull_at_ms: i64,
    /// Largest Upgrader delivered value in cents.
    #[serde(default)]
    pub largest_upgrade_value_cents: i64,
    /// World time (ms) of the largest Upgrader win value.
    #[serde(default)]
    pub largest_upgrade_value_at_ms: i64,
    /// Best Upgrader delivered/stake multiplier in bps.
    #[serde(default)]
    pub best_upgrade_multiplier_bps: i64,
    /// World time (ms) of the best Upgrader multiplier.
    #[serde(default)]
    pub best_upgrade_multiplier_at_ms: i64,
    /// World time (ms) of the latest battle win.
    #[serde(default)]
    pub last_battle_win_at_ms: i64,
    /// World time (ms) of the latest underdog battle win.
    #[serde(default)]
    pub last_underdog_win_at_ms: i64,
    /// Total knife-only cases opened.
    #[serde(default)]
    pub knife_only_cases_opened: u64,
    /// Counts by case family index.
    #[serde(default)]
    pub family_counts: [u64; 7],
    /// Counts by pool type index.
    #[serde(default)]
    pub pool_type_counts: [u64; 7],
}

impl ProfileGameStats {
    /// Records one case-open request, updating lifetime counters and pulls.
    #[allow(clippy::too_many_arguments)]
    pub fn record_case_open(
        &mut self,
        family: GameCaseFamily,
        pool_type: PoolType,
        qty: u32,
        total_cost_cents: i64,
        total_value_cents: i64,
        outcome_values: &[i64],
        world_time_ms: i64,
    ) {
        let qty = u64::from(qty);
        self.cases_opened = self.cases_opened.saturating_add(qty);
        self.case_open_requests = self.case_open_requests.saturating_add(1);
        self.case_spend_cents = self.case_spend_cents.saturating_add(total_cost_cents);
        self.case_prize_value_cents = self
            .case_prize_value_cents
            .saturating_add(total_value_cents);
        if let Some(slot) = self.family_counts.get_mut(family.index()) {
            *slot = slot.saturating_add(qty);
        }
        if let Some(slot) = self.pool_type_counts.get_mut(pool_type.index()) {
            *slot = slot.saturating_add(qty);
        }
        if pool_type == PoolType::KnifeOnly {
            self.knife_only_cases_opened = self.knife_only_cases_opened.saturating_add(qty);
        }
        for &value in outcome_values {
            self.record_pull(value, world_time_ms);
        }
    }

    /// Records a single pull value, keeping the earliest timestamp on ties.
    pub fn record_pull(&mut self, value_cents: i64, world_time_ms: i64) {
        if value_cents > self.largest_single_pull_value_cents {
            self.largest_single_pull_value_cents = value_cents;
            self.largest_single_pull_at_ms = world_time_ms;
        }
    }

    /// Records one Case Battle result: mode-aware played/spend counters and,
    /// on a player win, wins/prize value/pull/timestamps.
    #[allow(clippy::too_many_arguments)]
    pub fn record_battle(
        &mut self,
        mode: BattleMode,
        won: bool,
        entry_fee_cents: i64,
        outcome_values: &[i64],
        total_outcome_value_cents: i64,
        world_time_ms: i64,
    ) {
        match mode {
            BattleMode::Highest => {
                self.battles_played_highest = self.battles_played_highest.saturating_add(1);
            }
            BattleMode::Underdog => {
                self.battles_played_underdog = self.battles_played_underdog.saturating_add(1);
            }
        }
        self.battle_entry_spend_cents = self
            .battle_entry_spend_cents
            .saturating_add(entry_fee_cents);
        if won {
            match mode {
                BattleMode::Highest => {
                    self.battles_won_highest = self.battles_won_highest.saturating_add(1);
                }
                BattleMode::Underdog => {
                    self.battles_won_underdog = self.battles_won_underdog.saturating_add(1);
                }
            }
            self.battle_prize_value_cents = self
                .battle_prize_value_cents
                .saturating_add(total_outcome_value_cents);
            self.last_battle_win_at_ms = world_time_ms;
            if mode == BattleMode::Underdog {
                self.last_underdog_win_at_ms = world_time_ms;
            }
            for &value in outcome_values {
                self.record_pull(value, world_time_ms);
            }
        }
    }

    /// Updates lifetime Upgrader attempt/win counters and bests for one
    /// execution (shared by player profiles and isolated NPC actors).
    #[allow(clippy::too_many_arguments)]
    pub fn record_upgrade(
        &mut self,
        initial_stake_value_cents: i64,
        plan_step_count: usize,
        won: bool,
        terminal_target_expected_value_cents: i64,
        delivered_actual_value_cents: i64,
        world_time_ms: i64,
    ) {
        self.upgrade_attempts = self.upgrade_attempts.saturating_add(1);
        self.upgrade_staked_value_cents = self
            .upgrade_staked_value_cents
            .saturating_add(initial_stake_value_cents);
        if won {
            self.upgrade_wins = self.upgrade_wins.saturating_add(1);
            if plan_step_count > 1 {
                self.upgrade_plan_wins = self.upgrade_plan_wins.saturating_add(1);
            }
            self.upgrade_target_expected_value_cents = self
                .upgrade_target_expected_value_cents
                .saturating_add(terminal_target_expected_value_cents);
            self.upgrade_delivered_value_cents = self
                .upgrade_delivered_value_cents
                .saturating_add(delivered_actual_value_cents);
            self.record_pull(delivered_actual_value_cents, world_time_ms);
            self.record_upgrade_win(
                delivered_actual_value_cents,
                initial_stake_value_cents,
                world_time_ms,
            );
        }
    }

    /// Records an Upgrader win's delivered value and delivered/stake multiplier.
    pub fn record_upgrade_win(
        &mut self,
        delivered_value_cents: i64,
        initial_stake_cents: i64,
        world_time_ms: i64,
    ) {
        if delivered_value_cents > self.largest_upgrade_value_cents {
            self.largest_upgrade_value_cents = delivered_value_cents;
            self.largest_upgrade_value_at_ms = world_time_ms;
        }
        if initial_stake_cents > 0 {
            let multiplier = i128::from(delivered_value_cents)
                .checked_mul(10_000)
                .and_then(|value| value.checked_div(i128::from(initial_stake_cents)))
                .and_then(|value| i64::try_from(value).ok())
                .unwrap_or(i64::MAX);
            if multiplier > self.best_upgrade_multiplier_bps {
                self.best_upgrade_multiplier_bps = multiplier;
                self.best_upgrade_multiplier_at_ms = world_time_ms;
            }
        }
    }
}

/// Persisted current-season progression counters and claims.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct SeasonProgress {
    /// Season number (`day_index / 30`).
    #[serde(default)]
    pub season_number: u64,
    /// Season cycle index (`season_number % 4`).
    #[serde(default)]
    pub season_index: u32,
    /// Season XP.
    #[serde(default)]
    pub xp: u64,
    /// Cases opened in this season (counting bulk qty).
    #[serde(default)]
    pub cases_opened: u64,
    /// Knife-only cases opened in this season.
    #[serde(default)]
    pub knife_only_cases_opened: u64,
    /// Upgrader terminal wins in this season.
    #[serde(default)]
    pub upgrade_wins: u64,
    /// Battle wins in this season.
    #[serde(default)]
    pub battle_wins: u64,
    /// Underdog battle wins in this season.
    #[serde(default)]
    pub underdog_wins: u64,
    /// Largest single outcome value in this season.
    #[serde(default)]
    pub largest_pull_value_cents: i64,
    /// World time (ms) of the season's largest pull.
    #[serde(default)]
    pub largest_pull_at_ms: i64,
    /// Largest Upgrader delivered value in this season.
    #[serde(default)]
    pub largest_upgrade_value_cents: i64,
    /// Best Upgrader multiplier in this season (bps).
    #[serde(default)]
    pub largest_upgrade_multiplier_bps: i64,
    /// World time (ms) of the best season Upgrader win.
    #[serde(default)]
    pub largest_upgrade_at_ms: i64,
    /// Claimed pass-tier bits (10 tiers).
    #[serde(default)]
    pub claimed_tiers_mask: u16,
    /// Claimed mission bits (5 missions).
    #[serde(default)]
    pub claimed_missions_mask: u32,
    /// World time (ms) of the last XP change.
    #[serde(default)]
    pub xp_at_ms: i64,
    /// World time (ms) of the last battle win.
    #[serde(default)]
    pub last_battle_win_at_ms: i64,
    /// World time (ms) of the last underdog battle win.
    #[serde(default)]
    pub last_underdog_win_at_ms: i64,
    /// World time (ms) of the last Upgrader win.
    #[serde(default)]
    pub last_upgrade_win_at_ms: i64,
}

impl SeasonProgress {
    /// Records one case-open request in this season: bulk qty counters, XP
    /// (1 XP per opened case) and outcome pulls.
    pub fn record_case_open(
        &mut self,
        qty: u32,
        knife_only: bool,
        outcome_values: &[i64],
        world_time_ms: i64,
    ) {
        let qty = u64::from(qty);
        self.cases_opened = self.cases_opened.saturating_add(qty);
        if knife_only {
            self.knife_only_cases_opened = self.knife_only_cases_opened.saturating_add(qty);
        }
        self.record_xp(qty, world_time_ms);
        for &value in outcome_values {
            self.record_pull(value, world_time_ms);
        }
    }

    /// Resets the season progress to zero for `season_number`.
    pub fn reset_for(&mut self, season_number: u64) {
        *self = Self {
            season_number,
            season_index: Self::season_index_for(season_number),
            ..Self::default()
        };
    }

    /// Canonical season cycle index for `season_number` (4 seasons).
    #[must_use]
    pub fn season_index_for(season_number: u64) -> u32 {
        u32::try_from(season_number % 4).unwrap_or(0)
    }

    /// Adds XP and records the XP world-time timestamp.
    pub fn record_xp(&mut self, delta: u64, world_time_ms: i64) {
        self.xp = self.xp.saturating_add(delta);
        self.xp_at_ms = world_time_ms;
    }

    /// Records a pull, updating only when strictly larger (earliest time on tie).
    pub fn record_pull(&mut self, value_cents: i64, world_time_ms: i64) {
        if value_cents > self.largest_pull_value_cents {
            self.largest_pull_value_cents = value_cents;
            self.largest_pull_at_ms = world_time_ms;
        }
    }

    /// Records an Upgrader win, incrementing `upgrade_wins` once and updating best fields.
    pub fn record_upgrade_win(
        &mut self,
        value_cents: i64,
        multiplier_bps: i64,
        world_time_ms: i64,
    ) {
        self.upgrade_wins = self.upgrade_wins.saturating_add(1);
        let mut improved = false;
        if value_cents > self.largest_upgrade_value_cents {
            self.largest_upgrade_value_cents = value_cents;
            improved = true;
        }
        if multiplier_bps > self.largest_upgrade_multiplier_bps {
            self.largest_upgrade_multiplier_bps = multiplier_bps;
            improved = true;
        }
        if improved {
            self.largest_upgrade_at_ms = world_time_ms;
        }
        self.last_upgrade_win_at_ms = world_time_ms;
    }

    /// Records a battle win and its mode-aware counters/timestamps.
    pub fn record_battle_win(&mut self, mode: BattleMode, world_time_ms: i64) {
        self.battle_wins = self.battle_wins.saturating_add(1);
        self.last_battle_win_at_ms = world_time_ms;
        if mode == BattleMode::Underdog {
            self.underdog_wins = self.underdog_wins.saturating_add(1);
            self.last_underdog_win_at_ms = world_time_ms;
        }
    }
}

/// Bounded per-profile game preferences and favorites.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct GamesPreferences {
    /// Favorite case ids (max 50).
    pub favorite_case_ids: Vec<String>,
    /// Favorite Upgrader target SKUs (max 50).
    pub favorite_target_skus: Vec<String>,
    /// Instant-resolve/skip-animation UI preference.
    pub instant_resolve: bool,
    /// Default Case Battle mode.
    pub default_battle_mode: BattleMode,
    /// Optional opt-in auto-sell threshold in cents (default off/`None`). When
    /// set, eligible newly created game outcome groups strictly below this
    /// threshold are sold server-side after result creation; explicit null
    /// clears it.
    pub auto_sell_threshold_cents: Option<i64>,
}

impl Default for GamesPreferences {
    fn default() -> Self {
        Self {
            favorite_case_ids: Vec::new(),
            favorite_target_skus: Vec::new(),
            instant_resolve: false,
            default_battle_mode: BattleMode::Highest,
            auto_sell_threshold_cents: None,
        }
    }
}

/// Canonical preferences patch distinguishing absent fields from explicit `null`.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GamePreferencesPatch {
    /// Replacement favorite case ids; absent leaves unchanged.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub favorite_case_ids: Option<Vec<String>>,
    /// Replacement favorite target SKUs; absent leaves unchanged.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub favorite_target_skus: Option<Vec<String>>,
    /// Replacement instant-resolve flag; absent leaves unchanged.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub instant_resolve: Option<bool>,
    /// Replacement default battle mode; absent leaves unchanged.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_battle_mode: Option<BattleMode>,
    /// Replacement threshold: absent = unchanged, `null` = clear, number = set.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "super::codec::deserialize_patch_threshold",
        serialize_with = "super::codec::serialize_patch_threshold"
    )]
    pub auto_sell_threshold_cents: Option<Option<i64>>,
}

/// One bounded persisted per-profile game history record.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum GameRecord {
    /// Bulk/single case opening record.
    CaseOpen {
        /// Record id (`game_000001`).
        id: String,
        /// Global game mutation serial.
        serial: u64,
        /// Real UTC timestamp (ms).
        at_ms: i64,
        /// World virtual time (ms).
        world_time_ms: i64,
        /// Case id.
        case_id: String,
        /// Case family.
        family: GameCaseFamily,
        /// Case rarity tier.
        rarity: GameCaseRarity,
        /// Case pool type.
        pool_type: PoolType,
        /// Number of opened cases in this request.
        qty: u32,
        /// Per-open price in cents.
        price_per_open_cents: i64,
        /// Total cost in cents.
        total_cost_cents: i64,
        /// Compact outcome tuples.
        outcomes: Vec<CompactOutcome>,
        /// Sum of estimated intrinsic outcome values.
        total_estimated_value_cents: i64,
        /// Highest single outcome value.
        best_value_cents: i64,
        /// Outcomes at/above the big-pull threshold.
        big_pull_count: u32,
    },
    /// Single/plan Upgrader execution record.
    Upgrade {
        /// Record id (`game_000001`).
        id: String,
        /// Global game mutation serial.
        serial: u64,
        /// Real UTC timestamp (ms).
        at_ms: i64,
        /// World virtual time (ms).
        world_time_ms: i64,
        /// Compact input summaries.
        input_summaries: Vec<UpgradeInputRecord>,
        /// Initial stake intrinsic value in cents.
        stake_value_cents: i64,
        /// Consumed stake cost basis in cents.
        consumed_basis_cents: i64,
        /// Planned/attempted ladder step records.
        steps: Vec<UpgradeStepRecord>,
        /// Whether the terminal step won.
        won: bool,
        /// Winning terminal step number, if any.
        terminal_step: Option<u8>,
        /// Delivered target outcome on win.
        delivered: Option<CompactOutcome>,
        /// Terminal target expected intrinsic value on win.
        delivered_expected_value_cents: Option<i64>,
        /// Actual delivered intrinsic value on win.
        delivered_actual_value_cents: Option<i64>,
    },
    /// Case Battle execution record.
    Battle {
        /// Record id (`game_000001`).
        id: String,
        /// Global game mutation serial.
        serial: u64,
        /// Real UTC timestamp (ms).
        at_ms: i64,
        /// World virtual time (ms).
        world_time_ms: i64,
        /// Battle winner mode.
        mode: BattleMode,
        /// Ordered case sequence.
        case_ids: Vec<String>,
        /// Per-seat entry fee in cents.
        entry_fee_cents: i64,
        /// Compact per-seat outcomes.
        seats: Vec<BattleSeatRecord>,
        /// Winning seat index.
        winner_seat: u8,
        /// Tie-break draw record, when needed.
        tie_break: Option<BattleTieBreakRecord>,
        /// Informational player net (`outcome value - entry fee`).
        player_net_cents: i64,
        /// Player outcome value (0 on loss).
        player_outcome_value_cents: i64,
    },
}

impl GameRecord {
    /// Record id (`game_…`).
    #[must_use]
    pub fn id(&self) -> &str {
        match self {
            Self::CaseOpen { id, .. } | Self::Upgrade { id, .. } | Self::Battle { id, .. } => id,
        }
    }

    /// Global game mutation serial.
    #[must_use]
    pub fn serial(&self) -> u64 {
        match self {
            Self::CaseOpen { serial, .. }
            | Self::Upgrade { serial, .. }
            | Self::Battle { serial, .. } => *serial,
        }
    }

    /// Stable `snake_case` record kind tag.
    #[must_use]
    pub fn kind_str(&self) -> &'static str {
        match self {
            Self::CaseOpen { .. } => "case_open",
            Self::Upgrade { .. } => "upgrade",
            Self::Battle { .. } => "battle",
        }
    }

    /// Serialized JSON byte length used for the 12 KiB history record budget.
    #[must_use]
    pub fn serialized_len(&self) -> usize {
        serde_json::to_vec(self).map_or(usize::MAX, |bytes| bytes.len())
    }
}

/// Compact Upgrader input summary persisted in history.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UpgradeInputRecord {
    /// Instance or stack input kind.
    pub kind: OutcomeKind,
    /// Instance id for instance inputs.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub item_id: Option<String>,
    /// Stack id for stack inputs.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stack_id: Option<String>,
    /// Input SKU.
    pub sku: String,
    /// Input units.
    pub qty: u32,
    /// Total intrinsic value in cents.
    pub total_intrinsic_value_cents: i64,
    /// Carried cost basis in cents.
    pub cost_basis_cents: i64,
}

/// Persisted Upgrader step audit record.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UpgradeStepRecord {
    /// One-based step number.
    pub step: u8,
    /// Target SKU for this step.
    pub target_sku: String,
    /// Stake intrinsic value for this step.
    pub stake_value_cents: i64,
    /// Target expected intrinsic prize value.
    pub target_expected_value_cents: i64,
    /// Raw computed chance in bps.
    pub raw_chance_bps: i64,
    /// Capped chance in bps.
    pub chance_bps: i64,
    /// Roll in bps, if the step was attempted.
    pub roll_bps: Option<i64>,
    /// Whether the step won, if attempted.
    pub won: Option<bool>,
}

/// Persisted per-seat Case Battle outcome summary.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BattleSeatRecord {
    /// Zero-based seat index.
    pub seat_index: u8,
    /// Actor id.
    pub actor_id: String,
    /// `profile` or `bot`.
    pub actor_kind: String,
    /// Display name.
    pub actor_name: String,
    /// Total seat outcome intrinsic value.
    pub outcome_value_cents: i64,
    /// Compact per-case outcomes.
    pub outcomes: Vec<BattleOutcomeRecord>,
}

/// Persisted per-case battle seat outcome.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BattleOutcomeRecord {
    /// Zero-based case sequence index.
    pub case_index: u8,
    /// Roll in bps.
    pub roll_bps: i64,
    /// Compact delivered outcome.
    pub outcome: CompactOutcome,
}

/// Persisted uniform tie-break draw record.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BattleTieBreakRecord {
    /// Tied seat indices in ascending order.
    pub tied_seats: Vec<u8>,
    /// Uniform tie-draw index in bps/offset units.
    pub roll_bps: i64,
    /// Selected winner seat.
    pub winner_seat: u8,
}

/// One public-safe live-feed entry (bounded to 50).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct GameFeedEntry {
    /// Stable feed entry id.
    pub id: String,
    /// Real UTC timestamp (ms).
    pub at_ms: i64,
    /// World virtual time (ms).
    pub world_time_ms: i64,
    /// Event kind (`case_open`, `upgrader_win`, `battle_win`).
    pub kind: String,
    /// Actor id.
    pub actor_id: String,
    /// `profile` or `bot`.
    pub actor_kind: String,
    /// Actor display name.
    pub actor_name: String,
    /// Optional case id (case drops/battles).
    pub case_id: Option<String>,
    /// Optional case rarity.
    pub case_rarity: Option<GameCaseRarity>,
    /// Optional case pool type.
    pub pool_type: Option<PoolType>,
    /// Optional SKU.
    pub sku: Option<String>,
    /// Value in cents.
    pub value_cents: i64,
    /// Optional battle mode.
    pub mode: Option<BattleMode>,
    /// Whether the outcome met the big-pull threshold.
    pub big_pull: bool,
}

/// Bounded battle stats for a bot participating in a player-initiated battle.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct BotGameStats {
    /// Bot firm/actor identifier key.
    pub bot_id: String,
    /// Lifetime battles played.
    pub battles_played: u64,
    /// Lifetime battle wins.
    pub battle_wins: u64,
    /// Lifetime underdog battle wins.
    pub underdog_wins: u64,
    /// World time (ms) of the latest battle win.
    pub last_battle_win_at_ms: i64,
    /// World time (ms) of the latest underdog battle win.
    pub last_underdog_win_at_ms: i64,
    /// Season number for the season stats below.
    pub season_number: u64,
    /// Season battles played.
    pub season_battles_played: u64,
    /// Season battle wins.
    pub season_battle_wins: u64,
    /// Season underdog battle wins.
    pub season_underdog_wins: u64,
    /// World time (ms) of the latest season battle win.
    pub season_last_battle_win_at_ms: i64,
    /// World time (ms) of the latest season underdog battle win.
    pub season_last_underdog_win_at_ms: i64,
}

/// One structured game validation issue for preview diagnostics.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GameValidationIssue {
    /// Stable error code.
    pub code: String,
    /// Human-readable message.
    pub message: String,
    /// Optional request field reference.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub field: Option<String>,
}
