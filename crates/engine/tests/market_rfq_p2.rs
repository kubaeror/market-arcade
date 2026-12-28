//! Task T39: config-gated RFQ/dark pool escrow/conservation/non-disclosure,
//! deterministic bounded SOR and bounded order-book stream deltas.
#![allow(clippy::items_after_statements, clippy::too_many_lines)]

mod common;

use domain::enums::{Difficulty, Venue, Wallet};
use engine::WorldError;
use engine::economy::{
    ExternalFundingKind, fund_external_contribution, money_supply, open_venue_account,
};
use engine::market::requests::OrderRequest;
use engine::market::rfq::{
    MAX_RFQ_QUOTES, MAX_RFQ_REQUESTS, MAX_RFQ_TRADES, RfqQuoteInput, RfqRequestInput,
};
use engine::market::sor::SorRequest;
use engine::market::state::OrderSide;
use engine::market::stream::{BookStreamLevel, MAX_BOOK_STREAM_LEVELS};
use engine::world::World;

const T0: i64 = 1_700_006_400_000;
const STACK: &str = "sticker-34_stack";

fn profile(world: &mut World, name: &str, difficulty: Difficulty) -> String {
    world
        .create_profile(name, difficulty, None, T0)
        .expect("profile")
        .id
}

fn limit(side: &str, sku: &str, price: i64, qty: i64) -> OrderRequest {
    OrderRequest {
        kind: "limit".into(),
        side: side.into(),
        sku: sku.into(),
        price_cents: Some(price),
        qty,
        ..OrderRequest::default()
    }
}

fn enable_rfq(world: &mut World) {
    let cfg = &mut world.rules.simulation.rfq;
    cfg.enabled = true;
    cfg.max_open_requests_per_agent = 5;
    cfg.request_ttl_ticks = 12;
    cfg.min_quote_size_units = 1;
    cfg.max_quote_size_units = 100;
    cfg.max_quotes_per_request = 3;
    cfg.price_improvement_cap_bps = 500;
    cfg.exposure_cap_cents = 1_000_000;
}

fn set_reference(world: &mut World, sku: &str, reference: i64) {
    let state = world.market.ensure_state(sku).expect("state");
    state.seed_price_cents = reference;
    state.reference_price_cents = reference;
    state.reference_anchor_cents = reference;
    state.fvm_cents = reference;
    state.fvm_tick_start_cents = reference;
}

fn total_stack_units(world: &World, owner: &str, sku: &str) -> u64 {
    world
        .inventory
        .stacks
        .values()
        .filter(|stack| stack.owner_id == owner && stack.sku == sku)
        .map(|stack| stack.qty)
        .sum()
}

#[test]
fn rfq_disabled_rejects_and_leaves_no_state_or_snapshot_delta() {
    let (mut world, _) = common::market_world(T0);
    let alice = profile(&mut world, "Alice", Difficulty::Casual);
    let snapshot_before = world.to_snapshot_value().expect("snapshot");
    assert!(snapshot_before.get("rfq").is_none());
    let err = world
        .create_rfq_request(
            &alice,
            &RfqRequestInput {
                sku: STACK.into(),
                side: "buy".into(),
                qty: 1,
                price_cents: Some(1000),
                client_request_id: None,
            },
            T0,
        )
        .unwrap_err();
    assert!(matches!(err, WorldError::RfqDisabled), "{err:?}");
    let err = world.rfq_view(&alice, T0).unwrap_err();
    assert!(matches!(err, WorldError::RfqDisabled), "{err:?}");
    let snapshot_after = world.to_snapshot_value().expect("snapshot");
    assert_eq!(snapshot_after.get("rfq"), None);
    assert_eq!(snapshot_before, snapshot_after);
    assert!(world.rfq.is_empty());
}

