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
    let data_dir = common::curated_data_dir();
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
    let cap_text = err.to_string();
    assert!(
        cap_text.contains('$'),
        "cap error should format USD: {cap_text}"
    );
    assert!(
        !cap_text.to_ascii_lowercase().contains("cents"),
        "cap error must not mention raw cents: {cap_text}"
    );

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

fn all_market_templates(world: &mut World) -> std::collections::BTreeMap<String, String> {
    world.rules.predictions.active_markets_range = vec![9, 9];
    world.ensure_prediction_markets(T0);
    let mut by_kind = std::collections::BTreeMap::new();
    for market in world.predictions.markets.values() {
        by_kind.insert(market.resolve_kind.clone(), market.id.clone());
    }
    by_kind
}

#[test]
fn creation_snapshots_targets_and_all_resolvers_settle_from_snapshots() {
    use engine::vault::state::IntakeState;
    let (mut world, profile) = setup();
    let kinds = all_market_templates(&mut world);
    for kind in [
        "category_intake_state",
        "reference_price_above",
        "market_mid_above",
        "event_resolved",
        "league_rank_top",
        "armory_rotation_contains",
        "intake_reopen_before",
        "profile_upper_half",
        "regime_equals",
    ] {
        assert!(kinds.contains_key(kind), "missing template {kind}");
    }
    let week_start = engine::progression::time::week_start_ms(T0);
    let current_week = engine::progression::time::week_index(T0);
    for kind in [
        "category_intake_state",
        "reference_price_above",
        "league_rank_top",
        "profile_upper_half",
    ] {
        let market = &world.predictions.markets[&kinds[kind]];
        assert_eq!(
            market.resolve_at_ms,
            week_start + 7 * DAY,
            "{kind} must resolve at next weekly reset"
        );
        assert_eq!(market.params.window_end_ms, Some(market.resolve_at_ms));
    }
    for kind in ["league_rank_top", "profile_upper_half"] {
        let market = &world.predictions.markets[&kinds[kind]];
        assert_eq!(market.params.league_week_index, Some(current_week));
    }
    let armory = &world.predictions.markets[&kinds["armory_rotation_contains"]];
    let expected_rotation = engine::progression::armory::current_rotation_index(&world) + 1;
    assert_eq!(
        armory.params.armory_rotation_index,
        Some(expected_rotation),
        "armory target rotation must be snapshotted at creation"
    );
    let regime = &world.predictions.markets[&kinds["regime_equals"]];
    assert_eq!(regime.params.regime_source.as_deref(), Some("sim_regime"));

    let resolve =
        |world: &World, id: &str| world.resolve_prediction_outcome(&world.predictions.markets[id]);

    // Category intake state resolver (observation window).
    let category_id = kinds["category_intake_state"].clone();
    let category = world.predictions.markets[&category_id]
        .params
        .category
        .clone()
        .expect("category");
    world
        .vault
        .category_states
        .insert(category.clone(), IntakeState::Limited);
    assert_eq!(
        resolve(&world, &category_id),
        engine::predictions::Resolution::No
    );
    world
        .predictions
        .markets
        .get_mut(&category_id)
        .expect("m")
        .observed_yes = false;
    world
        .vault
        .category_states
        .insert(category, IntakeState::Full);
    assert_eq!(
        resolve(&world, &category_id),
        engine::predictions::Resolution::Yes
    );

    // Reopen resolver: observed full then reopen.
    let reopen_id = kinds["intake_reopen_before"].clone();
    let reopen_category = world.predictions.markets[&reopen_id]
        .params
        .category
        .clone()
        .expect("category");
    world
        .vault
        .category_states
        .insert(reopen_category.clone(), IntakeState::Full);
    world.observe_prediction_market(&reopen_id);
    assert_eq!(
        resolve(&world, &reopen_id),
        engine::predictions::Resolution::No
    );
    world
        .vault
        .category_states
        .insert(reopen_category, IntakeState::Open);
    world.observe_prediction_market(&reopen_id);
    assert_eq!(
        resolve(&world, &reopen_id),
        engine::predictions::Resolution::Yes
    );

    // Reference price above.
    let ref_id = kinds["reference_price_above"].clone();
    let ref_sku = world.predictions.markets[&ref_id]
        .params
        .sku
        .clone()
        .expect("sku");
    world.market.ensure_state(&ref_sku).expect("state");
    let reference = world.market.skus[&ref_sku].reference_price_cents;
    world
        .predictions
        .markets
        .get_mut(&ref_id)
        .expect("m")
        .params
        .threshold_cents = Some((reference - 1).max(1));
    assert_eq!(
        resolve(&world, &ref_id),
        engine::predictions::Resolution::Yes
    );
    world
        .predictions
        .markets
        .get_mut(&ref_id)
        .expect("m")
        .params
        .threshold_cents = Some(reference + 1);
    assert_eq!(
        resolve(&world, &ref_id),
        engine::predictions::Resolution::No
    );

    // Market mid above.
    let mid_id = kinds["market_mid_above"].clone();
    let mid_sku = world.predictions.markets[&mid_id]
        .params
        .sku
        .clone()
        .expect("sku");
    let quote = world.quote(&mid_sku, None).expect("quote");
    let mid = quote
        .mid_cents
        .or(quote.last_price_cents)
        .unwrap_or(quote.fvm_cents);
    world
        .predictions
        .markets
        .get_mut(&mid_id)
        .expect("m")
        .params
        .threshold_cents = Some((mid - 1).max(1));
    assert_eq!(
        resolve(&world, &mid_id),
        engine::predictions::Resolution::Yes
    );
    world
        .predictions
        .markets
        .get_mut(&mid_id)
        .expect("m")
        .params
        .threshold_cents = Some(mid + 1);
    assert_eq!(
        resolve(&world, &mid_id),
        engine::predictions::Resolution::No
    );

    // Event resolver: yes when matching event starts in window, no otherwise.
    let event_id = kinds["event_resolved"].clone();
    let event_kind = world.predictions.markets[&event_id]
        .params
        .event_kind
        .clone()
        .expect("kind");
    assert_eq!(
        resolve(&world, &event_id),
        engine::predictions::Resolution::No
    );
    world
        .trigger_event_kind(&event_kind, T0 + TICK)
        .expect("trigger event");
    let event_market = world.predictions.markets.get(&event_id).expect("m").clone();
    assert_eq!(
        world.resolve_prediction_outcome(&event_market),
        engine::predictions::Resolution::Yes
    );

    // Armory snapshot rotation resolver.
    let armory_id = kinds["armory_rotation_contains"].clone();
    let rotation = world.predictions.markets[&armory_id]
        .params
        .armory_rotation_index
        .expect("rotation");
    let offers = engine::progression::armory::armory_offers(&world, rotation);
    let present = offers
        .first()
        .map(|offer| offer.category.clone())
        .expect("offer");
    world
        .predictions
        .markets
        .get_mut(&armory_id)
        .expect("m")
        .params
        .category = Some(present);
    assert_eq!(
        resolve(&world, &armory_id),
        engine::predictions::Resolution::Yes
    );
    world
        .predictions
        .markets
        .get_mut(&armory_id)
        .expect("m")
        .params
        .category = Some("__missing_armory_category__".to_string());
    assert_eq!(
        resolve(&world, &armory_id),
        engine::predictions::Resolution::No
    );

    // League rank snapshot resolver uses the snapshotted week table.
    let league_id = kinds["league_rank_top"].clone();
    let tables = world.league_current_tables(current_week, T0);
    let top_bot = tables
        .iter()
        .flat_map(|table| table.rows.iter())
        .find(|row| row.participant_type == "bot")
        .expect("bot row")
        .clone();
    {
        let params = &mut world
            .predictions
            .markets
            .get_mut(&league_id)
            .expect("m")
            .params;
        params.rival_firm_id = Some(top_bot.participant_id.clone());
        params.rank = Some(top_bot.rank.max(1));
        params.league_week_index = Some(current_week);
    }
    assert_eq!(
        resolve(&world, &league_id),
        engine::predictions::Resolution::Yes
    );

    // Profile upper-half snapshot resolver.
    let upper_id = kinds["profile_upper_half"].clone();
    world.join_league(&profile, T0).expect("join");
    world.record_profile_action(&profile, "league_test");
    if let Some(p) = world.profile_mut(&profile) {
        p.balances.vault_cents = 500_000_000;
    }
    world
        .predictions
        .markets
        .get_mut(&upper_id)
        .expect("m")
        .params
        .profile_id = Some(profile.clone());
    world
        .predictions
        .markets
        .get_mut(&upper_id)
        .expect("m")
        .params
        .league_week_index = Some(current_week);
    assert_eq!(
        resolve(&world, &upper_id),
        engine::predictions::Resolution::Yes
    );

    // Regime resolver reads the live simulation RegimeState, not the
    // calendar/index label.
    let regime_id = kinds["regime_equals"].clone();
    world.bots.regime.current = "fear".to_string();
    {
        let params = &mut world
            .predictions
            .markets
            .get_mut(&regime_id)
            .expect("m")
            .params;
        params.regime = Some("fear".to_string());
        params.regime_source = Some("sim_regime".to_string());
    }
    assert_eq!(
        resolve(&world, &regime_id),
        engine::predictions::Resolution::Yes
    );
    world
        .predictions
        .markets
        .get_mut(&regime_id)
        .expect("m")
        .params
        .regime = Some("bull".to_string());
    assert_eq!(
        resolve(&world, &regime_id),
        engine::predictions::Resolution::No
    );
}

