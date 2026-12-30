//! Intake caps, category status aggregation and target-stock helpers.

use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet};

use domain::content::CategoryCapConfig;

use super::{CategoryCapStatus, DAY_MS, IntakeState, NO_SALES_DAYS_OF_SUPPLY};
use crate::util::FastHashMap;
use crate::valuation::mul_div_sat;
use crate::vault::state::SkuVaultState;
use crate::vault::supply::SupplyTier;
use crate::vault::virtual_stock::{
    effective_reference_price_cents, intake_state_for_target, target_units_micro_for_sku,
    virtual_base_stock_with_profile,
};

/// Committed curated catalog SKU count used as the reference for scaling
/// configured category caps in virtual/large-catalog mode.
const CURATED_CATALOG_BASELINE_SKUS: u64 = 4_108;

/// Curated per-category SKU counts. In virtual mode the configured caps were
/// sized for the curated catalog; each category's effective cap scales with
/// its SKU count relative to this reference. Categories not present in the
/// curated catalog (e.g. `equipment`) fall back to the whole-catalog ratio.
const CURATED_CATEGORY_BASELINE_SKUS: &[(&str, u64)] = &[
    ("knives", 160),
    ("gloves", 80),
    ("rifles", 1_284),
    ("pistols", 1_046),
    ("smgs", 765),
    ("heavy", 522),
    ("stickers", 82),
    ("cases_capsules", 29),
    ("keys", 19),
    ("collectibles", 8),
    ("charms", 20),
    ("agents", 16),
    ("music_kits", 20),
    ("pins", 22),
    ("patches", 18),
    ("graffiti", 17),
];

/// Active ceiling for scaled virtual-mode house-capital share caps (80% of
/// house capital). Proportional scaling of curated caps can exceed 100% for
/// high-growth categories; clamping at 10,000 bps would make the share guard
/// unreachable because `capital_share_bps` never exceeds 10,000. This ceiling
/// keeps every default full-catalog category with headroom (the highest
/// observed share is `knives` at ~6,547 bps) while still rejecting
/// concentration before full house-capital control.
const VIRTUAL_SHARE_HOUSE_BPS_CEILING: u64 = 8_000;

/// Saturating rational scaling for non-negative `u64` caps.
fn scale_u64_ratio(value: u64, numerator: u64, denominator: u64) -> u64 {
    if value == 0 || numerator == 0 {
        return 0;
    }
    let scaled =
        u128::from(value).saturating_mul(u128::from(numerator)) / u128::from(denominator.max(1));
    u64::try_from(scaled).unwrap_or(u64::MAX)
}

/// Saturating rational scaling for `i64` FVM caps; non-positive caps are kept.
fn scale_i64_ratio(value: i64, numerator: u64, denominator: u64) -> i64 {
    if value <= 0 {
        return value;
    }
    if numerator == 0 {
        return 0;
    }
    let scaled =
        i128::from(value).saturating_mul(i128::from(numerator)) / i128::from(denominator.max(1));
    i64::try_from(scaled).unwrap_or(i64::MAX)
}

/// Scales a configured category cap proportionally to catalog SKU count and
/// reference price level in virtual/large-catalog mode.
///
/// The curated catalog's configured caps (sized for 4,108 SKUs and curated
/// heuristic seed prices) are kept unchanged outside virtual mode. In virtual
/// mode:
/// - unit caps multiply by `category_skus / baseline_category_skus`;
/// - FVM caps multiply by the same SKU ratio and by the category reference
///   price scale `reference_scale_bps / 10,000` (at least 10,000 bps, so a
///   lower live reference never tightens the configured cap). This keeps the
///   configured headroom when an offline `PriceBook` replaces heuristic seed
///   prices with higher live medians;
/// - house-capital share caps multiply by the SKU ratio, clamped to
///   [`VIRTUAL_SHARE_HOUSE_BPS_CEILING`] (80%) so the guard stays active;
///   explicitly relaxed caps above 10,000 bps stay relaxed;
/// - unknown categories scale by `total_skus / 4,108`.
///
/// All arithmetic saturates so extreme configured values cannot overflow.
fn effective_virtual_category_cap(
    configured: &CategoryCapConfig,
    category: &str,
    category_skus: u64,
    total_skus: u64,
    reference_scale_bps: u64,
) -> CategoryCapConfig {
    let (numerator, denominator) = CURATED_CATEGORY_BASELINE_SKUS
        .iter()
        .find_map(|(id, baseline)| {
            (*id == category && *baseline > 0).then_some((category_skus, *baseline))
        })
        .unwrap_or((total_skus, CURATED_CATALOG_BASELINE_SKUS));
    let max_share_house_bps = if configured.max_share_house_bps > 10_000 {
        configured.max_share_house_bps
    } else {
        scale_u64_ratio(configured.max_share_house_bps, numerator, denominator)
            .min(VIRTUAL_SHARE_HOUSE_BPS_CEILING)
    };
    let price_scaled_fvm = scale_i64_ratio(configured.max_fvm_cents, numerator, denominator);
    CategoryCapConfig {
        max_units: scale_u64_ratio(configured.max_units, numerator, denominator),
        max_fvm_cents: scale_i64_ratio(price_scaled_fvm, reference_scale_bps.max(10_000), 10_000),
        max_share_house_bps,
    }
}

/// Ratio (bps) between the current reference stock FVM and the catalog
/// heuristic stock FVM for one category. Clamped below at 10,000 bps so
/// price scaling only preserves or increases virtual FVM headroom.
fn reference_price_scale_bps(reference_fvm_cents: i64, heuristic_fvm_cents: i64) -> u64 {
    if reference_fvm_cents <= 0 || heuristic_fvm_cents <= 0 {
        return 10_000;
    }
    let ratio =
        i128::from(reference_fvm_cents).saturating_mul(10_000) / i128::from(heuristic_fvm_cents);
    u64::try_from(ratio.max(10_000)).unwrap_or(u64::MAX)
}

