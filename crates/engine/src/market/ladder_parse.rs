//! Ladder request parsing, price interpolation and quantity distribution.

use crate::error::WorldError;
use crate::market::requests::{LadderRequest, OrderRequest};
use crate::market::state::{LadderDistribution, OrderSide};
use crate::valuation::mul_div_sat;

/// Parsed and validated ladder definition.
#[derive(Debug, Clone)]
pub(crate) struct ParsedLadder {
    pub(crate) side: OrderSide,
    pub(crate) sku: String,
    pub(crate) total_qty: u64,
    pub(crate) steps: u8,
    pub(crate) distribution: LadderDistribution,
    pub(crate) prices: Vec<i64>,
    pub(crate) quantities: Vec<u64>,
    pub(crate) instance_ids: Option<Vec<String>>,
    pub(crate) stackable: bool,
}

fn weighted_quantities(total: u64, weights: &[u64]) -> Vec<u64> {
    let count = u64::try_from(weights.len()).unwrap_or(1).max(1);
    let mut quantities = vec![1u64; weights.len()];
    if total <= count {
        return quantities;
    }
    let remaining = total - count;
    let sum_weights: u64 = weights
        .iter()
        .copied()
        .fold(0u64, u64::saturating_add)
        .max(1);
    let mut fractions: Vec<(u64, usize)> = Vec::with_capacity(weights.len());
    let mut allocated = 0u64;
    for (index, weight) in weights.iter().enumerate() {
        let numerator = remaining.saturating_mul(*weight);
        let base = numerator / sum_weights;
        let remainder = numerator % sum_weights;
        quantities[index] = quantities[index].saturating_add(base);
        allocated = allocated.saturating_add(base);
        fractions.push((remainder, index));
    }
    fractions.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
    let mut left = remaining.saturating_sub(allocated);
    let mut cursor = 0usize;
    while left > 0 && !fractions.is_empty() {
        let index = fractions[cursor % fractions.len()].1;
        quantities[index] = quantities[index].saturating_add(1);
        left -= 1;
        cursor += 1;
    }
    quantities
}

fn parse_prices(request: &LadderRequest, steps_usize: usize) -> Result<Vec<i64>, WorldError> {
    let start = request
        .start_price_cents
        .ok_or_else(|| WorldError::InvalidLadder("start_price_cents is required".to_string()))?;
    let end = request
        .end_price_cents
        .ok_or_else(|| WorldError::InvalidLadder("end_price_cents is required".to_string()))?;
    if start <= 0 || end <= 0 {
        return Err(WorldError::InvalidPrice(
            "ladder prices must be positive".to_string(),
        ));
    }
    if let Some(explicit) = &request.prices_cents {
        if explicit.len() != steps_usize {
            return Err(WorldError::InvalidLadder(
                "prices_cents must match the number of steps".to_string(),
            ));
        }
        if explicit.iter().any(|price| *price <= 0) {
            return Err(WorldError::InvalidPrice(
                "ladder prices must be positive".to_string(),
            ));
        }
        return Ok(explicit.clone());
    }
    let denominator = i64::try_from(steps_usize.saturating_sub(1))
        .unwrap_or(1)
        .max(1);
    Ok((0..steps_usize)
        .map(|index| {
            let index_i64 = i64::try_from(index).unwrap_or(0);
            if index + 1 == steps_usize {
                end
            } else {
                start
                    .saturating_add(mul_div_sat(
                        end.saturating_sub(start),
                        index_i64,
                        denominator,
                    ))
                    .max(1)
            }
        })
        .collect())
}

fn parse_manual_quantities(
    quantities: Option<&Vec<i64>>,
    steps_usize: usize,
    total_qty: u64,
) -> Result<Vec<u64>, WorldError> {
    let manual = quantities.ok_or_else(|| {
        WorldError::InvalidLadder("quantities are required for manual distribution".to_string())
    })?;
    if manual.len() != steps_usize {
        return Err(WorldError::InvalidLadder(
            "quantities must match the number of steps".to_string(),
        ));
    }
    let mut out = Vec::with_capacity(steps_usize);
    let mut sum = 0u64;
    for qty in manual {
        if *qty <= 0 {
            return Err(WorldError::InvalidQty(
                "ladder quantities must be positive".to_string(),
            ));
        }
        let qty_u64 = u64::try_from(*qty)
            .map_err(|_| WorldError::InvalidQty("ladder quantity out of range".to_string()))?;
        sum = sum.saturating_add(qty_u64);
        out.push(qty_u64);
    }
    if sum != total_qty {
        return Err(WorldError::InvalidLadder(
            "manual quantities must sum to total_qty".to_string(),
        ));
    }
    Ok(out)
}

