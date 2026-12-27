//! Task 6 item HTTP integration tests: containers, trade-ups, sticker craft,
//! pedigree and curator certification.

#![allow(clippy::too_many_lines)]

mod common;

use axum::Router;
use axum::http::{Method, StatusCode};
use common::{TestResponse, create_profile, select_profile, send_json, test_app};
use serde_json::{Value, json};

const STICKER_CRAFT_SKU: &str = "skin-24736fc09703_fn_normal";
const TARGET_SKU: &str = "skin-d4d2d91dc87b_fn_normal";
const STICKER: &str = "sticker-34_stack";
const CASE_SKU: &str = "crate-4669_stack";
const KEY_SKU: &str = "key-1385_stack";
const KEYLESS_SKU: &str = "crate-4090_stack";
const CONSUMER_SKU: &str = "skin-93c8e6d94f2a_fn_normal";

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

async fn get(app: &Router, uri: &str) -> TestResponse {
    send(app, Method::GET, uri, None, None).await
}

async fn post(app: &Router, uri: &str, cookie: &str, body: Value) -> TestResponse {
    send(app, Method::POST, uri, Some(cookie), Some(body)).await
}

#[tokio::test]
async fn containers_and_tradeup_http_flow_with_errors() {
    let (app, state) = test_app(21).await;
    let alice = create_profile(&app, "Alice", "casual").await;
    let (cookie, _) = select_profile(&app, &alice, false).await;
    let tradeup_inputs;
    {
        let mut world = state.world.lock().await;
        world
            .mint_stack(&alice, CASE_SKU, 2, 200, "test", None, None)
            .expect("cases");
        world
            .mint_stack(&alice, KEY_SKU, 1, 100, "test", None, None)
            .expect("keys");
        world
            .mint_stack(&alice, KEYLESS_SKU, 2, 100, "test", None, None)
            .expect("capsules");
        tradeup_inputs = (0..10)
            .map(|index| {
                world
                    .mint_instance(
                        &alice,
                        CONSUMER_SKU,
                        50_000 + index * 10_000,
                        None,
                        None,
                        100,
                        "test",
                        None,
                        None,
                    )
                    .expect("input")
            })
            .collect::<Vec<_>>();
    }
    let preview = post(
        &app,
        "/api/containers/preview",
        &cookie,
        json!({ "sku": CASE_SKU, "qty": 1 }),
    )
    .await;
    assert_eq!(preview.status, StatusCode::OK);
    assert_eq!(preview.json["requires_key"], true);
    assert_eq!(preview.json["key_sku"], KEY_SKU);
    assert_eq!(preview.json["key_qty"], 1);
    assert_eq!(preview.json["can_open"], true);
    assert_eq!(preview.json["lock_scope"], "market");
    let odds_sum: i64 = preview.json["odds"]
        .as_array()
        .expect("odds")
        .iter()
        .map(|row| row["probability_bps"].as_i64().unwrap_or(0))
        .sum();
    assert_eq!(odds_sum, 10_000);
    assert!(preview.json["ev_per_open_cents"].as_i64().unwrap_or(0) > 0);
    let opened = post(
        &app,
        "/api/containers/open",
        &cookie,
        json!({ "sku": CASE_SKU, "qty": 1 }),
    )
    .await;
    assert_eq!(opened.status, StatusCode::OK);
    assert_eq!(opened.json["opened_qty"], 1);
    assert_eq!(opened.json["consumed_keys"], 1);
    assert_eq!(opened.json["results"].as_array().map(Vec::len), Some(1));
    assert_eq!(opened.json["results"][0]["cost_basis_cents"], 200);
    assert!(opened.json["lock_until_ms"].as_i64().unwrap_or(0) > 0);
    assert_eq!(opened.json["lock_scope"], "market");
    // Missing keys error envelope includes structured extras and leaves state atomic.
    let missing = post(
        &app,
        "/api/containers/open",
        &cookie,
        json!({ "sku": CASE_SKU, "qty": 1 }),
    )
    .await;
    assert_eq!(missing.status, StatusCode::BAD_REQUEST);
    assert_eq!(missing.json["error"]["code"], "missing_keys");
    assert_eq!(missing.json["error"]["container_sku"], CASE_SKU);
    assert_eq!(missing.json["error"]["required"], 1);
    assert_eq!(missing.json["error"]["available"], 0);
    let blocked_preview = post(
        &app,
        "/api/containers/preview",
        &cookie,
        json!({ "sku": CASE_SKU, "qty": 1 }),
    )
    .await;
    assert_eq!(blocked_preview.json["can_open"], false);
    assert_eq!(blocked_preview.json["reason"], "missing_keys");
    {
        let world = state.world.lock().await;
        let remaining: u64 = world
            .inventory
            .stacks
            .values()
            .filter(|stack| stack.owner_id == alice && stack.sku == CASE_SKU)
            .map(|stack| stack.qty)
            .sum();
        assert_eq!(remaining, 1);
    }
    // Unknown container -> 404 container_not_openable.
    let unknown = post(
        &app,
        "/api/containers/preview",
        &cookie,
        json!({ "sku": "missing_container" }),
    )
    .await;
    assert_eq!(unknown.status, StatusCode::NOT_FOUND);
    assert_eq!(unknown.json["error"]["code"], "container_not_openable");
    // Keyless all-possible opening opens both capsules.
    let keyless = post(
        &app,
        "/api/containers/open",
        &cookie,
        json!({ "sku": KEYLESS_SKU, "all_possible": true }),
    )
    .await;
    assert_eq!(keyless.status, StatusCode::OK);
    assert_eq!(keyless.json["opened_qty"], 2);
    assert_eq!(keyless.json["consumed_keys"], 0);
    assert_eq!(keyless.json["results"].as_array().map(Vec::len), Some(2));

    // Trade-up preview + execute.
    let tradeup = post(
        &app,
        "/api/tradeups/preview",
        &cookie,
        json!({ "instance_ids": tradeup_inputs }),
    )
    .await;
    assert_eq!(tradeup.status, StatusCode::OK);
    assert_eq!(tradeup.json["required_inputs"], 10);
    assert_eq!(tradeup.json["contract_kind"], "standard");
    assert_eq!(tradeup.json["collections"][0]["probability_bps"], 10_000);
    let prob_sum: i64 = tradeup.json["possible_outputs"]
        .as_array()
        .expect("outputs")
        .iter()
        .map(|row| row["probability_bps"].as_i64().unwrap_or(0))
        .sum();
    assert_eq!(prob_sum, 10_000);
    let invalid = post(
        &app,
        "/api/tradeups/preview",
        &cookie,
        json!({ "instance_ids": tradeup_inputs[..9] }),
    )
    .await;
    assert_eq!(invalid.status, StatusCode::BAD_REQUEST);
    assert_eq!(invalid.json["error"]["code"], "invalid_trade_up");
    let executed = post(
        &app,
        "/api/tradeups/execute",
        &cookie,
        json!({ "instance_ids": tradeup_inputs }),
    )
    .await;
    assert_eq!(executed.status, StatusCode::OK);
    let output_id = executed.json["output_instance_id"]
        .as_str()
        .expect("output id")
        .to_string();
    assert_eq!(executed.json["cost_basis_cents"], 1_000);
    assert!(executed.json["lock_until_ms"].as_i64().unwrap_or(0) > 0);
    let inv = send(
        &app,
        Method::GET,
        "/api/inventory?kind=instance",
        Some(&cookie),
        None,
    )
    .await;
    let output_row = inv.json["items"]
        .as_array()
        .expect("items")
        .iter()
        .find(|row| row["instance_id"] == output_id)
        .expect("output row");
    assert_eq!(output_row["status"], "locked");
    assert_eq!(output_row["source"], "trade_up");
}

