//! Cleanup Batch A read-model tests: catalog facets, top movers, server-side
//! notification read state and bounded portfolio history.

mod common;

use std::sync::Arc;

use axum::Router;
use axum::http::{Method, StatusCode};
use common::{
    TestResponse, create_profile, select_profile, send_json, test_app, test_app_with_store,
};
use persistence::{MemoryWorldStore, WorldStore};
use serde_json::{Value, json};

async fn get(app: &Router, uri: &str, cookie: Option<&str>) -> TestResponse {
    match cookie {
        Some(cookie) => send_json(app, Method::GET, uri, &[("Cookie", cookie)], None).await,
        None => send_json(app, Method::GET, uri, &[], None).await,
    }
}

async fn post(app: &Router, uri: &str, cookie: Option<&str>, body: Value) -> TestResponse {
    match cookie {
        Some(cookie) => send_json(app, Method::POST, uri, &[("Cookie", cookie)], Some(body)).await,
        None => send_json(app, Method::POST, uri, &[], Some(body)).await,
    }
}

#[tokio::test]
async fn market_facets_and_movers_are_public_and_stable() {
    let (app, _state) = test_app(31).await;
    let facets = get(&app, "/api/market/facets", None).await;
    assert_eq!(facets.status, StatusCode::OK);
    assert_eq!(facets.json["total_skus"], 1233);
    assert_eq!(facets.json["catalog_version"], "1.0.0");
    let categories = facets.json["categories"].as_array().expect("categories");
    assert_eq!(categories.len(), 10);
    let rifles = categories
        .iter()
        .find(|row| row["id"] == "rifles")
        .expect("rifles category");
    assert_eq!(rifles["name"], "Rifles");
    assert_eq!(rifles["slug"], "rifles");
    assert!(rifles["count"].as_u64().unwrap_or(0) > 0);
    let rarities = facets.json["rarities"].as_array().expect("rarities");
    assert!(
        rarities
            .iter()
            .all(|row| row["color"].as_str().is_some_and(|c| c.starts_with('#')))
    );
    let wears = facets.json["wears"].as_array().expect("wears");
    assert_eq!(wears.len(), 5);
    assert_eq!(wears[0]["id"], "fn");
    assert_eq!(wears[0]["name"], "Factory New");
    let editions = facets.json["editions"].as_array().expect("editions");
    assert_eq!(editions.len(), 3);
    assert!(editions.iter().any(|row| row["name"] == "StatTrak™"));
    assert_eq!(
        facets.json["collections"].as_array().map(Vec::len),
        Some(19)
    );

    let movers = get(&app, "/api/market/movers", None).await;
    assert_eq!(movers.status, StatusCode::OK);
    assert_eq!(movers.json["limit"], 6);
    assert!(movers.json["gainers"].is_array());
    assert!(movers.json["losers"].is_array());
    assert!(movers.json["revision"].as_u64().is_some());
    let limited = get(&app, "/api/market/movers?limit=3", None).await;
    assert_eq!(limited.status, StatusCode::OK);
    assert_eq!(limited.json["limit"], 3);
    let bad = get(&app, "/api/market/movers?limit=abc", None).await;
    assert_eq!(bad.status, StatusCode::BAD_REQUEST);
    assert_eq!(bad.json["error"]["code"], "invalid_request");
}

