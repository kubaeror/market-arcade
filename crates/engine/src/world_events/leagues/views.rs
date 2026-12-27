//! League views and combined leaderboard.

use super::{LEAGUE_WEEK_MS, league_score_cents};
use super::{
    LeaderboardItem, LeaderboardResponse, LeagueLiveRow, LeagueMembershipView, LeagueView,
};
use crate::progression::time::{week_index, week_start_ms};
use crate::world::World;

impl World {
    /// Public league view; pure read (no mutation). `profile_id` adds
    /// membership, live row and trophies when present.
    #[must_use]
    #[allow(clippy::too_many_lines)]
    pub fn league_view(&self, profile_id: Option<&str>, now_ms: i64) -> LeagueView {
        let current_week = week_index(now_ms);
        let season_weeks = u64::from(self.season_weeks());
        let season_index = current_week / season_weeks.max(1);
        let season_week = current_week % season_weeks.max(1);
        let season_end = season_start_ms(current_week, season_weeks).saturating_add(
            i64::try_from(season_weeks)
                .unwrap_or(1)
                .saturating_mul(LEAGUE_WEEK_MS),
        );
        let divisions = self
            .sorted_divisions()
            .into_iter()
            .map(|(id, _)| self.division_meta_view(&id))
            .collect();
        let current_tables = self.league_current_tables(current_week, now_ms);
        let last_settled_week = self
            .leagues
            .league
            .weeks
            .iter()
            .filter(|(week, _)| **week < current_week)
            .max_by_key(|(week, _)| **week)
            .map(|(_, record)| record.clone());
        let mut membership_view = None;
        let mut trophies = Vec::new();
        if let Some(profile_id) = profile_id
            && let Some(membership) = self.leagues.league.memberships.get(profile_id)
        {
            let meta = self.division_meta_view(&membership.division_id);
            let snapshot = membership.current.clone();
            let row = snapshot.as_ref().and_then(|snapshot| {
                if snapshot.week_index == current_week {
                    let (row, _) = self.profile_week_row(
                        membership,
                        snapshot,
                        current_week,
                        None,
                        None,
                        now_ms,
                    );
                    Some(LeagueLiveRow {
                        participant_id: row.participant_id,
                        participant_type: row.participant_type,
                        name: row.name,
                        status: row.status,
                        score_cents: row.score_cents,
                        delta_net_worth_cents: row.delta_net_worth_cents,
                        external_inflows_cents: row.external_inflows_cents,
                        liquidation_value_cents: row.liquidation_value_cents,
                        drawdown_bps: row.drawdown_bps,
                        actions: row.actions,
                        rank: 0,
                        rival: false,
                    })
                } else {
                    None
                }
            });
            membership_view = Some(LeagueMembershipView {
                profile_id: membership.profile_id.clone(),
                division_id: membership.division_id.clone(),
                division_name: meta.name,
                division_color: meta.color,
                season_index: membership.season_index,
                season_week,
                joined_week: membership.joined_week,
                joined_at_ms: membership.joined_at_ms,
                current_snapshot: snapshot,
                current_row: row,
            });
            trophies = self
                .leagues
                .league
                .trophies
                .get(profile_id)
                .cloned()
                .unwrap_or_default();
        }
        let current_season_record = self
            .leagues
            .league
            .seasons
            .iter()
            .find(|record| record.season_index == season_index);
        let current_season = self.league_season_narrative(season_index, current_season_record);
        let mut season_narratives: Vec<super::super::calendar::SeasonNarrativeView> = self
            .leagues
            .league
            .seasons
            .iter()
            .map(|record| self.league_season_narrative(record.season_index, Some(record)))
            .collect();
        if season_narratives.len() > super::MAX_LEAGUE_SEASONS_STORED {
            let overflow = season_narratives.len() - super::MAX_LEAGUE_SEASONS_STORED;
            season_narratives.drain(0..overflow);
        }
        LeagueView {
            season_weeks: self.season_weeks(),
            season_index,
            season_week,
            weeks_remaining_in_season: season_weeks.saturating_sub(season_week),
            current_week_index: current_week,
            week_start_ms: week_start_ms(now_ms),
            week_ends_at_ms: week_start_ms(now_ms).saturating_add(LEAGUE_WEEK_MS),
            season_ends_at_ms: season_end,
            divisions,
            membership: membership_view,
            current_tables,
            last_settled_week,
            seasons: self.leagues.league.seasons.clone(),
            trophies,
            current_season,
            season_narratives,
            joined: profile_id.is_some_and(|id| self.leagues.league.memberships.contains_key(id)),
        }
    }

