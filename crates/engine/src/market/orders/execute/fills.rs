use crate::error::WorldError;
use crate::market::matching::{consume_sell_escrow, on_iceberg_child_filled, order_add_fill};
use crate::market::orders::taker::TakerState;
use crate::market::requests::RequestOrderKind;
use crate::market::settlement::FillParams;
use crate::market::state::{OrderEscrow, OrderKind, OrderSide, OrderStatus};
use crate::market::views::TradeView;

use super::validate::validate_owner_actor;

impl crate::world::World {
    /// Executes one targeted auto-buy fill against a specific resting sell
    /// limit order using the standard matching/settlement pipeline. All
    /// validation happens before any mutation so failures are atomic.
    #[allow(clippy::too_many_lines)]
    pub(crate) fn execute_auto_buy_fill_internal(
        &mut self,
        request: &crate::auto_buy::AutoBuyFillRequest,
    ) -> Result<TradeView, WorldError> {
        validate_owner_actor(self, &request.buyer_id)?;
        if request.qty == 0 {
            return Err(WorldError::InvalidQty(
                "auto-buy quantity must be positive".to_string(),
            ));
        }
        let maker = self
            .market
            .orders
            .get(&request.maker_order_id)
            .cloned()
            .ok_or(WorldError::OrderNotFound)?;
        self.ensure_sku_tradable(&maker.sku)?;
        if maker.side != OrderSide::Sell
            || maker.kind != OrderKind::Limit
            || !maker.status.is_open()
            || maker.remaining_qty < request.qty
        {
            return Err(WorldError::NoLiquidity);
        }
        if maker.owner_id == request.buyer_id {
            return Err(WorldError::SelfMatch);
        }
        let Some(price) = maker.price_cents else {
            return Err(WorldError::InvalidPrice(
                "resting ask is missing a price".to_string(),
            ));
        };
        if price <= 0 || price > request.max_price_cents {
            return Err(WorldError::InvalidPrice(
                "resting ask exceeds the auto-buy price limit".to_string(),
            ));
        }
        let gross_cents = price
            .checked_mul(i64::try_from(request.qty).unwrap_or(i64::MAX))
            .ok_or_else(|| WorldError::InvalidPrice("fill notional overflow".to_string()))?;
        if self.owner_available_cash(&request.buyer_id) < gross_cents {
            return Err(WorldError::InsufficientFunds {
                required_cents: gross_cents,
                available_cents: self.owner_available_cash(&request.buyer_id),
            });
        }
        // Pre-validate escrowed units so settlement cannot fail mid-way.
        if maker.escrow.instance_ids.is_empty() {
            let lot_units: u64 = maker.escrow.stack_lots.iter().map(|lot| lot.qty).sum();
            if lot_units < request.qty {
                return Err(WorldError::InsufficientItems {
                    sku: maker.sku.clone(),
                    requested: request.qty,
                    available: lot_units,
                });
            }
        } else {
            let needed =
                usize::try_from(request.qty).map_err(|_| WorldError::InsufficientItems {
                    sku: maker.sku.clone(),
                    requested: request.qty,
                    available: u64::try_from(maker.escrow.instance_ids.len()).unwrap_or(0),
                })?;
            if maker.escrow.instance_ids.len() < needed {
                return Err(WorldError::InsufficientItems {
                    sku: maker.sku.clone(),
                    requested: request.qty,
                    available: u64::try_from(maker.escrow.instance_ids.len()).unwrap_or(0),
                });
            }
            for id in maker.escrow.instance_ids.iter().take(needed) {
                let Some(instance) = self.inventory.instances.get(id) else {
                    return Err(WorldError::InsufficientItems {
                        sku: maker.sku.clone(),
                        requested: request.qty,
                        available: 0,
                    });
                };
                if instance.sku != maker.sku
                    || instance.owner_id != maker.owner_id
                    || instance.escrow_order_id.is_none()
                {
                    return Err(WorldError::InsufficientItems {
                        sku: maker.sku.clone(),
                        requested: request.qty,
                        available: 0,
                    });
                }
            }
        }
        if !self.market.seeds.contains_key(&maker.sku) {
            return Err(WorldError::InvalidSku(maker.sku.clone()));
        }
        let order_id = self.allocate_order_id();
        let mut taker = TakerState {
            order_id: order_id.clone(),
            owner_id: request.buyer_id.clone(),
            sku: maker.sku.clone(),
            side: OrderSide::Buy,
            kind: RequestOrderKind::Market,
            price_cents: None,
            qty: request.qty,
            tip_qty: None,
            iceberg_id: None,
            remaining_qty: request.qty,
            filled_qty: 0,
            filled_notional_cents: 0,
            escrow: OrderEscrow::default(),
            peg_offset_bps: None,
        };
        let mut trades = Vec::new();
        let filled = self.fill_against_maker(
            &mut taker,
            &request.maker_order_id,
            request.now_ms,
            &mut trades,
        )?;
        if !filled {
            return Err(WorldError::NoLiquidity);
        }
        let (order, _) = self.finalize_taker(taker, request.now_ms)?;
        self.prune_terminal_orders();
        let trade = trades.into_iter().next().ok_or(WorldError::NoLiquidity)?;
        debug_assert_eq!(order.id, order_id);
        debug_assert_eq!(order.status, OrderStatus::Filled);
        if trade.buyer_id == crate::market::MARKET_MAKER_ACTOR_ID
            || trade.seller_id == crate::market::MARKET_MAKER_ACTOR_ID
        {
            self.market_maker_after_trade(request.now_ms);
        }
        self.refresh_agent_accounting_if_bot(&trade.buyer_id);
        self.refresh_agent_accounting_if_bot(&trade.seller_id);
        Ok(trade)
    }

