//! Catch-up lifecycle tests: bounded startup recovery deferral, status
//! progress/gating while recovering, and shutdown drain/resume coherence.

#![allow(clippy::too_many_lines)]

mod common;

use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use axum::Router;
use axum::http::{Method, StatusCode};
use persistence::{MemoryWorldStore, StoredWorld};
use serde_json::{Value, json};
use server::app::build_router;
use server::bootstrap::{ServerConfig, bootstrap_with_store};
use server::clock::{shutdown_background_tasks, spawn_background_tasks};
use server::state::{AppState, now_ms};

fn config(seed: u64, startup_catchup_max_ticks: Option<u64>) -> ServerConfig {
    ServerConfig {
        data_dir: common::curated_data_dir(),
        database_url: None,
        operator_key: common::OPERATOR_KEY.to_string(),
        session_secret: common::SESSION_SECRET.to_string(),
        world_seed: Some(seed),
        version: "0.1.0",
        test_helpers: false,
        startup_catchup_max_ticks,
        allow_memory_store: true,
        database_connect_attempts: Some(1),
        tick_persist_interval_ms: None,
        hardening: server::hardening::HardeningConfig::permissive_for_tests(),
    }
}

async fn get(app: &Router, uri: &str) -> common::TestResponse {
    common::send_json(app, Method::GET, uri, &[], None).await
}

fn stored_value(stored: &StoredWorld) -> Value {
    stored.decoded_value().expect("decode stored snapshot")
}

async fn wait_until(
    app: &Router,
    state: &AppState,
    timeout: Duration,
    mut predicate: impl FnMut(&Value, &engine::world::World) -> bool,
) -> Value {
    let deadline = Instant::now() + timeout;
    let mut delay = Duration::from_millis(2);
    loop {
        let status = get(app, "/api/world/status").await;
        assert_eq!(status.status, StatusCode::OK, "{:?}", status.json);
        let done = {
            let world = state.world.lock().await;
            predicate(&status.json, &world)
        };
        if done {
            return status.json;
        }
        assert!(
            Instant::now() < deadline,
            "condition not reached before deadline; last status: {:?}",
            status.json
        );
        tokio::time::sleep(delay).await;
        delay = (delay * 2).min(Duration::from_millis(25));
    }
}

