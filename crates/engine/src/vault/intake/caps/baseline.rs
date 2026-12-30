use std::collections::BTreeMap;

use crate::util::FastHashMap;
use crate::valuation::mul_div_sat;
use crate::vault::supply::SupplyTier;
use crate::vault::virtual_stock::{target_units_micro_for_sku, virtual_base_stock_with_profile};

use super::status::CapAcc;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct VaultVirtualBaselineKey {
    seed: u64,
    unique_low: u64,
    unique_high: u64,
    stack_low: u64,
    stack_high: u64,
    base_high: u64,
    base_medium: u64,
    base_low: u64,
    k_soft_bps: u64,
    k_hard_bps: u64,
    supply_tiers_len: usize,
    seeds_len: usize,
    supply_tiers_epoch: u64,
    seeds_epoch: u64,
    catalog_skus_len: usize,
    rarity_tiers_len: usize,
    min_price_cents: i64,
    collar_min_bps: u64,
    collar_max_bps: u64,
    standard_markup_bps: i64,
    supply_pressure_max_bps: u64,
    min_sale_cents: i64,
}

#[derive(Debug, Clone)]
pub(crate) struct VaultVirtualSkuBaseline {
    pub(crate) sku: String,
    pub(crate) state: crate::vault::state::IntakeState,
    pub(crate) base_stock: u64,
    pub(crate) seed_price_cents: i64,
    pub(crate) seed_liquidity_tier: String,
    pub(crate) supply_tier: Option<SupplyTier>,
    pub(crate) has_seed: bool,
    pub(crate) target_units_micro: i64,
    pub(crate) category: String,
    pub(crate) collection: Option<String>,
    pub(crate) tradable: bool,
    pub(crate) anchor_cents: i64,
    pub(crate) collar_min_cents: i64,
    pub(crate) collar_max_cents: i64,
    pub(crate) untouched_sale_bps: i64,
    pub(super) heuristic_unit_cents: i64,
    pub(super) reference_unit_cents: i64,
    pub(super) base_fvm_cents: i64,
}

#[derive(Debug, Clone)]
pub(crate) struct VaultVirtualBaseline {
    key: VaultVirtualBaselineKey,
    pub(super) by_category: BTreeMap<String, CapAcc>,
    pub(super) stock_fvm_total: i64,
    per_sku: FastHashMap<String, usize>,
    /// Baseline rows for every retail-sellable catalog SKU in sorted SKU order.
    entries: Vec<VaultVirtualSkuBaseline>,
}

impl VaultVirtualBaseline {
    pub(crate) fn state_for(&self, sku: &str) -> Option<crate::vault::state::IntakeState> {
        self.sku_baseline(sku).map(|baseline| baseline.state)
    }

    pub(crate) fn sku_baseline(&self, sku: &str) -> Option<&VaultVirtualSkuBaseline> {
        self.per_sku
            .get(sku)
            .and_then(|&index| self.entries.get(index))
    }

    pub(crate) fn entries(&self) -> &[VaultVirtualSkuBaseline] {
        &self.entries
    }
}

fn virtual_baseline_key(
    catalog: &crate::catalog_index::CatalogIndex,
    market: &crate::market::MarketState,
    rules: &crate::world::WorldRules,
    seed: u64,
) -> VaultVirtualBaselineKey {
    let initial = &rules.vault.intake.initial;
    let base = &rules.vault.intake.base_target_units;
    VaultVirtualBaselineKey {
        seed,
        unique_low: initial
            .unique_skin_stock_range
            .first()
            .copied()
            .unwrap_or(1),
        unique_high: initial.unique_skin_stock_range.get(1).copied().unwrap_or(6),
        stack_low: initial.stackable_stock_range.first().copied().unwrap_or(10),
        stack_high: initial.stackable_stock_range.get(1).copied().unwrap_or(60),
        base_high: base.get("high").copied().unwrap_or(6).max(1),
        base_medium: base.get("medium").copied().unwrap_or(6).max(1),
        base_low: base.get("low").copied().unwrap_or(6).max(1),
        k_soft_bps: rules.vault.intake.k_soft_bps,
        k_hard_bps: rules.vault.intake.k_hard_bps,
        supply_tiers_len: market.supply_tiers.len(),
        seeds_len: market.seeds.len(),
        supply_tiers_epoch: market.supply_tiers.epoch(),
        seeds_epoch: market.seeds.epoch(),
        catalog_skus_len: catalog.skus.len(),
        rarity_tiers_len: catalog.rarity_tiers.len(),
        min_price_cents: rules.valuation.reference.min_price_cents,
        collar_min_bps: rules.simulation.volatility.collar_min_bps,
        collar_max_bps: rules.simulation.volatility.collar_max_bps,
        standard_markup_bps: rules
            .difficulties
            .get("standard")
            .map_or(1_600, |anchors| anchors.vault_base_markup_bps.max(0)),
        supply_pressure_max_bps: rules.vault.pricing.supply_pressure_max_bps,
        min_sale_cents: rules.vault.pricing.min_sale_cents,
    }
}

