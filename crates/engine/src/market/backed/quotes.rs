use std::collections::BTreeMap;

use domain::content::config::MarketMakerConfig;
use domain::enums::TradePlatform;

use super::{
    MARKET_MAKER_ACTOR_ID, MarketMakerStackMergeKey, MarketMakerVenueStatus,
    allocate_level_quantities, current_tick, max_owned_units_per_sku, quote_tick,
};
use crate::error::WorldError;
use crate::market::indicative::{compute_quote_anchor, ladder_prices};
use crate::market::requests::OrderRequest;
use crate::market::state::OrderSide;
use crate::world::World;

impl World {
    pub(super) fn market_maker_any_quote_expired(
        &self,
        config: &MarketMakerConfig,
        _tick_end_ms: i64,
    ) -> bool {
        let actor = &self.market_maker.actor_id;
        let ttl = config.quote_ttl_ticks.max(1);
        let now_tick = current_tick(self);
        self.market_maker.quote_order_ids.iter().any(|id| {
            self.market.orders.get(id).is_some_and(|order| {
                order.owner_id == *actor
                    && order.status.is_open()
                    && now_tick.saturating_sub(quote_tick(self, order.created_at_ms)) >= ttl
            })
        })
    }

    /// Cancels all open MM-owned orders (tracked quotes plus any stray MM
    /// order) quietly and clears the tracked quote list.
    pub(super) fn cancel_market_maker_quotes(&mut self, now_ms: i64) -> usize {
        let actor = if self.market_maker.actor_id.is_empty() {
            MARKET_MAKER_ACTOR_ID.to_string()
        } else {
            self.market_maker.actor_id.clone()
        };
        self.market_maker.quote_order_ids.clear();
        let mut ids: Vec<String> = self
            .market
            .book_index
            .open_ids_for_owner(&actor)
            .cloned()
            .collect();
        ids.sort();
        let mut cancelled = 0usize;
        for id in ids {
            let open = self
                .market
                .orders
                .get(&id)
                .is_some_and(|order| order.owner_id == actor && order.status.is_open());
            if open
                && self
                    .cancel_order_internal(&actor, &id, now_ms, false, true)
                    .is_ok()
            {
                cancelled += 1;
            }
        }
        cancelled
    }

    /// Total owned units/records for one SKU including escrowed ask lots
    /// (stackables) or escrowed instances (uniques still in inventory).
    pub(super) fn market_maker_owned_units(&self, actor: &str, sku: &str, stackable: bool) -> u64 {
        if stackable {
            let free: u64 = self
                .owned_stacks(actor)
                .into_iter()
                .filter(|stack| stack.sku == sku)
                .map(|stack| stack.qty)
                .fold(0u64, u64::saturating_add);
            let escrowed: u64 = self
                .market
                .book_index
                .open_ids_for_owner(actor)
                .filter_map(|id| self.market.orders.get(id))
                .filter(|order| {
                    order.owner_id == actor
                        && order.status.is_open()
                        && order.side == OrderSide::Sell
                        && order.sku == sku
                })
                .flat_map(|order| order.escrow.stack_lots.iter())
                .map(|lot| lot.qty)
                .fold(0u64, u64::saturating_add);
            free.saturating_add(escrowed)
        } else {
            u64::try_from(
                self.owned_instances(actor)
                    .into_iter()
                    .filter(|instance| instance.sku == sku)
                    .count(),
            )
            .unwrap_or(u64::MAX)
        }
    }

