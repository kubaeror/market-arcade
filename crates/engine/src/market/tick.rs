//! Deterministic market tick hooks and external event hooks.

use crate::error::WorldError;
use crate::mib::MibSignal;
use crate::valuation::{self, PrintImpact};
use domain::enums::Venue;

impl crate::world::World {
    /// Runs the deterministic market tick for one crossed tick boundary.
    ///
    /// Collects pending MIB signals, applies `ExternalFlow` reference shocks
    /// (when `sku` + `delta_bps` are set), runs daily anchor repricing and
    /// per-tick reference mean reversion, then updates bounded FVM targets.
    pub fn on_market_tick(&mut self, tick_end_ms: i64) {
        let signals = self.mib.collect();
        for signal in &signals {
            if let MibSignal::ExternalFlow {
                sku: Some(sku),
                delta_bps,
                ..
            } = signal
                && *delta_bps != 0
            {
                let _ = self.apply_shock_internal(sku, *delta_bps);
            }
        }
        // Positive supply signals (newly minted/returned items) create bounded
        // downward reference/FVM pressure. Armory redemptions apply the shock
        // across the offer's category/collection theme peers as well.
        let mut supply_shocks: std::collections::BTreeMap<String, i64> =
            std::collections::BTreeMap::new();
        for signal in &signals {
            let MibSignal::SupplyChange {
                sku,
                delta_qty,
                source,
                ..
            } = signal
            else {
                continue;
            };
            if *delta_qty <= 0 {
                continue;
            }
            let qty = u64::try_from(*delta_qty).unwrap_or(u64::MAX);
            let armory = source.starts_with("armory");
            let pressure = if armory {
                i64::try_from(qty.min(10))
                    .unwrap_or(0)
                    .saturating_mul(300)
                    .clamp(300, 3_000)
            } else {
                i64::try_from(qty.min(10))
                    .unwrap_or(0)
                    .saturating_mul(50)
                    .clamp(50, 500)
            };
            let shock = -pressure;
            let entry = supply_shocks.entry(sku.clone()).or_insert(0);
            *entry = entry.saturating_add(shock);
            if armory && let Some(meta) = self.catalog.sku(sku) {
                for (peer_sku, peer) in &self.catalog.skus {
                    if peer_sku == sku {
                        continue;
                    }
                    let same_collection =
                        meta.collection.is_some() && peer.collection == meta.collection;
                    if peer.category == meta.category || same_collection {
                        let entry = supply_shocks.entry(peer_sku.clone()).or_insert(0);
                        *entry = entry.saturating_add(shock);
                    }
                }
            }
        }
        for (sku, bps) in supply_shocks {
            let _ = self.apply_shock_internal(&sku, bps.clamp(-1_000, 1_000));
        }
        let day = u64::try_from(tick_end_ms.div_euclid(86_400_000)).unwrap_or(0);
        let tick_ms = self.rules.tick_ms.max(1);
        let tick_index = u64::try_from(tick_end_ms.div_euclid(tick_ms)).unwrap_or(0);
        let config = &self.rules.valuation;
        let world_seed = self.seed;
        let sku_keys: Vec<String> = self.market.skus.keys().cloned().collect();
        let best_books = valuation::top_of_book_by_sku(&self.market);
        let seeds = &self.market.seeds;
        let skus = &mut self.market.skus;
        for sku in sku_keys {
            let Some(seed) = seeds.get(&sku) else {
                continue;
            };
            let (best_bid, best_ask) = best_books.get(&sku).copied().unwrap_or((None, None));
            if let Some(state) = skus.get_mut(&sku) {
                valuation::reprice_daily(state, world_seed, &sku, day, config);
                valuation::revert_reference_tick(state, config);
                if state.fvm_update_tick != tick_index {
                    state.fvm_update_tick = tick_index;
                    state.fvm_tick_start_cents = state.fvm_cents.max(1);
                }
                let target = valuation::fvm_target(
                    state.reference_price_cents,
                    &seed.liquidity_tier,
                    best_bid,
                    best_ask,
                    state.vault_quote_cents,
                    config,
                );
                let _ = valuation::update_fvm_target(state, target.target_cents, config);
            }
        }
        self.on_market_maker_tick(tick_end_ms);
        self.on_auto_buy_tick(tick_end_ms);
    }

    fn apply_shock_internal(&mut self, sku: &str, delta_bps: i64) -> Result<i64, WorldError> {
        self.apply_shock_internal_with_books(sku, delta_bps, None)
    }

    pub(crate) fn apply_reference_shock_with_books(
        &mut self,
        sku: &str,
        delta_bps: i64,
        books: &std::collections::HashMap<
            String,
            (crate::valuation::BookSide, crate::valuation::BookSide),
        >,
    ) -> Result<i64, WorldError> {
        let reference = self.apply_shock_internal_with_books(sku, delta_bps, Some(books))?;
        self.revision = self.revision.saturating_add(1);
        Ok(reference)
    }

