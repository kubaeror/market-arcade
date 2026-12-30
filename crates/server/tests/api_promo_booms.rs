//! Batch P HTTP tests: campaign API, deals sections, shell status/bootstrap
//! promo+boom summaries, real promo checkout and legacy snapshot hydration.

#![allow(clippy::too_many_lines)]

mod common;

use std::sync::Arc;

use axum::Router;
use axum::http::{Method, StatusCode};
use common::{
    TestResponse, create_profile, select_profile, send_json, test_app, test_app_with_store,
};
use persistence::MemoryWorldStore;
use runtime::snapshot::stored_world_from_value;
use serde_json::{Value, json};

async fn get(app: &Router, uri: &str) -> TestResponse {
    send_json(app, Method::GET, uri, &[], None).await
}

async fn get_cookie(app: &Router, uri: &str, cookie: &str) -> TestResponse {
    send_json(app, Method::GET, uri, &[("Cookie", cookie)], None).await
}

async fn post(app: &Router, uri: &str, cookie: &str, body: Value) -> TestResponse {
    send_json(app, Method::POST, uri, &[("Cookie", cookie)], Some(body)).await
}

#[tokio::test]
async fn campaigns_deals_and_status_summaries_are_public_and_real() {
    let (app, _state) = test_app(701).await;
    let bootstrap = get(&app, "/api/bootstrap").await;
    assert_eq!(bootstrap.status, StatusCode::OK);
    let summary = &bootstrap.json["campaign_summary"];
    assert!(
        (4..=6).contains(
            &usize::try_from(summary["active_campaigns"].as_u64().unwrap_or(0)).unwrap_or(0),
        ),
        "bootstrap campaign summary: {summary}"
    );
    assert!(summary["headline"]["title"].is_string());
    assert!(
        summary["active_boom_kinds"]
            .as_array()
            .is_some_and(|kinds| !kinds.is_empty())
    );

    let status = get(&app, "/api/world/status").await;
    assert_eq!(status.status, StatusCode::OK);
    assert!(status.json["campaign_summary"].is_object());
    assert!(
        status.json["active_boom_kinds"]
            .as_array()
            .is_some_and(|kinds| !kinds.is_empty())
    );
    let booms = status.json["active_booms"]
        .as_array()
        .expect("active booms");
    assert!(!booms.is_empty());
    assert!(booms.iter().all(|boom| boom["active"] == true));
    assert!(
        booms
            .iter()
            .all(|boom| boom["countdown_ms"].as_i64().unwrap_or(0) > 0)
    );
    assert!(
        status.json["active_event_kinds"]
            .as_array()
            .is_some_and(|kinds| kinds.iter().any(Value::is_string))
    );

    let campaigns = get(&app, "/api/vault/campaigns").await;
    assert_eq!(campaigns.status, StatusCode::OK);
    let active = campaigns.json["active"].as_array().expect("active");
    assert!((4..=6).contains(&active.len()));
    let upcoming = campaigns.json["upcoming"].as_array().expect("upcoming");
    assert!(!upcoming.is_empty());
    assert_eq!(
        usize::try_from(campaigns.json["total"].as_u64().unwrap_or(0)).unwrap_or(0),
        campaigns.json["items"].as_array().map_or(0, Vec::len)
    );
    assert!(
        campaigns.json["active_boom_kinds"]
            .as_array()
            .is_some_and(|kinds| !kinds.is_empty())
    );
    for campaign in active {
        assert_eq!(campaign["state"], "active");
        assert!(campaign["id"].is_string());
        assert!(campaign["kind"].is_string());
        assert!(campaign["title"].is_string());
        assert!(campaign["subtitle"].is_string());
        assert!(campaign["eyebrow"].is_string());
        assert!(campaign["badge"].is_string());
        let cta = &campaign["cta"];
        assert!(cta["label"].is_string());
        assert!(cta["link"].is_string());
        assert_eq!(cta["filter"]["promo_only"], true);
        assert!(cta["filter"]["sort"].is_string());
        let discount = &campaign["discount_bps"];
        assert!(discount["min_bps"].as_u64().unwrap_or(0) >= 1_500);
        assert!(
            discount["max_bps"].as_u64().unwrap_or(0) >= discount["min_bps"].as_u64().unwrap_or(0)
        );
        assert!(discount["actual_bps"].as_u64().unwrap_or(0) > 0);
        assert!(campaign["starts_at_ms"].is_number());
        assert!(campaign["ends_at_ms"].is_number());
        assert!(campaign["countdown_ms"].as_i64().unwrap_or(0) > 0);
        assert!(campaign["theme"].is_string());
        assert!(
            campaign["accent"]
                .as_str()
                .is_some_and(|v| v.starts_with('#'))
        );
        assert!(campaign["gradient"].is_string());
        assert!(campaign["banner_art"].is_string());
        assert!(campaign["stock_total"].as_u64().unwrap_or(0) > 0);
        assert!(campaign["stock_left"].as_u64().unwrap_or(0) > 0);
        assert!(
            campaign["featured_skus"]
                .as_array()
                .is_some_and(|a| !a.is_empty())
        );
        let items = campaign["items"].as_array().expect("items");
        assert!(!items.is_empty());
        for item in items {
            assert!(item["sku"].is_string());
            assert!(item["base_id"].is_string());
            assert!(item["name"].is_string());
            assert!(item["image"].is_string());
            assert!(item["reference_price_cents"].as_i64().unwrap_or(0) > 0);
            assert!(item["price_cents"].as_i64().unwrap_or(0) > 0);
            let sale = item["sale_price_cents"].as_i64().unwrap_or(0);
            let reference = item["reference_price_cents"].as_i64().unwrap_or(0);
            assert!(sale > 0 && sale < reference, "not a real sale: {item}");
            assert!(item["discount_bps"].as_i64().unwrap_or(0) > 0);
            assert!(item["stock_units"].as_u64().unwrap_or(0) > 0);
            assert!(item["promo_id"].is_string());
        }
    }
    for campaign in upcoming {
        assert_eq!(campaign["state"], "upcoming");
        assert!(campaign["starts_at_ms"].as_i64().unwrap_or(0) > 0);
        assert!(!campaign["items"].as_array().is_none_or(Vec::is_empty));
    }
    let with_ended = get(&app, "/api/vault/campaigns?include_ended=true").await;
    assert_eq!(with_ended.status, StatusCode::OK);
    let bad = get(&app, "/api/vault/campaigns?include_ended=maybe").await;
    assert_eq!(bad.status, StatusCode::BAD_REQUEST);
    assert_eq!(bad.json["error"]["code"], "invalid_request");

    let deals = get(&app, "/api/vault/deals?limit=3").await;
    assert_eq!(deals.status, StatusCode::OK);
    let sections = deals.json["sections"].as_array().expect("sections");
    assert!(sections.len() >= 5);
    assert!(sections.iter().any(|s| s["id"] == "best_deals"));
    assert!(sections.iter().any(|s| s["id"] == "knives_gloves"));
    assert!(sections.iter().any(|s| s["id"] == "stickers"));
    assert!(sections.iter().any(|s| s["id"] == "under_5"));
    assert!(sections.iter().any(|s| s["campaign_id"].is_string()));
    for section in sections {
        let items = section["items"].as_array().expect("section items");
        assert!(items.len() <= 3);
        for item in items {
            assert!(
                item["sale_price_cents"].as_i64().unwrap_or(i64::MAX)
                    < item["reference_price_cents"].as_i64().unwrap_or(0)
            );
            assert!(item["stock_units"].as_u64().unwrap_or(0) > 0);
            assert!(item["discount_bps"].as_i64().unwrap_or(0) > 0);
        }
    }
    let bad_limit = get(&app, "/api/vault/deals?limit=abc").await;
    assert_eq!(bad_limit.status, StatusCode::BAD_REQUEST);
    assert_eq!(bad_limit.json["error"]["code"], "invalid_request");
}

