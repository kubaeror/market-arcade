//! Optional weekly trader leagues: join/leave, weekly score snapshot
//! `ΔNetWorth − ExternalInflows`, deterministic bot cohorts, inactive rule,
//! tie-breakers, promotion/relegation, 8-week seasons, awards and history.

mod bots;
mod settle;
mod types;
mod views;

use types::BotCohortRow;
pub use types::*;

use domain::rng::splitmix64;

use super::content::FirmProfile;
use super::state::{LeagueBotSnapshot, LeagueBotWeekResult, LeagueMembership, WeekSnapshot};
use crate::error::WorldError;
use crate::progression::time::{DAY_MS, WEEK_DAYS, week_index};
use crate::world::World;

/// League week length in game ms.
pub const LEAGUE_WEEK_MS: i64 = DAY_MS * WEEK_DAYS;
/// Detailed weekly records retained in snapshots.
pub const MAX_LEAGUE_WEEKS_STORED: usize = 52;
/// Season history retained.
pub const MAX_LEAGUE_SEASONS_STORED: usize = 16;
/// Maximum trophy records per profile.
pub const MAX_TROPHIES_PER_PROFILE: usize = 64;

pub(super) fn fnv1a(bytes: &[u8]) -> u64 {
    let mut hash = 0xCBF2_9CE4_8422_2325u64;
    for byte in bytes {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01B3);
    }
    hash
}

pub(super) fn hash_range(seed: u64, label: &str, a: u64, b: u64, low: i64, high: i64) -> i64 {
    let low = low.min(high);
    let high = high.max(low);
    let mixed = splitmix64(
        seed ^ fnv1a(label.as_bytes()) ^ splitmix64(a.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ b),
    );
    let span = u128::try_from(i128::from(high) - i128::from(low) + 1).unwrap_or(u128::MAX);
    let offset = u128::from(mixed) % span.max(1);
    low.saturating_add(i64::try_from(offset).unwrap_or(0))
}

/// League score formula: `ΔNetWorth − ExternalInflows` in integer cents.
#[must_use]
pub const fn league_score_cents(delta_net_worth_cents: i64, external_inflows_cents: i64) -> i64 {
    delta_net_worth_cents.saturating_sub(external_inflows_cents)
}

impl World {
    /// World helper for league net worth: includes credit liabilities through
    /// `Profile::debt_cents` (Task 10 maintains it). Task 11 can override by
    /// calling `league_settle_week_with_values`.
    #[must_use]
    pub fn league_profile_net_worth_cents(&self, profile_id: &str) -> i64 {
        self.live_profile_net_worth_cents(profile_id)
            .or_else(|| {
                self.profile(profile_id)
                    .map(super::super::profile::Profile::net_worth_cents)
            })
            .unwrap_or(0)
    }

    /// World helper for cumulative external inflows (Task 10 loan
    /// disbursements are NOT recorded in `external_inflow_cents`, per R4).
    #[must_use]
    pub fn league_profile_external_inflows_cents(&self, profile_id: &str) -> i64 {
        self.profile(profile_id)
            .map_or(0, |profile| profile.external_inflow_cents)
    }

    /// Liquidation-value proxy used for tie-breaks (cash + escrow + cached
    /// inventory FVM − debt, floored at zero).
    #[must_use]
    pub fn league_liquidation_value_proxy_cents(&self, profile_id: &str) -> i64 {
        let inventory = self.live_inventory_fvm_cents(profile_id);
        self.profile(profile_id).map_or(0, |profile| {
            profile
                .balances
                .market_cents
                .saturating_add(profile.balances.vault_cents)
                .saturating_add(profile.escrow.market_cents)
                .saturating_add(profile.escrow.vault_cents)
                .saturating_add(inventory)
                .saturating_sub(profile.debt_cents)
                .max(0)
        })
    }

