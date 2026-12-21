//! Route integration tests: health, bootstrap, profiles, sessions, speed,
//! `/api/me`, body limits and structured errors.

mod common;

use axum::Router;
use axum::http::{Method, StatusCode, header};
use common::{
    TestResponse, create_profile, select_profile, send_json, send_raw, session_cookie, test_app,
};
use serde_json::{Value, json};

async fn get(app: &Router, uri: &str) -> TestResponse {
    send_json(app, Method::GET, uri, &[], None).await
}

async fn get_cookie(app: &Router, uri: &str, cookie: &str) -> TestResponse {
    send_json(app, Method::GET, uri, &[("Cookie", cookie)], None).await
}

async fn post_cookie(
    app: &Router,
    uri: &str,
    cookie: Option<&str>,
    body: Option<Value>,
) -> TestResponse {
    match cookie {
        Some(value) => send_json(app, Method::POST, uri, &[("Cookie", value)], body).await,
        None => send_json(app, Method::POST, uri, &[], body).await,
    }
}

fn assert_bootstrap_body(bootstrap: &Value) {
    assert_eq!(bootstrap["catalog_version"], "1.0.0");
    assert_eq!(bootstrap["content_version"], "1.0.0");
    assert_eq!(bootstrap["catalog_counts"]["base_items"], 550);
    assert_eq!(bootstrap["catalog_counts"]["skus"], 4108);
    assert_eq!(bootstrap["content_counts"]["contacts"], 12);
    assert_eq!(bootstrap["content_counts"]["quests"], 271);
    assert_eq!(bootstrap["categories"].as_array().map(Vec::len), Some(16));
    assert_eq!(bootstrap["difficulties"].as_array().map(Vec::len), Some(3));
    let casual = &bootstrap["difficulties"][0];
    assert_eq!(casual["id"], "casual");
    assert_eq!(casual["starting_market_cents"], 100_000);
    assert_eq!(casual["starting_vault_cents"], 100_000);
    assert_eq!(casual["seller_fee_tiers"][0]["rate_bps"], 300);
    assert_eq!(bootstrap["difficulties"][1]["id"], "standard");
    assert_eq!(bootstrap["difficulties"][2]["id"], "hardcore");
    assert_eq!(bootstrap["clock"]["tick_ms"], 300_000);
    assert_eq!(
        bootstrap["clock"]["speed_presets"],
        json!([1, 5, 10, 25, 100, 250, 1000])
    );
    assert_eq!(bootstrap["clock"]["heartbeat_seconds"], 10);
    assert_eq!(bootstrap["clock"]["inactive_end_seconds"], 30);
    assert_eq!(bootstrap["active_session"], Value::Null);
    assert!(bootstrap["server_time_ms"].as_i64().unwrap_or(0) > 0);
}

#[tokio::test]
async fn health_bootstrap_and_not_found() {
    let (app, _state) = test_app(1).await;
    let health = get(&app, "/api/health").await;
    assert_eq!(health.status, StatusCode::OK);
    assert_eq!(health.json["status"], "ok");
    assert_eq!(health.json["version"], "0.1.0");
    assert_eq!(health.json["database"], "unavailable");

    let bootstrap = get(&app, "/api/bootstrap").await;
    assert_eq!(bootstrap.status, StatusCode::OK);
    assert_bootstrap_body(&bootstrap.json);

    let missing = get(&app, "/api/nope").await;
    assert_eq!(missing.status, StatusCode::NOT_FOUND);
    assert_eq!(missing.json["error"]["code"], "not_found");
    assert!(missing.json["error"]["message"].is_string());
}

