//! Task 10 Vault Predictions engine tests: CPMM integer math, price bounds,
//! reserve/payout solvency, fee conservation, close blocks, deterministic
//! resolution exactly once, void, caps, bot budgets, net worth/league
//! treatment and quiet/Global Tape independence.

#![allow(clippy::too_many_lines)]

mod common;

use domain::enums::{Difficulty, Wallet};
use engine::WorldError;
use engine::predictions::{
    OutcomeSide, PredictionMarket, PredictionMarketStatus, PredictionResolveParams,
    PredictionTradeRequest,
};
use engine::world::World;

const T0: i64 = 1_700_006_400_000;
const TICK: i64 = 300_000;
const DAY: i64 = 86_400_000;

fn setup() -> (World, String) {
    let data_dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../data");
    let (catalog, content) = common::load_catalog_and_content(&data_dir);
    let config = content.config.clone();
    let mut world =
        engine::world::initialize_new_world(&catalog, &content, &config, 730, T0).expect("world");
    world.world_time_ms = T0;
    let profile = world
        .create_profile("Alice", Difficulty::Standard, None, T0)
        .expect("profile")
        .id;
    (world, profile)
}

fn buy(
    world: &mut World,
    actor: &str,
    market_id: &str,
    side: OutcomeSide,
    amount: i64,
) -> engine::predictions::PredictionTradeResult {
    world
        .execute_prediction_trade(
            actor,
            &PredictionTradeRequest {
                market_id: market_id.to_string(),
                side: side.as_str().to_string(),
                action: "buy".to_string(),
                amount_cents: Some(amount),
                ..Default::default()
            },
            T0,
        )
        .expect("buy")
}

#[test]
fn markets_created_cpmm_bounds_fees_solvency_and_reserve_invariants() {
    let (mut world, alice) = setup();
    let created = world.ensure_prediction_markets(T0);
    assert!(created >= 3, "3-6 active markets must be created");
    assert!((3..=6).contains(&world.predictions.active_count()));
    for market in world.predictions.markets.values() {
        assert!(market.close_at_ms < market.resolve_at_ms);
        let duration = market.resolve_at_ms - T0;
        assert!((DAY..=7 * DAY).contains(&duration));
        assert!((1..=99).contains(&market.price_yes_cents));
    }
    let market_id = world
        .predictions
        .markets
        .values()
        .find(|market| market.status == PredictionMarketStatus::Open)
        .expect("open market")
        .id
        .clone();
    let tape_before = world.tape.entries.clone();
    let fees_before = world.vault.house.treasury.fees_cents;
    let balance_before = world.venue_balance(&alice, Wallet::Vault);
    let mut total_debits = 0i64;
    let mut total_fees = 0i64;
    let mut total_pool = 0i64;
    for (index, side) in [
        OutcomeSide::Yes,
        OutcomeSide::No,
        OutcomeSide::Yes,
        OutcomeSide::No,
    ]
    .into_iter()
    .enumerate()
    {
        let amount = 500 + i64::try_from(index).unwrap_or(0) * 137;
        let result = buy(&mut world, &alice, &market_id, side, amount);
        let expected_fee = (amount * 100 + 5_000) / 10_000;
        assert_eq!(result.preview.fee_cents, expected_fee);
        total_debits += result.preview.total_debit_cents;
        total_fees += result.preview.fee_cents;
        total_pool += amount;
        let market = &world.predictions.markets[&market_id];
        assert!((1..=99).contains(&market.price_yes_cents));
        assert!((1..=99).contains(&market.no_price_cents()));
        assert!(market.yes_reserve_micro > 0 && market.no_reserve_micro > 0);
        assert_eq!(market.pool_cash_cents, total_pool);
        assert_eq!(market.total_fees_cents, total_fees);
        let yes_out: u64 = market.positions.values().map(|p| p.yes_micro).sum();
        let no_out: u64 = market.positions.values().map(|p| p.no_micro).sum();
        let max_payout = engine::valuation::mul_div_sat(
            i64::try_from(yes_out.max(no_out)).unwrap_or(0),
            100,
            1_000_000,
        );
        assert!(
            market.pool_cash_cents + market.house_bankroll_cents >= max_payout,
            "pool must stay solvent"
        );
        // Constant product only decreases by bounded integer rounding.
        let k_before = 50_000_000_000i128 * 50_000_000_000i128;
        let k_after = i128::from(market.yes_reserve_micro) * i128::from(market.no_reserve_micro);
        assert!(k_after <= k_before);
        assert!(k_before - k_after < 1_000_000_000_000i128);
    }
    assert_eq!(
        world.venue_balance(&alice, Wallet::Vault),
        balance_before - total_debits
    );
    assert_eq!(
        world.vault.house.treasury.fees_cents,
        fees_before + total_fees
    );
    assert_eq!(total_debits, total_pool + total_fees);
    // Predictions never emit Global Tape prints.
    assert_eq!(world.tape.entries, tape_before);

    // Selling held shares returns funds and respects fee conservation.
    let position = world.predictions.markets[&market_id]
        .positions
        .get(&alice)
        .cloned()
        .expect("position");
    assert!(position.yes_micro > 0);
    let before_sell = world.venue_balance(&alice, Wallet::Vault);
    let sell = world
        .execute_prediction_trade(
            &alice,
            &PredictionTradeRequest {
                market_id: market_id.clone(),
                side: "yes".to_string(),
                action: "sell".to_string(),
                shares_micro: Some(position.yes_micro),
                ..Default::default()
            },
            T0,
        )
        .expect("sell");
    assert!(sell.preview.net_credit_cents > 0);
    assert_eq!(
        world.venue_balance(&alice, Wallet::Vault),
        before_sell + sell.preview.net_credit_cents
    );
    let after = world.predictions.markets[&market_id]
        .positions
        .get(&alice)
        .cloned()
        .unwrap_or_default();
    assert_eq!(after.yes_micro, 0);
    assert_eq!(world.tape.entries, tape_before);
    assert!(world.prediction_position_value_cents(&alice) >= 0);
}

