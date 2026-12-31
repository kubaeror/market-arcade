use domain::enums::{TradePlatform, Venue};

use crate::error::WorldError;
use crate::market::OrderSide;
use crate::market::matching::{SoldUnits, consume_sell_escrow};
use crate::market::settlement::FillParams;
use crate::market::state::OrderEscrow;

use super::types::{RfqExecutionOutcome, RfqTrade};

impl crate::world::World {
    /// Accepts a dark quote by the request's requester and settles atomically
    /// through the public fill pipeline with OTC venue tape attribution.
    ///
    /// # Errors
    ///
    /// Returns structured disabled/not-found/not-open/escrow errors.
    #[allow(clippy::too_many_lines)]
    pub fn accept_rfq_quote(
        &mut self,
        requester_id: &str,
        quote_id: &str,
        now_ms: i64,
    ) -> Result<RfqExecutionOutcome, WorldError> {
        self.ensure_rfq_enabled()?;
        self.ensure_actor_can_act(requester_id)?;
        self.expire_rfq(now_ms);
        let mut trial = self.clone();
        trial.tick_in_progress = false;
        trial.tick_safe_mode = false;
        let outcome = trial.accept_rfq_quote_inner(requester_id, quote_id, now_ms)?;
        *self = trial;
        self.revision = self.revision.saturating_add(1);
        Ok(outcome)
    }

    #[allow(clippy::too_many_lines)]
    fn accept_rfq_quote_inner(
        &mut self,
        requester_id: &str,
        quote_id: &str,
        now_ms: i64,
    ) -> Result<RfqExecutionOutcome, WorldError> {
        let quote = self
            .rfq
            .quotes
            .get(quote_id)
            .cloned()
            .ok_or(WorldError::RfqQuoteNotFound)?;
        let request = self
            .rfq
            .requests
            .get(&quote.request_id)
            .cloned()
            .ok_or(WorldError::RfqRequestNotFound)?;
        if request.requester_id != requester_id {
            return Err(WorldError::RfqQuoteNotFound);
        }
        if quote.status != "open" || request.status != "open" {
            return Err(WorldError::RfqNotOpen);
        }
        if self.world_time_ms >= request.expires_at_ms || self.world_time_ms >= quote.expires_at_ms
        {
            return Err(WorldError::RfqNotOpen);
        }
        let trade_serial = self.rfq.next_trade_serial;
        let rfq_trade_id = format!("rfqt_{trade_serial:06}");
        let qty = quote.qty;
        let price = quote.price_cents;
        let gross = price.saturating_mul(i64::try_from(qty).unwrap_or(i64::MAX));
        let (buyer_id, seller_id, maker_buy) = match request.side {
            OrderSide::Buy => (requester_id.to_string(), quote.provider_id.clone(), false),
            OrderSide::Sell => (quote.provider_id.clone(), requester_id.to_string(), true),
        };
        let sold_units = if maker_buy {
            // Requester sells; plan and detach their units now (atomic trial).
            let stackable = self
                .catalog
                .sku(&request.sku)
                .is_some_and(|meta| meta.stackable);
            let plan = self.plan_sell_for(
                TradePlatform::NonMarket,
                requester_id,
                &request.sku,
                stackable,
                qty,
                None,
            )?;
            match plan {
                crate::inventory::SellPlan::Instances(ids) => SoldUnits::Instances(ids),
                crate::inventory::SellPlan::Stacks(takes) => {
                    let lots = self.apply_stack_plan(requester_id, &request.sku, &takes)?;
                    SoldUnits::Lots(lots)
                }
            }
        } else {
            let mut escrow = quote.escrow.clone();
            consume_sell_escrow(&mut escrow, qty)?
        };
        let related_ids = vec![
            format!("rfq_request:{}", request.id),
            format!("rfq_quote:{}", quote.id),
            format!("rfq_trade:{rfq_trade_id}"),
        ];
        let fill = self.settle_fill(
            &FillParams {
                buyer_id: &buyer_id,
                seller_id: &seller_id,
                sku: &request.sku,
                qty,
                unit_price_cents: price,
                gross_cents: gross,
                side: request.side,
                order_id: None,
                maker_order_id: None,
                maker_buy,
                related_ids,
                now_ms,
                venue: Venue::Otc,
            },
            sold_units,
        )?;
        // Release every sibling open quote for this request atomically so its
        // provider escrow cannot remain stranded after another quote fills.
        let sibling_quote_ids: Vec<String> = self
            .rfq
            .quotes
            .values()
            .filter(|quote| {
                quote.request_id == request.id && quote.id != quote_id && quote.status == "open"
            })
            .map(|quote| quote.id.clone())
            .collect();
        for sibling_id in sibling_quote_ids {
            self.release_rfq_quote(&sibling_id, "cancelled", now_ms);
        }
        // Mark request/quote terminal and clear escrow bookkeeping.
        if let Some(stored_request) = self.rfq.requests.get_mut(&request.id) {
            stored_request.status = "filled".to_string();
            stored_request.accepted_quote_id = Some(quote.id.clone());
            stored_request.executed_trade_id = Some(rfq_trade_id.clone());
        }
        if let Some(stored_quote) = self.rfq.quotes.get_mut(quote_id) {
            stored_quote.status = "executed".to_string();
            stored_quote.executed_trade_id = Some(rfq_trade_id.clone());
            stored_quote.escrow = OrderEscrow::default();
        }
        self.rfq.next_trade_serial = trade_serial.saturating_add(1);
        let trade = RfqTrade {
            id: rfq_trade_id.clone(),
            request_id: request.id.clone(),
            quote_id: quote.id.clone(),
            sku: request.sku.clone(),
            qty,
            price_cents: price,
            gross_cents: gross,
            buyer_id,
            seller_id,
            buyer_fee_cents: fill.buyer_fee_cents,
            seller_fee_cents: fill.seller_fee_cents,
            maker_rebate_cents: fill.maker_rebate_cents,
            tape_id: fill.tape_id,
            trade_id: fill.trade_id,
            executed_at_ms: self.world_time_ms,
        };
        let trade_view = self.rfq_trade_view(&trade);
        self.rfq.trades.insert(rfq_trade_id, trade);
        self.prune_rfq_state();
        Ok(RfqExecutionOutcome {
            trade: trade_view,
            fill,
        })
    }
}
