use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::world::World;

use super::pure::clamp_cfg_weight;

/// Sparse per-SKU real supply-chain flow counters feeding fundamentals.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct SkuFundamentalFlow {
    /// Units minted by tracked supply-chain actions (containers, trade-ups,
    /// sticker/armory/game prize flows).
    #[serde(default)]
    pub minted_units: u64,
    /// Units burned by tracked supply-chain actions (container/key/input
    /// consumption, sticker craft consumption, game upgrade stakes).
    #[serde(default)]
    pub burned_units: u64,
    /// Number of tracked supply-chain flow events recorded for the SKU.
    #[serde(default)]
    pub demand_events: u64,
    /// Cumulative gross notional in cents accompanying the flow (cost basis or
    /// redemption economic value), bounded and informational.
    #[serde(default)]
    pub notional_cents: i64,
}

/// One active deterministic demand shock for a SKU (Task T44).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct FundamentalDemandShock {
    /// Signed demand shift in bps (clamped to configured sensitivity).
    #[serde(default)]
    pub delta_bps: i64,
    /// Game timestamp when the shock starts.
    #[serde(default)]
    pub started_at_ms: i64,
    /// Game timestamp when the shock expires.
    #[serde(default)]
    pub expires_at_ms: i64,
}

/// Sparse world-level map of supply-chain flow counters and T44 demand/hedge
/// state (omitted when empty).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct FundamentalFlowState {
    /// Per-SKU flow counters in deterministic SKU order.
    #[serde(default)]
    pub skus: BTreeMap<String, SkuFundamentalFlow>,
    /// Active/recent demand shocks keyed by SKU (bounded).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub demand_shocks: BTreeMap<String, FundamentalDemandShock>,
    /// Last executed hedge tick per actor for rebalance cadence (bounded).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub hedge_ticks: BTreeMap<String, u64>,
    /// Cumulative demand shocks accepted (bounded paired with map caps).
    #[serde(default, skip_serializing_if = "is_zero_u64")]
    pub demand_shocks_recorded: u64,
    /// Cumulative supply shock notifications accepted.
    #[serde(default, skip_serializing_if = "is_zero_u64")]
    pub supply_shocks_recorded: u64,
}

#[allow(clippy::trivially_copy_pass_by_ref)]
const fn is_zero_u64(value: &u64) -> bool {
    *value == 0
}

impl FundamentalFlowState {
    /// Whether no fundamental flow/demand/hedge state has been recorded.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.skus.is_empty()
            && self.demand_shocks.is_empty()
            && self.hedge_ticks.is_empty()
            && self.demand_shocks_recorded == 0
            && self.supply_shocks_recorded == 0
    }
}

/// Hard cap on sparse persisted demand-shock entries.
pub const MAX_DEMAND_SHOCKS: usize = 256;
/// Hard cap on persisted hedge cadence actor entries.
pub const MAX_HEDGE_ACTORS: usize = 256;
/// Hard cap on observable fundamental series points.
pub const MAX_FUNDAMENTAL_SERIES_POINTS: usize = 120;

impl World {
    /// Records a bounded deterministic demand shock for `sku` lasting
    /// `duration_ticks` game ticks from `now_ms`. Shocks accumulate per SKU by
    /// replacing the active shock with the latest bounded value. Returns
    /// `false` when disabled or invalid.
    #[must_use]
    pub fn record_fundamental_demand_shock(
        &mut self,
        sku: &str,
        delta_bps: i64,
        duration_ticks: u64,
        now_ms: i64,
    ) -> bool {
        let cfg = self.rules.simulation.fundamentals.clone();
        if !cfg.enabled
            || !cfg.demand_cycles_enabled
            || sku.trim().is_empty()
            || duration_ticks == 0
        {
            return false;
        }
        if self.catalog.sku(sku).is_none() {
            return false;
        }
        let cap = clamp_cfg_weight(cfg.demand_sensitivity_bps);
        if cap <= 0 {
            return false;
        }
        let delta = delta_bps.clamp(-cap, cap);
        if delta == 0 {
            return false;
        }
        let tick_ms = self.rules.tick_ms.max(1);
        let duration_ms = i64::try_from(duration_ticks)
            .unwrap_or(i64::MAX / tick_ms.max(1))
            .saturating_mul(tick_ms);
        let expires_at_ms = now_ms.saturating_add(duration_ms.max(1));
        // Drop expired entries first, then deterministically evict the oldest
        // (earliest expiry, lexical SKU) entry when at the hard cap.
        let now = now_ms;
        self.fundamentals
            .demand_shocks
            .retain(|_, shock| shock.expires_at_ms > now);
        if !self.fundamentals.demand_shocks.contains_key(sku)
            && self.fundamentals.demand_shocks.len() >= MAX_DEMAND_SHOCKS
            && let Some(victim) = self
                .fundamentals
                .demand_shocks
                .iter()
                .min_by(|(left_id, left), (right_id, right)| {
                    left.expires_at_ms
                        .cmp(&right.expires_at_ms)
                        .then_with(|| left_id.cmp(right_id))
                })
                .map(|(id, _)| id.clone())
        {
            self.fundamentals.demand_shocks.remove(&victim);
        }
        self.fundamentals.demand_shocks.insert(
            sku.to_string(),
            FundamentalDemandShock {
                delta_bps: delta,
                started_at_ms: now_ms,
                expires_at_ms,
            },
        );
        self.fundamentals.demand_shocks_recorded =
            self.fundamentals.demand_shocks_recorded.saturating_add(1);
        true
    }

