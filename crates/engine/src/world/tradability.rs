//! Single source of truth for tradability and retail/promo eligibility.
//!
//! Keys, all collectibles and souvenir-only stickers are non-tradable in every
//! player venue. Keys stay purchasable from Vault retail at normal price;
//! collectibles and souvenir-only stickers are hidden from Vault retail. No
//! promotions are allowed on any non-tradable SKU.

use domain::enums::TradePlatform;

use crate::error::WorldError;

/// Guarded value of a mixed promo/non-promo stack sale.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct StackPromoGuardLine {
    /// Total value at the caller's normal unit value, with promo lots capped.
    pub total_cents: i64,
    /// Whether any planned take belonged to a promo-purchased stack.
    pub any_promo: bool,
}

impl crate::world::World {
    /// Whether `base_id` is known and tradable.
    #[must_use]
    pub fn is_base_tradable(&self, base_id: &str) -> bool {
        self.catalog.base_is_tradable(base_id)
    }

    /// Whether `sku` is known and tradable.
    #[must_use]
    pub fn is_sku_tradable(&self, sku: &str) -> bool {
        self.catalog.sku_is_tradable(sku)
    }

    /// Validates that `sku` is known and tradable.
    ///
    /// # Errors
    ///
    /// Returns [`WorldError::InvalidSku`] for unknown SKUs (preserving the
    /// existing lookup contract) and [`WorldError::ItemNotTradable`] for known
    /// non-tradable SKUs.
    pub fn ensure_sku_tradable(&self, sku: &str) -> Result<(), WorldError> {
        if self.catalog.sku(sku).is_none() {
            return Err(WorldError::InvalidSku(sku.to_string()));
        }
        if !self.catalog.sku_is_tradable(sku) {
            return Err(WorldError::ItemNotTradable {
                sku: sku.to_string(),
            });
        }
        Ok(())
    }

    /// Validates that `base_id` is tradable when it exists in the catalog.
    ///
    /// Unknown base ids are left for callers' own existence validation, so
    /// this helper only rejects known non-tradable bases with
    /// [`WorldError::ItemNotTradable`] carrying the base id.
    ///
    /// # Errors
    ///
    /// Returns [`WorldError::ItemNotTradable`] when the base exists but is
    /// non-tradable.
    pub fn ensure_base_tradable(&self, base_id: &str) -> Result<(), WorldError> {
        if self.catalog.base(base_id).is_some() && !self.catalog.base_is_tradable(base_id) {
            return Err(WorldError::ItemNotTradable {
                sku: base_id.to_string(),
            });
        }
        Ok(())
    }

    /// Whether a SKU may receive Vault promotions. False for non-tradables
    /// (keys, collectibles and souvenir-only stickers) and unknown SKUs.
    #[must_use]
    pub fn is_sku_promo_eligible(&self, sku: &str) -> bool {
        self.catalog.sku_is_tradable(sku)
    }

    /// Whether a SKU is sold from Vault retail. True for keys and ordinary
    /// tradable items; false for collectibles, souvenir-only stickers and
    /// unknown SKUs.
    #[must_use]
    pub fn is_sku_retail_sellable(&self, sku: &str) -> bool {
        self.catalog.sku_is_retail_sellable(sku)
    }

    /// Validates that `sku` is known and sellable from Vault retail.
    pub(crate) fn ensure_sku_retail_sellable(&self, sku: &str) -> Result<(), WorldError> {
        if self.catalog.sku(sku).is_none() {
            return Err(WorldError::InvalidSku(sku.to_string()));
        }
        if !self.catalog.sku_is_retail_sellable(sku) {
            return Err(WorldError::ItemNotTradable {
                sku: sku.to_string(),
            });
        }
        Ok(())
    }

    /// Permanent A-1 guard cap for promo-purchased inventory: the maximum
    /// payout allowed for a unit whose actual purchase cost basis is
    /// `cost_basis_cents`. Uses the same minimum-margin shape as Vault
    /// buyback's hard guard and never depends on promo expiry/overhang.
    #[must_use]
    pub fn promo_purchase_guard_cap(&self, cost_basis_cents: i64) -> i64 {
        let min_margin = i64::try_from(self.rules.vault.min_buyback_margin_bps)
            .unwrap_or(300)
            .clamp(0, 9_999);
        crate::vault::pricing::buyback_guard_cap(cost_basis_cents, min_margin).max(0)
    }

