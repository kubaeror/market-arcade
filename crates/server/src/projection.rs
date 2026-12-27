//! Bounded revision-keyed projection cache and read-model counters (T49).
//!
//! Heavy list projections are serialized once per `(route/filter/viewer,
//! revision, world_time_ms)` and served from bounded cached JSON bytes.
//! Serialization happens outside the world lock and read projections never
//! clone or serialize the full [`engine::world::World`].

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use serde::Serialize;

use crate::error::ApiError;

/// Hard cap on cached projection bodies for the current revision.
pub const MAX_PROJECTION_CACHE_ENTRIES: usize = 128;
/// Hard cap on total cached projection bytes for the current revision.
pub const MAX_PROJECTION_CACHE_BYTES: usize = 4 * 1024 * 1024;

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

/// Bounded LRU-ish revision-keyed projection cache with counters.
#[derive(Default)]
pub struct ProjectionCache {
    inner: Mutex<CacheInner>,
    hits: AtomicU64,
    misses: AtomicU64,
    builds: AtomicU64,
    evictions: AtomicU64,
    invalidations: AtomicU64,
    serializations: AtomicU64,
    bytes_serialized: AtomicU64,
}

impl ProjectionCache {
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
    /// Returns a structured internal error when JSON serialization fails.
    pub fn put<T: Serialize>(
        &self,
        key: &str,
        revision: u64,
        world_time_ms: i64,
        value: &T,
    ) -> Result<Arc<[u8]>, ApiError> {
        let bytes = serde_json::to_vec(value).map_err(ApiError::internal)?;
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

#[cfg(test)]
mod tests {
    use super::{MAX_PROJECTION_CACHE_BYTES, MAX_PROJECTION_CACHE_ENTRIES, ProjectionCache};
    use serde_json::json;

    #[test]
    fn cache_hits_evicts_bounded_entries_and_invalidates_on_revision_change() {
        let cache = ProjectionCache::new();
        let first = cache
            .put("a", 7, 100, &json!({"items": [1, 2]}))
            .expect("serialize");
        assert_eq!(cache.get("a", 7, 100).as_deref(), Some(first.as_ref()));
        assert_eq!(cache.get("missing", 7, 100), None);
        let snap = cache.snapshot();
        assert_eq!(snap.hits, 1);
        assert_eq!(snap.misses, 1);
        assert_eq!(snap.builds, 1);
        assert_eq!(snap.serializations, 1);
        assert_eq!(snap.entries, 1);

        // New world time/revision invalidates the whole cache.
        assert_eq!(cache.get("a", 8, 100), None);
        let snap = cache.snapshot();
        assert_eq!(snap.invalidations, 1);
        assert_eq!(snap.entries, 0);

        // Bounded entry cap evicts oldest keys.
        for index in 0..(MAX_PROJECTION_CACHE_ENTRIES + 5) {
            cache
                .put(&format!("k{index}"), 8, 100, &json!({"n": index}))
                .expect("serialize");
        }
        let snap = cache.snapshot();
        assert_eq!(snap.entries, MAX_PROJECTION_CACHE_ENTRIES);
        assert!(snap.evictions >= 5);
    }

    #[test]
    fn byte_cap_evicts_only_until_under_limit_and_replacement_tracks_bytes() {
        let cache = ProjectionCache::new();
        let big = "x".repeat(1_600_000);
        for index in 0..3 {
            cache
                .put(&format!("big{index}"), 9, 100, &json!({"body": big}))
                .expect("serialize");
            let snap = cache.snapshot();
            assert!(snap.cached_bytes <= MAX_PROJECTION_CACHE_BYTES);
            assert_eq!(snap.entries, (index + 1).min(2));
        }
        let snap = cache.snapshot();
        assert_eq!(snap.entries, 2, "third 1.6MB body evicts only the oldest");
        assert!(snap.cached_bytes > 3_000_000 && snap.cached_bytes <= MAX_PROJECTION_CACHE_BYTES);

        // Replacing the same key does not double-count bytes and re-enforces cap.
        cache
            .put("big2", 9, 100, &json!({"body": big}))
            .expect("replace");
        let snap = cache.snapshot();
        assert_eq!(snap.entries, 2);
        assert!(snap.cached_bytes <= MAX_PROJECTION_CACHE_BYTES);

        // Replacement with a body larger than cap evicts down to the cap.
        let huge = "y".repeat(4_500_000);
        cache
            .put("big2", 9, 100, &json!({"body": huge}))
            .expect("grow");
        let snap = cache.snapshot();
        assert_eq!(snap.entries, 0);
        assert_eq!(snap.cached_bytes, 0);

        // Small replacement keeps exact bytes, then clear drops everything.
        cache
            .put("small", 9, 100, &json!({"body": "a".repeat(100)}))
            .expect("small");
        let before = cache.snapshot().cached_bytes;
        cache
            .put("small", 9, 100, &json!({"body": "b".repeat(100)}))
            .expect("replace small");
        assert_eq!(cache.snapshot().cached_bytes, before);
        cache.clear();
        let snap = cache.snapshot();
        assert_eq!(snap.entries, 0);
        assert_eq!(snap.cached_bytes, 0);
    }
}
