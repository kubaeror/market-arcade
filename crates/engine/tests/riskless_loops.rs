//! Task 12 targeted no-riskless-loop tests: promo+buyback, Quiet cut and
//! disposal routes, bundle/auction self loops and commission sinks,
//! credit+prediction fees, container/trade-up finite EV and input consumption.

#![allow(clippy::too_many_lines, clippy::similar_names)]

mod common;

use domain::enums::{ContactId, Difficulty, Venue, Wallet};
use engine::WorldError;
use engine::credit::{CreditBorrowRequest, CreditCollateralRequest, CreditRepayRequest};
use engine::exchange::{
    ExchangeOfferRequest, PartnerDecision, PartnerItemSide, PartnerModel, partner_line_value_cents,
};
use engine::items::{ContainerOpenRequest, TradeUpRequest};
use engine::lots::{CreateAuctionRequest, CreateBundleRequest, LotStatus};
use engine::market::requests::OrderRequest;
use engine::predictions::{OutcomeSide, PredictionMarketStatus, PredictionTradeRequest};
use engine::quiet::{
    QuietDealRequest, QuietDealStatus, QuietIndicationRequest, QuietIndicationSide,
};
use engine::sim::bots::BotFirm;
use engine::vault::{BuybackLineRequest, BuybackRequest, CheckoutLineRequest, CheckoutRequest};
use engine::venues::StackLine;
use engine::world::World;

const T0: i64 = 1_700_006_400_000;
const STICKER: &str = "sticker-34_stack";
const CASE_SKU: &str = "crate-4669_stack";
const KEY_SKU: &str = "key-1385_stack";
const CONSUMER_SKU: &str = "skin-93c8e6d94f2a_fn_normal";
const SIX_HOURS_MS: i64 = 21_600_000;

fn setup(name: &str) -> (World, String) {
    let (mut world, _) = common::market_world(T0);
    let id = world
        .create_profile(name, Difficulty::Casual, None, T0)
        .expect("profile")
        .id;
    (world, id)
}

fn unlock(world: &mut World, profile: &str, contact: ContactId, level: u8) {
    let state = world
        .profile_mut(profile)
        .expect("profile")
        .contacts
        .get_mut(&contact)
        .expect("contact");
    state.unlocked = true;
    state.level = level;
}

fn assert_vault_guard(world: &World, profile: &str) {
    let min_margin = i64::try_from(world.rules.vault.min_buyback_margin_bps)
        .unwrap_or(0)
        .max(0);
    for sku in world.catalog.skus.keys() {
        let Ok(quote) = engine::vault::sku_quote(world, sku, Some(profile)) else {
            continue;
        };
        if let Some(buyback) = quote.buyback_cents {
            let cap = engine::valuation::mul_div_sat(
                quote.sale_cents,
                10_000i64.saturating_sub(min_margin).max(0),
                10_000,
            );
            assert!(
                buyback <= cap,
                "{sku}: buyback {buyback} above guard cap {cap} (sale {})",
                quote.sale_cents
            );
        }
    }
}

#[test]
fn promo_plus_immediate_buyback_is_always_a_loss_and_guard_holds() {
    let (mut world, alice) = setup("Promo");
    assert_vault_guard(&world, &alice);
    let sku = world
        .catalog
        .skus
        .iter()
        .filter(|(_, meta)| meta.stackable)
        .find_map(|(sku, _)| {
            let quote = engine::vault::sku_quote(&world, sku, Some(&alice)).ok()?;
            (world.vault_stock_units(sku) > 0
                && quote.buyback_cents.is_some()
                && quote.sale_cents > 0)
                .then(|| sku.clone())
        })
        .expect("stackable sku with open buyback");
    // Force a deep clearance promo so any price-drop bug would surface.
    world
        .create_vault_promo(&sku, "clearance", 5_000, 10, T0, T0 + 3_600_000)
        .expect("promo");
    assert_vault_guard(&world, &alice);
    let quote = engine::vault::sku_quote(&world, &sku, Some(&alice)).expect("promo quote");
    assert!(quote.promo.is_some());
    let safeguard = engine::valuation::mul_div_sat(
        quote.sale_cents,
        10_000i64
            .saturating_sub(i64::try_from(world.rules.vault.min_buyback_margin_bps).unwrap_or(0)),
        10_000,
    );
    if let Some(buyback) = quote.buyback_cents {
        assert!(
            buyback <= safeguard,
            "promo buyback must respect the minimum margin guard"
        );
    }
    let request = CheckoutRequest {
        items: vec![CheckoutLineRequest {
            instance_id: None,
            sku: Some(sku.clone()),
            qty: Some(1),
            expected_unit_price_cents: Some(quote.sale_cents),
        }],
        expected_total_cents: Some(quote.sale_cents),
        accept_changed: false,
    };
    let purchased = world
        .execute_checkout(&alice, &request, T0)
        .expect("promo checkout");
    assert_eq!(purchased.total_cents, quote.sale_cents);
    // Wait out the 30-minute purchase lock, then sell straight back.
    world.advance_ticks(7);
    let buyback_request = BuybackRequest {
        items: vec![BuybackLineRequest {
            instance_id: None,
            sku: Some(sku.clone()),
            qty: Some(1),
            stack_id: None,
        }],
    };
    let preview = world
        .preview_buyback(&alice, &buyback_request)
        .expect("buyback preview");
    let result = world
        .execute_buyback(&alice, &buyback_request, world.world_time_ms)
        .expect("buyback");
    assert_eq!(result.total_cents, preview.total_cents);
    assert!(
        result.total_cents < purchased.total_cents,
        "promo purchase + immediate buyback must lose money: paid {}, got {}",
        purchased.total_cents,
        result.total_cents
    );
    assert_vault_guard(&world, &alice);
    let me = world.profile(&alice).expect("profile");
    assert!(me.balances.vault_cents >= 0 && me.balances.market_cents >= 0);
}

