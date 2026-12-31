use crate::valuation::mul_div_sat;
use crate::vault::state::IntakeState;

use super::core::{VaultDifficulty, difficulty_for, floor_bps, round_bps, sku_sale_bps_values};

/// Computes the hard guard cap `floor(sale × (1 − margin))`.
#[must_use]
pub fn buyback_guard_cap(sale_cents: i64, min_margin_bps: i64) -> i64 {
    let remaining = 10_000i64.saturating_sub(min_margin_bps.clamp(0, 9_999));
    floor_bps(sale_cents.max(0), remaining.max(0))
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