#[tokio::test]
async fn campaign_checkout_uses_real_promo_and_reduces_campaign_stock() {
    let (app, _state) = test_app(702).await;
    let campaigns = get(&app, "/api/vault/campaigns").await;
    let active = campaigns.json["active"].as_array().expect("active");
    let mut chosen: Option<(String, String, i64, u64)> = None;
    for campaign in active {
        let campaign_id = campaign["id"].as_str().unwrap_or_default().to_string();
        for item in campaign["items"].as_array().into_iter().flatten() {
            if item["stackable"] == true
                && item["sale_price_cents"].as_i64().unwrap_or(i64::MAX) <= 100_000
                && item["stock_units"].as_u64().unwrap_or(0) > 0
            {
                chosen = Some((
                    campaign_id,
                    item["sku"].as_str().unwrap_or_default().to_string(),
                    item["sale_price_cents"].as_i64().unwrap_or(0),
                    campaign["stock_left"].as_u64().unwrap_or(0),
                ));
                break;
            }
        }
        if chosen.is_some() {
            break;
        }
    }
    let (campaign_id, sku, sale_price, stock_left) = chosen.expect("stackable campaign item");
    let alice = create_profile(&app, "Alice", "casual").await;
    let (cookie, _) = select_profile(&app, &alice, false).await;
    let detail = get_cookie(&app, &format!("/api/vault/items/{sku}"), &cookie).await;
    assert_eq!(detail.status, StatusCode::OK);
    assert!(detail.json["promo"].is_object());
    let promo_id = detail.json["promo"]["id"]
        .as_str()
        .expect("active promo")
        .to_string();
    assert_eq!(
        detail.json["promo"]["campaign_id"].as_str(),
        Some(campaign_id.as_str())
    );
    let preview_body = json!({ "items": [{ "sku": sku, "qty": 1 }] });
    let preview = post(
        &app,
        "/api/vault/checkout/preview",
        &cookie,
        preview_body.clone(),
    )
    .await;
    assert_eq!(preview.status, StatusCode::OK, "{:?}", preview.json);
    assert_eq!(preview.json["lines"][0]["promo_id"], promo_id);
    assert_eq!(preview.json["lines"][0]["unit_price_cents"], sale_price);
    let checkout = post(&app, "/api/vault/checkout", &cookie, preview_body).await;
    assert_eq!(checkout.status, StatusCode::OK, "{:?}", checkout.json);
    let after = get(&app, "/api/vault/campaigns").await;
    let campaign_after = after.json["active"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|c| c["id"] == campaign_id)
        .expect("campaign still active");
    assert!(
        campaign_after["stock_left"].as_u64().unwrap_or(0) < stock_left,
        "campaign stock_left must decrease after promo purchase"
    );
}

