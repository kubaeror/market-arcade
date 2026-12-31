//! Iceberg group helpers: id allocation and full-group cancellation.

use crate::error::WorldError;
use crate::market::book::{iceberg_view, order_view};
use crate::market::state::{IcebergStatus, OrderEscrow, OrderStatus};
use crate::market::views::CancelOrderOutcome;

impl crate::world::World {
    /// Allocates a fresh iceberg group id.
    pub(crate) fn allocate_iceberg_id(&mut self) -> String {
        loop {
            let serial = self.market.next_iceberg_serial;
            self.market.next_iceberg_serial = serial.saturating_add(1);
            let candidate = format!("ice_{serial:08}");
            if !self.market.icebergs.contains_key(&candidate) {
                return candidate;
            }
        }
    }

    /// Cancels an entire iceberg group, releasing the visible tip escrow and
    /// the hidden reserve back to the owner.
    ///
    /// # Errors
    ///
    /// Returns [`WorldError::OrderNotFound`] for unknown/foreign groups or
    /// [`WorldError::OrderNotOpen`] when the group is already terminal.
    pub fn cancel_iceberg_group(
        &mut self,
        owner_id: &str,
        iceberg_id: &str,
        target_order_id: Option<&str>,
        now_ms: i64,
    ) -> Result<CancelOrderOutcome, WorldError> {
        self.cancel_iceberg_group_internal(
            owner_id,
            iceberg_id,
            target_order_id,
            now_ms,
            true,
            false,
        )
    }

    /// Internal iceberg-group cancellation with optional revision/accounting
    /// side effects for deferred tick sweeps.
    ///
    /// `bump_revision` increments the world revision exactly once; deferred
    /// batch/tick sweeps pass `false` to keep revision-neutral. `refresh_accounting`
    /// prunes terminal order history and refreshes bot accounting for `owner_id`;
    /// deferred sweeps pass `false` and instead run
    /// [`Self::finish_deferred_cancellations`] once per batch so cleanup and
    /// accounting refresh happen once per affected owner.
    #[allow(clippy::too_many_arguments, clippy::too_many_lines)]
    pub(crate) fn cancel_iceberg_group_internal(
        &mut self,
        owner_id: &str,
        iceberg_id: &str,
        target_order_id: Option<&str>,
        now_ms: i64,
        bump_revision: bool,
        refresh_accounting: bool,
    ) -> Result<CancelOrderOutcome, WorldError> {
        let Some(group) = self.market.icebergs.get(iceberg_id).cloned() else {
            return Err(WorldError::OrderNotFound);
        };
        if group.owner_id != owner_id {
            return Err(WorldError::OrderNotFound);
        }
        if group.status != IcebergStatus::Open {
            return Err(WorldError::OrderNotOpen);
        }
        let active_order_id = target_order_id
            .map(str::to_string)
            .or_else(|| group.current_order_id.clone());
        let active_before = active_order_id
            .as_deref()
            .and_then(|id| self.market.orders.get(id).cloned());
        let mut combined = group.hidden_escrow.clone();
        if let Some(active_id) = &active_order_id
            && let Some(active) = self.market.orders.get(active_id)
        {
            combined.cash_cents = combined.cash_cents.saturating_add(active.escrow.cash_cents);
            combined
                .instance_ids
                .extend(active.escrow.instance_ids.iter().cloned());
            combined
                .stack_lots
                .extend(active.escrow.stack_lots.iter().cloned());
        }
        let mut released_cents = 0i64;
        if combined.cash_cents > 0 {
            released_cents = combined.cash_cents;
            self.release_cash_escrow(
                owner_id,
                combined.cash_cents,
                Some(group.id.clone()),
                "Iceberg cancelled",
                now_ms,
            );
            combined.cash_cents = 0;
        }
        let released_units = self.release_sell_escrow_units(owner_id, &mut combined);
        if let Some(active_id) = &active_order_id
            && let Some(active) = self.market.orders.get_mut(active_id)
        {
            active.status = OrderStatus::Cancelled;
            active.remaining_qty = 0;
            active.updated_at_ms = self.world_time_ms;
            active.escrow = OrderEscrow::default();
        }
        if let Some(before) = &active_before {
            self.market.sync_order_index(before);
        }
        if let Some(stored) = self.market.icebergs.get_mut(iceberg_id) {
            stored.status = IcebergStatus::Cancelled;
            stored.cancelled_at_ms = Some(self.world_time_ms);
            stored.hidden_qty = 0;
            stored.current_order_id = None;
            stored.hidden_escrow = OrderEscrow::default();
        }
        let group_snapshot = self
            .market
            .icebergs
            .get(iceberg_id)
            .cloned()
            .unwrap_or_else(|| group.clone());
        let view = active_order_id
            .as_deref()
            .and_then(|id| self.market.orders.get(id))
            .map(order_view)
            .or_else(|| {
                let synthetic = crate::market::state::Order {
                    id: active_order_id.clone().unwrap_or_else(|| group.id.clone()),
                    owner_id: group.owner_id.clone(),
                    sku: group.sku.clone(),
                    side: group.side,
                    kind: crate::market::state::OrderKind::Limit,
                    price_cents: Some(group.price_cents),
                    qty: group.total_qty,
                    remaining_qty: 0,
                    filled_qty: group.filled_qty,
                    filled_notional_cents: 0,
                    status: OrderStatus::Cancelled,
                    created_at_ms: group.created_at_ms,
                    updated_at_ms: self.world_time_ms,
                    seq: 0,
                    ladder_id: None,
                    iceberg_id: Some(group.id.clone()),
                    escrow: OrderEscrow::default(),
                    budget_charged_cents: 0,
                    budget_week: 0,
                };
                Some(order_view(&synthetic))
            })
            .ok_or(WorldError::OrderNotFound)?;
        if refresh_accounting {
            self.prune_terminal_orders();
            self.refresh_agent_accounting_if_bot(owner_id);
        }
        if bump_revision {
            self.revision = self.revision.saturating_add(1);
        }
        Ok(CancelOrderOutcome {
            order: view,
            cancelled: true,
            released_cents,
            released_units,
            iceberg: Some(iceberg_view(&group_snapshot)),
        })
    }
}