/// Computes category cap statuses and returns per-SKU `(sku, category, stock)`
/// rows from the same catalog pass for tick callers.
#[allow(clippy::too_many_lines, clippy::type_complexity)]
pub(super) fn compute_category_statuses<'a>(
    catalog: &'a crate::catalog_index::CatalogIndex,
    vault: &crate::vault::state::VaultState,
    market: &crate::market::MarketState,
    rules: &crate::world::WorldRules,
    virtual_seed: Option<u64>,
) -> (
    BTreeMap<String, CategoryCapStatus>,
    Vec<(Cow<'a, str>, Cow<'a, str>, u64)>,
) {
    #[derive(Default)]
    #[allow(clippy::struct_excessive_bools)]
    struct Acc {
        units: u64,
        fvm_cents: i64,
        any_identified: bool,
        all_full: bool,
        any_limited: bool,
        any_reopening: bool,
    }
    if let Some(seed) = virtual_seed {
        return compute_category_statuses_virtual(catalog, vault, market, rules, seed);
    }
    let mut acc: BTreeMap<&str, Acc> = BTreeMap::new();
    let mut rows: Vec<(Cow<'a, str>, Cow<'a, str>, u64)> = Vec::with_capacity(catalog.skus.len());
    let mut stock_fvm_total = 0i64;
    let mut stock_iter = vault.stock_units.iter().peekable();
    let mut seed_iter = market.seeds.iter().peekable();
    let mut market_iter = market.skus.iter().peekable();
    let mut state_iter = vault.skus.iter().peekable();
    for (sku, meta) in &catalog.skus {
        let sku_str = sku.as_str();
        if !catalog.sku_meta_is_retail_sellable(meta) {
            acc.entry(meta.category.as_str()).or_insert_with(|| Acc {
                all_full: true,
                ..Acc::default()
            });
            continue;
        }
        while stock_iter.peek().is_some_and(|(k, _)| k.as_str() < sku_str) {
            stock_iter.next();
        }
        let stock = stock_iter
            .peek()
            .filter(|(k, _)| k.as_str() == sku_str)
            .map_or(0, |(_, v)| **v);
        rows.push((
            Cow::Borrowed(sku_str),
            Cow::Borrowed(meta.category.as_str()),
            stock,
        ));
        while seed_iter.peek().is_some_and(|(k, _)| k.as_str() < sku_str) {
            seed_iter.next();
        }
        let seed_price = seed_iter
            .peek()
            .filter(|(k, _)| k.as_str() == sku_str)
            .map(|(_, seed)| seed.seed_price_cents.max(1));
        while market_iter
            .peek()
            .is_some_and(|(k, _)| k.as_str() < sku_str)
        {
            market_iter.next();
        }
        let market_fvm = market_iter
            .peek()
            .filter(|(k, _)| k.as_str() == sku_str)
            .map(|(_, state)| state.fvm_cents.max(1));
        while state_iter.peek().is_some_and(|(k, _)| k.as_str() < sku_str) {
            state_iter.next();
        }
        let intake_state = state_iter
            .peek()
            .filter(|(k, _)| k.as_str() == sku_str)
            .map(|(_, state)| state.intake_state);
        let entry = if let Some(entry) = acc.get_mut(meta.category.as_str()) {
            entry
        } else {
            acc.entry(meta.category.as_str()).or_insert_with(|| Acc {
                all_full: true,
                ..Acc::default()
            })
        };
        entry.any_identified = true;
        entry.units = entry.units.saturating_add(stock);
        let unit_fvm = market_fvm.or(seed_price).unwrap_or(1);
        let fvm = i64::try_from(stock)
            .unwrap_or(i64::MAX)
            .saturating_mul(unit_fvm);
        entry.fvm_cents = entry.fvm_cents.saturating_add(fvm);
        stock_fvm_total = stock_fvm_total.saturating_add(fvm);
        match intake_state {
            Some(IntakeState::Limited) => {
                entry.any_limited = true;
                entry.all_full = false;
            }
            Some(IntakeState::Reopening) => {
                entry.any_reopening = true;
                entry.all_full = false;
            }
            Some(IntakeState::Full) => {}
            Some(IntakeState::Open) | None => entry.all_full = false,
        }
    }
    let house_capital = vault
        .house
        .treasury
        .reserve_cents
        .max(0)
        .saturating_add(stock_fvm_total)
        .max(1);
    let mut out = BTreeMap::new();
    for (category_ref, data) in acc {
        let category = category_ref.to_string();
        let cap = rules
            .vault
            .intake
            .category_caps
            .get(&category)
            .cloned()
            .unwrap_or_default();
        let max_units = cap.max_units.max(1);
        let max_fvm = cap.max_fvm_cents.max(1);
        let max_share = i64::try_from(cap.max_share_house_bps).unwrap_or(1_500);
        let share_bps = mul_div_sat(data.fvm_cents.max(0), 10_000, house_capital);
        let units_cap_hit = data.units >= max_units;
        let fvm_cap_hit = data.fvm_cents >= max_fvm;
        let share_cap_hit = share_bps >= max_share;
        let at_cap = units_cap_hit || fvm_cap_hit || share_cap_hit;
        let near_cap = data.units.saturating_mul(100) >= max_units.saturating_mul(95)
            || data.fvm_cents.saturating_mul(100) >= max_fvm.saturating_mul(95)
            || share_bps.saturating_mul(100) >= max_share.saturating_mul(95);
        let state = if at_cap || (data.any_identified && data.all_full) {
            IntakeState::Full
        } else if data.any_limited || near_cap {
            IntakeState::Limited
        } else if data.any_reopening {
            IntakeState::Reopening
        } else {
            IntakeState::Open
        };
        out.insert(
            category.clone(),
            CategoryCapStatus {
                category,
                units: data.units,
                max_units,
                fvm_cents: data.fvm_cents,
                max_fvm_cents: max_fvm,
                capital_share_bps: share_bps,
                max_share_house_bps: max_share,
                at_cap,
                near_cap,
                state,
            },
        );
    }
    (out, rows)
}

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

#[derive(Debug, Clone, Copy, Default)]
struct CapAcc {
    skus: u64,
    identified: u64,
    open: u64,
    full: u64,
    limited: u64,
    reopening: u64,
    units: u64,
    fvm_cents: i64,
    reference_fvm_cents: i64,
    heuristic_fvm_cents: i64,
}

impl CapAcc {
    fn add_state(&mut self, state: IntakeState) {
        match state {
            IntakeState::Open => self.open = self.open.saturating_add(1),
            IntakeState::Full => self.full = self.full.saturating_add(1),
            IntakeState::Limited => self.limited = self.limited.saturating_add(1),
            IntakeState::Reopening => self.reopening = self.reopening.saturating_add(1),
        }
    }

    fn remove_state(&mut self, state: IntakeState) {
        match state {
            IntakeState::Open => self.open = self.open.saturating_sub(1),
            IntakeState::Full => self.full = self.full.saturating_sub(1),
            IntakeState::Limited => self.limited = self.limited.saturating_sub(1),
            IntakeState::Reopening => self.reopening = self.reopening.saturating_sub(1),
        }
    }
}

