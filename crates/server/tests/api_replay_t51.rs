//! Task T51: operator-auth replay debugger trace endpoint and offline CLI.

mod common;

use axum::Router;
use axum::http::{Method, StatusCode};
use common::{bearer, create_profile, select_profile, send_json, test_app};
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
async fn event_trace_requires_operator_lists_real_commits_names_usd_redacts_and_reconstructs() {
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

    let (checkpoint_revision, checkpoint_tick) = {
        let log = state
            .event_log
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        (log.checkpoint_revision, log.checkpoint_tick)
    };
    // Real server commit through the normal commit/log path: advance the world
    // tick counter/time once so the checkpoint tick (0) has only later entries.
    state
        .commit_mutation_command("test.tick_probe", |world| {
            world.ticks_processed = world.ticks_processed.saturating_add(1);
            world.world_time_ms = world
                .world_time_ms
                .saturating_add(world.rules.tick_ms.max(1));
            world.revision = world.revision.saturating_add(1);
            Ok(())
        })
        .await
        .expect("tick probe commit");

    let alice = create_profile(&app, "Alice Trace", "standard").await;
    let (cookie, _select) = select_profile(&app, &alice, false).await;
    let cookie_token = cookie
        .split_once('=')
        .map_or(cookie.as_str(), |(_, value)| value);
    let (sku_id, sku_name, base_id, base_name) = {
        let world = state.world.lock().await;
        let sku = state
            .catalog
            .skus
            .iter()
            .find(|sku| world.is_sku_tradable(&sku.id))
            .expect("curated catalog has a tradable SKU");
        let sku_name = world
            .catalog
            .display_name_for_sku(&sku.id)
            .expect("catalog display name");
        let base_name = world
            .catalog
            .display_name_for_sku(&sku.base_id)
            .unwrap_or_else(|| sku.base_id.clone());
        (sku.id.clone(), sku_name, sku.base_id.clone(), base_name)
    };

    // Real market order commit carrying explicit SKU/base metadata.
    let order = send_json(
        &app,
        Method::POST,
        "/api/market/orders",
        &[("Cookie", cookie.as_str())],
        Some(serde_json::json!({
            "kind": "limit",
            "side": "buy",
            "sku": sku_id,
            "price_cents": 1,
            "qty": 1
        })),
    )
    .await;
    assert_eq!(
        order.status,
        StatusCode::OK,
        "order failed: {:?}",
        order.json
    );

    let trace = op_get(&app, "/api/operator/economy/trace?limit=10").await;
    assert_eq!(trace.status, StatusCode::OK, "{:?}", trace.json);
    let body = &trace.json;
    assert_eq!(body["auth_class"], "operator_bearer");
    assert_eq!(body["redaction"], "aggregate_trace_no_secrets");
    assert_eq!(body["reconstruction"]["matches_live_world"], true);
    assert_eq!(body["has_more"], false);
    assert!(body["projection"]["entry_count"].as_u64().unwrap_or(0) >= 4);
    let items = body["items"].as_array().expect("items");
    assert_ne!(items.len(), 0);
    assert!(items.iter().all(|item| item.get("delta").is_none()));

    let profile_entry = items
        .iter()
        .find(|item| item["command"] == "profile.create")
        .expect("profile.create trace entry");
    assert_eq!(profile_entry["venue"], "profiles");
    assert_eq!(profile_entry["account_id"], alice);
    assert_eq!(profile_entry["account_name"], "Alice Trace");
    let deltas = profile_entry["account_deltas"]
        .as_array()
        .expect("account deltas");
    assert_ne!(deltas.len(), 0);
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

    let order_entry = items
        .iter()
        .find(|item| item["command"] == "market.order.create")
        .expect("market.order.create trace entry");
    assert_eq!(order_entry["venue"], "market");
    assert_eq!(order_entry["account_id"], alice);
    assert_eq!(order_entry["account_name"], "Alice Trace");
    assert_eq!(order_entry["refs"]["sku"], sku_id.as_str());
    assert_eq!(order_entry["refs"]["base_id"], base_id.as_str());
    assert_eq!(order_entry["resolved_refs"]["sku"], sku_name.as_str());
    assert_eq!(order_entry["resolved_refs"]["base_id"], base_name.as_str());
    assert_eq!(order_entry["amount_cents"], 1);
    assert_eq!(order_entry["amount_usd"], "$0.01");
    let order_revision = order_entry["revision"].as_u64().expect("order revision");
    let order_tick = order_entry["tick"].as_u64().expect("order tick");

    // Secrets/cookies/auth headers from real requests never appear in trace.
    let rendered = body.to_string();
    for forbidden in [
        common::OPERATOR_KEY,
        common::SESSION_SECRET,
        cookie.as_str(),
        cookie_token,
        "vault_session",
        "cookie",
        "authorization",
        "Bearer",
    ] {
        assert!(
            !rendered.contains(forbidden),
            "trace response leaked forbidden material `{forbidden}`"
        );
    }

    // Filters: command, venue, profile_id.
    let filtered = op_get(
        &app,
        &format!("/api/operator/economy/trace?command=market.order.create&profile_id={alice}"),
    )
    .await;
    assert_eq!(filtered.status, StatusCode::OK);
    let filtered_items = filtered.json["items"].as_array().expect("filtered items");
    assert_eq!(filtered_items.len(), 1);
    assert_eq!(filtered_items[0]["command"], "market.order.create");
    let venue_only = op_get(&app, "/api/operator/economy/trace?venue=market").await;
    assert_eq!(venue_only.status, StatusCode::OK);
    let venue_items = venue_only.json["items"].as_array().expect("venue items");
    assert_ne!(venue_items.len(), 0);
    assert!(venue_items.iter().all(|item| item["venue"] == "market"));

    // Pagination is bounded/stable and returns distinct pages.
    let first_page = op_get(&app, "/api/operator/economy/trace?limit=1").await;
    assert_eq!(first_page.status, StatusCode::OK);
    let first_items = first_page.json["items"].as_array().expect("page 1");
    assert_eq!(first_items.len(), 1);
    assert_eq!(first_page.json["has_more"], true);
    let cursor = first_page.json["next_cursor"]
        .as_str()
        .expect("next cursor");
    let second_page = op_get(
        &app,
        &format!("/api/operator/economy/trace?limit=1&cursor={cursor}"),
    )
    .await;
    assert_eq!(second_page.status, StatusCode::OK);
    let second_items = second_page.json["items"].as_array().expect("page 2");
    assert_eq!(second_items.len(), 1);
    assert_ne!(first_items[0]["seq"], second_items[0]["seq"]);

    // Historical checkpoint tick/revision equality (all retained entries are at
    // a later tick than the checkpoint, exercising the checkpoint fallback).
    let checkpoint_by_revision = op_get(
        &app,
        &format!("/api/operator/economy/trace?revision={checkpoint_revision}"),
    )
    .await;
    assert_eq!(
        checkpoint_by_revision.status,
        StatusCode::OK,
        "{:?}",
        checkpoint_by_revision.json
    );
    let checkpoint_by_tick = op_get(
        &app,
        &format!("/api/operator/economy/trace?tick={checkpoint_tick}"),
    )
    .await;
    assert_eq!(
        checkpoint_by_tick.status,
        StatusCode::OK,
        "{:?}",
        checkpoint_by_tick.json
    );
    for field in ["revision", "tick", "state_fingerprint"] {
        assert_eq!(
            checkpoint_by_revision.json["reconstruction"][field],
            checkpoint_by_tick.json["reconstruction"][field],
            "checkpoint {field} mismatch between revision/tick queries"
        );
    }
    assert_eq!(
        checkpoint_by_revision.json["reconstruction"]["revision"],
        checkpoint_revision
    );
    assert_eq!(
        checkpoint_by_revision.json["reconstruction"]["tick"],
        checkpoint_tick
    );
    assert_eq!(
        checkpoint_by_revision.json["reconstruction"]["matches_live_world"],
        false
    );

    // Historical latest-entry revision/tick equality.
    let by_revision = op_get(
        &app,
        &format!("/api/operator/economy/trace?revision={order_revision}"),
    )
    .await;
    assert_eq!(by_revision.status, StatusCode::OK, "{:?}", by_revision.json);
    let by_tick = op_get(
        &app,
        &format!("/api/operator/economy/trace?tick={order_tick}"),
    )
    .await;
    assert_eq!(by_tick.status, StatusCode::OK, "{:?}", by_tick.json);
    for field in [
        "revision",
        "tick",
        "state_fingerprint",
        "matches_live_world",
    ] {
        assert_eq!(
            by_revision.json["reconstruction"][field], by_tick.json["reconstruction"][field],
            "latest entry {field} mismatch between revision/tick queries"
        );
    }
    assert_eq!(
        by_revision.json["reconstruction"]["revision"],
        order_revision
    );
    assert_eq!(by_revision.json["reconstruction"]["tick"], order_tick);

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
        "market.order.create",
        "Alice Trace",
        "$0.01",
        &sku_name,
        &base_name,
    ] {
        assert!(
            output.contains(needle),
            "CLI trace missing `{needle}`: {output}"
        );
    }
    for forbidden in [
        "SECRET",
        common::OPERATOR_KEY,
        common::SESSION_SECRET,
        cookie.as_str(),
        cookie_token,
        "vault_session",
    ] {
        assert!(
            !output.contains(forbidden),
            "CLI trace leaked `{forbidden}`"
        );
    }
    let json_output = server::admin::run_trace_cli(&server::admin::TraceOptions {
        log_path,
        data_dir: Some(common::curated_data_dir()),
        revision: Some(checkpoint_revision),
        tick: None,
        json: true,
    })
    .expect("trace CLI JSON renders");
    let parsed: Value = serde_json::from_str(&json_output).expect("CLI JSON");
    assert_eq!(parsed["reconstruction"]["matches_live_world"], false);
    assert_eq!(parsed["reconstruction"]["revision"], checkpoint_revision);
    assert!(
        parsed["items"]
            .as_array()
            .is_some_and(|items| !items.is_empty())
    );
}