#[test]
fn rfq_request_quote_accept_conserves_escrow_supply_and_attribution() {
    let (mut world, _) = common::market_world(T0);
    enable_rfq(&mut world);
    set_reference(&mut world, STACK, 1000);
    let alice = profile(&mut world, "Alice", Difficulty::Casual);
    let bob = profile(&mut world, "Bob", Difficulty::Casual);
    let carol = profile(&mut world, "Carol", Difficulty::Casual);
    world
        .mint_stack(&bob, STACK, 10, 0, "test", None, None)
        .expect("mint");

    // Idempotent request creation.
    let request_input = RfqRequestInput {
        sku: STACK.into(),
        side: "buy".into(),
        qty: 2,
        price_cents: Some(1100),
        client_request_id: Some("req-1".into()),
    };
    let request = world
        .create_rfq_request(&alice, &request_input, T0)
        .expect("request");
    assert_eq!(request.status, "open");
    assert_eq!(request.side, OrderSide::Buy);
    assert_eq!(request.quote_count, 0);
    let replay = world
        .create_rfq_request(&alice, &request_input, T0)
        .expect("idempotent replay");
    assert_eq!(replay.id, request.id);
    assert_eq!(world.rfq.requests.len(), 1);

    // Caps: self-trade forbidden, price band / limit enforced.
    let self_err = world
        .submit_rfq_quote(
            &alice,
            &request.id,
            &RfqQuoteInput {
                price_cents: Some(1000),
                qty: Some(2),
                client_quote_id: None,
            },
            T0,
        )
        .unwrap_err();
    assert!(matches!(self_err, WorldError::RfqRuleViolation(_)));
    let bad_price = world
        .submit_rfq_quote(
            &bob,
            &request.id,
            &RfqQuoteInput {
                price_cents: Some(1200),
                qty: Some(2),
                client_quote_id: None,
            },
            T0,
        )
        .unwrap_err();
    assert!(matches!(bad_price, WorldError::RfqRuleViolation(_)));
    let bad_qty = world
        .submit_rfq_quote(
            &bob,
            &request.id,
            &RfqQuoteInput {
                price_cents: Some(1000),
                qty: Some(1),
                client_quote_id: None,
            },
            T0,
        )
        .unwrap_err();
    assert!(matches!(bad_qty, WorldError::RfqRuleViolation(_)));

    // Bob (provider) submits a dark sell quote at 1,000, escrowing 2 units.
    let quote = world
        .submit_rfq_quote(
            &bob,
            &request.id,
            &RfqQuoteInput {
                price_cents: Some(1000),
                qty: Some(2),
                client_quote_id: Some("q-1".into()),
            },
            T0,
        )
        .expect("quote");
    assert_eq!(quote.side, OrderSide::Sell);
    assert_eq!(quote.escrow_units, 2);
    assert_eq!(total_stack_units(&world, &bob, STACK), 8);
    let quote_replay = world
        .submit_rfq_quote(
            &bob,
            &request.id,
            &RfqQuoteInput {
                price_cents: Some(1000),
                qty: Some(2),
                client_quote_id: Some("q-1".into()),
            },
            T0,
        )
        .expect("idempotent quote");
    assert_eq!(quote_replay.id, quote.id);
    assert_eq!(world.rfq.quotes.len(), 1);
    engine::invariants::assert_world_sampled(&world).expect("open rfq invariants");

    // Dark non-disclosure: other accounts cannot see quote price/provider;
    // public book and tape remain unchanged.
    let carol_view = world.rfq_view(&carol, T0).expect("view");
    assert!(carol_view.quotes.is_empty());
    let request_row = carol_view
        .requests
        .iter()
        .find(|row| row.id == request.id)
        .expect("open request visible");
    assert_eq!(request_row.quote_count, 0);
    let serialized = serde_json::to_string(&carol_view).expect("serialize");
    assert!(!serialized.contains("Bob"));
    assert!(!serialized.contains(&quote.id));
    assert!(!serialized.contains("\"price_cents\":1000"));
    let alice_view = world.rfq_view(&alice, T0).expect("view");
    assert_eq!(alice_view.quotes.len(), 1);
    assert_eq!(alice_view.requests[0].quote_count, 1);
    let bob_view = world.rfq_view(&bob, T0).expect("view");
    assert_eq!(bob_view.quotes.len(), 1);
    assert!(world.order_book(STACK, None, 20).unwrap().asks.is_empty());
    assert!(world.order_book(STACK, None, 20).unwrap().bids.is_empty());
    assert!(world.tape.entries.is_empty());

    // Accept the quote: atomic settlement, tape/receipt attribution.
    let alice_before = world.profile(&alice).unwrap().balances.market_cents;
    let bob_before = world.profile(&bob).unwrap().balances.market_cents;
    let house_before =
        world.venue_balance(engine::vault::state::HOUSE_TREASURY_ACTOR, Wallet::Vault);
    let outcome = world
        .accept_rfq_quote(&alice, &quote.id, T0)
        .expect("accept");
    assert_eq!(outcome.trade.id, "rfqt_000001");
    assert_eq!(outcome.trade.gross_cents, 2000);
    assert_eq!(outcome.trade.buyer_label, "Alice");
    assert_eq!(outcome.trade.seller_label, "Bob");
    assert_eq!(outcome.trade.attribution, "otc_tape_rfq_receipt");
    assert_eq!(outcome.fill.seller_fee_cents, 60);
    assert_eq!(outcome.fill.buyer_fee_cents, 0);
    assert_eq!(
        outcome.fill.tape_id, outcome.trade.tape_id,
        "receipt links tape print"
    );
    // Conservation: Alice pays 2,000; Bob receives 2,000-60; house earns 60.
    assert_eq!(
        world.profile(&alice).unwrap().balances.market_cents,
        alice_before - 2000
    );
    assert_eq!(
        world.profile(&bob).unwrap().balances.market_cents,
        bob_before + 2000 - 60
    );
    let house_after =
        world.venue_balance(engine::vault::state::HOUSE_TREASURY_ACTOR, Wallet::Vault);
    assert_eq!(house_after - house_before, 60);
    assert_eq!(total_stack_units(&world, &bob, STACK), 8);
    assert_eq!(total_stack_units(&world, &alice, STACK), 2);
    assert_eq!(world.profile(&bob).unwrap().escrow.market_cents, 0);
    // Executed tape print attributed to OTC venue with RFQ related ids.
    let tape = world
        .tape
        .entries
        .iter()
        .find(|entry| entry.id == outcome.trade.tape_id)
        .expect("tape print");
    assert_eq!(tape.venue, Venue::Otc);
    assert!(
        tape.related_ids
            .iter()
            .any(|id| id.starts_with("rfq_trade:"))
    );
    assert!(
        tape.related_ids
            .iter()
            .any(|id| id.starts_with("rfq_request:"))
    );
    assert!(
        tape.related_ids
            .iter()
            .any(|id| id.starts_with("rfq_quote:"))
    );
    // Request/quote terminal; double accept rejected; ledger/invariants green.
    assert_eq!(world.rfq.requests[&request.id].status, "filled");
    assert_eq!(world.rfq.quotes[&quote.id].status, "executed");
    let again = world.accept_rfq_quote(&alice, &quote.id, T0).unwrap_err();
    assert!(matches!(again, WorldError::RfqNotOpen));
    world.validate_supply_ledger().expect("supply ledger");
    engine::invariants::assert_world_sampled(&world).expect("settled rfq invariants");
    // Executed receipts visible to both participants only.
    let alice_view = world.rfq_view(&alice, T0).expect("view");
    assert_eq!(alice_view.trades.len(), 1);
    let carol_view = world.rfq_view(&carol, T0).expect("view");
    assert!(carol_view.trades.is_empty());
}