#[test]
fn house_backed_bankroll_solvency_and_residual_pool_accounting() {
    let (mut world, alice) = setup();
    let reserve_initial = world.vault.house.treasury.reserve_cents;
    let created = world.ensure_prediction_markets(T0);
    assert!(created >= 3);
    let funded: i64 = world
        .predictions
        .markets
        .values()
        .map(|market| market.house_bankroll_cents)
        .sum();
    assert!(funded > 0);
    assert_eq!(
        world.vault.house.treasury.reserve_cents,
        reserve_initial - funded,
        "active market bankrolls must be escrowed out of the liquid Treasury reserve"
    );
    assert!(funded <= reserve_initial - world.vault.house.treasury.min_operating_cents);
    let supply = world.money_supply_snapshot();
    assert_eq!(supply.conservation_residual_cents, 0);
    assert!(supply.prediction_pools_cents >= funded);

    let market_id = world
        .predictions
        .markets
        .values()
        .find(|market| market.status == PredictionMarketStatus::Open)
        .expect("open")
        .id
        .clone();
    // Reduce real backing so a large buy would exceed available pool+bankroll.
    {
        let market = world.predictions.markets.get_mut(&market_id).expect("m");
        let released = market.house_bankroll_cents.saturating_sub(100);
        market.house_bankroll_cents = 100;
        world.vault.house.treasury.reserve_cents += released;
    }
    let err = world
        .execute_prediction_trade(
            &alice,
            &PredictionTradeRequest {
                market_id: market_id.clone(),
                side: "yes".to_string(),
                action: "buy".to_string(),
                amount_cents: Some(10_000),
                ..Default::default()
            },
            T0,
        )
        .expect_err("solvency cap");
    assert!(matches!(err, WorldError::PredictionCapExceeded(_)));

    // Normal solvent resolution: residual pool cash and unused bankroll return
    // to Treasury with exact accounting.
    let (mut world, alice) = setup();
    let reserve_before = world.vault.house.treasury.reserve_cents;
    let sku = world.market.seeds.keys().next().cloned().expect("sku");
    world.market.ensure_state(&sku).expect("state");
    let reference = world.market.skus[&sku].reference_price_cents;
    let market_id = "pred_house_solvent".to_string();
    let template = world
        .predictions
        .templates
        .first()
        .expect("template")
        .clone();
    let mut market = PredictionMarket {
        id: market_id.clone(),
        serial: 0,
        template_id: template.id.clone(),
        resolve_kind: "reference_price_above".to_string(),
        question: "solvent".to_string(),
        description: String::new(),
        rules: String::new(),
        category: "sku_price".to_string(),
        created_at_ms: T0,
        close_at_ms: T0 + DAY,
        resolve_at_ms: T0 + DAY + TICK,
        status: PredictionMarketStatus::Open,
        fee_bps: 100,
        yes_reserve_micro: 1_000_000_000,
        no_reserve_micro: 1_000_000_000,
        pool_cash_cents: 0,
        house_bankroll_cents: 0,
        price_yes_cents: 50,
        last_price_cents: 50,
        total_volume_cents: 0,
        total_fees_cents: 0,
        trade_count: 0,
        params: PredictionResolveParams::default(),
        observed_yes: false,
        saw_full: false,
        resolved_outcome: None,
        resolved_at_ms: None,
        resolution_detail: String::new(),
        total_payout_cents: 0,
        price_history: Vec::new(),
        positions: std::collections::BTreeMap::default(),
    };
    let bankroll = 50_000i64;
    let _ = template;
    market.params = PredictionResolveParams {
        sku: Some(sku),
        threshold_cents: Some((reference - 1).max(1)),
        ..Default::default()
    };
    market.house_bankroll_cents = bankroll;
    world.vault.house.treasury.reserve_cents = world
        .vault
        .house
        .treasury
        .reserve_cents
        .saturating_sub(bankroll);
    world.predictions.markets.insert(market_id.clone(), market);
    let reserve_after_creation = world.vault.house.treasury.reserve_cents;
    assert_eq!(reserve_after_creation, reserve_before - bankroll);
    let result_yes = buy(&mut world, &alice, &market_id, OutcomeSide::Yes, 2_000);
    let result_no = buy(&mut world, &alice, &market_id, OutcomeSide::No, 2_000);
    let pool = world.predictions.markets[&market_id].pool_cash_cents;
    assert_eq!(
        pool,
        result_yes.preview.amount_cents + result_no.preview.amount_cents
    );
    world.world_time_ms = T0 + DAY;
    world.settle_prediction_market(&market_id, T0 + DAY + TICK);
    let settled = &world.predictions.markets[&market_id];
    assert_eq!(settled.status, PredictionMarketStatus::Resolved);
    assert_eq!(settled.pool_cash_cents, 0);
    assert_eq!(settled.house_bankroll_cents, 0);
    let payout = settled.total_payout_cents;
    let from_pool = payout.min(pool);
    let from_house = payout - from_pool;
    assert_eq!(world.predictions.total_house_payouts_cents, from_house);
    assert_eq!(world.predictions.total_pool_residual_cents, pool - payout);
    assert_eq!(world.predictions.total_bankroll_released_cents, bankroll);
    let trade_fees = result_yes.preview.fee_cents + result_no.preview.fee_cents;
    let pool_residual = pool - from_pool;
    let bankroll_released = bankroll - from_house;
    assert_eq!(
        world.predictions.total_pool_residual_cents, pool_residual,
        "pool residual accounting must match pool cash less payouts"
    );
    assert_eq!(
        world.predictions.total_bankroll_released_cents,
        bankroll_released
    );
    assert_eq!(
        world.vault.house.treasury.reserve_cents,
        reserve_after_creation + trade_fees + pool_residual + bankroll_released,
        "escrowed unused bankroll + residual pool + fees return to the Treasury reserve"
    );
    let supply = world.money_supply_snapshot();
    assert_eq!(supply.conservation_residual_cents, 0);

    // Insufficient backing pays pro-rata within actual funds and records the
    // unpaid shortfall rather than minting/negative balances.
    let (mut world, alice) = setup();
    let sku = world.market.seeds.keys().next().cloned().expect("sku");
    world.market.ensure_state(&sku).expect("state");
    let reference = world.market.skus[&sku].reference_price_cents;
    let short_id = "pred_house_short".to_string();
    let template = world
        .predictions
        .templates
        .first()
        .expect("template")
        .clone();
    let mut short = PredictionMarket {
        id: short_id.clone(),
        serial: 0,
        template_id: template.id.clone(),
        resolve_kind: "reference_price_above".to_string(),
        question: "short".to_string(),
        description: String::new(),
        rules: String::new(),
        category: "sku_price".to_string(),
        created_at_ms: T0,
        close_at_ms: T0,
        resolve_at_ms: T0 + TICK,
        status: PredictionMarketStatus::Open,
        fee_bps: 100,
        yes_reserve_micro: 1_000_000_000,
        no_reserve_micro: 1_000_000_000,
        pool_cash_cents: 500,
        house_bankroll_cents: 150,
        price_yes_cents: 50,
        last_price_cents: 50,
        total_volume_cents: 0,
        total_fees_cents: 0,
        trade_count: 0,
        params: PredictionResolveParams::default(),
        observed_yes: false,
        saw_full: false,
        resolved_outcome: None,
        resolved_at_ms: None,
        resolution_detail: String::new(),
        total_payout_cents: 0,
        price_history: Vec::new(),
        positions: std::collections::BTreeMap::default(),
    };
    let _ = template;
    short.params = PredictionResolveParams {
        sku: Some(sku),
        threshold_cents: Some((reference - 1).max(1)),
        ..Default::default()
    };
    short.positions.insert(
        alice.clone(),
        engine::predictions::PredictionPosition {
            yes_micro: 10_000_000,
            no_micro: 0,
            yes_cost_cents: 100,
            no_cost_cents: 0,
            realized_pnl_cents: 0,
        },
    );
    world.vault.house.treasury.reserve_cents = world
        .vault
        .house
        .treasury
        .reserve_cents
        .saturating_sub(short.house_bankroll_cents);
    world.predictions.markets.insert(short_id.clone(), short);
    let balance_before = world.venue_balance(&alice, Wallet::Vault);
    world.world_time_ms = T0;
    world.settle_prediction_market(&short_id, T0 + TICK);
    let settled = &world.predictions.markets[&short_id];
    assert_eq!(settled.total_payout_cents, 650);
    assert_eq!(settled.pool_cash_cents, 0);
    assert_eq!(settled.house_bankroll_cents, 0);
    assert_eq!(
        world.venue_balance(&alice, Wallet::Vault),
        balance_before + 650
    );
    assert!(world.predictions.total_unpaid_cents > 0);
}