#[tokio::test]
async fn bounded_startup_recovery_defers_progress_gates_writes_and_status() {
    let store = Arc::new(MemoryWorldStore::new());
    let (app, state) = common::test_app_with_store(91, store.clone()).await;
    let alice = common::create_profile(&app, "Bounded Alice", "standard").await;
    let select_now = now_ms();
    let total_ticks = 1_000u64;
    let (base_time, tick_ms) = {
        let mut world = state.world.lock().await;
        let tick_ms = world.rules.tick_ms;
        let base_time = select_now.div_euclid(tick_ms) * tick_ms;
        world.world_time_ms = base_time;
        world.last_clock_real_ms = select_now.saturating_sub(
            i64::try_from(total_ticks)
                .unwrap_or(i64::MAX)
                .saturating_mul(tick_ms),
        );
        let (start, _) = world
            .select_session_deferred(&alice, false, select_now)
            .expect("deferred session");
        assert!(start.session.catching_up);
        assert_eq!(start.offline.ticks, total_ticks);
        let step = world.advance_catchup_step(6);
        assert_eq!(step.processed_ticks, 6);
        (base_time, tick_ms)
    };
    state.persist_world().await.expect("persist checkpoint");
    drop(app);
    drop(state);

    // Restart with a tiny synchronous budget: 4 ticks run synchronously and
    // the remaining 990 ticks are deferred to the background catch-up worker.
    let state = bootstrap_with_store(config(999, Some(4)), store.clone())
        .await
        .expect("bounded bootstrap");
    {
        let world = state.world.lock().await;
        assert!(world.active_session.is_none());
        assert!(world.restart_catchup_pending());
        assert!(world.catchup_in_progress());
        assert!(world.session_ended_at_ms.is_some());
        let progress = world.catchup_progress.as_ref().expect("progress");
        assert_eq!(
            progress.origin,
            engine::sim::catchup::CatchupOrigin::RestartDeferred
        );
        assert_eq!(progress.processed_ticks, 10);
        assert_eq!(progress.total_ticks, total_ticks);
        assert_eq!(world.world_time_ms, base_time + 10 * tick_ms);
    }
    let app = build_router(state.clone());

    // The large remaining total keeps the worker mid-progress regardless of
    // scheduler timing while status/gating are asserted.
    let status = get(&app, "/api/world/status").await;
    assert_eq!(status.status, StatusCode::OK);
    assert_eq!(status.json["catching_up"], true);
    assert_eq!(status.json["active_session"], Value::Null);
    assert_eq!(status.json["catchup_progress"]["total_ticks"], total_ticks);
    assert!(
        status.json["catchup_progress"]["processed_ticks"]
            .as_u64()
            .is_some_and(|processed| (10..total_ticks).contains(&processed))
    );

    // Public reads still work; profile creation and session selection are
    // gated with `409 catching_up` until startup recovery completes.
    let profiles = get(&app, "/api/profiles").await;
    assert_eq!(profiles.status, StatusCode::OK);
    assert_eq!(profiles.json["total"], 1);
    let bootstrap = get(&app, "/api/bootstrap").await;
    assert_eq!(bootstrap.status, StatusCode::OK);
    let regime = get(&app, "/api/regime").await;
    assert_eq!(regime.status, StatusCode::OK);
    let create = common::send_json(
        &app,
        Method::POST,
        "/api/profiles",
        &[],
        Some(json!({"name": "Blocked", "difficulty": "standard"})),
    )
    .await;
    assert_eq!(create.status, StatusCode::CONFLICT, "{:?}", create.json);
    assert_eq!(create.json["error"]["code"], "catching_up");
    let select = common::send_json(
        &app,
        Method::POST,
        "/api/session/select",
        &[],
        Some(json!({"profile_id": alice, "replace": false})),
    )
    .await;
    assert_eq!(select.status, StatusCode::CONFLICT, "{:?}", select.json);
    assert_eq!(select.json["error"]["code"], "catching_up");

    shutdown_background_tasks(&state, Vec::new()).await;
    assert!(state.shutdown.is_cancelled());
    assert!(state.catchup_task.lock().await.is_none());
    let world = state.world.lock().await;
    assert!(world.restart_catchup_pending());
    assert!(world.catchup_progress.is_some());
}

#[tokio::test]
async fn bounded_startup_recovery_worker_completes_to_final_snapshot() {
    let store = Arc::new(MemoryWorldStore::new());
    let (app, state) = common::test_app_with_store(96, store.clone()).await;
    let alice = common::create_profile(&app, "Finisher Alice", "standard").await;
    let select_now = now_ms();
    let total_ticks = 12u64;
    let (base_time, tick_ms) = {
        let mut world = state.world.lock().await;
        let tick_ms = world.rules.tick_ms;
        let base_time = select_now.div_euclid(tick_ms) * tick_ms;
        world.world_time_ms = base_time;
        world.last_clock_real_ms = select_now.saturating_sub(12 * tick_ms);
        let (start, _) = world
            .select_session_deferred(&alice, false, select_now)
            .expect("deferred session");
        assert!(start.session.catching_up);
        assert_eq!(start.offline.ticks, total_ticks);
        (base_time, tick_ms)
    };
    state.persist_world().await.expect("persist checkpoint");
    drop(app);
    drop(state);

    let state = bootstrap_with_store(config(999, Some(4)), store.clone())
        .await
        .expect("bounded bootstrap");
    let app = build_router(state.clone());
    let final_status = wait_until(&app, &state, Duration::from_secs(120), |status, world| {
        status["catching_up"] == false
            && status["catchup_progress"].is_null()
            && !world.restart_catchup_pending()
    })
    .await;
    assert_eq!(final_status["active_session"], Value::Null);
    assert_eq!(final_status["catching_up"], false);
    assert_eq!(final_status["catchup_progress"], Value::Null);

    let (revision, ticks_processed, report_ticks, world_time_ms) = {
        let world = state.world.lock().await;
        assert!(world.active_session.is_none());
        assert!(world.catchup_progress.is_none());
        let report_ticks = world
            .offline_reports
            .get(&alice)
            .map_or(0, |report| report.ticks);
        (
            world.revision,
            world.ticks_processed,
            report_ticks,
            world.world_time_ms,
        )
    };
    assert_eq!(ticks_processed, total_ticks);
    assert_eq!(report_ticks, total_ticks);
    assert!(
        world_time_ms >= base_time + i64::try_from(total_ticks).unwrap_or(i64::MAX) * tick_ms,
        "world time did not advance to recovery target"
    );
    let stored = store.peek().await.expect("final snapshot");
    assert_eq!(stored.revision, revision);
    let value = stored_value(&stored);
    assert_eq!(value["revision"], json!(revision));
    assert_eq!(value["active_session"], Value::Null);
    assert_eq!(value["catchup_progress"], Value::Null);
    assert_eq!(value["ticks_processed"], json!(total_ticks));
}