#[test]
fn quiet_cut_and_disposal_routes_cannot_form_instant_profit_loops() {
    let (mut world, alice) = setup("Quiet");
    let bob = world
        .create_profile("Quiet Buyers", Difficulty::Casual, None, T0)
        .expect("bob")
        .id;
    unlock(&mut world, &alice, ContactId::CipherNowak, 1);
    let indications = world.quiet_indications(&alice).expect("indications");
    let ask = indications
        .iter()
        .find(|indication| indication.side == QuietIndicationSide::Ask)
        .expect("ask indication")
        .clone();
    // Raise the chosen SKU's market mark so the percentage cut is material
    // (seeded Quiet indications target cheap variants whose 4% cut rounds to 0c).
    {
        let state = world.market.ensure_state(&ask.sku).expect("market state");
        state.reference_price_cents = 50_000;
        state.reference_anchor_cents = 50_000;
        state.fvm_cents = 50_000;
        state.fvm_tick_start_cents = 50_000;
    }
    let request = QuietIndicationRequest {
        indication_id: ask.id.clone(),
        qty: 1,
        give_instances: Vec::new(),
        give_stacks: Vec::new(),
    };
    let preview = world
        .preview_quiet_indication(&alice, &request)
        .expect("quiet preview");

    assert!(preview.cut_cents > 0, "Quiet Desk cut must be positive");
    assert_eq!(
        preview.profile_required_vault_cents,
        preview
            .profile_topup_cents
            .saturating_add(preview.cut_cents)
    );
    let paid = preview.profile_required_vault_cents;
    let tape_before = world.tape.entries.clone();
    let balance_before = world.profile(&alice).expect("profile").balances.vault_cents;
    let deal = world
        .execute_quiet_indication(&alice, &request, T0)
        .expect("quiet execute");
    assert_eq!(world.tape.entries, tape_before, "Quiet must not print tape");
    assert_eq!(
        world.profile(&alice).expect("profile").balances.vault_cents,
        balance_before - paid
    );
    let history = world.quiet_history(&alice).expect("history");
    assert_eq!(history.len(), 1);
    assert!(!deal.id.is_empty());

    // Provide a resting public bid so the Market exit route always exists.
    world
        .place_order(
            &bob,
            &OrderRequest {
                kind: "limit".to_string(),
                side: "buy".to_string(),
                sku: ask.sku.clone(),
                price_cents: Some(50_000),
                qty: 1,
                ..OrderRequest::default()
            },
            T0,
        )
        .expect("resting public bid fixture");

    // Wait out the 30-minute lock and check every immediate exit route. Advance
    // only world time so the fixture's raised reference mark stays at 50k
    // instead of drifting through market ticks.
    world.world_time_ms += 7 * world.rules.tick_ms.max(1);
    let received_instance = (!ask.stackable).then(|| {
        world
            .inventory
            .instances
            .values()
            .find(|instance| instance.owner_id == alice && instance.sku == ask.sku)
            .map(|instance| instance.id.clone())
            .expect("received quiet instance")
    });
    let buyback_request = BuybackRequest {
        items: vec![BuybackLineRequest {
            instance_id: received_instance.clone(),
            sku: ask.stackable.then(|| ask.sku.clone()),
            qty: Some(1),
            stack_id: None,
        }],
    };
    let buyback_preview = world
        .preview_buyback(&alice, &buyback_request)
        .expect("quiet buyback route must exist in fixture");
    assert!(
        buyback_preview.total_cents <= paid,
        "quiet buyback payout {} must not exceed quiet cost {}",
        buyback_preview.total_cents,
        paid
    );
    let sell_request = OrderRequest {
        kind: "market".to_string(),
        side: "sell".to_string(),
        sku: ask.sku.clone(),
        qty: 1,
        instance_ids: received_instance.map(|id| vec![id]),
        ..OrderRequest::default()
    };
    let sell_preview = world
        .preview_order(&alice, &sell_request)
        .expect("quiet market exit route must exist in fixture");
    assert!(
        sell_preview.immediate_fill_qty > 0,
        "resting bid fixture must give the quiet item an immediate market exit"
    );
    assert!(
        sell_preview.net_proceeds_cents <= paid,
        "quiet market sale proceeds {} must not exceed quiet cost {}",
        sell_preview.net_proceeds_cents,
        paid
    );
    // No explicit top-up or free item created by the quiet deal itself; no
    // public tape entry ever carries the Quiet venue.
    assert!(
        world
            .tape
            .entries
            .iter()
            .all(|entry| entry.venue != Venue::Quiet)
    );
    let me = world.profile(&alice).expect("profile");
    assert!(me.balances.vault_cents >= 0 && me.balances.market_cents >= 0);
}

