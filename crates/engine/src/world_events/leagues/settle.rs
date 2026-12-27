//! Weekly league settlement, current tables and season awards.

use std::collections::BTreeMap;

use super::super::state::{
    DivisionWeekResult, GazetteLeagueRow, GazetteLeagueTable, LeagueMembership, LeagueRow,
    LeagueSeasonRecord, LeagueTrophy, LeagueWeekRecord, SeasonChampion, SeasonStandingRow,
    WeekSnapshot,
};
use super::{
    LEAGUE_WEEK_MS, MAX_LEAGUE_SEASONS_STORED, MAX_LEAGUE_WEEKS_STORED, MAX_TROPHIES_PER_PROFILE,
};
use crate::world::World;

impl World {
    /// Pure provisional tables for the current/unsettled week (Gazette preview
    /// and `GET /api/league`). Never mutates state.
    #[must_use]
    pub fn league_current_tables(&self, week: u64, now_ms: i64) -> Vec<GazetteLeagueTable> {
        let mut by_division: BTreeMap<String, Vec<LeagueRow>> = BTreeMap::new();
        for membership in self.leagues.league.memberships.values() {
            let snapshot = membership
                .current
                .clone()
                .filter(|snapshot| snapshot.week_index == week)
                .unwrap_or_else(|| self.league_snapshot(&membership.profile_id, week, now_ms));
            let (row, _) = self.profile_week_row(membership, &snapshot, week, None, None, now_ms);
            by_division
                .entry(membership.division_id.clone())
                .or_default()
                .push(row);
        }
        let divisions = self.sorted_divisions();
        let mut tables = Vec::new();
        for (division_id, order) in divisions {
            let members: Vec<String> = by_division
                .get(&division_id)
                .map(|rows| rows.iter().map(|row| row.participant_id.clone()).collect())
                .unwrap_or_default();
            let mut rows = by_division.remove(&division_id).unwrap_or_default();
            let bots = self.bot_cohort_rows(&division_id, order, week, &members, now_ms);
            rows.extend(bots.into_iter().map(|bot| bot.row));
            Self::sort_rows(&mut rows);
            let meta = self.division_meta_view(&division_id);
            tables.push(GazetteLeagueTable {
                division_id: division_id.clone(),
                division_name: meta.name,
                rows: rows
                    .into_iter()
                    .map(|row| GazetteLeagueRow {
                        rank: row.rank,
                        participant_id: row.participant_id,
                        participant_type: row.participant_type,
                        name: row.name,
                        status: row.status.clone(),
                        score_cents: row.score_cents,
                        delta_net_worth_cents: row.delta_net_worth_cents,
                        status_note: if row.status == "inactive" {
                            "Inactive".to_string()
                        } else {
                            "Active".to_string()
                        },
                    })
                    .collect(),
            });
        }
        tables
    }

    /// Gazette league tables for a reported week: settled rows when available,
    /// otherwise the pure provisional table.
    #[must_use]
    pub fn league_gazette_tables(
        &self,
        reported_week: u64,
        now_ms: i64,
    ) -> Vec<GazetteLeagueTable> {
        if let Some(record) = self.leagues.league.weeks.get(&reported_week) {
            let mut tables = Vec::new();
            for division in self.sorted_divisions() {
                let (division_id, _) = division;
                let Some(result) = record.divisions.get(&division_id) else {
                    continue;
                };
                let meta = self.division_meta_view(&division_id);
                tables.push(GazetteLeagueTable {
                    division_id: division_id.clone(),
                    division_name: meta.name,
                    rows: result
                        .rows
                        .iter()
                        .map(|row| {
                            let note = if result.promotions.contains(&row.participant_id) {
                                "Promoted".to_string()
                            } else if result.demotions.contains(&row.participant_id) {
                                "Demoted".to_string()
                            } else if row.status == "inactive" {
                                "Inactive".to_string()
                            } else {
                                "Active".to_string()
                            };
                            GazetteLeagueRow {
                                rank: row.rank,
                                participant_id: row.participant_id.clone(),
                                participant_type: row.participant_type.clone(),
                                name: row.name.clone(),
                                status: row.status.clone(),
                                score_cents: row.score_cents,
                                delta_net_worth_cents: row.delta_net_worth_cents,
                                status_note: note,
                            }
                        })
                        .collect(),
                });
            }
            return tables;
        }
        self.league_current_tables(reported_week, now_ms)
    }

