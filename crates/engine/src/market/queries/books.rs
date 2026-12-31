use crate::error::WorldError;
use crate::market::book::{aggregate_levels, mid_and_spread};
use crate::market::liquidity::LiquidityQuoteLevel;
use crate::market::query_views::{
    MARKET_DEPTH_MAX_LEVELS, MARKET_DEPTH_MAX_OFFERS, MARKET_DEPTH_MAX_OFFERS_PER_LEVEL,
    MarketDepthBook, MarketDepthLevel, MarketDepthOffer, MarketDepthSummary, OrderBookLevel,
    OrderBookView,
};
use crate::market::state::OrderSide;
use crate::valuation;

type DepthLevelAccum = (u64, usize, Vec<MarketDepthOffer>);

struct MergedLiquidityRow {
    qty: u64,
    order_count: usize,
    own_qty: u64,
    market_maker_qty: u64,
    market_maker_order_count: usize,
}

/// Merges real aggregated levels with derived account-backed liquidity levels
/// by price for public book views (best-first, cumulative quantity, depth cap).
fn merge_liquidity_levels(
    real: Vec<OrderBookLevel>,
    derived: Option<&[LiquidityQuoteLevel]>,
    side: OrderSide,
    viewer: Option<&str>,
    depth: usize,
) -> Vec<OrderBookLevel> {
    let Some(derived) = derived.filter(|levels| !levels.is_empty()) else {
        return real;
    };
    let empty_row = || MergedLiquidityRow {
        qty: 0,
        order_count: 0,
        own_qty: 0,
        market_maker_qty: 0,
        market_maker_order_count: 0,
    };
    let mut by_price: std::collections::BTreeMap<i64, MergedLiquidityRow> =
        std::collections::BTreeMap::new();
    for level in real {
        let entry = by_price.entry(level.price_cents).or_insert_with(empty_row);
        entry.qty = entry.qty.saturating_add(level.qty);
        entry.order_count = entry.order_count.saturating_add(level.order_count);
        entry.own_qty = entry.own_qty.saturating_add(level.own_qty);
        entry.market_maker_qty = entry
            .market_maker_qty
            .saturating_add(level.market_maker_qty);
        entry.market_maker_order_count = entry
            .market_maker_order_count
            .saturating_add(level.market_maker_order_count);
    }
    for level in derived {
        if level.side != side || !level.executable || level.remaining_qty == 0 {
            continue;
        }
        let entry = by_price.entry(level.price_cents).or_insert_with(empty_row);
        entry.qty = entry.qty.saturating_add(level.remaining_qty);
        entry.order_count = entry.order_count.saturating_add(1);
        if viewer == Some(level.owner_id.as_str()) {
            entry.own_qty = entry.own_qty.saturating_add(level.remaining_qty);
        }
        entry.market_maker_qty = entry.market_maker_qty.saturating_add(level.remaining_qty);
        entry.market_maker_order_count = entry.market_maker_order_count.saturating_add(1);
    }
    let mut rows: Vec<(i64, MergedLiquidityRow)> = by_price.into_iter().collect();
    match side {
        OrderSide::Buy => rows.reverse(),
        OrderSide::Sell => {}
    }
    rows.truncate(depth);
    let mut cumulative = 0u64;
    rows.into_iter()
        .map(|(price_cents, row)| {
            cumulative = cumulative.saturating_add(row.qty);
            OrderBookLevel {
                price_cents,
                qty: row.qty,
                order_count: row.order_count,
                cumulative_qty: cumulative,
                own_qty: row.own_qty,
                market_maker_qty: row.market_maker_qty,
                market_maker_order_count: row.market_maker_order_count,
            }
        })
        .collect()
}