#[test]
fn rfq_provider_buy_cash_escrow_settles_seller_leg_and_conserves() {
    let (mut world, _) = common::market_world(T0);
    enable_rfq(&mut world);
    set_reference(&mut world, STACK, 1000);
    let seller = profile(&mut world, "Seller", Difficulty::Casual);
    let buyer = profile(&mut world, "Buyer", Difficulty::Casual);
    world
        .mint_stack(&seller, STACK, 5, 0, "test", None, None)
        .expect("mint");
    let request = world
        .create_rfq_request(
            &seller,
            &RfqRequestInput {
                sku: STACK.into(),
                side: "sell".into(),
                qty: 2,
                price_cents: Some(900),
                client_request_id: None,
            },
            T0,
        )
        .expect("sell request");
    let buyer_before = world.profile(&buyer).unwrap().balances.market_cents;
    let quote = world
        .submit_rfq_quote(
            &buyer,
            &request.id,
            &RfqQuoteInput {
                price_cents: Some(950),
                qty: Some(2),
                client_quote_id: None,
            },
            T0,
        )
        .expect("buy quote");
    assert_eq!(quote.side, OrderSide::Buy);
    assert_eq!(quote.escrow_cash_cents, 1900);
    assert_eq!(
        world.profile(&buyer).unwrap().balances.market_cents,
        buyer_before - 1900
    );
    assert_eq!(world.profile(&buyer).unwrap().escrow.market_cents, 1900);
    let seller_before = world.profile(&seller).unwrap().balances.market_cents;
    let house_before =
        world.venue_balance(engine::vault::state::HOUSE_TREASURY_ACTOR, Wallet::Vault);
    let outcome = world
        .accept_rfq_quote(&seller, &quote.id, T0)
        .expect("accept");
    assert_eq!(outcome.trade.gross_cents, 1900);
    // Seller taker fee = 3% of 1,900 = 57; buyer maker fee 0 (legacy tiers).
    assert_eq!(outcome.fill.seller_fee_cents, 57);
    assert_eq!(
        world.profile(&seller).unwrap().balances.market_cents,
        seller_before + 1900 - 57
    );
    // Buyer's pre-locked cash escrow consumed; no double debit.
    assert_eq!(
        world.profile(&buyer).unwrap().balances.market_cents,
        buyer_before - 1900
    );
    assert_eq!(world.profile(&buyer).unwrap().escrow.market_cents, 0);
    let house_after =
        world.venue_balance(engine::vault::state::HOUSE_TREASURY_ACTOR, Wallet::Vault);
    assert_eq!(house_after - house_before, 57);
    assert_eq!(total_stack_units(&world, &seller, STACK), 3);
    assert_eq!(total_stack_units(&world, &buyer, STACK), 2);
    world.validate_supply_ledger().expect("supply ledger");
}

#[test]
fn rfq_cancel_expiry_and_caps_release_escrow_atomically() {
    let (mut world, _) = common::market_world(T0);
    enable_rfq(&mut world);
    set_reference(&mut world, STACK, 1000);
    let seller = profile(&mut world, "Seller", Difficulty::Casual);
    let buyer = profile(&mut world, "Buyer", Difficulty::Casual);
    let other = profile(&mut world, "Other", Difficulty::Casual);
    world
        .mint_stack(&seller, STACK, 5, 0, "test", None, None)
        .expect("mint");
    let request = world
        .create_rfq_request(
            &seller,
            &RfqRequestInput {
                sku: STACK.into(),
                side: "sell".into(),
                qty: 2,
                price_cents: Some(900),
                client_request_id: None,
            },
            T0,
        )
        .expect("request");
    // Exposure/qty caps.
    let too_big = world
        .create_rfq_request(
            &seller,
            &RfqRequestInput {
                sku: STACK.into(),
                side: "buy".into(),
                qty: 101,
                price_cents: Some(1000),
                client_request_id: None,
            },
            T0,
        )
        .unwrap_err();
    assert!(matches!(too_big, WorldError::RfqRuleViolation(_)));
    let over_exposure = world.rules.simulation.rfq.exposure_cap_cents;
    world.rules.simulation.rfq.exposure_cap_cents = 100;
    let too_pricey = world
        .create_rfq_request(
            &other,
            &RfqRequestInput {
                sku: STACK.into(),
                side: "buy".into(),
                qty: 1,
                price_cents: Some(1000),
                client_request_id: None,
            },
            T0,
        )
        .unwrap_err();
    assert!(matches!(too_pricey, WorldError::RfqRuleViolation(_)));
    world.rules.simulation.rfq.exposure_cap_cents = over_exposure;

    // Provider buy quote escrows cash; cancel quote releases it.
    let buyer_before = world.profile(&buyer).unwrap().balances.market_cents;
    let quote = world
        .submit_rfq_quote(
            &buyer,
            &request.id,
            &RfqQuoteInput {
                price_cents: Some(1000),
                qty: Some(2),
                client_quote_id: None,
            },
            T0,
        )
        .expect("quote");
    assert_eq!(
        world.profile(&buyer).unwrap().balances.market_cents,
        buyer_before - 2000
    );
    let cancelled = world
        .cancel_rfq_quote(&buyer, &quote.id, T0)
        .expect("cancel quote");
    assert_eq!(cancelled.status, "cancelled");
    assert_eq!(
        world.profile(&buyer).unwrap().balances.market_cents,
        buyer_before
    );
    assert_eq!(world.profile(&buyer).unwrap().escrow.market_cents, 0);

    // Expiry releases escrow for a fresh quote.
    let quote2 = world
        .submit_rfq_quote(
            &buyer,
            &request.id,
            &RfqQuoteInput {
                price_cents: Some(1000),
                qty: Some(2),
                client_quote_id: None,
            },
            T0,
        )
        .expect("quote2");
    let tick_ms = world.rules.tick_ms;
    let ttl_ms = i64::from(world.rules.simulation.rfq.request_ttl_ticks) * tick_ms;
    world.world_time_ms = world.world_time_ms.saturating_add(ttl_ms + 1);
    world.expire_rfq(T0);
    assert_eq!(world.rfq.requests[&request.id].status, "expired");
    assert_eq!(world.rfq.quotes[&quote2.id].status, "expired");
    assert_eq!(
        world.profile(&buyer).unwrap().balances.market_cents,
        buyer_before
    );
    assert_eq!(world.profile(&buyer).unwrap().escrow.market_cents, 0);
    assert!(world.rfq.quotes[&quote2.id].escrow.is_empty());
    world.validate_supply_ledger().expect("supply ledger");
}

