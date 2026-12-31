//! Registry coverage and derived market-book invariants.

use domain::enums::{ContactId, Wallet};
use engine::WorldError;
use engine::exchange::{OtcQuoteRequest, PartnerItemSide, PartnerModel, partner_line_value_cents};
use engine::invariants::{INVARIANT_REGISTRY, InvariantScope, assert_world, check_world};
use engine::market::OrderSide;
use engine::market::QuoteMandate;
use engine::market::requests::OrderRequest;
use engine::quiet::{QuietIndication, QuietIndicationRequest, QuietIndicationSide};
use engine::vault::sku_quote;
use engine::venues::StackLine;
use engine::wanted::{WantedAdRequest, WantedCriteria, WantedFulfillRequest};
use engine::world::World;

use super::support::*;

#[test]
fn registry_ids_are_unique_and_documented() {
    let mut ids = std::collections::BTreeSet::new();
    for descriptor in INVARIANT_REGISTRY {
        assert!(ids.insert(descriptor.id), "duplicate invariant id");
        assert_ne!(descriptor.description.trim(), "");
    }
    for required in [
        "non_negative_balances",
        "non_negative_inventory",
        "supply_ledger_consistency",
        "money_conservation",
        "escrow_and_lock_balance",
        "market_book_integrity",
        "vault_pricing_guard",
        "vault_offer_book_integrity",
        "promo_aware_buy_caps",
        "quote_capacity_reservations",
        "cross_venue_no_riskless_cross",
        "self_trade_and_fill_bounds",
        "credit_and_deadline_state",
        "account_isolation_and_eligibility",
        "tape_and_ledger_attribution",
    ] {
        assert!(ids.contains(required), "missing registry id {required}");
    }
}

#[test]
fn fresh_enabled_world_passes_registry_invariants() {
    let (world, _, _) = enabled_world_with(730, |_| {});
    let scope = InvariantScope::sampled(&world, 96);
    let report = check_world(&world, &scope);
    if !report.passed() {
        let failures: Vec<String> = report
            .checks
            .iter()
            .filter(|check| !check.passed)
            .map(|check| format!("{}: {:?}", check.id, check.failure))
            .collect();
        panic!("fresh world invariant failures: {failures:?}");
    }
    assert_eq!(report.checks_run, INVARIANT_REGISTRY.len());
    assert!(report.total_samples > 0);
    assert_world(&world, &scope).expect("assert_world matches report");
}

