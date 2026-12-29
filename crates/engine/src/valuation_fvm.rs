//! Fair Value Mark (FVM) blending, quote clamping and bounded movement.

use domain::content::config::ValuationConfig;

use crate::error::WorldError;
use crate::market::order_state::OrderSide;
use crate::market::state::{MarketState, SkuMarketState};
use crate::valuation::{DerivedMarketState, FvmTarget, mul_div_sat, scale_bps};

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

/// Returns public best bid/ask and best bid/ask excluding one owner's quotes
/// from the indexed per-SKU book levels.
fn scan_top_of_book(
    market: &MarketState,
    sku: &str,
    exclude_owner: Option<&str>,
) -> (BookSide, BookSide, BookSide, BookSide) {
    let public_bid = market.book_index.best_level(sku, OrderSide::Buy);
    let public_ask = market.book_index.best_level(sku, OrderSide::Sell);
    let (excl_bid, excl_ask) = match exclude_owner {
        None => (public_bid, public_ask),
        Some(owner) => (
            market
                .book_index
                .best_level_excluding_owner(sku, OrderSide::Buy, owner),
            market
                .book_index
                .best_level_excluding_owner(sku, OrderSide::Sell, owner),
        ),
    };
    (public_bid, public_ask, excl_bid, excl_ask)
}

fn top_of_book_filtered(
    market: &MarketState,
    exclude_owner: Option<&str>,
) -> std::collections::HashMap<String, (BookSide, BookSide)> {
    let mut out: std::collections::HashMap<String, (BookSide, BookSide)> =
        std::collections::HashMap::new();
    for sku in market.book_index.indexed_skus() {
        let (bid, ask) = match exclude_owner {
            None => (
                market.book_index.best_level(sku, OrderSide::Buy),
                market.book_index.best_level(sku, OrderSide::Sell),
            ),
            Some(owner) => (
                market
                    .book_index
                    .best_level_excluding_owner(sku, OrderSide::Buy, owner),
                market
                    .book_index
                    .best_level_excluding_owner(sku, OrderSide::Sell, owner),
            ),
        };
        if exclude_owner.is_some() && bid.is_none() && ask.is_none() {
            continue;
        }
        out.insert(sku.clone(), (bid, ask));
    }
    out
}

/// Best bid/ask (price, aggregate qty) for every SKU with resting limit
/// orders, computed in a single pass over the book.
#[must_use]
pub fn top_of_book_by_sku(
    market: &MarketState,
) -> std::collections::HashMap<String, (BookSide, BookSide)> {
    top_of_book_filtered(market, None)
}

/// Best bid/ask (price, aggregate qty) for the requested SKUs only.
///
/// Missing or unquoted SKUs map to `(None, None)`; duplicate inputs produce a
/// single entry. Unlike [`top_of_book_by_sku`], this avoids visiting every
/// indexed SKU when only a bounded subset is needed.
#[must_use]
pub fn top_of_book_for_skus<'a, I>(
    market: &MarketState,
    skus: I,
) -> std::collections::HashMap<String, (BookSide, BookSide)>
where
    I: IntoIterator<Item = &'a str>,
{
    let skus = skus.into_iter();
    let mut out: std::collections::HashMap<String, (BookSide, BookSide)> =
        std::collections::HashMap::with_capacity(skus.size_hint().0);
    for sku in skus {
        let bid = market.book_index.best_level(sku, OrderSide::Buy);
        let ask = market.book_index.best_level(sku, OrderSide::Sell);
        out.insert(sku.to_string(), (bid, ask));
    }
    out
}

/// Best bid/ask (price, aggregate qty) for every SKU excluding one owner's
/// resting quotes, computed in a single pass over the book.
#[must_use]
pub fn top_of_book_by_sku_excluding(
    market: &MarketState,
    exclude_owner: &str,
) -> std::collections::HashMap<String, (BookSide, BookSide)> {
    top_of_book_filtered(market, Some(exclude_owner))
}

/// Best bid/ask levels for one SKU.
type BookSides = (BookSide, BookSide);
/// Top-of-book levels keyed by SKU id.
type TopOfBookMap = std::collections::HashMap<String, BookSides>;

