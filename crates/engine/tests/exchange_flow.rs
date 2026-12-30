//! Task 7 Exchange engine tests: partner abstraction, offer builder,
//! commission, top-ups, counter/decline/cancel/expiry, cost basis, tape prints
//! and no negative balances.

#![allow(clippy::too_many_lines, clippy::similar_names)]

mod common;

use domain::enums::{Difficulty, LockScope, Venue, Wallet};
use engine::WorldError;
use engine::exchange::{
    ExchangeOfferRequest, PartnerDecision, PartnerItemSide, PartnerModel, PartnerRef, StackLine,
    partner_line_value_cents, resolve_partner,
};
use engine::tape::TapeFilter;
use engine::world::World;

const T0: i64 = 1_700_006_400_000;

fn setup(name: &str) -> (World, String) {
    let (mut world, _) = common::market_world(T0);
    let id = world
        .create_profile(name, Difficulty::Casual, None, T0)
        .expect("profile")
        .id;
    (world, id)
}

fn trade_desk(world: &World, viewer: &str) -> PartnerRef {
    resolve_partner(world, "trade_desk", Some(viewer)).expect("partner")
}

fn desk_stack(world: &World, partner: &PartnerRef) -> (String, u64) {
    let inventory = engine::exchange::partner_inventory(world, partner);
    let item = inventory
        .iter()
        .find(|item| item.kind == "stack" && item.qty > 0)
        .expect("trade desk stack");
    (item.sku.clone(), item.qty)
}

#[test]
fn trade_desk_offer_preview_settles_with_commission_basis_and_tape() {
    let (mut world, alice) = setup("Alice");
    let partner = trade_desk(&world, &alice);
    let (sku, _qty) = desk_stack(&world, &partner);
    let unit_value = partner_line_value_cents(
        &world,
        PartnerModel::TradeDesk,
        &sku,
        None,
        1,
        PartnerItemSide::PartnerGives,
    );
    let margin = partner.model.margin_bps();
    let required_topup = engine::valuation::mul_div_sat(unit_value, 10_000 + margin, 10_000);
    let request = ExchangeOfferRequest {
        partner_id: "trade_desk".to_string(),
        receive_stacks: vec![StackLine {
            sku: sku.clone(),
            qty: 1,
        }],
        profile_topup_cents: required_topup,
        ..ExchangeOfferRequest::default()
    };
    let preview = world
        .preview_exchange_offer(&alice, &request)
        .expect("preview");
    assert_eq!(preview.decision, engine::exchange::PartnerDecision::Accept);
    let commission = engine::valuation::mul_div_sat(unit_value, 300, 10_000);
    assert_eq!(preview.commission_bps, 300);
    assert_eq!(preview.commission_cents, commission);
    let balance_before = world.profile(&alice).expect("profile").balances;
    let desk_cash_before = world.venue_balance("vault_trade_desk", Wallet::Vault);

    let offer = world
        .create_exchange_offer(&alice, &request, T0)
        .expect("offer");
    assert_eq!(offer.status, engine::exchange::OfferStatus::Accepted);
    let settlement = offer.settlement.clone().expect("settlement");
    assert_eq!(settlement.commission_cents, commission);
    assert_eq!(settlement.given_value_cents, 0);
    assert_eq!(settlement.profile_topup_cents, required_topup);
    assert_eq!(
        settlement.received_cost_basis_cents,
        required_topup + commission
    );
    let balance_after = world.profile(&alice).expect("profile").balances;
    assert_eq!(
        balance_after.vault_cents,
        balance_before.vault_cents - required_topup - commission
    );
    assert!(balance_after.market_cents >= 0 && balance_after.vault_cents >= 0);
    assert_eq!(
        world.venue_balance("vault_trade_desk", Wallet::Vault),
        desk_cash_before + required_topup
    );
    // Buyer received the stack with a 30m purchase lock and full cost basis.
    let stack = world
        .owned_stacks(&alice)
        .into_iter()
        .find(|stack| stack.sku == sku)
        .expect("received stack");
    assert_eq!(stack.qty, 1);
    assert_eq!(stack.cost_basis_total_cents, required_topup + commission);
    assert!(stack.unlock_at_ms.unwrap_or(0) > world.world_time_ms);
    assert_eq!(stack.lock_kind, Some(domain::enums::LockKind::Purchase));
    // Exactly one Exchange tape print at partner valuation.
    let tape = world.tape_query(&TapeFilter {
        venue: Some(Venue::Exchange),
        ..TapeFilter::default()
    });
    assert_eq!(tape.total, 1);
    let print = &tape.items[0];
    assert_eq!(print.sku, sku);
    assert_eq!(print.qty, 1);
    assert_eq!(print.gross_cents, unit_value);
    assert_eq!(print.buyer_id, alice);
    assert_eq!(print.seller_id, "vault_trade_desk");
    assert_eq!(print.venue, Venue::Exchange);
    assert_eq!(settlement.tape_ids, vec![print.id]);
    assert!(world.mib.pending.iter().any(|signal| matches!(
        signal,
        engine::mib::MibSignal::TapePrint {
            venue: Venue::Exchange,
            ..
        }
    )));
}

