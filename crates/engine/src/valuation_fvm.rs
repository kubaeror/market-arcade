//! Fair Value Mark (FVM) blending, quote clamping and bounded movement.

use domain::content::config::ValuationConfig;

use crate::error::WorldError;
use crate::market::order_state::OrderSide;
use crate::market::state::{MarketState, SkuMarketState};
use crate::valuation::{FvmTarget, mul_div_sat, scale_bps};

/// Clamps a quote price to the configured deviation band around `reference`.
fn clamp_quote(quote: i64, reference: i64, deviation_bps: i64) -> i64 {
    if quote <= 0 || reference <= 0 {
        return reference;
    }
    let low = scale_bps(reference, 10_000i64.saturating_sub(deviation_bps.max(0))).max(1);
    let high = scale_bps(reference, 10_000i64.saturating_add(deviation_bps.max(0))).max(low);
    quote.clamp(low, high)
}

/// Computes the blended FVM target and confidence from reference, robust
/// market top-of-book quotes and an optional Vault quote.
#[must_use]
pub fn fvm_target(
    reference_price_cents: i64,
    liquidity_tier: &str,
    best_bid: Option<(i64, u64)>,
    best_ask: Option<(i64, u64)>,
    vault_quote_cents: Option<i64>,
    config: &ValuationConfig,
) -> FvmTarget {
    let reference = reference_price_cents.max(config.fvm.min_cents.max(1));
    let deviation = config.fvm.max_quote_deviation_bps.max(0);
    let base_weight = config
        .fvm
        .liquidity_weights_bps
        .get(liquidity_tier)
        .copied()
        .unwrap_or(1_000)
        .clamp(0, 10_000);
    let quote = match (best_bid, best_ask) {
        (Some((bid, bid_qty)), Some((ask, ask_qty))) => {
            let bid = clamp_quote(bid, reference, deviation);
            let ask = clamp_quote(ask, reference, deviation);
            let mid = mul_div_sat(bid.saturating_add(ask), 1, 2);
            let total_qty = bid_qty.saturating_add(ask_qty);
            if total_qty > 0 && bid < ask {
                let weighted = mul_div_sat(
                    ask.saturating_mul(
                        i64::try_from(bid_qty.min(u64::MAX / 2)).unwrap_or(i64::MAX / 2),
                    )
                    .saturating_add(bid.saturating_mul(
                        i64::try_from(ask_qty.min(u64::MAX / 2)).unwrap_or(i64::MAX / 2),
                    )),
                    1,
                    i64::try_from(total_qty).unwrap_or(i64::MAX).max(1),
                );
                Some((mul_div_sat(mid.saturating_add(weighted), 1, 2), 10_000i64))
            } else {
                Some((mid, 10_000))
            }
        }
        (Some((bid, _)), None) => Some((
            clamp_quote(bid, reference, deviation),
            config.fvm.one_sided_quote_weight_bps.clamp(0, 10_000),
        )),
        (None, Some((ask, _))) => Some((
            clamp_quote(ask, reference, deviation),
            config.fvm.one_sided_quote_weight_bps.clamp(0, 10_000),
        )),
        (None, None) => None,
    };
    let (market_quote, side_factor) = match quote {
        Some((price, factor)) => (Some(price), factor),
        None => (None, 0),
    };
    let market_weight = mul_div_sat(base_weight, side_factor, 10_000).clamp(0, 10_000);
    let vault_weight = if vault_quote_cents.is_some() {
        config.fvm.vault_weight_bps.clamp(0, 10_000)
    } else {
        0
    };
    let combined = market_weight.saturating_add(vault_weight);
    let (market_weight, vault_weight) = if combined > 10_000 {
        let scaled_market = mul_div_sat(market_weight, 10_000, combined);
        (scaled_market, 10_000 - scaled_market)
    } else {
        (market_weight, vault_weight)
    };
    let reference_weight = 10_000i64
        .saturating_sub(market_weight.saturating_add(vault_weight))
        .max(0);
    let mut weighted_total = reference.saturating_mul(reference_weight);
    if let Some(quote) = market_quote {
        weighted_total = weighted_total.saturating_add(quote.saturating_mul(market_weight));
    }
    if let Some(vault_quote) = vault_quote_cents {
        let clamped = clamp_quote(vault_quote, reference, deviation);
        weighted_total = weighted_total.saturating_add(clamped.saturating_mul(vault_weight));
    }
    let target = mul_div_sat(weighted_total, 1, 10_000).max(config.fvm.min_cents.max(1));
    let confidence_base = config
        .fvm
        .liquidity_confidence_bps
        .get(liquidity_tier)
        .copied()
        .unwrap_or(3_000);
    let bonus = match (best_bid.is_some(), best_ask.is_some()) {
        (true, true) => 1_500,
        (true, false) | (false, true) => 500,
        (false, false) => 0,
    };
    let confidence = confidence_base.saturating_add(bonus).clamp(0, 10_000);
    FvmTarget {
        target_cents: target,
        confidence_bps: confidence,
        market_weight_bps: market_weight,
    }
}