#[test]
fn retail_ask_and_buyback_pressure_cap_every_automated_buy_side() {
    let (mut world, _, _) = enabled_world_with(735, |_| {});
    let sku = "sticker-103_stack".to_string();
    assert!(world.is_sku_retail_sellable(&sku));
    ensure_house_stack(&mut world, &sku, 50);
    let alice = funded_profile(&mut world, "Pressure Alice");
    let bob = funded_profile(&mut world, "Pressure Bob");
    world
        .mint_stack(&bob, &sku, 2, 100, "test_seed", None, None)
        .expect("bob stack");
    // Drive Vault retail ask below the FVM/mid via decaying buyback pressure.
    world.vault_ensure_sku_state(&sku).buyback_pressure_bps = 5_000;
    let quote = sku_quote(&world, &sku, None).expect("vault quote");
    let sale = quote.sale_cents;
    let fvm = world.sku_fvm_cents(&sku).max(1);
    assert!(
        sale < fvm,
        "fixture pressure must make Vault ask cheaper than FVM: sale {sale} fvm {fvm}"
    );
    // Desk bids must be capped at the retail ask (no buy Vault -> sell desk bid).
    let book = world.liquidity_book(&sku).expect("liquidity book");
    for level in &book.bids {
        assert!(
            level.price_cents <= sale,
            "desk bid {} ({}) exceeds Vault ask {sale}",
            level.owner_id,
            level.price_cents
        );
    }
    // Automated partner valuations must not exceed the retail ask.
    for model in [
        PartnerModel::TradeDesk,
        PartnerModel::Flipper,
        PartnerModel::Collector,
        PartnerModel::FairValue,
    ] {
        let value = partner_line_value_cents(
            &world,
            model,
            &sku,
            None,
            1,
            PartnerItemSide::PartnerReceives,
        );
        assert!(
            value <= sale,
            "{model:?} partner valuation {value} exceeds Vault ask {sale}"
        );
    }
    // OTC desk bid and negotiated band must respect the retail ask cap.
    unlock_contact(&mut world, &alice, ContactId::MaraVoss, 3);
    let otc = world
        .quote_otc(
            &alice,
            &OtcQuoteRequest {
                desk: "liquidity".to_string(),
                side: "sell".to_string(),
                sku: sku.clone(),
                qty: 1,
                unit_price_cents: None,
            },
        )
        .expect("otc quote");
    assert!(
        otc.quote_price_cents <= sale,
        "OTC quote {} exceeds Vault ask {sale}",
        otc.quote_price_cents
    );
    assert!(
        otc.max_unit_price_cents <= sale,
        "OTC band max {} exceeds Vault ask {sale}",
        otc.max_unit_price_cents
    );
    // Quiet Bid payout must respect the retail ask cap.
    unlock_contact(&mut world, &alice, ContactId::CipherNowak, 1);
    let _ = world.quiet_indications(&alice).expect("quiet books");
    let cp = world
        .quiet
        .counterparties
        .values()
        .next()
        .expect("counterparty")
        .clone();
    let qind = "qind_pressure_cap".to_string();
    world.quiet.indications.insert(
        qind.clone(),
        QuietIndication {
            id: qind.clone(),
            counterparty_id: cp.id.clone(),
            label: cp.label.clone(),
            side: QuietIndicationSide::Bid,
            sku: sku.clone(),
            display_name: None,
            stackable: true,
            qty_total: 1,
            qty_remaining: 1,
            pct_bps: 12_000,
            created_at_ms: world.world_time_ms,
            expires_at_ms: world.world_time_ms + 3 * DAY,
        },
    );
    world
        .mint_stack(&alice, &sku, 1, 10, "test_seed", None, None)
        .expect("alice quiet stack");
    let quiet = world
        .preview_quiet_indication(
            &alice,
            &QuietIndicationRequest {
                indication_id: qind,
                qty: 1,
                give_instances: Vec::new(),
                give_stacks: vec![StackLine {
                    sku: sku.clone(),
                    qty: 1,
                }],
            },
        )
        .expect("quiet preview");
    assert!(
        quiet.counterparty_topup_cents <= sale,
        "Quiet bid payout {} exceeds Vault ask {sale}",
        quiet.counterparty_topup_cents
    );
    // Automated Wanted ads are capped at creation and dynamically at fill.
    engine::economy::ensure_funded_venue_seed_account(&mut world, "bot_pressure_buyer", T0)
        .expect("fund actor");
    let ad = world
        .create_actor_wanted_ad(
            "bot_pressure_buyer",
            &WantedAdRequest {
                criteria: WantedCriteria {
                    sku: Some(sku.clone()),
                    ..WantedCriteria::default()
                },
                quantity: 1,
                price_per_unit_cents: sale.saturating_mul(3).max(1),
                partial_fill: false,
                duration_ms: Some(DAY),
                title: "Pressure wanted".to_string(),
            },
            world.world_time_ms,
        )
        .expect("actor wanted ad");
    assert!(
        ad.price_per_unit_cents <= sale,
        "automated wanted ad price {} exceeds Vault ask {sale}",
        ad.price_per_unit_cents
    );
    // Simulate a stale high ad price (escrow remains the capped amount); fill
    // validation still pays at most the current automated cap.
    if let Some(stored) = world.wanted.ads.get_mut(&ad.id) {
        stored.price_per_unit_cents = sale.saturating_mul(3).max(1);
    }
    let fill = world
        .fulfill_wanted_ad(
            &bob,
            &ad.id,
            &WantedFulfillRequest {
                instance_ids: Vec::new(),
                stacks: vec![StackLine {
                    sku: sku.clone(),
                    qty: 1,
                }],
            },
            world.world_time_ms,
        )
        .expect("wanted fill");
    assert!(
        fill.payout_cents <= sale,
        "stale automated wanted payout {} exceeds Vault ask {sale}",
        fill.payout_cents
    );
    assert_scope_ok(&world, "pressure caps");
}

