//! Order cancellation and owner-wide cancellation (retirement hook).

use crate::error::WorldError;
use crate::market::state::{OrderEscrow, OrderSide, OrderStatus};
use crate::market::views::CancelOrderOutcome;

impl crate::world::World {
    /// Returns escrowed sell units to their owner when an IOC remainder is
    /// cancelled or an order is cancelled.
    pub(crate) fn release_sell_escrow_units(
        &mut self,
        owner_id: &str,
        escrow: &mut OrderEscrow,
    ) -> u64 {
        let mut released_units = 0u64;
        if !escrow.instance_ids.is_empty() {
            let ids = std::mem::take(&mut escrow.instance_ids);
            released_units =
                released_units.saturating_add(u64::try_from(ids.len()).unwrap_or(u64::MAX));
            self.set_instances_escrow(&ids, None);
        }
        if !escrow.stack_lots.is_empty() {
            let lots = std::mem::take(&mut escrow.stack_lots);
            released_units =
                released_units.saturating_add(lots.iter().map(|lot| lot.qty).sum::<u64>());
            self.return_stack_lots(owner_id, &lots, "order_cancel");
        }
        released_units
    }

    /// Cancels an open order owned by `owner_id`, releasing its remaining
    /// escrow (cash or items). Cancelling an iceberg tip cancels the whole
    /// iceberg group and returns the hidden reserve too.
    ///
    /// # Errors
    ///
    /// Returns [`WorldError::OrderNotFound`] for unknown/foreign orders or
    /// [`WorldError::OrderNotOpen`] for terminal orders.
    pub fn cancel_order(
        &mut self,
        owner_id: &str,
        order_id: &str,
        now_ms: i64,
    ) -> Result<CancelOrderOutcome, WorldError> {
        self.ensure_actor_can_act(owner_id)?;
        self.cancel_order_internal(owner_id, order_id, now_ms, true, true)
    }

    pub(crate) fn cancel_order_internal(
        &mut self,
        owner_id: &str,
        order_id: &str,
        now_ms: i64,
        bump_revision: bool,
        refresh_accounting: bool,
    ) -> Result<CancelOrderOutcome, WorldError> {
        let Some(order) = self.market.orders.get(order_id).cloned() else {
            return Err(WorldError::OrderNotFound);
        };
        if order.owner_id != owner_id {
            return Err(WorldError::OrderNotFound);
        }
        if !order.status.is_open() {
            return Err(WorldError::OrderNotOpen);
        }
        if let Some(iceberg_id) = order.iceberg_id.clone() {
            if !bump_revision {
                return Err(WorldError::OrderNotOpen);
            }
            return self.cancel_iceberg_group(owner_id, &iceberg_id, Some(order_id), now_ms);
        }
        let mut escrow = order.escrow.clone();
        let mut released_cents = 0i64;
        if escrow.cash_cents > 0 {
            let amount = escrow.cash_cents;
            self.release_cash_escrow(
                owner_id,
                amount,
                Some(order_id.to_string()),
                "Order cancelled",
                now_ms,
            );
            released_cents = released_cents.saturating_add(amount);
            escrow.cash_cents = 0;
        }
        let released_units = self.release_sell_escrow_units(owner_id, &mut escrow);
        let cancelled = if let Some(stored) = self.market.orders.get_mut(order_id) {
            stored.status = OrderStatus::Cancelled;
            stored.remaining_qty = 0;
            stored.updated_at_ms = self.world_time_ms;
            stored.escrow = OrderEscrow::default();
            stored.clone()
        } else {
            return Err(WorldError::OrderNotFound);
        };
        self.market.sync_order_index(&order);
        self.clear_advanced_order_on_cancel(order_id);
        if refresh_accounting {
            self.prune_terminal_orders();
        }
        if bump_revision {
            self.revision = self.revision.saturating_add(1);
        }
        if refresh_accounting {
            self.refresh_agent_accounting_if_bot(&order.owner_id);
        }
        Ok(CancelOrderOutcome {
            order: self.enriched_order_view(&cancelled),
            cancelled: true,
            released_cents,
            released_units,
            iceberg: None,
        })
    }