#[test]
fn rfq_unique_instance_quote_escrow_transfer_and_cancel() {
    let (mut world, _) = common::market_world(T0);
    enable_rfq(&mut world);
    const UNIQUE: &str = "skin-24736fc09703_fn_normal";
    set_reference(&mut world, UNIQUE, 1000);
    let seller = profile(&mut world, "Seller", Difficulty::Casual);
    let buyer = profile(&mut world, "Buyer", Difficulty::Casual);
    let instance_id = world
        .mint_instance(
            &seller, UNIQUE, 100_000, None, None, 10_000, "test", None, None,
        )
        .expect("mint unique");
    let request = world
        .create_rfq_request(
            &buyer,
            &RfqRequestInput {
                sku: UNIQUE.into(),
                side: "buy".into(),
                qty: 1,
                price_cents: Some(1100),
                client_request_id: None,
            },
            T0,
        )
        .expect("request");
    let quote = world
        .submit_rfq_quote(
            &seller,
            &request.id,
            &RfqQuoteInput {
                price_cents: Some(1000),
                qty: Some(1),
                client_quote_id: None,
            },
            T0,
        )
        .expect("quote");
    assert_eq!(quote.escrow_units, 1);
    let expected_marker = format!("rfq:{}", quote.id);
    assert_eq!(
        world.inventory.instances[&instance_id]
            .escrow_order_id
            .as_deref(),
        Some(expected_marker.as_str())
    );
    engine::invariants::assert_world_sampled(&world).expect("open unique quote invariants");
    let outcome = world
        .accept_rfq_quote(&buyer, &quote.id, T0)
        .expect("accept unique");
    assert_eq!(outcome.trade.gross_cents, 1000);
    assert_eq!(world.inventory.instances[&instance_id].owner_id, buyer);
    assert_eq!(
        world.inventory.instances[&instance_id].escrow_order_id,
        None
    );
    world.validate_supply_ledger().expect("supply ledger");
    engine::invariants::assert_world_sampled(&world).expect("settled unique invariants");

    // A second instance quote cancelled through its parent request releases
    // the unique escrow marker and ownership stays with the provider.
    let instance2 = world
        .mint_instance(
            &seller, UNIQUE, 100_000, None, None, 10_000, "test", None, None,
        )
        .expect("mint unique2");
    let request2 = world
        .create_rfq_request(
            &buyer,
            &RfqRequestInput {
                sku: UNIQUE.into(),
                side: "buy".into(),
                qty: 1,
                price_cents: Some(1100),
                client_request_id: None,
            },
            T0,
        )
        .expect("request2");
    let quote2 = world
        .submit_rfq_quote(
            &seller,
            &request2.id,
            &RfqQuoteInput {
                price_cents: Some(1000),
                qty: Some(1),
                client_quote_id: None,
            },
            T0,
        )
        .expect("quote2");
    assert_eq!(
        world.inventory.instances[&instance2]
            .escrow_order_id
            .as_deref(),
        Some(format!("rfq:{}", quote2.id).as_str())
    );
    let cancelled = world
        .cancel_rfq_request(&buyer, &request2.id, T0)
        .expect("cancel request");
    assert_eq!(cancelled.status, "cancelled");
    assert_eq!(world.inventory.instances[&instance2].owner_id, seller);
    assert_eq!(world.inventory.instances[&instance2].escrow_order_id, None);
    assert!(world.rfq.quotes[&quote2.id].escrow.is_empty());
    engine::invariants::assert_world_sampled(&world).expect("cancelled unique invariants");
}

