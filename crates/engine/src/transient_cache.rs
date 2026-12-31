//! Process-local, snapshot-excluded caches for hot pure read paths.
//!
//! None of these caches affect persisted state, equality or clone semantics:
//! entries are keyed by every input that determines their value and are
//! dropped on `World` clone so trial/rollback worlds never observe shared
//! mutable cache state.

use std::collections::{BTreeMap, HashMap, VecDeque};
use std::fmt;
use std::sync::{Arc, Mutex};

use crate::cow::CowSlotIdentity;
use crate::util::FastHashMap;
use crate::valuation::dynamics::{
    DerivedMarketState, DerivedNoiseCache, derived_market_state_with_origin_cache,
};
use crate::vault::supply::SupplyTier;
use crate::world::World;

#[derive(Default)]
pub(crate) struct TransientCaches {
    derived_markets: Mutex<DerivedMarketCache>,
    derived_fast: Mutex<DerivedFastCache>,
    sku_fvm: Mutex<SkuFvmCache>,
    container_floors: Mutex<ContainerFloorCache>,
    pub(crate) container_ev_models: Mutex<crate::items::containers::ContainerEvModelCache>,
    derived_history: Mutex<DerivedHistoryCache>,
    derived_noise_origins: Mutex<DerivedNoiseCache>,
    pub(crate) npc_tape: Mutex<crate::world_events::rivals::npc::RivalryTapeCache>,
    regime_tape: Mutex<RegimeTapeCache>,
    /// Cached active-event target shock sum keyed by `(world_time_ms,
    /// world_events lineage, world_events generation)`.
    pub(crate) event_shock: Mutex<EventShockCache>,
    /// Cached tradable/category SKU focus pool keyed by the catalog `Arc`
    /// identity so hydration/catalog replacement recomputes it.
    pub(crate) focus_pool: Mutex<
        Option<(
            Arc<crate::catalog_index::CatalogIndex>,
            Arc<crate::sim::bots::BotFocusPool>,
        )>,
    >,
    /// Cached deterministic Quiet indication stackable SKU pool keyed by the
    /// catalog `Arc` identity (replacement invalidates; clone resets).
    quiet_stackables: QuietStackablesCache,
}

type QuietStackablesCache =
    Mutex<Option<(Arc<crate::catalog_index::CatalogIndex>, Arc<Vec<String>>)>>;

/// Complete input fingerprint for the fast non-touched derived-market memo.
/// Every time/config/partition input consumed by the pure formula is part of
/// the epoch so any mutation invalidates stale entries; touched market states
/// bypass this memo and use the fully-keyed per-SKU cache instead.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct DerivedFastEpoch {
    world_time_ms: i64,
    created_at_ms: i64,
    seed: u64,
    active_speed: u64,
    rules: CowSlotIdentity,
    seeds_epoch: u64,
    supply_tiers_epoch: u64,
    dynamics_speed_time_ms: i64,
    supply_ledger: CowSlotIdentity,
    fundamentals: CowSlotIdentity,
    world_events: CowSlotIdentity,
    catalog_ptr: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct DerivedSeedInputs {
    seed_price_cents: i64,
    liquidity_tier: u8,
}

impl DerivedSeedInputs {
    fn from_seed(seed: &crate::market::SeedInfo) -> Self {
        Self {
            seed_price_cents: seed.seed_price_cents,
            liquidity_tier: match seed.liquidity_tier.as_str() {
                "high" => 0,
                "medium" => 1,
                "low" => 2,
                _ => 3,
            },
        }
    }
}

