//! Public Global Tape: append-only public trade prints with bounded snapshot
//! history, pagination and filters (design §5.7).

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use domain::enums::Venue;

use crate::market::OrderSide;

/// Base tape rollup bucket width (5 minutes) in world milliseconds.
pub const TAPE_ROLLUP_BUCKET_MS: i64 = 300_000;
/// Hard cap on retained base tape rollup buckets (14 days at 5m buckets).
pub const MAX_TAPE_ROLLUP_BUCKETS: usize = 4_032;

/// Input used to append one Global Tape entry from a public fill.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TapePrintInput {
    /// Traded SKU.
    pub sku: String,
    /// Units traded.
    pub qty: u64,
    /// Unit price in cents.
    pub unit_price_cents: i64,
    /// Gross notional in cents (`unit_price_cents * qty`).
    pub gross_cents: i64,
    /// Settlement venue.
    pub venue: Venue,
    /// Buyer profile/actor id.
    pub buyer_id: String,
    /// Seller profile/actor id.
    pub seller_id: String,
    /// Aggressor side when known.
    pub side: Option<OrderSide>,
    /// Internal trade serial.
    pub trade_id: Option<u64>,
    /// Taker order id.
    pub order_id: Option<String>,
    /// Resting maker order id.
    pub maker_order_id: Option<String>,
    /// Related entity ids (promo, event, order, iceberg, …).
    pub related_ids: Vec<String>,
    /// Seller fee in cents.
    pub fee_cents: i64,
}

/// One public Global Tape print.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TapeEntry {
    /// Monotonic print id (1-based).
    pub id: u64,
    /// Game-time timestamp in milliseconds.
    pub world_time_ms: i64,
    /// World revision at which the print was produced.
    #[serde(default)]
    pub revision: u64,
    /// SKU printed.
    pub sku: String,
    /// Units traded.
    pub qty: u64,
    /// Unit price in cents.
    pub unit_price_cents: i64,
    /// Gross notional in cents.
    pub gross_cents: i64,
    /// Settlement venue (`market`, `vault_retail`, …).
    pub venue: Venue,
    /// Buyer profile/actor id.
    pub buyer_id: String,
    /// Resolved public buyer label (profile name, firm/contact alias or
    /// house book label).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub buyer_label: Option<String>,
    /// Seller profile/actor id.
    pub seller_id: String,
    /// Resolved public seller label.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seller_label: Option<String>,
    /// Aggressor side when known.
    #[serde(default)]
    pub side: Option<OrderSide>,
    /// Internal trade id when known.
    #[serde(default)]
    pub trade_id: Option<u64>,
    /// Taker order id when known.
    #[serde(default)]
    pub order_id: Option<String>,
    /// Resting maker order id when known.
    #[serde(default)]
    pub maker_order_id: Option<String>,
    /// Related entity ids (promo, event, iceberg, …).
    #[serde(default)]
    pub related_ids: Vec<String>,
    /// Whether the notional reached the configured big-print threshold.
    #[serde(default)]
    pub big_print: bool,
    /// Seller fee in cents.
    #[serde(default)]
    pub fee_cents: i64,
}

/// Filters and pagination for tape queries.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TapeFilter {
    /// Filter by SKU.
    pub sku: Option<String>,
    /// Filter by venue.
    pub venue: Option<Venue>,
    /// Filter by buyer or seller actor/profile id.
    pub actor_id: Option<String>,
    /// Only entries flagged `BIG PRINT`.
    pub big_only: bool,
    /// Inclusive minimum game time.
    pub from_ms: Option<i64>,
    /// Inclusive maximum game time.
    pub to_ms: Option<i64>,
    /// Cursor: return entries with `id < before_id` (newest-first paging).
    pub before_id: Option<u64>,
    /// Maximum entries returned (clamped to 1..=500 by the engine).
    pub limit: usize,
}

impl Default for TapeFilter {
    fn default() -> Self {
        Self {
            sku: None,
            venue: None,
            actor_id: None,
            big_only: false,
            from_ms: None,
            to_ms: None,
            before_id: None,
            limit: 50,
        }
    }
}

/// One paginated tape result page.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TapePage {
    /// Matching tape entries newest first.
    pub items: Vec<TapeEntry>,
    /// Total entries matching the filters (ignoring the cursor).
    pub total: usize,
    /// Cursor for the next older page (`None` when exhausted).
    pub next_cursor: Option<u64>,
}

