use std::collections::{BTreeMap, BTreeSet};

use domain::content::config::MarketMakerConfig;
use domain::rng::StreamRng;

use super::{
    MARKET_MAKER_ACTOR_ID, MARKET_MAKER_SEED_SOURCE, MAX_BACKED_MARKET_MAKER_ACTIVE_SKUS,
    MarketMakerVenueState, MarketMakerVenueStatus, current_tick, effective_seed_price,
    liquidity_rank, quote_tick,
};
use crate::error::WorldError;
use crate::market::state::OrderSide;
use crate::vault::floats::draw_unique_float_attributes;
use crate::venues::ActorVenueAccount;
use crate::world::World;

impl World {
    /// Whether the backed venue is eligible to operate in this world
    /// (large virtual-stock catalog only, same threshold as virtual stock).
    #[must_use]
    pub fn market_maker_backed_enabled(&self) -> bool {
        // T35: the legacy single-actor backed venue (`market_maker_core`) is
        // retired from executable paths. Retained only for summary/migration
        // compatibility; executable liquidity comes from T28 desks.
        false
    }

    /// Deterministic bounded active SKU selection from the full catalog.
    ///
    /// Ranks stackables and normal-edition unique variants separately by live
    /// `PriceBook` reference presence, liquidity tier, seed price and SKU id,
    /// then interleaves both groups up to `max_active_skus` (hard cap 128).
    #[must_use]
    pub fn select_market_maker_active_skus(&self) -> Vec<String> {
        let cap = usize::from(self.rules.market_maker.max_active_skus)
            .clamp(1, MAX_BACKED_MARKET_MAKER_ACTIVE_SKUS);
        let mut stackables: Vec<(u8, u8, i64, String)> = Vec::new();
        let mut uniques: Vec<(u8, u8, i64, String)> = Vec::new();
        for (sku, meta) in &self.catalog.skus {
            if !self.is_sku_tradable(sku) {
                continue;
            }
            let Some(seed) = self.market.seeds.get(sku) else {
                continue;
            };
            let live_rank = u8::from(!self.market.pricebook_references.contains_key(sku));
            let tier_rank = liquidity_rank(&seed.liquidity_tier);
            let price = seed.seed_price_cents.max(1);
            let entry = (live_rank, tier_rank, price, sku.clone());
            if meta.stackable {
                stackables.push(entry);
            } else if matches!(meta.edition.as_deref(), None | Some("normal")) {
                uniques.push(entry);
            }
        }
        stackables.sort();
        uniques.sort();
        let mut selected = Vec::with_capacity(cap);
        let mut stack_iter = stackables.into_iter();
        let mut unique_iter = uniques.into_iter();
        while selected.len() < cap {
            let mut progressed = false;
            if let Some((_, _, _, sku)) = stack_iter.next() {
                selected.push(sku);
                progressed = true;
                if selected.len() >= cap {
                    break;
                }
            }
            if let Some((_, _, _, sku)) = unique_iter.next() {
                selected.push(sku);
                progressed = true;
            }
            if !progressed {
                break;
            }
        }
        selected
    }