#[tokio::test]
async fn legacy_snapshot_bootstraps_campaigns_and_boom_without_reset() {
    let (app, state) = test_app(703).await;
    let _ = app;
    let mut value = {
        let world = state.world.lock().await;
        world.to_snapshot_value().expect("snapshot")
    };
    let object = value.as_object_mut().expect("world object");
    let revision = object["revision"].as_u64().expect("revision");
    // Strip Batch P fields/templates and keep an old-style clearance promo.
    let now = object["world_time_ms"].as_i64().unwrap_or(0);
    let first_sku = object["vault"]["stock_units"]
        .as_object()
        .and_then(|stocks| stocks.keys().next().cloned())
        .unwrap_or_else(|| "sticker-34_stack".to_string());
    let vault = object["vault"].as_object_mut().expect("vault");
    vault.remove("promo_campaigns");
    vault.remove("next_campaign_serial");
    vault.insert(
        "promos".to_string(),
        json!([{
            "id": "promo_00000001",
            "kind": "clearance",
            "sku": first_sku,
            "discount_bps": 2500,
            "qty_limit": 12,
            "qty_sold": 0,
            "start_at_ms": now,
            "end_at_ms": now + 86_400_000,
            "created_at_ms": now
        }]),
    );
    vault.insert("next_promo_serial".to_string(), json!(2));
    let world_events = object["world_events"].as_object_mut().expect("events");
    let content = world_events["content"].as_object_mut().expect("content");
    content.remove("promo_campaigns");
    content.remove("boom_events");
    for key in [
        "active_booms",
        "boom_history",
        "next_boom_serial",
        "last_boom_started_ms",
        "next_boom_due_ms",
        "boom_cooldowns",
        "boom_bootstrapped",
    ] {
        world_events.remove(key);
    }
    let snapshot = stored_world_from_value(value, now).expect("stored snapshot");
    assert_eq!(snapshot.revision, revision);
    let store = Arc::new(MemoryWorldStore::with_snapshot(snapshot));
    let (app, state) = test_app_with_store(703, store.clone()).await;
    assert_eq!(
        state.world.lock().await.revision,
        revision,
        "hydration must preserve the stored row revision"
    );
    let campaigns = get(&app, "/api/vault/campaigns").await;
    assert_eq!(campaigns.status, StatusCode::OK);
    assert!((4..=6).contains(&campaigns.json["active"].as_array().map_or(0, Vec::len)));
    assert!(
        !campaigns.json["active_booms"]
            .as_array()
            .is_none_or(Vec::is_empty)
    );
    let promos = get(&app, "/api/vault/promos?include_history=true").await;
    assert_eq!(promos.status, StatusCode::OK);
    assert!(
        promos.json["items"]
            .as_array()
            .is_some_and(|items| items.iter().any(|item| item["kind"] == "clearance"))
    );
    assert!(store.peek().await.is_some());
}

