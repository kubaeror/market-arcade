use super::keys::SkuFvmEpoch;
use super::market::DerivedFastCache;
use crate::util::FastHashMap;
use crate::world::World;

#[derive(Default)]
pub(super) struct SkuFvmCache {
    epoch: Option<SkuFvmEpoch>,
    by_sku: FastHashMap<String, i64>,
}

#[derive(Default)]
pub(super) struct ContainerFloorCache {
    pub(super) epoch: Option<SkuFvmEpoch>,
    pub(super) by_sku: FastHashMap<String, Option<i64>>,
    basis_by_sku: FastHashMap<String, i64>,
}

#[derive(Default)]
pub(crate) struct EventShockCache {
    pub(crate) epoch: Option<(i64, u64, u64)>,
    pub(crate) by_sku: FastHashMap<String, i64>,
}

impl World {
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
}