    /// Seeds the backed venue once in full-catalog mode:
    /// - funds the dedicated venue account with configured capital exactly once;
    /// - picks bounded active SKUs deterministically;
    /// - mints real stackable stacks / unique instances within inventory and
    ///   category exposure caps;
    /// - posts real limit bids/asks through the standard escrow pipeline.
    ///
    /// No-op in curated worlds, when disabled, or when already seeded.
    ///
    /// # Errors
    ///
    /// Returns engine errors only for impossible inventory/order failures.
    pub fn hydrate_market_maker(&mut self) -> Result<(), WorldError> {
        self.inventory.ensure_owner_index();
        // T35 migration/cleanup: legacy single-actor venue seeding is retired.
        // Any persisted legacy venue state is switched to Disabled and all of
        // its open executable order escrow is cancelled/returned once.
        if self.market_maker.seeded {
            let actor = if self.market_maker.actor_id.trim().is_empty() {
                MARKET_MAKER_ACTOR_ID.to_string()
            } else {
                self.market_maker.actor_id.clone()
            };
            let mut ids: Vec<String> = self
                .market
                .book_index
                .open_ids_for_owner(&actor)
                .cloned()
                .collect();
            ids.sort();
            for id in ids {
                let open = self
                    .market
                    .orders
                    .get(&id)
                    .is_some_and(|order| order.owner_id == actor && order.status.is_open());
                if open {
                    let _ =
                        self.cancel_order_internal(&actor, &id, self.world_time_ms, false, true);
                }
            }
            self.market_maker.quote_order_ids.clear();
            self.market_maker.active_skus.clear();
            self.market_maker.requote_pending = false;
            self.market_maker.status = MarketMakerVenueStatus::Disabled;
            // Fully clear the retired legacy marker so summaries/reloads do
            // not report a seeded executable venue.
            self.market_maker.replace(MarketMakerVenueState::default());
        }
        Ok(())
    }

    #[allow(dead_code)]
    #[allow(clippy::too_many_lines)]
    fn seed_market_maker(&mut self) -> Result<(), WorldError> {
        let config = self.rules.market_maker.clone();
        let actor = MARKET_MAKER_ACTOR_ID.to_string();
        let active = self.select_market_maker_active_skus();
        // The venue wallet is funded explicitly through the tracked external
        // macro ledger exactly once with configured capital.
        crate::economy::open_venue_account(self, &actor)?;
        crate::economy::fund_external_contribution(
            self,
            &actor,
            domain::enums::Wallet::Market,
            config.capital_cents.max(0),
            crate::economy::ExternalFundingKind::VenueSeed,
            Some("backed_market_maker_capital".to_string()),
            "Backed Market Maker initial capital",
            self.world_time_ms,
        )?;
        self.market_maker.replace(MarketMakerVenueState {
            seeded: true,
            actor_id: actor.clone(),
            active_skus: active.clone(),
            quote_order_ids: Vec::new(),
            last_requote_tick: current_tick(self),
            quote_generation: 0,
            high_water_equity_cents: config.capital_cents.max(0),
            initial_capital_cents: config.capital_cents.max(0),
            seeded_inventory_basis_cents: 0,
            drawdown_bps: 0,
            status: MarketMakerVenueStatus::Active,
            requote_pending: false,
            last_quote_at_ms: self.world_time_ms,
        });
        for sku in &active {
            self.market
                .ensure_state_with_boom_protection(sku, &self.world_events.active_booms)?;
        }
        let basis = self.seed_market_maker_inventory(&actor, &active, &config)?;
        self.market_maker.seeded_inventory_basis_cents = basis;
        // Establish initial high-water equity after inventory seeding.
        self.refresh_market_maker_health(self.world_time_ms, false);
        if self.market_maker.status == MarketMakerVenueStatus::Active {
            self.requote_market_maker(self.world_time_ms, false)?;
        }
        Ok(())
    }

