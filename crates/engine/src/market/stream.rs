//! Bounded order-book snapshot/delta stream helpers (Task T39).
//!
//! Snapshots contain at most [`MAX_BOOK_STREAM_LEVELS`] aggregated levels per
//! side. Deltas carry only changed/removed levels; when a change exceeds the
//! configured change budget the delta is flagged `resync_required` so the
//! SSE endpoint re-sends a bounded snapshot instead of an oversized payload.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::error::WorldError;
use crate::market::OrderSide;

/// Hard cap on levels per side in streamed book payloads.
pub const MAX_BOOK_STREAM_LEVELS: usize = 20;

/// One aggregated streamed price level.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BookStreamLevel {
    /// Price in cents.
    pub price_cents: i64,
    /// Aggregate visible quantity in units.
    pub qty: u64,
    /// Number of resting orders/offers at this level.
    pub order_count: u64,
}

/// Bounded full order-book snapshot frame.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BookStreamSnapshot {
    /// SKU id.
    pub sku: String,
    /// World revision when captured.
    pub revision: u64,
    /// World game time in milliseconds.
    pub world_time_ms: i64,
    /// Configured per-side depth cap.
    pub depth: usize,
    /// Bid levels best-first (descending price).
    pub bids: Vec<BookStreamLevel>,
    /// Ask levels best-first (ascending price).
    pub asks: Vec<BookStreamLevel>,
    /// Whether deeper liquidity was truncated by the depth cap.
    pub truncated: bool,
}

/// Bounded differential book update frame.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BookStreamDelta {
    /// SKU id.
    pub sku: String,
    /// World revision when captured.
    pub revision: u64,
    /// World game time in milliseconds.
    pub world_time_ms: i64,
    /// Added/changed bid levels.
    pub bids_changed: Vec<BookStreamLevel>,
    /// Removed bid price levels.
    pub bids_removed: Vec<i64>,
    /// Added/changed ask levels.
    pub asks_changed: Vec<BookStreamLevel>,
    /// Removed ask price levels.
    pub asks_removed: Vec<i64>,
    /// Whether the change exceeded the bounded delta budget and a full
    /// snapshot resync is required instead.
    pub resync_required: bool,
    /// Whether the underlying bounded depth is truncated (client view is
    /// partial); a truncation-state change forces a snapshot resync.
    #[serde(default)]
    pub truncated: bool,
}

fn level_count_u64(count: usize) -> u64 {
    u64::try_from(count).unwrap_or(u64::MAX)
}

fn diff_stream_side(
    prev_levels: &[BookStreamLevel],
    next_levels: &[BookStreamLevel],
) -> (Vec<BookStreamLevel>, Vec<i64>) {
    let prev_map: BTreeMap<i64, &BookStreamLevel> = prev_levels
        .iter()
        .map(|level| (level.price_cents, level))
        .collect();
    let next_map: BTreeMap<i64, &BookStreamLevel> = next_levels
        .iter()
        .map(|level| (level.price_cents, level))
        .collect();
    let changed = next_levels
        .iter()
        .filter(|level| prev_map.get(&level.price_cents) != Some(level))
        .cloned()
        .collect();
    let removed = prev_levels
        .iter()
        .filter(|level| !next_map.contains_key(&level.price_cents))
        .map(|level| level.price_cents)
        .collect();
    (changed, removed)
}

fn apply_stream_side(
    base: &[BookStreamLevel],
    changed: &[BookStreamLevel],
    removed: &[i64],
    descending: bool,
) -> Vec<BookStreamLevel> {
    let mut map: BTreeMap<i64, BookStreamLevel> = base
        .iter()
        .filter(|level| !removed.contains(&level.price_cents))
        .map(|level| (level.price_cents, level.clone()))
        .collect();
    for level in changed {
        map.insert(level.price_cents, level.clone());
    }
    let mut levels: Vec<BookStreamLevel> = map.into_values().collect();
    if descending {
        levels.reverse();
    }
    levels
}