fn adjust_virtual_touched_sku(
    rules: &crate::world::WorldRules,
    base: &VaultVirtualSkuBaseline,
    stock: u64,
    market_fvm: Option<i64>,
    intake_state_override: Option<crate::vault::state::IntakeState>,
    entry: &mut CapAcc,
    stock_fvm_total: &mut i64,
) {
    let base_stock = base.base_stock;
    let base_fvm = base.base_fvm_cents;
    let stock_i64 = i64::try_from(stock).unwrap_or(i64::MAX);
    let unit_fvm = market_fvm.unwrap_or(base.seed_price_cents);
    let fvm = stock_i64.saturating_mul(unit_fvm);
    let intake_state = intake_state_override
        .unwrap_or_else(|| intake_state_for_target(&rules.vault, base.target_units_micro, stock));
    if stock == base_stock {
        if intake_state != base.state {
            entry.remove_state(base.state);
            entry.add_state(intake_state);
        }
        if fvm != base_fvm {
            entry.fvm_cents = entry.fvm_cents.saturating_sub(base_fvm).saturating_add(fvm);
            *stock_fvm_total = stock_fvm_total.saturating_sub(base_fvm).saturating_add(fvm);
        }
        return;
    }
    let base_stock_i64 = i64::try_from(base_stock).unwrap_or(i64::MAX);
    let heuristic_unit = base.heuristic_unit_cents;
    let reference_unit = base.reference_unit_cents;
    if intake_state != base.state {
        entry.remove_state(base.state);
        entry.add_state(intake_state);
    }
    entry.units = entry.units.saturating_sub(base_stock).saturating_add(stock);
    entry.fvm_cents = entry.fvm_cents.saturating_sub(base_fvm).saturating_add(fvm);
    entry.heuristic_fvm_cents = entry
        .heuristic_fvm_cents
        .saturating_sub(base_stock_i64.saturating_mul(heuristic_unit))
        .saturating_add(stock_i64.saturating_mul(heuristic_unit));
    entry.reference_fvm_cents = entry
        .reference_fvm_cents
        .saturating_sub(base_stock_i64.saturating_mul(reference_unit))
        .saturating_add(stock_i64.saturating_mul(reference_unit));
    *stock_fvm_total = stock_fvm_total.saturating_sub(base_fvm).saturating_add(fvm);
}

fn finalize_virtual_category_status(
    rules: &crate::world::WorldRules,
    category: String,
    data: &CapAcc,
    total_skus: u64,
    stock_fvm_total: i64,
    reserve_cents: i64,
) -> CategoryCapStatus {
    let house_capital = reserve_cents.max(0).saturating_add(stock_fvm_total).max(1);
    let configured_cap = rules
        .vault
        .intake
        .category_caps
        .get(&category)
        .cloned()
        .unwrap_or_default();
    let reference_scale_bps =
        reference_price_scale_bps(data.reference_fvm_cents, data.heuristic_fvm_cents);
    let cap = effective_virtual_category_cap(
        &configured_cap,
        &category,
        data.skus,
        total_skus,
        reference_scale_bps,
    );
    let max_units = cap.max_units.max(1);
    let max_fvm = cap.max_fvm_cents.max(1);
    let max_share = i64::try_from(cap.max_share_house_bps).unwrap_or(1_500);
    let share_bps = mul_div_sat(data.fvm_cents.max(0), 10_000, house_capital);
    let units_cap_hit = data.units >= max_units;
    let fvm_cap_hit = data.fvm_cents >= max_fvm;
    let share_cap_hit = share_bps >= max_share;
    let at_cap = units_cap_hit || fvm_cap_hit || share_cap_hit;
    let near_cap = data.units.saturating_mul(100) >= max_units.saturating_mul(95)
        || data.fvm_cents.saturating_mul(100) >= max_fvm.saturating_mul(95)
        || share_bps.saturating_mul(100) >= max_share.saturating_mul(95);
    let state = if at_cap || (data.identified > 0 && data.full == data.identified) {
        IntakeState::Full
    } else if data.limited > 0 || near_cap {
        IntakeState::Limited
    } else if data.reopening > 0 {
        IntakeState::Reopening
    } else {
        IntakeState::Open
    };
    CategoryCapStatus {
        category,
        units: data.units,
        max_units,
        fvm_cents: data.fvm_cents,
        max_fvm_cents: max_fvm,
        capital_share_bps: share_bps,
        max_share_house_bps: max_share,
        at_cap,
        near_cap,
        state,
    }
}

#[allow(clippy::too_many_lines)]
fn compute_virtual_category_status(
    catalog: &crate::catalog_index::CatalogIndex,
    vault: &crate::vault::state::VaultState,
    market: &crate::market::MarketState,
    rules: &crate::world::WorldRules,
    seed: u64,
    category: &str,
) -> Option<CategoryCapStatus> {
    let baseline = cached_vault_virtual_baseline(catalog, market, rules, seed);
    let mut data = *baseline.by_category.get(category)?;
    let total_skus = u64::try_from(catalog.skus.len()).unwrap_or(u64::MAX);
    let stock_fvm_total = {
        let mut stock_fvm_total = baseline.stock_fvm_total;
        let mut apply_touched = |base: &VaultVirtualSkuBaseline,
                                 stock: u64,
                                 market_fvm: Option<i64>,
                                 intake_state_override: Option<IntakeState>,
                                 has_stock_or_market: bool|
         -> i64 {
            if !has_stock_or_market {
                if let Some(state) = intake_state_override
                    && base.category == category
                    && base.state != state
                {
                    data.remove_state(base.state);
                    data.add_state(state);
                }
                return 0;
            }
            let base_stock_i64 = i64::try_from(base.base_stock).unwrap_or(i64::MAX);
            let stock_i64 = i64::try_from(stock).unwrap_or(i64::MAX);
            let unit_fvm = market_fvm.unwrap_or(base.seed_price_cents);
            let fvm = stock_i64.saturating_mul(unit_fvm);
            if base.category.as_str() == category {
                let intake_state = intake_state_override.unwrap_or_else(|| {
                    crate::vault::virtual_stock::intake_state_for_target(
                        &rules.vault,
                        base.target_units_micro,
                        stock,
                    )
                });
                data.remove_state(base.state);
                data.add_state(intake_state);
                data.units = data
                    .units
                    .saturating_sub(base.base_stock)
                    .saturating_add(stock);
                data.fvm_cents = data
                    .fvm_cents
                    .saturating_sub(base.base_fvm_cents)
                    .saturating_add(fvm);
                data.heuristic_fvm_cents = data
                    .heuristic_fvm_cents
                    .saturating_sub(base_stock_i64.saturating_mul(base.heuristic_unit_cents))
                    .saturating_add(stock_i64.saturating_mul(base.heuristic_unit_cents));
                data.reference_fvm_cents = data
                    .reference_fvm_cents
                    .saturating_sub(base_stock_i64.saturating_mul(base.reference_unit_cents))
                    .saturating_add(stock_i64.saturating_mul(base.reference_unit_cents));
            }
            fvm.saturating_sub(base.base_fvm_cents)
        };
        // Single sorted three-way merge over the sparse override maps avoids
        // repeated BTree lookups for every entry on each category query.
        let mut stock_iter = vault.stock_units.iter().peekable();
        let mut vault_iter = vault.skus.iter().peekable();
        let mut market_iter = market.skus.iter().peekable();
        loop {
            let next_key = stock_iter
                .peek()
                .map(|(sku, _)| sku.as_str())
                .into_iter()
                .chain(vault_iter.peek().map(|(sku, _)| sku.as_str()))
                .chain(market_iter.peek().map(|(sku, _)| sku.as_str()))
                .min();
            let Some(next_key) = next_key else {
                break;
            };
            let take_stock = stock_iter
                .peek()
                .is_some_and(|(sku, _)| sku.as_str() == next_key);
            let take_vault = vault_iter
                .peek()
                .is_some_and(|(sku, _)| sku.as_str() == next_key);
            let take_market = market_iter
                .peek()
                .is_some_and(|(sku, _)| sku.as_str() == next_key);
            let stock_entry = if take_stock { stock_iter.next() } else { None };
            let vault_entry = if take_vault { vault_iter.next() } else { None };
            let market_entry = if take_market {
                market_iter.next()
            } else {
                None
            };
            let sku = stock_entry
                .map(|(sku, _)| sku.as_str())
                .or_else(|| vault_entry.map(|(sku, _)| sku.as_str()))
                .or_else(|| market_entry.map(|(sku, _)| sku.as_str()));
            let Some(sku) = sku else {
                continue;
            };
            let Some(base) = baseline.sku_baseline(sku) else {
                continue;
            };
            let stock = stock_entry.map_or(base.base_stock, |(_, qty)| *qty);
            let override_state = vault_entry.map(|(_, state)| state.intake_state);
            let market_fvm = market_entry.map(|(_, state)| state.fvm_cents.max(1));
            let has_stock_or_market = stock_entry.is_some() || market_entry.is_some();
            let total_delta =
                apply_touched(base, stock, market_fvm, override_state, has_stock_or_market);
            stock_fvm_total = stock_fvm_total.saturating_add(total_delta);
        }
        stock_fvm_total
    };
    Some(finalize_virtual_category_status(
        rules,
        category.to_string(),
        &data,
        total_skus,
        stock_fvm_total,
        vault.house.treasury.reserve_cents,
    ))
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
    heuristic_unit_cents: i64,
    reference_unit_cents: i64,
    base_fvm_cents: i64,
}

