//! VAULT730 integer pricing: retail markup, demand/stock pressure, buyback
//! margin with step-downs, hard `buyback ≤ sale × (1 − min_margin)` guard,
//! promo pricing and unique instance attribute premiums.

mod asks;
mod buyback;
mod core;
#[cfg(test)]
mod tests;

pub use crate::vault::unique::*;

pub use asks::{
    VAULT_HOUSE_BACKING_SOURCE, VaultHouseBacking, effective_retail_ask_cents,
    max_effective_retail_ask_cents, min_effective_retail_ask_cents, vault_house_backing,
};
pub use buyback::buyback_guard_cap;
pub use core::{
    VaultDifficulty, VaultInstanceQuote, VaultListKey, VaultSkuQuote, difficulty_for, floor_bps,
    instance_normal_sale_cents, instance_quote, instance_source_tier_label, market_state_opt,
    pct_half_up, round_bps, sku_normal_sale_cents, sku_normal_sale_from_reference, sku_quote,
    vault_list_key,
};

#[allow(unused_imports)]
pub(crate) use asks::{
    automated_buy_caps, automated_buy_caps_with_promo_discount,
    effective_retail_ask_cents_with_meta, max_effective_retail_ask_cents_with_meta,
    min_effective_retail_ask_cents_with_meta,
};
#[allow(unused_imports)]
pub(crate) use buyback::{
    BuybackPricingContext, effective_buyback_cents, effective_buyback_cents_with_context,
    effective_buyback_cents_with_promo_discount,
};
