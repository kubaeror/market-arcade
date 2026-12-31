use std::collections::{BTreeMap, BTreeSet};

use crate::valuation::mul_div_sat;
use crate::vault::intake::{CategoryCapStatus, DAY_MS, IntakeState, NO_SALES_DAYS_OF_SUPPLY};
use crate::vault::state::SkuVaultState;
use crate::vault::virtual_stock::{
    effective_reference_price_cents, target_units_micro_for_sku, virtual_base_stock_with_profile,
};

use super::baseline::cached_vault_virtual_baseline;
use super::scale::effective_virtual_category_cap;
use super::status::{compute_category_statuses, compute_virtual_category_status};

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
