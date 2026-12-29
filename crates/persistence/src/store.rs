//! Snapshot store trait, shared payload type and an in-memory implementation.

use std::sync::Arc;

use async_trait::async_trait;
use engine::world::World;
use serde_json::Value;
use tokio::sync::Mutex;

use crate::canonical::{CanonicalJson, canonical_world_bytes};
use crate::codec::{
    CodecError, decode_snapshot_value, decode_world_snapshot, encode_canonical_envelope,
    encode_canonical_envelope_with_hash, encode_snapshot_envelope, inspect_snapshot,
};
use crate::delta::{StoredDelta, apply_delta_to_value, inspect_delta};
use crate::error::StoreError;
use crate::writer_lock::WriterGuard;

/// One persisted world snapshot row.
///
/// `state` is the deterministic compressed snapshot envelope produced by
/// [`crate::codec`], stored as PostgreSQL `BYTEA` or in-memory bytes. The
/// remaining fields mirror validated envelope header metadata so callers and
/// stores can inspect format size/version/fingerprint without decompressing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoredWorld {
    /// Optimistic revision of the world state.
    pub revision: u64,
    /// Real UTC timestamp (milliseconds) when the snapshot was saved.
    pub saved_at_ms: i64,
    /// Encoded compressed snapshot envelope bytes.
    pub state: Vec<u8>,
    /// Envelope format version (`codec::SNAPSHOT_FORMAT_VERSION`).
    pub format_version: u16,
    /// Compression codec id (`codec::SNAPSHOT_CODEC_ZSTD`).
    pub codec: u8,
    /// Snapshot schema version embedded in the header.
    pub schema_version: u32,
    /// Uncompressed canonical JSON length in bytes.
    pub uncompressed_bytes: u64,
    /// FNV-1a 64-bit fingerprint of the uncompressed canonical JSON.
    pub fingerprint: u64,
    /// CRC-32 checksum of the compressed payload.
    pub checksum: u32,
}

impl StoredWorld {
    /// Builds a stored snapshot from a serialized world value, reading the
    /// optimistic revision from the snapshot itself and encoding the compact
    /// deterministic envelope.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError::InvalidSnapshot`] when `state` has no positive
    /// integer `revision`, or a structured [`StoreError::SnapshotCodec`] error
    /// when the value cannot be encoded.
    #[allow(clippy::needless_pass_by_value)]
    pub fn from_world_value(state: Value, saved_at_ms: i64) -> Result<Self, StoreError> {
        let revision = state
            .get("revision")
            .and_then(Value::as_u64)
            .filter(|revision| *revision >= 1)
            .ok_or_else(|| {
                StoreError::InvalidSnapshot("snapshot has no positive integer revision".into())
            })?;
        let (encoded, meta) = encode_snapshot_envelope(&state)?;
        Ok(Self {
            revision,
            saved_at_ms,
            state: encoded,
            format_version: meta.format_version,
            codec: meta.codec,
            schema_version: meta.schema_version,
            uncompressed_bytes: meta.uncompressed_len,
            fingerprint: meta.fingerprint,
            checksum: meta.checksum,
        })
    }

    /// Builds a stored snapshot directly from an engine [`World`] using the
    /// direct canonical JSON encoder (no intermediate [`Value`] tree).
    ///
    /// # Errors
    ///
    /// Returns [`StoreError::InvalidSnapshot`] when serialization fails or a
    /// structured codec error when the envelope cannot be encoded.
    pub fn from_world(world: &World, saved_at_ms: i64) -> Result<Self, StoreError> {
        Self::from_world_canonical(world, saved_at_ms)
    }

