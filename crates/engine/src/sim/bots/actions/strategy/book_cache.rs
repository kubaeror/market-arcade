#![allow(clippy::wildcard_imports)]

use super::*;

/// Maximum cached ordering depth inspected per bot decision.
pub(super) const BOT_BOOK_SAMPLE_DEPTH: usize = 256;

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
}