#[allow(clippy::too_many_lines)]
fn build_vault_virtual_baseline(
    catalog: &crate::catalog_index::CatalogIndex,
    market: &crate::market::MarketState,
    rules: &crate::world::WorldRules,
    seed: u64,
    key: VaultVirtualBaselineKey,
) -> VaultVirtualBaseline {
    let mut by_category: BTreeMap<String, CapAcc> = BTreeMap::new();
    let mut per_sku: FastHashMap<String, usize> = FastHashMap::default();
    per_sku.reserve(catalog.skus.len());
    let mut entries: Vec<VaultVirtualSkuBaseline> = Vec::with_capacity(catalog.skus.len());
    let mut stock_fvm_total = 0i64;
    let mut seed_iter = market.seeds.iter().peekable();
    for (sku, meta) in &catalog.skus {
        let entry = by_category.entry(meta.category.clone()).or_default();
        entry.skus = entry.skus.saturating_add(1);
        if !catalog.sku_meta_is_retail_sellable(meta) {
            continue;
        }
        let sku_str = sku.as_str();
        while seed_iter.peek().is_some_and(|(k, _)| k.as_str() < sku_str) {
            seed_iter.next();
        }
        let seed_row = seed_iter.peek().filter(|(k, _)| k.as_str() == sku_str);
        let seed_price = seed_row.map(|(_, seed)| seed.seed_price_cents.max(1));
        let seed_liquidity_tier = seed_row.map_or_else(
            || meta.liquidity_tier.clone(),
            |(_, seed)| seed.liquidity_tier.clone(),
        );
        let supply_tier = market.supply_tiers.get(sku_str).copied();
        let reference_price = seed_price.unwrap_or(meta.seed_price_cents.max(1));
        let rarity_tier = catalog.sku_rarity_tier(meta);
        let stock = virtual_base_stock_with_profile(
            seed,
            &rules.vault,
            sku_str,
            meta.stackable,
            &meta.category,
            reference_price,
            rarity_tier,
            supply_tier,
        );
        let target_units_micro = target_units_micro_for_sku(
            &rules.vault,
            seed,
            sku_str,
            meta.stackable,
            &meta.category,
            reference_price,
            rarity_tier,
            supply_tier,
        );
        let intake_state = crate::vault::virtual_stock::intake_state_for_target(
            &rules.vault,
            target_units_micro,
            stock,
        );
        let stock_i64 = i64::try_from(stock).unwrap_or(i64::MAX);
        let unit_fvm = reference_price;
        let fvm = stock_i64.saturating_mul(unit_fvm);
        let heuristic_unit = meta.seed_price_cents.max(1);
        let reference_unit = reference_price;
        // Static untouched price-filter bounds matching derived dynamics
        // collars and neutral-demand sale pressure (keyed by pricing rules).
        let min_price = key.min_price_cents.max(1);
        let anchor = seed_price.unwrap_or(1).max(min_price);
        let collar_min_bps = i64::try_from(key.collar_min_bps)
            .unwrap_or(3_500)
            .clamp(1, 9_999);
        let collar_max_bps = i64::try_from(key.collar_max_bps)
            .unwrap_or(25_000)
            .max(10_001);
        let collar_min = crate::valuation::scale_bps(anchor, collar_min_bps).max(min_price);
        let collar_max = crate::valuation::scale_bps(anchor, collar_max_bps).max(collar_min);
        let target = (target_units_micro.max(1_000_000) / 1_000_000).max(1);
        let shortage_ratio = target.saturating_sub(stock_i64).clamp(-target, target);
        let supply_max = i64::try_from(key.supply_pressure_max_bps).unwrap_or(3_000);
        let supply_term = mul_div_sat(supply_max, shortage_ratio, target.max(1));
        let untouched_sale_bps = 10_000i64
            .saturating_add(key.standard_markup_bps)
            .saturating_add(supply_term)
            .max(500);
        let index = entries.len();
        entries.push(VaultVirtualSkuBaseline {
            sku: sku.clone(),
            state: intake_state,
            base_stock: stock,
            seed_price_cents: reference_price,
            seed_liquidity_tier,
            supply_tier,
            has_seed: seed_price.is_some(),
            target_units_micro,
            category: meta.category.clone(),
            collection: meta.collection.clone(),
            tradable: catalog.sku_meta_is_tradable(meta),
            anchor_cents: anchor,
            collar_min_cents: collar_min,
            collar_max_cents: collar_max,
            untouched_sale_bps,
            heuristic_unit_cents: heuristic_unit,
            reference_unit_cents: reference_unit,
            base_fvm_cents: fvm,
        });
        per_sku.insert(sku.clone(), index);
        entry.identified = entry.identified.saturating_add(1);
        entry.add_state(intake_state);
        entry.units = entry.units.saturating_add(stock);
        entry.fvm_cents = entry.fvm_cents.saturating_add(fvm);
        entry.heuristic_fvm_cents = entry
            .heuristic_fvm_cents
            .saturating_add(stock_i64.saturating_mul(heuristic_unit));
        entry.reference_fvm_cents = entry
            .reference_fvm_cents
            .saturating_add(stock_i64.saturating_mul(reference_unit));
        stock_fvm_total = stock_fvm_total.saturating_add(fvm);
    }
    VaultVirtualBaseline {
        key,
        by_category,
        stock_fvm_total,
        per_sku,
        entries,
    }
}

pub(crate) fn cached_vault_virtual_baseline(
    catalog: &crate::catalog_index::CatalogIndex,
    market: &crate::market::MarketState,
    rules: &crate::world::WorldRules,
    seed: u64,
) -> std::sync::Arc<VaultVirtualBaseline> {
    let key = virtual_baseline_key(catalog, market, rules, seed);
    {
        let guard = catalog
            .vault_virtual_baseline
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(cached) = guard.as_ref()
            && cached.key == key
        {
            return std::sync::Arc::clone(cached);
        }
    }
    let built = std::sync::Arc::new(build_vault_virtual_baseline(
        catalog, market, rules, seed, key,
    ));
    let mut guard = catalog
        .vault_virtual_baseline
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    *guard = Some(std::sync::Arc::clone(&built));
    built
}