    /// Consolidates free, unlocked, non-collateral MM stacks with identical
    /// SKU/origin/promo provenance and identical lock metadata by summing
    /// quantity and cost basis. Keeps deterministic lowest id and drops
    /// duplicate stack records so repeated cancel/return cycles cannot
    /// fragment snapshot inventory without dropping lock scope/expiry.
    fn merge_market_maker_stacks(&mut self, actor: &str) -> usize {
        let now = self.world_time_ms;
        let mut groups: BTreeMap<MarketMakerStackMergeKey, Vec<String>> = BTreeMap::new();
        let stack_ids: Vec<String> = if let Some(ids) = self.indexed_owned_stack_ids(actor) {
            let mut ids: Vec<String> = ids.cloned().collect();
            ids.sort();
            ids
        } else {
            let mut ids: Vec<String> = self
                .inventory
                .stacks
                .values()
                .filter(|stack| stack.owner_id == actor)
                .map(|stack| stack.id.clone())
                .collect();
            ids.sort();
            ids
        };
        for id in stack_ids {
            let Some(stack) = self.inventory.stacks.get(&id) else {
                continue;
            };
            if stack.qty == 0
                || stack.is_collateral()
                || stack.is_locked_for(now, TradePlatform::Market)
                || stack.locker_id.is_some()
            {
                continue;
            }
            let key = (
                stack.sku.clone(),
                stack.effective_origin_source().to_string(),
                stack.promo_purchase,
                stack.unlock_at_ms,
                stack.lock_kind,
                stack.lock_scope,
            );
            groups.entry(key).or_default().push(stack.id.clone());
        }
        let mut merged = 0usize;
        for ids in groups.values_mut() {
            if ids.len() < 2 {
                continue;
            }
            ids.sort();
            let keep = ids[0].clone();
            let mut add_qty = 0u64;
            let mut add_basis = 0i64;
            let mut min_acquired = i64::MAX;
            let mut remove_ids: Vec<(String, String)> = Vec::new();
            for id in ids.iter() {
                let Some(stack) = self.inventory.stacks.get(id) else {
                    continue;
                };
                if id == &keep {
                    min_acquired = min_acquired.min(stack.acquired_at_ms);
                } else {
                    add_qty = add_qty.saturating_add(stack.qty);
                    add_basis = add_basis.saturating_add(stack.cost_basis_total_cents.max(0));
                    min_acquired = min_acquired.min(stack.acquired_at_ms);
                    remove_ids.push((id.clone(), stack.sku.clone()));
                }
            }
            if remove_ids.is_empty() {
                continue;
            }
            if let Some(stack) = self.inventory.stacks.get_mut(&keep) {
                stack.qty = stack.qty.saturating_add(add_qty);
                stack.cost_basis_total_cents =
                    stack.cost_basis_total_cents.saturating_add(add_basis);
                if min_acquired != i64::MAX {
                    stack.acquired_at_ms = min_acquired;
                }
            }
            for (id, sku) in remove_ids {
                if let Some(stack) = self.inventory.stacks.remove(&id) {
                    self.inventory
                        .on_stack_removed(&stack.id, &stack.owner_id, &sku);
                    merged = merged.saturating_add(1);
                }
            }
        }
        merged
    }

    /// Recomputes equity high-water and drawdown, latching circuit breaker
    /// statuses. Returns whether published health fields changed.
    pub(super) fn refresh_market_maker_health(&mut self, _now_ms: i64, _bump: bool) -> bool {
        if !self.market_maker.seeded {
            return false;
        }
        let actor = self.market_maker.actor_id.clone();
        let available = self.owner_available_cash(&actor).max(0);
        let (escrow_cash, _open) = self.market_maker_cash_and_open_orders(&actor);
        let (inventory_value, _basis, _category_max) =
            self.market_maker_inventory_valuation(&actor);
        let equity = available
            .saturating_add(escrow_cash)
            .saturating_add(inventory_value);
        let previous_status = self.market_maker.status;
        let previous_drawdown = self.market_maker.drawdown_bps;
        let previous_hw = self.market_maker.high_water_equity_cents;
        if self.market_maker.status == MarketMakerVenueStatus::Disabled
            && self.market_maker_backed_enabled()
        {
            self.market_maker.status = MarketMakerVenueStatus::Active;
            self.market_maker.requote_pending = true;
        }
        if self.market_maker.high_water_equity_cents <= 0 {
            self.market_maker.high_water_equity_cents = equity.max(0);
        } else if equity > self.market_maker.high_water_equity_cents {
            self.market_maker.high_water_equity_cents = equity;
        }
        let high_water = self.market_maker.high_water_equity_cents.max(0);
        let drawdown_bps = if high_water > 0 {
            let dd = high_water.saturating_sub(equity).max(0);
            crate::valuation::mul_div_sat(dd, 10_000, high_water).max(0)
        } else {
            0
        };
        self.market_maker.drawdown_bps = drawdown_bps;
        if self.market_maker.status == MarketMakerVenueStatus::Active {
            let config = &self.rules.market_maker;
            let max_dd = i64::try_from(config.max_drawdown_bps).unwrap_or(i64::MAX);
            if equity <= 0 {
                self.market_maker.status = MarketMakerVenueStatus::Insolvent;
            } else if available < config.min_reserve_cents {
                self.market_maker.status = MarketMakerVenueStatus::ReserveBreach;
            } else if drawdown_bps >= max_dd {
                self.market_maker.status = MarketMakerVenueStatus::HaltedDrawdown;
            }
        }
        self.market_maker.status != previous_status
            || self.market_maker.drawdown_bps != previous_drawdown
            || self.market_maker.high_water_equity_cents != previous_hw
    }