#[tokio::test]
async fn stickers_pedigree_and_certification_http_flow() {
    let (app, state) = test_app(22).await;
    let collector = create_profile(&app, "Collector", "casual").await;
    let (cookie, _) = select_profile(&app, &collector, false).await;
    let skin_id;
    let knife_id;
    let common_second;
    let knife_second;
    {
        let mut world = state.world.lock().await;
        skin_id = world
            .mint_instance(
                &collector,
                STICKER_CRAFT_SKU,
                100_000,
                Some("fn".into()),
                Some("normal".into()),
                300,
                "test",
                None,
                None,
            )
            .expect("skin");
        world
            .mint_stack(&collector, STICKER, 4, 132, "test", None, None)
            .expect("stickers");
        knife_id = world
            .mint_instance(
                &collector,
                TARGET_SKU,
                50_000,
                Some("fn".into()),
                Some("normal".into()),
                500,
                "test",
                None,
                None,
            )
            .expect("knife");
        common_second = world
            .mint_instance(
                &collector,
                STICKER_CRAFT_SKU,
                10_000,
                Some("fn".into()),
                Some("normal".into()),
                300,
                "test",
                None,
                None,
            )
            .expect("common");
        knife_second = world
            .mint_instance(
                &collector,
                TARGET_SKU,
                400_000,
                Some("fn".into()),
                Some("normal".into()),
                500,
                "test",
                None,
                None,
            )
            .expect("knife2");
    }
    // Sticker preview/apply via HTTP.
    let sticker_body = json!({ "stickers": [{ "sku": STICKER, "qty": 2 }] });
    let preview = post(
        &app,
        &format!("/api/items/{skin_id}/stickers/preview"),
        &cookie,
        sticker_body.clone(),
    )
    .await;
    assert_eq!(preview.status, StatusCode::OK);
    assert_eq!(preview.json["slots_total"], 5);
    assert_eq!(preview.json["slots_free"], 5);
    assert_eq!(preview.json["planned"].as_array().map(Vec::len), Some(2));
    assert!(preview.json["sticker_uplift_cents"].as_i64().unwrap_or(0) > 0);
    let applied = post(
        &app,
        &format!("/api/items/{skin_id}/stickers/apply"),
        &cookie,
        sticker_body,
    )
    .await;
    assert_eq!(applied.status, StatusCode::OK);
    assert_eq!(applied.json["applied_qty"], 2);
    assert_eq!(applied.json["slots_used"], 2);
    let inv = send(
        &app,
        Method::GET,
        "/api/inventory?kind=instance",
        Some(&cookie),
        None,
    )
    .await;
    let row = inv.json["items"]
        .as_array()
        .expect("items")
        .iter()
        .find(|row| row["instance_id"] == skin_id)
        .expect("skin row");
    assert_eq!(row["stickers"].as_array().map(Vec::len), Some(2));
    assert_eq!(row["sticker_slots"], 5);
    assert_eq!(row["sticker_slots_free"], 3);
    assert_eq!(
        row["cost_basis_cents"],
        300 + preview.json["sticker_cost_basis_cents"]
            .as_i64()
            .unwrap_or(0)
    );
    let knife_row = inv.json["items"]
        .as_array()
        .expect("items")
        .iter()
        .find(|row| row["instance_id"] == knife_id)
        .expect("knife row");
    assert_eq!(knife_row["sticker_slots"], 0);
    assert_eq!(knife_row["sticker_slots_free"], 0);
    let too_many = post(
        &app,
        &format!("/api/items/{skin_id}/stickers/preview"),
        &cookie,
        json!({ "stickers": [{ "sku": STICKER, "qty": 4 }] }),
    )
    .await;
    assert_eq!(too_many.status, StatusCode::BAD_REQUEST);
    assert_eq!(too_many.json["error"]["code"], "invalid_sticker_craft");
    let knife_preview = post(
        &app,
        &format!("/api/items/{knife_id}/stickers/preview"),
        &cookie,
        json!({ "stickers": [{ "sku": STICKER, "qty": 1 }] }),
    )
    .await;
    assert_eq!(knife_preview.status, StatusCode::BAD_REQUEST);
    assert_eq!(knife_preview.json["error"]["code"], "invalid_sticker_craft");
    assert!(
        knife_preview.json["error"]["message"].as_str().is_some_and(
            |message| message.contains("knives, gloves and agents cannot hold stickers")
        )
    );

    // Sticker scrape removes one slot and destroys the sticker with no refund.
    let row_before_scrape = inv.json["items"]
        .as_array()
        .expect("items")
        .iter()
        .find(|row| row["instance_id"] == skin_id)
        .expect("skin row before scrape")
        .clone();
    let basis_before_scrape = row_before_scrape["cost_basis_cents"]
        .as_i64()
        .expect("basis");
    let value_before_scrape = row_before_scrape["value_cents"].as_i64().expect("value");
    let scraped = post(
        &app,
        &format!("/api/items/{skin_id}/stickers/scrape"),
        &cookie,
        json!({ "slot": 0 }),
    )
    .await;
    assert_eq!(scraped.status, StatusCode::OK, "{:?}", scraped.json);
    assert_eq!(scraped.json["removed"]["slot"], 0);
    assert_eq!(scraped.json["removed"]["sticker_sku"], STICKER);
    assert_eq!(scraped.json["slots_used"], 1);
    assert_eq!(scraped.json["cost_basis_cents"], basis_before_scrape);
    assert!(scraped.json["value_cents"].as_i64().unwrap_or(i64::MAX) <= value_before_scrape);
    let inv_after_scrape = send(
        &app,
        Method::GET,
        "/api/inventory?kind=instance",
        Some(&cookie),
        None,
    )
    .await;
    let row_after_scrape = inv_after_scrape.json["items"]
        .as_array()
        .expect("items")
        .iter()
        .find(|row| row["instance_id"] == skin_id)
        .expect("skin row after scrape");
    assert_eq!(
        row_after_scrape["stickers"].as_array().map(Vec::len),
        Some(1)
    );
    assert_eq!(row_after_scrape["stickers"][0]["slot"], 1);
    assert_eq!(row_after_scrape["cost_basis_cents"], basis_before_scrape);
    // Invalid slot and repeat scrape return structured errors without mutation.
    let revision_after_scrape = state.world.lock().await.revision;
    for slot in [0, 5] {
        let bad = post(
            &app,
            &format!("/api/items/{skin_id}/stickers/scrape"),
            &cookie,
            json!({ "slot": slot }),
        )
        .await;
        assert_eq!(bad.status, StatusCode::BAD_REQUEST);
        assert_eq!(bad.json["error"]["code"], "invalid_sticker_scrape");
    }
    assert_eq!(state.world.lock().await.revision, revision_after_scrape);

    // Common items never gain pedigree/certification; unknown instance is 404.
    let common_pedigree = get(&app, &format!("/api/items/{common_second}/pedigree")).await;
    assert_eq!(common_pedigree.status, StatusCode::OK);
    assert_eq!(common_pedigree.json["eligible"], false);
    assert_eq!(common_pedigree.json["entries"], json!([]));
    let common_cert = post(
        &app,
        "/api/certify/execute",
        &cookie,
        json!({ "instance_id": common_second }),
    )
    .await;
    assert_eq!(common_cert.status, StatusCode::BAD_REQUEST);
    assert_eq!(common_cert.json["error"]["code"], "provenance_ineligible");
    let missing = get(&app, "/api/items/inst_missing/pedigree").await;
    assert_eq!(missing.status, StatusCode::NOT_FOUND);
    assert_eq!(missing.json["error"]["code"], "instance_not_found");

    // Curator certification gating, fee, one-time rule and pedigree timeline.
    let locked_preview = post(
        &app,
        "/api/certify/preview",
        &cookie,
        json!({ "instance_id": knife_id }),
    )
    .await;
    assert_eq!(locked_preview.status, StatusCode::OK);
    assert_eq!(locked_preview.json["can_certify"], false);
    assert_eq!(locked_preview.json["reason"], "contact_locked");
    let locked_exec = post(
        &app,
        "/api/certify/execute",
        &cookie,
        json!({ "instance_id": knife_id }),
    )
    .await;
    assert_eq!(locked_exec.status, StatusCode::FORBIDDEN);
    assert_eq!(locked_exec.json["error"]["code"], "contact_locked");
    {
        let mut world = state.world.lock().await;
        let iris = world
            .profile_mut(&collector)
            .expect("profile")
            .contacts
            .get_mut(&domain::enums::ContactId::IrisChen)
            .expect("iris");
        iris.unlocked = true;
        iris.level = 3;
    }
    let certify_preview = post(
        &app,
        "/api/certify/preview",
        &cookie,
        json!({ "instance_id": knife_id }),
    )
    .await;
    assert_eq!(certify_preview.status, StatusCode::OK);
    assert_eq!(certify_preview.json["can_certify"], true);
    assert!(certify_preview.json["fee_cents"].as_i64().unwrap_or(0) >= 500);
    assert!(certify_preview.json["tier"].is_string());
    let balance_before = {
        let world = state.world.lock().await;
        world
            .profile(&collector)
            .expect("profile")
            .balances
            .vault_cents
    };
    let fee = certify_preview.json["fee_cents"].as_i64().expect("fee");
    let certified = post(
        &app,
        "/api/certify/execute",
        &cookie,
        json!({ "instance_id": knife_id }),
    )
    .await;
    assert_eq!(certified.status, StatusCode::OK);
    assert_eq!(certified.json["fee_cents"].as_i64(), Some(fee));
    assert!(certified.json["certificate"]["id"].is_string());
    assert_eq!(
        certified.json["vault_balance_cents"].as_i64(),
        Some(balance_before - fee)
    );
    let again = post(
        &app,
        "/api/certify/execute",
        &cookie,
        json!({ "instance_id": knife_id }),
    )
    .await;
    assert_eq!(again.status, StatusCode::CONFLICT);
    assert_eq!(again.json["error"]["code"], "already_certified");
    let pedigree = get(&app, &format!("/api/items/{knife_id}/pedigree")).await;
    assert_eq!(pedigree.status, StatusCode::OK);
    assert_eq!(pedigree.json["eligible"], true);
    assert!(pedigree.json["certificate"]["id"].is_string());
    assert!(pedigree.json["premium_bps"].as_i64().unwrap_or(0) > 0);
    assert!(
        pedigree.json["entries"]
            .as_array()
            .expect("entries")
            .iter()
            .any(|entry| entry["kind"] == "certified")
    );
    // Trust gating and next-day cap behavior through HTTP.
    {
        let mut world = state.world.lock().await;
        let iris = world
            .profile_mut(&collector)
            .expect("profile")
            .contacts
            .get_mut(&domain::enums::ContactId::IrisChen)
            .expect("iris");
        iris.level = 2;
    }
    let too_low = post(
        &app,
        "/api/certify/preview",
        &cookie,
        json!({ "instance_id": knife_second }),
    )
    .await;
    assert_eq!(too_low.json["reason"], "trust_too_low");
    let too_low_exec = post(
        &app,
        "/api/certify/execute",
        &cookie,
        json!({ "instance_id": knife_second }),
    )
    .await;
    assert_eq!(too_low_exec.status, StatusCode::FORBIDDEN);
    assert_eq!(too_low_exec.json["error"]["code"], "trust_too_low");
}

