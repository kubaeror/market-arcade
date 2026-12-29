//! Ladder orders: 2–10 child limit orders with individual escrow, equal /
//! linear / exponential / manual quantity distributions, preview and cancel.

use crate::error::WorldError;
use crate::market::book::{ladder_view, order_view};
use crate::market::ladder_parse::{ParsedLadder, parse_ladder_request, step_request};
use crate::market::requests::LadderRequest;
use crate::market::state::{Ladder, OrderSide};
use crate::market::views::{
    CancelLadderOutcome, LadderPreview, LadderStepPreview, OrderView, PlaceLadderOutcome,
};
use domain::enums::TradePlatform;

fn step_instance_ids(parsed: &ParsedLadder, qty: u64, cursor: &mut usize) -> Option<Vec<String>> {
    match (&parsed.instance_ids, parsed.side, parsed.stackable) {
        (Some(ids), OrderSide::Sell, false) => {
            let qty_usize = usize::try_from(qty).unwrap_or(0);
            let end = cursor.saturating_add(qty_usize).min(ids.len());
            let slice = ids.get(*cursor..end).map(<[String]>::to_vec);
            *cursor = end;
            slice
        }
        _ => None,
    }
}

impl crate::world::World {
    /// Simulates ladder creation sequentially on a cloned world: each child's
    /// preview sees the book, cash, items and resting orders produced by the
    /// earlier children, then executes that child on the clone so later
    /// previews reflect remaining liquidity/price improvement. For buy
    /// ladders the clone is funded so preview still reports totals even when
    /// the caller lacks cash; creation separately validates the same total.
    fn simulate_ladder_children(
        &self,
        owner_id: &str,
        parsed: &ParsedLadder,
    ) -> Result<LadderPreview, WorldError> {
        let mut simulation = self.clone();
        if parsed.side == OrderSide::Buy {
            let total_notional = parsed.prices.iter().zip(parsed.quantities.iter()).fold(
                0i64,
                |acc, (price, qty)| {
                    acc.saturating_add(
                        price.saturating_mul(i64::try_from(*qty).unwrap_or(i64::MAX)),
                    )
                },
            );
            let target = total_notional.saturating_add(1_000_000);
            if simulation.profile(owner_id).is_some() {
                if let Some(profile) = simulation.profile_mut(owner_id) {
                    profile.balances.market_cents = profile.balances.market_cents.max(target);
                }
            } else {
                let current = simulation.actor_cash(owner_id);
                if target > current {
                    simulation.adjust_actor_cash(owner_id, target.saturating_sub(current));
                }
            }
        }
        let mut children = Vec::with_capacity(parsed.prices.len());
        let mut total_gross_cents = 0i64;
        let mut total_fee_cents = 0i64;
        let mut total_escrow_required_cents = 0i64;
        let mut cursor = 0usize;
        for (index, price) in parsed.prices.iter().copied().enumerate() {
            let qty = parsed.quantities[index];
            let instance_ids = step_instance_ids(parsed, qty, &mut cursor);
            let req = step_request(parsed, index, qty, instance_ids);
            let preview = simulation.preview_order(owner_id, &req)?;
            let gross = price.saturating_mul(i64::try_from(qty).unwrap_or(i64::MAX));
            total_gross_cents = total_gross_cents.saturating_add(gross);
            total_fee_cents = total_fee_cents.saturating_add(preview.fee_cents);
            total_escrow_required_cents =
                total_escrow_required_cents.saturating_add(preview.escrow_required_cents);
            children.push(LadderStepPreview {
                index,
                price_cents: price,
                qty,
                gross_cents: gross,
                immediate_fill_qty: preview.immediate_fill_qty,
                fee_cents: preview.fee_cents,
                escrow_required_cents: preview.escrow_required_cents,
            });
            let _ = simulation.place_order(owner_id, &req, self.world_time_ms)?;
        }
        Ok(LadderPreview {
            side: parsed.side,
            sku: parsed.sku.clone(),
            total_qty: parsed.total_qty,
            steps: parsed.steps,
            distribution: parsed.distribution,
            children,
            total_gross_cents,
            total_fee_cents,
            total_escrow_required_cents,
            total_escrow_required_units: if parsed.side == OrderSide::Sell {
                parsed.total_qty
            } else {
                0
            },
        })
    }

