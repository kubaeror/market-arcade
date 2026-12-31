use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;

use axum::http::{Method, StatusCode};
use engine::world::initialize_new_world;
use futures_util::future::join_all;
use serde_json::{Value, json};
use server::error::ApiError;
use server::state::{PersistOutcome, now_ms};

use super::support::*;
use crate::common::{create_profile, select_profile, send_json};

#[tokio::test]
async fn mutation_after_pending_tick_persists_and_tick_flush_does_not_overwrite() {
    let store = Arc::new(ControlledStore::default());
    let (app, state) = app_with_store(store.clone(), 305, Some(1500)).await;
    let alice = create_profile(&app, "Mutation Wins", "standard").await;
    let (cookie, _) = select_profile(&app, &alice, true).await;

    request_tick(&state).await;
    let saves_before = store.save_calls();
    let response = journal_put(&app, &cookie, "mutation-wins-tape", "mutation note").await;
    assert_eq!(response.status, StatusCode::OK, "{:?}", response.json);
    let mutation_revision = response.json["revision"].as_u64().expect("revision");
    assert_eq!(state.world.lock().await.revision, mutation_revision);
    assert_eq!(store.save_calls(), saves_before + 1);
    let stored = assert_store_matches_live(&state, &store).await;
    assert_eq!(stored.revision, mutation_revision);

    // The still-pending tick request folds into the newer persisted state and
    // must not overwrite it or issue another store write.
    let tick_outcome = state
        .flush_tick_persist_if_due(1_000_000)
        .await
        .expect("pending tick considered")
        .expect("tick flush returns outcome");
    assert!(
        matches!(tick_outcome, PersistOutcome::Unchanged(rev) if rev == mutation_revision),
        "{tick_outcome:?}"
    );
    assert_eq!(store.save_calls(), saves_before + 1);
    let stored_after = assert_store_matches_live(&state, &store).await;
    assert_eq!(stored_after.revision, mutation_revision);
    assert_eq!(
        stored_after
            .decoded_value()
            .expect("decode stored snapshot")["trade_journal"]["profiles"][alice.as_str()]["mutation-wins-tape"]
            ["note"],
        json!("mutation note")
    );
    assert!(state.persistence_metrics().save_skipped_unchanged >= 1);
}

#[tokio::test]
async fn mutation_during_inflight_tick_save_persists_newer_revision() {
    let store = Arc::new(ControlledStore::default());
    let (app, state) = app_with_store(store.clone(), 306, Some(1500)).await;
    let alice = create_profile(&app, "Inflight Mutation", "standard").await;
    let (cookie, _) = select_profile(&app, &alice, true).await;

    request_tick(&state).await;
    store.block_next_save();
    let flush = {
        let state = state.clone();
        tokio::spawn(async move { state.flush_tick_persist_if_due(2_000_000).await })
    };
    store.wait_for_blocked_save().await;
    let mutation_app = app.clone();
    let mutation = tokio::spawn(async move {
        journal_put(&mutation_app, &cookie, "inflight-tape", "after tick").await
    });
    tokio::time::sleep(Duration::from_millis(25)).await;
    store.release_blocked_save();

    let tick_outcome = tokio::time::timeout(Duration::from_secs(5), flush)
        .await
        .expect("tick flush completes")
        .expect("tick task")
        .expect("flush due")
        .expect("tick save succeeds");
    let tick_revision = match tick_outcome {
        PersistOutcome::Saved(rev) => rev,
        other => panic!("expected saved tick snapshot, got {other:?}"),
    };
    let response = tokio::time::timeout(Duration::from_secs(5), mutation)
        .await
        .expect("mutation completes")
        .expect("mutation task");
    assert_eq!(response.status, StatusCode::OK, "{:?}", response.json);
    let mutation_revision = response.json["revision"].as_u64().expect("revision");
    assert!(
        mutation_revision > tick_revision,
        "mutation revision {mutation_revision} must follow tick revision {tick_revision}"
    );
    let stored = assert_store_matches_live(&state, &store).await;
    assert_eq!(stored.revision, mutation_revision);
    assert_eq!(
        stored.decoded_value().expect("decode stored snapshot")["trade_journal"]["profiles"]
            [alice.as_str()]["inflight-tape"]["note"],
        json!("after tick")
    );
    assert_eq!(
        store.max_concurrent_saves.load(Ordering::SeqCst),
        1,
        "tick save and mutation save must not overlap"
    );
    let ready = send_json(&app, Method::GET, "/api/ready", &[], None).await;
    assert_eq!(ready.status, StatusCode::OK);
}

