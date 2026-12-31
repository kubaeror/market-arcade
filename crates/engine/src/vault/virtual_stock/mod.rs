//! Virtual/lazy VAULT730 stock for large catalogs.
//!
//! Full-catalog worlds must not materialize per-SKU house instances/stacks or
//! per-SKU vault state maps upfront. Instead deterministic virtual stock is
//! derived on demand from `(world.seed, sku)`: mapped `PriceBook` supply tiers
//! use fixed price/rarity-aware per-tier baselines (with category-aware sticker
//! stackable tiers and capped unmapped fallback ranges whose target is always
//! `max(1, effective + 1)`), limited containers use a deterministic single
//! finite unit, and other unmapped SKUs keep deterministic seed-derived
//! fallback ranges with the same caps applied. Curated worlds below the
//! virtual threshold stay on the eager concrete seeder. Only SKUs whose
//! ownership or intake state changes receive sparse persisted entries, and
//! concrete inventory is minted atomically when ownership actually changes.

mod baseline;
mod burn;
mod effective;
mod house_stock;
mod offers;
mod queries;
mod reconcile;
mod supply_plan;

pub use baseline::{
    VIRTUAL_INSTANCE_PREFIX, VIRTUAL_STOCK_SKU_THRESHOLD, virtual_base_stock,
    virtual_base_stock_for_category, virtual_base_stock_with_profile, virtual_base_stock_with_tier,
    virtual_base_stock_with_tier_for_category,
};
#[allow(unused_imports)]
pub(crate) use baseline::{
    derived_intake_state_with_supply_tier, intake_state_for_target, target_units_for_sku,
    target_units_micro_for_sku,
};
pub(crate) use effective::effective_reference_price_cents;
pub use offers::{
    parse_virtual_instance_id, virtual_instance_id, virtual_offer_pool,
    virtual_offer_pool_with_count,
};

#[cfg(test)]
use offers::insert_sold_slot;

#[cfg(test)]
mod tests;
