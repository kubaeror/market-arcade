//! Task T57 public event-market route and legacy-hall extension API tests.

#![allow(clippy::assert_is_empty)]

mod common;

use axum::http::{Method, StatusCode};
use common::{TestResponse, send_json, test_app};

async fn get(app: &axum::Router, uri: &str) -> TestResponse {
    send_json(app, Method::GET, uri, &[], None).await
}

#[tokio::test]
async fn event_markets_route_is_disabled_clean_and_legacy_hall_extension_is_empty() {
    let (app, state) = test_app(453).await;
    let revision;
    {
        let world = state.world.lock().await;
        assert!(!world.rules.simulation.market_events.enabled);
        revision = world.revision;
    }
    let events = get(&app, "/api/event-markets").await;
    assert_eq!(events.status, StatusCode::OK);
    assert_eq!(events.json["enabled"], false);
    assert!(events.json["scheduled"].as_array().unwrap().is_empty());
    assert!(events.json["history"].as_array().unwrap().is_empty());
    assert_eq!(events.json["total_scheduled"].as_u64(), Some(0));
    assert_eq!(events.json["revision"].as_u64(), Some(revision));

    let hall = get(&app, "/api/legacy-hall").await;
    assert_eq!(hall.status, StatusCode::OK);
    assert!(hall.json["season_champions"].is_array());
    assert!(
        hall.json["narrative_event_history"]
            .as_array()
            .unwrap()
            .is_empty()
    );
    let again = get(&app, "/api/event-markets").await;
    assert_eq!(again.json["revision"].as_u64(), Some(revision));
}

#[tokio::test]
async fn event_markets_route_schedules_resolves_and_feeds_legacy_hall_history() {
    let (app, state) = test_app(454).await;
    let (event_id, resolve_at, starts_at) = {
        let mut world = state.world.lock().await;
        let now = world.world_time_ms;
        let tick_ms = world.rules.tick_ms.max(1);
        world.rules.simulation.market_events.enabled = true;
        world.rules.simulation.market_events.max_active_events = 1;
        world.rules.simulation.market_events.schedule_interval_ticks = 100_000;
        world.rules.simulation.market_events.min_duration_ticks = 1;
        world.rules.simulation.market_events.max_duration_ticks = 4;
        let starts_at = now + tick_ms;
        let resolve_at = starts_at + 2 * tick_ms;
        let event = world
            .schedule_market_event("tpl_esports_major_final", starts_at, 2, now)
            .expect("scheduled event");
        world.world_time_ms = starts_at;
        world.on_market_events_tick(starts_at);
        (event.id, resolve_at, starts_at)
    };
    let active = get(&app, "/api/event-markets").await;
    assert_eq!(active.status, StatusCode::OK);
    assert_eq!(active.json["enabled"], true);
    let scheduled = active.json["scheduled"].as_array().expect("scheduled");
    let row = scheduled
        .iter()
        .find(|row| row["id"] == event_id)
        .expect("fixture event");
    assert_eq!(row["status"], "active");
    assert!(row["outcome_yes"].is_null(), "outcome must not leak early");
    assert!(active.json["history"].as_array().unwrap().is_empty());

    {
        let mut world = state.world.lock().await;
        world.world_time_ms = resolve_at.max(starts_at);
        world.on_market_events_tick(resolve_at.max(starts_at));
    }
    let resolved = get(&app, "/api/event-markets").await;
    assert_eq!(resolved.status, StatusCode::OK);
    assert_eq!(resolved.json["enabled"], true);
    let history = resolved.json["history"].as_array().unwrap();
    let row = history
        .iter()
        .find(|row| row["id"] == event_id)
        .expect("resolved fixture event");
    assert_eq!(row["status"], "resolved");
    assert!(row["outcome_yes"].is_boolean());
    assert_eq!(
        row["resolved_at_ms"].as_i64(),
        Some(resolve_at.max(starts_at))
    );
    assert!(resolved.json["total_resolved"].as_u64().unwrap() >= 1);

    let hall = get(&app, "/api/legacy-hall").await;
    assert_eq!(hall.status, StatusCode::OK);
    let extended = hall.json["narrative_event_history"]
        .as_array()
        .expect("narrative event history");
    assert!(
        extended.iter().any(|row| row["id"] == event_id),
        "legacy hall extension must include resolved event-market history"
    );
}