    /// Previews every ladder child sequentially against the evolving book and
    /// aggregates total notional, actual per-child fees and required escrow.
    ///
    /// # Errors
    ///
    /// Returns validation errors for bad ladder shape, SKU, sell items, order
    /// limits or child validation errors.
    pub fn preview_ladder(
        &self,
        owner_id: &str,
        request: &LadderRequest,
    ) -> Result<LadderPreview, WorldError> {
        let parsed = parse_ladder_request(self, request)?;
        if parsed.side == OrderSide::Sell {
            self.plan_sell_for(
                TradePlatform::Market,
                owner_id,
                &parsed.sku,
                parsed.stackable,
                parsed.total_qty,
                parsed.instance_ids.as_deref(),
            )?;
        }
        self.simulate_ladder_children(owner_id, &parsed)
    }

    fn validate_ladder_resources(
        &self,
        owner_id: &str,
        parsed: &ParsedLadder,
    ) -> Result<(), WorldError> {
        let max_pending = self.rules.max_pending_orders.max(1);
        if self
            .open_order_count(owner_id)
            .saturating_add(u64::from(parsed.steps))
            > max_pending
        {
            return Err(WorldError::OrderLimit { max: max_pending });
        }
        if parsed.side == OrderSide::Sell {
            self.plan_sell_for(
                TradePlatform::Market,
                owner_id,
                &parsed.sku,
                parsed.stackable,
                parsed.total_qty,
                parsed.instance_ids.as_deref(),
            )?;
        }
        Ok(())
    }

    fn allocate_ladder_id(&mut self) -> String {
        loop {
            let serial = self.market.next_ladder_serial;
            self.market.next_ladder_serial = serial.saturating_add(1);
            let candidate = format!("lad_{serial:08}");
            if !self.market.ladders.contains_key(&candidate) {
                return candidate;
            }
        }
    }

    /// Creates a ladder atomically: validates total resources, places each
    /// child as an ordinary limit order with its own escrow, and tags children.
    ///
    /// # Errors
    ///
    /// Returns structured ladder/funds/items/order-limit errors; the world is
    /// left unchanged on failure.
    pub fn create_ladder(
        &mut self,
        owner_id: &str,
        request: &LadderRequest,
        now_ms: i64,
    ) -> Result<PlaceLadderOutcome, WorldError> {
        if owner_id.trim().is_empty() {
            return Err(WorldError::InvalidQty(
                "owner id must not be empty".to_string(),
            ));
        }
        self.ensure_actor_can_act(owner_id)?;
        let parsed = parse_ladder_request(self, request)?;
        self.validate_ladder_resources(owner_id, &parsed)?;
        let preview = self.simulate_ladder_children(owner_id, &parsed)?;
        if parsed.side == OrderSide::Buy {
            let available = self.owner_available_cash(owner_id);
            if available < preview.total_escrow_required_cents {
                return Err(WorldError::InsufficientFunds {
                    required_cents: preview.total_escrow_required_cents,
                    available_cents: available,
                });
            }
        }
        let ladder_id = self.allocate_ladder_id();
        let backup = self.clone();
        let mut child_order_ids = Vec::with_capacity(parsed.quantities.len());
        let mut orders: Vec<OrderView> = Vec::with_capacity(parsed.quantities.len());
        let mut trades = Vec::new();
        let mut cursor = 0usize;
        for index in 0..parsed.prices.len() {
            let qty = parsed.quantities[index];
            let instance_ids = step_instance_ids(&parsed, qty, &mut cursor);
            let req = step_request(&parsed, index, qty, instance_ids);
            let outcome = match self.place_order(owner_id, &req, now_ms) {
                Ok(outcome) => outcome,
                Err(err) => {
                    *self = backup;
                    return Err(err);
                }
            };
            trades.extend(outcome.trades);
            child_order_ids.push(outcome.order.id.clone());
            if let Some(stored) = self.market.orders.get_mut(&outcome.order.id) {
                stored.ladder_id = Some(ladder_id.clone());
                orders.push(order_view(stored));
            } else {
                orders.push(outcome.order);
            }
        }
        let ladder = Ladder {
            id: ladder_id.clone(),
            owner_id: owner_id.to_string(),
            sku: parsed.sku.clone(),
            side: parsed.side,
            total_qty: parsed.total_qty,
            start_price_cents: parsed.prices.first().copied().unwrap_or(0),
            end_price_cents: parsed.prices.last().copied().unwrap_or(0),
            steps: parsed.steps,
            distribution: parsed.distribution,
            child_order_ids,
            created_at_ms: self.world_time_ms,
            cancelled: false,
            cancelled_at_ms: None,
        };
        self.market.ladders.insert(ladder_id, ladder.clone());
        self.revision = self.revision.saturating_add(1);
        Ok(PlaceLadderOutcome {
            ladder: ladder_view(&self.market, &ladder),
            orders,
            trades,
        })
    }