#[test]
fn house_recap_counts_escrowed_prediction_bankroll_as_effective_reserve() {
    let (mut world, _alice) = setup();
    let target = world.vault.house.treasury.target_cents;
    assert_eq!(world.vault.house.treasury.reserve_cents, target);
    let created = world.ensure_prediction_markets(T0);
    assert!(created >= 3);
    let escrowed: i64 = world
        .predictions
        .markets
        .values()
        .map(|market| market.house_bankroll_cents)
        .sum();
    assert!(escrowed > 0);
    assert!(world.vault.house.treasury.reserve_cents < target);

    let minted_before = world.economy.minted_house_capital_cents;
    let inflows_before = world.vault.house.treasury.external_inflows_cents;
    assert_eq!(
        world.update_vault_house_tick(T0 + TICK),
        0,
        "escrowed bankroll must cover the liquid reserve shortfall"
    );
    assert_eq!(world.economy.minted_house_capital_cents, minted_before);
    assert_eq!(
        world.vault.house.treasury.external_inflows_cents,
        inflows_before
    );

    // A genuine shortfall beyond escrowed bankroll still recapitalizes.
    let drain = 1_000_000_i64;
    world.vault.house.treasury.reserve_cents = world
        .vault
        .house
        .treasury
        .reserve_cents
        .saturating_sub(drain);
    assert_eq!(
        world.update_vault_house_tick(T0 + TICK * 2),
        drain,
        "genuine shortfall must be externally recapitalized"
    );
    assert_eq!(
        world.economy.minted_house_capital_cents,
        minted_before.saturating_add(drain)
    );
    assert_eq!(
        world.vault.house.treasury.external_inflows_cents,
        inflows_before.saturating_add(drain)
    );
    assert_eq!(world.vault.house.treasury.last_recap_at_ms, T0 + TICK * 2);

    // Recap cadence is unchanged when liquid stays at/above the operating
    // floor (avoid conflating cadence with an immediate floor repair).
    let (mut cadence_world, _alice) = setup();
    cadence_world.ensure_prediction_markets(T0);
    let cadence_target = cadence_world.vault.house.treasury.target_cents;
    let cadence_min = cadence_world.vault.house.treasury.min_operating_cents;
    let cadence_escrow = 1_000_000_i64;
    let mut cadence_market = cadence_world
        .predictions
        .markets
        .values()
        .next()
        .cloned()
        .expect("market template");
    cadence_market.id = "pred_cadence".to_string();
    cadence_market.status = PredictionMarketStatus::Open;
    cadence_market.house_bankroll_cents = cadence_escrow;
    cadence_world.predictions.markets.clear();
    cadence_world
        .predictions
        .markets
        .insert(cadence_market.id.clone(), cadence_market);
    let cadence_reserve = cadence_target - cadence_escrow - 500_000;
    assert!(cadence_reserve >= cadence_min);
    cadence_world.vault.house.treasury.reserve_cents = cadence_reserve;
    cadence_world.vault.house.treasury.last_recap_at_ms = 0;
    let cadence_minted_before = cadence_world.economy.minted_house_capital_cents;
    let cadence_inflows_before = cadence_world.vault.house.treasury.external_inflows_cents;
    assert_eq!(
        cadence_world.update_vault_house_tick(T0 + TICK),
        500_000,
        "initial target shortfall recaps on cadence"
    );
    let cadence_drain = 1_000_000_i64;
    cadence_world.vault.house.treasury.reserve_cents = cadence_world
        .vault
        .house
        .treasury
        .reserve_cents
        .saturating_sub(cadence_drain);
    assert!(
        cadence_world.vault.house.treasury.reserve_cents >= cadence_min,
        "cadence case must stay at/above the operating floor"
    );
    assert_eq!(
        cadence_world.update_vault_house_tick(T0 + TICK + 1),
        0,
        "no second recap inside the interval while liquid stays above the floor"
    );
    assert_eq!(
        cadence_world.economy.minted_house_capital_cents,
        cadence_minted_before + 500_000
    );
    assert_eq!(
        cadence_world.vault.house.treasury.external_inflows_cents,
        cadence_inflows_before + 500_000
    );
    let cadence_interval = cadence_world.vault_house_recap_interval_ms();
    assert_eq!(
        cadence_world.update_vault_house_tick(T0 + TICK + cadence_interval),
        cadence_drain,
        "shortfall recaps once the interval elapses"
    );
    assert_eq!(
        cadence_world.economy.minted_house_capital_cents,
        cadence_minted_before + 500_000 + cadence_drain
    );
    assert_eq!(
        cadence_world.vault.house.treasury.external_inflows_cents,
        cadence_inflows_before + 500_000 + cadence_drain
    );

    // Closed markets still contribute their escrowed bankroll as effective
    // reserve until settlement.
    let (mut closed_world, _alice) = setup();
    closed_world.ensure_prediction_markets(T0);
    for market in closed_world.predictions.markets.values_mut() {
        market.status = PredictionMarketStatus::Closed;
    }
    let closed_minted_before = closed_world.economy.minted_house_capital_cents;
    let closed_inflows_before = closed_world.vault.house.treasury.external_inflows_cents;
    assert_eq!(
        closed_world.update_vault_house_tick(T0 + TICK),
        0,
        "closed markets must keep counting escrowed bankroll"
    );
    assert_eq!(
        closed_world.economy.minted_house_capital_cents,
        closed_minted_before
    );
    assert_eq!(
        closed_world.vault.house.treasury.external_inflows_cents,
        closed_inflows_before
    );

    // Resolved markets no longer contribute bankroll to the effective reserve.
    let (mut resolved_world, _alice) = setup();
    resolved_world.ensure_prediction_markets(T0);
    for market in resolved_world.predictions.markets.values_mut() {
        market.status = PredictionMarketStatus::Resolved;
    }
    // Zero/negative bankroll markets must not double-count or reduce the
    // effective reserve (bankroll contribution clamps at zero).
    let template = resolved_world
        .predictions
        .markets
        .values()
        .next()
        .cloned()
        .expect("market template");
    for (index, (id, bankroll)) in [
        ("pred_zero_bankroll", 0_i64),
        ("pred_negative_bankroll", -250),
    ]
    .into_iter()
    .enumerate()
    {
        let mut extra = template.clone();
        extra.id = id.to_string();
        extra.serial = template
            .serial
            .saturating_add(u64::try_from(index + 1).unwrap_or(1));
        extra.status = PredictionMarketStatus::Closed;
        extra.house_bankroll_cents = bankroll;
        extra.positions.clear();
        resolved_world
            .predictions
            .markets
            .insert(id.to_string(), extra);
    }
    let liquid_shortfall = resolved_world
        .vault
        .house
        .treasury
        .target_cents
        .saturating_sub(resolved_world.vault.house.treasury.reserve_cents);
    assert!(liquid_shortfall > 0);
    assert_eq!(
        resolved_world.update_vault_house_tick(T0 + TICK),
        liquid_shortfall,
        "resolved markets must not mask a genuine liquid shortfall"
    );
}