#[tokio::test]
async fn shutdown_drains_catchup_worker_before_final_snapshot_and_resumes() {
    let store = Arc::new(MemoryWorldStore::new());
    let (app, state) = common::test_app_with_store(92, store.clone()).await;
    let alice = common::create_profile(&app, "Drain Alice", "standard").await;
    let tasks = spawn_background_tasks(state.clone());
    let total_ticks = 30u64;
    {
        let mut world = state.world.lock().await;
        let tick_ms = world.rules.tick_ms;
        let now = now_ms();
        world.world_time_ms = now.div_euclid(tick_ms) * tick_ms;
        world.last_clock_real_ms = now.saturating_sub(
            i64::try_from(total_ticks)
                .unwrap_or(i64::MAX)
                .saturating_mul(tick_ms),
        );
    }
    let (_cookie, selected) = common::select_profile(&app, &alice, false).await;
    assert_eq!(selected["session"]["catching_up"], true, "{selected:?}");
    assert_eq!(selected["offline"]["ticks"], total_ticks);
    assert_eq!(selected["offline_report_pending"], true);
    let session_id = selected["session"]["session_id"]
        .as_str()
        .expect("session id")
        .to_string();
    assert!(state.catchup_task.lock().await.is_some());

    // Wait for the worker to process at least one chunk but not finish.
    let deadline = Instant::now() + Duration::from_secs(30);
    let observed_processed = loop {
        let observed = {
            let world = state.world.lock().await;
            world.catchup_progress.as_ref().and_then(|progress| {
                (progress.processed_ticks > 0 && progress.processed_ticks < progress.total_ticks)
                    .then_some(progress.processed_ticks)
            })
        };
        if let Some(processed) = observed {
            break processed;
        }
        let finished = {
            let world = state.world.lock().await;
            world
                .catchup_progress
                .as_ref()
                .is_none_or(engine::sim::catchup::CatchupProgress::done)
        };
        assert!(
            !finished,
            "worker finished before the shutdown test could cancel it"
        );
        assert!(
            Instant::now() < deadline,
            "worker did not advance before deadline"
        );
        tokio::task::yield_now().await;
    };

    // Graceful shutdown: cancel shared token, await ticker/idle + catch-up
    // worker, then persist the final coherent snapshot once.
    shutdown_background_tasks(&state, tasks).await;
    assert!(state.shutdown.is_cancelled());
    assert!(state.catchup_task.lock().await.is_none());

    let (pre_revision, processed, active_catching) = {
        let world = state.world.lock().await;
        let active = world.active_session.as_ref().expect("active session");
        assert!(active.catching_up);
        assert_eq!(active.id, session_id);
        let progress = world.catchup_progress.as_ref().expect("progress kept");
        assert!(progress.processed_ticks >= observed_processed);
        assert!(progress.processed_ticks < progress.total_ticks);
        assert!(progress.processed_ticks > 0);
        (world.revision, progress.processed_ticks, active.catching_up)
    };
    assert!(active_catching);
    let saved_revision = state.persist_world().await.expect("final snapshot save");
    let current_revision = state.world.lock().await.revision;
    assert_eq!(saved_revision, current_revision);
    assert!(saved_revision >= pre_revision);
    let stored = store.peek().await.expect("persisted cancelled snapshot");
    assert_eq!(stored.revision, saved_revision);
    let value = stored_value(&stored);
    assert_eq!(value["revision"], json!(saved_revision));
    assert_eq!(value["active_session"]["catching_up"], true);
    assert_eq!(value["active_session"]["id"], json!(session_id.as_str()));
    assert_eq!(
        value["catchup_progress"]["processed_ticks"],
        json!(processed)
    );
    assert_eq!(value["catchup_progress"]["total_ticks"], json!(total_ticks));
    // No stale overwrite: a repeated save is a no-op and the stored snapshot
    // remains the same revision.
    assert_eq!(
        state.persist_world().await.expect("idempotent final save"),
        saved_revision
    );
    let stored_again = store.peek().await.expect("stored snapshot");
    assert_eq!(stored_again.revision, saved_revision);
    assert_eq!(stored_again.state, stored.state);

    // Simulated restart finishes the remaining deferred ticks exactly once
    // and clears the active session/progress before serving.
    let resumed_state = bootstrap_with_store(config(999, Some(total_ticks * 2)), store.clone())
        .await
        .expect("resume bootstrap");
    let resumed_app = build_router(resumed_state.clone());
    let status = get(&resumed_app, "/api/world/status").await;
    assert_eq!(status.status, StatusCode::OK);
    assert_eq!(status.json["catching_up"], false);
    assert_eq!(status.json["catchup_progress"], Value::Null);
    assert_eq!(status.json["active_session"], Value::Null);
    {
        let world = resumed_state.world.lock().await;
        assert!(world.active_session.is_none());
        assert!(world.catchup_progress.is_none());
        assert!(!world.restart_catchup_pending());
        assert_eq!(world.ticks_processed, total_ticks);
        assert!(world.session_ended_at_ms.is_some());
        let report = world
            .offline_reports
            .get(&alice)
            .expect("offline report stored on resume");
        assert_eq!(report.ticks, total_ticks);
        assert!(
            world.world_time_ms
                >= selected["offline"]["world_time_ms"]
                    .as_i64()
                    .unwrap_or(i64::MAX)
        );
    }
    let stored_after_resume = store.peek().await.expect("resumed snapshot");
    let value = stored_value(&stored_after_resume);
    assert_eq!(value["active_session"], Value::Null);
    assert_eq!(value["catchup_progress"], Value::Null);
    assert_eq!(value["ticks_processed"], json!(total_ticks));
}

