use axum::http::StatusCode;
use engine::progression::time::DAY_MS;
use serde_json::json;

use super::support::*;
use crate::common::{self, create_profile, test_app_full};

#[tokio::test]
async fn battle_quote_to_execute_revalidates_atomically() {
    let (app, state) = test_app_full(5121).await;
    let profile_id = create_profile(&app, "Revalidate Battle", "standard").await;
    let (cookie, _) = common::select_profile(&app, &profile_id, false).await;
    let world_time = state.world.lock().await.world_time_ms;
    seed_test_bots(&state, world_time).await;
    let fee = case_price(&state, CHEAP_CASE).await;
    let body = json!({ "case_ids": [CHEAP_CASE], "opponents": 1 });
    let quote_headers = [("Cookie", cookie.as_str())];

    let quote = post_json_raw(&app, QUOTE_URI, &quote_headers, &body).await;
    assert_eq!(quote.status, StatusCode::OK, "{:?}", quote.json());
    assert_eq!(quote.json()["valid"], json!(true), "{:?}", quote.json());
    assert_eq!(quote.json()["can_execute"], json!(true));
    assert_eq!(quote.json()["entry_fee_cents"], json!(fee));

    // Player Vault funds mutated after the quote: execute rejects atomically.
    set_vault_balance(&state, &profile_id, fee - 1).await;
    let before_funds = world_snapshot(&state).await;
    let serial_before_funds = state.world.lock().await.games.next_serial;
    let funds_fail = post_json_raw(
        &app,
        EXECUTE_URI,
        &[
            ("Cookie", cookie.as_str()),
            ("X-Idempotency-Key", "battle-reval-funds"),
        ],
        &body,
    )
    .await;
    assert_eq!(
        funds_fail.status,
        StatusCode::BAD_REQUEST,
        "{:?}",
        funds_fail.json()
    );
    let error = funds_fail.json();
    assert_eq!(error["error"]["code"], json!("insufficient_funds"));
    assert_eq!(error["error"]["required_cents"], json!(fee));
    assert_eq!(error["error"]["available_cents"], json!(fee - 1));
    assert_eq!(world_snapshot(&state).await, before_funds);
    assert_eq!(
        state.world.lock().await.games.next_serial,
        serial_before_funds
    );

    // Bots mutated after the quote: execute re-selects and rejects atomically.
    set_vault_balance(&state, &profile_id, 100_000_000).await;
    let bots_snapshot = state.world.lock().await.bots.bots.clone();
    state
        .commit_mutation(|world| {
            world.bots.bots.clear();
            Ok(())
        })
        .await
        .expect("clear bots");
    let before_bots = world_snapshot(&state).await;
    let serial_before_bots = state.world.lock().await.games.next_serial;
    let bots_fail = post_json_raw(
        &app,
        EXECUTE_URI,
        &[
            ("Cookie", cookie.as_str()),
            ("X-Idempotency-Key", "battle-reval-bots"),
        ],
        &body,
    )
    .await;
    assert_eq!(
        bots_fail.status,
        StatusCode::CONFLICT,
        "{:?}",
        bots_fail.json()
    );
    let error = bots_fail.json();
    assert_eq!(error["error"]["code"], json!("insufficient_battle_bots"));
    assert_eq!(error["error"]["requested"], json!(1));
    assert_eq!(error["error"]["available"], json!(0));
    assert_eq!(world_snapshot(&state).await, before_bots);
    assert_eq!(
        state.world.lock().await.games.next_serial,
        serial_before_bots
    );

    state
        .commit_mutation(|world| {
            world.bots.bots = bots_snapshot;
            Ok(())
        })
        .await
        .expect("restore bots");

    // Seasonal quote in-season, execute after crossing the season boundary.
    let (aligned_case, _off_season_case, _event_case) = seasonal_case_ids(&state).await;
    let season_body = json!({ "case_ids": [aligned_case], "opponents": 1 });
    let season_quote = post_json_raw(&app, QUOTE_URI, &quote_headers, &season_body).await;
    assert_eq!(
        season_quote.status,
        StatusCode::OK,
        "{:?}",
        season_quote.json()
    );
    assert_eq!(
        season_quote.json()["valid"],
        json!(true),
        "{:?}",
        season_quote.json()
    );
    assert_eq!(season_quote.json()["can_execute"], json!(true));
    state
        .commit_mutation(|world| {
            world.world_time_ms = world.world_time_ms.saturating_add(30 * DAY_MS);
            Ok(())
        })
        .await
        .expect("advance to next season");
    let before_season = world_snapshot(&state).await;
    let serial_before_season = state.world.lock().await.games.next_serial;
    let season_fail = post_json_raw(
        &app,
        EXECUTE_URI,
        &[
            ("Cookie", cookie.as_str()),
            ("X-Idempotency-Key", "battle-reval-season"),
        ],
        &season_body,
    )
    .await;
    assert_eq!(
        season_fail.status,
        StatusCode::CONFLICT,
        "{:?}",
        season_fail.json()
    );
    assert_eq!(
        season_fail.json()["error"]["code"],
        json!("game_case_unavailable_season")
    );
    assert_eq!(world_snapshot(&state).await, before_season);
    assert_eq!(
        state.world.lock().await.games.next_serial,
        serial_before_season
    );
}