#[tokio::test]
async fn pedigree_read_lazily_activates_once_and_persists_revision() {
    const REDLINE: &str = "skin-91a429af4a60_mw_normal";
    let (app, state) = test_app(23).await;
    let collector = create_profile(&app, "Pedigree", "casual").await;
    let (cookie, _) = select_profile(&app, &collector, false).await;
    let instance_id;
    let below_id;
    {
        let mut world = state.world.lock().await;
        below_id = world
            .mint_instance(
                &collector,
                REDLINE,
                200_000,
                Some("mw".into()),
                Some("normal".into()),
                500,
                "test",
                None,
                None,
            )
            .expect("below instance");
        instance_id = world
            .mint_instance(
                &collector,
                REDLINE,
                300_000,
                Some("mw".into()),
                Some("normal".into()),
                500,
                "test",
                None,
                None,
            )
            .expect("eligible instance");
    }
    // Below-threshold item stays ineligible with an empty pedigree and no
    // activation timestamp (also public, no cookie needed).
    let below = send(
        &app,
        Method::GET,
        &format!("/api/items/{below_id}/pedigree"),
        Some(&cookie),
        None,
    )
    .await;
    assert_eq!(below.status, StatusCode::OK);
    assert_eq!(below.json["eligible"], false);
    assert!(below.json["activated_at_ms"].is_null());
    assert_eq!(below.json["entries"], json!([]));
    // Raise FVM above the threshold (market movement simulation) and read the
    // other instance: the read lazily activates it, persists and bumps revision.
    {
        let mut world = state.world.lock().await;
        let state_ref = world.market.ensure_state(REDLINE).expect("market state");
        state_ref.fvm_cents = 6_000;
        state_ref.fvm_tick_start_cents = 6_000;
    }
    let first = send(
        &app,
        Method::GET,
        &format!("/api/items/{instance_id}/pedigree"),
        Some(&cookie),
        None,
    )
    .await;
    assert_eq!(first.status, StatusCode::OK);
    assert_eq!(first.json["eligible"], true);
    assert!(first.json["activated_at_ms"].is_number());
    assert_eq!(first.json["entries"].as_array().map(Vec::len), Some(1));
    assert_eq!(first.json["entries"][0]["kind"], "activated");
    let revision_after = first.json["revision"].as_u64().expect("revision");
    // Idempotent second read: same entry/timestamp and no new revision bump.
    let second = send(
        &app,
        Method::GET,
        &format!("/api/items/{instance_id}/pedigree"),
        None,
        None,
    )
    .await;
    assert_eq!(second.status, StatusCode::OK);
    assert_eq!(
        second.json["activated_at_ms"],
        first.json["activated_at_ms"]
    );
    assert_eq!(second.json["entries"].as_array().map(Vec::len), Some(1));
    assert_eq!(second.json["revision"].as_u64(), Some(revision_after));
    // Stored state reflects activation (persisted by the read path).
    {
        let world = state.world.lock().await;
        let stored = world
            .inventory
            .instances
            .get(&instance_id)
            .expect("instance");
        assert!(stored.provenance.eligible);
        assert!(stored.provenance.backfilled);
        assert!(stored.provenance.activated_at_ms.is_some());
    }
    // Certification preview agrees with eligibility immediately.
    let preview = send(
        &app,
        Method::POST,
        "/api/certify/preview",
        Some(&cookie),
        Some(json!({ "instance_id": instance_id })),
    )
    .await;
    assert_eq!(preview.status, StatusCode::OK);
    assert_eq!(preview.json["eligible"], true);
    assert_ne!(preview.json["reason"], "provenance_ineligible");
}
