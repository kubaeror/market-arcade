//! Task 7 HTTP tests: Quiet Desk access gate, indications, preview/execute,
//! history/exposure privacy, no public tape/SSE and leak remains off-tape.

#![allow(clippy::too_many_lines, clippy::similar_names)]

mod common;

use axum::Router;
use axum::http::{Method, StatusCode};
use common::{TestResponse, create_profile, select_profile, send_json, test_app};
use domain::enums::ContactId;
use engine::quiet::QuietDealRequest;
use engine::venues::StackLine;
use serde_json::{Value, json};
use server::state::AppState;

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

async fn unlock_cipher(state: &AppState, profile: &str, level: u8) {
    let mut world = state.world.lock().await;
    let entry = world
        .profile_mut(profile)
        .expect("profile")
        .contacts
        .get_mut(&ContactId::CipherNowak)
        .expect("cipher");
    entry.unlocked = true;
    entry.level = level;
}

#[tokio::test]
async fn quiet_http_flow_privacy_no_tape_or_sse_and_structured_errors() {
    let (app, state) = test_app(41).await;
    let unauth = get(&app, "/api/quiet/indications", None).await;
    assert_eq!(unauth.status, StatusCode::UNAUTHORIZED);
    let alice = create_profile(&app, "Alice", "casual").await;
    let bob = create_profile(&app, "Bob", "casual").await;
    let (alice_cookie, _) = select_profile(&app, &alice, false).await;
    let locked = get(&app, "/api/quiet/indications", Some(&alice_cookie)).await;
    assert_eq!(locked.status, StatusCode::FORBIDDEN);
    assert_eq!(locked.json["error"]["code"], "contact_locked");
    assert_eq!(locked.json["error"]["contact"], "cipher_nowak");
    unlock_cipher(&state, &alice, 1).await;
    let (before_snapshot, before_revision) = {
        let world = state.world.lock().await;
        (world.to_snapshot_value().expect("snapshot"), world.revision)
    };
    let qc1_stack = {
        let world = state.world.lock().await;
        world
            .quiet_counterparty_holdings("qc_1")
            .into_iter()
            .find(|(sku, qty)| sku.ends_with("_stack") && *qty > 0)
            .map(|(sku, _)| sku)
            .expect("seeded qc_1 stack")
    };
    let fresh_quote = post(
        &app,
        "/api/quiet/quote",
        Some(&alice_cookie),
        json!({
            "counterparty_id": "qc_1",
            "receive_stacks": [{ "sku": qc1_stack, "qty": 1 }]
        }),
    )
    .await;
    assert_eq!(fresh_quote.status, StatusCode::OK);
    assert_eq!(fresh_quote.json["revision"], before_revision);
    assert_eq!(fresh_quote.json["cut_bps"], 400);
    let indications = get(&app, "/api/quiet/indications", Some(&alice_cookie)).await;
    assert_eq!(indications.status, StatusCode::OK);
    assert_eq!(indications.json["revision"], before_revision);
    {
        let world = state.world.lock().await;
        assert_eq!(world.revision, before_revision);
        assert_eq!(
            world.to_snapshot_value().expect("snapshot"),
            before_snapshot
        );
    }
    let items = indications.json["items"].as_array().expect("indications");
    assert!(items.len() >= 2);
    for indication in items {
        let sku = indication["sku"].as_str().expect("indication sku");
        let name = indication["display_name"]
            .as_str()
            .expect("indication display_name");
        assert!(!name.is_empty());
        assert_ne!(name, sku);
    }
    let ask = items
        .iter()
        .find(|indication| indication["side"] == "ask")
        .expect("ask indication");
    let indication_id = ask["id"].as_str().expect("id").to_string();
    let quote_body = json!({ "indication_id": indication_id, "qty": 1 });
    let preview = post(
        &app,
        "/api/quiet/quote",
        Some(&alice_cookie),
        quote_body.clone(),
    )
    .await;
    assert_eq!(preview.status, StatusCode::OK);
    assert_eq!(preview.json["cut_bps"], 400);
    let exposure = get(&app, "/api/quiet/exposure", Some(&alice_cookie)).await;
    assert_eq!(exposure.status, StatusCode::OK);
    assert_eq!(exposure.json["exposure"], 0);

    // Subscribe to public SSE before the Quiet mutation: no event may be sent.
    let mut rx = state.events.subscribe();
    let executed = post(&app, "/api/quiet/execute", Some(&alice_cookie), quote_body).await;
    assert_eq!(executed.status, StatusCode::OK);
    assert_eq!(executed.json["status"], "settled");
    assert!(executed.json["revision"].as_u64().unwrap_or(0) > 0);
    assert!(
        rx.try_recv().is_err(),
        "quiet settlement must not broadcast SSE"
    );
    let history = get(&app, "/api/quiet/history", Some(&alice_cookie)).await;
    assert_eq!(history.status, StatusCode::OK);
    assert_eq!(history.json["total"], 1);
    assert_eq!(history.json["items"][0]["cut_bps"], 400);
    for summary in history.json["items"][0]["receive_instance_summaries"]
        .as_array()
        .into_iter()
        .flatten()
    {
        let sku = summary["sku"].as_str().expect("summary sku");
        let name = summary["display_name"]
            .as_str()
            .expect("summary display_name");
        assert!(!name.is_empty());
        assert_ne!(name, sku);
    }
    let deal_id = executed.json["id"].as_str().expect("deal id").to_string();
    let deal = get(
        &app,
        &format!("/api/quiet/deals/{deal_id}"),
        Some(&alice_cookie),
    )
    .await;
    assert_eq!(deal.status, StatusCode::OK);
    let tape = get(&app, "/api/tape", None).await;
    assert_eq!(tape.json["total"], 0);
    let exposure = get(&app, "/api/quiet/exposure", Some(&alice_cookie)).await;
    assert!(exposure.json["exposure"].as_i64().unwrap_or(0) > 0);

    // Privacy: another profile cannot access Alice's Quiet data.
    let (bob_cookie, _) = select_profile(&app, &bob, true).await;
    unlock_cipher(&state, &bob, 1).await;
    let foreign_query = get(
        &app,
        &format!("/api/quiet/history?profile_id={alice}"),
        Some(&bob_cookie),
    )
    .await;
    assert_eq!(foreign_query.status, StatusCode::FORBIDDEN);
    assert_eq!(foreign_query.json["error"]["code"], "forbidden");
    let bob_history = get(&app, "/api/quiet/history", Some(&bob_cookie)).await;
    assert_eq!(bob_history.status, StatusCode::OK);
    assert_eq!(bob_history.json["total"], 0);
    let foreign_deal = get(
        &app,
        &format!("/api/quiet/deals/{deal_id}"),
        Some(&bob_cookie),
    )
    .await;
    assert_eq!(foreign_deal.status, StatusCode::NOT_FOUND);
    assert_eq!(foreign_deal.json["error"]["code"], "quiet_deal_not_found");
    let foreign_accept = post(
        &app,
        &format!("/api/quiet/deals/{deal_id}/accept"),
        Some(&bob_cookie),
        json!({}),
    )
    .await;
    assert_eq!(foreign_accept.status, StatusCode::NOT_FOUND);
    assert_eq!(foreign_accept.json["error"]["code"], "quiet_deal_not_found");

    // Cooling-off structured error.
    {
        let mut world = state.world.lock().await;
        let day = u64::try_from(world.world_time_ms.div_euclid(86_400_000)).unwrap_or(0);
        world
            .quiet
            .exposures
            .entry(alice.clone())
            .or_default()
            .exposure = 90;
        if let Some(entry) = world.quiet.exposures.get_mut(&alice) {
            entry.cooling_off = true;
            entry.last_decay_day = day;
        }
    }
    let (alice_cookie, _) = select_profile(&app, &alice, true).await;
    let cooling = post(
        &app,
        "/api/quiet/quote",
        Some(&alice_cookie),
        json!({
            "counterparty_id": "qc_1",
            "give_stacks": [{ "sku": "sticker-34_stack", "qty": 1 }],
            "give_pct_bps": 9000
        }),
    )
    .await;
    assert_eq!(cooling.status, StatusCode::CONFLICT);
    assert_eq!(cooling.json["error"]["code"], "quiet_cooling_off");
    assert_eq!(cooling.json["error"]["exposure"], 90);
    assert_eq!(cooling.json["error"]["resume_below"], 70);

    // Drain session selection events, then induce a leak via an engine loop
    // (with exposure reset) and confirm the public tape and SSE remain clean.
    while rx.try_recv().is_ok() {}
    {
        let mut world = state.world.lock().await;
        world.quiet.depth_usage.clear();
        let cheat_sku = {
            let mut skus: Vec<(String, i64)> = world
                .catalog
                .skus
                .iter()
                .filter(|(_, meta)| meta.stackable)
                .map(|(id, meta)| (id.clone(), meta.seed_price_cents))
                .collect();
            skus.sort_by_key(|(_, price)| *price);
            skus[0].0.clone()
        };
        world
            .mint_stack(&alice, &cheat_sku, 300, 1, "test", None, None)
            .expect("mint");
        let cp = world.quiet.counterparties.get("qc_1").cloned().expect("cp");
        let day = u64::try_from(world.world_time_ms.div_euclid(86_400_000)).unwrap_or(0);
        for _ in 0..300 {
            {
                let entry = world.quiet.exposures.entry(alice.clone()).or_default();
                entry.exposure = 80;
                entry.cooling_off = false;
                entry.last_decay_day = day;
            }
            world.quiet.depth_usage.clear();
            let deal = world
                .create_quiet_deal(
                    &alice,
                    &QuietDealRequest {
                        counterparty_id: Some(cp.id.clone()),
                        give_stacks: vec![StackLine {
                            sku: cheat_sku.clone(),
                            qty: 1,
                        }],
                        ..QuietDealRequest::default()
                    },
                    1,
                )
                .expect("deal");
            if deal
                .settlement
                .as_ref()
                .is_some_and(|settlement| settlement.leak_id.is_some())
            {
                break;
            }
        }
        assert!(!world.quiet.leaks.is_empty());
        assert_eq!(world.tape.entries.len(), 0);
    }
    let tape_after_leak = get(&app, "/api/tape", None).await;
    assert_eq!(tape_after_leak.json["total"], 0);
    assert!(rx.try_recv().is_err());
}

