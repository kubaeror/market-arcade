//! Intake caps, category status aggregation and target-stock helpers.

use std::collections::BTreeMap;

use super::{CategoryCapStatus, DAY_MS, IntakeState, NO_SALES_DAYS_OF_SUPPLY};
use crate::valuation::mul_div_sat;
use crate::vault::state::SkuVaultState;
use crate::vault::virtual_stock::{derived_intake_state, virtual_base_stock};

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
    Vec<(&'a str, &'a str, u64)>,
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
    let mut rows: Vec<(&'a str, &'a str, u64)> = Vec::with_capacity(catalog.skus.len());
    let mut stock_fvm_total = 0i64;
    let mut stock_iter = vault.stock_units.iter().peekable();
    let mut seed_iter = market.seeds.iter().peekable();
    let mut market_iter = market.skus.iter().peekable();
    let mut state_iter = vault.skus.iter().peekable();
    for (sku, meta) in &catalog.skus {
        let sku_str = sku.as_str();
        while stock_iter.peek().is_some_and(|(k, _)| k.as_str() < sku_str) {
            stock_iter.next();
        }
        let stock = stock_iter
            .peek()
            .filter(|(k, _)| k.as_str() == sku_str)
            .map_or(0, |(_, v)| **v);
        rows.push((sku_str, meta.category.as_str(), stock));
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
    Vec<(&'a str, &'a str, u64)>,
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
    let mut acc: BTreeMap<&'a str, Acc> = BTreeMap::new();
    let mut rows: Vec<(&'a str, &'a str, u64)> = Vec::with_capacity(vault.skus.len());
    let mut stock_fvm_total = 0i64;
    let mut stock_iter = vault.stock_units.iter().peekable();
    let mut seed_iter = market.seeds.iter().peekable();
    let mut market_iter = market.skus.iter().peekable();
    let mut state_iter = vault.skus.iter().peekable();
    for (sku, meta) in &catalog.skus {
        let sku_str = sku.as_str();
        while stock_iter.peek().is_some_and(|(k, _)| k.as_str() < sku_str) {
            stock_iter.next();
        }
        let stock = stock_iter
            .peek()
            .filter(|(k, _)| k.as_str() == sku_str)
            .map_or_else(
                || virtual_base_stock(seed, &rules.vault, sku_str, meta.stackable),
                |(_, qty)| **qty,
            );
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
        let stored_intake = state_iter
            .peek()
            .filter(|(k, _)| k.as_str() == sku_str)
            .map(|(_, state)| state.intake_state);
        let intake_state = stored_intake
            .unwrap_or_else(|| derived_intake_state(&rules.vault, &meta.liquidity_tier, stock));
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
            IntakeState::Limited => {
                entry.any_limited = true;
                entry.all_full = false;
            }
            IntakeState::Reopening => {
                entry.any_reopening = true;
                entry.all_full = false;
            }
            IntakeState::Full => {}
            IntakeState::Open => entry.all_full = false,
        }
    }
    for sku in vault.skus.keys() {
        let Some((catalog_sku, meta)) = catalog.skus.get_key_value(sku) else {
            continue;
        };
        let stock = vault
            .stock_units
            .get(sku)
            .copied()
            .unwrap_or_else(|| virtual_base_stock(seed, &rules.vault, sku, meta.stackable));
        rows.push((catalog_sku.as_str(), meta.category.as_str(), stock));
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

impl crate::world::World {
    /// Current retail stock units for a SKU.
    #[must_use]
    pub fn vault_stock_units(&self, sku: &str) -> u64 {
        if let Some(stock) = self.vault.stock_units.get(sku) {
            return *stock;
        }
        if self.vault_virtual_stock_enabled()
            && let Some(meta) = self.catalog.sku(sku)
        {
            return crate::vault::virtual_stock::virtual_base_stock(
                self.seed,
                &self.rules.vault,
                sku,
                meta.stackable,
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
        let base = self
            .catalog
            .sku(sku)
            .and_then(|meta| {
                self.rules
                    .vault
                    .intake
                    .base_target_units
                    .get(&meta.liquidity_tier)
                    .copied()
            })
            .unwrap_or(6);
        i64::try_from(base)
            .unwrap_or(6)
            .max(1)
            .saturating_mul(1_000_000)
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
        let state = self.vault_effective_sku_state(sku);
        if state.intake_state != IntakeState::Limited {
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

    /// Sum of current stock FVM across all tracked retail stock, using
    /// synchronized sorted iterators to avoid per-SKU map lookups.
    #[must_use]
    fn vault_total_stock_fvm_cents(&self) -> i64 {
        if self.vault_virtual_stock_enabled() {
            let mut total = 0i64;
            let mut stock_iter = self.vault.stock_units.iter().peekable();
            let mut market_iter = self.market.skus.iter().peekable();
            let mut seed_iter = self.market.seeds.iter().peekable();
            for (sku, meta) in &self.catalog.skus {
                let sku_str = sku.as_str();
                while stock_iter.peek().is_some_and(|(k, _)| k.as_str() < sku_str) {
                    stock_iter.next();
                }
                let qty = stock_iter
                    .peek()
                    .filter(|(k, _)| k.as_str() == sku_str)
                    .map_or_else(
                        || {
                            virtual_base_stock(
                                self.seed,
                                &self.rules.vault,
                                sku_str,
                                meta.stackable,
                            )
                        },
                        |(_, value)| **value,
                    );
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
                while seed_iter.peek().is_some_and(|(k, _)| k.as_str() < sku_str) {
                    seed_iter.next();
                }
                let seed_price = seed_iter
                    .peek()
                    .filter(|(k, _)| k.as_str() == sku_str)
                    .map(|(_, seed)| seed.seed_price_cents.max(1));
                let unit = market_fvm.or(seed_price).unwrap_or(1);
                total = total
                    .saturating_add(i64::try_from(qty).unwrap_or(i64::MAX).saturating_mul(unit));
            }
            return total;
        }
        let mut total = 0i64;
        let mut market_iter = self.market.skus.iter().peekable();
        let mut seed_iter = self.market.seeds.iter().peekable();
        for (sku, qty) in &self.vault.stock_units {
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

    fn vault_virtual_category_cap_status(&self, category: &str) -> CategoryCapStatus {
        if let Some(status) = self.vault_all_category_statuses().get(category) {
            return status.clone();
        }
        let cap = self
            .rules
            .vault
            .intake
            .category_caps
            .get(category)
            .cloned()
            .unwrap_or_default();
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

    /// Category cap usage snapshot.
    #[must_use]
    pub fn vault_category_cap_status(&self, category: &str) -> CategoryCapStatus {
        if self.vault_virtual_stock_enabled() {
            return self.vault_virtual_category_cap_status(category);
        }
        let mut units = 0u64;
        let mut fvm_cents = 0i64;
        let mut any_limited = false;
        let mut any_reopening = false;
        let mut all_full = true;
        let mut any_sku = false;
        for (sku, meta) in &self.catalog.skus {
            if meta.category != category {
                continue;
            }
            any_sku = true;
            let stock = self.vault_stock_units(sku);
            units = units.saturating_add(stock);
            let unit_fvm = self.sku_fvm_cents(sku).max(1);
            fvm_cents = fvm_cents.saturating_add(
                i64::try_from(stock)
                    .unwrap_or(i64::MAX)
                    .saturating_mul(unit_fvm),
            );
            if let Some(state) = self.vault.skus.get(sku) {
                match state.intake_state {
                    IntakeState::Limited => any_limited = true,
                    IntakeState::Reopening => any_reopening = true,
                    IntakeState::Full => {}
                    IntakeState::Open => all_full = false,
                }
                if state.intake_state != IntakeState::Full {
                    all_full = false;
                }
            } else {
                all_full = false;
            }
        }
        if !any_sku {
            all_full = false;
        }
        let cap = self
            .rules
            .vault
            .intake
            .category_caps
            .get(category)
            .cloned()
            .unwrap_or_default();
        let total_stock_fvm = self.vault_total_stock_fvm_cents();
        let house_capital = self
            .vault
            .house
            .treasury
            .reserve_cents
            .max(0)
            .saturating_add(total_stock_fvm)
            .max(1);
        let share_bps = mul_div_sat(fvm_cents.max(0), 10_000, house_capital);
        let units_cap_hit = units >= cap.max_units.max(1);
        let fvm_cap_hit = fvm_cents >= cap.max_fvm_cents.max(1);
        let share_cap_hit = share_bps >= i64::try_from(cap.max_share_house_bps).unwrap_or(1_500);
        let at_cap = units_cap_hit || fvm_cap_hit || share_cap_hit;
        let near_cap = units.saturating_mul(100) >= cap.max_units.max(1).saturating_mul(95)
            || fvm_cents.saturating_mul(100) >= cap.max_fvm_cents.max(1).saturating_mul(95)
            || share_bps.saturating_mul(100)
                >= i64::try_from(cap.max_share_house_bps)
                    .unwrap_or(1_500)
                    .saturating_mul(95);
        let state = if at_cap || (any_sku && all_full) {
            IntakeState::Full
        } else if any_limited || near_cap {
            IntakeState::Limited
        } else if any_reopening {
            IntakeState::Reopening
        } else {
            IntakeState::Open
        };
        CategoryCapStatus {
            category: category.to_string(),
            units,
            max_units: cap.max_units,
            fvm_cents,
            max_fvm_cents: cap.max_fvm_cents,
            capital_share_bps: share_bps,
            max_share_house_bps: i64::try_from(cap.max_share_house_bps).unwrap_or(1_500),
            at_cap,
            near_cap,
            state,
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
        let cap = self
            .rules
            .vault
            .intake
            .category_caps
            .get(category)
            .cloned()
            .unwrap_or_default();
        let unit = unit_value_cents.max(1);
        let units_room = cap.max_units.saturating_sub(status.units).saturating_sub(1);
        let fvm_room = u64::try_from(
            cap.max_fvm_cents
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
        let share = i128::from(cap.max_share_house_bps.min(10_000));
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