impl crate::world::World {
    /// Builds the aggregated public order book (top `depth` levels per side,
    /// iceberg tips only) with optional own-order markers for `viewer`.
    /// `fvm_cents` is own-quote-excluded when a viewer is supplied.
    ///
    /// # Errors
    ///
    /// Returns [`WorldError::InvalidSku`] for unknown SKUs.
    pub fn order_book(
        &self,
        sku: &str,
        viewer: Option<&str>,
        depth: usize,
    ) -> Result<OrderBookView, WorldError> {
        let derived = self.derived_market_state(sku)?;
        let depth = depth.clamp(1, 100);
        let liquidity_book = if self.liquidity_executable_enabled() && self.is_sku_tradable(sku) {
            Some(self.liquidity_book(sku)?)
        } else {
            None
        };
        let bids = merge_liquidity_levels(
            aggregate_levels(&self.market, sku, OrderSide::Buy, viewer, Some(depth)),
            liquidity_book.as_ref().map(|book| book.bids.as_slice()),
            OrderSide::Buy,
            viewer,
            depth,
        );
        let asks = merge_liquidity_levels(
            aggregate_levels(&self.market, sku, OrderSide::Sell, viewer, Some(depth)),
            liquidity_book.as_ref().map(|book| book.asks.as_slice()),
            OrderSide::Sell,
            viewer,
            depth,
        );
        let best_bid = bids.first().map(|level| level.price_cents);
        let best_ask = asks.first().map(|level| level.price_cents);
        let (mid_cents, spread_bps) = mid_and_spread(best_bid, best_ask);
        let state = self.market.skus.get(sku);
        let tick_ms = self.rules.tick_ms.max(1);
        let elapsed = self.world_time_ms.saturating_sub(self.created_at_ms).max(0);
        let ticks_elapsed = elapsed.div_euclid(tick_ms);
        let last_price_cents = state
            .and_then(|state| state.last_price_cents)
            .or_else(|| (ticks_elapsed > 0).then_some(derived.reference_cents));
        let mut own_orders = Vec::new();
        if let Some(viewer) = viewer {
            let mut owned: Vec<&crate::market::state::Order> = self
                .market
                .book_index
                .open_ids_for_owner(viewer)
                .filter_map(|id| self.market.orders.get(id))
                .filter(|order| order.sku == sku && order.status.is_open())
                .collect();
            owned.sort_by(|a, b| {
                b.created_at_ms
                    .cmp(&a.created_at_ms)
                    .then_with(|| b.id.cmp(&a.id))
            });
            own_orders = owned
                .into_iter()
                .map(|order| self.enriched_order_view(order))
                .collect();
        }
        Ok(OrderBookView {
            sku: sku.to_string(),
            bids,
            asks,
            best_bid_cents: best_bid,
            best_ask_cents: best_ask,
            mid_cents,
            spread_bps,
            last_price_cents,
            reference_price_cents: derived.reference_cents,
            fvm_cents: valuation::fvm_for_viewer_derived(
                &self.market,
                sku,
                viewer,
                &derived,
                &self.rules.valuation,
            )?,
            own_orders,
        })
    }

