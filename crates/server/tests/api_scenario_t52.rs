//! Task T52: config-gated operator scenario runner and capped/redacted
//! telemetry export routes, defaults unchanged without flags and live-world
//! isolation.

#![allow(clippy::too_many_lines)]

mod common;

use std::path::Path;
use std::sync::Arc;

use axum::Router;
use axum::http::{Method, StatusCode};
use engine::event_log::world_fingerprint;
use persistence::MemoryWorldStore;
use serde_json::{Value, json};
use server::app::build_router;
use server::bootstrap::bootstrap_with_store;

fn write_scenario_data_dir(
    dir: &Path,
    scenario_enabled: bool,
    telemetry_enabled: bool,
    max_scenarios: u16,
) -> anyhow::Result<()> {
    let source = common::curated_data_dir();
    std::fs::create_dir_all(dir.join("content"))?;
    std::fs::copy(source.join("catalog.json"), dir.join("catalog.json"))?;
    for stem in domain::content::CONTENT_FILES {
        let mut text =
            std::fs::read_to_string(source.join("content").join(format!("{stem}.json")))?;
        if stem == "config" {
            let mut value: Value = serde_json::from_str(&text)?;
            let root = value.as_object_mut().expect("config object");
            let simulation = root
                .entry("simulation")
                .or_insert_with(|| json!({}))
                .as_object_mut()
                .expect("simulation object");
            simulation.insert(
                "scenario".to_string(),
                json!({
                    "enabled": scenario_enabled,
                    "max_scenarios": max_scenarios,
                    "max_concurrent_runs": 1,
                    "max_days": 2,
                    "max_events_per_run": 100
                }),
            );
            simulation.insert(
                "telemetry".to_string(),
                json!({
                    "enabled": telemetry_enabled,
                    "sample_interval_ticks": 1,
                    "max_events_per_tick": 50,
                    "retention_ticks": 1,
                    "max_series": 16
                }),
            );
            text = serde_json::to_string(&value)?;
        }
        std::fs::write(dir.join("content").join(format!("{stem}.json")), text)?;
    }
    Ok(())
}

fn bands(count: u32) -> Value {
    let mut map = serde_json::Map::new();
    for archetype in domain::content::AGENT_ARCHETYPES {
        map.insert(archetype.to_string(), json!(count));
    }
    Value::Object(map)
}

fn scenario_spec(id: &str, seed: u64, preset: Option<u64>, band_count: u32) -> Value {
    let mut spec = json!({
        "id": id,
        "seed": seed,
        "days": 1,
        "population": {
            "enabled": true,
            "include_founders": false,
            "bands": bands(band_count)
        },
        "rules": {
            "tick_ms": 43_200_000,
            "max_profiles": 24
        }
    });
    if let Some(preset) = preset {
        spec["speed"] = json!(preset);
    }
    spec
}

async fn enabled_app(
    seed: u64,
    telemetry: bool,
    max_scenarios: u16,
) -> (Router, server::state::AppState) {
    let temp = tempfile::tempdir().expect("tempdir");
    write_scenario_data_dir(temp.path(), true, telemetry, max_scenarios).expect("fixture");
    // Keep the tempdir alive for bootstrap data loading only; the loaded state
    // owns its data, so the directory can be dropped after bootstrap.
    let config = common::test_config_with_dir(seed, temp.path().to_path_buf());
    let state = bootstrap_with_store(config, Arc::new(MemoryWorldStore::new()))
        .await
        .expect("bootstrap scenario app");
    let app = build_router(state.clone());
    (app, state)
}

async fn op_post(app: &Router, uri: &str, body: Value) -> common::TestResponse {
    let good = common::bearer(common::OPERATOR_KEY);
    common::send_json(
        app,
        Method::POST,
        uri,
        &[("Authorization", good.as_str())],
        Some(body),
    )
    .await
}

async fn world_state(app_state: &server::state::AppState) -> (u64, u64, Value) {
    let world = app_state.world.lock().await;
    (
        world.revision,
        world_fingerprint(&world).expect("fingerprint"),
        world.to_snapshot_value().expect("snapshot"),
    )
}