    pub(super) fn league_activity_digest(&self, profile_id: &str) -> i64 {
        let stats = self
            .player_progression(profile_id)
            .map(|state| state.stats.clone())
            .unwrap_or_default();
        let mut sum = 0i64;
        let add = |sum: &mut i64, value: i64| {
            *sum = sum.saturating_add(value);
        };
        add(&mut sum, stats.realized_profit_cents / 100);
        add(&mut sum, stats.vault_purchase_count.cast_signed());
        add(&mut sum, stats.vault_buyback_count.cast_signed());
        add(&mut sum, stats.trade_up_count.cast_signed());
        add(&mut sum, stats.wanted_fulfill_count.cast_signed());
        add(&mut sum, stats.wanted_post_count.cast_signed());
        add(&mut sum, stats.exchange_trade_count.cast_signed());
        add(&mut sum, stats.quiet_trade_count.cast_signed());
        add(&mut sum, stats.open_containers_count.cast_signed());
        add(&mut sum, stats.stickers_applied.cast_signed());
        add(&mut sum, stats.armory_pass_count.cast_signed());
        add(&mut sum, stats.armory_redeem_count.cast_signed());
        add(&mut sum, stats.prediction_trade_count.cast_signed());
        add(&mut sum, stats.credit_repay_count.cast_signed());
        add(&mut sum, stats.place_locker_count.cast_signed());
        add(&mut sum, stats.place_orders_count.cast_signed());
        add(&mut sum, stats.read_article_count.cast_signed());
        add(&mut sum, stats.lot_buy_count.cast_signed());
        add(&mut sum, stats.auction_win_count.cast_signed());
        add(&mut sum, stats.market_trade_count.cast_signed());
        add(&mut sum, stats.trade_volume_cents / 100);
        add(&mut sum, stats.armory_credits_spent.cast_signed());
        add(&mut sum, stats.armory_credits_earned.cast_signed());
        for value in stats.completed_quests_by_category.values() {
            add(&mut sum, value.cast_signed());
        }
        for value in stats.witnessed_events.values() {
            add(&mut sum, value.cast_signed());
        }
        if stats.sticker_craft_4x {
            add(&mut sum, 1);
        }
        sum
    }

    pub(super) fn league_snapshot(&self, profile_id: &str, week: u64, now_ms: i64) -> WeekSnapshot {
        let net_worth = self.league_profile_net_worth_cents(profile_id);
        let actions = self.profile(profile_id).map_or(0, |profile| {
            if profile.action_week == week {
                profile.action_week_count
            } else {
                0
            }
        });
        WeekSnapshot {
            week_index: week,
            snapshot_at_ms: now_ms,
            net_worth_cents: net_worth,
            external_inflow_cents: self.league_profile_external_inflows_cents(profile_id),
            liquidation_value_cents: self.league_liquidation_value_proxy_cents(profile_id),
            peak_net_worth_cents: net_worth,
            low_net_worth_cents: net_worth,
            activity_actions: actions,
            stat_digest: self.league_activity_digest(profile_id),
        }
    }

    /// Records a real profile action in profile/week state and active session
    /// diagnostics. Honours configured inactivity thresholds by accumulating
    /// exact counts rather than a boolean digest comparison.
    pub fn record_profile_action(&mut self, profile_id: &str, kind: &str) {
        self.record_profile_action_units(profile_id, kind, 1);
    }

    /// Records multiple action units for a profile.
    pub fn record_profile_action_units(&mut self, profile_id: &str, kind: &str, units: u64) {
        let units = units.max(1);
        let week = crate::progression::time::week_index(self.world_time_ms);
        let mut recorded_profile = false;
        if let Some(profile) = self.profile_mut(profile_id) {
            if profile.action_week != week {
                profile.action_week = week;
                profile.action_week_count = 0;
            }
            profile.action_week_count = profile.action_week_count.saturating_add(units);
            profile.action_total = profile.action_total.saturating_add(units);
            recorded_profile = true;
        }
        if recorded_profile
            && let Some(session) = self.active_session.as_mut()
            && session.profile_id == profile_id
        {
            session.action_count = session.action_count.saturating_add(units);
            session.last_action_kind = Some(kind.to_string());
        }
        let digest = self.league_activity_digest(profile_id);
        if let Some(membership) = self.leagues.league.memberships.get_mut(profile_id)
            && let Some(snapshot) = membership.current.as_mut()
        {
            if snapshot.week_index != week {
                snapshot.week_index = week;
                snapshot.activity_actions = 0;
                snapshot.stat_digest = digest;
            }
            snapshot.activity_actions = snapshot.activity_actions.saturating_add(units);
        }
    }

