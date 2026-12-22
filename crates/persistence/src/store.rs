//! Snapshot store trait, shared payload type and an in-memory implementation.

use std::sync::Arc;

use async_trait::async_trait;
use serde_json::Value;
use tokio::sync::Mutex;

use crate::error::StoreError;
use crate::writer_lock::WriterGuard;

/// One persisted world snapshot row.
#[derive(Debug, Clone, PartialEq)]
pub struct StoredWorld {
    /// Optimistic revision of the world state.
    pub revision: u64,
    /// Real UTC timestamp (milliseconds) when the snapshot was saved.
    pub saved_at_ms: i64,
    /// Serialized engine `World` JSON.
    pub state: Value,
}

impl StoredWorld {
    /// Builds a stored snapshot from a serialized world value, reading the
    /// optimistic revision from the snapshot itself.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError::InvalidSnapshot`] when `state` has no positive
    /// integer `revision`.
    pub fn from_world_value(state: Value, saved_at_ms: i64) -> Result<Self, StoreError> {
        let revision = state
            .get("revision")
            .and_then(Value::as_u64)
            .filter(|revision| *revision >= 1)
            .ok_or_else(|| {
                StoreError::InvalidSnapshot("snapshot has no positive integer revision".into())
            })?;
        Ok(Self {
            revision,
            saved_at_ms,
            state,
        })
    }
}

/// Persistent storage for the single world snapshot.
#[async_trait]
pub trait WorldStore: Send + Sync {
    /// Loads the stored snapshot, if the world has been initialized.
    async fn load(&self) -> Result<Option<StoredWorld>, StoreError>;

    /// Saves `snapshot` with an optimistic revision check: the stored
    /// revision must be lower than `snapshot.revision`.
    async fn save(&self, snapshot: StoredWorld) -> Result<(), StoreError>;

    /// Saves a revision-neutral progress checkpoint. Stores that support
    /// checkpoints may overwrite a row with the same revision (strictly older
    /// rows are still rejected) while normal [`WorldStore::save`] keeps its
    /// strictly-increasing optimistic revision contract. Implementations used
    /// by the server serialize calls under the single-writer save lock.
    async fn save_checkpoint(&self, snapshot: StoredWorld) -> Result<(), StoreError> {
        self.save(snapshot).await
    }

    /// Atomically replaces the stored snapshot regardless of its current
    /// revision (used by the operator world reset). On failure the previous
    /// snapshot must remain intact (no clear-then-save window).
    async fn replace(&self, snapshot: StoredWorld) -> Result<(), StoreError>;

    /// Deletes the stored snapshot (used by tests and maintenance). Missing
    /// rows are not an error.
    async fn clear(&self) -> Result<(), StoreError>;

    /// Seeds the store with `snapshot` only when no world snapshot exists yet.
    /// Returns `true` when the snapshot was written, `false` when a snapshot
    /// was already present (existing data is never overwritten).
    async fn seed(&self, snapshot: StoredWorld) -> Result<bool, StoreError> {
        if self.load().await?.is_some() {
            return Ok(false);
        }
        self.save(snapshot).await?;
        Ok(true)
    }

    /// Acquires this store backend's exclusive writer guard.
    ///
    /// PostgreSQL returns a held session-level advisory lock guard; the
    /// default implementation returns `Ok(None)` for single-process backends
    /// such as [`MemoryWorldStore`].
    async fn acquire_writer_guard(&self) -> Result<Option<Box<dyn WriterGuard>>, StoreError> {
        Ok(None)
    }
}

/// In-memory snapshot store for tests and database-less local runs.
#[derive(Debug, Clone, Default)]
pub struct MemoryWorldStore {
    inner: Arc<Mutex<Option<StoredWorld>>>,
}

impl MemoryWorldStore {
    /// Creates an empty store.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Creates a store pre-populated with one snapshot.
    #[must_use]
    pub fn with_snapshot(snapshot: StoredWorld) -> Self {
        Self {
            inner: Arc::new(Mutex::new(Some(snapshot))),
        }
    }

    /// Current snapshot clone, if any.
    pub async fn peek(&self) -> Option<StoredWorld> {
        self.inner.lock().await.clone()
    }
}

#[async_trait]
impl WorldStore for MemoryWorldStore {
    async fn load(&self) -> Result<Option<StoredWorld>, StoreError> {
        Ok(self.inner.lock().await.clone())
    }

