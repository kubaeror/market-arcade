//! Finalization of matched incoming orders into resting limit/iceberg orders
//! or terminal IOC history records.

use crate::error::WorldError;
use crate::market::book::iceberg_view;
use crate::market::matching::split_escrow_for_qty;
use crate::market::orders::taker::TakerState;
use crate::market::requests::RequestOrderKind;
use crate::market::state::{
    Iceberg, IcebergStatus, Order, OrderEscrow, OrderKind, OrderSide, OrderStatus,
};
use crate::market::views::IcebergView;

impl crate::world::World {
    pub(crate) fn finalize_taker(
        &mut self,
        mut taker: TakerState,
        now_ms: i64,
    ) -> Result<(Order, Option<IcebergView>), WorldError> {
        match taker.kind {
            RequestOrderKind::Iceberg => {
                let (order, group) = self.finalize_iceberg(taker, now_ms)?;
                Ok((order, Some(iceberg_view(&group))))
            }
            RequestOrderKind::Limit => Ok((self.finalize_limit(taker, now_ms)?, None)),
            RequestOrderKind::Pegged => {
                let offset = taker.peg_offset_bps.unwrap_or(0);
                let order = self.finalize_limit(taker, now_ms)?;
                if order.status.is_open() {
                    self.market.set_peg_meta(
                        &order.id,
                        crate::market::state::PegMeta { offset_bps: offset },
                    );
                }
                Ok((order, None))
            }
            RequestOrderKind::Market => Ok((self.finalize_market(&mut taker), None)),
            RequestOrderKind::Stop
            | RequestOrderKind::StopLimit
            | RequestOrderKind::TrailingStop => Err(WorldError::InvalidOrderKind(
                "advanced order must be placed off-book".to_string(),
            )),
        }
    }

    #[allow(clippy::too_many_lines)]
    fn finalize_iceberg(
        &mut self,
        taker: TakerState,
        now_ms: i64,
    ) -> Result<(Order, Iceberg), WorldError> {
        let world_time = self.world_time_ms;
        let group_id = taker
            .iceberg_id
            .clone()
            .ok_or_else(|| WorldError::InvalidIceberg("missing iceberg id".to_string()))?;
        let price = taker.price_cents.unwrap_or(0);
        let tip_qty = taker.tip_qty.unwrap_or(1);
        if taker.remaining_qty > 0 {
            let tip_now = tip_qty.min(taker.remaining_qty);
            let hidden_qty = taker.remaining_qty - tip_now;
            let (child_escrow, hidden_escrow) =
                self.split_iceberg_initial_escrow(&taker, tip_now, hidden_qty, price, now_ms)?;
            let seq = self.market.allocate_seq();
            let order = Order {
                id: taker.order_id.clone(),
                owner_id: taker.owner_id.clone(),
                sku: taker.sku.clone(),
                side: taker.side,
                kind: OrderKind::Limit,
                price_cents: Some(price),
                qty: taker.filled_qty.saturating_add(tip_now),
                remaining_qty: tip_now,
                filled_qty: taker.filled_qty,
                filled_notional_cents: taker.filled_notional_cents,
                status: if taker.filled_qty > 0 {
                    OrderStatus::PartiallyFilled
                } else {
                    OrderStatus::Open
                },
                created_at_ms: world_time,
                updated_at_ms: world_time,
                seq,
                ladder_id: None,
                iceberg_id: Some(group_id.clone()),
                escrow: child_escrow,
                budget_charged_cents: 0,
                budget_week: 0,
            };
            self.insert_market_order(order.clone());
            let group = Iceberg {
                id: group_id.clone(),
                owner_id: taker.owner_id,
                sku: taker.sku,
                side: taker.side,
                price_cents: price,
                tip_qty,
                total_qty: taker.qty,
                filled_qty: taker.filled_qty,
                hidden_qty,
                current_order_id: Some(taker.order_id),
                status: IcebergStatus::Open,
                created_at_ms: world_time,
                cancelled_at_ms: None,
                hidden_escrow,
            };
            self.market.icebergs.insert(group_id, group.clone());
            Ok((order, group))
        } else {
            let order = Order {
                id: taker.order_id.clone(),
                owner_id: taker.owner_id.clone(),
                sku: taker.sku.clone(),
                side: taker.side,
                kind: OrderKind::Limit,
                price_cents: Some(price),
                qty: taker.qty,
                remaining_qty: 0,
                filled_qty: taker.filled_qty,
                filled_notional_cents: taker.filled_notional_cents,
                status: OrderStatus::Filled,
                created_at_ms: world_time,
                updated_at_ms: world_time,
                seq: 0,
                ladder_id: None,
                iceberg_id: Some(group_id.clone()),
                escrow: OrderEscrow::default(),
                budget_charged_cents: 0,
                budget_week: 0,
            };
            self.insert_market_order(order.clone());
            let group = Iceberg {
                id: group_id.clone(),
                owner_id: taker.owner_id,
                sku: taker.sku,
                side: taker.side,
                price_cents: price,
                tip_qty,
                total_qty: taker.qty,
                filled_qty: taker.qty,
                hidden_qty: 0,
                current_order_id: None,
                status: IcebergStatus::Filled,
                created_at_ms: world_time,
                cancelled_at_ms: None,
                hidden_escrow: OrderEscrow::default(),
            };
            self.market.icebergs.insert(group_id, group.clone());
            Ok((order, group))
        }
    }