    /// Task 11 hook: records explicit league action units for a profile.
    pub fn note_league_activity(&mut self, profile_id: &str, units: u64) {
        self.record_profile_action_units(profile_id, "explicit", units);
    }

    /// Public helper to update the current week snapshot's activity stats for
    /// tests/Task 11 without full settlement.
    pub fn refresh_league_current_snapshot(&mut self, profile_id: &str, now_ms: i64) {
        let current_week = week_index(now_ms);
        let stale = self
            .leagues
            .league
            .memberships
            .get(profile_id)
            .and_then(|membership| membership.current.as_ref())
            .is_some_and(|snapshot| snapshot.week_index != current_week);
        if !stale {
            return;
        }
        let snapshot = self.league_snapshot(profile_id, current_week, now_ms);
        if let Some(membership) = self.leagues.league.memberships.get_mut(profile_id) {
            membership.current = Some(snapshot);
        }
    }

    /// Joins the league in the division matched to the profile's net worth
    /// tier. One membership per profile; errors when already joined.
    ///
    /// # Errors
    ///
    /// Returns `profile_not_found`, `profile_retired` or `already_in_league`.
    pub fn join_league(
        &mut self,
        profile_id: &str,
        now_ms: i64,
    ) -> Result<LeagueMembership, WorldError> {
        let Some(profile) = self.profile(profile_id) else {
            return Err(WorldError::ProfileNotFound);
        };
        if profile.retired {
            return Err(WorldError::ProfileRetired);
        }
        if self.leagues.league.memberships.contains_key(profile_id) {
            return Err(WorldError::AlreadyInLeague);
        }
        let week = week_index(now_ms);
        let division_id = self.league_division_for_net_worth(profile.net_worth_cents());
        let snapshot = self.league_snapshot(profile_id, week, now_ms);
        let membership = LeagueMembership {
            profile_id: profile_id.to_string(),
            division_id,
            joined_at_ms: now_ms,
            joined_week: week,
            season_index: week / u64::from(self.season_weeks()),
            current: Some(snapshot),
        };
        self.leagues
            .league
            .memberships
            .insert(profile_id.to_string(), membership.clone());
        self.record_league_join(profile_id);
        let world_time_ms = self.world_time_ms;
        if let Some(profile) = self.profile_mut(profile_id) {
            profile.push_notification(
                now_ms,
                world_time_ms,
                "league_joined",
                "League joined",
                "You are registered for the weekly league. Score = change in net worth minus external inflows.",
            );
        }
        self.revision = self.revision.saturating_add(1);
        Ok(membership)
    }

    /// Leaves the league immediately (mid-week leave is unranked, no penalty).
    ///
    /// # Errors
    ///
    /// Returns `not_in_league` when the profile has no membership.
    pub fn leave_league(
        &mut self,
        profile_id: &str,
        now_ms: i64,
    ) -> Result<LeagueMembership, WorldError> {
        let Some(membership) = self.leagues.league.memberships.remove(profile_id) else {
            return Err(WorldError::NotInLeague);
        };
        let world_time_ms = self.world_time_ms;
        if let Some(profile) = self.profile_mut(profile_id) {
            profile.push_notification(
                now_ms,
                world_time_ms,
                "league_left",
                "League left",
                "You left the trader league. Your weekly row is unranked and no penalty applies.",
            );
        }
        self.revision = self.revision.saturating_add(1);
        Ok(membership)
    }

    pub(super) fn season_weeks(&self) -> u8 {
        self.rules.leagues.season_weeks.max(1)
    }