#[tokio::test]
async fn shutdown_drains_inflight_save_and_final_persist_writes_latest_once() {
    let store = Arc::new(ControlledStore::default());
    let (_app, state) = app_with_store(store.clone(), 307, Some(1)).await;

    request_tick(&state).await;
    store.block_next_save();
    state.start_tick_persist_worker();
    store.wait_for_blocked_save().await;
    let saves_at_block = store.save_calls();

    let shutdown = {
        let state = state.clone();
        tokio::spawn(async move { state.shutdown_persistence().await })
    };
    tokio::time::sleep(Duration::from_millis(20)).await;
    store.release_blocked_save();
    tokio::time::timeout(Duration::from_secs(5), shutdown)
        .await
        .expect("shutdown drain completes")
        .expect("shutdown task");
    assert_eq!(
        store.save_calls(),
        saves_at_block,
        "draining must not start another tick save"
    );

    let final_revision = state.persist_world().await.expect("final persist");
    let stored = assert_store_matches_live(&state, &store).await;
    assert_eq!(stored.revision, final_revision);
    assert_eq!(
        store.save_calls(),
        saves_at_block,
        "in-flight tick save already persisted the latest world; final save is a no-op"
    );
    let stats = state.persistence_metrics();
    assert_eq!(stats.save_succeeded, 1, "{stats:?}");
    assert_eq!(stats.save_skipped_unchanged, 1, "{stats:?}");

    // Without a running worker, pending tick state is written by the final
    // persistence exactly once.
    let store2 = Arc::new(ControlledStore::default());
    let (_app2, state2) = app_with_store(store2.clone(), 308, Some(60_000)).await;
    request_tick(&state2).await;
    state2.shutdown_persistence().await;
    let saves_before = store2.save_calls();
    let revision = state2.persist_world().await.expect("final persist");
    assert_eq!(store2.save_calls(), saves_before + 1);
    let stored2 = assert_store_matches_live(&state2, &store2).await;
    assert_eq!(stored2.revision, revision);
}

#[tokio::test]
async fn snapshot_parity_size_bound_and_stats_bytes() {
    let store = Arc::new(ControlledStore::default());
    let (app, state) = app_with_store(store.clone(), 309, None).await;
    let alice = create_profile(&app, "Parity Alice", "standard").await;
    let (cookie, _) = select_profile(&app, &alice, true).await;
    let response = journal_put(&app, &cookie, "parity-tape", "parity note").await;
    assert_eq!(response.status, StatusCode::OK, "{:?}", response.json);

    let stored = assert_store_matches_live(&state, &store).await;
    let encoded = &stored.state;
    assert!(
        encoded.len() < 32 * 1024 * 1024,
        "compressed snapshot must stay under 32 MB (got {} bytes)",
        encoded.len()
    );
    let stats = state.persistence_metrics();
    assert_eq!(stats.last_serialized_bytes, stored.uncompressed_bytes);
    assert_eq!(
        stats.last_stored_bytes,
        u64::try_from(encoded.len()).expect("length fits")
    );
    assert!(stats.last_world_lock_hold_ms <= stats.max_world_lock_hold_ms);
    assert_eq!(
        stored.decoded_value().expect("decode stored snapshot")["trade_journal"]["profiles"]
            [alice.as_str()]["parity-tape"]["note"],
        json!("parity note")
    );
}

