use serde::{Deserialize, Serialize};

use crate::error::WorldError;

use super::core::{VaultDifficulty, round_bps, sku_quote, sku_sale_bps_values};

/// Minimum and maximum configured Vault retail markup across every difficulty
/// profile (Standard 1,600 bps fallback when no profiles are configured).
fn retail_markup_bounds_bps(world: &crate::world::World) -> (i64, i64) {
    let mut min_bps: Option<i64> = None;
    let mut max_bps: Option<i64> = None;
    for profile in world.rules.difficulties.values() {
        let markup = profile.vault_base_markup_bps.max(0);
        min_bps = Some(min_bps.map_or(markup, |current| current.min(markup)));
        max_bps = Some(max_bps.map_or(markup, |current| current.max(markup)));
    }
    (min_bps.unwrap_or(1_600), max_bps.unwrap_or(1_600))
}

/// Conservative, viewer-independent Vault retail ask cap (cents) for `sku`.
///
/// Automated venues value/bid against the cheapest configured difficulty ask
/// so a buyer on any difficulty (notably Casual) can never buy Vault stock
/// below an automated cash-out/bid cap. Promo discounts are already
/// difficulty-independent and still flow through this path.
#[must_use]
pub fn min_effective_retail_ask_cents(world: &crate::world::World, sku: &str) -> Option<i64> {
    let meta = world.catalog.sku(sku)?;
    if !world.catalog.sku_meta_is_retail_sellable(meta) {
        return None;
    }
    let promo_discount_bps = world.vault_active_promo_discount_bps_at(sku, world.world_time_ms);
    min_effective_retail_ask_cents_with_meta(world, sku, meta, promo_discount_bps)
}

/// Maximum configured-difficulty Vault retail ask (cents) for `sku`.
///
/// Diagnostic/upper-bound helper; automated caps deliberately use the
/// conservative [`min_effective_retail_ask_cents`] because a cap above the
/// cheapest difficulty ask would re-open cross-difficulty arbitrage.
#[must_use]
pub fn max_effective_retail_ask_cents(world: &crate::world::World, sku: &str) -> Option<i64> {
    let meta = world.catalog.sku(sku)?;
    if !world.catalog.sku_meta_is_retail_sellable(meta) {
        return None;
    }
    let promo_discount_bps = world.vault_active_promo_discount_bps_at(sku, world.world_time_ms);
    max_effective_retail_ask_cents_with_meta(world, sku, meta, promo_discount_bps)
}

/// Viewer-independent Vault retail ask cap (cents) used by every automated
/// bid/valuation path, including Market desk quotes; see
/// [`min_effective_retail_ask_cents`].
#[must_use]
pub fn effective_retail_ask_cents(world: &crate::world::World, sku: &str) -> Option<i64> {
    min_effective_retail_ask_cents(world, sku)
}

/// Conservative automated retail ask cap from catalog metadata already in
/// hand and a caller-supplied active promo discount for `sku`.
#[must_use]
pub(crate) fn effective_retail_ask_cents_with_meta(
    world: &crate::world::World,
    sku: &str,
    meta: &crate::catalog_index::SkuMeta,
    promo_discount_bps: Option<u64>,
) -> Option<i64> {
    min_effective_retail_ask_cents_with_meta(world, sku, meta, promo_discount_bps)
}

/// Conservative automated cap from catalog metadata and active promo
/// discount.
#[must_use]
pub(crate) fn min_effective_retail_ask_cents_with_meta(
    world: &crate::world::World,
    sku: &str,
    meta: &crate::catalog_index::SkuMeta,
    promo_discount_bps: Option<u64>,
) -> Option<i64> {
    let (min_markup, _) = retail_markup_bounds_bps(world);
    effective_retail_ask_cents_with_meta_and_markup(
        world,
        sku,
        meta,
        promo_discount_bps,
        min_markup,
    )
}

/// Maximum-difficulty retail ask from catalog metadata and active promo
/// discount (diagnostic/test upper bound only).
#[must_use]
pub(crate) fn max_effective_retail_ask_cents_with_meta(
    world: &crate::world::World,
    sku: &str,
    meta: &crate::catalog_index::SkuMeta,
    promo_discount_bps: Option<u64>,
) -> Option<i64> {
    let (_, max_markup) = retail_markup_bounds_bps(world);
    effective_retail_ask_cents_with_meta_and_markup(
        world,
        sku,
        meta,
        promo_discount_bps,
        max_markup,
    )
}