#[derive(Debug, Clone)]
pub(crate) struct VaultVirtualBaseline {
    key: VaultVirtualBaselineKey,
    by_category: BTreeMap<String, CapAcc>,
    stock_fvm_total: i64,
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

/// Virtual-catalog category pass: includes deterministic virtual baseline
/// tracked supply (overridden by sparse `stock_units` when touched) in category
/// units/FVM and house-capital share, matching curated guard semantics.
#[allow(clippy::too_many_lines, clippy::type_complexity)]
fn compute_category_statuses_virtual<'a>(
    catalog: &'a crate::catalog_index::CatalogIndex,
    vault: &crate::vault::state::VaultState,
    market: &crate::market::MarketState,
    rules: &crate::world::WorldRules,
    seed: u64,
) -> (
    BTreeMap<String, CategoryCapStatus>,
    Vec<(Cow<'a, str>, Cow<'a, str>, u64)>,
) {
    let baseline = cached_vault_virtual_baseline(catalog, market, rules, seed);
    let mut acc: BTreeMap<String, CapAcc> = baseline.by_category.clone();
    let mut stock_fvm_total = baseline.stock_fvm_total;
    let total_skus = u64::try_from(catalog.skus.len()).unwrap_or(u64::MAX);
    // Single sorted three-way merge of sparse overrides replaces a BTreeSet
    // allocation and per-SKU hash/BTree lookups for touched baseline rows.
    let mut stock_iter = vault.stock_units.iter().peekable();
    let mut vault_iter = vault.skus.iter().peekable();
    let mut market_iter = market.skus.iter().peekable();
    loop {
        let next_key = stock_iter
            .peek()
            .map(|(sku, _)| sku.as_str())
            .into_iter()
            .chain(vault_iter.peek().map(|(sku, _)| sku.as_str()))
            .chain(market_iter.peek().map(|(sku, _)| sku.as_str()))
            .min();
        let Some(next_key) = next_key else {
            break;
        };
        let take_stock = stock_iter
            .peek()
            .is_some_and(|(sku, _)| sku.as_str() == next_key);
        let take_vault = vault_iter
            .peek()
            .is_some_and(|(sku, _)| sku.as_str() == next_key);
        let take_market = market_iter
            .peek()
            .is_some_and(|(sku, _)| sku.as_str() == next_key);
        let stock_entry = if take_stock { stock_iter.next() } else { None };
        let vault_entry = if take_vault { vault_iter.next() } else { None };
        let market_entry = if take_market {
            market_iter.next()
        } else {
            None
        };
        let sku = stock_entry
            .map(|(sku, _)| sku.as_str())
            .or_else(|| vault_entry.map(|(sku, _)| sku.as_str()))
            .or_else(|| market_entry.map(|(sku, _)| sku.as_str()));
        let Some(sku) = sku else {
            continue;
        };
        let Some(base) = baseline.sku_baseline(sku) else {
            continue;
        };
        let stock = stock_entry.map_or(base.base_stock, |(_, qty)| *qty);
        let market_fvm = market_entry.map(|(_, state)| state.fvm_cents.max(1));
        let override_state = vault_entry.map(|(_, state)| state.intake_state);
        let category = base.category.as_str();
        if !acc.contains_key(category) {
            acc.insert(base.category.clone(), CapAcc::default());
        }
        let entry = acc.get_mut(category).expect("category accumulator present");
        adjust_virtual_touched_sku(
            rules,
            base,
            stock,
            market_fvm,
            override_state,
            entry,
            &mut stock_fvm_total,
        );
    }
    let mut rows: Vec<(Cow<'a, str>, Cow<'a, str>, u64)> = Vec::with_capacity(vault.skus.len());
    for sku in vault.skus.keys() {
        if let Some(base) = baseline.sku_baseline(sku) {
            let stock = vault
                .stock_units
                .get(sku)
                .copied()
                .unwrap_or(base.base_stock);
            rows.push((
                Cow::Owned(sku.clone()),
                Cow::Owned(base.category.clone()),
                stock,
            ));
            continue;
        }
        let Some((_, meta)) = catalog.skus.get_key_value(sku) else {
            continue;
        };
        if !catalog.sku_meta_is_retail_sellable(meta) {
            continue;
        }
        let base_stock = virtual_base_stock_with_profile(
            seed,
            &rules.vault,
            sku,
            meta.stackable,
            &meta.category,
            effective_reference_price_cents(market, sku, meta),
            catalog.sku_rarity_tier(meta),
            market.supply_tiers.get(sku).copied(),
        );
        let stock = vault.stock_units.get(sku).copied().unwrap_or(base_stock);
        rows.push((
            Cow::Owned(sku.clone()),
            Cow::Owned(meta.category.clone()),
            stock,
        ));
    }
    let reserve_cents = vault.house.treasury.reserve_cents;
    let mut out = BTreeMap::new();
    for (category, data) in acc {
        out.insert(
            category.clone(),
            finalize_virtual_category_status(
                rules,
                category,
                &data,
                total_skus,
                stock_fvm_total,
                reserve_cents,
            ),
        );
    }
    (out, rows)
}

impl crate::world::World {
    /// Current retail stock units for a SKU.
    #[must_use]
    pub fn vault_stock_units(&self, sku: &str) -> u64 {
        let Some(meta) = self.catalog.sku(sku) else {
            return 0;
        };
        self.vault_stock_units_for_meta(sku, meta)
    }