/// Applies the attribute premium hook (clamped by `attribute_premium_cap_bps`).
#[must_use]
pub fn apply_attribute_premium(base_cents: i64, premium_bps: i64, config: &ValuationConfig) -> i64 {
    let cap = config.fvm.attribute_premium_cap_bps.max(0);
    let clamped = premium_bps.clamp(-cap, cap);
    base_cents
        .saturating_add(scale_bps(base_cents, clamped))
        .max(config.fvm.min_cents.max(1))
}

/// Moves FVM from `current` toward `target`, bounded within
/// `start ± max_tick_move_bps`.
#[must_use]
pub fn bounded_fvm_move(
    _current_cents: i64,
    target_cents: i64,
    tick_start_cents: i64,
    config: &ValuationConfig,
) -> i64 {
    let min_price = config.fvm.min_cents.max(1);
    let start = tick_start_cents.max(min_price);
    let allowed = scale_bps(start, config.fvm.max_tick_move_bps).max(1);
    let low = start.saturating_sub(allowed).max(min_price);
    let high = start.saturating_add(allowed);
    target_cents.max(min_price).clamp(low, high).max(min_price)
}

/// Rounds a target FVM for a SKU state: applies the stored attribute premium
/// hook and the per-tick bound.
#[must_use]
pub fn update_fvm_target(
    state: &mut SkuMarketState,
    target_cents: i64,
    config: &ValuationConfig,
) -> i64 {
    let premium = apply_attribute_premium(target_cents, state.attribute_premium_bps, config);
    let bounded = bounded_fvm_move(state.fvm_cents, premium, state.fvm_tick_start_cents, config);
    state.fvm_cents = bounded.max(config.fvm.min_cents.max(1));
    state.fvm_cents
}

/// Best price and aggregate quantity on one book side.
pub type BookSide = Option<(i64, u64)>;

/// Returns top-of-book best bid `(price, qty)` and best ask `(price, qty)`
/// from resting orders, optionally excluding one owner's quotes.
#[must_use]
pub fn top_of_book(
    market: &MarketState,
    sku: &str,
    exclude_owner: Option<&str>,
) -> (BookSide, BookSide) {
    let mut best_bid: Option<(i64, u64)> = None;
    let mut best_ask: Option<(i64, u64)> = None;
    for order in market.orders.values() {
        if order.sku != sku
            || !order.status.is_open()
            || order.remaining_qty == 0
            || order.kind != crate::market::state::OrderKind::Limit
        {
            continue;
        }
        if exclude_owner.is_some_and(|owner| order.owner_id == owner) {
            continue;
        }
        let Some(price) = order.price_cents else {
            continue;
        };
        match order.side {
            OrderSide::Buy => match &mut best_bid {
                Some((best_price, best_qty)) => {
                    if price > *best_price {
                        *best_price = price;
                        *best_qty = order.remaining_qty;
                    } else if price == *best_price {
                        *best_qty = best_qty.saturating_add(order.remaining_qty);
                    }
                }
                None => best_bid = Some((price, order.remaining_qty)),
            },
            OrderSide::Sell => match &mut best_ask {
                Some((best_price, best_qty)) => {
                    if price < *best_price {
                        *best_price = price;
                        *best_qty = order.remaining_qty;
                    } else if price == *best_price {
                        *best_qty = best_qty.saturating_add(order.remaining_qty);
                    }
                }
                None => best_ask = Some((price, order.remaining_qty)),
            },
        }
    }
    (best_bid, best_ask)
}

/// Public viewer-independent FVM query: recomputes the target excluding
/// `exclude_owner`'s quotes and bounds movement relative to stored FVM.
///
/// # Errors
///
/// Returns [`WorldError::InvalidSku`] for unknown SKUs.
pub fn fvm_for_viewer(
    market: &MarketState,
    sku: &str,
    exclude_owner: Option<&str>,
    config: &ValuationConfig,
) -> Result<i64, WorldError> {
    let seed = market.require_seed(sku)?;
    let state = market
        .skus
        .get(sku)
        .cloned()
        .unwrap_or_else(|| SkuMarketState::seeded(seed.seed_price_cents));
    let (best_bid, best_ask) = top_of_book(market, sku, exclude_owner);
    let target = fvm_target(
        state.reference_price_cents,
        &seed.liquidity_tier,
        best_bid,
        best_ask,
        state.vault_quote_cents,
        config,
    );
    let premium = apply_attribute_premium(target.target_cents, state.attribute_premium_bps, config);
    let current = state.fvm_cents.max(config.fvm.min_cents.max(1));
    let start = if state.fvm_tick_start_cents > 0 {
        state.fvm_tick_start_cents
    } else {
        current
    };
    Ok(bounded_fvm_move(current, premium, start, config).max(config.fvm.min_cents.max(1)))
}