#[derive(Default)]
struct DerivedFastCache {
    epoch: Option<DerivedFastEpoch>,
    by_sku: FastHashMap<String, DerivedMarketState>,
    /// Non-touched states computed via an explicit caller-supplied seed row;
    /// keyed by the normalized seed inputs so alternate seeds never collide.
    by_sku_seeded: FastHashMap<String, Vec<(DerivedSeedInputs, DerivedMarketState)>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct SkuFvmEpoch {
    base: DerivedFastEpoch,
    market: CowSlotIdentity,
}

#[derive(Default)]
struct SkuFvmCache {
    epoch: Option<SkuFvmEpoch>,
    by_sku: FastHashMap<String, i64>,
}

#[derive(Default)]
struct ContainerFloorCache {
    epoch: Option<SkuFvmEpoch>,
    by_sku: FastHashMap<String, Option<i64>>,
    basis_by_sku: FastHashMap<String, i64>,
}

impl DerivedFastCache {
    fn epoch_for(world: &World) -> DerivedFastEpoch {
        DerivedFastEpoch {
            world_time_ms: world.world_time_ms,
            created_at_ms: world.created_at_ms,
            seed: world.seed,
            active_speed: world.market_active_speed(),
            rules: world.rules.identity(),
            seeds_epoch: world.market.seeds.epoch(),
            supply_tiers_epoch: world.market.supply_tiers.epoch(),
            dynamics_speed_time_ms: world.market.dynamics_speed_time_ms,
            supply_ledger: world.supply_ledger.identity(),
            fundamentals: world.fundamentals.identity(),
            world_events: world.world_events.identity(),
            catalog_ptr: std::sync::Arc::as_ptr(&world.catalog) as usize,
        }
    }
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
    /// Deterministic sorted stackable SKU pool for Quiet indication rounds.
    /// Cached by catalog `Arc` identity (catalog content is immutable while
    /// the `Arc` is shared); world clones reset the cache.
    pub(crate) fn quiet_indication_stackables(&self) -> Arc<Vec<String>> {
        let lock = &self.transient_caches.quiet_stackables;
        {
            let guard = lock
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            if let Some((catalog, skus)) = guard.as_ref()
                && Arc::ptr_eq(catalog, &self.catalog)
            {
                return Arc::clone(skus);
            }
        }
        let mut stackables: Vec<String> = self
            .catalog
            .skus
            .iter()
            .filter(|(id, meta)| {
                meta.stackable && self.is_sku_tradable(id) && meta.seed_price_cents <= 5_000
            })
            .map(|(id, _)| id.clone())
            .collect();
        if stackables.is_empty() {
            stackables = self
                .catalog
                .skus
                .iter()
                .filter(|(id, meta)| meta.stackable && self.is_sku_tradable(id))
                .map(|(id, _)| id.clone())
                .collect();
        }
        let stackables = Arc::new(stackables);
        let mut guard = lock
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        *guard = Some((Arc::clone(&self.catalog), Arc::clone(&stackables)));
        stackables
    }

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

    /// Fast memoized derived state keyed by the complete valuation epoch and
    /// SKU. On a miss delegates to the current-phase per-SKU cache
    /// (`cached_derived_market_state`) so exact formula results are preserved;
    /// returns `InvalidSku` unchanged (unknown SKUs are never cached).
    pub(crate) fn fast_derived_market_state(
        &self,
        sku: &str,
    ) -> Result<DerivedMarketState, crate::error::WorldError> {
        let touched = self.market.skus.get(sku);
        if let Some(state) = touched {
            let seed_override = Some(state.seed_price_cents).filter(|value| *value > 0);
            let phase = self.effective_dynamics_phase_ms();
            return self.cached_derived_market_state(sku, phase, Some(state), seed_override);
        }
        let epoch = DerivedFastCache::epoch_for(self);
        {
            let cache = self
                .transient_caches
                .derived_fast
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            if cache.epoch == Some(epoch)
                && let Some(value) = cache.by_sku.get(sku)
            {
                return Ok(*value);
            }
        }
        let phase = self.effective_dynamics_phase_ms();
        let value = self.cached_derived_market_state(sku, phase, None, None)?;
        let mut cache = self
            .transient_caches
            .derived_fast
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if cache.epoch != Some(epoch) {
            cache.by_sku.clear();
            cache.by_sku_seeded.clear();
            cache.epoch = Some(epoch);
        }
        if cache.by_sku.len() >= 16_384 && !cache.by_sku.contains_key(sku) {
            cache.by_sku.clear();
        }
        cache.by_sku.insert(sku.to_string(), value);
        Ok(value)
    }