    /// Current retail stock units for a SKU whose catalog metadata is already
    /// in hand (avoids a duplicate catalog lookup).
    #[must_use]
    pub(crate) fn vault_stock_units_for_meta(
        &self,
        sku: &str,
        meta: &crate::catalog_index::SkuMeta,
    ) -> u64 {
        if !self.catalog.sku_meta_is_retail_sellable(meta) {
            return 0;
        }
        if let Some(stock) = self.vault.stock_units.get(sku) {
            return *stock;
        }
        if self.vault_virtual_stock_enabled() {
            let baseline =
                cached_vault_virtual_baseline(&self.catalog, &self.market, &self.rules, self.seed);
            if let Some(base) = baseline.sku_baseline(sku) {
                return base.base_stock;
            }
            return virtual_base_stock_with_profile(
                self.seed,
                &self.rules.vault,
                sku,
                meta.stackable,
                &meta.category,
                effective_reference_price_cents(&self.market, sku, meta),
                self.catalog.sku_rarity_tier(meta),
                self.vault_supply_tier(sku),
            );
        }
        0
    }

    /// Adds `delta` units to the tracked retail stock (saturating at zero).
    pub fn vault_adjust_stock(&mut self, sku: &str, delta: i64) {
        let current = self.vault_stock_units(sku);
        let next = if delta >= 0 {
            current.saturating_add(u64::try_from(delta).unwrap_or(u64::MAX))
        } else {
            current.saturating_sub(u64::try_from(delta.saturating_neg()).unwrap_or(u64::MAX))
        };
        self.vault.stock_units.insert(sku.to_string(), next);
    }

    /// Soft cap in units derived from `S*` and `k_soft_bps`.
    #[must_use]
    pub fn vault_soft_cap_units(&self, sku: &str) -> u64 {
        let target_micro = self.vault_target_units_micro(sku);
        let k_soft = i64::try_from(self.rules.vault.intake.k_soft_bps).unwrap_or(13_000);
        let scaled = mul_div_sat(target_micro, k_soft, 10_000);
        u64::try_from((scaled / 1_000_000).max(1)).unwrap_or(1)
    }

    /// Hard cap in units derived from `S*` and `k_hard_bps`.
    #[must_use]
    pub fn vault_hard_cap_units(&self, sku: &str) -> u64 {
        let target_micro = self.vault_target_units_micro(sku);
        let k_hard = i64::try_from(self.rules.vault.intake.k_hard_bps).unwrap_or(20_000);
        let scaled = mul_div_sat(target_micro, k_hard, 10_000);
        u64::try_from((scaled / 1_000_000).max(1)).unwrap_or(1)
    }

    /// Smoothed `S*` target stock in micro-units.
    #[must_use]
    pub fn vault_target_units_micro(&self, sku: &str) -> i64 {
        if let Some(state) = self.vault.skus.get(sku) {
            return state.target_units_micro.max(1_000_000);
        }
        let Some(meta) = self.catalog.sku(sku) else {
            return 6_000_000;
        };
        let baseline =
            cached_vault_virtual_baseline(&self.catalog, &self.market, &self.rules, self.seed);
        if let Some(base) = baseline.sku_baseline(sku) {
            return base.target_units_micro;
        }
        target_units_micro_for_sku(
            &self.rules.vault,
            self.seed,
            sku,
            meta.stackable,
            &meta.category,
            effective_reference_price_cents(&self.market, sku, meta),
            self.catalog.sku_rarity_tier(meta),
            self.vault_supply_tier(sku),
        )
    }

    /// House buyback reserve in cents.
    #[must_use]
    pub fn vault_reserve_cents(&self) -> i64 {
        self.vault.house.treasury.reserve_cents
    }

    /// Reserve-dependent buyback step-down multiplier in bps.
    #[must_use]
    pub fn vault_reserve_multiplier_bps(&self) -> i64 {
        let treasury = &self.vault.house.treasury;
        let target = treasury.target_cents.max(1);
        let ratio = mul_div_sat(treasury.reserve_cents.max(0), 10_000, target);
        let step = &self.rules.vault.intake.step_down;
        let warning = i64::try_from(step.warning_threshold_bps).unwrap_or(5_000);
        let halt = i64::try_from(step.halt_threshold_bps).unwrap_or(2_000);
        let tiers = &step.reserve_low_multipliers_bps;
        if tiers.is_empty() || ratio >= warning {
            return 10_000;
        }
        if ratio <= halt {
            return i64::try_from(*tiers.last().unwrap_or(&9_000)).unwrap_or(9_000);
        }
        let span = (warning - halt).max(1);
        let index = mul_div_sat(
            warning - ratio,
            i64::try_from(tiers.len().saturating_sub(1)).unwrap_or(0),
            span,
        );
        let idx = usize::try_from(index.clamp(0, i64::try_from(tiers.len() - 1).unwrap_or(0)))
            .unwrap_or(0);
        i64::try_from(tiers[idx]).unwrap_or(10_000)
    }

    /// Tiered `LIMITED` buyback multiplier in bps for a SKU.
    #[must_use]
    pub fn vault_limited_tier_multiplier_bps(&self, sku: &str) -> i64 {
        if self.vault_effective_intake_state(sku) != IntakeState::Limited {
            return 10_000;
        }
        let tiers = &self.rules.vault.intake.states.limited_tier_multipliers_bps;
        if tiers.is_empty() {
            return 10_000;
        }
        let stock = self.vault_stock_units(sku);
        let soft = self.vault_soft_cap_units(sku);
        let hard = self.vault_hard_cap_units(sku).max(soft.saturating_add(1));
        let span = hard.saturating_sub(soft).max(1);
        let offset = stock.saturating_sub(soft).min(span);
        let ratio = mul_div_sat(
            i64::try_from(offset).unwrap_or(i64::MAX),
            10_000,
            i64::try_from(span).unwrap_or(1),
        );
        let max_idx = i64::try_from(tiers.len() - 1).unwrap_or(0);
        let idx = mul_div_sat(ratio, max_idx.max(1), 10_000).clamp(0, max_idx);
        let idx = usize::try_from(idx).unwrap_or(0);
        i64::try_from(tiers[idx]).unwrap_or(10_000)
    }

    /// Computes and prunes days of supply for a SKU state snapshot.
    pub fn vault_days_of_supply(&self, sku: &str, state: &mut SkuVaultState) -> u64 {
        let now = self.world_time_ms;
        let cutoff = now.saturating_sub(DAY_MS);
        state.recent_sales.retain(|sample| sample.at_ms > cutoff);
        self.vault_days_of_supply_ref(sku, state)
    }

    /// Days-of-supply calculation without mutating or cloning the stored
    /// per-SKU state (samples outside the 24h window are ignored).
    #[must_use]
    pub fn vault_days_of_supply_ref(&self, sku: &str, state: &SkuVaultState) -> u64 {
        let cutoff = self.world_time_ms.saturating_sub(DAY_MS);
        let sold: u64 = state
            .recent_sales
            .iter()
            .filter(|sample| sample.at_ms > cutoff)
            .map(|sample| sample.qty)
            .fold(0u64, u64::saturating_add);
        if sold == 0 {
            return NO_SALES_DAYS_OF_SUPPLY;
        }
        self.vault_stock_units(sku)
            .checked_div(sold)
            .unwrap_or(0)
            .max(1)
    }

