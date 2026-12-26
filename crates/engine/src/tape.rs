//! Public Global Tape: append-only public trade prints with bounded snapshot
//! history, pagination and filters (design §5.7).

use serde::{Deserialize, Serialize};

use domain::enums::Venue;

use crate::market::OrderSide;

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

/// Global Tape bounded history stored in the world snapshot.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TapeState {
    /// Next print id.
    #[serde(default = "one")]
    pub next_id: u64,
    /// Entries in ascending id order (bounded tail).
    #[serde(default)]
    pub entries: Vec<TapeEntry>,
}

const fn one() -> u64 {
    1
}

impl Default for TapeState {
    fn default() -> Self {
        Self {
            next_id: 1,
            entries: Vec::new(),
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
            self.tape.entries.drain(0..overflow);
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
}
