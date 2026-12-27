//! Task T11/T12 HTTP tests: operator economy summary and immediate public
//! accounting visibility.

#![allow(clippy::too_many_lines, clippy::similar_names)]

mod common;

use axum::Router;
use axum::http::{Method, StatusCode};
use common::{TestResponse, bearer, create_profile, select_profile, send_json, test_app};
use domain::enums::Wallet;
use engine::economy::{
    ExternalFundingKind, fund_external_contribution, money_supply, post_transfer,
};
use engine::ledger::LedgerKind;
use engine::predictions::PredictionTradeRequest;

async fn get(app: &Router, uri: &str) -> TestResponse {
    send_json(app, Method::GET, uri, &[], None).await
}

async fn op_get(app: &Router, uri: &str) -> TestResponse {
    let good = bearer(common::OPERATOR_KEY);
    send_json(
        app,
        Method::GET,
        uri,
        &[("Authorization", good.as_str())],
        None,
    )
    .await
}

#[tokio::test]
async fn operator_economy_summary_requires_auth_and_reports_conservation() {
    let (app, state) = test_app(101).await;
    let alice = create_profile(&app, "Secret Trader Name", "standard").await;
    let (_, _) = select_profile(&app, &alice, false).await;
    let missing = get(&app, "/api/operator/economy/summary").await;
    assert_eq!(missing.status, StatusCode::UNAUTHORIZED);
    let wrong = send_json(
        &app,
        Method::GET,
        "/api/operator/economy/summary",
        &[("Authorization", "Bearer nope")],
        None,
    )
    .await;
    assert_eq!(wrong.status, StatusCode::FORBIDDEN);
    let response = op_get(&app, "/api/operator/economy/summary").await;
    assert_eq!(response.status, StatusCode::OK, "{:?}", response.json);
    let body = &response.json;
    let (engine_snapshot, revision, world_time) = {
        let world = state.world.lock().await;
        (money_supply(&world), world.revision, world.world_time_ms)
    };
    assert_eq!(body["revision"], revision);
    assert_eq!(body["world_time_ms"], world_time);
    assert_eq!(body["total_cents"], engine_snapshot.total_cents);
    assert_eq!(
        body["external_net_inflow_cents"],
        engine_snapshot.external_net_inflow_cents
    );
    assert_eq!(
        body["conservation_residual_cents"],
        engine_snapshot.conservation_residual_cents
    );
    assert_eq!(body["total_cents"], body["external_net_inflow_cents"]);
    assert_eq!(body["conservation_residual_cents"], 0);
    assert_eq!(
        body["by_wallet"]["market_cents"],
        engine_snapshot.by_wallet.market_cents
    );
    assert_eq!(
        body["by_wallet"]["vault_cents"],
        engine_snapshot.by_wallet.vault_cents
    );
    assert_eq!(body["house_fees_cents"], engine_snapshot.house_fees_cents);
    assert_eq!(
        body["minted_entrant_capital_cents"],
        engine_snapshot.minted_entrant_capital_cents
    );
    assert!(body["wallet_count"].as_u64().is_some_and(|n| n > 0));
    // No secrets or PII leaked in the operator summary payload.
    let text = body.to_string();
    assert!(!text.contains("Secret Trader Name"));
    assert!(!text.contains(common::OPERATOR_KEY));
    assert!(!text.contains("cookie"));
    // An open prediction position funds pool cash; operator conservation must
    // stay true while pool cash is held outside wallets.
    {
        let mut world = state.world.lock().await;
        let wt = world.world_time_ms;
        world.ensure_prediction_markets(wt);
        let market_id = world
            .predictions
            .markets
            .values()
            .find(|market| {
                market.status == engine::predictions::PredictionMarketStatus::Open
                    && market.resolve_at_ms > wt
            })
            .expect("open prediction market")
            .id
            .clone();
        world
            .execute_prediction_trade(
                &alice,
                &PredictionTradeRequest {
                    market_id,
                    side: "yes".to_string(),
                    action: "buy".to_string(),
                    amount_cents: Some(2_500),
                    ..PredictionTradeRequest::default()
                },
                wt,
            )
            .expect("prediction buy");
    }
    let after_prediction = op_get(&app, "/api/operator/economy/summary").await;
    assert_eq!(after_prediction.status, StatusCode::OK);
    assert_eq!(after_prediction.json["conservation_ok"], true);
    assert_eq!(after_prediction.json["conservation_residual_cents"], 0);
    assert_eq!(
        after_prediction.json["total_cents"],
        after_prediction.json["external_net_inflow_cents"]
    );
    assert!(
        after_prediction.json["prediction_pools_cents"]
            .as_i64()
            .is_some_and(|pools| pools > 0)
    );
}

