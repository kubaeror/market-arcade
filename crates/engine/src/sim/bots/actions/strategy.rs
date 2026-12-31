#![allow(clippy::wildcard_imports)]
//! Deeper finite-capital bot strategies: attribute-aware sniper valuation and
//! relisting, specialist (capsule/sticker/charm/agent/collectible) trading and
//! opening, and deterministic targeted demand for collectors and whales.
//!
//! Every path is bounded per firm per tick, uses the transient owner index /
//! catalog index instead of scanning the full catalog or inventory, respects
//! trade locks, collateral, weekly budgets, escrow and promo-aware buy caps,
//! and never assumes unfunded external demand or House faucets.

use std::collections::{BTreeMap, BTreeSet};

use super::*;
use crate::inventory::{ItemInstance, ItemStack};
use crate::items::containers::ContainerOpenRequest;
use crate::market::OrderKind;
use crate::sim::bots::{BotBestAsk, BotBookCache};
use crate::vault::supply::SupplyTier;
use crate::vault::unique::pattern_from_phase;
use crate::wanted::{WantedCriteria, WantedStatus};
use domain::enums::TradePlatform;

/// Maximum cached ordering depth inspected per bot decision.
const BOT_BOOK_SAMPLE_DEPTH: usize = 256;
/// Maximum candidates examined per sniper decision.
const BOT_CANDIDATE_LIMIT: usize = 10;
/// Maximum candidates examined per specialist decision (reserves category slots).
const BOT_SPECIALIST_CANDIDATE_LIMIT: usize = 16;
/// Relative cap on inventory index entries inspected by bounded owned queries.
const BOT_OWNED_INSPECT_LIMIT: usize = 64;
/// Maximum wanted ads the collector keeps open.
const COLLECTOR_MAX_OPEN_WANTED: usize = 5;
/// Maximum open targeted buy orders a whale keeps.
const WHALE_MAX_OPEN_TARGET_ORDERS: usize = 3;

/// Result of one bounded container-opening demand action.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) struct ContainerDeepOutcome {
    /// Containers actually opened (bulk opens may exceed 1).
    pub opened_qty: u64,
    /// Total outcome items minted by the open
    pub outcomes: u64,
}

impl ContainerDeepOutcome {
    /// Whether at least one container opened.
    #[must_use]
    pub(crate) const fn opened(self) -> bool {
        self.opened_qty > 0
    }
}

#[derive(Debug, Clone)]
struct DemandTarget {
    sku: String,
    criteria: WantedCriteria,
    premium_bps: i64,
    title: String,
    goal: &'static str,
}

#[derive(Debug, Clone, Copy)]
struct VariantValue {
    fair: i64,
    cashout: i64,
    max_buy: i64,
    target: i64,
}

impl World {
    fn bot_ask_less(a: &BotBestAsk, b: &BotBestAsk) -> bool {
        (a.price_cents, a.seq, a.order_id.as_str()) < (b.price_cents, b.seq, b.order_id.as_str())
    }

    fn bot_ask_insert_sorted(asks: &mut Vec<BotBestAsk>, ask: BotBestAsk) {
        let index = asks.partition_point(|existing| !Self::bot_ask_less(&ask, existing));
        asks.insert(index, ask);
    }

    /// Minimal per-tick bot order-book cache: only the bounded recent-sell
    /// sample is materialized; owner/SKU/ask queries read the order-book index
    /// directly (equivalent to the full cache fallback paths).
    pub(crate) fn bot_book_cache_init_tick(&mut self) {
        let mut cache = BotBookCache::default();
        Self::fill_recent_sell_skus(&self.market.orders, &mut cache.recent_sell_skus);
        self.bots.book_cache = Some(cache);
    }

    fn fill_recent_sell_skus(
        orders: &BTreeMap<String, crate::market::state::Order>,
        out: &mut Vec<String>,
    ) {
        let mut recent_seen: BTreeSet<String> = BTreeSet::new();
        for order in orders.values().rev().take(BOT_BOOK_SAMPLE_DEPTH) {
            if order.side != OrderSide::Sell
                || order.kind != OrderKind::Limit
                || !order.status.is_open()
                || order.remaining_qty == 0
                || order.sku.is_empty()
                || recent_seen.contains(&order.sku)
            {
                continue;
            }
            recent_seen.insert(order.sku.clone());
            out.push(order.sku.clone());
        }
    }

    /// Builds the complete transient bot order-book snapshot once (used by
    /// focused cache tests and parity checks). Every open ask per SKU is
    /// retained in sorted order; later invalidations mark the affected SKU
    /// dirty and force a direct sku-filtered order scan.
    #[cfg(test)]
    pub(crate) fn bot_book_cache_init(&mut self) {
        let mut cache = BotBookCache::default();
        Self::fill_recent_sell_skus(&self.market.orders, &mut cache.recent_sell_skus);
        for order in self.market.orders.values() {
            if order.kind != OrderKind::Limit
                || !order.status.is_open()
                || order.remaining_qty == 0
                || order.sku.is_empty()
            {
                continue;
            }
            let Some(price) = order.price_cents else {
                continue;
            };
            if price <= 0 {
                continue;
            }
            let (open_skus, open_counts) = match order.side {
                OrderSide::Buy => (&mut cache.open_buy_skus, &mut cache.open_buy_counts),
                OrderSide::Sell => (&mut cache.open_sell_skus, &mut cache.open_sell_counts),
            };
            open_skus
                .entry(order.owner_id.clone())
                .or_default()
                .insert(order.sku.clone());
            let count = open_counts.entry(order.owner_id.clone()).or_insert(0);
            *count = count.saturating_add(1);
            if order.side == OrderSide::Sell {
                let ask = BotBestAsk {
                    price_cents: price,
                    seq: order.seq,
                    order_id: order.id.clone(),
                    owner_id: order.owner_id.clone(),
                };
                if let Some(asks) = cache.asks.get_mut(&order.sku) {
                    asks.push(ask);
                } else {
                    cache.asks.insert(order.sku.clone(), vec![ask]);
                }
            }
        }
        for asks in cache.asks.values_mut() {
            asks.sort_by(|a, b| {
                (a.price_cents, a.seq, a.order_id.as_str()).cmp(&(
                    b.price_cents,
                    b.seq,
                    b.order_id.as_str(),
                ))
            });
        }
        cache.maps_ready = true;
        self.bots.book_cache = Some(cache);
    }

    /// Updates the transient book cache after a bot rests an order. Asks are
    /// merged into the complete sorted list only for clean SKUs; dirty SKUs
    /// stay dirty and are read by direct scan.
    pub(crate) fn bot_book_cache_note_placed(&mut self, order_id: &str) {
        let Some(order) = self.market.orders.get(order_id) else {
            return;
        };
        if order.kind != OrderKind::Limit
            || !order.status.is_open()
            || order.remaining_qty == 0
            || order.sku.is_empty()
        {
            return;
        }
        let Some(price) = order.price_cents.filter(|price| *price > 0) else {
            return;
        };
        let owner_id = order.owner_id.clone();
        let sku = order.sku.clone();
        let side = order.side;
        let seq = order.seq;
        let Some(cache) = self.bots.book_cache.as_mut() else {
            return;
        };
        if !cache.maps_ready {
            return;
        }
        match side {
            OrderSide::Buy => {
                cache
                    .open_buy_skus
                    .entry(owner_id.clone())
                    .or_default()
                    .insert(sku);
                let count = cache.open_buy_counts.entry(owner_id).or_insert(0);
                *count = count.saturating_add(1);
            }
            OrderSide::Sell => {
                cache
                    .open_sell_skus
                    .entry(owner_id.clone())
                    .or_default()
                    .insert(sku.clone());
                let count = cache.open_sell_counts.entry(owner_id.clone()).or_insert(0);
                *count = count.saturating_add(1);
                if !cache.dirty_asks.contains(&sku) {
                    let ask = BotBestAsk {
                        price_cents: price,
                        seq,
                        order_id: order_id.to_string(),
                        owner_id,
                    };
                    Self::bot_ask_insert_sorted(cache.asks.entry(sku).or_default(), ask);
                }
            }
        }
    }

    /// Marks one SKU unknown after a fill/cancel changed its book.
    pub(crate) fn bot_book_cache_invalidate_sku(&mut self, sku: &str) {
        if let Some(cache) = self.bots.book_cache.as_mut()
            && cache.maps_ready
        {
            cache.dirty_asks.insert(sku.to_string());
            cache.asks.remove(sku);
        }
    }

    /// Updates the cache after public fills: affected SKUs become dirty and
    /// fully filled maker orders are removed from cached open-order counts.
    pub(crate) fn bot_book_cache_note_trades(&mut self, trades: &[crate::market::TradeView]) {
        if trades.is_empty() {
            return;
        }
        let mut dirty: BTreeSet<String> = BTreeSet::new();
        let mut terminal_makers: Vec<(String, OrderSide, String)> = Vec::new();
        for trade in trades {
            dirty.insert(trade.sku.clone());
            if let Some(maker_id) = &trade.maker_order_id
                && let Some(order) = self.market.orders.get(maker_id)
                && (!order.status.is_open() || order.remaining_qty == 0)
            {
                terminal_makers.push((order.owner_id.clone(), order.side, order.sku.clone()));
            }
        }
        let Some(cache) = self.bots.book_cache.as_mut() else {
            return;
        };
        if !cache.maps_ready {
            return;
        }
        for sku in dirty {
            cache.dirty_asks.insert(sku.clone());
            cache.asks.remove(&sku);
        }
        for (owner_id, side, _sku) in terminal_makers {
            match side {
                OrderSide::Buy => {
                    let count = cache.open_buy_counts.entry(owner_id.clone()).or_insert(0);
                    *count = count.saturating_sub(1);
                    if *count == 0 {
                        cache.open_buy_skus.remove(&owner_id);
                    }
                }
                OrderSide::Sell => {
                    let count = cache.open_sell_counts.entry(owner_id.clone()).or_insert(0);
                    *count = count.saturating_sub(1);
                    if *count == 0 {
                        cache.open_sell_skus.remove(&owner_id);
                    }
                }
            }
        }
    }

    /// Removes all cached open-order entries for one owner after bulk cancel
    /// and marks every affected sell SKU dirty for exact direct reads.
    pub(crate) fn bot_book_cache_clear_owner(&mut self, owner_id: &str) {
        let Some(cache) = self.bots.book_cache.as_mut() else {
            return;
        };
        if !cache.maps_ready {
            return;
        }
        if let Some(skus) = cache.open_sell_skus.remove(owner_id) {
            for sku in skus {
                cache.dirty_asks.insert(sku.clone());
                cache.asks.remove(&sku);
            }
        }
        cache.open_buy_skus.remove(owner_id);
        cache.open_buy_counts.remove(owner_id);
        cache.open_sell_counts.remove(owner_id);
    }

    /// `PriceBook` confidence proxy in bps: live mapped median higher than
    /// fallback/tier-only metadata, neutral when no `PriceBook` was applied.
    #[must_use]
    pub(crate) fn bot_pricebook_confidence_bps(&self, sku: &str) -> i64 {
        if self.applied_pricebook.is_some() {
            if self.market.pricebook_references.contains_key(sku) {
                10_000
            } else if self.market.supply_tiers.contains_key(sku) {
                4_000
            } else {
                3_000
            }
        } else {
            6_500
        }
    }