#[test]
fn quiet_builder_client_percentage_fields_cannot_form_riskless_cycle() {
    let (mut world, alice) = setup("QuietOverride");
    unlock(&mut world, &alice, ContactId::CipherNowak, 1);
    let _ = world.quiet_indications(&alice).expect("seed quiet books");
    let current_vault = world.profile(&alice).expect("profile").balances.vault_cents;
    if current_vault < 10_000_000 {
        engine::economy::fund_external_contribution(
            &mut world,
            &alice,
            domain::enums::Wallet::Vault,
            10_000_000 - current_vault,
            engine::economy::ExternalFundingKind::EntrantCapital,
            Some("test_fund:quiet_override".to_string()),
            "test funding",
            T0,
        )
        .expect("fund profile");
    }

    // Invariant across every seeded archetype: client-supplied percentage
    // fields (1 and 30000 bps) are ignored and cannot move either leg past the
    // archetype's bounded valuation.
    let counterparties: Vec<_> = world.quiet.counterparties.values().cloned().collect();
    for cp in &counterparties {
        let holdings = world.quiet_counterparty_holdings(&cp.id);
        let (sku, _) = holdings
            .iter()
            .find(|(sku, qty)| sku.ends_with("_stack") && **qty >= 2)
            .map(|(sku, qty)| (sku.clone(), *qty))
            .expect("counterparty stack");
        let fvm = world.venue_unit_fvm_cents(&sku, None).max(1);
        for exploit_pct in [1i64, 30_000] {
            let buy: QuietDealRequest = serde_json::from_value(serde_json::json!({
                "counterparty_id": cp.id,
                "receive_stacks": [{ "sku": sku, "qty": 1 }],
                "give_pct_bps": exploit_pct,
                "receive_pct_bps": exploit_pct
            }))
            .expect("request");
            let preview = world.preview_quiet_deal(&alice, &buy).expect("buy preview");
            assert_eq!(
                preview.receive_pct_bps,
                cp.archetype.default_receive_pct_bps()
            );
            assert_eq!(preview.give_pct_bps, cp.archetype.default_give_pct_bps());
            assert!(preview.receive_value_cents >= fvm);
        }
    }

    // Execute the actual exploit shape on qc_1 (ImpatientFund, zero margin):
    // buy with receive_pct_bps=1, return with give_pct_bps=30000. The round
    // trip must lose money without any price move.
    let cp = world
        .quiet
        .counterparties
        .get("qc_1")
        .expect("qc_1")
        .clone();
    let holdings = world.quiet_counterparty_holdings(&cp.id);
    let (sku, _) = holdings
        .iter()
        .find(|(sku, qty)| sku.ends_with("_stack") && **qty >= 2)
        .map(|(sku, qty)| (sku.clone(), *qty))
        .expect("qc_1 stack");
    let receive_fvm = world.venue_unit_fvm_cents(&sku, None).max(1);
    let receive_pct = cp.archetype.default_receive_pct_bps();
    let receive_value = engine::valuation::mul_div_sat(receive_fvm, receive_pct, 10_000).max(1);
    assert!(receive_value >= receive_fvm);
    let buy_topup =
        engine::valuation::mul_div_sat(receive_value, 10_000 + cp.archetype.margin_bps(), 10_000);
    let balance_before = world.profile(&alice).expect("alice").balances.vault_cents;
    let buy_request: QuietDealRequest = serde_json::from_value(serde_json::json!({
        "counterparty_id": cp.id,
        "receive_stacks": [{ "sku": sku, "qty": 1 }],
        "receive_pct_bps": 1,
        "give_pct_bps": 1,
        "profile_topup_cents": buy_topup
    }))
    .expect("buy request");
    let bought = world
        .create_quiet_deal(&alice, &buy_request, T0)
        .expect("buy deal");
    assert_eq!(bought.status, QuietDealStatus::Settled);
    assert_eq!(bought.receive_value_cents, receive_value);
    assert!(
        world.profile(&alice).expect("alice").balances.vault_cents < balance_before,
        "buy must cost at least archetype receive valuation plus cut"
    );

    let give_fvm = world.venue_unit_fvm_cents(&sku, None).max(1);
    let give_pct = cp.archetype.default_give_pct_bps();
    let give_value = engine::valuation::mul_div_sat(give_fvm, give_pct, 10_000).max(1);
    assert!(give_value <= give_fvm);
    // The counterparty's zero-value leg still carries a 1c valuation floor,
    // so the largest accepted zero-margin cash leg is give_value - 1.
    let sell_topup = give_value.saturating_sub(1).max(0);
    let sell_request: QuietDealRequest = serde_json::from_value(serde_json::json!({
        "counterparty_id": cp.id,
        "give_stacks": [{ "sku": sku, "qty": 1 }],
        "give_pct_bps": 30_000,
        "receive_pct_bps": 30_000,
        "counterparty_topup_cents": sell_topup
    }))
    .expect("sell request");
    let sold = world
        .create_quiet_deal(&alice, &sell_request, T0)
        .expect("sell deal");
    assert_eq!(sold.status, QuietDealStatus::Settled);
    assert_eq!(sold.give_value_cents, give_value);
    assert_eq!(sold.counterparty_topup_cents, sell_topup);
    let balance_after = world.profile(&alice).expect("alice").balances.vault_cents;
    assert!(
        balance_after < balance_before,
        "quiet round trip with client percentage overrides must lose money: before {balance_before}, after {balance_after}, bought {}.{}, sold {}",
        bought.give_value_cents,
        bought.cut_cents,
        sold.give_value_cents
    );
    let me = world.profile(&alice).expect("profile");
    assert!(me.balances.vault_cents >= 0 && me.balances.market_cents >= 0);
}

#[test]
fn bundle_auction_self_loops_forbidden_and_roundtrip_pays_commission() {
    let (mut world, alice) = setup("Alice");
    let bob = world
        .create_profile("Bob", Difficulty::Casual, None, T0)
        .expect("bob")
        .id;
    world
        .mint_stack(&alice, STICKER, 6, 600, "test", None, None)
        .expect("mint");
    let bundle = world
        .create_bundle_lot(
            &alice,
            &CreateBundleRequest {
                stacks: vec![StackLine {
                    sku: STICKER.to_string(),
                    qty: 2,
                }],
                price_cents: 1_000,
                duration_days: 3,
                title: "Self loop".to_string(),
                ..CreateBundleRequest::default()
            },
            T0,
        )
        .expect("bundle");
    let err = world
        .buy_lot_now(&alice, &bundle.id, T0)
        .expect_err("self bundle buy");
    assert!(matches!(err, WorldError::LotSelfBid));
    let alice_before = world.profile(&alice).expect("alice").balances.vault_cents;
    let bob_before = world.profile(&bob).expect("bob").balances.vault_cents;
    let bob_initial = bob_before;
    let settled = world.buy_lot_now(&bob, &bundle.id, T0).expect("bob buys");
    assert_eq!(settled.status, LotStatus::Settled);
    let settlement = settled.settlement.expect("settlement");
    assert_eq!(settlement.commission_cents, 30);
    assert_eq!(settlement.seller_proceeds_cents, 970);
    let alice_after = world.profile(&alice).expect("alice").balances.vault_cents;
    let bob_after = world.profile(&bob).expect("bob").balances.vault_cents;
    assert_eq!(alice_after, alice_before + 970);
    assert_eq!(bob_after, bob_before - 1_000);
    assert_eq!(
        (alice_after + bob_after),
        (alice_before + bob_before) - 30,
        "bundle sale must only destroy fees, never create cash"
    );

    // Bob relists the same items after the purchase lock: another 3% sink.
    world.advance_ticks(7);
    let relist = world
        .create_bundle_lot(
            &bob,
            &CreateBundleRequest {
                stacks: vec![StackLine {
                    sku: STICKER.to_string(),
                    qty: 2,
                }],
                price_cents: 1_000,
                duration_days: 3,
                title: "Relist".to_string(),
                ..CreateBundleRequest::default()
            },
            T0,
        )
        .expect("relist");
    let resettled = world.buy_lot_now(&alice, &relist.id, T0).expect("resale");
    assert_eq!(resettled.status, LotStatus::Settled);
    let bob_after_relist = world.profile(&bob).expect("bob").balances.vault_cents;
    assert_eq!(
        bob_after_relist,
        bob_initial - 30,
        "buying and relisting at the same price must lose the commission"
    );

    // Auction self-bid is forbidden; bidding commits escrow, not free income.
    unlock(&mut world, &alice, ContactId::IrisChen, 3);
    let auction = world
        .create_auction_lot(
            &alice,
            &CreateAuctionRequest {
                title: "Self auction".to_string(),
                stacks: vec![StackLine {
                    sku: STICKER.to_string(),
                    qty: 1,
                }],
                start_price_cents: 1_000,
                duration_ms: SIX_HOURS_MS,
                ..CreateAuctionRequest::default()
            },
            T0,
        )
        .expect("auction");
    let err = world
        .place_lot_bid(&alice, &auction.id, 1_000, T0)
        .expect_err("self bid");
    assert!(matches!(err, WorldError::LotSelfBid));
    let err = world
        .buy_lot_now(&alice, &auction.id, T0)
        .expect_err("self buy now");
    assert!(matches!(err, WorldError::LotSelfBid));
    let bob_bid_before = world.profile(&bob).expect("bob").balances.vault_cents;
    world
        .place_lot_bid(&bob, &auction.id, 1_000, T0)
        .expect("bob bid");
    assert_eq!(
        world.profile(&bob).expect("bob").balances.vault_cents,
        bob_bid_before - 1_000,
        "auction bid must be escrowed, not credited to bidder"
    );
    for profile in &world.profiles {
        assert!(profile.balances.vault_cents >= 0);
    }
}