    #[allow(dead_code)]
    #[allow(clippy::too_many_lines)]
    fn seed_market_maker_inventory(
        &mut self,
        actor: &str,
        active: &[String],
        config: &MarketMakerConfig,
    ) -> Result<i64, WorldError> {
        let mut total_basis = 0i64;
        let mut category_basis: BTreeMap<String, i64> = BTreeMap::new();
        for sku in active {
            if !self.is_sku_tradable(sku) {
                continue;
            }
            let Some(meta) = self.catalog.sku(sku).cloned() else {
                continue;
            };
            let unit_price = effective_seed_price(self, sku);
            let units = if meta.stackable {
                config.stack_units.clamp(1, 1_000)
            } else {
                config.unique_units_per_side.clamp(1, 100)
            };
            let estimated = unit_price.saturating_mul(i64::try_from(units).unwrap_or(i64::MAX));
            let category = meta.category.clone();
            let category_used = category_basis.get(&category).copied().unwrap_or(0);
            if total_basis.saturating_add(estimated) > config.max_inventory_value_cents
                || category_used.saturating_add(estimated) > config.category_exposure_cents
            {
                continue;
            }
            if meta.stackable {
                let qty = units;
                if qty == 0 {
                    continue;
                }
                self.mint_stack(
                    actor,
                    sku,
                    qty,
                    estimated,
                    MARKET_MAKER_SEED_SOURCE,
                    None,
                    None,
                )?;
            } else {
                let mut rng = StreamRng::derive(
                    self.seed,
                    "market_maker_seed",
                    crate::util::fnv1a(format!("{actor}:{sku}").as_bytes()),
                );
                let mut seen_attrs: BTreeSet<(i64, u32)> = BTreeSet::new();
                for _ in 0..units {
                    let (float_micro, pattern_seed) = draw_unique_float_attributes(
                        &mut rng,
                        meta.min_float_micro,
                        meta.max_float_micro,
                        meta.wear.as_deref(),
                        |float, seed| seen_attrs.contains(&(float, seed)),
                    );
                    let (float_micro, pattern_seed) =
                        crate::vault::unique::normalize_unique_attributes(
                            &meta,
                            float_micro,
                            pattern_seed,
                        );
                    seen_attrs.insert((float_micro, pattern_seed));
                    let id = self.mint_instance(
                        actor,
                        sku,
                        float_micro,
                        meta.wear.clone(),
                        meta.edition.clone(),
                        unit_price,
                        MARKET_MAKER_SEED_SOURCE,
                        None,
                        None,
                    )?;
                    let (tier, label) = crate::vault::unique::unique_pattern_attributes(
                        &self.catalog,
                        &meta,
                        sku,
                        pattern_seed,
                    );
                    self.apply_instance_attributes(&id, pattern_seed, tier, label);
                }
            }
            total_basis = total_basis.saturating_add(estimated);
            category_basis.insert(category, category_used.saturating_add(estimated));
        }
        Ok(total_basis)
    }

