//! Persistence-state regression tests: sub-tick clock/heartbeat snapshots and
//! recovery after a partially failed world replacement.

mod common;

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use async_trait::async_trait;
use axum::http::{Method, StatusCode};
use common::{create_profile, select_profile, send_json, test_app_with_store, test_config};
use engine::world::initialize_new_world;
use persistence::{MemoryWorldStore, StoreError, StoredWorld, WorldStore};
use serde_json::json;
use server::app::build_router;
use server::bootstrap::bootstrap_with_store;
use server::state::now_ms;

async fn ensure_sub_tick_room(state: &server::state::AppState) {
    let mut world = state.world.lock().await;
    let tick_ms = world.rules.tick_ms;
    let remaining = tick_ms - world.world_time_ms.rem_euclid(tick_ms);
    if remaining <= 250_000 {
        let target = world
            .last_clock_real_ms
            .saturating_add(remaining)
            .saturating_add(10);
        let summary = world.advance_online_to(target);
        assert!(summary.game_ms > 0);
    }
}

#[tokio::test]
async fn sub_tick_clock_and_heartbeat_changes_are_persisted_and_reloaded() {
    let store = Arc::new(MemoryWorldStore::new());
    let (app, state) = test_app_with_store(41, store.clone()).await;
    let alice = create_profile(&app, "Clock Save", "standard").await;
    let (cookie, _) = select_profile(&app, &alice, false).await;

    // Ensure plenty of room before the next tick boundary at x1 so the later
    // x100 advance stays strictly sub-tick (ticks == 0, no revision bump).
    ensure_sub_tick_room(&state).await;
    let speed = send_json(
        &app,
        Method::POST,
        "/api/world/speed",
        &[("Cookie", cookie.as_str())],
        Some(json!({ "speed": 100 })),
    )
    .await;
    assert_eq!(speed.status, StatusCode::OK);

    let (pre_revision, baseline_time, session_id, target_real, expected_time, expected_heartbeat) = {
        let mut world = state.world.lock().await;
        let tick_ms = world.rules.tick_ms;
        let remaining = tick_ms - world.world_time_ms.rem_euclid(tick_ms);
        assert!(
            remaining > 150_000,
            "test setup must leave room for a sub-tick x100 advance"
        );
        let pre_revision = world.revision;
        let baseline_time = world.world_time_ms;
        let session_id = world
            .active_session
            .as_ref()
            .expect("active session")
            .id
            .clone();
        let target_real = world.last_clock_real_ms.saturating_add(1_000);
        let summary = world.advance_online_to(target_real);
        assert_eq!(summary.ticks, 0);
        assert_eq!(summary.game_ms, 100_000);
        assert_eq!(summary.world_time_ms, baseline_time + 100_000);
        assert_eq!(world.revision, pre_revision);
        world
            .heartbeat(&session_id, target_real)
            .expect("heartbeat");
        assert_eq!(world.revision, pre_revision);
        (
            pre_revision,
            baseline_time,
            session_id,
            target_real,
            summary.world_time_ms,
            target_real,
        )
    };
    assert_eq!(expected_time, baseline_time + 100_000);

    // Shutdown-save path: persist_world must detect clock/heartbeat changes
    // even though the engine revision did not bump.
    let saved_revision = state.persist_world().await.expect("persist sub-tick state");
    assert_eq!(saved_revision, pre_revision + 1);
    let stored = store.peek().await.expect("snapshot stored");
    assert_persisted_sub_tick_snapshot(
        &stored,
        pre_revision,
        expected_time,
        target_real,
        &session_id,
        expected_heartbeat,
    );

    // Restart reports the latest world time (no loss / no wrong-speed x1 loss).
    let (restarted_app, restarted_state) = test_app_with_store(999, store.clone()).await;
    let (world_time, active_none, restarted_speed, session_ended) = {
        let world = restarted_state.world.lock().await;
        (
            world.world_time_ms,
            world.active_session.is_none(),
            world.speed,
            world.session_ended_at_ms.is_some(),
        )
    };
    assert!(active_none);
    assert_eq!(restarted_speed, 1);
    assert!(session_ended);
    assert!(
        world_time >= expected_time,
        "reload lost world time: {world_time} < {expected_time}"
    );
    assert!(
        world_time - expected_time < 60_000,
        "reload over-advanced world time: {world_time} vs {expected_time}"
    );
    let status = send_json(&restarted_app, Method::GET, "/api/world/status", &[], None).await;
    assert_eq!(status.status, StatusCode::OK);
    assert!(
        status.json["world_time_ms"].as_i64().unwrap_or(0) >= expected_time,
        "status lost persisted world time"
    );
    assert_eq!(status.json["active_session"], json!(null));
    assert_eq!(status.json["speed"], 1);
}