#[tokio::test]
async fn idle_projection_advances_campaign_and_boom_views_consistently() {
    let (app, state) = test_app(704).await;
    let (boom_id, boom_kind, boom_end, campaign_id, campaign_end) = {
        let world = state.world.lock().await;
        let boom = world
            .active_boom_views()
            .into_iter()
            .next()
            .expect("active boom");
        let campaign = world
            .vault_active_campaign_views(None)
            .expect("campaigns")
            .into_iter()
            .next()
            .expect("active campaign");
        (
            boom.id,
            boom.kind,
            boom.ends_at_ms,
            campaign.id,
            campaign.ends_at_ms,
        )
    };
    let stored_snapshot;
    let projected_expected;
    {
        let mut world = state.world.lock().await;
        let max_end = boom_end.max(campaign_end);
        let stored_time = max_end.saturating_sub(1_000);
        let delta = max_end.saturating_add(5_000).saturating_sub(stored_time);
        let real_now = server::state::now_ms();
        world.world_time_ms = stored_time;
        world.last_clock_real_ms = real_now.saturating_sub(delta);
        world.active_session = None;
        projected_expected = stored_time.saturating_add(delta);
        stored_snapshot = world.to_snapshot_value().expect("snapshot");
    }
    let status = get(&app, "/api/world/status").await;
    assert_eq!(status.status, StatusCode::OK);
    assert!(
        status.json["world_time_ms"].as_i64().unwrap_or(0) >= projected_expected,
        "status must project idle time"
    );
    assert!(
        !status.json["active_boom_kinds"]
            .as_array()
            .is_some_and(|kinds| kinds.iter().any(|kind| kind == &json!(boom_kind))),
        "expired boom must not be active in projected status"
    );
    assert!(
        !status.json["active_booms"]
            .as_array()
            .is_some_and(|booms| booms.iter().any(|boom| boom["id"] == boom_id)),
        "expired boom view must not be listed"
    );
    assert!(
        !status.json["active_event_kinds"]
            .as_array()
            .is_some_and(|kinds| kinds.iter().any(|kind| kind == &json!(boom_kind))),
        "projected active_event_kinds must drop the ended boom"
    );
    assert!(
        !status.json["active_events"]
            .as_array()
            .is_some_and(|events| events.iter().any(|event| event["boom_id"] == boom_id)),
        "projected active_events must drop the ended boom event"
    );
    assert_eq!(
        status.json["campaign_summary"]["active_boom_kinds"],
        json!([]),
        "campaign summary boom kinds must follow projected time"
    );
    let campaigns = get(&app, "/api/vault/campaigns").await;
    assert_eq!(campaigns.status, StatusCode::OK);
    assert!(
        campaigns.json["world_time_ms"].as_i64().unwrap_or(0) >= projected_expected,
        "campaign endpoint must report projected world time"
    );
    assert!(
        !campaigns.json["active"]
            .as_array()
            .is_some_and(|items| items.iter().any(|item| item["id"] == campaign_id))
    );
    assert!(
        campaigns.json["active_booms"]
            .as_array()
            .is_some_and(Vec::is_empty)
    );
    assert_eq!(
        status.json["campaign_summary"]["active_campaigns"],
        campaigns.json["active"].as_array().map_or(0, Vec::len)
    );
    let all = get(&app, "/api/vault/campaigns?include_ended=true").await;
    let ended = all.json["items"]
        .as_array()
        .and_then(|items| items.iter().find(|item| item["id"] == campaign_id))
        .expect("ended campaign history");
    assert_eq!(ended["state"], "ended");
    assert_eq!(ended["countdown_ms"], 0);
    let deals = get(&app, "/api/vault/deals?limit=4").await;
    assert_eq!(deals.status, StatusCode::OK);
    assert!(
        deals.json["world_time_ms"].as_i64().unwrap_or(0) >= projected_expected,
        "deals endpoint must report projected world time"
    );
    assert!(!deals.json["sections"].as_array().is_some_and(|sections| {
        sections
            .iter()
            .any(|section| section["campaign_id"] == campaign_id)
    }));
    let bootstrap = get(&app, "/api/bootstrap").await;
    assert_eq!(bootstrap.status, StatusCode::OK);
    assert_eq!(
        bootstrap.json["campaign_summary"]["active_boom_kinds"],
        json!([])
    );
    let _ = stored_snapshot;
}