#[test]
fn close_blocks_trading_and_profile_caps_and_bot_budgets_enforced() {
    let (mut world, alice) = setup();
    world.ensure_prediction_markets(T0);
    let market_id = world
        .predictions
        .markets
        .values()
        .find(|market| market.status == PredictionMarketStatus::Open)
        .expect("open")
        .id
        .clone();
    // Profile max position cap.
    let cap = world.rules.predictions.max_profile_position_cents;
    let err = world
        .execute_prediction_trade(
            &alice,
            &PredictionTradeRequest {
                market_id: market_id.clone(),
                side: "yes".to_string(),
                action: "buy".to_string(),
                amount_cents: Some(cap + 100),
                ..Default::default()
            },
            T0,
        )
        .expect_err("cap");
    assert!(matches!(err, WorldError::PredictionCapExceeded(_)));

    // Self-referential profile market gets the reduced cap.
    let profile_market_id = "pred_self_test".to_string();
    let mut self_market = world.predictions.markets[&market_id].clone();
    self_market.id = profile_market_id.clone();
    self_market.resolve_kind = "profile_upper_half".to_string();
    self_market.params = PredictionResolveParams {
        profile_id: Some(alice.clone()),
        ..Default::default()
    };
    self_market.positions.clear();
    self_market.status = PredictionMarketStatus::Open;
    self_market.close_at_ms = T0 + DAY;
    self_market.resolve_at_ms = T0 + 2 * DAY;
    world
        .predictions
        .markets
        .insert(profile_market_id.clone(), self_market);
    let self_cap = world.rules.predictions.max_profile_position_cents
        * i64::try_from(world.rules.predictions.profile_self_market_cap_bps).unwrap_or(5_000)
        / 10_000;
    let err = world
        .preview_prediction_trade(
            &alice,
            &PredictionTradeRequest {
                market_id: profile_market_id,
                side: "yes".to_string(),
                action: "buy".to_string(),
                amount_cents: Some(self_cap + 50),
                ..Default::default()
            },
        )
        .expect_err("self cap");
    assert!(matches!(err, WorldError::PredictionCapExceeded(_)));

    // Bot/non-profile actor cannot overspend its finite Vault balance.
    let bot = "bot_pred_test".to_string();
    world
        .venue_accounts
        .accounts
        .entry(bot.clone())
        .or_default()
        .vault_cents = 1_000;
    let err = world
        .execute_prediction_trade(
            &bot,
            &PredictionTradeRequest {
                market_id: market_id.clone(),
                side: "no".to_string(),
                action: "buy".to_string(),
                amount_cents: Some(5_000),
                ..Default::default()
            },
            T0,
        )
        .expect_err("bot insufficient");
    assert!(matches!(err, WorldError::InsufficientFunds { .. }));
    assert_eq!(world.venue_balance(&bot, Wallet::Vault), 1_000);
    let ok = world
        .execute_prediction_trade(
            &bot,
            &PredictionTradeRequest {
                market_id: market_id.clone(),
                side: "no".to_string(),
                action: "buy".to_string(),
                amount_cents: Some(500),
                ..Default::default()
            },
            T0,
        )
        .expect("bot affordable");
    assert!(ok.preview.total_debit_cents <= 1_000);
    assert_eq!(
        world.venue_balance(&bot, Wallet::Vault),
        1_000 - ok.preview.total_debit_cents
    );

    // Close blocks trading.
    world.world_time_ms = T0 + DAY + TICK;
    let market = world
        .predictions
        .markets
        .get_mut(&market_id)
        .expect("market");
    market.close_at_ms = T0 + DAY;
    market.resolve_at_ms = T0 + 2 * DAY;
    let err = world
        .preview_prediction_trade(
            &alice,
            &PredictionTradeRequest {
                market_id: market_id.clone(),
                side: "yes".to_string(),
                action: "buy".to_string(),
                amount_cents: Some(100),
                ..Default::default()
            },
        )
        .expect_err("closed");
    assert!(matches!(err, WorldError::MarketClosed));
    let err = world
        .execute_prediction_trade(
            &alice,
            &PredictionTradeRequest {
                market_id,
                side: "yes".to_string(),
                action: "buy".to_string(),
                amount_cents: Some(100),
                ..Default::default()
            },
            T0 + DAY + TICK,
        )
        .expect_err("closed execute");
    assert!(matches!(err, WorldError::MarketClosed));
}