    /// Effective `PriceBook` supply tier metadata for a SKU when present.
    #[must_use]
    pub(crate) fn bot_supply_tier(&self, sku: &str) -> Option<SupplyTier> {
        self.market.supply_tiers.get(sku).copied()
    }

    /// Whether the SKU is a finite/no-restock supply floor (tier 0 or a
    /// limited container).
    #[must_use]
    pub(crate) fn bot_finite_supply(&self, sku: &str) -> bool {
        self.vault_limited_supply(sku)
            || self.bot_supply_tier(sku).is_some_and(SupplyTier::is_finite)
    }

    /// Whether virtual effective supply is scarce/finite (price-capped or
    /// limited baseline <= 1, or a scarce/finite listing tier).
    #[must_use]
    fn bot_effective_scarce_supply(&self, sku: &str) -> bool {
        if !self.vault_virtual_stock_enabled() {
            return false;
        }
        let tier = self.bot_supply_tier(sku);
        let base = self.vault_virtual_base_stock_for(sku).unwrap_or(u64::MAX);
        crate::vault::supply::is_finite_or_scarce_supply(tier, base)
    }

    /// Extra edge guard in bps demanded when `PriceBook` confidence is lower.
    #[must_use]
    pub(crate) fn bot_confidence_guard_bps(&self, sku: &str) -> i64 {
        let confidence = self.bot_pricebook_confidence_bps(sku);
        if confidence >= 9_000 {
            0
        } else if confidence >= 5_000 {
            150
        } else {
            400
        }
    }

    /// Scarcity-aware premium used for funded demand on finite supply tiers
    /// and price/rarity-capped scarce virtual supply.
    #[must_use]
    pub(crate) fn bot_scarcity_premium_bps(&self, sku: &str) -> i64 {
        if self.bot_finite_supply(sku) {
            return 300;
        }
        if matches!(self.bot_supply_tier(sku), Some(SupplyTier::Scarce))
            || self.bot_effective_scarce_supply(sku)
        {
            return 150;
        }
        0
    }

    /// Fundamental blend of current FVM and the T42 fundamental anchor
    /// (`75% FVM + 25% anchor`), bounded to `[0.5x, 2x]` FVM so agent
    /// valuations stay finite and never rely on FVM alone. Returns plain FVM
    /// when `simulation.fundamentals.enabled` is false.
    #[must_use]
    pub(crate) fn bot_fundamental_fair_cents(&self, sku: &str) -> i64 {
        let fvm = self.sku_fvm_cents(sku).max(1);
        if !self.rules.simulation.fundamentals.enabled {
            return fvm;
        }
        let anchor =
            crate::valuation::fundamental::compute_fundamental_anchor_with_fvm(self, sku, fvm)
                .anchor_cents
                .max(1);
        let blended = mul_div_sat(fvm, 7_500, 10_000)
            .saturating_add(mul_div_sat(anchor, 2_500, 10_000))
            .max(1);
        blended.clamp((fvm / 2).max(1), fvm.saturating_mul(2))
    }

    /// Extra edge guard in bps derived from absolute sparse supply-chain flow
    /// pressure; zero on untouched/disabled SKUs so fresh-world agent behavior
    /// is unchanged while tracked supply-chain actions tighten decisions.
    #[must_use]
    pub(crate) fn bot_fundamental_pressure_guard_bps(&self, sku: &str) -> i64 {
        if !self.rules.simulation.fundamentals.enabled {
            return 0;
        }
        self.fundamental_pressure_bps(sku).abs().clamp(0, 300)
    }

    /// Extra edge guard in bps for tighter `PriceBook` supply tiers on
    /// specialist market buys (tier 0 finite also demands a deeper discount).
    #[must_use]
    pub(crate) fn bot_supply_tier_guard_bps(&self, sku: &str) -> i64 {
        match self.bot_supply_tier(sku) {
            Some(SupplyTier::Finite) => 400,
            Some(SupplyTier::Scarce) => 250,
            Some(SupplyTier::Thin) => 150,
            _ if self.bot_finite_supply(sku) => 400,
            _ if self.bot_effective_scarce_supply(sku) => 250,
            _ => 0,
        }
    }

    /// Bounded list of owned SKUs using the transient owner index.
    #[must_use]
    /// Owned SKUs for `actor_id` from the transient owner index (bounded).
    pub(crate) fn bot_owned_skus_bounded(&self, actor_id: &str, limit: usize) -> Vec<String> {
        let mut out = Vec::new();
        if limit == 0 {
            return out;
        }
        let Some(index) = self.inventory.visible_owner_index() else {
            return out;
        };
        if let Some(by_sku) = index.instances.get(actor_id) {
            for sku in by_sku.keys() {
                if out.len() >= limit {
                    break;
                }
                out.push(sku.clone());
            }
        }
        if out.len() < limit
            && let Some(by_sku) = index.stacks.get(actor_id)
        {
            for sku in by_sku.keys() {
                if out.len() >= limit {
                    break;
                }
                if !out.contains(sku) {
                    out.push(sku.clone());
                }
            }
        }
        out
    }

    /// Owned units of one SKU from the transient owner index.
    #[must_use]
    pub(crate) fn bot_owned_units_indexed(&self, actor_id: &str, sku: &str) -> u64 {
        let Some(index) = self.inventory.visible_owner_index() else {
            return 0;
        };
        let mut total = 0u64;
        if let Some(by_sku) = index.stacks.get(actor_id)
            && let Some(ids) = by_sku.get(sku)
        {
            for id in ids {
                if let Some(stack) = self.inventory.stacks.get(id) {
                    total = total.saturating_add(stack.qty);
                }
            }
        }
        if let Some(by_sku) = index.instances.get(actor_id)
            && let Some(ids) = by_sku.get(sku)
        {
            total = total.saturating_add(
                u64::try_from(
                    ids.iter()
                        .filter(|id| self.inventory.instances.contains_key(*id))
                        .count(),
                )
                .unwrap_or(u64::MAX),
            );
        }
        total
    }

    fn bot_owned_inspect_limit(limit: usize) -> usize {
        limit.saturating_mul(8).clamp(BOT_OWNED_INSPECT_LIMIT, 256)
    }