#[tokio::test]
async fn quiet_client_percentage_override_fields_are_ignored() {
    let (app, state) = test_app(43).await;
    let alice = create_profile(&app, "Alice", "casual").await;
    let (alice_cookie, _) = select_profile(&app, &alice, true).await;
    unlock_cipher(&state, &alice, 1).await;
    let (sku, give_pct, receive_pct, margin, fvm) = {
        let mut world = state.world.lock().await;
        let cp = world.quiet.counterparties.get("qc_1").expect("cp").clone();
        let holdings = world.quiet_counterparty_holdings(&cp.id);
        let (sku, _) = holdings
            .iter()
            .find(|(sku, qty)| sku.ends_with("_stack") && **qty >= 2)
            .map(|(sku, qty)| (sku.clone(), *qty))
            .expect("qc_1 stack");
        let fvm = world.venue_unit_fvm_cents(&sku, None).max(1);
        world
            .mint_stack(&alice, &sku, 1, fvm, "test", None, None)
            .expect("mint give stack");
        (
            sku,
            cp.archetype.default_give_pct_bps(),
            cp.archetype.default_receive_pct_bps(),
            cp.archetype.margin_bps(),
            fvm,
        )
    };
    let receive_value = engine::valuation::mul_div_sat(fvm, receive_pct, 10_000).max(1);
    let required = engine::valuation::mul_div_sat(receive_value, 10_000 + margin, 10_000);
    for exploit_pct in [1i64, 30_000] {
        let quote = post(
            &app,
            "/api/quiet/quote",
            Some(&alice_cookie),
            json!({
                "counterparty_id": "qc_1",
                "receive_stacks": [{ "sku": sku, "qty": 1 }],
                "give_pct_bps": exploit_pct,
                "receive_pct_bps": exploit_pct
            }),
        )
        .await;
        assert_eq!(quote.status, StatusCode::OK);
        assert_eq!(quote.json["give_pct_bps"], give_pct);
        assert_eq!(quote.json["receive_pct_bps"], receive_pct);
        assert_eq!(quote.json["receive_value_cents"], receive_value);
        assert!(quote.json["receive_value_cents"].as_i64().unwrap_or(0) >= fvm);
        let sell_quote = post(
            &app,
            "/api/quiet/quote",
            Some(&alice_cookie),
            json!({
                "counterparty_id": "qc_1",
                "give_stacks": [{ "sku": sku, "qty": 1 }],
                "give_pct_bps": exploit_pct,
                "receive_pct_bps": exploit_pct
            }),
        )
        .await;
        assert_eq!(sell_quote.status, StatusCode::OK);
        assert_eq!(sell_quote.json["give_pct_bps"], give_pct);
        assert_eq!(sell_quote.json["receive_pct_bps"], receive_pct);
        assert!(
            sell_quote.json["give_value_cents"]
                .as_i64()
                .unwrap_or(i64::MAX)
                <= fvm
        );
    }
    let executed = post(
        &app,
        "/api/quiet/offers",
        Some(&alice_cookie),
        json!({
            "counterparty_id": "qc_1",
            "receive_stacks": [{ "sku": sku, "qty": 1 }],
            "give_pct_bps": 1,
            "receive_pct_bps": 1,
            "profile_topup_cents": required
        }),
    )
    .await;
    assert_eq!(executed.status, StatusCode::OK);
    assert_eq!(executed.json["status"], "settled");
    assert_eq!(executed.json["receive_pct_bps"], receive_pct);
    assert_eq!(executed.json["receive_value_cents"], receive_value);
    assert!(executed.json["receive_value_cents"].as_i64().unwrap_or(0) >= fvm);
}