fn parse_quantities(
    request: &LadderRequest,
    distribution: LadderDistribution,
    steps_u8: u8,
    steps_usize: usize,
    total_qty: u64,
) -> Result<Vec<u64>, WorldError> {
    match distribution {
        LadderDistribution::Manual => {
            parse_manual_quantities(request.quantities.as_ref(), steps_usize, total_qty)
        }
        LadderDistribution::Equal => {
            let base = total_qty / u64::from(steps_u8);
            let extra = total_qty % u64::from(steps_u8);
            Ok((0..steps_usize)
                .map(|index| {
                    let add = u64::try_from(index).unwrap_or(0) < extra;
                    base + u64::from(add)
                })
                .collect())
        }
        LadderDistribution::Linear => {
            let weights: Vec<u64> = (1..=steps_usize)
                .map(|value| u64::try_from(value).unwrap_or(1))
                .collect();
            Ok(weighted_quantities(total_qty, &weights))
        }
        LadderDistribution::Exponential => {
            let weights: Vec<u64> = (0..steps_usize)
                .map(|index| {
                    1u64.checked_shl(u32::try_from(index).unwrap_or(0))
                        .unwrap_or(1)
                })
                .collect();
            Ok(weighted_quantities(total_qty, &weights))
        }
    }
}

fn validate_ladder_shape(
    request: &LadderRequest,
    side: OrderSide,
    stackable: bool,
    total_qty: u64,
) -> Result<(), WorldError> {
    if side == OrderSide::Buy
        && request
            .instance_ids
            .as_ref()
            .is_some_and(|ids| !ids.is_empty())
    {
        return Err(WorldError::InvalidQty(
            "instance_ids are only valid for sell orders".to_string(),
        ));
    }
    if let Some(ids) = &request.instance_ids {
        if stackable {
            if !ids.is_empty() {
                return Err(WorldError::InvalidQty(
                    "stackable SKUs are sold by quantity, not instance ids".to_string(),
                ));
            }
        } else if u64::try_from(ids.len()).unwrap_or(u64::MAX) != total_qty {
            return Err(WorldError::InvalidQty(
                "instance_ids length must equal total_qty".to_string(),
            ));
        }
    }
    Ok(())
}

/// Parses and validates a ladder request against the world config and seeds.
///
/// # Errors
///
/// Returns structured ladder, price, quantity or distribution errors.
pub(crate) fn parse_ladder_request(
    world: &crate::world::World,
    request: &LadderRequest,
) -> Result<ParsedLadder, WorldError> {
    let side = OrderSide::parse(&request.side)?;
    let sku = request.sku.trim().to_string();
    if sku.is_empty() {
        return Err(WorldError::InvalidSku(String::new()));
    }
    let seed = world.market.require_seed(&sku)?;
    let stackable = seed.stackable;
    let min_steps = i64::from(world.rules.market.ladder_min_steps.max(2));
    let max_steps = i64::from(world.rules.market.ladder_max_steps.max(2));
    if request.steps < min_steps || request.steps > max_steps {
        return Err(WorldError::InvalidLadder(format!(
            "steps must be between {min_steps} and {max_steps}"
        )));
    }
    let steps_u8 = u8::try_from(request.steps)
        .map_err(|_| WorldError::InvalidLadder("invalid steps".to_string()))?;
    let steps_usize = usize::try_from(request.steps)
        .map_err(|_| WorldError::InvalidLadder("invalid steps".to_string()))?;
    if request.total_qty <= 0 {
        return Err(WorldError::InvalidLadder(
            "total_qty must be positive".to_string(),
        ));
    }
    let total_qty = u64::try_from(request.total_qty)
        .map_err(|_| WorldError::InvalidLadder("total_qty out of range".to_string()))?;
    if total_qty < u64::from(steps_u8) {
        return Err(WorldError::InvalidLadder(
            "total_qty must be at least the number of steps".to_string(),
        ));
    }
    let prices = parse_prices(request, steps_usize)?;
    let distribution = LadderDistribution::parse(&request.distribution)?;
    let quantities = parse_quantities(request, distribution, steps_u8, steps_usize, total_qty)?;
    let max_order_units = world.rules.max_order_units.max(1);
    if let Some(qty) = quantities.iter().find(|qty| **qty > max_order_units) {
        return Err(WorldError::InvalidQty(format!(
            "ladder step quantity {qty} exceeds the maximum of {max_order_units} units per order"
        )));
    }
    validate_ladder_shape(request, side, stackable, total_qty)?;
    Ok(ParsedLadder {
        side,
        sku,
        total_qty,
        steps: steps_u8,
        distribution,
        prices,
        quantities,
        instance_ids: request.instance_ids.clone(),
        stackable,
    })
}

/// Builds the limit-order request for one ladder step.
pub(crate) fn step_request(
    parsed: &ParsedLadder,
    index: usize,
    qty: u64,
    instance_ids: Option<Vec<String>>,
) -> OrderRequest {
    OrderRequest {
        kind: "limit".to_string(),
        side: parsed.side.as_str().to_string(),
        sku: parsed.sku.clone(),
        price_cents: Some(parsed.prices[index]),
        qty: i64::try_from(qty).unwrap_or(i64::MAX),
        tip_qty: None,
        instance_ids,
        max_price_per_unit_cents: None,
        min_price_per_unit_cents: None,
        quote_id: None,
        ..OrderRequest::default()
    }
}