    /// Days-of-supply calculation straight from stored state; untouched SKUs
    /// have no recent sales samples, so this avoids cloning empty histories.
    #[must_use]
    pub fn vault_days_of_supply_for_sku(&self, sku: &str) -> u64 {
        let Some(state) = self.vault.skus.get(sku) else {
            return NO_SALES_DAYS_OF_SUPPLY;
        };
        let cutoff = self.world_time_ms.saturating_sub(DAY_MS);
        let sold: u64 = state
            .recent_sales
            .iter()
            .filter(|sample| sample.at_ms > cutoff)
            .map(|sample| sample.qty)
            .fold(0u64, u64::saturating_add);
        if sold == 0 {
            return NO_SALES_DAYS_OF_SUPPLY;
        }
        self.vault_stock_units(sku)
            .checked_div(sold)
            .unwrap_or(0)
            .max(1)
    }

    /// Sum of current stock FVM across all tracked retail stock, using the
    /// cached virtual-catalog baseline plus sparse overrides for touched SKUs.
    #[must_use]
    fn vault_total_stock_fvm_cents(&self) -> i64 {
        if self.vault_virtual_stock_enabled() {
            let baseline =
                cached_vault_virtual_baseline(&self.catalog, &self.market, &self.rules, self.seed);
            let mut total = baseline.stock_fvm_total;
            let mut touched: BTreeSet<&str> = BTreeSet::new();
            touched.extend(self.vault.stock_units.keys().map(String::as_str));
            touched.extend(self.market.skus.keys().map(String::as_str));
            for sku in touched {
                let Some((_, meta)) = self.catalog.skus.get_key_value(sku) else {
                    continue;
                };
                if !self.catalog.sku_meta_is_retail_sellable(meta) {
                    continue;
                }
                let seed_price = effective_reference_price_cents(&self.market, sku, meta);
                let base_stock = virtual_base_stock_with_profile(
                    self.seed,
                    &self.rules.vault,
                    sku,
                    meta.stackable,
                    &meta.category,
                    seed_price,
                    self.catalog.sku_rarity_tier(meta),
                    self.vault_supply_tier(sku),
                );
                let base_fvm = i64::try_from(base_stock)
                    .unwrap_or(i64::MAX)
                    .saturating_mul(seed_price);
                let qty = self
                    .vault
                    .stock_units
                    .get(sku)
                    .copied()
                    .unwrap_or(base_stock);
                let unit = self
                    .market
                    .skus
                    .get(sku)
                    .map_or(seed_price, |state| state.fvm_cents.max(1));
                let current_fvm = i64::try_from(qty).unwrap_or(i64::MAX).saturating_mul(unit);
                total = total.saturating_sub(base_fvm).saturating_add(current_fvm);
            }
            return total;
        }
        let mut total = 0i64;
        let mut market_iter = self.market.skus.iter().peekable();
        let mut seed_iter = self.market.seeds.iter().peekable();
        for (sku, qty) in &self.vault.stock_units {
            if !self.is_sku_retail_sellable(sku) {
                continue;
            }
            while market_iter
                .peek()
                .is_some_and(|(k, _)| k.as_str() < sku.as_str())
            {
                market_iter.next();
            }
            let market_fvm = market_iter
                .peek()
                .filter(|(k, _)| k.as_str() == sku.as_str())
                .map(|(_, state)| state.fvm_cents.max(1));
            while seed_iter
                .peek()
                .is_some_and(|(k, _)| k.as_str() < sku.as_str())
            {
                seed_iter.next();
            }
            let seed_price = seed_iter
                .peek()
                .filter(|(k, _)| k.as_str() == sku.as_str())
                .map(|(_, seed)| seed.seed_price_cents.max(1));
            let unit = market_fvm.or(seed_price).unwrap_or(1);
            total =
                total.saturating_add(i64::try_from(*qty).unwrap_or(i64::MAX).saturating_mul(unit));
        }
        total
    }

    /// Category cap usage snapshot.
    #[must_use]
    pub fn vault_category_cap_status(&self, category: &str) -> CategoryCapStatus {
        if self.vault_virtual_stock_enabled() {
            if let Some(status) = compute_virtual_category_status(
                &self.catalog,
                &self.vault,
                &self.market,
                &self.rules,
                self.seed,
                category,
            ) {
                return status;
            }
        } else if let Some(status) = self.vault_all_category_statuses().get(category) {
            return status.clone();
        }
        let configured_cap = self
            .rules
            .vault
            .intake
            .category_caps
            .get(category)
            .cloned()
            .unwrap_or_default();
        let total_skus = u64::try_from(self.catalog.skus.len()).unwrap_or(u64::MAX);
        let category_skus = u64::try_from(
            self.catalog
                .skus
                .values()
                .filter(|meta| meta.category == category)
                .count(),
        )
        .unwrap_or(u64::MAX);
        let virtual_seed = self.vault_virtual_stock_enabled().then_some(self.seed);
        let cap = if virtual_seed.is_some() {
            effective_virtual_category_cap(
                &configured_cap,
                category,
                category_skus,
                total_skus,
                10_000,
            )
        } else {
            configured_cap
        };
        let max_units = cap.max_units.max(1);
        let max_fvm = cap.max_fvm_cents.max(1);
        let max_share = i64::try_from(cap.max_share_house_bps).unwrap_or(1_500);
        CategoryCapStatus {
            category: category.to_string(),
            units: 0,
            max_units,
            fvm_cents: 0,
            max_fvm_cents: max_fvm,
            capital_share_bps: 0,
            max_share_house_bps: max_share,
            at_cap: false,
            near_cap: false,
            state: IntakeState::Open,
        }
    }

    /// Conservative headroom (in units) for an extra supply injection that
    /// must never breach SKU hard caps, category unit/FVM caps or the house
    /// capital-share cap. Stays strictly below each configured cap.
    #[must_use]
    pub fn vault_category_supply_headroom_units(
        &self,
        category: &str,
        unit_value_cents: i64,
    ) -> u64 {
        let status = self.vault_category_cap_status(category);
        let max_units = status.max_units;
        let max_fvm_cents = status.max_fvm_cents;
        let max_share_house_bps = status.max_share_house_bps;
        let unit = unit_value_cents.max(1);
        let units_room = max_units.saturating_sub(status.units).saturating_sub(1);
        let fvm_room = u64::try_from(
            max_fvm_cents
                .saturating_sub(status.fvm_cents)
                .saturating_sub(1)
                .max(0)
                / unit,
        )
        .unwrap_or(0);
        let total_stock_fvm = self.vault_total_stock_fvm_cents();
        let house_capital = self
            .vault
            .house
            .treasury
            .reserve_cents
            .max(0)
            .saturating_add(total_stock_fvm)
            .max(1);
        let share = i128::from(max_share_house_bps.min(10_000));
        let share_room = if share >= 10_000 {
            u64::MAX
        } else {
            let head_cents = ((share * i128::from(house_capital)) / 10_000
                - i128::from(status.fvm_cents))
            .saturating_sub(1)
            .max(0);
            let add_cents = head_cents * 10_000 / (10_000 - share);
            u64::try_from(add_cents / i128::from(unit)).unwrap_or(0)
        };
        units_room.min(fvm_room).min(share_room)
    }

