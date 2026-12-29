//! Task T50: operator economy metrics/alerts cache, redaction and controls.

#![allow(clippy::too_many_lines)]

mod common;

use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use axum::Router;
use axum::http::{Method, StatusCode};
use common::{TestResponse, bearer, create_profile, select_profile, send_json, test_app};
use domain::enums::Venue;
use engine::tape::TapePrintInput;
use persistence::{MemoryWorldStore, StoreError, StoredDelta, StoredWorld, WorldStore};
use serde_json::{Value, json};

/// Test store whose journal append is deliberately slow to verify tick latency
/// counters exclude persistence/serialization time.
struct SlowAppendStore {
    inner: MemoryWorldStore,
    delay: Duration,
}

#[async_trait]
impl WorldStore for SlowAppendStore {
    async fn load(&self) -> Result<Option<StoredWorld>, StoreError> {
        self.inner.load().await
    }

    async fn save(&self, snapshot: StoredWorld) -> Result<(), StoreError> {
        self.inner.save(snapshot).await
    }

    async fn save_checkpoint(&self, snapshot: StoredWorld) -> Result<(), StoreError> {
        self.inner.save_checkpoint(snapshot).await
    }

    async fn replace(&self, snapshot: StoredWorld) -> Result<(), StoreError> {
        self.inner.replace(snapshot).await
    }

    async fn clear(&self) -> Result<(), StoreError> {
        self.inner.clear().await
    }

    fn supports_journal(&self) -> bool {
        true
    }

    async fn append_delta(&self, delta: StoredDelta) -> Result<(), StoreError> {
        tokio::time::sleep(self.delay).await;
        self.inner.append_delta(delta).await
    }

    async fn load_journal(&self) -> Result<Vec<StoredDelta>, StoreError> {
        self.inner.load_journal().await
    }

    async fn journal_len(&self) -> Result<usize, StoreError> {
        self.inner.journal_len().await
    }
}

async fn get(app: &Router, uri: &str) -> TestResponse {
    send_json(app, Method::GET, uri, &[], None).await
}

async fn op_get(app: &Router, uri: &str) -> TestResponse {
    let good = bearer(common::OPERATOR_KEY);
    send_json(
        app,
        Method::GET,
        uri,
        &[("Authorization", good.as_str())],
        None,
    )
    .await
}

async fn op_post(app: &Router, uri: &str, headers: &[(&str, &str)], body: Value) -> TestResponse {
    let good = bearer(common::OPERATOR_KEY);
    let mut all: Vec<(&str, &str)> = vec![("Authorization", good.as_str())];
    all.extend_from_slice(headers);
    send_json(app, Method::POST, uri, &all, Some(body)).await
}

const LATENCY_HISTOGRAM_KEYS: [&str; 10] = [
    "tick_batch_total_ms",
    "tick_wait_save_lock_ms",
    "tick_wait_world_lock_ms",
    "tick_work_ms",
    "ticks_per_batch",
    "tick_backlog_ticks",
    "persist_save_lock_wait_ms",
    "persist_serialize_ms",
    "persist_store_save_ms",
    "persist_total_ms",
];

fn assert_latency_histograms_shape(latency: &Value) {
    let histograms = &latency["histograms"];
    let object = histograms
        .as_object()
        .unwrap_or_else(|| panic!("runtime.latency.histograms must be object: {latency}"));
    assert_eq!(object.len(), LATENCY_HISTOGRAM_KEYS.len());
    for key in LATENCY_HISTOGRAM_KEYS {
        let entry = object
            .get(key)
            .unwrap_or_else(|| panic!("missing histogram {key}: {latency}"));
        for field in ["count", "sum", "min", "max", "p50", "p95", "p99"] {
            assert!(
                entry[field].is_u64(),
                "histogram {key}.{field} must be u64: {entry}"
            );
        }
    }
}

