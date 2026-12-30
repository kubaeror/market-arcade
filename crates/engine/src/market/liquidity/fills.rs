use std::collections::BTreeMap;

use domain::enums::{LockScope, TradePlatform};
use domain::rng::StreamRng;

use crate::error::WorldError;
use crate::inventory::StackMintSpec;
use crate::market::indicative::compute_quote_anchor;
use crate::market::state::OrderSide;
use crate::vault::floats::draw_unique_float_attributes;
use crate::world::World;

use super::math::{fnv1a, mandate_key, quote_ladder_signature, quote_tick};
use super::planning::RetailAskOverride;
use super::routing::eligible_desks;
use super::state::{
    LIQUIDITY_DESK_SOURCE, LiquidityBackingSummary, LiquidityQuoteLevel, PendingLiquidityFill,
};

impl World {
    /// Public backing summary for T35/T36 coordination.
    #[must_use]
    pub fn liquidity_backing_summary(&self) -> LiquidityBackingSummary {
        let vault_house_backed =
            self.vault.seeded
                && (self.vault.house.retail.cash_cents > 0
                    || self.supply_ledger.skus.values().any(|supply| {
                        supply.house_units > 0 || supply.lazy_house_issued_units > 0
                    }));
        LiquidityBackingSummary {
            market_liquidity_enabled: self.liquidity_executable_enabled(),
            desk_count: self.liquidity.desks.len(),
            mandate_count: self.liquidity.mandates.len(),
            vault_house_actor: crate::vault::HOUSE_RETAIL_ACTOR.to_string(),
            vault_house_backed,
        }
    }

    /// Applies deferred derived fills to sparse mandates once per successful
    /// taker walk. Aggregates by desk/SKU so generation/revision bumps once per
    /// mandate after the full fill batch.
    pub(crate) fn apply_liquidity_fill_batch(&mut self, fills: &[PendingLiquidityFill]) {
        if fills.is_empty() {
            return;
        }
        let current_tick = quote_tick(self, self.world_time_ms);
        let ttl = self.rules.simulation.liquidity.quote_ttl_ticks.max(1);
        let mut grouped: BTreeMap<(String, String), (i64, i64, u64)> = BTreeMap::new();
        for fill in fills {
            let entry = grouped
                .entry((fill.desk_actor.clone(), fill.sku.clone()))
                .or_insert((0, 0, 0));
            let qty = i64::try_from(fill.qty).unwrap_or(i64::MAX);
            match fill.side {
                OrderSide::Sell => entry.0 = entry.0.saturating_add(qty),
                OrderSide::Buy => entry.1 = entry.1.saturating_add(qty),
            }
            entry.2 = entry.2.saturating_add(1);
        }
        let mut touched_keys: Vec<(String, String)> = Vec::new();
        for ((desk_actor, sku), (sold_qty, bought_qty, fill_count)) in grouped {
            let _ = self.mandate_mut(&desk_actor, &sku);
            let mandate_key = mandate_key(&desk_actor, &sku);
            if let Some(mandate) = self.liquidity.mandates.get_mut(&mandate_key) {
                let baseline = mandate.lazy_baseline_units.max(1);
                if mandate.lazy_baseline_units == 0 {
                    mandate.lazy_baseline_units = baseline;
                }
                if sold_qty > 0 {
                    mandate.lazy_issued_units = mandate
                        .lazy_issued_units
                        .saturating_add(u64::try_from(sold_qty).unwrap_or(u64::MAX));
                    mandate.inventory_delta_units =
                        mandate.inventory_delta_units.saturating_sub(sold_qty);
                }
                if bought_qty > 0 {
                    mandate.inventory_delta_units =
                        mandate.inventory_delta_units.saturating_add(bought_qty);
                }
                mandate.generation = mandate.generation.saturating_add(1).max(1);
                mandate.revision = mandate.revision.saturating_add(1).max(1);
                mandate.issued_tick = current_tick;
                mandate.expires_tick = current_tick.saturating_add(ttl);
                mandate.fill_count = mandate.fill_count.saturating_add(fill_count);
                mandate.last_requote_tick = current_tick;
                mandate.bid_reserved_cash_cents = 0;
                mandate.ask_reserved_units = 0;
                mandate.quote_signature = 0;
            }
            touched_keys.push((desk_actor, sku));
        }
        for (desk_actor, sku) in touched_keys {
            self.sync_mandate_reservations(&desk_actor, &sku);
        }
        self.liquidity.revision = self.liquidity.revision.saturating_add(1);
        self.liquidity.generation = self.liquidity.generation.saturating_add(1);
    }