#[tokio::test]
async fn trace_reports_tick_unavailable_and_corrupt_or_oversized_logs() {
    let (app, state) = test_app(553).await;

    // Fresh log has checkpoint tick 0 and no entries: a future tick is
    // unavailable with the dedicated structured error.
    let unavailable_tick = op_get(&app, "/api/operator/economy/trace?tick=99").await;
    assert_eq!(unavailable_tick.status, StatusCode::NOT_FOUND);
    assert_eq!(
        unavailable_tick.json["error"]["code"],
        "trace_tick_unavailable"
    );

    let _alice = create_profile(&app, "Alice Corrupt", "standard").await;

    let original_total = {
        let mut log = state
            .event_log
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let original = log.total_bytes;
        log.total_bytes = original.saturating_add(1);
        original
    };
    let corrupt = op_get(&app, "/api/operator/economy/trace").await;
    assert_eq!(corrupt.status, StatusCode::BAD_REQUEST);
    assert_eq!(corrupt.json["error"]["code"], "invalid_event_log");

    {
        let mut log = state
            .event_log
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        log.total_bytes = original_total;
        log.max_bytes = 1;
    }
    let oversized = op_get(&app, "/api/operator/economy/trace").await;
    assert_eq!(oversized.status, StatusCode::BAD_REQUEST);
    assert_eq!(oversized.json["error"]["code"], "invalid_event_log");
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
    assert_eq!(trace.json["items"][0]["venue"], "operator");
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
