use std::collections::BTreeSet;

use super::{
    MARKET_MAKER_ACTOR_ID, MAX_BACKED_MARKET_MAKER_ACTIVE_SKUS, MarketMakerVenueStatus,
    MarketMakerVenueSummary, max_owned_units_per_sku,
};
use crate::error::WorldError;
use crate::market::state::OrderSide;
use crate::world::World;

impl World {
    /// Public health/summary used by API status and accounting views.
    #[must_use]
    pub fn market_maker_summary(&self) -> MarketMakerVenueSummary {
        let enabled = self.market_maker_backed_enabled();
        let seeded = self.market_maker.seeded;
        let actor = if seeded {
            Some(self.market_maker.actor_id.clone())
        } else {
            None
        };
        let status = if !enabled {
            MarketMakerVenueStatus::Disabled
        } else if !seeded {
            MarketMakerVenueStatus::Unseeded
        } else {
            self.market_maker.status
        };
        if !seeded {
            return MarketMakerVenueSummary {
                enabled,
                seeded: false,
                actor_id: None,
                status,
                active_skus: 0,
                open_orders: 0,
                cash_cents: 0,
                escrow_cash_cents: 0,
                reserve_cents: self.rules.market_maker.min_reserve_cents,
                inventory_value_cents: 0,
                inventory_basis_cents: 0,
                exposure_cents: 0,
                category_max_exposure_cents: 0,
                drawdown_bps: 0,
                high_water_equity_cents: 0,
                equity_cents: 0,
                requote_interval_ticks: self.rules.market_maker.requote_interval_ticks,
                quote_ttl_ticks: self.rules.market_maker.quote_ttl_ticks,
                last_requote_tick: 0,
                initial_capital_cents: 0,
            };
        }
        let actor_id = self.market_maker.actor_id.as_str();
        let available = self.owner_available_cash(actor_id).max(0);
        let (escrow_cash, open_orders) = self.market_maker_cash_and_open_orders(actor_id);
        let (inventory_value, inventory_basis, category_max) =
            self.market_maker_inventory_valuation(actor_id);
        let equity = available
            .saturating_add(escrow_cash)
            .saturating_add(inventory_value);
        MarketMakerVenueSummary {
            enabled,
            seeded,
            actor_id: actor,
            status,
            active_skus: self.market_maker.active_skus.len(),
            open_orders,
            cash_cents: available,
            escrow_cash_cents: escrow_cash,
            reserve_cents: self.rules.market_maker.min_reserve_cents,
            inventory_value_cents: inventory_value,
            inventory_basis_cents: inventory_basis,
            exposure_cents: inventory_value.saturating_add(escrow_cash),
            category_max_exposure_cents: category_max,
            drawdown_bps: self.market_maker.drawdown_bps,
            high_water_equity_cents: self.market_maker.high_water_equity_cents,
            equity_cents: equity,
            requote_interval_ticks: self.rules.market_maker.requote_interval_ticks,
            quote_ttl_ticks: self.rules.market_maker.quote_ttl_ticks,
            last_requote_tick: self.market_maker.last_requote_tick,
            initial_capital_cents: self.market_maker.initial_capital_cents,
        }
    }