    fn bot_owned_unlocked_instances_bounded(
        &self,
        actor_id: &str,
        limit: usize,
    ) -> Vec<ItemInstance> {
        let mut out = Vec::new();
        let Some(index) = self.inventory.visible_owner_index() else {
            return out;
        };
        let now = self.world_time_ms;
        let max_inspect = Self::bot_owned_inspect_limit(limit);
        let max_collect = limit.saturating_mul(4).max(limit);
        let mut inspected = 0usize;
        if let Some(by_sku) = index.instances.get(actor_id) {
            'instances: for ids in by_sku.values() {
                for id in ids {
                    if inspected >= max_inspect || out.len() >= max_collect {
                        break 'instances;
                    }
                    inspected += 1;
                    if let Some(instance) = self.inventory.instances.get(id)
                        && !instance.is_escrowed()
                        && !instance.is_collateral()
                        && !instance.is_locked_for(now, TradePlatform::Market)
                    {
                        out.push(instance.clone());
                    }
                }
            }
        }
        out.sort_by(|a, b| {
            (a.source == "bot_initial")
                .cmp(&(b.source == "bot_initial"))
                .then_with(|| a.sku.cmp(&b.sku))
                .then_with(|| a.id.cmp(&b.id))
        });
        out.truncate(limit);
        out
    }

    fn bot_owned_unlocked_stacks_bounded(&self, actor_id: &str, limit: usize) -> Vec<ItemStack> {
        let mut out = Vec::new();
        let Some(index) = self.inventory.visible_owner_index() else {
            return out;
        };
        let now = self.world_time_ms;
        let max_inspect = Self::bot_owned_inspect_limit(limit);
        let max_collect = limit.saturating_mul(4).max(limit);
        let mut inspected = 0usize;
        if let Some(by_sku) = index.stacks.get(actor_id) {
            'stacks: for ids in by_sku.values() {
                for id in ids {
                    if inspected >= max_inspect || out.len() >= max_collect {
                        break 'stacks;
                    }
                    inspected += 1;
                    if let Some(stack) = self.inventory.stacks.get(id)
                        && stack.qty > 0
                        && !stack.is_collateral()
                        && !stack.is_locked_for(now, TradePlatform::Market)
                    {
                        out.push(stack.clone());
                    }
                }
            }
        }
        out.sort_by(|a, b| {
            (a.source == "bot_initial")
                .cmp(&(b.source == "bot_initial"))
                .then_with(|| a.sku.cmp(&b.sku))
                .then_with(|| a.id.cmp(&b.id))
        });
        out.truncate(limit);
        out
    }

    fn bot_open_order_skus(&self, actor_id: &str, side: OrderSide) -> BTreeSet<String> {
        if let Some(cache) = &self.bots.book_cache
            && cache.maps_ready
        {
            let map = match side {
                OrderSide::Buy => &cache.open_buy_skus,
                OrderSide::Sell => &cache.open_sell_skus,
            };
            return map.get(actor_id).cloned().unwrap_or_default();
        }
        let mut skus = BTreeSet::new();
        for order_id in self.market.book_index.open_ids_for_owner(actor_id) {
            let Some(order) = self.market.orders.get(order_id) else {
                continue;
            };
            if order.owner_id == actor_id
                && order.side == side
                && order.status.is_open()
                && order.remaining_qty > 0
            {
                skus.insert(order.sku.clone());
            }
        }
        skus
    }

    fn bot_open_order_count(&self, actor_id: &str, side: Option<OrderSide>) -> usize {
        if let Some(cache) = &self.bots.book_cache
            && cache.maps_ready
        {
            return match side {
                Some(OrderSide::Buy) => cache.open_buy_counts.get(actor_id).copied().unwrap_or(0),
                Some(OrderSide::Sell) => cache.open_sell_counts.get(actor_id).copied().unwrap_or(0),
                None => {
                    cache.open_buy_counts.get(actor_id).copied().unwrap_or(0)
                        + cache.open_sell_counts.get(actor_id).copied().unwrap_or(0)
                }
            };
        }
        self.market
            .book_index
            .open_ids_for_owner(actor_id)
            .filter_map(|order_id| self.market.orders.get(order_id))
            .filter(|order| {
                order.owner_id == actor_id
                    && order.status.is_open()
                    && order.remaining_qty > 0
                    && side.is_none_or(|wanted| order.side == wanted)
            })
            .count()
    }

    fn bot_active_book_skus(
        &self,
        side: OrderSide,
        limit: usize,
        categories: &[&str],
    ) -> Vec<String> {
        let allowed = |sku: &str| {
            if !self.is_sku_tradable(sku) {
                return false;
            }
            categories.is_empty()
                || self
                    .catalog
                    .sku(sku)
                    .is_some_and(|meta| categories.contains(&meta.category.as_str()))
        };
        if side == OrderSide::Sell
            && let Some(cache) = &self.bots.book_cache
        {
            return cache
                .recent_sell_skus
                .iter()
                .filter(|sku| allowed(sku))
                .take(limit)
                .cloned()
                .collect();
        }
        let mut out = Vec::new();
        let mut seen = BTreeSet::new();
        for order in self
            .market
            .orders
            .values()
            .rev()
            .take(BOT_BOOK_SAMPLE_DEPTH)
        {
            if out.len() >= limit {
                break;
            }
            if order.side != side
                || !order.status.is_open()
                || order.remaining_qty == 0
                || order.kind != OrderKind::Limit
                || order.sku.is_empty()
                || !allowed(&order.sku)
            {
                continue;
            }
            if seen.insert(order.sku.clone()) {
                out.push(order.sku.clone());
            }
        }
        out
    }

    #[allow(clippy::too_many_lines)]
    fn bot_candidate_skus(
        &self,
        firm: &BotFirm,
        hot: &[String],
        tick: u64,
        categories: &[&str],
        include_book: bool,
        limit: usize,
    ) -> Vec<String> {
        let limit = if self.rules.simulation.agent_models.enabled {
            let attention = usize::from(self.bot_behavior_profile(firm).attention_limit).max(1);
            limit.max(1).min(attention)
        } else {
            limit.max(1)
        };
        let mut out = Vec::new();
        let mut seen = BTreeSet::new();
        let allowed = |sku: &str| {
            if sku.is_empty() || !self.is_sku_tradable(sku) {
                return false;
            }
            let Some(meta) = self.catalog.sku(sku) else {
                return false;
            };
            categories.is_empty()
                || (meta.stackable && categories.contains(&meta.category.as_str()))
        };
        let push = |sku: &str,
                    out: &mut Vec<String>,
                    seen: &mut BTreeSet<String>,
                    allowed: &dyn Fn(&str) -> bool| {
            if out.len() >= limit || !allowed(sku) {
                return;
            }
            if seen.insert(sku.to_string()) {
                out.push(sku.to_string());
            }
        };
        let tick_mix = domain::rng::splitmix64(
            self.seed ^ fnv1a_local(firm.id.as_bytes()) ^ tick.wrapping_mul(0x9E37_79B9_7F4A_7C15),
        );
        if categories.is_empty() {
            for sku in firm.focus_skus.iter().take(4) {
                push(sku, &mut out, &mut seen, &allowed);
            }
            if include_book {
                for sku in self.bot_active_book_skus(OrderSide::Sell, 4, categories) {
                    push(&sku, &mut out, &mut seen, &allowed);
                }
            }
            for sku in hot.iter().take(4) {
                push(sku, &mut out, &mut seen, &allowed);
            }
            for sku in self.bot_owned_skus_bounded(&firm.actor_id, 4) {
                push(&sku, &mut out, &mut seen, &allowed);
            }
            return out;
        }
        // Specialist mode guarantees deterministic samples from every requested
        // category and interleaves focus/owned/book/hot specialist slots so the
        // category sample is never starved by unrelated focus/hot SKUs.
        let mut samples: Vec<Vec<String>> = Vec::with_capacity(categories.len());
        for category in categories {
            let pool = self.catalog.skus_in_category(category);
            let mut picked = Vec::new();
            if !pool.is_empty() {
                let mix = domain::rng::splitmix64(tick_mix ^ fnv1a_local(category.as_bytes()));
                let start =
                    usize::try_from(mix % u64::try_from(pool.len()).unwrap_or(1)).unwrap_or(0);
                for offset in 0..pool.len().min(2) {
                    let index = (start + offset * 3) % pool.len();
                    if let Some(sku) = pool.get(index)
                        && allowed(sku)
                    {
                        picked.push(sku.clone());
                    }
                }
            }
            samples.push(picked);
        }
        let focus_allowed: Vec<String> = firm
            .focus_skus
            .iter()
            .filter(|sku| allowed(sku))
            .take(4)
            .cloned()
            .collect();
        for sku in &focus_allowed {
            push(sku, &mut out, &mut seen, &allowed);
        }
        for picked in &samples {
            if let Some(sku) = picked.first() {
                push(sku, &mut out, &mut seen, &allowed);
            }
        }
        for sku in self
            .bot_owned_skus_bounded(&firm.actor_id, 8)
            .into_iter()
            .filter(|sku| allowed(sku))
            .take(2)
        {
            push(&sku, &mut out, &mut seen, &allowed);
        }
        if include_book {
            for sku in self
                .bot_active_book_skus(OrderSide::Sell, 8, categories)
                .into_iter()
                .take(2)
            {
                push(&sku, &mut out, &mut seen, &allowed);
            }
        }
        for sku in hot.iter().take(8).filter(|sku| allowed(sku)).take(2) {
            push(sku, &mut out, &mut seen, &allowed);
        }
        // Fill remaining slots with second category samples, then focus/hot/owned.
        for picked in &samples {
            if let Some(sku) = picked.get(1) {
                push(sku, &mut out, &mut seen, &allowed);
            }
        }
        for sku in &focus_allowed {
            push(sku, &mut out, &mut seen, &allowed);
        }
        for sku in hot.iter().take(8) {
            push(sku, &mut out, &mut seen, &allowed);
        }
        for sku in self.bot_owned_skus_bounded(&firm.actor_id, 8) {
            push(&sku, &mut out, &mut seen, &allowed);
        }
        out
    }

    fn bot_best_ask_instance(&self, sku: &str, taker_actor: &str) -> Option<(i64, ItemInstance)> {
        if let Some(cache) = &self.bots.book_cache
            && cache.maps_ready
            && !cache.dirty_asks.contains(sku)
        {
            let asks = cache.asks.get(sku)?;
            for ask in asks {
                if ask.owner_id == taker_actor {
                    continue;
                }
                let order = self.market.orders.get(&ask.order_id)?;
                if order.owner_id != ask.owner_id
                    || order.side != OrderSide::Sell
                    || order.kind != OrderKind::Limit
                    || !order.status.is_open()
                    || order.remaining_qty == 0
                {
                    continue;
                }
                let price = order.price_cents.filter(|price| *price > 0)?;
                if price != ask.price_cents || order.seq != ask.seq {
                    continue;
                }
                for id in &order.escrow.instance_ids {
                    if let Some(instance) = self.inventory.instances.get(id) {
                        return Some((price, instance.clone()));
                    }
                }
                return None;
            }
            return None;
        }
        // Dirty/uncached SKU: direct indexed scan matching the engine's
        // price/seq/id maker selection and skipping the taker's own asks.
        let levels = self.market.book_index.side_levels(sku, OrderSide::Sell)?;
        let mut best: Option<&crate::market::Order> = None;
        'levels: for (&level_price, level) in levels {
            if level_price <= 0 {
                continue;
            }
            for queued in &level.orders {
                let Some(order) = self.market.orders.get(&queued.order_id) else {
                    continue;
                };
                if order.sku != sku
                    || order.side != OrderSide::Sell
                    || order.kind != OrderKind::Limit
                    || !order.status.is_open()
                    || order.remaining_qty == 0
                    || order.owner_id == taker_actor
                {
                    continue;
                }
                if order.price_cents != Some(level_price) || level_price <= 0 {
                    continue;
                }
                best = Some(order);
                break 'levels;
            }
        }
        let order = best?;
        let price = order.price_cents.filter(|price| *price > 0)?;
        for id in &order.escrow.instance_ids {
            if let Some(instance) = self.inventory.instances.get(id) {
                return Some((price, instance.clone()));
            }
        }
        None
    }

    fn bot_variant_value(&self, firm: &BotFirm, instance: &ItemInstance) -> VariantValue {
        let fair = crate::vault::pricing::instance_value_cents(self, instance).max(1);
        let cashout = crate::vault::pricing::instance_cashout_value_cents(self, instance).max(1);
        let valuation_cap = fair.min(cashout).max(1);
        let risk = regime_risk_multiplier_bps(self.sim_regime_label_ref()).max(1);
        let profile = self.bot_behavior_profile(firm);
        let profile_edge = if self.rules.simulation.agent_models.enabled {
            ((profile.risk_aversion_bps - 5_000) / 50).clamp(0, 150)
        } else {
            0
        };
        let edge_bps = mul_div_sat(500, 10_000, risk)
            .clamp(250, 1_400)
            .saturating_add(self.bot_confidence_guard_bps(&instance.sku))
            .saturating_add(profile_edge)
            .clamp(250, 1_400);
        let max_buy = mul_div_sat(valuation_cap, (10_000 - edge_bps).max(5_000), 10_000).max(1);
        let max_buy = self.bot_promo_aware_max_buy_price(&instance.sku, max_buy);
        let target = mul_div_sat(fair, 10_350, 10_000).max(1);
        VariantValue {
            fair,
            cashout,
            max_buy,
            target,
        }
    }

    fn bot_fee_floor_cents(&self, actor_id: &str, basis_cents: i64) -> i64 {
        if basis_cents <= 0 {
            return 1;
        }
        let fee_bps = self
            .seller_fee_bps(actor_id, basis_cents)
            .bps()
            .clamp(0, 9_000);
        mul_div_sat(basis_cents, 10_000, (10_000 - fee_bps).max(1)).saturating_add(1)
    }

    /// Ensures a resting sell target nets at least `basis_cents` after the
    /// effective seller fee even when fee tiers change with gross value.
    fn bot_fee_aware_target(&self, actor_id: &str, target_cents: i64, basis_cents: i64) -> i64 {
        let mut target = target_cents.max(1);
        if basis_cents <= 0 {
            return target;
        }
        for _ in 0..3 {
            let net = target.saturating_sub(self.seller_fee_cents(actor_id, target));
            if net >= basis_cents {
                break;
            }
            target = target
                .saturating_add(basis_cents.saturating_sub(net))
                .saturating_add(1);
        }
        target
    }

    fn bot_prorated_basis_cents(total_basis_cents: i64, qty: u64, total_qty: u64) -> i64 {
        if total_qty == 0 || qty == 0 {
            return 0;
        }
        mul_div_sat(
            total_basis_cents,
            i64::try_from(qty).unwrap_or(i64::MAX),
            i64::try_from(total_qty).unwrap_or(1),
        )
    }

    /// Sniper attribute-aware unique buy scan: inspects a bounded candidate
    /// set, compares the real resting ask's escrow instance against its
    /// attribute-adjusted fair value and cash-out cap, and takes underpriced
    /// asks within budget and position caps.
    pub(crate) fn bot_sniper_variant_buy(
        &mut self,
        firm: &BotFirm,
        hot: &[String],
        tick: u64,
        now_ms: i64,
        max_buys: usize,
    ) -> usize {
        let candidates = self.bot_candidate_skus(firm, hot, tick, &[], true, BOT_CANDIDATE_LIMIT);
        let mut bought = 0usize;
        if max_buys == 0 {
            return 0;
        }
        for sku in candidates {
            if bought >= max_buys {
                break;
            }
            let Some(meta) = self.catalog.sku(&sku).cloned() else {
                continue;
            };
            if meta.stackable {
                continue;
            }
            let position_cap = if firm.capital_tier >= 3 { 3u64 } else { 2u64 };
            if self.bot_owned_units_indexed(&firm.actor_id, &sku) >= position_cap {
                continue;
            }
            let Some((ask, instance)) = self.bot_best_ask_instance(&sku, &firm.actor_id) else {
                continue;
            };
            let value = self.bot_variant_value(firm, &instance);
            if value.max_buy <= 0
                || ask > value.max_buy
                || ask >= value.fair
                || ask >= value.cashout
            {
                continue;
            }
            let fee = self.seller_fee_cents(&firm.actor_id, value.target);
            if value.target.saturating_sub(fee) <= ask {
                continue;
            }
            let cash = self.venue_balance(&firm.actor_id, Wallet::Market);
            if cash < ask {
                continue;
            }
            if self.bot_market_take(&firm.id, "buy", &sku, 1, ask, now_ms) {
                bought += 1;
            }
        }
        bought
    }

    /// Sniper relisting: real locked inventory is respected; once unlocked,
    /// unique items list at attribute-aware targets whose price covers the
    /// seller fee floor over cost basis. Stackables use FVM with a margin.
    pub(crate) fn bot_sniper_relist(&mut self, firm: &BotFirm, now_ms: i64) -> usize {
        let open_sells = self.bot_open_order_skus(&firm.actor_id, OrderSide::Sell);
        let mut listed = 0usize;
        let instances = self.bot_owned_unlocked_instances_bounded(&firm.actor_id, 8);
        for instance in instances {
            if listed >= 2 || !self.is_sku_tradable(&instance.sku) {
                continue;
            }
            if open_sells.contains(&instance.sku) {
                continue;
            }
            let value = self.bot_variant_value(firm, &instance);
            let fee_floor = self.bot_fee_floor_cents(&firm.actor_id, instance.cost_basis_cents);
            let target = self.bot_fee_aware_target(
                &firm.actor_id,
                value.target.max(fee_floor),
                instance.cost_basis_cents,
            );
            if target <= instance.cost_basis_cents {
                continue;
            }
            let request = OrderRequest {
                kind: "limit".to_string(),
                side: "sell".to_string(),
                sku: instance.sku.clone(),
                price_cents: Some(target),
                qty: 1,
                instance_ids: Some(vec![instance.id.clone()]),
                ..OrderRequest::default()
            };
            if self.bot_place_resting(&firm.id, &request, now_ms) {
                listed += 1;
            }
        }
        if listed < 2 {
            let stacks = self.bot_owned_unlocked_stacks_bounded(&firm.actor_id, 6);
            for stack in stacks {
                if listed >= 2 || !self.is_sku_tradable(&stack.sku) {
                    continue;
                }
                if open_sells.contains(&stack.sku) {
                    continue;
                }
                let fvm = self.sku_fvm_cents(&stack.sku).max(1);
                let qty = stack.qty.clamp(1, 2);
                let prorated_basis =
                    Self::bot_prorated_basis_cents(stack.cost_basis_total_cents, qty, stack.qty);
                let fee_floor = self.bot_fee_floor_cents(&firm.actor_id, prorated_basis);
                let desired_target = self
                    .bot_model_quote(firm, &stack.sku, stack.qty, 6, now_ms, 0)
                    .map_or_else(|| mul_div_sat(fvm, 10_350, 10_000), |model| model.ask_cents)
                    .max(fee_floor);
                let target =
                    self.bot_fee_aware_target(&firm.actor_id, desired_target, prorated_basis);
                if target <= fvm && prorated_basis > 0 && target <= prorated_basis {
                    continue;
                }
                let request = OrderRequest {
                    kind: "limit".to_string(),
                    side: "sell".to_string(),
                    sku: stack.sku.clone(),
                    price_cents: Some(target),
                    qty: i64::try_from(qty).unwrap_or(1),
                    ..OrderRequest::default()
                };
                if self.bot_place_resting(&firm.id, &request, now_ms) {
                    listed += 1;
                }
            }
        }
        listed
    }

    pub(crate) fn bot_unboxer_container_candidates(
        &self,
        firm: &BotFirm,
        hot: &[String],
        tick: u64,
    ) -> Vec<String> {
        let attention = if self.rules.simulation.agent_models.enabled {
            usize::from(self.bot_behavior_profile(firm).attention_limit).clamp(1, 4)
        } else {
            4
        };
        let mut out = Vec::new();
        let mut seen = BTreeSet::new();
        let push = |sku: &str, out: &mut Vec<String>, seen: &mut BTreeSet<String>| {
            if out.len() >= attention
                || seen.contains(sku)
                || self.catalog.container_by_sku(sku).is_none()
            {
                return;
            }
            seen.insert(sku.to_string());
            out.push(sku.to_string());
        };
        for sku in firm.focus_skus.iter().take(attention) {
            push(sku, &mut out, &mut seen);
        }
        for sku in hot.iter().take(attention.min(3)) {
            push(sku, &mut out, &mut seen);
        }
        for sku in self.bot_owned_skus_bounded(&firm.actor_id, attention.min(3)) {
            push(&sku, &mut out, &mut seen);
        }
        let containers = self.catalog.container_sku_ids();
        if !containers.is_empty() && out.len() < attention {
            let mix = domain::rng::splitmix64(
                self.seed
                    ^ fnv1a_local(firm.id.as_bytes())
                    ^ tick.wrapping_mul(0x9E37_79B9_7F4A_7C15),
            );
            let start =
                usize::try_from(mix % u64::try_from(containers.len()).unwrap_or(1)).unwrap_or(0);
            for offset in 0..attention {
                if out.len() >= attention {
                    break;
                }
                let index = (start + offset * 17) % containers.len();
                if let Some(sku) = containers.get(index) {
                    push(sku, &mut out, &mut seen);
                }
            }
        }
        out
    }

    pub(crate) fn bot_container_cost_cents(&self, sku: &str) -> i64 {
        crate::vault::pricing::sku_normal_sale_cents(self, sku, None)
            .unwrap_or_else(|_| self.sku_fvm_cents(sku).max(1))
            .max(1)
    }

    #[allow(clippy::too_many_lines)]
    /// Unboxer specialist container cycle: bounded container/key selection,
    /// `PriceBook` supply tier and confidence aware EV thresholds, normal (non
    /// promo) replacement cost for EV margin, strict budget/wallet checks and
    /// one bounded open per tick per firm.
    pub(crate) fn bot_unboxer_containers_deep(
        &mut self,
        firm: &BotFirm,
        hot: &[String],
        tick: u64,
        now_ms: i64,
    ) -> ContainerDeepOutcome {
        let candidates = self.bot_unboxer_container_candidates(firm, hot, tick);
        let frenzy_any = hot.iter().any(|sku| self.boom_opening_frenzy_for(sku));
        for sku in candidates {
            let Some(container) = self.catalog.container_by_sku(&sku).cloned() else {
                continue;
            };
            let key_sku = container.key_sku.clone();
            let preview = ContainerOpenRequest {
                sku: sku.clone(),
                qty: None,
                all_possible: Some(true),
            };
            let Ok(preview) = self.preview_container_open_ev(&firm.actor_id, &preview) else {
                continue;
            };
            let need_container = preview.container_qty == 0;
            let need_key = container.requires_key && preview.key_qty == 0;
            let container_cost = if need_container {
                self.bot_container_cost_cents(&sku)
            } else {
                0
            };
            let key_cost = if need_key {
                key_sku
                    .as_deref()
                    .map_or(0, |key| self.bot_container_cost_cents(key))
            } else {
                0
            };
            // Required EV only charges pieces that must be bought from Vault;
            // owned/free inventory still needs positive EV via the max(1) floor.
            let replacement_cost = container_cost.saturating_add(key_cost).max(1);
            let finite = self.bot_finite_supply(&sku)
                || key_sku
                    .as_deref()
                    .is_some_and(|key| self.bot_finite_supply(key));
            let confidence_guard = self.bot_confidence_guard_bps(&sku).clamp(0, 400);
            let fundamental_guard = self.bot_fundamental_pressure_guard_bps(&sku);
            let risk_guard = if self.rules.simulation.agent_models.enabled {
                let profile = self.bot_behavior_profile(firm);
                ((profile.risk_aversion_bps - 5_000) / 50).clamp(-100, 100)
            } else {
                0
            };
            let frenzy = self.boom_opening_frenzy_for(&sku) || frenzy_any;
            let threshold_bps: i64 = if frenzy { 9_800_i64 } else { 10_400_i64 }
                .saturating_add(confidence_guard / 2)
                .saturating_add(fundamental_guard / 2)
                .saturating_add(risk_guard)
                .saturating_add(if finite { 1_500 } else { 0 });
            let required_ev = mul_div_sat(replacement_cost, threshold_bps, 10_000).max(1);
            if preview.ev_per_open_cents < required_ev {
                continue;
            }
            if !need_container && !need_key && !preview.can_open {
                continue;
            }
            let max_opens_now = preview.max_opens.max(u64::from(need_container || need_key));
            if max_opens_now == 0 {
                continue;
            }
            let mut buy_container_qty = 0u64;
            let mut buy_key_qty = 0u64;
            if need_container {
                buy_container_qty = if finite { 1 } else { 2 };
            }
            if need_key {
                buy_key_qty = buy_container_qty.max(u64::from(container.requires_key));
            }
            let quote_container = crate::vault::pricing::sku_quote(self, &sku, None)
                .map_or(i64::MAX, |q| q.sale_cents.max(1));
            let quote_key = key_sku.as_deref().map_or(0, |key| {
                crate::vault::pricing::sku_quote(self, key, None)
                    .map_or(i64::MAX, |q| q.sale_cents.max(1))
            });
            let purchase_total = i64::try_from(buy_container_qty)
                .unwrap_or(i64::MAX)
                .saturating_mul(quote_container)
                .saturating_add(
                    i64::try_from(buy_key_qty)
                        .unwrap_or(i64::MAX)
                        .saturating_mul(quote_key),
                );
            let remaining = self.bot_budget_remaining_fresh(&firm.id, now_ms);
            if purchase_total > 0 {
                let vault_cash = self.venue_balance(&firm.actor_id, Wallet::Vault);
                if remaining < purchase_total || vault_cash < purchase_total {
                    continue;
                }
            } else if remaining <= 0 {
                // Owned/free opens still require remaining weekly budget > 0
                // (the purchase branch above handles owned opens at zero cost).
                continue;
            }
            if buy_container_qty > 0
                && !self.bot_buy_vault_sku(&firm.id, &sku, buy_container_qty, now_ms)
            {
                continue;
            }
            if buy_key_qty > 0
                && let Some(key) = key_sku.as_deref()
                && !self.bot_buy_vault_sku(&firm.id, key, buy_key_qty, now_ms)
            {
                continue;
            }
            let open_qty = if finite {
                1
            } else if frenzy {
                2
            } else {
                1
            }
            .min(preview.max_opens.max(1));
            let opened = self.open_containers(
                &firm.actor_id,
                &ContainerOpenRequest {
                    sku: sku.clone(),
                    qty: Some(open_qty),
                    all_possible: None,
                },
                now_ms,
            );
            if let Ok(result) = opened {
                let _ = crate::progression::armory::earn_armory_xp(
                    self,
                    &firm.actor_id,
                    "opening",
                    crate::progression::armory::XP_CONTAINER_OPEN * result.opened_qty,
                    now_ms,
                );
                return ContainerDeepOutcome {
                    opened_qty: result.opened_qty,
                    outcomes: u64::try_from(result.results.len()).unwrap_or(u64::MAX),
                };
            }
        }
        ContainerDeepOutcome::default()
    }

    /// Specialist market buying for stickers/charms/agents/collectibles
    /// (and other stackable specialist SKUs): bounded candidate sample,
    /// confidence/finite-supply discounts, promo-aware cap and budget/position
    /// limits.
    pub(crate) fn bot_unboxer_specialist_buy(
        &mut self,
        firm: &BotFirm,
        hot: &[String],
        tick: u64,
        now_ms: i64,
    ) -> usize {
        let categories = ["stickers", "charms", "agents", "collectibles"];
        let candidates = self.bot_candidate_skus(
            firm,
            hot,
            tick,
            &categories,
            true,
            BOT_SPECIALIST_CANDIDATE_LIMIT,
        );
        let mut bought = 0usize;
        let position_cap = if firm.capital_tier >= 3 { 6u64 } else { 4u64 };
        for sku in candidates {
            if bought >= 2 {
                break;
            }
            let Some(meta) = self.catalog.sku(&sku).cloned() else {
                continue;
            };
            if !meta.stackable
                || !matches!(
                    meta.category.as_str(),
                    "stickers" | "charms" | "agents" | "collectibles"
                )
            {
                continue;
            }
            if self.bot_owned_units_indexed(&firm.actor_id, &sku) >= position_cap {
                continue;
            }
            let Ok(quote) = self.quote_core(&sku, Some(&firm.actor_id)) else {
                continue;
            };
            let Some(ask) = quote.best_ask_cents else {
                continue;
            };
            // Fundamental valuation may tighten the specialist cap but must
            // never loosen it above the conservative FVM-derived bound.
            let fair = quote
                .fvm_cents
                .max(1)
                .min(self.bot_fundamental_fair_cents(&sku).max(1));
            let guard = self.bot_confidence_guard_bps(&sku);
            let tier_guard = self.bot_supply_tier_guard_bps(&sku);
            let fundamental_guard = self.bot_fundamental_pressure_guard_bps(&sku);
            let owned = self.bot_owned_units_indexed(&firm.actor_id, &sku);
            let model_quote = self.bot_model_quote(firm, &sku, owned, 6, now_ms, 0);
            // Model signals may only tighten the shared safety guards, never
            // loosen them past the conservative fee/tier/confidence bounds.
            let model_edge = model_quote.map_or(0, |model| (model.signal_bps / 40).clamp(0, 150));
            let risk_edge = if self.rules.simulation.agent_models.enabled {
                self.bot_behavior_profile(firm)
                    .risk_aversion_bps
                    .saturating_sub(5_000)
                    / 100
            } else {
                0
            };
            let edge_bps = (600
                + guard
                + tier_guard
                + fundamental_guard
                + model_edge
                + risk_edge.clamp(0, 150))
            .clamp(300, 2_700);
            let legacy_max = mul_div_sat(fair, (10_000 - edge_bps).max(1_000), 10_000).max(1);
            let max_buy = model_quote.map_or(legacy_max, |model| legacy_max.min(model.bid_cents));
            let max_buy = self.bot_promo_aware_max_buy_price(&sku, max_buy);
            if max_buy <= 0 || ask > max_buy {
                continue;
            }
            let listing_target = mul_div_sat(fair, 10_300, 10_000).max(1);
            let net_proceeds = listing_target
                .saturating_sub(self.seller_fee_cents(&firm.actor_id, listing_target));
            if ask >= net_proceeds {
                continue;
            }
            let cash = self.venue_balance(&firm.actor_id, Wallet::Market);
            let remaining = self.bot_budget_remaining_fresh(&firm.id, now_ms);
            if cash < ask || remaining < ask {
                continue;
            }
            let qty = if self.boom_fomo_bps_for_sku(&sku) > 0
                && cash >= ask.saturating_mul(2)
                && remaining >= ask.saturating_mul(2)
            {
                2
            } else {
                1
            };
            if self.bot_market_take(&firm.id, "buy", &sku, qty, ask, now_ms) {
                bought += 1;
            }
        }
        bought
    }

    /// Lists unlocked stack/instance outputs (duplicates included) on the
    /// Market at fee-aware targets, bounded per tick and respecting locks,
    /// escrow and collateral markers.
    pub(crate) fn bot_unboxer_list_outputs_deep(&mut self, firm: &BotFirm, now_ms: i64) -> usize {
        let open_sells = self.bot_open_order_skus(&firm.actor_id, OrderSide::Sell);
        let mut listed = 0usize;
        let stacks = self.bot_owned_unlocked_stacks_bounded(&firm.actor_id, 8);
        for stack in stacks {
            if listed >= 2 || open_sells.contains(&stack.sku) || !self.is_sku_tradable(&stack.sku) {
                continue;
            }
            let fvm = self.sku_fvm_cents(&stack.sku).max(1);
            let qty = stack.qty.clamp(1, 2);
            let prorated_basis =
                Self::bot_prorated_basis_cents(stack.cost_basis_total_cents, qty, stack.qty);
            let fee_floor = self.bot_fee_floor_cents(&firm.actor_id, prorated_basis);
            let fundamental_bias = self.fundamental_pressure_bps(&stack.sku).clamp(-200, 200);
            let desired = self
                .bot_model_quote(firm, &stack.sku, stack.qty, 6, now_ms, 0)
                .map_or_else(
                    || mul_div_sat(fvm, 10_300 + fundamental_bias, 10_000),
                    |model| model.ask_cents,
                )
                .max(fee_floor);
            let target = self.bot_fee_aware_target(&firm.actor_id, desired, prorated_basis);
            let request = OrderRequest {
                kind: "limit".to_string(),
                side: "sell".to_string(),
                sku: stack.sku.clone(),
                price_cents: Some(target),
                qty: i64::try_from(qty).unwrap_or(1),
                ..OrderRequest::default()
            };
            if self.bot_place_resting(&firm.id, &request, now_ms) {
                listed += 1;
            }
        }
        if listed < 2 {
            let instances = self.bot_owned_unlocked_instances_bounded(&firm.actor_id, 6);
            for instance in instances {
                if listed >= 2
                    || open_sells.contains(&instance.sku)
                    || !self.is_sku_tradable(&instance.sku)
                    || (self.sku_is_provenance_eligible(&instance.sku)
                        && instance.provenance.certificate.is_none())
                {
                    continue;
                }
                let fair = crate::vault::pricing::instance_value_cents(self, &instance).max(1);
                let fee_floor = self.bot_fee_floor_cents(&firm.actor_id, instance.cost_basis_cents);
                let fundamental_bias = self
                    .fundamental_pressure_bps(&instance.sku)
                    .clamp(-200, 200);
                let desired = self
                    .bot_model_quote(firm, &instance.sku, 1, 2, now_ms, 0)
                    .map_or_else(
                        || mul_div_sat(fair, 10_300 + fundamental_bias, 10_000),
                        |model| model.ask_cents,
                    )
                    .max(fee_floor);
                let target =
                    self.bot_fee_aware_target(&firm.actor_id, desired, instance.cost_basis_cents);
                let request = OrderRequest {
                    kind: "limit".to_string(),
                    side: "sell".to_string(),
                    sku: instance.sku.clone(),
                    price_cents: Some(target),
                    qty: 1,
                    instance_ids: Some(vec![instance.id.clone()]),
                    ..OrderRequest::default()
                };
                if self.bot_place_resting(&firm.id, &request, now_ms) {
                    listed += 1;
                }
            }
        }
        listed
    }

    fn bot_target_price_cents(&self, firm: &BotFirm, sku: &str, premium_bps: i64) -> i64 {
        let fvm = self.sku_fvm_cents(sku).max(1);
        let scarce = self
            .bot_scarcity_premium_bps(sku)
            .saturating_add(self.fundamental_pressure_bps(sku).clamp(-200, 200));
        let owned = self.bot_owned_units_indexed(&firm.actor_id, sku);
        let fair = self
            .bot_model_quote(firm, sku, owned, 2, self.world_time_ms, 0)
            .map_or(fvm, |model| model.fair_cents.max(1));
        let desired = mul_div_sat(fair, premium_bps.saturating_add(scarce), 10_000).max(1);
        self.bot_promo_aware_max_buy_price(sku, desired).max(0)
    }

    fn bot_collection_target(
        &self,
        firm: &BotFirm,
        owned_skus: &[String],
        hot: &[String],
        tick: u64,
    ) -> Option<(String, String)> {
        let mut owned_collections: BTreeSet<String> = BTreeSet::new();
        let mut owned_by_collection: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
        for sku in owned_skus {
            if let Some(meta) = self.catalog.sku(sku)
                && let Some(collection) = &meta.collection
            {
                if self.catalog.skus_in_collection(collection).len() >= 2 {
                    owned_collections.insert(collection.clone());
                }
                owned_by_collection
                    .entry(collection.clone())
                    .or_default()
                    .insert(sku.clone());
            }
        }
        let mut collections = owned_collections;
        if collections.is_empty() {
            for sku in firm.focus_skus.iter().chain(hot.iter()).take(8) {
                if let Some(meta) = self.catalog.sku(sku)
                    && let Some(collection) = &meta.collection
                {
                    collections.insert(collection.clone());
                }
            }
        }
        if collections.is_empty() {
            return None;
        }
        let list: Vec<String> = collections.into_iter().collect();
        let mix = domain::rng::splitmix64(
            self.seed ^ fnv1a_local(firm.id.as_bytes()) ^ tick.wrapping_mul(0x9E37_79B9_7F4A_7C15),
        );
        let start = usize::try_from(mix % u64::try_from(list.len()).unwrap_or(1)).unwrap_or(0);
        for offset in 0..list.len().min(16) {
            let collection = &list[(start + offset) % list.len()];
            let pool = self.catalog.skus_in_collection(collection);
            if pool.is_empty() {
                continue;
            }
            let owned_set = owned_by_collection
                .get(collection)
                .cloned()
                .unwrap_or_default();
            let pstart = usize::try_from(
                domain::rng::splitmix64(mix ^ fnv1a_local(collection.as_bytes()))
                    % u64::try_from(pool.len()).unwrap_or(1),
            )
            .unwrap_or(0);
            for step in 0..pool.len().min(64) {
                let sku = &pool[(pstart + step) % pool.len()];
                if owned_set.contains(sku) {
                    continue;
                }
                if self.catalog.sku(sku).is_some() && self.is_sku_tradable(sku) {
                    return Some((sku.clone(), collection.clone()));
                }
            }
        }
        None
    }

    fn bot_rare_craft_target(
        &self,
        firm: &BotFirm,
        hot: &[String],
        owned_skus: &[String],
        tick: u64,
    ) -> Option<(String, WantedCriteria)> {
        let mut candidates: Vec<String> = Vec::new();
        let mut seen = BTreeSet::new();
        for sku in firm
            .focus_skus
            .iter()
            .chain(hot.iter())
            .chain(owned_skus.iter())
        {
            if candidates.len() >= 8 {
                break;
            }
            if self.is_sku_tradable(sku)
                && self.catalog.sku(sku).is_some_and(|meta| !meta.stackable)
                && seen.insert(sku.clone())
            {
                candidates.push(sku.clone());
            }
        }
        if candidates.is_empty() {
            let categories = ["knives", "gloves", "rifles", "pistols"];
            let mix = domain::rng::splitmix64(
                self.seed
                    ^ fnv1a_local(firm.id.as_bytes())
                    ^ tick.wrapping_mul(0x9E37_79B9_7F4A_7C15),
            );
            for category in categories {
                let pool = self.catalog.skus_in_category(category);
                if pool.is_empty() {
                    continue;
                }
                let start = usize::try_from(
                    domain::rng::splitmix64(mix ^ fnv1a_local(category.as_bytes()))
                        % u64::try_from(pool.len()).unwrap_or(1),
                )
                .unwrap_or(0);
                for step in 0..pool.len().min(16) {
                    let sku = &pool[(start + step) % pool.len()];
                    if self.is_sku_tradable(sku)
                        && self.catalog.sku(sku).is_some_and(|meta| !meta.stackable)
                    {
                        if seen.insert(sku.clone()) {
                            candidates.push(sku.clone());
                        }
                        break;
                    }
                }
                if candidates.len() >= 4 {
                    break;
                }
            }
        }
        let sku = candidates.into_iter().next()?;
        let meta = self.catalog.sku(&sku)?.clone();
        let base = self.catalog.base(&meta.base_id);
        let phase = meta
            .phase
            .as_deref()
            .or_else(|| base.and_then(|value| value.phase.as_deref()));
        let mut criteria = WantedCriteria {
            sku: Some(sku.clone()),
            ..WantedCriteria::default()
        };
        let phased = phase.and_then(pattern_from_phase);
        if let Some((Some(tier), _)) = phased {
            criteria.pattern_tier = Some(tier);
        } else {
            let pattern = base
                .and_then(|value| value.pattern.as_deref())
                .unwrap_or("");
            let name = base.map_or("", |value| value.name.as_str());
            let known = if phased.is_some() {
                None
            } else if pattern.contains("Doppler") || name.contains("Doppler") {
                Some("ruby")
            } else if pattern.contains("Case Hardened") || name.contains("Case Hardened") {
                Some("blue_gem")
            } else if pattern.contains("Fade") || name.contains("Fade") {
                Some("fade")
            } else if pattern.contains("Crimson Web") || name.contains("Crimson Web") {
                Some("crimson_web")
            } else {
                None
            };
            if let Some(tier) = known {
                criteria.pattern_tier = Some(tier.to_string());
            } else {
                let min = meta.min_float_micro.unwrap_or(0).clamp(0, 1_000_000);
                let max = meta
                    .max_float_micro
                    .unwrap_or(1_000_000)
                    .clamp(min, 1_000_000);
                let span = max.saturating_sub(min);
                let low = min.saturating_add(mul_div_sat(span, 2_000, 10_000));
                criteria.float_max_micro = Some(low.clamp(0, 1_000_000));
            }
        }
        Some((sku, criteria))
    }

    fn bot_booster_target(
        &self,
        firm: &BotFirm,
        hot: &[String],
        owned_skus: &[String],
        tick: u64,
    ) -> Option<String> {
        for sku in firm
            .focus_skus
            .iter()
            .chain(hot.iter())
            .chain(owned_skus.iter())
        {
            if self.catalog.container_by_sku(sku).is_some() {
                return Some(sku.clone());
            }
        }
        let containers = self.catalog.container_sku_ids();
        if containers.is_empty() {
            return None;
        }
        let mix = domain::rng::splitmix64(
            self.seed ^ fnv1a_local(firm.id.as_bytes()) ^ tick.wrapping_mul(0x9E37_79B9_7F4A_7C15),
        );
        let start =
            usize::try_from(mix % u64::try_from(containers.len()).unwrap_or(1)).unwrap_or(0);
        for step in 0..containers.len().min(8) {
            let sku = &containers[(start + step) % containers.len()];
            if self.catalog.container_by_sku(sku).is_some() {
                return Some(sku.clone());
            }
        }
        None
    }

    #[allow(clippy::too_many_lines)]
    fn bot_demand_targets(
        &self,
        firm: &BotFirm,
        hot: &[String],
        tick: u64,
        include_criteria_goals: bool,
    ) -> Vec<DemandTarget> {
        let owned_skus = self.bot_owned_skus_bounded(&firm.actor_id, 48);
        let mut targets = Vec::new();
        let desired_premium = 11_000 + i64::from(firm.capital_tier) * 150;

        // Preserve the original collector priority: visible focus/hot unique.
        let generic = firm
            .focus_skus
            .iter()
            .find(|sku| {
                self.is_sku_tradable(sku)
                    && self.catalog.sku(sku).is_some_and(|meta| !meta.stackable)
            })
            .or_else(|| {
                hot.iter().find(|sku| {
                    self.is_sku_tradable(sku)
                        && self.catalog.sku(sku).is_some_and(|meta| !meta.stackable)
                })
            })
            .cloned();
        let mut generic_with_souvenir = false;
        if let Some(sku) = generic {
            let mut criteria = WantedCriteria {
                sku: Some(sku.clone()),
                ..WantedCriteria::default()
            };
            if self
                .catalog
                .sku(&sku)
                .is_some_and(|meta| meta.edition.as_deref() == Some("souvenir"))
            {
                criteria.edition = Some("souvenir".to_string());
                generic_with_souvenir = true;
            }
            targets.push(DemandTarget {
                sku,
                criteria,
                premium_bps: desired_premium,
                title: "Collector wanted".to_string(),
                goal: "focus",
            });
        }

        if include_criteria_goals {
            // Focus/hot booster containers get demand before random samples.
            let focus_container = firm
                .focus_skus
                .iter()
                .chain(hot.iter())
                .find(|sku| self.catalog.container_by_sku(sku).is_some())
                .cloned();
            if let Some(sku) = focus_container {
                targets.push(DemandTarget {
                    sku: sku.clone(),
                    criteria: WantedCriteria {
                        sku: Some(sku),
                        ..WantedCriteria::default()
                    },
                    premium_bps: 9_700,
                    title: "Booster pack demand".to_string(),
                    goal: "booster",
                });
            }

            // Souvenir demand: visible souvenir first, else bounded sample.
            if !generic_with_souvenir {
                let explicit_souvenir = firm
                    .focus_skus
                    .iter()
                    .chain(hot.iter())
                    .chain(owned_skus.iter())
                    .find(|sku| {
                        self.is_sku_tradable(sku)
                            && self
                                .catalog
                                .sku(sku)
                                .is_some_and(|meta| meta.edition.as_deref() == Some("souvenir"))
                    })
                    .cloned();
                let souvenir = explicit_souvenir.or_else(|| {
                    let pool = self.catalog.tradable_skus_in_edition("souvenir");
                    if pool.is_empty() {
                        return None;
                    }
                    let mix = domain::rng::splitmix64(
                        self.seed
                            ^ fnv1a_local(firm.id.as_bytes())
                            ^ tick.wrapping_mul(0x9E37_79B9_7F4A_7C15),
                    );
                    let index =
                        usize::try_from(mix % u64::try_from(pool.len()).unwrap_or(1)).unwrap_or(0);
                    pool.get(index).cloned()
                });
                if let Some(sku) = souvenir
                    && !targets.iter().any(|target| target.sku == sku)
                {
                    targets.push(DemandTarget {
                        sku: sku.clone(),
                        criteria: WantedCriteria {
                            sku: Some(sku),
                            edition: Some("souvenir".to_string()),
                            ..WantedCriteria::default()
                        },
                        premium_bps: 11_800 + i64::from(firm.capital_tier) * 150,
                        title: "Souvenir demand".to_string(),
                        goal: "souvenir",
                    });
                }
            }

            // Collection completion: missing SKU from an owned/focus collection.
            if let Some((sku, _collection)) =
                self.bot_collection_target(firm, &owned_skus, hot, tick)
                && !targets.iter().any(|target| target.sku == sku)
            {
                targets.push(DemandTarget {
                    sku: sku.clone(),
                    criteria: WantedCriteria {
                        sku: Some(sku),
                        ..WantedCriteria::default()
                    },
                    premium_bps: 11_300 + i64::from(firm.capital_tier) * 150,
                    title: "Collection completion".to_string(),
                    goal: "collection",
                });
            }

            // Rare craft / pattern / low-float demand.
            if let Some((sku, criteria)) = self.bot_rare_craft_target(firm, hot, &owned_skus, tick)
                && !targets
                    .iter()
                    .any(|target| target.sku == sku && target.goal == "rare_craft")
            {
                targets.push(DemandTarget {
                    sku,
                    criteria,
                    premium_bps: 11_900 + i64::from(firm.capital_tier) * 200,
                    title: "Rare craft demand".to_string(),
                    goal: "rare_craft",
                });
            }

            // Sampled booster/container demand when none was in focus/hot.
            if !targets.iter().any(|target| target.goal == "booster")
                && let Some(sku) = self.bot_booster_target(firm, hot, &owned_skus, tick)
            {
                targets.push(DemandTarget {
                    sku: sku.clone(),
                    criteria: WantedCriteria {
                        sku: Some(sku),
                        ..WantedCriteria::default()
                    },
                    premium_bps: 9_700,
                    title: "Booster pack demand".to_string(),
                    goal: "booster",
                });
            }
        }
        targets
    }

    /// Collector targeted demand: bounded wanted ads across focus, souvenir,
    /// collection completion, rare crafts and booster/containers, funded from
    /// the firm's own budget and Vault wallet and capped promo-aware.
    pub(crate) fn bot_collector_targeted_demand(
        &mut self,
        firm: &BotFirm,
        hot: &[String],
        tick: u64,
        now_ms: i64,
    ) -> bool {
        let mut open_ads: Vec<(String, String)> = self
            .wanted
            .ads
            .values()
            .filter(|ad| ad.poster_id == firm.actor_id && ad.status == WantedStatus::Open)
            .map(|ad| {
                (
                    ad.criteria.sku.clone().unwrap_or_default(),
                    ad.title.clone(),
                )
            })
            .collect();
        let max_ads = if self.rules.simulation.agent_models.enabled {
            let profile = self.bot_behavior_profile(firm);
            COLLECTOR_MAX_OPEN_WANTED.min(usize::from(profile.attention_limit).max(1))
        } else {
            COLLECTOR_MAX_OPEN_WANTED
        };
        if open_ads.len() >= max_ads {
            return false;
        }
        let targets = self.bot_demand_targets(firm, hot, tick, true);
        let mut created = 0usize;
        let mut any = false;
        for target in targets {
            if created >= 2 || open_ads.len() >= max_ads {
                break;
            }
            if open_ads.iter().any(|(sku, title)| {
                title == &target.title || (target.goal == "focus" && sku == &target.sku)
            }) {
                continue;
            }
            let price = self.bot_target_price_cents(firm, &target.sku, target.premium_bps);
            if price <= 0 {
                continue;
            }
            let remaining = self.bot_budget_remaining_fresh(&firm.id, now_ms);
            let vault_cash = self.venue_balance(&firm.actor_id, Wallet::Vault);
            if remaining < price || vault_cash < price {
                continue;
            }
            if self.bot_create_wanted_criteria(
                &firm.id,
                &target.criteria,
                1,
                price,
                &target.title,
                now_ms,
            ) {
                created += 1;
                any = true;
                open_ads.push((target.sku.clone(), target.title.clone()));
            }
        }
        any
    }

    /// Collector specialist duplicate disposal: lists bounded excess
    /// specialist stacks on the Market at fee-aware targets (one listing per
    /// tick), respecting locks, collateral and existing sell orders.
    pub(crate) fn bot_collector_trim_duplicates(&mut self, firm: &BotFirm, now_ms: i64) -> usize {
        let open_sells = self.bot_open_order_skus(&firm.actor_id, OrderSide::Sell);
        let stacks = self.bot_owned_unlocked_stacks_bounded(&firm.actor_id, 10);
        for stack in stacks {
            if open_sells.contains(&stack.sku) || !self.is_sku_tradable(&stack.sku) {
                continue;
            }
            let Some(meta) = self.catalog.sku(&stack.sku) else {
                continue;
            };
            if !matches!(
                meta.category.as_str(),
                "stickers" | "cases_capsules" | "charms" | "agents" | "collectibles" | "keys"
            ) {
                continue;
            }
            let keep = if self.bot_finite_supply(&stack.sku) {
                2
            } else {
                3
            };
            if stack.qty <= keep {
                continue;
            }
            let qty = (stack.qty - keep).clamp(1, 2);
            let fvm = self.sku_fvm_cents(&stack.sku).max(1);
            let prorated_basis =
                Self::bot_prorated_basis_cents(stack.cost_basis_total_cents, qty, stack.qty);
            let fee_floor = self.bot_fee_floor_cents(&firm.actor_id, prorated_basis);
            let desired = self
                .bot_model_quote(firm, &stack.sku, stack.qty, 6, now_ms, 0)
                .map_or_else(|| mul_div_sat(fvm, 10_400, 10_000), |model| model.ask_cents)
                .max(fee_floor);
            let target = self.bot_fee_aware_target(&firm.actor_id, desired, prorated_basis);
            let request = OrderRequest {
                kind: "limit".to_string(),
                side: "sell".to_string(),
                sku: stack.sku.clone(),
                price_cents: Some(target),
                qty: i64::try_from(qty).unwrap_or(1),
                ..OrderRequest::default()
            };
            if self.bot_place_resting(&firm.id, &request, now_ms) {
                return 1;
            }
        }
        0
    }

    /// Whale targeted demand: deterministic resting Market bids on
    /// souvenir/collection/rare/booster targets within finite Market cash,
    /// weekly budget and open-order caps; promo-aware capped and never
    /// crossing its own asks (engine self-match guard applies).
    pub(crate) fn bot_whale_targeted_demand(
        &mut self,
        firm: &BotFirm,
        hot: &[String],
        tick: u64,
        now_ms: i64,
    ) -> bool {
        if self.bot_open_order_count(&firm.actor_id, Some(OrderSide::Buy))
            >= WHALE_MAX_OPEN_TARGET_ORDERS
        {
            return false;
        }
        let open_buys = self.bot_open_order_skus(&firm.actor_id, OrderSide::Buy);
        let targets = self.bot_demand_targets(firm, hot, tick, true);
        for target in targets {
            if open_buys.contains(&target.sku) {
                continue;
            }
            let fvm = self.sku_fvm_cents(&target.sku).max(1);
            let mut premium = if target.goal == "booster" {
                9_800
            } else if target.goal == "souvenir" {
                10_200 + i64::from(firm.capital_tier) * 100
            } else if target.goal == "rare_craft" {
                10_100 + i64::from(firm.capital_tier) * 100
            } else {
                9_900 + i64::from(firm.capital_tier) * 100
            };
            if self.bot_finite_supply(&target.sku) && target.goal != "booster" {
                premium += self.bot_scarcity_premium_bps(&target.sku);
            }
            let fair = self
                .bot_model_quote(firm, &target.sku, 0, 2, now_ms, 0)
                .map_or(fvm, |model| model.fair_cents.max(1));
            let price = mul_div_sat(fair, premium, 10_000).max(1);
            let price = self.bot_promo_aware_max_buy_price(&target.sku, price);
            if price <= 0 {
                continue;
            }
            let qty = 1u64;
            let notional = price.saturating_mul(i64::try_from(qty).unwrap_or(1));
            let remaining = self.bot_budget_remaining_fresh(&firm.id, now_ms);
            let cash = self.venue_balance(&firm.actor_id, Wallet::Market);
            if remaining < notional || cash < notional {
                continue;
            }
            let request = OrderRequest {
                kind: "limit".to_string(),
                side: "buy".to_string(),
                sku: target.sku.clone(),
                price_cents: Some(price),
                qty: i64::try_from(qty).unwrap_or(1),
                ..OrderRequest::default()
            };
            if self.bot_place_resting(&firm.id, &request, now_ms) {
                return true;
            }
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use domain::catalog::parse_catalog;
    use domain::content::{CONTENT_FILES, parse_content};
    use domain::enums::Difficulty;

    use super::*;
    use crate::ledger::LedgerKind;
    use crate::market::SkuMarketState;
    use crate::market::requests::OrderRequest;
    use crate::world::initialize_new_world;

    const T0: i64 = 1_700_006_400_000;

    fn load_world() -> World {
        let data_dir =
            std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../testdata/curated");
        let catalog_text =
            std::fs::read_to_string(data_dir.join("catalog.json")).expect("read curated catalog");
        let catalog = parse_catalog(&catalog_text).expect("catalog parses");
        let documents = CONTENT_FILES
            .into_iter()
            .map(|stem| {
                let path = data_dir.join("content").join(format!("{stem}.json"));
                let text = std::fs::read_to_string(&path)
                    .unwrap_or_else(|err| panic!("read {}: {err}", path.display()));
                (stem.to_string(), text)
            })
            .collect::<BTreeMap<_, _>>();
        let content = parse_content(&documents).expect("content parses");
        let mut world =
            initialize_new_world(&catalog, &content, &content.config, 730, T0).expect("world");
        world.rules.booms.enabled = false;
        world.world_events.active_booms.clear();
        world
            .world_events
            .events
            .retain(|event| event.tier != "boom");
        world.vault.promo_campaigns.clear();
        world.vault.promos.clear();
        world.vault.promo_overhangs.clear();
        world.world_events.content.promo_campaigns.clear();
        world
    }

    fn profile(world: &mut World, name: &str) -> String {
        world
            .create_profile(name, Difficulty::Standard, None, T0)
            .expect("profile")
            .id
    }

    fn unique_sku(world: &World) -> String {
        world
            .catalog
            .skus
            .iter()
            .filter(|(_, meta)| !meta.stackable && meta.min_float_micro.is_some())
            .min_by_key(|(sku, meta)| (meta.seed_price_cents, (*sku).clone()))
            .map(|(sku, _)| sku.clone())
            .expect("unique sku")
    }

    fn mint_unique(world: &mut World, owner: &str, sku: &str) -> String {
        let meta = world.catalog.sku(sku).cloned().expect("meta");
        world
            .mint_instance(
                owner,
                sku,
                meta.min_float_micro.unwrap_or(0),
                meta.wear.clone(),
                meta.edition.clone(),
                100,
                "test",
                None,
                None,
            )
            .expect("mint instance")
    }

    fn place_ask(
        world: &mut World,
        seller: &str,
        sku: &str,
        price: i64,
        instance_id: &str,
    ) -> String {
        let outcome = world
            .place_order(
                seller,
                &OrderRequest {
                    kind: "limit".to_string(),
                    side: "sell".to_string(),
                    sku: sku.to_string(),
                    price_cents: Some(price),
                    qty: 1,
                    instance_ids: Some(vec![instance_id.to_string()]),
                    ..OrderRequest::default()
                },
                world.world_time_ms,
            )
            .expect("ask");
        outcome.order.id
    }

    #[test]
    fn bot_target_price_responds_to_fundamental_pressure_deterministically() {
        let mut world = load_world();
        let firm = BotFirm::default();
        let sku = unique_sku(&world);
        let before = world.bot_target_price_cents(&firm, &sku, 10_500);
        assert!(before > 0);
        assert_eq!(before, world.bot_target_price_cents(&firm, &sku, 10_500));
        world.record_fundamental_flow(&sku, 0, 2, 0);
        let pressure = world.fundamental_pressure_bps(&sku);
        assert!(pressure > 0);
        let after = world.bot_target_price_cents(&firm, &sku, 10_500);
        assert!(
            after >= before,
            "scarcity pressure must not lower bot targets"
        );
        assert!(world.bot_fundamental_pressure_guard_bps(&sku) > 0);

        // Disabled fundamentals are fully neutral: fair value is plain FVM,
        // guards are zero and flow recording is skipped.
        let mut disabled = load_world();
        disabled.rules.simulation.fundamentals.enabled = false;
        let disabled_sku = unique_sku(&disabled);
        let fvm = disabled.sku_fvm_cents(&disabled_sku).max(1);
        assert_eq!(disabled.bot_fundamental_fair_cents(&disabled_sku), fvm);
        let target_before = disabled.bot_target_price_cents(&firm, &disabled_sku, 10_500);
        disabled.record_fundamental_flow(&disabled_sku, 0, 2, 0);
        assert!(disabled.fundamental_flow(&disabled_sku).is_none());
        assert_eq!(disabled.fundamental_pressure_bps(&disabled_sku), 0);
        assert_eq!(
            disabled.bot_fundamental_pressure_guard_bps(&disabled_sku),
            0
        );
        assert_eq!(
            disabled.bot_target_price_cents(&firm, &disabled_sku, 10_500),
            target_before
        );
        let anchor = disabled.fundamental_anchor(&disabled_sku);
        assert_eq!(anchor.anchor_cents, anchor.market_fvm_cents);
        assert_eq!(anchor.inputs.market_weight_bps, 10_000);
    }

    #[test]
    fn bot_book_cache_tracks_all_asks_cancellations_fills_and_own_asks() {
        let mut world = load_world();
        let seller_a = profile(&mut world, "SellerA");
        let seller_b = profile(&mut world, "SellerB");
        let seller_c = profile(&mut world, "SellerC");
        let buyer = profile(&mut world, "Buyer");
        if let Some(profile) = world.profile_mut(&buyer) {
            profile.balances.market_cents = 1_000_000;
        }
        let sku = unique_sku(&world);
        let inst_a = mint_unique(&mut world, &seller_a, &sku);
        let inst_b = mint_unique(&mut world, &seller_b, &sku);
        let ask_a = place_ask(&mut world, &seller_a, &sku, 1_000, &inst_a);
        let ask_b = place_ask(&mut world, &seller_b, &sku, 1_100, &inst_b);
        world.bot_book_cache_init();
        let (price, instance) = world
            .bot_best_ask_instance(&sku, "taker")
            .expect("best ask");
        assert_eq!(price, 1_000);
        assert_eq!(instance.id, inst_a);
        // The owner's own best ask must be skipped for the next eligible ask.
        let (price_own, instance_own) = world
            .bot_best_ask_instance(&sku, &seller_a)
            .expect("next eligible");
        assert_eq!(price_own, 1_100);
        assert_eq!(instance_own.id, inst_b);
        // Cancelling the best ask reveals the next ask through the owner clear.
        world
            .cancel_order(&seller_a, &ask_a, world.world_time_ms)
            .expect("cancel best");
        world.bot_book_cache_clear_owner(&seller_a);
        let (price_next, instance_next) = world
            .bot_best_ask_instance(&sku, "taker")
            .expect("next ask after cancel");
        assert_eq!(price_next, 1_100);
        assert_eq!(instance_next.id, inst_b);
        // While the SKU is dirty/invalidated, another owner placing a worse ask
        // must not replace the still-cheaper existing ask.
        let ask_a2 = place_ask(&mut world, &seller_a, &sku, 1_200, &inst_a);
        world.bot_book_cache_note_placed(&ask_a2);
        let (price_dirty, instance_dirty) = world
            .bot_best_ask_instance(&sku, "taker")
            .expect("dirty fallback best");
        assert_eq!(price_dirty, 1_100);
        assert_eq!(instance_dirty.id, inst_b);
        // A clean cache merges a newly placed better ask into the full sorted list.
        world.bot_book_cache_init();
        let inst_c = mint_unique(&mut world, &seller_c, &sku);
        let ask_c = place_ask(&mut world, &seller_c, &sku, 900, &inst_c);
        world.bot_book_cache_note_placed(&ask_c);
        let (price_c, instance_c) = world
            .bot_best_ask_instance(&sku, "taker")
            .expect("new best");
        assert_eq!(price_c, 900);
        assert_eq!(instance_c.id, inst_c);
        // Filling the best ask invalidates it and leaves the next ask visible.
        let outcome = world
            .place_order(
                &buyer,
                &OrderRequest {
                    kind: "market".to_string(),
                    side: "buy".to_string(),
                    sku: sku.clone(),
                    qty: 1,
                    max_price_per_unit_cents: Some(900),
                    ..OrderRequest::default()
                },
                world.world_time_ms,
            )
            .expect("market buy");
        assert_eq!(outcome.trades.len(), 1);
        world.bot_book_cache_note_trades(&outcome.trades);
        let (price_after_fill, instance_after_fill) = world
            .bot_best_ask_instance(&sku, "taker")
            .expect("next ask after fill");
        assert_eq!(price_after_fill, 1_100);
        assert_eq!(instance_after_fill.id, inst_b);
        let _ = (ask_b, ask_a2, ask_c);
    }

    #[test]
    fn bot_book_cache_aggregates_duplicate_owner_sku_and_sorts_all_asks() {
        let mut world = load_world();
        let seller_a = profile(&mut world, "DupSellerA");
        let seller_b = profile(&mut world, "DupSellerB");
        let buyer = profile(&mut world, "DupBuyer");
        if let Some(profile) = world.profile_mut(&buyer) {
            profile.balances.market_cents = 1_000_000;
        }
        let sku = unique_sku(&world);
        let inst_a1 = mint_unique(&mut world, &seller_a, &sku);
        let inst_a2 = mint_unique(&mut world, &seller_a, &sku);
        let inst_b = mint_unique(&mut world, &seller_b, &sku);
        let _ask_a1 = place_ask(&mut world, &seller_a, &sku, 1_000, &inst_a1);
        let _ask_b = place_ask(&mut world, &seller_b, &sku, 1_100, &inst_b);
        let _ask_a2 = place_ask(&mut world, &seller_a, &sku, 1_200, &inst_a2);
        for price in [400_i64, 300_i64] {
            world
                .place_order(
                    &buyer,
                    &OrderRequest {
                        kind: "limit".to_string(),
                        side: "buy".to_string(),
                        sku: sku.clone(),
                        price_cents: Some(price),
                        qty: 1,
                        ..OrderRequest::default()
                    },
                    world.world_time_ms,
                )
                .expect("buy");
        }
        world.bot_book_cache_init();
        let cache = world.bots.book_cache.as_ref().expect("cache");
        assert_eq!(cache.open_sell_counts.get(&seller_a), Some(&2));
        assert_eq!(cache.open_sell_counts.get(&seller_b), Some(&1));
        assert_eq!(
            cache.open_sell_skus.get(&seller_a),
            Some(&BTreeSet::from([sku.clone()]))
        );
        assert_eq!(
            cache.open_buy_counts.get(&buyer),
            Some(&2),
            "duplicate owner SKU buys still count separately"
        );
        assert_eq!(
            cache.open_buy_skus.get(&buyer),
            Some(&BTreeSet::from([sku.clone()]))
        );
        let asks = cache.asks.get(&sku).expect("asks");
        assert_eq!(
            asks.iter()
                .map(|ask| (ask.price_cents, ask.owner_id.as_str()))
                .collect::<Vec<_>>(),
            vec![
                (1_000, seller_a.as_str()),
                (1_100, seller_b.as_str()),
                (1_200, seller_a.as_str()),
            ],
            "all asks retained in price order even for duplicate owner/SKU"
        );
        assert_eq!(cache.recent_sell_skus, vec![sku]);
    }

    #[test]
    fn sniper_variant_buy_values_and_matches_actual_best_eligible_ask() {
        let mut world = load_world();
        let seller_a = profile(&mut world, "SnSellA");
        let seller_b = profile(&mut world, "SnSellB");
        world.ensure_bots_initialized(T0);
        let sniper = world
            .bots
            .bots
            .values()
            .find(|bot| bot.archetype == "sniper" && bot.is_active())
            .cloned()
            .expect("sniper");
        let mut firm = sniper.clone();
        firm.focus_skus = vec![];
        firm.weekly_budget_cents = 500_000_000;
        firm.weekly_budget_overridden = true;
        firm.weekly_spent_cents = 0;
        if let Some(bot) = world.bots.bots.get_mut(&sniper.id) {
            bot.weekly_budget_cents = firm.weekly_budget_cents;
            bot.weekly_budget_overridden = true;
            bot.weekly_spent_cents = 0;
        }
        let _ = world.credit_venue_wallet(
            &sniper.actor_id,
            Wallet::Market,
            100_000_000,
            LedgerKind::ExternalFlow,
            None,
            "test",
            T0,
        );
        let sku = world
            .catalog
            .skus
            .iter()
            .filter(|(sku, meta)| {
                !meta.stackable
                    && meta.min_float_micro.is_some()
                    && world
                        .bots
                        .bots
                        .values()
                        .all(|bot| !bot.focus_skus.contains(sku))
            })
            .min_by_key(|(sku, meta)| (meta.seed_price_cents, (*sku).clone()))
            .map(|(sku, _)| sku.clone())
            .expect("non-focus unique");
        firm.focus_skus = vec![sku.clone()];
        let inst_a = mint_unique(&mut world, &seller_a, &sku);
        let inst_b = mint_unique(&mut world, &seller_b, &sku);
        let fair = crate::vault::pricing::instance_value_cents(
            &world,
            world.inventory.instances.get(&inst_a).expect("instance"),
        )
        .max(1);
        let ask_low = (fair * 8 / 10).max(1);
        let ask_high = (fair * 9 / 10).max(1);
        let _ = place_ask(&mut world, &seller_a, &sku, ask_low, &inst_a);
        let _ = place_ask(&mut world, &seller_b, &sku, ask_high, &inst_b);
        world.bot_book_cache_init();
        let bought = world.bot_sniper_variant_buy(&firm, &[], 1, world.world_time_ms, 1);
        assert_eq!(bought, 1, "sniper buys best eligible ask");
        assert_eq!(
            world
                .inventory
                .instances
                .get(&inst_a)
                .map(|instance| instance.owner_id.clone()),
            Some(sniper.actor_id.clone()),
            "sniper must buy the valued best-ask instance A"
        );
        assert_eq!(
            world
                .inventory
                .instances
                .get(&inst_b)
                .map(|instance| instance.owner_id.clone()),
            Some(seller_b.clone()),
            "higher-priced instance B remains unsold"
        );
    }

    #[test]
    fn unboxer_owned_container_open_requires_positive_remaining_budget() {
        let open_owned = |budget_cents: i64| {
            let mut world = load_world();
            world.ensure_bots_initialized(T0);
            let unboxer = world
                .bots
                .bots
                .values()
                .find(|bot| bot.is_active() && bot.archetype == "unboxer_alchemist")
                .cloned()
                .expect("unboxer");
            let container_sku = world
                .catalog
                .containers_by_sku
                .values()
                .find(|container| !container.requires_key && !container.drop_table.is_empty())
                .map(|container| container.sku.clone())
                .expect("keyless container with drops");
            let container = world
                .catalog
                .container_by_sku(&container_sku)
                .cloned()
                .expect("container meta");
            let target = container.drop_table[0].target_sku.clone();
            {
                let state = world
                    .market
                    .skus
                    .entry(target.clone())
                    .or_insert_with(|| SkuMarketState::seeded(100_000));
                state.seed_price_cents = 100_000;
                state.reference_price_cents = 100_000;
                state.reference_anchor_cents = 100_000;
                state.fvm_cents = 100_000;
            }
            // Mint one owned container so the path takes the zero purchase-cost
            // ("free open") branch guarded by the remaining-budget check.
            world
                .mint_stack(
                    &unboxer.actor_id,
                    &container_sku,
                    1,
                    100,
                    "test",
                    None,
                    None,
                )
                .expect("owned container");
            if let Some(bot) = world.bots.bots.get_mut(&unboxer.id) {
                bot.focus_skus = vec![container_sku.clone()];
                bot.weekly_budget_cents = budget_cents;
                bot.weekly_budget_overridden = true;
                bot.weekly_spent_cents = 0;
            }
            let firm = world
                .bots
                .bots
                .get(&unboxer.id)
                .cloned()
                .expect("firm snapshot");
            let owned_units = |world: &World| -> u64 {
                world
                    .inventory
                    .stacks
                    .values()
                    .filter(|stack| {
                        stack.owner_id == unboxer.actor_id && stack.sku == container_sku
                    })
                    .map(|stack| stack.qty)
                    .sum()
            };
            let before_units = owned_units(&world);
            assert!(before_units >= 1);
            let tick = u64::try_from(world.world_time_ms / world.rules.tick_ms.max(1)).unwrap_or(0);
            let outcome = world.bot_unboxer_containers_deep(&firm, &[], tick, world.world_time_ms);
            (outcome.opened_qty, before_units, owned_units(&world))
        };

        let (opened_zero, before_zero, after_zero) = open_owned(0);
        assert_eq!(
            opened_zero, 0,
            "zero remaining budget must block owned/free container open"
        );
        assert_eq!(
            after_zero, before_zero,
            "owned container must remain unopened while remaining budget is zero"
        );

        let (opened_positive, before_positive, after_positive) = open_owned(1);
        assert!(
            opened_positive > 0,
            "remaining budget > 0 must still allow owned/free open"
        );
        assert!(
            after_positive < before_positive,
            "owned container stock must be consumed when budget guard passes"
        );
    }
}
