//! Transient per-SKU order-book index.
//!
//! `MarketBookIndex` is derived from `market.orders` and never serialized.
//! It stores open limit orders at a positive-or-nonpositive price in a
//! deterministic `SKU -> side -> price -> FIFO queue` structure ordered by
//! `(price, seq, order_id)`, with per-level quantity/count, owner metadata and
//! source metadata so matching, preview, FVM and book views scale with the
//! number of levels/orders touched instead of scanning every order in the
//! world. Hydration/deserialization rebuilds the index and every mutation path
//! keeps it synchronized through [`MarketState`] helpers.

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use crate::market::state::{Order, OrderKind, OrderSide};

/// Participant/source category of resting book liquidity.
///
/// The legacy backed Market Maker actor is classified as
/// [`OrderSource::BackedMarketMaker`] by its configured actor id rather than a
/// hardcoded id in book aggregation. Future account-backed liquidity desks
/// (T35) can tag their quotes as [`OrderSource::VenueAccount`] or add a
/// dedicated source without changing the level aggregation shape.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub enum OrderSource {
    /// Ordinary user profile or external actor.
    #[default]
    Trader,
    /// Automated bot firm actor.
    Bot,
    /// Venue/account-backed liquidity actor (extensible for account desks).
    VenueAccount,
    /// Seeded backed Market Maker venue actor.
    BackedMarketMaker,
}

/// Per-owner breakdown at one book price level.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BookLevelOwner {
    /// Owner profile/actor id.
    pub owner_id: String,
    /// Resting open quantity for this owner at this level.
    pub qty: u64,
    /// Number of resting open orders for this owner at this level.
    pub order_count: usize,
    /// Participant/source classification of the owner.
    pub source: OrderSource,
}

/// Deterministic query-work counters for complexity bounds and tests.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct BookQueryStats {
    /// Number of SKUs whose indexed book was inspected (0 or 1 for single-SKU
    /// queries, or the number of SKUs in a full top-of-book map).
    pub skus_visited: usize,
    /// Price levels inspected.
    pub levels_visited: usize,
    /// Resting orders inspected.
    pub orders_visited: usize,
}

impl BookQueryStats {
    /// Sum of all visited units (useful for coarse complexity assertions).
    #[must_use]
    pub const fn total_visits(self) -> usize {
        self.skus_visited
            .saturating_add(self.levels_visited)
            .saturating_add(self.orders_visited)
    }

    pub(crate) fn visit_sku(&mut self) {
        self.skus_visited = self.skus_visited.saturating_add(1);
    }

    pub(crate) fn visit_level(&mut self, count: usize) {
        self.levels_visited = self.levels_visited.saturating_add(count);
    }

