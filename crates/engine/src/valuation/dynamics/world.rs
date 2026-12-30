use crate::error::WorldError;
use crate::sim::SpeedSemantics;
use crate::valuation::mul_div_sat;
use crate::world::World;

use super::pure::DerivedMarketState;

impl World {
    /// Active speed used for dynamics integration: offline/catch-up ticks are
    /// always x1, online sessions use their active speed, and idle worlds use
    /// `World::speed` (also used by deterministic tests).
    #[must_use]
    pub fn market_active_speed(&self) -> u64 {
        if let Some(session) = &self.active_session {
            if session.catching_up {
                return self.rules.offline_catchup_speed.max(1);
            }
            return session.speed.max(1);
        }
        self.speed.max(1)
    }

    /// Effective integrated speed-time phase in game milliseconds. Once a
    /// tick has integrated `dynamics_speed_time_ms`, that persisted phase is
    /// authoritative (multi-tick jumps use bounded sqrt diffusion); legacy /
    /// fresh worlds fall back to tick-floored elapsed game time so sub-tick
    /// clock alignment never moves derived prices before a market tick.
    #[must_use]
    pub fn effective_dynamics_phase_ms(&self) -> i64 {
        let stored = self.market.dynamics_speed_time_ms.max(0);
        if stored > 0 {
            return stored;
        }
        let tick_ms = self.rules.tick_ms.max(1);
        let elapsed = self
            .world_time_ms
            .saturating_sub(self.created_at_ms)
            .max(0)
            .div_euclid(tick_ms)
            .saturating_mul(tick_ms);
        elapsed.max(0)
    }

    pub(crate) fn supply_ledger_pressure_bps(&self, sku: &str) -> i64 {
        let Some(supply) = self.supply_ledger.skus.get(sku) else {
            return 0;
        };
        let planned = supply.lazy_house_issued_units;
        if planned == 0 {
            return 0;
        }
        let live = supply.live_units();
        let delta = i128::from(planned) - i128::from(live);
        let pct = delta.saturating_mul(200) / i128::from(planned.max(1));
        i64::try_from(pct.clamp(-200, 200)).unwrap_or(0)
    }

    /// Pure O(1) derived market state for `sku` (uses touched precedence when
    /// `market.skus` has a materialized entry; never mutates or scans).
    ///
    /// # Errors
    ///
    /// Returns [`WorldError::InvalidSku`] for unknown SKUs.
    pub fn derived_market_state(&self, sku: &str) -> Result<DerivedMarketState, WorldError> {
        self.fast_derived_market_state(sku)
    }

    /// Baseline derived state with an optional touched seed-anchor override
    /// (existing tests/legacy snapshots may carry a materialized state seed
    /// distinct from the catalog seed map).
    pub(crate) fn derived_market_baseline_with_seed(
        &self,
        sku: &str,
        seed_override: Option<i64>,
    ) -> Result<DerivedMarketState, WorldError> {
        let phase = self.effective_dynamics_phase_ms();
        self.cached_derived_market_state(sku, phase, None, seed_override)
    }

    /// Baseline derived state using an already-resolved catalog seed row.
    pub(crate) fn derived_market_baseline_with_seed_info(
        &self,
        sku: &str,
        seed_override: Option<i64>,
        seed: &crate::market::SeedInfo,
    ) -> DerivedMarketState {
        let phase = self.effective_dynamics_phase_ms();
        self.cached_derived_market_state_for_seed(sku, phase, None, seed_override, seed)
    }

    /// Derived state using an already-resolved catalog seed row.
    pub(crate) fn derived_market_state_with_seed(
        &self,
        sku: &str,
        seed: &crate::market::SeedInfo,
    ) -> DerivedMarketState {
        self.fast_derived_market_state_with_seed(sku, seed)
    }

    /// Pure baseline derived state (touched-state precedence ignored), useful
    /// for harness diagnostics and bounds checks.
    ///
    /// # Errors
    ///
    /// Returns [`WorldError::InvalidSku`] for unknown SKUs.
    pub fn derived_market_baseline(&self, sku: &str) -> Result<DerivedMarketState, WorldError> {
        self.derived_market_baseline_with_seed(sku, None)
    }

    /// Pure baseline derived state at a historical game timestamp, assuming the
    /// current speed multiplier backwards. Used by derived candles/stats and
    /// the bounded all-SKU index.
    ///
    /// # Errors
    ///
    /// Returns [`WorldError::InvalidSku`] for unknown SKUs.
    pub(crate) fn derived_market_state_at_world_time(
        &self,
        sku: &str,
        at_world_time_ms: i64,
    ) -> Result<DerivedMarketState, WorldError> {
        let seed = self.market.require_seed(sku)?;
        let tick_ms = self.rules.tick_ms.max(1);
        let now_tick = u64::try_from(self.world_time_ms.div_euclid(tick_ms)).unwrap_or(0);
        let at_tick = u64::try_from(at_world_time_ms.div_euclid(tick_ms)).unwrap_or(0);
        let delta_ticks = now_tick.saturating_sub(at_tick);
        let phase_now = self.effective_dynamics_phase_ms();
        let multiplier = SpeedSemantics::from_config(&self.rules.simulation.volatility)
            .volatility_multiplier_bps(self.market_active_speed());
        let delta_ms = i64::try_from(delta_ticks)
            .unwrap_or(i64::MAX)
            .saturating_mul(tick_ms);
        let phase = phase_now
            .saturating_sub(mul_div_sat(delta_ms, multiplier, 10_000))
            .max(0);
        Ok(self.cached_derived_history_state_for_seed(sku, phase, seed, at_world_time_ms, at_tick))
    }
}