#[test]
fn credit_plus_prediction_and_roundtrip_fees_do_not_create_free_money() {
    let (mut world, alice) = setup("Credit");
    let unique = world
        .catalog
        .skus
        .iter()
        .filter(|(_, meta)| !meta.stackable && meta.seed_price_cents >= 2_000)
        .min_by_key(|(sku, meta)| (meta.seed_price_cents, (*sku).clone()))
        .map(|(sku, _)| sku.clone())
        .expect("unique sku");
    let instance = world
        .mint_instance(
            &alice, &unique, 50_000, None, None, 5_000, "test", None, None,
        )
        .expect("instance");
    world
        .add_credit_collateral(
            &alice,
            &CreditCollateralRequest {
                instance_ids: vec![instance],
                stacks: Vec::new(),
            },
            T0,
        )
        .expect("collateral");
    let summary = world.credit_summary(&alice);
    let limit = summary.credit_limit_cents;
    assert!(limit > 0);
    let principal = (limit / 2).max(1);
    let profile_before = world.profile(&alice).expect("profile").clone();
    let net_worth_before = profile_before.net_worth_cents();
    let external_before = profile_before.external_inflow_cents;
    let borrow = world
        .borrow_credit(
            &alice,
            &CreditBorrowRequest {
                principal_cents: principal,
                ..CreditBorrowRequest::default()
            },
            T0,
        )
        .expect("borrow");
    assert!(borrow.origination_fee_cents > 0);
    let profile_after_borrow = world.profile(&alice).expect("profile");
    assert_eq!(profile_after_borrow.external_inflow_cents, external_before);
    assert!(
        profile_after_borrow.net_worth_cents() <= net_worth_before,
        "borrowing must cost the origination fee, not create net worth"
    );

    // Prediction roundtrip: buy then immediately sell all shares loses fees.
    let created = world.ensure_prediction_markets(T0);
    assert!(created >= 1);
    let tape_before = world.tape.entries.len();
    let market_id = world
        .predictions
        .markets
        .values()
        .find(|market| market.status == PredictionMarketStatus::Open)
        .expect("open market")
        .id
        .clone();
    let vault_before_pred = world.profile(&alice).expect("profile").balances.vault_cents;
    let net_worth_before_pred = world.profile(&alice).expect("profile").net_worth_cents();
    let buy = world
        .execute_prediction_trade(
            &alice,
            &PredictionTradeRequest {
                market_id: market_id.clone(),
                side: OutcomeSide::Yes.as_str().to_string(),
                action: "buy".to_string(),
                amount_cents: Some(1_000),
                ..PredictionTradeRequest::default()
            },
            T0,
        )
        .expect("prediction buy");
    assert_eq!(
        world.profile(&alice).expect("profile").balances.vault_cents,
        vault_before_pred - buy.preview.total_debit_cents
    );
    assert!(world.profile(&alice).expect("profile").net_worth_cents() <= net_worth_before_pred);
    let sell = world
        .execute_prediction_trade(
            &alice,
            &PredictionTradeRequest {
                market_id,
                side: OutcomeSide::Yes.as_str().to_string(),
                action: "sell".to_string(),
                sell_all: true,
                ..PredictionTradeRequest::default()
            },
            T0,
        )
        .expect("prediction sell");
    let vault_after_sell = world.profile(&alice).expect("profile").balances.vault_cents;
    assert!(
        vault_after_sell < vault_before_pred,
        "roundtrip prediction trade must lose fees/spread: before {vault_before_pred}, after {vault_after_sell} (sell credit {})",
        sell.preview.net_credit_cents
    );
    assert!(world.profile(&alice).expect("profile").net_worth_cents() <= net_worth_before_pred);
    assert_eq!(
        world
            .profile(&alice)
            .expect("profile")
            .external_inflow_cents,
        external_before
    );
    assert_eq!(
        world.tape.entries.len(),
        tape_before,
        "predictions never print Global Tape"
    );

    // Repay the loan; fees + interest mean net worth stays below the start.
    let repaid = world
        .repay_credit(&alice, &CreditRepayRequest { amount_cents: None }, T0)
        .expect("repay");
    assert!(repaid.loan_closed);
    assert!(world.credit_summary(&alice).loan.is_none());
    assert!(world.profile(&alice).expect("profile").net_worth_cents() < net_worth_before);
    let profile = world.profile(&alice).expect("profile");
    assert!(profile.balances.vault_cents >= 0 && profile.balances.market_cents >= 0);
    assert_eq!(profile.debt_cents, 0);
}

