use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;

use axum::http::{Method, StatusCode};
use engine::world::initialize_new_world;
use serde_json::json;
use server::clock::tick_once;
use server::error::ApiError;
use server::state::{PersistOutcome, now_ms};

use super::support::*;
use crate::common::{create_profile, select_profile, send_json};

#[tokio::test]
async fn slow_store_save_and_serialization_do_not_hold_world_lock() {
    let store = Arc::new(ControlledStore::default());
    let (app, state) = app_with_store(store.clone(), 301, None).await;
    let alice = create_profile(&app, "Slow Save Alice", "standard").await;
    let (cookie, _) = select_profile(&app, &alice, true).await;

    // Mutation path: the store save blocks while the request is in flight.
    store.block_next_save();
    let mutation = {
        let app = app.clone();
        let cookie = cookie.clone();
        tokio::spawn(async move { journal_put(&app, &cookie, "slow-save-tape", "note").await })
    };
    store.wait_for_blocked_save().await;
    tokio::time::sleep(Duration::from_millis(120)).await;
    let locked = tokio::time::timeout(Duration::from_millis(200), state.world.lock())
        .await
        .expect("world mutex must remain available during mutation store write");
    drop(locked);
    let status = tokio::time::timeout(
        Duration::from_millis(500),
        send_json(&app, Method::GET, "/api/world/status", &[], None),
    )
    .await
    .expect("read request must not block on persistence store write");
    assert_eq!(status.status, StatusCode::OK, "{:?}", status.json);
    store.release_blocked_save();
    let response = tokio::time::timeout(Duration::from_secs(5), mutation)
        .await
        .expect("mutation completes")
        .expect("mutation task");
    assert_eq!(response.status, StatusCode::OK, "{:?}", response.json);
    assert_eq!(
        store.max_concurrent_saves.load(Ordering::SeqCst),
        1,
        "store saves must never overlap"
    );
    let stored = assert_store_matches_live(&state, &store).await;
    assert_eq!(
        stored.revision,
        response.json["revision"].as_u64().unwrap_or(0)
    );

    // Explicit persistence path: slow save must also keep the world unlocked.
    request_tick(&state).await;
    store.block_next_save();
    let persist = {
        let state = state.clone();
        tokio::spawn(async move { state.persist_world().await })
    };
    store.wait_for_blocked_save().await;
    let locked = tokio::time::timeout(Duration::from_millis(200), state.world.lock())
        .await
        .expect("world mutex must remain available during persisted snapshot write");
    drop(locked);
    store.release_blocked_save();
    let saved_revision = tokio::time::timeout(Duration::from_secs(5), persist)
        .await
        .expect("persist completes")
        .expect("persist task")
        .expect("persist succeeds");
    let stored = assert_store_matches_live(&state, &store).await;
    assert_eq!(stored.revision, saved_revision);

    let stats = state.persistence_metrics();
    assert!(stats.save_attempted >= 2, "{stats:?}");
    assert!(stats.save_succeeded >= 2, "{stats:?}");
    assert_eq!(stats.save_failed, 0, "{stats:?}");
    assert!(stats.last_serialized_bytes > 0, "{stats:?}");
    assert_eq!(
        stats.last_serialized_bytes, stored.uncompressed_bytes,
        "uncompressed serialized byte counter"
    );
    assert_eq!(
        stats.last_stored_bytes,
        u64::try_from(stored.state.len()).expect("length fits"),
        "compressed stored byte counter"
    );
    assert!(
        stats.last_stored_bytes < stats.last_serialized_bytes,
        "stored envelope must be compressed: {stats:?}"
    );
    assert!(
        stats.last_save_duration_ms >= stats.last_store_save_ms,
        "{stats:?}"
    );
    assert!(stats.last_serialize_ms > 0 || stats.last_serialized_bytes > 0);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn tick_once_waits_for_in_flight_trial_commit_without_losing_ticks() {
    let store = Arc::new(ControlledStore::default());
    let (app, state) = app_with_store(store.clone(), 314, None).await;
    let alice = create_profile(&app, "Tick Commit Gate Alice", "standard").await;
    let (cookie, _) = select_profile(&app, &alice, true).await;
    let (initial_ticks, base_revision) = {
        let mut world = state.world.lock().await;
        let now = now_ms();
        let tick_ms = world.rules.tick_ms.max(1);
        world.last_clock_real_ms = now.saturating_sub(tick_ms.saturating_mul(2));
        (world.ticks_processed, world.revision)
    };

    store.block_next_save();
    let mutation_app = app.clone();
    let mutation_cookie = cookie.clone();
    let mutation = tokio::spawn(async move {
        journal_put(&mutation_app, &mutation_cookie, "tick-commit-gate", "note").await
    });
    store.wait_for_blocked_save().await;

    // The mutation holds tick_commit_lock + save_lock and has released the
    // world mutex while its trial save is in flight. A ticker slice must wait
    // behind the trial commit rather than advancing the live world and then
    // being overwritten by the stale trial swap.
    let ticker_state = state.clone();
    let mut ticker = tokio::spawn(async move { tick_once(&ticker_state).await });
    match tokio::time::timeout(Duration::from_secs(2), &mut ticker).await {
        Err(_timeout) => {}
        Ok(completed) => panic!(
            "ticker must stay blocked on tick_commit_lock while the trial commit is in flight, but completed: {completed:?}"
        ),
    }
    {
        let world = state.world.lock().await;
        assert_eq!(
            world.ticks_processed, initial_ticks,
            "ticker must not advance while an in-flight trial commit owns tick_commit_lock"
        );
    }
    store.release_blocked_save();
    let mutation_response = tokio::time::timeout(Duration::from_secs(5), mutation)
        .await
        .expect("mutation completes")
        .expect("mutation task");
    assert_eq!(
        mutation_response.status,
        StatusCode::OK,
        "{:?}",
        mutation_response.json
    );
    tokio::time::timeout(Duration::from_secs(5), ticker)
        .await
        .expect("ticker completes after trial commit")
        .expect("ticker task");

    let world = state.world.lock().await;
    assert_eq!(
        world.ticks_processed,
        initial_ticks + 2,
        "trial swap must not drop ticks applied after the commit"
    );
    assert!(!world.online_batch_pending());
    assert!(
        world.revision > base_revision + 1,
        "both commit and tick batch revisions must survive"
    );
    let final_revision = world.revision;
    drop(world);
    let perf = state.observability.metrics().tick_perf_metrics();
    assert_eq!(perf.wait_save_lock_ms.count, 2);
    assert!(
        perf.wait_save_lock_ms.max >= 1,
        "ticker wait for tick/commit serialization must be recorded: {perf:?}"
    );
    let flushed = state
        .flush_tick_persist_if_due(now_ms().saturating_add(60_000))
        .await
        .expect("coalesced tick flush is due")
        .expect("coalesced tick flush succeeds");
    assert!(matches!(flushed, PersistOutcome::Saved(revision) if revision == final_revision));
    assert_store_matches_live(&state, &store).await;
}

#[tokio::test]
async fn coalesced_tick_saves_fold_bursts_with_fake_clock() {
    let store = Arc::new(ControlledStore::default());
    let (_app, state) = app_with_store(store.clone(), 302, Some(1500)).await;
    let saves_before = store.save_calls();

    const T0: i64 = 1_000_000;
    for _ in 0..20 {
        request_tick(&state).await;
    }
    assert_eq!(
        store.save_calls(),
        saves_before,
        "tick requests must not save synchronously"
    );
    assert!(state.tick_persist_pending());
    let stats = state.persistence_metrics();
    assert_eq!(stats.tick_persist_requests, 20);
    assert_eq!(stats.tick_persist_coalesced, 19);

    let first = state
        .flush_tick_persist_if_due(T0)
        .await
        .expect("first flush is due")
        .expect("first flush succeeds");
    assert!(matches!(first, PersistOutcome::Saved(_)), "{first:?}");
    assert!(!state.tick_persist_pending());
    assert_eq!(store.save_calls(), saves_before + 1);
    assert_store_matches_live(&state, &store).await;
    let stats = state.persistence_metrics();
    assert_eq!(stats.tick_persist_flushes, 1);
    assert_eq!(stats.save_succeeded, 1);
    assert!(stats.last_serialized_bytes > 0);
    assert!(stats.last_stored_bytes > 0);

    // One more tick: not due until the cadence fence elapses.
    request_tick(&state).await;
    assert!(state.flush_tick_persist_if_due(T0 + 100).await.is_none());
    assert!(state.tick_persist_pending());
    assert_eq!(store.save_calls(), saves_before + 1);

    for _ in 0..5 {
        request_tick(&state).await;
    }
    assert!(state.flush_tick_persist_if_due(T0 + 1499).await.is_none());
    let second = state
        .flush_tick_persist_if_due(T0 + 1500)
        .await
        .expect("cadence fence passed")
        .expect("second flush succeeds");
    assert!(matches!(second, PersistOutcome::Saved(_)), "{second:?}");
    assert_eq!(store.save_calls(), saves_before + 2);
    assert_store_matches_live(&state, &store).await;
    let stats = state.persistence_metrics();
    assert_eq!(stats.tick_persist_requests, 26);
    assert_eq!(stats.tick_persist_coalesced, 24);
    assert_eq!(stats.tick_persist_flushes, 2);
    assert_eq!(stats.save_succeeded, 2);
    assert_eq!(stats.save_failed, 0);
}

#[tokio::test]
async fn failed_coalesced_tick_save_degrades_readiness_and_retries_with_bounded_backoff() {
    let store = Arc::new(ControlledStore::default());
    let (app, state) = app_with_store(store.clone(), 303, Some(1500)).await;
    let ready = send_json(&app, Method::GET, "/api/ready", &[], None).await;
    assert_eq!(ready.status, StatusCode::OK);

    request_tick(&state).await;
    store.fail_next_save();
    let failed = state
        .flush_tick_persist_if_due(1_000_000)
        .await
        .expect("attempt made")
        .expect_err("injected failure surfaces internally");
    assert_eq!(
        ApiError::from(failed).status(),
        StatusCode::INTERNAL_SERVER_ERROR
    );
    assert!(state.tick_persist_pending(), "failed tick save must re-arm");
    let stats = state.persistence_metrics();
    assert_eq!(stats.save_failed, 1, "{stats:?}");
    assert_eq!(stats.save_succeeded, 0, "{stats:?}");
    let stored_after_failure = store.peek().await.expect("baseline snapshot");
    let ready = send_json(&app, Method::GET, "/api/ready", &[], None).await;
    assert_eq!(ready.status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(ready.json["persistence"], "failed");

    assert!(
        state.flush_tick_persist_if_due(1_000_100).await.is_none(),
        "retries must wait for the next cadence"
    );
    // First retry is still at the configured base cadence, but a second
    // consecutive failure doubles the backoff to 2x base (3000 ms).
    store.fail_next_save();
    let second_failure = state
        .flush_tick_persist_if_due(1_001_500)
        .await
        .expect("first retry due")
        .expect_err("injected second failure");
    assert_eq!(
        ApiError::from(second_failure).status(),
        StatusCode::INTERNAL_SERVER_ERROR
    );
    assert!(state.tick_persist_pending());
    assert!(
        state.flush_tick_persist_if_due(1_004_499).await.is_none(),
        "second consecutive failure must wait for doubled backoff (3000 ms)"
    );
    let ready = send_json(&app, Method::GET, "/api/ready", &[], None).await;
    assert_eq!(ready.status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(ready.json["persistence"], "failed");
    let retried = state
        .flush_tick_persist_if_due(1_004_500)
        .await
        .expect("backoff retry due")
        .expect("retry succeeds");
    assert!(matches!(retried, PersistOutcome::Saved(_)), "{retried:?}");
    assert!(!state.tick_persist_pending());
    let stored = assert_store_matches_live(&state, &store).await;
    assert!(stored.revision > stored_after_failure.revision);
    let ready = send_json(&app, Method::GET, "/api/ready", &[], None).await;
    assert_eq!(ready.status, StatusCode::OK);
    assert_eq!(ready.json["persistence"], "ok");
    let stats = state.persistence_metrics();
    assert_eq!(stats.save_failed, 2);
    assert_eq!(stats.save_succeeded, 1);
}

#[tokio::test]
async fn stale_coalesced_tick_save_is_dropped_and_retries_latest_without_degrading_readiness() {
    // `save_lock` makes an in-process stale revision conflict unreachable;
    // this injected conflict covers the defensive guard for an out-of-band or
    // concurrent store writer without relying on single-process scheduling.
    let store = Arc::new(ControlledStore::default());
    let (app, state) = app_with_store(store.clone(), 304, Some(1500)).await;
    let live_revision = state.world.lock().await.revision;
    let newer_stored = live_revision + 50;

    request_tick(&state).await;
    store.conflict_next_save_with(newer_stored);
    let stale = state
        .flush_tick_persist_if_due(1_000_000)
        .await
        .expect("attempt made")
        .expect("stale conflict is handled");
    assert!(
        matches!(
            stale,
            PersistOutcome::Stale {
                stored: Some(stored),
                ..
            } if stored == newer_stored
        ),
        "{stale:?}"
    );
    assert!(state.tick_persist_pending(), "stale tick save re-arms");
    let stats = state.persistence_metrics();
    assert_eq!(stats.save_skipped_stale, 1, "{stats:?}");
    assert_eq!(stats.save_failed, 0, "{stats:?}");
    let ready = send_json(&app, Method::GET, "/api/ready", &[], None).await;
    assert_eq!(ready.status, StatusCode::OK);
    assert_eq!(ready.json["persistence"], "ok");

    let retried = state
        .flush_tick_persist_if_due(1_001_500)
        .await
        .expect("retry due")
        .expect("retry succeeds");
    assert!(
        matches!(retried, PersistOutcome::Saved(rev) if rev == newer_stored + 1),
        "{retried:?}"
    );
    let stored = assert_store_matches_live(&state, &store).await;
    assert_eq!(stored.revision, newer_stored + 1);
    let stats = state.persistence_metrics();
    assert_eq!(stats.save_skipped_stale, 1);
    assert_eq!(stats.save_failed, 0);
    assert_eq!(stats.save_succeeded, 1);
}

#[tokio::test]
async fn stale_coalesced_tick_serialized_off_save_lock_is_dropped_for_newer_commit() {
    let store = Arc::new(ControlledStore::default());
    // A non-empty journal at bootstrap leaves the cached fingerprint unknown
    // while the saved marker still matches the world. That forces the tick
    // snapshot through preparation (using a volatile revision bump) even
    // though the world itself has not changed yet.
    store.set_journal_len(1);
    let (_app, state) = app_with_store(store.clone(), 316, Some(1500)).await;
    let baseline_revision = state.world.lock().await.revision;
    let saves_before = store.save_calls();

    state.request_tick_persist();
    store.block_next_journal_len();
    let flush = {
        let state = state.clone();
        tokio::spawn(async move { state.flush_tick_persist_if_due(1_000_000).await })
    };
    store.wait_for_blocked_journal_len().await;

    // The tick capture already happened and released `save_lock`; newer
    // commits must be able to persist while tick encoding is still gated.
    let first = tokio::time::timeout(
        Duration::from_secs(5),
        state.commit_mutation(|world| {
            world.world_time_ms = world.world_time_ms.saturating_add(11);
            world.last_clock_real_ms = world.last_clock_real_ms.saturating_add(11);
            world.revision = world.revision.saturating_add(1);
            Ok(())
        }),
    )
    .await
    .expect("concurrent commit must not wait for tick serialization")
    .expect("first concurrent commit persists");
    assert_eq!(first.1, baseline_revision + 1);

    let second = tokio::time::timeout(
        Duration::from_secs(5),
        state.commit_mutation(|world| {
            world.world_time_ms = world.world_time_ms.saturating_add(17);
            world.last_clock_real_ms = world.last_clock_real_ms.saturating_add(17);
            world.revision = world.revision.saturating_add(1);
            Ok(())
        }),
    )
    .await
    .expect("second concurrent commit must not wait for tick serialization")
    .expect("second concurrent commit persists");
    let mutation_revision = second.1;
    let mutation_world_time = second.2;
    assert_eq!(mutation_revision, baseline_revision + 2);
    assert_eq!(store.save_calls(), saves_before + 2);

    store.release_blocked_journal_len();
    let outcome = tokio::time::timeout(Duration::from_secs(5), flush)
        .await
        .expect("tick flush completes")
        .expect("tick task")
        .expect("tick flush due")
        .expect("stale tick is handled");
    assert!(
        matches!(
            outcome,
            PersistOutcome::Stale {
                attempted,
                stored: Some(stored),
            } if attempted == baseline_revision + 1 && stored == mutation_revision
        ),
        "{outcome:?}"
    );
    assert!(
        state.tick_persist_pending(),
        "stale off-lock tick snapshot must re-arm pending"
    );
    assert_eq!(
        store.save_calls(),
        saves_before + 2,
        "stale tick must be dropped before attempting a store write"
    );
    let stored = assert_store_matches_live(&state, &store).await;
    assert_eq!(stored.revision, mutation_revision);
    assert_eq!(
        stored.decoded_value().expect("decode stored snapshot")["world_time_ms"],
        json!(mutation_world_time)
    );
    let stats = state.persistence_metrics();
    assert_eq!(stats.save_skipped_stale, 1, "{stats:?}");
    assert_eq!(stats.save_failed, 0, "{stats:?}");

    // The re-armed pending flag lets the next cadence observe the already
    // persisted newer world without another store write.
    store.set_journal_len(0);
    let retried = state
        .flush_tick_persist_if_due(1_001_500)
        .await
        .expect("retry due")
        .expect("retry succeeds");
    assert!(
        matches!(retried, PersistOutcome::Unchanged(rev) if rev == mutation_revision),
        "{retried:?}"
    );
    assert!(!state.tick_persist_pending());
    assert_eq!(store.save_calls(), saves_before + 2);
    assert_store_matches_live(&state, &store).await;
}

#[tokio::test]
async fn stale_coalesced_tick_off_lock_cannot_overwrite_operator_reset() {
    let store = Arc::new(ControlledStore::default());
    // Pending journal rows at bootstrap keep the tick on the prepare path;
    // gating journal_len holds it after capture with `save_lock` released.
    store.set_journal_len(1);
    let (_app, state) = app_with_store(store.clone(), 318, Some(1500)).await;
    let baseline_revision = state.world.lock().await.revision;
    let saves_before = store.save_calls();
    let replaces_before = store.replace_calls();

    state.request_tick_persist();
    store.block_next_journal_len();
    let flush = {
        let state = state.clone();
        tokio::spawn(async move { state.flush_tick_persist_if_due(1_000_000).await })
    };
    store.wait_for_blocked_journal_len().await;

    // Operator reset replaces the store while the tick snapshot is still
    // being prepared off-lock. The stale tick's bumped revision must not
    // resurrect the old world over the fresh reset row.
    let fresh_seed = 9_318;
    let fresh_world = initialize_new_world(
        &state.catalog,
        &state.content,
        &state.config,
        fresh_seed,
        now_ms(),
    )
    .expect("fresh reset world");
    let fresh_revision = fresh_world.revision;
    let reset_revision =
        tokio::time::timeout(Duration::from_secs(5), state.replace_world(fresh_world))
            .await
            .expect("operator reset must not wait for tick serialization")
            .expect("reset succeeds");
    assert_eq!(reset_revision, fresh_revision);
    assert!(
        baseline_revision + 1 > reset_revision,
        "stale tick revision {} must exceed reset revision {reset_revision} to exercise the guard",
        baseline_revision + 1
    );
    assert_eq!(store.replace_calls(), replaces_before + 1);
    assert_eq!(store.save_calls(), saves_before);

    store.release_blocked_journal_len();
    let outcome = tokio::time::timeout(Duration::from_secs(5), flush)
        .await
        .expect("tick flush completes")
        .expect("tick task")
        .expect("tick flush due")
        .expect("stale tick is handled");
    assert!(
        matches!(
            outcome,
            PersistOutcome::Stale {
                attempted,
                stored: Some(stored),
            } if attempted == baseline_revision + 1 && stored == reset_revision
        ),
        "{outcome:?}"
    );
    assert!(
        state.tick_persist_pending(),
        "stale off-lock tick snapshot must re-arm pending after reset"
    );
    assert_eq!(
        store.save_calls(),
        saves_before,
        "stale tick must not write after operator reset"
    );
    let stored = assert_store_matches_live(&state, &store).await;
    assert_eq!(stored.revision, reset_revision);
    assert_eq!(state.world.lock().await.seed, fresh_seed);
    let stats = state.persistence_metrics();
    assert_eq!(stats.save_skipped_stale, 1, "{stats:?}");
    assert_eq!(stats.save_failed, 0, "{stats:?}");

    store.set_journal_len(0);
    let retried = state
        .flush_tick_persist_if_due(1_001_500)
        .await
        .expect("retry due")
        .expect("retry succeeds");
    assert!(
        matches!(retried, PersistOutcome::Unchanged(rev) if rev == reset_revision),
        "{retried:?}"
    );
    assert!(!state.tick_persist_pending());
    assert_eq!(store.save_calls(), saves_before);
    assert_store_matches_live(&state, &store).await;
}

#[tokio::test]
async fn stale_coalesced_tick_off_lock_cannot_revert_same_revision_checkpoint() {
    let store = Arc::new(ControlledStore::default());
    store.set_journal_len(1);
    let (_app, state) = app_with_store(store.clone(), 319, Some(1500)).await;
    let baseline_revision = state.world.lock().await.revision;
    let saves_before = store.save_calls();
    let checkpoints_before = store.checkpoint_calls();

    state.request_tick_persist();
    store.block_next_journal_len();
    let flush = {
        let state = state.clone();
        tokio::spawn(async move { state.flush_tick_persist_if_due(1_000_000).await })
    };
    store.wait_for_blocked_journal_len().await;

    // A revision-neutral catch-up checkpoint persists newer same-revision
    // content while the stale tick snapshot is off-lock. The tick's volatile
    // bump to R+1 must not overwrite the checkpoint content at R.
    let checkpoint_time = {
        let _save_guard = state.save_lock.lock().await;
        let mut world = state.world.lock().await;
        world.world_time_ms = world.world_time_ms.saturating_add(1_234);
        world.last_clock_real_ms = world.last_clock_real_ms.saturating_add(1_234);
        world.world_time_ms
    };
    let checkpoint_revision =
        tokio::time::timeout(Duration::from_secs(5), state.persist_checkpoint())
            .await
            .expect("checkpoint must not wait for tick serialization")
            .expect("checkpoint persists");
    assert_eq!(checkpoint_revision, baseline_revision);
    assert_eq!(store.checkpoint_calls(), checkpoints_before + 1);
    assert_eq!(store.save_calls(), saves_before);
    let checkpoint_stored = store.peek().await.expect("checkpoint stored");
    assert_eq!(checkpoint_stored.revision, baseline_revision);
    assert_eq!(
        checkpoint_stored
            .decoded_value()
            .expect("decode checkpoint")["world_time_ms"],
        json!(checkpoint_time)
    );

    store.release_blocked_journal_len();
    let outcome = tokio::time::timeout(Duration::from_secs(5), flush)
        .await
        .expect("tick flush completes")
        .expect("tick task")
        .expect("tick flush due")
        .expect("stale tick is handled");
    assert!(
        matches!(
            outcome,
            PersistOutcome::Stale {
                attempted,
                stored: Some(stored),
            } if attempted == baseline_revision + 1 && stored == baseline_revision
        ),
        "{outcome:?}"
    );
    assert!(
        state.tick_persist_pending(),
        "stale off-lock tick snapshot must re-arm pending after checkpoint"
    );
    assert_eq!(
        store.save_calls(),
        saves_before,
        "stale tick must not overwrite the same-revision checkpoint"
    );
    assert_eq!(store.checkpoint_calls(), checkpoints_before + 1);
    let stored = assert_store_matches_live(&state, &store).await;
    assert_eq!(stored.revision, baseline_revision);
    assert_eq!(
        stored.decoded_value().expect("decode stored snapshot")["world_time_ms"],
        json!(checkpoint_time)
    );
    let stats = state.persistence_metrics();
    assert_eq!(stats.save_skipped_stale, 1, "{stats:?}");
    assert_eq!(stats.save_failed, 0, "{stats:?}");

    store.set_journal_len(0);
    let retried = state
        .flush_tick_persist_if_due(1_001_500)
        .await
        .expect("retry due")
        .expect("retry succeeds");
    assert!(
        matches!(retried, PersistOutcome::Unchanged(rev) if rev == baseline_revision),
        "{retried:?}"
    );
    assert!(!state.tick_persist_pending());
    assert_eq!(store.save_calls(), saves_before);
    assert_store_matches_live(&state, &store).await;
}

#[tokio::test]
async fn stale_coalesced_tick_prepared_none_does_not_overwrite_checkpoint_marker() {
    let store = Arc::new(ControlledStore::default());
    // Bootstrap without pending journal leaves the fingerprint cached so the
    // gated tick prepares to `prepared == None` for the old world.
    let (_app, state) = app_with_store(store.clone(), 320, Some(1500)).await;
    let baseline_revision = state.world.lock().await.revision;
    let saves_before = store.save_calls();
    let checkpoints_before = store.checkpoint_calls();

    // Simulate pending journal rows after bootstrap so the tick bypasses the
    // early unchanged shortcut and reaches the preparation path.
    store.set_journal_len(1);
    state.request_tick_persist();
    store.block_next_journal_len();
    let flush = {
        let state = state.clone();
        tokio::spawn(async move { state.flush_tick_persist_if_due(1_000_000).await })
    };
    store.wait_for_blocked_journal_len().await;

    let checkpoint_time = {
        let _save_guard = state.save_lock.lock().await;
        let mut world = state.world.lock().await;
        world.world_time_ms = world.world_time_ms.saturating_add(4_321);
        world.last_clock_real_ms = world.last_clock_real_ms.saturating_add(4_321);
        world.world_time_ms
    };
    let checkpoint_revision =
        tokio::time::timeout(Duration::from_secs(5), state.persist_checkpoint())
            .await
            .expect("checkpoint must not wait for tick serialization")
            .expect("checkpoint persists");
    assert_eq!(checkpoint_revision, baseline_revision);
    assert_eq!(store.checkpoint_calls(), checkpoints_before + 1);
    assert_eq!(store.save_calls(), saves_before);

    store.release_blocked_journal_len();
    let outcome = tokio::time::timeout(Duration::from_secs(5), flush)
        .await
        .expect("tick flush completes")
        .expect("tick task")
        .expect("tick flush due")
        .expect("stale tick is handled");
    assert!(
        matches!(
            outcome,
            PersistOutcome::Stale {
                attempted,
                stored: Some(stored),
            } if attempted == baseline_revision && stored == baseline_revision
        ),
        "{outcome:?}"
    );
    assert!(state.tick_persist_pending());
    assert_eq!(store.save_calls(), saves_before);
    assert_eq!(store.checkpoint_calls(), checkpoints_before + 1);
    let saved_marker = state
        .last_saved_marker
        .lock()
        .expect("saved marker lock")
        .clone();
    let live_marker = state.world.lock().await.persistence_marker();
    assert_eq!(
        saved_marker,
        Some(live_marker),
        "prepared=None stale tick must not restore the old saved marker"
    );
    let stored = assert_store_matches_live(&state, &store).await;
    assert_eq!(stored.revision, baseline_revision);
    assert_eq!(
        stored.decoded_value().expect("decode stored snapshot")["world_time_ms"],
        json!(checkpoint_time)
    );
    let stats = state.persistence_metrics();
    assert_eq!(stats.save_skipped_stale, 1, "{stats:?}");
    assert_eq!(stats.save_failed, 0, "{stats:?}");

    store.set_journal_len(0);
    let retried = state
        .flush_tick_persist_if_due(1_001_500)
        .await
        .expect("retry due")
        .expect("retry succeeds");
    assert!(
        matches!(retried, PersistOutcome::Unchanged(rev) if rev == baseline_revision),
        "{retried:?}"
    );
    assert!(!state.tick_persist_pending());
    assert_eq!(store.save_calls(), saves_before);
    assert_store_matches_live(&state, &store).await;
}
