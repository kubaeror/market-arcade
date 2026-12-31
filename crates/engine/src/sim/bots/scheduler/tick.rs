use std::collections::{BTreeMap, BTreeSet};

use super::super::{BotFirm, SchedulerStep, archetype_cadence, fnv1a_local};
use super::opportunities::{BotOpportunityQueues, BotOpportunityScanStats};
use super::state::{BotActionOutcome, BotSchedulerTickStats, BotVenue};
use crate::sim::{SpeedSemantics, TickStagePhase};
use crate::valuation::mul_div_sat;
use crate::world::World;

impl World {
    fn execute_primary_action(
        &mut self,
        firm: &BotFirm,
        hot: &[String],
        _tick_index: u64,
        now_ms: i64,
    ) -> BotActionOutcome {
        let revision_before = self.revision;
        match firm.archetype.as_str() {
            "market_maker" => self.bot_market_maker(firm, hot, now_ms),
            "flipper" => self.bot_flipper(firm, hot, now_ms),
            "sniper" => self.bot_sniper(firm, hot, now_ms),
            "collector_fund" => self.bot_collector(firm, hot, now_ms),
            "whale" => self.bot_whale(firm, hot, now_ms),
            "casual_cohort" => self.bot_casual(firm, hot, now_ms),
            "unboxer_alchemist" => self.bot_unboxer(firm, hot, now_ms),
            "analyst" => self.bot_analyst(firm, now_ms),
            _ => return BotActionOutcome::Skipped,
        }
        if self.revision == revision_before {
            BotActionOutcome::Skipped
        } else {
            BotActionOutcome::Success
        }
    }

    fn execute_secondary_action(
        &mut self,
        firm: &BotFirm,
        venue: BotVenue,
        opp: &BotOpportunityQueues,
        tick_index: u64,
        now_ms: i64,
    ) -> BotActionOutcome {
        match venue {
            BotVenue::Vault => self.bot_vault_venue_action(firm, opp, tick_index, now_ms),
            BotVenue::Exchange => self.bot_exchange_venue_action(firm, opp, tick_index, now_ms),
            BotVenue::Otc => self.bot_otc_venue_action(firm, opp, tick_index, now_ms),
            BotVenue::Quiet => self.bot_quiet_venue_action(firm, opp, tick_index, now_ms),
            BotVenue::Wanted => self.bot_wanted_venue_action(firm, opp, tick_index, now_ms),
            BotVenue::Lots => self.bot_lots_venue_action(firm, opp, tick_index, now_ms),
            BotVenue::Predictions => {
                self.bot_prediction_venue_action(firm, opp, tick_index, now_ms)
            }
            BotVenue::Circle => self.bot_circle_venue_action(firm, now_ms),
            BotVenue::Games => self.bot_games_venue_action(firm, tick_index, now_ms),
            BotVenue::Armory => {
                if self.bot_armory_activity(&firm.id, now_ms) {
                    BotActionOutcome::Success
                } else {
                    BotActionOutcome::Skipped
                }
            }
            BotVenue::Market | BotVenue::Craft => BotActionOutcome::Skipped,
        }
    }