/// Exact time-bucket tape aggregate (OHLC unit price, counts, volume, fees).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct TapeRollup {
    /// Bucket start in world milliseconds (aligned to `bucket_ms`).
    pub bucket_start_ms: i64,
    /// Bucket width in milliseconds.
    pub bucket_ms: i64,
    /// Number of prints aggregated into this bucket.
    pub prints: u64,
    /// Number of trade updates aggregated into this bucket.
    pub trades: u64,
    /// Total units traded.
    pub qty: u64,
    /// Total gross notional in cents.
    pub gross_cents: i64,
    /// Total seller fees in cents.
    pub fee_cents: i64,
    /// Number of big prints in this bucket.
    pub big_prints: u64,
    /// Units where the public side was buy (or unknown side omitted).
    pub buy_qty: u64,
    /// Units where the public side was sell.
    pub sell_qty: u64,
    /// First unit price in the bucket (cents).
    pub open_price_cents: i64,
    /// Highest unit price in the bucket (cents).
    pub high_price_cents: i64,
    /// Lowest unit price in the bucket (cents).
    pub low_price_cents: i64,
    /// Last unit price in the bucket (cents).
    pub close_price_cents: i64,
}

impl TapeRollup {
    fn empty(bucket_start_ms: i64, bucket_ms: i64) -> Self {
        Self {
            bucket_start_ms,
            bucket_ms,
            ..Self::default()
        }
    }

    fn apply_print(&mut self, entry: &TapeEntry) {
        let first = self.prints == 0;
        self.prints = self.prints.saturating_add(1);
        self.trades = self.trades.saturating_add(1);
        self.qty = self.qty.saturating_add(entry.qty);
        self.gross_cents = self.gross_cents.saturating_add(entry.gross_cents);
        self.fee_cents = self.fee_cents.saturating_add(entry.fee_cents);
        if entry.big_print {
            self.big_prints = self.big_prints.saturating_add(1);
        }
        match entry.side {
            Some(OrderSide::Buy) => self.buy_qty = self.buy_qty.saturating_add(entry.qty),
            Some(OrderSide::Sell) => self.sell_qty = self.sell_qty.saturating_add(entry.qty),
            None => {}
        }
        if first {
            self.open_price_cents = entry.unit_price_cents;
            self.high_price_cents = entry.unit_price_cents;
            self.low_price_cents = entry.unit_price_cents;
        } else {
            self.high_price_cents = self.high_price_cents.max(entry.unit_price_cents);
            self.low_price_cents = self.low_price_cents.min(entry.unit_price_cents);
        }
        self.close_price_cents = entry.unit_price_cents;
    }

    fn merge(&mut self, other: &Self) {
        let first = self.prints == 0;
        self.prints = self.prints.saturating_add(other.prints);
        self.trades = self.trades.saturating_add(other.trades);
        self.qty = self.qty.saturating_add(other.qty);
        self.gross_cents = self.gross_cents.saturating_add(other.gross_cents);
        self.fee_cents = self.fee_cents.saturating_add(other.fee_cents);
        self.big_prints = self.big_prints.saturating_add(other.big_prints);
        self.buy_qty = self.buy_qty.saturating_add(other.buy_qty);
        self.sell_qty = self.sell_qty.saturating_add(other.sell_qty);
        if other.prints == 0 {
            return;
        }
        if first {
            self.open_price_cents = other.open_price_cents;
            self.high_price_cents = other.high_price_cents;
            self.low_price_cents = other.low_price_cents;
        } else {
            self.high_price_cents = self.high_price_cents.max(other.high_price_cents);
            self.low_price_cents = self.low_price_cents.min(other.low_price_cents);
        }
        self.close_price_cents = other.close_price_cents;
    }
}

/// Global Tape bounded history stored in the world snapshot.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TapeState {
    /// Next print id.
    #[serde(default = "one")]
    pub next_id: u64,
    /// Entries in ascending id order (bounded tail).
    #[serde(default)]
    pub entries: crate::chunked_vec::ChunkedVec<TapeEntry>,
    /// Bounded exact base time-bucket rollups (oldest first).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub rollups: Vec<TapeRollup>,
}

const fn one() -> u64 {
    1
}

impl Default for TapeState {
    fn default() -> Self {
        Self {
            next_id: 1,
            entries: crate::chunked_vec::ChunkedVec::new(),
            rollups: Vec::new(),
        }
    }
}