#[test]
fn exchange_gives_items_realized_pnl_and_received_basis() {
    let (mut world, alice) = setup("Alice");
    let partner = trade_desk(&world, &alice);
    let (receive_sku, _) = desk_stack(&world, &partner);
    let give_sku = receive_sku.clone();
    world
        .mint_stack(&alice, &give_sku, 2, 200, "test", None, None)
        .expect("mint");
    // Give one stack unit (basis 100) for one received unit + topup.
    let give_value = partner_line_value_cents(
        &world,
        PartnerModel::TradeDesk,
        &give_sku,
        None,
        1,
        PartnerItemSide::PartnerReceives,
    );
    let receive_value = partner_line_value_cents(
        &world,
        PartnerModel::TradeDesk,
        &receive_sku,
        None,
        1,
        PartnerItemSide::PartnerGives,
    );
    let required = engine::valuation::mul_div_sat(receive_value, 10_100, 10_000);
    let topup = required.saturating_sub(give_value).max(0);
    let request = ExchangeOfferRequest {
        partner_id: "trade_desk".to_string(),
        give_stacks: vec![StackLine {
            sku: give_sku.clone(),
            qty: 1,
        }],
        receive_stacks: vec![StackLine {
            sku: receive_sku.clone(),
            qty: 1,
        }],
        profile_topup_cents: topup,
        partner_topup_cents: 0,
        ..ExchangeOfferRequest::default()
    };
    let offer = world
        .create_exchange_offer(&alice, &request, T0)
        .expect("offer");
    assert_eq!(offer.status, engine::exchange::OfferStatus::Accepted);
    let settlement = offer.settlement.expect("settlement");
    assert_eq!(settlement.given_value_cents, give_value);
    assert_eq!(settlement.realized_pnl_cents, give_value - 100);
    let total_cost = give_value + topup + settlement.commission_cents;
    assert_eq!(settlement.received_cost_basis_cents, total_cost);
    let stack = world
        .owned_stacks(&alice)
        .into_iter()
        .find(|stack| stack.sku == receive_sku && stack.cost_basis_total_cents == total_cost)
        .expect("received stack basis");
    assert!(stack.unlock_at_ms.is_some());
    assert_eq!(stack.lock_scope, LockScope::Market);
    assert_eq!(stack.lock_kind, Some(domain::enums::LockKind::Purchase));
    let partner = trade_desk(&world, &alice);
    let partner_received = world
        .inventory
        .stacks
        .values()
        .find(|stack| {
            stack.owner_id == partner.actor_id
                && stack.sku == give_sku
                && stack.source == "exchange"
        })
        .expect("partner received exchange stack");
    assert_eq!(partner_received.lock_scope, LockScope::Market);
    assert_eq!(
        partner_received.lock_kind,
        Some(domain::enums::LockKind::Purchase)
    );
    // Two item legs printed (give and receive) on Exchange.
    let tape = world.tape_query(&TapeFilter {
        venue: Some(Venue::Exchange),
        ..TapeFilter::default()
    });
    assert_eq!(tape.total, 2);
    assert_eq!(
        tape.items
            .iter()
            .map(|entry| entry.gross_cents)
            .sum::<i64>(),
        give_value + receive_value
    );
}