    fn apply_shock_internal_with_books(
        &mut self,
        sku: &str,
        delta_bps: i64,
        books: Option<
            &std::collections::HashMap<
                String,
                (crate::valuation::BookSide, crate::valuation::BookSide),
            >,
        >,
    ) -> Result<i64, WorldError> {
        if !self.market.seeds.contains_key(sku) {
            return Err(WorldError::InvalidSku(sku.to_string()));
        }
        let config = &self.rules.valuation;
        let reference = {
            let state = self.market.ensure_state(sku)?;
            valuation::apply_shock(state, delta_bps, config);
            state.reference_price_cents
        };
        let Some(seed) = self.market.seeds.get(sku) else {
            return Ok(reference);
        };
        let (best_bid, best_ask) = match books {
            Some(books) => books.get(sku).copied().unwrap_or((None, None)),
            None => valuation::top_of_book(&self.market, sku, None),
        };
        let tick_ms = self.rules.tick_ms.max(1);
        let tick_index = u64::try_from(self.world_time_ms.div_euclid(tick_ms)).unwrap_or(0);
        if let Some(state) = self.market.skus.get_mut(sku) {
            if state.fvm_update_tick != tick_index {
                state.fvm_update_tick = tick_index;
                state.fvm_tick_start_cents = state.fvm_cents.max(1);
            }
            let target = valuation::fvm_target(
                state.reference_price_cents,
                &seed.liquidity_tier,
                best_bid,
                best_ask,
                state.vault_quote_cents,
                config,
            );
            let _ = valuation::update_fvm_target(state, target.target_cents, config);
        }
        Ok(reference)
    }

    /// Event hook: applies a reference-price shock in bps to `sku` (clamped
    /// by `valuation.reference.shock_max_bps`) and updates FVM bounded.
    ///
    /// # Errors
    ///
    /// Returns [`WorldError::InvalidSku`] for unknown SKUs.
    pub fn apply_reference_shock(&mut self, sku: &str, delta_bps: i64) -> Result<i64, WorldError> {
        let reference = self.apply_shock_internal(sku, delta_bps)?;
        self.revision = self.revision.saturating_add(1);
        Ok(reference)
    }

    /// Optional Vault quote hook (Task 6 sets a mid quote; default absent).
    ///
    /// # Errors
    ///
    /// Returns [`WorldError::InvalidSku`] for unknown SKUs or
    /// [`WorldError::InvalidPrice`] for non-positive quotes.
    pub fn set_vault_quote_hook(
        &mut self,
        sku: &str,
        quote_cents: Option<i64>,
    ) -> Result<(), WorldError> {
        if quote_cents.is_some_and(|quote| quote <= 0) {
            return Err(WorldError::InvalidPrice(
                "vault quote must be positive".to_string(),
            ));
        }
        if !self.market.seeds.contains_key(sku) {
            return Err(WorldError::InvalidSku(sku.to_string()));
        }
        let state = self.market.ensure_state(sku)?;
        state.vault_quote_cents = quote_cents;
        self.revision = self.revision.saturating_add(1);
        Ok(())
    }

    /// Sets the per-SKU attribute premium hook in bps (clamped by config cap).
    ///
    /// # Errors
    ///
    /// Returns [`WorldError::InvalidSku`] for unknown SKUs.
    pub fn set_attribute_premium_hook(
        &mut self,
        sku: &str,
        premium_bps: i64,
    ) -> Result<i64, WorldError> {
        if !self.market.seeds.contains_key(sku) {
            return Err(WorldError::InvalidSku(sku.to_string()));
        }
        let cap = self.rules.valuation.fvm.attribute_premium_cap_bps.max(0);
        let clamped = premium_bps.clamp(-cap, cap);
        let state = self.market.ensure_state(sku)?;
        state.attribute_premium_bps = clamped;
        self.revision = self.revision.saturating_add(1);
        Ok(clamped)
    }

