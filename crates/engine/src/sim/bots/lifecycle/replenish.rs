use std::collections::BTreeMap;
use std::sync::Arc;

use domain::content::agent::AGENT_ARCHETYPES;

use super::super::{PendingReplenish, try_population_targets};
use super::identity::LifecycleUsedSets;
use crate::world::World;

impl World {
    /// Replenishes due deferred slots and restores archetype bands up to the
    /// configured `max_active`, bounded by `max_births_per_tick`. Returns the
    /// number of births admitted.
    #[allow(clippy::too_many_lines, clippy::missing_panics_doc)]
    pub fn replenish_population(&mut self, now_ms: i64) -> usize {
        let config = self.rules.simulation.population.clone();
        let max_active = usize::try_from(config.max_active).unwrap_or(usize::MAX);
        let max_births = usize::try_from(config.max_births_per_tick).unwrap_or(usize::MAX);
        if max_births == 0 || self.active_agent_count() >= max_active {
            return 0;
        }
        let tick_index = self.lifecycle_tick_index(now_ms);
        let mut due: Vec<PendingReplenish> = Vec::new();
        let mut waiting: Vec<PendingReplenish> = Vec::new();
        for entry in std::mem::take(&mut self.bots.pending_replenishes) {
            if entry.due_tick <= tick_index {
                due.push(entry);
            } else {
                waiting.push(entry);
            }
        }
        self.bots.pending_replenishes = waiting;
        due.sort_by(|a, b| {
            a.due_tick
                .cmp(&b.due_tick)
                .then_with(|| a.former_id.cmp(&b.former_id))
        });
        let founder_counts = self.lifecycle_founder_counts();
        let Ok(targets) = try_population_targets(&config, false) else {
            return 0;
        };
        let targets: BTreeMap<String, usize> = targets
            .into_iter()
            .map(|(archetype, band)| {
                let target = if config.include_founders {
                    band
                } else {
                    band.saturating_add(founder_counts.get(&archetype).copied().unwrap_or(0))
                };
                (archetype, target)
            })
            .collect();
        let mut births = 0usize;
        let mut active_by_archetype = self.lifecycle_active_by_archetype();
        let mut focus_pool: Option<Arc<super::super::init::BotFocusPool>> = None;
        let mut used_sets: Option<LifecycleUsedSets> = None;
        let target_for = |archetype: &str| {
            targets
                .get(archetype)
                .copied()
                .unwrap_or_else(|| config.bands.get(archetype).copied().unwrap_or(0) as usize)
        };
        // 1. Process due deferred slots deterministically.
        for entry in due {
            if births >= max_births || self.active_agent_count() >= max_active {
                // Keep unprocessed slots deferred for the next birth cadence.
                self.bots.pending_replenishes.push(entry);
                continue;
            }
            let active = active_by_archetype
                .get(&entry.archetype)
                .copied()
                .unwrap_or(0);
            if active >= target_for(&entry.archetype) {
                continue;
            }
            if focus_pool.is_none() {
                focus_pool = Some(self.bot_focus_pool());
            }
            if used_sets.is_none() {
                used_sets = Some(self.lifecycle_used_sets());
            }
            let born = self
                .birth_agent_with_pool_tracked(
                    &entry.archetype,
                    now_ms,
                    focus_pool
                        .as_ref()
                        .expect("focus pool initialized")
                        .as_ref(),
                    used_sets.as_mut(),
                )
                .is_some();
            if born {
                births += 1;
                *active_by_archetype.entry(entry.archetype).or_insert(0) += 1;
            }
        }
        // 2. Fill remaining band deficits (excluding still-pending slots).
        let mut pending_counts: BTreeMap<String, usize> = BTreeMap::new();
        for entry in &self.bots.pending_replenishes {
            *pending_counts.entry(entry.archetype.clone()).or_insert(0) += 1;
        }
        for archetype in AGENT_ARCHETYPES {
            if births >= max_births || self.active_agent_count() >= max_active {
                break;
            }
            let target = target_for(archetype);
            let active = active_by_archetype.get(archetype).copied().unwrap_or(0);
            let pending = pending_counts.get(archetype).copied().unwrap_or(0);
            let deficit = target.saturating_sub(active).saturating_sub(pending);
            for _ in 0..deficit {
                if births >= max_births || self.active_agent_count() >= max_active {
                    break;
                }
                if focus_pool.is_none() {
                    focus_pool = Some(self.bot_focus_pool());
                }
                if used_sets.is_none() {
                    used_sets = Some(self.lifecycle_used_sets());
                }
                let born = self
                    .birth_agent_with_pool_tracked(
                        archetype,
                        now_ms,
                        focus_pool
                            .as_ref()
                            .expect("focus pool initialized")
                            .as_ref(),
                        used_sets.as_mut(),
                    )
                    .is_some();
                if born {
                    births += 1;
                    *active_by_archetype
                        .entry(archetype.to_string())
                        .or_insert(0) += 1;
                } else {
                    break;
                }
            }
        }
        if births > 0 {
            self.rebuild_liquidity_index();
        }
        births
    }
}