#[tokio::test]
async fn bootstrap_resumes_deferred_recovery_with_strictly_newer_revision() {
    let store = Arc::new(MemoryWorldStore::new());
    let (app, state) = common::test_app_with_store(93, store.clone()).await;
    let alice = common::create_profile(&app, "Resume Alice", "standard").await;
    let now = now_ms();
    {
        let mut world = state.world.lock().await;
        let tick_ms = world.rules.tick_ms;
        let base_time = now.div_euclid(tick_ms) * tick_ms;
        world.world_time_ms = base_time;
        world.last_clock_real_ms = now.saturating_sub(8 * tick_ms);
        let (start, _) = world
            .select_session_deferred(&alice, false, now)
            .expect("deferred session");
        assert!(start.session.catching_up);
        assert_eq!(start.offline.ticks, 8);
        let ended = world
            .recover_after_restart_with_budget(now + tick_ms, 2)
            .expect("first recovery step ended session");
        assert_eq!(ended.profile_id, alice);
        let progress = world.catchup_progress.as_ref().expect("pending progress");
        assert_eq!(progress.processed_ticks, 2);
        assert_eq!(progress.total_ticks, 8);
    }
    state
        .persist_world()
        .await
        .expect("persist pending progress");
    let before = store.peek().await.expect("stored pending progress");
    drop(app);
    drop(state);

    let state = bootstrap_with_store(config(999, Some(3)), store.clone())
        .await
        .expect("partial resume bootstrap");
    {
        let world = state.world.lock().await;
        let progress = world.catchup_progress.as_ref().expect("resumed progress");
        assert_eq!(
            progress.origin,
            engine::sim::catchup::CatchupOrigin::RestartDeferred
        );
        assert_eq!(progress.processed_ticks, 5);
        assert_eq!(progress.total_ticks, 8);
        assert!(world.restart_catchup_pending());
    }
    let stored = store.peek().await.expect("resumed stored progress");
    assert!(
        stored.revision > before.revision,
        "partial resume must persist a strictly newer revision"
    );
    let value = stored_value(&stored);
    assert_eq!(value["revision"], json!(stored.revision));
    assert_eq!(value["catchup_progress"]["processed_ticks"], json!(5));
    shutdown_background_tasks(&state, Vec::new()).await;
}

