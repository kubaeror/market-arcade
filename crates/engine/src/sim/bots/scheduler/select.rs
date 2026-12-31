use std::collections::{BTreeMap, BTreeSet};
use std::ops::Bound;

use super::state::{
    BotActivityMetrics, BotSchedulerCounters, BotSchedulerSlot, BotSchedulerState,
    BotSchedulerTickStats, overdue_upper_bound,
};
use crate::world::World;

impl World {
    /// Cumulative scheduler activity metrics (bounded per venue/archetype).
    #[must_use]
    pub fn bot_scheduler_metrics(&self) -> &BotActivityMetrics {
        &self.bots.scheduler.metrics
    }

    /// Last processed tick scheduler stats (transient test/future T50 hook).
    #[must_use]
    pub fn bot_scheduler_last_tick_stats(&self) -> &BotSchedulerTickStats {
        &self.bots.scheduler.runtime.stats
    }

    /// Last tick index when `firm_id` received a fair scheduler turn.
    #[must_use]
    pub fn bot_scheduler_last_turn_tick(&self, firm_id: &str) -> Option<u64> {
        self.bots.scheduler.last_turns.get(firm_id).copied()
    }

    /// Persistent per-archetype fair turn cursors (T48 extension hook).
    #[must_use]
    pub fn bot_scheduler_cursors(&self) -> &BTreeMap<String, u64> {
        &self.bots.scheduler.cursors
    }

    /// Cumulative fairness/starvation scheduler counters (T50/T58 hook).
    #[must_use]
    pub fn bot_scheduler_counters(&self) -> BotSchedulerCounters {
        self.bots.scheduler.counters
    }

    /// Active agents tracked by the persistent incremental scheduler index.
    #[must_use]
    pub fn bot_scheduler_active_count(&self) -> usize {
        self.bots.scheduler.active_count()
    }

    /// One-time full rebuild of the persistent scheduler active-agent index
    /// (world/population initialization or legacy snapshot first use). Returns
    /// the number of bot registry rows scanned.
    pub(crate) fn rebuild_scheduler_agent_index(&mut self, tick_index: u64) -> u32 {
        let mut active: BTreeMap<String, Vec<BotSchedulerSlot>> = BTreeMap::new();
        let mut unserved_order = BTreeSet::new();
        let mut turn_order = BTreeSet::new();
        let mut scanned = 0u32;
        for (firm_id, bot) in &self.bots.bots {
            scanned = scanned.saturating_add(1);
            if !bot.is_active()
                || self.firm_actor_is_inactive(&bot.actor_id)
                || self.leagues.bankrupt_firms.contains(firm_id)
            {
                continue;
            }
            let last = self.bots.scheduler.last_turns.get(firm_id).copied();
            let first_seen_tick = last.unwrap_or(tick_index);
            active
                .entry(bot.archetype.clone())
                .or_default()
                .push(BotSchedulerSlot {
                    firm_id: firm_id.clone(),
                    first_seen_tick,
                });
            if let Some(last) = last {
                turn_order.insert((last, firm_id.clone()));
            } else {
                unserved_order.insert((tick_index, firm_id.clone()));
            }
        }
        for queue in active.values_mut() {
            queue.sort_by(|a, b| a.firm_id.cmp(&b.firm_id));
        }
        let previous_cursors = std::mem::take(&mut self.bots.scheduler.cursors);
        let mut cursors = BTreeMap::new();
        for (archetype, queue) in &active {
            let len = u64::try_from(queue.len()).unwrap_or(1).max(1);
            let cursor = previous_cursors
                .get(archetype)
                .copied()
                .unwrap_or(0)
                .wrapping_rem(len);
            cursors.insert(archetype.clone(), cursor);
        }
        let scheduler = &mut self.bots.scheduler;
        scheduler.cursors = cursors;
        scheduler.active_by_archetype = active;
        scheduler.unserved_order = unserved_order;
        scheduler.turn_order = turn_order;
        scheduler.index_ready = true;
        scanned
    }

    /// Ensures the persistent scheduler index exists; legacy snapshots pay one
    /// bounded index rebuild on first use, normal ticks pay zero scans.
    pub(crate) fn ensure_scheduler_agent_index(&mut self, tick_index: u64) -> (u32, u32) {
        if self.bots.scheduler.index_ready {
            (0, 0)
        } else {
            let scanned = self.rebuild_scheduler_agent_index(tick_index);
            (1, scanned)
        }
    }

    /// Incrementally registers one active agent in the persistent index.
    pub(crate) fn scheduler_register_agent(
        &mut self,
        firm_id: &str,
        archetype: &str,
        first_seen_tick: u64,
    ) {
        if self.bots.scheduler.index_ready {
            self.bots
                .scheduler
                .register_agent(firm_id, archetype, first_seen_tick);
        }
    }

    /// Incrementally removes one agent from the persistent index/fairness sets
    /// on retire, bankruptcy, archival or rehydrated lifecycle change.
    pub(crate) fn scheduler_unregister_agent(&mut self, firm_id: &str, archetype: &str) {
        if self.bots.scheduler.index_ready {
            let _ = self.bots.scheduler.remove_agent(firm_id, archetype);
        }
    }