#[tokio::test]
async fn economy_metrics_requires_operator_auth_redacts_and_caches_by_revision() {
    let (app, state) = test_app(5001).await;
    let alice = create_profile(&app, "Secret Trader Name", "standard").await;
    let (_, _) = select_profile(&app, &alice, false).await;

    let missing = get(&app, "/api/operator/economy/metrics").await;
    assert_eq!(missing.status, StatusCode::UNAUTHORIZED);
    let wrong = send_json(
        &app,
        Method::GET,
        "/api/operator/economy/metrics",
        &[("Authorization", "Bearer nope")],
        None,
    )
    .await;
    assert_eq!(wrong.status, StatusCode::FORBIDDEN);

    let builds_before = state
        .read_model_builds
        .load(std::sync::atomic::Ordering::Relaxed);
    let first = op_get(&app, "/api/operator/economy/metrics").await;
    assert_eq!(first.status, StatusCode::OK, "{:?}", first.json);
    let body = &first.json;
    assert_eq!(body["auth_class"], "operator_bearer");
    assert_eq!(body["redaction"], "aggregate_only_no_pii");
    assert_eq!(body["cache"]["hit"], false);
    assert_eq!(body["cache"]["max_entries"], 2);

    let (engine_supply, revision, world_time, world_time_ticks) = {
        let world = state.world.lock().await;
        (
            engine::economy::money_supply(&world),
            world.revision,
            world.world_time_ms,
            world.ticks_processed,
        )
    };
    assert_eq!(body["revision"], revision);
    assert_eq!(body["world_time_ms"], world_time);
    assert_eq!(body["money"]["conservation_ok"], true);
    assert_eq!(body["money"]["conservation_residual_cents"], 0);
    assert_eq!(body["money"]["total_cents"], engine_supply.total_cents);
    assert_eq!(
        body["money"]["external_net_inflow_cents"],
        engine_supply.external_net_inflow_cents
    );
    assert_eq!(
        body["money"]["external_issuance_cents"],
        engine_supply.external_issuance_cents
    );
    assert_eq!(body["population"]["profiles"]["active"], 1);
    assert_eq!(body["population"]["profiles"]["retired"], 0);
    assert!(body["population"]["agents"]["by_status"]["active"].is_number());
    assert!(
        body["wealth"]["participants"]
            .as_u64()
            .is_some_and(|n| n >= 1)
    );
    assert!(body["wealth"]["gini_bps"].is_i64());
    assert!(body["wealth"]["top_10_share_bps"].is_i64());
    assert!(body["wealth"]["p50_net_worth_cents"].is_i64());
    assert!(body["fees"]["house_fees_cents"].is_i64());
    assert_eq!(body["venues"]["window"], "retained_tape");
    assert!(body["venues"]["by_venue"]["market"].is_object());
    assert!(body["market_quality"]["catalog_skus"].as_u64().is_some());
    assert!(body["market_quality"]["tradable_skus"].as_u64().is_some());
    assert!(body["market_quality"]["coverage_bps"].is_i64());
    assert!(body["market_quality"]["volatility_bps"].is_i64());
    assert!(body["supply"]["live_units"].is_u64());
    assert!(body["supply"]["float_units"].is_u64());
    assert!(body["activity"]["rivalry"]["npc_total_pairs"].is_u64());
    assert!(body["activity"]["news"]["articles"].is_u64());
    assert!(body["activity"]["npc_games"]["attempted"].is_u64());
    assert_eq!(body["activity"]["seasonality"]["now_ms"], world_time);
    assert_eq!(
        body["runtime"]["snapshot"]["schema_version"],
        engine::world::WORLD_SCHEMA_VERSION
    );
    assert!(body["runtime"]["latency"]["tick"]["batches_total"].is_u64());
    assert_latency_histograms_shape(&body["runtime"]["latency"]);
    assert_eq!(
        body["runtime"]["scheduler"]["total_actions"],
        world_bot_scheduler_total(&state).await
    );
    assert_eq!(
        body["runtime"]["deadlines"]["ticks"],
        world_deadline_ticks(&state).await
    );
    assert_eq!(world_time_ticks, 0);
    assert!(body["alerts"]["thresholds"]["gini_bps_warn"].is_i64());
    assert!(body["alerts"]["items"].is_array());
    // Fresh world is sane: no alerts.
    assert_eq!(body["alerts"]["items"], json!([]));
    assert_eq!(body["controls"]["paused"], false);
    assert_eq!(body["controls"]["max_step_ticks"], 240);

    // Repeated read in the same revision is served from cache without rebuild.
    let second = op_get(&app, "/api/operator/economy/metrics").await;
    assert_eq!(second.status, StatusCode::OK);
    assert_eq!(second.json["cache"]["hit"], true);
    assert_eq!(second.json["revision"], revision);
    let builds_after = state
        .read_model_builds
        .load(std::sync::atomic::Ordering::Relaxed);
    assert_eq!(builds_after, builds_before + 1);

    // No secrets, profile names/ids or cookie material leak.
    let text = second.json.to_string();
    assert!(!text.contains("Secret Trader Name"));
    assert!(!text.contains(&alice));
    assert!(!text.contains(common::OPERATOR_KEY));
    assert!(!text.contains("cookie"));
    assert!(!text.contains("vault_session"));

    // Mutating the world revision invalidates the cache entry and refreshes
    // aggregate quantities exactly.
    {
        let mut world = state.world.lock().await;
        world.record_tape_print(TapePrintInput {
            sku: "sticker-34_stack".to_string(),
            qty: 2,
            unit_price_cents: 1_000,
            gross_cents: 2_000,
            venue: Venue::Market,
            buyer_id: alice.clone(),
            seller_id: alice.clone(),
            side: Some(engine::market::OrderSide::Buy),
            trade_id: Some(1),
            order_id: None,
            maker_order_id: None,
            related_ids: Vec::new(),
            fee_cents: 25,
        });
        world.revision = world.revision.saturating_add(1);
    }
    let third = op_get(&app, "/api/operator/economy/metrics").await;
    assert_eq!(third.status, StatusCode::OK);
    assert_eq!(third.json["cache"]["hit"], false);
    assert_eq!(third.json["revision"], revision + 1);
    assert_eq!(third.json["venues"]["by_venue"]["market"]["fills"], 1);
    assert_eq!(third.json["venues"]["by_venue"]["market"]["qty"], 2);
    assert_eq!(
        third.json["venues"]["by_venue"]["market"]["volume_cents"],
        2_000
    );
    assert_eq!(third.json["venues"]["by_venue"]["market"]["fees_cents"], 25);
}