#[tokio::test]
async fn request_body_limits_and_rejections_use_envelope() {
    let (app, _state) = test_app(1).await;
    let malformed = send_raw(
        &app,
        Method::POST,
        "/api/profiles",
        Some("application/json"),
        "{".to_string(),
    )
    .await;
    assert_eq!(malformed.status, StatusCode::BAD_REQUEST);
    assert_eq!(malformed.json["error"]["code"], "invalid_request");

    let no_content_type =
        send_raw(&app, Method::POST, "/api/profiles", None, "{}".to_string()).await;
    assert_eq!(no_content_type.status, StatusCode::UNSUPPORTED_MEDIA_TYPE);
    assert_eq!(
        no_content_type.json["error"]["code"],
        "unsupported_media_type"
    );

    let missing_field = send_raw(
        &app,
        Method::POST,
        "/api/profiles",
        Some("application/json"),
        "{}".to_string(),
    )
    .await;
    assert_eq!(missing_field.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(missing_field.json["error"]["code"], "invalid_request");

    let huge = format!("{{\"padding\":\"{}\"}}", "a".repeat(70 * 1024));
    let too_large = send_raw(
        &app,
        Method::POST,
        "/api/profiles",
        Some("application/json"),
        huge,
    )
    .await;
    assert_eq!(too_large.status, StatusCode::PAYLOAD_TOO_LARGE);
    assert_eq!(too_large.json["error"]["code"], "payload_too_large");
}

#[tokio::test]
async fn profiles_create_validate_and_list() {
    let (app, _state) = test_app(2).await;
    let empty = get(&app, "/api/profiles").await;
    assert_eq!(empty.status, StatusCode::OK);
    assert_eq!(empty.json["items"], json!([]));
    assert_eq!(empty.json["total"], 0);
    assert_eq!(empty.json["active_session"], Value::Null);

    let created = post_cookie(
        &app,
        "/api/profiles",
        None,
        Some(json!({ "name": "  Alice  ", "difficulty": "casual" })),
    )
    .await;
    assert_eq!(created.status, StatusCode::CREATED);
    assert_eq!(created.json["profile"]["id"], "p_0001");
    assert_eq!(created.json["profile"]["name"], "Alice");
    assert_eq!(created.json["profile"]["difficulty"], "casual");
    assert_eq!(created.json["profile"]["avatar"]["initials"], "A");
    assert_eq!(created.json["profile"]["net_worth_cents"], 200_000);
    assert!(created.json["revision"].as_u64().unwrap_or(0) >= 2);

    let bad_name = post_cookie(
        &app,
        "/api/profiles",
        None,
        Some(json!({ "name": "   ", "difficulty": "standard" })),
    )
    .await;
    assert_eq!(bad_name.status, StatusCode::BAD_REQUEST);
    assert_eq!(bad_name.json["error"]["code"], "invalid_name");
    let bad_difficulty = post_cookie(
        &app,
        "/api/profiles",
        None,
        Some(json!({ "name": "Bob", "difficulty": "nightmare" })),
    )
    .await;
    assert_eq!(bad_difficulty.status, StatusCode::BAD_REQUEST);
    assert_eq!(bad_difficulty.json["error"]["code"], "invalid_difficulty");
    let bad_avatar = post_cookie(
        &app,
        "/api/profiles",
        None,
        Some(json!({
            "name": "Bob",
            "difficulty": "standard",
            "avatar": { "initials": "TOOLONG", "color": "#fff" }
        })),
    )
    .await;
    assert_eq!(bad_avatar.status, StatusCode::BAD_REQUEST);
    assert_eq!(bad_avatar.json["error"]["code"], "invalid_avatar");
    let duplicate = post_cookie(
        &app,
        "/api/profiles",
        None,
        Some(json!({ "name": "alice", "difficulty": "standard" })),
    )
    .await;
    assert_eq!(duplicate.status, StatusCode::CONFLICT);
    assert_eq!(duplicate.json["error"]["code"], "profile_name_taken");

    let bob = post_cookie(
        &app,
        "/api/profiles",
        None,
        Some(json!({
            "name": "Bob",
            "difficulty": "hardcore",
            "avatar": { "initials": "b", "color": "#112233" }
        })),
    )
    .await;
    assert_eq!(bob.status, StatusCode::CREATED);
    assert_eq!(bob.json["profile"]["id"], "p_0002");
    assert_eq!(bob.json["profile"]["avatar"]["initials"], "B");
    assert_eq!(bob.json["profile"]["avatar"]["color"], "#112233");
    assert_eq!(bob.json["profile"]["net_worth_cents"], 20_000);

    let listed = get(&app, "/api/profiles").await;
    assert_eq!(listed.status, StatusCode::OK);
    assert_eq!(listed.json["total"], 2);
    assert_eq!(listed.json["items"][0]["name"], "Alice");
    assert_eq!(listed.json["items"][1]["name"], "Bob");
    assert_eq!(listed.json["active_session"], Value::Null);
}

#[tokio::test]
async fn profile_creation_conflicts_with_active_session() {
    let (app, _state) = test_app(2).await;
    create_profile(&app, "Alice", "casual").await;
    let (cookie, _) = select_profile(&app, "p_0001", false).await;
    let conflict = post_cookie(
        &app,
        "/api/profiles",
        None,
        Some(json!({ "name": "Carol", "difficulty": "standard" })),
    )
    .await;
    assert_eq!(conflict.status, StatusCode::CONFLICT);
    assert_eq!(conflict.json["error"]["code"], "session_active");
    assert_eq!(conflict.json["error"]["active_profile"]["id"], "p_0001");
    assert_eq!(conflict.json["error"]["active_profile"]["name"], "Alice");

    let bootstrap = get(&app, "/api/bootstrap").await;
    assert_eq!(bootstrap.json["active_session"]["profile_id"], "p_0001");
    let listed = get_cookie(&app, "/api/profiles", &cookie).await;
    assert_eq!(listed.json["active_session"]["profile_name"], "Alice");
}

#[tokio::test]
async fn session_me_cookie_tamper_and_status() {
    let (app, state) = test_app(3).await;
    let alice = create_profile(&app, "Alice", "standard").await;
    let no_auth = get(&app, "/api/me").await;
    assert_eq!(no_auth.status, StatusCode::UNAUTHORIZED);
    assert_eq!(no_auth.json["error"]["code"], "unauthorized");

    let selected = post_cookie(
        &app,
        "/api/session/select",
        None,
        Some(json!({ "profile_id": alice })),
    )
    .await;
    assert_eq!(selected.status, StatusCode::OK);
    assert_eq!(selected.json["session"]["profile_id"], alice);
    assert_eq!(selected.json["session"]["profile_name"], "Alice");
    assert_eq!(selected.json["session"]["speed"], 1);
    assert_eq!(selected.json["profile"]["name"], "Alice");
    assert!(
        selected.json["offline"]["elapsed_real_ms"]
            .as_i64()
            .unwrap_or(-1)
            >= 0
    );
    assert_eq!(
        selected.json["offline"]["game_ms"],
        selected.json["offline"]["elapsed_real_ms"]
    );
    assert!(selected.json["session"]["session_id"].as_str().is_some());
    let set_cookie = selected.headers[header::SET_COOKIE]
        .to_str()
        .expect("cookie");
    assert!(set_cookie.contains("HttpOnly"));
    assert!(set_cookie.contains("SameSite=Lax"));
    assert!(set_cookie.contains("Path=/"));
    let cookie = session_cookie(&selected.headers).expect("cookie pair");
    {
        let world = state.world.lock().await;
        assert_eq!(
            world.active_session.as_ref().map(|s| s.profile_id.as_str()),
            Some(alice.as_str())
        );
    }

    let me = get_cookie(&app, "/api/me", &cookie).await;
    assert_eq!(me.status, StatusCode::OK);
    assert_eq!(me.json["name"], "Alice");
    assert_eq!(me.json["difficulty"], "standard");
    assert_eq!(me.json["balances"]["market_cents"], 35_000);
    assert_eq!(me.json["balances"]["vault_cents"], 35_000);
    assert_eq!(me.json["net_worth_cents"], 70_000);
    assert_eq!(me.json["escrow"]["market_cents"], 0);
    assert_eq!(me.json["lockers"].as_array().map(Vec::len), Some(4));
    assert_eq!(me.json["lock_rules"]["purchase_lock_ms"], 1_800_000);
    assert_eq!(me.json["lock_rules"]["reward_lock_ms"], 21_600_000);
    assert_eq!(
        me.json["lock_rules"]["trade_lock_multiplier_default_bps"],
        10_000
    );
    assert_eq!(
        me.json["contacts"].as_object().map(serde_json::Map::len),
        Some(12)
    );
    assert_eq!(me.json["flags"], json!([]));
    assert_eq!(me.json["titles"], json!([]));
    assert_eq!(me.json["settings"], json!({}));

    let tampered = format!("{cookie}x");
    let tampered_me = get_cookie(&app, "/api/me", &tampered).await;
    assert_eq!(tampered_me.status, StatusCode::UNAUTHORIZED);
    assert_eq!(tampered_me.json["error"]["code"], "unauthorized");

    let status = get(&app, "/api/world/status").await;
    assert_eq!(status.status, StatusCode::OK);
    assert_eq!(status.json["active_profile_id"], alice);
    assert_eq!(status.json["active_profile_name"], "Alice");
    assert_eq!(status.json["speed"], 1);
    assert_eq!(status.json["active_session"]["profile_id"], alice);
    assert_eq!(status.json["catching_up"], false);
    assert_eq!(status.json["catalog_version"], "1.0.0");
    assert_eq!(status.json["content_version"], "1.0.0");
    assert!(status.json["world_time_ms"].as_i64().unwrap_or(0) > 0);
}

#[tokio::test]
async fn speed_heartbeat_and_tamper_rejection() {
    let (app, _state) = test_app(3).await;
    let alice = create_profile(&app, "Alice", "standard").await;
    let (cookie, selected) = select_profile(&app, &alice, false).await;

    let speed_no_auth =
        post_cookie(&app, "/api/world/speed", None, Some(json!({ "speed": 25 }))).await;
    assert_eq!(speed_no_auth.status, StatusCode::UNAUTHORIZED);
    let speed = post_cookie(
        &app,
        "/api/world/speed",
        Some(&cookie),
        Some(json!({ "speed": 25 })),
    )
    .await;
    assert_eq!(speed.status, StatusCode::OK);
    assert_eq!(speed.json["speed"], 25);
    assert!(
        speed.json["revision"].as_u64().unwrap_or(0) > selected["revision"].as_u64().unwrap_or(0)
    );
    let bad_speed = post_cookie(
        &app,
        "/api/world/speed",
        Some(&cookie),
        Some(json!({ "speed": 7 })),
    )
    .await;
    assert_eq!(bad_speed.status, StatusCode::BAD_REQUEST);
    assert_eq!(bad_speed.json["error"]["code"], "invalid_speed");

    let heartbeat = post_cookie(&app, "/api/session/heartbeat", Some(&cookie), None).await;
    assert_eq!(heartbeat.status, StatusCode::OK);
    assert_eq!(heartbeat.json["ok"], true);
    assert_eq!(heartbeat.json["session"]["profile_id"], alice);
    assert!(
        heartbeat.json["session"]["last_heartbeat_ms"]
            .as_i64()
            .unwrap_or(0)
            >= selected["session"]["started_at_ms"].as_i64().unwrap_or(0)
    );
    let tampered = format!("{cookie}x");
    let tampered_heartbeat =
        post_cookie(&app, "/api/session/heartbeat", Some(&tampered), None).await;
    assert_eq!(tampered_heartbeat.status, StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn session_conflict_replace_and_leave_flow() {
    let (app, _state) = test_app(3).await;
    let alice = create_profile(&app, "Alice", "standard").await;
    let bob = create_profile(&app, "Bob", "casual").await;
    let (alice_cookie, _) = select_profile(&app, &alice, false).await;

    let conflict = post_cookie(
        &app,
        "/api/session/select",
        None,
        Some(json!({ "profile_id": bob })),
    )
    .await;
    assert_eq!(conflict.status, StatusCode::CONFLICT);
    assert_eq!(conflict.json["error"]["code"], "session_active");
    assert_eq!(conflict.json["error"]["active_profile"]["id"], alice);
    assert_eq!(conflict.json["error"]["active_profile"]["name"], "Alice");

    let (bob_cookie, replaced) = select_profile(&app, &bob, true).await;
    assert_eq!(replaced["session"]["profile_id"], bob);
    assert_eq!(replaced["session"]["speed"], 1);
    assert_eq!(replaced["profile"]["name"], "Bob");
    let old_cookie = get_cookie(&app, "/api/me", &alice_cookie).await;
    assert_eq!(old_cookie.status, StatusCode::CONFLICT);
    assert_eq!(old_cookie.json["error"]["code"], "session_mismatch");

    let bob_me = get_cookie(&app, "/api/me", &bob_cookie).await;
    assert_eq!(bob_me.status, StatusCode::OK);
    assert_eq!(bob_me.json["name"], "Bob");
    assert_eq!(bob_me.json["difficulty"], "casual");
    assert_eq!(bob_me.json["balances"]["market_cents"], 100_000);
    let status = get(&app, "/api/world/status").await;
    assert_eq!(status.json["active_profile_id"], bob);
    assert_eq!(status.json["speed"], 1);

    let leave_no_auth = post_cookie(&app, "/api/session/leave", None, None).await;
    assert_eq!(leave_no_auth.status, StatusCode::UNAUTHORIZED);
    let leave = post_cookie(&app, "/api/session/leave", Some(&bob_cookie), None).await;
    assert_eq!(leave.status, StatusCode::OK);
    assert!(leave.json["session_ended_at_ms"].as_i64().is_some());
    let clear = leave.headers[header::SET_COOKIE]
        .to_str()
        .expect("clear cookie");
    assert!(clear.contains("Max-Age=0"));

    let status = get(&app, "/api/world/status").await;
    assert_eq!(status.json["active_session"], Value::Null);
    assert_eq!(status.json["active_profile_id"], Value::Null);
    assert_eq!(status.json["speed"], 1);
    let after_leave = get_cookie(&app, "/api/me", &bob_cookie).await;
    assert_eq!(after_leave.status, StatusCode::CONFLICT);
    assert_eq!(after_leave.json["error"]["code"], "no_active_session");
}

#[tokio::test]
async fn world_status_projects_idle_offline_time_read_only() {
    let (app, state) = test_app(3).await;
    let base = {
        let mut world = state.world.lock().await;
        world.last_clock_real_ms -= 60_000;
        world.world_time_ms
    };
    let status = get(&app, "/api/world/status").await;
    assert_eq!(status.status, StatusCode::OK);
    let projected = status.json["world_time_ms"].as_i64().expect("world time");
    assert!(
        projected >= base + 60_000,
        "idle status must project elapsed offline time ({projected} vs {base})"
    );
    let stored = state.world.lock().await.world_time_ms;
    assert_eq!(stored, base, "status projection must not mutate world time");
}
