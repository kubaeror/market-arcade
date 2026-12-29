//! Process-local, snapshot-excluded caches for hot pure read paths.
//!
//! None of these caches affect persisted state, equality or clone semantics:
//! entries are keyed by every input that determines their value and are
//! dropped on `World` clone so trial/rollback worlds never observe shared
//! mutable cache state.

use std::collections::{BTreeMap, HashMap, VecDeque};
use std::fmt;
use std::sync::Mutex;

use crate::util::FastHashMap;
use crate::valuation::dynamics::{
    DerivedMarketState, DerivedNoiseCache, derived_market_state_with_origin_cache,
};
use crate::vault::supply::SupplyTier;
use crate::world::World;

#[derive(Default)]
pub(crate) struct TransientCaches {
    derived_markets: Mutex<DerivedMarketCache>,
    derived_history: Mutex<DerivedHistoryCache>,
    derived_noise_origins: Mutex<DerivedNoiseCache>,
    pub(crate) npc_tape: Mutex<crate::world_events::rivals::npc::RivalryTapeCache>,
    regime_tape: Mutex<RegimeTapeCache>,
    /// Cached active-event target shock sum keyed by `(world_time_ms,
    /// world_events lineage, world_events generation)`.
    pub(crate) event_shock: Mutex<EventShockCache>,
}

#[derive(Default)]
pub(crate) struct EventShockCache {
    pub(crate) epoch: Option<(i64, u64, u64)>,
    pub(crate) by_sku: FastHashMap<String, i64>,
}

struct RegimeTapeContribution {
    id: u64,
    world_time_ms: i64,
    buyer_id: String,
    sku: String,
    qty: u64,
    gross_cents: i64,
    is_buy: bool,
}

#[derive(Default)]
struct RegimeTapeCache {
    valid: bool,
    last_now_ms: i64,
    last_processed_id: u64,
    tape_next_id_seen: u64,
    last_cutoff: i64,
    considered: VecDeque<RegimeTapeContribution>,
    whales: BTreeMap<(String, String), (i64, i64)>,
    flows: HashMap<String, (u64, u64, i64)>,
    total_volume: i64,
}

impl RegimeTapeCache {
    fn clear(&mut self) {
        self.considered.clear();
        self.whales.clear();
        self.flows.clear();
        self.total_volume = 0;
        self.valid = false;
    }

    fn add(&mut self, contribution: RegimeTapeContribution) {
        self.total_volume = self
            .total_volume
            .saturating_add(contribution.gross_cents.max(0));
        let entry = self
            .flows
            .entry(contribution.sku.clone())
            .or_insert((0, 0, 0));
        entry.2 = entry.2.saturating_add(contribution.gross_cents);
        if contribution.is_buy {
            entry.0 = entry.0.saturating_add(contribution.qty);
        } else {
            entry.1 = entry.1.saturating_add(contribution.qty);
        }
        if !contribution.buyer_id.is_empty() && !contribution.buyer_id.starts_with("vault_") {
            let delta = if contribution.is_buy {
                i64::try_from(contribution.qty).unwrap_or(i64::MAX)
            } else {
                -i64::try_from(contribution.qty).unwrap_or(i64::MAX)
            };
            let whale = self
                .whales
                .entry((contribution.buyer_id.clone(), contribution.sku.clone()))
                .or_insert((0, 0));
            whale.0 = whale.0.saturating_add(delta);
            whale.1 = whale.1.saturating_add(contribution.gross_cents);
        }
        self.considered.push_back(contribution);
    }

    fn pop_front(&mut self) {
        let Some(contribution) = self.considered.pop_front() else {
            return;
        };
        self.total_volume = self
            .total_volume
            .saturating_sub(contribution.gross_cents.max(0));
        if let Some(flow) = self.flows.get_mut(&contribution.sku) {
            flow.2 = flow.2.saturating_sub(contribution.gross_cents);
            if contribution.is_buy {
                flow.0 = flow.0.saturating_sub(contribution.qty);
            } else {
                flow.1 = flow.1.saturating_sub(contribution.qty);
            }
            if *flow == (0, 0, 0) {
                self.flows.remove(&contribution.sku);
            }
        }
        if !contribution.buyer_id.is_empty() && !contribution.buyer_id.starts_with("vault_") {
            let key = (contribution.buyer_id.clone(), contribution.sku.clone());
            let mut remove = false;
            if let Some(whale) = self.whales.get_mut(&key) {
                let delta = if contribution.is_buy {
                    i64::try_from(contribution.qty).unwrap_or(i64::MAX)
                } else {
                    -i64::try_from(contribution.qty).unwrap_or(i64::MAX)
                };
                whale.0 = whale.0.saturating_sub(delta);
                whale.1 = whale.1.saturating_sub(contribution.gross_cents);
                remove = whale.0 == 0 && whale.1 == 0;
            }
            if remove {
                self.whales.remove(&key);
            }
        }
    }
}