#[test]
fn containers_and_tradeups_have_finite_ev_and_consume_inputs() {
    let (mut world, alice) = setup("Items");
    // Container preview odds sum to 10000 bps; EV is finite and a consumed
    // input cannot be reopened.
    world
        .mint_stack(&alice, CASE_SKU, 1, 200, "test", None, None)
        .expect("case");
    world
        .mint_stack(&alice, KEY_SKU, 1, 100, "test", None, None)
        .expect("key");
    let preview = world
        .preview_container_open(
            &alice,
            &ContainerOpenRequest {
                sku: CASE_SKU.to_string(),
                qty: Some(1),
                all_possible: None,
            },
        )
        .expect("container preview");
    assert_eq!(
        preview
            .odds
            .iter()
            .map(|row| row.probability_bps)
            .sum::<i64>(),
        10_000
    );
    assert_eq!(preview.ev_total_cents, preview.ev_per_open_cents);
    let edge_bps = world.rules.crafting.containers.ev_house_edge_bps;
    let container = world
        .catalog
        .container_by_sku(CASE_SKU)
        .expect("case container");
    let reference_of = |sku: &str| world.market_reference_price(sku).unwrap_or(1).max(1);
    let container_ev =
        engine::items::container_ev_per_open_with_price(&world, container, |sku| reference_of(sku));
    let key_price = if container.requires_key {
        container.key_sku.as_deref().map_or(0, reference_of)
    } else {
        0
    };
    let acquisition = reference_of(CASE_SKU) + key_price;
    assert!(
        engine::items::container_ev_within_ceiling(container_ev, acquisition, edge_bps),
        "container EV {container_ev} must not exceed acquisition {acquisition} × (1 - {edge_bps} bps)"
    );
    let max_outcome = preview
        .odds
        .iter()
        .map(|row| {
            row.estimated_stat_trak_value_cents
                .unwrap_or(0)
                .max(row.estimated_value_cents)
        })
        .max()
        .unwrap_or(0);
    assert!(
        preview.ev_per_open_cents <= max_outcome,
        "container EV must be a bounded expectation, not exceed the best outcome"
    );
    let wallet_before = world.profile(&alice).expect("profile").balances;
    let opened = world
        .open_containers(
            &alice,
            &ContainerOpenRequest {
                sku: CASE_SKU.to_string(),
                qty: Some(1),
                all_possible: None,
            },
            T0,
        )
        .expect("open");
    assert_eq!(opened.consumed_containers, 1);
    assert_eq!(opened.consumed_keys, 1);
    assert_eq!(
        world.profile(&alice).expect("profile").balances,
        wallet_before
    );
    let err = world
        .open_containers(
            &alice,
            &ContainerOpenRequest {
                sku: CASE_SKU.to_string(),
                qty: Some(1),
                all_possible: None,
            },
            T0,
        )
        .expect_err("no containers left");
    assert!(
        matches!(
            err,
            WorldError::MissingKeys { .. }
                | WorldError::InsufficientItems { .. }
                | WorldError::InvalidQty(_)
        ),
        "unexpected error: {err:?}"
    );

    // Trade-up: 10 inputs -> 1 output with inherited cost basis; no cash is
    // created, propped probabilities sum to 10000 bps and EV is bounded.
    let mut inputs = Vec::new();
    for _ in 0..10 {
        inputs.push(
            world
                .mint_instance(
                    &alice,
                    CONSUMER_SKU,
                    50_000,
                    None,
                    None,
                    100,
                    "test",
                    None,
                    None,
                )
                .expect("input"),
        );
    }
    let trade_preview = world
        .preview_trade_up(
            &alice,
            &TradeUpRequest {
                instance_ids: inputs.clone(),
            },
        )
        .expect("tradeup preview");
    assert_eq!(
        trade_preview
            .possible_outputs
            .iter()
            .map(|row| row.probability_bps)
            .sum::<i64>(),
        10_000
    );
    let max_trade_value = trade_preview
        .possible_outputs
        .iter()
        .map(|row| row.estimated_value_cents)
        .max()
        .unwrap_or(0);
    assert!(trade_preview.ev_cents > 0 && trade_preview.ev_cents <= max_trade_value);
    assert_eq!(trade_preview.input_cost_basis_cents, 1_000);
    let wallet_before_trade = world.profile(&alice).expect("profile").balances;
    let result = world
        .execute_trade_up(
            &alice,
            &TradeUpRequest {
                instance_ids: inputs.clone(),
            },
            T0,
        )
        .expect("tradeup");
    assert_eq!(result.cost_basis_cents, 1_000);
    assert_eq!(
        world.profile(&alice).expect("profile").balances,
        wallet_before_trade
    );
    assert!(
        result.estimated_value_cents >= 0,
        "estimated value is a finite non-negative mark"
    );
    let err = world
        .execute_trade_up(
            &alice,
            &TradeUpRequest {
                instance_ids: inputs,
            },
            T0,
        )
        .expect_err("inputs consumed");
    assert!(matches!(
        err,
        WorldError::InvalidTradeUp(_) | WorldError::InstanceNotFound { .. }
    ));
    let owned = world.owned_stacks(&alice).len()
        + world
            .inventory
            .instances
            .values()
            .filter(|instance| instance.owner_id == alice)
            .count();
    assert!(owned < 11, "consumed inputs cannot be reused infinitely");
}

fn fund_vault(world: &mut World, profile: &str, target_cents: i64) {
    let current = world
        .profile(profile)
        .expect("profile")
        .balances
        .vault_cents;
    if current < target_cents {
        engine::economy::fund_external_contribution(
            world,
            profile,
            Wallet::Vault,
            target_cents - current,
            engine::economy::ExternalFundingKind::EntrantCapital,
            Some(format!("test_fund:{profile}")),
            "test funding",
            T0,
        )
        .expect("fund profile");
    }
}