#[test]
fn derived_book_never_crosses_resting_real_orders_after_fast_vol_move() {
    let (mut world, _, _) = enabled_world_with(736, |_| {});
    let seller = funded_profile(&mut world, "Fast Vol Seller");
    let sku = "sticker-103_stack".to_string();
    world
        .mint_stack(&seller, &sku, 2, 100, "test_seed", None, None)
        .expect("seller stack");
    let book_before = world.liquidity_book(&sku).expect("book");
    let resting_price = book_before
        .asks
        .iter()
        .map(|level| level.price_cents)
        .max()
        .unwrap_or(1_000)
        .saturating_mul(4)
        .max(1_000);
    let placed = world
        .place_order(
            &seller,
            &OrderRequest {
                kind: "limit".to_string(),
                side: "sell".to_string(),
                sku: sku.clone(),
                price_cents: Some(resting_price),
                qty: 1,
                ..OrderRequest::default()
            },
            T0,
        )
        .expect("resting real ask");
    assert_eq!(placed.trades.len(), 0, "high ask should rest untouched");
    assert_eq!(placed.order.status, engine::market::OrderStatus::Open);
    // Fast upward volatility move after the order rested.
    let high = resting_price.saturating_mul(2);
    let state = world.market.ensure_state(&sku).expect("market state");
    state.reference_price_cents = high;
    state.reference_anchor_cents = high;
    state.fvm_cents = high;
    state.fvm_tick_start_cents = high;
    let book_after = world.liquidity_book(&sku).expect("book after move");
    let best_derived_bid = book_after
        .bids
        .iter()
        .map(|level| level.price_cents)
        .max()
        .unwrap_or(0);
    assert!(
        best_derived_bid < resting_price,
        "derived bid {best_derived_bid} crossed resting real ask {resting_price}"
    );
    // Fast downward move: a resting real bid below the old ask must not be
    // crossed by repriced derived asks once volatility collapses the mid.
    let bidder = funded_profile(&mut world, "Fast Vol Bidder");
    let resting_bid_price = (resting_price / 2).max(1);
    let resting_bid = world
        .place_order(
            &bidder,
            &OrderRequest {
                kind: "limit".to_string(),
                side: "buy".to_string(),
                sku: sku.clone(),
                price_cents: Some(resting_bid_price),
                qty: 1,
                ..OrderRequest::default()
            },
            world.world_time_ms,
        )
        .expect("resting real bid");
    assert!(
        resting_bid.trades.is_empty(),
        "low bid should rest untouched"
    );
    let state = world.market.ensure_state(&sku).expect("market state");
    let crashed = (resting_bid_price / 4).max(1);
    state.reference_price_cents = crashed;
    state.reference_anchor_cents = crashed;
    state.fvm_cents = crashed;
    state.fvm_tick_start_cents = crashed;
    let book_after_crash = world.liquidity_book(&sku).expect("book after crash");
    let best_derived_ask = book_after_crash
        .asks
        .first()
        .map_or(i64::MAX, |level| level.price_cents);
    assert!(
        best_derived_ask > resting_bid_price,
        "derived ask {best_derived_ask} crossed resting real bid {resting_bid_price}"
    );
    assert_scope_ok(&world, "fast vol merged book");
}