#[tokio::test]
async fn quiet_counterparty_inventories_gate_and_shape() {
    let (app, state) = test_app(42).await;
    let unauth = get(&app, "/api/quiet/counterparties", None).await;
    assert_eq!(unauth.status, StatusCode::UNAUTHORIZED);
    let alice = create_profile(&app, "Alice", "casual").await;
    let (alice_cookie, _) = select_profile(&app, &alice, false).await;
    let locked = get(&app, "/api/quiet/counterparties", Some(&alice_cookie)).await;
    assert_eq!(locked.status, StatusCode::FORBIDDEN);
    assert_eq!(locked.json["error"]["code"], "contact_locked");

    unlock_cipher(&state, &alice, 1).await;
    let response = get(&app, "/api/quiet/counterparties", Some(&alice_cookie)).await;
    assert_eq!(response.status, StatusCode::OK);
    let items = response.json["items"].as_array().expect("items array");
    assert_eq!(items.len(), 5);
    let first = &items[0];
    assert!(first["id"].as_str().is_some_and(|id| id.starts_with("qc_")));
    assert!(first["label"].as_str().is_some());
    assert!(first["archetype"].as_str().is_some());
    assert!(first["capital_cents"].as_i64().is_some());
    let positions = first["items"].as_array().expect("inventory items");
    assert!(!positions.is_empty());
    for position in positions {
        let sku = position["sku"].as_str().expect("position sku");
        let name = position["display_name"]
            .as_str()
            .expect("position display_name");
        assert!(!name.is_empty());
        assert_ne!(name, sku);
        assert!(position["fvm_cents"].as_i64().is_some_and(|fvm| fvm >= 0));
        assert!(position["qty"].as_u64().is_some_and(|qty| qty > 0));
        match position["kind"].as_str() {
            Some("instance") => assert!(position["instance_id"].as_str().is_some()),
            Some("stack") => assert!(position["instance_id"].is_null()),
            other => panic!("unexpected kind: {other:?}"),
        }
    }

    let foreign = get(
        &app,
        &format!("/api/quiet/counterparties?profile_id={}", "p_9999"),
        Some(&alice_cookie),
    )
    .await;
    assert_eq!(foreign.status, StatusCode::FORBIDDEN);
    assert_eq!(foreign.json["error"]["code"], "forbidden");
}