async fn prepare_pending_recovery_snapshot(
    seed: u64,
    deferred_session: bool,
) -> (Arc<MemoryWorldStore>, StoredWorld, i64, i64, String) {
    let store = Arc::new(MemoryWorldStore::new());
    let (app, state) = common::test_app_with_store(seed, store.clone()).await;
    let alice = common::create_profile(&app, "Pending Resume", "standard").await;
    let now = now_ms();
    let (base_time, tick_ms) = {
        let mut world = state.world.lock().await;
        let tick_ms = world.rules.tick_ms;
        let base_time = now.div_euclid(tick_ms) * tick_ms;
        world.world_time_ms = base_time;
        if deferred_session {
            world.last_clock_real_ms = now.saturating_sub(6 * tick_ms);
            let (start, _) = world
                .select_session_deferred(&alice, false, now)
                .expect("deferred session");
            assert!(start.session.catching_up);
            assert_eq!(start.offline.ticks, 6);
            let ended = world
                .recover_after_restart_with_budget(now, 2)
                .expect("first recovery step ended session");
            assert_eq!(ended.profile_id, alice);
            let progress = world.catchup_progress.as_ref().expect("pending progress");
            assert_eq!(
                progress.origin,
                engine::sim::catchup::CatchupOrigin::RestartDeferred
            );
            assert_eq!(progress.processed_ticks, 2);
            assert_eq!(progress.total_ticks, 6);
        } else {
            world.last_clock_real_ms = base_time;
            let _ = world
                .select_session(&alice, false, base_time)
                .expect("active session");
            world.last_clock_real_ms = now.saturating_sub(6 * tick_ms);
            let ended = world
                .recover_after_restart_with_budget(now, 2)
                .expect("first recovery step ended session");
            assert_eq!(ended.profile_id, alice);
            let progress = world.catchup_progress.as_ref().expect("pending progress");
            assert_eq!(
                progress.origin,
                engine::sim::catchup::CatchupOrigin::RestartOffline
            );
            assert_eq!(progress.processed_ticks, 2);
            assert_eq!(progress.total_ticks, 6);
        }
        (base_time, tick_ms)
    };
    state
        .persist_world()
        .await
        .expect("persist pending recovery progress");
    let before = store.peek().await.expect("stored pending recovery");
    drop(app);
    drop(state);
    (store, before, base_time, tick_ms, alice)
}

