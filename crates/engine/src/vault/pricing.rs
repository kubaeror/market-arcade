//! VAULT730 integer pricing: retail markup, demand/stock pressure, buyback
//! margin with step-downs, hard `buyback ≤ sale × (1 − min_margin)` guard,
//! promo pricing and unique instance attribute premiums.

use serde::{Deserialize, Serialize};

use domain::content::config::VaultConfig;
use domain::money::mul_div_half_up;

use crate::error::WorldError;
use crate::inventory::ItemInstance;
use crate::items::provenance::InstanceProvenance;
use crate::market::state::SkuMarketState;
use crate::valuation::mul_div_sat;
use crate::vault::promos::PromoView;
use crate::vault::state::{IntakeState, Promo};

/// Rounded bps scaling (`value × bps / 10 000`, half-up).
#[must_use]
pub fn round_bps(value: i64, bps: i64) -> i64 {
    mul_div_sat(value, bps, 10_000)
}

/// Floor bps scaling (`floor(value × bps / 10 000)` for non-negative inputs).
#[must_use]
pub fn floor_bps(value: i64, bps: i64) -> i64 {
    if value <= 0 || bps <= 0 {
        return 0;
    }
    let product = i128::from(value) * i128::from(bps);
    i64::try_from(product / 10_000).unwrap_or(i64::MAX)
}

pub use crate::vault::unique::*;

/// Full stock quote for one SKU under a viewer difficulty.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VaultSkuQuote {
    /// SKU id.
    pub sku: String,
    /// Whether the SKU is stackable.
    pub stackable: bool,
    /// Current retail stock units.
    pub stock_units: u64,
    /// Smoothed target stock in micro-units.
    pub target_units_micro: i64,
    /// Soft intake cap in units.
    pub soft_cap_units: u64,
    /// Hard intake cap in units.
    pub hard_cap_units: u64,
    /// Stock health in bps (`stock / target`).
    pub stock_health_bps: i64,
    /// Estimated days of supply.
    pub days_of_supply: u64,
    /// Deterministic demand score in bps.
    pub demand_score_bps: i64,
    /// SKU intake state.
    pub intake_state: IntakeState,
    /// Category id.
    pub category: String,
    /// Aggregated category intake state.
    pub category_state: IntakeState,
    /// Active promo view when applicable.
    pub promo: Option<PromoView>,
    /// Effective units purchasable at the active promo price
    /// (`min(purchasable retail stock, remaining_qty)`). `None` when no active
    /// eligible promo applies; `Some(0)` means sold out at the promo price.
    pub promo_available_units: Option<u64>,
    /// Effective retail sale price in cents (promo included).
    pub sale_cents: i64,
    /// Buyback quote in cents (`None` when FULL/suspended).
    pub buyback_cents: Option<i64>,
    /// Normal buyback quote before state/reserve multipliers.
    pub normal_buyback_cents: Option<i64>,
    /// True when buyback is suspended by rounding guard.
    pub buyback_suspended: bool,
    /// Limited-state tier multiplier in bps.
    pub tier_multiplier_bps: i64,
    /// Reserve step-down multiplier in bps.
    pub reserve_multiplier_bps: i64,
    /// Base margin used for the buyback.
    pub buyback_margin_bps: i64,
    /// Hard guard ratio in bps.
    pub min_buyback_margin_bps: i64,
}

/// Price quote for one unique instance.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VaultInstanceQuote {
    /// Instance id.
    pub instance_id: String,
    /// SKU id.
    pub sku: String,
    /// Effective retail sale price in cents.
    pub sale_cents: i64,
    /// Buyback quote in cents (`None` when unavailable).
    pub buyback_cents: Option<i64>,
    /// Attribute premium breakdown included in both prices.
    pub premiums: UniquePremiums,
    /// Active promo id, if any.
    pub promo_id: Option<String>,
}

/// Difficulty anchors resolved for a viewer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VaultDifficulty {
    /// Listing markup in bps.
    pub markup_bps: i64,
    /// Buyback margin in bps.
    pub margin_bps: i64,
    /// Intake capacity multiplier in micro-units.
    pub intake_capacity_micro: i64,
    /// Promo stock multiplier in micro-units.
    pub promo_stock_multiplier_micro: i64,
}

