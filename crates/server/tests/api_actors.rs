//! Integration tests for the public actor directory (`GET /api/actors`).

mod common;

use axum::http::{Method, StatusCode};
use common::{create_profile, send_json, test_app};
use serde_json::Value;

#[tokio::test]
async fn actors_directory_exposes_public_names_and_hides_retired_profiles() {
    let (app, state) = test_app(91).await;
    let alice = create_profile(&app, "Directory Alice", "standard").await;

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

    let trade_desk = find("vault_trade_desk");
    assert_eq!(trade_desk["name"], "VAULT730 Trade Desk");
    assert_eq!(trade_desk["kind"], "venue");

    let store = find("vault_retail");
    assert_eq!(store["name"], "VAULT730 Store");
    assert_eq!(store["kind"], "venue");

    let liquidation = find("vault_liquidation_desk");
    assert_eq!(liquidation["name"], "VAULT730 Liquidation Desk");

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