#[tokio::test]
async fn bootstrap_persists_synchronously_completed_pending_recovery() {
    for (seed, deferred_session, next_name) in [
        (94, true, "Sync Deferred Next"),
        (95, false, "Sync Offline Next"),
    ] {
        let (store, before, base_time, tick_ms, alice) =
            prepare_pending_recovery_snapshot(seed, deferred_session).await;
        let state = bootstrap_with_store(config(999, Some(10)), store.clone())
            .await
            .expect("synchronous pending recovery resume");
        let app = build_router(state.clone());

        let stored = store.peek().await.expect("stored completed recovery");
        assert!(
            stored.revision > before.revision,
            "completed pending recovery must persist a newer revision"
        );
        let value = stored_value(&stored);
        assert_eq!(value["revision"], json!(stored.revision));
        assert_eq!(value["active_session"], Value::Null);
        assert_eq!(value["catchup_progress"], Value::Null);
        assert_eq!(
            state.last_saved_revision.load(Ordering::SeqCst),
            stored.revision
        );

        let (revision, ticks_processed, world_time_ms, report_ticks, last_catchup_ticks) = {
            let world = state.world.lock().await;
            assert!(world.active_session.is_none());
            assert!(world.catchup_progress.is_none());
            assert!(!world.restart_catchup_pending());
            let report_ticks = world
                .offline_reports
                .get(&alice)
                .map_or(0, |report| report.ticks);
            let last_catchup_ticks = world.last_catchup.map_or(0, |record| record.ticks);
            (
                world.revision,
                world.ticks_processed,
                world.world_time_ms,
                report_ticks,
                last_catchup_ticks,
            )
        };
        assert_eq!(revision, stored.revision);
        assert_eq!(ticks_processed, 6);
        assert!(world_time_ms >= base_time + 6 * tick_ms);
        if deferred_session {
            assert_eq!(report_ticks, 6);
            // The post-deferred offline phase may be a sub-tick no-op or
            // overwrite last_catchup with ticks=0 depending on real elapsed ms.
            assert!(last_catchup_ticks == 0 || last_catchup_ticks == 6);
        } else {
            assert_eq!(last_catchup_ticks, 6);
        }

        // Saved markers match the persisted completed snapshot, so repeat and
        // final-shutdown saves are no-ops that do not rewrite the row.
        let saved_at = stored.saved_at_ms;
        assert_eq!(
            state.persist_world().await.expect("idempotent persist"),
            stored.revision
        );
        let stored_again = store.peek().await.expect("stored after idempotent");
        assert_eq!(stored_again.revision, stored.revision);
        assert_eq!(stored_again.saved_at_ms, saved_at);
        assert_eq!(stored_again.state, stored.state);

        // A real mutation after recovery persists normally with a higher
        // revision and no resurrection of pending progress.
        let created = common::send_json(
            &app,
            Method::POST,
            "/api/profiles",
            &[],
            Some(json!({"name": next_name, "difficulty": "standard"})),
        )
        .await;
        assert_eq!(created.status, StatusCode::CREATED, "{:?}", created.json);
        let after_mutation = store.peek().await.expect("stored after mutation");
        assert!(after_mutation.revision > stored.revision);
        let after_value = stored_value(&after_mutation);
        assert_eq!(after_value["active_session"], Value::Null);
        assert_eq!(after_value["catchup_progress"], Value::Null);

        shutdown_background_tasks(&state, Vec::new()).await;
        let final_revision = state.persist_world().await.expect("final save");
        assert_eq!(final_revision, after_mutation.revision);
        let after_shutdown = store.peek().await.expect("stored after shutdown");
        assert_eq!(after_shutdown.saved_at_ms, after_mutation.saved_at_ms);
        assert_eq!(after_shutdown.state, after_mutation.state);
    }
}