/// Precomputed top-of-book snapshot for a single world revision.
///
/// Read paths build this once per request and pass it into quote helpers
/// instead of rescanning every resting order for each SKU. The snapshot only
/// mirrors the current order book; rebuild it after any mutation/tick.
#[derive(Debug, Clone, Default)]
pub struct TopOfBookSnapshot {
    public: TopOfBookMap,
    excluded: Option<(String, TopOfBookMap)>,
}

impl TopOfBookSnapshot {
    /// Builds public top-of-book levels and, when a viewer is supplied, a
    /// second map excluding that viewer's own resting quotes.
    #[must_use]
    pub fn new(market: &MarketState, viewer: Option<&str>) -> Self {
        let public = top_of_book_by_sku(market);
        let excluded = viewer.map(|owner| {
            (
                owner.to_string(),
                top_of_book_by_sku_excluding(market, owner),
            )
        });
        Self { public, excluded }
    }

    /// Public best bid/ask `(price, aggregate qty)` for `sku`.
    #[must_use]
    pub fn public_book(&self, sku: &str) -> (BookSide, BookSide) {
        self.public.get(sku).copied().unwrap_or((None, None))
    }

    /// Best bid/ask for `exclude_owner`'s view. Returns `None` when the
    /// snapshot was built for a different viewer so callers can fall back to a
    /// direct scan instead of returning stale/wrong own-quote handling.
    #[must_use]
    pub fn viewer_book(
        &self,
        sku: &str,
        exclude_owner: Option<&str>,
    ) -> Option<(BookSide, BookSide)> {
        match exclude_owner {
            None => Some(self.public_book(sku)),
            Some(owner) => match &self.excluded {
                Some((snapshot_owner, map)) if snapshot_owner == owner => {
                    Some(map.get(sku).copied().unwrap_or((None, None)))
                }
                Some(_) | None => None,
            },
        }
    }
}

/// Returns top-of-book best bid `(price, qty)` and best ask `(price, qty)`
/// from resting orders, optionally excluding one owner's quotes.
#[must_use]
pub fn top_of_book(
    market: &MarketState,
    sku: &str,
    exclude_owner: Option<&str>,
) -> (BookSide, BookSide) {
    let (public_bid, public_ask, excl_bid, excl_ask) = scan_top_of_book(market, sku, exclude_owner);
    if exclude_owner.is_none() {
        (public_bid, public_ask)
    } else {
        (excl_bid, excl_ask)
    }
}

fn fvm_from_state(
    state: Option<&SkuMarketState>,
    seed_price_cents: i64,
    liquidity_tier: &str,
    best_bid: BookSide,
    best_ask: BookSide,
    config: &ValuationConfig,
) -> i64 {
    let min_cents = config.fvm.min_cents.max(1);
    let reference_price_cents = state.map_or(seed_price_cents, |s| s.reference_price_cents);
    let vault_quote_cents = state.and_then(|s| s.vault_quote_cents);
    let target = fvm_target(
        reference_price_cents,
        liquidity_tier,
        best_bid,
        best_ask,
        vault_quote_cents,
        config,
    );
    let premium = apply_attribute_premium(
        target.target_cents,
        state.map_or(0, |s| s.attribute_premium_bps),
        config,
    );
    let current = state
        .map_or(seed_price_cents, |s| s.fvm_cents)
        .max(min_cents);
    let start = state
        .map(|s| s.fvm_tick_start_cents)
        .filter(|start| *start > 0)
        .unwrap_or(current);
    bounded_fvm_move(current, premium, start, config).max(min_cents)
}

fn fvm_result_for_derived(
    market: &MarketState,
    sku: &str,
    derived: &DerivedMarketState,
    excl_bid: BookSide,
    excl_ask: BookSide,
    config: &ValuationConfig,
) -> Result<(i64, i64), WorldError> {
    let seed = market.require_seed(sku)?;
    let state = market.skus.get(sku);
    let min_cents = config.fvm.min_cents.max(1);
    let reference_price_cents = derived.reference_cents.max(1);
    let target = fvm_target(
        reference_price_cents,
        &seed.liquidity_tier,
        excl_bid,
        excl_ask,
        state.and_then(|s| s.vault_quote_cents),
        config,
    );
    let premium = apply_attribute_premium(
        target.target_cents,
        state.map_or(0, |s| s.attribute_premium_bps),
        config,
    );
    let (current, start) = if let Some(state) = state {
        let current = state.fvm_cents.max(min_cents);
        let start = if state.fvm_tick_start_cents > 0 {
            state.fvm_tick_start_cents.max(min_cents)
        } else {
            current
        };
        (current, start)
    } else {
        let current = derived.fvm_cents.max(min_cents);
        (current, current)
    };
    let fvm = bounded_fvm_move(current, premium, start, config).max(min_cents);
    Ok((fvm, target.confidence_bps))
}