#[tokio::test]
async fn public_profile_leaderboard_and_rival_stats_update_immediately() {
    let (app, state) = test_app(102).await;
    let alice = create_profile(&app, "Alice", "standard").await;
    let bob = create_profile(&app, "Bob", "standard").await;
    let (_, _) = select_profile(&app, &alice, false).await;
    // Ensure bots exist and pick a founder firm.
    let (bot_firm_id, bot_actor) = {
        let mut world = state.world.lock().await;
        let wt = world.world_time_ms;
        world.ensure_bots_initialized(wt);
        let bot = world
            .bots
            .bots
            .values()
            .find(|bot| {
                bot.is_active()
                    && world.leagues.content.firm(&bot.id).is_some()
                    && world.bot_balances_cents(&bot.actor_id).0 >= 1_000
            })
            .cloned()
            .expect("active founder bot");
        (bot.id, bot.actor_id)
    };
    let bob_public_before = get(&app, &format!("/api/profiles/{bob}/public")).await;
    assert_eq!(bob_public_before.status, StatusCode::OK);
    let bob_net_before = bob_public_before.json["net_worth_cents"]
        .as_i64()
        .expect("bob net worth");
    let leaderboard_before = get(&app, "/api/leaderboard?type=all").await;
    assert_eq!(leaderboard_before.status, StatusCode::OK);
    let bob_leader_before = leaderboard_before.json["items"]
        .as_array()
        .expect("items")
        .iter()
        .find(|item| item["participant_id"] == bob)
        .and_then(|item| item["net_worth_cents"].as_i64())
        .expect("bob leaderboard net worth");
    assert_eq!(bob_leader_before, bob_net_before);
    let rival_before = get(&app, &format!("/api/rivals/{bot_firm_id}")).await;
    assert_eq!(rival_before.status, StatusCode::OK);
    let bot_net_before = rival_before.json["firm"]["net_worth_cents"]
        .as_i64()
        .expect("bot net before");
    let bot_pnl_before = rival_before.json["firm"]["realized_pnl_cents"]
        .as_i64()
        .expect("bot pnl before");
    // Fund and transfer without ticking.
    let (bot_after, alice_net_after) = {
        let mut world = state.world.lock().await;
        let wt = world.world_time_ms;
        fund_external_contribution(
            &mut world,
            &alice,
            Wallet::Vault,
            500_000,
            ExternalFundingKind::ExternalTopUp,
            None,
            "test profile funding",
            wt,
        )
        .expect("fund alice");
        let wt = world.world_time_ms;
        post_transfer(
            &mut world,
            &alice,
            &bob,
            Wallet::Vault,
            7_000,
            LedgerKind::ExchangeSettlement,
            None,
            "topup bob",
            wt,
        )
        .expect("bob topup");
        post_transfer(
            &mut world,
            &alice,
            &bot_actor,
            Wallet::Vault,
            55_000,
            LedgerKind::ExternalFlow,
            None,
            "topup bot",
            wt,
        )
        .expect("bot topup");
        (
            world.agent_financials(&bot_actor).expect("bot financials"),
            world
                .public_profile_view(&alice)
                .expect("alice public")
                .net_worth_cents,
        )
    };
    let bob_public_after = get(&app, &format!("/api/profiles/{bob}/public")).await;
    assert_eq!(
        bob_public_after.json["net_worth_cents"].as_i64(),
        Some(bob_net_before + 7_000)
    );
    let leaderboard_after = get(&app, "/api/leaderboard?type=all").await;
    let bob_leader_after = leaderboard_after.json["items"]
        .as_array()
        .expect("items")
        .iter()
        .find(|item| item["participant_id"] == bob)
        .and_then(|item| item["net_worth_cents"].as_i64())
        .expect("bob leaderboard after");
    assert_eq!(bob_leader_after, bob_net_before + 7_000);
    let alice_leader_after = leaderboard_after.json["items"]
        .as_array()
        .expect("items")
        .iter()
        .find(|item| item["participant_id"] == alice)
        .and_then(|item| item["net_worth_cents"].as_i64())
        .expect("alice leaderboard after");
    assert_eq!(alice_leader_after, alice_net_after);
    let rival_after = get(&app, &format!("/api/rivals/{bot_firm_id}")).await;
    assert_eq!(
        rival_after.json["firm"]["net_worth_cents"].as_i64(),
        Some(bot_after.net_worth_cents)
    );
    assert!(
        rival_after.json["firm"]["net_worth_cents"]
            .as_i64()
            .unwrap_or(0)
            > bot_net_before
    );
    assert_eq!(
        rival_after.json["firm"]["realized_pnl_cents"].as_i64(),
        Some(bot_pnl_before + 55_000),
        "agent top-up must raise live realized PnL/net worth immediately"
    );
    assert_eq!(bot_after.realized_pnl_cents, bot_pnl_before + 55_000);
    // Bot row on leaderboard agrees with live financials.
    let bots_leaderboard = get(&app, "/api/leaderboard?type=bots").await;
    let bot_row = bots_leaderboard.json["items"]
        .as_array()
        .expect("items")
        .iter()
        .find(|item| item["participant_id"] == bot_firm_id)
        .expect("bot leaderboard row");
    assert_eq!(
        bot_row["net_worth_cents"].as_i64(),
        Some(bot_after.net_worth_cents)
    );
    assert_eq!(
        bot_row["realized_pnl_cents"].as_i64(),
        Some(bot_after.realized_pnl_cents)
    );
    // Public profile response for Alice also carries live financials.
    let alice_public = get(&app, &format!("/api/profiles/{alice}/public")).await;
    assert_eq!(
        alice_public.json["financials"]["net_worth_cents"].as_i64(),
        Some(alice_net_after)
    );
}
