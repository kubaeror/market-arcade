//! Deterministic bot cohorts and profile weekly row computation.

use std::collections::BTreeSet;

use super::super::content::FirmProfile;
use super::super::state::{LeagueMembership, LeagueRow, WeekSnapshot};
use super::{BotCohortRow, fnv1a};
use super::{LEAGUE_WEEK_MS, hash_range, league_score_cents};
use crate::world::World;

impl World {
    #[allow(clippy::too_many_lines)]
    pub(super) fn bot_cohort_rows(
        &self,
        division_id: &str,
        division_order: u32,
        reported_week: u64,
        member_profiles: &[String],
        now_ms: i64,
    ) -> Vec<BotCohortRow> {
        let meta = self.division_meta_view(division_id);
        let min_size = usize::from(meta.cohort_min.max(1));
        let max_size = usize::from(meta.cohort_max.max(meta.cohort_min.max(1)));
        let base_target = (min_size
            + usize::try_from(hash_range(
                self.seed,
                "league_cohort_size",
                reported_week,
                fnv1a(division_id.as_bytes()),
                0,
                i64::try_from(max_size.saturating_sub(min_size)).unwrap_or(0),
            ))
            .unwrap_or(0))
        .clamp(min_size, max_size);
        let target = base_target.max(member_profiles.len());
        let bot_count = target.saturating_sub(member_profiles.len());
        if bot_count == 0 {
            return Vec::new();
        }
        // Capital tier mapping: lower divisions use lower-tier firms.
        let target_tier: u8 = match division_order {
            1 | 2 => 1,
            3 => 2,
            4 => 3,
            _ => 4,
        };
        let mut rival_ids: BTreeSet<String> = BTreeSet::new();
        for profile_id in member_profiles {
            if let Some(assignments) = self.leagues.rival_assignments.get(profile_id) {
                for assignment in assignments {
                    rival_ids.insert(assignment.firm_id.clone());
                }
            } else if self.profile(profile_id).is_some() {
                let path = self
                    .player_progression(profile_id)
                    .and_then(|p| p.active_path.clone())
                    .unwrap_or_else(|| "architect".to_string());
                let tier = 1;
                for assignment in self.compute_rival_assignment(profile_id, &path, tier, now_ms) {
                    rival_ids.insert(assignment.firm_id);
                }
            }
        }
        let mut firms: Vec<&FirmProfile> = self
            .leagues
            .content
            .firms
            .iter()
            .filter(|firm| !self.leagues.bankrupt_firms.contains(&firm.id))
            .collect();
        firms.sort_by(|a, b| a.id.cmp(&b.id));
        let mut prioritized: Vec<&FirmProfile> = Vec::new();
        for firm in &firms {
            if rival_ids.contains(&firm.id) {
                prioritized.push(*firm);
            }
        }
        let mut rest: Vec<&FirmProfile> = firms
            .iter()
            .filter(|firm| !rival_ids.contains(&firm.id))
            .copied()
            .collect();
        let mut by_tier: Vec<&FirmProfile> = rest
            .iter()
            .filter(|firm| firm.capital_tier.abs_diff(target_tier) <= 1)
            .copied()
            .collect();
        by_tier.sort_by_key(|firm| {
            hash_range(
                self.seed,
                "league_bot_pick",
                reported_week,
                fnv1a(firm.id.as_bytes()) ^ fnv1a(division_id.as_bytes()),
                0,
                i64::MAX,
            )
        });
        rest.sort_by_key(|firm| {
            hash_range(
                self.seed,
                "league_bot_pick",
                reported_week,
                fnv1a(firm.id.as_bytes()) ^ fnv1a(division_id.as_bytes()),
                0,
                i64::MAX,
            )
        });
        let mut selected: Vec<&FirmProfile> = Vec::new();
        let mut seen = BTreeSet::new();
        for firm in prioritized.into_iter().chain(by_tier).chain(rest) {
            if selected.len() >= bot_count {
                break;
            }
            if seen.insert(firm.id.clone()) {
                selected.push(firm);
            }
        }
        // If still short (very small roster), repeat firms with a suffix id is
        // undesirable; cohort may be smaller than min only if roster is tiny.
        let mut rows = Vec::new();
        for firm in selected {
            let key = format!("{reported_week}:{}", firm.id);
            let row = if let Some(explicit) = self.leagues.league.bot_week_results.get(&key) {
                let score = explicit.score_cents;
                let delta = explicit
                    .end_net_worth_cents
                    .saturating_sub(explicit.start_net_worth_cents);
                LeagueRow {
                    participant_id: firm.id.clone(),
                    participant_type: "bot".to_string(),
                    name: firm.name.clone(),
                    division_id: division_id.to_string(),
                    rank: 0,
                    status: "active".to_string(),
                    score_cents: score,
                    delta_net_worth_cents: delta,
                    external_inflows_cents: explicit.external_inflows_cents,
                    liquidation_value_cents: explicit.liquidation_value_cents,
                    drawdown_bps: explicit.drawdown_bps.max(0),
                    actions: 100,
                    achieved_at_ms: i64::try_from(reported_week)
                        .unwrap_or(0)
                        .saturating_mul(LEAGUE_WEEK_MS)
                        .saturating_add(explicit.end_net_worth_cents.rem_euclid(LEAGUE_WEEK_MS)),
                    start_net_worth_cents: explicit.start_net_worth_cents,
                    end_net_worth_cents: explicit.end_net_worth_cents,
                    rival: rival_ids.contains(&firm.id),
                }
            } else {
                let multiplier = self.bot_difficulty_multiplier_micro(firm);
                let mid_tier = self
                    .rules
                    .bots
                    .capital_tiers
                    .iter()
                    .find(|tier| tier.tier == firm.capital_tier)
                    .or_else(|| self.rules.bots.capital_tiers.first())
                    .map_or(350_000, |tier| {
                        (tier.min_cents.saturating_add(tier.max_cents)) / 2
                    });
                let base =
                    crate::valuation::mul_div_sat(mid_tier.max(1), multiplier, 1_000_000).max(1);
                let variation_bps = hash_range(
                    self.seed,
                    "league_bot_delta",
                    reported_week,
                    fnv1a(firm.id.as_bytes()) ^ fnv1a(division_id.as_bytes()),
                    -500,
                    1_100,
                );
                let start = base;
                let delta = crate::valuation::mul_div_sat(start, variation_bps, 10_000);
                let external_bps = hash_range(
                    self.seed,
                    "league_bot_external",
                    reported_week,
                    fnv1a(firm.id.as_bytes()) ^ 0x55AA,
                    0,
                    120,
                );
                let external =
                    crate::valuation::mul_div_sat(start.max(0), external_bps, 10_000).max(0);
                // Bots are scored on trading performance; external inflows are
                // excluded from score exactly like profiles.
                let score = league_score_cents(delta, external);
                let end = start.saturating_add(delta);
                let drawdown_bps = hash_range(
                    self.seed,
                    "league_bot_drawdown",
                    reported_week,
                    fnv1a(firm.id.as_bytes()) ^ fnv1a(division_id.as_bytes()),
                    0,
                    900,
                );
                let achieved_at_ms = i64::try_from(reported_week)
                    .unwrap_or(0)
                    .saturating_mul(LEAGUE_WEEK_MS)
                    .saturating_add(hash_range(
                        self.seed,
                        "league_bot_time",
                        reported_week,
                        fnv1a(firm.id.as_bytes()),
                        0,
                        LEAGUE_WEEK_MS.saturating_sub(1),
                    ));
                LeagueRow {
                    participant_id: firm.id.clone(),
                    participant_type: "bot".to_string(),
                    name: firm.name.clone(),
                    division_id: division_id.to_string(),
                    rank: 0,
                    status: "active".to_string(),
                    score_cents: score,
                    delta_net_worth_cents: delta,
                    external_inflows_cents: external,
                    liquidation_value_cents: end.max(0),
                    drawdown_bps,
                    actions: 100,
                    achieved_at_ms,
                    start_net_worth_cents: start,
                    end_net_worth_cents: end,
                    rival: rival_ids.contains(&firm.id),
                }
            };
            rows.push(BotCohortRow { row });
        }
        rows
    }