/// Resolves the difficulty anchors used for a viewer (Standard when anonymous
/// or when the profile is unknown).
#[must_use]
pub fn difficulty_for(world: &crate::world::World, owner_id: Option<&str>) -> VaultDifficulty {
    let key = owner_id
        .and_then(|id| world.profile(id))
        .map_or("standard", |profile| profile.difficulty.as_str());
    let anchors = world
        .rules
        .difficulties
        .get(key)
        .or_else(|| world.rules.difficulties.get("standard"));
    match anchors {
        Some(anchors) => VaultDifficulty {
            markup_bps: anchors.vault_base_markup_bps.max(0),
            margin_bps: anchors.vault_base_buyback_margin_bps.max(0),
            intake_capacity_micro: anchors.intake_capacity_multiplier_micro.max(1),
            promo_stock_multiplier_micro: anchors.promo_stock_multiplier_micro.max(1),
        },
        None => VaultDifficulty {
            markup_bps: 1_600,
            margin_bps: 1_800,
            intake_capacity_micro: 1_000_000,
            promo_stock_multiplier_micro: 1_000_000,
        },
    }
}

/// Computes the hard guard cap `floor(sale × (1 − margin))`.
#[must_use]
pub fn buyback_guard_cap(sale_cents: i64, min_margin_bps: i64) -> i64 {
    let remaining = 10_000i64.saturating_sub(min_margin_bps.clamp(0, 9_999));
    floor_bps(sale_cents.max(0), remaining.max(0))
}

/// Effective sale bps for a SKU before attribute premiums.
fn sku_sale_bps_values(
    world: &crate::world::World,
    target_units_micro: i64,
    demand_bps: i64,
    buyback_pressure_bps: i64,
    stock: u64,
    difficulty: VaultDifficulty,
    promo_discount_bps: Option<u64>,
) -> (i64, i64) {
    let vault: &VaultConfig = &world.rules.vault;
    if let Some(discount_bps) = promo_discount_bps {
        let discount = i64::try_from(discount_bps).unwrap_or(0).min(9_000);
        return (10_000 - discount, 0);
    }
    let target = (target_units_micro.max(1_000_000) / 1_000_000).max(1);
    let stock_i = i64::try_from(stock).unwrap_or(i64::MAX);
    let supply_max = i64::try_from(vault.pricing.supply_pressure_max_bps).unwrap_or(3_000);
    // Positive when stock is below target (scarcity raises the price), negative
    // when overstocked.
    let shortage_ratio = (target.saturating_sub(stock_i)).clamp(-target, target);
    let supply_term = mul_div_sat(supply_max, shortage_ratio, target.max(1));
    let demand_max = i64::try_from(vault.pricing.demand_pressure_max_bps).unwrap_or(4_000);
    let demand_delta = demand_bps.saturating_sub(10_000).clamp(-10_000, 10_000);
    let demand_term = mul_div_sat(demand_max, demand_delta, 10_000);
    let vol_max = i64::try_from(vault.pricing.volatility_premium_max_bps).unwrap_or(2_500);
    let volatility = mul_div_sat(vol_max, demand_bps.saturating_sub(10_000).abs(), 10_000);
    let bps = 10_000i64
        .saturating_add(difficulty.markup_bps)
        .saturating_add(supply_term)
        .saturating_add(demand_term)
        .saturating_add(volatility)
        .saturating_sub(buyback_pressure_bps.max(0));
    (bps.max(500), supply_term.saturating_add(demand_term))
}

