//! Task T51: bounded structured event/command log, deterministic
//! checkpoint+log replay, corrupt log rejection, retention caps, redaction and
//! incremental projections.

mod common;

use std::collections::BTreeMap;

use domain::Wallet;
use domain::enums::Difficulty;
use engine::event_log::{
    AccountDelta, CommandLogMeta, EventLogError, EventLogProjection, RecordOutcome, ReplayLog,
    world_fingerprint,
};
use engine::ledger::LedgerKind;
use engine::world::World;

const T0: i64 = 1_700_006_400_000;

fn world() -> World {
    let (mut world, _catalog) = common::market_world(T0);
    world.world_time_ms = T0;
    world.last_clock_real_ms = T0;
    world
}

fn record_delta(
    world: &mut World,
    log: &mut ReplayLog,
    meta: &CommandLogMeta,
    mutate: impl FnOnce(&mut World),
) -> RecordOutcome {
    let marker = world.persistence_marker();
    let saved_revision = world.revision;
    mutate(world);
    let delta = world
        .delta_since(&marker, saved_revision)
        .expect("delta builds")
        .expect("mutation changed persisted state");
    log.record_command(meta, &delta, world)
        .expect("command records")
}

fn replay_asserts_equal(log: &ReplayLog, world: &World) {
    let outcome = log.replay().expect("replay succeeds");
    assert_eq!(
        outcome.state_fingerprint,
        world_fingerprint(world).expect("world fingerprint"),
        "replayed state fingerprint must match live world"
    );
    assert_eq!(
        outcome.world.to_snapshot_value().expect("snapshot"),
        world.to_snapshot_value().expect("snapshot"),
        "replayed snapshot value must be identical"
    );
    assert_eq!(outcome.revision, world.revision);
    assert_eq!(outcome.tick, world.ticks_processed);
    assert_eq!(
        log.projection(),
        &EventLogProjection::from_entries(log.entries()),
        "incremental projection must equal full projection rebuild"
    );
}

#[test]
fn checkpoint_plus_log_replays_identical_fingerprint_and_state() {
    let mut world = world();
    let mut log = ReplayLog::new(&world).expect("log");
    assert!(log.is_empty());

    let outcome = record_delta(
        &mut world,
        &mut log,
        &CommandLogMeta::new("profile.create")
            .with_account("p_0001")
            .with_venue("profiles")
            .with_ref("profile_id", "p_0001")
            .with_account_delta(AccountDelta::new(
                "p_0001",
                Wallet::Market,
                LedgerKind::StartingBalance,
                35_000,
                35_000,
            )),
        |world| {
            world
                .create_profile("Alice", Difficulty::Standard, None, T0)
                .expect("profile");
        },
    );
    assert_eq!(outcome, RecordOutcome::Recorded);

    record_delta(
        &mut world,
        &mut log,
        &CommandLogMeta::new("sim.advance_ticks").with_venue("market"),
        |world| {
            world.advance_ticks(3);
        },
    );

    record_delta(
        &mut world,
        &mut log,
        &CommandLogMeta::new("operator.pause").with_venue("operator"),
        |world| {
            world.operator_paused = true;
        },
    );

    assert_eq!(log.len(), 3);
    let seqs: Vec<u64> = log.entries().iter().map(|entry| entry.seq).collect();
    assert_eq!(seqs, vec![1, 2, 3]);
    let revisions: Vec<u64> = log.entries().iter().map(|entry| entry.revision).collect();
    assert!(revisions.windows(2).all(|pair| pair[0] < pair[1]));
    assert_eq!(log.head_revision(), world.revision);
    assert_eq!(log.entries()[0].command, "profile.create");
    assert_eq!(log.entries()[1].tick, world.ticks_processed);
    assert_eq!(log.entries()[2].command, "operator.pause");

    replay_asserts_equal(&log, &world);

    // JSON round-trip preserves exact replay and projection.
    let bytes = log.to_json_bytes().expect("encode");
    let decoded = ReplayLog::from_json_bytes(&bytes).expect("decode");
    assert_eq!(decoded.entries(), log.entries());
    replay_asserts_equal(&decoded, &world);

    // Replay at an intermediate revision matches the historical snapshot.
    let mid_revision = log.entries()[0].revision;
    let mid_outcome = log.replay_to_revision(mid_revision).expect("mid replay");
    assert_eq!(mid_outcome.revision, mid_revision);
    assert_eq!(
        mid_outcome
            .world
            .profile("p_0001")
            .map(|profile| profile.name.as_str()),
        Some("Alice")
    );
    assert!(!mid_outcome.world.operator_paused);
    assert_eq!(
        log.replay_to_revision(log.checkpoint_revision)
            .expect("checkpoint replay")
            .entries_replayed,
        0
    );
    let missing = log.replay_to_revision(world.revision + 99).unwrap_err();
    assert!(matches!(missing, EventLogError::RevisionUnavailable { .. }));
    assert_eq!(missing.code(), "trace_revision_unavailable");
}

