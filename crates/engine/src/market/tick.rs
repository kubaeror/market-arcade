//! Deterministic market tick hooks and external event hooks.

use crate::error::WorldError;
use crate::market::MAX_TOUCHED_SKU_STATES;
use crate::mib::MibSignal;
use crate::sim::SpeedSemantics;
use crate::valuation::{self, PrintImpact};
use domain::enums::Venue;

/// Sorts supply-shock entries by SKU and coalesces duplicate SKUs with
/// saturating addition, matching the ordered map semantics used to apply
/// shocks (the stream order is `sku` byte order).
fn coalesce_supply_shock_entries(mut entries: Vec<(&str, i64)>) -> Vec<(&str, i64)> {
    entries.sort_by(|left, right| left.0.cmp(right.0));
    let mut write = 0usize;
    for read in 0..entries.len() {
        let (sku, shock) = entries[read];
        if write > 0 && entries[write - 1].0 == sku {
            entries[write - 1].1 = entries[write - 1].1.saturating_add(shock);
        } else {
            entries[write] = (sku, shock);
            write += 1;
        }
    }
    entries.truncate(write);
    entries
}

impl crate::world::World {
    /// Integrates the deterministic all-SKU speed-time clock once per tick
    /// boundary (idempotent per tick, x1 offline/catch-up, active online speed).
    fn advance_market_dynamics_clock(&mut self, tick_end_ms: i64) {
        let tick_ms = self.rules.tick_ms.max(1);
        let current_tick = u64::try_from(tick_end_ms.div_euclid(tick_ms)).unwrap_or(0);
        let last = self.market.dynamics_last_tick;
        let delta = if last == 0 {
            if current_tick > 0 {
                if self.market.dynamics_speed_time_ms == 0 {
                    let elapsed_before = tick_end_ms
                        .saturating_sub(tick_ms)
                        .saturating_sub(self.created_at_ms)
                        .max(0);
                    self.market.dynamics_speed_time_ms = elapsed_before;
                }
                1
            } else {
                0
            }
        } else {
            current_tick.saturating_sub(last)
        };
        if delta == 0 {
            return;
        }
        let multiplier = SpeedSemantics::from_config(&self.rules.simulation.volatility)
            .volatility_multiplier_bps(self.market_active_speed());
        let per_tick = valuation::mul_div_sat(tick_ms, multiplier, 10_000).max(1);
        let capped_delta = delta.min(10_000);
        // Single ticks integrate full phase-time (x1/x1000/chunk invariant).
        // Multi-tick skipped-boundary jumps use bounded sqrt(ticks) diffusion
        // instead of linear amplification.
        let batch_factor_bps = if capped_delta <= 1 {
            10_000
        } else {
            SpeedSemantics::diffusion_multiplier_bps(capped_delta)
        };
        let advance = valuation::mul_div_sat(per_tick, batch_factor_bps, 10_000);
        self.market.dynamics_speed_time_ms = self
            .market
            .dynamics_speed_time_ms
            .max(0)
            .saturating_add(advance.max(1));
        self.market.dynamics_last_tick = current_tick;
    }

    /// Keeps the persisted sparse touched state bounded by pruning the oldest
    /// non-active entries after tick updates.
    fn prune_touched_market_states(&mut self) {
        if self.market.skus.len() <= MAX_TOUCHED_SKU_STATES {
            return;
        }
        let keep: std::collections::BTreeSet<String> =
            self.market.book_index.indexed_skus().cloned().collect();
        // Active booms ramp reference prices through sparse touched state
        // rather than a baseline event shock; never evict those targets while
        // the boom runtime still needs them.
        let mut protected = std::collections::BTreeSet::new();
        for boom in &self.world_events.active_booms {
            protected.extend(boom.targets.iter().cloned());
        }
        let mut entries: Vec<(u8, u64, String)> = self
            .market
            .skus
            .iter()
            .map(|(sku, state)| {
                let preferred = if protected.contains(sku) {
                    2
                } else {
                    u8::from(keep.contains(sku))
                };
                (preferred, state.last_dynamics_tick, sku.clone())
            })
            .collect();
        entries.sort_by(|a, b| {
            a.0.cmp(&b.0)
                .then_with(|| a.1.cmp(&b.1))
                .then_with(|| a.2.cmp(&b.2))
        });
        let excess = self.market.skus.len() - MAX_TOUCHED_SKU_STATES;
        for (_, _, sku) in entries.into_iter().take(excess) {
            self.market.skus.remove(&sku);
        }
    }