    /// Cancels open bot buy orders for `sku` priced above a newly active
    /// Vault promo sale quote, releasing their escrowed cash without bumping
    /// the world revision (safe during hydration seeding).
    pub(crate) fn cancel_bot_buy_orders_above_price(
        &mut self,
        sku: &str,
        max_price_cents: i64,
        now_ms: i64,
    ) {
        let mut ids: Vec<(String, String)> = Vec::new();
        if let Some(levels) = self.market.book_index.side_levels(sku, OrderSide::Buy) {
            for level in levels
                .range((
                    std::ops::Bound::Excluded(max_price_cents),
                    std::ops::Bound::Unbounded,
                ))
                .map(|(_, level)| level)
            {
                for queued in &level.orders {
                    let Some(order) = self.market.orders.get(&queued.order_id) else {
                        continue;
                    };
                    if order.status.is_open()
                        && order.iceberg_id.is_none()
                        && self.is_registered_bot_actor(&order.owner_id)
                    {
                        ids.push((order.owner_id.clone(), order.id.clone()));
                    }
                }
            }
        }
        ids.sort_by(|left, right| left.1.cmp(&right.1));
        let mut owners = std::collections::BTreeSet::new();
        for (owner_id, order_id) in ids {
            if self
                .cancel_order_internal(&owner_id, &order_id, now_ms, false, false)
                .is_ok()
            {
                owners.insert(owner_id);
            }
        }
        self.finish_deferred_cancellations(owners);
    }

    /// Completes a batch of revision-free cancellations: prunes terminal
    /// order history once and refreshes accounting once per affected bot.
    pub(crate) fn finish_deferred_cancellations(
        &mut self,
        owners: std::collections::BTreeSet<String>,
    ) {
        if owners.is_empty() {
            return;
        }
        self.prune_terminal_orders();
        for owner in owners {
            self.refresh_agent_accounting_if_bot(&owner);
        }
    }

    /// Tick sweep: cancels automated resting buy orders priced above the
    /// current cross-venue promo/retail cap on touched SKUs. A fast reference
    /// move can lower the Vault retail ask or activate a promo cap after an
    /// order rested; leaving that bid executable would create a Vault-ask ->
    /// automated-bid riskless loop.
    pub(crate) fn cancel_overpriced_automated_buy_orders_tick(&mut self, now_ms: i64) {
        let promo_index =
            (now_ms == self.world_time_ms).then(|| self.active_promo_discount_index_at(now_ms));
        let skus: Vec<String> = self.market.book_index.indexed_skus().cloned().collect();
        for sku in skus {
            self.cancel_overpriced_automated_buy_orders_core_with_index(
                &sku,
                now_ms,
                promo_index.as_ref(),
            );
        }
    }

    /// Whether `sku` has at least one open, non-iceberg automated order on
    /// `side`. Used to skip cross-venue pricing work when a cancel sweep has
    /// nothing it could cancel.
    fn has_open_automated_order_on_side(&self, sku: &str, side: OrderSide) -> bool {
        self.market
            .book_index
            .side_levels(sku, side)
            .is_some_and(|levels| {
                levels.values().any(|level| {
                    level.orders.iter().any(|queued| {
                        self.market
                            .orders
                            .get(&queued.order_id)
                            .is_some_and(|order| {
                                order.status.is_open()
                                    && order.iceberg_id.is_none()
                                    && self.is_automated_market_actor(&order.owner_id)
                            })
                    })
                })
            })
    }