#[test]
fn rfq_accept_releases_sibling_quotes_and_keeps_idempotent_replays() {
    let (mut world, _) = common::market_world(T0);
    enable_rfq(&mut world);
    set_reference(&mut world, STACK, 1000);
    let requester = profile(&mut world, "Requester", Difficulty::Casual);
    let provider_a = profile(&mut world, "Provider A", Difficulty::Casual);
    let provider_b = profile(&mut world, "Provider B", Difficulty::Casual);
    world
        .mint_stack(&provider_a, STACK, 5, 0, "test", None, None)
        .expect("mint a");
    world
        .mint_stack(&provider_b, STACK, 5, 0, "test", None, None)
        .expect("mint b");

    let request_input = RfqRequestInput {
        sku: STACK.into(),
        side: "buy".into(),
        qty: 1,
        price_cents: Some(1100),
        client_request_id: Some(" req-1 ".into()),
    };
    let request = world
        .create_rfq_request(&requester, &request_input, T0)
        .expect("request");
    // Replay survives market/cap changes and whitespace-normalized keys.
    let mut cap_changed = world.rules.simulation.rfq.clone();
    cap_changed.max_quote_size_units = 0;
    cap_changed.exposure_cap_cents = 1;
    world.rules.simulation.rfq = cap_changed;
    set_reference(&mut world, STACK, 5000);
    let request_replay = world
        .create_rfq_request(&requester, &request_input, T0)
        .expect("idempotent request replay after market/cap change");
    assert_eq!(request_replay.id, request.id);
    assert_eq!(world.rfq.requests.len(), 1);
    enable_rfq(&mut world);
    set_reference(&mut world, STACK, 1000);

    let quote_a = world
        .submit_rfq_quote(
            &provider_a,
            &request.id,
            &RfqQuoteInput {
                price_cents: Some(1000),
                qty: Some(1),
                client_quote_id: Some(" q-a ".into()),
            },
            T0,
        )
        .expect("quote a");
    let quote_b = world
        .submit_rfq_quote(
            &provider_b,
            &request.id,
            &RfqQuoteInput {
                price_cents: Some(1000),
                qty: Some(1),
                client_quote_id: Some(" q-b ".into()),
            },
            T0,
        )
        .expect("quote b");
    assert_eq!(total_stack_units(&world, &provider_b, STACK), 4);
    // Quote replay after reference move (outside band) and trimmed key.
    set_reference(&mut world, STACK, 1500);
    let quote_a_replay = world
        .submit_rfq_quote(
            &provider_a,
            &request.id,
            &RfqQuoteInput {
                price_cents: Some(1000),
                qty: Some(1),
                client_quote_id: Some("q-a".into()),
            },
            T0,
        )
        .expect("idempotent quote replay after reference move");
    assert_eq!(quote_a_replay.id, quote_a.id);
    assert_eq!(world.rfq.quotes.len(), 2);

    let outcome = world
        .accept_rfq_quote(&requester, &quote_a.id, T0)
        .expect("accept a");
    assert_eq!(outcome.trade.quote_id, quote_a.id);
    // Sibling quote escrow released and quote marked terminal.
    assert_eq!(world.rfq.quotes[&quote_b.id].status, "cancelled");
    assert!(world.rfq.quotes[&quote_b.id].escrow.is_empty());
    assert_eq!(total_stack_units(&world, &provider_b, STACK), 5);
    assert_eq!(world.profile(&provider_b).unwrap().escrow.market_cents, 0);
    engine::invariants::assert_world_sampled(&world).expect("sibling release invariants");
    world.validate_supply_ledger().expect("supply ledger");

    // Request/quote idempotent replays remain stable after the request filled.
    let request_replay = world
        .create_rfq_request(&requester, &request_input, T0)
        .expect("request replay after fill");
    assert_eq!(request_replay.id, request.id);
    assert_eq!(world.rfq.requests.len(), 1);
    let quote_replay = world
        .submit_rfq_quote(
            &provider_a,
            &request.id,
            &RfqQuoteInput {
                price_cents: Some(1000),
                qty: Some(1),
                client_quote_id: Some(" q-a ".into()),
            },
            T0,
        )
        .expect("quote replay after fill");
    assert_eq!(quote_replay.id, quote_a.id);
    assert_eq!(world.rfq.quotes.len(), 2);
}

#[test]
fn rfq_retire_purge_and_non_profile_escrow_conserve_money() {
    let (mut world, _) = common::market_world(T0);
    enable_rfq(&mut world);
    set_reference(&mut world, STACK, 1000);
    let seller = profile(&mut world, "Seller", Difficulty::Casual);
    let buyer = profile(&mut world, "Buyer", Difficulty::Casual);
    let sell_request = RfqRequestInput {
        sku: STACK.into(),
        side: "sell".into(),
        qty: 1,
        price_cents: Some(1000),
        client_request_id: None,
    };
    let request = world
        .create_rfq_request(&seller, &sell_request, T0)
        .expect("sell request");
    let quote = world
        .submit_rfq_quote(
            &buyer,
            &request.id,
            &RfqQuoteInput {
                price_cents: Some(1000),
                qty: Some(1),
                client_quote_id: None,
            },
            T0,
        )
        .expect("buy quote");
    assert_eq!(world.profile(&buyer).unwrap().escrow.market_cents, 1000);
    assert_eq!(money_supply(&world).conservation_residual_cents, 0);

    // Retiring the requester releases the provider escrow exactly once.
    world
        .retire_profile(&seller, T0 + 10)
        .expect("retire requester");
    assert_eq!(world.rfq.requests[&request.id].status, "cancelled");
    assert_eq!(world.rfq.quotes[&quote.id].status, "cancelled");
    assert!(world.rfq.quotes[&quote.id].escrow.is_empty());
    assert_eq!(world.profile(&buyer).unwrap().escrow.market_cents, 0);
    let buyer_balance = world.profile(&buyer).unwrap().balances.market_cents;
    world.world_time_ms = T0 + 100_000;
    world.expire_rfq(T0 + 100_000);
    assert_eq!(
        world.profile(&buyer).unwrap().balances.market_cents,
        buyer_balance
    );
    assert_eq!(money_supply(&world).conservation_residual_cents, 0);
    // Deleting the retired requester removes private RFQ references.
    world
        .delete_profile(&seller, T0 + 20)
        .expect("delete requester");
    assert!(!world.rfq.requests.contains_key(&request.id));
    assert!(!world.rfq.quotes.contains_key(&quote.id));
    assert_eq!(money_supply(&world).conservation_residual_cents, 0);

    // Retiring a quoting provider refunds its locked cash without a later
    // double release on expiry.
    let seller2 = profile(&mut world, "Seller Two", Difficulty::Casual);
    let provider = profile(&mut world, "Provider", Difficulty::Casual);
    let request2 = world
        .create_rfq_request(&seller2, &sell_request, T0 + 30)
        .expect("sell request 2");
    let quote2 = world
        .submit_rfq_quote(
            &provider,
            &request2.id,
            &RfqQuoteInput {
                price_cents: Some(1000),
                qty: Some(1),
                client_quote_id: None,
            },
            T0 + 30,
        )
        .expect("provider buy quote");
    let provider_balance = world.profile(&provider).unwrap().balances.market_cents;
    assert_eq!(world.profile(&provider).unwrap().escrow.market_cents, 1000);
    world
        .retire_profile(&provider, T0 + 40)
        .expect("retire provider");
    assert_eq!(world.rfq.quotes[&quote2.id].status, "cancelled");
    assert_eq!(world.profile(&provider).unwrap().escrow.market_cents, 0);
    assert_eq!(
        world.profile(&provider).unwrap().balances.market_cents,
        provider_balance + 1000
    );
    world
        .delete_profile(&provider, T0 + 50)
        .expect("delete provider");
    assert!(!world.rfq.quotes.contains_key(&quote2.id));
    assert_eq!(money_supply(&world).conservation_residual_cents, 0);

    // Non-profile RFQ provider cash escrow is counted by money supply and
    // accounted as escrow in non-profile financials.
    let provider_actor = "venue_rfq_buyer";
    open_venue_account(&mut world, provider_actor).expect("open provider account");
    fund_external_contribution(
        &mut world,
        provider_actor,
        Wallet::Market,
        5_000,
        ExternalFundingKind::EntrantCapital,
        Some("rfq test funding".to_string()),
        "rfq test funding",
        T0 + 60,
    )
    .expect("fund provider");
    let request3 = world
        .create_rfq_request(&seller2, &sell_request, T0 + 60)
        .expect("sell request 3");
    let quote3 = world
        .submit_rfq_quote(
            provider_actor,
            &request3.id,
            &RfqQuoteInput {
                price_cents: Some(1000),
                qty: Some(1),
                client_quote_id: None,
            },
            T0 + 60,
        )
        .expect("non-profile buy quote");
    assert_eq!(world.rfq.quotes[&quote3.id].escrow.cash_cents, 1000);
    assert_eq!(world.venue_balance(provider_actor, Wallet::Market), 4_000);
    let supply = money_supply(&world);
    assert_eq!(supply.conservation_residual_cents, 0);
    assert!(supply.escrow_cents >= 1000);
    world
        .cancel_rfq_quote(provider_actor, &quote3.id, T0 + 70)
        .expect("cancel non-profile quote");
    assert_eq!(world.venue_balance(provider_actor, Wallet::Market), 5_000);
    assert_eq!(money_supply(&world).conservation_residual_cents, 0);
}