    #[allow(clippy::too_many_arguments, clippy::too_many_lines)]
    pub(super) fn bot_pick_scheduler_agent(
        &self,
        scheduler: &mut BotSchedulerState,
        tick_index: u64,
        fairness_window: u64,
        max_per_agent: usize,
        max_arch: usize,
        selected_counts: &BTreeMap<String, usize>,
        arch_dispatched: &BTreeMap<String, usize>,
        extra_exhausted: &BTreeSet<String>,
        stats: &mut BotSchedulerTickStats,
        stale_checks: &mut usize,
        stale_limit: usize,
        late_skips: &mut u32,
        overdue_lower: &mut Option<(u64, String)>,
    ) -> Option<(String, String, bool, u64)> {
        let max_pick_visits = scheduler
            .active_by_archetype
            .len()
            .max(1)
            .saturating_mul(8)
            .max(64);
        let mut visited_this_pick = 0usize;
        if let Some(overdue_upper) = overdue_upper_bound(tick_index, fairness_window) {
            loop {
                if *stale_checks >= stale_limit || visited_this_pick >= max_pick_visits {
                    return None;
                }
                let next = match overdue_lower.clone() {
                    Some(key) => scheduler
                        .turn_order
                        .range((
                            Bound::Excluded(key),
                            Bound::Excluded((overdue_upper, String::new())),
                        ))
                        .next()
                        .cloned(),
                    None => scheduler
                        .turn_order
                        .range(..(overdue_upper, String::new()))
                        .next()
                        .cloned(),
                };
                let Some(key) = next else {
                    break;
                };
                *overdue_lower = Some(key.clone());
                visited_this_pick = visited_this_pick.saturating_add(1);
                let firm_id = key.1.clone();
                stats.scheduler_agents_visited = stats.scheduler_agents_visited.saturating_add(1);
                let Some(bot) = self.bots.bots.get(&firm_id) else {
                    scheduler.turn_order.remove(&key);
                    *stale_checks = stale_checks.saturating_add(1);
                    *late_skips = late_skips.saturating_add(1);
                    continue;
                };
                let archetype = bot.archetype.clone();
                let active = bot.is_active()
                    && !self.firm_actor_is_inactive(&bot.actor_id)
                    && !self.leagues.bankrupt_firms.contains(&firm_id);
                if !active {
                    scheduler.remove_agent(&firm_id, &archetype);
                    *stale_checks = stale_checks.saturating_add(1);
                    *late_skips = late_skips.saturating_add(1);
                    continue;
                }
                let count = selected_counts.get(&firm_id).copied().unwrap_or(0);
                let arch_done = arch_dispatched.get(&archetype).copied().unwrap_or(0) >= max_arch;
                if count < max_per_agent && !arch_done && !extra_exhausted.contains(&firm_id) {
                    return Some((firm_id, archetype, true, key.0));
                }
                *stale_checks = stale_checks.saturating_add(1);
            }
        }
        loop {
            if *stale_checks >= stale_limit || visited_this_pick >= max_pick_visits {
                return None;
            }
            let flat_len = scheduler.flat_len_filtered(arch_dispatched, max_arch, max_per_agent);
            if flat_len == 0 {
                return None;
            }
            let start = usize::try_from(
                scheduler
                    .agent_cursor
                    .wrapping_rem(u64::try_from(flat_len).unwrap_or(1)),
            )
            .unwrap_or(0);
            let mut restart = false;
            for step in 0..flat_len {
                if *stale_checks >= stale_limit || visited_this_pick >= max_pick_visits {
                    return None;
                }
                let ordinal = (start + step) % flat_len;
                let Some((archetype, slot)) = scheduler
                    .flat_slot_at_filtered(ordinal, arch_dispatched, max_arch, max_per_agent)
                    .map(|(arch, slot)| (arch.to_string(), slot.clone()))
                else {
                    break;
                };
                let firm_id = slot.firm_id;
                let first_seen = slot.first_seen_tick;
                visited_this_pick = visited_this_pick.saturating_add(1);
                stats.scheduler_agents_visited = stats.scheduler_agents_visited.saturating_add(1);
                let Some(bot) = self.bots.bots.get(&firm_id) else {
                    scheduler.remove_agent(&firm_id, &archetype);
                    *stale_checks = stale_checks.saturating_add(1);
                    *late_skips = late_skips.saturating_add(1);
                    restart = true;
                    break;
                };
                let active = bot.is_active()
                    && !self.firm_actor_is_inactive(&bot.actor_id)
                    && !self.leagues.bankrupt_firms.contains(&firm_id);
                if !active {
                    scheduler.remove_agent(&firm_id, &archetype);
                    *stale_checks = stale_checks.saturating_add(1);
                    *late_skips = late_skips.saturating_add(1);
                    restart = true;
                    break;
                }
                let count = selected_counts.get(&firm_id).copied().unwrap_or(0);
                let arch_done = arch_dispatched.get(&archetype).copied().unwrap_or(0) >= max_arch;
                if count < max_per_agent && !arch_done && !extra_exhausted.contains(&firm_id) {
                    scheduler.agent_cursor = u64::try_from((ordinal + 1) % flat_len).unwrap_or(0);
                    if let Some(queue) = scheduler.active_by_archetype.get(&archetype)
                        && let Ok(pos) =
                            queue.binary_search_by(|slot| slot.firm_id.as_str().cmp(&firm_id))
                    {
                        scheduler.cursors.insert(
                            archetype.clone(),
                            u64::try_from((pos + 1) % queue.len().max(1)).unwrap_or(0),
                        );
                    }
                    return Some((firm_id, archetype, false, first_seen));
                }
                *stale_checks = stale_checks.saturating_add(1);
            }
            if restart {
                continue;
            }
            return None;
        }
    }
}