#[test]
fn offer_counter_accept_cancel_decline_expiry_and_no_negative_balances() {
    let (mut world, alice) = setup("Alice");
    let partner = trade_desk(&world, &alice);
    let (sku, _) = desk_stack(&world, &partner);
    let receive_value = partner_line_value_cents(
        &world,
        PartnerModel::TradeDesk,
        &sku,
        None,
        1,
        PartnerItemSide::PartnerGives,
    );
    let required = engine::valuation::mul_div_sat(receive_value, 10_100, 10_000);
    // Wide gap: counter window is 25%, so half the required is declined.
    let poor = ExchangeOfferRequest {
        partner_id: "trade_desk".to_string(),
        receive_stacks: vec![StackLine {
            sku: sku.clone(),
            qty: 1,
        }],
        profile_topup_cents: required / 2,
        ..ExchangeOfferRequest::default()
    };
    let declined = world
        .create_exchange_offer(&alice, &poor, T0)
        .expect("declined offer");
    assert_eq!(declined.status, engine::exchange::OfferStatus::Declined);
    assert!(declined.decline_reason.is_some());
    assert!(declined.settlement.is_none());

    // Close gap: partner counters with the exact extra top-up.
    let close = ExchangeOfferRequest {
        profile_topup_cents: required - required / 10,
        ..poor.clone()
    };
    let countered = world
        .create_exchange_offer(&alice, &close, T0)
        .expect("countered");
    assert_eq!(countered.status, engine::exchange::OfferStatus::Countered);
    let counter_topup = countered
        .counter_profile_topup_cents
        .expect("counter topup");
    assert!(counter_topup > close.profile_topup_cents);
    // Cancel countered offer (no settlement, no balance movement).
    let balance_before = world.profile(&alice).expect("profile").balances.vault_cents;
    let cancelled = world
        .cancel_exchange_offer(&alice, &countered.id)
        .expect("cancel");
    assert_eq!(cancelled.status, engine::exchange::OfferStatus::Cancelled);
    assert_eq!(
        world.profile(&alice).expect("profile").balances.vault_cents,
        balance_before
    );

    // Counter and accept settles at counter terms.
    let countered = world
        .create_exchange_offer(&alice, &close, T0)
        .expect("countered 2");
    let accepted = world
        .accept_exchange_offer(&alice, &countered.id, T0)
        .expect("accept countered");
    assert_eq!(accepted.status, engine::exchange::OfferStatus::Accepted);
    let settlement = accepted.settlement.expect("settlement");
    assert_eq!(settlement.profile_topup_cents, counter_topup);

    // Insufficient funds rejected atomically.
    let huge = ExchangeOfferRequest {
        partner_id: "trade_desk".to_string(),
        receive_stacks: vec![StackLine { sku, qty: 1 }],
        profile_topup_cents: 999_999_999,
        ..ExchangeOfferRequest::default()
    };
    let err = world
        .create_exchange_offer(&alice, &huge, T0)
        .expect_err("insufficient funds");
    assert!(matches!(err, WorldError::InsufficientFunds { .. }));

    // Incoming partner offer stays pending in the inbox and expires after 12h.
    let incoming_request = ExchangeOfferRequest {
        partner_id: "contact_mara_voss".to_string(),
        receive_stacks: vec![StackLine {
            sku: "x".into(),
            qty: 1,
        }],
        ..ExchangeOfferRequest::default()
    };
    // Use a real SKU/partner inventory item for Mara.
    let mara = resolve_partner(&world, "contact_mara_voss", Some(&alice)).expect("mara");
    let inventory = engine::exchange::partner_inventory(&world, &mara);
    let Some(item) = inventory.iter().find(|item| item.kind == "stack") else {
        return;
    };
    let incoming_request = ExchangeOfferRequest {
        receive_stacks: vec![StackLine {
            sku: item.sku.clone(),
            qty: 1,
        }],
        ..incoming_request
    };
    let incoming = world
        .create_incoming_exchange_offer(&alice, &incoming_request, T0)
        .expect("incoming");
    assert_eq!(incoming.status, engine::exchange::OfferStatus::Pending);
    let declined_incoming = world
        .decline_exchange_offer(&alice, &incoming.id, Some("not interested"))
        .expect("decline incoming");
    assert_eq!(
        declined_incoming.status,
        engine::exchange::OfferStatus::Declined
    );
    // Another incoming offer expires via tick.
    let incoming2 = world
        .create_incoming_exchange_offer(&alice, &incoming_request, T0)
        .expect("incoming2");
    world.advance_ticks(144);
    let expired = world.exchange_offer(&alice, &incoming2.id).expect("offer");
    assert_eq!(expired.status, engine::exchange::OfferStatus::Expired);
    assert!(
        world
            .profile(&alice)
            .expect("profile")
            .balances
            .market_cents
            >= 0
    );
    assert!(world.profile(&alice).expect("profile").balances.vault_cents >= 0);
}

