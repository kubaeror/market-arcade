//! Faza 4 API tests: price alert targets, public profile showcase, daily
//! recap calendar and SSE notification delivery from world ticks.

mod common;

use std::time::Duration;

use axum::Router;
use axum::body::Body;
use axum::http::{Method, Request, StatusCode};
use common::{
    TestResponse, create_profile, select_profile, send_json, test_app, test_app_with_helpers,
};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use tower::ServiceExt;

async fn call(
    app: &Router,
    method: Method,
    uri: &str,
    cookie: Option<&str>,
    body: Option<Value>,
) -> TestResponse {
    let headers: Vec<(&str, &str)> = cookie.map(|c| vec![("Cookie", c)]).unwrap_or_default();
    send_json(app, method, uri, &headers, body).await
}

#[tokio::test]
#[allow(clippy::too_many_lines)]
async fn price_alert_targets_validate_persist_and_notify_on_tick() {
    let (app, state) = test_app_with_helpers(9401).await;
    let alice = create_profile(&app, "Alert Alice", "standard").await;
    let (cookie, select_body) = select_profile(&app, &alice, false).await;
    assert_eq!(select_body["profile"]["id"], alice.as_str());
    // Daily check-in streak fields are exposed on /api/me.
    let me = call(&app, Method::GET, "/api/me", Some(&cookie), None).await;
    assert_eq!(me.status, StatusCode::OK);
    assert_eq!(me.json["login_streak_days"], 0);
    assert_eq!(me.json["price_alerts"], json!([]));

    let unauth = call(&app, Method::GET, "/api/watchlist/alerts", None, None).await;
    assert_eq!(unauth.status, StatusCode::UNAUTHORIZED);

    let empty = call(
        &app,
        Method::POST,
        "/api/watchlist/alerts",
        Some(&cookie),
        Some(json!({ "sku": "sticker-34_stack" })),
    )
    .await;
    assert_eq!(empty.status, StatusCode::BAD_REQUEST);
    assert_eq!(empty.json["error"]["code"], "invalid_price");

    let unknown = call(
        &app,
        Method::POST,
        "/api/watchlist/alerts",
        Some(&cookie),
        Some(json!({ "sku": "missing-sku", "above_cents": 100 })),
    )
    .await;
    assert_eq!(unknown.status, StatusCode::NOT_FOUND);
    assert_eq!(unknown.json["error"]["code"], "sku_not_found");

    let set = call(
        &app,
        Method::POST,
        "/api/watchlist/alerts",
        Some(&cookie),
        Some(json!({
            "sku": "sticker-34_stack",
            "below_cents": 100_000,
            "above_cents": 200_000
        })),
    )
    .await;
    assert_eq!(set.status, StatusCode::OK, "set alert: {:?}", set.json);
    assert_eq!(set.json["total"], 1);
    assert_eq!(set.json["alert"]["sku"], "sticker-34_stack");
    assert_eq!(set.json["alert"]["above_cents"], 200_000);
    assert_eq!(set.json["alert"]["below_cents"], 100_000);
    let list = call(
        &app,
        Method::GET,
        "/api/watchlist/alerts",
        Some(&cookie),
        None,
    )
    .await;
    assert_eq!(list.status, StatusCode::OK);
    assert_eq!(list.json["items"].as_array().map(Vec::len), Some(1));
    let watchlist = call(&app, Method::GET, "/api/watchlist", Some(&cookie), None).await;
    assert_eq!(watchlist.json["total"], 1);

    // One test tick triggers the below target (threshold is far above price).
    let tick = call(
        &app,
        Method::POST,
        "/api/test/ticks",
        None,
        Some(json!({ "ticks": 1 })),
    )
    .await;
    assert_eq!(tick.status, StatusCode::OK, "tick: {:?}", tick.json);
    let me = call(&app, Method::GET, "/api/me", Some(&cookie), None).await;
    assert_eq!(me.json["login_streak_days"], 1);
    assert_eq!(me.json["best_login_streak_days"], 1);
    let notifications = me.json["recent_notifications"]
        .as_array()
        .expect("notifications");
    let target_alerts: Vec<&Value> = notifications
        .iter()
        .filter(|row| row["kind"] == "watchlist_target_alert")
        .collect();
    assert_eq!(target_alerts.len(), 1);
    assert!(
        target_alerts[0]["message"]
            .as_str()
            .is_some_and(|message| message.contains("fell to") && message.contains("target"))
    );
    // Another tick does not repeat the same crossing.
    drop(tick);
    let _ = call(
        &app,
        Method::POST,
        "/api/test/ticks",
        None,
        Some(json!({ "ticks": 1 })),
    )
    .await;
    let me = call(&app, Method::GET, "/api/me", Some(&cookie), None).await;
    let count = me.json["recent_notifications"]
        .as_array()
        .expect("notifications")
        .iter()
        .filter(|row| row["kind"] == "watchlist_target_alert")
        .count();
    assert_eq!(count, 1, "target alert must be idempotent per crossing");

    // Persisted in the world snapshot/profile state.
    {
        let world = state.world.lock().await;
        let profile = world.profile(&alice).expect("profile");
        assert_eq!(profile.price_alerts.len(), 1);
        assert!(profile.price_alerts.contains_key("sticker-34_stack"));
    }
    let removed = call(
        &app,
        Method::DELETE,
        "/api/watchlist/alerts/sticker-34_stack",
        Some(&cookie),
        None,
    )
    .await;
    assert_eq!(removed.status, StatusCode::OK);
    assert_eq!(removed.json["removed"], true);
    assert_eq!(removed.json["total"], 0);
}