async fn world_bot_scheduler_total(state: &server::state::AppState) -> u64 {
    state
        .world
        .lock()
        .await
        .bot_scheduler_counters()
        .total_actions
}

async fn world_deadline_ticks(state: &server::state::AppState) -> u64 {
    state.world.lock().await.deadline_metrics().ticks
}

#[tokio::test]
async fn economy_metrics_exposes_tick_histograms_after_tick_once() {
    let (app, state) = test_app(5009).await;
    let alice = create_profile(&app, "Histogram Tester", "standard").await;
    let (_, _) = select_profile(&app, &alice, false).await;
    {
        let mut world = state.world.lock().await;
        let tick_ms = world.rules.tick_ms.max(1);
        let now = server::state::now_ms();
        world.last_clock_real_ms = now.saturating_sub(tick_ms.saturating_mul(2));
    }
    server::clock::tick_once(&state).await;

    let metrics = op_get(&app, "/api/operator/economy/metrics").await;
    assert_eq!(metrics.status, StatusCode::OK, "{:?}", metrics.json);
    let latency = &metrics.json["runtime"]["latency"];
    assert_eq!(latency["tick"]["batches_total"], 1);
    assert_latency_histograms_shape(latency);
    let histograms = &latency["histograms"];
    for key in [
        "tick_batch_total_ms",
        "tick_wait_save_lock_ms",
        "tick_wait_world_lock_ms",
        "tick_work_ms",
        "ticks_per_batch",
        "tick_backlog_ticks",
    ] {
        assert_eq!(histograms[key]["count"], 2, "{key}");
    }
    assert_eq!(histograms["ticks_per_batch"]["max"], 1);
    assert_eq!(histograms["ticks_per_batch"]["sum"], 2);
    assert_eq!(histograms["tick_backlog_ticks"]["min"], 1);
    assert_eq!(histograms["tick_backlog_ticks"]["max"], 2);
    assert_eq!(
        histograms["ticks_per_batch"]["sum"],
        latency["tick"]["ticks_total"]
    );
    assert_eq!(latency["tick"]["ticks_total"], 2);
}

#[tokio::test]
async fn economy_metrics_alerts_flag_conservation_anomaly() {
    let (app, state) = test_app(5002).await;
    let _alice = create_profile(&app, "Alert Tester", "casual").await;
    {
        let mut world = state.world.lock().await;
        world.economy.external_net_inflow_cents =
            world.economy.external_net_inflow_cents.saturating_add(7);
        world.revision = world.revision.saturating_add(1);
    }
    let response = op_get(&app, "/api/operator/economy/metrics").await;
    assert_eq!(response.status, StatusCode::OK, "{:?}", response.json);
    assert_eq!(response.json["money"]["conservation_ok"], false);
    assert_eq!(response.json["money"]["conservation_residual_cents"], -7);
    let alerts = response.json["alerts"]["items"]
        .as_array()
        .expect("alerts items");
    let conservation = alerts
        .iter()
        .find(|alert| alert["code"] == "conservation_residual")
        .expect("conservation alert");
    assert_eq!(conservation["severity"], "critical");
    assert_eq!(conservation["observed"], -7);
    assert_eq!(conservation["threshold"], 0);
    let text = response.json.to_string();
    assert!(!text.contains("Alert Tester"));
    assert!(!text.contains(common::OPERATOR_KEY));
}