    pub(super) fn profile_week_row(
        &self,
        membership: &LeagueMembership,
        snapshot: &WeekSnapshot,
        reported_week: u64,
        net_worth_override: Option<i64>,
        external_override: Option<i64>,
        now_ms: i64,
    ) -> (LeagueRow, bool) {
        let profile = self.profile(&membership.profile_id);
        let name = profile.map_or_else(|| membership.profile_id.clone(), |p| p.name.clone());
        let end_net_worth = net_worth_override
            .unwrap_or_else(|| self.league_profile_net_worth_cents(&membership.profile_id));
        let end_external = external_override
            .unwrap_or_else(|| self.league_profile_external_inflows_cents(&membership.profile_id));
        let delta = end_net_worth.saturating_sub(snapshot.net_worth_cents);
        let external_inflows = end_external
            .saturating_sub(snapshot.external_inflow_cents)
            .max(0);
        let score = league_score_cents(delta, external_inflows);
        let threshold = i64::from(self.rules.leagues.inactivity_action_threshold.max(1));
        let digest_now = self.league_activity_digest(&membership.profile_id);
        let actions = i64::try_from(snapshot.activity_actions)
            .unwrap_or(i64::MAX)
            .saturating_add(i64::from(digest_now != snapshot.stat_digest));
        let active = actions >= threshold;
        let liquidation = crate::valuation::mul_div_sat(end_net_worth, 10_000, 1).max(0);
        let liquidation = self
            .league_liquidation_value_proxy_cents(&membership.profile_id)
            .max(if net_worth_override.is_some() {
                liquidation.min(end_net_worth)
            } else {
                0
            });
        let drawdown_bps = if snapshot.peak_net_worth_cents > 0 {
            let low = snapshot
                .low_net_worth_cents
                .min(end_net_worth)
                .min(snapshot.peak_net_worth_cents);
            crate::valuation::mul_div_sat(
                snapshot.peak_net_worth_cents.saturating_sub(low).max(0),
                10_000,
                snapshot.peak_net_worth_cents,
            )
            .clamp(0, 100_000)
        } else {
            0
        };
        let row = LeagueRow {
            participant_id: membership.profile_id.clone(),
            participant_type: "profile".to_string(),
            name,
            division_id: membership.division_id.clone(),
            rank: 0,
            status: if active { "active" } else { "inactive" }.to_string(),
            score_cents: score,
            delta_net_worth_cents: delta,
            external_inflows_cents: external_inflows,
            liquidation_value_cents: liquidation,
            drawdown_bps,
            actions: u32::try_from(actions.max(0)).unwrap_or(u32::MAX),
            achieved_at_ms: membership.joined_at_ms,
            start_net_worth_cents: snapshot.net_worth_cents,
            end_net_worth_cents: end_net_worth,
            rival: false,
        };
        let _ = (reported_week, now_ms);
        (row, active)
    }

    pub(super) fn sort_rows(rows: &mut [LeagueRow]) {
        rows.sort_by(|a, b| {
            let a_active = a.status == "active";
            let b_active = b.status == "active";
            b_active
                .cmp(&a_active)
                .then_with(|| b.score_cents.cmp(&a.score_cents))
                .then_with(|| b.liquidation_value_cents.cmp(&a.liquidation_value_cents))
                .then_with(|| a.drawdown_bps.cmp(&b.drawdown_bps))
                .then_with(|| a.achieved_at_ms.cmp(&b.achieved_at_ms))
                .then_with(|| a.participant_id.cmp(&b.participant_id))
        });
        for (index, row) in rows.iter_mut().enumerate() {
            row.rank = u32::try_from(index + 1).unwrap_or(u32::MAX);
        }
    }
}