    /// Minimum permanent basis cap across the explicit unique instance ids
    /// that a caller is about to sell, or `None` when none of them is
    /// promo-purchased.
    #[must_use]
    pub(crate) fn promo_purchase_unit_cap_for_instances(&self, ids: &[String]) -> Option<i64> {
        ids.iter()
            .filter_map(|id| self.inventory.instances.get(id))
            .filter(|instance| instance.promo_purchase)
            .map(|instance| self.promo_purchase_guard_cap(instance.cost_basis_cents))
            .min()
    }

    /// Minimum per-unit permanent basis cap across the promo-purchased stack
    /// lots planned for a stack sale, or `None` when no promo unit is planned.
    ///
    /// OTC quotes use one uniform unit price for every unit, so the minimum
    /// promo cap must apply to the whole block.
    #[must_use]
    pub(crate) fn promo_purchase_sale_unit_cap(
        &self,
        owner_id: &str,
        sku: &str,
        qty: u64,
    ) -> Option<i64> {
        let plan = self
            .plan_sell_for(TradePlatform::NonMarket, owner_id, sku, true, qty, None)
            .ok()?;
        match plan {
            crate::inventory::SellPlan::Stacks(takes) => takes
                .iter()
                .filter_map(|take| {
                    let stack = self.inventory.stacks.get(&take.stack_id)?;
                    stack.promo_purchase.then(|| {
                        self.promo_purchase_guard_cap(take.cost_basis_cents)
                            / i64::try_from(take.qty.max(1)).unwrap_or(i64::MAX)
                    })
                })
                .min(),
            crate::inventory::SellPlan::Instances(_) => None,
        }
    }

    /// Mixed-lot stack guard: prices each planned take at `unit_value_cents`
    /// per unit, capping only promo-purchased stack lots at their permanent
    /// cost-basis guard while leaving non-promo lots at the normal unit value.
    ///
    /// Returns `None` when the sale cannot be planned or is not stackable.
    pub(crate) fn promo_purchase_stack_guard_line(
        &self,
        owner_id: &str,
        sku: &str,
        qty: u64,
        unit_value_cents: i64,
    ) -> Option<StackPromoGuardLine> {
        if qty == 0 {
            return None;
        }
        let plan = self
            .plan_sell_for(TradePlatform::NonMarket, owner_id, sku, true, qty, None)
            .ok()?;
        let crate::inventory::SellPlan::Stacks(takes) = plan else {
            return None;
        };
        let unit = unit_value_cents.max(0);
        let mut total_cents = 0i64;
        let mut any_promo = false;
        for take in takes {
            let qty_i = i64::try_from(take.qty).unwrap_or(i64::MAX);
            let full = unit.saturating_mul(qty_i);
            let promo = self
                .inventory
                .stacks
                .get(&take.stack_id)
                .is_some_and(|stack| stack.promo_purchase);
            if promo {
                any_promo = true;
                let cap = self.promo_purchase_guard_cap(take.cost_basis_cents);
                total_cents = total_cents.saturating_add(full.min(cap));
            } else {
                total_cents = total_cents.saturating_add(full);
            }
        }
        Some(StackPromoGuardLine {
            total_cents,
            any_promo,
        })
    }

    /// Discount from `unit_price_cents * qty` needed to keep promo-purchased
    /// stack lots at or below their permanent cost-basis guard while paying
    /// normal price for any non-promo lots in the same planned sale.
    pub(crate) fn promo_purchase_stack_discount_cents(
        &self,
        owner_id: &str,
        sku: &str,
        qty: u64,
        unit_price_cents: i64,
    ) -> Option<i64> {
        let line = self.promo_purchase_stack_guard_line(owner_id, sku, qty, unit_price_cents)?;
        if !line.any_promo {
            return None;
        }
        let full = unit_price_cents
            .max(0)
            .saturating_mul(i64::try_from(qty).unwrap_or(i64::MAX));
        Some(full.saturating_sub(line.total_cents).max(0))
    }

    /// Whether a Market actor is an automated bot/venue rather than a human
    /// profile. Used by A-1 to keep promo-purchased units out of automated
    /// buy liquidity permanently while preserving human-to-human trading.
    #[must_use]
    pub fn is_automated_market_actor(&self, owner_id: &str) -> bool {
        self.profile(owner_id).is_none()
    }
}
