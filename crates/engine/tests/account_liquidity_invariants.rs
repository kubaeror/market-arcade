//! Task T37 cross-venue invariants, anti-arbitrage guards and account-owned
//! liquidity property harness.

#![allow(clippy::too_many_lines, clippy::similar_names)]

mod common;

use domain::content::config::GameConfig;
use domain::enums::{ContactId, Difficulty, Wallet};
use domain::rng::StreamRng;
use engine::WorldError;
use engine::credit::{CreditBorrowRequest, CreditCollateralRequest};
use engine::economy::{ExternalFundingKind, fund_external_contribution};
use engine::exchange::{
    ExchangeOfferRequest, OtcQuoteRequest, PartnerItemSide, PartnerModel, partner_inventory,
    partner_line_value_cents, resolve_partner,
};
use engine::invariants::{INVARIANT_REGISTRY, InvariantScope, assert_world, check_world};
use engine::lots::{CreateBundleRequest, LotStatus};
use engine::market::OrderSide;
use engine::market::QuoteMandate;
use engine::market::requests::OrderRequest;
use engine::quiet::{
    QuietDealRequest, QuietDealStatus, QuietIndication, QuietIndicationRequest, QuietIndicationSide,
};
use engine::vault::{
    BuybackLineRequest, BuybackRequest, CheckoutLineRequest, CheckoutRequest, HOUSE_RETAIL_ACTOR,
    sku_quote,
};
use engine::venues::StackLine;
use engine::wanted::{WantedAdRequest, WantedCriteria, WantedFulfillRequest, WantedStatus};
use engine::world::{World, initialize_new_world};

const T0: i64 = 1_700_006_400_000;
const DAY: i64 = 86_400_000;

fn enabled_world_with(
    seed: u64,
    configure: impl FnOnce(&mut GameConfig),
) -> (
    World,
    domain::catalog::Catalog,
    domain::content::ContentBundle,
) {
    let (catalog, mut content) = common::load_catalog_and_content(&common::curated_data_dir());
    content.config.simulation.population.enabled = true;
    content.config.simulation.population.include_founders = true;
    content.config.simulation.population.bands = [
        ("market_maker", 6_u32),
        ("flipper", 4),
        ("sniper", 2),
        ("collector_fund", 2),
        ("whale", 1),
        ("casual_cohort", 3),
        ("unboxer_alchemist", 2),
        ("analyst", 1),
    ]
    .into_iter()
    .map(|(archetype, count)| (archetype.to_string(), count))
    .collect();
    content.config.simulation.population.stress_multiplier_bps = 10_000;
    content.config.simulation.population.max_active = 128;
    content.config.simulation.population.max_archived = 128;
    configure(&mut content.config);
    let config = content.config.clone();
    let world = initialize_new_world(&catalog, &content, &config, seed, T0).expect("world");
    (world, catalog, content)
}

fn unlock_contact(world: &mut World, profile: &str, contact: ContactId, level: u8) {
    let state = world
        .profile_mut(profile)
        .expect("profile")
        .contacts
        .get_mut(&contact)
        .expect("contact");
    state.unlocked = true;
    state.level = level;
}

fn ensure_house_stack(world: &mut World, sku: &str, qty: u64) {
    let meta = world.catalog.sku(sku).expect("sku meta").clone();
    let price = meta.seed_price_cents.max(1);
    world
        .mint_stack(
            HOUSE_RETAIL_ACTOR,
            sku,
            qty,
            price.saturating_mul(i64::try_from(qty).unwrap_or(i64::MAX)),
            "test_house_pressure",
            None,
            None,
        )
        .expect("mint house stack");
    world.vault_adjust_stock(sku, i64::try_from(qty).unwrap_or(i64::MAX));
    let _ = world.refresh_vault_intake_sku(sku, world.world_time_ms);
}

fn assert_scope_ok(world: &World, label: &str) {
    assert_scope_ok_with(world, label, 24);
}

fn assert_scope_ok_with(world: &World, label: &str, sample_limit: usize) {
    let scope = InvariantScope::sampled(world, sample_limit);
    let report = check_world(world, &scope);
    if !report.passed() {
        let failures: Vec<String> = report
            .checks
            .iter()
            .filter(|check| !check.passed)
            .map(|check| format!("{}: {:?}", check.id, check.failure))
            .collect();
        panic!("{label}: invariant failures: {failures:?}");
    }
}

fn assert_scope_light(world: &World, label: &str) {
    let mut scope = InvariantScope::sampled(world, 8);
    scope.check_ledger_storage = false;
    let report = check_world(world, &scope);
    if !report.passed() {
        let failures: Vec<String> = report
            .checks
            .iter()
            .filter(|check| !check.passed)
            .map(|check| format!("{}: {:?}", check.id, check.failure))
            .collect();
        panic!("{label}: invariant failures: {failures:?}");
    }
}

fn crash_fvm(world: &mut World, sku: &str, factor_bps: i64) {
    if let Some(state) = world.market.skus.get_mut(sku) {
        let new_ref =
            engine::valuation::mul_div_sat(state.reference_price_cents, factor_bps, 10_000).max(1);
        state.reference_price_cents = new_ref;
        state.reference_anchor_cents = new_ref;
        let new_fvm = engine::valuation::mul_div_sat(state.fvm_cents, factor_bps, 10_000).max(1);
        state.fvm_cents = new_fvm;
        state.fvm_tick_start_cents = new_fvm;
    }
}