fn pressure_sku(world: &World, profile: &str) -> String {
    world
        .catalog
        .skus
        .iter()
        .filter(|(_, meta)| meta.stackable)
        .find_map(|(sku, _)| {
            if !world.is_sku_retail_sellable(sku) || world.vault_stock_units(sku) == 0 {
                return None;
            }
            let quote = engine::vault::sku_quote(world, sku, Some(profile)).ok()?;
            (quote.sale_cents > 0 && quote.buyback_cents.is_some()).then(|| sku.clone())
        })
        .expect("stackable retail sku with stock and buyback")
}

#[test]
fn vault_buy_then_exchange_cashout_is_unprofitable_on_every_difficulty() {
    for difficulty in [
        Difficulty::Casual,
        Difficulty::Standard,
        Difficulty::Hardcore,
    ] {
        for with_promo in [false, true] {
            let (mut world, _) = common::market_world(T0);
            let profile = world
                .create_profile(
                    &format!("{}-{}", difficulty.as_str(), with_promo),
                    difficulty,
                    None,
                    T0,
                )
                .expect("profile")
                .id;
            fund_vault(&mut world, &profile, 5_000_000);
            let sku = pressure_sku(&world, &profile);
            // Drive Vault retail ask below FVM via buyback pressure; the
            // promo variant additionally exercises difficulty-independent
            // promo pricing.
            world.vault_ensure_sku_state(&sku).buyback_pressure_bps = 5_000;
            if with_promo {
                world
                    .create_vault_promo(&sku, "scheduled", 4_000, 1, T0, T0 + 3_600_000)
                    .expect("promo");
            }
            let quote = engine::vault::sku_quote(&world, &sku, Some(&profile)).expect("quote");
            assert!(quote.sale_cents > 0);
            let min_cap =
                engine::vault::pricing::min_effective_retail_ask_cents(&world, &sku).unwrap();
            let max_cap =
                engine::vault::pricing::max_effective_retail_ask_cents(&world, &sku).unwrap();
            let effective_cap =
                engine::vault::pricing::effective_retail_ask_cents(&world, &sku).unwrap();
            assert_eq!(effective_cap, min_cap);
            assert!(min_cap <= quote.sale_cents && quote.sale_cents <= max_cap);
            let automated_cap = world.automated_max_buy_price(&sku, i64::MAX / 4);
            assert!(
                automated_cap <= quote.sale_cents,
                "{} (promo={with_promo}): automated cap {automated_cap} exceeds viewer ask {}",
                difficulty.as_str(),
                quote.sale_cents
            );
            // Explicit desk-path regression guard: the executable derived
            // liquidity book's best (and every) bid must stay at or below the
            // viewer's Vault sale quote for this difficulty/promo combination.
            let desk_book = world.liquidity_book(&sku).expect("desk liquidity book");
            if let Some(best_desk_bid) = desk_book.bids.iter().map(|level| level.price_cents).max()
            {
                assert!(
                    best_desk_bid <= quote.sale_cents,
                    "{} (promo={with_promo}): best desk bid {best_desk_bid} exceeds Vault sale {}",
                    difficulty.as_str(),
                    quote.sale_cents
                );
            }
            for level in &desk_book.bids {
                assert!(
                    level.price_cents <= quote.sale_cents,
                    "{} (promo={with_promo}): desk bid {} ({}) exceeds Vault sale {}",
                    difficulty.as_str(),
                    level.owner_id,
                    level.price_cents,
                    quote.sale_cents
                );
            }
            // Wanted and Quiet automated bids share automated_max_buy_price
            // (already asserted above), so their caps are covered by the same
            // viewer-ask bound.
            assert!(world.automated_max_buy_price(&sku, automated_cap) <= quote.sale_cents);
            let balance_before = world
                .profile(&profile)
                .expect("profile")
                .balances
                .vault_cents;
            let purchased = world
                .execute_checkout(
                    &profile,
                    &CheckoutRequest {
                        items: vec![CheckoutLineRequest {
                            instance_id: None,
                            sku: Some(sku.clone()),
                            qty: Some(1),
                            expected_unit_price_cents: Some(quote.sale_cents),
                        }],
                        expected_total_cents: Some(quote.sale_cents),
                        accept_changed: false,
                    },
                    T0,
                )
                .expect("vault checkout");
            assert_eq!(purchased.total_cents, quote.sale_cents);
            let give_value = partner_line_value_cents(
                &world,
                PartnerModel::TradeDesk,
                &sku,
                None,
                1,
                PartnerItemSide::PartnerReceives,
            );
            let current_cap =
                engine::vault::pricing::min_effective_retail_ask_cents(&world, &sku).unwrap();
            assert!(give_value <= current_cap);
            let margin = PartnerModel::TradeDesk.margin_bps().max(0);
            let mut partner_topup =
                engine::valuation::mul_div_sat(give_value, 10_000, 10_000 + margin);
            let mut request = ExchangeOfferRequest {
                partner_id: "trade_desk".to_string(),
                give_stacks: vec![StackLine {
                    sku: sku.clone(),
                    qty: 1,
                }],
                partner_topup_cents: partner_topup,
                ..ExchangeOfferRequest::default()
            };
            let mut preview = world
                .preview_exchange_offer(&profile, &request)
                .expect("exchange preview");
            while preview.decision != PartnerDecision::Accept && partner_topup > 0 {
                partner_topup -= 1;
                request.partner_topup_cents = partner_topup;
                preview = world
                    .preview_exchange_offer(&profile, &request)
                    .expect("exchange preview");
            }
            assert_eq!(
                preview.decision,
                PartnerDecision::Accept,
                "item->cash Exchange route must exist for fixture"
            );
            assert_eq!(
                preview.commission_cents,
                engine::valuation::mul_div_sat(partner_topup, 300, 10_000),
                "item->cash commission must include partner_topup"
            );
            let offer = world
                .create_exchange_offer(&profile, &request, T0)
                .expect("exchange cash-out");
            assert_eq!(offer.status, engine::exchange::OfferStatus::Accepted);
            let balance_after = world
                .profile(&profile)
                .expect("profile")
                .balances
                .vault_cents;
            assert!(
                balance_after <= balance_before,
                "{} (promo={with_promo}): vault buy {} + exchange cash-out must not profit (before {balance_before}, after {balance_after}, topup {partner_topup}, commission {})",
                difficulty.as_str(),
                purchased.total_cents,
                preview.commission_cents
            );
            if partner_topup > 0 && preview.commission_cents > 0 {
                assert!(balance_after < balance_before);
            }
        }
    }
}