#[tokio::test]
async fn economy_controls_pause_step_resume_idempotency_bounds_and_ticks() {
    let (app, state) = test_app(5003).await;
    // Keep the soft deadline above shared-runner wall-clock scheduling jitter
    // so this test verifies step/accounting behavior without parallel-load
    // flakiness.
    {
        let mut world = state.world.lock().await;
        world.rules.simulation.scheduler.tick_deadline_ms = 2_000;
    }
    let alice = create_profile(&app, "Control Tester", "standard").await;
    let (_cookie, _) = select_profile(&app, &alice, false).await;
    // Warm the simulation once so the measured step covers steady-state tick
    // work rather than one-time debug initialization.
    {
        let mut world = state.world.lock().await;
        world.advance_ticks(1);
        world.revision = world.revision.saturating_add(1);
    }

    // Auth required for controls.
    let unauth = send_json(
        &app,
        Method::POST,
        "/api/operator/economy/pause",
        &[],
        Some(json!({ "paused": true, "confirm": "PAUSE" })),
    )
    .await;
    assert_eq!(unauth.status, StatusCode::UNAUTHORIZED);

    // Bad confirm rejected.
    let bad_confirm = op_post(
        &app,
        "/api/operator/economy/pause",
        &[],
        json!({ "paused": true, "confirm": "nope" }),
    )
    .await;
    assert_eq!(bad_confirm.status, StatusCode::BAD_REQUEST);
    assert_eq!(bad_confirm.json["error"]["code"], "confirmation_required");

    // Pause with idempotency key.
    let paused = op_post(
        &app,
        "/api/operator/economy/pause",
        &[("X-Idempotency-Key", "pause-key-1")],
        json!({ "paused": true, "confirm": "PAUSE" }),
    )
    .await;
    assert_eq!(paused.status, StatusCode::OK, "{:?}", paused.json);
    assert_eq!(paused.json["paused"], true);
    assert_eq!(paused.json["changed"], true);
    let paused_revision = paused.json["revision"].as_u64().expect("revision");
    let paused_world_time = paused.json["world_time_ms"].as_i64().expect("world_time");
    assert_eq!(
        op_get(&app, "/api/operator/economy/metrics").await.json["controls"]["paused"],
        true
    );

    // Same key + same body replays without changing revision.
    let replay = op_post(
        &app,
        "/api/operator/economy/pause",
        &[("X-Idempotency-Key", "pause-key-1")],
        json!({ "paused": true, "confirm": "PAUSE" }),
    )
    .await;
    assert_eq!(replay.status, StatusCode::OK);
    assert_eq!(replay.json, paused.json);

    // Same key + different body conflicts.
    let reused = op_post(
        &app,
        "/api/operator/economy/pause",
        &[("X-Idempotency-Key", "pause-key-1")],
        json!({ "paused": false, "confirm": "RESUME" }),
    )
    .await;
    assert_eq!(reused.status, StatusCode::CONFLICT);
    assert_eq!(reused.json["error"]["code"], "idempotency_key_reused");

    // Paused world does not advance via wall-clock ticker; reads stay safe.
    let before_tick = {
        let world = state.world.lock().await;
        (world.world_time_ms, world.ticks_processed)
    };
    server::clock::tick_once(&state).await;
    let after_tick = {
        let world = state.world.lock().await;
        (world.world_time_ms, world.ticks_processed)
    };
    assert_eq!(before_tick, after_tick);
    let reads_safe = op_get(&app, "/api/operator/economy/metrics").await;
    assert_eq!(reads_safe.status, StatusCode::OK);
    assert_eq!(reads_safe.json["world_time_ms"], paused_world_time);
    assert_eq!(reads_safe.json["revision"], paused_revision);

    // Step requires typed confirm, bounded ticks and paused state.
    let bad_step_confirm = op_post(
        &app,
        "/api/operator/economy/step",
        &[],
        json!({ "ticks": 2, "confirm": "nope" }),
    )
    .await;
    assert_eq!(bad_step_confirm.status, StatusCode::BAD_REQUEST);
    assert_eq!(
        bad_step_confirm.json["error"]["code"],
        "confirmation_required"
    );
    for bad_ticks in [0u64, 241u64] {
        let response = op_post(
            &app,
            "/api/operator/economy/step",
            &[],
            json!({ "ticks": bad_ticks, "confirm": "STEP" }),
        )
        .await;
        assert_eq!(response.status, StatusCode::BAD_REQUEST, "{bad_ticks}");
        assert_eq!(response.json["error"]["code"], "invalid_ticks");
    }

    let stepped = op_post(
        &app,
        "/api/operator/economy/step",
        &[("X-Idempotency-Key", "step-key-1")],
        json!({ "ticks": 2, "confirm": "STEP" }),
    )
    .await;
    assert_eq!(stepped.status, StatusCode::OK, "{:?}", stepped.json);
    assert_eq!(stepped.json["ticks"], 2);
    assert_eq!(stepped.json["paused"], true);
    let tick_ms = {
        let world = state.world.lock().await;
        world.rules.tick_ms
    };
    assert_eq!(
        stepped.json["world_time_ms"].as_i64().unwrap(),
        paused_world_time + 2 * tick_ms as i64
    );
    let after_step = {
        let world = state.world.lock().await;
        (world.world_time_ms, world.ticks_processed)
    };
    assert_eq!(after_step.0, paused_world_time + 2 * tick_ms as i64);
    assert_eq!(after_step.1, before_tick.1 + 2);

    // Tick latency counters record the executed tick work only (actual ticks)
    // and must not be inflated into a false deadline alert by commit persistence.
    let metrics_after_step = op_get(&app, "/api/operator/economy/metrics").await;
    assert_eq!(metrics_after_step.status, StatusCode::OK);
    let tick_latency = &metrics_after_step.json["runtime"]["latency"]["tick"];
    assert_eq!(tick_latency["batches_total"], 1);
    assert_eq!(tick_latency["ticks_total"], 2);
    assert!(tick_latency["max_ms"].as_u64().is_some());
    assert_latency_histograms_shape(&metrics_after_step.json["runtime"]["latency"]);
    let alerts = metrics_after_step.json["alerts"]["items"]
        .as_array()
        .expect("alerts");
    assert!(
        !alerts
            .iter()
            .any(|alert| alert["code"] == "tick_deadline_exceeded"),
        "manual step must not raise tick_deadline_exceeded: {alerts:?}"
    );

    // Replay does not advance again.
    let replay_step = op_post(
        &app,
        "/api/operator/economy/step",
        &[("X-Idempotency-Key", "step-key-1")],
        json!({ "ticks": 2, "confirm": "STEP" }),
    )
    .await;
    assert_eq!(replay_step.status, StatusCode::OK);
    assert_eq!(replay_step.json, stepped.json);
    {
        let world = state.world.lock().await;
        assert_eq!(world.world_time_ms, after_step.0);
        assert_eq!(world.ticks_processed, after_step.1);
    }

    // Resume requires RESUME and restores time advance capability.
    let bad_resume = op_post(
        &app,
        "/api/operator/economy/pause",
        &[],
        json!({ "paused": false, "confirm": "PAUSE" }),
    )
    .await;
    assert_eq!(bad_resume.status, StatusCode::BAD_REQUEST);
    let resumed = op_post(
        &app,
        "/api/operator/economy/pause",
        &[("X-Idempotency-Key", "resume-key-1")],
        json!({ "paused": false, "confirm": "RESUME" }),
    )
    .await;
    assert_eq!(resumed.status, StatusCode::OK, "{:?}", resumed.json);
    assert_eq!(resumed.json["paused"], false);
    assert_eq!(resumed.json["changed"], true);

    // Step while not paused is rejected fail-closed.
    let not_paused = op_post(
        &app,
        "/api/operator/economy/step",
        &[],
        json!({ "ticks": 1, "confirm": "STEP" }),
    )
    .await;
    assert_eq!(not_paused.status, StatusCode::CONFLICT);
    assert_eq!(not_paused.json["error"]["code"], "paused_required");
}