impl crate::world::World {
    /// Appends exactly one Global Tape entry for a public fill and returns it.
    ///
    /// The entry is stamped with the current world time, next revision and
    /// `BIG PRINT` flag derived from the configured notional threshold.
    pub fn record_tape_print(&mut self, input: TapePrintInput) -> TapeEntry {
        let id = self.tape.next_id;
        self.tape.next_id = self.tape.next_id.saturating_add(1);
        let threshold = self.rules.market.big_print_threshold_cents.max(1);
        let buyer_label = crate::economy::public_actor_label(self, &input.buyer_id);
        let seller_label = crate::economy::public_actor_label(self, &input.seller_id);
        let entry = TapeEntry {
            id,
            world_time_ms: self.world_time_ms,
            revision: self.revision.saturating_add(1),
            sku: input.sku,
            qty: input.qty,
            unit_price_cents: input.unit_price_cents,
            gross_cents: input.gross_cents,
            venue: input.venue,
            buyer_id: input.buyer_id,
            buyer_label: Some(buyer_label),
            seller_id: input.seller_id,
            seller_label: Some(seller_label),
            side: input.side,
            trade_id: input.trade_id,
            order_id: input.order_id,
            maker_order_id: input.maker_order_id,
            related_ids: input.related_ids,
            big_print: input.gross_cents >= threshold,
            fee_cents: input.fee_cents,
        };
        self.tape.entries.push(entry.clone());
        let max_entries = usize::try_from(self.rules.market.tape_history_entries)
            .unwrap_or(5_000)
            .max(1);
        if self.tape.entries.len() > max_entries {
            let overflow = self.tape.entries.len() - max_entries;
            self.tape.entries.remove_front(overflow);
        }
        let bucket_start =
            entry.world_time_ms.div_euclid(TAPE_ROLLUP_BUCKET_MS) * TAPE_ROLLUP_BUCKET_MS;
        match self
            .tape
            .rollups
            .binary_search_by_key(&bucket_start, |r| r.bucket_start_ms)
        {
            Ok(index) => self.tape.rollups[index].apply_print(&entry),
            Err(index) => {
                let mut rollup = TapeRollup::empty(bucket_start, TAPE_ROLLUP_BUCKET_MS);
                rollup.apply_print(&entry);
                self.tape.rollups.insert(index, rollup);
                if self.tape.rollups.len() > MAX_TAPE_ROLLUP_BUCKETS {
                    let overflow = self.tape.rollups.len() - MAX_TAPE_ROLLUP_BUCKETS;
                    self.tape.rollups.drain(0..overflow);
                }
            }
        }
        entry
    }

    /// Queries the Global Tape with filters and cursor pagination.
    #[must_use]
    pub fn tape_query(&self, filter: &TapeFilter) -> TapePage {
        let limit = filter.limit.clamp(1, 500);
        let matches = |entry: &TapeEntry| {
            filter.sku.as_deref().is_none_or(|sku| entry.sku == sku)
                && filter.venue.is_none_or(|venue| entry.venue == venue)
                && filter
                    .actor_id
                    .as_deref()
                    .is_none_or(|actor| entry.buyer_id == actor || entry.seller_id == actor)
                && (!filter.big_only || entry.big_print)
                && filter
                    .from_ms
                    .is_none_or(|from| entry.world_time_ms >= from)
                && filter.to_ms.is_none_or(|to| entry.world_time_ms <= to)
        };
        let total = self
            .tape
            .entries
            .iter()
            .filter(|entry| matches(entry))
            .count();
        let items: Vec<TapeEntry> = self
            .tape
            .entries
            .iter()
            .filter(|entry| {
                matches(entry) && filter.before_id.is_none_or(|before| entry.id < before)
            })
            .rev()
            .take(limit)
            .cloned()
            .collect();
        let next_cursor = if items.len() == limit {
            let last_id = items.last().map(|entry| entry.id);
            let has_more = last_id.is_some_and(|last| {
                self.tape
                    .entries
                    .iter()
                    .any(|entry| matches(entry) && entry.id < last)
            });
            if has_more { last_id } else { None }
        } else {
            None
        };
        TapePage {
            items,
            total,
            next_cursor,
        }
    }

