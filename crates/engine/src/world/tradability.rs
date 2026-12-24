//! Single source of truth for tradability and retail/promo eligibility.
//!
//! Keys and the five collectible medal/trophy kinds are non-tradable in every
//! player venue. Keys stay purchasable from Vault retail at normal price; the
//! five collectible kinds are hidden from Vault retail. No promotions are
//! allowed on any non-tradable SKU.

use crate::error::WorldError;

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

    /// Validates that `base_id` is known and tradable.
    ///
    /// # Errors
    ///
    /// Returns [`WorldError::ItemNotTradable`] when the base exists but is
    /// non-tradable. Unknown bases return `None` from callers' own validation
    /// before this helper, so the error carries the base id.
    pub fn ensure_base_tradable(&self, base_id: &str) -> Result<(), WorldError> {
        if self.catalog.base(base_id).is_some() && !self.catalog.base_is_tradable(base_id) {
            return Err(WorldError::ItemNotTradable {
                sku: base_id.to_string(),
            });
        }
        Ok(())
    }

    /// Whether a SKU may receive Vault promotions. False for non-tradables
    /// (keys + five collectible kinds) and unknown SKUs.
    #[must_use]
    pub fn is_sku_promo_eligible(&self, sku: &str) -> bool {
        self.catalog.sku_is_tradable(sku)
    }

    /// Whether a SKU is sold from Vault retail. True for keys and ordinary
    /// tradable items; false for the five hidden collectible kinds and unknown
    /// SKUs.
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

    /// Minimum per-unit permanent basis cap among the units of `sku` that
    /// `owner_id` would actually give in a sale of `qty` units, or `None`
    /// when no promo-purchased unit is part of the planned sale.
    #[must_use]
    pub fn promo_purchase_sale_unit_cap(&self, owner_id: &str, sku: &str, qty: u64) -> Option<i64> {
        let stackable = self.catalog.sku(sku)?.stackable;
        let plan = self.plan_sell(owner_id, sku, stackable, qty, None).ok()?;
        match plan {
            crate::inventory::SellPlan::Instances(ids) => ids
                .iter()
                .filter_map(|id| self.inventory.instances.get(id))
                .filter(|instance| instance.promo_purchase)
                .map(|instance| self.promo_purchase_guard_cap(instance.cost_basis_cents))
                .min(),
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
        }
    }

    /// Minimum per-unit permanent basis cap among promo-purchased stack units
    /// planned for a stack sale.
    #[must_use]
    pub fn promo_purchase_stack_unit_cap(
        &self,
        owner_id: &str,
        sku: &str,
        qty: u64,
    ) -> Option<i64> {
        let plan = self.plan_sell(owner_id, sku, true, qty, None).ok()?;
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

    /// Whether a Market actor is an automated bot/venue rather than a human
    /// profile. Used by A-1 to keep promo-purchased units out of automated
    /// buy liquidity permanently while preserving human-to-human trading.
    #[must_use]
    pub fn is_automated_market_actor(&self, owner_id: &str) -> bool {
        self.profile(owner_id).is_none()
    }
}