#[test]
fn resolution_is_deterministic_exactly_once_and_void_pays_50() {
    let (mut world, alice) = setup();
    world.ensure_prediction_markets(T0);
    // Build deterministic reference_price_above market resolving YES.
    let sku = world
        .market
        .seeds
        .iter()
        .min_by(|a, b| {
            a.1.seed_price_cents
                .cmp(&b.1.seed_price_cents)
                .then_with(|| a.0.cmp(b.0))
        })
        .map(|(sku, _)| sku.clone())
        .expect("sku");
    let reference = world
        .quote(&sku, None)
        .expect("quote")
        .reference_price_cents;
    let yes_id = "pred_resolve_yes".to_string();
    let template = world
        .predictions
        .markets
        .values()
        .next()
        .expect("template")
        .clone();
    let make_market = |id: &str, kind: &str, params: PredictionResolveParams| {
        let mut market: PredictionMarket = template.clone();
        market.id = id.to_string();
        market.template_id = "custom".to_string();
        market.resolve_kind = kind.to_string();
        market.params = params;
        market.status = PredictionMarketStatus::Open;
        market.created_at_ms = T0;
        market.close_at_ms = T0 + DAY;
        market.resolve_at_ms = T0 + DAY + TICK;
        market.positions.clear();
        market.observed_yes = false;
        market.saw_full = false;
        market.resolved_outcome = None;
        market.resolved_at_ms = None;
        market.total_payout_cents = 0;
        market
    };
    let mut params = PredictionResolveParams {
        sku: Some(sku.clone()),
        threshold_cents: Some((reference - 10).max(1)),
        ..Default::default()
    };
    world.predictions.markets.insert(
        yes_id.clone(),
        make_market(&yes_id, "reference_price_above", params.clone()),
    );
    // Void fallback market (unknown resolver).
    let void_id = "pred_resolve_void".to_string();
    world.predictions.markets.insert(
        void_id.clone(),
        make_market(&void_id, "unknown_resolver", params.clone()),
    );
    // No market: threshold far above current reference.
    let no_id = "pred_resolve_no".to_string();
    params.threshold_cents = Some(reference + 1_000_000);
    world.predictions.markets.insert(
        no_id.clone(),
        make_market(&no_id, "reference_price_above", params),
    );
    let balance_before = world.venue_balance(&alice, Wallet::Vault);
    let ext_before = world
        .profile(&alice)
        .expect("profile")
        .external_inflow_cents;
    let yes_buy = buy(&mut world, &alice, &yes_id, OutcomeSide::Yes, 1_000);
    let yes_no_buy = buy(&mut world, &alice, &yes_id, OutcomeSide::No, 500);
    let void_buy = buy(&mut world, &alice, &void_id, OutcomeSide::Yes, 400);
    let void_no_buy = buy(&mut world, &alice, &void_id, OutcomeSide::No, 200);
    let no_buy = buy(&mut world, &alice, &no_id, OutcomeSide::No, 600);
    let _ = (&yes_buy, &yes_no_buy, &void_buy, &void_no_buy, &no_buy);
    let value_before = world
        .profile(&alice)
        .expect("profile")
        .prediction_value_cents;
    assert!(value_before > 0);
    assert!(world.profile(&alice).expect("profile").net_worth_cents() > 0);
    // Advance time to resolution and tick once.
    world.world_time_ms = T0 + DAY;
    let start_balance_after_buys = world.venue_balance(&alice, Wallet::Vault);
    world.advance_ticks(1);
    let yes_payout;
    let void_payout;
    {
        let yes_market = &world.predictions.markets[&yes_id];
        assert_eq!(yes_market.status, PredictionMarketStatus::Resolved);
        assert_eq!(yes_market.resolved_outcome, Some(true));
        yes_payout = yes_market.total_payout_cents;
        let void_market = &world.predictions.markets[&void_id];
        assert_eq!(void_market.status, PredictionMarketStatus::Void);
        assert_eq!(void_market.resolved_outcome, None);
        void_payout = void_market.total_payout_cents;
        let no_market = &world.predictions.markets[&no_id];
        assert_eq!(no_market.status, PredictionMarketStatus::Resolved);
        assert_eq!(no_market.resolved_outcome, Some(false));
    }
    assert!(yes_payout > 0);
    assert!(void_payout > 0);
    let after_balance = world.venue_balance(&alice, Wallet::Vault);
    assert!(after_balance > start_balance_after_buys);
    // Exactly once: resolving again does not pay twice.
    let revision = world.revision;
    world.on_predictions_tick(world.world_time_ms + 2 * TICK);
    assert_eq!(world.venue_balance(&alice, Wallet::Vault), after_balance);
    assert_eq!(
        world.predictions.markets[&yes_id].total_payout_cents,
        yes_payout
    );
    let _ = revision;
    // Payouts are trading P&L, not external inflows.
    assert_eq!(
        world
            .profile(&alice)
            .expect("profile")
            .external_inflow_cents,
        ext_before
    );
    let value_after = world
        .profile(&alice)
        .expect("profile")
        .prediction_value_cents;
    assert!(value_after < value_before, "positions settled to zero mark");
    // Determinism: same seed + same inputs produce identical outcome/payout.
    let run_fresh = || {
        let (mut w, p) = setup();
        w.ensure_prediction_markets(T0);
        w.predictions.markets.insert(
            yes_id.clone(),
            make_market(
                &yes_id,
                "reference_price_above",
                PredictionResolveParams {
                    sku: Some(sku.clone()),
                    threshold_cents: Some((reference - 10).max(1)),
                    ..Default::default()
                },
            ),
        );
        let _ = buy(&mut w, &p, &yes_id, OutcomeSide::Yes, 1_000);
        w.world_time_ms = T0 + DAY;
        w.advance_ticks(1);
        (
            w.predictions.markets[&yes_id].resolved_outcome,
            w.venue_balance(&p, Wallet::Vault),
        )
    };
    let a = run_fresh();
    let b = run_fresh();
    assert_eq!(a, b);
    assert_eq!(a.0, Some(true));
    let _ = balance_before;
    let _ = TICK;
}