/// Computes the normal (non-promo) retail sale price in cents for `sku` from
/// an already-fetched reference price (avoids duplicate `world.quote` calls
/// in bulk read paths).
///
/// # Errors
///
/// Returns [`WorldError::InvalidSku`] for unknown SKUs.
pub fn sku_normal_sale_from_reference(
    world: &crate::world::World,
    sku: &str,
    owner_id: Option<&str>,
    reference_cents: i64,
) -> Result<i64, WorldError> {
    let _meta = world
        .catalog
        .sku(sku)
        .ok_or_else(|| WorldError::InvalidSku(sku.to_string()))?;
    let difficulty = difficulty_for(world, owner_id);
    let (target_units_micro, demand_bps, buyback_pressure_bps) =
        world.vault_effective_sale_inputs(sku);
    let stock = world.vault_stock_units(sku);
    let (sale_bps, _pressure) = sku_sale_bps_values(
        world,
        target_units_micro,
        demand_bps,
        buyback_pressure_bps,
        stock,
        difficulty,
        None,
    );
    let min_sale = world.rules.vault.pricing.min_sale_cents.max(1);
    let sale = round_bps(reference_cents.max(1), sale_bps.max(1)).max(min_sale);
    Ok(sale.max(world.container_sale_floor_cents(sku).unwrap_or(0)))
}

/// Computes the normal (non-promo) retail sale price in cents for `sku`.
///
/// # Errors
///
/// Returns [`WorldError::InvalidSku`] for unknown SKUs.
pub fn sku_normal_sale_cents(
    world: &crate::world::World,
    sku: &str,
    owner_id: Option<&str>,
) -> Result<i64, WorldError> {
    let reference = world.market_reference_price(sku)?;
    sku_normal_sale_from_reference(world, sku, owner_id, reference)
}

/// Compact VAULT730 list/filter key for one SKU under a viewer difficulty.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VaultListKey {
    /// Reference price used for list discounts (at least 1 cent).
    pub reference_price_cents: i64,
    /// Effective retail sale price in cents.
    pub sale_cents: i64,
    /// Buyback quote in cents (`None` when unavailable).
    pub buyback_cents: Option<i64>,
    /// Retail stock units.
    pub stock_units: u64,
    /// Deterministic demand score in bps.
    pub demand_score_bps: i64,
    /// Whether an active promo applies to the SKU.
    pub has_promo: bool,
}

struct SkuQuoteCore {
    category: String,
    stackable: bool,
    reference_price_cents: i64,
    stock_units: u64,
    target_units_micro: i64,
    soft_cap_units: u64,
    hard_cap_units: u64,
    stock_health_bps: i64,
    days_of_supply: u64,
    demand_score_bps: i64,
    intake_state: IntakeState,
    category_state: IntakeState,
    promo: Option<Promo>,
    promo_available_units: Option<u64>,
    sale_cents: i64,
    buyback_cents: Option<i64>,
    normal_buyback_cents: Option<i64>,
    buyback_suspended: bool,
    tier_multiplier_bps: i64,
    reserve_multiplier_bps: i64,
    buyback_margin_bps: i64,
    min_buyback_margin_bps: i64,
}