    pub(super) fn sorted_divisions(&self) -> Vec<(String, u32)> {
        let mut divisions: Vec<(String, u32)> = self
            .rules
            .leagues
            .divisions
            .iter()
            .map(|division| (division.id.clone(), division.order))
            .collect();
        divisions.sort_by(|a, b| a.1.cmp(&b.1).then_with(|| a.0.cmp(&b.0)));
        divisions
    }

    pub(super) fn division_meta_view(&self, division_id: &str) -> DivisionMetaView {
        let meta = self.leagues.content.division_meta(division_id);
        let order = self
            .rules
            .leagues
            .divisions
            .iter()
            .find(|division| division.id == division_id)
            .map_or(1, |division| division.order);
        let cohort_range = &self.rules.leagues.cohort_size_range;
        DivisionMetaView {
            id: division_id.to_string(),
            name: meta.map_or_else(|| division_id.to_string(), |meta| meta.name.clone()),
            color: meta.map_or_else(|| "#888888".to_string(), |meta| meta.color.clone()),
            order,
            cohort_min: meta.map_or_else(
                || cohort_range.first().copied().unwrap_or(20),
                |meta| meta.cohort_min,
            ),
            cohort_max: meta.map_or_else(
                || cohort_range.get(1).copied().unwrap_or(30),
                |meta| meta.cohort_max,
            ),
            reward_table: meta.map_or_else(Vec::new, |meta| meta.reward_table.clone()),
        }
    }

    pub(super) fn league_division_for_net_worth(&self, net_worth_cents: i64) -> String {
        let divisions = self.sorted_divisions();
        if divisions.is_empty() {
            return "bronze".to_string();
        }
        let thresholds = [0i64, 100_000, 500_000, 1_500_000, 5_000_000, 20_000_000];
        let mut chosen = 0usize;
        for (index, threshold) in thresholds.iter().enumerate().take(divisions.len()) {
            if net_worth_cents >= *threshold {
                chosen = index;
            }
        }
        divisions
            .get(chosen)
            .map_or_else(|| divisions[0].0.clone(), |(id, _)| id.clone())
    }

    pub(super) fn division_by_order(&self, order: u32) -> Option<String> {
        self.sorted_divisions()
            .into_iter()
            .find(|(_, div_order)| *div_order == order)
            .map(|(id, _)| id)
    }

    /// Updates current-week peak/low watermarks and initializes missing
    /// snapshots. Never overwrites an ended week's snapshot before settlement;
    /// week rollover is owned by `league_settle_week`.
    pub fn league_on_day_boundary(&mut self, now_ms: i64) {
        let week = week_index(now_ms);
        let season_weeks = u64::from(self.season_weeks());
        let profile_ids: Vec<String> = self.leagues.league.memberships.keys().cloned().collect();
        for profile_id in profile_ids {
            let snapshot = self
                .leagues
                .league
                .memberships
                .get(&profile_id)
                .and_then(|membership| membership.current.clone());
            let Some(snapshot) = snapshot else {
                let fresh = self.league_snapshot(&profile_id, week, now_ms);
                if let Some(membership) = self.leagues.league.memberships.get_mut(&profile_id) {
                    membership.current = Some(fresh);
                    membership.season_index = week / season_weeks;
                }
                continue;
            };
            if snapshot.week_index != week {
                // Preserve ended/future snapshots for settlement; do not
                // replace them with a same-now baseline.
                continue;
            }
            let net_worth = self.league_profile_net_worth_cents(&profile_id);
            if let Some(membership) = self.leagues.league.memberships.get_mut(&profile_id)
                && let Some(snapshot) = membership.current.as_mut()
            {
                snapshot.peak_net_worth_cents = snapshot.peak_net_worth_cents.max(net_worth);
                snapshot.low_net_worth_cents = snapshot.low_net_worth_cents.min(net_worth);
            }
        }
    }