    fn split_iceberg_initial_escrow(
        &mut self,
        taker: &TakerState,
        tip_now: u64,
        hidden_qty: u64,
        price: i64,
        now_ms: i64,
    ) -> Result<(OrderEscrow, OrderEscrow), WorldError> {
        if taker.side == OrderSide::Buy {
            let total_escrow =
                price.saturating_mul(i64::try_from(taker.remaining_qty).unwrap_or(i64::MAX));
            self.lock_cash_escrow(
                &taker.owner_id,
                total_escrow,
                Some(taker.order_id.clone()),
                "Iceberg buy escrow",
                now_ms,
            )?;
            let child = OrderEscrow {
                cash_cents: price.saturating_mul(i64::try_from(tip_now).unwrap_or(i64::MAX)),
                ..OrderEscrow::default()
            };
            let hidden = OrderEscrow {
                cash_cents: price.saturating_mul(i64::try_from(hidden_qty).unwrap_or(i64::MAX)),
                ..OrderEscrow::default()
            };
            Ok((child, hidden))
        } else {
            let mut escrow = taker.escrow.clone();
            let child = split_escrow_for_qty(&mut escrow, OrderSide::Sell, tip_now, price)?;
            Ok((child, escrow))
        }
    }

    fn finalize_limit(&mut self, taker: TakerState, now_ms: i64) -> Result<Order, WorldError> {
        let world_time = self.world_time_ms;
        let price = taker.price_cents.unwrap_or(0);
        if taker.remaining_qty > 0 {
            let escrow = if taker.side == OrderSide::Buy {
                let escrow_cents =
                    price.saturating_mul(i64::try_from(taker.remaining_qty).unwrap_or(i64::MAX));
                self.lock_cash_escrow(
                    &taker.owner_id,
                    escrow_cents,
                    Some(taker.order_id.clone()),
                    "Limit buy escrow",
                    now_ms,
                )?;
                OrderEscrow {
                    cash_cents: escrow_cents,
                    ..OrderEscrow::default()
                }
            } else {
                taker.escrow
            };
            let seq = self.market.allocate_seq();
            let order = Order {
                id: taker.order_id.clone(),
                owner_id: taker.owner_id,
                sku: taker.sku,
                side: taker.side,
                kind: OrderKind::Limit,
                price_cents: Some(price),
                qty: taker.qty,
                remaining_qty: taker.remaining_qty,
                filled_qty: taker.filled_qty,
                filled_notional_cents: taker.filled_notional_cents,
                status: if taker.filled_qty > 0 {
                    OrderStatus::PartiallyFilled
                } else {
                    OrderStatus::Open
                },
                created_at_ms: world_time,
                updated_at_ms: world_time,
                seq,
                ladder_id: None,
                iceberg_id: None,
                escrow,
                budget_charged_cents: 0,
                budget_week: 0,
            };
            self.insert_market_order(order.clone());
            Ok(order)
        } else {
            let order = Order {
                id: taker.order_id.clone(),
                owner_id: taker.owner_id,
                sku: taker.sku,
                side: taker.side,
                kind: OrderKind::Limit,
                price_cents: Some(price),
                qty: taker.qty,
                remaining_qty: 0,
                filled_qty: taker.filled_qty,
                filled_notional_cents: taker.filled_notional_cents,
                status: OrderStatus::Filled,
                created_at_ms: world_time,
                updated_at_ms: world_time,
                seq: 0,
                ladder_id: None,
                iceberg_id: None,
                escrow: OrderEscrow::default(),
                budget_charged_cents: 0,
                budget_week: 0,
            };
            self.insert_market_order(order.clone());
            Ok(order)
        }
    }

    fn finalize_market(&mut self, taker: &mut TakerState) -> Order {
        if taker.side == OrderSide::Sell && taker.remaining_qty > 0 {
            self.release_sell_escrow_units(&taker.owner_id, &mut taker.escrow);
        }
        let world_time = self.world_time_ms;
        let order = Order {
            id: taker.order_id.clone(),
            owner_id: taker.owner_id.clone(),
            sku: taker.sku.clone(),
            side: taker.side,
            kind: OrderKind::Market,
            price_cents: None,
            qty: taker.qty,
            remaining_qty: 0,
            filled_qty: taker.filled_qty,
            filled_notional_cents: taker.filled_notional_cents,
            status: if taker.remaining_qty == 0 {
                OrderStatus::Filled
            } else {
                OrderStatus::Cancelled
            },
            created_at_ms: world_time,
            updated_at_ms: world_time,
            seq: 0,
            ladder_id: None,
            iceberg_id: None,
            escrow: OrderEscrow::default(),
            budget_charged_cents: 0,
            budget_week: 0,
        };
        self.insert_market_order(order.clone());
        order
    }
}
