//! Task T51 persistence integration: a checkpoint snapshot plus bounded replay
//! log reconstructs the same world as the stored snapshot codec.

use engine::event_log::{CommandLogMeta, ReplayLog, world_fingerprint};
use engine::world::World;
use persistence::StoredWorld;
use runtime::snapshot::{decoded_world, stored_world_from_world};
use serde_json::Value;

#[test]
fn replay_log_and_snapshot_codec_agree_and_reject_corrupt_logs() {
    let value: Value = serde_json::from_str(include_str!(
        "../../engine/tests/fixtures/snapshots/v2_current.json"
    ))
    .expect("fixture JSON");
    let mut world = World::from_snapshot_value(value).expect("fixture world");
    let mut log = ReplayLog::new(&world).expect("replay log");
    let marker = world.persistence_marker();
    let base_revision = world.revision;
    world.operator_paused = true;
    world.revision = world.revision.saturating_add(1);
    let delta = world
        .delta_since(&marker, base_revision)
        .expect("delta")
        .expect("changed state");
    log.record_command(&CommandLogMeta::new("operator.pause"), &delta, &world)
        .expect("record command");

    let outcome = log.replay().expect("replay");
    assert_eq!(
        outcome.state_fingerprint,
        world_fingerprint(&world).expect("world fingerprint")
    );
    assert_eq!(
        outcome.world.to_snapshot_value().expect("snapshot"),
        world.to_snapshot_value().expect("snapshot")
    );

    let stored: StoredWorld = stored_world_from_world(&world, 1_000).expect("stored snapshot");
    let decoded = decoded_world(&stored).expect("decoded snapshot");
    assert_eq!(
        decoded.to_snapshot_value().expect("snapshot"),
        world.to_snapshot_value().expect("snapshot")
    );

    let bytes = log.to_json_bytes().expect("encode log");
    let restored = ReplayLog::from_json_bytes(&bytes).expect("decode log");
    assert_eq!(
        restored
            .replay()
            .expect("replay restored")
            .state_fingerprint,
        outcome.state_fingerprint
    );

    let mut corrupt = restored;
    corrupt.entries[0].seq = 0;
    assert!(corrupt.validate_structure().is_err());
}
