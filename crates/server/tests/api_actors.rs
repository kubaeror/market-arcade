//! Integration tests for the public actor directory (`GET /api/actors`).

mod common;

use axum::http::{Method, StatusCode};
use common::{TestResponse, create_profile, send_json, test_app};
use engine::sim::bots::BotFirm;
use serde_json::Value;

fn header<'a>(response: &'a TestResponse, name: &str) -> Option<&'a str> {
    response
        .headers
        .get(name)
        .and_then(|value| value.to_str().ok())
}

#[tokio::test]
#[allow(clippy::too_many_lines)]
async fn actors_directory_exposes_public_names_and_hides_retired_profiles() {
    let (app, state) = test_app(91).await;
    let alice = create_profile(&app, "Directory Alice", "standard").await;
    {
        let mut world = state.world.lock().await;
        world.bots.bots.insert(
            "test_firm".to_string(),
            BotFirm {
                id: "test_firm".to_string(),
                actor_id: "bot_test_firm".to_string(),
                name: "Test Firm Capital".to_string(),
                ..Default::default()
            },
        );
    }

    let response = send_json(&app, Method::GET, "/api/actors", &[], None).await;
    assert_eq!(response.status, StatusCode::OK);
    let items = response.json["items"].as_array().expect("actor items");
    assert_eq!(response.json["total"].as_u64(), Some(items.len() as u64));
    assert!(response.json["revision"].as_u64().is_some());

    let find = |id: &str| {
        items
            .iter()
            .find(|entry| entry["id"] == id)
            .unwrap_or_else(|| panic!("missing actor {id}"))
    };
    let alice_entry = find(&alice);
    assert_eq!(alice_entry["name"], "Directory Alice");
    assert_eq!(alice_entry["kind"], "profile");

    let contact = find("contact_mara_voss");
    assert_eq!(contact["name"], "Mara Voss");
    assert_eq!(contact["kind"], "contact");
    let contacts: Vec<_> = items
        .iter()
        .filter(|entry| entry["kind"] == "contact")
        .collect();
    assert!(contacts.len() > 1, "multiple public contacts expected");
    assert!(contacts.iter().all(|entry| {
        entry["name"]
            .as_str()
            .is_some_and(|name| !name.is_empty() && !name.starts_with("contact_"))
    }));

    let bot = find("bot_test_firm");
    assert_eq!(bot["name"], "Test Firm Capital");
    assert_eq!(bot["kind"], "bot");
    for (id, name) in [
        ("bot_collector", "Collector Fund Bot"),
        ("bot_flipper", "Flipper Bot"),
        ("bot_whale", "Whale Bot"),
        ("bot_sniper", "Sniper Bot"),
    ] {
        let legacy = find(id);
        assert_eq!(legacy["name"], name);
        assert_eq!(legacy["kind"], "bot");
    }

    for (id, name) in [
        ("vault_trade_desk", "VAULT730 Trade Desk"),
        ("trade_desk", "VAULT730 Trade Desk"),
        ("vault_retail", "VAULT730 Store"),
        ("vault_buyback", "VAULT730 Buyback"),
        ("vault_treasury", "VAULT730 Treasury"),
        ("vault_liquidation_desk", "VAULT730 Liquidation Desk"),
    ] {
        let venue = find(id);
        assert_eq!(venue["name"], name);
        assert_eq!(venue["kind"], "venue");
    }
    let liquidation = find("vault_liquidation_desk");
    assert_eq!(liquidation["name"], "VAULT730 Liquidation Desk");

    // Only the documented {id,name,kind} fields are exposed, sorted by id.
    for entry in items {
        let object = entry.as_object().expect("actor object");
        let mut keys: Vec<&str> = object.keys().map(String::as_str).collect();
        keys.sort_unstable();
        assert_eq!(keys, vec!["id", "kind", "name"]);
    }
    for pair in items.windows(2) {
        let a = pair[0]["id"].as_str().expect("id");
        let b = pair[1]["id"].as_str().expect("id");
        assert!(a <= b, "actors must be sorted by id: {a} before {b}");
    }

    // Unknown/private ids are never synthesized into the public directory.
    assert!(items.iter().all(|entry| {
        entry["id"] != "p_unknown_actor"
            && entry["id"] != "bot_unknown_firm"
            && entry["id"] != "vault_unknown_desk"
    }));

    // Retired profiles disappear from the public directory.
    {
        let mut world = state.world.lock().await;
        world.profile_mut(&alice).expect("created profile").retired = true;
    }
    let after = send_json(&app, Method::GET, "/api/actors", &[], None).await;
    assert_eq!(after.status, StatusCode::OK);
    let still_listed = after.json["items"]
        .as_array()
        .expect("actor items")
        .iter()
        .any(|entry: &Value| entry["id"] == alice);
    assert!(!still_listed, "retired profile must not leak");
}

#[tokio::test]
async fn actors_directory_cache_headers_conditional_get_and_market_maker_toggle() {
    let (app, state) = test_app(92).await;
    {
        let mut world = state.world.lock().await;
        world.market_maker.seeded = false;
        world.market_maker.actor_id = "mm_test_actor".to_string();
    }

    let first = send_json(&app, Method::GET, "/api/actors", &[], None).await;
    assert_eq!(first.status, StatusCode::OK);
    assert_eq!(
        header(&first, "cache-control"),
        Some("public, no-cache, must-revalidate")
    );
    assert_eq!(header(&first, "vary"), None);
    let etag = header(&first, "etag").expect("etag header").to_string();
    assert!(etag.starts_with('"') && etag.ends_with('"'));
    assert!(
        first.json["items"]
            .as_array()
            .expect("items")
            .iter()
            .all(|entry| entry["id"] != "mm_test_actor")
    );

    let cached = send_json(
        &app,
        Method::GET,
        "/api/actors",
        &[("If-None-Match", etag.as_str())],
        None,
    )
    .await;
    assert_eq!(cached.status, StatusCode::NOT_MODIFIED);
    assert_eq!(
        header(&cached, "cache-control"),
        Some("public, no-cache, must-revalidate")
    );
    assert_eq!(header(&cached, "etag"), Some(etag.as_str()));
    assert_eq!(cached.json, Value::Null);

    // Content changes rotate the ETag even at the same world revision.
    {
        let mut world = state.world.lock().await;
        world.market_maker.seeded = true;
    }
    let updated = send_json(
        &app,
        Method::GET,
        "/api/actors",
        &[("If-None-Match", etag.as_str())],
        None,
    )
    .await;
    assert_eq!(updated.status, StatusCode::OK);
    let maker = updated.json["items"]
        .as_array()
        .expect("items")
        .iter()
        .find(|entry| entry["id"] == "mm_test_actor")
        .expect("seeded market maker entry");
    assert_eq!(maker["name"], "Backed Market Maker");
    assert_eq!(maker["kind"], "venue");
    let new_etag = header(&updated, "etag").expect("new etag");
    assert_ne!(new_etag, etag);
}