#[test]
#[allow(clippy::too_many_lines)]
fn invalid_non_monotonic_and_corrupt_logs_are_rejected_structured() {
    let mut world = world();
    let mut log = ReplayLog::new(&world).expect("log");
    record_delta(
        &mut world,
        &mut log,
        &CommandLogMeta::new("profile.create"),
        |world| {
            world
                .create_profile("Alice", Difficulty::Standard, None, T0)
                .expect("profile");
        },
    );
    record_delta(
        &mut world,
        &mut log,
        &CommandLogMeta::new("profile.create"),
        |world| {
            world
                .create_profile("Bob", Difficulty::Standard, None, T0)
                .expect("profile");
        },
    );

    let corrupt_json = ReplayLog::from_json_bytes(b"{not-json").unwrap_err();
    assert_eq!(corrupt_json.code(), "invalid_event_log");
    let empty_json = ReplayLog::from_json_bytes(b"").unwrap_err();
    assert_eq!(empty_json.code(), "invalid_event_log");

    let mut non_monotonic_seq = log.clone();
    non_monotonic_seq.entries[1].seq = non_monotonic_seq.entries[0].seq;
    assert!(matches!(
        non_monotonic_seq.validate_structure().unwrap_err(),
        EventLogError::NonMonotonicSeq { .. }
    ));
    let bytes = serde_json::to_vec(&non_monotonic_seq).expect("serialize");
    assert!(matches!(
        ReplayLog::from_json_bytes(&bytes).unwrap_err(),
        EventLogError::NonMonotonicSeq { .. }
    ));

    let mut non_monotonic_revision = log.clone();
    non_monotonic_revision.entries[1].revision = non_monotonic_revision.entries[0].revision;
    assert!(matches!(
        non_monotonic_revision.validate_structure().unwrap_err(),
        EventLogError::NonMonotonicRevision { .. }
    ));

    let mut missing_delta = log.clone();
    missing_delta.entries[0].delta = None;
    assert!(matches!(
        missing_delta.validate_structure().unwrap_err(),
        EventLogError::MissingDelta { .. }
    ));

    let mut tampered_delta = log.clone();
    tampered_delta.entries[0]
        .delta
        .as_mut()
        .expect("delta")
        .removes
        .push("bogus".to_string());
    assert!(matches!(
        tampered_delta.validate_structure().unwrap_err(),
        EventLogError::EntryFingerprintMismatch { .. }
    ));

    let mut corrupt_checkpoint = log.clone();
    corrupt_checkpoint.checkpoint_value["revision"] = serde_json::json!(999_999);
    assert!(matches!(
        corrupt_checkpoint.validate_structure().unwrap_err(),
        EventLogError::CorruptCheckpoint { .. }
    ));

    let mut gap = log.clone();
    let delta = gap.entries[0].delta.as_mut().expect("delta");
    delta.base_revision = delta.base_revision.saturating_add(50);
    assert!(
        matches!(
            gap.validate_structure().unwrap_err(),
            EventLogError::ChainGap { .. } | EventLogError::EntryFingerprintMismatch { .. }
        ),
        "gap must be rejected"
    );

    let mut oversized = log.clone();
    oversized.max_bytes = 16;
    assert!(matches!(
        oversized.validate_structure().unwrap_err(),
        EventLogError::TooLarge { .. }
    ));

    let mut total_mismatch = log.clone();
    total_mismatch.total_bytes = total_mismatch.total_bytes.saturating_add(1);
    assert!(matches!(
        total_mismatch.validate_structure().unwrap_err(),
        EventLogError::ByteTotalMismatch { .. }
    ));

    let mut checkpoint_tick_mismatch = log.clone();
    checkpoint_tick_mismatch.checkpoint_tick =
        checkpoint_tick_mismatch.checkpoint_tick.saturating_add(1);
    assert!(matches!(
        checkpoint_tick_mismatch.validate_structure().unwrap_err(),
        EventLogError::CorruptCheckpoint { .. }
    ));

    let mut tick_regression = log.clone();
    tick_regression.entries[0].tick = 5;
    tick_regression.entries[1].tick = 4;
    assert!(matches!(
        tick_regression.validate_structure().unwrap_err(),
        EventLogError::NonMonotonicTick { .. }
    ));

    let mut world_time_regression = log.clone();
    world_time_regression.entries[0].world_time_ms = T0.saturating_add(10_000);
    world_time_regression.entries[1].world_time_ms = T0;
    assert!(matches!(
        world_time_regression.validate_structure().unwrap_err(),
        EventLogError::NonMonotonicWorldTime { .. }
    ));

    let mut bad_version = log.clone();
    bad_version.format_version = 99;
    assert!(matches!(
        bad_version.validate_structure().unwrap_err(),
        EventLogError::UnsupportedFormatVersion { found: 99 }
    ));
}