    pub(crate) fn visit_order(&mut self) {
        self.orders_visited = self.orders_visited.saturating_add(1);
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct QueuedOrder {
    pub(crate) seq: u64,
    pub(crate) order_id: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct SideLevel {
    pub(crate) orders: VecDeque<QueuedOrder>,
    pub(crate) qty: u64,
    pub(crate) owner_qty: BTreeMap<String, u64>,
    pub(crate) owner_count: BTreeMap<String, usize>,
    pub(crate) source_qty: BTreeMap<OrderSource, u64>,
    pub(crate) source_count: BTreeMap<OrderSource, usize>,
}

impl SideLevel {
    pub(crate) fn owner_qty(&self, owner_id: &str) -> u64 {
        self.owner_qty.get(owner_id).copied().unwrap_or(0)
    }

    pub(crate) fn source_qty(&self, source: OrderSource) -> u64 {
        self.source_qty.get(&source).copied().unwrap_or(0)
    }

    pub(crate) fn source_count(&self, source: OrderSource) -> usize {
        self.source_count.get(&source).copied().unwrap_or(0)
    }

    fn add(&mut self, order: &Order, source: OrderSource) {
        let queued = QueuedOrder {
            seq: order.seq,
            order_id: order.id.clone(),
        };
        let position = self.orders.partition_point(|existing| {
            (existing.seq, existing.order_id.as_str()) <= (queued.seq, queued.order_id.as_str())
        });
        if position == self.orders.len() {
            self.orders.push_back(queued);
        } else {
            self.orders.insert(position, queued);
        }
        self.qty = self.qty.saturating_add(order.remaining_qty);
        let owner_qty = self.owner_qty.entry(order.owner_id.clone()).or_insert(0);
        *owner_qty = owner_qty.saturating_add(order.remaining_qty);
        let owner_count = self.owner_count.entry(order.owner_id.clone()).or_insert(0);
        *owner_count = owner_count.saturating_add(1);
        let source_qty = self.source_qty.entry(source).or_insert(0);
        *source_qty = source_qty.saturating_add(order.remaining_qty);
        let source_count = self.source_count.entry(source).or_insert(0);
        *source_count = source_count.saturating_add(1);
    }

    fn remove(&mut self, order: &Order, source: OrderSource) {
        let position = self
            .orders
            .iter()
            .position(|queued| queued.order_id == order.id);
        debug_assert!(position.is_some(), "order {} not in price level", order.id);
        if let Some(position) = position {
            self.orders.remove(position);
        }
        self.qty = self.qty.saturating_sub(order.remaining_qty);
        self.subtract_owner(order, source);
    }

    fn subtract_owner(&mut self, order: &Order, source: OrderSource) {
        let qty = order.remaining_qty;
        if let Some(owner_qty) = self.owner_qty.get_mut(&order.owner_id) {
            debug_assert!(*owner_qty >= qty, "owner level qty underflow");
            *owner_qty = owner_qty.saturating_sub(qty);
            if *owner_qty == 0 {
                self.owner_qty.remove(&order.owner_id);
            }
        }
        if let Some(owner_count) = self.owner_count.get_mut(&order.owner_id) {
            *owner_count = owner_count.saturating_sub(1);
            if *owner_count == 0 {
                self.owner_count.remove(&order.owner_id);
            }
        }
        if let Some(source_qty) = self.source_qty.get_mut(&source) {
            debug_assert!(*source_qty >= qty, "source level qty underflow");
            *source_qty = source_qty.saturating_sub(qty);
            if *source_qty == 0 {
                self.source_qty.remove(&source);
            }
        }
        if let Some(source_count) = self.source_count.get_mut(&source) {
            *source_count = source_count.saturating_sub(1);
            if *source_count == 0 {
                self.source_count.remove(&source);
            }
        }
    }

    fn adjust_qty(&mut self, owner_id: &str, source: OrderSource, before_qty: u64, after_qty: u64) {
        let added = after_qty > before_qty;
        let delta = after_qty.abs_diff(before_qty);
        if added {
            self.qty = self.qty.saturating_add(delta);
            let owner = self.owner_qty.entry(owner_id.to_string()).or_insert(0);
            *owner = owner.saturating_add(delta);
            let source_qty = self.source_qty.entry(source).or_insert(0);
            *source_qty = source_qty.saturating_add(delta);
        } else {
            self.qty = self.qty.saturating_sub(delta);
            if let Some(owner) = self.owner_qty.get_mut(owner_id) {
                debug_assert!(*owner >= delta, "owner qty update underflow");
                *owner = owner.saturating_sub(delta);
                if *owner == 0 {
                    self.owner_qty.remove(owner_id);
                }
            }
            if let Some(source_qty) = self.source_qty.get_mut(&source) {
                debug_assert!(*source_qty >= delta, "source qty update underflow");
                *source_qty = source_qty.saturating_sub(delta);
                if *source_qty == 0 {
                    self.source_qty.remove(&source);
                }
            }
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct SideBook {
    pub(crate) levels: BTreeMap<i64, SideLevel>,
}

impl SideBook {
    fn remove_order(&mut self, price: i64, order: &Order, source: OrderSource) {
        let remove_level = if let Some(level) = self.levels.get_mut(&price) {
            level.remove(order, source);
            level.orders.is_empty()
        } else {
            debug_assert!(false, "price level {price} missing for order {}", order.id);
            false
        };
        if remove_level {
            self.levels.remove(&price);
        }
    }

    fn update_qty(
        &mut self,
        price: i64,
        owner_id: &str,
        source: OrderSource,
        before_qty: u64,
        after_qty: u64,
    ) {
        if let Some(level) = self.levels.get_mut(&price) {
            level.adjust_qty(owner_id, source, before_qty, after_qty);
        } else {
            debug_assert!(false, "price level {price} missing for qty update");
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct SkuBook {
    bids: SideBook,
    asks: SideBook,
}

impl SkuBook {
    fn side(&self, side: OrderSide) -> &SideBook {
        match side {
            OrderSide::Buy => &self.bids,
            OrderSide::Sell => &self.asks,
        }
    }

    fn side_mut(&mut self, side: OrderSide) -> &mut SideBook {
        match side {
            OrderSide::Buy => &mut self.bids,
            OrderSide::Sell => &mut self.asks,
        }
    }

    fn is_empty(&self) -> bool {
        self.bids.levels.is_empty() && self.asks.levels.is_empty()
    }
}

/// Transient per-SKU order-book index (derived, never serialized).
#[derive(Debug, Clone, Default)]
pub struct MarketBookIndex {
    books: BTreeMap<String, SkuBook>,
    /// All stored orders (including terminal history) keyed by owner.
    orders_by_owner: BTreeMap<String, BTreeSet<String>>,
    /// Open orders (exact `status.is_open()` set) keyed by owner.
    open_by_owner: BTreeMap<String, BTreeSet<String>>,
    /// Owner source classification used when indexing levels.
    owner_sources: BTreeMap<String, OrderSource>,
    /// Sum of positive resting order cash escrow per owner across all stored
    /// orders (maintained incrementally for O(owners) diagnostics).
    owner_escrow_cash: BTreeMap<String, i64>,
    /// Total stored orders with `status.is_open()` (maintained incrementally).
    open_order_count: usize,
}

impl PartialEq for MarketBookIndex {
    fn eq(&self, other: &Self) -> bool {
        self.books == other.books
            && self.orders_by_owner == other.orders_by_owner
            && self.open_by_owner == other.open_by_owner
            && self.owner_escrow_cash == other.owner_escrow_cash
    }
}

impl Eq for MarketBookIndex {}

const fn order_cash(order: &Order) -> i64 {
    if order.escrow.cash_cents > 0 {
        order.escrow.cash_cents
    } else {
        0
    }
}

const fn is_book_order(order: &Order) -> bool {
    order.status.is_open()
        && order.remaining_qty > 0
        && matches!(order.kind, OrderKind::Limit)
        && order.price_cents.is_some()
}

impl MarketBookIndex {
    /// Empties the transient index.
    pub fn clear(&mut self) {
        self.books.clear();
        self.orders_by_owner.clear();
        self.open_by_owner.clear();
        self.owner_sources.clear();
        self.owner_escrow_cash.clear();
        self.open_order_count = 0;
    }

    /// Rebuilds the entire index from raw `orders`, preserving known owner
    /// source classifications and defaulting unknown owners to
    /// [`OrderSource::Trader`].
    pub fn rebuild_from_orders(&mut self, orders: &BTreeMap<String, Order>) {
        let sources = std::mem::take(&mut self.owner_sources);
        self.rebuild_from_orders_with_sources(orders, sources);
    }

    /// Rebuilds the entire index from raw `orders` and an explicit owner source
    /// map.
    pub fn rebuild_from_orders_with_sources(
        &mut self,
        orders: &BTreeMap<String, Order>,
        owner_sources: BTreeMap<String, OrderSource>,
    ) {
        self.clear();
        self.owner_sources = owner_sources;
        for order in orders.values() {
            self.on_insert(order);
        }
    }

    /// Returns whether the built level/owner tables match `orders` exactly.
    #[must_use]
    pub fn is_consistent_with_orders(&self, orders: &BTreeMap<String, Order>) -> bool {
        let mut expected = Self {
            owner_sources: self.owner_sources.clone(),
            ..Self::default()
        };
        for order in orders.values() {
            expected.on_insert(order);
        }
        self.books == expected.books
            && self.orders_by_owner == expected.orders_by_owner
            && self.open_by_owner == expected.open_by_owner
            && self.owner_escrow_cash == expected.owner_escrow_cash
    }

    /// Registers/reclassifies an owner's source. Rebuilds price levels if the
    /// owner already has indexed resting orders and the source changed.
    pub(crate) fn set_owner_source(
        &mut self,
        orders: &BTreeMap<String, Order>,
        owner_id: &str,
        source: OrderSource,
    ) {
        let previous = self
            .owner_sources
            .insert(owner_id.to_string(), source)
            .unwrap_or_default();
        if previous != source && self.open_by_owner.contains_key(owner_id) {
            self.rebuild_levels(orders);
        }
    }

    /// Returns the source classification for `owner_id`.
    #[must_use]
    pub fn owner_source(&self, owner_id: &str) -> OrderSource {
        self.owner_sources
            .get(owner_id)
            .copied()
            .unwrap_or_default()
    }

    fn rebuild_levels(&mut self, orders: &BTreeMap<String, Order>) {
        self.books.clear();
        for order in orders.values() {
            if is_book_order(order) {
                let source = self.owner_source(&order.owner_id);
                self.insert_level(order, source);
            }
        }
    }

    fn insert_level(&mut self, order: &Order, source: OrderSource) {
        let Some(price) = order.price_cents else {
            return;
        };
        let sku = self.books.entry(order.sku.clone()).or_default();
        sku.side_mut(order.side)
            .levels
            .entry(price)
            .or_default()
            .add(order, source);
    }

    fn remove_level(&mut self, order: &Order, source: OrderSource) {
        let Some(price) = order.price_cents else {
            return;
        };
        let remove_sku = if let Some(sku) = self.books.get_mut(&order.sku) {
            sku.side_mut(order.side).remove_order(price, order, source);
            sku.is_empty()
        } else {
            debug_assert!(false, "sku {} missing for order {}", order.sku, order.id);
            false
        };
        if remove_sku {
            self.books.remove(&order.sku);
        }
    }

    fn add_owner_maps(&mut self, order: &Order) {
        self.orders_by_owner
            .entry(order.owner_id.clone())
            .or_default()
            .insert(order.id.clone());
        if order.status.is_open() {
            self.open_by_owner
                .entry(order.owner_id.clone())
                .or_default()
                .insert(order.id.clone());
            self.open_order_count = self.open_order_count.saturating_add(1);
        }
        let cash = order_cash(order);
        if cash > 0 {
            let entry = self
                .owner_escrow_cash
                .entry(order.owner_id.clone())
                .or_insert(0);
            *entry = entry.saturating_add(cash);
        }
    }

    fn remove_owner_maps(&mut self, order: &Order) {
        if let Some(ids) = self.orders_by_owner.get_mut(&order.owner_id) {
            ids.remove(&order.id);
            if ids.is_empty() {
                self.orders_by_owner.remove(&order.owner_id);
            }
        }
        if order.status.is_open() {
            if let Some(ids) = self.open_by_owner.get_mut(&order.owner_id) {
                ids.remove(&order.id);
                if ids.is_empty() {
                    self.open_by_owner.remove(&order.owner_id);
                }
            }
            self.open_order_count = self.open_order_count.saturating_sub(1);
        }
        let cash = order_cash(order);
        if cash > 0
            && let Some(total) = self.owner_escrow_cash.get_mut(&order.owner_id)
        {
            *total = total.saturating_sub(cash);
            if *total == 0 {
                self.owner_escrow_cash.remove(&order.owner_id);
            }
        }
    }

    fn adjust_owner_cash(&mut self, owner_id: &str, before: i64, after: i64) {
        let before = before.max(0);
        let after = after.max(0);
        if before == after {
            return;
        }
        if after > before {
            let entry = self
                .owner_escrow_cash
                .entry(owner_id.to_string())
                .or_insert(0);
            *entry = entry.saturating_add(after - before);
        } else if let Some(total) = self.owner_escrow_cash.get_mut(owner_id) {
            *total = total.saturating_sub(before - after);
            if *total == 0 {
                self.owner_escrow_cash.remove(owner_id);
            }
        }
    }

    /// Incrementally indexes a newly stored order.
    pub(crate) fn on_insert(&mut self, order: &Order) {
        if !self.owner_sources.contains_key(&order.owner_id) {
            self.owner_sources
                .insert(order.owner_id.clone(), OrderSource::default());
        }
        self.add_owner_maps(order);
        if is_book_order(order) {
            let source = self.owner_source(&order.owner_id);
            self.insert_level(order, source);
        }
    }

    /// Incrementally removes a stored order that is about to be removed.
    pub(crate) fn on_remove(&mut self, order: &Order) {
        let source = self.owner_source(&order.owner_id);
        if is_book_order(order) {
            self.remove_level(order, source);
        }
        self.remove_owner_maps(order);
    }

    /// Incrementally updates the index after an in-place order mutation.
    #[allow(clippy::too_many_lines)]
    pub(crate) fn on_update(&mut self, before: &Order, after: &Order) {
        // Owner bookkeeping.
        if before.owner_id == after.owner_id {
            if before.status.is_open() != after.status.is_open() {
                if after.status.is_open() {
                    self.open_by_owner
                        .entry(after.owner_id.clone())
                        .or_default()
                        .insert(after.id.clone());
                    self.open_order_count = self.open_order_count.saturating_add(1);
                } else {
                    if let Some(ids) = self.open_by_owner.get_mut(&before.owner_id) {
                        ids.remove(&before.id);
                        if ids.is_empty() {
                            self.open_by_owner.remove(&before.owner_id);
                        }
                    }
                    self.open_order_count = self.open_order_count.saturating_sub(1);
                }
            }
            self.adjust_owner_cash(
                &before.owner_id,
                before.escrow.cash_cents,
                after.escrow.cash_cents,
            );
        } else {
            if let Some(ids) = self.orders_by_owner.get_mut(&before.owner_id) {
                ids.remove(&before.id);
                if ids.is_empty() {
                    self.orders_by_owner.remove(&before.owner_id);
                }
            }
            if before.status.is_open() {
                if let Some(ids) = self.open_by_owner.get_mut(&before.owner_id) {
                    ids.remove(&before.id);
                    if ids.is_empty() {
                        self.open_by_owner.remove(&before.owner_id);
                    }
                }
                self.open_order_count = self.open_order_count.saturating_sub(1);
            }
            self.orders_by_owner
                .entry(after.owner_id.clone())
                .or_default()
                .insert(after.id.clone());
            if after.status.is_open() {
                self.open_by_owner
                    .entry(after.owner_id.clone())
                    .or_default()
                    .insert(after.id.clone());
                self.open_order_count = self.open_order_count.saturating_add(1);
            }
            let before_cash = order_cash(before);
            if before_cash > 0
                && let Some(total) = self.owner_escrow_cash.get_mut(&before.owner_id)
            {
                *total = total.saturating_sub(before_cash);
                if *total == 0 {
                    self.owner_escrow_cash.remove(&before.owner_id);
                }
            }
            let after_cash = order_cash(after);
            if after_cash > 0 {
                let entry = self
                    .owner_escrow_cash
                    .entry(after.owner_id.clone())
                    .or_insert(0);
                *entry = entry.saturating_add(after_cash);
            }
        }

        let before_book = is_book_order(before);
        let after_book = is_book_order(after);
        let stable_key = before.sku == after.sku
            && before.side == after.side
            && before.price_cents == after.price_cents
            && before.seq == after.seq
            && before.owner_id == after.owner_id
            && before.id == after.id;
        match (before_book, after_book) {
            (true, true) if stable_key => {
                if before.remaining_qty != after.remaining_qty {
                    let source = self.owner_source(&after.owner_id);
                    let Some(price) = after.price_cents else {
                        return;
                    };
                    let remove_sku = if let Some(sku) = self.books.get_mut(&after.sku) {
                        sku.side_mut(after.side).update_qty(
                            price,
                            &after.owner_id,
                            source,
                            before.remaining_qty,
                            after.remaining_qty,
                        );
                        sku.is_empty()
                    } else {
                        false
                    };
                    if remove_sku {
                        self.books.remove(&after.sku);
                    }
                }
            }
            (true, true) => {
                let before_source = self.owner_source(&before.owner_id);
                self.remove_level(before, before_source);
                let after_source = self.owner_source(&after.owner_id);
                self.insert_level(after, after_source);
            }
            (true, false) => {
                let source = self.owner_source(&before.owner_id);
                self.remove_level(before, source);
            }
            (false, true) => {
                let source = self.owner_source(&after.owner_id);
                self.insert_level(after, source);
            }
            (false, false) => {}
        }
    }

    /// Number of indexed book price levels across all SKUs.
    #[must_use]
    pub fn level_count(&self) -> usize {
        self.books
            .values()
            .map(|sku| sku.bids.levels.len().saturating_add(sku.asks.levels.len()))
            .sum()
    }

    /// Number of resting orders currently in price levels.
    #[must_use]
    pub fn indexed_order_count(&self) -> usize {
        self.books
            .values()
            .flat_map(|sku| sku.bids.levels.values().chain(sku.asks.levels.values()))
            .map(|level| level.orders.len())
            .sum()
    }

    /// Total number of stored orders whose status is open.
    #[must_use]
    pub fn open_order_count(&self) -> usize {
        self.open_order_count
    }

    /// Number of stored orders whose owner is `owner_id` (open + history).
    #[must_use]
    pub fn order_count_for_owner(&self, owner_id: &str) -> usize {
        self.orders_by_owner.get(owner_id).map_or(0, BTreeSet::len)
    }

    /// Number of open orders whose owner is `owner_id`.
    #[must_use]
    pub fn open_order_count_for_owner(&self, owner_id: &str) -> u64 {
        self.open_by_owner
            .get(owner_id)
            .map_or(0, |ids| u64::try_from(ids.len()).unwrap_or(u64::MAX))
    }

    /// Whether `owner_id` has any open order for `sku` on `side`.
    #[must_use]
    pub(crate) fn has_open_order_for(
        &self,
        orders: &BTreeMap<String, Order>,
        owner_id: &str,
        sku: &str,
        side: OrderSide,
    ) -> bool {
        self.open_ids_for_owner(owner_id).any(|id| {
            orders.get(id).is_some_and(|order| {
                order.sku == sku && order.side == side && order.status.is_open()
            })
        })
    }

    pub(crate) fn side_levels(
        &self,
        sku: &str,
        side: OrderSide,
    ) -> Option<&BTreeMap<i64, SideLevel>> {
        let sku_book = self.books.get(sku)?;
        let side_book = sku_book.side(side);
        (!side_book.levels.is_empty()).then_some(&side_book.levels)
    }

    pub(crate) fn indexed_skus(&self) -> impl Iterator<Item = &String> {
        self.books.keys()
    }

    /// Open order ids for `owner_id` sorted by order id.
    pub fn open_ids_for_owner<'a>(&'a self, owner_id: &str) -> impl Iterator<Item = &'a String> {
        self.open_by_owner
            .get(owner_id)
            .into_iter()
            .flat_map(BTreeSet::iter)
    }

    pub(crate) fn all_ids_for_owner<'a>(
        &'a self,
        owner_id: &str,
    ) -> impl Iterator<Item = &'a String> {
        self.orders_by_owner
            .get(owner_id)
            .into_iter()
            .flat_map(BTreeSet::iter)
    }

    pub(crate) fn owners_with_escrow_cash(&self) -> impl Iterator<Item = (&String, i64)> {
        self.owner_escrow_cash
            .iter()
            .map(|(owner, cash)| (owner, *cash))
    }

    pub(crate) fn owner_escrow_cash_cents(&self, owner_id: &str) -> i64 {
        self.owner_escrow_cash.get(owner_id).copied().unwrap_or(0)
    }

    pub(crate) fn all_open_ids(&self) -> impl Iterator<Item = &String> {
        self.open_by_owner.values().flat_map(BTreeSet::iter)
    }

    /// Best price level `(price, total_qty)` on one side.
    #[must_use]
    pub fn best_level(&self, sku: &str, side: OrderSide) -> Option<(i64, u64)> {
        let levels = self.side_levels(sku, side)?;
        let (price, level) = match side {
            OrderSide::Buy => levels.iter().next_back()?,
            OrderSide::Sell => levels.iter().next()?,
        };
        Some((*price, level.qty))
    }

    /// Best price level `(price, remaining_qty_excluding_owner)` on one side.
    #[must_use]
    pub fn best_level_excluding_owner(
        &self,
        sku: &str,
        side: OrderSide,
        excluded_owner: &str,
    ) -> Option<(i64, u64)> {
        let levels = self.side_levels(sku, side)?;
        let mut visit = |(price, level): (&i64, &SideLevel)| {
            let remaining = level.qty.saturating_sub(level.owner_qty(excluded_owner));
            (remaining > 0).then_some((*price, remaining))
        };
        match side {
            OrderSide::Buy => levels.iter().rev().find_map(&mut visit),
            OrderSide::Sell => levels.iter().find_map(&mut visit),
        }
    }

    /// Per-owner breakdown for one price level, sorted by owner id.
    #[must_use]
    pub fn level_owners(
        &self,
        sku: &str,
        side: OrderSide,
        price_cents: i64,
    ) -> Vec<BookLevelOwner> {
        let Some(levels) = self.side_levels(sku, side) else {
            return Vec::new();
        };
        let Some(level) = levels.get(&price_cents) else {
            return Vec::new();
        };
        level
            .owner_qty
            .iter()
            .map(|(owner_id, qty)| BookLevelOwner {
                owner_id: owner_id.clone(),
                qty: *qty,
                order_count: level.owner_count.get(owner_id).copied().unwrap_or(0),
                source: self.owner_source(owner_id),
            })
            .collect()
    }

    /// Order ids at one price level in FIFO `(seq, order_id)` order.
    #[must_use]
    pub fn level_order_ids(&self, sku: &str, side: OrderSide, price_cents: i64) -> Vec<String> {
        let Some(levels) = self.side_levels(sku, side) else {
            return Vec::new();
        };
        levels.get(&price_cents).map_or_else(Vec::new, |level| {
            level
                .orders
                .iter()
                .map(|queued| queued.order_id.clone())
                .collect()
        })
    }
}
