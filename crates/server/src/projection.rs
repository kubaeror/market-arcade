//! Bounded revision-keyed projection cache and read-model counters (T49).
//!
//! Heavy list projections are serialized once per `(route/filter/viewer,
//! revision, world_time_ms)` and served from bounded cached JSON bytes.
//! Serialization happens outside the world lock and read projections never
//! clone or serialize the full [`engine::world::World`].
//!
//! The cache core lives in [`crate::runtime::read_models`] with a neutral
//! error type; this module keeps the public server API wrapper that maps
//! serialization failures to [`ApiError::internal`].

use std::sync::Arc;

use serde::Serialize;

use crate::error::ApiError;
use crate::runtime::read_models::ProjectionCacheCore;

pub use crate::runtime::read_models::{
    MAX_PROJECTION_CACHE_BYTES, MAX_PROJECTION_CACHE_ENTRIES, ProjectionSnapshot,
};

/// Bounded LRU-ish revision-keyed projection cache with counters.
#[derive(Default)]
pub struct ProjectionCache {
    inner: ProjectionCacheCore,
}

impl ProjectionCache {
    /// Creates an empty bounded projection cache.
    #[must_use]
    pub fn new() -> Self {
        Self {
            inner: ProjectionCacheCore::new(),
        }
    }

    /// Clears cached projections (e.g. after an operator world reset).
    pub fn clear(&self) {
        self.inner.clear();
    }

    /// Looks up a cached projection body for the exact key/revision/time.
    #[must_use]
    pub fn get(&self, key: &str, revision: u64, world_time_ms: i64) -> Option<Arc<[u8]>> {
        self.inner.get(key, revision, world_time_ms)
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
        self.inner
            .put(key, revision, world_time_ms, value)
            .map_err(ApiError::internal)
    }

    /// Current cache/read-model counters and bounded size.
    #[must_use]
    pub fn snapshot(&self) -> ProjectionSnapshot {
        self.inner.snapshot()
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