#[test]
fn retention_caps_prune_deterministically_and_keep_replay_identical() {
    let mut world = world();
    let mut log = ReplayLog::with_caps(&world, 4, 16 * 1024 * 1024).expect("log");
    let names = ["Alice", "Bob", "Carol", "Dave", "Erin", "Frank"];
    for name in names {
        record_delta(
            &mut world,
            &mut log,
            &CommandLogMeta::new("profile.create")
                .with_venue("profiles")
                .with_ref("name", name),
            |world| {
                world
                    .create_profile(name, Difficulty::Standard, None, T0)
                    .expect("profile");
            },
        );
        assert!(log.len() <= 4, "entry cap enforced");
    }
    assert!(
        (3..=4).contains(&log.len()),
        "batch prune keeps newest entries under cap"
    );
    assert!(log.pruned_entries >= 2);
    assert!(log.checkpoint_revision > 1);
    assert_eq!(
        log.entries().iter().map(|entry| entry.revision).max(),
        Some(log.head_revision())
    );
    replay_asserts_equal(&log, &world);

    let bytes = log.to_json_bytes().expect("encode");
    let decoded = ReplayLog::from_json_bytes(&bytes).expect("decode");
    replay_asserts_equal(&decoded, &world);

    // A byte cap smaller than a single entry deterministically rebases the
    // checkpoint to the post-command world instead of retaining an oversized
    // patch.
    let mut tiny = ReplayLog::with_caps(&world, 10, 1).expect("tiny caps valid");
    let marker = world.persistence_marker();
    let saved_revision = world.revision;
    world.operator_paused = true;
    let delta = world
        .delta_since(&marker, saved_revision)
        .expect("delta")
        .expect("changed");
    let outcome = tiny
        .record_command(&CommandLogMeta::new("operator.pause"), &delta, &world)
        .expect("rebased");
    assert_eq!(outcome, RecordOutcome::RebasedOversize);
    assert!(tiny.is_empty());
    assert_eq!(tiny.dropped_large_entries, 1);
    assert_eq!(tiny.checkpoint_revision, world.revision);
    replay_asserts_equal(&tiny, &world);

    assert!(matches!(
        ReplayLog::with_caps(&world, 0, 1024),
        Err(EventLogError::InvalidCaps { .. })
    ));
}