#[tokio::test]
#[allow(clippy::too_many_lines)]
async fn notification_read_state_persists_is_profile_scoped_and_marks_all() {
    let store = Arc::new(MemoryWorldStore::new());
    let (app, state) = test_app_with_store(32, Arc::clone(&store)).await;
    let alice = create_profile(&app, "Alice", "casual").await;
    let bob = create_profile(&app, "Bob", "casual").await;
    let (cookie, _) = select_profile(&app, &alice, false).await;
    let (alice_ids, bob_id) = {
        let mut world = state.world.lock().await;
        let alice_ids = {
            let profile = world.profile_mut(&alice).expect("alice");
            vec![
                profile.push_notification(1_000, 1_000, "test", "One", "First"),
                profile.push_notification(2_000, 2_000, "test", "Two", "Second"),
            ]
        };
        let bob_id = {
            let profile = world.profile_mut(&bob).expect("bob");
            profile.push_notification(1_000, 1_000, "test", "Bob", "Scoped")
        };
        (alice_ids, bob_id)
    };
    let unauth = post(
        &app,
        "/api/me/notifications/read",
        None,
        json!({"all": true}),
    )
    .await;
    assert_eq!(unauth.status, StatusCode::UNAUTHORIZED);
    let empty = post(&app, "/api/me/notifications/read", Some(&cookie), json!({})).await;
    assert_eq!(empty.status, StatusCode::BAD_REQUEST);
    assert_eq!(empty.json["error"]["code"], "invalid_request");

    let marked = post(
        &app,
        "/api/me/notifications/read",
        Some(&cookie),
        json!({"ids": [alice_ids[0]]}),
    )
    .await;
    assert_eq!(marked.status, StatusCode::OK);
    assert_eq!(marked.json["marked_read"], 1);
    assert_eq!(marked.json["unread_count"], 1);
    let me = get(&app, "/api/me", Some(&cookie)).await;
    assert_eq!(me.status, StatusCode::OK);
    let notifications = me.json["recent_notifications"]
        .as_array()
        .expect("notifications");
    let first = notifications
        .iter()
        .find(|row| row["id"] == alice_ids[0])
        .expect("first");
    assert_eq!(first["read"], true);
    assert!(first["read_at_ms"].as_i64().is_some());
    let second = notifications
        .iter()
        .find(|row| row["id"] == alice_ids[1])
        .expect("second");
    assert_eq!(second["read"], false);
    assert!(second["read_at_ms"].is_null());

    // Profile-scoped: Bob's notification is untouched and remains unread.
    {
        let mut world = state.world.lock().await;
        let bob_profile = world.profile_mut(&bob).expect("bob");
        assert!(
            bob_profile
                .notifications
                .iter()
                .find(|n| n.id == bob_id)
                .is_some_and(|n| !n.read)
        );
    }
    // Persisted across reload: the stored snapshot carries Alice's read flag.
    let snapshot = store
        .load()
        .await
        .expect("store load")
        .expect("stored world");
    let persisted = engine::world::World::from_snapshot_value(snapshot.state).expect("decode");
    let alice_profile = persisted.profile(&alice).expect("persisted alice");
    assert!(
        alice_profile
            .notifications
            .iter()
            .find(|n| n.id == alice_ids[0])
            .is_some_and(|n| n.read && n.read_at_ms.is_some())
    );

    // Single-notification route and mark-all.
    let single = post(
        &app,
        &format!("/api/me/notifications/{}/read", alice_ids[1]),
        Some(&cookie),
        json!({}),
    )
    .await;
    assert_eq!(single.status, StatusCode::OK);
    assert_eq!(single.json["marked_read"], 1);
    assert_eq!(single.json["unread_count"], 0);
    let all = post(
        &app,
        "/api/me/notifications/read",
        Some(&cookie),
        json!({"all": true}),
    )
    .await;
    assert_eq!(all.status, StatusCode::OK);
    assert_eq!(all.json["marked_read"], 0);
    assert_eq!(all.json["unread_count"], 0);
}

#[tokio::test]
async fn portfolio_history_records_initial_and_day_boundaries_and_me_pnl() {
    let (app, state) = test_app(33).await;
    let alice = create_profile(&app, "Alice", "standard").await;
    let (cookie, _) = select_profile(&app, &alice, false).await;
    let unauth = get(&app, "/api/portfolio/history", None).await;
    assert_eq!(unauth.status, StatusCode::UNAUTHORIZED);
    let initial = get(&app, "/api/portfolio/history", Some(&cookie)).await;
    assert_eq!(initial.status, StatusCode::OK);
    assert_eq!(initial.json["profile_id"], alice);
    assert_eq!(initial.json["count"], 1);
    assert_eq!(initial.json["limit"], 90);
    let first_point = &initial.json["items"][0];
    assert!(first_point["net_worth_cents"].as_i64().unwrap_or(0) > 0);
    assert_eq!(first_point["realized_pnl_cents"], 0);

    let me = get(&app, "/api/me", Some(&cookie)).await;
    assert_eq!(me.status, StatusCode::OK);
    assert!(me.json["realized_profit_cents"].is_i64());
    assert!(me.json["unrealized_pnl_cents"].is_i64());
    assert!(me.json["inventory_cost_basis_cents"].is_i64());

    // Cross one day boundary through the engine hook.
    {
        let mut world = state.world.lock().await;
        let next_day = world.world_time_ms + 86_400_000;
        world.world_time_ms = next_day;
        world.on_day_boundary(next_day);
    }
    let history = get(&app, "/api/portfolio/history?limit=90", Some(&cookie)).await;
    assert_eq!(history.status, StatusCode::OK);
    assert_eq!(history.json["count"], 2);
    let newest = history.json["items"][1].clone();
    assert_eq!(newest["realized_pnl_cents"], 0);
    let limited = get(&app, "/api/portfolio/history?limit=1", Some(&cookie)).await;
    assert_eq!(limited.status, StatusCode::OK);
    assert_eq!(limited.json["count"], 1);
    assert_eq!(limited.json["items"][0], newest);
    let bad = get(&app, "/api/portfolio/history?limit=abc", Some(&cookie)).await;
    assert_eq!(bad.status, StatusCode::BAD_REQUEST);
    assert_eq!(bad.json["error"]["code"], "invalid_request");
}
