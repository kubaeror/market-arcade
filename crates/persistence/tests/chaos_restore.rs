//! Task T62 persistence chaos/restore-drill tests using the in-memory store
//! and real snapshot codec with no external database or network access.

use std::collections::BTreeMap;

use persistence::{MemoryWorldStore, StoreError, StoredDelta, StoredWorld, WorldStore};
use serde_json::{Value, json};
use snapshot_codec::{
    RawDelta, SchemaBounds, decode_snapshot_value, encode_delta_envelope, encode_snapshot_value,
    inspect_snapshot,
};

const SCHEMA_VERSION: u32 = 2;
const OLDEST_SCHEMA_VERSION: u32 = 1;

fn schema_bounds() -> SchemaBounds {
    SchemaBounds::new(OLDEST_SCHEMA_VERSION, SCHEMA_VERSION)
}

fn stored_snapshot(value: &Value, saved_at_ms: i64) -> StoredWorld {
    let encoded = encode_snapshot_value(value, schema_bounds()).expect("encode snapshot");
    StoredWorld::from_encoded(encoded, saved_at_ms).expect("stored snapshot")
}

fn snapshot_value(revision: u64, marker: &str) -> Value {
    json!({
        "schema_version": SCHEMA_VERSION,
        "revision": revision,
        "marker": marker,
        "profiles": [{"id": "p_0001", "name": "Restore Drill"}],
        "tape": {"entries": [{"sku": "sticker-103_stack", "qty": 2}]},
    })
}

fn delta(base: u64, revision: u64, marker: &str) -> StoredDelta {
    let mut sets = BTreeMap::new();
    sets.insert("revision".to_string(), json!(revision));
    sets.insert("marker".to_string(), json!(marker));
    let raw = RawDelta {
        base_revision: base,
        revision,
        sets,
        removes: Vec::new(),
    };
    let (state, _) = encode_delta_envelope(&raw, SCHEMA_VERSION).expect("encode delta");
    StoredDelta::from_encoded(
        state,
        2_000 + i64::try_from(revision).unwrap_or(0),
        Some(SCHEMA_VERSION),
    )
    .expect("delta")
}

#[tokio::test]
async fn restore_from_backup_equality_after_mutations_and_corruption_rejection() {
    let store = MemoryWorldStore::new();
    let original = stored_snapshot(&snapshot_value(1, "backup"), 1_000);
    store.save(original.clone()).await.expect("save baseline");

    // Back up the exact persisted envelope bytes and metadata (as a dump would
    // preserve the database row byte-for-byte).
    let backup_bytes = original.state.clone();
    let backup_meta = inspect_snapshot(&backup_bytes, schema_bounds()).expect("backup envelope");

    // Advance the live store through journal deltas + a checkpoint.
    store
        .append_delta(delta(1, 2, "mutation-1"))
        .await
        .expect("d1");
    store
        .append_delta(delta(2, 3, "mutation-2"))
        .await
        .expect("d2");
    let live = store.load().await.expect("load").expect("materialized");
    assert_eq!(live.revision, 3);
    assert_eq!(
        live.decoded_value().expect("v")["marker"],
        json!("mutation-2")
    );
    let checkpoint = stored_snapshot(&snapshot_value(4, "checkpoint"), 3_000);
    store.save(checkpoint).await.expect("save checkpoint");
    assert_eq!(store.load().await.expect("load").unwrap().revision, 4);

    // Restore the backup into a fresh target store (simulating restore drill
    // into a scratch database) and prove decoded state is exactly identical.
    let scratch = MemoryWorldStore::new();
    let restored = StoredWorld::from_encoded(backup_bytes.clone(), 9_000).expect("restore");
    assert_eq!(restored.revision, backup_meta.revision);
    assert_eq!(restored.fingerprint, backup_meta.fingerprint);
    assert_eq!(restored.checksum, backup_meta.checksum);
    assert_eq!(restored.schema_version, backup_meta.schema_version);
    scratch.save(restored.clone()).await.expect("save restored");
    let loaded = scratch.load().await.expect("load restored").expect("row");
    assert_eq!(loaded.state, backup_bytes);
    assert_eq!(
        loaded.decoded_value().expect("decoded"),
        snapshot_value(1, "backup")
    );
    assert_eq!(
        loaded.decoded_value().expect("decoded"),
        original.decoded_value().expect("original decoded"),
        "restore-from-backup must decode to exact original state"
    );

    // Re-encoding the restored decoded state produces a valid canonical envelope
    // with the same decoded value (drill verifies usable restore).
    let reencoded =
        encode_snapshot_value(&loaded.decoded_value().expect("decoded"), schema_bounds())
            .expect("re-encode restored snapshot");
    assert_eq!(
        decode_snapshot_value(&reencoded, schema_bounds()).expect("decode re-encoded"),
        original.decoded_value().expect("original decoded")
    );

    // Corrupted/truncated backup is rejected before touching a target store.
    assert!(matches!(
        StoredWorld::from_encoded(Vec::new(), 9_001),
        Err(StoreError::SnapshotCodec(_))
    ));
    let mut truncated = backup_bytes.clone();
    truncated.truncate(truncated.len() / 2);
    assert!(StoredWorld::from_encoded(truncated, 9_002).is_err());
    let mut bitflip = backup_bytes.clone();
    let last = bitflip.len() - 1;
    bitflip[last] ^= 0xFF;
    assert!(StoredWorld::from_encoded(bitflip, 9_003).is_err());
    // The scratch target still holds the verified backup after rejected decodes.
    assert_eq!(
        scratch
            .load()
            .await
            .expect("scratch load")
            .expect("scratch row")
            .state,
        backup_bytes
    );
}