#[test]
fn house_recap_restores_operating_floor_within_cadence_after_prediction_escrow() {
    let (mut world, _alice) = setup();
    let target = world.vault.house.treasury.target_cents;
    let min_operating = world.vault.house.treasury.min_operating_cents;
    assert!(min_operating > 1_000_000);
    assert!(min_operating < target);
    assert!(world.ensure_prediction_markets(T0) >= 3);
    let escrowed: i64 = world
        .predictions
        .markets
        .values()
        .map(|market| market.house_bankroll_cents)
        .sum();
    let liquid_before = world.vault.house.treasury.reserve_cents;
    assert!(escrowed > 0);
    assert_eq!(liquid_before.saturating_add(escrowed), target);

    // A recent recap normally blocks target recaps for the whole cadence.
    world.vault.house.treasury.last_recap_at_ms = T0;
    let floor_breach = 1_000_000_i64;
    let payout = liquid_before - min_operating + floor_breach;
    let liquid_after = liquid_before - payout;
    assert_eq!(liquid_after, min_operating - floor_breach);
    assert!(liquid_after < min_operating);
    world.vault.house.treasury.reserve_cents = liquid_after;

    let effective_shortfall = target
        .saturating_sub(liquid_after.saturating_add(escrowed))
        .max(0);
    let floor_shortfall = min_operating.saturating_sub(liquid_after).max(0);
    let expected_shortfall = effective_shortfall.max(floor_shortfall);
    assert_eq!(expected_shortfall, payout);
    assert!(expected_shortfall > 0);
    assert!(
        expected_shortfall < target,
        "floor repair must be bounded by the shortfall, not a full-target faucet"
    );
    let minted_before = world.economy.minted_house_capital_cents;
    let inflows_before = world.vault.house.treasury.external_inflows_cents;
    let now = T0 + TICK;
    assert_eq!(
        world.update_vault_house_tick(now),
        expected_shortfall,
        "operating-floor breach recaps immediately inside the cadence"
    );
    assert_eq!(
        world.vault.house.treasury.reserve_cents,
        liquid_after + expected_shortfall
    );
    assert!(world.vault.house.treasury.reserve_cents >= min_operating);
    assert_eq!(
        world.economy.minted_house_capital_cents,
        minted_before.saturating_add(expected_shortfall)
    );
    assert_eq!(
        world.vault.house.treasury.external_inflows_cents,
        inflows_before.saturating_add(expected_shortfall)
    );
    assert_eq!(world.vault.house.treasury.last_recap_at_ms, now);

    // Even when escrow covers the target shortfall, a liquid floor breach is
    // repaired with only the floor deficit, and zero shortfall mints nothing.
    let market_id = world
        .predictions
        .markets
        .values()
        .next()
        .expect("market")
        .id
        .clone();
    world
        .predictions
        .markets
        .get_mut(&market_id)
        .expect("market")
        .house_bankroll_cents += payout;
    world.vault.house.treasury.reserve_cents = min_operating - floor_breach;
    assert!(
        (min_operating - floor_breach).saturating_add(escrowed + payout) >= target,
        "escrow must cover the target while liquid breaches the floor"
    );
    let minted_before = world.economy.minted_house_capital_cents;
    let inflows_before = world.vault.house.treasury.external_inflows_cents;
    assert_eq!(
        world.update_vault_house_tick(now + 1),
        floor_breach,
        "floor-only shortfall must not mint to the full target"
    );
    assert_eq!(world.vault.house.treasury.reserve_cents, min_operating);
    assert_eq!(
        world.economy.minted_house_capital_cents,
        minted_before.saturating_add(floor_breach)
    );
    assert_eq!(
        world.vault.house.treasury.external_inflows_cents,
        inflows_before.saturating_add(floor_breach)
    );
    assert_eq!(world.vault.house.treasury.last_recap_at_ms, now + 1);

    let minted_after_repair = world.economy.minted_house_capital_cents;
    let inflows_after_repair = world.vault.house.treasury.external_inflows_cents;
    assert_eq!(
        world.update_vault_house_tick(now + 2),
        0,
        "no recap when there is no remaining shortfall"
    );
    assert_eq!(
        world.economy.minted_house_capital_cents,
        minted_after_repair
    );
    assert_eq!(
        world.vault.house.treasury.external_inflows_cents,
        inflows_after_repair
    );
}