    fn cancel_overpriced_automated_buy_orders_core_with_index(
        &mut self,
        sku: &str,
        now_ms: i64,
        promo_index: Option<&crate::vault::promos::ActivePromoDiscountIndex>,
    ) {
        if !self.has_open_automated_order_on_side(sku, OrderSide::Buy) {
            return;
        }
        let (retail_ask, promo_cap) = if let Some(index) = promo_index {
            crate::vault::pricing::automated_buy_caps_with_promo_discount(
                self,
                sku,
                now_ms,
                index.discount_bps(sku),
            )
        } else {
            crate::vault::pricing::automated_buy_caps(self, sku, now_ms)
        };
        if retail_ask.is_none() && promo_cap.is_noop() {
            return;
        }
        let mut ids: Vec<(String, String)> = Vec::new();
        if let Some(levels) = self.market.book_index.side_levels(sku, OrderSide::Buy) {
            for (price, level) in levels {
                let capped = Self::apply_retail_ask_cap(promo_cap.apply(*price), retail_ask);
                if *price <= capped {
                    continue;
                }
                for queued in &level.orders {
                    let Some(order) = self.market.orders.get(&queued.order_id) else {
                        continue;
                    };
                    if order.status.is_open()
                        && order.iceberg_id.is_none()
                        && self.is_automated_market_actor(&order.owner_id)
                    {
                        ids.push((order.owner_id.clone(), order.id.clone()));
                    }
                }
            }
        }
        ids.sort_by(|left, right| left.1.cmp(&right.1));
        let mut owners = std::collections::BTreeSet::new();
        for (owner_id, order_id) in ids {
            if self
                .cancel_order_internal(&owner_id, &order_id, now_ms, false, false)
                .is_ok()
            {
                owners.insert(owner_id);
            }
        }
        self.finish_deferred_cancellations(owners);
    }

    /// Per-SKU variant called after trades that can move the reference price.
    pub(crate) fn cancel_overpriced_automated_buy_orders_for_sku(
        &mut self,
        sku: &str,
        now_ms: i64,
    ) {
        self.cancel_overpriced_automated_buy_orders_core_with_index(sku, now_ms, None);
    }

    /// Tick sweep: cancels automated resting sell orders priced below the
    /// current Vault buyback quote, removing any stale venue-ask -> Vault
    /// buyback riskless loop after a fast upward buyback/reference move.
    pub(crate) fn cancel_undervalued_automated_sell_orders_tick(&mut self, now_ms: i64) {
        let promo_index = self.active_promo_discount_index_at(self.world_time_ms);
        let buyback_context = crate::vault::pricing::BuybackPricingContext::new(self);
        let skus: Vec<String> = self.market.book_index.indexed_skus().cloned().collect();
        for sku in skus {
            self.cancel_undervalued_automated_sell_orders_core_with_index(
                &sku,
                now_ms,
                Some(&promo_index),
                Some(&buyback_context),
            );
        }
    }

    fn cancel_undervalued_automated_sell_orders_core_with_index(
        &mut self,
        sku: &str,
        now_ms: i64,
        promo_index: Option<&crate::vault::promos::ActivePromoDiscountIndex>,
        buyback_context: Option<&crate::vault::pricing::BuybackPricingContext>,
    ) {
        if self
            .market
            .book_index
            .side_levels(sku, OrderSide::Sell)
            .is_none_or(std::collections::BTreeMap::is_empty)
        {
            return;
        }
        let buyback = if let (Some(index), Some(context)) = (promo_index, buyback_context) {
            crate::vault::pricing::effective_buyback_cents_with_context(
                self,
                sku,
                index.discount_bps(sku),
                context,
            )
            .filter(|value| *value > 0)
        } else {
            crate::vault::pricing::effective_buyback_cents(self, sku).filter(|value| *value > 0)
        };
        let Some(buyback) = buyback else {
            return;
        };
        let mut ids: Vec<(String, String)> = Vec::new();
        if let Some(levels) = self.market.book_index.side_levels(sku, OrderSide::Sell) {
            for (_, level) in levels.range(..buyback) {
                for queued in &level.orders {
                    let Some(order) = self.market.orders.get(&queued.order_id) else {
                        continue;
                    };
                    if order.status.is_open()
                        && order.iceberg_id.is_none()
                        && self.is_automated_market_actor(&order.owner_id)
                    {
                        ids.push((order.owner_id.clone(), order.id.clone()));
                    }
                }
            }
        }
        ids.sort_by(|left, right| left.1.cmp(&right.1));
        let mut owners = std::collections::BTreeSet::new();
        for (owner_id, order_id) in ids {
            if self
                .cancel_order_internal(&owner_id, &order_id, now_ms, false, false)
                .is_ok()
            {
                owners.insert(owner_id);
            }
        }
        self.finish_deferred_cancellations(owners);
    }