    /// Fast memoized derived state when the caller already resolved the
    /// catalog seed row. Touched states bypass the memo; non-touched entries
    /// include the normalized seed price/tier inputs in their key.
    pub(crate) fn fast_derived_market_state_with_seed(
        &self,
        sku: &str,
        seed: &crate::market::SeedInfo,
    ) -> DerivedMarketState {
        let touched = self.market.skus.get(sku);
        if let Some(state) = touched {
            let seed_override = Some(state.seed_price_cents).filter(|value| *value > 0);
            let phase = self.effective_dynamics_phase_ms();
            return self.cached_derived_market_state_for_seed(
                sku,
                phase,
                Some(state),
                seed_override,
                seed,
            );
        }
        let epoch = DerivedFastCache::epoch_for(self);
        let seed_inputs = DerivedSeedInputs::from_seed(seed);
        {
            let cache = self
                .transient_caches
                .derived_fast
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            if cache.epoch == Some(epoch)
                && let Some(entries) = cache.by_sku_seeded.get(sku)
                && let Some(&(_, value)) = entries.iter().find(|(inputs, _)| *inputs == seed_inputs)
            {
                return value;
            }
        }
        let phase = self.effective_dynamics_phase_ms();
        let value = self.cached_derived_market_state_for_seed(sku, phase, None, None, seed);
        let mut cache = self
            .transient_caches
            .derived_fast
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if cache.epoch != Some(epoch) {
            cache.by_sku.clear();
            cache.by_sku_seeded.clear();
            cache.epoch = Some(epoch);
        }
        if cache.by_sku_seeded.len() >= 16_384 && !cache.by_sku_seeded.contains_key(sku) {
            cache.by_sku_seeded.clear();
        }
        let entries = cache.by_sku_seeded.entry(sku.to_string()).or_default();
        if let Some(existing) = entries
            .iter_mut()
            .find(|(inputs, _)| *inputs == seed_inputs)
        {
            existing.1 = value;
        } else {
            if entries.len() >= 4 {
                entries.remove(0);
            }
            entries.push((seed_inputs, value));
        }
        value
    }

    /// Fast memoized `sku_fvm_cents` for both materialized and derived market
    /// states. The epoch includes the market slot identity so touched state
    /// mutations invalidate stale entries; clone resets the cache.
    pub(crate) fn cached_sku_fvm_cents(&self, sku: &str) -> i64 {
        let epoch = SkuFvmEpoch {
            base: DerivedFastCache::epoch_for(self),
            market: self.market.identity(),
        };
        {
            let cache = self
                .transient_caches
                .sku_fvm
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            if cache.epoch == Some(epoch)
                && let Some(value) = cache.by_sku.get(sku)
            {
                return *value;
            }
        }
        let min_price = self.rules.valuation.reference.min_price_cents.max(1);
        let value = if self.market.seeds.contains_key(sku)
            && let Some(state) = self.market.skus.get(sku)
        {
            state.fvm_cents.max(min_price).max(1)
        } else {
            self.derived_market_state(sku)
                .map_or(1, |derived| derived.fvm_cents.max(1))
        };
        let mut cache = self
            .transient_caches
            .sku_fvm
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if cache.epoch != Some(epoch) {
            cache.by_sku.clear();
            cache.epoch = Some(epoch);
        }
        if cache.by_sku.len() >= 16_384 && !cache.by_sku.contains_key(sku) {
            cache.by_sku.clear();
        }
        cache.by_sku.insert(sku.to_string(), value);
        value
    }

    /// Memoized container EV sale floor keyed by the same complete FVM/reference
    /// epoch used for [`Self::cached_sku_fvm_cents`]. The floor depends only on
    /// catalog container metadata/drop tables, config rules and drop-target FVM
    /// and reference prices; all of those are part of [`SkuFvmEpoch`]. Clone
    /// resets the cache and snapshot serialization excludes it.
    pub(crate) fn cached_container_sale_floor_cents(
        &self,
        sku: &str,
        compute: impl FnOnce() -> Option<i64>,
    ) -> Option<i64> {
        let epoch = SkuFvmEpoch {
            base: DerivedFastCache::epoch_for(self),
            market: self.market.identity(),
        };
        {
            let cache = self
                .transient_caches
                .container_floors
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            if cache.epoch == Some(epoch)
                && let Some(value) = cache.by_sku.get(sku)
            {
                return *value;
            }
        }
        let value = compute();
        let mut cache = self
            .transient_caches
            .container_floors
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if cache.epoch != Some(epoch) {
            cache.by_sku.clear();
            cache.basis_by_sku.clear();
            cache.epoch = Some(epoch);
        }
        if cache.by_sku.len() >= 4_096 && !cache.by_sku.contains_key(sku) {
            cache.by_sku.clear();
        }
        cache.by_sku.insert(sku.to_string(), value);
        value
    }