    /// Recomputes one persisted mandate's stored reservation summary and
    /// ladder signature from this desk's raw quote ladder after a fill. These
    /// counters are capacity bookkeeping and may differ from the globally
    /// normalized executable book after cross-desk/real-order clamps; the
    /// `quote_capacity_reservations` invariant separately bounds active
    /// executable levels and stored counters against finite desk capacity.
    fn sync_mandate_reservations(&mut self, desk_actor: &str, sku: &str) {
        let Some(desk_index) = self
            .liquidity
            .desks
            .iter()
            .position(|desk| desk.actor_id == desk_actor)
        else {
            if let Some(mandate) = self
                .liquidity
                .mandates
                .get_mut(&mandate_key(desk_actor, sku))
            {
                mandate.bid_reserved_cash_cents = 0;
                mandate.ask_reserved_units = 0;
            }
            return;
        };
        let desk = self.liquidity.desks[desk_index].clone();
        let Some(anchor) = compute_quote_anchor(self, sku).ok().flatten() else {
            return;
        };
        let rank = eligible_desks(self, sku)
            .iter()
            .position(|index| *index == desk_index)
            .unwrap_or(0);
        let promo_cap = crate::vault::promos::PromoBuyCap::for_sku(self, sku, self.world_time_ms);
        let Some((_mid, _spread, bids, asks)) = self.build_desk_quote_levels(
            &desk,
            sku,
            rank,
            &anchor,
            RetailAskOverride::Auto,
            promo_cap,
        ) else {
            return;
        };
        let bid_reserved = bids
            .iter()
            .map(|level| level.reserved_cash_cents)
            .fold(0_i64, i64::saturating_add);
        let ask_reserved = asks
            .iter()
            .map(|level| level.reserved_units)
            .fold(0_u64, u64::saturating_add);
        let signature = quote_ladder_signature(&bids, &asks);
        if let Some(entry) = self
            .liquidity
            .mandates
            .get_mut(&mandate_key(desk_actor, sku))
        {
            entry.bid_reserved_cash_cents = bid_reserved;
            entry.ask_reserved_units = ask_reserved;
            entry.quote_signature = signature;
        }
    }

