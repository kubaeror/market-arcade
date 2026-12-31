use axum::http::{Method, StatusCode};
use engine::games::{BattleMode, BattleRequest};
use serde_json::{Value, json};

use super::support::*;
use crate::common;
use crate::common::{create_profile, send_json, test_app_full};

#[tokio::test]
#[allow(clippy::too_many_lines)]
async fn open_case_opt_in_auto_sell_is_server_authoritative_grouped_and_idempotent() {
    let (app, state, profile_id, cookie) = funded_app(206).await;
    let drop_skus: Vec<String> = {
        let mut world = state.world.lock().await;
        let skus: Vec<String> = world
            .games_catalog
            .case("gcase_0001")
            .expect("gcase_0001 exists")
            .drop_table
            .iter()
            .map(|entry| entry.sku.clone())
            .collect();
        for sku in &skus {
            set_reference(&mut world, sku, 100);
        }
        reset_buyback_locked(&mut world, &skus);
        world.vault.house.treasury.reserve_cents =
            world.vault.house.treasury.reserve_cents.max(100_000_000);
        skus
    };
    assert!(!drop_skus.is_empty());
    let pref_headers = [
        ("Cookie", cookie.as_str()),
        ("X-Idempotency-Key", "auto-sell-pref-set"),
    ];
    let pref = send_json(
        &app,
        Method::PATCH,
        "/api/games/preferences",
        &pref_headers,
        Some(json!({ "auto_sell_threshold_cents": 500 })),
    )
    .await;
    assert_eq!(pref.status, StatusCode::OK, "{:?}", pref.json);
    assert_eq!(pref.json["auto_sell_threshold_cents"], json!(500));

    let balance_before = wallet_balance(&state, &profile_id).await;
    let (serial_before, history_before, ledger_before) = {
        let world = state.world.lock().await;
        (
            world.games.next_serial,
            world
                .games
                .profile(&profile_id)
                .map_or(0, |profile| profile.history.len()),
            world.ledger.len(),
        )
    };
    let open_headers = [
        ("Cookie", cookie.as_str()),
        ("X-Idempotency-Key", "auto-sell-open-1"),
    ];
    let body = json!({ "qty": 4 });
    let first = send_json(
        &app,
        Method::POST,
        "/api/games/cases/gcase_0001/open",
        &open_headers,
        Some(body.clone()),
    )
    .await;
    assert_eq!(first.status, StatusCode::OK, "{:?}", first.json);
    let auto_sell = &first.json["auto_sell"];
    assert_eq!(auto_sell["threshold_cents"], json!(500));
    assert_eq!(auto_sell["skipped_groups"], json!([]));
    let sold_groups = auto_sell["sold_groups"]
        .as_array()
        .expect("sold_groups array");
    assert!(!sold_groups.is_empty());
    assert_eq!(
        sold_groups
            .iter()
            .map(|group| group["qty"].as_u64().unwrap_or(0))
            .sum::<u64>(),
        4,
        "all four outcomes sold in grouped summaries"
    );
    for group in sold_groups {
        assert!(group["sku"].is_string());
        assert!(group["display_name"].is_string());
        assert!(group["qty"].as_u64().unwrap_or(0) >= 1);
        assert!(group["proceeds_cents"].as_i64().unwrap_or(0) > 0);
    }
    let total_proceeds = auto_sell["total_proceeds_cents"]
        .as_i64()
        .expect("total proceeds");
    assert_eq!(
        total_proceeds,
        sold_groups
            .iter()
            .map(|group| group["proceeds_cents"].as_i64().unwrap_or(0))
            .sum::<i64>()
    );
    let total_cost = first.json["total_cost_cents"].as_i64().expect("cost");
    let wallet_after = auto_sell["wallet_vault_after_cents"]
        .as_i64()
        .expect("wallet after");
    assert_eq!(wallet_after, balance_before - total_cost + total_proceeds);
    assert_eq!(wallet_balance(&state, &profile_id).await, wallet_after);
    {
        let world = state.world.lock().await;
        assert_eq!(world.games.next_serial, serial_before + 1);
        assert_eq!(
            world
                .games
                .profile(&profile_id)
                .map_or(0, |profile| profile.history.len()),
            history_before + 1
        );
        let buyback_entries = world.ledger[ledger_before..]
            .iter()
            .filter(|entry| entry.kind == engine::ledger::LedgerKind::VaultBuyback)
            .count();
        assert!(buyback_entries >= 1);
        for outcome in first.json["outcomes"].as_array().expect("outcomes") {
            let id = outcome["item_id"].as_str().expect("item id");
            if outcome["kind"] == json!("stack") {
                assert!(
                    world
                        .inventory
                        .stacks
                        .get(id)
                        .is_none_or(|stack| stack.owner_id != profile_id),
                    "auto-sold stack outcome must leave the profile: {id}"
                );
            } else {
                assert!(
                    world
                        .inventory
                        .instances
                        .get(id)
                        .is_none_or(|instance| instance.owner_id != profile_id),
                    "auto-sold instance outcome must leave the profile: {id}"
                );
            }
        }
    }

    // Replaying the same open idempotency key returns the identical body and
    // never double-sells or double-credits.
    let replay = send_json(
        &app,
        Method::POST,
        "/api/games/cases/gcase_0001/open",
        &open_headers,
        Some(body),
    )
    .await;
    assert_eq!(replay.status, StatusCode::OK, "{:?}", replay.json);
    assert_eq!(replay.json, first.json);
    assert_eq!(wallet_balance(&state, &profile_id).await, wallet_after);
    {
        let world = state.world.lock().await;
        assert_eq!(world.games.next_serial, serial_before + 1);
    }

    // Clearing the saved threshold disables auto-sell (default off): a fresh
    // result keeps every delivered outcome.
    let clear = send_json(
        &app,
        Method::PATCH,
        "/api/games/preferences",
        &[
            ("Cookie", cookie.as_str()),
            ("X-Idempotency-Key", "auto-sell-pref-clear"),
        ],
        Some(json!({ "auto_sell_threshold_cents": null })),
    )
    .await;
    assert_eq!(clear.status, StatusCode::OK, "{:?}", clear.json);
    assert_eq!(clear.json["auto_sell_threshold_cents"], Value::Null);
    let balance_before_second = wallet_balance(&state, &profile_id).await;
    let second = send_json(
        &app,
        Method::POST,
        "/api/games/cases/gcase_0001/open",
        &[
            ("Cookie", cookie.as_str()),
            ("X-Idempotency-Key", "auto-sell-open-off"),
        ],
        Some(json!({ "qty": 2 })),
    )
    .await;
    assert_eq!(second.status, StatusCode::OK, "{:?}", second.json);
    assert!(second.json.get("auto_sell").is_none() || second.json["auto_sell"].is_null());
    assert_eq!(
        wallet_balance(&state, &profile_id).await,
        balance_before_second - second.json["total_cost_cents"].as_i64().expect("cost")
    );
    {
        let world = state.world.lock().await;
        for outcome in second.json["outcomes"].as_array().expect("outcomes") {
            let id = outcome["item_id"].as_str().expect("item id");
            if outcome["kind"] == json!("stack") {
                assert_eq!(
                    world
                        .inventory
                        .stacks
                        .get(id)
                        .expect("retained stack")
                        .owner_id,
                    profile_id
                );
            } else {
                assert_eq!(
                    world
                        .inventory
                        .instances
                        .get(id)
                        .expect("retained instance")
                        .owner_id,
                    profile_id
                );
            }
        }
    }
}