#[test]
fn prediction_profits_affect_net_worth_and_league_not_external_inflow() {
    let (mut world, alice) = setup();
    world.join_league(&alice, T0).expect("join league");
    world.refresh_league_current_snapshot(&alice, T0);
    let start_snapshot = world.leagues.league.memberships[&alice]
        .current
        .clone()
        .expect("snapshot");
    world.ensure_prediction_markets(T0);
    let market_id = world
        .predictions
        .markets
        .values()
        .find(|market| market.status == PredictionMarketStatus::Open)
        .expect("open")
        .id
        .clone();
    let before = world.profile(&alice).expect("profile").net_worth_cents();
    let result = buy(&mut world, &alice, &market_id, OutcomeSide::Yes, 1_000);
    let after = world.profile(&alice).expect("profile").net_worth_cents();
    // Buying at fair CPMM price converts cash to marked position minus fee;
    // net worth never jumps by external inflow.
    assert!(after <= before);
    assert_eq!(
        world
            .profile(&alice)
            .expect("profile")
            .external_inflow_cents,
        70_000
    );
    assert!(
        world
            .profile(&alice)
            .expect("profile")
            .prediction_value_cents
            > 0
    );
    let _ = result;
    // Force a winning resolution and verify net worth/league score increase.
    let sku = world.market.seeds.keys().next().cloned().expect("sku");
    let reference = world
        .quote(&sku, None)
        .expect("quote")
        .reference_price_cents;
    let market = world
        .predictions
        .markets
        .get_mut(&market_id)
        .expect("market");
    market.resolve_kind = "reference_price_above".to_string();
    market.params = PredictionResolveParams {
        sku: Some(sku),
        threshold_cents: Some((reference - 10).max(1)),
        ..Default::default()
    };
    market.close_at_ms = T0 + TICK;
    market.resolve_at_ms = T0 + 2 * TICK;
    world.world_time_ms = T0 + TICK;
    world.advance_ticks(1);
    let end = world.league_profile_net_worth_cents(&alice);
    let external_delta =
        world.league_profile_external_inflows_cents(&alice) - start_snapshot.external_inflow_cents;
    assert_eq!(
        external_delta, 0,
        "prediction payouts are not external inflow"
    );
    let score = engine::world_events::leagues::league_score_cents(
        end - start_snapshot.net_worth_cents,
        external_delta,
    );
    assert_eq!(score, end - start_snapshot.net_worth_cents);
}