#[test]
fn stale_automated_iceberg_ask_below_buyback_is_cancelled_on_tick() {
    let (mut world, _) = common::market_world(T0);
    world.bots.bots.clear();
    let sku = world
        .catalog
        .skus
        .iter()
        .filter(|(sku, meta)| meta.stackable && world.is_sku_retail_sellable(sku))
        .find_map(|(sku, _)| {
            let quote = engine::vault::sku_quote(&world, sku, None).ok()?;
            let buyback = quote.buyback_cents?;
            (buyback > 1).then(|| sku.clone())
        })
        .expect("stackable SKU with buyback");
    let buyback = engine::vault::sku_quote(&world, &sku, None)
        .expect("quote")
        .buyback_cents
        .expect("buyback");
    let ask = buyback - 1;
    let actor = "bot_iceberg_asker";
    engine::economy::ensure_funded_venue_seed_account(&mut world, actor, T0)
        .expect("seed automated actor");
    // Register the automated seller as a real bot firm so the deferred cancel
    // sweep's bot-accounting refresh path is exercised (not a no-op venue actor).
    let firm_id = "firm_iceberg_asker";
    world.bots.bots.insert(
        firm_id.to_string(),
        BotFirm {
            id: firm_id.to_string(),
            actor_id: actor.to_string(),
            name: firm_id.to_string(),
            archetype: "flipper".to_string(),
            status: "active".to_string(),
            weekly_budget_cents: 1_000_000_000,
            last_net_worth_cents: -777,
            last_unrealized_pnl_cents: -777,
            ..BotFirm::default()
        },
    );
    world
        .mint_stack(actor, &sku, 2, 100, "test_iceberg_ask", None, None)
        .expect("mint seller stack");
    let placed = world
        .place_order(
            actor,
            &OrderRequest {
                kind: "iceberg".to_string(),
                side: "sell".to_string(),
                sku: sku.clone(),
                price_cents: Some(ask),
                qty: 2,
                tip_qty: Some(1),
                ..OrderRequest::default()
            },
            world.world_time_ms,
        )
        .expect("place automated iceberg ask");
    assert!(
        placed.trades.is_empty(),
        "fixture ask must rest without crossing"
    );
    let order_id = placed.order.id.clone();
    let iceberg_id = placed.iceberg.expect("iceberg view").id;
    assert_eq!(
        world
            .market
            .orders
            .get(&order_id)
            .and_then(|order| order.iceberg_id.as_deref()),
        Some(iceberg_id.as_str())
    );
    let escrow_units =
        |lots: &[engine::inventory::StackLot]| -> u64 { lots.iter().map(|lot| lot.qty).sum() };
    assert_eq!(
        escrow_units(&world.market.orders[&order_id].escrow.stack_lots),
        1,
        "visible tip unit must be escrowed before cancellation"
    );
    assert_eq!(
        escrow_units(&world.market.icebergs[&iceberg_id].hidden_escrow.stack_lots),
        1,
        "hidden iceberg reserve unit must be escrowed before cancellation"
    );
    let inventory_units = |world: &World| -> u64 {
        world
            .inventory
            .stacks
            .values()
            .filter(|stack| stack.owner_id == actor && stack.sku == sku)
            .map(|stack| stack.qty)
            .sum()
    };
    assert_eq!(
        inventory_units(&world),
        0,
        "all minted units start in iceberg escrow"
    );
    let before = engine::invariants::check_world(
        &world,
        &engine::invariants::InvariantScope::explicit([sku.clone()]),
    );
    assert!(
        !before.passed()
            && before
                .first_failure()
                .is_some_and(|failure| failure.contains("cross_venue_no_riskless_cross")),
        "fixture must start with a stale automated iceberg ask below Vault buyback: {:?}",
        before.first_failure()
    );
    world.advance_ticks(1);
    let order = world.market.orders.get(&order_id).expect("order retained");
    assert!(
        !order.status.is_open(),
        "stale automated iceberg ask below Vault buyback must be cancelled on tick"
    );
    assert!(
        order.escrow.stack_lots.is_empty() && order.escrow.cash_cents == 0,
        "cancelled tip must clear its escrow"
    );
    assert_eq!(
        world
            .market
            .icebergs
            .get(&iceberg_id)
            .map(|group| group.status),
        Some(engine::market::IcebergStatus::Cancelled)
    );
    let iceberg = &world.market.icebergs[&iceberg_id];
    assert!(
        iceberg.hidden_escrow.stack_lots.is_empty() && iceberg.hidden_escrow.cash_cents == 0,
        "cancelled iceberg must clear hidden escrow"
    );
    assert_eq!(
        inventory_units(&world),
        2,
        "cancellation must return both visible tip and hidden reserve units to seller inventory"
    );
    let bot = world.bots.bots.get(firm_id).expect("bot firm retained");
    let financials = world.agent_financials(actor).expect("seller financials");
    assert_eq!(
        bot.last_net_worth_cents, financials.net_worth_cents,
        "deferred cancellation sweep must refresh bot net-worth accounting"
    );
    assert_eq!(
        bot.last_unrealized_pnl_cents, financials.unrealized_pnl_cents,
        "deferred cancellation sweep must refresh bot unrealized PnL"
    );
    let after = engine::invariants::check_world(
        &world,
        &engine::invariants::InvariantScope::explicit([sku.clone()]),
    );
    assert!(
        after.passed(),
        "post-tick invariants must pass: {:?}",
        after.first_failure()
    );
}