    /// Runs one bounded fair scheduler tick over the persistent incremental
    /// active-agent index. Called from `on_sim_bots_actions` after bot
    /// initialization, index sync, and book-cache setup. Emits pure
    /// `(SchedulerStep, TickStagePhase::Start/End, venue, archetype)` events
    /// around action execution, post-action bookkeeping and finalize. The
    /// engine performs no timing or I/O; callers may time inside their
    /// observer closure.
    #[allow(clippy::too_many_lines, clippy::too_many_arguments)]
    pub(crate) fn bot_run_scheduler_tick_observed<F>(
        &mut self,
        tick_index: u64,
        now_ms: i64,
        opp: &BotOpportunityQueues,
        scan: BotOpportunityScanStats,
        scheduler_index_rebuilds: u32,
        active_agents_scanned: u32,
        mut observer: F,
    ) where
        F: FnMut(SchedulerStep, TickStagePhase, Option<BotVenue>, &str),
    {
        if !self.bots.scheduler.index_ready {
            let scanned = self.rebuild_scheduler_agent_index(tick_index);
            // Fallback for direct callers; normal orchestration passes the
            // rebuild/scan snapshot explicitly.
            let _ = scanned;
        }
        let mut scheduler = std::mem::take(&mut self.bots.scheduler);
        let config = self.rules.simulation.scheduler.clone();
        let configured_max_total =
            usize::try_from(config.agent_actions_per_tick).unwrap_or(usize::MAX);
        let configured_max_arch =
            usize::try_from(config.max_actions_per_archetype_per_tick).unwrap_or(usize::MAX);
        let max_venue =
            usize::try_from(config.max_actions_per_venue_per_tick).unwrap_or(usize::MAX);
        let max_per_agent = usize::try_from(config.max_actions_per_agent_per_tick)
            .unwrap_or(1)
            .max(1);
        let fairness_window = config.fairness_window_ticks.max(1);
        let window_usize = usize::try_from(fairness_window)
            .unwrap_or(usize::MAX)
            .max(1);
        let active_count = scheduler.active_count();
        let speed = self.market_active_speed();
        let semantics = SpeedSemantics::from_config(&self.rules.simulation.volatility);
        let scheduler_budget_bps = semantics.scheduler_action_budget_bps(speed);
        let calendar_view = self.calendar_activity_view(now_ms);
        let calendar_activity_multiplier_bps =
            self.calendar_activity_multiplier_from_view(&calendar_view, None, None);
        let calendar_base_multiplier = calendar_view.base_activity_multiplier_bps.max(1);
        let scaled_total = usize::try_from(
            semantics.scaled_scheduler_budget(config.agent_actions_per_tick, speed),
        )
        .unwrap_or(configured_max_total);
        let min_required_total = active_count.div_ceil(window_usize).max(1);
        let base_max_total = scaled_total
            .max(min_required_total)
            .min(configured_max_total)
            .max(1);
        let seasonal_scaled_total = usize::try_from(mul_div_sat(
            i64::try_from(scaled_total).unwrap_or(i64::MAX),
            calendar_base_multiplier,
            10_000,
        ))
        .unwrap_or(scaled_total);
        let mut effective_total = base_max_total.max(seasonal_scaled_total);
        let burst_actions_cap = calendar_view.active_burst.as_ref().map_or(0, |burst| {
            let scaled_extra = mul_div_sat(
                i64::try_from(effective_total).unwrap_or(i64::MAX),
                burst.bonus_bps,
                10_000,
            );
            let cap = usize::try_from(self.rules.simulation.calendar.max_burst_actions_per_tick)
                .unwrap_or(usize::MAX);
            usize::try_from(scaled_extra.max(0)).unwrap_or(0).min(cap)
        });
        effective_total = effective_total.saturating_add(burst_actions_cap);
        let max_total = effective_total
            .max(min_required_total)
            .min(configured_max_total)
            .max(1);
        let largest_arch = scheduler
            .active_by_archetype
            .values()
            .map(Vec::len)
            .max()
            .unwrap_or(0);
        let min_required_arch = largest_arch.div_ceil(window_usize).max(1);
        let scaled_arch = usize::try_from(
            semantics.scaled_scheduler_budget(config.max_actions_per_archetype_per_tick, speed),
        )
        .unwrap_or(configured_max_arch);
        let base_max_arch = scaled_arch
            .max(min_required_arch)
            .min(configured_max_arch)
            .max(1);
        let seasonal_max_arch = usize::try_from(mul_div_sat(
            i64::try_from(scaled_arch).unwrap_or(i64::MAX),
            calendar_base_multiplier,
            10_000,
        ))
        .unwrap_or(scaled_arch);
        let max_arch = base_max_arch
            .max(seasonal_max_arch)
            .min(configured_max_arch)
            .max(1);
        let arch_count = scheduler.active_by_archetype.len();

        let mut arch_dispatched: BTreeMap<String, usize> = BTreeMap::new();
        let mut venue_dispatched: BTreeMap<BotVenue, usize> = BTreeMap::new();
        let mut selected_counts: BTreeMap<String, usize> = BTreeMap::new();
        let mut used_venues: BTreeMap<String, BTreeSet<BotVenue>> = BTreeMap::new();
        let mut extra_exhausted: BTreeSet<String> = BTreeSet::new();
        let mut rival_checked: BTreeSet<String> = BTreeSet::new();
        let mut stats = BotSchedulerTickStats {
            order_book_skus_visited: scan.book_skus_visited,
            opportunity_entries_scanned: scan.entries_scanned,
            quiet_inventory_items_visited: scan.quiet_inventory_items_visited,
            fairness_window_ticks: config.fairness_window_ticks,
            max_actions_per_agent_per_tick: config.max_actions_per_agent_per_tick,
            tick_deadline_ms: config.tick_deadline_ms,
            scheduler_budget_bps,
            calendar_activity_multiplier_bps,
            calendar_season_index: calendar_view.season_index,
            calendar_burst_active: calendar_view.active_burst.is_some(),
            calendar_burst_actions_cap: u32::try_from(burst_actions_cap).unwrap_or(u32::MAX),
            calendar_extra_due_slots: 0,
            effective_actions_per_tick: u32::try_from(max_total).unwrap_or(u32::MAX),
            fairness_min_required_agents: u32::try_from(min_required_total).unwrap_or(u32::MAX),
            inactive_agents_skipped: u32::try_from(
                self.bots.bots.len().saturating_sub(active_count),
            )
            .unwrap_or(u32::MAX),
            active_agents_scanned,
            scheduler_index_rebuilds,
            scheduler_active_agents: u32::try_from(active_count).unwrap_or(u32::MAX),
            ..BotSchedulerTickStats::default()
        };
        stats.fairness_overdue_agents =
            u32::try_from(scheduler.overdue_count(tick_index, fairness_window)).unwrap_or(u32::MAX);
        let mut starved_this_tick = 0u64;
        let mut late_skips_this_tick = 0u32;
        if arch_count > 0 && max_total > 0 {
            let warmed_up = self
                .bots
                .initialized_tick
                .is_none_or(|start| tick_index >= start.saturating_add(8));
            let max_stale_checks = max_total
                .saturating_mul(4)
                .saturating_add(arch_count.saturating_mul(2))
                .saturating_add(16)
                .max(1);
            let mut total = 0usize;
            let mut stale_checks = 0usize;
            let mut overdue_lower: Option<(u64, String)> = None;
            while total < max_total && stale_checks < max_stale_checks {
                let Some((firm_id, archetype, via_overdue, first_seen)) = self
                    .bot_pick_scheduler_agent(
                        &mut scheduler,
                        tick_index,
                        fairness_window,
                        max_per_agent,
                        max_arch,
                        &selected_counts,
                        &arch_dispatched,
                        &extra_exhausted,
                        &mut stats,
                        &mut stale_checks,
                        max_stale_checks,
                        &mut late_skips_this_tick,
                        &mut overdue_lower,
                    )
                else {
                    break;
                };
                let Some(firm) = self.bot_firm_snapshot(&firm_id) else {
                    stale_checks = stale_checks.saturating_add(1);
                    late_skips_this_tick = late_skips_this_tick.saturating_add(1);
                    scheduler.remove_agent(&firm_id, &archetype);
                    continue;
                };
                if !firm.is_active() || self.firm_actor_is_inactive(&firm.actor_id) {
                    stale_checks = stale_checks.saturating_add(1);
                    late_skips_this_tick = late_skips_this_tick.saturating_add(1);
                    scheduler.remove_agent(&firm_id, &archetype);
                    continue;
                }
                if via_overdue
                    && let Some(queue) = scheduler.active_by_archetype.get(&archetype)
                    && let Ok(pos) =
                        queue.binary_search_by(|slot| slot.firm_id.as_str().cmp(&firm_id))
                {
                    scheduler.cursors.insert(
                        archetype.clone(),
                        u64::try_from((pos + 1) % queue.len().max(1)).unwrap_or(0),
                    );
                }
                let prior_turns = selected_counts.get(&firm_id).copied().unwrap_or(0);
                self.bot_roll_week(&firm_id, now_ms);
                self.bot_maybe_repay_credit(&firm, now_ms);

                let primary_venue = Self::primary_venue_for(&firm.archetype);
                let primary_base_due =
                    self.primary_cadence_due(&firm_id, &firm.archetype, tick_index);
                let primary_activity = self.calendar_activity_multiplier_from_view(
                    &calendar_view,
                    Some(&firm.archetype),
                    Some(primary_venue.as_str()),
                );
                let primary_extra_due = !primary_base_due
                    && self.seasonal_cadence_extra_due(
                        &firm_id,
                        primary_venue,
                        archetype_cadence(&firm.archetype),
                        tick_index,
                        primary_activity,
                    );
                let primary_due = primary_base_due || primary_extra_due;
                let primary_used = used_venues
                    .get(&firm_id)
                    .is_some_and(|venues| venues.contains(&primary_venue));
                let mut chosen_venue: Option<BotVenue> = None;
                let mut chosen_extra_due = false;
                if primary_due
                    && !primary_used
                    && venue_dispatched.get(&primary_venue).copied().unwrap_or(0) < max_venue
                {
                    chosen_venue = Some(primary_venue);
                    chosen_extra_due = primary_extra_due;
                } else if warmed_up {
                    let mut candidates: Vec<BotVenue> =
                        Self::secondary_venue_plan(&firm.archetype).to_vec();
                    if self.profile(&firm.actor_id).is_some()
                        || self.bot_game_demand_agent_eligible(&firm)
                    {
                        candidates.push(BotVenue::Games);
                    }
                    if !candidates.is_empty() {
                        let start = usize::try_from(
                            tick_index.wrapping_add(fnv1a_local(firm_id.as_bytes())),
                        )
                        .unwrap_or(0)
                            % candidates.len();
                        for step in 0..candidates.len() {
                            let venue = candidates[(start + step) % candidates.len()];
                            if used_venues
                                .get(&firm_id)
                                .is_some_and(|venues| venues.contains(&venue))
                            {
                                continue;
                            }
                            if venue_dispatched.get(&venue).copied().unwrap_or(0) >= max_venue {
                                continue;
                            }
                            let base_due = Self::venue_due(&firm_id, venue, tick_index);
                            let activity = self.calendar_activity_multiplier_from_view(
                                &calendar_view,
                                Some(&firm.archetype),
                                Some(venue.as_str()),
                            );
                            let extra_due = !base_due
                                && self.seasonal_cadence_extra_due(
                                    &firm_id,
                                    venue,
                                    Self::venue_cadence(venue),
                                    tick_index,
                                    activity,
                                );
                            if base_due || extra_due {
                                chosen_venue = Some(venue);
                                chosen_extra_due = extra_due;
                                break;
                            }
                        }
                    }
                }
                if prior_turns >= 1 && chosen_venue.is_none() {
                    // Extra per-agent slots are only consumed when another
                    // due venue is actually available; otherwise mark the
                    // agent exhausted for the remainder of this tick.
                    extra_exhausted.insert(firm_id.clone());
                    stale_checks = stale_checks.saturating_add(1);
                    continue;
                }

                let outcome = if let Some(venue) = chosen_venue {
                    *venue_dispatched.entry(venue).or_insert(0) += 1;
                    used_venues
                        .entry(firm_id.clone())
                        .or_default()
                        .insert(venue);
                    if chosen_extra_due {
                        stats.calendar_extra_due_slots =
                            stats.calendar_extra_due_slots.saturating_add(1);
                    }
                    stats
                        .venue_actions
                        .entry(venue.as_str().to_string())
                        .and_modify(|count| *count = count.saturating_add(1))
                        .or_insert(1);
                    observer(
                        SchedulerStep::ExecuteAction,
                        TickStagePhase::Start,
                        Some(venue),
                        &firm.archetype,
                    );
                    let outcome = if venue == primary_venue && primary_due {
                        self.execute_primary_action(&firm, &opp.hot_skus, tick_index, now_ms)
                    } else {
                        self.execute_secondary_action(&firm, venue, opp, tick_index, now_ms)
                    };
                    observer(
                        SchedulerStep::ExecuteAction,
                        TickStagePhase::End,
                        Some(venue),
                        &firm.archetype,
                    );
                    scheduler
                        .metrics
                        .record(venue, &firm.archetype, outcome, &firm.actor_id);
                    outcome
                } else if primary_due {
                    starved_this_tick = starved_this_tick.saturating_add(1);
                    BotActionOutcome::Starved
                } else {
                    BotActionOutcome::Skipped
                };
                if chosen_venue.is_none() {
                    scheduler.metrics.record(
                        primary_venue,
                        &firm.archetype,
                        outcome,
                        &firm.actor_id,
                    );
                }
                observer(
                    SchedulerStep::PostAction,
                    TickStagePhase::Start,
                    chosen_venue,
                    &firm.archetype,
                );
                if outcome == BotActionOutcome::Success {
                    self.bot_note_action(&firm_id, now_ms);
                    let regime_changed = {
                        let regime = self.sim_regime_label_ref();
                        self.bots
                            .bots
                            .get(&firm_id)
                            .is_some_and(|bot| bot.memory.last_regime != regime)
                    };
                    if regime_changed {
                        let regime = self.sim_regime_label_ref().to_string();
                        if let Some(bot) = self.bots.bots.get_mut(&firm_id) {
                            bot.memory.last_regime = regime;
                        }
                    }
                }
                if rival_checked.insert(firm_id.clone()) {
                    self.bot_compete_rivals(&firm_id, now_ms);
                }
                if via_overdue {
                    stats.fairness_overdue_served = stats.fairness_overdue_served.saturating_add(1);
                }
                *arch_dispatched.entry(firm.archetype.clone()).or_insert(0) += 1;
                *selected_counts.entry(firm_id.clone()).or_insert(0) += 1;
                scheduler.mark_turn(
                    &firm_id,
                    tick_index,
                    if via_overdue { None } else { Some(first_seen) },
                );
                *stats.agent_actions.entry(firm_id.clone()).or_insert(0) += 1;
                *stats
                    .archetype_actions
                    .entry(firm.archetype.clone())
                    .or_insert(0) += 1;
                stats.total_actions = stats.total_actions.saturating_add(1);
                total = total.saturating_add(1);
                observer(
                    SchedulerStep::PostAction,
                    TickStagePhase::End,
                    chosen_venue,
                    &firm.archetype,
                );
            }
        }
        observer(SchedulerStep::Finalize, TickStagePhase::Start, None, "");
        let (violations, max_gap) = scheduler.fairness_snapshot(tick_index, fairness_window);
        stats.fairness_window_violations = violations;
        stats.fairness_max_gap_ticks = max_gap;
        stats.starvation_late_skips = late_skips_this_tick;
        stats.inactive_agents_skipped = u32::try_from(
            self.bots
                .bots
                .len()
                .saturating_sub(scheduler.active_count()),
        )
        .unwrap_or(u32::MAX);
        scheduler.counters.total_actions = scheduler
            .counters
            .total_actions
            .saturating_add(u64::from(stats.total_actions));
        scheduler.counters.starved = scheduler.counters.starved.saturating_add(starved_this_tick);
        scheduler.counters.late_skips = scheduler
            .counters
            .late_skips
            .saturating_add(u64::from(late_skips_this_tick));
        scheduler.counters.fairness_violations = scheduler
            .counters
            .fairness_violations
            .saturating_add(u64::from(violations));
        scheduler.counters.fairness_ticks = scheduler.counters.fairness_ticks.saturating_add(1);
        scheduler.counters.max_fairness_gap_ticks =
            scheduler.counters.max_fairness_gap_ticks.max(max_gap);
        scheduler.counters.agent_index_rebuilds = scheduler
            .counters
            .agent_index_rebuilds
            .saturating_add(u64::from(scheduler_index_rebuilds));
        scheduler.counters.agent_slots_visited = scheduler
            .counters
            .agent_slots_visited
            .saturating_add(u64::from(stats.scheduler_agents_visited));
        scheduler.runtime.last_tick = Some(tick_index);
        scheduler.runtime.stats = stats;
        self.bots.scheduler = scheduler;
        observer(SchedulerStep::Finalize, TickStagePhase::End, None, "");
    }
}