    #[allow(clippy::too_many_lines)]
    pub(super) fn fill_against_maker(
        &mut self,
        taker: &mut TakerState,
        maker_id: &str,
        now_ms: i64,
        trades: &mut Vec<TradeView>,
    ) -> Result<bool, WorldError> {
        let Some(maker_snapshot) = self.market.orders.get(maker_id).cloned() else {
            return Ok(false);
        };
        let Some(price) = maker_snapshot.price_cents else {
            return Ok(false);
        };
        let fill_qty = taker.remaining_qty.min(maker_snapshot.remaining_qty);
        if fill_qty == 0 {
            return Ok(false);
        }
        let Some(gross_cents) = price.checked_mul(i64::try_from(fill_qty).unwrap_or(i64::MAX))
        else {
            return Err(WorldError::InvalidPrice(
                "fill notional overflow".to_string(),
            ));
        };
        let maker_buy = maker_snapshot.side == OrderSide::Buy;
        let (buyer_id_pre, seller_id_pre) = if maker_buy {
            (maker_snapshot.owner_id.clone(), taker.owner_id.clone())
        } else {
            (taker.owner_id.clone(), maker_snapshot.owner_id.clone())
        };
        let (buyer_fee_pre, _seller_fee_pre, _rebate_pre) =
            self.compute_market_fill_fees(gross_cents, taker.side, &seller_id_pre);
        let required_pre = if maker_buy {
            buyer_fee_pre
        } else {
            gross_cents.saturating_add(buyer_fee_pre)
        };
        let available_pre = self.owner_available_cash(&buyer_id_pre);
        if available_pre < required_pre {
            return Err(WorldError::InsufficientFunds {
                required_cents: required_pre,
                available_cents: available_pre,
            });
        }
        if maker_buy && maker_snapshot.escrow.cash_cents < gross_cents {
            return Err(WorldError::InsufficientFunds {
                required_cents: gross_cents,
                available_cents: maker_snapshot.escrow.cash_cents,
            });
        }
        let sold_units = if maker_buy {
            consume_sell_escrow(&mut taker.escrow, fill_qty)?
        } else {
            let Some(maker_mut) = self.market.orders.get_mut(maker_id) else {
                return Ok(false);
            };
            consume_sell_escrow(&mut maker_mut.escrow, fill_qty)?
        };
        if maker_buy && let Some(maker_mut) = self.market.orders.get_mut(maker_id) {
            maker_mut.escrow.cash_cents = maker_mut
                .escrow
                .cash_cents
                .saturating_sub(gross_cents)
                .max(0);
        }
        let maker_after = if let Some(maker_mut) = self.market.orders.get_mut(maker_id) {
            order_add_fill(maker_mut, fill_qty, price, self.world_time_ms);
            maker_mut.clone()
        } else {
            return Ok(false);
        };
        self.market.sync_order_index(&maker_snapshot);
        if let Some(maker_iceberg_id) = maker_after.iceberg_id.as_deref() {
            if let Some(group) = self.market.icebergs.get_mut(maker_iceberg_id) {
                group.filled_qty = group.filled_qty.saturating_add(fill_qty);
            }
            if maker_after.status == OrderStatus::Filled {
                on_iceberg_child_filled(&mut self.market, &maker_after, self.world_time_ms)?;
            }
        }
        let (buyer_id, seller_id) = if maker_buy {
            (maker_after.owner_id.clone(), taker.owner_id.clone())
        } else {
            (taker.owner_id.clone(), maker_after.owner_id.clone())
        };
        let mut related_ids = vec![taker.order_id.clone(), maker_id.to_string()];
        if let Some(iceberg) = &maker_after.iceberg_id {
            related_ids.push(iceberg.clone());
        }
        if let Some(iceberg) = &taker.iceberg_id {
            related_ids.push(iceberg.clone());
        }
        let trade = self.settle_fill_deferred(
            &FillParams {
                buyer_id: &buyer_id,
                seller_id: &seller_id,
                sku: &taker.sku,
                qty: fill_qty,
                unit_price_cents: price,
                gross_cents,
                side: taker.side,
                order_id: Some(&taker.order_id),
                maker_order_id: Some(maker_id),
                maker_buy,
                related_ids,
                now_ms,
                venue: domain::enums::Venue::Market,
            },
            sold_units,
        )?;
        trades.push(trade);
        taker.remaining_qty -= fill_qty;
        taker.filled_qty = taker.filled_qty.saturating_add(fill_qty);
        taker.filled_notional_cents = taker.filled_notional_cents.saturating_add(gross_cents);
        Ok(true)
    }
}