#[allow(clippy::too_many_lines)]
fn quote_sku_core(
    world: &crate::world::World,
    sku: &str,
    owner_id: Option<&str>,
) -> Result<SkuQuoteCore, WorldError> {
    let meta = world
        .catalog
        .sku(sku)
        .ok_or_else(|| WorldError::InvalidSku(sku.to_string()))?;
    let reference = world.market_reference_price(sku)?.max(1);
    let difficulty = difficulty_for(world, owner_id);
    let (target_units_micro, demand_score_bps, buyback_pressure_bps) =
        world.vault_effective_sale_inputs(sku);
    let target_micro_for_caps = target_units_micro.max(1_000_000);
    let k_soft = i64::try_from(world.rules.vault.intake.k_soft_bps).unwrap_or(13_000);
    let k_hard = i64::try_from(world.rules.vault.intake.k_hard_bps).unwrap_or(20_000);
    let soft_scaled = mul_div_sat(target_micro_for_caps, k_soft, 10_000);
    let hard_scaled = mul_div_sat(target_micro_for_caps, k_hard, 10_000);
    let soft_cap = u64::try_from((soft_scaled / 1_000_000).max(1)).unwrap_or(1);
    let hard_cap = u64::try_from((hard_scaled / 1_000_000).max(1)).unwrap_or(1);
    let category_state = world
        .vault
        .category_states
        .get(&meta.category)
        .copied()
        .unwrap_or_else(|| world.vault_category_state(&meta.category));
    let reserve_multiplier = world.vault_reserve_multiplier_bps();
    let stock = world.vault_stock_units(sku);
    let promo = world.vault_active_promo(sku);
    let promo_available_units = promo.as_ref().map(|promo| {
        world
            .vault_purchasable_stock_units(sku)
            .min(promo.remaining())
    });
    let (sale_bps, _pressure) = sku_sale_bps_values(
        world,
        target_units_micro,
        demand_score_bps,
        buyback_pressure_bps,
        stock,
        difficulty,
        promo.as_ref().map(|promo| promo.discount_bps),
    );
    let min_sale = world.rules.vault.pricing.min_sale_cents.max(1);
    let sale_cents = round_bps(reference, sale_bps.max(1))
        .max(min_sale)
        .max(world.container_sale_floor_cents(sku).unwrap_or(0));
    let intake_state = if let Some(state) = world.vault.skus.get(sku) {
        state.intake_state
    } else if world.vault_virtual_stock_enabled() {
        crate::vault::virtual_stock::intake_state_for_target(
            &world.rules.vault,
            target_micro_for_caps,
            stock,
        )
    } else {
        IntakeState::Open
    };
    let tier_multiplier_bps = world.vault_limited_tier_multiplier_bps(sku);
    let margin_bps = difficulty.margin_bps;
    let vault = &world.rules.vault;
    let target = (target_units_micro.max(1_000_000) / 1_000_000).max(1);
    let stock_i = i64::try_from(stock).unwrap_or(i64::MAX);
    let overstock = (stock_i.saturating_sub(target)).max(0);
    let overstock_adjustment = mul_div_sat(margin_bps, overstock, target.saturating_mul(2));
    let buyback_pressure = buyback_pressure_bps.max(0);
    let raw_ratio = 10_000i64
        .saturating_sub(margin_bps)
        .saturating_sub(overstock_adjustment)
        .saturating_sub(buyback_pressure)
        .clamp(0, 10_000);
    let normal_raw = round_bps(reference, raw_ratio).max(vault.pricing.min_buyback_cents.max(1));
    let raw_buyback = round_bps(normal_raw, tier_multiplier_bps);
    let stepped = round_bps(raw_buyback, reserve_multiplier);
    let min_buyback = vault.pricing.min_buyback_cents.max(1);
    let guard_cap = buyback_guard_cap(
        sale_cents,
        i64::try_from(vault.min_buyback_margin_bps).unwrap_or(300),
    );
    let mut buyback = Some(stepped.min(guard_cap).max(min_buyback));
    let mut suspended = false;
    if guard_cap < min_buyback {
        buyback = None;
        suspended = true;
    }
    // Mina's Buyback Boost perk (content-driven, capped by the hard guard).
    if let (Some(current), Some(owner)) = (buyback, owner_id) {
        let boost_bps = crate::progression::perks::buyback_boost_bps(world, owner);
        if boost_bps > 0 {
            let boosted =
                current.saturating_add(crate::valuation::mul_div_sat(current, boost_bps, 10_000));
            buyback = Some(boosted.min(guard_cap).max(min_buyback));
        }
    }
    if !intake_state.accepts_buyback() || !category_state.accepts_buyback() {
        buyback = None;
    }
    if !world.is_sku_tradable(sku) {
        buyback = None;
    }
    if world.vault_reserve_cents() < world.rules.vault.house.reserve_min_operating_cents.max(0) {
        buyback = None;
    }
    let stock_health_bps = mul_div_sat(i64::try_from(stock).unwrap_or(i64::MAX), 10_000, target);
    let days_of_supply = world.vault_days_of_supply_for_sku(sku);
    Ok(SkuQuoteCore {
        category: meta.category.clone(),
        stackable: meta.stackable,
        reference_price_cents: reference,
        stock_units: stock,
        target_units_micro,
        soft_cap_units: soft_cap,
        hard_cap_units: hard_cap,
        stock_health_bps,
        days_of_supply,
        demand_score_bps,
        intake_state,
        category_state,
        promo,
        promo_available_units,
        sale_cents,
        buyback_cents: buyback,
        normal_buyback_cents: Some(normal_raw),
        buyback_suspended: suspended,
        tier_multiplier_bps,
        reserve_multiplier_bps: reserve_multiplier,
        buyback_margin_bps: margin_bps,
        min_buyback_margin_bps: i64::try_from(vault.min_buyback_margin_bps).unwrap_or(300),
    })
}