    /// Builds a stored snapshot from precomputed canonical world JSON bytes
    /// and fingerprint, avoiding a second serialization pass.
    ///
    /// Precondition: `canonical` must have been produced from `world`'s current
    /// snapshot state (for example by [`crate::canonical_world_snapshot`]).
    /// This constructor does not re-encode or verify that `canonical` matches
    /// `world`; use [`Self::from_world`] or [`Self::from_world_canonical`] when
    /// the bytes are not already trusted. The envelope header uses
    /// `world.schema_version` and `world.revision`.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError::InvalidSnapshot`] when the revision is non-positive
    /// or a structured codec error when the envelope cannot be encoded.
    pub fn from_world_canonical_json(
        world: &World,
        canonical: &CanonicalJson,
        saved_at_ms: i64,
    ) -> Result<Self, StoreError> {
        if world.revision == 0 {
            return Err(StoreError::InvalidSnapshot(
                "snapshot has no positive integer revision".into(),
            ));
        }
        let (encoded, meta) = encode_canonical_envelope(
            &canonical.bytes,
            canonical.fingerprint,
            world.schema_version,
            world.revision,
        )?;
        Ok(Self {
            revision: world.revision,
            saved_at_ms,
            state: encoded,
            format_version: meta.format_version,
            codec: meta.codec,
            schema_version: meta.schema_version,
            uncompressed_bytes: meta.uncompressed_len,
            fingerprint: meta.fingerprint,
            checksum: meta.checksum,
        })
    }

    /// Builds a stored snapshot directly from canonical world JSON.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError::InvalidSnapshot`] when serialization fails or a
    /// structured codec error when the envelope cannot be encoded.
    pub fn from_world_canonical(world: &World, saved_at_ms: i64) -> Result<Self, StoreError> {
        if world.revision == 0 {
            return Err(StoreError::InvalidSnapshot(
                "snapshot has no positive integer revision".into(),
            ));
        }
        let bytes = canonical_world_bytes(world)
            .map_err(|err| StoreError::InvalidSnapshot(err.to_string()))?;
        let (encoded, meta) =
            encode_canonical_envelope_with_hash(&bytes, world.schema_version, world.revision)?;
        Ok(Self {
            revision: world.revision,
            saved_at_ms,
            state: encoded,
            format_version: meta.format_version,
            codec: meta.codec,
            schema_version: meta.schema_version,
            uncompressed_bytes: meta.uncompressed_len,
            fingerprint: meta.fingerprint,
            checksum: meta.checksum,
        })
    }

    /// Rebuilds a stored snapshot from persisted envelope bytes, validating
    /// header format/codec/schema/size/length/checksum metadata.
    ///
    /// # Errors
    ///
    /// Returns a structured [`StoreError::SnapshotCodec`] error when the
    /// envelope is corrupt, truncated or uses an unsupported format/schema.
    pub fn from_encoded(state: Vec<u8>, saved_at_ms: i64) -> Result<Self, StoreError> {
        let meta = inspect_snapshot(&state)?;
        Ok(Self {
            revision: meta.revision,
            saved_at_ms,
            state,
            format_version: meta.format_version,
            codec: meta.codec,
            schema_version: meta.schema_version,
            uncompressed_bytes: meta.uncompressed_len,
            fingerprint: meta.fingerprint,
            checksum: meta.checksum,
        })
    }

    /// Decodes this snapshot into its raw JSON value (no schema migration).
    ///
    /// # Errors
    ///
    /// Returns a structured codec error when the envelope/payload is corrupt.
    pub fn decoded_value(&self) -> Result<Value, StoreError> {
        decode_snapshot_value(&self.state)
    }

    /// Decodes this snapshot into a hydrated [`World`] with ordered schema
    /// migrations and invariant validation applied.
    ///
    /// # Errors
    ///
    /// Returns a structured codec error or [`StoreError::InvalidSnapshot`]
    /// when the payload is not a valid world.
    pub fn decoded_world(&self) -> Result<World, StoreError> {
        decode_world_snapshot(&self.state)
    }