#[test]
fn rfq_terminal_state_is_bounded_while_open_state_is_preserved() {
    let (mut world, _) = common::market_world(T0);
    enable_rfq(&mut world);
    set_reference(&mut world, STACK, 1000);
    world.rules.simulation.rfq.max_open_requests_per_agent = 50;
    world.rules.simulation.rfq.max_quotes_per_request = 100;
    let requester = profile(&mut world, "Requester", Difficulty::Casual);
    let provider = profile(&mut world, "Provider", Difficulty::Casual);
    world
        .mint_stack(&provider, STACK, 64, 0, "test", None, None)
        .expect("mint");

    // > MAX_RFQ_REQUESTS terminal requests prune oldest first.
    for index in 0..(MAX_RFQ_REQUESTS + 8) {
        let request = world
            .create_rfq_request(
                &requester,
                &RfqRequestInput {
                    sku: STACK.into(),
                    side: "buy".into(),
                    qty: 1,
                    price_cents: Some(1100),
                    client_request_id: Some(format!("req-{index}")),
                },
                T0,
            )
            .expect("request");
        world
            .cancel_rfq_request(&requester, &request.id, T0)
            .expect("cancel");
        assert!(world.rfq.requests.len() <= MAX_RFQ_REQUESTS);
    }

    // > MAX_RFQ_QUOTES terminal quotes prune without touching open ones.
    let request = world
        .create_rfq_request(
            &requester,
            &RfqRequestInput {
                sku: STACK.into(),
                side: "buy".into(),
                qty: 1,
                price_cents: Some(1100),
                client_request_id: Some("open-req".into()),
            },
            T0,
        )
        .expect("open request");
    for index in 0..(MAX_RFQ_QUOTES + 6) {
        let quote = world
            .submit_rfq_quote(
                &provider,
                &request.id,
                &RfqQuoteInput {
                    price_cents: Some(1000),
                    qty: Some(1),
                    client_quote_id: Some(format!("quote-{index}")),
                },
                T0,
            )
            .expect("quote");
        world
            .cancel_rfq_quote(&provider, &quote.id, T0)
            .expect("cancel quote");
        assert!(world.rfq.quotes.len() <= MAX_RFQ_QUOTES);
    }
    let open_quote = world
        .submit_rfq_quote(
            &provider,
            &request.id,
            &RfqQuoteInput {
                price_cents: Some(1000),
                qty: Some(1),
                client_quote_id: Some("open-quote".into()),
            },
            T0,
        )
        .expect("open quote");
    assert!(world.rfq.requests.contains_key(&request.id));
    assert!(world.rfq.quotes.contains_key(&open_quote.id));
    assert!(world.rfq.quotes.len() <= MAX_RFQ_QUOTES);
    assert!(world.rfq.requests.len() <= MAX_RFQ_REQUESTS);

    // Executed trades are bounded while the live open quote/request remain.
    for index in 0..(MAX_RFQ_TRADES + 4) {
        let trade_request = world
            .create_rfq_request(
                &requester,
                &RfqRequestInput {
                    sku: STACK.into(),
                    side: "buy".into(),
                    qty: 1,
                    price_cents: Some(1100),
                    client_request_id: Some(format!("trade-req-{index}")),
                },
                T0,
            )
            .expect("trade request");
        let quote = world
            .submit_rfq_quote(
                &provider,
                &trade_request.id,
                &RfqQuoteInput {
                    price_cents: Some(1000),
                    qty: Some(1),
                    client_quote_id: Some(format!("trade-quote-{index}")),
                },
                T0,
            )
            .expect("trade quote");
        world
            .accept_rfq_quote(&requester, &quote.id, T0)
            .expect("trade accept");
        assert!(world.rfq.trades.len() <= MAX_RFQ_TRADES);
    }
    assert!(world.rfq.requests.contains_key(&request.id));
    assert!(world.rfq.quotes.contains_key(&open_quote.id));
    assert_eq!(world.rfq.quotes[&open_quote.id].status, "open");
    assert!(!world.rfq.quotes[&open_quote.id].escrow.is_empty());
    engine::invariants::assert_world_sampled(&world).expect("retention invariants");
    world
        .validate_supply_ledger()
        .expect("supply ledger after retention");
}