/// Viewer-excluded FVM for a SKU using a precomputed derived state.
///
/// # Errors
///
/// Returns [`WorldError::InvalidSku`] for unknown SKUs.
pub fn fvm_for_viewer_derived(
    market: &MarketState,
    sku: &str,
    exclude_owner: Option<&str>,
    derived: &DerivedMarketState,
    config: &ValuationConfig,
) -> Result<i64, WorldError> {
    let (_, _, excl_bid, excl_ask) = scan_top_of_book(market, sku, exclude_owner);
    let (fvm, _) = fvm_result_for_derived(market, sku, derived, excl_bid, excl_ask, config)?;
    Ok(fvm)
}

/// FVM and public top-of-book using a precomputed derived state.
///
/// # Errors
///
/// Returns [`WorldError::InvalidSku`] for unknown SKUs.
pub fn fvm_and_public_book_for_viewer_derived(
    market: &MarketState,
    sku: &str,
    exclude_owner: Option<&str>,
    derived: &DerivedMarketState,
    config: &ValuationConfig,
) -> Result<(i64, i64, Option<i64>, Option<i64>), WorldError> {
    let (public_bid, public_ask, excl_bid, excl_ask) = scan_top_of_book(market, sku, exclude_owner);
    let (fvm, confidence) =
        fvm_result_for_derived(market, sku, derived, excl_bid, excl_ask, config)?;
    Ok((
        fvm,
        confidence,
        public_bid.map(|(price, _)| price),
        public_ask.map(|(price, _)| price),
    ))
}

/// FVM and public top-of-book using a precomputed derived state and
/// [`TopOfBookSnapshot`].
///
/// # Errors
///
/// Returns [`WorldError::InvalidSku`] for unknown SKUs.
pub fn fvm_and_public_book_for_viewer_with_book_derived(
    market: &MarketState,
    sku: &str,
    exclude_owner: Option<&str>,
    derived: &DerivedMarketState,
    config: &ValuationConfig,
    books: &TopOfBookSnapshot,
) -> Result<(i64, i64, Option<i64>, Option<i64>), WorldError> {
    let (public_bid, public_ask) = books.public_book(sku);
    let (excl_bid, excl_ask) = if let Some(levels) = books.viewer_book(sku, exclude_owner) {
        levels
    } else {
        let (_, _, excl_bid, excl_ask) = scan_top_of_book(market, sku, exclude_owner);
        (excl_bid, excl_ask)
    };
    let (fvm, confidence) =
        fvm_result_for_derived(market, sku, derived, excl_bid, excl_ask, config)?;
    Ok((
        fvm,
        confidence,
        public_bid.map(|(price, _)| price),
        public_ask.map(|(price, _)| price),
    ))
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
    let (_, _, excl_bid, excl_ask) = scan_top_of_book(market, sku, exclude_owner);
    let state = market.skus.get(sku);
    Ok(fvm_from_state(
        state,
        seed.seed_price_cents,
        &seed.liquidity_tier,
        excl_bid,
        excl_ask,
        config,
    ))
}

fn fvm_and_public_book_from_sides(
    market: &MarketState,
    sku: &str,
    public_bid: BookSide,
    public_ask: BookSide,
    excl_bid: BookSide,
    excl_ask: BookSide,
    config: &ValuationConfig,
) -> Result<(i64, i64, Option<i64>, Option<i64>), WorldError> {
    let seed = market.require_seed(sku)?;
    let state = market.skus.get(sku);
    let min_cents = config.fvm.min_cents.max(1);
    let reference_price_cents = state.map_or(seed.seed_price_cents, |s| s.reference_price_cents);
    let target = fvm_target(
        reference_price_cents,
        &seed.liquidity_tier,
        excl_bid,
        excl_ask,
        state.and_then(|s| s.vault_quote_cents),
        config,
    );
    let premium = apply_attribute_premium(
        target.target_cents,
        state.map_or(0, |s| s.attribute_premium_bps),
        config,
    );
    let current = state
        .map_or(seed.seed_price_cents, |s| s.fvm_cents)
        .max(min_cents);
    let start = state
        .map(|s| s.fvm_tick_start_cents)
        .filter(|start| *start > 0)
        .unwrap_or(current);
    let fvm = bounded_fvm_move(current, premium, start, config).max(min_cents);
    Ok((
        fvm,
        target.confidence_bps,
        public_bid.map(|(price, _)| price),
        public_ask.map(|(price, _)| price),
    ))
}