    pub(super) fn market_maker_cash_and_open_orders(&self, actor: &str) -> (i64, usize) {
        let mut escrow_cash = 0i64;
        let mut open = 0usize;
        for order in self
            .market
            .book_index
            .open_ids_for_owner(actor)
            .filter_map(|id| self.market.orders.get(id))
        {
            if order.owner_id == actor && order.status.is_open() && order.remaining_qty > 0 {
                open = open.saturating_add(1);
                escrow_cash = escrow_cash.saturating_add(order.escrow.cash_cents.max(0));
            }
        }
        (escrow_cash, open)
    }

    pub(super) fn market_maker_inventory_valuation(&self, actor: &str) -> (i64, i64, i64) {
        let mut value = 0i64;
        let mut basis = 0i64;
        let mut by_category: BTreeMap<String, i64> = BTreeMap::new();
        for instance in self.owned_instances(actor) {
            let item_value = crate::vault::instance_value_cents(self, instance).max(0);
            value = value.saturating_add(item_value);
            basis = basis.saturating_add(instance.cost_basis_cents.max(0));
            let category = self
                .catalog
                .sku(&instance.sku)
                .map_or_else(|| "unknown".to_string(), |meta| meta.category.clone());
            let entry = by_category.entry(category).or_insert(0);
            *entry = entry.saturating_add(item_value);
        }
        for stack in self.owned_stacks(actor) {
            let unit = crate::vault::stack_unit_value_cents(self, &stack.sku).max(0);
            let qty = i64::try_from(stack.qty).unwrap_or(i64::MAX);
            let item_value = unit.saturating_mul(qty);
            value = value.saturating_add(item_value);
            basis = basis.saturating_add(stack.cost_basis_total_cents.max(0));
            let category = self
                .catalog
                .sku(&stack.sku)
                .map_or_else(|| "unknown".to_string(), |meta| meta.category.clone());
            let entry = by_category.entry(category).or_insert(0);
            *entry = entry.saturating_add(item_value);
        }
        for order in self
            .market
            .book_index
            .open_ids_for_owner(actor)
            .filter_map(|id| self.market.orders.get(id))
        {
            if order.owner_id != actor || !order.status.is_open() {
                continue;
            }
            if order.side == OrderSide::Sell {
                for lot in &order.escrow.stack_lots {
                    if lot.qty == 0 {
                        continue;
                    }
                    let unit = crate::vault::stack_unit_value_cents(self, &lot.sku).max(0);
                    let qty = i64::try_from(lot.qty).unwrap_or(i64::MAX);
                    let item_value = unit.saturating_mul(qty);
                    value = value.saturating_add(item_value);
                    basis = basis.saturating_add(lot.cost_basis_cents.max(0));
                    let category = self
                        .catalog
                        .sku(&lot.sku)
                        .map_or_else(|| "unknown".to_string(), |meta| meta.category.clone());
                    let entry = by_category.entry(category).or_insert(0);
                    *entry = entry.saturating_add(item_value);
                }
            } else if order.side == OrderSide::Buy {
                let category = self
                    .catalog
                    .sku(&order.sku)
                    .map_or_else(|| "unknown".to_string(), |meta| meta.category.clone());
                let entry = by_category.entry(category).or_insert(0);
                *entry = entry.saturating_add(order.escrow.cash_cents.max(0));
            }
        }
        let category_max = by_category.values().copied().max().unwrap_or(0);
        (value, basis, category_max)
    }

