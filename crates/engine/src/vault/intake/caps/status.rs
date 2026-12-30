use std::borrow::Cow;
use std::collections::BTreeMap;

use crate::valuation::mul_div_sat;
use crate::vault::intake::{CategoryCapStatus, IntakeState};
use crate::vault::virtual_stock::{
    effective_reference_price_cents, intake_state_for_target, virtual_base_stock_with_profile,
};

use super::baseline::{VaultVirtualSkuBaseline, cached_vault_virtual_baseline};
use super::scale::{effective_virtual_category_cap, reference_price_scale_bps};

/// Computes category cap statuses and returns per-SKU `(sku, category, stock)`
/// rows from the same catalog pass for tick callers.
#[allow(clippy::too_many_lines, clippy::type_complexity)]
pub(crate) fn compute_category_statuses<'a>(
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

#[derive(Debug, Clone, Copy, Default)]
pub(super) struct CapAcc {
    pub(super) skus: u64,
    pub(super) identified: u64,
    pub(super) open: u64,
    pub(super) full: u64,
    pub(super) limited: u64,
    pub(super) reopening: u64,
    pub(super) units: u64,
    pub(super) fvm_cents: i64,
    pub(super) reference_fvm_cents: i64,
    pub(super) heuristic_fvm_cents: i64,
}

impl CapAcc {
    pub(super) fn add_state(&mut self, state: IntakeState) {
        match state {
            IntakeState::Open => self.open = self.open.saturating_add(1),
            IntakeState::Full => self.full = self.full.saturating_add(1),
            IntakeState::Limited => self.limited = self.limited.saturating_add(1),
            IntakeState::Reopening => self.reopening = self.reopening.saturating_add(1),
        }
    }

    pub(super) fn remove_state(&mut self, state: IntakeState) {
        match state {
            IntakeState::Open => self.open = self.open.saturating_sub(1),
            IntakeState::Full => self.full = self.full.saturating_sub(1),
            IntakeState::Limited => self.limited = self.limited.saturating_sub(1),
            IntakeState::Reopening => self.reopening = self.reopening.saturating_sub(1),
        }
    }
}

pub(super) fn adjust_virtual_touched_sku(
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
pub(super) fn compute_virtual_category_status(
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