#[tokio::test]
async fn public_profile_showcase_and_calendar_recaps() {
    let (app, state) = test_app(9402).await;
    let alice = create_profile(&app, "Showcase Alice", "casual").await;
    {
        let mut world = state.world.lock().await;
        world.record_tape_print(engine::tape::TapePrintInput {
            sku: "sticker-34_stack".to_string(),
            qty: 1,
            unit_price_cents: 120,
            gross_cents: 120,
            venue: domain::enums::Venue::VaultRetail,
            buyer_id: alice.clone(),
            seller_id: "house".to_string(),
            side: None,
            trade_id: None,
            order_id: None,
            maker_order_id: None,
            related_ids: vec!["promo_7".to_string()],
            fee_cents: 0,
        });
    }
    let public = call(
        &app,
        Method::GET,
        &format!("/api/profiles/{alice}/public"),
        None,
        None,
    )
    .await;
    assert_eq!(public.status, StatusCode::OK, "{:?}", public.json);
    let data = &public.json;
    assert_eq!(data["profile_id"], alice.as_str());
    assert_eq!(data["name"], "Showcase Alice");
    assert_eq!(data["difficulty"], "casual");
    assert_eq!(data["achievements_count"], 0);
    assert!(data["titles"].as_array().is_some());
    assert!(data["showcase"].as_array().is_some());
    assert!(data["recent_prints"].as_array().is_some());
    let first_print = &data["recent_prints"][0];
    assert_eq!(first_print["sku"], "sticker-34_stack");
    assert_eq!(first_print["related_ids"], json!(["promo_7"]));
    assert_eq!(data["login_streak_days"], 0);
    assert!(data.get("balances").is_none());
    assert!(data.get("notifications").is_none());
    assert!(data.get("watchlist").is_none());
    let missing = call(
        &app,
        Method::GET,
        "/api/profiles/p_missing/public",
        None,
        None,
    )
    .await;
    assert_eq!(missing.status, StatusCode::NOT_FOUND);

    // Daily recap card exposed through calendar.
    {
        let mut world = state.world.lock().await;
        let now = world.world_time_ms;
        world.news_on_day_boundary(now);
    }
    let calendar = call(&app, Method::GET, "/api/calendar", None, None).await;
    assert_eq!(calendar.status, StatusCode::OK);
    let recaps = calendar.json["daily_recaps"]
        .as_array()
        .expect("daily_recaps");
    assert!(!recaps.is_empty());
    assert!(
        recaps[0]["headline"]
            .as_str()
            .is_some_and(|h| h.contains("recap"))
    );
    assert!(recaps[0]["index_value_micros"].as_i64().is_some());
}

async fn next_sse_text(body: &mut Body) -> Option<String> {
    loop {
        let frame = tokio::time::timeout(Duration::from_millis(500), body.frame())
            .await
            .ok()??
            .ok()?;
        if let Ok(data) = frame.into_data() {
            return Some(String::from_utf8_lossy(&data).into_owned());
        }
    }
}