    /// Shares one per-tick container EV drop-target price-basis map across
    /// every container floor computed in the same FVM/reference epoch. The map
    /// is cleared with the floor cache on any epoch change or clone reset.
    pub(crate) fn with_container_floor_basis<R>(
        &self,
        compute: impl FnOnce(&mut FastHashMap<String, i64>) -> R,
    ) -> R {
        let epoch = SkuFvmEpoch {
            base: DerivedFastCache::epoch_for(self),
            market: self.market.identity(),
        };
        let mut cache = self
            .transient_caches
            .container_floors
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if cache.epoch != Some(epoch) {
            cache.by_sku.clear();
            cache.basis_by_sku.clear();
            cache.epoch = Some(epoch);
        }
        compute(&mut cache.basis_by_sku)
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

#[cfg(test)]
mod tests {
    use crate::market::state::SkuMarketState;
    use crate::vault::supply::SupplyTier;
    use crate::world::{World, initialize_new_world};
    use crate::world_events::{EventEffects, WorldEvent};

    const T0: i64 = 1_700_006_400_000;

    fn test_world() -> World {
        let (catalog, content) = crate::test_support::load_curated_catalog_and_content();
        let config = content.config.clone();
        initialize_new_world(&catalog, &content, &config, 730, T0).expect("world")
    }

    fn assert_matches_cold(world: &World, skus: &[String]) {
        let cold = world.clone();
        assert!(
            cold.transient_caches
                .derived_fast
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .by_sku
                .is_empty(),
            "world clone must reset the fast derived cache"
        );
        for sku in skus {
            assert_eq!(
                world.derived_market_state(sku),
                cold.derived_market_state(sku),
                "fast derived cache diverged from cold computation for {sku}"
            );
            assert_eq!(
                world.sku_fvm_cents(sku),
                cold.sku_fvm_cents(sku),
                "cached sku fvm diverged from cold computation for {sku}"
            );
        }
    }

    #[test]
    #[allow(clippy::too_many_lines)]
    fn fast_derived_cache_matches_cold_and_invalidates_on_state_changes() {
        let mut world = test_world();
        let mut skus: Vec<String> = world.catalog.skus.keys().take(48).cloned().collect();
        skus.extend(world.market.skus.keys().take(16).cloned());
        skus.sort();
        skus.dedup();
        assert!(!skus.is_empty());

        // Warm the fast memo and compare with a cold world clone.
        for sku in &skus {
            let first = world.derived_market_state(sku).expect("derived");
            let second = world.derived_market_state(sku).expect("cached derived");
            assert_eq!(first, second);
        }
        assert_matches_cold(&world, &skus);

        // Unknown SKUs return InvalidSku and are never memoized.
        let missing = "__missing_fast_derived_sku__";
        assert!(world.derived_market_state(missing).is_err());
        assert!(
            !world
                .transient_caches
                .derived_fast
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .by_sku
                .contains_key(missing)
        );

        // World time change invalidates the epoch.
        world.world_time_ms = world.world_time_ms.saturating_add(1_234_567);
        assert_matches_cold(&world, &skus);

        // Dynamics phase mutation invalidates the non-touched memo.
        world.market.make_mut().dynamics_speed_time_ms =
            world.market.dynamics_speed_time_ms.saturating_add(300_000);
        assert_matches_cold(&world, &skus);

        // Touched market state is deterministic, non-empty, bypasses the
        // non-touched memo, and still invalidates the sku_fvm memo when mutated.
        let touched_sku = world
            .catalog
            .skus
            .keys()
            .find(|sku| !skus.contains(sku))
            .cloned()
            .expect("non-touched fixture sku");
        world
            .market
            .make_mut()
            .skus
            .insert(touched_sku.clone(), SkuMarketState::seeded(12_345));
        let touched = world
            .derived_market_state(&touched_sku)
            .expect("touched derived");
        assert_eq!(touched.fvm_cents, 12_345);
        assert!(
            !world
                .transient_caches
                .derived_fast
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .by_sku
                .contains_key(&touched_sku),
            "touched SKU must bypass the non-touched derived memo"
        );
        assert_eq!(world.sku_fvm_cents(&touched_sku), 12_345);
        assert_matches_cold(&world, std::slice::from_ref(&touched_sku));
        {
            let market = world.market.make_mut();
            let state = market.skus.get_mut(&touched_sku).expect("touched state");
            state.fvm_cents = state.fvm_cents.saturating_add(777_777);
            state.reference_price_cents = state.reference_price_cents.saturating_add(111_111);
        }
        assert_matches_cold(&world, std::slice::from_ref(&touched_sku));

        // Supply-tier, supply-ledger, fundamental, event, speed and seed
        // mutations each invalidate the relevant valuation epoch inputs.
        // Keep min_price low during these checks so anchor clamping cannot mask
        // a stale cache result; assert the derived state actually changed
        // before comparing against a cold world clone.
        let target_sku = skus[0].clone();
        let before = world
            .derived_market_state(&target_sku)
            .expect("derived before supply-tier mutation");
        let next_tier = match world.market.supply_tiers.get(&target_sku).copied() {
            Some(SupplyTier::Finite | SupplyTier::Scarce | SupplyTier::Thin) => {
                SupplyTier::Abundant
            }
            _ => SupplyTier::Finite,
        };
        world
            .market
            .make_mut()
            .supply_tiers
            .insert(target_sku.clone(), next_tier);
        let after = world
            .derived_market_state(&target_sku)
            .expect("derived after supply-tier mutation");
        assert_ne!(
            before, after,
            "supply-tier mutation must change the derived state"
        );
        assert_matches_cold(&world, &skus);

        let before = world
            .derived_market_state(&target_sku)
            .expect("derived before ledger mutation");
        world
            .supply_ledger
            .make_mut()
            .skus
            .entry(target_sku.clone())
            .or_default()
            .lazy_house_issued_units = 10;
        let after = world
            .derived_market_state(&target_sku)
            .expect("derived after ledger mutation");
        assert_ne!(
            before, after,
            "supply-ledger mutation must change the derived state"
        );
        assert_matches_cold(&world, &skus);

        let before = world
            .derived_market_state(&target_sku)
            .expect("derived before fundamental mutation");
        world
            .fundamentals
            .make_mut()
            .skus
            .entry(target_sku.clone())
            .or_default()
            .burned_units = 1_000;
        let after = world
            .derived_market_state(&target_sku)
            .expect("derived after fundamental mutation");
        assert_ne!(
            before, after,
            "fundamental pressure mutation must change the derived state"
        );
        assert_matches_cold(&world, &skus);

        let before = world
            .derived_market_state(&target_sku)
            .expect("derived before event mutation");
        let now = world.world_time_ms;
        world.world_events.make_mut().events.push(WorldEvent {
            id: "epoch-event".to_string(),
            template_id: "epoch-event".to_string(),
            kind: "flash".to_string(),
            name: "Epoch Event".to_string(),
            description: String::new(),
            tier: "flash".to_string(),
            source: "manual".to_string(),
            start_at_ms: now - 1,
            end_at_ms: now + 86_400_000,
            announced_at_ms: now - 1,
            params: serde_json::Value::Null,
            targets: vec![target_sku.clone()],
            categories: Vec::new(),
            summary: String::new(),
            headline: String::new(),
            effects: EventEffects {
                reference_shock_bps: 800,
                ..EventEffects::default()
            },
            news_id: None,
            finalized: false,
            boom_id: None,
        });
        let after = world
            .derived_market_state(&target_sku)
            .expect("derived after event mutation");
        assert_ne!(
            before, after,
            "event mutation must change the derived state"
        );
        assert_matches_cold(&world, &skus);

        let before = world
            .derived_market_state(&target_sku)
            .expect("derived before speed mutation");
        world.speed = world.speed.saturating_add(4);
        let after = world
            .derived_market_state(&target_sku)
            .expect("derived after speed mutation");
        assert_ne!(
            before, after,
            "speed mutation must change the derived state"
        );
        assert_matches_cold(&world, &skus);

        let before = world
            .derived_market_state(&target_sku)
            .expect("derived before seed mutation");
        {
            let market = world.market.make_mut();
            let seed = market
                .seeds
                .get_mut(&target_sku)
                .expect("target sku seed row");
            seed.seed_price_cents = seed.seed_price_cents.saturating_add(10_000);
        }
        let after = world
            .derived_market_state(&target_sku)
            .expect("derived after seed mutation");
        assert_ne!(
            before, after,
            "seed price mutation above min_price must change the derived state"
        );
        assert_matches_cold(&world, &skus);

        // Rules mutation invalidates the epoch.
        let before = world
            .derived_market_state(&target_sku)
            .expect("derived before rules mutation");
        let next_min_price = world
            .rules
            .valuation
            .reference
            .min_price_cents
            .saturating_add(500_000);
        world.rules.make_mut().valuation.reference.min_price_cents = next_min_price;
        let after = world
            .derived_market_state(&target_sku)
            .expect("derived after rules mutation");
        assert_ne!(
            before, after,
            "rules mutation must change the derived state"
        );
        assert_matches_cold(&world, &skus);

        // Transient caches remain excluded from clone/equality semantics.
        let clone = world.clone();
        assert_eq!(world, clone);
        assert!(
            clone
                .transient_caches
                .derived_fast
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .epoch
                .is_none()
        );
        assert!(clone.transient_caches.derived_markets.lock().is_ok());
    }

    #[test]
    #[allow(clippy::too_many_lines)]
    fn container_floor_cache_reuses_and_invalidates_every_epoch_input() {
        use std::sync::Arc;

        let mut world = test_world();
        let sku = world
            .catalog
            .containers_by_sku
            .keys()
            .next()
            .cloned()
            .expect("curated container sku");
        let target = world.catalog.skus.keys().next().cloned().expect("sku");
        let calls = std::cell::Cell::new(0_u64);
        let compute = |world: &World| {
            world.cached_container_sale_floor_cents(&sku, || {
                let next = calls.get() + 1;
                calls.set(next);
                Some(i64::try_from(next).unwrap_or(i64::MAX))
            })
        };
        let _ = compute(&world);
        let _ = compute(&world);
        assert_eq!(
            calls.get(),
            1,
            "unchanged epoch must reuse the cached floor"
        );
        assert_eq!(world, world.clone(), "cache must be excluded from equality");
        {
            let clone = world.clone();
            assert!(
                clone
                    .transient_caches
                    .container_floors
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner)
                    .epoch
                    .is_none(),
                "clone must reset the container floor cache"
            );
            let _ = compute(&clone);
            assert_eq!(
                calls.get(),
                2,
                "clone must recompute instead of sharing cache"
            );
        }

        let next_edge = world
            .rules
            .crafting
            .containers
            .ev_house_edge_bps
            .saturating_add(1);
        world.rules.make_mut().crafting.containers.ev_house_edge_bps = next_edge;
        let _ = compute(&world);
        assert_eq!(calls.get(), 3, "rules mutation must invalidate the epoch");

        world.world_time_ms = world.world_time_ms.saturating_add(1);
        let _ = compute(&world);
        assert_eq!(
            calls.get(),
            4,
            "world time mutation must invalidate the epoch"
        );

        world.seed = world.seed.wrapping_add(1);
        let _ = compute(&world);
        assert_eq!(calls.get(), 5, "seed mutation must invalidate the epoch");

        let next_speed_time = world.market.dynamics_speed_time_ms.saturating_add(1);
        world.market.make_mut().dynamics_speed_time_ms = next_speed_time;
        let _ = compute(&world);
        assert_eq!(
            calls.get(),
            6,
            "market slot mutation must invalidate the epoch"
        );

        world
            .market
            .make_mut()
            .supply_tiers
            .insert(target.clone(), SupplyTier::Abundant);
        let _ = compute(&world);
        assert_eq!(
            calls.get(),
            7,
            "supply tier mutation must invalidate the epoch"
        );

        let next_reference = world
            .market
            .pricebook_references
            .get(&target)
            .copied()
            .unwrap_or(123)
            + 1;
        world
            .market
            .make_mut()
            .pricebook_references
            .insert(target.clone(), next_reference);
        let _ = compute(&world);
        assert_eq!(
            calls.get(),
            8,
            "market reference mutation must invalidate the epoch"
        );

        world.catalog = Arc::new((*world.catalog).clone());
        let _ = compute(&world);
        assert_eq!(
            calls.get(),
            9,
            "catalog replacement must invalidate the epoch"
        );
        let cached = world
            .transient_caches
            .container_floors
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        assert_eq!(cached.by_sku.get(&sku).copied(), Some(Some(9)));
    }

    #[test]
    fn quiet_stackables_cache_reuses_catalog_and_resets_on_clone_or_replacement() {
        use std::sync::Arc;

        let world = test_world();
        let expected: Vec<String> = world
            .catalog
            .skus
            .iter()
            .filter(|(id, meta)| {
                meta.stackable && world.is_sku_tradable(id) && meta.seed_price_cents <= 5_000
            })
            .map(|(id, _)| id.clone())
            .collect();
        assert!(!expected.is_empty());
        let first = world.quiet_indication_stackables();
        assert_eq!(first.as_ref(), &expected);
        let second = world.quiet_indication_stackables();
        assert!(
            Arc::ptr_eq(&first, &second),
            "unchanged catalog identity must reuse the cached stackable pool"
        );
        let clone = world.clone();
        let clone_list = clone.quiet_indication_stackables();
        assert!(
            !Arc::ptr_eq(&first, &clone_list),
            "world clone must reset the transient quiet stackable cache"
        );
        assert_eq!(clone_list.as_ref(), first.as_ref());
        let mut replaced = world;
        replaced.catalog = Arc::new((*replaced.catalog).clone());
        let replaced_list = replaced.quiet_indication_stackables();
        assert!(
            !Arc::ptr_eq(&first, &replaced_list),
            "catalog replacement must rebuild the cached stackable pool"
        );
        assert_eq!(replaced_list.as_ref(), first.as_ref());
        assert_eq!(replaced, replaced.clone());
    }

    #[test]
    fn fast_derived_with_seed_memo_keys_seed_inputs() {
        let world = test_world();
        let sku = world
            .market
            .seeds
            .keys()
            .find(|sku| !world.market.skus.contains_key(*sku))
            .cloned()
            .expect("non-touched seeded sku");
        let seed_a = world.market.seeds.get(&sku).cloned().expect("catalog seed");
        let mut seed_b = seed_a.clone();
        seed_b.seed_price_cents = seed_a
            .seed_price_cents
            .saturating_mul(2)
            .saturating_add(100);
        seed_b.liquidity_tier = if seed_a.liquidity_tier == "high" {
            "low".to_string()
        } else {
            "high".to_string()
        };
        let cold = world.clone();
        let expected_a = cold.derived_market_state_with_seed(&sku, &seed_a);
        let expected_b = cold.derived_market_state_with_seed(&sku, &seed_b);
        assert_ne!(expected_a, expected_b);

        assert_eq!(
            world.derived_market_state_with_seed(&sku, &seed_a),
            expected_a
        );
        assert_eq!(
            world.derived_market_state_with_seed(&sku, &seed_b),
            expected_b
        );
        // Alternating memo hits keep the two seed rows distinct.
        assert_eq!(
            world.derived_market_state_with_seed(&sku, &seed_a),
            expected_a
        );
        assert_eq!(
            world.derived_market_state_with_seed(&sku, &seed_b),
            expected_b
        );

        // Same price, different liquidity tier; and same tier, different price.
        let mut seed_tier = seed_a.clone();
        seed_tier.liquidity_tier = if seed_a.liquidity_tier == "high" {
            "low".to_string()
        } else {
            "high".to_string()
        };
        assert_eq!(
            world.derived_market_state_with_seed(&sku, &seed_tier),
            cold.derived_market_state_with_seed(&sku, &seed_tier)
        );
        let mut seed_price = seed_a.clone();
        seed_price.seed_price_cents = seed_a.seed_price_cents.saturating_add(50_000);
        assert_eq!(
            world.derived_market_state_with_seed(&sku, &seed_price),
            cold.derived_market_state_with_seed(&sku, &seed_price)
        );
    }
}