#[test]
fn rfq_cancel_returns_view_when_just_cancelled_record_is_pruned_at_cap() {
    let (mut world, _) = common::market_world(T0);
    enable_rfq(&mut world);
    set_reference(&mut world, STACK, 1000);
    world.rules.simulation.rfq.max_open_requests_per_agent = 100;
    world.rules.simulation.rfq.max_quotes_per_request = 100;
    let requester = profile(&mut world, "Requester", Difficulty::Casual);
    let provider = profile(&mut world, "Provider", Difficulty::Casual);
    world
        .mint_stack(&provider, STACK, 70, 0, "test", None, None)
        .expect("mint");

    // Exceed both request and quote retention caps with open records: open
    // state must be preserved, so the maps stay over cap until a cancellation.
    let mut request_ids = Vec::new();
    let mut quote_ids = Vec::new();
    for index in 0..=MAX_RFQ_QUOTES {
        let request = world
            .create_rfq_request(
                &requester,
                &RfqRequestInput {
                    sku: STACK.into(),
                    side: "buy".into(),
                    qty: 1,
                    price_cents: Some(1100),
                    client_request_id: Some(format!("cap-req-{index}")),
                },
                T0,
            )
            .expect("open request beyond request cap");
        let quote = world
            .submit_rfq_quote(
                &provider,
                &request.id,
                &RfqQuoteInput {
                    price_cents: Some(1000),
                    qty: Some(1),
                    client_quote_id: Some(format!("cap-quote-{index}")),
                },
                T0,
            )
            .expect("open quote beyond quote cap");
        request_ids.push(request.id);
        quote_ids.push(quote.id);
    }
    assert_eq!(world.rfq.requests.len(), MAX_RFQ_QUOTES + 1);
    assert_eq!(world.rfq.quotes.len(), MAX_RFQ_QUOTES + 1);

    // Cancelling the oldest quote makes it the oldest terminal quote; pruning
    // evicts it, yet the cancel response still returns its cancelled view.
    let cancelled_quote = world
        .cancel_rfq_quote(&provider, &quote_ids[0], T0)
        .expect("cancel response is returned even when pruned");
    assert_eq!(cancelled_quote.id, quote_ids[0]);
    assert_eq!(cancelled_quote.status, "cancelled");
    assert_eq!(cancelled_quote.escrow_units, 0);
    assert!(!world.rfq.quotes.contains_key(&quote_ids[0]));
    assert_eq!(world.rfq.quotes.len(), MAX_RFQ_QUOTES);

    // Cancelling the oldest open request prunes it (oldest terminal record),
    // but still returns the cancelled request view.
    let cancelled_request = world
        .cancel_rfq_request(&requester, &request_ids[0], T0)
        .expect("cancel response is returned even when pruned");
    assert_eq!(cancelled_request.id, request_ids[0]);
    assert_eq!(cancelled_request.status, "cancelled");
    assert_eq!(cancelled_request.quote_count, 0);
    assert!(!world.rfq.requests.contains_key(&request_ids[0]));
    assert_eq!(
        world
            .rfq
            .requests
            .values()
            .filter(|request| request.status == "open")
            .count(),
        MAX_RFQ_QUOTES
    );
    engine::invariants::assert_world_sampled(&world).expect("cap cancel invariants");
    world
        .validate_supply_ledger()
        .expect("supply ledger after cap cancels");
}