#[test]
fn prediction_bankroll_is_escrowed_and_survives_spend_and_concurrent_resolutions() {
    let (mut world, alice) = setup();
    let reserve_before = world.vault.house.treasury.reserve_cents;
    let created = world.ensure_prediction_markets(T0);
    assert!(created >= 2);
    let ids: Vec<String> = world
        .predictions
        .markets
        .values()
        .filter(|market| market.status == PredictionMarketStatus::Open)
        .map(|market| market.id.clone())
        .take(2)
        .collect();
    assert_eq!(ids.len(), 2);
    let sku = world.market.seeds.keys().next().cloned().expect("sku");
    world.market.ensure_state(&sku).expect("state");
    let reference = world.market.skus[&sku].reference_price_cents;
    let mut expected = Vec::new();
    let mut trade_fees = 0i64;
    for id in &ids {
        let market = world.predictions.markets.get_mut(id).expect("market");
        market.resolve_kind = "reference_price_above".to_string();
        market.close_at_ms = T0 + DAY;
        market.resolve_at_ms = T0 + DAY + TICK;
        market.params = PredictionResolveParams {
            sku: Some(sku.clone()),
            threshold_cents: Some((reference - 1).max(1)),
            ..Default::default()
        };
        let result = buy(&mut world, &alice, id, OutcomeSide::Yes, 2_000);
        trade_fees = trade_fees.saturating_add(result.preview.fee_cents);
        let raw_payout = engine::predictions::micro_to_cents(result.position.yes_micro, 100);
        assert!(
            raw_payout > 2_000,
            "fixture must require house bankroll top-up"
        );
        expected.push((id.clone(), raw_payout));
    }
    let total_funded: i64 = world
        .predictions
        .markets
        .values()
        .map(|market| market.house_bankroll_cents)
        .sum();
    assert!(total_funded > 0);
    assert_eq!(
        world.vault.house.treasury.reserve_cents,
        reserve_before - total_funded + trade_fees,
        "all active market bankrolls are escrowed out of liquid Treasury"
    );
    // Simulate a concurrent Treasury expense draining all liquid reserve.
    let liquid = world.vault.house.treasury.reserve_cents;
    engine::economy::remit_to_external(
        &mut world,
        engine::vault::HOUSE_TREASURY_ACTOR,
        Wallet::Vault,
        liquid,
        "test concurrent treasury spend",
        T0,
    )
    .expect("drain liquid reserve");
    assert_eq!(world.vault.house.treasury.reserve_cents, 0);
    let unpaid_before = world.predictions.total_unpaid_cents;
    let balance_before = world.profile(&alice).expect("alice").balances.vault_cents;
    world.world_time_ms = T0 + DAY;
    for (id, raw_payout) in &expected {
        world.settle_prediction_market(id, T0 + DAY + TICK);
        let settled = &world.predictions.markets[id];
        assert_eq!(settled.status, PredictionMarketStatus::Resolved);
        assert_eq!(settled.resolved_outcome, Some(true));
        assert_eq!(
            settled.total_payout_cents, *raw_payout,
            "escrowed bankroll must pay winners in full without haircut"
        );
        assert_eq!(settled.house_bankroll_cents, 0);
    }
    assert_eq!(
        world.predictions.total_unpaid_cents, unpaid_before,
        "concurrent resolutions after Treasury spend must not create unpaid shortfall"
    );
    let total_raw: i64 = expected.iter().map(|(_, payout)| *payout).sum();
    assert_eq!(
        world.profile(&alice).expect("alice").balances.vault_cents,
        balance_before + total_raw
    );
    let supply = world.money_supply_snapshot();
    assert_eq!(supply.conservation_residual_cents, 0);
}

