//! Deterministic meta tick: popularity smoothing, demand score updates and
//! target-stock smoothing.

use std::collections::{BTreeMap, HashMap};

use crate::catalog_index::{CatalogIndex, SkuMeta};
use crate::market::state::SkuMarketState;
use crate::vault::state::{MetaState, SkuVaultState};
use crate::vault::supply::{STICKER_CATEGORY, SupplyTier};
use crate::vault::virtual_stock::target_units_for_sku;

use super::composite::{
    all_popularity_neutral, base_target_units, composite_popularity_bps, mean_revert_popularity,
    next_demand_bps, next_target_units_micro, sold_24h,
};
use super::state::NEUTRAL_BPS;

struct MetaTickContext<'a, 'b> {
    meta: &'a MetaState,
    catalog: &'a CatalogIndex,
    all_neutral: bool,
    composites_by_base: &'b HashMap<&'a str, i64>,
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

fn next_sku_meta(
    sku: &str,
    state: &SkuVaultState,
    meta_sku: &SkuMeta,
    seed_price: Option<i64>,
    market_state: Option<&SkuMarketState>,
    ctx: &MetaTickContext<'_, '_>,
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
    let composite = if ctx.all_neutral {
        NEUTRAL_BPS
    } else if let Some(composite) = ctx
        .composites_by_base
        .get(meta_sku.base_id.as_str())
        .copied()
    {
        composite
    } else if let Some(base) = ctx.catalog.base(&meta_sku.base_id) {
        composite_popularity_bps(
            ctx.meta,
            &base.category,
            base.collection.as_deref(),
            &meta_sku.base_id,
            base.weapon.as_deref(),
        )
    } else {
        composite_popularity_bps(
            ctx.meta,
            &meta_sku.category,
            meta_sku.collection.as_deref(),
            &meta_sku.base_id,
            None,
        )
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
        // Mean reversion across popularity maps (no allocation per SKU). Most
        // ticks have all-neutral maps; skip the full mutate pass and second
        // neutral scan in that common case.
        let neutral_after_events = all_popularity_neutral(&self.vault.meta);
        let all_neutral = if neutral_after_events {
            true
        } else {
            let vault = &mut *self.vault;
            let meta = &mut vault.meta;
            for map in [
                &mut meta.category_bps,
                &mut meta.collection_bps,
                &mut meta.family_bps,
                &mut meta.weapon_bps,
            ] {
                for value in map.values_mut() {
                    if *value != NEUTRAL_BPS {
                        *value = mean_revert_popularity(*value);
                    }
                }
            }
            all_popularity_neutral(&self.vault.meta)
        };
        let now = self.world_time_ms;
        let cutoff = now.saturating_sub(crate::vault::intake::DAY_MS);
        let configured = &self.rules.vault.intake.base_target_units;
        let base_high = configured.get("high").copied().unwrap_or(6).max(1);
        let base_medium = configured.get("medium").copied().unwrap_or(6).max(1);
        let base_low = configured.get("low").copied().unwrap_or(6).max(1);
        let virtual_tiers = self.vault_virtual_stock_enabled();
        let catalog = &self.catalog;
        let market = &self.market;
        let seed = self.seed;
        let vault_rules = &self.rules.vault;
        let vault = &mut *self.vault;
        let skus = &mut vault.skus;
        let meta = &vault.meta;
        let composites_by_base: HashMap<&str, i64> = if all_neutral {
            HashMap::new()
        } else {
            let mut composites = HashMap::new();
            for sku in skus.keys() {
                let Some(meta_sku) = catalog.sku(sku) else {
                    continue;
                };
                let base_id = meta_sku.base_id.as_str();
                if composites.contains_key(base_id) {
                    continue;
                }
                let composite = if let Some(base) = catalog.base(base_id) {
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
                };
                composites.insert(base_id, composite);
            }
            composites
        };
        let ctx = MetaTickContext {
            meta,
            catalog,
            all_neutral,
            composites_by_base: &composites_by_base,
            cutoff,
            base_high,
            base_medium,
            base_low,
            supply_tiers: virtual_tiers.then_some(&market.supply_tiers),
            seed,
            vault_rules,
        };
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
            let (new_demand, new_target) =
                next_sku_meta(sku, state, meta_sku, seed_price, market_state, &ctx);
            state.demand_bps = new_demand;
            state.target_units_micro = new_target;
        }
        self.vault.meta.last_tick_index = i64::try_from(tick_index).unwrap_or(i64::MAX);
    }
}
