//! Deterministic clearance promo candidate detection from overstock / days of
//! supply.

use crate::valuation::mul_div_sat;

use super::state::ClearanceCandidate;

/// Maximum virtual-mode clearance candidates allocated per scan so a large
/// catalog cannot flood the candidate list.
const MAX_VIRTUAL_CLEARANCE_CANDIDATES: usize = 512;

impl crate::world::World {
    /// Whether a SKU's minimum clearance promo cooldown has elapsed.
    pub(crate) fn vault_promo_cooldown_elapsed(
        &self,
        last_promo_at_ms: Option<i64>,
        now: i64,
    ) -> bool {
        let min_duration = i64::try_from(
            self.rules
                .promos
                .duration_range_ms
                .first()
                .copied()
                .unwrap_or(3_600_000),
        )
        .unwrap_or(3_600_000)
        .max(1);
        last_promo_at_ms.is_none_or(|last| now.saturating_sub(last) >= min_duration)
    }

    /// Lists deterministic clearance promo candidates ordered by SKU id.
    #[must_use]
    #[allow(clippy::too_many_lines)]
    pub fn vault_clearance_candidates(&self) -> Vec<ClearanceCandidate> {
        let pins = &self.rules.vault.intake.initial;
        let discount = self.rules.promos.clearance_discount_bps;
        let now = self.world_time_ms;
        let active_skus: std::collections::BTreeSet<&str> = self
            .vault
            .promos
            .iter()
            .filter(|promo| promo.is_active(now))
            .map(|promo| promo.sku.as_str())
            .collect();
        let cutoff = now.saturating_sub(crate::vault::intake::DAY_MS);
        let k_soft = i64::try_from(self.rules.vault.intake.k_soft_bps).unwrap_or(13_000);
        if self.vault_virtual_stock_enabled() {
            let mut candidates = Vec::new();
            for (sku, meta) in &self.catalog.skus {
                if candidates.len() >= MAX_VIRTUAL_CLEARANCE_CANDIDATES {
                    break;
                }
                if !self.catalog.sku_meta_is_tradable(meta)
                    || !self.catalog.sku_meta_is_retail_sellable(meta)
                {
                    continue;
                }
                if active_skus.contains(sku.as_str()) {
                    continue;
                }
                let supply_tier = self.market.supply_tiers.get(sku).copied();
                let stock = if let Some(stock) = self.vault.stock_units.get(sku) {
                    *stock
                } else {
                    crate::vault::virtual_stock::virtual_base_stock_with_tier_for_category(
                        self.seed,
                        &self.rules.vault,
                        sku,
                        meta.stackable,
                        &meta.category,
                        supply_tier,
                    )
                };
                if stock == 0 {
                    continue;
                }
                let (target_micro, last_promo_at_ms, sold) =
                    if let Some(state) = self.vault.skus.get(sku) {
                        let sold = state
                            .recent_sales
                            .iter()
                            .filter(|sample| sample.at_ms > cutoff)
                            .map(|sample| sample.qty)
                            .fold(0u64, u64::saturating_add);
                        (
                            state.target_units_micro.max(1_000_000),
                            state.last_promo_at_ms,
                            sold,
                        )
                    } else {
                        let target_micro = crate::vault::virtual_stock::target_units_micro_for_sku(
                            &self.rules.vault,
                            self.seed,
                            sku,
                            meta.stackable,
                            &meta.category,
                            &meta.liquidity_tier,
                            supply_tier,
                        )
                        .max(1_000_000);
                        (target_micro, None, 0)
                    };
                if !self.vault_promo_cooldown_elapsed(last_promo_at_ms, now) {
                    continue;
                }
                let soft =
                    u64::try_from((mul_div_sat(target_micro, k_soft, 10_000) / 1_000_000).max(1))
                        .unwrap_or(1);
                let days = if sold == 0 {
                    crate::vault::intake::NO_SALES_DAYS_OF_SUPPLY
                } else {
                    stock.checked_div(sold).unwrap_or(0).max(1)
                };
                let overstock = stock >= soft.max(1);
                // No-sales sentinel days must not turn every untouched virtual
                // SKU into a flood candidate; require real sales velocity.
                let flood = sold > 0 && days >= pins.clearance_candidate_days_of_supply;
                if !overstock && !flood {
                    continue;
                }
                let reason = if overstock {
                    "overstock".to_string()
                } else {
                    "flood".to_string()
                };
                candidates.push(ClearanceCandidate {
                    sku: sku.clone(),
                    category: meta.category.clone(),
                    reason,
                    days_of_supply: days,
                    stock_units: stock,
                    soft_cap_units: soft,
                    suggested_discount_bps: discount.max(self.rules.promos.min_discount_bps),
                });
            }
            return candidates;
        }
        let mut candidates = Vec::new();
        let mut stock_iter = self.vault.stock_units.iter().peekable();
        let mut state_iter = self.vault.skus.iter().peekable();
        for (sku, meta) in &self.catalog.skus {
            if !self.is_sku_promo_eligible(sku) {
                continue;
            }
            while stock_iter
                .peek()
                .is_some_and(|(key, _)| key.as_str() < sku.as_str())
            {
                stock_iter.next();
            }
            let stock = stock_iter
                .peek()
                .filter(|(key, _)| key.as_str() == sku.as_str())
                .map_or(0, |(_, qty)| **qty);
            while state_iter
                .peek()
                .is_some_and(|(key, _)| key.as_str() < sku.as_str())
            {
                state_iter.next();
            }
            let state = state_iter
                .peek()
                .filter(|(key, _)| key.as_str() == sku.as_str())
                .map(|(_, state)| *state);
            if active_skus.contains(sku.as_str()) {
                continue;
            }
            let target_micro = state.map_or_else(
                || {
                    crate::vault::virtual_stock::target_units_micro_for_sku(
                        &self.rules.vault,
                        self.seed,
                        sku,
                        meta.stackable,
                        &meta.category,
                        &meta.liquidity_tier,
                        self.vault_supply_tier(sku),
                    )
                },
                |state| state.target_units_micro.max(1_000_000),
            );
            let soft =
                u64::try_from((mul_div_sat(target_micro, k_soft, 10_000) / 1_000_000).max(1))
                    .unwrap_or(1);
            let sold: u64 = state.map_or(0, |state| {
                state
                    .recent_sales
                    .iter()
                    .filter(|sample| sample.at_ms > cutoff)
                    .map(|sample| sample.qty)
                    .fold(0u64, u64::saturating_add)
            });
            let days = if sold == 0 {
                crate::vault::intake::NO_SALES_DAYS_OF_SUPPLY
            } else {
                stock.checked_div(sold).unwrap_or(0).max(1)
            };
            let overstock = stock >= soft.max(1);
            let flood = days >= pins.clearance_candidate_days_of_supply;
            if !overstock && !flood {
                continue;
            }
            let reason = if overstock {
                "overstock".to_string()
            } else {
                "flood".to_string()
            };
            candidates.push(ClearanceCandidate {
                sku: sku.clone(),
                category: meta.category.clone(),
                reason,
                days_of_supply: days,
                stock_units: stock,
                soft_cap_units: soft,
                suggested_discount_bps: discount.max(self.rules.promos.min_discount_bps),
            });
        }
        candidates
    }
}
