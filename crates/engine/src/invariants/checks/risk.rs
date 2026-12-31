//! Cross-venue no-riskless-cross invariant check.

use crate::invariants::{InvariantOutcome, InvariantScope, InvariantViolation, fail};
use crate::market::state::OrderSide;
use crate::vault::pricing::sku_quote;
use crate::world::World;

pub(crate) fn check_cross_venue(
    world: &World,
    scope: &InvariantScope,
) -> Result<InvariantOutcome, InvariantViolation> {
    let mut samples = 0u64;
    for sku in &scope.liquidity_skus {
        if world.catalog.sku(sku).is_none() {
            continue;
        }
        let quote = sku_quote(world, sku, None)
            .map_err(|err| fail("cross_venue_no_riskless_cross", err.to_string()))?;
        let sale = quote.sale_cents.max(1);
        // Automated bids (derived desks + automated resting orders) must not
        // pay above Vault retail ask (covered more broadly by caps check; this
        // also checks partner/OTC/Quiet/lot helper valuations directly).
        for model in [
            crate::exchange::PartnerModel::TradeDesk,
            crate::exchange::PartnerModel::Flipper,
            crate::exchange::PartnerModel::Collector,
            crate::exchange::PartnerModel::FairValue,
        ] {
            let value = crate::exchange::partner_line_value_cents(
                world,
                model,
                sku,
                None,
                1,
                crate::exchange::PartnerItemSide::PartnerReceives,
            );
            if value > sale {
                return Err(fail(
                    "cross_venue_no_riskless_cross",
                    format!("`{sku}` partner {model:?} valuation {value} exceeds Vault ask {sale}"),
                ));
            }
            samples = samples.saturating_add(1);
        }
        let book = world
            .liquidity_book(sku)
            .map_err(|err| fail("cross_venue_no_riskless_cross", err.to_string()))?;
        // Buying automated ask and selling to Vault buyback must not profit.
        if let Some(buyback) = quote.buyback_cents {
            if let Some(best_derived_ask) = book.asks.first().map(|level| level.price_cents) {
                if best_derived_ask < buyback {
                    return Err(fail(
                        "cross_venue_no_riskless_cross",
                        format!(
                            "`{sku}` Vault buyback {buyback} exceeds derived ask {best_derived_ask}"
                        ),
                    ));
                }
                samples = samples.saturating_add(1);
            }
            for order in world.market.orders.values().filter(|order| {
                order.sku == *sku
                    && order.status.is_open()
                    && order.side == OrderSide::Sell
                    && order.kind == crate::market::OrderKind::Limit
                    && world.is_automated_market_actor(&order.owner_id)
            }) {
                if let Some(ask) = order.price_cents
                    && ask < buyback
                {
                    return Err(fail(
                        "cross_venue_no_riskless_cross",
                        format!(
                            "`{sku}` Vault buyback {buyback} exceeds automated ask `{}` {ask}",
                            order.id
                        ),
                    ));
                }
                samples = samples.saturating_add(1);
            }
        }
    }
    Ok(InvariantOutcome { samples })
}