#[test]
fn event_log_redacts_secret_refs_and_matches_projection_rebuild() {
    let mut world = world();
    let mut log = ReplayLog::new(&world).expect("log");
    let mut refs = BTreeMap::new();
    refs.insert("session_token".to_string(), "SECRET-TOKEN-123".to_string());
    refs.insert("cookie".to_string(), "SECRET-COOKIE-456".to_string());
    refs.insert("sku".to_string(), "sku-1".to_string());
    refs.insert("profile_id".to_string(), "p_0001".to_string());
    let meta = CommandLogMeta {
        command: "profile.create".to_string(),
        agent_id: Some("agent_1".to_string()),
        account_id: Some("p_0001".to_string()),
        venue: Some("market".to_string()),
        amount_cents: Some(1234),
        refs,
        account_deltas: vec![AccountDelta::new(
            "p_0001",
            Wallet::Vault,
            LedgerKind::CodeRedeem,
            1234,
            1234,
        )],
    };
    record_delta(&mut world, &mut log, &meta, |world| {
        world
            .create_profile("Alice", Difficulty::Standard, None, T0)
            .expect("profile");
    });
    let rendered = serde_json::to_string(&log).expect("serialize");
    assert!(!rendered.contains("SECRET"));
    let entry = &log.entries()[0];
    assert_eq!(
        entry.refs.get("session_token").map(String::as_str),
        Some("<redacted>")
    );
    assert_eq!(
        entry.refs.get("cookie").map(String::as_str),
        Some("<redacted>")
    );
    assert_eq!(entry.refs.get("sku").map(String::as_str), Some("sku-1"));
    assert_eq!(entry.amount_cents, Some(1234));
    assert_eq!(entry.account_deltas.len(), 1);
    assert_ne!(entry.fingerprint, 0);
    let decoded =
        ReplayLog::from_json_bytes(&serde_json::to_vec(&log).expect("encode")).expect("decode");
    assert_eq!(decoded.entries()[0].fingerprint, entry.fingerprint);
    let projection = log.projection();
    assert_eq!(projection.entry_count, 1);
    assert_eq!(projection.by_command.get("profile.create"), Some(&1));
    assert_eq!(projection.by_venue.get("market"), Some(&1));
    assert_eq!(projection.total_amount_cents, 1234);
    assert_eq!(projection.account_delta_count, 1);
    assert_eq!(projection.account_delta_total_cents, 1234);
    assert_eq!(projection, &EventLogProjection::from_entries(log.entries()));
    replay_asserts_equal(&log, &world);
}

#[test]
fn byte_cap_prunes_entries_even_when_entry_count_is_under_cap() {
    let mut world = world();
    let mut log = ReplayLog::with_caps(&world, 10, 1024 * 1024).expect("log");
    record_delta(
        &mut world,
        &mut log,
        &CommandLogMeta::new("operator.pause").with_venue("operator"),
        |world| {
            world.operator_paused = true;
            world.revision = world.revision.saturating_add(1);
        },
    );
    let entry_bytes = serde_json::to_vec(&log.entries()[0])
        .expect("entry bytes")
        .len();
    assert!(entry_bytes > 0);
    log.max_bytes = entry_bytes + entry_bytes / 2;
    record_delta(
        &mut world,
        &mut log,
        &CommandLogMeta::new("operator.resume").with_venue("operator"),
        |world| {
            world.operator_paused = false;
            world.revision = world.revision.saturating_add(1);
        },
    );
    record_delta(
        &mut world,
        &mut log,
        &CommandLogMeta::new("operator.pause").with_venue("operator"),
        |world| {
            world.operator_paused = true;
            world.revision = world.revision.saturating_add(1);
        },
    );
    assert!(log.len() <= 2, "byte cap forces pruning below entry cap");
    assert!(log.total_bytes <= log.max_bytes);
    assert!(log.pruned_entries >= 1);
    assert_ne!(log.len(), 0);
    replay_asserts_equal(&log, &world);
}

#[test]
fn replay_to_tick_falls_back_to_checkpoint_when_entries_are_later() {
    let mut world = world();
    let mut log = ReplayLog::new(&world).expect("log");
    let checkpoint_revision = log.checkpoint_revision;
    let checkpoint_tick = log.checkpoint_tick;
    record_delta(
        &mut world,
        &mut log,
        &CommandLogMeta::new("sim.bump_tick").with_venue("market"),
        |world| {
            world.ticks_processed = world.ticks_processed.saturating_add(3);
            world.world_time_ms = world.world_time_ms.saturating_add(900_000);
            world.revision = world.revision.saturating_add(1);
        },
    );
    assert!(log.entries()[0].tick > checkpoint_tick);
    let by_tick = log
        .replay_to_tick(checkpoint_tick)
        .expect("checkpoint tick replay");
    assert_eq!(by_tick.revision, checkpoint_revision);
    assert_eq!(by_tick.tick, checkpoint_tick);
    assert_eq!(by_tick.entries_replayed, 0);
    let by_revision = log
        .replay_to_revision(checkpoint_revision)
        .expect("checkpoint revision replay");
    assert_eq!(by_tick.state_fingerprint, by_revision.state_fingerprint);
    let later = log
        .replay_to_tick(checkpoint_tick.saturating_add(1))
        .unwrap_err();
    assert!(matches!(later, EventLogError::TickUnavailable { .. }));
}