    /// Settles the weekly league for `reported_week`. Idempotent: returns
    /// `None` when that week was already settled (no duplicate rewards).
    #[allow(clippy::too_many_lines)]
    pub fn league_settle_week(
        &mut self,
        reported_week: u64,
        now_ms: i64,
    ) -> Option<LeagueWeekRecord> {
        if self.leagues.league.weeks.contains_key(&reported_week) {
            return None;
        }
        self.league_settle_week_with_values(reported_week, now_ms, None, None)
    }

    /// Settlement with optional explicit net-worth/external-inflow maps. Used
    /// by Task 11 (and R4 tests) to pass credit-aware values while the default
    /// path uses `profile.net_worth_cents()` / `external_inflow_cents`.
    #[allow(clippy::too_many_lines)]
    pub fn league_settle_week_with_values(
        &mut self,
        reported_week: u64,
        now_ms: i64,
        net_worth_overrides: Option<&BTreeMap<String, i64>>,
        external_overrides: Option<&BTreeMap<String, i64>>,
    ) -> Option<LeagueWeekRecord> {
        if self.leagues.league.weeks.contains_key(&reported_week) {
            return None;
        }
        let season_weeks = u64::from(self.season_weeks());
        let season_index = reported_week / season_weeks.max(1);
        let memberships: Vec<LeagueMembership> =
            self.leagues.league.memberships.values().cloned().collect();
        if memberships.is_empty() && reported_week > 0 {
            // Still record an empty settled week so repeated calls are idempotent.
            let record = LeagueWeekRecord {
                week_index: reported_week,
                season_index,
                settled_at_ms: now_ms,
                divisions: BTreeMap::new(),
            };
            self.leagues
                .league
                .weeks
                .insert(reported_week, record.clone());
            return Some(record);
        }
        let divisions = self.sorted_divisions();
        let max_order = divisions.iter().map(|(_, order)| *order).max().unwrap_or(1);
        let mut results: BTreeMap<String, DivisionWeekResult> = BTreeMap::new();
        let mut new_divisions: BTreeMap<String, String> = BTreeMap::new();
        for (division_id, order) in &divisions {
            let division_members: Vec<&LeagueMembership> = memberships
                .iter()
                .filter(|membership| &membership.division_id == division_id)
                .collect();
            let member_ids: Vec<String> = division_members
                .iter()
                .map(|membership| membership.profile_id.clone())
                .collect();
            let mut rows: Vec<LeagueRow> = Vec::new();
            for membership in &division_members {
                let snapshot = membership
                    .current
                    .clone()
                    .filter(|snapshot| snapshot.week_index <= reported_week)
                    .unwrap_or_else(|| {
                        self.league_snapshot(&membership.profile_id, reported_week, now_ms)
                    });
                let net_override =
                    net_worth_overrides.and_then(|map| map.get(&membership.profile_id).copied());
                let ext_override =
                    external_overrides.and_then(|map| map.get(&membership.profile_id).copied());
                let (row, _) = self.profile_week_row(
                    membership,
                    &snapshot,
                    reported_week,
                    net_override,
                    ext_override,
                    now_ms,
                );
                rows.push(row);
            }
            let bots =
                self.bot_cohort_rows(division_id, *order, reported_week, &member_ids, now_ms);
            rows.extend(bots.into_iter().map(|bot| bot.row));
            Self::sort_rows(&mut rows);
            let active_total = rows.iter().filter(|row| row.status == "active").count();
            let top_count = usize::try_from(
                (i64::try_from(active_total).unwrap_or(0)
                    * i64::from(self.rules.leagues.promote_ratio_bps)
                    + 9_999)
                    / 10_000,
            )
            .unwrap_or(0)
            .min(active_total);
            let mut demote_count = usize::try_from(
                i64::try_from(active_total).unwrap_or(0)
                    * i64::from(self.rules.leagues.demote_ratio_bps)
                    / 10_000,
            )
            .unwrap_or(0);
            if *order <= 1 {
                demote_count = 0;
            }
            demote_count = demote_count.min(active_total.saturating_sub(top_count));
            let mut promotions = Vec::new();
            let mut demotions = Vec::new();
            let mut top_reward_ids = Vec::new();
            let active_rows: Vec<&LeagueRow> =
                rows.iter().filter(|row| row.status == "active").collect();
            for (idx, row) in active_rows.iter().enumerate() {
                let rank_pos = idx + 1;
                if rank_pos <= top_count && row.participant_type == "profile" {
                    top_reward_ids.push(row.participant_id.clone());
                }
                if rank_pos <= top_count && *order < max_order && row.participant_type == "profile"
                {
                    promotions.push(row.participant_id.clone());
                }
                if rank_pos > active_total.saturating_sub(demote_count)
                    && row.participant_type == "profile"
                {
                    demotions.push(row.participant_id.clone());
                }
            }
            // Assign next-week divisions.
            if let Some(higher) = self.division_by_order(order + 1) {
                for id in &promotions {
                    new_divisions.insert(id.clone(), higher.clone());
                }
            }
            if let Some(lower) = self.division_by_order(order.saturating_sub(1)) {
                for id in &demotions {
                    new_divisions.insert(id.clone(), lower.clone());
                }
            }
            results.insert(
                division_id.clone(),
                DivisionWeekResult {
                    division_id: division_id.clone(),
                    rows,
                    promotions,
                    demotions,
                    top_reward_ids,
                },
            );
        }
        let record = LeagueWeekRecord {
            week_index: reported_week,
            season_index,
            settled_at_ms: now_ms,
            divisions: results,
        };
        self.leagues
            .league
            .weeks
            .insert(reported_week, record.clone());
        if self.leagues.league.weeks.len() > MAX_LEAGUE_WEEKS_STORED {
            let mut weeks: Vec<u64> = self.leagues.league.weeks.keys().copied().collect();
            weeks.sort_unstable();
            let remove_count = weeks.len() - MAX_LEAGUE_WEEKS_STORED;
            for week in weeks.into_iter().take(remove_count) {
                self.leagues.league.weeks.remove(&week);
            }
        }
        // Move memberships to next week's snapshot (applying promotion/demotion).
        let next_week = reported_week.saturating_add(1);
        let next_snapshot_at = i64::try_from(next_week)
            .unwrap_or(0)
            .saturating_mul(LEAGUE_WEEK_MS)
            .max(now_ms);
        let membership_ids: Vec<String> = self.leagues.league.memberships.keys().cloned().collect();
        let next_snapshots: BTreeMap<String, WeekSnapshot> = membership_ids
            .into_iter()
            .map(|profile_id| {
                let snapshot = self.league_snapshot(&profile_id, next_week, next_snapshot_at);
                (profile_id, snapshot)
            })
            .collect();
        for (profile_id, membership) in &mut self.leagues.league.memberships {
            if let Some(new_division) = new_divisions.get(profile_id) {
                membership.division_id.clone_from(new_division);
            }
            membership.season_index = next_week / season_weeks.max(1);
            if let Some(snapshot) = next_snapshots.get(profile_id) {
                membership.current = Some(snapshot.clone());
            }
        }
        // Update season standings and awards once.
        self.league_record_season_week(reported_week, now_ms);
        self.revision = self.revision.saturating_add(1);
        Some(record)
    }