/// Computes the full SKU quote for `owner_id` (viewer difficulty).
///
/// # Errors
///
/// Returns [`WorldError::InvalidSku`] for unknown SKUs.
pub fn sku_quote(
    world: &crate::world::World,
    sku: &str,
    owner_id: Option<&str>,
) -> Result<VaultSkuQuote, WorldError> {
    let core = quote_sku_core(world, sku, owner_id)?;
    Ok(VaultSkuQuote {
        sku: sku.to_string(),
        stackable: core.stackable,
        stock_units: core.stock_units,
        target_units_micro: core.target_units_micro,
        soft_cap_units: core.soft_cap_units,
        hard_cap_units: core.hard_cap_units,
        stock_health_bps: core.stock_health_bps,
        days_of_supply: core.days_of_supply,
        demand_score_bps: core.demand_score_bps,
        intake_state: core.intake_state,
        category: core.category,
        category_state: core.category_state,
        promo: core.promo.as_ref().map(|promo| {
            PromoView::from_promo_effective(promo, world.world_time_ms, core.promo_available_units)
        }),
        promo_available_units: core.promo_available_units,
        sale_cents: core.sale_cents,
        buyback_cents: core.buyback_cents,
        normal_buyback_cents: core.normal_buyback_cents,
        buyback_suspended: core.buyback_suspended,
        tier_multiplier_bps: core.tier_multiplier_bps,
        reserve_multiplier_bps: core.reserve_multiplier_bps,
        buyback_margin_bps: core.buyback_margin_bps,
        min_buyback_margin_bps: core.min_buyback_margin_bps,
    })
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

/// Computes a compact list/filter key for `sku` with the same pricing rules
/// as [`sku_quote`], without building summary/string allocations.
///
/// # Errors
///
/// Returns [`WorldError::InvalidSku`] for unknown SKUs.
pub fn vault_list_key(
    world: &crate::world::World,
    sku: &str,
    owner_id: Option<&str>,
) -> Result<VaultListKey, WorldError> {
    let core = quote_sku_core(world, sku, owner_id)?;
    Ok(VaultListKey {
        reference_price_cents: core.reference_price_cents,
        sale_cents: core.sale_cents,
        buyback_cents: core.buyback_cents,
        stock_units: core.stock_units,
        demand_score_bps: core.demand_score_bps,
        has_promo: core.promo.is_some(),
    })
}

/// Computes an instance sale/buyback quote under viewer difficulty.
///
/// # Errors
///
/// Returns [`WorldError::InvalidSku`] for unknown SKUs.
pub fn instance_quote(
    world: &crate::world::World,
    instance: &ItemInstance,
    owner_id: Option<&str>,
) -> Result<VaultInstanceQuote, WorldError> {
    let base = sku_quote(world, &instance.sku, owner_id)?;
    let meta = world.catalog.sku(&instance.sku);
    let reference = world.market_reference_price(&instance.sku)?.max(1);
    let promo = world.vault_active_promo(&instance.sku);
    let difficulty = difficulty_for(world, owner_id);
    let (target_units_micro, demand_bps, buyback_pressure_bps) =
        world.vault_effective_sale_inputs(&instance.sku);
    let stock = world.vault_stock_units(&instance.sku);
    let (sale_bps, _) = sku_sale_bps_values(
        world,
        target_units_micro,
        demand_bps,
        buyback_pressure_bps,
        stock,
        difficulty,
        promo.as_ref().map(|promo| promo.discount_bps),
    );
    let min_sale = world.rules.vault.pricing.min_sale_cents.max(1);
    let base_sale = round_bps(reference, sale_bps.max(1))
        .max(min_sale)
        .max(world.container_sale_floor_cents(&instance.sku).unwrap_or(0));
    let premiums = unique_premiums(world, instance, base_sale);
    let cashout_premiums = unique_premiums_cashout(world, instance, base_sale);
    let sale_cents = apply_premium(base_sale, premiums.total_bps);
    let guard_cap = buyback_guard_cap(
        sale_cents,
        i64::try_from(world.rules.vault.min_buyback_margin_bps).unwrap_or(300),
    );
    let min_buyback = world.rules.vault.pricing.min_buyback_cents.max(1);
    let meta_stackable = meta.is_some_and(|m| m.stackable);
    let mut buyback_cents = None;
    if !meta_stackable && base.buyback_cents.is_some() && guard_cap >= min_buyback {
        // Base buyback already includes state/reserve multipliers; scale by the
        // unique attribute premium, then enforce the hard guard.
        let attr_only = cashout_premiums.total_bps;
        let premium_base = apply_premium(base.normal_buyback_cents.unwrap_or(1).max(1), attr_only);
        let tier = base.tier_multiplier_bps;
        let reserve = base.reserve_multiplier_bps;
        let adjusted = round_bps(round_bps(premium_base, tier), reserve);
        if base.buyback_cents.is_some() {
            let mut value = adjusted.min(guard_cap).max(min_buyback);
            if let Some(owner) = owner_id {
                let boost_bps = crate::progression::perks::buyback_boost_bps(world, owner);
                if boost_bps > 0 {
                    value = value
                        .saturating_add(crate::valuation::mul_div_sat(value, boost_bps, 10_000))
                        .min(guard_cap)
                        .max(min_buyback);
                }
            }
            buyback_cents = Some(value);
        }
    }
    Ok(VaultInstanceQuote {
        instance_id: instance.id.clone(),
        sku: instance.sku.clone(),
        sale_cents,
        buyback_cents,
        premiums,
        promo_id: promo.map(|promo| promo.id),
    })
}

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

/// Standard/anonymous Vault retail ask (cents) for `sku` (existing market
/// desk/quote path); cross-venue automated bid caps use the conservative
/// [`min_effective_retail_ask_cents`] helper.
#[must_use]
pub fn effective_retail_ask_cents(world: &crate::world::World, sku: &str) -> Option<i64> {
    let meta = world.catalog.sku(sku)?;
    if !world.catalog.sku_meta_is_retail_sellable(meta) {
        return None;
    }
    let promo_discount_bps = world.vault_active_promo_discount_bps_at(sku, world.world_time_ms);
    effective_retail_ask_cents_with_meta(world, sku, meta, promo_discount_bps)
}

/// Standard-difficulty retail ask from catalog metadata already in hand and a
/// caller-supplied active promo discount for `sku`.
#[must_use]
pub(crate) fn effective_retail_ask_cents_with_meta(
    world: &crate::world::World,
    sku: &str,
    meta: &crate::catalog_index::SkuMeta,
    promo_discount_bps: Option<u64>,
) -> Option<i64> {
    let standard_markup = difficulty_for(world, None).markup_bps;
    effective_retail_ask_cents_with_meta_and_markup(
        world,
        sku,
        meta,
        promo_discount_bps,
        standard_markup,
    )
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

/// Standard-difficulty pricing values constant across all SKUs within one
/// buyback sweep.
pub(crate) struct BuybackPricingContext {
    difficulty: VaultDifficulty,
}

impl BuybackPricingContext {
    pub(crate) fn new(world: &crate::world::World) -> Self {
        Self {
            difficulty: difficulty_for(world, None),
        }
    }
}

/// Effective Vault buyback quote (cents) for Standard/anonymous viewer,
/// matching `sku_quote(world, sku, None)?.buyback_cents` without building the
/// full quote view, promo availability or supply-history payload.
pub(crate) fn effective_buyback_cents(world: &crate::world::World, sku: &str) -> Option<i64> {
    let promo_discount = world.vault_active_promo_discount_bps_at(sku, world.world_time_ms);
    effective_buyback_cents_with_promo_discount(world, sku, promo_discount)
}

/// Same as [`effective_buyback_cents`] with a caller-supplied active promo
/// discount for `sku` at the stored world time.
pub(crate) fn effective_buyback_cents_with_promo_discount(
    world: &crate::world::World,
    sku: &str,
    promo_discount: Option<u64>,
) -> Option<i64> {
    let context = BuybackPricingContext::new(world);
    effective_buyback_cents_with_context(world, sku, promo_discount, &context)
}

/// Same as [`effective_buyback_cents_with_promo_discount`] with per-sweep
/// context shared by all SKUs.
#[allow(clippy::too_many_lines)]
pub(crate) fn effective_buyback_cents_with_context(
    world: &crate::world::World,
    sku: &str,
    promo_discount: Option<u64>,
    context: &BuybackPricingContext,
) -> Option<i64> {
    let meta = world.catalog.sku(sku)?;
    if !world.catalog.sku_meta_is_tradable(meta) {
        return None;
    }
    if world.vault_reserve_cents() < world.rules.vault.house.reserve_min_operating_cents.max(0) {
        return None;
    }
    let reference = world.market_reference_price(sku).ok()?.max(1);
    let difficulty = context.difficulty;
    let vault_state = world.vault.skus.get(sku);
    let (target_units_micro, demand_bps, buyback_pressure_bps) = match vault_state {
        Some(state) => (
            state.target_units_micro,
            state.demand_bps,
            state.buyback_pressure_bps,
        ),
        None => world.vault_effective_sale_inputs(sku),
    };
    let target_micro_for_caps = target_units_micro.max(1_000_000);
    let stock = world.vault_stock_units_for_meta(sku, meta);
    let intake_state = if let Some(state) = vault_state {
        state.intake_state
    } else if world.vault_virtual_stock_enabled() {
        crate::vault::virtual_stock::intake_state_for_target(
            &world.rules.vault,
            target_micro_for_caps,
            stock,
        )
    } else {
        IntakeState::Open
    };
    if !intake_state.accepts_buyback() {
        return None;
    }
    let category_state = world
        .vault
        .category_states
        .get(&meta.category)
        .copied()
        .unwrap_or_else(|| world.vault_category_state(&meta.category));
    if !category_state.accepts_buyback() {
        return None;
    }
    let (sale_bps, _pressure) = sku_sale_bps_values(
        world,
        target_units_micro,
        demand_bps,
        buyback_pressure_bps,
        stock,
        difficulty,
        promo_discount,
    );
    let min_sale = world.rules.vault.pricing.min_sale_cents.max(1);
    let sale_cents = round_bps(reference, sale_bps.max(1))
        .max(min_sale)
        .max(world.container_sale_floor_cents(sku).unwrap_or(0));
    let tier_multiplier_bps = if intake_state == IntakeState::Limited {
        let tiers = &world.rules.vault.intake.states.limited_tier_multipliers_bps;
        if tiers.is_empty() {
            10_000
        } else {
            let k_soft = i64::try_from(world.rules.vault.intake.k_soft_bps).unwrap_or(13_000);
            let k_hard = i64::try_from(world.rules.vault.intake.k_hard_bps).unwrap_or(20_000);
            let soft = u64::try_from(
                (mul_div_sat(target_micro_for_caps, k_soft, 10_000) / 1_000_000).max(1),
            )
            .unwrap_or(1);
            let hard = u64::try_from(
                (mul_div_sat(target_micro_for_caps, k_hard, 10_000) / 1_000_000).max(1),
            )
            .unwrap_or(1)
            .max(soft.saturating_add(1));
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
    } else {
        10_000
    };
    let margin_bps = difficulty.margin_bps;
    let vault = &world.rules.vault;
    let target = (target_micro_for_caps / 1_000_000).max(1);
    let stock_i = i64::try_from(stock).unwrap_or(i64::MAX);
    let overstock = (stock_i.saturating_sub(target)).max(0);
    let overstock_adjustment = mul_div_sat(margin_bps, overstock, target.saturating_mul(2));
    let buyback_pressure = buyback_pressure_bps.max(0);
    let raw_ratio = 10_000i64
        .saturating_sub(margin_bps)
        .saturating_sub(overstock_adjustment)
        .saturating_sub(buyback_pressure)
        .clamp(0, 10_000);
    let normal_raw = round_bps(reference, raw_ratio).max(vault.pricing.min_buyback_cents.max(1));
    let raw_buyback = round_bps(normal_raw, tier_multiplier_bps);
    let stepped = round_bps(raw_buyback, world.vault_reserve_multiplier_bps());
    let min_buyback = vault.pricing.min_buyback_cents.max(1);
    let guard_cap = buyback_guard_cap(
        sale_cents,
        i64::try_from(vault.min_buyback_margin_bps).unwrap_or(300),
    );
    if guard_cap < min_buyback {
        return None;
    }
    Some(stepped.min(guard_cap).max(min_buyback))
}

/// Computes the normal (non-promo) retail sale price in cents for one unique
/// instance under viewer difficulty, including its attribute premiums.
///
/// # Errors
///
/// Returns [`WorldError::InvalidSku`] for unknown SKUs.
pub fn instance_normal_sale_cents(
    world: &crate::world::World,
    instance: &ItemInstance,
    owner_id: Option<&str>,
) -> Result<i64, WorldError> {
    let sku = &instance.sku;
    if world.catalog.sku(sku).is_none() {
        return Err(WorldError::InvalidSku(sku.clone()));
    }
    let reference = world.market_reference_price(sku)?.max(1);
    let difficulty = difficulty_for(world, owner_id);
    let (target_units_micro, demand_bps, buyback_pressure_bps) =
        world.vault_effective_sale_inputs(sku);
    let stock = world.vault_stock_units(sku);
    let (sale_bps, _) = sku_sale_bps_values(
        world,
        target_units_micro,
        demand_bps,
        buyback_pressure_bps,
        stock,
        difficulty,
        None,
    );
    let min_sale = world.rules.vault.pricing.min_sale_cents.max(1);
    let base_sale = round_bps(reference, sale_bps.max(1)).max(min_sale);
    let premiums = unique_premiums(world, instance, base_sale);
    Ok(apply_premium(base_sale, premiums.total_bps))
}

/// Minimal base-value helper used in tests and notifications.
#[must_use]
pub fn instance_source_tier_label(provenance: &InstanceProvenance) -> &'static str {
    match &provenance.certificate {
        Some(cert) => cert.tier.label(),
        None => "Uncertified",
    }
}

/// Returns a market state snapshot when present (used by tests).
#[must_use]
pub fn market_state_opt<'a>(
    world: &'a crate::world::World,
    sku: &str,
) -> Option<&'a SkuMarketState> {
    world.market.skus.get(sku)
}

/// Convenience checked division helper for tests (half-up).
#[must_use]
pub fn pct_half_up(value: i64, bps: i64) -> i64 {
    mul_div_half_up(value, bps, 10_000).unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::initialize_new_world;

    #[test]
    fn effective_buyback_matches_sku_quote_for_anonymous_viewer() {
        let (catalog, content) = crate::test_support::load_curated_catalog_and_content();
        let now_ms = 1_700_006_400_000;
        let world =
            initialize_new_world(&catalog, &content, &content.config, 730, now_ms).expect("world");
        let skus: Vec<String> = world.catalog.skus.keys().cloned().collect();
        assert!(!skus.is_empty());
        let pricing_ctx = BuybackPricingContext::new(&world);
        for sku in skus {
            let quote = sku_quote(&world, &sku, None).expect("quote");
            assert_eq!(
                effective_buyback_cents(&world, &sku),
                quote.buyback_cents,
                "lightweight buyback mismatch for {sku}"
            );
            let discount = world.vault_active_promo_discount_bps_at(&sku, world.world_time_ms);
            assert_eq!(
                effective_buyback_cents_with_context(&world, &sku, discount, &pricing_ctx),
                quote.buyback_cents,
                "context buyback mismatch for {sku}"
            );
        }
    }
}