    fn market_maker_category_inventory_values(&self, actor: &str) -> BTreeMap<String, i64> {
        let mut by_category: BTreeMap<String, i64> = BTreeMap::new();
        for instance in self.owned_instances(actor) {
            let item_value = crate::vault::instance_value_cents(self, instance).max(0);
            let category = self
                .catalog
                .sku(&instance.sku)
                .map_or_else(|| "unknown".to_string(), |meta| meta.category.clone());
            let entry = by_category.entry(category).or_insert(0);
            *entry = entry.saturating_add(item_value);
        }
        for stack in self.owned_stacks(actor) {
            let unit = crate::vault::stack_unit_value_cents(self, &stack.sku).max(0);
            let qty = i64::try_from(stack.qty).unwrap_or(i64::MAX);
            let category = self
                .catalog
                .sku(&stack.sku)
                .map_or_else(|| "unknown".to_string(), |meta| meta.category.clone());
            let entry = by_category.entry(category).or_insert(0);
            *entry = entry.saturating_add(unit.saturating_mul(qty));
        }
        for order in self
            .market
            .book_index
            .open_ids_for_owner(actor)
            .filter_map(|id| self.market.orders.get(id))
        {
            if order.owner_id != actor || !order.status.is_open() || order.side != OrderSide::Sell {
                continue;
            }
            for lot in &order.escrow.stack_lots {
                if lot.qty == 0 {
                    continue;
                }
                let unit = crate::vault::stack_unit_value_cents(self, &lot.sku).max(0);
                let qty = i64::try_from(lot.qty).unwrap_or(i64::MAX);
                let category = self
                    .catalog
                    .sku(&lot.sku)
                    .map_or_else(|| "unknown".to_string(), |meta| meta.category.clone());
                let entry = by_category.entry(category).or_insert(0);
                *entry = entry.saturating_add(unit.saturating_mul(qty));
            }
        }
        by_category
    }

    fn external_top_of_book_for_market_maker(
        &self,
        actor: &str,
    ) -> BTreeMap<String, (Option<i64>, Option<i64>)> {
        crate::valuation::top_of_book_by_sku_excluding(&self.market, actor)
            .into_iter()
            .map(|(sku, (bid, ask))| {
                (
                    sku,
                    (bid.map(|(price, _)| price), ask.map(|(price, _)| price)),
                )
            })
            .collect()
    }

    /// Cancels existing MM quotes and posts fresh real limit orders around
    /// the current effective FVM/reference using the shared indicative
    /// spread/tier/confidence/volatility math and bounded inventory/cash caps.
    ///
    /// # Errors
    ///
    /// Returns engine errors only for unexpected state failures; individual
    /// unaffordable/unavailable levels are skipped safely.
    #[allow(clippy::too_many_lines)]
    pub fn requote_market_maker(
        &mut self,
        now_ms: i64,
        bump_revision: bool,
    ) -> Result<(), WorldError> {
        if !self.market_maker.seeded || !self.market_maker_backed_enabled() {
            return Ok(());
        }
        if self.market_maker.status != MarketMakerVenueStatus::Active {
            let cancelled = self.cancel_market_maker_quotes(now_ms);
            if bump_revision && cancelled > 0 {
                self.revision = self.revision.saturating_add(1);
            }
            return Ok(());
        }
        self.market_maker_requoting = true;
        let result = self.requote_market_maker_inner(now_ms, bump_revision);
        self.market_maker_requoting = false;
        result
    }

