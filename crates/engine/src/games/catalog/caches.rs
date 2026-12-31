use std::sync::Arc;
use std::sync::atomic::Ordering;

use domain::content::config::CraftingConfig;
use domain::games::ELIGIBLE_GAME_CATEGORIES;

use crate::error::WorldError;
use crate::games::value::{
    expected_float_premium_bps_exact, expected_pattern_premium_bps_exact, unique_authored_bounds,
};

use super::artifact::{GamesCatalog, premium_caps};
use super::{UPGRADER_DEMAND_POOL_LIMIT, UpgraderDemandCandidate};

impl GamesCatalog {
    /// Returns the bounded cached Upgrader demand-target pool for the
    /// attached catalog. Built once via a single catalog pass (counted by
    /// `upgrader_demand_catalog_scans`) and deterministically stratified across
    /// seed-price ranks into at most [`UPGRADER_DEMAND_POOL_LIMIT`] entries.
    ///
    /// # Errors
    ///
    /// Returns [`WorldError::GamesUnavailable`] when no catalog index is
    /// bound.
    pub(crate) fn upgrader_demand_pool(
        &self,
    ) -> Result<Arc<Vec<UpgraderDemandCandidate>>, WorldError> {
        if let Some(pool) = self
            .upgrader_demand_pool
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .as_ref()
            .cloned()
        {
            return Ok(pool);
        }
        let catalog = self
            .catalog
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .as_ref()
            .cloned()
            .ok_or(WorldError::GamesUnavailable)?;
        self.upgrader_demand_catalog_scans
            .fetch_add(1, Ordering::Relaxed);
        let mut all: Vec<(i64, String)> = Vec::new();
        for (sku, meta) in &catalog.skus {
            if !ELIGIBLE_GAME_CATEGORIES.contains(&meta.category.as_str()) {
                continue;
            }
            if !meta.stackable && unique_authored_bounds(meta).is_err() {
                continue;
            }
            all.push((meta.seed_price_cents.max(0), sku.clone()));
        }
        all.sort_by(|left, right| left.0.cmp(&right.0).then_with(|| left.1.cmp(&right.1)));
        let mut pool = Vec::with_capacity(all.len().min(UPGRADER_DEMAND_POOL_LIMIT));
        if all.len() <= UPGRADER_DEMAND_POOL_LIMIT {
            pool.extend(
                all.into_iter()
                    .map(|(seed_price_cents, sku)| UpgraderDemandCandidate {
                        sku,
                        seed_price_cents,
                    }),
            );
        } else {
            let last = all.len() - 1;
            let denom = UPGRADER_DEMAND_POOL_LIMIT - 1;
            for slot in 0..UPGRADER_DEMAND_POOL_LIMIT {
                let index = if slot == 0 {
                    0
                } else if slot == denom {
                    last
                } else {
                    slot.saturating_mul(last) / denom
                };
                if let Some((seed_price_cents, sku)) = all.get(index) {
                    pool.push(UpgraderDemandCandidate {
                        sku: sku.clone(),
                        seed_price_cents: *seed_price_cents,
                    });
                }
            }
        }
        let pool = Arc::new(pool);
        {
            let mut guard = self
                .upgrader_demand_pool
                .write()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            if let Some(existing) = guard.as_ref() {
                return Ok(existing.clone());
            }
            *guard = Some(pool.clone());
        }
        self.upgrader_demand_pool_builds
            .fetch_add(1, Ordering::Relaxed);
        Ok(pool)
    }

    /// Number of full-catalog scans performed to build demand target pools.
    #[doc(hidden)]
    #[must_use]
    pub fn upgrader_demand_catalog_scans(&self) -> u64 {
        self.upgrader_demand_catalog_scans.load(Ordering::Relaxed)
    }

    /// Number of demand target pools built for this catalog instance.
    #[doc(hidden)]
    #[must_use]
    pub fn upgrader_demand_pool_builds(&self) -> u64 {
        self.upgrader_demand_pool_builds.load(Ordering::Relaxed)
    }

    /// Current bounded demand target pool length (0 before first build).
    #[doc(hidden)]
    #[must_use]
    pub fn upgrader_demand_pool_len(&self) -> usize {
        self.upgrader_demand_pool
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .as_ref()
            .map_or(0, |pool| pool.len())
    }

    /// Number of candidate target checks performed by demand planners.
    #[doc(hidden)]
    #[must_use]
    pub fn upgrader_demand_candidate_checks(&self) -> u64 {
        self.upgrader_demand_candidate_checks
            .load(Ordering::Relaxed)
    }

    /// Records one bounded candidate check performed by a demand planner.
    pub(crate) fn note_upgrader_demand_candidate_check(&self) {
        self.upgrader_demand_candidate_checks
            .fetch_add(1, Ordering::Relaxed);
    }

    /// Returns cached exact expected float/pattern premiums in bps as
    /// `(E_float_num, E_float_den, E_pattern_num, E_pattern_den)`.
    ///
    /// Entries are keyed by `(sku, float_premium_max_bps,
    /// pattern_premium_max_bps, total_premium_cap_bps)` and bounded by the
    /// attached catalog SKU count. The cache is transient and never persisted.
    ///
    /// # Errors
    ///
    /// Returns [`WorldError::GamesUnavailable`] when no catalog index is
    /// attached, and propagates Task 2 valuation errors for unknown SKUs or
    /// vanilla/no-float uniques.
    pub fn cached_expected_premiums_bps_exact(
        &self,
        crafting: &CraftingConfig,
        sku: &str,
    ) -> Result<(i128, i128, i128, i128), WorldError> {
        let (float_cap, pattern_cap, total_cap) = premium_caps(crafting);
        let key = (sku.to_string(), float_cap, pattern_cap, total_cap);
        {
            let cache = self
                .expected_premium_cache
                .read()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            if let Some(value) = cache.get(&key) {
                return Ok(*value);
            }
        }
        let catalog = self
            .catalog
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .as_ref()
            .cloned()
            .ok_or(WorldError::GamesUnavailable)?;
        let float = expected_float_premium_bps_exact(&catalog, crafting, sku)?;
        let pattern = expected_pattern_premium_bps_exact(&catalog, crafting, sku)?;
        self.expected_premium_computes
            .fetch_add(1, Ordering::Relaxed);
        let value = (float.0, float.1, pattern.0, pattern.1);
        let max_entries = catalog.skus.len();
        let mut cache = self
            .expected_premium_cache
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if cache.len() < max_entries && !cache.contains_key(&key) {
            cache.insert(key, value);
        }
        Ok(value)
    }

    /// Number of cached expected-premium entries (diagnostics for bounded
    /// cache tests; the cache is transient and omitted from snapshots).
    #[doc(hidden)]
    #[must_use]
    pub fn expected_premium_cache_len(&self) -> usize {
        self.expected_premium_cache
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .len()
    }

    /// Number of closed-form expected-premium computations performed by this
    /// shared catalog's bounded cache (diagnostics for cache tests).
    #[doc(hidden)]
    #[must_use]
    pub fn expected_premium_cache_computes(&self) -> u64 {
        self.expected_premium_computes.load(Ordering::Relaxed)
    }
}