#[test]
fn prediction_settlement_reserve_release_sweeps_stale_automated_ask() {
    let (mut world, _) = common::market_world(T0);
    world.bots.bots.clear();
    assert!(
        world.ensure_prediction_markets(T0) > 0,
        "fixture needs active prediction markets"
    );
    let market_id = world
        .predictions
        .markets
        .keys()
        .next()
        .cloned()
        .expect("prediction market");
    let total_house_cash = world.vault.house.treasury.reserve_cents.saturating_add(
        world
            .predictions
            .markets
            .values()
            .map(|market| market.house_bankroll_cents.max(0))
            .fold(0i64, i64::saturating_add),
    );
    let target = world.vault.house.treasury.target_cents.max(1);
    let warning_bps =
        i64::try_from(world.rules.vault.intake.step_down.warning_threshold_bps).unwrap_or(5_000);
    let warning_reserve = engine::valuation::mul_div_sat(target, warning_bps, 10_000);
    assert!(
        total_house_cash > warning_reserve,
        "fixture house cash {total_house_cash} must exceed warning reserve {warning_reserve}"
    );
    let reserve = engine::valuation::mul_div_sat(warning_reserve, 7_900, 10_000)
        .max(
            world
                .rules
                .vault
                .house
                .reserve_min_operating_cents
                .saturating_add(1),
        )
        .min(total_house_cash.saturating_sub(1));
    let bankroll = total_house_cash.saturating_sub(reserve);
    world.vault.house.treasury.reserve_cents = reserve;
    for market in world.predictions.markets.values_mut() {
        market.house_bankroll_cents = 0;
    }
    let resolve_time = T0 + 300_000;
    let market = world
        .predictions
        .markets
        .get_mut(&market_id)
        .expect("prediction market");
    market.house_bankroll_cents = bankroll;
    market.status = PredictionMarketStatus::Open;
    market.created_at_ms = T0;
    market.close_at_ms = resolve_time;
    market.resolve_at_ms = resolve_time;
    world.world_time_ms = resolve_time;
    let mut settled_preview = world.clone();
    settled_preview.on_predictions_tick(resolve_time);
    assert!(
        settled_preview.vault_reserve_cents() > reserve,
        "settlement must release escrowed bankroll into Treasury reserve"
    );
    let (sku, ask) = world
        .catalog
        .skus
        .iter()
        .filter(|(sku, meta)| meta.stackable && world.is_sku_retail_sellable(sku))
        .find_map(|(sku, _)| {
            let old_quote = engine::vault::sku_quote(&world, sku, None).ok()?;
            let new_quote = engine::vault::sku_quote(&settled_preview, sku, None).ok()?;
            let old_buyback = old_quote.buyback_cents?;
            let new_buyback = new_quote.buyback_cents?;
            if new_buyback <= old_buyback {
                return None;
            }
            let ask = new_buyback.saturating_sub(1);
            if ask < old_buyback {
                return None;
            }
            let best_bid = world.quote(sku, None).ok()?.best_bid_cents.unwrap_or(0);
            (best_bid < ask).then(|| (sku.clone(), ask))
        })
        .expect("SKU with buyback raised by reserve release and resting ask");
    let actor = "bot_prediction_asker";
    engine::economy::ensure_funded_venue_seed_account(&mut world, actor, T0)
        .expect("seed automated actor");
    world
        .mint_stack(actor, &sku, 1, 100, "test_prediction_ask", None, None)
        .expect("mint seller stack");
    let placed = world
        .place_order(
            actor,
            &OrderRequest {
                kind: "limit".to_string(),
                side: "sell".to_string(),
                sku: sku.clone(),
                price_cents: Some(ask),
                qty: 1,
                ..OrderRequest::default()
            },
            world.world_time_ms,
        )
        .expect("place automated ask");
    assert!(placed.trades.is_empty(), "fixture ask must rest");
    let order_id = placed.order.id;
    let before = engine::invariants::check_world(
        &world,
        &engine::invariants::InvariantScope::explicit([sku.clone()]),
    );
    assert!(
        before.passed(),
        "pre-settlement fixture must be clean: {:?}",
        before.first_failure()
    );
    world.on_predictions_tick(resolve_time);
    assert!(
        world
            .market
            .orders
            .get(&order_id)
            .is_some_and(|order| !order.status.is_open()),
        "prediction settlement reserve release must cancel stale automated ask"
    );
    let after = engine::invariants::check_world(
        &world,
        &engine::invariants::InvariantScope::explicit([sku]),
    );
    assert!(
        after.passed(),
        "post-settlement invariants must pass: {:?}",
        after.first_failure()
    );
}

#[test]
fn exchange_item_for_cash_charges_commission_on_partner_topup() {
    let (mut world, alice) = setup("ItemToCash");
    world
        .mint_stack(&alice, STICKER, 1, 600, "test", None, None)
        .expect("mint");
    let give_value = partner_line_value_cents(
        &world,
        PartnerModel::TradeDesk,
        STICKER,
        None,
        1,
        PartnerItemSide::PartnerReceives,
    );
    let margin = PartnerModel::TradeDesk.margin_bps().max(0);
    let mut partner_topup = engine::valuation::mul_div_sat(give_value, 10_000, 10_000 + margin);
    let mut request = ExchangeOfferRequest {
        partner_id: "trade_desk".to_string(),
        give_stacks: vec![StackLine {
            sku: STICKER.to_string(),
            qty: 1,
        }],
        partner_topup_cents: partner_topup,
        ..ExchangeOfferRequest::default()
    };
    let mut preview = world
        .preview_exchange_offer(&alice, &request)
        .expect("preview");
    while preview.decision != PartnerDecision::Accept && partner_topup > 0 {
        partner_topup -= 1;
        request.partner_topup_cents = partner_topup;
        preview = world
            .preview_exchange_offer(&alice, &request)
            .expect("preview");
    }
    assert_eq!(preview.decision, PartnerDecision::Accept);
    let expected_commission = engine::valuation::mul_div_sat(partner_topup, 300, 10_000);
    assert!(expected_commission > 0);
    assert_eq!(preview.commission_cents, expected_commission);
    let balance_before = world.profile(&alice).expect("profile").balances.vault_cents;
    let fees_before = world.vault.house.treasury.fees_cents;
    let offer = world
        .create_exchange_offer(&alice, &request, T0)
        .expect("item to cash offer");
    assert_eq!(offer.status, engine::exchange::OfferStatus::Accepted);
    let settlement = offer.settlement.expect("settlement");
    assert_eq!(settlement.commission_cents, expected_commission);
    assert_eq!(
        world.profile(&alice).expect("profile").balances.vault_cents,
        balance_before + partner_topup - expected_commission
    );
    assert_eq!(
        world.vault.house.treasury.fees_cents,
        fees_before + expected_commission
    );
    assert!(partner_topup - expected_commission < give_value);
}