#[tokio::test]
#[allow(clippy::too_many_lines)]
async fn clock_tick_broadcasts_redacted_notifications_over_public_sse() {
    let (app, state) = test_app_with_helpers(9403).await;
    let alice = create_profile(&app, "SSE Alice", "standard").await;
    let bob = create_profile(&app, "SSE Bob", "standard").await;
    let (mut cookie, _) = select_profile(&app, &alice, false).await;
    let set = call(
        &app,
        Method::POST,
        "/api/watchlist/alerts",
        Some(&cookie),
        Some(json!({ "sku": "sticker-34_stack", "below_cents": 100_000 })),
    )
    .await;
    assert_eq!(set.status, StatusCode::OK);

    // Anonymous public SSE subscriber (no cookie) and a second subscriber with
    // another profile's cookie both observe only the public stream.
    let anonymous = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::GET)
                .uri("/api/events")
                .body(Body::empty())
                .expect("anonymous sse request"),
        )
        .await
        .expect("anonymous sse response");
    assert_eq!(anonymous.status(), StatusCode::OK);
    let mut anonymous_body = anonymous.into_body();
    let initial = next_sse_text(&mut anonymous_body)
        .await
        .expect("initial SSE frame");
    assert!(initial.contains("\"type\":\"revision\""), "{initial}");
    let (bob_cookie, _) = select_profile(&app, &bob, true).await;
    let (alice_cookie, _) = select_profile(&app, &alice, true).await;
    cookie = alice_cookie;
    let bob_stream = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::GET)
                .uri("/api/events")
                .header("Cookie", bob_cookie.as_str())
                .body(Body::empty())
                .expect("bob sse request"),
        )
        .await
        .expect("bob sse response");
    let mut bob_body = bob_stream.into_body();
    let _ = next_sse_text(&mut bob_body).await.expect("bob initial");

    let mut rx = state.events.subscribe();
    {
        let mut world = state.world.lock().await;
        // Backdate the real clock anchor so the next ticker pass crosses a tick.
        world.last_clock_real_ms = server::state::now_ms() - 320_000;
        // Clear daily notifications so the ticker event is unambiguous.
        if let Some(profile) = world.profile_mut(&alice) {
            profile.notifications.clear();
        }
    }
    server::clock::tick_once(&state).await;

    let mut saw_notification = false;
    let mut checked_rx = false;
    for _ in 0..8 {
        let Ok(value) = tokio::time::timeout(Duration::from_millis(200), rx.recv()).await else {
            break;
        };
        let Ok(value) = value else {
            break;
        };
        if value["type"] == "notification" {
            checked_rx = true;
            saw_notification = true;
            let serialized = value.to_string();
            assert!(
                value.get("notification").is_none()
                    && value.get("profile_id").is_none()
                    && value.get("message").is_none(),
                "public broadcast must be a generic invalidation hint: {serialized}"
            );
            assert!(
                !serialized.contains("watchlist_target_alert")
                    && !serialized.contains("Sticker | Banana")
                    && !serialized.contains("1000.00")
                    && !serialized.contains("Price target"),
                "private alert content must never leak publicly: {serialized}"
            );
            break;
        }
    }
    assert!(
        checked_rx && saw_notification,
        "tick notification hint expected"
    );

    for mut body in [anonymous_body, bob_body] {
        let mut saw_hint = false;
        while let Some(text) = next_sse_text(&mut body).await {
            if text.contains("\"type\":\"notification\"") {
                saw_hint = true;
                assert!(
                    !text.contains("watchlist_target_alert")
                        && !text.contains("Sticker | Banana")
                        && !text.contains("1000.00")
                        && !text.contains("Price target")
                        && !text.contains("\"notification\":"),
                    "public SSE leaked private notification payload: {text}"
                );
                break;
            }
        }
        assert!(
            saw_hint,
            "public SSE subscriber should receive generic hint"
        );
    }

    // Alice still receives her full private inbox entry through authenticated /api/me.
    let me = call(&app, Method::GET, "/api/me", Some(&cookie), None).await;
    assert_eq!(me.status, StatusCode::OK);
    let alerts: Vec<&Value> = me.json["recent_notifications"]
        .as_array()
        .expect("notifications")
        .iter()
        .filter(|row| row["kind"] == "watchlist_target_alert")
        .collect();
    assert!(!alerts.is_empty());
    assert!(
        alerts[0]["message"]
            .as_str()
            .is_some_and(|message| message.contains("target"))
    );
}