    /// Compressed stored payload bytes (including envelope header).
    #[must_use]
    pub fn stored_bytes(&self) -> u64 {
        u64::try_from(self.state.len()).unwrap_or(u64::MAX)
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

    /// Whether this backend implements the durable incremental delta journal.
    /// Backends returning `false` keep the legacy full-snapshot commit path.
    fn supports_journal(&self) -> bool {
        false
    }

    /// Atomically appends one committed mutation delta to the durable journal.
    ///
    /// The store must require `delta.base_revision` to equal the latest
    /// committed revision (checkpoint or last journal row) and reject
    /// duplicates/retries with [`StoreError::RevisionConflict`] without
    /// modifying state. Successful appends become durable before returning.
    async fn append_delta(&self, delta: StoredDelta) -> Result<(), StoreError> {
        let _ = delta;
        Err(StoreError::JournalUnsupported)
    }

    /// Returns the retained journal rows (oldest first) for diagnostics and
    /// tests; materialized state is available through [`WorldStore::load`].
    async fn load_journal(&self) -> Result<Vec<StoredDelta>, StoreError> {
        Err(StoreError::JournalUnsupported)
    }

    /// Number of retained journal rows (0 when no journal is present).
    async fn journal_len(&self) -> Result<usize, StoreError> {
        Ok(0)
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
    inner: Arc<Mutex<MemoryStoreState>>,
}

#[derive(Debug, Default)]
struct MemoryStoreState {
    snapshot: Option<StoredWorld>,
    journal: Vec<StoredDelta>,
}

impl MemoryStoreState {
    fn latest_revision(&self) -> Option<u64> {
        let snapshot_revision = self.snapshot.as_ref().map(|snapshot| snapshot.revision);
        let journal_revision = self.journal.last().map(|row| row.revision);
        match (snapshot_revision, journal_revision) {
            (Some(left), Some(right)) => Some(left.max(right)),
            (Some(only), None) | (None, Some(only)) => Some(only),
            (None, None) => None,
        }
    }

    fn materialize(&self) -> Result<Option<StoredWorld>, StoreError> {
        let Some(base) = self.snapshot.as_ref() else {
            if self.journal.is_empty() {
                return Ok(None);
            }
            return Err(StoreError::Journal(
                "journal rows exist without a baseline snapshot".to_string(),
            ));
        };
        if self.journal.is_empty() {
            return Ok(Some(base.clone()));
        }
        let mut value = base.decoded_value()?;
        let mut revision = base.revision;
        let mut saved_at_ms = base.saved_at_ms;
        for row in &self.journal {
            if row.revision <= base.revision {
                continue;
            }
            if row.schema_version != base.schema_version {
                return Err(CodecError::SchemaMismatch {
                    header: base.schema_version,
                    payload: row.schema_version,
                }
                .into());
            }
            let delta = row.decoded_delta()?;
            if delta.base_revision != revision {
                return Err(StoreError::Journal(format!(
                    "journal chain gap: expected base revision {revision}, row {} has base {}",
                    delta.revision, delta.base_revision
                )));
            }
            apply_delta_to_value(&mut value, &delta)?;
            let row_schema = value.get("schema_version").and_then(Value::as_u64);
            if row_schema != Some(u64::from(base.schema_version)) {
                return Err(CodecError::SchemaMismatch {
                    header: base.schema_version,
                    payload: row_schema
                        .and_then(|schema| u32::try_from(schema).ok())
                        .unwrap_or(0),
                }
                .into());
            }
            revision = delta.revision;
            saved_at_ms = row.saved_at_ms;
        }
        let materialized = StoredWorld::from_world_value(value, saved_at_ms)?;
        if materialized.revision != revision {
            return Err(StoreError::Journal(format!(
                "materialized revision {} disagrees with chain revision {revision}",
                materialized.revision
            )));
        }
        if materialized.schema_version != base.schema_version {
            return Err(CodecError::SchemaMismatch {
                header: base.schema_version,
                payload: materialized.schema_version,
            }
            .into());
        }
        Ok(Some(materialized))
    }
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
            inner: Arc::new(Mutex::new(MemoryStoreState {
                snapshot: Some(snapshot),
                journal: Vec::new(),
            })),
        }
    }

    /// Current materialized snapshot (baseline checkpoint plus journal replay).
    /// Equivalent to [`WorldStore::load`] for callers that only need an
    /// optional value; corrupt stores return `None` here, so durability and
    /// corruption checks should prefer [`Self::peek_result`] or `load`.
    pub async fn peek(&self) -> Option<StoredWorld> {
        self.inner.lock().await.materialize().ok().flatten()
    }

