//! Task T55 server read-model coverage: `/api/calendar` exposes the
//! deterministic seasonality view and `/api/league` exposes season metadata.

mod common;

use axum::Router;
use axum::http::{Method, StatusCode};
use common::{TestResponse, send_json, test_app};
use serde_json::Value;

async fn get(app: &Router, uri: &str) -> TestResponse {
    send_json(app, Method::GET, uri, &[], None).await
}

#[tokio::test]
async fn calendar_and_league_expose_additive_seasonality_metadata() {
    let (app, state) = test_app(737).await;
    let calendar = get(&app, "/api/calendar").await;
    assert_eq!(calendar.status, StatusCode::OK);
    let seasonality = &calendar.json["seasonality"];
    assert!(
        seasonality.is_object(),
        "seasonality view: {}",
        calendar.json
    );
    assert!(seasonality["enabled"].is_boolean());
    assert!(seasonality["bucket_index"].is_number());
    assert!(seasonality["season_index"].is_number());
    assert!(seasonality["base_activity_multiplier_bps"].is_number());
    assert!(seasonality["archetype_multipliers_bps"].is_object());
    assert!(seasonality["venue_multipliers_bps"].is_object());
    assert!(seasonality["schedule_fingerprint"].is_string());
    let season = &calendar.json["season"];
    assert!(season["title"].as_str().is_some_and(|v| !v.is_empty()));
    assert!(season["campaign"].as_str().is_some_and(|v| !v.is_empty()));

    let league = get(&app, "/api/league").await;
    assert_eq!(league.status, StatusCode::OK);
    let view = &league.json;
    assert!(view["current_season"]["title"].is_string());
    assert!(view["current_season"]["rotation"].is_string());
    assert!(view["season_narratives"].is_array());

    // Reads are pure and do not mutate revision or persisted state.
    let (revision, snapshot): (u64, Value) = {
        let world = state.world.lock().await;
        (world.revision, world.to_snapshot_value().expect("snapshot"))
    };
    let _ = get(&app, "/api/calendar").await;
    let _ = get(&app, "/api/league").await;
    let world = state.world.lock().await;
    assert_eq!(world.revision, revision);
    assert_eq!(
        world.to_snapshot_value().expect("snapshot"),
        snapshot,
        "seasonality read routes must stay read-only"
    );
}