#[tokio::test]
async fn default_config_exposes_no_scenario_or_telemetry_api_or_state_delta() {
    let (app, state) = common::test_app(5521).await;
    let before = world_state(&state).await;
    let request = json!({"scenarios": [scenario_spec("alpha", 1, None, 1)]});

    let run = op_post(&app, "/api/operator/economy/scenarios/run", request.clone()).await;
    assert_eq!(run.status, StatusCode::NOT_FOUND);
    assert_eq!(run.json["error"]["code"], "not_found");
    let telemetry = op_post(&app, "/api/operator/economy/telemetry/export", request).await;
    assert_eq!(telemetry.status, StatusCode::NOT_FOUND);

    let after = world_state(&state).await;
    assert_eq!(after.0, before.0);
    assert_eq!(after.1, before.1);
    assert_eq!(after.2, before.2);
    // Existing operator API remains intact.
    let good = common::bearer(common::OPERATOR_KEY);
    let metrics = common::send_json(
        &app,
        Method::GET,
        "/api/operator/economy/metrics",
        &[("Authorization", good.as_str())],
        None,
    )
    .await;
    assert_eq!(metrics.status, StatusCode::OK);
}

#[tokio::test]
async fn scenario_runner_validates_runs_two_distinct_deterministic_isolated_worlds() {
    let (app, state) = enabled_app(5522, true, 2).await;
    let before = world_state(&state).await;

    // Auth required.
    let missing = common::send_json(
        &app,
        Method::POST,
        "/api/operator/economy/scenarios/run",
        &[],
        Some(json!({"scenarios": [scenario_spec("alpha", 1, None, 1)]})),
    )
    .await;
    assert_eq!(missing.status, StatusCode::UNAUTHORIZED);

    let alpha = scenario_spec("alpha", 11, None, 1);
    let beta = scenario_spec("beta", 12, Some(5), 2)
        .as_object()
        .cloned()
        .map(|mut spec| {
            spec.insert(
                "volatility".to_string(),
                json!({"daily_drift_max_bps": 1800, "max_tick_move_bps": 700}),
            );
            Value::Object(spec)
        })
        .expect("object");
    let request = json!({"scenarios": [alpha.clone(), beta.clone()]});
    let first = op_post(&app, "/api/operator/economy/scenarios/run", request.clone()).await;
    assert_eq!(first.status, StatusCode::OK, "{:?}", first.json);
    assert_eq!(first.json["count"], 2);
    assert_eq!(first.json["redaction"], "aggregate_only_no_pii");
    assert_eq!(first.json["live_world_untouched"], true);
    let results = first.json["results"].as_array().expect("results");
    assert_eq!(results.len(), 2);
    assert_eq!(results[0]["scenario_id"], "alpha");
    assert_eq!(results[1]["scenario_id"], "beta");
    assert_eq!(results[0]["metrics"]["ticks_processed"], 2);
    assert_eq!(results[0]["metrics"]["conservation_ok"], true);
    assert_eq!(results[1]["metrics"]["conservation_ok"], true);
    assert_ne!(
        results[0]["metrics"]["state_fingerprint"],
        results[1]["metrics"]["state_fingerprint"]
    );
    assert_ne!(
        results[0]["metrics"]["population_bands"],
        results[1]["metrics"]["population_bands"]
    );
    assert_ne!(results[0]["metrics"], results[1]["metrics"]);
    assert!(results[0].get("telemetry").is_none());
    assert!(results[1].get("telemetry").is_none());

    // Deterministic repeated run and isolated live world.
    let second = op_post(&app, "/api/operator/economy/scenarios/run", request.clone()).await;
    assert_eq!(second.status, StatusCode::OK);
    assert_eq!(second.json, first.json);
    let after = world_state(&state).await;
    assert_eq!(after.0, before.0);
    assert_eq!(after.1, before.1);
    assert_eq!(after.2, before.2);

    // Strict schema/range validation failures are structured.
    let unknown = op_post(
        &app,
        "/api/operator/economy/scenarios/run",
        json!({"scenarios": [{"id": "bad", "seed": 1, "days": 1, "unknown": true}]}),
    )
    .await;
    assert_eq!(unknown.status, StatusCode::BAD_REQUEST);
    assert_eq!(unknown.json["error"]["code"], "invalid_scenario");
    let bad_days = op_post(
        &app,
        "/api/operator/economy/scenarios/run",
        json!({"scenarios": [{"id": "bad", "seed": 1, "days": 0}]}),
    )
    .await;
    assert_eq!(bad_days.status, StatusCode::BAD_REQUEST);
    assert_eq!(bad_days.json["error"]["code"], "invalid_scenario");
    let bad_speed = op_post(
        &app,
        "/api/operator/economy/scenarios/run",
        json!({"scenarios": [{"id": "bad", "seed": 1, "days": 1, "speed": 999}]}),
    )
    .await;
    assert_eq!(bad_speed.status, StatusCode::BAD_REQUEST);
    let bad_bands = op_post(
        &app,
        "/api/operator/economy/scenarios/run",
        json!({"scenarios": [{"id": "bad", "seed": 1, "days": 1, "population": {"enabled": true, "bands": {"nope": 1}}}]}),
    )
    .await;
    assert_eq!(bad_bands.status, StatusCode::BAD_REQUEST);
    let duplicate = op_post(
        &app,
        "/api/operator/economy/scenarios/run",
        json!({"scenarios": [alpha.clone(), alpha.clone()]}),
    )
    .await;
    assert_eq!(duplicate.status, StatusCode::BAD_REQUEST);
    assert_eq!(duplicate.json["error"]["code"], "invalid_scenario");
    let too_many = op_post(
        &app,
        "/api/operator/economy/scenarios/run",
        json!({"scenarios": [alpha.clone(), beta.clone(), scenario_spec("gamma", 13, None, 1)]}),
    )
    .await;
    assert_eq!(too_many.status, StatusCode::BAD_REQUEST);
    assert_eq!(too_many.json["error"]["code"], "scenario_limit_exceeded");

    // Live world still untouched after failed requests too.
    let after_failures = world_state(&state).await;
    assert_eq!(after_failures.1, before.1);

    // Capped/redacted deterministic telemetry export.
    let telemetry = op_post(
        &app,
        "/api/operator/economy/telemetry/export",
        json!({"scenarios": [alpha, beta]}),
    )
    .await;
    assert_eq!(telemetry.status, StatusCode::OK, "{:?}", telemetry.json);
    assert_eq!(telemetry.json["count"], 2);
    assert_eq!(telemetry.json["redaction"], "aggregate_only_no_pii");
    assert_eq!(telemetry.json["format_version"], 1);
    let exports = telemetry.json["exports"].as_array().expect("exports");
    assert_eq!(exports.len(), 2);
    for export in exports {
        assert_eq!(export["redaction"], "aggregate_only_no_pii");
        let samples = export["samples"].as_array().expect("samples");
        assert!(samples.len() <= 1);
        assert_eq!(export["truncated"], true);
        assert_eq!(export["samples_total"], 2);
        assert!(
            samples
                .windows(2)
                .all(|pair| pair[0]["tick"].as_u64() < pair[1]["tick"].as_u64())
        );
    }
    let telemetry_text = telemetry.json.to_string();
    for forbidden in [
        common::OPERATOR_KEY,
        common::SESSION_SECRET,
        "cookie",
        "session",
        "token",
        "profile_id",
        "name",
    ] {
        assert!(
            !telemetry_text.to_ascii_lowercase().contains(forbidden),
            "telemetry export leaked `{forbidden}`"
        );
    }
    assert!(telemetry_text.len() < 256 * 1024 * 2 + 2048);
    let alpha_export = op_post(
        &app,
        "/api/operator/economy/telemetry/export",
        json!({"scenarios": [scenario_spec("alpha", 11, None, 1)]}),
    )
    .await;
    assert_eq!(alpha_export.status, StatusCode::OK);
    assert_eq!(alpha_export.json["exports"][0], exports[0]);
    let after_telemetry = world_state(&state).await;
    assert_eq!(after_telemetry.0, before.0);
    assert_eq!(after_telemetry.1, before.1);
    assert_eq!(after_telemetry.2, before.2);
}

#[tokio::test]
async fn telemetry_route_is_gated_independently_of_scenario_route() {
    let temp = tempfile::tempdir().expect("tempdir");
    write_scenario_data_dir(temp.path(), true, false, 2).expect("fixture");
    let config = common::test_config_with_dir(5523, temp.path().to_path_buf());
    let state = bootstrap_with_store(config, Arc::new(MemoryWorldStore::new()))
        .await
        .expect("bootstrap");
    let app = build_router(state);
    let request = json!({"scenarios": [scenario_spec("alpha", 11, None, 1)]});
    let run = op_post(&app, "/api/operator/economy/scenarios/run", request.clone()).await;
    assert_eq!(run.status, StatusCode::OK, "{:?}", run.json);
    let telemetry = op_post(&app, "/api/operator/economy/telemetry/export", request).await;
    assert_eq!(telemetry.status, StatusCode::NOT_FOUND);
}
