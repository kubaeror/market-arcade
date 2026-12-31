#![allow(clippy::wildcard_imports)]

use super::book_cache::BOT_BOOK_SAMPLE_DEPTH;
use super::roles::BOT_OWNED_INSPECT_LIMIT;
use super::*;

impl World {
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

    pub(super) fn bot_owned_unlocked_instances_bounded(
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

    pub(super) fn bot_owned_unlocked_stacks_bounded(
        &self,
        actor_id: &str,
        limit: usize,
    ) -> Vec<ItemStack> {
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

    pub(super) fn bot_open_order_skus(&self, actor_id: &str, side: OrderSide) -> BTreeSet<String> {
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

    pub(super) fn bot_open_order_count(&self, actor_id: &str, side: Option<OrderSide>) -> usize {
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
    pub(super) fn bot_candidate_skus(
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

    pub(super) fn bot_best_ask_instance(
        &self,
        sku: &str,
        taker_actor: &str,
    ) -> Option<(i64, ItemInstance)> {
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
}