#[tokio::test]
async fn economy_pause_survives_journal_replay_and_restart() {
    let store = Arc::new(MemoryWorldStore::new());
    let (app, _state) = common::test_app_with_store(5006, Arc::clone(&store)).await;
    let _ = create_profile(&app, "Journal Pause", "standard").await;

    let paused = op_post(
        &app,
        "/api/operator/economy/pause",
        &[("X-Idempotency-Key", "journal-pause")],
        json!({ "paused": true, "confirm": "PAUSE" }),
    )
    .await;
    assert_eq!(paused.status, StatusCode::OK, "{:?}", paused.json);

    // The journal delta must explicitly set operator_paused (not rely on serde default).
    let journal = store.load_journal().await.expect("load journal");
    assert!(
        !journal.is_empty(),
        "pause commit should append a journal delta"
    );
    let last_delta = journal
        .last()
        .expect("journal row")
        .decoded_delta()
        .expect("decode delta");
    assert_eq!(
        last_delta.sets.get("operator_paused"),
        Some(&json!(true)),
        "pause journal delta must persist operator_paused: {last_delta:?}"
    );

    // Simulated restart materializes baseline + journal deltas; pause stays set.
    let (restarted_app, restarted_state) =
        common::test_app_with_store(5006, Arc::clone(&store)).await;
    assert!(restarted_state.world.lock().await.operator_paused);
    let metrics = op_get(&restarted_app, "/api/operator/economy/metrics").await;
    assert_eq!(metrics.status, StatusCode::OK);
    assert_eq!(metrics.json["controls"]["paused"], true);
    let before = {
        let world = restarted_state.world.lock().await;
        (world.world_time_ms, world.ticks_processed)
    };
    server::clock::tick_once(&restarted_state).await;
    {
        let world = restarted_state.world.lock().await;
        assert_eq!((world.world_time_ms, world.ticks_processed), before);
    }

    // Resume delta must remove the skipped flag and survive another replay.
    let resumed = op_post(
        &restarted_app,
        "/api/operator/economy/pause",
        &[("X-Idempotency-Key", "journal-resume")],
        json!({ "paused": false, "confirm": "RESUME" }),
    )
    .await;
    assert_eq!(resumed.status, StatusCode::OK, "{:?}", resumed.json);
    let journal = store.load_journal().await.expect("load journal");
    let last_delta = journal
        .last()
        .expect("journal row")
        .decoded_delta()
        .expect("decode delta");
    assert!(
        last_delta
            .removes
            .iter()
            .any(|name| name == "operator_paused"),
        "resume journal delta must remove skipped operator_paused: {last_delta:?}"
    );
    assert!(
        !last_delta.sets.contains_key("operator_paused"),
        "resume delta should not explicitly set false for a skipped field"
    );
    let (_, final_state) = common::test_app_with_store(5006, Arc::clone(&store)).await;
    assert!(!final_state.world.lock().await.operator_paused);

    // Full snapshot serialization also preserves paused true (checkpoint path).
    let snapshot = {
        let mut world = final_state.world.lock().await;
        world.operator_paused = true;
        world.revision = world.revision.saturating_add(1);
        world.to_snapshot_value().expect("snapshot value")
    };
    assert_eq!(snapshot["operator_paused"], true);
    let decoded =
        engine::world::World::from_snapshot_value(snapshot).expect("decode paused snapshot");
    assert!(decoded.operator_paused);
}