#[test]
fn exchange_topup_only_declined_partner_topup_valued_and_net_affordability() {
    let (mut world, alice) = setup("Alice");
    let balance_before = world.profile(&alice).expect("alice").balances.vault_cents;
    let desk_cash_before = world.venue_balance("vault_trade_desk", Wallet::Vault);
    // Top-up-only offers (one side or both sides) are declined; no cash moves.
    for (profile_topup, partner_topup) in [(0, 1_000), (2_000, 1_000)] {
        let request = ExchangeOfferRequest {
            partner_id: "trade_desk".to_string(),
            profile_topup_cents: profile_topup,
            partner_topup_cents: partner_topup,
            ..ExchangeOfferRequest::default()
        };
        let preview = world
            .preview_exchange_offer(&alice, &request)
            .expect("preview");
        assert_eq!(preview.decision, PartnerDecision::Decline);
        let offer = world
            .create_exchange_offer(&alice, &request, T0)
            .expect("declined offer");
        assert_eq!(offer.status, engine::exchange::OfferStatus::Declined);
        assert!(offer.settlement.is_none());
    }
    assert_eq!(
        world.profile(&alice).expect("alice").balances.vault_cents,
        balance_before
    );
    assert_eq!(
        world.venue_balance("vault_trade_desk", Wallet::Vault),
        desk_cash_before
    );

    // Find a stackable SKU Alice can give, and value it with the desk model.
    let give_sku = world
        .catalog
        .skus
        .keys()
        .find(|sku| world.catalog.sku(sku).is_some_and(|meta| meta.stackable))
        .expect("stackable sku")
        .clone();
    world
        .mint_stack(&alice, &give_sku, 3, 300, "test", None, None)
        .expect("mint");
    let give_value = partner_line_value_cents(
        &world,
        PartnerModel::TradeDesk,
        &give_sku,
        None,
        1,
        PartnerItemSide::PartnerReceives,
    );
    // Partner top-up is part of partner's outflow: paying 2x the item value
    // must decline instead of being accepted as free cash.
    let too_high = ExchangeOfferRequest {
        partner_id: "trade_desk".to_string(),
        give_stacks: vec![StackLine {
            sku: give_sku.clone(),
            qty: 1,
        }],
        partner_topup_cents: give_value * 2,
        ..ExchangeOfferRequest::default()
    };
    let preview = world
        .preview_exchange_offer(&alice, &too_high)
        .expect("preview high");
    assert_eq!(preview.decision, PartnerDecision::Decline);
    // Paying 90% of item value leaves the desk a margin: accepted.
    let partner_topup = give_value * 90 / 100;
    let fair = ExchangeOfferRequest {
        partner_id: "trade_desk".to_string(),
        give_stacks: vec![StackLine {
            sku: give_sku.clone(),
            qty: 1,
        }],
        partner_topup_cents: partner_topup,
        ..ExchangeOfferRequest::default()
    };
    let preview = world
        .preview_exchange_offer(&alice, &fair)
        .expect("preview fair");
    assert_eq!(preview.decision, PartnerDecision::Accept);
    let expected_commission = engine::valuation::mul_div_sat(partner_topup, 300, 10_000);
    assert!(expected_commission > 0);
    assert_eq!(
        preview.commission_cents, expected_commission,
        "Exchange commission must include partner cash top-up"
    );
    let profile_before = world.profile(&alice).expect("alice").balances.vault_cents;
    let partner_before = world.venue_balance("vault_trade_desk", Wallet::Vault);
    let offer = world
        .create_exchange_offer(&alice, &fair, T0)
        .expect("fair offer");
    assert_eq!(offer.status, engine::exchange::OfferStatus::Accepted);
    assert_eq!(
        world.profile(&alice).expect("alice").balances.vault_cents,
        profile_before + partner_topup - expected_commission
    );
    assert_eq!(
        world.venue_balance("vault_trade_desk", Wallet::Vault),
        partner_before - partner_topup
    );

    // Net affordability: incoming partner top-up is credited before profile
    // debits, so a profile with zero Vault Balance can still accept a valid
    // items + top-up exchange where the incoming top-up covers top-up + fee.
    let (desk_sku, _) = desk_stack(&world, &trade_desk(&world, &alice));
    let receive_value = partner_line_value_cents(
        &world,
        PartnerModel::TradeDesk,
        &desk_sku,
        None,
        1,
        PartnerItemSide::PartnerGives,
    );
    let profile_topup = 1_000i64;
    // Commission now includes partner-given items + partner cash top-up; size
    // the incoming top-up so profile top-up + commission still leaves +100.
    let mut incoming_topup =
        profile_topup + engine::valuation::mul_div_sat(receive_value, 300, 10_000) + 100;
    for _ in 0..8 {
        let total_commission =
            engine::valuation::mul_div_sat(receive_value + incoming_topup, 300, 10_000);
        let needed = profile_topup + total_commission + 100;
        if needed == incoming_topup {
            break;
        }
        incoming_topup = needed;
    }
    let commission = engine::valuation::mul_div_sat(receive_value + incoming_topup, 300, 10_000);
    assert_eq!(profile_topup + commission + 100, incoming_topup);
    let margin_required =
        engine::valuation::mul_div_sat(receive_value + incoming_topup, 10_100, 10_000);
    let mut qty = 1u64;
    let give_unit_value = partner_line_value_cents(
        &world,
        PartnerModel::TradeDesk,
        &give_sku,
        None,
        1,
        PartnerItemSide::PartnerReceives,
    );
    while give_unit_value.saturating_mul(i64::try_from(qty).unwrap_or(i64::MAX)) + profile_topup
        < margin_required
    {
        qty += 1;
        assert!(qty < 10_000, "could not construct affordable trade");
    }
    world
        .mint_stack(&alice, &give_sku, qty, 100, "test", None, None)
        .expect("mint give");
    // Drain Alice's Vault Balance to zero (no external help needed).
    world
        .profile_mut(&alice)
        .expect("alice")
        .balances
        .vault_cents = 0;
    let net_request = ExchangeOfferRequest {
        partner_id: "trade_desk".to_string(),
        give_stacks: vec![StackLine {
            sku: give_sku.clone(),
            qty,
        }],
        receive_stacks: vec![StackLine {
            sku: desk_sku.clone(),
            qty: 1,
        }],
        profile_topup_cents: profile_topup,
        partner_topup_cents: incoming_topup,
        ..ExchangeOfferRequest::default()
    };
    let preview = world
        .preview_exchange_offer(&alice, &net_request)
        .expect("net preview");
    assert_eq!(preview.decision, PartnerDecision::Accept);
    assert_eq!(preview.profile_required_vault_cents, 0);
    assert!(preview.profile_can_afford);
    let settled = world
        .create_exchange_offer(&alice, &net_request, T0)
        .expect("net settle");
    assert_eq!(settled.status, engine::exchange::OfferStatus::Accepted);
    assert_eq!(
        world.profile(&alice).expect("alice").balances.vault_cents,
        100
    );
    assert_eq!(
        settled.settlement.expect("settlement").commission_cents,
        commission
    );
}

