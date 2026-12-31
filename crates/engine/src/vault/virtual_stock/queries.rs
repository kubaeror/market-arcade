use crate::inventory::ItemInstance;
use crate::vault::state::HOUSE_RETAIL_ACTOR;
use crate::vault::supply::{
    SupplyTier, is_finite_or_scarce_supply, is_finite_supply, is_limited_container_sku,
};
use crate::world::World;

use super::baseline::{VIRTUAL_STOCK_SKU_THRESHOLD, virtual_base_stock_with_profile};
use super::effective::effective_reference_price_cents;
use super::offers::parse_virtual_instance_id;

impl World {
    /// Whether this world uses virtual/lazy VAULT730 supply.
    #[must_use]
    pub fn vault_virtual_stock_enabled(&self) -> bool {
        self.catalog.skus.len() >= VIRTUAL_STOCK_SKU_THRESHOLD
    }

    /// Applied `PriceBook` supply tier for `sku`, regardless of whether the
    /// current catalog uses virtual stock (metadata-only accessor).
    #[must_use]
    pub fn applied_supply_tier(&self, sku: &str) -> Option<SupplyTier> {
        self.market.supply_tiers.get(sku).copied()
    }

    /// Effective supply tier for virtual stock computation. Always `None` for
    /// curated (<6,000 SKU) worlds so curated supply behavior is unchanged.
    #[must_use]
    pub fn vault_supply_tier(&self, sku: &str) -> Option<SupplyTier> {
        if !self.vault_virtual_stock_enabled() {
            return None;
        }
        self.market.supply_tiers.get(sku).copied()
    }

    /// Whether `sku` is one of the catalog's limited/unmapped containers
    /// (finite single-unit supply, never restocked or promoted).
    #[must_use]
    pub fn vault_limited_supply(&self, sku: &str) -> bool {
        let Some(meta) = self.catalog.sku(sku) else {
            return false;
        };
        is_limited_container_sku(sku, meta.stackable, &meta.category)
    }

    /// Whether `sku` was permanently removed from Vault supply by a
    /// `case_discontinued` world event. Discontinued SKUs receive no new
    /// Vault stock (restock/events/campaigns/booms/promos/buyback) and are no
    /// longer sold from Vault retail; existing held copies stay tradable and
    /// openable.
    #[must_use]
    pub fn vault_discontinued_supply(&self, sku: &str) -> bool {
        self.world_events.discontinued_containers.contains(sku)
    }

    /// Whether supply for `sku` is finite: tier 0 (`Finite`), a limited
    /// container, a discontinued container, or an effective baseline of zero.
    /// Finite SKUs must not be restocked by campaigns/events or receive promo
    /// offers. Tier-0 metadata is only consulted in virtual mode (curated
    /// worlds keep their eager stock rules); limited-container and
    /// discontinued classification are metadata/event state.
    #[must_use]
    pub fn vault_finite_supply(&self, sku: &str) -> bool {
        if self.vault_limited_supply(sku) || self.vault_discontinued_supply(sku) {
            return true;
        }
        // Shared predicate includes the tier-0 zero baseline and any explicit
        // effective baseline of zero. Non-retail SKUs have no baseline and are
        // treated as unbounded here (they are rejected by promo/tradability
        // guards separately).
        let tier = self.vault_supply_tier(sku);
        let effective_base = self.vault_virtual_base_stock_for(sku).unwrap_or(u64::MAX);
        is_finite_supply(tier, effective_base, false)
    }

    /// Whether supply for `sku` is finite or scarce: finite supply, a
    /// `Scarce` tier, or an effective baseline of at most one unit (for
    /// example a price-capped `>= $1,000` item or a limited container).
    /// Curated worlds without persisted tier metadata and no limited SKUs
    /// always return `false` unless the SKU was discontinued by an event.
    #[must_use]
    pub fn vault_finite_or_scarce_supply(&self, sku: &str) -> bool {
        if self.vault_limited_supply(sku) || self.vault_discontinued_supply(sku) {
            return true;
        }
        if !self.vault_virtual_stock_enabled() {
            return false;
        }
        let tier = self.vault_supply_tier(sku);
        let base = self.vault_virtual_base_stock_for(sku).unwrap_or(u64::MAX);
        is_finite_or_scarce_supply(tier, base)
    }

    /// Whether `instance` is an unmaterialized-plan Vault house offer still in
    /// the Retail Book's lazy baseline allocation.
    #[must_use]
    pub(crate) fn vault_is_lazy_baseline_instance(&self, instance: &ItemInstance) -> bool {
        self.vault_virtual_stock_enabled()
            && instance.owner_id == HOUSE_RETAIL_ACTOR
            && instance.source == "vault_initial"
            && parse_virtual_instance_id(&instance.id).is_some()
    }

    /// Whether `stack` is part of the Retail Book's lazy baseline allocation.
    #[must_use]
    pub(crate) fn vault_is_lazy_baseline_stack(&self, stack: &crate::inventory::ItemStack) -> bool {
        self.vault_virtual_stock_enabled()
            && stack.owner_id == HOUSE_RETAIL_ACTOR
            && stack.source == "vault_initial"
    }

    /// Deterministic virtual baseline stock for `sku` if it exists.
    #[must_use]
    pub fn vault_virtual_base_stock_for(&self, sku: &str) -> Option<u64> {
        if !self.is_sku_retail_sellable(sku) {
            return None;
        }
        let meta = self.catalog.sku(sku)?;
        Some(virtual_base_stock_with_profile(
            self.seed,
            &self.rules.vault,
            sku,
            meta.stackable,
            &meta.category,
            effective_reference_price_cents(&self.market, sku, meta),
            self.catalog.sku_rarity_tier(meta),
            self.vault_supply_tier(sku),
        ))
    }
}
