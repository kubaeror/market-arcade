use super::identity::fnv1a;
use crate::world::World;

impl World {
    /// Per-tick lifecycle scheduler called from maintenance. Honors T28a
    /// cadences/caps; no-op while the staged population flag is disabled.
    pub fn on_agent_lifecycle_tick(&mut self, tick_end_ms: i64) {
        if !self.bots.initialized || !self.rules.simulation.population.enabled {
            return;
        }
        let tick_index = self.lifecycle_tick_index(tick_end_ms);
        if tick_index == 0 {
            return;
        }
        let config = self.rules.simulation.population.clone();
        if config.birth_cadence_ticks > 0
            && tick_index.is_multiple_of(config.birth_cadence_ticks)
            && self.bots.last_lifecycle_birth_tick != Some(tick_index)
        {
            self.bots.last_lifecycle_birth_tick = Some(tick_index);
            let _ = self.replenish_population(tick_end_ms);
        }
        if config.retire_cadence_ticks > 0
            && tick_index.is_multiple_of(config.retire_cadence_ticks)
            && self.bots.last_lifecycle_retire_tick != Some(tick_index)
        {
            self.bots.last_lifecycle_retire_tick = Some(tick_index);
            let cap = usize::try_from(config.max_retirements_per_tick).unwrap_or(1);
            let retire_salt = self.seed
                ^ fnv1a(b"agent_retire_pick")
                ^ tick_index.wrapping_mul(0x9E37_79B9_7F4A_7C15);
            let mut candidates: Vec<(u64, String)> = self
                .bots
                .bots
                .values()
                .filter(|bot| bot.is_active() && bot.id.starts_with("firm_"))
                .map(|bot| {
                    (
                        domain::rng::splitmix64(retire_salt ^ fnv1a(bot.id.as_bytes())),
                        bot.id.clone(),
                    )
                })
                .collect();
            candidates.sort_by_key(|a| a.0);
            candidates.truncate(cap);
            let mut retired_any = false;
            // Intermediate archive/retire steps do not depend on changes to
            // or mutate the alias index (any indirect lookup via display
            // names sees unchanged active-firm mappings), and retirements
            // leave active-firm alias mappings unchanged while the final
            // rebuild also re-adds former-archive aliases. Keeping
            // `agent_alias_index` stale between retirements is therefore
            // safe; rebuild it once after the batch loop.
            for (_, firm_id) in candidates {
                retired_any |= self.retire_agent_with_index_rebuild(&firm_id, tick_end_ms, false);
            }
            if retired_any {
                self.rebuild_agent_alias_indexes();
            }
        }
    }
}