    #[allow(clippy::too_many_lines)]
    fn requote_market_maker_inner(
        &mut self,
        now_ms: i64,
        bump_revision: bool,
    ) -> Result<(), WorldError> {
        let config = self.rules.market_maker.clone();
        let actor = self.market_maker.actor_id.clone();
        let active = self.market_maker.active_skus.clone();
        let cancelled = self.cancel_market_maker_quotes(now_ms);
        let _ = self.merge_market_maker_stacks(&actor);
        let mut placed = 0usize;
        let external_books = self.external_top_of_book_for_market_maker(&actor);
        let available_cash = self.owner_available_cash(&actor).max(0);
        let reserve = config.min_reserve_cents.max(0);
        let mut cash_budget = available_cash.saturating_sub(reserve).max(0);
        let max_pending = self.rules.max_pending_orders.max(1);
        let mut open_orders = self.open_order_count(&actor);
        let (inventory_value, _basis, _category_max) =
            self.market_maker_inventory_valuation(&actor);
        let mut committed_total = 0i64;
        let category_inventory_values = self.market_maker_category_inventory_values(&actor);
        let mut category_committed: BTreeMap<String, i64> = BTreeMap::new();
        let weights = config.level_qty_weights_bps.clone();
        let level_count = usize::from(config.levels_per_side.clamp(1, 5));
        let step_bps = i64::try_from(config.level_step_bps)
            .unwrap_or(i64::MAX)
            .max(0);

        for sku in &active {
            if open_orders >= max_pending {
                break;
            }
            if !self.is_sku_tradable(sku) {
                continue;
            }
            let Some(meta) = self.catalog.sku(sku).cloned() else {
                continue;
            };
            let Some(anchor) = compute_quote_anchor(self, sku)? else {
                continue;
            };
            let (bid_prices, ask_prices) =
                ladder_prices(anchor.mid_cents, anchor.spread_bps, level_count, step_bps);
            let (mut bid_prices, mut ask_prices) = (bid_prices, ask_prices);
            let external = external_books.get(sku).copied().unwrap_or((None, None));
            if let Some(ext_ask) = external.1 {
                let cap = ext_ask.saturating_sub(1).max(0);
                if let Some(first) = bid_prices.first_mut() {
                    *first = (*first).min(cap);
                }
                for index in 1..bid_prices.len() {
                    let previous = bid_prices[index - 1];
                    bid_prices[index] = bid_prices[index].min(previous.saturating_sub(1));
                }
                bid_prices.retain(|price| *price > 0);
            }
            if let Some(ext_bid) = external.0 {
                let floor = ext_bid.saturating_add(1).max(1);
                if let Some(first) = ask_prices.first_mut() {
                    *first = (*first).max(floor);
                }
                for index in 1..ask_prices.len() {
                    let previous = ask_prices[index - 1];
                    ask_prices[index] = ask_prices[index].max(previous.saturating_add(1));
                }
            }
            // Promo/clearance guard: never rest an MM bid above the shared
            // promo-aware max buy price (active promo sale floor or overhang
            // ramp), so buying a promo/clearance unit cannot yield a riskless
            // profit by selling straight into a stale MM bid.
            bid_prices = bid_prices
                .into_iter()
                .filter_map(|price| {
                    let capped = self.automated_max_buy_price(sku, price);
                    (capped > 0).then_some(price.min(capped))
                })
                .collect();
            for index in 1..bid_prices.len() {
                let previous = bid_prices[index - 1];
                bid_prices[index] = bid_prices[index].min(previous.saturating_sub(1));
            }
            bid_prices.retain(|price| *price > 0);
            if let (Some(best_bid), Some(best_ask)) =
                (bid_prices.first().copied(), ask_prices.first().copied())
                && best_bid >= best_ask
            {
                // Keep the venue strictly non-crossing; drop bids at/above
                // the best ask (or shift below the ask when possible).
                if best_ask > 1 {
                    bid_prices[0] = best_ask - 1;
                    for index in 1..bid_prices.len() {
                        let previous = bid_prices[index - 1];
                        bid_prices[index] = bid_prices[index].min(previous.saturating_sub(1));
                    }
                    bid_prices.retain(|price| *price > 0);
                } else {
                    bid_prices.clear();
                }
            }
            let stackable = meta.stackable;
            let category = meta.category.clone();

            // Ask side: only real owned unlocked inventory, bounded by config.
            let available_units =
                self.available_units_for(TradePlatform::Market, &actor, sku, stackable);
            let ask_cap = if stackable {
                config.stack_units.clamp(1, 1_000)
            } else {
                config.unique_units_per_side.clamp(1, 100)
            };
            let ask_total = available_units.min(ask_cap);
            let ask_quantities = allocate_level_quantities(ask_total, ask_prices.len(), &weights);

            // Bid side: bounded units, cash above reserve, inventory/category caps.
            let bid_cap = if stackable {
                config.stack_units.clamp(1, 1_000)
            } else {
                config.unique_units_per_side.clamp(1, 100)
            };
            let owned_units = self.market_maker_owned_units(&actor, sku, stackable);
            let owned_cap = max_owned_units_per_sku(&config, stackable);
            let owned_headroom = owned_cap.saturating_sub(owned_units);
            let bid_total = bid_cap.min(owned_headroom).min(max_pending);
            let bid_quantities = allocate_level_quantities(bid_total, bid_prices.len(), &weights);
            let category_inventory = category_inventory_values
                .get(&category)
                .copied()
                .unwrap_or(0);
            for (price, qty) in bid_prices.iter().copied().zip(bid_quantities) {
                if qty == 0 || open_orders >= max_pending {
                    continue;
                }
                let category_bid_committed =
                    category_committed.get(&category).copied().unwrap_or(0);
                let mut qty = qty;
                // Cash constraint above reserve.
                let cash_affordable = if price > 0 {
                    u64::try_from((cash_budget / price).max(0)).unwrap_or(0)
                } else {
                    0
                };
                qty = qty.min(cash_affordable);
                // Inventory total/category exposure headroom.
                let remaining_total = config
                    .max_inventory_value_cents
                    .saturating_sub(inventory_value)
                    .saturating_sub(committed_total)
                    .max(0);
                let remaining_category = config
                    .category_exposure_cents
                    .saturating_sub(category_inventory)
                    .saturating_sub(category_bid_committed)
                    .max(0);
                let headroom = remaining_total.min(remaining_category);
                let exposure_affordable = if price > 0 {
                    u64::try_from((headroom / price).max(0)).unwrap_or(0)
                } else {
                    0
                };
                qty = qty.min(exposure_affordable);
                if qty == 0 {
                    continue;
                }
                let qty_i64 = i64::try_from(qty).unwrap_or(i64::MAX);
                let notional = price.saturating_mul(qty_i64);
                let request = OrderRequest {
                    kind: "limit".to_string(),
                    side: "buy".to_string(),
                    sku: sku.clone(),
                    price_cents: Some(price),
                    qty: qty_i64,
                    ..OrderRequest::default()
                };
                if let Ok(outcome) = self.place_order_internal(
                    &actor,
                    &request,
                    &crate::market::MarketOrderSelection::default(),
                    now_ms,
                    false,
                ) && outcome.order.status.is_open()
                    && outcome.order.remaining_qty > 0
                {
                    self.market_maker
                        .quote_order_ids
                        .push(outcome.order.id.clone());
                    open_orders = open_orders.saturating_add(1);
                    placed = placed.saturating_add(1);
                    cash_budget = cash_budget.saturating_sub(notional).max(0);
                    committed_total = committed_total.saturating_add(notional);
                    let entry = category_committed.entry(category.clone()).or_insert(0);
                    *entry = entry.saturating_add(notional);
                }
            }

            for (price, qty) in ask_prices.iter().copied().zip(ask_quantities) {
                if qty == 0 || open_orders >= max_pending {
                    continue;
                }
                let qty_i64 = i64::try_from(qty).unwrap_or(i64::MAX);
                let request = OrderRequest {
                    kind: "limit".to_string(),
                    side: "sell".to_string(),
                    sku: sku.clone(),
                    price_cents: Some(price),
                    qty: qty_i64,
                    ..OrderRequest::default()
                };
                if let Ok(outcome) = self.place_order_internal(
                    &actor,
                    &request,
                    &crate::market::MarketOrderSelection::default(),
                    now_ms,
                    false,
                ) && outcome.order.status.is_open()
                    && outcome.order.remaining_qty > 0
                {
                    self.market_maker
                        .quote_order_ids
                        .push(outcome.order.id.clone());
                    open_orders = open_orders.saturating_add(1);
                    placed = placed.saturating_add(1);
                }
            }
        }
        // Quote lifecycle/tick bookkeeping always uses deterministic world
        // game time, never the wall-clock `now_ms` passed for ledger notes.
        let quote_now_ms = self.world_time_ms;
        let tick_index = quote_tick(self, quote_now_ms);
        let changed = cancelled > 0
            || placed > 0
            || self.market_maker.last_requote_tick != tick_index
            || self.market_maker.requote_pending;
        self.market_maker.last_requote_tick = tick_index;
        self.market_maker.quote_generation = self.market_maker.quote_generation.saturating_add(1);
        self.market_maker.last_quote_at_ms = quote_now_ms;
        self.market_maker.requote_pending = false;
        if bump_revision && changed {
            self.revision = self.revision.saturating_add(1);
        }
        Ok(())
    }
}