    /// Targeted Vault-buyback-arbitrage sweep for one SKU.
    pub(crate) fn cancel_undervalued_automated_sell_orders_for_sku(
        &mut self,
        sku: &str,
        now_ms: i64,
    ) {
        self.cancel_undervalued_automated_sell_orders_core_with_index(sku, now_ms, None, None);
    }

    /// Bulk promo tick sweep: cancels every open bot buy order above its SKU
    /// cap in one order-map scan (revision-free).
    pub(crate) fn cancel_bot_buy_orders_above_caps(
        &mut self,
        caps: &std::collections::BTreeMap<String, i64>,
        now_ms: i64,
    ) {
        if caps.is_empty() {
            return;
        }
        let mut ids: Vec<(String, String)> = Vec::new();
        for (sku, cap) in caps {
            let Some(levels) = self.market.book_index.side_levels(sku, OrderSide::Buy) else {
                continue;
            };
            for level in levels
                .range((std::ops::Bound::Excluded(*cap), std::ops::Bound::Unbounded))
                .map(|(_, level)| level)
            {
                for queued in &level.orders {
                    let Some(order) = self.market.orders.get(&queued.order_id) else {
                        continue;
                    };
                    if order.status.is_open()
                        && order.iceberg_id.is_none()
                        && self.is_registered_bot_actor(&order.owner_id)
                    {
                        ids.push((order.owner_id.clone(), order.id.clone()));
                    }
                }
            }
        }
        ids.sort_by(|left, right| left.1.cmp(&right.1));
        ids.dedup_by(|left, right| left.1 == right.1);
        let mut owners = std::collections::BTreeSet::new();
        for (owner_id, order_id) in ids {
            if self
                .cancel_order_internal(&owner_id, &order_id, now_ms, false, false)
                .is_ok()
            {
                owners.insert(owner_id);
            }
        }
        self.finish_deferred_cancellations(owners);
    }

    /// Cancels every open order/iceberg/ladder of `owner_id`.
    pub fn cancel_all_orders_for_owner(&mut self, owner_id: &str, now_ms: i64) {
        let order_ids: Vec<String> = self
            .market
            .book_index
            .open_ids_for_owner(owner_id)
            .cloned()
            .collect();
        let mut cancelled_icebergs = std::collections::BTreeSet::new();
        for order_id in order_ids {
            let Some(order) = self.market.orders.get(&order_id).cloned() else {
                continue;
            };
            if !order.status.is_open() {
                continue;
            }
            if let Some(iceberg_id) = order.iceberg_id {
                if cancelled_icebergs.insert(iceberg_id.clone()) {
                    let _ =
                        self.cancel_iceberg_group(owner_id, &iceberg_id, Some(&order_id), now_ms);
                }
            } else {
                let _ = self.cancel_order_internal(owner_id, &order_id, now_ms, true, true);
            }
        }
        let ladder_ids: Vec<String> = self
            .market
            .ladders
            .values()
            .filter(|ladder| ladder.owner_id == owner_id && !ladder.cancelled)
            .map(|ladder| ladder.id.clone())
            .collect();
        for ladder_id in ladder_ids {
            let _ = self.cancel_ladder_internal(owner_id, &ladder_id, now_ms);
        }
    }
}
