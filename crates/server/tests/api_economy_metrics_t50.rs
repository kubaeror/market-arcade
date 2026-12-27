//! Task T50: operator economy metrics/alerts cache, redaction and controls.

#![allow(clippy::too_many_lines)]

mod common;

use axum::Router;
use axum::http::{Method, StatusCode};
use common::{TestResponse, bearer, create_profile, select_profile, send_json, test_app};
use domain::enums::Venue;
use engine::tape::TapePrintInput;
use serde_json::{Value, json};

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
    let alice = create_profile(&app, "Control Tester", "standard").await;
    let (_cookie, _) = select_profile(&app, &alice, false).await;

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
}