    /// Builds the bounded executable account-owned Market depth book for
    /// `sku`: derived desk quotes and real resting book orders merged by price
    /// with concrete public owner labels, source tags, quote ids/generation,
    /// TTL/expiry and deterministic payload caps.
    ///
    /// # Errors
    ///
    /// Returns [`WorldError::InvalidSku`] for unknown SKUs.
    #[allow(clippy::too_many_lines)]
    pub fn market_depth_book(
        &self,
        sku: &str,
        _viewer: Option<&str>,
        depth: usize,
    ) -> Result<MarketDepthBook, WorldError> {
        let _ = self.derived_market_state(sku)?;
        let depth = depth.clamp(1, MARKET_DEPTH_MAX_LEVELS);
        let tick_ms = self.rules.tick_ms.max(1);
        let liquidity_book = if self.liquidity_executable_enabled() && self.is_sku_tradable(sku) {
            Some(self.liquidity_book(sku)?)
        } else {
            None
        };
        let build_side = |side: OrderSide| -> Vec<MarketDepthLevel> {
            let mut by_price: std::collections::BTreeMap<i64, DepthLevelAccum> =
                std::collections::BTreeMap::new();
            if let Some(book) = liquidity_book.as_ref() {
                let levels = match side {
                    OrderSide::Buy => &book.bids,
                    OrderSide::Sell => &book.asks,
                };
                for level in levels {
                    if !level.executable || level.remaining_qty == 0 {
                        continue;
                    }
                    let entry = by_price
                        .entry(level.price_cents)
                        .or_insert((0, 0, Vec::new()));
                    entry.0 = entry.0.saturating_add(level.remaining_qty);
                    entry.1 = entry.1.saturating_add(1);
                    if entry.2.len() < MARKET_DEPTH_MAX_OFFERS_PER_LEVEL {
                        entry.2.push(MarketDepthOffer {
                            quote_id: Some(level.quote_id.clone()),
                            order_id: None,
                            owner_actor_id: level.owner_id.clone(),
                            owner_label: level.owner_label.clone(),
                            source: level.source.clone(),
                            price_cents: level.price_cents,
                            qty: level.remaining_qty,
                            executable: level.executable,
                            generation: level.generation,
                            revision: level.revision,
                            issued_tick: level.issued_tick,
                            expires_tick: level.expires_tick,
                            ttl_ticks: level.ttl_ticks,
                            expires_at_ms: i64::try_from(level.expires_tick)
                                .unwrap_or(i64::MAX)
                                .saturating_mul(tick_ms),
                            level: level.level,
                        });
                    }
                }
            }
            if let Some(levels) = self.market.book_index.side_levels(sku, side) {
                for (&price, level) in levels {
                    if level.qty == 0 {
                        continue;
                    }
                    let entry = by_price.entry(price).or_insert((0, 0, Vec::new()));
                    for queued in &level.orders {
                        let Some(order) = self.market.orders.get(&queued.order_id) else {
                            continue;
                        };
                        if order.sku != sku
                            || order.side != side
                            || !order.status.is_open()
                            || order.remaining_qty == 0
                            || order.kind != crate::market::OrderKind::Limit
                            || order.price_cents != Some(price)
                        {
                            continue;
                        }
                        entry.0 = entry.0.saturating_add(order.remaining_qty);
                        entry.1 = entry.1.saturating_add(1);
                        if entry.2.len() < MARKET_DEPTH_MAX_OFFERS_PER_LEVEL {
                            entry.2.push(MarketDepthOffer {
                                quote_id: None,
                                order_id: Some(order.id.clone()),
                                owner_actor_id: order.owner_id.clone(),
                                owner_label: crate::economy::public_actor_label(
                                    self,
                                    &order.owner_id,
                                ),
                                source: "order_book".to_string(),
                                price_cents: price,
                                qty: order.remaining_qty,
                                executable: true,
                                generation: 0,
                                revision: 0,
                                issued_tick: 0,
                                expires_tick: 0,
                                ttl_ticks: 0,
                                expires_at_ms: 0,
                                level: 0,
                            });
                        }
                    }
                }
            }
            let mut rows: Vec<(i64, DepthLevelAccum)> = by_price.into_iter().collect();
            match side {
                OrderSide::Buy => rows.reverse(),
                OrderSide::Sell => {}
            }
            rows.truncate(depth);
            let mut cumulative = 0u64;
            let mut total_offers = 0usize;
            let mut out = Vec::with_capacity(rows.len());
            for (index, (price_cents, (qty, order_count, mut offers))) in
                rows.into_iter().enumerate()
            {
                cumulative = cumulative.saturating_add(qty);
                offers.sort_by(|a, b| {
                    let a_derived = a.source == crate::market::LIQUIDITY_DESK_SOURCE;
                    let b_derived = b.source == crate::market::LIQUIDITY_DESK_SOURCE;
                    b_derived
                        .cmp(&a_derived)
                        .then_with(|| a.owner_actor_id.cmp(&b.owner_actor_id))
                        .then_with(|| a.quote_id.cmp(&b.quote_id))
                        .then_with(|| a.order_id.cmp(&b.order_id))
                });
                let remaining_budget = MARKET_DEPTH_MAX_OFFERS.saturating_sub(total_offers);
                offers.truncate(remaining_budget.min(MARKET_DEPTH_MAX_OFFERS_PER_LEVEL));
                total_offers = total_offers.saturating_add(offers.len());
                let level_index = u8::try_from(index + 1).unwrap_or(u8::MAX);
                let offers = offers
                    .into_iter()
                    .map(|mut offer| {
                        offer.level = level_index;
                        offer
                    })
                    .collect::<Vec<_>>();
                out.push(MarketDepthLevel {
                    level: level_index,
                    price_cents,
                    qty,
                    cumulative_qty: cumulative,
                    order_count,
                    offers,
                });
            }
            out
        };
        let bids = build_side(OrderSide::Buy);
        let asks = build_side(OrderSide::Sell);
        let best_bid = bids.first().map(|level| level.price_cents);
        let best_ask = asks.first().map(|level| level.price_cents);
        let (mid_cents, spread_bps) = mid_and_spread(best_bid, best_ask);
        let has_derived = bids
            .iter()
            .chain(asks.iter())
            .flat_map(|level| level.offers.iter())
            .any(|offer| offer.source == crate::market::LIQUIDITY_DESK_SOURCE);
        let has_offers = bids
            .iter()
            .chain(asks.iter())
            .any(|level| !level.offers.is_empty());
        let source = if has_derived {
            crate::market::LIQUIDITY_DESK_SOURCE.to_string()
        } else if has_offers {
            "order_book".to_string()
        } else {
            "none".to_string()
        };
        Ok(MarketDepthBook {
            sku: sku.to_string(),
            executable: has_offers,
            source,
            generation: liquidity_book.as_ref().map_or(0, |book| book.generation),
            revision: liquidity_book
                .as_ref()
                .map_or(self.revision, |book| book.revision.max(self.revision)),
            mid_cents,
            spread_bps,
            bids,
            asks,
        })
    }

