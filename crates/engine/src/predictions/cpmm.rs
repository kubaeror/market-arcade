//! Integer-only binary CPMM math: reserves in micro-shares (1 share =
//! 1 000 000 micro = 100¢ payout at resolution). Every buy mints
//! `amount_cents * 10_000` micro-share pairs backed 1:1 by Vault cash; every
//! sell unwinds the pair cost through the inverse constant-product quadratic.
//! No floating point anywhere.

use domain::money::mul_div_half_up;

use super::state::{OutcomeSide, PredictionMarket};
use crate::valuation::mul_div_sat;

/// Micro-shares per full outcome share (pays 100¢ if it wins).
pub const PRICE_SHARE_MICRO: i64 = 1_000_000;
/// Micro-shares minted per cent of pair collateral (100¢ = 1 share = 1e6 micro).
pub const SHARES_PER_CENT: i64 = 10_000;

/// Exact floor square root for `u128`.
#[must_use]
pub fn isqrt_u128(value: u128) -> u128 {
    if value < 2 {
        return value;
    }
    let mut x = 1u128 << ((128 - value.leading_zeros()).div_ceil(2));
    loop {
        let next = u128::midpoint(x, value / x);
        if next >= x {
            return x;
        }
        x = next;
    }
}

/// Converts micro-shares to cents at a per-share price in cents (half-up).
#[must_use]
pub fn micro_to_cents(shares_micro: u64, price_cents: i64) -> i64 {
    mul_div_half_up(
        i64::try_from(shares_micro).unwrap_or(i64::MAX),
        price_cents.max(0),
        PRICE_SHARE_MICRO,
    )
    .unwrap_or(0)
}

/// Display price of YES in cents bounded to the configured range.
#[must_use]
pub fn price_yes_cents(yes_reserve: i64, no_reserve: i64, min_cents: i64, max_cents: i64) -> i64 {
    let total = yes_reserve.max(1).saturating_add(no_reserve.max(1));
    let raw = mul_div_half_up(no_reserve.max(0), 100, total).unwrap_or(50);
    raw.clamp(min_cents.max(1), max_cents.max(min_cents.max(1)))
}

/// Quote for buying `amount_cents` into the pool on `side`.
/// Returns `(shares_out_micro, new_yes_reserve, new_no_reserve)`.
#[must_use]
pub fn buy_quote(
    yes_reserve: i64,
    no_reserve: i64,
    side: OutcomeSide,
    amount_cents: i64,
) -> (u64, i64, i64) {
    let minted = i128::from(amount_cents.max(0)) * i128::from(SHARES_PER_CENT);
    let y = i128::from(yes_reserve.max(1));
    let n = i128::from(no_reserve.max(1));
    match side {
        OutcomeSide::Yes => {
            let new_n = n + minted;
            let new_y = (y * n / new_n).max(1);
            let shares = minted + (y - new_y);
            (
                u64::try_from(shares.max(0)).unwrap_or(0),
                i64::try_from(new_y).unwrap_or(i64::MAX),
                i64::try_from(new_n).unwrap_or(i64::MAX),
            )
        }
        OutcomeSide::No => {
            let new_y = y + minted;
            let new_n = (y * n / new_y).max(1);
            let shares = minted + (n - new_n);
            (
                u64::try_from(shares.max(0)).unwrap_or(0),
                i64::try_from(new_y).unwrap_or(i64::MAX),
                i64::try_from(new_n).unwrap_or(i64::MAX),
            )
        }
    }
}

/// Quote for selling `shares_micro` of `side` back into the pool.
/// Returns `(gross_cents, pair_micro_retired, new_yes_reserve, new_no_reserve)`.
#[must_use]
pub fn sell_quote(
    yes_reserve: i64,
    no_reserve: i64,
    side: OutcomeSide,
    shares_micro: u64,
) -> Option<(i64, i64, i64, i64)> {
    if shares_micro == 0 {
        return None;
    }
    let (res_a, res_b) = match side {
        OutcomeSide::Yes => (
            i128::from(yes_reserve.max(1)),
            i128::from(no_reserve.max(1)),
        ),
        OutcomeSide::No => (
            i128::from(no_reserve.max(1)),
            i128::from(yes_reserve.max(1)),
        ),
    };
    let shares = i128::from(shares_micro);
    let total = res_a + res_b + shares;
    let disc = total * total - 4 * shares * res_b;
    if disc < 0 {
        return None;
    }
    let root = i128::try_from(isqrt_u128(disc.unsigned_abs())).ok()?;
    let mut retired = (total - root) / 2;
    // Adjust integer root to a valid pair amount `0 < m < n` so that the
    // post-trade pool product does not exceed the current invariant.
    if retired < 1 {
        retired = 1;
    }
    while retired + 1 < res_b {
        let lhs = (res_a + shares - retired).max(0) * (res_b - retired).max(0);
        if lhs > res_a * res_b {
            retired += 1;
        } else {
            break;
        }
    }
    if retired <= 0 || retired >= res_b {
        return None;
    }
    let (new_yes, new_no) = match side {
        OutcomeSide::Yes => (res_a + shares - retired, res_b - retired),
        OutcomeSide::No => (res_a - retired, res_b + shares - retired),
    };
    if new_yes <= 0 || new_no <= 0 {
        return None;
    }
    let retired_i64 = i64::try_from(retired).ok()?;
    // 1 pair budget unit = 10 000 micro; cash returned in whole cents.
    let gross_cents = retired_i64 / SHARES_PER_CENT;
    Some((
        gross_cents.max(0),
        retired_i64,
        i64::try_from(new_yes).ok()?,
        i64::try_from(new_no).ok()?,
    ))
}

/// Recomputes a market's displayed prices from its reserves and appends a
/// bounded history point.
pub fn refresh_market_price(
    market: &mut PredictionMarket,
    at_ms: i64,
    min_cents: i64,
    max_cents: i64,
) {
    let price = price_yes_cents(
        market.yes_reserve_micro,
        market.no_reserve_micro,
        min_cents,
        max_cents,
    );
    market.price_yes_cents = price;
    market.last_price_cents = price;
    market
        .price_history
        .push(super::state::PredictionPricePoint {
            at_ms,
            price_yes_cents: price,
            price_no_cents: (100 - price).clamp(min_cents.max(1), max_cents.max(1)),
            yes_reserve_micro: market.yes_reserve_micro,
            no_reserve_micro: market.no_reserve_micro,
        });
    if market.price_history.len() > super::state::MAX_PREDICTION_PRICE_HISTORY {
        let overflow = market.price_history.len() - super::state::MAX_PREDICTION_PRICE_HISTORY;
        market.price_history.drain(0..overflow);
    }
}

/// Mark-to-market value of a position in cents.
#[must_use]
pub fn position_value_cents(
    market: &PredictionMarket,
    position: &super::state::PredictionPosition,
) -> i64 {
    let yes_price = market.price_yes_cents;
    let no_price = (100 - yes_price).max(0);
    micro_to_cents(position.yes_micro, yes_price)
        .saturating_add(micro_to_cents(position.no_micro, no_price))
}

/// Fee on a gross amount in bps half-up.
#[must_use]
pub fn fee_cents(gross_cents: i64, fee_bps: i64) -> i64 {
    mul_div_sat(gross_cents.max(0), fee_bps.max(0), 10_000)
}