#[test]
fn sor_picks_best_fee_net_route_and_respects_ownership_and_limits() {
    let (mut world, _) = common::market_world(T0);
    let seller1 = profile(&mut world, "Seller One", Difficulty::Standard);
    let seller2 = profile(&mut world, "Seller Two", Difficulty::Standard);
    let buyer = profile(&mut world, "Buyer", Difficulty::Standard);
    world
        .mint_stack(&seller1, STACK, 2, 0, "test", None, None)
        .expect("mint1");
    world
        .mint_stack(&seller2, STACK, 2, 0, "test", None, None)
        .expect("mint2");
    world
        .mint_stack(&buyer, STACK, 2, 0, "test", None, None)
        .expect("mint buyer");
    world
        .place_order(&seller1, &limit("sell", STACK, 1000, 1), T0)
        .expect("ask1");
    world
        .place_order(&seller2, &limit("sell", STACK, 1010, 1), T0)
        .expect("ask2");
    world
        .place_order(&buyer, &limit("sell", STACK, 980, 1), T0)
        .expect("own ask");

    let preview = world
        .sor_preview(
            Some(&buyer),
            &SorRequest {
                sku: STACK.into(),
                side: "buy".into(),
                qty: 2,
                limit_price_cents: None,
                fee_bps: Some(100),
                exclude_owner_id: None,
                include_derived: false,
            },
        )
        .expect("sor");
    assert!(preview.ownership_excluded);
    assert_eq!(preview.qty_filled, 2);
    assert!(preview.fully_routed);
    assert_eq!(preview.levels.len(), 2);
    assert_eq!(preview.levels[0].price_cents, 1000);
    assert_eq!(preview.levels[0].fee_cents, 10);
    assert_eq!(preview.levels[0].net_cents, 1010);
    assert_eq!(
        preview.levels[0].owner_labels,
        vec!["Seller One".to_string()]
    );
    assert_eq!(preview.levels[1].price_cents, 1010);
    assert_eq!(preview.levels[1].fee_cents, 10);
    assert_eq!(preview.levels[1].net_cents, 1020);
    assert_eq!(preview.gross_cents, 2010);
    assert_eq!(preview.fee_cents, 20);
    assert_eq!(preview.net_cents, 2030);
    assert_eq!(preview.average_price_cents, Some(1005));
    assert_eq!(preview.average_net_price_cents, Some(1015));

    // Limit price trims the second level and reports unfilled remainder.
    let limited = world
        .sor_preview(
            Some(&buyer),
            &SorRequest {
                sku: STACK.into(),
                side: "buy".into(),
                qty: 2,
                limit_price_cents: Some(1005),
                fee_bps: Some(100),
                exclude_owner_id: None,
                include_derived: false,
            },
        )
        .expect("limited sor");
    assert_eq!(limited.qty_filled, 1);
    assert_eq!(limited.qty_unfilled, 1);
    assert!(!limited.fully_routed);
    assert_eq!(limited.levels.len(), 1);

    // Sell side picks highest bid; explicit fee reduces net proceeds.
    world
        .place_order(&seller1, &limit("buy", STACK, 900, 1), T0)
        .expect("bid");
    let sell = world
        .sor_preview(
            Some(&seller1),
            &SorRequest {
                sku: STACK.into(),
                side: "sell".into(),
                qty: 1,
                limit_price_cents: None,
                fee_bps: Some(100),
                exclude_owner_id: None,
                include_derived: false,
            },
        )
        .expect("sell sor");
    // Seller1's own bid is excluded.
    assert_eq!(sell.qty_filled, 0);
    assert!(sell.ownership_excluded);
    let sell_other = world
        .sor_preview(
            Some(&seller2),
            &SorRequest {
                sku: STACK.into(),
                side: "sell".into(),
                qty: 1,
                limit_price_cents: None,
                fee_bps: Some(100),
                exclude_owner_id: None,
                include_derived: false,
            },
        )
        .expect("sell sor other");
    assert_eq!(sell_other.qty_filled, 1);
    assert_eq!(sell_other.levels[0].price_cents, 900);
    assert_eq!(sell_other.levels[0].fee_cents, 9);
    assert_eq!(sell_other.levels[0].net_cents, 891);
}

#[test]
fn book_stream_snapshot_delta_reconstructs_and_respects_bounds() {
    let (mut world, _) = common::market_world(T0);
    let seller = profile(&mut world, "Seller", Difficulty::Casual);
    let buyer = profile(&mut world, "Buyer", Difficulty::Casual);
    world
        .mint_stack(&seller, STACK, 10, 0, "test", None, None)
        .expect("mint");
    for (price, qty) in [(1000, 1), (1010, 2), (1020, 3)] {
        world
            .place_order(&seller, &limit("sell", STACK, price, qty), T0)
            .expect("ask");
    }
    for (price, qty) in [(900, 1), (890, 2)] {
        world
            .place_order(&buyer, &limit("buy", STACK, price, qty), T0)
            .expect("bid");
    }
    let snap0 = world.book_stream_snapshot(STACK, 2).expect("snapshot");
    assert_eq!(snap0.asks.len(), 2);
    assert_eq!(snap0.bids.len(), 2);
    assert!(snap0.truncated);
    assert!(snap0.asks.len() <= MAX_BOOK_STREAM_LEVELS);
    assert_eq!(snap0.asks[0].price_cents, 1000);
    assert_eq!(snap0.bids[0].price_cents, 900);

    // Change one level (fill one ask) and add a new best bid.
    world
        .place_order(&buyer, &limit("buy", STACK, 910, 1), T0)
        .expect("new bid");
    let snap1 = world.book_stream_snapshot(STACK, 2).expect("snapshot1");
    let delta = World::book_stream_delta(&snap0, &snap1, 8);
    assert!(!delta.resync_required);
    assert_eq!(delta.truncated, snap1.truncated);
    let reconstructed = World::apply_book_stream_delta(&snap0, &delta).expect("reconstruct");
    assert_eq!(reconstructed, snap1);
    // A truncation-state change forces a snapshot resync instead of a delta.
    let mut truncation_changed = snap1.clone();
    truncation_changed.truncated = !snap1.truncated;
    let forced = World::book_stream_delta(&snap1, &truncation_changed, 100);
    assert!(forced.resync_required);
    assert_eq!(forced.truncated, truncation_changed.truncated);
    assert!(World::apply_book_stream_delta(&snap1, &forced).is_none());
    let delta_json = serde_json::to_string(&delta).expect("serialize");
    assert!(delta_json.len() < 4096, "bounded delta payload");

    // More changes than the configured budget forces a snapshot resync.
    world
        .place_order(&seller, &limit("sell", STACK, 999, 1), T0)
        .expect("crossing? no bid");
    let snap2 = world.book_stream_snapshot(STACK, 2).expect("snapshot2");
    let too_small = World::book_stream_delta(&snap1, &snap2, 1);
    assert!(too_small.resync_required);
    assert!(World::apply_book_stream_delta(&snap1, &too_small).is_none());
    // Snapshot level list can be edited directly for a synthetic multi-change diff.
    let mut synthetic = snap1.clone();
    synthetic.asks = vec![
        BookStreamLevel {
            price_cents: 1100,
            qty: 9,
            order_count: 1,
        },
        BookStreamLevel {
            price_cents: 1110,
            qty: 9,
            order_count: 1,
        },
    ];
    assert!(World::book_stream_delta(&snap1, &synthetic, 1).resync_required);
    let multi = World::book_stream_delta(&snap1, &synthetic, 4);
    assert!(!multi.resync_required);
    assert_eq!(
        World::apply_book_stream_delta(&snap1, &multi).expect("apply"),
        synthetic
    );
}