    async fn save(&self, snapshot: StoredWorld) -> Result<(), StoreError> {
        let mut guard = self.inner.lock().await;
        if let Some(existing) = guard.as_ref()
            && existing.revision >= snapshot.revision
        {
            return Err(StoreError::RevisionConflict {
                stored: Some(existing.revision),
                attempted: snapshot.revision,
            });
        }
        *guard = Some(snapshot);
        Ok(())
    }

    async fn save_checkpoint(&self, snapshot: StoredWorld) -> Result<(), StoreError> {
        let mut guard = self.inner.lock().await;
        if let Some(existing) = guard.as_ref()
            && existing.revision > snapshot.revision
        {
            return Err(StoreError::RevisionConflict {
                stored: Some(existing.revision),
                attempted: snapshot.revision,
            });
        }
        *guard = Some(snapshot);
        Ok(())
    }

    async fn replace(&self, snapshot: StoredWorld) -> Result<(), StoreError> {
        *self.inner.lock().await = Some(snapshot);
        Ok(())
    }

    async fn clear(&self) -> Result<(), StoreError> {
        *self.inner.lock().await = None;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::{MemoryWorldStore, StoredWorld, WorldStore};
    use crate::error::StoreError;

    fn snapshot(revision: u64) -> StoredWorld {
        StoredWorld::from_world_value(json!({ "revision": revision }), 1000).unwrap()
    }

    #[tokio::test]
    async fn roundtrip_and_clear() {
        let store = MemoryWorldStore::new();
        assert!(store.load().await.unwrap().is_none());
        store.save(snapshot(2)).await.unwrap();
        let loaded = store.load().await.unwrap().unwrap();
        assert_eq!(loaded.revision, 2);
        assert_eq!(loaded.state, json!({ "revision": 2 }));
        store.clear().await.unwrap();
        assert!(store.load().await.unwrap().is_none());
    }

    #[tokio::test]
    async fn optimistic_revision_rejects_stale_or_equal_saves() {
        let store = MemoryWorldStore::new();
        store.save(snapshot(5)).await.unwrap();
        for attempted in [5, 4] {
            let err = store.save(snapshot(attempted)).await.unwrap_err();
            assert!(matches!(err, StoreError::RevisionConflict { .. }));
        }
        store.save(snapshot(6)).await.unwrap();
        assert_eq!(store.load().await.unwrap().unwrap().revision, 6);
    }

    #[tokio::test]
    async fn checkpoint_save_allows_equal_revision_without_weakening_save() {
        let store = MemoryWorldStore::new();
        let mut first = snapshot(5);
        first.state = serde_json::json!({"revision": 5, "progress": 1});
        store.save(first).await.unwrap();
        let mut checkpoint = snapshot(5);
        checkpoint.state = serde_json::json!({"revision": 5, "progress": 2});
        store.save_checkpoint(checkpoint.clone()).await.unwrap();
        let loaded = store.load().await.unwrap().unwrap();
        assert_eq!(loaded.revision, 5);
        assert_eq!(loaded.state, checkpoint.state);
        let err = store.save_checkpoint(snapshot(4)).await.unwrap_err();
        assert!(matches!(err, StoreError::RevisionConflict { .. }));
        let err = store.save(snapshot(5)).await.unwrap_err();
        assert!(matches!(err, StoreError::RevisionConflict { .. }));
        store.save(snapshot(6)).await.unwrap();
        assert_eq!(store.load().await.unwrap().unwrap().revision, 6);
    }

    #[tokio::test]
    async fn replace_overwrites_any_revision_atomically() {
        let store = MemoryWorldStore::new();
        store.save(snapshot(5)).await.unwrap();
        store.replace(snapshot(1)).await.unwrap();
        assert_eq!(store.load().await.unwrap().unwrap().revision, 1);
    }

    #[tokio::test]
    async fn seed_only_writes_when_empty() {
        let store = MemoryWorldStore::new();
        assert!(store.seed(snapshot(1)).await.unwrap());
        assert!(!store.seed(snapshot(2)).await.unwrap());
        assert_eq!(store.load().await.unwrap().unwrap().revision, 1);
    }

    #[test]
    fn snapshot_requires_positive_revision() {
        assert!(StoredWorld::from_world_value(json!({}), 0).is_err());
        assert!(StoredWorld::from_world_value(json!({ "revision": 0 }), 0).is_err());
        assert!(StoredWorld::from_world_value(json!({ "revision": "x" }), 0).is_err());
    }
}