    /// Cancels all open children of a ladder (idempotent once cancelled).
    ///
    /// # Errors
    ///
    /// Returns [`WorldError::LadderNotFound`] for unknown/foreign ladders.
    pub fn cancel_ladder(
        &mut self,
        owner_id: &str,
        ladder_id: &str,
        now_ms: i64,
    ) -> Result<CancelLadderOutcome, WorldError> {
        self.ensure_actor_can_act(owner_id)?;
        self.cancel_ladder_internal(owner_id, ladder_id, now_ms)
    }

    /// Cancels all open children of a ladder without the public inactivity
    /// guard (used by internal cleanup/lifecycle cancellation paths).
    pub(crate) fn cancel_ladder_internal(
        &mut self,
        owner_id: &str,
        ladder_id: &str,
        now_ms: i64,
    ) -> Result<CancelLadderOutcome, WorldError> {
        let Some(ladder) = self.market.ladders.get(ladder_id).cloned() else {
            return Err(WorldError::LadderNotFound);
        };
        if ladder.owner_id != owner_id {
            return Err(WorldError::LadderNotFound);
        }
        if ladder.cancelled {
            return Ok(CancelLadderOutcome {
                ladder: ladder_view(&self.market, &ladder),
                cancelled_orders: 0,
                released_cents: 0,
                released_units: 0,
            });
        }
        let mut cancelled_orders = 0u64;
        let mut released_cents = 0i64;
        let mut released_units = 0u64;
        for child_id in &ladder.child_order_ids {
            let is_open = self
                .market
                .orders
                .get(child_id)
                .is_some_and(|order| order.status.is_open());
            if !is_open {
                continue;
            }
            if let Ok(outcome) = self.cancel_order_internal(owner_id, child_id, now_ms, true, true)
            {
                cancelled_orders = cancelled_orders.saturating_add(1);
                released_cents = released_cents.saturating_add(outcome.released_cents);
                released_units = released_units.saturating_add(outcome.released_units);
            }
        }
        let updated = if let Some(stored) = self.market.ladders.get_mut(ladder_id) {
            stored.cancelled = true;
            stored.cancelled_at_ms = Some(self.world_time_ms);
            stored.clone()
        } else {
            return Err(WorldError::LadderNotFound);
        };
        self.revision = self.revision.saturating_add(1);
        Ok(CancelLadderOutcome {
            ladder: ladder_view(&self.market, &updated),
            cancelled_orders,
            released_cents,
            released_units,
        })
    }
}
