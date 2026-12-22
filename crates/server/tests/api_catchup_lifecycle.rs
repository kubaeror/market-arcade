//! Catch-up lifecycle tests: bounded startup recovery deferral, status
//! progress/gating while recovering, and shutdown drain/resume coherence.

#![allow(clippy::too_many_lines)]

mod common;

use std::sync::Arc;
use std::time::{Duration, Instant};

use axum::Router;
use axum::http::{Method, StatusCode};
use persistence::MemoryWorldStore;
use serde_json::{Value, json};
use server::app::build_router;
use server::bootstrap::{ServerConfig, bootstrap_with_store, default_data_dir};
use server::clock::{shutdown_background_tasks, spawn_background_tasks};
use server::state::{AppState, now_ms};

fn config(seed: u64, startup_catchup_max_ticks: Option<u64>) -> ServerConfig {
    ServerConfig {
        data_dir: default_data_dir(),
        database_url: None,
        operator_key: common::OPERATOR_KEY.to_string(),
        session_secret: common::SESSION_SECRET.to_string(),
        world_seed: Some(seed),
        version: "0.1.0",
        test_helpers: false,
        startup_catchup_max_ticks,
    }
}

async fn get(app: &Router, uri: &str) -> common::TestResponse {
    common::send_json(app, Method::GET, uri, &[], None).await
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
async fn bounded_startup_recovery_defers_progress_gates_writes_and_finishes() {
    let store = Arc::new(MemoryWorldStore::new());
    let (app, state) = common::test_app_with_store(91, store.clone()).await;
    let alice = common::create_profile(&app, "Bounded Alice", "standard").await;
    let select_now = now_ms();
    let (base_time, tick_ms) = {
        let mut world = state.world.lock().await;
        let tick_ms = world.rules.tick_ms;
        let base_time = select_now.div_euclid(tick_ms) * tick_ms;
        world.world_time_ms = base_time;
        world.last_clock_real_ms = select_now.saturating_sub(40 * tick_ms);
        let (start, _) = world
            .select_session_deferred(&alice, false, select_now)
            .expect("deferred session");
        assert!(start.session.catching_up);
        assert_eq!(start.offline.ticks, 40);
        let step = world.advance_catchup_step(6);
        assert_eq!(step.processed_ticks, 6);
        (base_time, tick_ms)
    };
    state.persist_world().await.expect("persist checkpoint");
    drop(app);
    drop(state);

    // Restart with a tiny synchronous budget: 4 ticks run synchronously and
    // the remaining 30 ticks are deferred to the background catch-up worker.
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
        assert_eq!(progress.total_ticks, 40);
        assert_eq!(world.world_time_ms, base_time + 10 * world.rules.tick_ms);
    }
    let app = build_router(state.clone());

    let status = get(&app, "/api/world/status").await;
    assert_eq!(status.status, StatusCode::OK);
    assert_eq!(status.json["catching_up"], true);
    assert_eq!(status.json["active_session"], Value::Null);
    assert_eq!(status.json["catchup_progress"]["total_ticks"], 40);
    assert!(
        status.json["catchup_progress"]["processed_ticks"]
            .as_u64()
            .is_some_and(|processed| (10..40).contains(&processed))
    );

    // Public reads still work; profile creation and session selection are
    // gated with `409 catching_up` until startup recovery completes.
    let profiles = get(&app, "/api/profiles").await;
    assert_eq!(profiles.status, StatusCode::OK);
    assert_eq!(profiles.json["total"], 1);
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

    let final_status = wait_until(&app, &state, Duration::from_secs(60), |status, world| {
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
    assert_eq!(ticks_processed, 40);
    assert_eq!(report_ticks, 40);
    assert!(
        world_time_ms >= base_time + 40 * tick_ms,
        "world time did not advance to recovery target"
    );
    let stored = store.peek().await.expect("final snapshot");
    assert_eq!(stored.revision, revision);
    assert_eq!(stored.state["revision"], json!(revision));
    assert_eq!(stored.state["active_session"], Value::Null);
    assert_eq!(stored.state["catchup_progress"], Value::Null);
    assert_eq!(stored.state["ticks_processed"], json!(40));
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
        tokio::time::sleep(Duration::from_millis(5)).await;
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
    assert_eq!(stored.state["revision"], json!(saved_revision));
    assert_eq!(stored.state["active_session"]["catching_up"], true);
    assert_eq!(
        stored.state["active_session"]["id"],
        json!(session_id.as_str())
    );
    assert_eq!(
        stored.state["catchup_progress"]["processed_ticks"],
        json!(processed)
    );
    assert_eq!(
        stored.state["catchup_progress"]["total_ticks"],
        json!(total_ticks)
    );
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
    assert_eq!(stored_after_resume.state["active_session"], Value::Null);
    assert_eq!(stored_after_resume.state["catchup_progress"], Value::Null);
    assert_eq!(
        stored_after_resume.state["ticks_processed"],
        json!(total_ticks)
    );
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
    assert_eq!(stored.state["revision"], json!(stored.revision));
    assert_eq!(
        stored.state["catchup_progress"]["processed_ticks"],
        json!(5)
    );
    shutdown_background_tasks(&state, Vec::new()).await;
}