#[tokio::test]
#[allow(clippy::too_many_lines)]
async fn upgrader_opt_in_auto_sell_is_grouped_credited_idempotent_and_default_off() {
    let chance_bps = 4_750;
    let seed = find_upgrade_seed(1, chance_bps, true);
    let (app, state) = test_app_full(seed).await;
    let profile_id = create_profile(&app, "Upgrader Auto Seller", "standard").await;
    set_vault_balance(&state, &profile_id, 100_000_000).await;
    let (cookie, _) = common::select_profile(&app, &profile_id, false).await;

    {
        let mut world = state.world.lock().await;
        set_reference(&mut world, STICKER, 10_000);
        set_reference(&mut world, UPGRADER_TARGET, 20_000);
        reset_buyback_locked(&mut world, &[UPGRADER_TARGET.to_string()]);
        world.vault.house.treasury.reserve_cents =
            world.vault.house.treasury.reserve_cents.max(100_000_000);
        mint_stack(&mut world, &profile_id, STICKER, 3, 5_000, "market", None);
    }
    let execute_uri = "/api/games/upgrader/execute";
    let body = json!({
        "stacks": [{ "sku": STICKER, "qty": 1 }],
        "target_sku": UPGRADER_TARGET
    });
    let body_text = body.to_string();

    let pref = send_json(
        &app,
        Method::PATCH,
        "/api/games/preferences",
        &[
            ("Cookie", cookie.as_str()),
            ("X-Idempotency-Key", "upg-auto-pref-set"),
        ],
        Some(json!({ "auto_sell_threshold_cents": 25_000 })),
    )
    .await;
    assert_eq!(pref.status, StatusCode::OK, "{:?}", pref.json);
    assert_eq!(pref.json["auto_sell_threshold_cents"], json!(25_000));

    let balance_before = wallet_balance(&state, &profile_id).await;
    let headers = [
        ("Cookie", cookie.as_str()),
        ("X-Idempotency-Key", "upg-auto-sell-1"),
    ];
    let first = request_raw(&app, Method::POST, execute_uri, &headers, Some(&body_text)).await;
    assert_eq!(first.status, StatusCode::OK, "{:?}", first.json());
    let result = first.json();
    assert_eq!(result["won"], json!(true));
    let auto_sell = &result["auto_sell"];
    assert_eq!(auto_sell["threshold_cents"], json!(25_000));
    assert_eq!(auto_sell["skipped_groups"], json!([]));
    let sold_groups = auto_sell["sold_groups"]
        .as_array()
        .expect("sold groups array");
    assert_eq!(sold_groups.len(), 1);
    assert_eq!(sold_groups[0]["sku"], json!(UPGRADER_TARGET));
    assert_eq!(sold_groups[0]["qty"], json!(1));
    assert!(sold_groups[0]["display_name"].is_string());
    let proceeds = sold_groups[0]["proceeds_cents"]
        .as_i64()
        .expect("sold proceeds");
    assert!(proceeds > 0);
    assert_eq!(auto_sell["total_proceeds_cents"], json!(proceeds));
    assert_eq!(
        auto_sell["wallet_vault_after_cents"],
        json!(balance_before + proceeds)
    );
    assert_eq!(
        wallet_balance(&state, &profile_id).await,
        balance_before + proceeds
    );
    let delivered_id = result["delivered"]["item_id"]
        .as_str()
        .expect("delivered id")
        .to_string();
    {
        let world = state.world.lock().await;
        assert!(
            world
                .inventory
                .stacks
                .get(&delivered_id)
                .is_none_or(|stack| stack.owner_id != profile_id),
            "auto-sold upgrader target leaves the profile"
        );
        assert_eq!(world.games.next_serial, 2);
    }

    let replay = request_raw(&app, Method::POST, execute_uri, &headers, Some(&body_text)).await;
    assert_eq!(replay.status, StatusCode::OK, "{:?}", replay.json());
    assert_eq!(replay.bytes, first.bytes, "replay is byte-identical");
    assert_eq!(
        wallet_balance(&state, &profile_id).await,
        balance_before + proceeds
    );

    // Clearing preference turns auto-sell off: next win retains the target.
    let clear = send_json(
        &app,
        Method::PATCH,
        "/api/games/preferences",
        &[
            ("Cookie", cookie.as_str()),
            ("X-Idempotency-Key", "upg-auto-pref-clear"),
        ],
        Some(json!({ "auto_sell_threshold_cents": null })),
    )
    .await;
    assert_eq!(clear.status, StatusCode::OK, "{:?}", clear.json);
    let second_seed = find_upgrade_seed(2, chance_bps, true);
    {
        let mut world = state.world.lock().await;
        world.seed = second_seed;
    }
    let balance_before_off = wallet_balance(&state, &profile_id).await;
    let off = request_raw(
        &app,
        Method::POST,
        execute_uri,
        &[
            ("Cookie", cookie.as_str()),
            ("X-Idempotency-Key", "upg-auto-sell-off"),
        ],
        Some(&body_text),
    )
    .await;
    assert_eq!(off.status, StatusCode::OK, "{:?}", off.json());
    let off_result = off.json();
    assert_eq!(off_result["won"], json!(true));
    assert!(off_result.get("auto_sell").is_none() || off_result["auto_sell"].is_null());
    assert_eq!(
        wallet_balance(&state, &profile_id).await,
        balance_before_off
    );
    let off_delivered_id = off_result["delivered"]["item_id"]
        .as_str()
        .expect("delivered id")
        .to_string();
    {
        let world = state.world.lock().await;
        assert_eq!(
            world
                .inventory
                .stacks
                .get(&off_delivered_id)
                .expect("retained delivered stack")
                .owner_id,
            profile_id
        );
    }

    // Loss with preference enabled returns no auto_sell summary and no credit.
    let pref_again = send_json(
        &app,
        Method::PATCH,
        "/api/games/preferences",
        &[
            ("Cookie", cookie.as_str()),
            ("X-Idempotency-Key", "upg-auto-pref-again"),
        ],
        Some(json!({ "auto_sell_threshold_cents": 25_000 })),
    )
    .await;
    assert_eq!(pref_again.status, StatusCode::OK, "{:?}", pref_again.json);
    let loss_seed = find_upgrade_seed(3, chance_bps, false);
    {
        let mut world = state.world.lock().await;
        world.seed = loss_seed;
    }
    let balance_before_loss = wallet_balance(&state, &profile_id).await;
    let loss = request_raw(
        &app,
        Method::POST,
        execute_uri,
        &[
            ("Cookie", cookie.as_str()),
            ("X-Idempotency-Key", "upg-auto-sell-loss"),
        ],
        Some(&body_text),
    )
    .await;
    assert_eq!(loss.status, StatusCode::OK, "{:?}", loss.json());
    let loss_result = loss.json();
    assert_eq!(loss_result["won"], json!(false));
    assert!(loss_result["delivered"].is_null());
    assert!(loss_result.get("auto_sell").is_none() || loss_result["auto_sell"].is_null());
    assert_eq!(
        wallet_balance(&state, &profile_id).await,
        balance_before_loss
    );
}