/// FVM for `exclude_owner`'s view plus the public best bid/ask prices,
/// computed in one order-book pass without cloning per-SKU state.
///
/// # Errors
///
/// Returns [`WorldError::InvalidSku`] for unknown SKUs.
pub fn fvm_and_public_book_for_viewer(
    market: &MarketState,
    sku: &str,
    exclude_owner: Option<&str>,
    config: &ValuationConfig,
) -> Result<(i64, i64, Option<i64>, Option<i64>), WorldError> {
    let (public_bid, public_ask, excl_bid, excl_ask) = scan_top_of_book(market, sku, exclude_owner);
    fvm_and_public_book_from_sides(
        market, sku, public_bid, public_ask, excl_bid, excl_ask, config,
    )
}

/// FVM for `exclude_owner`'s view plus the public best bid/ask prices using a
/// precomputed [`TopOfBookSnapshot`] instead of rescanning the order book.
///
/// # Errors
///
/// Returns [`WorldError::InvalidSku`] for unknown SKUs.
pub fn fvm_and_public_book_for_viewer_with_book(
    market: &MarketState,
    sku: &str,
    exclude_owner: Option<&str>,
    config: &ValuationConfig,
    books: &TopOfBookSnapshot,
) -> Result<(i64, i64, Option<i64>, Option<i64>), WorldError> {
    let (public_bid, public_ask) = books.public_book(sku);
    let (excl_bid, excl_ask) = if let Some(levels) = books.viewer_book(sku, exclude_owner) {
        levels
    } else {
        let (_, _, excl_bid, excl_ask) = scan_top_of_book(market, sku, exclude_owner);
        (excl_bid, excl_ask)
    };
    fvm_and_public_book_from_sides(
        market, sku, public_bid, public_ask, excl_bid, excl_ask, config,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::market::order_state::{Order, OrderEscrow, OrderKind, OrderStatus};

    fn resting_order(
        id: &str,
        sku: &str,
        side: OrderSide,
        price_cents: i64,
        qty: u64,
        seq: u64,
    ) -> Order {
        Order {
            id: id.to_string(),
            owner_id: "owner_test".to_string(),
            sku: sku.to_string(),
            side,
            kind: OrderKind::Limit,
            price_cents: Some(price_cents),
            qty,
            remaining_qty: qty,
            filled_qty: 0,
            filled_notional_cents: 0,
            status: OrderStatus::Open,
            created_at_ms: 0,
            updated_at_ms: 0,
            seq,
            ladder_id: None,
            iceberg_id: None,
            escrow: OrderEscrow::default(),
            budget_charged_cents: 0,
            budget_week: 0,
        }
    }

    fn market_with_books() -> MarketState {
        let mut market = MarketState::default();
        for order in [
            resting_order("o1", "sku_a", OrderSide::Buy, 990, 3, 1),
            resting_order("o2", "sku_a", OrderSide::Sell, 1010, 4, 2),
            resting_order("o3", "sku_b", OrderSide::Buy, 500, 7, 3),
            resting_order("o4", "sku_other", OrderSide::Sell, 700, 9, 4),
        ] {
            market.insert_stored_order(order);
        }
        market
    }

    #[test]
    fn top_of_book_for_skus_matches_full_map_for_selected_skus() {
        let market = market_with_books();
        let full = top_of_book_by_sku(&market);
        let selected = top_of_book_for_skus(&market, ["sku_a", "sku_b", "sku_missing", "sku_a"]);

        assert_eq!(selected.len(), 3);
        assert_eq!(
            selected.get("sku_a"),
            Some(&(Some((990, 3)), Some((1010, 4))))
        );
        assert_eq!(selected.get("sku_b"), Some(&(Some((500, 7)), None)));
        assert_eq!(selected.get("sku_a"), full.get("sku_a"));
        assert_eq!(selected.get("sku_b"), full.get("sku_b"));
        assert_eq!(selected.get("sku_missing"), Some(&(None, None)));
        assert!(!selected.contains_key("sku_other"));
    }
}
