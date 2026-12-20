//! Deterministic VAULT730 tick hook (meta, intake states, promos, house
//! recapitalization and quota pruning).
//!
//! Contract for Task 11: [`crate::sim::advance_ticks`] advances
//! `world.world_time_ms` to the end of the batch first, then calls
//! [`crate::world::World::on_vault_tick`] with each crossed tick boundary
//! timestamp followed by `on_market_tick`. The hook is pure (no I/O), runs at
//! most once per tick index (idempotency guard in `VaultState::last_tick_index`)
//! and reads pending MIB signals without draining them (the Market tick
//! collector drains the buffer immediately afterwards).

impl crate::world::World {
    /// Runs one VAULT730 tick for the crossed boundary `tick_end_ms`.
    pub fn on_vault_tick(&mut self, tick_end_ms: i64) {
        let tick_ms = self.rules.tick_ms.max(1);
        let tick_index = u64::try_from(tick_end_ms.div_euclid(tick_ms)).unwrap_or(0);
        if self.vault.last_tick_index == Some(tick_index) {
            return;
        }
        self.vault.last_tick_index = Some(tick_index);
        self.ensure_vault_meta_initialized();
        // Heavy meta/intake sweeps are bounded to once every 4 ticks (20 game
        // minutes); hot SKU quotes/stock/promos still update every tick. This
        // keeps long catch-up runs practical while state transitions remain
        // deterministic and bounded in latency.
        if tick_index % 4 == 0 {
            self.update_vault_meta_tick(tick_index);
            let _ = self.refresh_vault_intake_states(tick_end_ms);
        }
        let _ = self.refresh_vault_promos_tick();
        let _ = self.update_vault_house_tick(tick_end_ms);
        let _ = self
            .refresh_provenance_tick(crate::items::provenance::MAX_PROVENANCE_ACTIVATIONS_PER_TICK);
        self.prune_vault_quotas();
    }
}