#[tokio::test]
async fn economy_step_latency_excludes_slow_commit_persistence() {
    let store_delay_ms = 2_000u64;
    let store = Arc::new(SlowAppendStore {
        inner: MemoryWorldStore::new(),
        delay: Duration::from_millis(store_delay_ms),
    });
    let state = server::bootstrap::bootstrap_with_store(
        common::test_config(5008),
        Arc::clone(&store) as Arc<dyn WorldStore>,
    )
    .await
    .expect("bootstrap slow store app");
    let app = server::app::build_router(state.clone());
    let _alice = create_profile(&app, "Slow Store", "standard").await;
    {
        let mut world = state.world.lock().await;
        world.rules.simulation.scheduler.tick_deadline_ms = store_delay_ms;
        world.advance_ticks(1);
        world.revision = world.revision.saturating_add(1);
    }
    let paused = op_post(
        &app,
        "/api/operator/economy/pause",
        &[],
        json!({ "paused": true, "confirm": "PAUSE" }),
    )
    .await;
    assert_eq!(paused.status, StatusCode::OK, "{:?}", paused.json);
    let stepped = op_post(
        &app,
        "/api/operator/economy/step",
        &[],
        json!({ "ticks": 2, "confirm": "STEP" }),
    )
    .await;
    assert_eq!(stepped.status, StatusCode::OK, "{:?}", stepped.json);
    let metrics = op_get(&app, "/api/operator/economy/metrics").await;
    assert_eq!(metrics.status, StatusCode::OK);
    let tick = &metrics.json["runtime"]["latency"]["tick"];
    assert_eq!(tick["batches_total"], 1);
    assert_eq!(tick["ticks_total"], 2);
    assert!(
        tick["max_ms"]
            .as_u64()
            .is_some_and(|ms| ms < store_delay_ms),
        "tick latency must exclude the {store_delay_ms}ms journal append: {tick}"
    );
    assert!(
        metrics.json["runtime"]["latency"]["commit_max_ms"]
            .as_u64()
            .is_some_and(|ms| ms >= store_delay_ms),
        "slow journal commit should still be visible in commit latency: {:?}",
        metrics.json["runtime"]["latency"]
    );
    let alerts = metrics.json["alerts"]["items"].as_array().expect("alerts");
    assert!(
        !alerts
            .iter()
            .any(|alert| alert["code"] == "tick_deadline_exceeded"),
        "slow persistence must not trigger tick_deadline_exceeded: {alerts:?}"
    );
}

#[tokio::test]
async fn economy_paused_world_blocks_session_select_catchup_and_steps() {
    let (app, state) = test_app(5007).await;
    let alice = create_profile(&app, "Paused Select", "standard").await;

    let paused = op_post(
        &app,
        "/api/operator/economy/pause",
        &[],
        json!({ "paused": true, "confirm": "PAUSE" }),
    )
    .await;
    assert_eq!(paused.status, StatusCode::OK, "{:?}", paused.json);

    let (baseline_time, baseline_ticks, tick_ms) = {
        let mut world = state.world.lock().await;
        let tick_ms = world.rules.tick_ms;
        // Simulate elapsed wall time since pause without advancing ticks.
        world.last_clock_real_ms = world
            .last_clock_real_ms
            .saturating_sub(tick_ms.saturating_mul(10));
        world.revision = world.revision.saturating_add(1);
        (world.world_time_ms, world.ticks_processed, tick_ms)
    };

    // No active session before select: paused session select must not catch up.
    let (_, selected) = select_profile(&app, &alice, false).await;
    assert_eq!(selected["offline"]["ticks"], 0);
    {
        let world = state.world.lock().await;
        assert_eq!(world.world_time_ms, baseline_time);
        assert_eq!(world.ticks_processed, baseline_ticks);
        assert!(world.catchup_progress.is_none());
        assert!(!world.active_session.as_ref().expect("session").catching_up);
    }
    assert!(state.catchup_task.lock().await.is_none());

    // Defensive catch-up step/finish guards must not advance while paused.
    let now = server::state::now_ms();
    {
        let mut world = state.world.lock().await;
        let session = world.active_session.clone().expect("session");
        world.active_session.as_mut().expect("session").catching_up = true;
        world.catchup_progress = Some(engine::sim::catchup::CatchupProgress {
            profile_id: alice.clone(),
            session_id: session.id,
            origin: engine::sim::catchup::CatchupOrigin::Session,
            start_world_ms: baseline_time,
            target_world_time_ms: baseline_time + tick_ms * 10,
            total_ticks: 10,
            processed_ticks: 0,
            ..engine::sim::catchup::CatchupProgress::default()
        });
        let step = world.advance_catchup_step(5);
        assert_eq!(step.processed_ticks, 0);
        assert_eq!(step.total_ticks, 10);
        assert!(!step.done);
        assert_eq!(world.world_time_ms, baseline_time);
        assert_eq!(world.ticks_processed, baseline_ticks);
        assert!(world.finish_deferred_catchup(now).is_none());
        assert!(world.catchup_progress.is_some());
        world.catchup_progress = None;
        world.active_session.as_mut().expect("session").catching_up = false;
    }

    // Explicit bounded operator step still works while paused and stays paused.
    let stepped = op_post(
        &app,
        "/api/operator/economy/step",
        &[],
        json!({ "ticks": 2, "confirm": "STEP" }),
    )
    .await;
    assert_eq!(stepped.status, StatusCode::OK, "{:?}", stepped.json);
    assert_eq!(stepped.json["paused"], true);
    {
        let world = state.world.lock().await;
        assert_eq!(world.world_time_ms, baseline_time + tick_ms * 2);
        assert_eq!(world.ticks_processed, baseline_ticks + 2);
        assert!(world.operator_paused);
    }
}