    /// Records a tracked supply shock (minted/burned units and notional) into
    /// the sparse fundamental state. Returns `false` when fundamentals are
    /// disabled or the shock is empty.
    #[must_use]
    pub fn record_fundamental_supply_shock(
        &mut self,
        sku: &str,
        minted_units: u64,
        burned_units: u64,
        notional_cents: i64,
    ) -> bool {
        if !self.rules.simulation.fundamentals.enabled
            || sku.trim().is_empty()
            || (minted_units == 0 && burned_units == 0 && notional_cents <= 0)
            || self.catalog.sku(sku).is_none()
        {
            return false;
        }
        self.record_fundamental_flow(sku, minted_units, burned_units, notional_cents);
        self.fundamentals.supply_shocks_recorded =
            self.fundamentals.supply_shocks_recorded.saturating_add(1);
        true
    }

    /// Hydrates/clamps persisted T44 fundamental state on snapshot load.
    /// Demand-shock and hedge-cadence maps are bounded deterministically;
    /// disabled configs preserve existing state (only clamped) instead of
    /// discarding history.
    pub(crate) fn hydrate_fundamentals(&mut self) {
        let state = &mut *self.fundamentals;
        for shock in state.demand_shocks.values_mut() {
            shock.delta_bps = shock.delta_bps.clamp(-10_000, 10_000);
            if shock.expires_at_ms < shock.started_at_ms {
                shock.expires_at_ms = shock.started_at_ms;
            }
        }
        while state.demand_shocks.len() > MAX_DEMAND_SHOCKS {
            let victim = state
                .demand_shocks
                .iter()
                .min_by(|(left_id, left), (right_id, right)| {
                    left.expires_at_ms
                        .cmp(&right.expires_at_ms)
                        .then_with(|| left_id.cmp(right_id))
                })
                .map(|(id, _)| id.clone());
            let Some(victim) = victim else {
                break;
            };
            state.demand_shocks.remove(&victim);
        }
        while state.hedge_ticks.len() > MAX_HEDGE_ACTORS {
            let victim = state
                .hedge_ticks
                .iter()
                .min_by(|(left_id, left_tick), (right_id, right_tick)| {
                    left_tick
                        .cmp(right_tick)
                        .then_with(|| left_id.cmp(right_id))
                })
                .map(|(id, _)| id.clone());
            let Some(victim) = victim else {
                break;
            };
            state.hedge_ticks.remove(&victim);
        }
    }

    /// Records a tracked supply-chain flow for `sku` into the sparse
    /// fundamental state. Zero/empty updates are ignored.
    pub(crate) fn record_fundamental_flow(
        &mut self,
        sku: &str,
        minted_units: u64,
        burned_units: u64,
        notional_cents: i64,
    ) {
        if !self.rules.simulation.fundamentals.enabled {
            return;
        }
        if sku.trim().is_empty() || (minted_units == 0 && burned_units == 0 && notional_cents == 0)
        {
            return;
        }
        let entry = self.fundamentals.skus.entry(sku.to_string()).or_default();
        entry.minted_units = entry.minted_units.saturating_add(minted_units);
        entry.burned_units = entry.burned_units.saturating_add(burned_units);
        entry.demand_events = entry.demand_events.saturating_add(1);
        entry.notional_cents = entry.notional_cents.saturating_add(notional_cents.max(0));
    }
}