    /// Lightweight league tick: initializes missing snapshots only. Existing
    /// week snapshots are rolled over by weekly settlement, never overwritten.
    pub fn league_tick(&mut self, now_ms: i64) {
        let week = week_index(now_ms);
        let season_weeks = u64::from(self.season_weeks());
        let profile_ids: Vec<String> = self.leagues.league.memberships.keys().cloned().collect();
        for profile_id in profile_ids {
            let missing = self
                .leagues
                .league
                .memberships
                .get(&profile_id)
                .is_none_or(|membership| membership.current.is_none());
            if missing {
                let fresh = self.league_snapshot(&profile_id, week, now_ms);
                if let Some(membership) = self.leagues.league.memberships.get_mut(&profile_id) {
                    membership.current = Some(fresh);
                    membership.season_index = week / season_weeks;
                }
            }
        }
    }

    /// Task 11 hook: registers a Task 11 bot result for one league week.
    #[allow(clippy::too_many_arguments)]
    pub fn record_league_bot_week_result(
        &mut self,
        firm_id: &str,
        week_index: u64,
        start_net_worth_cents: i64,
        end_net_worth_cents: i64,
        external_inflows_cents: i64,
        liquidation_value_cents: i64,
        drawdown_bps: i64,
        score_cents: i64,
    ) {
        self.leagues.league.bot_week_results.insert(
            format!("{week_index}:{firm_id}"),
            LeagueBotWeekResult {
                firm_id: firm_id.to_string(),
                week_index,
                start_net_worth_cents,
                end_net_worth_cents,
                external_inflows_cents,
                liquidation_value_cents,
                drawdown_bps,
                score_cents,
            },
        );
    }

    /// Task 11 hook: registers a public bot net worth snapshot for rankings.
    pub fn update_league_bot_snapshot(
        &mut self,
        firm_id: &str,
        net_worth_cents: i64,
        external_inflows_cents: i64,
        liquidation_value_cents: i64,
        drawdown_bps: i64,
        now_ms: i64,
    ) {
        if let Some(snapshot) = self.leagues.league.bot_snapshots.get_mut(firm_id) {
            snapshot.net_worth_cents = net_worth_cents;
            snapshot.external_inflows_cents = external_inflows_cents;
            snapshot.liquidation_value_cents = liquidation_value_cents;
            snapshot.drawdown_bps = drawdown_bps;
            snapshot.updated_at_ms = now_ms;
        } else {
            self.leagues.league.bot_snapshots.insert(
                firm_id.to_string(),
                LeagueBotSnapshot {
                    firm_id: firm_id.to_string(),
                    net_worth_cents,
                    external_inflows_cents,
                    liquidation_value_cents,
                    drawdown_bps,
                    updated_at_ms: now_ms,
                },
            );
        }
    }

    fn bot_synthetic_net_worth(&self, firm: &FirmProfile) -> i64 {
        if let Some(snapshot) = self.leagues.league.bot_snapshots.get(&firm.id) {
            return snapshot.net_worth_cents.max(0);
        }
        let tier = self
            .rules
            .bots
            .capital_tiers
            .iter()
            .find(|tier| tier.tier == firm.capital_tier)
            .or_else(|| self.rules.bots.capital_tiers.first());
        let (min, max) = tier.map_or((200_000, 500_000), |tier| (tier.min_cents, tier.max_cents));
        ((min.saturating_add(max)) / 2).max(1)
    }

    fn bot_difficulty_multiplier_micro(&self, firm: &FirmProfile) -> i64 {
        let tier = self
            .rules
            .bots
            .capital_tiers
            .iter()
            .find(|tier| tier.tier == firm.capital_tier);
        let Some(tier) = tier else {
            return 1_000_000;
        };
        let mut sum = 0i64;
        let mut count = 0i64;
        for value in tier.difficulty_multiplier_micro.values() {
            sum = sum.saturating_add(i64::try_from(*value).unwrap_or(1_000_000));
            count += 1;
        }
        if count > 0 { sum / count } else { 1_000_000 }
    }
}
