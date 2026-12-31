//! Retired-actor obligation release and inactive guard coverage across venue entry points.

use domain::enums::Difficulty;
use engine::WorldError;
use engine::credit::{CreditBorrowRequest, CreditCollateralRequest, CreditRepayRequest};
use engine::exchange::{ExchangeOfferRequest, OtcQuoteRequest, ShopTradeRequest};
use engine::games::{BattleMode, BattleRequest, OpenGameCasesRequest, UpgradeRequest};
use engine::items::TradeUpRequest;
use engine::lots::{CreateAuctionRequest, CreateBundleRequest, CreateLiquidationRequest};
use engine::market::requests::{BasketRequest, LadderRequest, OrderRequest};
use engine::predictions::PredictionTradeRequest;
use engine::quiet::{QuietDealRequest, QuietIndicationRequest};
use engine::vault::{BuybackRequest, CheckoutLineRequest, CheckoutRequest};
use engine::wanted::{WantedAdRequest, WantedCriteria, WantedFulfillRequest};

use super::support::{
    T0, assert_conserved, enabled_world, first_active_generated, small_enabled_config,
    stackable_tradable_sku,
};

#[test]
fn retire_releases_obligations_and_inactive_agents_cannot_act_anywhere() {
    let (mut world, _catalog, _content) = enabled_world(730, small_enabled_config);
    let bot = first_active_generated(&world, "firm_");
    let firm_id = bot.id.clone();
    let actor = bot.actor_id.clone();
    let sku = bot
        .focus_skus
        .iter()
        .find(|sku| world.is_sku_tradable(sku))
        .cloned()
        .unwrap_or_else(|| world.market.seeds.keys().next().cloned().expect("sku"));

    // Open a resting Market buy order with escrow.
    let order = world
        .place_order(
            &actor,
            &OrderRequest {
                kind: "limit".to_string(),
                side: "buy".to_string(),
                sku: sku.clone(),
                price_cents: Some(1),
                qty: 2,
                ..OrderRequest::default()
            },
            T0,
        )
        .expect("resting order");
    assert!(order.order.remaining_qty > 0);
    // Open a Wanted ad with Vault escrow.
    let ad = world
        .create_actor_wanted_ad(
            &actor,
            &WantedAdRequest {
                criteria: WantedCriteria {
                    sku: Some(sku.clone()),
                    ..WantedCriteria::default()
                },
                quantity: 1,
                price_per_unit_cents: 1,
                partial_fill: false,
                duration_ms: None,
                title: "bot wanted".to_string(),
            },
            T0,
        )
        .expect("wanted ad");
    assert_conserved(&mut world, "before retire obligations");

    assert!(world.retire_agent(&firm_id, T0 + 1_000));
    assert!(
        !world
            .market
            .orders
            .values()
            .any(|order| order.owner_id == actor && order.status.is_open()),
        "all open Market orders cancelled"
    );
    assert_eq!(
        world.wanted.ads.get(&ad.id).map(|ad| ad.status),
        Some(engine::wanted::WantedStatus::Cancelled)
    );
    assert_eq!(
        world
            .wanted
            .ads
            .get(&ad.id)
            .map(|ad| ad.escrow_remaining_cents),
        Some(0)
    );
    assert_eq!(
        world.agent_financials(&actor).map(|fin| fin.escrowed_cents),
        Some(0),
        "no orphaned escrow remains"
    );
    assert_conserved(&mut world, "after retire obligations");

    // Every venue rejects the inactive actor with profile_retired.
    let order_err = world
        .place_order(
            &actor,
            &OrderRequest {
                kind: "limit".to_string(),
                side: "buy".to_string(),
                sku: sku.clone(),
                price_cents: Some(1),
                qty: 1,
                ..OrderRequest::default()
            },
            T0 + 2_000,
        )
        .expect_err("market order rejected");
    assert!(
        matches!(order_err, WorldError::ProfileRetired),
        "{order_err:?}"
    );

    let wanted_err = world
        .create_actor_wanted_ad(
            &actor,
            &WantedAdRequest {
                criteria: WantedCriteria {
                    sku: Some(sku.clone()),
                    ..WantedCriteria::default()
                },
                quantity: 1,
                price_per_unit_cents: 1,
                partial_fill: false,
                duration_ms: None,
                title: "blocked".to_string(),
            },
            T0 + 2_000,
        )
        .expect_err("wanted rejected");
    assert!(
        matches!(wanted_err, WorldError::ProfileRetired),
        "{wanted_err:?}"
    );

    let exchange_err = world
        .create_actor_exchange_offer(
            &actor,
            &ExchangeOfferRequest {
                partner_id: "trade_desk".to_string(),
                ..ExchangeOfferRequest::default()
            },
            T0 + 2_000,
        )
        .expect_err("exchange rejected");
    assert!(
        matches!(exchange_err, WorldError::ProfileRetired),
        "{exchange_err:?}"
    );

    let prediction_err = world
        .execute_prediction_trade(
            &actor,
            &PredictionTradeRequest {
                market_id: "missing".to_string(),
                side: "yes".to_string(),
                action: "buy".to_string(),
                amount_cents: Some(100),
                ..PredictionTradeRequest::default()
            },
            T0 + 2_000,
        )
        .expect_err("prediction rejected");
    assert!(
        matches!(prediction_err, WorldError::ProfileRetired),
        "{prediction_err:?}"
    );

    let checkout_err = world
        .execute_checkout(
            &actor,
            &CheckoutRequest {
                items: vec![CheckoutLineRequest {
                    instance_id: None,
                    sku: Some(sku.clone()),
                    qty: Some(1),
                    expected_unit_price_cents: None,
                }],
                expected_total_cents: None,
                accept_changed: true,
            },
            T0 + 2_000,
        )
        .expect_err("checkout rejected");
    assert!(
        matches!(checkout_err, WorldError::ProfileRetired),
        "{checkout_err:?}"
    );

    let credit_err = world
        .borrow_credit(
            &actor,
            &engine::credit::CreditBorrowRequest {
                principal_cents: 100,
                instance_ids: Vec::new(),
                stacks: Vec::new(),
            },
            T0 + 2_000,
        )
        .expect_err("credit rejected");
    assert!(
        matches!(credit_err, WorldError::ProfileRetired),
        "{credit_err:?}"
    );

    let lot_err = world
        .place_lot_bid(&actor, "missing", 100, T0 + 2_000)
        .expect_err("lot bid rejected");
    assert!(matches!(lot_err, WorldError::ProfileRetired), "{lot_err:?}");

    let games_err = world
        .open_game_cases(
            &actor,
            "missing",
            &engine::games::OpenGameCasesRequest { qty: Some(1) },
            T0 + 2_000,
        )
        .expect_err("games rejected");
    assert!(
        matches!(games_err, WorldError::ProfileRetired),
        "{games_err:?}"
    );
}