    /// Aggregates retained tape prints into exact rollup buckets of
    /// `bucket_ms` (a positive multiple of [`TAPE_ROLLUP_BUCKET_MS`]; invalid
    /// widths fall back to the base 5-minute bucket). `from_ms` is inclusive and
    /// `to_ms` is exclusive on bucket start time. Returns at most `limit` newest
    /// buckets in ascending time order.
    #[must_use]
    pub fn tape_rollups(
        &self,
        bucket_ms: i64,
        from_ms: Option<i64>,
        to_ms: Option<i64>,
        limit: usize,
    ) -> Vec<TapeRollup> {
        let filtered = self.tape.rollups.iter().filter(|rollup| {
            from_ms.is_none_or(|from| rollup.bucket_start_ms >= from)
                && to_ms.is_none_or(|to| rollup.bucket_start_ms < to)
        });
        downsample_tape_rollups(filtered, bucket_ms, limit)
    }

    /// Aggregates tape prints matching `filter` with the same scope as
    /// [`Self::tape_query`]: sku, venue, actor (buyer or seller), big-only,
    /// print-time `from_ms`/`to_ms` (inclusive), and `before_id` cursor all
    /// apply before bucketing. When no filter is active, the persisted bounded
    /// base rollups are used (exact beyond the retained print ring); filtered
    /// requests aggregate the retained bounded print ring exactly.
    #[must_use]
    pub fn tape_rollups_for_filter(
        &self,
        filter: &TapeFilter,
        bucket_ms: i64,
        limit: usize,
    ) -> Vec<TapeRollup> {
        let filtered = filter.sku.is_some()
            || filter.venue.is_some()
            || filter.actor_id.is_some()
            || filter.big_only
            || filter.from_ms.is_some()
            || filter.to_ms.is_some()
            || filter.before_id.is_some();
        if !filtered {
            return self.tape_rollups(bucket_ms, None, None, limit);
        }
        let mut buckets: BTreeMap<i64, TapeRollup> = BTreeMap::new();
        for entry in &self.tape.entries {
            if filter.sku.as_deref().is_some_and(|sku| entry.sku != sku)
                || filter.venue.is_some_and(|venue| entry.venue != venue)
                || filter
                    .actor_id
                    .as_deref()
                    .is_some_and(|actor| entry.buyer_id != actor && entry.seller_id != actor)
                || (filter.big_only && !entry.big_print)
                || filter
                    .from_ms
                    .is_some_and(|from| entry.world_time_ms < from)
                || filter.to_ms.is_some_and(|to| entry.world_time_ms > to)
                || filter.before_id.is_some_and(|before| entry.id >= before)
            {
                continue;
            }
            let bucket_start =
                entry.world_time_ms.div_euclid(TAPE_ROLLUP_BUCKET_MS) * TAPE_ROLLUP_BUCKET_MS;
            buckets
                .entry(bucket_start)
                .or_insert_with(|| TapeRollup::empty(bucket_start, TAPE_ROLLUP_BUCKET_MS))
                .apply_print(entry);
        }
        let base: Vec<TapeRollup> = buckets.into_values().collect();
        let skip = base.len().saturating_sub(MAX_TAPE_ROLLUP_BUCKETS);
        downsample_tape_rollups(base.iter().skip(skip), bucket_ms, limit)
    }
}

fn downsample_tape_rollups<'a>(
    base: impl Iterator<Item = &'a TapeRollup>,
    bucket_ms: i64,
    limit: usize,
) -> Vec<TapeRollup> {
    let width = if bucket_ms >= TAPE_ROLLUP_BUCKET_MS && bucket_ms % TAPE_ROLLUP_BUCKET_MS == 0 {
        bucket_ms
    } else {
        TAPE_ROLLUP_BUCKET_MS
    };
    let limit = limit.clamp(1, MAX_TAPE_ROLLUP_BUCKETS);
    let rollups: Vec<TapeRollup> = if width == TAPE_ROLLUP_BUCKET_MS {
        base.cloned().collect()
    } else {
        let factor = width / TAPE_ROLLUP_BUCKET_MS;
        let mut buckets: BTreeMap<i64, TapeRollup> = BTreeMap::new();
        for rollup in base {
            let base_bucket = rollup.bucket_start_ms.div_euclid(TAPE_ROLLUP_BUCKET_MS);
            let target_bucket = base_bucket.div_euclid(factor) * factor;
            let target = target_bucket * TAPE_ROLLUP_BUCKET_MS;
            buckets
                .entry(target)
                .or_insert_with(|| TapeRollup::empty(target, width))
                .merge(rollup);
        }
        buckets.into_values().collect()
    };
    let skip = rollups.len().saturating_sub(limit);
    rollups.into_iter().skip(skip).collect()
}