    #[allow(dead_code)]
    #[allow(clippy::too_many_lines)]
    fn reconcile_market_maker_hydration(&mut self) {
        let actor = if self.market_maker.actor_id.trim().is_empty() {
            MARKET_MAKER_ACTOR_ID.to_string()
        } else {
            self.market_maker.actor_id.clone()
        };
        if self.market_maker.actor_id != actor {
            self.market_maker.actor_id.clone_from(&actor);
        }
        if !self.venue_accounts.accounts.contains_key(&actor) {
            let market = self
                .market
                .actor_cash
                .get(&actor)
                .copied()
                .unwrap_or(0)
                .max(0);
            self.venue_accounts.accounts.insert(
                actor.clone(),
                ActorVenueAccount {
                    market_cents: market,
                    vault_cents: 0,
                },
            );
            self.market.actor_cash.insert(actor.clone(), market);
        }
        // Keep active SKUs bounded/deduplicated; preserve persisted order.
        let max_active = usize::from(self.rules.market_maker.max_active_skus)
            .clamp(1, MAX_BACKED_MARKET_MAKER_ACTIVE_SKUS);
        let mut seen = BTreeSet::new();
        let tradable_active: BTreeSet<String> = self
            .market_maker
            .active_skus
            .iter()
            .filter(|sku| self.is_sku_tradable(sku))
            .cloned()
            .collect();
        self.market_maker
            .active_skus
            .retain(|sku| seen.insert(sku.clone()) && tradable_active.contains(sku));
        self.market_maker.active_skus.truncate(max_active);
        let active = self.market_maker.active_skus.clone();
        for sku in &active {
            let _ = self
                .market
                .ensure_state_with_boom_protection(sku, &self.world_events.active_booms);
        }
        // Drop terminal/missing quote ids. Stray open MM orders are never
        // adopted: when inactive all open MM orders are cancelled, and when
        // active only orders tracked in quote_order_ids are retained (any
        // untracked stray is cancelled deterministically).
        let mut dedup = BTreeSet::new();
        let active_set: BTreeSet<&str> = self
            .market_maker
            .active_skus
            .iter()
            .map(String::as_str)
            .collect();
        let mut ids: Vec<String> = self
            .market_maker
            .quote_order_ids
            .iter()
            .filter(|id| {
                dedup.insert((*id).clone())
                    && self.market.orders.get(*id).is_some_and(|order| {
                        order.owner_id == actor
                            && order.status.is_open()
                            && self.is_sku_tradable(&order.sku)
                            && active_set.contains(order.sku.as_str())
                    })
            })
            .cloned()
            .collect();
        let status_active = self.market_maker.status == MarketMakerVenueStatus::Active;
        let tracked: BTreeSet<String> = ids.iter().cloned().collect();
        let mut stray: Vec<String> = self
            .market
            .book_index
            .open_ids_for_owner(&actor)
            .filter(|id| !status_active || !tracked.contains(*id))
            .cloned()
            .collect();
        stray.sort();
        if !status_active {
            ids.clear();
        }
        for id in stray {
            if let Some(order) = self.market.orders.get(&id).cloned()
                && order.status.is_open()
                && self
                    .cancel_order_internal(&actor, &id, self.world_time_ms, false, true)
                    .is_ok()
            {
                // Stray open order cancelled during reconciliation.
            }
        }
        if !status_active {
            ids.clear();
        }
        // Bound retained quote ids deterministically.
        let max_orders = max_active
            .saturating_mul(usize::from(self.rules.market_maker.levels_per_side).max(1))
            .saturating_mul(2);
        if ids.len() > max_orders {
            let excess: Vec<String> = ids.split_off(max_orders);
            for id in excess {
                if let Some(order) = self.market.orders.get(&id).cloned()
                    && order.status.is_open()
                {
                    let _ =
                        self.cancel_order_internal(&actor, &id, self.world_time_ms, false, true);
                }
            }
        }
        self.market_maker.quote_order_ids = ids;
    }

    /// Reconciliation after a `PriceBook` apply/rotation. Cancels stale MM
    /// quotes and requotes existing inventory/cash without minting or
    /// double-escaping anything.
    pub fn on_market_maker_pricebook_applied(&mut self) {
        if !self.market_maker.seeded
            || !self.market_maker_backed_enabled()
            || self.market_maker.status != MarketMakerVenueStatus::Active
        {
            return;
        }
        // Reconcile against the new refs/tiers; no revision bump here because
        // apply_pricebook bumps once at the end of the mutation.
        let _ = self.requote_market_maker(self.world_time_ms, false);
    }

