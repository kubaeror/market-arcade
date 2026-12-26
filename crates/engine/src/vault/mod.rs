//! VAULT730 storefront subsystem (Task 6): retail/trade-desk/house books,
//! dynamic pricing, intake/flood/meta, promos, checkout, buyback and tick
//! hooks.

pub mod buyback;
pub mod campaigns;
pub mod checkout;
pub mod floats;
pub mod house;
pub mod intake;
pub mod meta;
pub mod offers;
pub mod pricing;
pub mod promos;
pub mod seed;
pub mod state;
pub mod supply;
pub mod tick;
pub mod unique;
pub mod virtual_stock;

pub use buyback::{
    BuybackLineQuote, BuybackLineRequest, BuybackPreview, BuybackRequest, BuybackResult,
    BuybackStackSold,
};
pub use campaigns::{
    CampaignCtaView, CampaignDiscountView, CampaignFilterView, CampaignHeadlineView,
    CampaignItemView, CampaignSummaryView, DealSectionView, MAX_CAMPAIGN_RECORDS,
    PromoCampaignView,
};
pub use checkout::{
    CheckoutLineRequest, CheckoutLineView, CheckoutPreview, CheckoutRequest, CheckoutResult,
    CheckoutStackResult,
};
pub use floats::{
    FLOAT_MICRO_SCALE, FloatRarity, FloatTailWeights, draw_float_micro, draw_float_micro_in_range,
    draw_float_micro_with_weights, draw_unique_float_attributes,
    draw_unique_float_attributes_with_fallback, float_percentile_bps, float_rarity,
    float_rarity_for_bounds, resolve_float_bounds,
};
pub use intake::{BuybackAvailability, CategoryCapStatus, IntakeTransition, QuotaSummary};
pub use meta::ClearanceCandidate;
pub use offers::{
    MAX_VAULT_ASK_LEVELS, MAX_VAULT_BID_LEVELS, MAX_VAULT_OFFERS, VAULT_ASK_LEVEL_ID_BASE,
    VAULT_BID_LEVEL_ID_BASE, VAULT_BUYBACK_SOURCE, VAULT_OFFER_SOURCE, VAULT_OFFER_TTL_TICKS,
    VAULT_TREASURY_SOURCE, VaultBuybackLineSelection, VaultBuybackSelection,
    VaultCheckoutLineSelection, VaultCheckoutSelection, VaultOfferBook, VaultOfferLevel,
    VaultOfferSummary, validate_offer_generation, vault_ask_level_offer_id,
    vault_bid_level_offer_id, vault_offer_id_for_instance, vault_offer_schedule,
};
pub use pricing::{
    UniquePremiums, VAULT_HOUSE_BACKING_SOURCE, VaultDifficulty, VaultHouseBacking,
    VaultInstanceQuote, VaultListKey, VaultSkuQuote, buyback_guard_cap, difficulty_for,
    instance_cashout_value_cents, instance_normal_sale_cents, instance_quote, instance_value_cents,
    sku_quote, stack_unit_value_cents, vault_house_backing, vault_list_key,
};
pub use promos::PromoView;
pub use state::{
    CheckoutChange, HOUSE_RETAIL_ACTOR, HOUSE_TRADE_DESK_ACTOR, HOUSE_TREASURY_ACTOR, HouseState,
    IntakeState, Promo, PromoCampaign, PromoOverhang, QuotaUsage, SkuVaultState, TreasuryAccount,
    VaultPricePoint, VaultState,
};
pub use supply::{SUPPLY_TIER_COUNT, SUPPLY_TIER_FORMAT_VERSION, SupplyTier};
pub use unique::{core_attribute_premium_bps, sku_bulk_purchasable, sku_is_floatless_unique};
pub use virtual_stock::{
    VIRTUAL_INSTANCE_PREFIX, VIRTUAL_STOCK_SKU_THRESHOLD, parse_virtual_instance_id,
    virtual_base_stock, virtual_instance_id, virtual_offer_pool, virtual_offer_pool_with_count,
};