    /// Fallible variant of [`Self::peek`] preserving structured codec/journal
    /// errors for corruption tests and diagnostics.
    ///
    /// # Errors
    ///
    /// Returns the same structured errors as [`WorldStore::load`].
    pub async fn peek_result(&self) -> Result<Option<StoredWorld>, StoreError> {
        self.inner.lock().await.materialize()
    }
}

#[async_trait]
impl WorldStore for MemoryWorldStore {
    fn supports_journal(&self) -> bool {
        true
    }

    async fn load(&self) -> Result<Option<StoredWorld>, StoreError> {
        self.inner.lock().await.materialize()
    }

    async fn save(&self, snapshot: StoredWorld) -> Result<(), StoreError> {
        let mut guard = self.inner.lock().await;
        if let Some(latest) = guard.latest_revision()
            && latest >= snapshot.revision
        {
            return Err(StoreError::RevisionConflict {
                stored: Some(latest),
                attempted: snapshot.revision,
            });
        }
        guard.snapshot = Some(snapshot);
        guard.journal.clear();
        Ok(())
    }

    async fn save_checkpoint(&self, snapshot: StoredWorld) -> Result<(), StoreError> {
        let mut guard = self.inner.lock().await;
        if let Some(latest) = guard.latest_revision()
            && latest > snapshot.revision
        {
            return Err(StoreError::RevisionConflict {
                stored: Some(latest),
                attempted: snapshot.revision,
            });
        }
        guard.snapshot = Some(snapshot.clone());
        guard.journal.retain(|row| row.revision > snapshot.revision);
        Ok(())
    }

    async fn replace(&self, snapshot: StoredWorld) -> Result<(), StoreError> {
        let mut guard = self.inner.lock().await;
        guard.snapshot = Some(snapshot);
        guard.journal.clear();
        Ok(())
    }

    async fn clear(&self) -> Result<(), StoreError> {
        let mut guard = self.inner.lock().await;
        guard.snapshot = None;
        guard.journal.clear();
        Ok(())
    }

    async fn append_delta(&self, delta: StoredDelta) -> Result<(), StoreError> {
        let meta = inspect_delta(&delta.state)?;
        if meta.revision != delta.revision || meta.base_revision != delta.base_revision {
            return Err(StoreError::RevisionConflict {
                stored: Some(meta.revision),
                attempted: delta.revision,
            });
        }
        if meta.schema_version != delta.schema_version {
            return Err(CodecError::SchemaMismatch {
                header: meta.schema_version,
                payload: delta.schema_version,
            }
            .into());
        }
        let mut guard = self.inner.lock().await;
        let Some(snapshot) = guard.snapshot.as_ref() else {
            return Err(StoreError::Journal(
                "cannot append a delta before the baseline snapshot exists".to_string(),
            ));
        };
        if delta.schema_version != snapshot.schema_version {
            return Err(CodecError::SchemaMismatch {
                header: snapshot.schema_version,
                payload: delta.schema_version,
            }
            .into());
        }
        let Some(latest) = guard.latest_revision() else {
            return Err(StoreError::Journal(
                "cannot append a delta before the baseline snapshot exists".to_string(),
            ));
        };
        if delta.base_revision != latest || delta.revision <= latest {
            return Err(StoreError::RevisionConflict {
                stored: Some(latest),
                attempted: delta.revision,
            });
        }
        guard.journal.push(delta);
        Ok(())
    }

    async fn load_journal(&self) -> Result<Vec<StoredDelta>, StoreError> {
        Ok(self.inner.lock().await.journal.clone())
    }

