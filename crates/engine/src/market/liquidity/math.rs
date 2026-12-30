use crate::market::state::OrderSide;
use crate::world::World;

use super::planning::DeskQuoteLevelPlan;
use super::state::{LiquidityQuoteLevel, QUOTE_ID_PREFIX};

pub(super) fn fnv1a(bytes: &[u8]) -> u64 {
    let mut hash = 0xCBF2_9CE4_8422_2325u64;
    for byte in bytes {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01B3);
    }
    hash
}

pub(super) fn hash_u64(seed: u64, label: &str, value: u64) -> u64 {
    let mut hash = seed ^ fnv1a(label.as_bytes());
    hash ^= domain::rng::splitmix64(value.wrapping_add(0x9E37_79B9_7F4A_7C15));
    domain::rng::splitmix64(hash)
}

pub(super) fn quote_tick(world: &World, at_ms: i64) -> u64 {
    let tick_ms = world.rules.tick_ms.max(1);
    u64::try_from(at_ms.div_euclid(tick_ms)).unwrap_or(0)
}

pub(super) fn mandate_key(actor_id: &str, sku: &str) -> String {
    format!("{actor_id}|{sku}")
}

#[allow(clippy::too_many_arguments)]
pub(super) fn make_quote_id(
    sku: &str,
    owner_id: &str,
    side: OrderSide,
    level: u8,
    price_cents: i64,
    qty: u64,
    generation: u64,
    revision: u64,
    issued_tick: u64,
    expires_tick: u64,
) -> String {
    let material = format!(
        "{sku}|{owner_id}|{}|{level}|{price_cents}|{qty}|{generation}|{revision}|{issued_tick}|{expires_tick}",
        side.as_str()
    );
    format!(
        "{QUOTE_ID_PREFIX}{generation:x}_{revision:x}_{expires_tick:x}_{:016x}",
        fnv1a(material.as_bytes())
    )
}

pub(super) fn parse_quote_metadata(quote_id: &str) -> Option<(u64, u64, u64)> {
    let rest = quote_id.strip_prefix(QUOTE_ID_PREFIX)?;
    let mut parts = rest.split('_');
    let generation = u64::from_str_radix(parts.next()?, 16).ok()?;
    let revision = u64::from_str_radix(parts.next()?, 16).ok()?;
    let expires_tick = u64::from_str_radix(parts.next()?, 16).ok()?;
    let _hash = parts.next()?;
    if parts.next().is_some() {
        return None;
    }
    Some((generation, revision, expires_tick))
}

pub(super) fn quote_ladder_signature(
    bids: &[LiquidityQuoteLevel],
    asks: &[LiquidityQuoteLevel],
) -> u64 {
    use std::fmt::Write;
    let mut material = String::with_capacity(64);
    for level in bids.iter().chain(asks.iter()) {
        let _ = write!(
            material,
            "{}:{}:{};",
            level.side.as_str(),
            level.price_cents,
            level.qty
        );
    }
    fnv1a(material.as_bytes())
}

pub(super) fn quote_ladder_signature_plan(
    bids: &[DeskQuoteLevelPlan],
    asks: &[DeskQuoteLevelPlan],
) -> u64 {
    use std::fmt::Write;
    let mut material = String::with_capacity(64);
    for (side, level) in bids
        .iter()
        .map(|level| (OrderSide::Buy, level))
        .chain(asks.iter().map(|level| (OrderSide::Sell, level)))
    {
        let _ = write!(
            material,
            "{}:{}:{};",
            side.as_str(),
            level.price_cents,
            level.qty
        );
    }
    fnv1a(material.as_bytes())
}

/// Checks whether a quote id string looks like a derived desk quote id.
#[must_use]
pub fn is_liquidity_quote_id(quote_id: &str) -> bool {
    quote_id.starts_with(QUOTE_ID_PREFIX)
}
