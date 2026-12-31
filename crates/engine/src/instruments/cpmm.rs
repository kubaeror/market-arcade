use domain::money::mul_div_half_up;

use crate::world::World;

use super::types::InstrumentLeg;

pub(super) fn price_yes_cents(
    yes_reserve: i64,
    no_reserve: i64,
    min_cents: i64,
    max_cents: i64,
) -> i64 {
    let total = yes_reserve.max(1).saturating_add(no_reserve.max(1));
    let raw = mul_div_half_up(no_reserve.max(0), 100, total).unwrap_or(50);
    raw.clamp(min_cents.max(1), max_cents.max(min_cents.max(1)))
}

pub(super) fn truncate(value: &mut String, max_len: usize) {
    if value.len() <= max_len {
        return;
    }
    let mut end = max_len;
    while end > 0 && !value.is_char_boundary(end) {
        end -= 1;
    }
    value.truncate(end);
}

pub(super) fn sku_price_cents(world: &World, sku: &str) -> Option<i64> {
    if let Some(state) = world.market.skus.get(sku)
        && state.reference_price_cents > 0
    {
        return Some(state.reference_price_cents);
    }
    if let Some(seed) = world.market.seed(sku)
        && seed.seed_price_cents > 0
    {
        return Some(seed.seed_price_cents);
    }
    world
        .catalog
        .sku(sku)
        .map(|meta| meta.seed_price_cents)
        .filter(|price| *price > 0)
}

/// Weighted index-basket value in cents (legs sum to 10 000 bps).
#[must_use]
pub fn instrument_basket_value_cents(world: &World, legs: &[InstrumentLeg]) -> Option<i64> {
    if legs.is_empty() {
        return None;
    }
    let mut sum: i128 = 0;
    let mut weights: i128 = 0;
    for leg in legs {
        let price = i128::from(sku_price_cents(world, &leg.sku)?);
        let weight = i128::from(leg.weight_bps.max(0));
        if weight <= 0 {
            return None;
        }
        sum += price * weight;
        weights += weight;
    }
    if weights <= 0 {
        return None;
    }
    let value = sum / weights;
    i64::try_from(value.max(1)).ok()
}