impl Clone for TransientCaches {
    fn clone(&self) -> Self {
        Self::default()
    }
}

impl PartialEq for TransientCaches {
    fn eq(&self, _other: &Self) -> bool {
        true
    }
}

impl Eq for TransientCaches {}

impl fmt::Debug for TransientCaches {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("TransientCaches")
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct DerivedMarketKey {
    seed: u64,
    rules_generation: u64,
    seed_price_cents: i64,
    min_price_cents: i64,
    tick_ms: i64,
    phase_ms: i64,
    active_speed: u64,
    liquidity_tier: u8,
    supply_tier: Option<SupplyTier>,
    pressure_bps: i64,
    event_shock_bps: i64,
    touched_reference_cents: Option<i64>,
    touched_fvm_cents: Option<i64>,
}

struct DerivedMarketEntry {
    key: DerivedMarketKey,
    value: DerivedMarketState,
}

#[derive(Default)]
struct DerivedMarketCache {
    epoch: Option<(i64, u64, u64, u64)>,
    by_sku: HashMap<String, Vec<DerivedMarketEntry>>,
}

/// Historical-phase derived market cache (index 24h/7d comparisons). Unlike
/// the current-phase cache it is not cleared every phase; entries are keyed by
/// every formula input in [`DerivedMarketKey`] and recency-bounded per SKU so
/// constant historical phases (e.g. pre-ramp 7d) hit across ticks.
#[derive(Default)]
struct DerivedHistoryCache {
    epoch: Option<(u64, u64, u64)>,
    by_sku: HashMap<String, Vec<DerivedMarketEntry>>,
}

impl World {
    fn refresh_regime_tape_window(&self, now_ms: i64, cutoff: i64) {
        let mut cache = self
            .transient_caches
            .regime_tape
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let tape = &self.tape.entries;
        let Some(front) = tape.iter().next() else {
            cache.clear();
            return;
        };
        let first_id = front.id;
        let last_id = tape.last().map_or(first_id, |entry| entry.id);
        let next_id = self.tape.next_id;
        let reset = !cache.valid
            || now_ms < cache.last_now_ms
            || cutoff < cache.last_cutoff
            || next_id < cache.tape_next_id_seen
            || last_id < cache.last_processed_id
            || first_id > cache.last_processed_id.saturating_add(1);
        if reset {
            cache.clear();
            cache.last_processed_id = first_id.saturating_sub(1);
        }
        loop {
            let stale = cache.considered.front().is_some_and(|contribution| {
                contribution.id < first_id || contribution.world_time_ms < cutoff
            });
            if !stale {
                break;
            }
            cache.pop_front();
        }
        let start_index = if cache.last_processed_id >= first_id {
            usize::try_from(cache.last_processed_id - first_id + 1).unwrap_or(tape.len())
        } else {
            0
        };
        for index in start_index..tape.len() {
            let entry = &tape[index];
            if entry.world_time_ms > now_ms {
                break;
            }
            cache.last_processed_id = entry.id;
            if entry.world_time_ms < cutoff {
                continue;
            }
            let is_buy = entry
                .side
                .is_some_and(|side| side == crate::market::OrderSide::Buy);
            cache.add(RegimeTapeContribution {
                id: entry.id,
                world_time_ms: entry.world_time_ms,
                buyer_id: entry.buyer_id.clone(),
                sku: entry.sku.clone(),
                qty: entry.qty,
                gross_cents: entry.gross_cents,
                is_buy,
            });
        }
        cache.valid = true;
        cache.last_now_ms = now_ms;
        cache.last_cutoff = cutoff;
        cache.tape_next_id_seen = next_id;
    }

    /// Rolling 24h whale footprint candidates in deterministic `(actor, sku)`
    /// order from the incremental regime tape window cache.
    pub(crate) fn regime_whale_candidates(
        &self,
        now_ms: i64,
        cutoff: i64,
        min_notional: i64,
    ) -> Vec<(String, String, i64, i64)> {
        self.refresh_regime_tape_window(now_ms, cutoff);
        let cache = self
            .transient_caches
            .regime_tape
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        cache
            .whales
            .iter()
            .filter(|&(_, &(net_units, notional))| net_units > 0 && notional >= min_notional)
            .map(|((actor, sku), &(net_units, notional))| {
                (actor.clone(), sku.clone(), net_units, notional)
            })
            .collect()
    }