#[tokio::test]
async fn battle_repeated_executions_consume_weekly_budget_then_reject_atomically() {
    let (app, state) = test_app_full(5131).await;
    let profile_id = create_profile(&app, "Budget Battle", "standard").await;
    let (cookie, _) = common::select_profile(&app, &profile_id, false).await;
    let world_time = state.world.lock().await.world_time_ms;
    seed_test_bots(&state, world_time).await;
    let fee = case_price(&state, CHEAP_CASE).await;
    let start_vault = 10_000_000_i64;
    set_vault_balance(&state, &profile_id, start_vault).await;
    let bot_vault = 5_000_000_i64;
    let (firm_id, actor_id) = install_single_budget_bot(&state, bot_vault, fee * 2).await;

    let body = json!({ "case_ids": [CHEAP_CASE], "opponents": 1 });
    let quote_headers = [("Cookie", cookie.as_str())];
    let quote = post_json_raw(&app, QUOTE_URI, &quote_headers, &body).await;
    assert_eq!(quote.status, StatusCode::OK, "{:?}", quote.json());
    let q = quote.json();
    assert_eq!(q["valid"], json!(true), "{q}");
    assert_eq!(q["selected_bots"].as_array().map(Vec::len), Some(1));
    assert_eq!(q["selected_bots"][0]["firm_id"], json!(firm_id));
    assert_eq!(q["selected_bots"][0]["actor_id"], json!(actor_id));
    assert_eq!(
        q["selected_bots"][0]["weekly_budget_remaining_cents"],
        json!(fee * 2)
    );

    for attempt in 1..=2_i64 {
        let key = format!("battle-budget-{attempt}");
        let headers = [
            ("Cookie", cookie.as_str()),
            ("X-Idempotency-Key", key.as_str()),
        ];
        let response = post_json_raw(&app, EXECUTE_URI, &headers, &body).await;
        assert_eq!(
            response.status,
            StatusCode::OK,
            "attempt {attempt}: {:?}",
            response.json()
        );
        let result = response.json();
        assert_eq!(result["record_id"], json!(format!("game_{attempt:06}")));
        assert_eq!(result["entry_fee_cents"], json!(fee));
        let tracking = battle_tracking(&state, &profile_id, &actor_id, &firm_id).await;
        assert_eq!(tracking.0, u64::try_from(attempt + 1).expect("serial fits"));
        assert_eq!(tracking.1, usize::try_from(attempt).expect("history fits"));
        assert_eq!(tracking.2, start_vault - fee * attempt);
        assert_eq!(tracking.3, bot_vault - fee * attempt);
        assert_eq!(tracking.4, fee * attempt);
    }

    let before_quote = world_snapshot(&state).await;
    let quote_exhausted = post_json_raw(&app, QUOTE_URI, &quote_headers, &body).await;
    assert_eq!(
        quote_exhausted.status,
        StatusCode::OK,
        "{:?}",
        quote_exhausted.json()
    );
    let qe = quote_exhausted.json();
    assert_eq!(qe["valid"], json!(false));
    assert_eq!(qe["can_execute"], json!(false));
    assert_eq!(qe["errors"].as_array().map(Vec::len), Some(1), "{qe}");
    assert_eq!(qe["errors"][0]["code"], json!("insufficient_battle_bots"));
    assert_eq!(qe["eligible_bots"], json!([]));
    assert_eq!(qe["selected_bots"], json!([]));
    assert_eq!(qe["entry_fee_cents"], json!(fee));
    assert_eq!(world_snapshot(&state).await, before_quote);

    let before_fail = world_snapshot(&state).await;
    let tracking_before = battle_tracking(&state, &profile_id, &actor_id, &firm_id).await;
    let failed = post_json_raw(
        &app,
        EXECUTE_URI,
        &[
            ("Cookie", cookie.as_str()),
            ("X-Idempotency-Key", "battle-budget-3"),
        ],
        &body,
    )
    .await;
    assert_eq!(failed.status, StatusCode::CONFLICT, "{:?}", failed.json());
    let error = failed.json();
    assert_eq!(error["error"]["code"], json!("insufficient_battle_bots"));
    assert_eq!(error["error"]["requested"], json!(1));
    assert_eq!(error["error"]["available"], json!(0));
    assert_eq!(world_snapshot(&state).await, before_fail);
    assert_eq!(
        battle_tracking(&state, &profile_id, &actor_id, &firm_id).await,
        tracking_before,
        "budget rejection must not debit wallets, mint items or bump serial/history"
    );
}