fn assert_persisted_sub_tick_snapshot(
    stored: &StoredWorld,
    pre_revision: u64,
    expected_time: i64,
    target_real: i64,
    session_id: &str,
    expected_heartbeat: i64,
) {
    assert_eq!(stored.revision, pre_revision + 1);
    let value = stored.decoded_value().expect("decode stored snapshot");
    assert_eq!(value["revision"], json!(pre_revision + 1));
    assert_eq!(value["world_time_ms"], json!(expected_time));
    assert_eq!(value["last_clock_real_ms"], json!(target_real));
    assert_eq!(value["active_session"]["id"], json!(session_id));
    assert_eq!(value["active_session"]["speed"], json!(100));
    assert_eq!(
        value["active_session"]["last_heartbeat_ms"],
        json!(expected_heartbeat)
    );
    let decoded = runtime::snapshot::decoded_world(stored).expect("snapshot decodes");
    assert_eq!(decoded.world_time_ms, expected_time);
    assert_eq!(decoded.last_clock_real_ms, target_real);
    assert_eq!(
        decoded.active_session.as_ref().map(|s| s.id.as_str()),
        Some(session_id)
    );
    assert_eq!(decoded.active_session.as_ref().map(|s| s.speed), Some(100));
    assert_eq!(
        decoded.active_session.as_ref().map(|s| s.last_heartbeat_ms),
        Some(expected_heartbeat)
    );
}

#[derive(Default)]
struct FailOnceSaveStore {
    inner: MemoryWorldStore,
    fail_next_save: AtomicBool,
    replaces: AtomicU64,
    clears: AtomicU64,
    saves: AtomicU64,
}

impl FailOnceSaveStore {
    fn new() -> Self {
        Self::default()
    }

    fn fail_next_save(&self) {
        self.fail_next_save.store(true, Ordering::SeqCst);
    }

    async fn peek(&self) -> Option<StoredWorld> {
        self.inner.peek().await
    }
}

#[async_trait]
impl WorldStore for FailOnceSaveStore {
    async fn load(&self) -> Result<Option<StoredWorld>, StoreError> {
        self.inner.load().await
    }

    async fn save(&self, snapshot: StoredWorld) -> Result<(), StoreError> {
        self.saves.fetch_add(1, Ordering::SeqCst);
        if self.fail_next_save.swap(false, Ordering::SeqCst) {
            return Err(StoreError::InvalidSnapshot(
                "injected save failure after clear".to_string(),
            ));
        }
        self.inner.save(snapshot).await
    }

    async fn replace(&self, snapshot: StoredWorld) -> Result<(), StoreError> {
        self.replaces.fetch_add(1, Ordering::SeqCst);
        if self.fail_next_save.swap(false, Ordering::SeqCst) {
            return Err(StoreError::InvalidSnapshot(
                "injected replace failure".to_string(),
            ));
        }
        self.inner.replace(snapshot).await
    }

    async fn clear(&self) -> Result<(), StoreError> {
        self.clears.fetch_add(1, Ordering::SeqCst);
        self.inner.clear().await
    }
}

#[tokio::test]
async fn failed_replace_world_keeps_old_snapshot_and_later_saves_succeed() {
    let store = Arc::new(FailOnceSaveStore::new());
    let state = bootstrap_with_store(test_config(51), store.clone())
        .await
        .expect("bootstrap");
    let app = build_router(state.clone());
    let alice = create_profile(&app, "Alice", "standard").await;
    let baseline_revision = { state.world.lock().await.revision };
    let baseline_snapshot = store.peek().await.expect("baseline snapshot");
    assert_eq!(baseline_snapshot.revision, baseline_revision);

    let new_world =
        initialize_new_world(&state.catalog, &state.content, &state.config, 777, now_ms())
            .expect("new world");
    store.fail_next_save();
    let err = state
        .replace_world(new_world)
        .await
        .expect_err("injected replace failure must fail reset");
    assert_eq!(err.status(), StatusCode::INTERNAL_SERVER_ERROR);
    assert_eq!(store.replaces.load(Ordering::SeqCst), 1);
    assert_eq!(store.clears.load(Ordering::SeqCst), 0);
    let intact = store
        .load()
        .await
        .expect("load")
        .expect("failed atomic replace must keep the old snapshot");
    assert_eq!(intact.revision, baseline_snapshot.revision);
    assert_eq!(intact.state, baseline_snapshot.state);
    {
        let world = state.world.lock().await;
        assert!(
            world.profile(&alice).is_some(),
            "old world kept on failed reset"
        );
        assert_eq!(world.revision, baseline_revision);
    }

    // The old world is still consistent with the store, so persist_world is a
    // no-op at the baseline revision rather than re-saving stale bookkeeping.
    let saved_revision = state
        .persist_world()
        .await
        .expect("persistence works after failed reset");
    assert_eq!(saved_revision, baseline_revision);
    let stored = store
        .load()
        .await
        .expect("load")
        .expect("old world snapshot remains");
    assert_eq!(stored.revision, saved_revision);
    assert_eq!(
        stored.decoded_value().expect("decode stored snapshot")["profiles"][0]["id"],
        json!(alice)
    );

    // Subsequent mutations keep saving with increasing revisions.
    let bob = create_profile(&app, "Bob", "standard").await;
    let after_mutation = store
        .load()
        .await
        .expect("load")
        .expect("snapshot after mutation");
    assert!(after_mutation.revision > stored.revision);
    let after_value = after_mutation
        .decoded_value()
        .expect("decode stored snapshot");
    let profiles = after_value["profiles"].as_array().expect("profiles array");
    assert!(profiles.iter().any(|profile| profile["id"] == json!(bob)));
    assert!(store.saves.load(Ordering::SeqCst) >= 2);
}