    /// Rolling 24h total tape notional volume.
    pub(crate) fn regime_tape_total_volume(&self, now_ms: i64, cutoff: i64) -> i64 {
        self.refresh_regime_tape_window(now_ms, cutoff);
        self.transient_caches
            .regime_tape
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .total_volume
    }

    /// Rolling 24h buy/sell/notional totals for `skus` aligned with input order.
    pub(crate) fn regime_tape_sku_flows(
        &self,
        now_ms: i64,
        cutoff: i64,
        skus: &[String],
    ) -> Vec<(u64, u64, i64)> {
        self.refresh_regime_tape_window(now_ms, cutoff);
        let cache = self
            .transient_caches
            .regime_tape
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        skus.iter()
            .map(|sku| cache.flows.get(sku).copied().unwrap_or((0, 0, 0)))
            .collect()
    }

    /// Cached pure baseline derived state for an untouched SKU at the current
    /// dynamics phase. Keyed by every input consumed by the pure formula, so
    /// mutable market/vault state changes always miss instead of serving stale
    /// values; touched SKUs bypass this cache.
    pub(crate) fn cached_derived_market_state(
        &self,
        sku: &str,
        phase_ms: i64,
        touched: Option<&crate::market::state::SkuMarketState>,
        seed_override: Option<i64>,
    ) -> Result<DerivedMarketState, crate::error::WorldError> {
        let seed = self.market.require_seed(sku)?;
        Ok(self.cached_derived_market_state_for_seed(sku, phase_ms, touched, seed_override, seed))
    }

    #[allow(clippy::too_many_lines)]
    pub(crate) fn cached_derived_market_state_for_seed(
        &self,
        sku: &str,
        phase_ms: i64,
        touched: Option<&crate::market::state::SkuMarketState>,
        seed_override: Option<i64>,
        seed: &crate::market::SeedInfo,
    ) -> DerivedMarketState {
        let tick_ms = self.rules.tick_ms.max(1);
        let active_speed = self.market_active_speed();
        let rules_generation = self.rules.generation();
        let epoch = (phase_ms, active_speed, rules_generation, self.seed);
        let key = DerivedMarketKey {
            seed: self.seed,
            rules_generation,
            seed_price_cents: seed_override
                .filter(|value| *value > 0)
                .unwrap_or(seed.seed_price_cents),
            min_price_cents: self.rules.valuation.reference.min_price_cents,
            tick_ms,
            phase_ms,
            active_speed,
            liquidity_tier: match seed.liquidity_tier.as_str() {
                "high" => 0,
                "medium" => 1,
                "low" => 2,
                _ => 3,
            },
            supply_tier: self.market.supply_tiers.get(sku).copied(),
            pressure_bps: self
                .supply_ledger_pressure_bps(sku)
                .saturating_add(self.fundamental_pressure_bps(sku)),
            event_shock_bps: self.event_shock_bps_for_sku(sku),
            touched_reference_cents: touched.map(|state| state.reference_price_cents),
            touched_fvm_cents: touched.map(|state| state.fvm_cents),
        };
        {
            let mut cache = self
                .transient_caches
                .derived_markets
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            if cache.epoch != Some(epoch) {
                cache.by_sku.clear();
                cache.epoch = Some(epoch);
            }
            if let Some(entries) = cache.by_sku.get(sku) {
                if let Some(entry) = entries.iter().find(|entry| entry.key == key) {
                    return entry.value;
                }
                if let Some(state) = touched {
                    let baseline_key = DerivedMarketKey {
                        touched_reference_cents: None,
                        touched_fvm_cents: None,
                        ..key
                    };
                    if let Some(entry) = entries.iter().find(|entry| entry.key == baseline_key) {
                        let baseline = entry.value;
                        let min_price = key.min_price_cents.max(1);
                        let reference = state
                            .reference_price_cents
                            .max(min_price)
                            .clamp(baseline.collar_min_cents, baseline.collar_max_cents);
                        let fvm_cents = state.fvm_cents.max(min_price);
                        let mid_offset_bps = crate::valuation::mul_div_sat(
                            reference.saturating_sub(baseline.anchor_cents),
                            10_000,
                            baseline.anchor_cents.max(1),
                        );
                        return DerivedMarketState {
                            reference_cents: reference,
                            fvm_cents,
                            mid_offset_bps,
                            ..baseline
                        };
                    }
                }
            }
        }
        let inputs = crate::valuation::dynamics::DerivedMarketInputs {
            world_seed: self.seed,
            sku,
            seed_price_cents: key.seed_price_cents,
            liquidity_tier: seed.liquidity_tier.as_str(),
            supply_tier: key.supply_tier,
            tick: u64::try_from(self.world_time_ms.div_euclid(tick_ms)).unwrap_or(0),
            tick_ms,
            world_time_ms: self.world_time_ms,
            created_at_ms: self.created_at_ms,
            speed_phase_ms: phase_ms,
            active_speed,
            config: &self.rules.simulation.volatility,
            min_price_cents: key.min_price_cents,
            touched,
            pressure_bps: key.pressure_bps,
            event_shock_bps: key.event_shock_bps,
        };
        let value = {
            let mut origins = self
                .transient_caches
                .derived_noise_origins
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            derived_market_state_with_origin_cache(&inputs, Some(&mut origins))
        };
        let mut cache = self
            .transient_caches
            .derived_markets
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if cache.epoch == Some(epoch) {
            if cache.by_sku.len() >= 16_384 && !cache.by_sku.contains_key(sku) {
                cache.by_sku.clear();
            }
            let entries = cache.by_sku.entry(sku.to_string()).or_default();
            if entries.len() >= 8 {
                entries.remove(0);
            }
            entries.push(DerivedMarketEntry { key, value });
        }
        value
    }

