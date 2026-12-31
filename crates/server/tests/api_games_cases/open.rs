use std::sync::Arc;

use axum::http::{Method, StatusCode};
use persistence::MemoryWorldStore;
use serde_json::{Value, json};

use super::support::*;
use crate::common::{self, create_profile, send_json, session_cookie, test_app_full};

#[tokio::test]
#[allow(clippy::too_many_lines)]
async fn open_requires_idempotency_key_and_replays_after_restart() {
    let store = Arc::new(MemoryWorldStore::new());
    let seed = 104;
    let (app, state) = full_app_with_store(seed, Arc::clone(&store)).await;
    let profile_id = create_profile(&app, "Case Opener", "standard").await;
    set_vault_balance(&state, &profile_id, 10_000_000).await;
    let (cookie, _) = common::select_profile(&app, &profile_id, false).await;

    let missing_key = send_json(
        &app,
        Method::POST,
        "/api/games/cases/gcase_0001/open",
        &[("Cookie", cookie.as_str())],
        Some(json!({ "qty": 1 })),
    )
    .await;
    assert_eq!(missing_key.status, StatusCode::BAD_REQUEST);
    assert_eq!(missing_key.json["error"]["code"], "invalid_request");

    let unknown_field = send_json(
        &app,
        Method::POST,
        "/api/games/cases/gcase_0001/open",
        &[
            ("Cookie", cookie.as_str()),
            ("X-Idempotency-Key", "bad-body"),
        ],
        Some(json!({ "qty": 1, "stop_on_win": true })),
    )
    .await;
    assert_eq!(unknown_field.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(unknown_field.json["error"]["code"], "invalid_request");

    let balance_before = {
        let world = state.world.lock().await;
        world.venue_balance(&profile_id, domain::enums::Wallet::Vault)
    };
    assert_eq!(balance_before, 10_000_000);
    let (owned_before, serial_before) = {
        let world = state.world.lock().await;
        (
            world.owned_stacks(&profile_id).len() + world.owned_instances(&profile_id).len(),
            world.games.next_serial,
        )
    };
    assert_eq!(serial_before, 1);

    let first = send_json(
        &app,
        Method::POST,
        "/api/games/cases/gcase_0001/open",
        &[("Cookie", cookie.as_str()), ("X-Idempotency-Key", "open-1")],
        Some(json!({ "qty": 1 })),
    )
    .await;
    assert_eq!(first.status, StatusCode::OK, "{:?}", first.json);
    assert_eq!(first.json["case_id"], json!("gcase_0001"));
    assert_eq!(first.json["qty"], json!(1));
    assert_eq!(first.json["serial"], json!(1));
    assert_eq!(first.json["record_id"], json!("game_000001"));
    let price = first.json["price_per_open_cents"].as_i64().expect("price");
    assert_eq!(first.json["total_cost_cents"], json!(price));
    let outcomes = first.json["outcomes"].as_array().expect("outcomes");
    assert_eq!(outcomes.len(), 1);
    assert!(outcomes[0]["item_id"].is_string());
    assert!(outcomes[0]["sku"].is_string());
    let minted_id = outcomes[0]["item_id"]
        .as_str()
        .expect("item id")
        .to_string();

    let (balance_after, owned_after, serial_after, history_len) = {
        let world = state.world.lock().await;
        let owned =
            world.owned_stacks(&profile_id).len() + world.owned_instances(&profile_id).len();
        let history_len = world
            .games
            .profile(&profile_id)
            .map_or(0, |profile| profile.history.len());
        (
            world.venue_balance(&profile_id, domain::enums::Wallet::Vault),
            owned,
            world.games.next_serial,
            history_len,
        )
    };
    assert_eq!(balance_after, balance_before - price);
    assert_eq!(owned_after, owned_before + 1);
    assert_eq!(serial_after, 2);
    assert_eq!(history_len, 1);
    {
        let world = state.world.lock().await;
        assert!(
            world.inventory.stacks.contains_key(&minted_id)
                || world.inventory.instances.contains_key(&minted_id),
            "minted outcome exists in inventory"
        );
    }

    let retry = send_json(
        &app,
        Method::POST,
        "/api/games/cases/gcase_0001/open",
        &[("Cookie", cookie.as_str()), ("X-Idempotency-Key", "open-1")],
        Some(json!({ "qty": 1 })),
    )
    .await;
    assert_eq!(retry.status, StatusCode::OK);
    assert_eq!(
        retry.json, first.json,
        "replay returns identical body/revision"
    );
    let (balance_replay, owned_replay, serial_replay) = {
        let world = state.world.lock().await;
        (
            world.venue_balance(&profile_id, domain::enums::Wallet::Vault),
            world.owned_stacks(&profile_id).len() + world.owned_instances(&profile_id).len(),
            world.games.next_serial,
        )
    };
    assert_eq!(balance_replay, balance_after, "no double charge");
    assert_eq!(owned_replay, owned_after, "no duplicate item");
    assert_eq!(serial_replay, serial_after, "no reroll/reserial");

    // Reusing the key with a different case or qty is rejected.
    let same_key_qty = send_json(
        &app,
        Method::POST,
        "/api/games/cases/gcase_0001/open",
        &[("Cookie", cookie.as_str()), ("X-Idempotency-Key", "open-1")],
        Some(json!({ "qty": 2 })),
    )
    .await;
    assert_eq!(same_key_qty.status, StatusCode::CONFLICT);
    assert_eq!(same_key_qty.json["error"]["code"], "idempotency_key_reused");
    let same_key_case = send_json(
        &app,
        Method::POST,
        "/api/games/cases/gcase_0002/open",
        &[("Cookie", cookie.as_str()), ("X-Idempotency-Key", "open-1")],
        Some(json!({ "qty": 1 })),
    )
    .await;
    assert_eq!(same_key_case.status, StatusCode::CONFLICT);
    assert_eq!(
        same_key_case.json["error"]["code"],
        "idempotency_key_reused"
    );

    // Failed validation is not cached: the same key succeeds once valid.
    let invalid_qty = send_json(
        &app,
        Method::POST,
        "/api/games/cases/gcase_0001/open",
        &[
            ("Cookie", cookie.as_str()),
            ("X-Idempotency-Key", "retry-after-error"),
        ],
        Some(json!({ "qty": 0 })),
    )
    .await;
    assert_eq!(invalid_qty.status, StatusCode::BAD_REQUEST);
    assert_eq!(invalid_qty.json["error"]["code"], "invalid_game_request");
    let valid_after_error = send_json(
        &app,
        Method::POST,
        "/api/games/cases/gcase_0001/open",
        &[
            ("Cookie", cookie.as_str()),
            ("X-Idempotency-Key", "retry-after-error"),
        ],
        Some(json!({ "qty": 1 })),
    )
    .await;
    assert_eq!(
        valid_after_error.status,
        StatusCode::OK,
        "{:?}",
        valid_after_error.json
    );
    let (
        balance_before_restart,
        owned_before_restart,
        serial_before_restart,
        history_before_restart,
    ) = {
        let world = state.world.lock().await;
        (
            world.venue_balance(&profile_id, domain::enums::Wallet::Vault),
            world.owned_stacks(&profile_id).len() + world.owned_instances(&profile_id).len(),
            world.games.next_serial,
            world
                .games
                .profile(&profile_id)
                .map_or(0, |profile| profile.history.len()),
        )
    };
    assert_eq!(serial_before_restart, 3);
    assert_eq!(history_before_restart, 2);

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

    let replay_after_restart = send_json(
        &restarted_app,
        Method::POST,
        "/api/games/cases/gcase_0001/open",
        &[
            ("Cookie", restarted_cookie.as_str()),
            ("X-Idempotency-Key", "open-1"),
        ],
        Some(json!({ "qty": 1 })),
    )
    .await;
    assert_eq!(
        replay_after_restart.status,
        StatusCode::OK,
        "{:?}",
        replay_after_restart.json
    );
    assert_eq!(
        replay_after_restart.json, first.json,
        "replay after restart returns original body/revision"
    );
    let world = restarted_state.world.lock().await;
    assert_eq!(
        world.venue_balance(&profile_id, domain::enums::Wallet::Vault),
        balance_before_restart,
        "restart replay did not recharge"
    );
    assert_eq!(
        world.owned_stacks(&profile_id).len() + world.owned_instances(&profile_id).len(),
        owned_before_restart,
        "restart replay did not duplicate items"
    );
    assert_eq!(world.games.next_serial, serial_before_restart);
    assert_eq!(
        world
            .games
            .profile(&profile_id)
            .map_or(0, |profile| profile.history.len()),
        history_before_restart
    );
}

#[tokio::test]
async fn open_bulk_100_http_body_under_32kib_and_roundtrip_replay() {
    let (app, state) = test_app_full(105).await;
    let profile_id = create_profile(&app, "Bulk Opener", "standard").await;
    set_vault_balance(&state, &profile_id, 100_000_000).await;
    let (cookie, _) = common::select_profile(&app, &profile_id, false).await;

    let balance_before = {
        let world = state.world.lock().await;
        world.venue_balance(&profile_id, domain::enums::Wallet::Vault)
    };
    let headers = [
        ("Cookie", cookie.as_str()),
        ("X-Idempotency-Key", "bulk-100"),
    ];
    let first = request_raw(
        &app,
        Method::POST,
        "/api/games/cases/gcase_0001/open",
        &headers,
        Some(r#"{"qty":100}"#),
    )
    .await;
    assert_eq!(first.status, StatusCode::OK);
    assert!(
        first.bytes.len() <= domain::games::GAME_WIRE_MAX_BYTES,
        "bulk response {} bytes exceeds {}",
        first.bytes.len(),
        domain::games::GAME_WIRE_MAX_BYTES
    );
    let body = first.json();
    assert_eq!(body["qty"], json!(100));
    assert_eq!(body["serial"], json!(1));
    let price = body["price_per_open_cents"].as_i64().expect("price");
    assert_eq!(body["total_cost_cents"], json!(price * 100));
    let outcomes = body["outcomes"].as_array().expect("outcomes");
    assert_eq!(outcomes.len(), 100);
    for outcome in outcomes {
        for key in [
            "kind",
            "item_id",
            "sku",
            "estimated_value_cents",
            "roll_bps",
        ] {
            assert!(outcome.get(key).is_some(), "outcome missing {key}");
        }
        for forbidden in ["name", "image", "description"] {
            assert!(
                outcome.get(forbidden).is_none(),
                "compact outcome must not embed `{forbidden}`"
            );
        }
        if let Some(display_name) = outcome.get("display_name").and_then(Value::as_str) {
            assert!(!display_name.is_empty());
            assert_ne!(display_name, outcome["sku"].as_str().unwrap_or_default());
        }
    }
    let balance_after = {
        let world = state.world.lock().await;
        world.venue_balance(&profile_id, domain::enums::Wallet::Vault)
    };
    assert_eq!(balance_after, balance_before - price * 100);

    let replay = request_raw(
        &app,
        Method::POST,
        "/api/games/cases/gcase_0001/open",
        &headers,
        Some(r#"{"qty":100}"#),
    )
    .await;
    assert_eq!(replay.status, StatusCode::OK);
    assert_eq!(replay.bytes, first.bytes, "bulk replay byte-identical");
    {
        let world = state.world.lock().await;
        assert_eq!(
            world.venue_balance(&profile_id, domain::enums::Wallet::Vault),
            balance_after,
            "bulk replay did not double charge"
        );
    }

    let history = get_cookie(&app, "/api/games/history?limit=50", &cookie).await;
    assert_eq!(history.status, StatusCode::OK, "{:?}", history.json);
    assert_eq!(history.json["total"], json!(1));
    let items = history.json["items"].as_array().expect("history items");
    assert_eq!(items.len(), 1);
    assert_eq!(items[0]["kind"], json!("case_open"));
    assert_eq!(items[0]["id"], json!("game_000001"));
    assert_eq!(items[0]["qty"], json!(100));
    assert_eq!(items[0]["outcomes"].as_array().map(Vec::len), Some(100));
    assert!(history.json["revision"].is_u64());
    assert!(history.json["world_time_ms"].is_i64());

    let stats = get_cookie(&app, "/api/games/stats", &cookie).await;
    assert_eq!(stats.status, StatusCode::OK, "{:?}", stats.json);
    assert_eq!(stats.json["lifetime"]["cases_opened"], json!(100));
    assert_eq!(stats.json["lifetime"]["case_open_requests"], json!(1));
    assert_eq!(
        stats.json["lifetime"]["case_spend_cents"],
        json!(price * 100)
    );
}