#[tokio::test]
async fn checkpoint_persistence_preserves_revision_and_tape_parity() {
    let store = Arc::new(MemoryWorldStore::new());
    let (app, state) = common::test_app_with_store(97, store.clone()).await;
    let alice = common::create_profile(&app, "Parity Alice", "standard").await;
    let select_now = now_ms();
    let total_ticks = 202u64;
    let (base_world, base_time, tick_ms) = {
        let mut world = state.world.lock().await;
        let tick_ms = world.rules.tick_ms;
        let base_time = select_now.div_euclid(tick_ms) * tick_ms;
        world.world_time_ms = base_time;
        world.last_clock_real_ms = select_now.saturating_sub(
            i64::try_from(total_ticks)
                .unwrap_or(i64::MAX)
                .saturating_mul(tick_ms),
        );
        let (start, _) = world
            .select_session_deferred(&alice, false, select_now)
            .expect("deferred session");
        assert!(start.session.catching_up);
        assert_eq!(start.offline.ticks, total_ticks);
        (world.clone(), base_time, tick_ms)
    };
    state
        .persist_world()
        .await
        .expect("persist active deferred snapshot");
    let before = store.peek().await.expect("stored active deferred snapshot");
    assert_eq!(before.revision, base_world.revision);
    drop(app);
    drop(state);

    // Budget 1 then worker chunks cross the 200-tick checkpoint boundary at
    // processed=201 (not done) before finishing at 202.
    let state = bootstrap_with_store(config(999, Some(1)), store.clone())
        .await
        .expect("bounded bootstrap");
    let app = build_router(state.clone());
    let final_status = wait_until(&app, &state, Duration::from_secs(240), |status, world| {
        status["catching_up"] == false
            && status["catchup_progress"].is_null()
            && !world.restart_catchup_pending()
    })
    .await;
    assert_eq!(final_status["active_session"], Value::Null);

    let (final_value, final_revision, boot_now) = {
        let world = state.world.lock().await;
        (
            world.to_snapshot_value().expect("final server snapshot"),
            world.revision,
            world.session_ended_at_ms.expect("recovery boot timestamp"),
        )
    };
    let mut full = base_world.clone();
    let ended = full
        .recover_after_restart_with_budget(boot_now, u64::MAX)
        .expect("full recovery ended session");
    assert_eq!(ended.profile_id, alice);
    assert_eq!(full.revision, final_revision);
    assert_eq!(
        full.to_snapshot_value().expect("full engine snapshot"),
        final_value,
        "checkpoint persistence must keep revision/tape parity with unbounded recovery"
    );
    assert!(final_value["tape"]["entries"].is_array());
    let stored = store.peek().await.expect("stored final parity snapshot");
    assert_eq!(stored.revision, final_revision);
    let stored_state = stored_value(&stored);
    assert_eq!(stored_state["revision"], json!(final_revision));
    assert_eq!(stored_state["active_session"], Value::Null);
    assert_eq!(stored_state["catchup_progress"], Value::Null);
    let expected_time = base_time
        + i64::try_from(total_ticks)
            .unwrap_or(i64::MAX)
            .saturating_mul(tick_ms);
    assert!(final_value["world_time_ms"].as_i64().unwrap_or(0) >= expected_time);
}