    /// Compact executable depth summary for Market list/card summaries.
    ///
    /// # Errors
    ///
    /// Returns [`WorldError::InvalidSku`] for unknown SKUs.
    pub fn market_depth_summary(
        &self,
        sku: &str,
        viewer: Option<&str>,
    ) -> Result<MarketDepthSummary, WorldError> {
        let book = self.market_depth_book(sku, viewer, MARKET_DEPTH_MAX_LEVELS)?;
        // `viewer` is retained on the summary API for parity with public
        // quote/book views; executable depth is public.
        let best_bid = book.bids.first();
        let best_ask = book.asks.first();
        let offer_count = book
            .bids
            .iter()
            .chain(book.asks.iter())
            .map(|level| u64::try_from(level.offers.len()).unwrap_or(u64::MAX))
            .fold(0u64, u64::saturating_add);
        Ok(MarketDepthSummary {
            best_bid_cents: best_bid.map(|level| level.price_cents),
            best_bid_qty: best_bid.map(|level| level.qty),
            best_bid_source: best_bid
                .and_then(|level| level.offers.first())
                .map(|offer| offer.source.clone()),
            best_ask_cents: best_ask.map(|level| level.price_cents),
            best_ask_qty: best_ask.map(|level| level.qty),
            best_ask_source: best_ask
                .and_then(|level| level.offers.first())
                .map(|offer| offer.source.clone()),
            bid_depth_units: book
                .bids
                .iter()
                .map(|level| level.qty)
                .fold(0u64, u64::saturating_add),
            ask_depth_units: book
                .asks
                .iter()
                .map(|level| level.qty)
                .fold(0u64, u64::saturating_add),
            bid_level_count: u64::try_from(book.bids.len()).unwrap_or(u64::MAX),
            ask_level_count: u64::try_from(book.asks.len()).unwrap_or(u64::MAX),
            offer_count,
            mid_cents: book.mid_cents,
            spread_bps: book.spread_bps,
            executable: book.executable,
            source: book.source,
            generation: book.generation,
            revision: book.revision,
        })
    }
}