#[tokio::test]
async fn concurrent_requests_ticks_and_flushes_keep_snapshot_consistent() {
    let store = Arc::new(ControlledStore::default());
    let (app, state) = app_with_store(store.clone(), 310, Some(1500)).await;
    let alice = create_profile(&app, "Stress Alice", "standard").await;
    let (cookie, _) = select_profile(&app, &alice, true).await;

    let mutation_futs = (0..4).map(|index| {
        let app = app.clone();
        let cookie = cookie.clone();
        async move {
            let tape_id = format!("stress-tape-{index}");
            let note = format!("stress note {index}");
            let response = journal_put(&app, &cookie, &tape_id, &note).await;
            assert_eq!(response.status, StatusCode::OK, "{:?}", response.json);
            response
        }
    });
    let read_futs = (0..6).map(|_| {
        let app = app.clone();
        async move {
            let response = send_json(&app, Method::GET, "/api/world/status", &[], None).await;
            assert_eq!(response.status, StatusCode::OK, "{:?}", response.json);
        }
    });
    let tick_fut = async {
        let mut now = 3_000_000_i64;
        for _ in 0..4 {
            request_tick(&state).await;
            let _ = state.flush_tick_persist_if_due(now).await;
            now += 1500;
            tokio::task::yield_now().await;
        }
    };
    let (mutations, reads, ()) =
        tokio::join!(join_all(mutation_futs), join_all(read_futs), tick_fut);
    let mut revisions: Vec<u64> = mutations
        .iter()
        .map(|response| response.json["revision"].as_u64().expect("revision"))
        .collect();
    revisions.sort_unstable();
    revisions.dedup();
    assert_eq!(
        revisions.len(),
        4,
        "concurrent mutations need distinct revisions"
    );
    let _ = reads;

    let final_revision = state.persist_world().await.expect("final persist");
    let stored = assert_store_matches_live(&state, &store).await;
    assert_eq!(stored.revision, final_revision);
    let stored_value = stored.decoded_value().expect("decode stored snapshot");
    for index in 0..4 {
        assert_eq!(
            stored_value["trade_journal"]["profiles"][alice.as_str()]
                [format!("stress-tape-{index}")]["note"],
            Value::from(format!("stress note {index}"))
        );
    }
    assert_eq!(
        store.max_concurrent_saves.load(Ordering::SeqCst),
        1,
        "store saves must be single-flight"
    );
    let stats = state.persistence_metrics();
    assert_eq!(stats.save_failed, 0, "{stats:?}");
    assert_eq!(stats.save_skipped_stale, 0, "{stats:?}");
    assert_eq!(
        stats.save_attempted,
        stats.save_succeeded + stats.save_skipped_stale,
        "{stats:?}"
    );
    let ready = send_json(&app, Method::GET, "/api/ready", &[], None).await;
    assert_eq!(ready.status, StatusCode::OK);
    assert_eq!(ready.json["persistence"], "ok");
}