impl crate::world::World {
    /// Captures a bounded order-book snapshot for `sku` (real book + derived
    /// executable liquidity, depth clamped to [`MAX_BOOK_STREAM_LEVELS`]).
    ///
    /// # Errors
    ///
    /// Returns [`WorldError::InvalidSku`] or tradability errors.
    pub fn book_stream_snapshot(
        &self,
        sku: &str,
        depth: usize,
    ) -> Result<BookStreamSnapshot, WorldError> {
        let depth = depth.clamp(1, MAX_BOOK_STREAM_LEVELS);
        let book = self.order_book(sku, None, depth.saturating_add(1))?;
        let truncated = book.bids.len() > depth || book.asks.len() > depth;
        let bids = book
            .bids
            .iter()
            .take(depth)
            .map(|level| BookStreamLevel {
                price_cents: level.price_cents,
                qty: level.qty,
                order_count: level_count_u64(level.order_count),
            })
            .collect();
        let asks = book
            .asks
            .iter()
            .take(depth)
            .map(|level| BookStreamLevel {
                price_cents: level.price_cents,
                qty: level.qty,
                order_count: level_count_u64(level.order_count),
            })
            .collect();
        Ok(BookStreamSnapshot {
            sku: book.sku,
            revision: self.revision,
            world_time_ms: self.world_time_ms,
            depth,
            bids,
            asks,
            truncated,
        })
    }

    /// Computes a bounded delta between two snapshots. Returns
    /// `resync_required = true` (with empty change lists) when the number of
    /// changed/removed entries exceeds `max_changes` or the SKU/depth differs.
    #[must_use]
    pub fn book_stream_delta(
        prev: &BookStreamSnapshot,
        next: &BookStreamSnapshot,
        max_changes: usize,
    ) -> BookStreamDelta {
        let empty = || BookStreamDelta {
            sku: next.sku.clone(),
            revision: next.revision,
            world_time_ms: next.world_time_ms,
            bids_changed: Vec::new(),
            bids_removed: Vec::new(),
            asks_changed: Vec::new(),
            asks_removed: Vec::new(),
            resync_required: true,
            truncated: next.truncated,
        };
        if prev.sku != next.sku
            || prev.depth != next.depth
            || prev.truncated != next.truncated
            || max_changes == 0
        {
            return empty();
        }
        let (bids_changed, bids_removed) = diff_stream_side(&prev.bids, &next.bids);
        let (asks_changed, asks_removed) = diff_stream_side(&prev.asks, &next.asks);
        let changes = bids_changed
            .len()
            .saturating_add(bids_removed.len())
            .saturating_add(asks_changed.len())
            .saturating_add(asks_removed.len());
        if changes > max_changes {
            return empty();
        }
        BookStreamDelta {
            sku: next.sku.clone(),
            revision: next.revision,
            world_time_ms: next.world_time_ms,
            bids_changed,
            bids_removed,
            asks_changed,
            asks_removed,
            resync_required: false,
            truncated: next.truncated,
        }
    }

    /// Applies a resync-free delta to a base snapshot, reconstructing the
    /// exact next bounded book snapshot. Returns `None` on SKU mismatch or
    /// when `resync_required` is set.
    #[must_use]
    pub fn apply_book_stream_delta(
        base: &BookStreamSnapshot,
        delta: &BookStreamDelta,
    ) -> Option<BookStreamSnapshot> {
        if delta.resync_required || base.sku != delta.sku {
            return None;
        }
        Some(BookStreamSnapshot {
            sku: base.sku.clone(),
            revision: delta.revision,
            world_time_ms: delta.world_time_ms,
            depth: base.depth,
            bids: apply_stream_side(&base.bids, &delta.bids_changed, &delta.bids_removed, true),
            asks: apply_stream_side(&base.asks, &delta.asks_changed, &delta.asks_removed, false),
            truncated: delta.truncated,
        })
    }

    /// Returns the active side ordering helper used by streaming tests.
    #[must_use]
    pub const fn book_stream_side_is_bid(side: OrderSide) -> bool {
        matches!(side, OrderSide::Buy)
    }
}
