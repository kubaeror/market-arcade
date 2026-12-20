#![allow(clippy::too_many_lines)]
//! Task 11 server tests: session lifecycle with deferred catch-up progress,
//! exact x1 catch-up, Offline Report endpoints, watchlist alerts during
//! catch-up, status extensions and SSE broadcast / quiet privacy smoke.

mod common;

use std::time::Duration;

use axum::Router;
use axum::http::{Method, StatusCode};
use common::{TestResponse, create_profile, select_profile, send_json, test_app};
use engine::world::World;
use serde_json::{Value, json};

async fn send(
    app: &Router,
    method: Method,
    uri: &str,
    cookie: Option<&str>,
    body: Option<Value>,
) -> TestResponse {
    match cookie {
        Some(cookie) => send_json(app, method, uri, &[("Cookie", cookie)], body).await,
        None => send_json(app, method, uri, &[], body).await,
    }
}

async fn get_cookie(app: &Router, uri: &str, cookie: &str) -> TestResponse {
    send(app, Method::GET, uri, Some(cookie), None).await
}

async fn post(app: &Router, uri: &str, cookie: Option<&str>, body: Value) -> TestResponse {
    send(app, Method::POST, uri, cookie, Some(body)).await
}

#[tokio::test]
async fn deferred_catchup_progress_offline_report_watchlist_alerts_and_status() {
    let (app, state) = test_app(81).await;
    let alice = create_profile(&app, "Offline Alice", "standard").await;
    let (cookie, _) = select_profile(&app, &alice, false).await;
    // Put a SKU on watchlist with a low remembered price so catch-up alerts.
    let sku = {
        let world = state.world.lock().await;
        world
            .catalog
            .skus
            .iter()
            .find(|(_, meta)| !meta.stackable)
            .map(|(sku, _)| sku.clone())
            .expect("sku")
    };
    let watch = post(
        &app,
        "/api/watchlist",
        Some(&cookie),
        json!({"sku": sku, "watched": true}),
    )
    .await;
    assert_eq!(watch.status, StatusCode::OK, "{:?}", watch.json);
    // Leave session, then simulate 3 game ticks of offline real time at x1.
    let leave = post(&app, "/api/session/leave", Some(&cookie), json!({})).await;
    assert_eq!(leave.status, StatusCode::OK);
    let tick_ms = {
        let mut world = state.world.lock().await;
        let tick_ms = world.rules.tick_ms;
        let now = server::state::now_ms();
        // Offline elapsed = 3 ticks; last clock anchor is 3 ticks in the past.
        world.last_clock_real_ms = now - 3 * tick_ms;
        if let Some(profile) = world.profile_mut(&alice) {
            profile.watchlist_last_price_cents.insert(sku.clone(), 1);
        }
        tick_ms
    };
    let mut rx = state.events.subscribe();
    let selected = post(
        &app,
        "/api/session/select",
        None,
        json!({"profile_id": alice, "replace": false}),
    )
    .await;
    assert_eq!(selected.status, StatusCode::OK, "{:?}", selected.json);
    let new_cookie = common::session_cookie(&selected.headers).expect("cookie");
    assert_eq!(selected.json["offline"]["ticks"], 3);
    assert_eq!(selected.json["offline"]["elapsed_real_ms"], 3 * tick_ms);
    assert_eq!(selected.json["offline_report_pending"], true);
    assert_eq!(selected.json["session"]["catching_up"], true);
    // Poll world status until catch-up finishes; verify catching_up transitions.
    let mut caught_up = false;
    let mut saw_progress = false;
    for _ in 0..400 {
        let status = send(&app, Method::GET, "/api/world/status", None, None).await;
        if status.json["catching_up"] == false {
            caught_up = true;
            assert_eq!(status.json["catchup_progress"], Value::Null);
            assert!(status.json["ticks_processed"].as_u64().unwrap_or(0) >= 3);
            assert!(status.json["regime"].as_str().is_some());
            assert!(status.json["index_summary"]["index_value_micros"].is_number());
            break;
        }
        if status.json["catchup_progress"].is_object() {
            saw_progress = true;
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    assert!(caught_up, "deferred catch-up did not finish");
    let _ = saw_progress;
    // Offline report endpoints.
    let report = get_cookie(&app, "/api/offline-report", &new_cookie).await;
    assert_eq!(report.status, StatusCode::OK);
    assert!(report.json["report"].is_object(), "{:?}", report.json);
    assert_eq!(report.json["report"]["profile_id"], alice);
    assert_eq!(report.json["report"]["ticks"], 3);
    assert_eq!(report.json["report"]["acknowledged"], false);
    assert!(
        report.json["report"]["watchlist_alerts"]
            .as_array()
            .is_some_and(|alerts| !alerts.is_empty()),
        "watchlist alert must be included in Offline Report"
    );
    let acked = post(
        &app,
        "/api/offline-report/ack",
        Some(&new_cookie),
        json!({}),
    )
    .await;
    assert_eq!(acked.status, StatusCode::OK);
    assert_eq!(acked.json["report"]["acknowledged"], true);
    // Alerts persisted as private profile notifications.
    let me = get_cookie(&app, "/api/me", &new_cookie).await;
    assert!(
        me.json["recent_notifications"]
            .as_array()
            .is_some_and(|notes| notes.iter().any(|note| note["kind"]
                .as_str()
                .is_some_and(|k| k.starts_with("watchlist_"))))
    );
    // SSE broadcast smoke: events observed, no quiet/private fields leaked.
    let mut seen = 0usize;
    while let Ok(event) = rx.try_recv() {
        seen += 1;
        let text = event.to_string();
        for forbidden in ["quiet_ledger", "quiet_deal", "private_topup", "balances"] {
            assert!(!text.contains(forbidden), "SSE leaked {forbidden}: {text}");
        }
    }
    assert!(seen >= 1, "expected at least one SSE broadcast event");
    // Watchlist GET works after catch-up.
    let watchlist = get_cookie(&app, "/api/watchlist", &new_cookie).await;
    assert_eq!(watchlist.status, StatusCode::OK);
    assert_eq!(watchlist.json["total"], 1);
}

#[tokio::test]
async fn catchup_engine_matches_live_x1_through_server_state_helpers() {
    // Verify engine-level equivalence from the same primed server world:
    // live x1 online clock advance vs deferred catch-up chunking.
    let (app, state) = test_app(82).await;
    let alice = create_profile(&app, "Lifecycle", "standard").await;
    let (cookie, _) = select_profile(&app, &alice, false).await;
    let leave = post(&app, "/api/session/leave", Some(&cookie), json!({})).await;
    assert_eq!(leave.status, StatusCode::OK);
    let tick_ms = {
        let world = state.world.lock().await;
        world.rules.tick_ms
    };
    let base_now = server::state::now_ms();
    let (mut live, mut caught) = {
        let mut world = state.world.lock().await;
        world.world_time_ms = 1_700_006_400_000;
        world.last_clock_real_ms = base_now;
        (world.clone(), world.clone())
    };
    let live_start = live
        .select_session(&alice, false, base_now)
        .expect("live select");
    assert!(!live_start.session.catching_up);
    let live_now = base_now + 5 * tick_ms;
    let live_summary = live.advance_online_to(live_now);
    assert_eq!(live_summary.ticks, 5);
    let (start, _) = caught
        .select_session_deferred(&alice, false, live_now)
        .expect("deferred select");
    assert!(start.session.catching_up);
    assert_eq!(start.offline.ticks, 5);
    let report = caught
        .run_full_deferred_catchup(2, live_now)
        .expect("report");
    assert_eq!(report.ticks, 5);
    let normalize = |world: &mut World| {
        world.active_session = None;
        world.session_ended_at_ms = None;
        world.last_catchup = None;
        world.catchup_progress = None;
        world.offline_reports.clear();
        world.rng.draws = 0;
        for profile in &mut world.profiles {
            profile.last_played_at_ms = None;
        }
    };
    normalize(&mut live);
    normalize(&mut caught);
    assert_eq!(live.world_time_ms, caught.world_time_ms);
    assert_eq!(live.ticks_processed, caught.ticks_processed);
    assert_eq!(live.revision, caught.revision);
    assert_eq!(
        live.to_snapshot_value().expect("live"),
        caught.to_snapshot_value().expect("caught")
    );
}