    #[allow(clippy::too_many_lines)]
    fn league_record_season_week(&mut self, reported_week: u64, now_ms: i64) {
        let season_weeks = u64::from(self.season_weeks());
        let season_index = reported_week / season_weeks.max(1);
        let start_week = season_index.saturating_mul(season_weeks.max(1));
        let end_week = start_week.saturating_add(season_weeks.max(1));
        let is_final_week = reported_week.saturating_add(1) >= end_week;
        let Some(week_record) = self.leagues.league.weeks.get(&reported_week).cloned() else {
            return;
        };
        let existing_index = self
            .leagues
            .league
            .seasons
            .iter()
            .position(|season| season.season_index == season_index);
        let season_meta = self.calendar_season_metadata(season_index);
        let mut season = existing_index.map_or_else(
            || LeagueSeasonRecord {
                season_index,
                start_week,
                end_week,
                title: season_meta.title.clone(),
                rotation: season_meta.rotation.clone(),
                theme: season_meta.theme.clone(),
                campaign: season_meta.campaign.clone(),
                ..LeagueSeasonRecord::default()
            },
            |idx| self.leagues.league.seasons[idx].clone(),
        );
        if season.title.is_empty() {
            season.title.clone_from(&season_meta.title);
        }
        if season.rotation.is_empty() {
            season.rotation.clone_from(&season_meta.rotation);
        }
        if season.theme.is_empty() {
            season.theme.clone_from(&season_meta.theme);
        }
        if season.campaign.is_empty() {
            season.campaign.clone_from(&season_meta.campaign);
        }
        if season.weeks_counted.contains(&reported_week) {
            return;
        }
        season.weeks_counted.push(reported_week);
        for (division_id, result) in &week_record.divisions {
            let standings = season.standings.entry(division_id.clone()).or_default();
            for row in &result.rows {
                if row.status != "active" {
                    continue;
                }
                let entry = standings.iter_mut().find(|entry| {
                    entry.participant_id == row.participant_id
                        && entry.participant_type == row.participant_type
                });
                if let Some(entry) = entry {
                    entry.points_cents = entry.points_cents.saturating_add(row.score_cents);
                    entry.weeks_played = entry.weeks_played.saturating_add(1);
                    entry.best_rank = entry.best_rank.min(row.rank);
                    entry.active = true;
                } else {
                    standings.push(SeasonStandingRow {
                        participant_id: row.participant_id.clone(),
                        participant_type: row.participant_type.clone(),
                        name: row.name.clone(),
                        division_id: division_id.clone(),
                        points_cents: row.score_cents,
                        weeks_played: 1,
                        best_rank: row.rank,
                        active: true,
                    });
                }
            }
            standings.sort_by(|a, b| {
                b.points_cents
                    .cmp(&a.points_cents)
                    .then_with(|| a.best_rank.cmp(&b.best_rank))
                    .then_with(|| a.participant_id.cmp(&b.participant_id))
            });
        }
        if is_final_week && !season.completed && !season.rewards_granted {
            season.completed = true;
            season.completed_at_ms = Some(now_ms);
            let mut champions = BTreeMap::new();
            for (division_id, standings) in &season.standings {
                if let Some(champion) = standings.first() {
                    champions.insert(
                        division_id.clone(),
                        SeasonChampion {
                            division_id: division_id.clone(),
                            profile_id: (champion.participant_type == "profile")
                                .then(|| champion.participant_id.clone()),
                            bot_id: (champion.participant_type == "bot")
                                .then(|| champion.participant_id.clone()),
                            name: champion.name.clone(),
                            points_cents: champion.points_cents,
                        },
                    );
                    let title = format!("{} Season Champion", division_id.replace('_', " "));
                    self.leagues
                        .league
                        .trophies
                        .entry(champion.participant_id.clone())
                        .or_default()
                        .push(LeagueTrophy {
                            season_index,
                            division_id: division_id.clone(),
                            title: title.clone(),
                            awarded_at_ms: now_ms,
                            season_title: season.title.clone(),
                        });
                    if let Some(trophies) = self
                        .leagues
                        .league
                        .trophies
                        .get_mut(&champion.participant_id)
                        && trophies.len() > MAX_TROPHIES_PER_PROFILE
                    {
                        let overflow = trophies.len() - MAX_TROPHIES_PER_PROFILE;
                        trophies.drain(0..overflow);
                    }
                }
            }
            if let Some(champion) = champions
                .get("vault_elite")
                .and_then(|champion| champion.profile_id.clone())
            {
                let _ = self.award_title(&champion, "title_vault_champion", now_ms);
            }
            season.champions = champions;
            season.rewards_granted = true;
        }
        if let Some(idx) = existing_index {
            self.leagues.league.seasons[idx] = season;
        } else {
            self.leagues.league.seasons.push(season);
        }
        self.leagues
            .league
            .seasons
            .sort_by_key(|season| season.season_index);
        if self.leagues.league.seasons.len() > MAX_LEAGUE_SEASONS_STORED {
            let overflow = self.leagues.league.seasons.len() - MAX_LEAGUE_SEASONS_STORED;
            self.leagues.league.seasons.drain(0..overflow);
        }
    }

    /// Hook invoked at week boundary after settlement to maintain seasons.
    pub fn league_on_week_boundary_after_settle(&mut self, reported_week: u64, now_ms: i64) {
        self.league_record_season_week(reported_week, now_ms);
    }
}