#[tokio::test]
async fn economy_controls_fail_closed_during_catchup() {
    let (app, state) = test_app(5005).await;
    let _ = create_profile(&app, "Catchup Tester", "standard").await;
    {
        let mut world = state.world.lock().await;
        world.active_session = None;
        world.catchup_progress = Some(engine::sim::catchup::CatchupProgress {
            origin: engine::sim::catchup::CatchupOrigin::RestartOffline,
            ..engine::sim::catchup::CatchupProgress::default()
        });
        world.operator_paused = true;
        world.revision = world.revision.saturating_add(1);
    }
    let pause = op_post(
        &app,
        "/api/operator/economy/pause",
        &[],
        json!({ "paused": false, "confirm": "RESUME" }),
    )
    .await;
    assert_eq!(pause.status, StatusCode::CONFLICT);
    assert_eq!(pause.json["error"]["code"], "catching_up");
    let step = op_post(
        &app,
        "/api/operator/economy/step",
        &[],
        json!({ "ticks": 1, "confirm": "STEP" }),
    )
    .await;
    assert_eq!(step.status, StatusCode::CONFLICT);
    assert_eq!(step.json["error"]["code"], "catching_up");
    let population = op_post(
        &app,
        "/api/operator/economy/population",
        &[],
        json!({ "mode": "scale", "confirm": "SCALE" }),
    )
    .await;
    assert_eq!(population.status, StatusCode::CONFLICT);
    assert_eq!(population.json["error"]["code"], "catching_up");
}