#[test]
fn quote_reservations_release_sync_and_stale_ids_cannot_double_fill() {
    let (mut world, _, _) = enabled_world_with(737, |config| {
        config.simulation.liquidity.max_quote_units = 2;
        config.simulation.liquidity.levels_per_side = 2;
    });
    let buyer = funded_profile(&mut world, "Reservation Buyer");
    let sku = "sticker-103_stack".to_string();
    let book = world.liquidity_book(&sku).expect("book");
    let ask = book.asks[0].clone();
    let desk = ask.owner_id.clone();
    let mut request = OrderRequest {
        kind: "market".to_string(),
        side: "buy".to_string(),
        sku: sku.clone(),
        qty: 1,
        max_price_per_unit_cents: Some(ask.price_cents),
        quote_id: Some(ask.quote_id.clone()),
        ..OrderRequest::default()
    };
    world
        .place_order(&buyer, &request, T0)
        .expect("selected ask fill");
    let current_book = world.liquidity_book(&sku).expect("book after fill");
    let expected_bid: i64 = current_book
        .bids
        .iter()
        .filter(|level| level.owner_id == desk)
        .map(|level| level.reserved_cash_cents)
        .sum();
    let expected_ask: u64 = current_book
        .asks
        .iter()
        .filter(|level| level.owner_id == desk)
        .map(|level| level.reserved_units)
        .sum();
    let mandate = world
        .liquidity
        .mandates
        .values()
        .find(|mandate| mandate.desk_actor == desk && mandate.sku == sku)
        .cloned()
        .expect("mandate created on fill");
    assert_eq!(
        mandate.bid_reserved_cash_cents, expected_bid,
        "mandate bid reservations must sync after fill"
    );
    assert_eq!(
        mandate.ask_reserved_units, expected_ask,
        "mandate ask reservations must sync after fill"
    );
    // Reusing the stale quote id cannot double-fill and leaves state unchanged.
    let before_stale = world.clone();
    let err = world
        .place_order(&buyer, &request, T0)
        .expect_err("stale quote id must conflict");
    assert!(
        matches!(err, WorldError::MarketQuoteStale { .. }),
        "{err:?}"
    );
    assert_eq!(world, before_stale);
    // TTL expiry invalidates quotes and requote refreshes reservations only
    // within finite capacity.
    let ttl = world.rules.simulation.liquidity.quote_ttl_ticks.max(1);
    world.world_time_ms = world.world_time_ms.saturating_add(
        world.rules.tick_ms.max(1) * i64::try_from(ttl.saturating_add(1)).unwrap_or(i64::MAX),
    );
    assert!(
        world
            .validate_liquidity_quote_id(&sku, OrderSide::Buy, &ask.quote_id)
            .is_err()
    );
    let report = world.requote_liquidity(world.world_time_ms);
    assert!(report.updated >= 1, "expired mandate must requote");
    let refreshed = world.liquidity_book(&sku).expect("refreshed book");
    let refreshed_bid: i64 = refreshed
        .bids
        .iter()
        .filter(|level| level.owner_id == desk)
        .map(|level| level.reserved_cash_cents)
        .sum();
    let refreshed_ask: u64 = refreshed
        .asks
        .iter()
        .filter(|level| level.owner_id == desk)
        .map(|level| level.reserved_units)
        .sum();
    let mandate = world
        .liquidity
        .mandates
        .values()
        .find(|mandate| mandate.desk_actor == desk && mandate.sku == sku)
        .cloned()
        .expect("mandate after requote");
    assert_eq!(mandate.bid_reserved_cash_cents, refreshed_bid);
    assert_eq!(mandate.ask_reserved_units, refreshed_ask);
    assert!(refreshed_bid <= world.owner_available_cash(&desk).max(0));
    // Cancel releases a resting profile buy escrow exactly once.
    let cash_before = world.venue_balance(&buyer, Wallet::Market);
    let escrow_before = world.profile(&buyer).expect("profile").escrow.market_cents;
    request.quote_id = None;
    let resting = world
        .place_order(
            &buyer,
            &OrderRequest {
                kind: "limit".to_string(),
                side: "buy".to_string(),
                sku: sku.clone(),
                price_cents: Some(1),
                qty: 2,
                ..OrderRequest::default()
            },
            world.world_time_ms,
        )
        .expect("resting limit buy");
    assert_eq!(resting.trades.len(), 0);
    assert_eq!(
        world.profile(&buyer).expect("profile").escrow.market_cents,
        escrow_before + 2
    );
    world
        .cancel_order(&buyer, &resting.order.id, world.world_time_ms)
        .expect("cancel resting buy");
    assert_eq!(
        world.profile(&buyer).expect("profile").escrow.market_cents,
        escrow_before
    );
    assert_eq!(world.venue_balance(&buyer, Wallet::Market), cash_before);
    // Cancel an automated resting bid and verify escrow release + invariants.
    let automated = world.liquidity.desks[0].actor_id.clone();
    let automated_cash_before = world.owner_available_cash(&automated);
    let automated_order = world
        .place_order(
            &automated,
            &OrderRequest {
                kind: "limit".to_string(),
                side: "buy".to_string(),
                sku: sku.clone(),
                price_cents: Some(1),
                qty: 1,
                ..OrderRequest::default()
            },
            world.world_time_ms,
        )
        .expect("automated resting bid");
    assert_eq!(automated_order.trades.len(), 0);
    let cancelled_automated = world
        .cancel_order(&automated, &automated_order.order.id, world.world_time_ms)
        .expect("cancel automated resting bid");
    assert!(cancelled_automated.cancelled);
    assert_eq!(
        world.owner_available_cash(&automated),
        automated_cash_before
    );
    assert_scope_ok(&world, "capacity reservations");
}

