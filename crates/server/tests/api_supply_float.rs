//! T41b ledger-derived supply/float API tests.

mod common;

use axum::http::{Method, StatusCode};
use common::{TestResponse, send_json, test_app};
use domain::enums::Difficulty;
use serde_json::json;

async fn get(app: &axum::Router, uri: &str) -> TestResponse {
    send_json(app, Method::GET, uri, &[], None).await
}

#[tokio::test]
async fn float_endpoint_exposes_real_ledger_supply_and_float_fields() {
    let (app, state) = test_app(321).await;
    let sku = "sticker-34_stack";

    let (view_before, stock) = {
        let mut world = state.world.lock().await;
        let now = world.world_time_ms;
        let profile = world
            .create_profile("Float Reader", Difficulty::Standard, None, now)
            .expect("profile")
            .id;
        {
            let p = world.profile_mut(&profile).expect("profile");
            p.balances.vault_cents = 10_000_000;
        }
        world
            .mint_stack(&profile, sku, 3, 300, "test_ledger_float", None, None)
            .expect("mint stack");
        world
            .validate_supply_ledger()
            .expect("ledger matches storage");
        (world.supply_float_view(sku), world.vault_stock_units(sku))
    };

    let response = get(&app, &format!("/api/float/{sku}")).await;
    assert_eq!(response.status, StatusCode::OK);
    let float = &response.json["float"];
    assert_eq!(float["sku"], json!(sku));
    assert_eq!(
        float["estimated_float_units"],
        json!(view_before.float_units)
    );
    assert_eq!(float["float_units"], json!(view_before.float_units));
    assert_eq!(float["minted_units"], json!(view_before.minted_units));
    assert_eq!(float["burned_units"], json!(view_before.burned_units));
    assert_eq!(float["live_units"], json!(view_before.live_units));
    assert_eq!(float["player_units"], json!(view_before.player_units));
    assert_eq!(float["agent_units"], json!(view_before.agent_units));
    assert_eq!(float["house_units"], json!(view_before.house_units));
    assert_eq!(float["venue_units"], json!(view_before.venue_units));
    assert_eq!(float["unique_units"], json!(view_before.unique_units));
    assert_eq!(float["escrowed_units"], json!(view_before.escrowed_units));
    assert_eq!(float["locked_units"], json!(view_before.locked_units));
    assert_eq!(
        float["collateral_units"],
        json!(view_before.collateral_units)
    );
    assert_eq!(
        float["lazy_baseline_units"],
        json!(view_before.lazy_baseline_units)
    );
    assert_eq!(float["vault_stock_units"], json!(stock));
    assert_eq!(
        float["estimated_float_units"].as_u64().unwrap_or(0),
        float["live_units"].as_u64().unwrap_or(0) - float["house_units"].as_u64().unwrap_or(0)
    );

    let unknown = get(&app, "/api/float/not-a-sku").await;
    assert_eq!(unknown.status, StatusCode::NOT_FOUND);
    assert_eq!(unknown.json["error"]["code"], json!("sku_not_found"));
}