#[tokio::test]
async fn economy_population_control_respects_t28a_config_bounds_and_idempotency() {
    let (app, state) = test_app(5004).await;
    let _ = create_profile(&app, "Pop Tester", "standard").await;

    // Default curated config has population disabled -> fail closed.
    let disabled = op_post(
        &app,
        "/api/operator/economy/population",
        &[],
        json!({ "mode": "seed", "confirm": "SEED", "stress": false }),
    )
    .await;
    assert_eq!(disabled.status, StatusCode::CONFLICT);
    assert_eq!(disabled.json["error"]["code"], "population_disabled");

    // Invalid confirm/mode/bounds.
    let bad_confirm = op_post(
        &app,
        "/api/operator/economy/population",
        &[],
        json!({ "mode": "seed", "confirm": "SCALE" }),
    )
    .await;
    assert_eq!(bad_confirm.status, StatusCode::BAD_REQUEST);
    assert_eq!(bad_confirm.json["error"]["code"], "confirmation_required");
    let bad_mode = op_post(
        &app,
        "/api/operator/economy/population",
        &[],
        json!({ "mode": "wipe", "confirm": "WIPE" }),
    )
    .await;
    assert_eq!(bad_mode.status, StatusCode::BAD_REQUEST);
    assert_eq!(bad_mode.json["error"]["code"], "invalid_request");

    // Enable a tiny valid T28a population configuration on the world rules.
    {
        let mut world = state.world.lock().await;
        let pop = &mut world.rules.simulation.population;
        pop.enabled = true;
        pop.include_founders = false;
        pop.bands = domain::content::agent::AGENT_ARCHETYPES
            .iter()
            .map(|archetype| ((*archetype).to_string(), 1_u32))
            .collect();
        pop.stress_multiplier_bps = 10_000;
        pop.max_active = 8;
        pop.max_archived = 16;
        pop.max_births_per_tick = 2;
        world.revision = world.revision.saturating_add(1);
    }

    let seeded = op_post(
        &app,
        "/api/operator/economy/population",
        &[("X-Idempotency-Key", "seed-key-1")],
        json!({ "mode": "seed", "confirm": "SEED", "stress": false }),
    )
    .await;
    assert_eq!(seeded.status, StatusCode::OK, "{:?}", seeded.json);
    assert_eq!(seeded.json["mode"], "seed");
    let seeded_active = seeded.json["active_agents_after"]
        .as_u64()
        .expect("active after");
    let seeded_before = seeded.json["active_agents_before"]
        .as_u64()
        .expect("active before");
    assert_eq!(
        seeded_active - seeded_before,
        seeded.json["active_delta"].as_u64().unwrap()
    );
    assert!(seeded_active >= 8);
    assert!(
        seeded.json["by_archetype"]["market_maker"]
            .as_u64()
            .unwrap()
            >= 1
    );
    assert!(
        seeded.json["warning"]
            .as_str()
            .is_some_and(|text| text.contains("reset"))
    );

    // Replay same key does not seed again; new key fails closed.
    let replay = op_post(
        &app,
        "/api/operator/economy/population",
        &[("X-Idempotency-Key", "seed-key-1")],
        json!({ "mode": "seed", "confirm": "SEED", "stress": false }),
    )
    .await;
    assert_eq!(replay.status, StatusCode::OK);
    assert_eq!(replay.json, seeded.json);
    let again = op_post(
        &app,
        "/api/operator/economy/population",
        &[],
        json!({ "mode": "seed", "confirm": "SEED", "stress": false }),
    )
    .await;
    assert_eq!(again.status, StatusCode::CONFLICT);
    assert_eq!(
        again.json["error"]["code"],
        "population_already_initialized"
    );

    // Scale respects max_births_per_tick/max_active config. Remove one agent
    // state? Instead use a config with one extra deficit: increase band and
    // call scale; births capped at max_births_per_tick=2.
    {
        let mut world = state.world.lock().await;
        world.rules.simulation.population.max_active =
            u32::try_from(seeded_active + 4).unwrap_or(100_000);
        world
            .rules
            .simulation
            .population
            .bands
            .insert("market_maker".to_string(), 3);
        world.revision = world.revision.saturating_add(1);
    }
    let mm_after_seed = seeded.json["by_archetype"]["market_maker"]
        .as_u64()
        .expect("market maker after seed");
    let scaled = op_post(
        &app,
        "/api/operator/economy/population",
        &[("X-Idempotency-Key", "scale-key-1")],
        json!({ "mode": "scale", "confirm": "SCALE" }),
    )
    .await;
    assert_eq!(scaled.status, StatusCode::OK, "{:?}", scaled.json);
    assert_eq!(scaled.json["mode"], "scale");
    assert_eq!(scaled.json["active_delta"], 2);
    assert_eq!(
        scaled.json["active_agents_after"].as_u64(),
        Some(seeded_active + 2)
    );
    assert_eq!(
        scaled.json["by_archetype"]["market_maker"].as_u64(),
        Some(mm_after_seed + 2)
    );

    // Metrics reflect seeded lifecycle and active population.
    let metrics = op_get(&app, "/api/operator/economy/metrics").await;
    assert_eq!(metrics.status, StatusCode::OK);
    assert_eq!(
        metrics.json["population"]["agents"]["active"].as_u64(),
        Some(seeded_active + 2)
    );
    assert_eq!(
        metrics.json["population"]["agents"]["by_archetype"]["market_maker"].as_u64(),
        Some(mm_after_seed + 2)
    );
    assert_eq!(metrics.json["population"]["agents"]["births_total"], 2);

    // Scale validates the T28a config fail-closed before mutating.
    {
        let mut world = state.world.lock().await;
        let before = world.active_agent_count();
        world.rules.simulation.population.max_active = 0;
        world.revision = world.revision.saturating_add(1);
        assert_eq!(world.active_agent_count(), before);
    }
    let invalid_scale = op_post(
        &app,
        "/api/operator/economy/population",
        &[("X-Idempotency-Key", "scale-invalid-key")],
        json!({ "mode": "scale", "confirm": "SCALE" }),
    )
    .await;
    assert_eq!(invalid_scale.status, StatusCode::BAD_REQUEST);
    assert_eq!(invalid_scale.json["error"]["code"], "invalid_request");
    assert_eq!(
        state.world.lock().await.active_agent_count() as u64,
        seeded_active + 2
    );

    // Restore valid config and exercise lifecycle death/archived status count.
    {
        let mut world = state.world.lock().await;
        world.rules.simulation.population.max_active =
            u32::try_from(seeded_active + 4).unwrap_or(100_000);
        let firm_id = world
            .bots
            .bots
            .values()
            .find(|bot| bot.is_active() && bot.archetype != "market_maker")
            .expect("retirable agent")
            .id
            .clone();
        assert!(world.retire_agent(&firm_id, server::state::now_ms()));
        world.revision = world.revision.saturating_add(1);
    }
    let metrics_after_death = op_get(&app, "/api/operator/economy/metrics").await;
    assert_eq!(metrics_after_death.status, StatusCode::OK);
    assert!(
        metrics_after_death.json["population"]["agents"]["deaths_total"]
            .as_u64()
            .is_some_and(|n| n >= 1)
    );
    assert!(
        metrics_after_death.json["population"]["agents"]["by_status"]["retired"]
            .as_u64()
            .is_some_and(|n| n >= 1)
    );
    assert!(
        metrics_after_death.json["population"]["agents"]["archived"]
            .as_u64()
            .is_some_and(|n| n >= 1)
    );
}
