use crate::error::WorldError;
use crate::market::orders::taker::TakerState;
use crate::market::state::OrderSide;
use crate::market::views::TradeView;

impl crate::world::World {
    pub(super) fn run_taker_matching(
        &mut self,
        taker: &mut TakerState,
        price_limit: Option<i64>,
        selected_quote_id: Option<&str>,
        need_derived_levels: bool,
        now_ms: i64,
    ) -> Result<Vec<TradeView>, WorldError> {
        let opposite_side = taker.side.opposite();
        // Freeze the derived ladder once for the whole taker walk so preview
        // and execution consume identical levels/prices/quote ids even when
        // fills later change desk inventory skew/generation. When simulation
        // produced no fills at all, execution cannot fill this walk either.
        let mut derived_levels = if need_derived_levels && self.liquidity_executable_enabled() {
            let book = self.liquidity_book(&taker.sku)?;
            let levels = match opposite_side {
                OrderSide::Buy => book.bids,
                OrderSide::Sell => book.asks,
            };
            if let Some(quote_id) = selected_quote_id {
                levels
                    .into_iter()
                    .filter(|level| level.quote_id == quote_id)
                    .collect()
            } else {
                levels
            }
        } else {
            Vec::new()
        };
        let mut pending_fills: Vec<crate::market::liquidity::PendingLiquidityFill> = Vec::new();
        let mut trades = Vec::new();
        while taker.remaining_qty > 0 {
            let taker_promo_sell =
                taker.side == OrderSide::Sell && self.escrow_touches_promo(&taker.escrow);
            let real_maker_id = if selected_quote_id.is_some() {
                None
            } else {
                self.find_best_maker(
                    &taker.sku,
                    opposite_side,
                    &taker.owner_id,
                    price_limit,
                    taker_promo_sell,
                )
            };
            let real_price = real_maker_id
                .as_deref()
                .and_then(|id| self.market.orders.get(id))
                .and_then(|order| order.price_cents);
            let derived_candidate = self
                .best_derived_maker_quote_from_levels(
                    &taker.sku,
                    opposite_side,
                    &derived_levels,
                    &taker.owner_id,
                    price_limit,
                    taker_promo_sell,
                )
                .and_then(|quote| {
                    derived_levels
                        .iter()
                        .position(|level| level.quote_id == quote.quote_id)
                        .map(|index| (index, quote))
                });
            let choose_derived = match (real_price, &derived_candidate) {
                (None, Some(_)) => true,
                (None, None) => break,
                (Some(_), None) => false,
                (Some(real), Some((_, quote))) => match opposite_side {
                    OrderSide::Sell => quote.price_cents < real,
                    OrderSide::Buy => quote.price_cents > real,
                },
            };
            if choose_derived {
                let Some((index, quote)) = derived_candidate else {
                    break;
                };
                let fill_qty = taker.remaining_qty.min(quote.remaining_qty);
                if fill_qty == 0 {
                    break;
                }
                let Some(trade) =
                    self.settle_derived_quote_fill(taker, &quote, fill_qty, now_ms)?
                else {
                    break;
                };
                if let Some(level) = derived_levels.get_mut(index) {
                    level.remaining_qty = level.remaining_qty.saturating_sub(fill_qty);
                }
                pending_fills.push(crate::market::liquidity::PendingLiquidityFill {
                    desk_actor: quote.owner_id.clone(),
                    sku: quote.sku.clone(),
                    side: quote.side,
                    qty: fill_qty,
                });
                trades.push(trade);
                continue;
            }
            let Some(maker_id) = real_maker_id else {
                break;
            };
            if !self.fill_against_maker(taker, &maker_id, now_ms, &mut trades)? {
                break;
            }
        }
        self.apply_liquidity_fill_batch(&pending_fills);
        Ok(trades)
    }
}