#[tokio::test]
async fn failed_mutation_still_rolls_back_while_tick_save_is_pending() {
    let store = Arc::new(ControlledStore::default());
    let (app, state) = app_with_store(store.clone(), 311, Some(1500)).await;
    let alice = create_profile(&app, "Rollback Alice", "standard").await;
    let (cookie, _) = select_profile(&app, &alice, true).await;

    request_tick(&state).await;
    let world_before = state.world.lock().await.clone();
    let stored_before = store.peek().await.expect("stored before");
    store.fail_next_save();
    let failed = journal_put(&app, &cookie, "rollback-tape", "must not stick").await;
    assert_eq!(failed.status, StatusCode::INTERNAL_SERVER_ERROR);
    assert_eq!(failed.json["error"]["code"], "internal_error");
    assert_eq!(
        *state.world.lock().await,
        world_before,
        "failed mutation must roll back even with a coalesced tick save pending"
    );
    let stored_after_failure = store.peek().await.expect("stored after failure");
    assert_eq!(stored_after_failure.revision, stored_before.revision);
    assert_eq!(stored_after_failure.state, stored_before.state);
    let ready = send_json(&app, Method::GET, "/api/ready", &[], None).await;
    assert_eq!(ready.status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(ready.json["persistence"], "failed");

    // The pending tick save still retries on cadence, persists the rolled-back
    // world and clears the readiness marker.
    let outcome = state
        .flush_tick_persist_if_due(1_500_000)
        .await
        .expect("pending tick flush due")
        .expect("tick flush succeeds");
    assert!(matches!(outcome, PersistOutcome::Saved(_)), "{outcome:?}");
    let stored = assert_store_matches_live(&state, &store).await;
    assert!(stored.revision > stored_before.revision);
    assert_eq!(
        stored.decoded_value().expect("decode stored snapshot")["trade_journal"]["profiles"]
            [alice.as_str()],
        Value::Null
    );
    let ready = send_json(&app, Method::GET, "/api/ready", &[], None).await;
    assert_eq!(ready.status, StatusCode::OK);
    assert_eq!(ready.json["persistence"], "ok");
}

#[tokio::test]
async fn reset_and_newer_save_attempts_keep_readiness_ordered() {
    let store = Arc::new(ControlledStore::default());
    let (app, state) = app_with_store(store.clone(), 312, Some(1500)).await;
    let reset_world =
        initialize_new_world(&state.catalog, &state.content, &state.config, 912, now_ms())
            .expect("fresh reset world");
    let replaces_before = store.replace_calls();

    // Case (a): a reset succeeds while holding save_lock, then a queued newer
    // save fails. The failure must remain visible (no stale failure clear).
    store.block_next_replace();
    let reset_state = state.clone();
    let reset_world_a = reset_world.clone();
    let reset = tokio::spawn(async move { reset_state.replace_world(reset_world_a).await });
    store.wait_for_blocked_replace().await;
    store.fail_next_save();
    let queued_state = state.clone();
    let queued_fail = tokio::spawn(async move {
        {
            let _save_guard = queued_state.save_lock.lock().await;
            let mut world = queued_state.world.lock().await;
            world.revision = world.revision.saturating_add(1);
            world.world_time_ms = world.world_time_ms.saturating_add(1);
            world.last_clock_real_ms = world.last_clock_real_ms.saturating_add(1);
        }
        queued_state.persist_world().await
    });
    tokio::task::yield_now().await;
    store.release_blocked_replace();
    let reset_revision = tokio::time::timeout(Duration::from_secs(5), reset)
        .await
        .expect("reset completes")
        .expect("reset task")
        .expect("reset succeeds");
    let failed = tokio::time::timeout(Duration::from_secs(5), queued_fail)
        .await
        .expect("queued save completes")
        .expect("queued save task")
        .expect_err("injected queued save failure");
    assert_eq!(
        ApiError::from(failed).status(),
        StatusCode::INTERNAL_SERVER_ERROR
    );
    let ready = send_json(&app, Method::GET, "/api/ready", &[], None).await;
    assert_eq!(
        ready.status,
        StatusCode::SERVICE_UNAVAILABLE,
        "the later failing save must not be cleared by the earlier reset"
    );
    assert_eq!(ready.json["persistence"], "failed");
    let stored = store.peek().await.expect("reset snapshot remains stored");
    assert_eq!(stored.revision, reset_revision);

    // Case (b): a reset fails, then a queued newer save succeeds. The reset
    // failure marker must not be applied after that successful save.
    store.block_next_replace();
    store.fail_next_replace();
    let reset_state_b = state.clone();
    let reset_world_b = reset_world;
    let reset_b = tokio::spawn(async move { reset_state_b.replace_world(reset_world_b).await });
    store.wait_for_blocked_replace().await;
    let queued_state_b = state.clone();
    let queued_ok = tokio::spawn(async move {
        {
            let _save_guard = queued_state_b.save_lock.lock().await;
            let mut world = queued_state_b.world.lock().await;
            world.revision = world.revision.saturating_add(1);
            world.world_time_ms = world.world_time_ms.saturating_add(1);
            world.last_clock_real_ms = world.last_clock_real_ms.saturating_add(1);
        }
        queued_state_b.persist_world().await
    });
    tokio::task::yield_now().await;
    store.release_blocked_replace();
    let reset_err = tokio::time::timeout(Duration::from_secs(5), reset_b)
        .await
        .expect("failed reset completes")
        .expect("failed reset task")
        .expect_err("injected replace failure");
    assert_eq!(reset_err.status(), StatusCode::INTERNAL_SERVER_ERROR);
    let saved_revision = tokio::time::timeout(Duration::from_secs(5), queued_ok)
        .await
        .expect("queued save completes")
        .expect("queued save task")
        .expect("queued save succeeds after failed reset");
    let ready = send_json(&app, Method::GET, "/api/ready", &[], None).await;
    assert_eq!(
        ready.status,
        StatusCode::OK,
        "a later successful save must clear readiness after a failed reset"
    );
    assert_eq!(ready.json["persistence"], "ok");
    let stored = assert_store_matches_live(&state, &store).await;
    assert_eq!(stored.revision, saved_revision);

    // Case (c): a stand-alone failed reset marks readiness failed while the
    // failed marker is updated inside the save-lock critical section.
    store.fail_next_replace();
    let failed_reset = state
        .replace_world(
            initialize_new_world(&state.catalog, &state.content, &state.config, 913, now_ms())
                .expect("another fresh reset world"),
        )
        .await
        .expect_err("injected standalone replace failure");
    assert_eq!(failed_reset.status(), StatusCode::INTERNAL_SERVER_ERROR);
    let ready = send_json(&app, Method::GET, "/api/ready", &[], None).await;
    assert_eq!(ready.status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(ready.json["persistence"], "failed");
    assert_eq!(store.replace_calls(), replaces_before + 3);
}

#[tokio::test]
async fn live_worker_coalesces_requests_and_shutdown_flushes_latest_once() {
    let store = Arc::new(ControlledStore::default());
    let (_app, state) = app_with_store(store.clone(), 313, Some(300)).await;
    let baseline = store.save_calls();
    assert!(state.start_tick_persist_worker());
    assert!(
        !state.start_tick_persist_worker(),
        "duplicate start is a no-op"
    );

    // First tick flushes immediately (no prior attempt), then a burst inside
    // the cadence window coalesces into exactly one additional save of the
    // latest world.
    request_tick(&state).await;
    wait_for_save_count(&store, baseline + 1).await;
    let before_burst = store.save_calls();
    for _ in 0..5 {
        request_tick(&state).await;
    }
    assert_eq!(
        store.save_calls(),
        before_burst,
        "burst inside the cadence window must not save synchronously"
    );
    assert!(state.tick_persist_pending());
    wait_for_save_count(&store, before_burst + 1).await;
    tokio::time::sleep(Duration::from_millis(350)).await;
    assert_eq!(
        store.save_calls(),
        before_burst + 1,
        "the live worker must coalesce the burst into one save"
    );
    let stats = state.persistence_metrics();
    assert!(stats.tick_persist_coalesced >= 4, "{stats:?}");
    assert_eq!(state.persistence_metrics().save_failed, 0);
    assert_eq!(store.max_concurrent_saves.load(Ordering::SeqCst), 1);
    assert_store_matches_live(&state, &store).await;

    state.shutdown_persistence().await;
    let revision = state.persist_world().await.expect("final persist");
    assert_eq!(
        store.save_calls(),
        before_burst + 1,
        "drained live worker already saved the latest world"
    );
    assert_eq!(
        store.peek().await.expect("stored snapshot").revision,
        revision
    );
    assert!(
        !state.start_tick_persist_worker(),
        "shutdown is terminal for the worker"
    );

    // Pending tick state at shutdown stays dirty for the final save, which
    // writes the latest coherent world exactly once even with a long cadence.
    let store2 = Arc::new(ControlledStore::default());
    let (_app2, state2) = app_with_store(store2.clone(), 314, Some(60_000)).await;
    let baseline2 = store2.save_calls();
    assert!(state2.start_tick_persist_worker());
    request_tick(&state2).await;
    wait_for_save_count(&store2, baseline2 + 1).await;
    request_tick(&state2).await;
    assert!(state2.tick_persist_pending());
    tokio::time::timeout(Duration::from_millis(500), state2.shutdown_persistence())
        .await
        .expect("shutdown must not wait out the long tick cadence");
    assert!(
        state2.tick_persist_pending(),
        "pending tick state is left for the final persistence call"
    );
    assert!(!state2.start_tick_persist_worker());
    let final_revision = state2.persist_world().await.expect("final persist");
    assert_eq!(store2.save_calls(), baseline2 + 2);
    let stored2 = assert_store_matches_live(&state2, &store2).await;
    assert_eq!(stored2.revision, final_revision);
}

#[tokio::test]
async fn idempotent_volatile_edge_reuses_prepared_snapshot_and_persists_cache_once() {
    let store = Arc::new(ControlledStore::default());
    let (_app, state) = app_with_store(store.clone(), 315, Some(1500)).await;
    let baseline = store.peek().await.expect("baseline snapshot");
    let saves_before = store.save_calls();

    let commit = state
        .commit_idempotent_mutation(
            "p_volatile",
            "scope",
            Some("edge-key"),
            123,
            StatusCode::OK,
            |_world| Ok(()),
            |world| {
                world.world_time_ms = world.world_time_ms.saturating_add(1);
                Ok(())
            },
            |(), revision, world_time_ms| {
                Ok(json!({
                    "revision": revision,
                    "world_time_ms": world_time_ms,
                }))
            },
        )
        .await
        .expect("volatile-only idempotent commit");
    assert!(!commit.replayed);
    assert_eq!(commit.revision, baseline.revision + 1);
    assert_eq!(store.save_calls(), saves_before + 1);
    let stats = state.persistence_metrics();
    assert_eq!(stats.save_attempted, 1, "{stats:?}");
    assert_eq!(stats.save_succeeded, 1, "{stats:?}");
    assert_eq!(stats.save_failed, 0, "{stats:?}");
    let stored = assert_store_matches_live(&state, &store).await;
    assert_eq!(stored.revision, commit.revision);
    let stored_value = stored.decoded_value().expect("decode stored snapshot");
    assert_eq!(stored_value["world_time_ms"], json!(commit.world_time_ms));
    assert_eq!(
        stored_value["idempotency"]["entries"]
            .as_object()
            .map(serde_json::Map::len),
        Some(1),
        "patched snapshot must include the cached idempotency entry"
    );

    let replay = state
        .commit_idempotent_mutation(
            "p_volatile",
            "scope",
            Some("edge-key"),
            123,
            StatusCode::OK,
            |_world| Ok(()),
            |world| {
                world.world_time_ms = world.world_time_ms.saturating_add(1);
                Ok(())
            },
            |(), revision, world_time_ms| {
                Ok(json!({
                    "revision": revision,
                    "world_time_ms": world_time_ms,
                }))
            },
        )
        .await
        .expect("replay");
    assert!(replay.replayed);
    assert_eq!(replay.body, commit.body);
    assert_eq!(replay.revision, commit.revision);
    assert_eq!(store.save_calls(), saves_before + 1);
}

#[tokio::test]
async fn cancelled_mutation_after_store_save_heals_on_next_save() {
    let store = Arc::new(ControlledStore::default());
    let (app, state) = app_with_store(store.clone(), 317, Some(1500)).await;
    let alice = create_profile(&app, "Cancel Alice", "standard").await;
    let (cookie, _) = select_profile(&app, &alice, true).await;
    let baseline_rev = state.world.lock().await.revision;
    let succeeded_before = state.persistence_metrics().save_succeeded;

    // Let the mutation commit its store write while the test holds the world
    // mutex, so the task is cancelled while awaiting the post-save swap.
    store.block_next_save();
    let mutation_app = app.clone();
    let mutation_cookie = cookie.clone();
    let mutation = tokio::spawn(async move {
        journal_put(&mutation_app, &mutation_cookie, "cancel-tape", "cancelled").await
    });
    store.wait_for_blocked_save().await;
    let world_guard = state.world.lock().await;
    store.release_blocked_save();
    let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
    while state.persistence_metrics().save_succeeded == succeeded_before {
        assert!(
            tokio::time::Instant::now() < deadline,
            "timed out waiting for store commit/bookkeeping"
        );
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    let stored_after_commit = store.peek().await.expect("committed snapshot");
    assert!(
        stored_after_commit.revision > baseline_rev,
        "store must hold the committed revision before cancellation"
    );
    mutation.abort();
    let _ = mutation.await;
    drop(world_guard);
    assert_eq!(
        state.world.lock().await.revision,
        baseline_rev,
        "cancelled task never swapped the trial into memory"
    );

    let next = journal_put(&app, &cookie, "after-cancel", "survives").await;
    assert_eq!(
        next.status,
        StatusCode::OK,
        "next save must heal by bumping past the committed revision: {:?}",
        next.json
    );
    let healed_revision = next.json["revision"].as_u64().expect("healed revision");
    assert!(healed_revision > stored_after_commit.revision);
    let stored = assert_store_matches_live(&state, &store).await;
    assert_eq!(stored.revision, healed_revision);
    assert_eq!(
        stored.decoded_value().expect("decode stored snapshot")["trade_journal"]["profiles"]
            [alice.as_str()]["after-cancel"]["note"],
        json!("survives")
    );
    let ready = send_json(&app, Method::GET, "/api/ready", &[], None).await;
    assert_eq!(ready.status, StatusCode::OK);
    assert_eq!(ready.json["persistence"], "ok");
}
