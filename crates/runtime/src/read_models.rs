//! Runtime read-model caches: market-list core scan cache and the neutral
//! bounded projection cache core.

use std::collections::{HashMap, VecDeque};
use std::fmt;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use serde::Serialize;

/// Hard cap on cached projection bodies for the current revision.
pub const MAX_PROJECTION_CACHE_ENTRIES: usize = 128;
/// Hard cap on total cached projection bytes for the current revision.
pub const MAX_PROJECTION_CACHE_BYTES: usize = 4 * 1024 * 1024;

/// One cached precomputed market-list row (owned scalar fields so it can be
/// reused across requests until the world revision changes).
#[derive(Debug, Clone)]
pub struct MarketListCoreRow {
    /// Catalog index of the SKU.
    pub sku_index: usize,
    /// Listed item count.
    pub listed: i64,
    /// Effective market price.
    pub effective_price: i64,
    /// Reference price in cents.
    pub reference_price_cents: i64,
    /// Best bid in cents, if any.
    pub best_bid_cents: Option<i64>,
    /// Best ask in cents, if any.
    pub best_ask_cents: Option<i64>,
    /// Discount in basis points, if any.
    pub discount_bps: Option<i64>,
    /// Spread in basis points, if any.
    pub spread_bps: Option<i64>,
    /// 24h volume quantity.
    pub volume_24h_qty: u64,
    /// 24h volume gross in cents.
    pub volume_24h_gross_cents: i64,
}

/// Bounded revision/viewer-keyed cache of the all-SKU market-list price scan.
/// Catalog scan quotes depend only on the world revision (sub-tick clock
/// advances do not alter prices), so repeated filtered/sorted/paginated market
/// requests in the same revision reuse this compact row set.
#[derive(Debug, Default)]
pub struct MarketListCoreCache {
    entries: VecDeque<(u64, Option<String>, Arc<Vec<MarketListCoreRow>>)>,
}

impl MarketListCoreCache {
    const MAX_ENTRIES: usize = 4;

    /// Returns cached rows for the exact revision and viewer, if present.
    #[must_use]
    pub fn get(&self, revision: u64, viewer: Option<&str>) -> Option<Arc<Vec<MarketListCoreRow>>> {
        self.entries
            .iter()
            .rev()
            .find(|(entry_revision, entry_viewer, _)| {
                *entry_revision == revision && entry_viewer.as_deref() == viewer
            })
            .map(|(_, _, rows)| Arc::clone(rows))
    }

    /// Stores rows for the revision/viewer, evicting the oldest entry when full.
    pub fn insert(
        &mut self,
        revision: u64,
        viewer: Option<&str>,
        rows: Arc<Vec<MarketListCoreRow>>,
    ) {
        self.entries.retain(|(entry_revision, entry_viewer, _)| {
            !(*entry_revision == revision && entry_viewer.as_deref() == viewer)
        });
        while self.entries.len() >= Self::MAX_ENTRIES {
            self.entries.pop_front();
        }
        self.entries
            .push_back((revision, viewer.map(str::to_string), rows));
    }

    /// Clears all cached rows (operator world replacement).
    pub fn clear(&mut self) {
        self.entries.clear();
    }
}

/// Neutral error returned by the projection cache core. Server adapters map
/// it to their transport error type.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectionError(String);

impl ProjectionError {
    /// Creates a neutral projection error from a detail message.
    #[must_use]
    pub fn new(message: impl Into<String>) -> Self {
        Self(message.into())
    }

    /// The underlying detail message.
    #[must_use]
    pub fn message(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for ProjectionError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

impl std::error::Error for ProjectionError {}

/// Snapshot of projection cache / read-model counters.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ProjectionSnapshot {
    /// Cache hits served from stored bytes.
    pub hits: u64,
    /// Cache misses requiring a projection build.
    pub misses: u64,
    /// Projection builds serialized.
    pub builds: u64,
    /// Entries evicted by the bounded cache.
    pub evictions: u64,
    /// Whole-cache invalidations after a revision/time change.
    pub invalidations: u64,
    /// JSON serializations performed for projection bodies.
    pub serializations: u64,
    /// Total serialized projection bytes.
    pub bytes_serialized: u64,
    /// Cached entries for the current revision.
    pub entries: usize,
    /// Cached bytes for the current revision.
    pub cached_bytes: usize,
}

struct CacheEntry {
    bytes: Arc<[u8]>,
    last_used: u64,
}

#[derive(Default)]
struct CacheInner {
    revision: Option<(u64, i64)>,
    entries: HashMap<String, CacheEntry>,
    bytes: usize,
    clock: u64,
}

/// Bounded LRU-ish revision-keyed projection cache with counters (neutral core).
#[derive(Default)]
pub struct ProjectionCacheCore {
    inner: Mutex<CacheInner>,
    hits: AtomicU64,
    misses: AtomicU64,
    builds: AtomicU64,
    evictions: AtomicU64,
    invalidations: AtomicU64,
    serializations: AtomicU64,
    bytes_serialized: AtomicU64,
}

impl ProjectionCacheCore {
    /// Creates an empty bounded projection cache.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    fn sync_epoch(inner: &mut CacheInner, revision: u64, world_time_ms: i64) -> bool {
        if inner.revision == Some((revision, world_time_ms)) {
            return false;
        }
        let cleared = !inner.entries.is_empty();
        inner.entries.clear();
        inner.bytes = 0;
        inner.revision = Some((revision, world_time_ms));
        cleared
    }