    /// Public hook used by other venues (Vault, Exchange, Wanted, …) to
    /// append a public print and drive the same reference/FVM/candle effect.
    ///
    /// The caller is responsible for settlement; this records exactly one
    /// tape print and applies its valuation/candle impact.
    ///
    /// # Errors
    ///
    /// Returns [`WorldError::InvalidSku`] for unknown SKUs.
    #[allow(clippy::too_many_arguments)]
    pub fn record_venue_print(
        &mut self,
        sku: &str,
        qty: u64,
        unit_price_cents: i64,
        gross_cents: i64,
        venue: Venue,
        buyer_id: &str,
        seller_id: &str,
        side: crate::market::OrderSide,
        related_ids: Vec<String>,
        fee_cents: i64,
        _now_ms: i64,
    ) -> Result<crate::tape::TapeEntry, WorldError> {
        if !self.market.seeds.contains_key(sku) {
            return Err(WorldError::InvalidSku(sku.to_string()));
        }
        let trade_id = self.market.next_trade_serial;
        self.market.next_trade_serial = self.market.next_trade_serial.saturating_add(1);
        let entry = self.record_tape_print(crate::tape::TapePrintInput {
            sku: sku.to_string(),
            qty,
            unit_price_cents,
            gross_cents,
            venue,
            buyer_id: buyer_id.to_string(),
            seller_id: seller_id.to_string(),
            side: Some(side),
            trade_id: Some(trade_id),
            order_id: None,
            maker_order_id: None,
            related_ids,
            fee_cents,
        });
        self.apply_venue_print_effect(sku, qty, unit_price_cents, gross_cents, venue, side)?;
        self.emit_venue_print_signals(&entry, trade_id);
        Ok(entry)
    }

    fn apply_venue_print_effect(
        &mut self,
        sku: &str,
        qty: u64,
        unit_price_cents: i64,
        gross_cents: i64,
        venue: Venue,
        side: crate::market::OrderSide,
    ) -> Result<(), WorldError> {
        let ticks = self.rules.tick_ms.max(1);
        let world_time = self.world_time_ms;
        let tier = self.market.require_seed(sku)?.liquidity_tier.clone();
        let config = &self.rules.valuation;
        let tick_index = u64::try_from(world_time.div_euclid(ticks)).unwrap_or(0);
        let state = self.market.ensure_state(sku)?;
        state.last_price_cents = Some(unit_price_cents);
        state.last_trade_time_ms = Some(world_time);
        state.volume_qty = state.volume_qty.saturating_add(qty);
        state.volume_gross_cents = state.volume_gross_cents.saturating_add(gross_cents);
        let tick_start_ms =
            i64::try_from(tick_index.saturating_mul(u64::try_from(ticks).unwrap_or(300_000)))
                .unwrap_or(i64::MAX);
        crate::market::candles::update_candle(
            &mut state.candles,
            tick_index,
            tick_start_ms,
            unit_price_cents,
            qty,
            gross_cents,
            usize::try_from(self.rules.market.tick_candle_history_ticks)
                .unwrap_or(500)
                .max(1),
        );
        let day_ticks = (86_400_000i64 / ticks).max(1);
        let day_index =
            u64::try_from(world_time.div_euclid(ticks.saturating_mul(day_ticks))).unwrap_or(0);
        let day_start_ms =
            i64::try_from(day_index.saturating_mul(
                u64::try_from(ticks.saturating_mul(day_ticks)).unwrap_or(86_400_000),
            ))
            .unwrap_or(i64::MAX);
        crate::market::candles::update_candle(
            &mut state.daily_candles,
            day_index,
            day_start_ms,
            unit_price_cents,
            qty,
            gross_cents,
            32,
        );
        valuation::apply_tape_print(
            state,
            &tier,
            &PrintImpact {
                venue,
                side,
                unit_price_cents,
                gross_cents,
            },
            config,
        );
        if state.fvm_update_tick != tick_index {
            state.fvm_update_tick = tick_index;
            state.fvm_tick_start_cents = state.fvm_cents.max(1);
        }
        let reference = state.reference_price_cents;
        let vault_quote = state.vault_quote_cents;
        let (best_bid, best_ask) = valuation::top_of_book(&self.market, sku, None);
        let target =
            valuation::fvm_target(reference, &tier, best_bid, best_ask, vault_quote, config);
        if let Some(state) = self.market.skus.get_mut(sku) {
            let _ = valuation::update_fvm_target(state, target.target_cents, config);
        }
        Ok(())
    }

    fn emit_venue_print_signals(&mut self, entry: &crate::tape::TapeEntry, trade_id: u64) {
        self.emit_mib(MibSignal::TapePrint {
            entry_id: entry.id,
            trade_id: Some(trade_id),
            sku: entry.sku.clone(),
            qty: entry.qty,
            unit_price_cents: entry.unit_price_cents,
            gross_cents: entry.gross_cents,
            venue: entry.venue,
            buyer_id: entry.buyer_id.clone(),
            seller_id: entry.seller_id.clone(),
            side: entry.side,
            big_print: entry.big_print,
            fee_cents: entry.fee_cents,
            related_order_id: None,
            related_maker_order_id: None,
        });
        if entry.big_print {
            self.emit_mib(MibSignal::AttentionSignal {
                sku: Some(entry.sku.clone()),
                score_bps: 7_500,
                reason: "big_print".to_string(),
                related_id: Some(entry.id.to_string()),
            });
        }
    }
}