    /// Cached derived state for an explicit historical phase/time (used by the
    /// index's 24h/7d comparison lookups). Keyed by every input consumed by
    /// the pure formula; `touched`/`seed_override` are always `None` here.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn cached_derived_history_state_for_seed(
        &self,
        sku: &str,
        phase_ms: i64,
        seed: &crate::market::SeedInfo,
        world_time_ms: i64,
        tick: u64,
    ) -> DerivedMarketState {
        let tick_ms = self.rules.tick_ms.max(1);
        let active_speed = self.market_active_speed();
        let rules_generation = self.rules.generation();
        let key = DerivedMarketKey {
            seed: self.seed,
            rules_generation,
            seed_price_cents: seed.seed_price_cents,
            min_price_cents: self.rules.valuation.reference.min_price_cents,
            tick_ms,
            phase_ms,
            active_speed,
            liquidity_tier: match seed.liquidity_tier.as_str() {
                "high" => 0,
                "medium" => 1,
                "low" => 2,
                _ => 3,
            },
            supply_tier: self.market.supply_tiers.get(sku).copied(),
            pressure_bps: self
                .supply_ledger_pressure_bps(sku)
                .saturating_add(self.fundamental_pressure_bps(sku)),
            event_shock_bps: self.event_shock_bps_for_sku(sku),
            touched_reference_cents: None,
            touched_fvm_cents: None,
        };
        let epoch = (active_speed, rules_generation, self.seed);
        {
            let mut cache = self
                .transient_caches
                .derived_history
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            if cache.epoch != Some(epoch) {
                cache.by_sku.clear();
                cache.epoch = Some(epoch);
            }
            if let Some(entries) = cache.by_sku.get_mut(sku)
                && let Some(position) = entries.iter().position(|entry| entry.key == key)
            {
                let entry = entries.remove(position);
                let value = entry.value;
                entries.push(entry);
                return value;
            }
        }
        let inputs = crate::valuation::dynamics::DerivedMarketInputs {
            world_seed: self.seed,
            sku,
            seed_price_cents: key.seed_price_cents,
            liquidity_tier: seed.liquidity_tier.as_str(),
            supply_tier: key.supply_tier,
            tick,
            tick_ms,
            world_time_ms,
            created_at_ms: self.created_at_ms,
            speed_phase_ms: phase_ms,
            active_speed,
            config: &self.rules.simulation.volatility,
            min_price_cents: key.min_price_cents,
            touched: None,
            pressure_bps: key.pressure_bps,
            event_shock_bps: key.event_shock_bps,
        };
        let value = {
            let mut origins = self
                .transient_caches
                .derived_noise_origins
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            derived_market_state_with_origin_cache(&inputs, Some(&mut origins))
        };
        let mut cache = self
            .transient_caches
            .derived_history
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if cache.epoch == Some(epoch) {
            if cache.by_sku.len() >= 16_384 && !cache.by_sku.contains_key(sku) {
                cache.by_sku.clear();
            }
            let entries = cache.by_sku.entry(sku.to_string()).or_default();
            if entries.len() >= 4 {
                entries.remove(0);
            }
            entries.push(DerivedMarketEntry { key, value });
        }
        value
    }
}