#[test]
fn inactive_actors_rejected_by_every_venue_entry_point() {
    let (mut world, _catalog, _content) = enabled_world(730, small_enabled_config);
    let alice = world
        .create_profile("Alice", Difficulty::Standard, None, T0)
        .expect("profile")
        .id;
    let bot = first_active_generated(&world, "firm_");
    let firm_id = bot.id.clone();
    let actor = bot.actor_id.clone();
    assert!(world.retire_agent(&firm_id, T0 + 500));

    let expect_retired = |label: &str, result: Result<(), WorldError>| {
        assert!(
            matches!(result, Err(WorldError::ProfileRetired)),
            "{label}: expected ProfileRetired, got {result:?}"
        );
    };

    // Market orders/ladders/baskets/cancels.
    let order_req = OrderRequest {
        kind: "limit".to_string(),
        side: "buy".to_string(),
        sku: stackable_tradable_sku(&world),
        price_cents: Some(1),
        qty: 1,
        ..OrderRequest::default()
    };
    expect_retired(
        "place_order",
        world.place_order(&actor, &order_req, T0).map(|_| ()),
    );
    expect_retired(
        "cancel_order",
        world.cancel_order(&actor, "x", T0).map(|_| ()),
    );
    let ladder_req = LadderRequest {
        side: "buy".to_string(),
        sku: stackable_tradable_sku(&world),
        total_qty: 2,
        start_price_cents: Some(1),
        end_price_cents: Some(2),
        steps: 2,
        distribution: "equal".to_string(),
        ..LadderRequest::default()
    };
    expect_retired(
        "create_ladder",
        world.create_ladder(&actor, &ladder_req, T0).map(|_| ()),
    );
    expect_retired(
        "cancel_ladder",
        world.cancel_ladder(&actor, "x", T0).map(|_| ()),
    );
    expect_retired(
        "execute_basket",
        world
            .execute_basket(&actor, &BasketRequest::default(), T0)
            .map(|_| ()),
    );

    // Exchange/OTC/Quiet all lifecycle and create entry points.
    let exchange_req = ExchangeOfferRequest {
        partner_id: "trade_desk".to_string(),
        ..ExchangeOfferRequest::default()
    };
    expect_retired(
        "create_actor_exchange_offer",
        world
            .create_actor_exchange_offer(&actor, &exchange_req, T0)
            .map(|_| ()),
    );
    expect_retired(
        "create_incoming_exchange_offer",
        world
            .create_incoming_exchange_offer(&actor, &exchange_req, T0)
            .map(|_| ()),
    );
    expect_retired(
        "accept_exchange_offer",
        world.accept_exchange_offer(&actor, "x", T0).map(|_| ()),
    );
    expect_retired(
        "decline_exchange_offer",
        world.decline_exchange_offer(&actor, "x", None).map(|_| ()),
    );
    expect_retired(
        "cancel_exchange_offer",
        world.cancel_exchange_offer(&actor, "x").map(|_| ()),
    );
    expect_retired(
        "counter_exchange_offer",
        world
            .counter_exchange_offer(&actor, "x", &exchange_req, T0)
            .map(|_| ()),
    );
    let otc = OtcQuoteRequest {
        desk: "liquidity".to_string(),
        side: "buy".to_string(),
        sku: stackable_tradable_sku(&world),
        qty: 1,
        unit_price_cents: None,
    };
    expect_retired(
        "execute_otc",
        world.execute_otc(&actor, &otc, T0).map(|_| ()),
    );
    let quiet_req = QuietDealRequest::default();
    expect_retired(
        "create_quiet_deal",
        world.create_quiet_deal(&actor, &quiet_req, T0).map(|_| ()),
    );
    expect_retired(
        "execute_quiet_indication",
        world
            .execute_quiet_indication(&actor, &QuietIndicationRequest::default(), T0)
            .map(|_| ()),
    );
    expect_retired(
        "create_incoming_quiet_offer",
        world
            .create_incoming_quiet_offer(&actor, &quiet_req, T0)
            .map(|_| ()),
    );
    expect_retired(
        "decline_quiet_deal",
        world.decline_quiet_deal(&actor, "x", None, T0).map(|_| ()),
    );
    expect_retired(
        "counter_quiet_deal",
        world
            .counter_quiet_deal(&actor, "x", &quiet_req, T0)
            .map(|_| ()),
    );
    expect_retired(
        "accept_quiet_deal",
        world.accept_quiet_deal(&actor, "x", T0).map(|_| ()),
    );
    expect_retired(
        "cancel_quiet_deal",
        world.cancel_quiet_deal(&actor, "x", T0).map(|_| ()),
    );

    // Wanted.
    let wanted_req = WantedAdRequest {
        criteria: WantedCriteria {
            sku: Some(stackable_tradable_sku(&world)),
            ..WantedCriteria::default()
        },
        quantity: 1,
        price_per_unit_cents: 1,
        ..WantedAdRequest::default()
    };
    expect_retired(
        "create_actor_wanted_ad",
        world
            .create_actor_wanted_ad(&actor, &wanted_req, T0)
            .map(|_| ()),
    );
    expect_retired(
        "cancel_wanted_ad",
        world.cancel_wanted_ad(&actor, "x", T0).map(|_| ()),
    );
    expect_retired(
        "fulfill_wanted_ad_as",
        world
            .fulfill_wanted_ad_as(&actor, "x", &WantedFulfillRequest::default(), T0)
            .map(|_| ()),
    );
    expect_retired(
        "bot_fulfill_wanted_ad",
        world.bot_fulfill_wanted_ad("x", &actor, T0).map(|_| ()),
    );

    // Lots.
    expect_retired(
        "create_bundle_lot",
        world
            .create_bundle_lot(&actor, &CreateBundleRequest::default(), T0)
            .map(|_| ()),
    );
    expect_retired(
        "create_auction_lot",
        world
            .create_auction_lot(&actor, &CreateAuctionRequest::default(), T0)
            .map(|_| ()),
    );
    expect_retired(
        "create_liquidation_lot",
        world
            .create_liquidation_lot(&actor, &CreateLiquidationRequest::default(), T0)
            .map(|_| ()),
    );
    expect_retired(
        "place_lot_bid",
        world.place_lot_bid(&actor, "x", 1, T0).map(|_| ()),
    );
    expect_retired(
        "buy_lot_now",
        world.buy_lot_now(&actor, "x", T0).map(|_| ()),
    );
    expect_retired("cancel_lot", world.cancel_lot(&actor, "x", T0).map(|_| ()));

    // Predictions, games, vault/shop/OTC/shop trade, credit, actions.
    expect_retired(
        "execute_prediction_trade",
        world
            .execute_prediction_trade(
                &actor,
                &PredictionTradeRequest {
                    market_id: "x".to_string(),
                    side: "yes".to_string(),
                    action: "buy".to_string(),
                    amount_cents: Some(1),
                    ..PredictionTradeRequest::default()
                },
                T0,
            )
            .map(|_| ()),
    );
    expect_retired(
        "open_game_cases",
        world
            .open_game_cases(&actor, "x", &OpenGameCasesRequest { qty: Some(1) }, T0)
            .map(|_| ()),
    );
    expect_retired(
        "battle_quote",
        world
            .battle_quote(
                &actor,
                &BattleRequest {
                    case_ids: vec![],
                    opponents: 1,
                    mode: BattleMode::default(),
                },
            )
            .map(|_| ()),
    );
    expect_retired(
        "execute_case_battle",
        world
            .execute_case_battle(
                &actor,
                &BattleRequest {
                    case_ids: vec![],
                    opponents: 1,
                    mode: BattleMode::default(),
                },
                T0,
            )
            .map(|_| ()),
    );
    expect_retired(
        "execute_upgrade",
        world
            .execute_upgrade(&actor, &UpgradeRequest::default(), T0)
            .map(|_| ()),
    );
    expect_retired(
        "execute_checkout",
        world
            .execute_checkout(
                &actor,
                &CheckoutRequest {
                    items: vec![],
                    expected_total_cents: None,
                    accept_changed: false,
                },
                T0,
            )
            .map(|_| ()),
    );
    expect_retired(
        "execute_buyback",
        world
            .execute_buyback(&actor, &BuybackRequest { items: vec![] }, T0)
            .map(|_| ()),
    );
    expect_retired(
        "execute_shop_trade",
        world
            .execute_shop_trade(&actor, &ShopTradeRequest::default(), T0)
            .map(|_| ()),
    );
    expect_retired(
        "borrow_credit",
        world
            .borrow_credit(
                &actor,
                &CreditBorrowRequest {
                    principal_cents: 100,
                    ..CreditBorrowRequest::default()
                },
                T0,
            )
            .map(|_| ()),
    );
    expect_retired(
        "repay_credit",
        world
            .repay_credit(&actor, &CreditRepayRequest::default(), T0)
            .map(|_| ()),
    );
    expect_retired(
        "add_credit_collateral",
        world
            .add_credit_collateral(&actor, &CreditCollateralRequest::default(), T0)
            .map(|_| ()),
    );
    expect_retired(
        "remove_credit_collateral",
        world
            .remove_credit_collateral(&actor, &CreditCollateralRequest::default(), T0)
            .map(|_| ()),
    );
    expect_retired(
        "execute_trade_up",
        world
            .execute_trade_up(
                &actor,
                &TradeUpRequest {
                    instance_ids: vec![],
                },
                T0,
            )
            .map(|_| ()),
    );
    let armory_err =
        engine::progression::armory::redeem_armory_offer(&mut world, &actor, "missing", T0)
            .expect_err("armory rejected");
    assert!(matches!(armory_err, WorldError::ProfileRetired));
    let challenge_err = world
        .offer_rival_challenge(&alice, &firm_id, "rival_newsroom_sprint", T0)
        .expect_err("inactive rival challenge rejected");
    assert!(matches!(challenge_err, WorldError::RivalNotFound(_)));
    assert_eq!(
        world
            .execute_checkout(
                &actor,
                &CheckoutRequest {
                    items: vec![],
                    expected_total_cents: None,
                    accept_changed: false,
                },
                T0
            )
            .expect_err("checkout rejected"),
        WorldError::ProfileRetired
    );
}