    /// Combined profiles + bots leaderboard sorted by net worth.
    #[must_use]
    #[allow(clippy::too_many_lines)]
    pub fn leaderboard(
        &self,
        participant_type: Option<&str>,
        division: Option<&str>,
    ) -> LeaderboardResponse {
        let current_week = week_index(self.world_time_ms);
        let mut items = Vec::new();
        let mut profiles_count = 0usize;
        let mut bots_count = 0usize;
        if participant_type != Some("bots") {
            for profile in &self.profiles {
                if profile.retired {
                    continue;
                }
                let membership = self.leagues.league.memberships.get(&profile.id);
                if let Some(division_filter) = division
                    && membership.is_none_or(|m| m.division_id != division_filter)
                {
                    continue;
                }
                let (change_7d, week_score) = membership.map_or((None, None), |membership| {
                    let snapshot = membership.current.as_ref();
                    let change = snapshot.map(|snapshot| {
                        self.league_profile_net_worth_cents(&profile.id)
                            .saturating_sub(snapshot.net_worth_cents)
                    });
                    let score = snapshot.map(|snapshot| {
                        let delta = self
                            .league_profile_net_worth_cents(&profile.id)
                            .saturating_sub(snapshot.net_worth_cents);
                        let external = self
                            .league_profile_external_inflows_cents(&profile.id)
                            .saturating_sub(snapshot.external_inflow_cents)
                            .max(0);
                        league_score_cents(delta, external)
                    });
                    (change, score)
                });
                let live_financials = self.agent_financials(&profile.id).unwrap_or_default();
                let live_net_worth = self
                    .live_profile_net_worth_cents(&profile.id)
                    .unwrap_or_else(|| profile.net_worth_cents());
                profiles_count += 1;
                items.push(LeaderboardItem {
                    rank: 0,
                    participant_id: profile.id.clone(),
                    participant_type: "profile".to_string(),
                    name: profile.name.clone(),
                    initials: profile.avatar.initials.clone(),
                    avatar_color: profile.avatar.color.clone(),
                    archetype: None,
                    difficulty: Some(profile.difficulty.as_str().to_string()),
                    division_id: membership.map(|m| m.division_id.clone()),
                    titles: profile.titles.clone(),
                    net_worth_cents: live_net_worth,
                    change_7d_cents: change_7d,
                    week_score_cents: week_score,
                    external_inflow_cents: profile.external_inflow_cents,
                    realized_pnl_cents: live_financials.realized_pnl_cents,
                    unrealized_pnl_cents: live_financials.unrealized_pnl_cents,
                    fees_cents: live_financials.fees_cents,
                    status: if profile.retired {
                        "retired".to_string()
                    } else {
                        "active".to_string()
                    },
                });
            }
        }
        if participant_type != Some("profiles") {
            let firms = self.active_firm_profiles();
            for firm in &firms {
                let live_bot = self
                    .bots
                    .bots
                    .get(&firm.id)
                    .filter(|bot| bot.is_active())
                    .and_then(|bot| {
                        self.firm_actor_id(&firm.id)
                            .map(|actor_id| (actor_id, bot.external_inflow_cents))
                    });
                let (net_worth, external_inflow_cents, financials) = if let Some((actor_id, ext)) =
                    live_bot.as_ref()
                {
                    if let Some(fin) = self.agent_financials(actor_id) {
                        (fin.net_worth_cents, *ext, Some(fin))
                    } else {
                        let net_worth = if let Some(snapshot) =
                            self.leagues.league.bot_snapshots.get(&firm.id)
                        {
                            snapshot.net_worth_cents
                        } else {
                            let multiplier = self.bot_difficulty_multiplier_micro(firm);
                            crate::valuation::mul_div_sat(
                                self.bot_synthetic_net_worth(firm).max(1),
                                multiplier,
                                1_000_000,
                            )
                            .max(1)
                        };
                        (net_worth, *ext, None)
                    }
                } else {
                    let net_worth =
                        if let Some(snapshot) = self.leagues.league.bot_snapshots.get(&firm.id) {
                            snapshot.net_worth_cents
                        } else {
                            let multiplier = self.bot_difficulty_multiplier_micro(firm);
                            crate::valuation::mul_div_sat(
                                self.bot_synthetic_net_worth(firm).max(1),
                                multiplier,
                                1_000_000,
                            )
                            .max(1)
                        };
                    (net_worth, 0, None)
                };
                let division_id =
                    self.sorted_divisions()
                        .into_iter()
                        .find_map(|(division_id, order)| {
                            let target_tier = match order {
                                1 | 2 => 1,
                                3 => 2,
                                4 => 3,
                                _ => 4,
                            };
                            (firm.capital_tier.abs_diff(target_tier) <= 1).then_some(division_id)
                        });
                if let Some(division_filter) = division
                    && division_id.as_deref() != Some(division_filter)
                {
                    continue;
                }
                let week_score = self
                    .leagues
                    .league
                    .bot_week_results
                    .get(&format!("{current_week}:{}", firm.id))
                    .map(|result| result.score_cents)
                    .or_else(|| {
                        let key_prev = format!("{}:{}", current_week.saturating_sub(1), firm.id);
                        self.leagues
                            .league
                            .bot_week_results
                            .get(&key_prev)
                            .map(|result| result.score_cents)
                    });
                bots_count += 1;
                items.push(LeaderboardItem {
                    rank: 0,
                    participant_id: firm.id.clone(),
                    participant_type: "bot".to_string(),
                    name: firm.name.clone(),
                    initials: firm.initials.clone(),
                    avatar_color: firm.avatar_color.clone(),
                    archetype: Some(firm.archetype.clone()),
                    difficulty: None,
                    division_id,
                    titles: Vec::new(),
                    net_worth_cents: net_worth,
                    change_7d_cents: None,
                    week_score_cents: week_score,
                    external_inflow_cents,
                    realized_pnl_cents: financials.map_or(0, |f| f.realized_pnl_cents),
                    unrealized_pnl_cents: financials.map_or(0, |f| f.unrealized_pnl_cents),
                    fees_cents: financials.map_or(0, |f| f.fees_cents),
                    status: self.firm_status(&firm.id).map_or_else(
                        || "active".to_string(),
                        |status| status.as_str().to_string(),
                    ),
                });
            }
        }
        items.sort_by(|a, b| {
            b.net_worth_cents
                .cmp(&a.net_worth_cents)
                .then_with(|| a.participant_type.cmp(&b.participant_type))
                .then_with(|| a.participant_id.cmp(&b.participant_id))
        });
        for (index, item) in items.iter_mut().enumerate() {
            item.rank = u32::try_from(index + 1).unwrap_or(u32::MAX);
        }
        let total = items.len();
        LeaderboardResponse {
            items,
            total,
            profiles_count,
            bots_count,
        }
    }
}

fn season_start_ms(current_week: u64, season_weeks: u64) -> i64 {
    let season_start_week = current_week / season_weeks.max(1) * season_weeks.max(1);
    i64::try_from(season_start_week)
        .unwrap_or(0)
        .saturating_mul(LEAGUE_WEEK_MS)
}