#[test]
fn market_book_integrity_rejects_empty_and_one_sided_derived_books() {
    let (world, _, _) = enabled_world_with(741, |_| {});
    let sku = "sticker-103_stack".to_string();
    assert!(
        world.liquidity_executable_enabled(),
        "fresh enabled world must expose executable desk liquidity"
    );
    assert!(
        world.liquidity_book(&sku).expect("base book").executable,
        "fresh enabled world must expose a two-sided base book"
    );
    let assert_integrity_fails = |world: &World, expected: &str| {
        let report = check_world(world, &InvariantScope::explicit([sku.clone()]));
        let check = report
            .checks
            .iter()
            .find(|check| check.id == "market_book_integrity")
            .expect("market_book_integrity report row");
        assert!(
            !check.passed,
            "expected synthetic broken book ({expected}) to fail market_book_integrity"
        );
        let failure = check
            .failure
            .as_deref()
            .expect("failure message for broken book");
        assert!(
            failure.contains(expected),
            "unexpected market_book_integrity failure: {failure}"
        );
    };
    let base_report = check_world(&world, &InvariantScope::explicit([sku.clone()]));
    assert!(
        base_report
            .checks
            .iter()
            .find(|check| check.id == "market_book_integrity")
            .is_some_and(|check| check.passed),
        "fresh enabled world should have a two-sided executable book"
    );
    // Empty bid side (zero per-SKU desk budget) with executable asks.
    let mut bids_only_missing = world.clone();
    let max_desk_skus = u64::try_from(i64::MAX).expect("i64::MAX fits u64");
    for desk in &mut bids_only_missing.liquidity.desks {
        desk.assigned_sku_count = max_desk_skus;
    }
    let bids_only_book = bids_only_missing
        .liquidity_book(&sku)
        .expect("mutated book");
    assert!(
        bids_only_book.bids.is_empty() && !bids_only_book.asks.is_empty(),
        "synthetic mutation must leave only asks/empty bids; got bids={} asks={}",
        bids_only_book.bids.len(),
        bids_only_book.asks.len()
    );
    assert_integrity_fails(&bids_only_missing, "missing executable derived bid side");
    // Empty ask side (all lazy ask capacity issued) with executable bids.
    let mut asks_only_missing = world.clone();
    let desk_actors: Vec<String> = asks_only_missing
        .liquidity
        .desks
        .iter()
        .map(|desk| desk.actor_id.clone())
        .collect();
    for actor in &desk_actors {
        asks_only_missing.liquidity.mandates.insert(
            format!("{actor}|{sku}"),
            QuoteMandate {
                desk_actor: actor.clone(),
                sku: sku.clone(),
                lazy_baseline_units: 1,
                lazy_issued_units: 1,
                ..QuoteMandate::default()
            },
        );
    }
    assert_integrity_fails(&asks_only_missing, "missing executable derived ask side");
    // Both sides empty.
    let mut empty = asks_only_missing;
    for desk in &mut empty.liquidity.desks {
        desk.assigned_sku_count = max_desk_skus;
    }
    assert_integrity_fails(&empty, "missing executable derived bid and ask sides");
}

#[test]
fn requote_restocks_exhausted_lazy_ask_capacity_and_restores_coverage() {
    let (mut world, _, _) = enabled_world_with(742, |_| {});
    let sku = "sticker-103_stack".to_string();
    let desk_actors: Vec<String> = world
        .liquidity
        .desks
        .iter()
        .map(|desk| desk.actor_id.clone())
        .collect();
    for actor in &desk_actors {
        world.liquidity.mandates.insert(
            format!("{actor}|{sku}"),
            QuoteMandate {
                desk_actor: actor.clone(),
                sku: sku.clone(),
                lazy_baseline_units: 1,
                lazy_issued_units: 1,
                ..QuoteMandate::default()
            },
        );
    }
    let before = world.liquidity_book(&sku).expect("exhausted book");
    assert!(
        before.bids.iter().any(|level| level.executable) && before.asks.is_empty(),
        "synthetic exhausted ask book must have bids only"
    );
    world.requote_liquidity(world.world_time_ms);
    let book = world.liquidity_book(&sku).expect("restocked book");
    assert!(
        book.executable
            && book
                .asks
                .iter()
                .any(|level| level.executable && level.remaining_qty > 0)
            && book
                .bids
                .iter()
                .any(|level| level.executable && level.remaining_qty > 0),
        "requote must restock exhausted lazy asks and keep two-sided coverage"
    );
    for actor in &desk_actors {
        let mandate = world
            .liquidity
            .mandates
            .get(&format!("{actor}|{sku}"))
            .expect("mandate");
        assert!(mandate.lazy_issued_units <= mandate.lazy_baseline_units.max(1));
        assert_eq!(mandate.lazy_issued_units, 0);
    }
    let report = check_world(&world, &InvariantScope::explicit([sku]));
    assert!(
        report.passed(),
        "restocked coverage must pass market_book_integrity"
    );
}
