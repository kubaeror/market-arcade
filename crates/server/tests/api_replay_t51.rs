//! Task T51: operator-auth replay debugger trace endpoint and offline CLI.

mod common;

use axum::Router;
use axum::http::{Method, StatusCode};
use common::{bearer, create_profile, send_json, test_app};
use engine::event_log::CommandLogMeta;
use serde_json::Value;

async fn op_get(app: &Router, uri: &str) -> common::TestResponse {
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

async fn get(app: &Router, uri: &str) -> common::TestResponse {
    send_json(app, Method::GET, uri, &[], None).await
}

#[tokio::test]
#[allow(clippy::too_many_lines)]
async fn event_trace_requires_operator_lists_names_usd_redacts_and_reconstructs() {
    let (app, state) = test_app(551).await;

    let missing = get(&app, "/api/operator/economy/trace").await;
    assert_eq!(missing.status, StatusCode::UNAUTHORIZED);
    let wrong = send_json(
        &app,
        Method::GET,
        "/api/operator/economy/trace",
        &[("Authorization", "Bearer wrong-token")],
        None,
    )
    .await;
    assert_eq!(wrong.status, StatusCode::FORBIDDEN);

    let alice = create_profile(&app, "Alice Trace", "standard").await;

    // Capture one command with a SKU reference and a secret-like reference via
    // the same engine log path used by server commits, then verify the trace
    // resolves the catalog name and redacts the secret.
    let (sku_id, sku_name, first_revision) = {
        let mut world = state.world.lock().await;
        let first_revision = world.revision;
        let sku_id = state
            .catalog
            .skus
            .iter()
            .find(|sku| world.catalog.display_name_for_sku(&sku.id).is_some())
            .map(|sku| sku.id.clone())
            .expect("curated catalog has a named SKU");
        let sku_name = world
            .catalog
            .display_name_for_sku(&sku_id)
            .expect("catalog display name");
        let marker = world.persistence_marker();
        let base_revision = world.revision;
        world.operator_paused = true;
        world.revision = world.revision.saturating_add(1);
        let delta = world
            .delta_since(&marker, base_revision)
            .expect("delta")
            .expect("pause delta");
        let meta = CommandLogMeta::new("debug.catalog")
            .with_account(&alice)
            .with_venue("operator")
            .with_ref("sku", &sku_id)
            .with_ref("session_token", "SECRET-TOKEN-999")
            .with_ref("profile_id", &alice);
        let mut log = state
            .event_log
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        log.record_command(&meta, &delta, &world)
            .expect("debug command records");
        (sku_id, sku_name, first_revision)
    };

    let trace = op_get(&app, "/api/operator/economy/trace?limit=10").await;
    assert_eq!(trace.status, StatusCode::OK, "{:?}", trace.json);
    let body = &trace.json;
    assert_eq!(body["auth_class"], "operator_bearer");
    assert_eq!(body["redaction"], "aggregate_trace_no_secrets");
    assert_eq!(body["reconstruction"]["matches_live_world"], true);
    assert_eq!(body["has_more"], false);
    assert!(body["projection"]["entry_count"].as_u64().unwrap_or(0) >= 2);
    let items = body["items"].as_array().expect("items");
    assert!(items.first().is_some());

    let profile_entry = items
        .iter()
        .find(|item| item["command"] == "profile.create")
        .expect("profile.create trace entry");
    assert_eq!(profile_entry["account_id"], alice);
    assert_eq!(profile_entry["account_name"], "Alice Trace");
    assert_eq!(profile_entry["venue"], Value::Null);
    let deltas = profile_entry["account_deltas"]
        .as_array()
        .expect("account deltas");
    assert!(deltas.first().is_some());
    for delta in deltas {
        assert!(delta["amount_cents"].is_i64());
        let amount_usd = delta["amount_usd"].as_str().expect("USD amount");
        assert!(amount_usd.starts_with('$'), "{amount_usd}");
        assert!(
            delta["balance_after_usd"]
                .as_str()
                .is_some_and(|value| value.starts_with('$'))
        );
    }

    let debug_entry = items
        .iter()
        .find(|item| item["command"] == "debug.catalog")
        .expect("debug.catalog entry");
    assert_eq!(debug_entry["venue"], "operator");
    assert_eq!(debug_entry["account_name"], "Alice Trace");
    assert_eq!(debug_entry["resolved_refs"]["sku"], sku_name.as_str());
    assert_eq!(debug_entry["refs"]["sku"], sku_id.as_str());
    assert_eq!(debug_entry["refs"]["session_token"], "<redacted>");

    let rendered = body.to_string();
    for forbidden in [
        common::OPERATOR_KEY,
        common::SESSION_SECRET,
        "SECRET-TOKEN-999",
        "vault_session",
        "cookie",
    ] {
        assert!(
            !rendered.contains(forbidden),
            "trace response leaked forbidden material `{forbidden}`"
        );
    }

    // Filter by command and profile.
    let filtered = op_get(
        &app,
        &format!("/api/operator/economy/trace?command=debug.catalog&profile_id={alice}"),
    )
    .await;
    assert_eq!(filtered.status, StatusCode::OK);
    let filtered_items = filtered.json["items"].as_array().expect("filtered items");
    assert_eq!(filtered_items.len(), 1);
    assert_eq!(filtered_items[0]["command"], "debug.catalog");

    // Reconstruct the state at the first committed revision and verify it
    // differs from the live world.
    let historical = op_get(
        &app,
        &format!("/api/operator/economy/trace?revision={first_revision}"),
    )
    .await;
    assert_eq!(historical.status, StatusCode::OK, "{:?}", historical.json);
    assert_eq!(
        historical.json["reconstruction"]["requested_revision"],
        first_revision
    );
    assert_eq!(
        historical.json["reconstruction"]["revision"],
        first_revision
    );
    assert_eq!(
        historical.json["reconstruction"]["matches_live_world"],
        false
    );
    assert!(historical.json["reconstruction"]["tick"].as_u64().is_some());

    let by_tick = op_get(
        &app,
        &format!(
            "/api/operator/economy/trace?tick={}",
            historical.json["reconstruction"]["tick"]
                .as_u64()
                .unwrap_or(0)
        ),
    )
    .await;
    assert_eq!(by_tick.status, StatusCode::OK, "{:?}", by_tick.json);

    let unavailable = op_get(&app, "/api/operator/economy/trace?revision=999999").await;
    assert_eq!(unavailable.status, StatusCode::NOT_FOUND);
    assert_eq!(
        unavailable.json["error"]["code"],
        "trace_revision_unavailable"
    );
    let invalid = op_get(&app, "/api/operator/economy/trace?revision=abc").await;
    assert_eq!(invalid.status, StatusCode::BAD_REQUEST);
    assert_eq!(invalid.json["error"]["code"], "invalid_request");
    let both = op_get(&app, "/api/operator/economy/trace?revision=1&tick=1").await;
    assert_eq!(both.status, StatusCode::BAD_REQUEST);

    // Offline CLI renders the same bounded/redacted trace from the serialized
    // log, resolving catalog names when --data-dir is supplied.
    let log_bytes = {
        let log = state
            .event_log
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        log.to_json_bytes().expect("serialize replay log")
    };
    let temp = tempfile::tempdir().expect("tempdir");
    let log_path = temp.path().join("replay-log.json");
    std::fs::write(&log_path, &log_bytes).expect("write replay log");
    let output = server::admin::run_trace_cli(&server::admin::TraceOptions {
        log_path: log_path.clone(),
        data_dir: Some(common::curated_data_dir()),
        revision: None,
        tick: None,
        json: false,
    })
    .expect("trace CLI renders");
    for needle in [
        "profile.create",
        "debug.catalog",
        "Alice Trace",
        "$",
        &sku_name,
    ] {
        assert!(
            output.contains(needle),
            "CLI trace missing `{needle}`: {output}"
        );
    }
    for forbidden in [
        "SECRET-TOKEN-999",
        common::OPERATOR_KEY,
        common::SESSION_SECRET,
    ] {
        assert!(
            !output.contains(forbidden),
            "CLI trace leaked `{forbidden}`"
        );
    }
    assert!(output.contains("<redacted>"));
    let json_output = server::admin::run_trace_cli(&server::admin::TraceOptions {
        log_path,
        data_dir: Some(common::curated_data_dir()),
        revision: Some(first_revision),
        tick: None,
        json: true,
    })
    .expect("trace CLI JSON renders");
    let parsed: Value = serde_json::from_str(&json_output).expect("CLI JSON");
    assert_eq!(parsed["reconstruction"]["matches_live_world"], false);
    assert!(
        parsed["items"]
            .as_array()
            .is_some_and(|items| !items.is_empty())
    );
}

#[tokio::test]
async fn operator_controls_are_logged_and_world_reset_rebuilds_log() {
    let (app, state) = test_app(552).await;
    let _alice = create_profile(&app, "Alice Controls", "standard").await;

    let good = bearer(common::OPERATOR_KEY);
    let pause = send_json(
        &app,
        Method::POST,
        "/api/operator/economy/pause",
        &[("Authorization", good.as_str())],
        Some(serde_json::json!({"paused": true, "confirm": "PAUSE"})),
    )
    .await;
    assert_eq!(pause.status, StatusCode::OK, "{:?}", pause.json);
    let trace = op_get(
        &app,
        "/api/operator/economy/trace?command=operator.economy.pause",
    )
    .await;
    assert_eq!(trace.status, StatusCode::OK);
    assert_eq!(trace.json["items"].as_array().map(Vec::len), Some(1));
    assert_eq!(trace.json["reconstruction"]["matches_live_world"], true);

    let reset = send_json(
        &app,
        Method::POST,
        "/api/operator/world/reset",
        &[("Authorization", good.as_str())],
        Some(serde_json::json!({"confirm": "RESET", "seed": 552})),
    )
    .await;
    assert_eq!(reset.status, StatusCode::OK, "{:?}", reset.json);
    let after_reset = op_get(&app, "/api/operator/economy/trace").await;
    assert_eq!(after_reset.status, StatusCode::OK);
    assert_eq!(after_reset.json["items"].as_array().map(Vec::len), Some(0));
    assert_eq!(
        after_reset.json["reconstruction"]["matches_live_world"],
        true
    );
    let world = state.world.lock().await;
    assert_eq!(after_reset.json["revision"], world.revision);
}