    /// Aggregated category intake state.
    #[must_use]
    pub fn vault_category_state(&self, category: &str) -> IntakeState {
        self.vault_category_cap_status(category).state
    }

    /// Computes all category cap statuses in a single pass over catalog SKUs.
    #[must_use]
    pub fn vault_all_category_statuses(&self) -> BTreeMap<String, CategoryCapStatus> {
        let virtual_seed = self.vault_virtual_stock_enabled().then_some(self.seed);
        let (out, _rows) = compute_category_statuses(
            &self.catalog,
            &self.vault,
            &self.market,
            &self.rules,
            virtual_seed,
        );
        out
    }

    /// Returns a sorted list of category cap statuses.
    #[must_use]
    pub fn vault_category_statuses(&self) -> Vec<CategoryCapStatus> {
        let categories: std::collections::BTreeSet<String> = self
            .catalog
            .skus
            .values()
            .map(|meta| meta.category.clone())
            .collect();
        categories
            .into_iter()
            .map(|category| self.vault_category_cap_status(&category))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::{
        CURATED_CATALOG_BASELINE_SKUS, CURATED_CATEGORY_BASELINE_SKUS,
        VIRTUAL_SHARE_HOUSE_BPS_CEILING, effective_virtual_category_cap, reference_price_scale_bps,
        scale_i64_ratio, scale_u64_ratio,
    };
    use domain::content::CategoryCapConfig;

    #[test]
    fn curated_category_baseline_counts_match_curated_catalog() {
        let sum: u64 = CURATED_CATEGORY_BASELINE_SKUS
            .iter()
            .map(|(_, count)| *count)
            .sum();
        assert_eq!(sum, CURATED_CATALOG_BASELINE_SKUS);
        let path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../testdata/curated/catalog.json");
        let text = std::fs::read_to_string(&path).expect("read curated catalog fixture");
        let catalog = domain::catalog::parse_catalog(&text).expect("curated catalog parses");
        let mut counts: BTreeMap<String, u64> = BTreeMap::new();
        for sku in &catalog.skus {
            *counts.entry(sku.category.clone()).or_insert(0) += 1;
        }
        assert_eq!(
            u64::try_from(catalog.skus.len()).expect("catalog SKU count"),
            CURATED_CATALOG_BASELINE_SKUS
        );
        assert_eq!(counts.len(), CURATED_CATEGORY_BASELINE_SKUS.len());
        for (category, baseline) in CURATED_CATEGORY_BASELINE_SKUS {
            assert_eq!(
                counts.get(*category).copied().unwrap_or(0),
                *baseline,
                "curated baseline count for category {category}"
            );
        }
    }

    #[test]
    fn virtual_cap_scaling_tracks_catalog_and_category_growth() {
        let configured = CategoryCapConfig {
            max_units: 4_000,
            max_fvm_cents: 3_000_000,
            max_share_house_bps: 600,
        };
        // At curated size (82 sticker SKUs) caps are unchanged.
        let baseline = effective_virtual_category_cap(&configured, "stickers", 82, 4_108, 10_000);
        assert_eq!(baseline, configured);
        // Large catalog (11,927 sticker SKUs) scales by 11927/82 and clamps
        // share to the active virtual ceiling (below 100%); FVM scales with
        // the same ratio.
        let large = effective_virtual_category_cap(&configured, "stickers", 11_927, 38_330, 10_000);
        assert_eq!(large.max_units, 4_000 * 11_927 / 82);
        assert_eq!(large.max_fvm_cents, 3_000_000 * 11_927 / 82);
        assert_eq!(large.max_share_house_bps, VIRTUAL_SHARE_HOUSE_BPS_CEILING);
        // Small catalog scales down proportionally.
        let small = effective_virtual_category_cap(&configured, "stickers", 41, 2_054, 10_000);
        assert_eq!(small.max_units, 2_000);
        assert_eq!(small.max_fvm_cents, 1_500_000);
        assert_eq!(small.max_share_house_bps, 300);
        // Unknown categories use the whole-catalog ratio.
        let unknown = effective_virtual_category_cap(&configured, "equipment", 80, 38_330, 10_000);
        assert_eq!(unknown.max_units, 4_000 * 38_330 / 4_108);
        assert_eq!(unknown.max_share_house_bps, 600 * 38_330 / 4_108);
        // Higher reference price level (e.g. live PriceBook medians) scales
        // the FVM cap without loosening unit/share guards; lower references
        // never tighten below the count-scaled cap.
        let priced =
            effective_virtual_category_cap(&configured, "stickers", 11_927, 38_330, 63_700);
        assert_eq!(priced.max_units, large.max_units);
        assert_eq!(priced.max_fvm_cents, large.max_fvm_cents * 63_700 / 10_000);
        assert_eq!(priced.max_share_house_bps, large.max_share_house_bps);
        let lowered =
            effective_virtual_category_cap(&configured, "stickers", 11_927, 38_330, 5_000);
        assert_eq!(lowered.max_fvm_cents, large.max_fvm_cents);
        assert_eq!(reference_price_scale_bps(63_700, 10_000), 63_700);
        assert_eq!(reference_price_scale_bps(5_000, 10_000), 10_000);
        assert_eq!(reference_price_scale_bps(0, 10_000), 10_000);
        // Explicitly relaxed share caps stay relaxed.
        let relaxed = effective_virtual_category_cap(
            &CategoryCapConfig {
                max_units: 4_000,
                max_fvm_cents: 3_000_000,
                max_share_house_bps: 20_000,
            },
            "stickers",
            11_927,
            38_330,
            10_000,
        );
        assert_eq!(relaxed.max_share_house_bps, 20_000);
    }

    #[test]
    fn sticker_category_caps_scale_with_recalibrated_stock_and_activate_share_guard() {
        let configured = CategoryCapConfig {
            max_units: 5_000,
            max_fvm_cents: 800_000,
            max_share_house_bps: 4_000,
        };
        let scaled =
            effective_virtual_category_cap(&configured, "stickers", 11_927, 38_330, 10_000);
        assert_eq!(scaled.max_units, 5_000 * 11_927 / 82);
        assert_eq!(scaled.max_units, 727_256);
        assert_eq!(scaled.max_fvm_cents, 800_000 * 11_927 / 82);
        assert_eq!(scaled.max_fvm_cents, 116_360_975);
        assert_eq!(
            scaled.max_share_house_bps, VIRTUAL_SHARE_HOUSE_BPS_CEILING,
            "recalibrated sticker share cap scales to the active 80% ceiling instead of staying relaxed"
        );
        let priced =
            effective_virtual_category_cap(&configured, "stickers", 11_927, 38_330, 19_293);
        assert_eq!(priced.max_units, scaled.max_units);
        assert_eq!(priced.max_fvm_cents, scaled.max_fvm_cents * 19_293 / 10_000);
        assert_eq!(priced.max_share_house_bps, VIRTUAL_SHARE_HOUSE_BPS_CEILING);
    }

    #[test]
    fn virtual_cap_scaling_saturates_without_overflow() {
        let configured = CategoryCapConfig {
            max_units: u64::MAX,
            max_fvm_cents: i64::MAX,
            max_share_house_bps: 10_000,
        };
        let scaled =
            effective_virtual_category_cap(&configured, "stickers", u64::MAX, u64::MAX, 10_000);
        assert_eq!(scaled.max_units, u64::MAX);
        assert_eq!(scaled.max_fvm_cents, i64::MAX);
        assert_eq!(scaled.max_share_house_bps, VIRTUAL_SHARE_HOUSE_BPS_CEILING);
        // Zero / negative configured caps stay non-positive for callers to clamp.
        let zero = effective_virtual_category_cap(
            &CategoryCapConfig {
                max_units: 0,
                max_fvm_cents: -5,
                max_share_house_bps: 0,
            },
            "stickers",
            123,
            6_000,
            10_000,
        );
        assert_eq!(zero.max_units, 0);
        assert_eq!(zero.max_fvm_cents, -5);
        assert_eq!(zero.max_share_house_bps, 0);
        // Positive configured caps scale to zero when the category has no SKUs.
        let positive = CategoryCapConfig {
            max_units: 4_000,
            max_fvm_cents: 3_000_000,
            max_share_house_bps: 600,
        };
        let empty = effective_virtual_category_cap(&positive, "stickers", 0, 4_108, 10_000);
        assert_eq!(empty.max_units, 0);
        assert_eq!(empty.max_fvm_cents, 0);
        assert_eq!(empty.max_share_house_bps, 0);
        assert_eq!(scale_u64_ratio(4_000, 0, 82), 0);
        assert_eq!(scale_i64_ratio(3_000_000, 0, 82), 0);
    }

    fn legacy_adjust_virtual_touched_sku(
        rules: &crate::world::WorldRules,
        base: &super::VaultVirtualSkuBaseline,
        stock: u64,
        market_fvm: Option<i64>,
        intake_state_override: Option<crate::vault::state::IntakeState>,
        entry: &mut super::CapAcc,
        stock_fvm_total: &mut i64,
    ) {
        let base_stock = base.base_stock;
        let base_stock_i64 = i64::try_from(base_stock).unwrap_or(i64::MAX);
        let base_fvm = base.base_fvm_cents;
        let stock_i64 = i64::try_from(stock).unwrap_or(i64::MAX);
        let unit_fvm = market_fvm.unwrap_or(base.seed_price_cents);
        let fvm = stock_i64.saturating_mul(unit_fvm);
        let intake_state = intake_state_override.unwrap_or_else(|| {
            super::intake_state_for_target(&rules.vault, base.target_units_micro, stock)
        });
        let heuristic_unit = base.heuristic_unit_cents;
        let reference_unit = base.reference_unit_cents;
        entry.identified = entry.identified.saturating_sub(1);
        entry.remove_state(base.state);
        entry.units = entry.units.saturating_sub(base_stock);
        entry.fvm_cents = entry.fvm_cents.saturating_sub(base_fvm);
        entry.heuristic_fvm_cents = entry
            .heuristic_fvm_cents
            .saturating_sub(base_stock_i64.saturating_mul(heuristic_unit));
        entry.reference_fvm_cents = entry
            .reference_fvm_cents
            .saturating_sub(base_stock_i64.saturating_mul(reference_unit));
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
        *stock_fvm_total = stock_fvm_total.saturating_sub(base_fvm).saturating_add(fvm);
    }

    #[test]
    #[allow(clippy::too_many_lines)]
    fn adjusted_virtual_touched_sku_matches_legacy_and_preserves_noops() {
        let (catalog, content) = crate::test_support::load_curated_catalog_and_content();
        let world = crate::world::initialize_new_world(
            &catalog,
            &content,
            &content.config,
            730,
            1_700_006_400_000,
        )
        .expect("world");
        let rules = &world.rules;
        let state = super::intake_state_for_target(&rules.vault, 10_000_000, 13);
        let base = super::VaultVirtualSkuBaseline {
            sku: "test-sku".to_string(),
            state,
            base_stock: 13,
            seed_price_cents: 100,
            seed_liquidity_tier: "high".to_string(),
            supply_tier: None,
            has_seed: true,
            target_units_micro: 10_000_000,
            category: "rifles".to_string(),
            collection: None,
            tradable: true,
            anchor_cents: 100,
            collar_min_cents: 35,
            collar_max_cents: 250,
            untouched_sale_bps: 10_000,
            heuristic_unit_cents: 90,
            reference_unit_cents: 110,
            base_fvm_cents: 1_300,
        };
        let initial = super::CapAcc {
            skus: 1,
            identified: 1,
            open: u64::from(state == crate::vault::IntakeState::Open),
            full: u64::from(state == crate::vault::IntakeState::Full),
            limited: u64::from(state == crate::vault::IntakeState::Limited),
            reopening: u64::from(state == crate::vault::IntakeState::Reopening),
            units: base.base_stock,
            fvm_cents: base.base_fvm_cents,
            reference_fvm_cents: i64::try_from(base.base_stock)
                .unwrap_or(i64::MAX)
                .saturating_mul(base.reference_unit_cents),
            heuristic_fvm_cents: i64::try_from(base.base_stock)
                .unwrap_or(i64::MAX)
                .saturating_mul(base.heuristic_unit_cents),
        };
        let cases = [
            (13u64, None, None),
            (13, Some(120), Some(crate::vault::IntakeState::Full)),
            (20, Some(90), None),
            (5, None, Some(crate::vault::IntakeState::Open)),
        ];
        for (stock, market_fvm, override_state) in cases {
            let mut optimized = initial;
            let mut optimized_total = base.base_fvm_cents;
            super::adjust_virtual_touched_sku(
                rules,
                &base,
                stock,
                market_fvm,
                override_state,
                &mut optimized,
                &mut optimized_total,
            );
            let mut legacy = initial;
            let mut legacy_total = base.base_fvm_cents;
            legacy_adjust_virtual_touched_sku(
                rules,
                &base,
                stock,
                market_fvm,
                override_state,
                &mut legacy,
                &mut legacy_total,
            );
            assert_eq!(
                (
                    optimized.skus,
                    optimized.identified,
                    optimized.open,
                    optimized.full,
                    optimized.limited,
                    optimized.reopening,
                    optimized.units,
                    optimized.fvm_cents,
                    optimized.reference_fvm_cents,
                    optimized.heuristic_fvm_cents,
                ),
                (
                    legacy.skus,
                    legacy.identified,
                    legacy.open,
                    legacy.full,
                    legacy.limited,
                    legacy.reopening,
                    legacy.units,
                    legacy.fvm_cents,
                    legacy.reference_fvm_cents,
                    legacy.heuristic_fvm_cents,
                ),
                "stock={stock} market_fvm={market_fvm:?} override={override_state:?}"
            );
            assert_eq!(optimized_total, legacy_total);
        }
    }
}