    /// Runs the deterministic market tick for one crossed tick boundary.
    ///
    /// Collects pending MIB signals, applies `ExternalFlow` reference shocks
    /// (when `sku` + `delta_bps` are set), integrates the speed-aware
    /// all-SKU dynamics clock, updates bounded touched SKU dynamics/FVM
    /// targets and prunes the sparse touched map.
    #[allow(clippy::too_many_lines)]
    pub fn on_market_tick(&mut self, tick_end_ms: i64) {
        self.advance_market_dynamics_clock(tick_end_ms);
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
        // downward reference/FVM pressure. Armory redemptions weight the
        // minted SKU more heavily and spill only standard supply pressure to
        // category/collection theme peers so repeated bot redemptions cannot
        // repeatedly shock an entire category at the armory multiplier.
        let mut supply_shock_entries: Vec<(&str, i64)> = Vec::new();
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
            let standard_pressure = i64::try_from(qty.min(10))
                .unwrap_or(0)
                .saturating_mul(50)
                .clamp(50, 500);
            let pressure = if armory {
                i64::try_from(qty.min(10))
                    .unwrap_or(0)
                    .saturating_mul(100)
                    .clamp(100, 1_000)
            } else {
                standard_pressure
            };
            let shock = -pressure;
            supply_shock_entries.push((sku.as_str(), shock));
            if armory && let Some(meta) = self.catalog.sku(sku) {
                let peer_shock = -standard_pressure;
                let category_skus = self.catalog.category_skus.get(&meta.category);
                let collection_skus = meta
                    .collection
                    .as_deref()
                    .and_then(|collection| self.catalog.collection_skus.get(collection));
                if category_skus.is_some() || collection_skus.is_some() {
                    if let Some(peers) = category_skus {
                        for peer_sku in peers {
                            if peer_sku == sku {
                                continue;
                            }
                            supply_shock_entries.push((peer_sku.as_str(), peer_shock));
                        }
                    }
                    if let Some(peers) = collection_skus {
                        for peer_sku in peers {
                            if peer_sku == sku
                                || self
                                    .catalog
                                    .skus
                                    .get(peer_sku)
                                    .is_some_and(|peer| peer.category == meta.category)
                            {
                                continue;
                            }
                            supply_shock_entries.push((peer_sku.as_str(), peer_shock));
                        }
                    }
                } else {
                    for (peer_sku, peer) in &self.catalog.skus {
                        if peer_sku == sku {
                            continue;
                        }
                        let same_collection =
                            meta.collection.is_some() && peer.collection == meta.collection;
                        if peer.category == meta.category || same_collection {
                            supply_shock_entries.push((peer_sku.as_str(), peer_shock));
                        }
                    }
                }
            }
        }
        let supply_shocks = coalesce_supply_shock_entries(supply_shock_entries);
        let (evicted, survivors) = self.plan_supply_shocks(&supply_shocks);
        self.apply_supply_shock_plan(evicted, survivors);
        let day = u64::try_from(tick_end_ms.div_euclid(86_400_000)).unwrap_or(0);
        let tick_ms = self.rules.tick_ms.max(1);
        let tick_index = u64::try_from(tick_end_ms.div_euclid(tick_ms)).unwrap_or(0);
        let config = self.rules.valuation.clone();
        let volatility_config = self.rules.simulation.volatility.clone();
        let min_price = self.rules.valuation.reference.min_price_cents.max(1);
        let sku_keys: Vec<String> = self.market.skus.keys().cloned().collect();
        for sku in sku_keys {
            let (liquidity_tier, baseline) = {
                let Some(seed) = self.market.seed(&sku) else {
                    continue;
                };
                let liquidity_tier = seed.liquidity_tier.clone();
                let seed_override = self
                    .market
                    .skus
                    .get(&sku)
                    .map(|state| state.seed_price_cents)
                    .filter(|value| *value > 0);
                let baseline =
                    self.derived_market_baseline_with_seed_info(&sku, seed_override, seed);
                (liquidity_tier, baseline)
            };
            let (best_bid, best_ask) = valuation::top_of_book(&self.market, &sku, None);
            if let Some(state) = self.market.skus.get_mut(&sku) {
                valuation::dynamics::update_touched_dynamics(
                    state,
                    &baseline,
                    &volatility_config,
                    min_price,
                    tick_index,
                );
                state.last_reference_day = day;
                if state.fvm_update_tick != tick_index {
                    state.fvm_update_tick = tick_index;
                    state.fvm_tick_start_cents = state.fvm_cents.max(1);
                }
                let target = valuation::fvm_target(
                    state.reference_price_cents,
                    &liquidity_tier,
                    best_bid,
                    best_ask,
                    state.vault_quote_cents,
                    &config,
                );
                let _ = valuation::update_fvm_target(state, target.target_cents, &config);
            }
        }
        self.on_market_maker_tick(tick_end_ms);
        self.expire_rfq(tick_end_ms);
        self.process_advanced_orders_tick(tick_end_ms);
        self.requote_liquidity(tick_end_ms);
        self.on_auto_buy_tick(tick_end_ms);
        self.cancel_overpriced_automated_buy_orders_tick(tick_end_ms);
        self.cancel_undervalued_automated_sell_orders_tick(tick_end_ms);
        self.cancel_overpriced_automated_wanted_ads_tick(tick_end_ms);
        self.prune_touched_market_states();
    }

    fn apply_shock_internal(&mut self, sku: &str, delta_bps: i64) -> Result<i64, WorldError> {
        self.apply_shock_internal_with_books(sku, delta_bps, None)
    }

    /// Selects which touched market states survive a batch of sorted supply
    /// shocks with the same streaming eviction semantics as calling
    /// `apply_shock_internal` for each SKU, without materializing/intermediate
    /// states that the bounded 256-SKU touched map would immediately evict.
    /// Returns the evicted SKU keys and the surviving `(sku, shock)` pairs.
    fn plan_supply_shocks<'a>(
        &'a self,
        supply_shocks: &[(&'a str, i64)],
    ) -> (Vec<String>, Vec<(String, i64)>) {
        if supply_shocks.is_empty() {
            return (Vec::new(), Vec::new());
        }
        let protected: crate::util::FastHashSet<&str> = self
            .world_events
            .active_booms
            .iter()
            .flat_map(|boom| boom.targets.iter().map(String::as_str))
            .collect();
        let book_skus: crate::util::FastHashSet<&str> = self
            .market
            .book_index
            .indexed_skus()
            .map(String::as_str)
            .collect();
        let preferred = |sku: &str| -> u8 {
            if protected.contains(sku) {
                2
            } else {
                u8::from(book_skus.contains(sku))
            }
        };
        let mut current: std::collections::BinaryHeap<std::cmp::Reverse<(u8, u64, &str)>> = self
            .market
            .skus
            .iter()
            .map(|(sku, state)| {
                std::cmp::Reverse((preferred(sku), state.last_dynamics_tick, sku.as_str()))
            })
            .collect();
        let mut known: crate::util::FastHashSet<&str> =
            self.market.skus.keys().map(String::as_str).collect();
        for &(sku, _) in supply_shocks {
            if !self.market.seeds.contains_key(sku) || !known.insert(sku) {
                continue;
            }
            if current.len() >= MAX_TOUCHED_SKU_STATES
                && let Some(std::cmp::Reverse(victim)) = current.pop()
            {
                known.remove(victim.2);
            }
            current.push(std::cmp::Reverse((preferred(sku), 0, sku)));
        }
        let evicted: Vec<String> = self
            .market
            .skus
            .keys()
            .filter(|sku| !known.contains(sku.as_str()))
            .cloned()
            .collect();
        let survivors: Vec<(String, i64)> = supply_shocks
            .iter()
            .filter(|(sku, _)| known.contains(sku))
            .map(|(sku, bps)| ((*sku).to_string(), *bps))
            .collect();
        (evicted, survivors)
    }

    fn apply_supply_shock_plan(&mut self, evicted: Vec<String>, survivors: Vec<(String, i64)>) {
        for sku in evicted {
            self.market.skus.remove(&sku);
        }
        for (sku, bps) in survivors {
            let bps = bps.clamp(-1_000, 1_000);
            if !self.market.skus.contains_key(&sku) {
                let Some(seed) = self.market.seeds.get(&sku).cloned() else {
                    continue;
                };
                self.market.skus.insert(
                    sku.clone(),
                    crate::market::SkuMarketState::seeded(seed.seed_price_cents),
                );
            }
            let _ = self.apply_shock_internal(&sku, bps);
        }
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
            let state = self
                .market
                .ensure_state_with_boom_protection(sku, &self.world_events.active_booms)?;
            valuation::apply_shock(state, delta_bps, config);
            state.reference_price_cents
        };
        let market = &mut *self.market;
        let Some(seed) = market.seeds.get(sku).cloned() else {
            return Ok(reference);
        };
        let (best_bid, best_ask) = match books {
            Some(books) => books.get(sku).copied().unwrap_or((None, None)),
            None => valuation::top_of_book(market, sku, None),
        };
        let tick_ms = self.rules.tick_ms.max(1);
        let tick_index = u64::try_from(self.world_time_ms.div_euclid(tick_ms)).unwrap_or(0);
        if let Some(state) = market.skus.get_mut(sku) {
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
        let state = self
            .market
            .ensure_state_with_boom_protection(sku, &self.world_events.active_booms)?;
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
        let state = self
            .market
            .ensure_state_with_boom_protection(sku, &self.world_events.active_booms)?;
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
        now_ms: i64,
    ) -> Result<crate::tape::TapeEntry, WorldError> {
        self.record_venue_print_with_reference_impact(
            sku,
            qty,
            unit_price_cents,
            gross_cents,
            venue,
            buyer_id,
            seller_id,
            side,
            related_ids,
            fee_cents,
            true,
            now_ms,
        )
    }

    /// Same tape/candle/volume/FVM-visible print path with an explicit toggle
    /// for reference impact. Promo Vault retail prices are derived from
    /// reference, so feeding them back through `apply_tape_print` creates a
    /// self-referential devaluation loop; promo prints keep the tape/candles
    /// actual price but skip `apply_tape_print`.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn record_venue_print_with_reference_impact(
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
        apply_reference_impact: bool,
        now_ms: i64,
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
        self.apply_venue_print_effect(
            sku,
            qty,
            unit_price_cents,
            gross_cents,
            venue,
            side,
            apply_reference_impact,
        )?;
        self.emit_venue_print_signals(&entry, trade_id);
        self.cancel_overpriced_automated_buy_orders_for_sku(sku, now_ms);
        Ok(entry)
    }

    #[allow(clippy::too_many_arguments)]
    fn apply_venue_print_effect(
        &mut self,
        sku: &str,
        qty: u64,
        unit_price_cents: i64,
        gross_cents: i64,
        venue: Venue,
        side: crate::market::OrderSide,
        apply_reference_impact: bool,
    ) -> Result<(), WorldError> {
        let ticks = self.rules.tick_ms.max(1);
        let world_time = self.world_time_ms;
        let tier = self.market.require_seed(sku)?.liquidity_tier.clone();
        let config = &self.rules.valuation;
        let tick_index = u64::try_from(world_time.div_euclid(ticks)).unwrap_or(0);
        let state = self
            .market
            .ensure_state_with_boom_protection(sku, &self.world_events.active_booms)?;
        state.last_dynamics_tick = tick_index;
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
        if apply_reference_impact {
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
        }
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

#[cfg(test)]
mod tests {
    use std::collections::{BTreeMap, BTreeSet};

    use super::*;
    use crate::market::{MAX_TOUCHED_SKU_STATES, SkuMarketState};
    use crate::world::{World, initialize_new_world};
    use crate::world_events::BoomRuntime;

    const TEST_T0: i64 = 1_700_006_400_000;

    fn supply_test_world() -> World {
        let (catalog, content) = crate::test_support::load_curated_catalog_and_content();
        let mut world =
            initialize_new_world(&catalog, &content, &content.config, 730, TEST_T0).expect("world");
        let template = world
            .market
            .seeds
            .iter()
            .next()
            .map(|(_, seed)| seed.clone())
            .expect("seed template");
        for idx in 0..320_usize {
            world
                .market
                .seeds
                .insert(format!("b1_synth_{idx:03}"), template.clone());
        }
        world.market.skus.clear();
        for idx in 0..MAX_TOUCHED_SKU_STATES {
            let sku = format!("b1_synth_{idx:03}");
            let mut state =
                SkuMarketState::seeded(1_000_i64.saturating_add(i64::try_from(idx).unwrap_or(0)));
            state.last_dynamics_tick = u64::try_from(idx % 7).unwrap_or(0);
            world.market.skus.insert(sku, state);
        }
        world.world_events.active_booms.push(BoomRuntime::default());
        world
            .world_events
            .active_booms
            .last_mut()
            .expect("boom")
            .targets = vec!["b1_synth_005".to_string()];
        world
    }

    fn reference_apply_supply_shocks(world: &mut World, supply_shocks: BTreeMap<String, i64>) {
        if supply_shocks.is_empty() {
            return;
        }
        let protected: BTreeSet<String> = world
            .world_events
            .active_booms
            .iter()
            .flat_map(|boom| boom.targets.iter().cloned())
            .collect();
        let book_skus: BTreeSet<String> = world.market.book_index.indexed_skus().cloned().collect();
        let preferred = |sku: &str| -> u8 {
            if protected.contains(sku) {
                2
            } else {
                u8::from(book_skus.contains(sku))
            }
        };
        let mut current: BTreeSet<(u8, u64, String)> = world
            .market
            .skus
            .iter()
            .map(|(sku, state)| (preferred(sku), state.last_dynamics_tick, sku.clone()))
            .collect();
        let mut known: BTreeSet<String> = world.market.skus.keys().cloned().collect();
        for sku in supply_shocks.keys() {
            if !world.market.seeds.contains_key(sku) || !known.insert(sku.clone()) {
                continue;
            }
            if current.len() >= MAX_TOUCHED_SKU_STATES
                && let Some(victim) = current.iter().next().cloned()
            {
                current.remove(&victim);
                known.remove(&victim.2);
            }
            current.insert((preferred(sku), 0, sku.clone()));
        }
        let evicted: Vec<String> = world
            .market
            .skus
            .keys()
            .filter(|sku| !known.contains(*sku))
            .cloned()
            .collect();
        for sku in evicted {
            world.market.skus.remove(&sku);
        }
        for (sku, bps) in supply_shocks {
            if !known.contains(&sku) {
                continue;
            }
            let bps = bps.clamp(-1_000, 1_000);
            if !world.market.skus.contains_key(&sku) {
                let Some(seed) = world.market.seeds.get(&sku).cloned() else {
                    continue;
                };
                world
                    .market
                    .skus
                    .insert(sku.clone(), SkuMarketState::seeded(seed.seed_price_cents));
            }
            let _ = world.apply_shock_internal(&sku, bps);
        }
    }

    #[test]
    fn coalesce_supply_shock_entries_matches_ordered_map_sum() {
        let mut entries: Vec<(&str, i64)> = vec![
            ("zeta", -30),
            ("alpha", -50),
            ("alpha", -60),
            ("missing", -900),
            ("alpha", -100),
            ("beta", -5),
        ];
        let coalesced = coalesce_supply_shock_entries(std::mem::take(&mut entries));
        let expected = [
            ("alpha", -210),
            ("beta", -5),
            ("missing", -900),
            ("zeta", -30),
        ];
        assert_eq!(coalesced, expected);
        let mut map: BTreeMap<String, i64> = BTreeMap::new();
        for (sku, shock) in coalesced {
            let entry = map.entry(sku.to_string()).or_insert(0);
            *entry = entry.saturating_add(shock);
        }
        let map_pairs: Vec<(String, i64)> = map.into_iter().collect();
        assert_eq!(
            map_pairs,
            expected
                .into_iter()
                .map(|(sku, shock)| (sku.to_string(), shock))
                .collect::<Vec<_>>()
        );
    }

    #[test]
    fn coalesce_supply_shock_entries_saturates_overflow_like_ordered_map() {
        let entries: Vec<(&str, i64)> = vec![
            ("overflow_up", i64::MAX),
            ("overflow_down", i64::MIN),
            ("overflow_up", 100),
            ("overflow_down", -100),
            ("mixed", 40),
            ("mixed", i64::MAX),
            ("mixed", 25),
        ];
        let coalesced = coalesce_supply_shock_entries(entries.clone());
        let mut expected_map: BTreeMap<&str, i64> = BTreeMap::new();
        for (sku, shock) in entries {
            let entry = expected_map.entry(sku).or_insert(0);
            *entry = entry.saturating_add(shock);
        }
        let expected: Vec<(&str, i64)> = expected_map.into_iter().collect();
        assert_eq!(coalesced, expected);
        assert_eq!(
            coalesced,
            vec![
                ("mixed", i64::MAX),
                ("overflow_down", i64::MIN),
                ("overflow_up", i64::MAX),
            ]
        );
    }

    #[test]
    fn plan_and_apply_supply_shocks_match_legacy_streaming_selection() {
        let new_world = supply_test_world();
        let mut reference_world = new_world.clone();
        let mut world = new_world;

        let keys: Vec<String> = (0..320_i64)
            .map(|idx| format!("b1_synth_{idx:03}"))
            .chain((0..4).map(|idx| format!("b1_missing_seed_{idx}")))
            .collect();
        let mut entries: Vec<(&str, i64)> = vec![
            (keys[200].as_str(), -50),
            (keys[300].as_str(), -30),
            (keys[5].as_str(), -100),
            (keys[200].as_str(), -25),
            (keys[10].as_str(), -60),
        ];
        for key in keys.iter().take(320).skip(256) {
            entries.push((key.as_str(), -40));
        }
        for key in keys.iter().skip(320) {
            entries.push((key.as_str(), -500));
        }

        let coalesced = coalesce_supply_shock_entries(entries);
        let mut expected_map: BTreeMap<String, i64> = BTreeMap::new();
        for (sku, shock) in &coalesced {
            let entry = expected_map.entry((*sku).to_string()).or_insert(0);
            *entry = entry.saturating_add(*shock);
        }
        assert_eq!(
            coalesced
                .iter()
                .map(|(sku, shock)| ((*sku).to_string(), *shock))
                .collect::<Vec<_>>(),
            expected_map
                .iter()
                .map(|(sku, shock)| (sku.clone(), *shock))
                .collect::<Vec<_>>()
        );

        let (evicted, survivors) = world.plan_supply_shocks(&coalesced);
        assert!(
            !evicted.is_empty(),
            "overflow batch must evict touched states"
        );
        assert!(
            survivors
                .iter()
                .any(|(sku, shock)| sku == "b1_synth_005" && *shock == -100),
            "protected boom target must survive with its shock"
        );
        drop(coalesced);
        world.apply_supply_shock_plan(evicted, survivors);
        reference_apply_supply_shocks(&mut reference_world, expected_map);

        assert_eq!(world.market.skus.len(), MAX_TOUCHED_SKU_STATES);
        assert_eq!(world.market, reference_world.market);
    }
}