#[test]
fn close_check_uses_explicit_effective_now_for_preview_and_execute() {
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
    let close = world.world_time_ms + 100;
    world
        .predictions
        .markets
        .get_mut(&market_id)
        .expect("m")
        .close_at_ms = close;
    let request = PredictionTradeRequest {
        market_id: market_id.clone(),
        side: "yes".to_string(),
        action: "buy".to_string(),
        amount_cents: Some(100),
        ..Default::default()
    };
    assert!(
        world
            .preview_prediction_trade_at(&alice, &request, close - 1)
            .is_ok()
    );
    let err = world
        .preview_prediction_trade_at(&alice, &request, close)
        .expect_err("preview at close");
    assert!(matches!(err, WorldError::MarketClosed));
    let err = world
        .execute_prediction_trade(&alice, &request, close)
        .expect_err("execute at close");
    assert!(matches!(err, WorldError::MarketClosed));
    assert_eq!(world.predictions.markets[&market_id].pool_cash_cents, 0);
}

#[test]
fn prediction_buy_records_profile_action_once() {
    let (mut world, alice) = setup();
    world.ensure_prediction_markets(T0);
    let _ = world
        .select_session(&alice, false, T0)
        .expect("active session");
    let market_id = world
        .predictions
        .markets
        .values()
        .find(|market| market.status == PredictionMarketStatus::Open)
        .expect("open market")
        .id
        .clone();
    let before_total = world.profile(&alice).expect("profile").action_total;
    let before_session = world.active_session.as_ref().expect("session").action_count;
    let _ = buy(&mut world, &alice, &market_id, OutcomeSide::Yes, 1_000);
    let after_total = world.profile(&alice).expect("profile").action_total;
    let after_session = world.active_session.as_ref().expect("session").action_count;
    assert_eq!(
        after_total,
        before_total + 1,
        "prediction buy must record exactly one profile action"
    );
    assert_eq!(
        after_session,
        before_session + 1,
        "prediction buy must record exactly one session action"
    );
}