#[test]
fn exchange_settlement_is_atomic_on_late_print_failure() {
    let (mut world, alice) = setup("Alice");
    let partner = trade_desk(&world, &alice);
    let (sku, _) = desk_stack(&world, &partner);
    let unit_value = partner_line_value_cents(
        &world,
        PartnerModel::TradeDesk,
        &sku,
        None,
        1,
        PartnerItemSide::PartnerGives,
    );
    let topup = engine::valuation::mul_div_sat(unit_value, 10_100, 10_000);
    let request = ExchangeOfferRequest {
        partner_id: "trade_desk".to_string(),
        receive_stacks: vec![StackLine {
            sku: sku.clone(),
            qty: 1,
        }],
        profile_topup_cents: topup,
        ..ExchangeOfferRequest::default()
    };
    // Corrupt market seeds so the final tape print fails after cash/item
    // mutations would otherwise have happened.
    world.market.seeds.remove(&sku);
    let profile_before = world.profile(&alice).expect("alice").balances;
    let desk_before = world.venue_balance("vault_trade_desk", Wallet::Vault);
    let alice_stacks_before = world
        .owned_stacks(&alice)
        .iter()
        .map(|stack| (stack.id.clone(), stack.sku.clone(), stack.qty))
        .collect::<Vec<_>>();
    let desk_stack_units_before = world.available_units("vault_trade_desk", &sku, true);
    let tape_before = world.tape.entries.len();
    let err = world
        .create_exchange_offer(&alice, &request, T0)
        .expect_err("late failure");
    assert!(matches!(err, WorldError::InvalidSku(_)));
    assert_eq!(
        world.profile(&alice).expect("alice").balances,
        profile_before
    );
    assert_eq!(
        world.venue_balance("vault_trade_desk", Wallet::Vault),
        desk_before
    );
    assert_eq!(
        world
            .owned_stacks(&alice)
            .iter()
            .map(|stack| (stack.id.clone(), stack.sku.clone(), stack.qty))
            .collect::<Vec<_>>(),
        alice_stacks_before
    );
    assert_eq!(
        world.available_units("vault_trade_desk", &sku, true),
        desk_stack_units_before
    );
    assert_eq!(world.tape.entries.len(), tape_before);
    assert!(world.exchange.offers.is_empty());
}

#[test]
fn partner_listing_seeds_bot_sniper_consistently() {
    let (world, alice) = setup("Alice");
    let partners = engine::exchange::list_partners(&world, Some(&alice));
    let sniper = partners
        .iter()
        .find(|partner| partner.partner.id == "bot_sniper")
        .expect("bot_sniper listed");
    assert_eq!(sniper.partner.model, PartnerModel::Sniper);
    assert!(sniper.inventory_positions > 0);
    assert!(sniper.vault_balance_cents > 0);
}