fn funded_profile(world: &mut World, name: &str) -> String {
    let id = world
        .create_profile(name, Difficulty::Standard, None, world.world_time_ms)
        .expect("profile")
        .id;
    fund_external_contribution(
        world,
        &id,
        Wallet::Market,
        10_000_000_000,
        ExternalFundingKind::ExternalTopUp,
        Some(format!("test_market_funding:{name}")),
        "test market funding",
        world.world_time_ms,
    )
    .expect("fund market");
    fund_external_contribution(
        world,
        &id,
        Wallet::Vault,
        10_000_000_000,
        ExternalFundingKind::ExternalTopUp,
        Some(format!("test_vault_funding:{name}")),
        "test vault funding",
        world.world_time_ms,
    )
    .expect("fund vault");
    id
}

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
fn vault_unique_cart_cannot_exceed_active_promo_quantity_across_lines() {
    let (mut world, _) = common::market_world(T0);
    let buyer = funded_profile(&mut world, "Promo Cart Buyer");
    let (sku, ids) = world
        .catalog
        .skus
        .keys()
        .filter(|sku| {
            world.catalog.sku(sku).is_some_and(|meta| !meta.stackable)
                && world.is_sku_retail_sellable(sku)
        })
        .find_map(|sku| {
            let ids: Vec<String> = world
                .vault_available_offer_instances(sku)
                .into_iter()
                .filter(|instance| instance.owner_id == HOUSE_RETAIL_ACTOR)
                .map(|instance| instance.id)
                .take(2)
                .collect();
            (ids.len() == 2).then(|| (sku.clone(), ids))
        })
        .expect("unique SKU with at least two house offers");
    world
        .create_vault_promo(&sku, "scheduled", 5_000, 1, T0, T0 + DAY)
        .expect("promo");
    let sale = sku_quote(&world, &sku, Some(&buyer))
        .expect("quote")
        .sale_cents;
    let request = CheckoutRequest {
        items: ids
            .iter()
            .map(|id| CheckoutLineRequest {
                instance_id: Some(id.clone()),
                sku: None,
                qty: Some(1),
                expected_unit_price_cents: Some(sale),
            })
            .collect(),
        expected_total_cents: Some(sale.saturating_mul(2)),
        accept_changed: true,
    };
    let preview = world.preview_checkout(&buyer, &request).expect("preview");
    assert!(
        !preview.all_available,
        "two unique promo lines must not both be available under qty_limit 1"
    );
    assert!(
        preview
            .changed_lines
            .iter()
            .any(|line| line.reason == "promo_changed" || line.reason == "out_of_stock"),
        "expected promo_changed/out_of_stock change, got {:?}",
        preview.changed_lines
    );
    let before = world.clone();
    let err = world
        .execute_checkout(&buyer, &request, T0)
        .expect_err("promo overflow checkout must fail");
    assert!(
        matches!(
            err,
            WorldError::VaultOutOfStock { .. } | WorldError::VaultCheckoutConflict { .. }
        ),
        "unexpected error {err:?}"
    );
    assert_eq!(world, before, "failed promo checkout must not mutate world");
    // A single line at the allowed promo quantity still succeeds.
    let single = CheckoutRequest {
        items: vec![request.items[0].clone()],
        expected_total_cents: Some(sale),
        accept_changed: true,
    };
    let result = world
        .execute_checkout(&buyer, &single, T0)
        .expect("single promo line executes");
    assert_eq!(result.purchased_instances.len(), 1);
    assert_eq!(result.total_cents, sale);
    // Reusing the consumed offer instance id must conflict without mutation.
    let before_stale_offer = world.clone();
    let stale_offer = world
        .execute_checkout(&buyer, &single, T0)
        .expect_err("consumed Vault offer id must not double-fill");
    assert!(
        matches!(
            stale_offer,
            WorldError::VaultOutOfStock { .. } | WorldError::VaultCheckoutConflict { .. }
        ),
        "unexpected stale offer error {stale_offer:?}"
    );
    assert_eq!(
        world, before_stale_offer,
        "stale Vault offer checkout must not mutate world"
    );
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

#[test]
fn sampled_scope_covers_wanted_quiet_lot_skus_and_checks_unscoped_wanted_caps() {
    let (mut world, _) = common::market_world(T0);
    let wanted_sku = "sticker-103_stack".to_string();
    let bot = "bot_scope_wanted_buyer";
    engine::economy::ensure_funded_venue_seed_account(&mut world, bot, T0)
        .expect("fund wanted bot");
    let ad = world
        .create_actor_wanted_ad(
            bot,
            &WantedAdRequest {
                criteria: WantedCriteria {
                    sku: Some(wanted_sku.clone()),
                    ..WantedCriteria::default()
                },
                quantity: 1,
                price_per_unit_cents: 10_000,
                partial_fill: false,
                duration_ms: Some(DAY),
                title: "Scope wanted".to_string(),
            },
            T0,
        )
        .expect("wanted ad");
    let quiet_actor = funded_profile(&mut world, "Scope Quiet Reader");
    unlock_contact(&mut world, &quiet_actor, ContactId::CipherNowak, 1);
    world
        .quiet_indications(&quiet_actor)
        .expect("seed quiet books");
    let seeded_quiet: std::collections::BTreeSet<String> = world
        .quiet
        .indications
        .values()
        .map(|indication| indication.sku.clone())
        .collect();
    let quiet_sku = world
        .catalog
        .skus
        .iter()
        .find(|(sku, meta)| {
            meta.stackable
                && world.is_sku_tradable(sku)
                && *sku != &wanted_sku
                && !seeded_quiet.contains(*sku)
        })
        .map(|(sku, _)| sku.clone())
        .expect("quiet scope sku");
    let cp = world
        .quiet
        .counterparties
        .values()
        .next()
        .expect("quiet counterparty")
        .clone();
    world.quiet.indications.insert(
        "qind_scope_probe".to_string(),
        QuietIndication {
            id: "qind_scope_probe".to_string(),
            counterparty_id: cp.id.clone(),
            label: cp.label.clone(),
            side: QuietIndicationSide::Bid,
            sku: quiet_sku.clone(),
            display_name: None,
            stackable: true,
            qty_total: 1,
            qty_remaining: 1,
            pct_bps: 10_000,
            created_at_ms: world.world_time_ms,
            expires_at_ms: world.world_time_ms + DAY,
        },
    );
    let lot_sku = world
        .catalog
        .skus
        .iter()
        .find(|(sku, meta)| {
            meta.stackable
                && world.is_sku_tradable(sku)
                && *sku != &wanted_sku
                && *sku != &quiet_sku
                && !seeded_quiet.contains(*sku)
        })
        .map(|(sku, _)| sku.clone())
        .expect("lot scope sku");
    let seller = funded_profile(&mut world, "Scope Lot Seller");
    world
        .mint_stack(&seller, &lot_sku, 1, 100, "test_scope", None, None)
        .expect("lot stack");
    let lot = world
        .create_bundle_lot(
            &seller,
            &CreateBundleRequest {
                instances: Vec::new(),
                stacks: vec![StackLine {
                    sku: lot_sku.clone(),
                    qty: 1,
                }],
                price_cents: 1_000,
                duration_days: 2,
                title: "Scope lot".to_string(),
                description: "Scope union lot".to_string(),
            },
            T0,
        )
        .expect("lot");
    assert!(lot.is_live());
    let scope = InvariantScope::sampled(&world, 0);
    for required in [&wanted_sku, &quiet_sku, &lot_sku] {
        assert!(
            scope.liquidity_skus.contains(required),
            "sampled scope missing touched sku {required}"
        );
    }
    // A cap violation on an automated Wanted ad must fail even when the
    // explicit scope contains no SKU at all.
    let sale = sku_quote(&world, &wanted_sku, None)
        .expect("wanted sku quote")
        .sale_cents;
    let winner = world.wanted.ads.get_mut(&ad.id).expect("stored wanted ad");
    winner.price_per_unit_cents = sale.saturating_mul(2).max(1);
    let report = check_world(&world, &InvariantScope::explicit(Vec::<String>::new()));
    let check = report
        .checks
        .iter()
        .find(|check| check.id == "promo_aware_buy_caps")
        .expect("promo caps report row");
    assert!(
        !check.passed,
        "unscoped automated wanted ad above cap must fail"
    );
    assert!(
        check
            .failure
            .as_deref()
            .is_some_and(|failure| failure.contains(&ad.id)),
        "unexpected promo caps failure: {:?}",
        check.failure
    );
}

#[test]
fn promo_taint_survives_market_transfer_and_caps_later_buyback() {
    let (mut world, _) = common::market_world(T0);
    let sku = "sticker-103_stack".to_string();
    ensure_house_stack(&mut world, &sku, 10);
    let alice = funded_profile(&mut world, "Taint Alice");
    let bob = funded_profile(&mut world, "Taint Bob");
    let promo = world
        .create_vault_promo(&sku, "scheduled", 5_000, 10, T0, T0 + DAY)
        .expect("promo");
    let sale = sku_quote(&world, &sku, Some(&alice))
        .expect("quote")
        .sale_cents;
    let checkout = CheckoutRequest {
        items: vec![CheckoutLineRequest {
            instance_id: None,
            sku: Some(sku.clone()),
            qty: Some(1),
            expected_unit_price_cents: Some(sale),
        }],
        expected_total_cents: Some(sale),
        accept_changed: false,
    };
    let bought = world
        .execute_checkout(&alice, &checkout, T0)
        .expect("promo checkout");
    assert_eq!(bought.total_cents, sale);
    assert!(
        world
            .owned_stacks(&alice)
            .iter()
            .any(|stack| stack.sku == sku && stack.promo_purchase)
    );
    world.advance_ticks(7);
    world
        .place_order(
            &alice,
            &OrderRequest {
                kind: "limit".to_string(),
                side: "sell".to_string(),
                sku: sku.clone(),
                price_cents: Some(sale),
                qty: 1,
                ..OrderRequest::default()
            },
            world.world_time_ms,
        )
        .expect("alice promo relist");
    world
        .place_order(
            &bob,
            &OrderRequest {
                kind: "market".to_string(),
                side: "buy".to_string(),
                sku: sku.clone(),
                qty: 1,
                max_price_per_unit_cents: Some(sale),
                ..OrderRequest::default()
            },
            world.world_time_ms,
        )
        .expect("bob buys promo unit");
    let bob_stack = world
        .owned_stacks(&bob)
        .into_iter()
        .find(|stack| stack.sku == sku)
        .expect("bob received stack");
    assert!(
        bob_stack.promo_purchase,
        "promo taint must survive Market settlement"
    );
    world.world_time_ms = promo.end_at_ms.saturating_add(world.rules.tick_ms.max(1));
    assert!(world.vault_active_promo(&sku).is_none());
    let buyback_request = BuybackRequest {
        items: vec![BuybackLineRequest {
            instance_id: None,
            sku: Some(sku.clone()),
            qty: Some(1),
            stack_id: None,
        }],
    };
    let preview = world
        .preview_buyback(&bob, &buyback_request)
        .expect("bob buyback preview");
    assert!(
        preview.total_cents <= sale,
        "promo-tainted resale buyback {} must not exceed paid price {sale}",
        preview.total_cents
    );
    assert!(
        preview.total_cents < sale,
        "guard must retain minimum margin"
    );
    assert_scope_ok(&world, "promo taint");
}

#[test]
fn cross_venue_settlements_preserve_conservation_escrow_promo_and_intake() {
    let (mut world, _) = common::market_world(T0);
    let sku = "sticker-103_stack".to_string();
    ensure_house_stack(&mut world, &sku, 30);
    let alice = funded_profile(&mut world, "Settle Alice");
    let bob = funded_profile(&mut world, "Settle Bob");
    let carol = funded_profile(&mut world, "Settle Carol");
    let promo = world
        .create_vault_promo(&sku, "scheduled", 5_000, 100, T0, T0 + DAY)
        .expect("promo");
    let sale = sku_quote(&world, &sku, Some(&alice))
        .expect("quote")
        .sale_cents;
    // Vault promo checkout.
    let checkout = CheckoutRequest {
        items: vec![CheckoutLineRequest {
            instance_id: None,
            sku: Some(sku.clone()),
            qty: Some(3),
            expected_unit_price_cents: Some(sale),
        }],
        expected_total_cents: Some(sale.saturating_mul(3)),
        accept_changed: false,
    };
    let bought = world
        .execute_checkout(&alice, &checkout, T0)
        .expect("promo checkout");
    assert_eq!(bought.total_cents, sale.saturating_mul(3));
    assert!(
        world
            .owned_stacks(&alice)
            .iter()
            .any(|stack| stack.sku == sku && stack.promo_purchase)
    );
    let promo_after_checkout = world
        .vault_active_promo(&sku)
        .expect("promo remains active after partial checkout");
    assert_eq!(promo_after_checkout.id, promo.id);
    assert_eq!(promo_after_checkout.qty_sold, 3);
    assert_scope_light(&world, "vault promo checkout");
    // Market settlement transfers promo taint and conserves cash/items.
    world.advance_ticks(7);
    let relist = world
        .place_order(
            &alice,
            &OrderRequest {
                kind: "limit".to_string(),
                side: "sell".to_string(),
                sku: sku.clone(),
                price_cents: Some(sale),
                qty: 1,
                ..OrderRequest::default()
            },
            world.world_time_ms,
        )
        .expect("market ask");
    assert_eq!(relist.order.status, engine::market::OrderStatus::Open);
    let market_buy = world
        .place_order(
            &bob,
            &OrderRequest {
                kind: "market".to_string(),
                side: "buy".to_string(),
                sku: sku.clone(),
                qty: 1,
                max_price_per_unit_cents: Some(sale),
                ..OrderRequest::default()
            },
            world.world_time_ms,
        )
        .expect("market buy");
    assert_ne!(market_buy.trades.len(), 0, "market buy should fill");
    assert!(
        world
            .owned_stacks(&bob)
            .iter()
            .any(|stack| stack.sku == sku && stack.promo_purchase)
    );
    assert_scope_light(&world, "market settlement");
    // Exchange TradeDesk settlement.
    let partner = resolve_partner(&world, "trade_desk", Some(&alice)).expect("partner");
    let exchange_sku = partner_inventory(&world, &partner)
        .into_iter()
        .find(|item| item.kind == "stack" && item.qty > 0)
        .expect("trade desk stack")
        .sku;
    let unit_value = partner_line_value_cents(
        &world,
        PartnerModel::TradeDesk,
        &exchange_sku,
        None,
        1,
        PartnerItemSide::PartnerGives,
    );
    let margin = partner.model.margin_bps();
    let required_topup = engine::valuation::mul_div_sat(unit_value, 10_000 + margin, 10_000);
    let exchange_req = ExchangeOfferRequest {
        partner_id: "trade_desk".to_string(),
        receive_stacks: vec![StackLine {
            sku: exchange_sku,
            qty: 1,
        }],
        profile_topup_cents: required_topup,
        ..ExchangeOfferRequest::default()
    };
    let offer = world
        .create_exchange_offer(&alice, &exchange_req, world.world_time_ms)
        .expect("exchange offer");
    assert_eq!(offer.status, engine::exchange::OfferStatus::Accepted);
    assert_scope_light(&world, "exchange settlement");
    // Automated Wanted ad creation + human fulfillment settlement.
    engine::economy::ensure_funded_venue_seed_account(&mut world, "bot_settle_buyer", T0)
        .expect("bot actor");
    world
        .mint_stack(&bob, &sku, 4, 800, "test_seed", None, None)
        .expect("bob normal stack");
    let current_sale = sku_quote(&world, &sku, Some(&alice))
        .expect("current promo sale")
        .sale_cents;
    let ad = world
        .create_actor_wanted_ad(
            "bot_settle_buyer",
            &WantedAdRequest {
                criteria: WantedCriteria {
                    sku: Some(sku.clone()),
                    ..WantedCriteria::default()
                },
                quantity: 1,
                price_per_unit_cents: current_sale.saturating_mul(2),
                partial_fill: false,
                duration_ms: Some(DAY),
                title: "Settlement wanted".to_string(),
            },
            world.world_time_ms,
        )
        .expect("wanted ad");
    assert_eq!(ad.status, WantedStatus::Open);
    assert!(ad.price_per_unit_cents <= current_sale);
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
        .expect("wanted fulfillment");
    assert!(fill.payout_cents > 0 && fill.payout_cents <= current_sale);
    assert_scope_light(&world, "wanted settlement");
    // Quiet counterparty deal settlement (counter then accept if needed).
    unlock_contact(&mut world, &alice, ContactId::CipherNowak, 1);
    let _ = world.quiet_indications(&alice).expect("quiet books");
    let cp = world
        .quiet
        .counterparties
        .values()
        .next()
        .expect("counterparty")
        .clone();
    let holdings = world.quiet_counterparty_holdings(&cp.id);
    let quiet_sku = holdings
        .iter()
        .find(|(sku, qty)| **qty >= 1 && sku.ends_with("_stack"))
        .map(|(sku, _)| sku.clone())
        .expect("quiet counterparty stack");
    let receive_fvm = world.venue_unit_fvm_cents(&quiet_sku, None);
    let archetype = cp.archetype;
    let receive_value =
        engine::valuation::mul_div_sat(receive_fvm, archetype.default_receive_pct_bps(), 10_000);
    let quiet_required =
        engine::valuation::mul_div_sat(receive_value, 10_000 + archetype.margin_bps(), 10_000)
            .max(1);
    let quiet_req = QuietDealRequest {
        counterparty_id: Some(cp.id.clone()),
        receive_stacks: vec![StackLine {
            sku: quiet_sku,
            qty: 1,
        }],
        profile_topup_cents: quiet_required,
        ..QuietDealRequest::default()
    };
    let deal = world
        .create_quiet_deal(&alice, &quiet_req, world.world_time_ms)
        .expect("quiet deal");
    let settled_deal = if deal.status == QuietDealStatus::Countered {
        world
            .accept_quiet_deal(&alice, &deal.id, world.world_time_ms)
            .expect("accept quiet counter")
    } else {
        deal
    };
    assert_eq!(settled_deal.status, QuietDealStatus::Settled);
    assert_scope_light(&world, "quiet settlement");
    // Bundle lot escrow + settlement.
    let unique_sku = world
        .catalog
        .skus
        .iter()
        .find(|(sku, meta)| !meta.stackable && world.is_sku_tradable(sku))
        .map(|(sku, _)| sku.clone())
        .expect("unique tradable");
    let instance_id = world
        .mint_instance(
            &bob,
            &unique_sku,
            10_000,
            None,
            None,
            10_000,
            "test",
            None,
            None,
        )
        .expect("bob unique");
    world
        .mint_stack(&bob, &sku, 4, 800, "test_seed", None, None)
        .expect("bob bundle stack");
    let bundle_req = CreateBundleRequest {
        instances: vec![instance_id],
        stacks: vec![StackLine {
            sku: sku.clone(),
            qty: 2,
        }],
        price_cents: 5_000,
        duration_days: 2,
        title: "Settlement bundle".to_string(),
        description: "Conservation bundle".to_string(),
    };
    let lot = world
        .create_bundle_lot(&bob, &bundle_req, world.world_time_ms)
        .expect("bundle lot");
    assert_eq!(lot.status, LotStatus::Live);
    assert_scope_light(&world, "lot escrow");
    let sold = world
        .buy_lot_now(&carol, &lot.id, world.world_time_ms)
        .expect("buy lot");
    assert_eq!(sold.status, LotStatus::Settled);
    assert_scope_light(&world, "lot settlement");
    // Vault buyback update preserves intake and margin guard.
    world
        .mint_stack(&carol, &sku, 2, 400, "test_seed", None, None)
        .expect("carol stack");
    world.advance_ticks(7);
    let carol_stack = world
        .owned_stacks(&carol)
        .into_iter()
        .find(|stack| stack.sku == sku)
        .expect("carol owned stack");
    let buyback_req = BuybackRequest {
        items: vec![BuybackLineRequest {
            instance_id: None,
            sku: Some(sku.clone()),
            qty: Some(1),
            stack_id: Some(carol_stack.id.clone()),
        }],
    };
    let preview = world
        .preview_buyback(&carol, &buyback_req)
        .expect("buyback preview");
    assert!(preview.total_cents > 0);
    let executed = world
        .execute_buyback(&carol, &buyback_req, world.world_time_ms)
        .expect("buyback execution");
    assert_eq!(
        executed
            .sold_stacks
            .iter()
            .map(|line| line.qty)
            .sum::<u64>(),
        1
    );
    assert!(
        world.vault.promos.iter().any(|entry| entry.id == promo.id)
            && world.vault_active_promo(&sku).is_some(),
        "promo record/active state must survive buyback; now={} promos={:?}",
        world.world_time_ms,
        world
            .vault
            .promos
            .iter()
            .filter(|entry| entry.sku == sku)
            .map(|entry| (
                entry.id.clone(),
                entry.qty_sold,
                entry.qty_limit,
                entry.start_at_ms,
                entry.end_at_ms
            ))
            .collect::<Vec<_>>()
    );
    assert_scope_ok(&world, "cross venue settlements");
}

#[test]
fn credit_loan_liquidation_and_deadline_settlement_preserve_invariants() {
    let (mut world, _) = common::market_world(T0);
    let actor = funded_profile(&mut world, "Credit Invariant Actor");
    let unique = world
        .catalog
        .skus
        .iter()
        .filter(|(_, meta)| !meta.stackable && meta.seed_price_cents >= 2_000)
        .min_by_key(|(_, meta)| meta.seed_price_cents)
        .map(|(sku, _)| sku.clone())
        .expect("unique sku");
    let stack_sku = world
        .catalog
        .skus
        .iter()
        .filter(|(_, meta)| meta.stackable && meta.seed_price_cents >= 500)
        .min_by_key(|(_, meta)| meta.seed_price_cents)
        .map(|(sku, _)| sku.clone())
        .expect("stack sku");
    let instance = world
        .mint_instance(
            &actor, &unique, 100_000, None, None, 10_000, "test", None, None,
        )
        .expect("collateral instance");
    world
        .mint_stack(&actor, &stack_sku, 10, 20_000, "test", None, None)
        .expect("collateral stack");
    assert_scope_light(&world, "credit before collateral");
    world
        .add_credit_collateral(
            &actor,
            &CreditCollateralRequest {
                instance_ids: vec![instance],
                stacks: vec![StackLine {
                    sku: stack_sku.clone(),
                    qty: 10,
                }],
            },
            T0,
        )
        .expect("add collateral");
    assert_scope_light(&world, "credit collateral locked");
    let summary = world.credit_summary(&actor);
    let principal = (summary.credit_limit_cents / 2).max(1);
    let borrowed = world
        .borrow_credit(
            &actor,
            &CreditBorrowRequest {
                principal_cents: principal,
                ..Default::default()
            },
            T0,
        )
        .expect("borrow");
    assert!(borrowed.principal_cents > 0);
    assert_scope_light(&world, "credit borrowed");
    world.market.ensure_state(&unique).expect("unique state");
    world.market.ensure_state(&stack_sku).expect("stack state");
    let collateral_value = world.credit_account_collateral_values(&actor).0;
    let factor =
        engine::valuation::mul_div_sat(principal * 10_000 / 7_000, 10_000, collateral_value)
            .clamp(1, 9_999);
    crash_fvm(&mut world, &unique, factor);
    crash_fvm(&mut world, &stack_sku, factor);
    let margin_tick = T0 + 300_000;
    world.on_credit_tick(margin_tick);
    let loan = world.credit_summary(&actor).loan.expect("loan remains");
    assert!(loan.margin_deadline_ms.is_some());
    assert_scope_light(&world, "credit margin call");
    let deadline = loan.margin_deadline_ms.expect("margin deadline");
    world.credit_sync_actor(&actor, deadline);
    world.on_credit_tick(deadline);
    assert!(
        world
            .credit_history(&actor)
            .iter()
            .any(|entry| entry.kind == "liquidation"),
        "deadline liquidation must record history"
    );
    assert!(world.credit_summary(&actor).loan.is_none());
    assert_eq!(world.credit_account_collateral_values(&actor).0, 0);
    assert_eq!(world.credit.total_bad_debt_cents, 0);
    assert_scope_ok(&world, "credit liquidation settled");
}

fn small_population_config(config: &mut GameConfig) {
    config.simulation.population.include_founders = false;
    config.simulation.population.bands = [
        ("market_maker", 2_u32),
        ("flipper", 1),
        ("sniper", 1),
        ("collector_fund", 1),
        ("whale", 1),
        ("casual_cohort", 1),
        ("unboxer_alchemist", 1),
        ("analyst", 1),
    ]
    .into_iter()
    .map(|(archetype, count)| (archetype.to_string(), count))
    .collect();
    config.simulation.population.max_active = 32;
    config.simulation.population.max_archived = 32;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
struct RandomHarnessStats {
    operations: u64,
    market_fills: u64,
    orders_placed: u64,
    cancels: u64,
    checkouts: u64,
    buybacks: u64,
    wanted_fills: u64,
    invariant_checks: u64,
    invariant_samples: u64,
}

fn run_randomized_command_harness(world: &mut World) -> RandomHarnessStats {
    let sku = "sticker-103_stack".to_string();
    ensure_house_stack(world, &sku, 30);
    let alice = funded_profile(world, "Random Alice");
    let bob = funded_profile(world, "Random Bob");
    let carol = funded_profile(world, "Random Carol");
    for (owner, qty) in [(&alice, 30), (&bob, 30), (&carol, 20)] {
        world
            .mint_stack(owner, &sku, qty, 100, "test_seed", None, None)
            .expect("random seed stack");
    }
    world
        .create_vault_promo(
            &sku,
            "scheduled",
            5_000,
            500,
            world.world_time_ms,
            world.world_time_ms + DAY,
        )
        .expect("random promo");
    let actors = [alice, bob, carol];
    let mut rng = StreamRng::from_seed(0xC0FF_EE37);
    let mut stats = RandomHarnessStats::default();
    for op_index in 0..24_u64 {
        let actor = actors[rng.pick_index(actors.len()).expect("actor")].clone();
        let ticks = rng.below(3);
        if ticks > 0 {
            world.advance_ticks(ticks);
        }
        let mut choice = rng.below(14);
        if op_index == 5 {
            choice = 12;
        }
        let now = world.world_time_ms;
        match choice {
            0..=2 => {
                let reference = world
                    .quote(&sku, None)
                    .map_or(1_000, |quote| quote.reference_price_cents.max(1));
                let request = OrderRequest {
                    kind: "market".to_string(),
                    side: "buy".to_string(),
                    sku: sku.clone(),
                    qty: 1,
                    max_price_per_unit_cents: Some(reference.saturating_mul(2).max(1)),
                    ..OrderRequest::default()
                };
                if let Ok(preview) = world.preview_order(&actor, &request)
                    && preview.immediate_fill_qty > 0
                    && let Some(confirm) = preview.confirm_price_cents
                {
                    let filled = world.place_order(
                        &actor,
                        &OrderRequest {
                            max_price_per_unit_cents: Some(confirm),
                            ..request
                        },
                        now,
                    );
                    if filled.is_ok_and(|outcome| !outcome.trades.is_empty()) {
                        stats.market_fills += 1;
                    }
                }
            }
            3..=4 => {
                let reference = world
                    .quote(&sku, None)
                    .map_or(1_000, |quote| quote.reference_price_cents.max(1));
                let request = OrderRequest {
                    kind: "market".to_string(),
                    side: "sell".to_string(),
                    sku: sku.clone(),
                    qty: 1,
                    min_price_per_unit_cents: Some(1),
                    ..OrderRequest::default()
                };
                if let Ok(preview) = world.preview_order(&actor, &request)
                    && preview.immediate_fill_qty > 0
                    && let Some(confirm) = preview.confirm_price_cents
                {
                    let filled = world.place_order(
                        &actor,
                        &OrderRequest {
                            min_price_per_unit_cents: Some(confirm.min(reference.max(1))),
                            ..request
                        },
                        now,
                    );
                    if filled.is_ok_and(|outcome| !outcome.trades.is_empty()) {
                        stats.market_fills += 1;
                    }
                }
            }
            5..=6 => {
                let reference = world
                    .quote(&sku, None)
                    .map_or(1_000, |quote| quote.reference_price_cents.max(1));
                let price = reference.saturating_mul(2).max(2);
                if world
                    .place_order(
                        &actor,
                        &OrderRequest {
                            kind: "limit".to_string(),
                            side: "sell".to_string(),
                            sku: sku.clone(),
                            price_cents: Some(price),
                            qty: 1,
                            ..OrderRequest::default()
                        },
                        now,
                    )
                    .is_ok()
                {
                    stats.orders_placed += 1;
                }
            }
            7..=8 => {
                let reference = world
                    .quote(&sku, None)
                    .map_or(1_000, |quote| quote.reference_price_cents.max(1));
                let price = (reference / 4).max(1);
                if world
                    .place_order(
                        &actor,
                        &OrderRequest {
                            kind: "limit".to_string(),
                            side: "buy".to_string(),
                            sku: sku.clone(),
                            price_cents: Some(price),
                            qty: 1,
                            ..OrderRequest::default()
                        },
                        now,
                    )
                    .is_ok()
                {
                    stats.orders_placed += 1;
                }
            }
            9 => {
                let owned: Vec<String> = world
                    .market
                    .orders
                    .values()
                    .filter(|order| order.owner_id == actor && order.status.is_open())
                    .map(|order| order.id.clone())
                    .collect();
                if let Some(index) = rng.pick_index(owned.len())
                    && world.cancel_order(&actor, &owned[index], now).is_ok()
                {
                    stats.cancels += 1;
                }
            }
            10..=11 => {
                if let Ok(quote) = sku_quote(world, &sku, Some(&actor))
                    && quote.sale_cents > 0
                {
                    let request = CheckoutRequest {
                        items: vec![CheckoutLineRequest {
                            instance_id: None,
                            sku: Some(sku.clone()),
                            qty: Some(1),
                            expected_unit_price_cents: Some(quote.sale_cents),
                        }],
                        expected_total_cents: Some(quote.sale_cents),
                        accept_changed: true,
                    };
                    if world.execute_checkout(&actor, &request, now).is_ok() {
                        stats.checkouts += 1;
                    }
                }
            }
            12 => {
                let owned: Vec<(String, String)> = world
                    .owned_stacks(&actor)
                    .into_iter()
                    .filter(|stack| stack.qty > 0 && stack.unlock_at_ms.is_none_or(|ts| ts <= now))
                    .map(|stack| (stack.id.clone(), stack.sku.clone()))
                    .collect();
                if let Some(index) = rng.pick_index(owned.len()) {
                    let (stack_id, sku) = owned[index].clone();
                    let request = BuybackRequest {
                        items: vec![BuybackLineRequest {
                            instance_id: None,
                            sku: Some(sku),
                            qty: Some(1),
                            stack_id: Some(stack_id),
                        }],
                    };
                    if let Ok(executed) = world.execute_buyback(&actor, &request, now)
                        && executed
                            .sold_stacks
                            .iter()
                            .map(|line| line.qty)
                            .sum::<u64>()
                            > 0
                    {
                        stats.buybacks += 1;
                    }
                }
            }
            _ => {
                let reference = world
                    .quote(&sku, None)
                    .map_or(1_000, |quote| quote.reference_price_cents.max(1));
                if let Ok(ad) = world.create_wanted_ad(
                    &actor,
                    &WantedAdRequest {
                        criteria: WantedCriteria {
                            sku: Some(sku.clone()),
                            ..WantedCriteria::default()
                        },
                        quantity: 1,
                        price_per_unit_cents: reference.saturating_mul(2).max(1),
                        partial_fill: false,
                        duration_ms: Some(DAY),
                        title: "Random wanted".to_string(),
                    },
                    now,
                ) {
                    let seller = actors
                        .iter()
                        .find(|candidate| **candidate != actor)
                        .expect("other actor")
                        .clone();
                    if world
                        .fulfill_wanted_ad(
                            &seller,
                            &ad.id,
                            &WantedFulfillRequest {
                                instance_ids: Vec::new(),
                                stacks: vec![StackLine {
                                    sku: sku.clone(),
                                    qty: 1,
                                }],
                            },
                            now,
                        )
                        .is_ok()
                    {
                        stats.wanted_fills += 1;
                    }
                }
            }
        }
        stats.operations += 1;
        if !op_index.is_multiple_of(2) || op_index + 1 == 24 {
            let mut scope = InvariantScope::explicit([sku.clone()]);
            scope.check_ledger_storage = false;
            let report = check_world(world, &scope);
            if !report.passed() {
                let failures: Vec<String> = report
                    .checks
                    .iter()
                    .filter(|check| !check.passed)
                    .map(|check| format!("{}: {:?}", check.id, check.failure))
                    .collect();
                panic!(
                    "random operation {op_index} choice {choice} failed invariants: {failures:?}"
                );
            }
            stats.invariant_checks += 1;
            stats.invariant_samples = stats.invariant_samples.saturating_add(report.total_samples);
        }
    }
    stats
}

#[test]
fn randomized_command_harness_preserves_invariants_and_replays_deterministically() {
    let (mut world_a, catalog_a, content_a) = enabled_world_with(738, small_population_config);
    let (mut world_b, _, _) = enabled_world_with(738, small_population_config);
    let stats_a = run_randomized_command_harness(&mut world_a);
    let stats_b = run_randomized_command_harness(&mut world_b);
    assert_eq!(stats_a, stats_b, "replay must execute identical commands");
    assert_eq!(stats_a.operations, 24);
    assert!(
        stats_a.market_fills > 0
            && stats_a.orders_placed > 0
            && stats_a.cancels > 0
            && stats_a.checkouts > 0
            && stats_a.buybacks > 0
            && stats_a.wanted_fills > 0,
        "random harness must exercise fills/orders/cancels/vault/buyback/wanted: {stats_a:?}"
    );
    let snapshot_a = world_a.to_snapshot_value().expect("snapshot a");
    let snapshot_b = world_b.to_snapshot_value().expect("snapshot b");
    assert_eq!(
        snapshot_a, snapshot_b,
        "deterministic replay snapshots match"
    );
    let decoded = World::from_snapshot_value(snapshot_a.clone()).expect("decode snapshot");
    assert_eq!(
        decoded.to_snapshot_value().expect("re-encode decoded"),
        snapshot_a,
        "snapshot round-trip must preserve state"
    );
    let mut loaded = decoded;
    loaded
        .hydrate_loaded_snapshot(&catalog_a, &content_a)
        .expect("hydrate snapshot");
    assert_eq!(loaded.economy, world_a.economy);
    assert_eq!(loaded.supply_ledger, world_a.supply_ledger);
    assert_eq!(loaded.market.orders, world_a.market.orders);
    assert_eq!(loaded.inventory.instances, world_a.inventory.instances);
    assert_eq!(loaded.inventory.stacks, world_a.inventory.stacks);
    assert_eq!(loaded.vault.promos, world_a.vault.promos);
    assert_eq!(loaded.credit, world_a.credit);
    assert_eq!(loaded.wanted, world_a.wanted);
    assert_eq!(loaded.lots, world_a.lots);
    assert_eq!(loaded.tape, world_a.tape);
    assert_scope_ok_with(&loaded, "snapshot roundtrip", 8);
    assert_scope_ok_with(&world_a, "random final world", 8);
    eprintln!(
        "randomized account-liquidity harness: ops={} fills={} orders={} cancels={} checkouts={} buybacks={} wanted_fills={} invariant_checks={} samples={}",
        stats_a.operations,
        stats_a.market_fills,
        stats_a.orders_placed,
        stats_a.cancels,
        stats_a.checkouts,
        stats_a.buybacks,
        stats_a.wanted_fills,
        stats_a.invariant_checks,
        stats_a.invariant_samples
    );
}

#[test]
fn near_promo_expiry_and_simultaneous_derived_quote_selection_hold_caps_and_capacity() {
    let (mut world, _, _) = enabled_world_with(739, small_population_config);
    let alice = funded_profile(&mut world, "Simultaneous Alice");
    let bob = funded_profile(&mut world, "Simultaneous Bob");
    let sku = "sticker-103_stack".to_string();
    ensure_house_stack(&mut world, &sku, 20);
    let now = world.world_time_ms;
    let tick = world.rules.tick_ms.max(1);
    let promo = world
        .create_vault_promo(
            &sku,
            "scheduled",
            5_000,
            100,
            now,
            now.saturating_add(tick.saturating_mul(4)),
        )
        .expect("near-expiry promo");
    let sale = sku_quote(&world, &sku, Some(&alice))
        .expect("promo quote")
        .sale_cents;
    let desired = sale.saturating_mul(4).max(1);
    let overhang = i64::try_from(world.rules.promos.promo_overhang_ms).unwrap_or(0);
    let cap_before_expiry =
        world.promo_aware_max_buy_price_at(&sku, desired, promo.end_at_ms.saturating_sub(1));
    assert!(
        cap_before_expiry <= sale,
        "near-expiry automated cap {cap_before_expiry} exceeds promo sale {sale}"
    );
    let cap_at_end = world.promo_aware_max_buy_price_at(&sku, desired, promo.end_at_ms);
    let cap_mid = world.promo_aware_max_buy_price_at(
        &sku,
        desired,
        promo.end_at_ms.saturating_add(overhang / 2),
    );
    let cap_after =
        world.promo_aware_max_buy_price_at(&sku, desired, promo.end_at_ms.saturating_add(overhang));
    assert!(cap_at_end <= cap_mid && cap_mid <= cap_after);
    assert!(cap_after <= desired);
    if promo.end_at_ms.saturating_add(overhang) > promo.end_at_ms {
        assert_eq!(
            cap_after, desired,
            "cooling ramp reaches desired cap at window end"
        );
    }
    let book = world.liquidity_book(&sku).expect("near-expiry book");
    for level in &book.bids {
        assert!(
            level.price_cents <= sale,
            "desk bid {} above promo retail ask {sale}",
            level.price_cents
        );
    }
    assert_scope_light(&world, "near promo expiry");
    // Two buyers select the same executable derived ask quote id. The first
    // fill invalidates the quote generation; the second cannot double-fill or
    // overcommit the desk reservation.
    let ask = world
        .liquidity_book(&sku)
        .expect("book")
        .asks
        .into_iter()
        .next()
        .expect("derived ask");
    assert!(ask.executable && ask.price_cents > 0);
    let request = OrderRequest {
        kind: "market".to_string(),
        side: "buy".to_string(),
        sku: sku.clone(),
        qty: 1,
        max_price_per_unit_cents: Some(ask.price_cents),
        quote_id: Some(ask.quote_id.clone()),
        ..OrderRequest::default()
    };
    let first = world
        .place_order(&alice, &request, world.world_time_ms)
        .expect("first selected fill");
    assert_ne!(first.trades.len(), 0);
    let before_stale = world.clone();
    let err = world
        .place_order(&bob, &request, world.world_time_ms)
        .expect_err("concurrent stale quote selection must conflict");
    assert!(
        matches!(err, WorldError::MarketQuoteStale { .. }),
        "{err:?}"
    );
    assert_eq!(world, before_stale, "stale selection must not mutate world");
    assert_scope_light(&world, "simultaneous derived quote");
    // Tick past promo expiry and ensure cooling caps/books remain bounded.
    world.advance_ticks(4);
    assert!(
        world
            .vault_active_promo_at(&sku, world.world_time_ms)
            .is_none(),
        "promo must be expired after its end tick"
    );
    let book_after = world.liquidity_book(&sku).expect("book after expiry");
    for level in &book_after.bids {
        assert!(
            level.price_cents <= desired,
            "post-promo desk bid {} exceeds desired cap {desired}",
            level.price_cents
        );
    }
    assert_scope_ok_with(&world, "near promo expired", 16);
}

#[test]
fn full_catalog_staged_1000_agent_world_passes_bounded_invariants() {
    let (catalog, mut content) = common::load_catalog_and_content(&common::repository_data_dir());
    content.config.simulation.population.enabled = true;
    content.config.simulation.population.include_founders = false;
    content.config.simulation.population.bands =
        domain::content::config::default_population_bands();
    content.config.simulation.population.stress_multiplier_bps = 10_000;
    content.config.simulation.population.max_active = 2_000;
    content.config.simulation.population.max_archived = 4_000;
    let scheduler = &mut content.config.simulation.scheduler;
    scheduler.agent_actions_per_tick = 100;
    scheduler.max_actions_per_agent_per_tick = 1;
    scheduler.max_actions_per_archetype_per_tick = 60;
    scheduler.max_actions_per_venue_per_tick = 80;
    scheduler.fairness_window_ticks = 20;
    let config = content.config.clone();
    let mut world = initialize_new_world(&catalog, &content, &config, 790, T0).expect("world");
    assert_eq!(world.generated_active_agent_count(), 1_000);
    assert!(world.bots.active_count() >= 1_000);
    let trader = funded_profile(&mut world, "Staged 1k Trader");
    let sku = world
        .catalog
        .skus
        .iter()
        .find(|(sku, meta)| {
            meta.stackable && world.is_sku_tradable(sku) && world.is_sku_retail_sellable(sku)
        })
        .map(|(sku, _)| sku.clone())
        .expect("tradable stackable sku");
    ensure_house_stack(&mut world, &sku, 4);
    let book = world.liquidity_book(&sku).expect("derived book");
    assert!(
        book.executable,
        "staged world must expose executable quotes"
    );
    let ask = book.asks[0].clone();
    let filled = world
        .place_order(
            &trader,
            &OrderRequest {
                kind: "market".to_string(),
                side: "buy".to_string(),
                sku: sku.clone(),
                qty: 1,
                max_price_per_unit_cents: Some(ask.price_cents),
                quote_id: Some(ask.quote_id.clone()),
                ..OrderRequest::default()
            },
            world.world_time_ms,
        )
        .expect("staged 1k executable quote fill");
    assert_ne!(filled.trades.len(), 0);
    assert_eq!(filled.order.filled_qty, 1);
    world.advance_ticks(2);
    let scope = InvariantScope::sampled(&world, 24);
    let report = check_world(&world, &scope);
    if !report.passed() {
        let failures: Vec<String> = report
            .checks
            .iter()
            .filter(|check| !check.passed)
            .map(|check| format!("{}: {:?}", check.id, check.failure))
            .collect();
        panic!("full catalog 1k staged invariant failures: {failures:?}");
    }
    assert_eq!(report.checks_run, INVARIANT_REGISTRY.len());
    assert_world(&world, &scope).expect("assert_world matches report");
    eprintln!(
        "full-catalog 1k staged world: active={} scope_skus={} checks={} samples={}",
        world.bots.active_count(),
        report.scope_skus,
        report.checks_run,
        report.total_samples
    );
}
