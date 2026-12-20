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
    let elapsed_real_ms = selected.json["offline"]["elapsed_real_ms"]
        .as_i64()
        .expect("elapsed");
    assert!(
        (3 * tick_ms..3 * tick_ms + 5_000).contains(&elapsed_real_ms),
        "offline elapsed should be ~3 ticks (got {elapsed_real_ms})"
    );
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

#[tokio::test]
async fn catchup_gates_concurrent_session_ops_while_reads_stay_available() {
    let (app, state) = test_app(83).await;
    let alice = create_profile(&app, "Concurrent Alice", "standard").await;
    let (cookie, selected) = select_profile(&app, &alice, false).await;
    let session_id = selected["session"]["session_id"]
        .as_str()
        .expect("session id")
        .to_string();
    {
        let mut world = state.world.lock().await;
        let session = world.active_session.as_mut().expect("active session");
        session.catching_up = true;
        world.catchup_progress = Some(engine::sim::catchup::CatchupProgress {
            profile_id: alice.clone(),
            session_id: session_id.clone(),
            start_world_ms: world.world_time_ms,
            target_world_time_ms: world.world_time_ms + 20 * world.rules.tick_ms,
            total_ticks: 20,
            processed_ticks: 4,
            ..Default::default()
        });
    }
    for uri in [
        "/api/credit",
        "/api/credit/loan",
        "/api/credit/collateral",
        "/api/predictions/positions",
        "/api/offline-report",
    ] {
        let response = get_cookie(&app, uri, &cookie).await;
        assert_eq!(
            response.status,
            StatusCode::OK,
            "{uri}: {:?}",
            response.json
        );
    }
    let leave = post(&app, "/api/session/leave", Some(&cookie), json!({})).await;
    assert_eq!(leave.status, StatusCode::CONFLICT, "{:?}", leave.json);
    assert_eq!(leave.json["error"]["code"], "catching_up");
    let reselect = post(
        &app,
        "/api/session/select",
        None,
        json!({"profile_id": alice, "replace": true}),
    )
    .await;
    assert_eq!(reselect.status, StatusCode::CONFLICT, "{:?}", reselect.json);
    assert_eq!(reselect.json["error"]["code"], "catching_up");
    let speed = post(&app, "/api/world/speed", Some(&cookie), json!({"speed": 5})).await;
    assert_eq!(speed.status, StatusCode::CONFLICT);
    assert_eq!(speed.json["error"]["code"], "catching_up");
    let borrow = post(
        &app,
        "/api/credit/borrow",
        Some(&cookie),
        json!({"principal_cents": 100}),
    )
    .await;
    assert_eq!(borrow.status, StatusCode::CONFLICT);
    assert_eq!(borrow.json["error"]["code"], "catching_up");
    let redeem = post(
        &app,
        "/api/codes/redeem",
        Some(&cookie),
        json!({"code": "nope"}),
    )
    .await;
    assert_eq!(redeem.status, StatusCode::CONFLICT);
    assert_eq!(redeem.json["error"]["code"], "catching_up");
    {
        let world = state.world.lock().await;
        let active = world.active_session.as_ref().expect("still active");
        assert_eq!(active.id, session_id);
        assert!(active.catching_up);
        assert_eq!(
            world
                .catchup_progress
                .as_ref()
                .map(|progress| progress.session_id.as_str()),
            Some(session_id.as_str())
        );
    }
    {
        let mut world = state.world.lock().await;
        world.active_session.as_mut().expect("active").catching_up = false;
        world.catchup_progress = None;
    }
    let leave = post(&app, "/api/session/leave", Some(&cookie), json!({})).await;
    assert_eq!(leave.status, StatusCode::OK, "{:?}", leave.json);
}

#[tokio::test]
async fn server_mutations_record_session_actions_and_catchup_progress_is_throttled() {
    let (app, state) = test_app(84).await;
    let alice = create_profile(&app, "Action Alice", "standard").await;
    let (cookie, selected) = select_profile(&app, &alice, false).await;
    assert_eq!(selected["session"]["action_count"], 0);
    let sku = {
        let world = state.world.lock().await;
        world
            .catalog
            .skus
            .keys()
            .find(|sku| world.catalog.sku(sku).is_some_and(|meta| meta.stackable))
            .cloned()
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
    let status = send(&app, Method::GET, "/api/world/status", None, None).await;
    assert_eq!(status.status, StatusCode::OK);
    assert!(
        status.json["active_session"]["action_count"]
            .as_u64()
            .unwrap_or(0)
            >= 1
    );
    let profile_actions = {
        let world = state.world.lock().await;
        world.profile(&alice).expect("profile").action_total
    };
    assert!(profile_actions >= 1);

    let leave = post(&app, "/api/session/leave", Some(&cookie), json!({})).await;
    assert_eq!(leave.status, StatusCode::OK, "{:?}", leave.json);
    let tick_ms = state.world.lock().await.rules.tick_ms;
    let target_ticks = 120i64;
    let now = server::state::now_ms();
    {
        let mut world = state.world.lock().await;
        world.last_clock_real_ms = now - target_ticks * tick_ms;
    }
    let mut rx = state.events.subscribe();
    let selected = post(
        &app,
        "/api/session/select",
        None,
        json!({"profile_id": alice, "replace": true}),
    )
    .await;
    assert_eq!(selected.status, StatusCode::OK, "{:?}", selected.json);
    assert_eq!(selected.json["session"]["catching_up"], true);
    let mut progress_instants = Vec::new();
    let mut completed = false;
    let deadline = tokio::time::Instant::now() + Duration::from_secs(30);
    while tokio::time::Instant::now() < deadline {
        let Ok(event) = tokio::time::timeout(Duration::from_secs(5), rx.recv()).await else {
            break;
        };
        let Ok(event) = event else { continue };
        if event["type"] == "catchup_progress" {
            progress_instants.push(std::time::Instant::now());
        }
        if event["type"] == "session" && event["reason"] == "catchup_completed" {
            completed = true;
            break;
        }
    }
    assert!(completed, "catch-up task did not finish");
    for pair in progress_instants.windows(2) {
        assert!(
            pair[1].duration_since(pair[0]) >= Duration::from_millis(200),
            "catchup_progress broadcasts exceeded 4 Hz throttle"
        );
    }
    let report = get_cookie(
        &app,
        "/api/offline-report",
        &common::session_cookie(&selected.headers).expect("cookie"),
    )
    .await;
    assert_eq!(report.status, StatusCode::OK, "{:?}", report.json);
}