    /// Clears cached projections (e.g. after an operator world reset).
    pub fn clear(&self) {
        let mut inner = self.inner.lock().unwrap_or_else(PoisonError::into_inner);
        let had_entries = !inner.entries.is_empty();
        inner.entries.clear();
        inner.bytes = 0;
        inner.revision = None;
        if had_entries {
            self.invalidations.fetch_add(1, Ordering::Relaxed);
        }
    }

    /// Looks up a cached projection body for the exact key/revision/time.
    #[must_use]
    pub fn get(&self, key: &str, revision: u64, world_time_ms: i64) -> Option<Arc<[u8]>> {
        let mut inner = self.inner.lock().unwrap_or_else(PoisonError::into_inner);
        if Self::sync_epoch(&mut inner, revision, world_time_ms) {
            self.invalidations.fetch_add(1, Ordering::Relaxed);
        }
        inner.clock = inner.clock.wrapping_add(1);
        let now = inner.clock;
        let result = inner.entries.get_mut(key).map(|entry| {
            entry.last_used = now;
            Arc::clone(&entry.bytes)
        });
        if result.is_some() {
            self.hits.fetch_add(1, Ordering::Relaxed);
        } else {
            self.misses.fetch_add(1, Ordering::Relaxed);
        }
        result
    }

    /// Serializes `value` and stores it in the bounded cache for the current
    /// revision/time. Must be called outside the world lock.
    ///
    /// # Errors
    ///
    /// Returns a neutral projection error when JSON serialization fails.
    pub fn put<T: Serialize>(
        &self,
        key: &str,
        revision: u64,
        world_time_ms: i64,
        value: &T,
    ) -> Result<Arc<[u8]>, ProjectionError> {
        let bytes =
            serde_json::to_vec(value).map_err(|err| ProjectionError::new(err.to_string()))?;
        let bytes: Arc<[u8]> = Arc::from(bytes);
        self.serializations.fetch_add(1, Ordering::Relaxed);
        self.builds.fetch_add(1, Ordering::Relaxed);
        self.bytes_serialized.fetch_add(
            u64::try_from(bytes.len()).unwrap_or(u64::MAX),
            Ordering::Relaxed,
        );
        let mut inner = self.inner.lock().unwrap_or_else(PoisonError::into_inner);
        if Self::sync_epoch(&mut inner, revision, world_time_ms) {
            self.invalidations.fetch_add(1, Ordering::Relaxed);
        }
        inner.clock = inner.clock.wrapping_add(1);
        let now = inner.clock;
        if let Some(previous) = inner.entries.remove(key) {
            inner.bytes = inner.bytes.saturating_sub(previous.bytes.len());
        }
        inner.bytes = inner.bytes.saturating_add(bytes.len());
        inner.entries.insert(
            key.to_string(),
            CacheEntry {
                bytes: Arc::clone(&bytes),
                last_used: now,
            },
        );
        while inner.entries.len() > MAX_PROJECTION_CACHE_ENTRIES
            || inner.bytes > MAX_PROJECTION_CACHE_BYTES
        {
            let Some(oldest_key) = inner
                .entries
                .iter()
                .min_by(|(left_key, left), (right_key, right)| {
                    left.last_used
                        .cmp(&right.last_used)
                        .then_with(|| left_key.cmp(right_key))
                })
                .map(|(key, _)| key.clone())
            else {
                break;
            };
            if let Some(evicted) = inner.entries.remove(&oldest_key) {
                inner.bytes = inner.bytes.saturating_sub(evicted.bytes.len());
            }
            self.evictions.fetch_add(1, Ordering::Relaxed);
        }
        Ok(bytes)
    }

    /// Current cache/read-model counters and bounded size.
    #[must_use]
    pub fn snapshot(&self) -> ProjectionSnapshot {
        let inner = self.inner.lock().unwrap_or_else(PoisonError::into_inner);
        let cached_bytes = inner.bytes;
        ProjectionSnapshot {
            hits: self.hits.load(Ordering::Relaxed),
            misses: self.misses.load(Ordering::Relaxed),
            builds: self.builds.load(Ordering::Relaxed),
            evictions: self.evictions.load(Ordering::Relaxed),
            invalidations: self.invalidations.load(Ordering::Relaxed),
            serializations: self.serializations.load(Ordering::Relaxed),
            bytes_serialized: self.bytes_serialized.load(Ordering::Relaxed),
            entries: inner.entries.len(),
            cached_bytes,
        }
    }
}
