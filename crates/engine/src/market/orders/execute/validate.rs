use crate::error::WorldError;
use crate::market::matching::SimMatch;
use crate::market::orders::parse::ParsedOrder;
use crate::market::requests::RequestOrderKind;
use crate::market::state::OrderSide;

pub(super) fn validate_owner_actor(
    world: &crate::world::World,
    owner_id: &str,
) -> Result<(), WorldError> {
    if owner_id.trim().is_empty() {
        return Err(WorldError::InvalidQty(
            "owner id must not be empty".to_string(),
        ));
    }
    world.ensure_actor_can_act(owner_id)
}

pub(super) fn validate_required_cash(
    world: &crate::world::World,
    owner_id: &str,
    parsed: &ParsedOrder,
    sim: &SimMatch,
) -> Result<(), WorldError> {
    if parsed.side != OrderSide::Buy {
        return Ok(());
    }
    let required = match parsed.kind {
        RequestOrderKind::Market | RequestOrderKind::Stop | RequestOrderKind::TrailingStop => {
            sim.gross_cents
        }
        RequestOrderKind::Limit
        | RequestOrderKind::Iceberg
        | RequestOrderKind::StopLimit
        | RequestOrderKind::Pegged => {
            let rest_notional = parsed
                .price_cents
                .unwrap_or(0)
                .saturating_mul(i64::try_from(sim.remaining_qty).unwrap_or(i64::MAX));
            let rest_fee_reserve = world.maker_fee_reserve_cents(rest_notional);
            sim.gross_cents
                .saturating_add(rest_notional)
                .saturating_add(rest_fee_reserve)
        }
    };
    let available = world.owner_available_cash(owner_id);
    let required_total = if world.rules.simulation.order_profile.advanced_fees_active() {
        let taker_bps =
            i64::try_from(world.rules.simulation.order_profile.taker_fee_bps).unwrap_or(0);
        let buyer_fee = domain::money::mul_div_half_up(sim.gross_cents, taker_bps, 10_000)
            .unwrap_or(0)
            .max(0);
        required.saturating_add(buyer_fee)
    } else {
        required
    };
    if available < required_total {
        return Err(WorldError::InsufficientFunds {
            required_cents: required_total,
            available_cents: available,
        });
    }
    Ok(())
}
