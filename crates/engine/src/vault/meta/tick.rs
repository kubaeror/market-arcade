//! Deterministic meta tick: popularity smoothing, demand score updates and
//! target-stock smoothing.

use std::collections::BTreeMap;

use crate::catalog_index::SkuMeta;
use crate::market::state::SkuMarketState;
use crate::util::{FastHashMap, FastHashSet};
use crate::vault::state::SkuVaultState;
use crate::vault::supply::{STICKER_CATEGORY, SupplyTier};
use crate::vault::virtual_stock::target_units_for_sku;

use super::composite::{
    base_target_units, composite_popularity_bps, mean_revert_popularity, next_demand_bps,
    next_target_units_micro, sold_24h,
};
use super::state::NEUTRAL_BPS;

struct MetaTickContext<'b> {
    cutoff: i64,
    base_high: u64,
    base_medium: u64,
    base_low: u64,
    /// Effective supply tiers in virtual mode; always `None` for curated
    /// worlds so curated non-sticker target math is unchanged.
    supply_tiers: Option<&'b BTreeMap<String, SupplyTier>>,
    seed: u64,
    vault_rules: &'b domain::content::config::VaultConfig,
}

#[allow(clippy::too_many_arguments)]
fn next_sku_meta(
    sku: &str,
    state: &SkuVaultState,
    meta_sku: &SkuMeta,
    seed_price: Option<i64>,
    market_state: Option<&SkuMarketState>,
    composite: i64,
    ctx: &MetaTickContext<'_>,
) -> (i64, i64) {
    let base_units = match ctx.supply_tiers.and_then(|tiers| tiers.get(sku).copied()) {
        Some(tier) => tier.target_units_for_category(meta_sku.stackable, &meta_sku.category),
        None if meta_sku.category == STICKER_CATEGORY => target_units_for_sku(
            ctx.vault_rules,
            ctx.seed,
            sku,
            meta_sku.stackable,
            &meta_sku.category,
            meta_sku.liquidity_tier.as_str(),
            None,
        ),
        None => base_target_units(
            meta_sku.liquidity_tier.as_str(),
            ctx.base_high,
            ctx.base_medium,
            ctx.base_low,
        ),
    };
    let sold_24h = sold_24h(state, ctx.cutoff);
    let current_demand = state.demand_bps;
    let target_units = (state.target_units_micro / 1_000_000).max(1);
    let (fvm, reference) = if let Some(sku_state) = market_state {
        (
            sku_state.fvm_cents.max(1),
            sku_state.reference_price_cents.max(1),
        )
    } else {
        let fvm = seed_price.unwrap_or(1);
        (fvm, fvm)
    };
    let new_demand = next_demand_bps(
        composite,
        current_demand,
        sold_24h,
        target_units,
        fvm,
        reference,
    );
    let new_target = next_target_units_micro(state.target_units_micro, base_units, new_demand);
    (new_demand, new_target)
}

