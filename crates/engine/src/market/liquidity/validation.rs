use std::collections::{BTreeMap, BTreeSet};

use crate::error::WorldError;
use crate::market::state::OrderSide;
use crate::world::World;

use super::math::{mandate_key, parse_quote_metadata, quote_tick};
use super::routing::baseline_lazy_units;
use super::state::LiquidityQuoteLevel;

impl World {
    /// Validates an optional client-selected quote id against the current
    /// executable liquidity ladder. Expired, unknown or revision-mismatched ids
    /// return [`WorldError::MarketQuoteStale`] deterministically (409-ready)
    /// with reason `liquidity_disabled`, `side_mismatch`, `expired`,
    /// `revision_mismatch` or `unknown_quote`.
    ///
    /// # Errors
    ///
    /// Returns [`WorldError::MarketQuoteStale`] when the quote id is not a
    /// current executable level or its TTL/revision no longer matches.
    pub fn validate_liquidity_quote_id(
        &self,
        sku: &str,
        taker_side: OrderSide,
        quote_id: &str,
    ) -> Result<LiquidityQuoteLevel, WorldError> {
        if !self.liquidity_executable_enabled() || !self.is_sku_tradable(sku) {
            return Err(WorldError::MarketQuoteStale {
                quote_id: quote_id.to_string(),
                reason: "liquidity_disabled".to_string(),
            });
        }
        let book = self.liquidity_book(sku)?;
        let current_tick = quote_tick(self, self.world_time_ms);
        let Some(level) = book.find_quote(quote_id).cloned() else {
            let reason = match parse_quote_metadata(quote_id) {
                Some((_generation, _revision, expires_tick)) => {
                    if current_tick >= expires_tick {
                        "expired"
                    } else {
                        "revision_mismatch"
                    }
                }
                None => "unknown_quote",
            };
            return Err(WorldError::MarketQuoteStale {
                quote_id: quote_id.to_string(),
                reason: reason.to_string(),
            });
        };
        if level.side == taker_side {
            return Err(WorldError::MarketQuoteStale {
                quote_id: quote_id.to_string(),
                reason: "side_mismatch".to_string(),
            });
        }
        if current_tick >= level.expires_tick || level.expires_tick <= level.issued_tick {
            return Err(WorldError::MarketQuoteStale {
                quote_id: quote_id.to_string(),
                reason: "expired".to_string(),
            });
        }
        Ok(level)
    }

    /// Validates sparse liquidity state invariants (desk uniqueness, mandate
    /// keys/capacity bounds and non-negative reservations).
    ///
    /// # Errors
    ///
    /// Returns [`WorldError::Snapshot`] on corrupted persisted liquidity state.
    pub(crate) fn validate_liquidity_invariants(&self) -> Result<(), WorldError> {
        let mut actors = BTreeSet::new();
        for desk in &self.liquidity.desks {
            if desk.actor_id.trim().is_empty() || !actors.insert(desk.actor_id.as_str()) {
                return Err(WorldError::Snapshot(
                    "liquidity desk roster contains empty or duplicate actor ids".to_string(),
                ));
            }
            if desk.public_label.trim().is_empty() {
                return Err(WorldError::Snapshot(format!(
                    "liquidity desk `{}` is missing a public label",
                    desk.actor_id
                )));
            }
        }
        for (key, mandate) in &self.liquidity.mandates {
            if mandate.desk_actor.trim().is_empty() || mandate.sku.trim().is_empty() {
                return Err(WorldError::Snapshot(format!(
                    "liquidity mandate `{key}` has empty desk/SKU"
                )));
            }
            if !key.starts_with(&format!("{}|", mandate.desk_actor)) {
                return Err(WorldError::Snapshot(format!(
                    "liquidity mandate key `{key}` does not match its desk actor"
                )));
            }
            if mandate.lazy_baseline_units == 0
                && (mandate.lazy_issued_units > 0 || mandate.ask_reserved_units > 0)
            {
                return Err(WorldError::Snapshot(format!(
                    "liquidity mandate `{key}` reserves lazy ask capacity without a baseline"
                )));
            }
            if mandate.lazy_issued_units > mandate.lazy_baseline_units.max(1)
                || mandate.bid_reserved_cash_cents < 0
            {
                return Err(WorldError::Snapshot(format!(
                    "liquidity mandate `{key}` exceeds finite capacity reservations"
                )));
            }
        }
        Ok(())
    }

    /// Prevalidates desk cash (bids) and lazy ask capacity for all derived
    /// fills in the simulated taker plan before any mutation occurs.
    ///
    /// # Errors
    ///
    /// Returns structured insufficient-funds/quantity errors when a desk
    /// cannot fund/supply the planned derived fills.
    pub(crate) fn validate_derived_fill_plan(
        &self,
        taker_side: OrderSide,
        sku: &str,
        sim: &crate::market::matching::SimMatch,
    ) -> Result<(), WorldError> {
        let mut maker_buy_cash: BTreeMap<String, i64> = BTreeMap::new();
        let mut maker_sell_qty: BTreeMap<String, u64> = BTreeMap::new();
        for fill in &sim.fills {
            if !crate::market::is_liquidity_quote_id(&fill.maker_order_id) {
                continue;
            }
            if taker_side == OrderSide::Sell {
                let gross = fill
                    .price_cents
                    .saturating_mul(i64::try_from(fill.qty).unwrap_or(i64::MAX));
                let entry = maker_buy_cash
                    .entry(fill.maker_owner_id.clone())
                    .or_insert(0);
                *entry = entry.saturating_add(gross);
            } else {
                let entry = maker_sell_qty
                    .entry(fill.maker_owner_id.clone())
                    .or_insert(0);
                *entry = entry.saturating_add(fill.qty);
            }
        }
        for (owner, required) in maker_buy_cash {
            let available = self.owner_available_cash(&owner).max(0);
            if available < required {
                return Err(WorldError::InsufficientFunds {
                    required_cents: required,
                    available_cents: available,
                });
            }
        }
        for (owner, requested) in maker_sell_qty {
            let key = mandate_key(&owner, sku);
            let baseline = self
                .liquidity
                .mandates
                .get(&key)
                .map_or_else(|| baseline_lazy_units(self, sku), |m| m.lazy_baseline_units)
                .max(1);
            let issued = self
                .liquidity
                .mandates
                .get(&key)
                .map_or(0, |m| m.lazy_issued_units);
            let available = baseline.saturating_sub(issued);
            if available < requested {
                return Err(WorldError::InsufficientItems {
                    sku: sku.to_string(),
                    requested,
                    available,
                });
            }
        }
        Ok(())
    }
}