#[tokio::test]
#[allow(clippy::too_many_lines)]
async fn battle_opt_in_auto_sell_is_grouped_credited_idempotent_and_default_off() {
    let (app, state) = test_app_full(5121).await;
    let profile_id = create_profile(&app, "Battle Auto Seller", "standard").await;
    set_vault_balance(&state, &profile_id, 100_000_000).await;
    let (cookie, _) = common::select_profile(&app, &profile_id, false).await;
    seed_battle_bots(&state).await;
    {
        let mut world = state.world.lock().await;
        reset_case_buyback_locked(&mut world, BATTLE_CASE);
    }
    let request = BattleRequest {
        case_ids: vec![BATTLE_CASE.to_string()],
        opponents: 1,
        mode: BattleMode::Highest,
    };
    let body = json!({ "case_ids": [BATTLE_CASE], "opponents": 1 });
    let body_text = body.to_string();
    let execute_uri = "/api/games/battles";

    // Find a player-win seed first (default-off probe), then enable opt-in.
    let win_seed = find_battle_seed(&state, &profile_id, &request, true).await;
    {
        let mut world = state.world.lock().await;
        world.seed = win_seed;
    }
    let pref = send_json(
        &app,
        Method::PATCH,
        "/api/games/preferences",
        &[
            ("Cookie", cookie.as_str()),
            ("X-Idempotency-Key", "battle-auto-pref-set"),
        ],
        Some(json!({ "auto_sell_threshold_cents": 1_000_000_000_i64 })),
    )
    .await;
    assert_eq!(pref.status, StatusCode::OK, "{:?}", pref.json);
    assert_eq!(
        pref.json["auto_sell_threshold_cents"],
        json!(1_000_000_000_i64)
    );

    let balance_before = wallet_balance(&state, &profile_id).await;
    let headers = [
        ("Cookie", cookie.as_str()),
        ("X-Idempotency-Key", "battle-auto-sell-1"),
    ];
    let first = request_raw(&app, Method::POST, execute_uri, &headers, Some(&body_text)).await;
    assert_eq!(first.status, StatusCode::OK, "{:?}", first.json());
    let result = first.json();
    assert_eq!(result["winner_seat"], json!(0));
    let fee = result["entry_fee_cents"].as_i64().expect("entry fee");
    let auto_sell = &result["auto_sell"];
    assert_eq!(auto_sell["threshold_cents"], json!(1_000_000_000_i64));
    assert_eq!(auto_sell["skipped_groups"], json!([]));
    let sold_groups = auto_sell["sold_groups"]
        .as_array()
        .expect("sold groups array");
    assert!(!sold_groups.is_empty());
    let total_outcomes: u64 = result["seats"]
        .as_array()
        .expect("seats")
        .iter()
        .map(|seat| seat["outcomes"].as_array().map_or(0, Vec::len) as u64)
        .sum();
    assert_eq!(
        sold_groups
            .iter()
            .map(|group| group["qty"].as_u64().unwrap_or(0))
            .sum::<u64>(),
        total_outcomes
    );
    for group in sold_groups {
        assert!(group["sku"].is_string());
        assert!(group["display_name"].is_string());
        assert!(group["proceeds_cents"].as_i64().unwrap_or(0) > 0);
    }
    let proceeds = auto_sell["total_proceeds_cents"]
        .as_i64()
        .expect("total proceeds");
    assert_eq!(
        proceeds,
        sold_groups
            .iter()
            .map(|group| group["proceeds_cents"].as_i64().unwrap_or(0))
            .sum::<i64>()
    );
    assert_eq!(
        auto_sell["wallet_vault_after_cents"],
        json!(balance_before - fee + proceeds)
    );
    assert_eq!(
        wallet_balance(&state, &profile_id).await,
        balance_before - fee + proceeds
    );
    {
        let world = state.world.lock().await;
        for seat in result["seats"].as_array().expect("seats") {
            for entry in seat["outcomes"].as_array().expect("seat outcomes") {
                let outcome = &entry["outcome"];
                let id = outcome["item_id"].as_str().expect("item id");
                if outcome["kind"] == json!("stack") {
                    assert!(
                        world
                            .inventory
                            .stacks
                            .get(id)
                            .is_none_or(|stack| stack.owner_id != profile_id),
                        "auto-sold battle stack leaves profile"
                    );
                } else {
                    assert!(
                        world
                            .inventory
                            .instances
                            .get(id)
                            .is_none_or(|instance| instance.owner_id != profile_id),
                        "auto-sold battle instance leaves profile"
                    );
                }
            }
        }
        assert_eq!(world.games.next_serial, 2);
    }

    let replay = request_raw(&app, Method::POST, execute_uri, &headers, Some(&body_text)).await;
    assert_eq!(replay.status, StatusCode::OK, "{:?}", replay.json());
    assert_eq!(replay.bytes, first.bytes, "replay is byte-identical");
    assert_eq!(
        wallet_balance(&state, &profile_id).await,
        balance_before - fee + proceeds
    );

    // Default-off: clear preference, find a player-win seed and retain items.
    let clear = send_json(
        &app,
        Method::PATCH,
        "/api/games/preferences",
        &[
            ("Cookie", cookie.as_str()),
            ("X-Idempotency-Key", "battle-auto-pref-clear"),
        ],
        Some(json!({ "auto_sell_threshold_cents": null })),
    )
    .await;
    assert_eq!(clear.status, StatusCode::OK, "{:?}", clear.json);
    let off_seed = find_battle_seed(&state, &profile_id, &request, true).await;
    {
        let mut world = state.world.lock().await;
        world.seed = off_seed;
    }
    let balance_before_off = wallet_balance(&state, &profile_id).await;
    let off = request_raw(
        &app,
        Method::POST,
        execute_uri,
        &[
            ("Cookie", cookie.as_str()),
            ("X-Idempotency-Key", "battle-auto-sell-off"),
        ],
        Some(&body_text),
    )
    .await;
    assert_eq!(off.status, StatusCode::OK, "{:?}", off.json());
    let off_result = off.json();
    assert_eq!(off_result["winner_seat"], json!(0));
    assert!(off_result.get("auto_sell").is_none() || off_result["auto_sell"].is_null());
    assert_eq!(
        wallet_balance(&state, &profile_id).await,
        balance_before_off - off_result["entry_fee_cents"].as_i64().expect("fee")
    );
    {
        let world = state.world.lock().await;
        for seat in off_result["seats"].as_array().expect("seats") {
            for entry in seat["outcomes"].as_array().expect("seat outcomes") {
                let outcome = &entry["outcome"];
                let id = outcome["item_id"].as_str().expect("item id");
                if outcome["kind"] == json!("stack") {
                    assert_eq!(
                        world
                            .inventory
                            .stacks
                            .get(id)
                            .expect("retained stack")
                            .owner_id,
                        profile_id
                    );
                } else {
                    assert_eq!(
                        world
                            .inventory
                            .instances
                            .get(id)
                            .expect("retained instance")
                            .owner_id,
                        profile_id
                    );
                }
            }
        }
    }

    // Loss with preference set returns no auto_sell and only charges entry.
    let pref_again = send_json(
        &app,
        Method::PATCH,
        "/api/games/preferences",
        &[
            ("Cookie", cookie.as_str()),
            ("X-Idempotency-Key", "battle-auto-pref-again"),
        ],
        Some(json!({ "auto_sell_threshold_cents": 1_000_000_000_i64 })),
    )
    .await;
    assert_eq!(pref_again.status, StatusCode::OK, "{:?}", pref_again.json);
    let loss_seed = find_battle_seed(&state, &profile_id, &request, false).await;
    {
        let mut world = state.world.lock().await;
        world.seed = loss_seed;
    }
    let balance_before_loss = wallet_balance(&state, &profile_id).await;
    let loss = request_raw(
        &app,
        Method::POST,
        execute_uri,
        &[
            ("Cookie", cookie.as_str()),
            ("X-Idempotency-Key", "battle-auto-sell-loss"),
        ],
        Some(&body_text),
    )
    .await;
    assert_eq!(loss.status, StatusCode::OK, "{:?}", loss.json());
    let loss_result = loss.json();
    assert_ne!(loss_result["winner_seat"], json!(0));
    assert_eq!(loss_result["player_outcome_value_cents"], json!(0));
    assert!(loss_result.get("auto_sell").is_none() || loss_result["auto_sell"].is_null());
    assert_eq!(
        wallet_balance(&state, &profile_id).await,
        balance_before_loss - loss_result["entry_fee_cents"].as_i64().expect("fee")
    );
}