    /// Per-tick health/expiry/requote hook called from `on_market_tick`.
    pub fn on_market_maker_tick(&mut self, tick_end_ms: i64) {
        if !self.market_maker.seeded || !self.market_maker_backed_enabled() {
            if self.market_maker.seeded
                && self.market_maker.status == MarketMakerVenueStatus::Active
                && !self.market_maker_backed_enabled()
            {
                self.cancel_market_maker_quotes(tick_end_ms);
                self.market_maker.status = MarketMakerVenueStatus::Disabled;
                self.revision = self.revision.saturating_add(1);
            }
            return;
        }
        let config = self.rules.market_maker.clone();
        let tick_index = quote_tick(self, tick_end_ms);
        // Expire stale quotes past quote_ttl_ticks even before the requote
        // interval, and refresh when health circuit breakers trip.
        let changed = self.refresh_market_maker_health(tick_end_ms, false);
        if self.market_maker.status != MarketMakerVenueStatus::Active {
            let cancelled = self.cancel_market_maker_quotes(tick_end_ms);
            if changed || cancelled > 0 {
                self.revision = self.revision.saturating_add(1);
            }
            return;
        }
        let last = self.market_maker.last_requote_tick;
        let interval_due = tick_index.saturating_sub(last) >= config.requote_interval_ticks.max(1);
        let ttl_due = tick_index.saturating_sub(last) >= config.quote_ttl_ticks.max(1);
        let same_tick = tick_index == last;
        let any_expired = self.market_maker_any_quote_expired(&config, tick_end_ms);
        let active_set: BTreeSet<&str> = self
            .market_maker
            .active_skus
            .iter()
            .map(String::as_str)
            .collect();
        let quote_for_removed_sku = self.market_maker.quote_order_ids.iter().any(|id| {
            self.market.orders.get(id).is_some_and(|order| {
                order.status.is_open()
                    && order.owner_id == self.market_maker.actor_id
                    && !active_set.contains(order.sku.as_str())
            })
        });
        let tracked_ids: BTreeSet<&str> = self
            .market_maker
            .quote_order_ids
            .iter()
            .map(String::as_str)
            .collect();
        let untracked_open = self
            .market
            .book_index
            .open_ids_for_owner(&self.market_maker.actor_id)
            .any(|id| !tracked_ids.contains(id.as_str()));
        let force = self.market_maker.requote_pending
            || any_expired
            || quote_for_removed_sku
            || untracked_open;
        if same_tick && !force {
            if changed {
                self.revision = self.revision.saturating_add(1);
            }
            return;
        }
        if !force && !ttl_due && !interval_due {
            if changed {
                self.revision = self.revision.saturating_add(1);
            }
            return;
        }
        if self.requote_market_maker(tick_end_ms, true).is_err() && changed {
            self.revision = self.revision.saturating_add(1);
        }
    }

    /// Reconciles the backed venue after a promo/clearance change on `sku`:
    /// active MM buy quotes above the promo-aware cap are re-priced (or marked
    /// pending inside a tick). Unrelated or non-binding promos do not churn
    /// quotes.
    pub(crate) fn market_maker_on_promo_change(&mut self, sku: &str, _now_ms: i64) {
        if !self.market_maker.seeded
            || !self.market_maker_backed_enabled()
            || self.market_maker.status != MarketMakerVenueStatus::Active
        {
            return;
        }
        // Hydration campaign/promo generation runs with `seed_only`: never
        // mutate quotes/orders/stack records during revision-free hydration;
        // defer the re-price to the first real tick instead.
        if self.seed_only {
            self.market_maker.requote_pending = true;
            return;
        }
        let actor = self.market_maker.actor_id.clone();
        let affected = self
            .market
            .book_index
            .open_ids_for_owner(&actor)
            .filter_map(|id| self.market.orders.get(id))
            .any(|order| {
                order.owner_id == actor
                    && order.sku == sku
                    && order.side == OrderSide::Buy
                    && order.status.is_open()
                    && order
                        .price_cents
                        .is_some_and(|price| price > self.automated_max_buy_price(sku, price))
            });
        if !affected {
            return;
        }
        if self.tick_in_progress || self.market_maker_requoting {
            self.market_maker.requote_pending = true;
            return;
        }
        let _ = self.requote_market_maker(self.world_time_ms, false);
    }

    /// Immediate requote hook after a non-tick trade touched MM cash/inventory.
    pub(crate) fn market_maker_after_trade(&mut self, now_ms: i64) {
        if !self.market_maker.seeded || !self.market_maker_backed_enabled() {
            return;
        }
        self.market_maker.requote_pending = true;
        if self.tick_in_progress || self.market_maker_requoting {
            return;
        }
        if self.market_maker.status != MarketMakerVenueStatus::Active {
            return;
        }
        // Quiet requote; the enclosing order placement bumps revision once.
        if self.requote_market_maker(now_ms, false).is_ok() {
            self.market_maker.requote_pending = false;
        }
    }
}