impl crate::world::World {
    /// Demand label for UI cards (`heating`, `steady`, `cooling`).
    #[must_use]
    pub fn demand_label(demand_bps: i64) -> &'static str {
        if demand_bps >= 11_000 {
            "heating"
        } else if demand_bps <= 9_000 {
            "cooling"
        } else {
            "steady"
        }
    }

    /// Deterministic meta tick: mean-reverts popularity, folds event hooks,
    /// updates every SKU's `demand_score` and smooths `S*`.
    #[allow(clippy::too_many_lines)]
    pub fn update_vault_meta_tick(&mut self, tick_index: u64) {
        self.ensure_vault_meta_initialized();
        self.apply_vault_meta_events();
        // Mean reversion across popularity maps in one pass (no per-SKU
        // allocation): revert every non-neutral value, track whether any
        // remain non-neutral, and collect the surviving non-neutral keys so
        // composite building only has to evaluate bases that actually changed.
        let mut dirty_categories: Vec<String> = Vec::new();
        let mut dirty_collections: Vec<String> = Vec::new();
        let mut dirty_families: Vec<String> = Vec::new();
        let mut dirty_weapons: Vec<String> = Vec::new();
        let all_neutral = {
            let vault = &mut *self.vault;
            let meta = &mut vault.meta;
            let mut all_neutral = true;
            let mut sweep = |map: &mut BTreeMap<String, i64>, dirty: &mut Vec<String>| {
                for (key, value) in map.iter_mut() {
                    if *value != NEUTRAL_BPS {
                        *value = mean_revert_popularity(*value);
                        if *value != NEUTRAL_BPS {
                            all_neutral = false;
                            dirty.push(key.clone());
                        }
                    }
                }
            };
            sweep(&mut meta.category_bps, &mut dirty_categories);
            sweep(&mut meta.collection_bps, &mut dirty_collections);
            sweep(&mut meta.family_bps, &mut dirty_families);
            sweep(&mut meta.weapon_bps, &mut dirty_weapons);
            all_neutral
        };
        let now = self.world_time_ms;
        let cutoff = now.saturating_sub(crate::vault::intake::DAY_MS);
        let configured = &self.rules.vault.intake.base_target_units;
        let base_high = configured.get("high").copied().unwrap_or(6).max(1);
        let base_medium = configured.get("medium").copied().unwrap_or(6).max(1);
        let base_low = configured.get("low").copied().unwrap_or(6).max(1);
        let virtual_tiers = self.vault_virtual_stock_enabled();
        let dirty_categories_set: FastHashSet<&str> =
            dirty_categories.iter().map(String::as_str).collect();
        let dirty_collections_set: FastHashSet<&str> =
            dirty_collections.iter().map(String::as_str).collect();
        let dirty_families_set: FastHashSet<&str> =
            dirty_families.iter().map(String::as_str).collect();
        let dirty_weapons_set: FastHashSet<&str> =
            dirty_weapons.iter().map(String::as_str).collect();
        let catalog = &self.catalog;
        let market = &self.market;
        let seed = self.seed;
        let vault_rules = &self.rules.vault;
        let vault = &mut *self.vault;
        let skus = &mut vault.skus;
        let meta = &vault.meta;
        let ctx = MetaTickContext {
            cutoff,
            base_high,
            base_medium,
            base_low,
            supply_tiers: virtual_tiers.then_some(&market.supply_tiers),
            seed,
            vault_rules,
        };
        let mut composites: FastHashMap<&str, i64> = FastHashMap::default();
        for (sku, state) in skus.iter_mut() {
            if state.buyback_pressure_bps > 0 {
                let decay = (state.buyback_pressure_bps / 64).max(1);
                state.buyback_pressure_bps = (state.buyback_pressure_bps - decay).max(0);
            }
            let Some(meta_sku) = catalog.sku(sku) else {
                continue;
            };
            let seed_price = market
                .seeds
                .get(sku)
                .map(|seed| seed.seed_price_cents.max(1));
            let market_state = market.skus.get(sku);
            let base_id = meta_sku.base_id.as_str();
            let composite = if all_neutral {
                NEUTRAL_BPS
            } else if let Some(composite) = composites.get(base_id) {
                *composite
            } else {
                let base_meta = catalog.base(base_id);
                let dirty = if let Some(base) = base_meta {
                    (!dirty_categories_set.is_empty()
                        && dirty_categories_set.contains(base.category.as_str()))
                        || (!dirty_collections_set.is_empty()
                            && base.collection.as_deref().is_some_and(|collection| {
                                dirty_collections_set.contains(collection)
                            }))
                        || dirty_families_set.contains(base_id)
                        || (!dirty_weapons_set.is_empty()
                            && base
                                .weapon
                                .as_deref()
                                .is_some_and(|weapon| dirty_weapons_set.contains(weapon)))
                } else {
                    (!dirty_categories_set.is_empty()
                        && dirty_categories_set.contains(meta_sku.category.as_str()))
                        || (!dirty_collections_set.is_empty()
                            && meta_sku.collection.as_deref().is_some_and(|collection| {
                                dirty_collections_set.contains(collection)
                            }))
                        || dirty_families_set.contains(base_id)
                };
                let composite = if dirty {
                    if let Some(base) = base_meta {
                        composite_popularity_bps(
                            meta,
                            &base.category,
                            base.collection.as_deref(),
                            base_id,
                            base.weapon.as_deref(),
                        )
                    } else {
                        composite_popularity_bps(
                            meta,
                            &meta_sku.category,
                            meta_sku.collection.as_deref(),
                            base_id,
                            None,
                        )
                    }
                } else {
                    NEUTRAL_BPS
                };
                composites.insert(base_id, composite);
                composite
            };
            let (new_demand, new_target) = next_sku_meta(
                sku,
                state,
                meta_sku,
                seed_price,
                market_state,
                composite,
                &ctx,
            );
            state.demand_bps = new_demand;
            state.target_units_micro = new_target;
        }
        self.vault.meta.last_tick_index = i64::try_from(tick_index).unwrap_or(i64::MAX);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::load_curated_catalog_and_content;
    use crate::util::FastHashSet;
    use crate::world::initialize_new_world;

    #[test]
    #[allow(clippy::too_many_lines)]
    fn lazy_composite_matches_dirty_key_precompute() {
        let (catalog, content) = load_curated_catalog_and_content();
        let mut world =
            initialize_new_world(&catalog, &content, &content.config, 730, 1_700_006_400_000)
                .expect("world");
        world.ensure_vault_meta_initialized();
        let category_keys: Vec<String> = world
            .vault
            .meta
            .category_bps
            .keys()
            .take(2)
            .cloned()
            .collect();
        for (index, key) in category_keys.iter().enumerate() {
            let value = if index == 0 { 15_000 } else { NEUTRAL_BPS + 25 };
            world.vault.meta.category_bps.insert(key.clone(), value);
        }
        let collection_keys: Vec<String> = world
            .vault
            .meta
            .collection_bps
            .keys()
            .take(2)
            .cloned()
            .collect();
        for (index, key) in collection_keys.iter().enumerate() {
            let value = if index == 0 { 8_000 } else { NEUTRAL_BPS + 17 };
            world.vault.meta.collection_bps.insert(key.clone(), value);
        }
        let family_keys: Vec<String> = world
            .vault
            .meta
            .family_bps
            .keys()
            .step_by(97)
            .take(4)
            .cloned()
            .collect();
        for (index, key) in family_keys.iter().enumerate() {
            let value = if index % 2 == 0 {
                12_345
            } else {
                NEUTRAL_BPS + 3
            };
            world.vault.meta.family_bps.insert(key.clone(), value);
        }
        if let Some(key) = world.vault.meta.weapon_bps.keys().next().cloned() {
            world.vault.meta.weapon_bps.insert(key, 13_000);
        }
        let meta = &world.vault.meta;
        let dirty_categories: FastHashSet<&str> = meta
            .category_bps
            .iter()
            .filter(|(_, value)| **value != NEUTRAL_BPS)
            .map(|(key, _)| key.as_str())
            .collect();
        let dirty_collections: FastHashSet<&str> = meta
            .collection_bps
            .iter()
            .filter(|(_, value)| **value != NEUTRAL_BPS)
            .map(|(key, _)| key.as_str())
            .collect();
        let dirty_families: FastHashSet<&str> = meta
            .family_bps
            .iter()
            .filter(|(_, value)| **value != NEUTRAL_BPS)
            .map(|(key, _)| key.as_str())
            .collect();
        let dirty_weapons: FastHashSet<&str> = meta
            .weapon_bps
            .iter()
            .filter(|(_, value)| **value != NEUTRAL_BPS)
            .map(|(key, _)| key.as_str())
            .collect();
        let mut old: std::collections::HashMap<&str, (i64, String)> =
            std::collections::HashMap::new();
        for sku in world.vault.skus.keys() {
            let Some(meta_sku) = world.catalog.sku(sku) else {
                continue;
            };
            let base_id = meta_sku.base_id.as_str();
            if old.contains_key(base_id) {
                continue;
            }
            let base_meta = world.catalog.base(base_id);
            let dirty = if let Some(base) = base_meta {
                (!dirty_categories.is_empty() && dirty_categories.contains(base.category.as_str()))
                    || (!dirty_collections.is_empty()
                        && base
                            .collection
                            .as_deref()
                            .is_some_and(|collection| dirty_collections.contains(collection)))
                    || dirty_families.contains(base_id)
                    || (!dirty_weapons.is_empty()
                        && base
                            .weapon
                            .as_deref()
                            .is_some_and(|weapon| dirty_weapons.contains(weapon)))
            } else {
                (!dirty_categories.is_empty()
                    && dirty_categories.contains(meta_sku.category.as_str()))
                    || (!dirty_collections.is_empty()
                        && meta_sku
                            .collection
                            .as_deref()
                            .is_some_and(|collection| dirty_collections.contains(collection)))
                    || dirty_families.contains(base_id)
            };
            let composite = if dirty {
                if let Some(base) = base_meta {
                    composite_popularity_bps(
                        meta,
                        &base.category,
                        base.collection.as_deref(),
                        base_id,
                        base.weapon.as_deref(),
                    )
                } else {
                    composite_popularity_bps(
                        meta,
                        &meta_sku.category,
                        meta_sku.collection.as_deref(),
                        base_id,
                        None,
                    )
                }
            } else {
                NEUTRAL_BPS
            };
            old.insert(base_id, (composite, sku.clone()));
        }
        assert!(!old.is_empty());
        for (base_id, (old_value, sku)) in old {
            let meta_sku = world.catalog.sku(&sku).expect("meta sku");
            let direct = if let Some(base) = world.catalog.base(base_id) {
                composite_popularity_bps(
                    &world.vault.meta,
                    &base.category,
                    base.collection.as_deref(),
                    base_id,
                    base.weapon.as_deref(),
                )
            } else {
                composite_popularity_bps(
                    &world.vault.meta,
                    &meta_sku.category,
                    meta_sku.collection.as_deref(),
                    base_id,
                    None,
                )
            };
            assert_eq!(old_value, direct, "composite mismatch for base {base_id}");
        }
        let sku_count = world.vault.skus.len();
        world.update_vault_meta_tick(42);
        assert_eq!(world.vault.meta.last_tick_index, 42);
        assert_eq!(world.vault.skus.len(), sku_count);
    }
}