    /// Materializes concrete desk ask units immediately before settlement and
    /// returns the sold units for the standard Market settlement pipeline.
    ///
    /// # Errors
    ///
    /// Returns structured inventory/supply errors if issuance fails.
    pub(crate) fn materialize_liquidity_ask_units(
        &mut self,
        desk_actor: &str,
        sku: &str,
        qty: u64,
        price_cents: i64,
    ) -> Result<crate::market::matching::SoldUnits, WorldError> {
        let Some(meta) = self.catalog.sku(sku).cloned() else {
            return Err(WorldError::InvalidSku(sku.to_string()));
        };
        if meta.stackable {
            let basis = price_cents.saturating_mul(i64::try_from(qty).unwrap_or(i64::MAX));
            self.mint_stack_with_metadata(StackMintSpec {
                owner_id: desk_actor.to_string(),
                sku: sku.to_string(),
                qty,
                cost_basis_total_cents: basis,
                source: LIQUIDITY_DESK_SOURCE.to_string(),
                origin_source: LIQUIDITY_DESK_SOURCE.to_string(),
                ..StackMintSpec::default()
            })?;
            let plan =
                self.plan_sell_for(TradePlatform::Market, desk_actor, sku, true, qty, None)?;
            match plan {
                crate::inventory::SellPlan::Stacks(takes) => {
                    let lots = self.apply_stack_plan(desk_actor, sku, &takes)?;
                    Ok(crate::market::matching::SoldUnits::Lots(lots))
                }
                crate::inventory::SellPlan::Instances(_) => Err(WorldError::InvalidQty(
                    "stackable desk materialization returned instances".to_string(),
                )),
            }
        } else {
            let (float_micro, pattern_seed) = {
                let mut rng = StreamRng::derive(
                    self.seed,
                    "liquidity_desk_unique_fill",
                    fnv1a(format!("{desk_actor}:{sku}:{qty}").as_bytes())
                        ^ domain::rng::splitmix64(self.market.next_trade_serial),
                );
                let (float, pattern) = draw_unique_float_attributes(
                    &mut rng,
                    meta.min_float_micro,
                    meta.max_float_micro,
                    meta.wear.as_deref(),
                    |_, _| false,
                );
                crate::vault::unique::normalize_unique_attributes(&meta, float, pattern)
            };
            let id = self.mint_instance_scoped(
                desk_actor,
                sku,
                float_micro,
                meta.wear.clone(),
                meta.edition.clone(),
                price_cents,
                LIQUIDITY_DESK_SOURCE,
                None,
                None,
                LockScope::Both,
            )?;
            let (tier, label) = crate::vault::unique::unique_pattern_attributes(
                &self.catalog,
                &meta,
                sku,
                pattern_seed,
            );
            self.apply_instance_attributes(&id, pattern_seed, tier, label);
            Ok(crate::market::matching::SoldUnits::Instances(vec![id]))
        }
    }

    /// Settles one derived quote fill against the taker state and desk account
    /// without updating mandate skew/generation (the caller commits deferred
    /// mandate updates only after the complete taker walk succeeds).
    ///
    /// # Errors
    ///
    /// Returns structured settlement errors if cash/items/ledger checks fail.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn settle_derived_quote_fill(
        &mut self,
        taker: &mut crate::market::orders::taker::TakerState,
        quote: &LiquidityQuoteLevel,
        fill_qty: u64,
        now_ms: i64,
    ) -> Result<Option<crate::market::views::TradeView>, WorldError> {
        use crate::market::matching::consume_sell_escrow;
        use crate::market::settlement::FillParams;
        if fill_qty == 0 || quote.remaining_qty < fill_qty {
            return Ok(None);
        }
        let price = quote.price_cents;
        let gross_cents = price.saturating_mul(i64::try_from(fill_qty).unwrap_or(i64::MAX));
        let maker_buy = quote.side == OrderSide::Buy;
        let (buyer_id, seller_id) = if maker_buy {
            (quote.owner_id.clone(), taker.owner_id.clone())
        } else {
            (taker.owner_id.clone(), quote.owner_id.clone())
        };
        let sold_units = if maker_buy {
            consume_sell_escrow(&mut taker.escrow, fill_qty)?
        } else {
            self.materialize_liquidity_ask_units(&quote.owner_id, &quote.sku, fill_qty, price)?
        };
        let related_ids = vec![quote.quote_id.clone(), taker.order_id.clone()];
        let trade = self.settle_fill_deferred(
            &FillParams {
                buyer_id: &buyer_id,
                seller_id: &seller_id,
                sku: &quote.sku,
                qty: fill_qty,
                unit_price_cents: price,
                gross_cents,
                side: taker.side,
                order_id: Some(&taker.order_id),
                maker_order_id: Some(&quote.quote_id),
                // Derived fills do not pre-lock maker cash escrow; use the
                // standard taker transfer path for both maker sides.
                maker_buy: false,
                related_ids,
                now_ms,
                venue: domain::enums::Venue::Market,
            },
            sold_units,
        )?;
        taker.remaining_qty = taker.remaining_qty.saturating_sub(fill_qty);
        taker.filled_qty = taker.filled_qty.saturating_add(fill_qty);
        taker.filled_notional_cents = taker.filled_notional_cents.saturating_add(gross_cents);
        Ok(Some(trade))
    }
}
