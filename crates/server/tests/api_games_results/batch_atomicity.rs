use axum::http::{Method, StatusCode};
use engine::inventory::StackMintSpec;
use serde_json::json;

use super::support::*;
use crate::common::send_json;

#[tokio::test]
#[allow(clippy::too_many_lines)]
async fn result_batch_atomic_failure_error_extras_and_missing_price() {
    let (app, state, profile_id, cookie) = funded_app(204).await;
    let sell_uri = "/api/games/result-actions/sell-to-vault";
    let preview_uri = "/api/games/result-actions/sell-to-vault/preview";

    let (good, locked, promo, collateral, older, game_one, game_two, non_tradable_game) = {
        let mut world = state.world.lock().await;
        let mut skus = vec![STICKER.to_string()];
        reset_buyback_locked(&mut world, &skus);
        set_reference(&mut world, STICKER, 300);
        skus.clear();
        let world_time = world.world_time_ms;
        let good = mint_stack(&mut world, &profile_id, STICKER, 1, 300, "game_case", None);
        let locked = mint_stack(
            &mut world,
            &profile_id,
            STICKER,
            1,
            300,
            "game_case",
            Some(world_time + 50_000),
        );
        let promo = world
            .mint_stack_with_metadata(StackMintSpec {
                owner_id: profile_id.clone(),
                sku: STICKER.to_string(),
                qty: 1,
                cost_basis_total_cents: 300,
                source: "game_case".to_string(),
                origin_source: "game_case".to_string(),
                promo_purchase: true,
                ..StackMintSpec::default()
            })
            .expect("promo stack");
        let collateral = world
            .mint_stack_with_metadata(StackMintSpec {
                owner_id: profile_id.clone(),
                sku: STICKER.to_string(),
                qty: 1,
                cost_basis_total_cents: 300,
                source: "game_case".to_string(),
                origin_source: "game_case".to_string(),
                collateral_id: Some("col_1".to_string()),
                ..StackMintSpec::default()
            })
            .expect("collateral stack");
        let older = mint_stack(
            &mut world,
            &profile_id,
            STICKER,
            3,
            900,
            "vault_purchase",
            None,
        );
        // Distinct game-origin sources keep the two merged test lots separate
        // under the stack merge key.
        let game_one = mint_stack(&mut world, &profile_id, STICKER, 1, 300, "upgrader", None);
        let game_two = mint_stack(
            &mut world,
            &profile_id,
            STICKER,
            1,
            300,
            "game_battle",
            None,
        );
        let non_tradable_game = mint_stack(&mut world, &profile_id, KEY, 1, 100, "game_case", None);
        (
            good,
            locked,
            promo,
            collateral,
            older,
            game_one,
            game_two,
            non_tradable_game,
        )
    };

    for (failing_id, expected_code, key) in [
        (locked.as_str(), "item_locked", "exec-locked"),
        (promo.as_str(), "invalid_game_request", "exec-promo"),
        (collateral.as_str(), "collateral_locked", "exec-collateral"),
        (
            non_tradable_game.as_str(),
            "item_not_tradable",
            "exec-nontradable",
        ),
    ] {
        let body = json!({
            "items": [
                { "kind": "stack", "item_id": good },
                { "kind": "stack", "item_id": failing_id }
            ],
            "threshold_cents": 1_000_000_000_i64
        });
        let snapshot_before = world_snapshot(&state).await;
        let balance_before = wallet_balance(&state, &profile_id).await;
        let preview = send_json(
            &app,
            Method::POST,
            preview_uri,
            &[("Cookie", cookie.as_str())],
            Some(body.clone()),
        )
        .await;
        assert_eq!(preview.status, StatusCode::OK, "{:?}", preview.json);
        assert_eq!(preview.json["can_execute"], json!(false));
        let lines = preview.json["lines"].as_array().expect("lines");
        let failing_line = line_for(lines, failing_id);
        assert_eq!(failing_line["selected"], json!(false));
        assert_eq!(failing_line["error"]["code"], json!(expected_code));
        assert_eq!(failing_line["error"]["item_id"], json!(failing_id));
        assert_eq!(
            world_snapshot(&state).await,
            snapshot_before,
            "preview with failure must not mutate"
        );

        let failure = send_json(
            &app,
            Method::POST,
            sell_uri,
            &[("Cookie", cookie.as_str()), ("X-Idempotency-Key", key)],
            Some(body),
        )
        .await;
        assert_eq!(
            failure.status,
            StatusCode::BAD_REQUEST,
            "{:?}",
            failure.json
        );
        assert_eq!(
            failure.json["error"]["code"], "game_result_action_failed",
            "{:?}",
            failure.json
        );
        assert_eq!(failure.json["error"]["item_id"], json!(failing_id));
        assert_eq!(failure.json["error"]["item_code"], json!(expected_code));
        assert!(failure.json["error"]["message"].is_string());
        assert_eq!(
            world_snapshot(&state).await,
            snapshot_before,
            "failed batch must be atomic and leave world byte-identical"
        );
        assert_eq!(wallet_balance(&state, &profile_id).await, balance_before);
        {
            let world = state.world.lock().await;
            assert!(world.inventory.stacks.contains_key(&good));
            assert!(
                world
                    .games
                    .profile(&profile_id)
                    .is_none_or(|profile| profile.history.is_empty()),
                "result failures must not add game history"
            );
        }
    }

    // Exact stack-lot identity: selling the two game-origin stacks consumes
    // only those exact lots and leaves a pre-existing same-SKU older stack
    // untouched.
    let older_before = {
        let world = state.world.lock().await;
        world
            .inventory
            .stacks
            .get(&older)
            .expect("older stack")
            .clone()
    };
    let identity_items = vec![
        json!({ "kind": "stack", "item_id": game_one }),
        json!({ "kind": "stack", "item_id": game_two }),
    ];
    let identity_body = json!({
        "items": identity_items,
        "threshold_cents": 1_000_000_000_i64
    });
    let preview_identity = send_json(
        &app,
        Method::POST,
        preview_uri,
        &[("Cookie", cookie.as_str())],
        Some(identity_body.clone()),
    )
    .await;
    assert_eq!(
        preview_identity.status,
        StatusCode::OK,
        "{:?}",
        preview_identity.json
    );
    assert_eq!(preview_identity.json["can_execute"], json!(true));
    let expected_identity_total = preview_identity.json["total_proceeds_cents"]
        .as_i64()
        .expect("total");
    let identity_balance_before = wallet_balance(&state, &profile_id).await;
    let identity_history_before = {
        let world = state.world.lock().await;
        world
            .games
            .profile(&profile_id)
            .map_or(0, |profile| profile.history.len())
    };
    let identity_serial_before = {
        let world = state.world.lock().await;
        world.games.next_serial
    };
    let identity_sale = send_json(
        &app,
        Method::POST,
        sell_uri,
        &[
            ("Cookie", cookie.as_str()),
            ("X-Idempotency-Key", "exec-exact-lots"),
        ],
        Some(identity_body),
    )
    .await;
    assert_eq!(
        identity_sale.status,
        StatusCode::OK,
        "{:?}",
        identity_sale.json
    );
    assert_eq!(identity_sale.json["sold"].as_array().map(Vec::len), Some(2));
    let sold_ids: Vec<&str> = identity_sale.json["sold"]
        .as_array()
        .expect("sold")
        .iter()
        .map(|line| line["item_id"].as_str().expect("item id"))
        .collect();
    assert_eq!(sold_ids, vec![game_one.as_str(), game_two.as_str()]);
    assert_eq!(
        identity_sale.json["total_proceeds_cents"],
        json!(expected_identity_total)
    );
    assert_eq!(
        wallet_balance(&state, &profile_id).await,
        identity_balance_before + expected_identity_total
    );
    {
        let world = state.world.lock().await;
        assert!(!world.inventory.stacks.contains_key(&game_one));
        assert!(!world.inventory.stacks.contains_key(&game_two));
        let older_after = world.inventory.stacks.get(&older).expect("older remains");
        assert_eq!(older_after.qty, older_before.qty);
        assert_eq!(
            older_after.cost_basis_total_cents,
            older_before.cost_basis_total_cents
        );
        assert_eq!(
            world
                .games
                .profile(&profile_id)
                .map_or(0, |profile| profile.history.len()),
            identity_history_before,
            "result sale must not pollute game history"
        );
        assert_eq!(world.games.next_serial, identity_serial_before);
    }

    // Missing usable price reference: preview reports a line error and
    // execute fails closed with 503 games_unavailable without mutation.
    let missing_stack = {
        let mut world = state.world.lock().await;
        let stack = mint_stack(&mut world, &profile_id, STICKER, 1, 300, "game_case", None);
        world.market.pricebook_references.remove(STICKER);
        stack
    };
    let missing_body = json!({
        "items": [{ "kind": "stack", "item_id": missing_stack }],
        "threshold_cents": 1_000_000_000_i64
    });
    let missing_snapshot = world_snapshot(&state).await;
    let missing_preview = send_json(
        &app,
        Method::POST,
        preview_uri,
        &[("Cookie", cookie.as_str())],
        Some(missing_body.clone()),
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
    let missing_line = line_for(
        missing_preview.json["lines"].as_array().expect("lines"),
        &missing_stack,
    );
    assert_eq!(missing_line["selected"], json!(false));
    assert_eq!(missing_line["error"]["code"], json!("games_unavailable"));
    assert_eq!(missing_line["error"]["item_id"], json!(missing_stack));
    assert_eq!(
        world_snapshot(&state).await,
        missing_snapshot,
        "missing-price preview must not mutate"
    );
    let missing_execute = send_json(
        &app,
        Method::POST,
        sell_uri,
        &[
            ("Cookie", cookie.as_str()),
            ("X-Idempotency-Key", "exec-missing-price"),
        ],
        Some(missing_body),
    )
    .await;
    assert_eq!(
        missing_execute.status,
        StatusCode::SERVICE_UNAVAILABLE,
        "{:?}",
        missing_execute.json
    );
    assert_eq!(missing_execute.json["error"]["code"], "games_unavailable");
    assert_eq!(
        world_snapshot(&state).await,
        missing_snapshot,
        "missing-price execute must not mutate"
    );
    {
        let world = state.world.lock().await;
        assert!(world.inventory.stacks.contains_key(&missing_stack));
    }
}

#[tokio::test]
#[allow(clippy::too_many_lines)]
async fn result_batch_stack_qty_aggregates_refs_and_sells_exact_units() {
    let (app, state, profile_id, cookie) = funded_app(205).await;
    let preview_uri = "/api/games/result-actions/sell-to-vault/preview";
    let sell_uri = "/api/games/result-actions/sell-to-vault";
    let stack_id = {
        let mut world = state.world.lock().await;
        reset_buyback_locked(&mut world, &[STICKER.to_string()]);
        set_reference(&mut world, STICKER, 300);
        mint_stack(&mut world, &profile_id, STICKER, 3, 900, "game_case", None)
    };

    let preview = send_json(
        &app,
        Method::POST,
        preview_uri,
        &[("Cookie", cookie.as_str())],
        Some(json!({
            "items": [{ "kind": "stack", "item_id": stack_id, "qty": 2 }]
        })),
    )
    .await;
    assert_eq!(preview.status, StatusCode::OK, "{:?}", preview.json);
    assert_eq!(preview.json["can_execute"], json!(true));
    let line = &preview.json["lines"][0];
    assert_eq!(line["qty"], json!(2));
    assert_eq!(line["current_intrinsic_value_cents"], json!(300));
    let unit = line["buyback_unit_cents"].as_i64().expect("unit");
    assert_eq!(line["buyback_total_cents"], json!(unit * 2));
    assert_eq!(preview.json["total_proceeds_cents"], json!(unit * 2));

    let repeated_preview = send_json(
        &app,
        Method::POST,
        preview_uri,
        &[("Cookie", cookie.as_str())],
        Some(json!({
            "items": [
                { "kind": "stack", "item_id": stack_id, "qty": 1 },
                { "kind": "stack", "item_id": stack_id }
            ]
        })),
    )
    .await;
    assert_eq!(
        repeated_preview.status,
        StatusCode::OK,
        "{:?}",
        repeated_preview.json
    );
    assert_eq!(
        repeated_preview.json["lines"].as_array().map(Vec::len),
        Some(1),
        "repeated canonical stack refs aggregate into one line"
    );
    assert_eq!(repeated_preview.json["lines"][0]["qty"], json!(2));
    assert_eq!(
        repeated_preview.json["total_proceeds_cents"],
        preview.json["total_proceeds_cents"]
    );

    let executed = send_json(
        &app,
        Method::POST,
        sell_uri,
        &[
            ("Cookie", cookie.as_str()),
            ("X-Idempotency-Key", "exec-stack-qty"),
        ],
        Some(json!({
            "items": [{ "kind": "stack", "item_id": stack_id, "qty": 2 }]
        })),
    )
    .await;
    assert_eq!(executed.status, StatusCode::OK, "{:?}", executed.json);
    assert_eq!(executed.json["sold"][0]["qty"], json!(2));
    assert_eq!(
        executed.json["sold"][0]["proceeds_cents"],
        preview.json["total_proceeds_cents"]
    );
    {
        let world = state.world.lock().await;
        assert_eq!(
            world
                .inventory
                .stacks
                .get(&stack_id)
                .expect("remainder stack")
                .qty,
            1
        );
    }

    // Requesting more than the remaining stack quantity is a per-line
    // insufficient_items preview error and atomic execute error.
    let over_preview = send_json(
        &app,
        Method::POST,
        preview_uri,
        &[("Cookie", cookie.as_str())],
        Some(json!({
            "items": [{ "kind": "stack", "item_id": stack_id, "qty": 2 }]
        })),
    )
    .await;
    assert_eq!(over_preview.status, StatusCode::OK);
    assert_eq!(over_preview.json["can_execute"], json!(false));
    assert_eq!(
        over_preview.json["lines"][0]["error"]["code"],
        json!("insufficient_items")
    );
    let over_execute = send_json(
        &app,
        Method::POST,
        sell_uri,
        &[
            ("Cookie", cookie.as_str()),
            ("X-Idempotency-Key", "exec-stack-over"),
        ],
        Some(json!({
            "items": [{ "kind": "stack", "item_id": stack_id, "qty": 2 }]
        })),
    )
    .await;
    assert_eq!(over_execute.status, StatusCode::BAD_REQUEST);
    assert_eq!(
        over_execute.json["error"]["code"],
        json!("game_result_action_failed")
    );
    assert_eq!(
        over_execute.json["error"]["item_code"],
        json!("insufficient_items")
    );

    // Instance refs remain qty 1 only; qty > 1 or duplicate instance refs are
    // shape errors (400 invalid_game_request).
    for (key, items) in [
        (
            "shape-instance-qty",
            json!([{ "kind": "instance", "item_id": "inst_x", "qty": 2 }]),
        ),
        (
            "shape-instance-dup",
            json!([
                { "kind": "instance", "item_id": "inst_x" },
                { "kind": "instance", "item_id": "inst_x" }
            ]),
        ),
        (
            "shape-stack-zero",
            json!([{ "kind": "stack", "item_id": stack_id, "qty": 0 }]),
        ),
    ] {
        let response = send_json(
            &app,
            Method::POST,
            &format!("{sell_uri}?probe={key}"),
            &[("Cookie", cookie.as_str()), ("X-Idempotency-Key", key)],
            Some(json!({ "items": items })),
        )
        .await;
        assert_eq!(
            response.status,
            StatusCode::BAD_REQUEST,
            "{key}: {:?}",
            response.json
        );
        assert_eq!(
            response.json["error"]["code"],
            json!("invalid_game_request")
        );
    }
}