    /// Validates internal backed MM invariants (cash/account sync, bounded
    /// active list, escrow backing for open MM orders).
    ///
    /// # Errors
    ///
    /// Returns snapshot corruption errors when backed state is inconsistent.
    #[allow(clippy::too_many_lines)]
    pub(crate) fn validate_market_maker_invariants(&self) -> Result<(), WorldError> {
        if !self.market_maker.seeded {
            return Ok(());
        }
        let actor = self.market_maker.actor_id.as_str();
        if actor != MARKET_MAKER_ACTOR_ID {
            return Err(WorldError::Snapshot(format!(
                "backed market maker actor id `{actor}` must equal `{MARKET_MAKER_ACTOR_ID}`"
            )));
        }
        if self.market_maker.active_skus.len() > MAX_BACKED_MARKET_MAKER_ACTIVE_SKUS {
            return Err(WorldError::Snapshot(
                "backed market maker active SKU list exceeds the hard cap".to_string(),
            ));
        }
        let mut seen = BTreeSet::new();
        for sku in &self.market_maker.active_skus {
            if !seen.insert(sku.as_str()) {
                return Err(WorldError::Snapshot(format!(
                    "backed market maker active SKU list contains duplicate `{sku}`"
                )));
            }
            if !self.market.seeds.is_empty() && !self.market.seeds.contains_key(sku) {
                return Err(WorldError::Snapshot(format!(
                    "backed market maker active SKU `{sku}` is unknown"
                )));
            }
        }
        let max_quote_ids = MAX_BACKED_MARKET_MAKER_ACTIVE_SKUS
            .saturating_mul(5)
            .saturating_mul(2);
        if self.market_maker.quote_order_ids.len() > max_quote_ids {
            return Err(WorldError::Snapshot(
                "backed market maker quote order list exceeds the hard bound".to_string(),
            ));
        }
        let mut seen_quotes = BTreeSet::new();
        for id in &self.market_maker.quote_order_ids {
            if !seen_quotes.insert(id.as_str()) {
                return Err(WorldError::Snapshot(format!(
                    "backed market maker quote order list contains duplicate `{id}`"
                )));
            }
            if let Some(order) = self.market.orders.get(id)
                && order.owner_id != actor
            {
                return Err(WorldError::Snapshot(format!(
                    "backed market maker quote order `{id}` is owned by another actor"
                )));
            }
        }
        let status_active = self.market_maker.status == MarketMakerVenueStatus::Active;
        if !status_active
            && self
                .market
                .orders
                .values()
                .any(|order| order.owner_id == actor && order.status.is_open())
        {
            return Err(WorldError::Snapshot(
                "backed market maker has open orders while inactive".to_string(),
            ));
        }
        for order in self.market.orders.values() {
            if order.owner_id == actor && order.status.is_open() {
                if !status_active {
                    return Err(WorldError::Snapshot(
                        "backed market maker has open orders while inactive".to_string(),
                    ));
                }
                if !seen_quotes.contains(order.id.as_str()) {
                    return Err(WorldError::Snapshot(format!(
                        "backed market maker open order `{}` is not tracked in quote_order_ids",
                        order.id
                    )));
                }
            }
        }
        // Per-SKU owned quantity/record caps (when catalog metadata is
        // available; snapshots decode before catalog hydration).
        for sku in &self.market_maker.active_skus {
            let Some(meta) = self.catalog.sku(sku) else {
                continue;
            };
            let cap = max_owned_units_per_sku(&self.rules.market_maker, meta.stackable);
            let owned = self.market_maker_owned_units(actor, sku, meta.stackable);
            if owned > cap {
                return Err(WorldError::Snapshot(format!(
                    "backed market maker owns {owned} units of `{sku}` above cap {cap}"
                )));
            }
        }
        let account = self.venue_accounts.accounts.get(actor).ok_or_else(|| {
            WorldError::Snapshot(
                "backed market maker actor is missing its venue account".to_string(),
            )
        })?;
        if account.market_cents < 0 {
            return Err(WorldError::Snapshot(
                "backed market maker Market balance is negative".to_string(),
            ));
        }
        if account.vault_cents < 0 {
            return Err(WorldError::Snapshot(
                "backed market maker Vault balance is negative".to_string(),
            ));
        }
        let mirror = self.market.actor_cash.get(actor).copied().unwrap_or(0);
        if mirror != account.market_cents {
            return Err(WorldError::Snapshot(
                "backed market maker actor cash mirror is not synchronized".to_string(),
            ));
        }
        for order in self.market.orders.values() {
            if order.owner_id != actor || !order.status.is_open() || order.remaining_qty == 0 {
                continue;
            }
            let remaining = i64::try_from(order.remaining_qty).unwrap_or(i64::MAX);
            match order.side {
                OrderSide::Buy => {
                    let price = order.price_cents.unwrap_or(0);
                    let expected = price.saturating_mul(remaining);
                    if order.escrow.cash_cents != expected {
                        return Err(WorldError::Snapshot(format!(
                            "backed market maker buy order `{}` cash escrow is not fully backed",
                            order.id
                        )));
                    }
                }
                OrderSide::Sell => {
                    if order.escrow.units() != order.remaining_qty {
                        return Err(WorldError::Snapshot(format!(
                            "backed market maker sell order `{}` item escrow is not fully backed",
                            order.id
                        )));
                    }
                    for id in &order.escrow.instance_ids {
                        let Some(instance) = self.inventory.instances.get(id) else {
                            return Err(WorldError::Snapshot(format!(
                                "backed market maker sell order `{}` escrows a missing instance",
                                order.id
                            )));
                        };
                        if instance.owner_id != actor
                            || instance.escrow_order_id.as_deref() != Some(order.id.as_str())
                        {
                            return Err(WorldError::Snapshot(format!(
                                "backed market maker sell order `{}` escrows an unowned/unmarked instance",
                                order.id
                            )));
                        }
                    }
                    for lot in &order.escrow.stack_lots {
                        if lot.qty == 0 {
                            return Err(WorldError::Snapshot(format!(
                                "backed market maker sell order `{}` has an empty stack escrow lot",
                                order.id
                            )));
                        }
                    }
                }
            }
        }
        Ok(())
    }
}