fn effective_retail_ask_cents_with_meta_and_markup(
    world: &crate::world::World,
    sku: &str,
    meta: &crate::catalog_index::SkuMeta,
    promo_discount_bps: Option<u64>,
    markup_bps: i64,
) -> Option<i64> {
    if !world.catalog.sku_meta_is_retail_sellable(meta) {
        return None;
    }
    let reference = world.market_reference_price(sku).ok()?.max(1);
    let difficulty = VaultDifficulty {
        markup_bps: markup_bps.max(0),
        margin_bps: 0,
        intake_capacity_micro: 1_000_000,
        promo_stock_multiplier_micro: 1_000_000,
    };
    let (target_units_micro, demand_bps, buyback_pressure_bps) =
        world.vault_effective_sale_inputs(sku);
    let stock = world.vault_stock_units_for_meta(sku, meta);
    let (sale_bps, _pressure) = sku_sale_bps_values(
        world,
        target_units_micro,
        demand_bps,
        buyback_pressure_bps,
        stock,
        difficulty,
        promo_discount_bps,
    );
    let min_sale = world.rules.vault.pricing.min_sale_cents.max(1);
    let sale = round_bps(reference, sale_bps.max(1)).max(min_sale);
    Some(sale.max(world.container_sale_floor_cents(sku).unwrap_or(0)))
}

/// Computes the effective Vault retail ask cap and promo-aware buy cap for one
/// SKU at `now_ms`, sharing the active-promo lookup when `now_ms` matches the
/// stored world time (the common tick path).
#[must_use]
pub(crate) fn automated_buy_caps(
    world: &crate::world::World,
    sku: &str,
    now_ms: i64,
) -> (Option<i64>, crate::vault::promos::PromoBuyCap) {
    if now_ms == world.world_time_ms {
        let discount = world.vault_active_promo_discount_bps_at(sku, now_ms);
        automated_buy_caps_with_promo_discount(world, sku, now_ms, discount)
    } else {
        (
            min_effective_retail_ask_cents(world, sku),
            crate::vault::promos::PromoBuyCap::for_sku(world, sku, now_ms),
        )
    }
}

/// Same as [`automated_buy_caps`] with a caller-supplied active promo discount
/// valid for both the stored world time and `now_ms` (callers only use this
/// when the two timestamps are equal).
pub(crate) fn automated_buy_caps_with_promo_discount(
    world: &crate::world::World,
    sku: &str,
    now_ms: i64,
    discount: Option<u64>,
) -> (Option<i64>, crate::vault::promos::PromoBuyCap) {
    let meta = world.catalog.sku(sku);
    let retail_ask =
        meta.and_then(|meta| min_effective_retail_ask_cents_with_meta(world, sku, meta, discount));
    let promo_cap = if meta.is_some_and(|meta| world.catalog.sku_meta_is_tradable(meta)) {
        crate::vault::promos::PromoBuyCap::for_eligible_sku_with_active_discount(
            world, sku, now_ms, discount,
        )
    } else {
        crate::vault::promos::PromoBuyCap::for_sku_with_active_discount(
            world, sku, now_ms, discount,
        )
    };
    (retail_ask, promo_cap)
}

/// Stable source tag for the ledger-backed Vault house book (T35/T36).
pub const VAULT_HOUSE_BACKING_SOURCE: &str = "vault_house_book";

/// Vault house retail/buyback account backing summary for one SKU.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VaultHouseBacking {
    /// SKU id.
    pub sku: String,
    /// Concrete house account actor id owning retail stock/escrow.
    pub actor_id: String,
    /// Public display label.
    pub public_label: String,
    /// Stable source tag (`vault_house_book`).
    pub source: String,
    /// Whether the SKU is retail-sellable.
    pub retail_sellable: bool,
    /// Whether the house buyback currently accepts the SKU.
    pub buyback_accepting: bool,
    /// Whether retail offers are account-backed executable offers (T41b
    /// ledger/account check still applies; summary flag is coordination-only).
    pub executable: bool,
    /// Live ledger house units.
    pub house_units: u64,
    /// Live ledger total units.
    pub live_units: u64,
    /// Recorded lazy house baseline capacity plan units.
    pub lazy_baseline_units: u64,
}

/// Exposes the real house account/ledger backing for Vault retail and
/// buyback offers on `sku` (T35 backing interface for T36 API/UI selection).
///
/// # Errors
///
/// Returns [`WorldError::InvalidSku`] for unknown SKUs.
pub fn vault_house_backing(
    world: &crate::world::World,
    sku: &str,
) -> Result<VaultHouseBacking, WorldError> {
    let quote = sku_quote(world, sku, None)?;
    let supply = world.supply_ledger.sku_supply(sku);
    let live_units = supply.map_or(0, crate::inventory::SkuSupply::live_units);
    let house_units = supply.map_or(0, |supply| supply.house_units);
    let lazy_baseline_units = supply.map_or(0, |supply| supply.lazy_house_issued_units);
    let retail_sellable = world.is_sku_retail_sellable(sku);
    Ok(VaultHouseBacking {
        sku: sku.to_string(),
        actor_id: crate::vault::state::HOUSE_RETAIL_ACTOR.to_string(),
        public_label: crate::economy::public_actor_label(
            world,
            crate::vault::state::HOUSE_RETAIL_ACTOR,
        ),
        source: VAULT_HOUSE_BACKING_SOURCE.to_string(),
        retail_sellable,
        buyback_accepting: quote.buyback_cents.is_some(),
        executable: retail_sellable
            && (world.vault_virtual_stock_enabled() || house_units > 0 || lazy_baseline_units > 0),
        house_units,
        live_units,
        lazy_baseline_units,
    })
}