#[tokio::test]
async fn worker_chains_restart_phases_and_shutdown_drains_restart_offline() {
    let store = Arc::new(MemoryWorldStore::new());
    let (app, state) = common::test_app_with_store(98, store.clone()).await;
    let alice = common::create_profile(&app, "Chain Alice", "standard").await;
    {
        let mut world = state.world.lock().await;
        let tick_ms = world.rules.tick_ms;
        let select_now = now_ms().saturating_sub(30 * tick_ms);
        let base_time = select_now.div_euclid(tick_ms) * tick_ms;
        world.world_time_ms = base_time;
        world.last_clock_real_ms = select_now.saturating_sub(12 * tick_ms);
        let (start, _) = world
            .select_session_deferred(&alice, false, select_now)
            .expect("deferred session");
        assert!(start.session.catching_up);
        assert_eq!(start.offline.ticks, 12);
    }
    state
        .persist_world()
        .await
        .expect("persist deferred snapshot");
    let before = store.peek().await.expect("stored deferred snapshot");
    drop(app);
    drop(state);

    let state = bootstrap_with_store(config(999, Some(3)), store.clone())
        .await
        .expect("chained recovery bootstrap");
    let mut rx = state.events.subscribe();
    let app = build_router(state.clone());

    let deadline = Instant::now() + Duration::from_secs(120);
    let (observed_processed, offline_total) = loop {
        let observed = {
            let world = state.world.lock().await;
            world.catchup_progress.as_ref().and_then(|progress| {
                (progress.origin == engine::sim::catchup::CatchupOrigin::RestartOffline
                    && progress.processed_ticks > 0
                    && progress.processed_ticks < progress.total_ticks)
                    .then_some((progress.processed_ticks, progress.total_ticks))
            })
        };
        if let Some(observed) = observed {
            break observed;
        }
        let finished = {
            let world = state.world.lock().await;
            world
                .catchup_progress
                .as_ref()
                .is_none_or(engine::sim::catchup::CatchupProgress::done)
        };
        assert!(
            !finished,
            "worker finished before the RestartOffline shutdown could be tested"
        );
        assert!(
            Instant::now() < deadline,
            "worker did not advance through chained restart phases before deadline"
        );
        tokio::time::sleep(Duration::from_millis(2)).await;
    };
    let status = get(&app, "/api/world/status").await;
    assert_eq!(status.status, StatusCode::OK);
    assert_eq!(status.json["catching_up"], true);
    assert_eq!(status.json["active_session"], Value::Null);
    assert_eq!(
        status.json["catchup_progress"]["total_ticks"],
        offline_total
    );

    shutdown_background_tasks(&state, Vec::new()).await;
    assert!(state.shutdown.is_cancelled());
    assert!(state.catchup_task.lock().await.is_none());
    let pre_checkpoint_revision = {
        let world = state.world.lock().await;
        assert!(world.active_session.is_none());
        assert!(world.restart_catchup_pending());
        let progress = world.catchup_progress.as_ref().expect("offline progress");
        assert_eq!(
            progress.origin,
            engine::sim::catchup::CatchupOrigin::RestartOffline
        );
        assert!(progress.processed_ticks >= observed_processed);
        assert!(progress.processed_ticks < progress.total_ticks);
        world.revision
    };
    let checkpoint_revision = state
        .persist_checkpoint()
        .await
        .expect("revision-neutral shutdown checkpoint");
    assert_eq!(checkpoint_revision, pre_checkpoint_revision);
    let checkpoint = store
        .peek()
        .await
        .expect("stored restart offline checkpoint");
    assert_eq!(checkpoint.revision, pre_checkpoint_revision);
    let checkpoint_state = stored_value(&checkpoint);
    assert_eq!(checkpoint_state["active_session"], Value::Null);
    assert_eq!(
        checkpoint_state["catchup_progress"]["origin"],
        "restart_offline"
    );
    assert!(before.revision <= checkpoint.revision);

    let mut events = Vec::new();
    while let Ok(event) = rx.try_recv() {
        events.push(event);
    }
    assert!(
        events
            .iter()
            .any(|event| event["type"] == "offline_report" && event["ready"] == true),
        "expected offline_report ready event from RestartDeferred finish: {events:?}"
    );

    let resumed = bootstrap_with_store(config(999, Some(1_000)), store.clone())
        .await
        .expect("resume restart offline");
    let resumed_app = build_router(resumed.clone());
    let resumed_status = get(&resumed_app, "/api/world/status").await;
    assert_eq!(resumed_status.status, StatusCode::OK);
    assert_eq!(resumed_status.json["catching_up"], false);
    assert_eq!(resumed_status.json["catchup_progress"], Value::Null);
    assert_eq!(resumed_status.json["active_session"], Value::Null);
    let final_revision = {
        let world = resumed.world.lock().await;
        assert!(world.active_session.is_none());
        assert!(world.catchup_progress.is_none());
        assert!(!world.restart_catchup_pending());
        assert_eq!(world.ticks_processed, 12 + offline_total);
        world.revision
    };
    let stored_final = store.peek().await.expect("stored final resumed snapshot");
    assert_eq!(stored_final.revision, final_revision);
    let stored_final_state = stored_value(&stored_final);
    assert_eq!(stored_final_state["active_session"], Value::Null);
    assert_eq!(stored_final_state["catchup_progress"], Value::Null);
    assert_eq!(
        stored_final_state["ticks_processed"],
        json!(12 + offline_total)
    );
}