    async fn journal_len(&self) -> Result<usize, StoreError> {
        Ok(self.inner.lock().await.journal.len())
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::{MemoryWorldStore, StoredDelta, StoredWorld, WorldStore};
    use crate::codec::CodecError;
    use crate::error::StoreError;

    fn snapshot(revision: u64) -> StoredWorld {
        StoredWorld::from_world_value(
            json!({ "schema_version": engine::world::WORLD_SCHEMA_VERSION, "revision": revision }),
            1000,
        )
        .unwrap()
    }

    #[tokio::test]
    async fn roundtrip_and_clear() {
        let store = MemoryWorldStore::new();
        assert!(store.load().await.unwrap().is_none());
        let expected = snapshot(2);
        store.save(expected.clone()).await.unwrap();
        let loaded = store.load().await.unwrap().unwrap();
        assert_eq!(loaded.revision, 2);
        assert_eq!(loaded.state, expected.state);
        assert_eq!(loaded.decoded_value().unwrap()["revision"], json!(2));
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
        let first = StoredWorld::from_world_value(
            json!({ "schema_version": engine::world::WORLD_SCHEMA_VERSION, "revision": 5, "progress": 1 }),
            1000,
        )
        .unwrap();
        store.save(first).await.unwrap();
        let checkpoint = StoredWorld::from_world_value(
            json!({ "schema_version": engine::world::WORLD_SCHEMA_VERSION, "revision": 5, "progress": 2 }),
            1000,
        )
        .unwrap();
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

    fn journal_delta_with_schema(
        base: u64,
        revision: u64,
        value: i64,
        schema_version: u32,
    ) -> StoredDelta {
        let mut sets = std::collections::BTreeMap::new();
        sets.insert("revision".to_string(), json!(revision));
        sets.insert("value".to_string(), json!(value));
        let delta = engine::world::WorldDelta {
            base_revision: base,
            revision,
            sets,
            removes: Vec::new(),
        };
        StoredDelta::from_world_delta(
            &delta,
            schema_version,
            1_000 + i64::try_from(revision).unwrap_or(i64::MAX),
        )
        .unwrap()
    }

    fn journal_delta(base: u64, revision: u64, value: i64) -> StoredDelta {
        journal_delta_with_schema(base, revision, value, engine::world::WORLD_SCHEMA_VERSION)
    }

    #[tokio::test]
    async fn journal_appends_materialize_and_prune_on_checkpoint_replace_clear() {
        let store = MemoryWorldStore::new();
        assert!(store.supports_journal());
        let base = StoredWorld::from_world_value(
            json!({
                "schema_version": engine::world::WORLD_SCHEMA_VERSION,
                "revision": 1,
                "value": 1
            }),
            1000,
        )
        .unwrap();
        store.save(base).await.unwrap();
        store.append_delta(journal_delta(1, 2, 2)).await.unwrap();
        store.append_delta(journal_delta(2, 3, 3)).await.unwrap();
        assert_eq!(store.load_journal().await.unwrap().len(), 2);
        let loaded = store.load().await.unwrap().unwrap();
        assert_eq!(loaded.revision, 3);
        let value = loaded.decoded_value().unwrap();
        assert_eq!(value["revision"], json!(3));
        assert_eq!(value["value"], json!(3));

        let stale = store
            .append_delta(journal_delta(2, 4, 4))
            .await
            .unwrap_err();
        assert!(matches!(
            stale,
            StoreError::RevisionConflict {
                stored: Some(3),
                attempted: 4
            }
        ));
        assert_eq!(store.load_journal().await.unwrap().len(), 2);

        // Direct save/checkpoint below journal tip is rejected; checkpoint at
        // the tip writes a full row and prunes the journal atomically.
        let stale_save = store
            .save(
                StoredWorld::from_world_value(
                    json!({"schema_version": engine::world::WORLD_SCHEMA_VERSION, "revision": 3}),
                    1000,
                )
                .unwrap(),
            )
            .await
            .unwrap_err();
        assert!(matches!(
            stale_save,
            StoreError::RevisionConflict {
                stored: Some(3),
                ..
            }
        ));
        let checkpoint = StoredWorld::from_world_value(
            json!({
                "schema_version": engine::world::WORLD_SCHEMA_VERSION,
                "revision": 3,
                "value": 3
            }),
            2000,
        )
        .unwrap();
        store.save_checkpoint(checkpoint).await.unwrap();
        assert_eq!(store.load_journal().await.unwrap().len(), 0);
        assert_eq!(store.load().await.unwrap().unwrap().revision, 3);

        store.append_delta(journal_delta(3, 4, 4)).await.unwrap();
        assert_eq!(store.load_journal().await.unwrap().len(), 1);
        let replacement = StoredWorld::from_world_value(
            json!({
                "schema_version": engine::world::WORLD_SCHEMA_VERSION,
                "revision": 1,
                "value": 99
            }),
            3000,
        )
        .unwrap();
        store.replace(replacement).await.unwrap();
        assert_eq!(store.load_journal().await.unwrap().len(), 0);
        assert_eq!(
            store
                .load()
                .await
                .unwrap()
                .unwrap()
                .decoded_value()
                .unwrap()["value"],
            json!(99)
        );

        store.append_delta(journal_delta(1, 2, 5)).await.unwrap();
        assert_eq!(store.load().await.unwrap().unwrap().revision, 2);
        store.clear().await.unwrap();
        assert!(store.load().await.unwrap().is_none());
        assert_eq!(store.load_journal().await.unwrap().len(), 0);
    }

    #[tokio::test]
    async fn corrupt_or_discontinuous_journal_errors_without_advancing() {
        let store = MemoryWorldStore::new();
        let base = StoredWorld::from_world_value(
            json!({
                "schema_version": engine::world::WORLD_SCHEMA_VERSION,
                "revision": 1,
                "value": 1
            }),
            1000,
        )
        .unwrap();
        store.save(base).await.unwrap();
        store.append_delta(journal_delta(1, 2, 2)).await.unwrap();
        store.append_delta(journal_delta(2, 3, 3)).await.unwrap();
        {
            let mut guard = store.inner.lock().await;
            guard.journal[1].state[0] ^= 0xFF;
        }
        let err = store.load().await.unwrap_err();
        assert!(
            matches!(err, StoreError::SnapshotCodec(_) | StoreError::Journal(_)),
            "{err:?}"
        );
        let mut guard = store.inner.lock().await;
        guard.journal[1].state[0] ^= 0xFF;
        guard.journal.remove(0);
        drop(guard);
        let err = store.load().await.unwrap_err();
        assert!(matches!(err, StoreError::Journal(_)), "{err:?}");
    }

    #[tokio::test]
    async fn append_without_baseline_is_rejected() {
        let store = MemoryWorldStore::new();
        let err = store
            .append_delta(journal_delta(1, 2, 2))
            .await
            .unwrap_err();
        assert!(matches!(err, StoreError::Journal(_)), "{err:?}");
        assert_eq!(store.load_journal().await.unwrap().len(), 0);
    }

    #[tokio::test]
    async fn mixed_schema_journal_chain_rejected_on_append_and_materialize() {
        let current = engine::world::WORLD_SCHEMA_VERSION;
        let other = engine::world::OLDEST_SUPPORTED_SCHEMA_VERSION;
        assert_ne!(current, other, "test needs two supported schema versions");
        let store = MemoryWorldStore::new();
        store.save(snapshot(1)).await.unwrap();
        let mismatched = journal_delta_with_schema(1, 2, 2, other);
        let err = store
            .append_delta(mismatched.clone())
            .await
            .expect_err("mixed schema append must fail");
        assert!(
            matches!(
                err,
                StoreError::SnapshotCodec(CodecError::SchemaMismatch { .. })
            ),
            "{err:?}"
        );
        assert_eq!(store.load_journal().await.unwrap().len(), 0);
        // Even if a mixed-schema row is injected out of band, materialization
        // rejects it before applying raw patches.
        {
            store.inner.lock().await.journal.push(mismatched);
        }
        let err = store
            .load()
            .await
            .expect_err("mixed schema materialization must fail closed");
        assert!(
            matches!(
                err,
                StoreError::SnapshotCodec(CodecError::SchemaMismatch { .. })
            ),
            "{err:?}"
        );
        let err = store.peek_result().await.unwrap_err();
        assert!(
            matches!(
                err,
                StoreError::SnapshotCodec(CodecError::SchemaMismatch { .. })
            ),
            "{err:?}"
        );
    }

    #[test]
    fn snapshot_requires_positive_revision() {
        assert!(StoredWorld::from_world_value(json!({}), 0).is_err());
        assert!(StoredWorld::from_world_value(json!({ "revision": 0 }), 0).is_err());
        assert!(StoredWorld::from_world_value(json!({ "revision": "x" }), 0).is_err());
    }
}
