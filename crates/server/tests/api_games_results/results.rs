use std::fs;
use std::path::PathBuf;
use std::sync::Arc;

use axum::http::{Method, StatusCode};
use domain::enums::Wallet;
use persistence::MemoryWorldStore;
use serde_json::{Value, json};

use super::support::*;
use crate::common;
use crate::common::{create_profile, send_json, session_cookie, test_app};

#[tokio::test]
#[allow(clippy::too_many_lines)]
async fn result_preview_requires_session_and_is_read_only() {
    let (app, state, profile_id, cookie) = funded_app(201).await;
    let preview_uri = "/api/games/result-actions/sell-to-vault/preview";

    let no_session = send_json(
        &app,
        Method::POST,
        preview_uri,
        &[],
        Some(json!({
            "items": [{ "kind": "stack", "item_id": "stk_missing" }],
            "threshold_cents": 1000
        })),
    )
    .await;
    assert_eq!(no_session.status, StatusCode::UNAUTHORIZED);
    assert_eq!(no_session.json["error"]["code"], "unauthorized");

    let opened = open_case(&app, &cookie, "preview-open", "gcase_0001", 4).await;
    let outcomes = opened["outcomes"].as_array().expect("outcomes");
    let items = outcome_refs(outcomes);
    let skus = outcome_skus(outcomes);
    reset_buyback(&state, &skus).await;

    let body = json!({
        "items": items,
        "threshold_cents": 1_000_000_000_i64
    });
    let before_snapshot = world_snapshot(&state).await;
    let (before_revision, before_serial, before_balance) = {
        let world = state.world.lock().await;
        (
            world.revision,
            world.games.next_serial,
            world.venue_balance(&profile_id, Wallet::Vault),
        )
    };
    let preview = send_json(
        &app,
        Method::POST,
        preview_uri,
        &[("Cookie", cookie.as_str())],
        Some(body.clone()),
    )
    .await;
    assert_eq!(preview.status, StatusCode::OK, "{:?}", preview.json);
    assert!(
        preview.headers.get("etag").is_none(),
        "preview must not emit ETag"
    );
    assert!(
        preview.headers.get("cache-control").is_none(),
        "preview must not emit cache headers"
    );
    assert!(preview.json["revision"].is_u64());
    assert!(preview.json["world_time_ms"].is_i64());
    assert_eq!(preview.json["selected_count"], json!(items.len()));
    assert_eq!(preview.json["can_execute"], json!(true));
    assert_eq!(preview.json["wallet_vault_cents"], json!(before_balance));
    let lines = preview.json["lines"].as_array().expect("lines");
    assert_eq!(lines.len(), items.len());
    let mut total_proceeds = 0i64;
    for line in lines {
        assert_eq!(line["selected"], json!(true), "{line}");
        assert_eq!(line["error"], Value::Null);
        assert!(line["current_intrinsic_value_cents"].as_i64().unwrap_or(0) > 0);
        assert!(line["buyback_unit_cents"].as_i64().unwrap_or(0) > 0);
        assert_eq!(line["buyback_unit_cents"], line["buyback_total_cents"]);
        total_proceeds += line["buyback_total_cents"].as_i64().expect("line total");
        assert_eq!(line["qty"], json!(1));
    }
    assert_eq!(preview.json["total_proceeds_cents"], json!(total_proceeds));
    assert!(total_proceeds > 0);
    let after_preview_snapshot = world_snapshot(&state).await;
    assert_eq!(
        after_preview_snapshot, before_snapshot,
        "preview must not mutate world"
    );
    {
        let world = state.world.lock().await;
        assert_eq!(world.revision, before_revision);
        assert_eq!(world.games.next_serial, before_serial);
    }

    // Unknown / malformed fields are 422 invalid_request.
    let unknown_field = send_json(
        &app,
        Method::POST,
        preview_uri,
        &[("Cookie", cookie.as_str())],
        Some(json!({
            "items": [{ "kind": "stack", "item_id": "stk_x" }],
            "threshold_cents": 1000,
            "stop_on_win": true
        })),
    )
    .await;
    assert_eq!(unknown_field.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(unknown_field.json["error"]["code"], "invalid_request");
    let missing_items = send_json(
        &app,
        Method::POST,
        preview_uri,
        &[("Cookie", cookie.as_str())],
        Some(json!({ "threshold_cents": 1000 })),
    )
    .await;
    assert_eq!(missing_items.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(missing_items.json["error"]["code"], "invalid_request");

    // Missing usable price for a referenced line is a 200 preview line error.
    let missing_sku = outcomes[0]["sku"].as_str().expect("sku").to_string();
    let missing_ref = outcomes[0].clone();
    let missing_item_id = missing_ref["item_id"].as_str().expect("item id");
    state
        .commit_mutation(|world| {
            world.market.pricebook_references.remove(&missing_sku);
            Ok(())
        })
        .await
        .expect("remove price reference");
    let missing_before = world_snapshot(&state).await;
    let missing_preview = send_json(
        &app,
        Method::POST,
        preview_uri,
        &[("Cookie", cookie.as_str())],
        Some(json!({
            "items": [{ "kind": missing_ref["kind"], "item_id": missing_ref["item_id"] }],
            "threshold_cents": 1_000_000_000_i64
        })),
    )
    .await;
    assert_eq!(
        missing_preview.status,
        StatusCode::OK,
        "{:?}",
        missing_preview.json
    );
    assert_eq!(missing_preview.json["can_execute"], json!(false));
    assert_eq!(missing_preview.json["selected_count"], json!(0));
    assert_eq!(missing_preview.json["total_proceeds_cents"], json!(0));
    let line = line_for(
        missing_preview.json["lines"].as_array().expect("lines"),
        missing_item_id,
    );
    assert_eq!(line["selected"], json!(false));
    assert_eq!(line["sku"], json!(missing_sku));
    assert_eq!(line["error"]["code"], json!("games_unavailable"));
    assert_eq!(line["error"]["item_id"], json!(missing_item_id));
    assert_eq!(
        world_snapshot(&state).await,
        missing_before,
        "missing-price preview must not mutate"
    );

    // Curated world without games artifact: preview fails closed 503.
    let (curated, curated_state) = test_app(202).await;
    let profile_id = create_profile(&curated, "Curated Result", "standard").await;
    let _ = curated_state;
    let (curated_cookie, _) = common::select_profile(&curated, &profile_id, false).await;
    let absent = send_json(
        &curated,
        Method::POST,
        preview_uri,
        &[("Cookie", curated_cookie.as_str())],
        Some(json!({
            "items": [{ "kind": "stack", "item_id": "stk_missing" }],
            "threshold_cents": 1000
        })),
    )
    .await;
    assert_eq!(absent.status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(absent.json["error"]["code"], "games_unavailable");
}

#[tokio::test]
#[allow(clippy::too_many_lines)]
async fn result_batch_execute_requires_key_replays_after_restart_and_409() {
    let store = Arc::new(MemoryWorldStore::new());
    let seed = 203;
    let (app, state) = full_app_with_store(seed, Arc::clone(&store)).await;
    let profile_id = create_profile(&app, "Batch Seller", "standard").await;
    set_vault_balance(&state, &profile_id, 100_000_000).await;
    let (cookie, _) = common::select_profile(&app, &profile_id, false).await;

    let opened = open_case(&app, &cookie, "batch-open", "gcase_0001", 3).await;
    let outcomes = opened["outcomes"].as_array().expect("outcomes");
    let items = outcome_refs(outcomes);
    let skus = outcome_skus(outcomes);
    reset_buyback(&state, &skus).await;

    let sell_uri = "/api/games/result-actions/sell-to-vault";
    let preview_uri = "/api/games/result-actions/sell-to-vault/preview";
    let body_value = json!({
        "items": items,
        "threshold_cents": 1_000_000_000_i64
    });
    let body_text = body_value.to_string();

    let preview = send_json(
        &app,
        Method::POST,
        preview_uri,
        &[("Cookie", cookie.as_str())],
        Some(body_value.clone()),
    )
    .await;
    assert_eq!(preview.status, StatusCode::OK, "{:?}", preview.json);
    assert_eq!(preview.json["can_execute"], json!(true));
    let expected_total = preview.json["total_proceeds_cents"]
        .as_i64()
        .expect("preview total");
    assert!(expected_total > 0);

    let balance_before = wallet_balance(&state, &profile_id).await;
    let (history_before, serial_before, ledger_before) = {
        let world = state.world.lock().await;
        (
            world
                .games
                .profile(&profile_id)
                .map_or(0, |profile| profile.history.len()),
            world.games.next_serial,
            world.ledger.len(),
        )
    };
    let snapshot_before = world_snapshot(&state).await;

    let missing_key = send_json(
        &app,
        Method::POST,
        sell_uri,
        &[("Cookie", cookie.as_str())],
        Some(body_value.clone()),
    )
    .await;
    assert_eq!(missing_key.status, StatusCode::BAD_REQUEST);
    assert_eq!(missing_key.json["error"]["code"], "invalid_request");
    let no_cookie = send_json(
        &app,
        Method::POST,
        sell_uri,
        &[("X-Idempotency-Key", "exec-no-auth")],
        Some(body_value.clone()),
    )
    .await;
    assert_eq!(no_cookie.status, StatusCode::UNAUTHORIZED);
    assert_eq!(no_cookie.json["error"]["code"], "unauthorized");
    let unknown_field = send_json(
        &app,
        Method::POST,
        sell_uri,
        &[
            ("Cookie", cookie.as_str()),
            ("X-Idempotency-Key", "exec-unknown"),
        ],
        Some(json!({
            "items": items,
            "threshold_cents": 1_000_000_000_i64,
            "stop_on_win": true
        })),
    )
    .await;
    assert_eq!(unknown_field.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(unknown_field.json["error"]["code"], "invalid_request");
    let missing_items = send_json(
        &app,
        Method::POST,
        sell_uri,
        &[
            ("Cookie", cookie.as_str()),
            ("X-Idempotency-Key", "exec-missing"),
        ],
        Some(json!({ "threshold_cents": 1_000_000_000_i64 })),
    )
    .await;
    assert_eq!(missing_items.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(missing_items.json["error"]["code"], "invalid_request");
    assert_eq!(
        world_snapshot(&state).await,
        snapshot_before,
        "rejected requests did not mutate"
    );
    assert_eq!(wallet_balance(&state, &profile_id).await, balance_before);

    let headers = [("Cookie", cookie.as_str()), ("X-Idempotency-Key", "exec-1")];
    let first = request_raw(&app, Method::POST, sell_uri, &headers, Some(&body_text)).await;
    assert_eq!(first.status, StatusCode::OK, "{:?}", first.json());
    let result = first.json();
    assert!(result["revision"].is_u64());
    assert!(result["world_time_ms"].is_i64());
    let sold = result["sold"].as_array().expect("sold");
    assert_eq!(sold.len(), items.len());
    let mut sold_total = 0i64;
    for (sold_line, item) in sold.iter().zip(&items) {
        assert_eq!(sold_line["item_id"], item["item_id"]);
        assert_eq!(sold_line["kind"], item["kind"]);
        assert_eq!(sold_line["qty"], json!(1));
        assert!(
            sold_line["current_intrinsic_value_cents"]
                .as_i64()
                .unwrap_or(0)
                > 0
        );
        let proceeds = sold_line["proceeds_cents"].as_i64().expect("proceeds");
        assert!(proceeds > 0);
        sold_total += proceeds;
    }
    assert_eq!(result["skipped"], json!([]));
    assert_eq!(result["total_proceeds_cents"], json!(sold_total));
    assert_eq!(sold_total, expected_total, "execute matches preview total");
    assert_eq!(
        result["wallet_vault_after_cents"],
        json!(balance_before + sold_total)
    );
    assert_eq!(
        wallet_balance(&state, &profile_id).await,
        balance_before + sold_total,
        "actual Vault balance credits match sum of sold proceeds"
    );
    {
        let world = state.world.lock().await;
        for item in &items {
            let id = item["item_id"].as_str().expect("item id");
            let still_owned = world
                .inventory
                .stacks
                .get(id)
                .is_some_and(|stack| stack.owner_id == profile_id)
                || world
                    .inventory
                    .instances
                    .get(id)
                    .is_some_and(|instance| instance.owner_id == profile_id);
            assert!(!still_owned, "sold item {id} must leave the profile");
        }
        let new_ledger = &world.ledger[ledger_before..];
        assert_eq!(new_ledger.len(), items.len());
        assert_eq!(
            new_ledger
                .iter()
                .map(|entry| entry.amount_cents)
                .sum::<i64>(),
            sold_total
        );
        assert_eq!(
            world
                .games
                .profile(&profile_id)
                .map_or(0, |profile| profile.history.len()),
            history_before,
            "result sale must not add game history"
        );
        assert_eq!(world.games.next_serial, serial_before);
    }
    let ledger_after_first = {
        let world = state.world.lock().await;
        world.ledger.len()
    };

    let replay = request_raw(&app, Method::POST, sell_uri, &headers, Some(&body_text)).await;
    assert_eq!(replay.status, StatusCode::OK);
    assert_eq!(
        replay.bytes, first.bytes,
        "same key replay is byte-identical"
    );
    assert_eq!(
        wallet_balance(&state, &profile_id).await,
        balance_before + sold_total
    );
    {
        let world = state.world.lock().await;
        assert_eq!(world.ledger.len(), ledger_after_first, "no double credit");
        assert_eq!(
            world
                .games
                .profile(&profile_id)
                .map_or(0, |profile| profile.history.len()),
            history_before
        );
    }

    // Same key with a different body (order, threshold, qty omission vs
    // explicit 1, or item) returns 409 idempotency_key_reused.
    let mut reversed = items.clone();
    reversed.reverse();
    let explicit_qty_items: Vec<Value> = items
        .iter()
        .enumerate()
        .map(|(index, item)| {
            if index == 0 {
                json!({ "kind": item["kind"], "item_id": item["item_id"], "qty": 1 })
            } else {
                item.clone()
            }
        })
        .collect();
    let mut other_items = items.clone();
    other_items[0] = json!({ "kind": "stack", "item_id": "stk_other" });
    for other_body in [
        json!({ "items": reversed, "threshold_cents": 1_000_000_000_i64 }),
        json!({ "items": items, "threshold_cents": 999_999_999_i64 }),
        json!({ "items": explicit_qty_items, "threshold_cents": 1_000_000_000_i64 }),
        json!({ "items": other_items, "threshold_cents": 1_000_000_000_i64 }),
        json!({ "items": items, "threshold_cents": null }),
    ] {
        let conflict = send_json(&app, Method::POST, sell_uri, &headers, Some(other_body)).await;
        assert_eq!(conflict.status, StatusCode::CONFLICT, "{:?}", conflict.json);
        assert_eq!(conflict.json["error"]["code"], "idempotency_key_reused");
    }
    assert_eq!(
        wallet_balance(&state, &profile_id).await,
        balance_before + sold_total
    );

    drop(state);
    drop(app);
    let (restarted_app, restarted_state) = full_app_with_store(seed, Arc::clone(&store)).await;
    let select = send_json(
        &restarted_app,
        Method::POST,
        "/api/session/select",
        &[],
        Some(json!({ "profile_id": profile_id })),
    )
    .await;
    assert_eq!(select.status, StatusCode::OK, "{:?}", select.json);
    let restarted_cookie = session_cookie(&select.headers).expect("session cookie");
    let restarted_headers = [
        ("Cookie", restarted_cookie.as_str()),
        ("X-Idempotency-Key", "exec-1"),
    ];
    let replay_after_restart = request_raw(
        &restarted_app,
        Method::POST,
        sell_uri,
        &restarted_headers,
        Some(&body_text),
    )
    .await;
    assert_eq!(
        replay_after_restart.status,
        StatusCode::OK,
        "{:?}",
        replay_after_restart.json()
    );
    assert_eq!(replay_after_restart.bytes, first.bytes);
    assert_eq!(
        wallet_balance(&restarted_state, &profile_id).await,
        balance_before + sold_total,
        "restart replay does not re-sell or double-credit"
    );
    {
        let world = restarted_state.world.lock().await;
        assert_eq!(world.ledger.len(), ledger_after_first);
        assert_eq!(
            world
                .games
                .profile(&profile_id)
                .map_or(0, |profile| profile.history.len()),
            history_before
        );
    }
}

#[test]
fn result_batch_docs_route_parity() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let docs = fs::read_to_string(root.join("docs/API.md")).expect("read docs/API.md");
    for row in [
        "| `POST` | `/api/games/result-actions/sell-to-vault/preview` |",
        "| `POST` | `/api/games/result-actions/sell-to-vault` |",
    ] {
        assert!(docs.contains(row), "docs/API.md route index missing {row}");
    }
    for code in [
        "invalid_game_request",
        "invalid_game_preferences",
        "games_unavailable",
        "game_result_action_failed",
    ] {
        assert!(
            docs.contains(&format!("`{code}`")),
            "docs/API.md error index missing {code}"
        );
    }
}
