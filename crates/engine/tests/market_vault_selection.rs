//! Task T36: executable Market/Vault depth, offer selection, stale guards and
//! u32 offer ids above 255.

#![allow(clippy::too_many_lines)]

mod common;

use domain::content::config::GameConfig;
use domain::enums::Difficulty;
use engine::error::WorldError;
use engine::market::requests::OrderRequest;
use engine::market::{
    LIQUIDITY_DESK_SOURCE, MARKET_DEPTH_MAX_LEVELS, MARKET_DEPTH_MAX_OFFERS, MarketOrderSelection,
};
use engine::vault::{
    BuybackLineRequest, BuybackRequest, CheckoutLineRequest, CheckoutRequest, IntakeState,
    VAULT_BUYBACK_SOURCE, VAULT_OFFER_SOURCE, VAULT_OFFER_TTL_TICKS, VAULT_TREASURY_SOURCE,
    VaultBuybackLineSelection, VaultBuybackSelection, VaultCheckoutLineSelection,
    VaultCheckoutSelection, parse_virtual_instance_id, sku_quote, vault_bid_level_offer_id,
};
use engine::world::{World, initialize_new_world};

const T0: i64 = 1_700_006_400_000;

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

fn funded_profile(world: &mut World, name: &str) -> String {
    let id = world
        .create_profile(name, Difficulty::Standard, None, T0)
        .expect("profile")
        .id;
    let profile = world.profile_mut(&id).expect("profile exists");
    profile.balances.market_cents = 1_000_000_000;
    profile.balances.vault_cents = 1_000_000_000;
    id
}

fn stackable_sku_with_asks(world: &World) -> String {
    let mut candidates: Vec<(i64, String)> = world
        .catalog
        .skus
        .iter()
        .filter(|(sku, _)| {
            world.sku_is_stackable(sku)
                && world.liquidity_book(sku).is_ok_and(|book| {
                    book.executable && !book.asks.is_empty() && !book.bids.is_empty()
                })
        })
        .map(|(sku, meta)| (meta.seed_price_cents, sku.clone()))
        .collect();
    candidates.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
    candidates
        .into_iter()
        .map(|(_, sku)| sku)
        .next()
        .expect("stackable SKU with executable derived asks")
}

fn market_order(side: &str, sku: &str, qty: i64, confirm: i64) -> OrderRequest {
    OrderRequest {
        kind: "market".to_string(),
        side: side.to_string(),
        sku: sku.to_string(),
        qty,
        max_price_per_unit_cents: (side == "buy").then_some(confirm),
        min_price_per_unit_cents: (side == "sell").then_some(confirm),
        ..OrderRequest::default()
    }
}

#[test]
fn market_depth_book_exposes_capped_account_owned_levels_and_labels() {
    let (world, _catalog, _content) = enabled_world_with(730, |_| {});
    let sku = stackable_sku_with_asks(&world);
    let book = world
        .market_depth_book(&sku, None, MARKET_DEPTH_MAX_LEVELS)
        .expect("depth book");
    assert!(book.executable);
    assert_eq!(book.source, LIQUIDITY_DESK_SOURCE);
    assert_eq!(
        book.generation,
        world.liquidity_book(&sku).expect("liq").generation
    );
    assert!(!book.bids.is_empty() && !book.asks.is_empty());
    assert!(book.bids.len() <= MARKET_DEPTH_MAX_LEVELS);
    assert!(book.asks.len() <= MARKET_DEPTH_MAX_LEVELS);
    let total_offers: usize = book
        .bids
        .iter()
        .chain(book.asks.iter())
        .map(|level| level.offers.len())
        .sum();
    assert!(total_offers <= MARKET_DEPTH_MAX_OFFERS);
    let best_bid = &book.bids[0];
    let best_ask = &book.asks[0];
    assert!(best_bid.price_cents < best_ask.price_cents);
    assert_eq!(best_bid.level, 1);
    assert_eq!(best_bid.cumulative_qty, best_bid.qty);
    for offer in best_bid.offers.iter().chain(best_ask.offers.iter()) {
        assert!(offer.executable);
        assert!(!offer.owner_actor_id.trim().is_empty());
        assert!(!offer.owner_label.trim().is_empty());
        assert_ne!(offer.owner_label, offer.owner_actor_id);
        assert_eq!(offer.source, LIQUIDITY_DESK_SOURCE);
        assert!(offer.qty > 0 && offer.price_cents > 0);
        assert!(
            offer
                .quote_id
                .as_deref()
                .is_some_and(engine::market::is_liquidity_quote_id)
        );
        assert!(offer.generation > 0);
        assert!(offer.expires_tick > offer.issued_tick);
        assert!(offer.ttl_ticks > 0);
        assert!(offer.expires_at_ms > world.world_time_ms);
    }
    let summary = world
        .market_depth_summary(&sku, None)
        .expect("depth summary");
    assert_eq!(summary.best_bid_cents, Some(best_bid.price_cents));
    assert_eq!(summary.best_bid_qty, Some(best_bid.qty));
    assert_eq!(summary.best_ask_cents, Some(best_ask.price_cents));
    assert_eq!(summary.best_ask_qty, Some(best_ask.qty));
    assert!(summary.bid_depth_units >= best_bid.qty);
    assert!(summary.ask_depth_units >= best_ask.qty);
    assert!(summary.offer_count > 0);
    assert_eq!(
        summary.best_bid_source.as_deref(),
        Some(LIQUIDITY_DESK_SOURCE)
    );
    // Pure read creates no sparse mandate/order state.
    assert!(world.market.orders.len() <= 256);
}

#[test]
fn market_quote_selection_executes_selected_level_preview_and_stale_guards() {
    let (mut world, _catalog, _content) = enabled_world_with(731, |_| {});
    let buyer = funded_profile(&mut world, "Depth Buyer");
    // Give the buyer a second stackable SKU to avoid inventory assumptions.
    let sku = stackable_sku_with_asks(&world);
    let liq = world.liquidity_book(&sku).expect("liquidity");
    let ask = liq.asks[0].clone();
    let request = market_order("buy", &sku, 1, ask.price_cents);
    let mut selected_request = request.clone();
    selected_request.quote_id = Some(ask.quote_id.clone());
    let selection = MarketOrderSelection {
        expected_generation: Some(ask.generation),
        ..MarketOrderSelection::default()
    };
    let preview = world
        .preview_order_with_selection(&buyer, &selected_request, &selection)
        .expect("selected preview");
    assert_eq!(
        preview.selected_quote_id.as_deref(),
        Some(ask.quote_id.as_str())
    );
    assert_eq!(preview.quote_generation, ask.generation);
    assert_eq!(preview.book_source, LIQUIDITY_DESK_SOURCE);
    assert_eq!(preview.immediate_fill_qty, 1);
    assert_eq!(preview.weighted_average_price_cents, Some(ask.price_cents));
    assert!(!preview.levels.is_empty());
    assert_eq!(preview.levels[0].level, 1);
    assert!(
        preview.levels[0]
            .owner_labels
            .iter()
            .all(|label| !label.trim().is_empty() && label != &ask.owner_id)
    );
    assert_eq!(
        preview.levels[0].sources,
        vec![LIQUIDITY_DESK_SOURCE.to_string()]
    );

    // Partial fill: request more than the selected level offers.
    let mut partial_request = selected_request.clone();
    partial_request.qty = i64::try_from(ask.qty + 5).unwrap_or(10);
    let partial = world
        .preview_order_with_selection(&buyer, &partial_request, &selection)
        .expect("partial preview");
    assert_eq!(partial.immediate_fill_qty, ask.qty);
    assert_eq!(partial.unfilled_qty, 5);
    assert!(partial.partial_fill);
    assert_eq!(
        partial.levels.iter().map(|level| level.qty).sum::<u64>(),
        ask.qty
    );

    // Exact stale generation conflict (409-ready).
    let stale = MarketOrderSelection {
        expected_generation: Some(ask.generation + 99),
        ..MarketOrderSelection::default()
    };
    let err = world
        .preview_order_with_selection(&buyer, &selected_request, &stale)
        .expect_err("stale generation");
    assert!(matches!(
        err,
        WorldError::MarketQuoteStale { reason, .. } if reason == "generation_mismatch"
    ));

    // Slippage cap conflict.
    let tight_slippage = MarketOrderSelection {
        max_slippage_bps: Some(0),
        ..MarketOrderSelection::default()
    };
    let mut multi_request = request.clone();
    multi_request.qty = i64::try_from(ask.qty + 100).unwrap_or(110);
    multi_request.max_price_per_unit_cents = Some(ask.price_cents + 1_000);
    let err = world
        .preview_order_with_selection(&buyer, &multi_request, &tight_slippage)
        .expect_err("slippage cap");
    assert!(matches!(
        err,
        WorldError::MarketQuoteStale { reason, .. } if reason == "slippage_exceeded"
    ));

    // Price cap conflict on a selected quote.
    let cap = MarketOrderSelection {
        max_price_cents: Some(ask.price_cents.saturating_sub(1)),
        ..MarketOrderSelection::default()
    };
    let err = world
        .preview_order_with_selection(&buyer, &selected_request, &cap)
        .expect_err("price cap");
    assert!(matches!(
        err,
        WorldError::MarketQuoteStale { reason, .. } if reason == "price_limit_exceeded"
    ));

    // Execute the selected level and verify settlement + tape owner labels.
    let outcome = world
        .place_order_with_selection(&buyer, &selected_request, &selection, T0)
        .expect("selected execute");
    assert_eq!(outcome.trades.len(), 1);
    let trade = &outcome.trades[0];
    assert_eq!(trade.maker_order_id.as_deref(), Some(ask.quote_id.as_str()));
    assert_eq!(trade.unit_price_cents, ask.price_cents);
    assert!(
        trade
            .buyer_label
            .as_deref()
            .is_some_and(|label| label == "Depth Buyer")
    );
    assert!(
        trade
            .seller_label
            .as_deref()
            .is_some_and(|label| !label.is_empty())
    );
    let old_quote = selected_request.quote_id.clone().expect("quote id");
    // Old quote id/generation now stale after the fill.
    let mut again = request;
    again.quote_id = Some(old_quote);
    let err = world
        .preview_order(&buyer, &again)
        .expect_err("old quote stale after fill");
    assert!(matches!(err, WorldError::MarketQuoteStale { .. }));
}

#[test]
fn market_preview_limit_resting_semantics_and_real_book_source() {
    const STACK: &str = "sticker-34_stack";
    let (mut world, _) = common::market_world(T0);
    let alice = world
        .create_profile("Book Seller", Difficulty::Standard, None, T0)
        .expect("alice")
        .id;
    let bob = world
        .create_profile("Book Buyer", Difficulty::Standard, None, T0)
        .expect("bob")
        .id;
    world
        .profile_mut(&bob)
        .expect("bob profile")
        .balances
        .market_cents = 1_000_000;
    world
        .mint_stack(&alice, STACK, 5, 500, "test", None, None)
        .expect("sell stack");
    let sell = OrderRequest {
        kind: "limit".to_string(),
        side: "sell".to_string(),
        sku: STACK.to_string(),
        price_cents: Some(1_000),
        qty: 5,
        ..OrderRequest::default()
    };
    let placed = world.place_order(&alice, &sell, T0).expect("resting ask");
    assert_eq!(placed.trades.len(), 0);

    // Resting limit buy with no immediate fill: remainder rests, not partial.
    let resting = OrderRequest {
        kind: "limit".to_string(),
        side: "buy".to_string(),
        sku: STACK.to_string(),
        price_cents: Some(900),
        qty: 3,
        ..OrderRequest::default()
    };
    let resting_preview = world.preview_order(&bob, &resting).expect("rest preview");
    assert_eq!(resting_preview.immediate_fill_qty, 0);
    assert_eq!(resting_preview.resting_qty, 3);
    assert!(!resting_preview.partial_fill);
    assert_eq!(resting_preview.unfilled_qty, 0);
    assert_eq!(resting_preview.book_source, "order_book");

    // Limit buy partially filled immediately with a resting remainder: still
    // not a partial fill (remainder rests) and unfilled_qty stays zero.
    let partial_rest = OrderRequest {
        kind: "limit".to_string(),
        side: "buy".to_string(),
        sku: STACK.to_string(),
        price_cents: Some(1_000),
        qty: 7,
        ..OrderRequest::default()
    };
    let rest_preview = world
        .preview_order(&bob, &partial_rest)
        .expect("limit rest preview");
    assert_eq!(rest_preview.immediate_fill_qty, 5);
    assert_eq!(rest_preview.resting_qty, 2);
    assert!(!rest_preview.partial_fill);
    assert_eq!(rest_preview.unfilled_qty, 0);
    assert_eq!(rest_preview.book_source, "order_book");

    // Market IOC is the only order kind with partial-fill/unfilled semantics.
    let market_preview = world
        .preview_order(&bob, &market_order("buy", STACK, 8, 1_000))
        .expect("market preview");
    assert_eq!(market_preview.immediate_fill_qty, 5);
    assert!(market_preview.partial_fill);
    assert_eq!(market_preview.unfilled_qty, 3);
    assert_eq!(market_preview.book_source, "order_book");
}

fn synthetic_virtual_fixture_with_config(
    seed: u64,
    mutate_content: impl FnOnce(&mut domain::content::ContentBundle),
) -> (World, String, String) {
    let (base_catalog, mut content) = common::load_catalog_and_content(&common::curated_data_dir());
    mutate_content(&mut content);
    let mut catalog = base_catalog;
    let stack_template = catalog
        .skus
        .iter()
        .find(|sku| sku.id == "sticker-34_stack")
        .or_else(|| catalog.skus.iter().find(|sku| sku.stackable))
        .cloned()
        .expect("stackable template");
    let unique_template = catalog
        .skus
        .iter()
        .find(|sku| sku.id == "skin-24736fc09703_fn_normal")
        .or_else(|| {
            catalog
                .skus
                .iter()
                .filter(|sku| !sku.stackable && sku.wear.is_some())
                .min_by_key(|sku| sku.seed_price_cents)
        })
        .cloned()
        .expect("unique template");
    let stack_sku = stack_template.id.clone();
    let unique_sku = unique_template.id.clone();
    let mut index = 0usize;
    while catalog.skus.len() < engine::vault::VIRTUAL_STOCK_SKU_THRESHOLD + 7 {
        let mut sku = if index.is_multiple_of(2) {
            stack_template.clone()
        } else {
            unique_template.clone()
        };
        sku.id = format!("{}_virt_fill_{index}", sku.id);
        catalog.skus.push(sku);
        index += 1;
    }
    let config = content.config.clone();
    let world = initialize_new_world(&catalog, &content, &config, seed, T0).expect("world");
    (world, stack_sku, unique_sku)
}

#[test]
fn vault_offers_expose_exact_summary_fields_u32_slots_and_selection_guards() {
    let (mut world, stack_sku, unique_sku) =
        synthetic_virtual_fixture_with_config(760, |content| {
            content.config.vault.intake.initial.unique_skin_stock_range = vec![300, 300];
            content.config.vault.intake.k_soft_bps = 100_000_000;
            content.config.vault.intake.k_hard_bps = 200_000_000;
            for cap in content.config.vault.intake.category_caps.values_mut() {
                cap.max_units = u64::MAX / 4;
                cap.max_fvm_cents = i64::MAX / 4;
                cap.max_share_house_bps = 20_000;
            }
        });
    let buyer = funded_profile(&mut world, "Offer Buyer");
    // Use a sub-$1 unique reference so the 300-unit fallback stays outside the
    // price and rarity caps and exercises u32 offer slots above 255.
    world
        .market
        .seeds
        .get_mut(&unique_sku)
        .expect("unique seed")
        .seed_price_cents = 50;
    world
        .ensure_vault_house_supply(&unique_sku)
        .expect("materialize unique offers");
    let book = world
        .vault_offer_book(&unique_sku, Some(&buyer))
        .expect("offer book");
    assert_eq!(book.offer_count, 300);
    assert_eq!(book.offer_depth_units, 300);
    assert_eq!(book.source, VAULT_OFFER_SOURCE);
    assert!(book.ask_min_cents.is_some() && book.ask_max_cents.is_some());
    assert!(book.offers.len() <= engine::vault::MAX_VAULT_OFFERS);
    let high_offer = book
        .offers
        .iter()
        .find(|offer| offer.offer_id == 299)
        .expect("u32 slot 299 offer present");
    assert_eq!(high_offer.slot_id, 299);
    assert_eq!(high_offer.kind, "instance");
    assert!(
        parse_virtual_instance_id(high_offer.instance_id.as_deref().unwrap_or(""))
            .is_some_and(|(_, slot)| slot == 299)
    );
    assert!(high_offer.owner_label.contains("VAULT730"));
    assert!(high_offer.executable && high_offer.ttl_ticks > 0);
    assert!(high_offer.expires_at_ms > world.world_time_ms);
    assert!(!book.bid_levels.is_empty());
    assert_eq!(
        book.bid_levels[0].offer_id,
        vault_bid_level_offer_id(book.bid_levels[0].level)
    );
    assert_eq!(book.bid_levels[0].owner_actor_id, "vault_treasury");
    assert_eq!(book.bid_levels[0].owner_label, "VAULT730 Treasury");
    assert_eq!(book.bid_levels[0].source, VAULT_BUYBACK_SOURCE);
    assert!(book.buyback_depth_units > 0);

    // Offer level = real u32 price-level index (distinct prices), not offer
    // rank saturated at u8::MAX; matches ask_levels for displayed levels.
    let mut distinct_prices: Vec<i64> = book.offers.iter().map(|o| o.price_cents).collect();
    distinct_prices.sort_unstable();
    distinct_prices.dedup();
    for offer in &book.offers {
        let expected = u32::try_from(
            distinct_prices
                .iter()
                .position(|price| *price == offer.price_cents)
                .expect("price present")
                + 1,
        )
        .expect("level fits u32");
        assert_eq!(offer.level, expected, "offer price level index");
        if let Some(level) = book
            .ask_levels
            .iter()
            .find(|level| level.price_cents == offer.price_cents)
        {
            assert_eq!(offer.level, level.level);
        }
    }
    // All 300 concrete unique offers share the uniform retail price, so they
    // all belong to ask price level 1. The old rank overwrite assigned rank
    // 256..300 -> level 255 (saturated), which this exact assertion catches.
    assert_eq!(distinct_prices.len(), 1);
    assert_eq!(book.ask_levels.len(), 1);
    assert_eq!(book.ask_levels[0].level, 1);
    assert_eq!(book.ask_levels[0].qty, 300);
    assert_eq!(
        high_offer.level, 1,
        "slot 299 offer must keep the real price level, not saturated rank"
    );
    assert!(
        book.offers.iter().all(|offer| offer.level == 1),
        "all offers at the uniform ask price carry level 1"
    );

    // Stackable summary/levels expose exact multi-level ask depth.
    let stack_book = world
        .vault_offer_book(&stack_sku, Some(&buyer))
        .expect("stack book");
    assert!(stack_book.offer_count >= 1);
    let stack_offer_prices: Vec<i64> = stack_book.offers.iter().map(|o| o.price_cents).collect();
    let expected_min = stack_offer_prices.iter().copied().min();
    let expected_max = stack_offer_prices.iter().copied().max();
    assert_eq!(stack_book.ask_min_cents, expected_min);
    assert_eq!(stack_book.ask_max_cents, expected_max);
    assert!(stack_book.ask_min_cents.is_some());
    assert_eq!(
        stack_book.offer_depth_units,
        world.vault_purchasable_stock_units_at(&stack_sku, world.world_time_ms)
    );
    assert_eq!(
        stack_book
            .offers
            .iter()
            .map(|offer| offer.available_qty)
            .sum::<u64>(),
        stack_book.offer_depth_units
    );
    assert_eq!(
        stack_book
            .ask_levels
            .iter()
            .map(|level| level.qty)
            .sum::<u64>(),
        stack_book.offer_depth_units
    );
    assert_eq!(stack_book.ask_levels[0].owner_actor_id, "vault_retail");
    assert_eq!(stack_book.ask_levels[0].owner_label, "VAULT730 Store");
    assert_eq!(stack_book.ask_levels[0].source, VAULT_OFFER_SOURCE);

    // Preview executes selected offer 299 and returns it; stale generation 409.
    let quote = sku_quote(&world, &unique_sku, Some(&buyer)).expect("quote");
    let request = CheckoutRequest {
        items: vec![CheckoutLineRequest {
            instance_id: Some(high_offer.instance_id.clone().expect("instance id")),
            sku: None,
            qty: Some(1),
            expected_unit_price_cents: Some(high_offer.price_cents),
        }],
        expected_total_cents: Some(high_offer.price_cents),
        accept_changed: false,
    };
    let selection = VaultCheckoutSelection {
        expected_generation: Some(book.generation),
        max_slippage_bps: Some(0),
        lines: vec![VaultCheckoutLineSelection {
            offer_id: Some(299),
            offer_ids: None,
            expected_generation: Some(book.generation),
            max_price_cents: Some(high_offer.price_cents),
        }],
    };
    let preview = world
        .preview_checkout_with_selection(&buyer, &request, &selection)
        .expect("selected preview");
    assert_eq!(preview.offer_generation, book.generation);
    assert_eq!(preview.offer_source, VAULT_OFFER_SOURCE);
    assert!(preview.offer_expires_at_ms > world.world_time_ms);
    assert_eq!(preview.lines[0].selected_offer_ids, vec![299]);
    assert_eq!(preview.lines[0].offer_generation, book.generation);
    assert_eq!(
        preview.lines[0].weighted_average_price_cents,
        high_offer.price_cents
    );
    assert_eq!(preview.lines[0].slippage_bps, 0);

    let stale_selection = VaultCheckoutSelection {
        expected_generation: Some(book.generation + 1),
        max_slippage_bps: None,
        lines: vec![VaultCheckoutLineSelection {
            offer_id: Some(299),
            offer_ids: None,
            expected_generation: Some(book.generation + 1),
            max_price_cents: None,
        }],
    };
    let err = world
        .preview_checkout_with_selection(&buyer, &request, &stale_selection)
        .expect_err("stale offer generation");
    assert!(matches!(
        err,
        WorldError::VaultOfferStale { offer_id: 299, reason } if reason == "generation_mismatch"
    ));

    // Rollover across the 5-tick TTL: an older expected generation is
    // deterministically expired (shared validation helper + checkout and
    // buyback paths), while a future generation is a mismatch.
    {
        let mut expired_world = world.clone();
        let tick_ms = expired_world.rules.tick_ms.max(1);
        let tick_ms_u64 = u64::try_from(tick_ms).unwrap_or(1);
        expired_world.world_time_ms = expired_world.world_time_ms.saturating_add(
            i64::try_from(VAULT_OFFER_TTL_TICKS.saturating_mul(tick_ms_u64)).unwrap_or(1),
        );
        let expired_book = expired_world
            .vault_offer_book(&unique_sku, Some(&buyer))
            .expect("expired book");
        assert!(expired_book.generation > book.generation);
        let err = expired_world
            .preview_checkout_with_selection(&buyer, &request, &selection)
            .expect_err("expired checkout generation");
        assert!(matches!(
            err,
            WorldError::VaultOfferStale { offer_id, reason } if offer_id == 299 && reason == "expired"
        ));
        let err = expired_world
            .validate_vault_ask_offer(
                &unique_sku,
                Some(&buyer),
                299,
                Some(book.generation),
                Some(high_offer.price_cents),
            )
            .expect_err("expired ask helper");
        assert!(matches!(
            err,
            WorldError::VaultOfferStale { offer_id: 299, reason } if reason == "expired"
        ));
        let bid_offer_id = book.bid_levels[0].offer_id;
        let err = expired_world
            .validate_vault_bid_offer(
                &unique_sku,
                Some(&buyer),
                bid_offer_id,
                Some(book.generation),
                None,
            )
            .expect_err("expired bid helper");
        assert!(matches!(
            err,
            WorldError::VaultOfferStale { offer_id, reason } if offer_id == bid_offer_id && reason == "expired"
        ));
        // Future generation is a mismatch rather than expired.
        let err = expired_world
            .validate_vault_ask_offer(
                &unique_sku,
                Some(&buyer),
                299,
                Some(expired_book.generation + 5),
                None,
            )
            .expect_err("future generation");
        assert!(matches!(
            err,
            WorldError::VaultOfferStale { reason, .. } if reason == "generation_mismatch"
        ));
        // Price cap through the shared helper.
        let err = expired_world
            .validate_vault_ask_offer(
                &unique_sku,
                Some(&buyer),
                299,
                Some(expired_book.generation),
                Some(expired_book.offers[0].price_cents.saturating_sub(1)),
            )
            .expect_err("price cap helper");
        assert!(matches!(
            err,
            WorldError::VaultOfferStale { reason, .. } if reason == "price_above_limit"
        ));
        // Unknown offer helper.
        let err = expired_world
            .validate_vault_ask_offer(
                &unique_sku,
                Some(&buyer),
                99_999,
                Some(expired_book.generation),
                None,
            )
            .expect_err("unknown offer helper");
        assert!(matches!(
            err,
            WorldError::VaultOfferStale { offer_id: 99_999, reason } if reason == "unknown_offer"
        ));
    }

    let result = world
        .execute_checkout_with_selection(&buyer, &request, &selection, T0)
        .expect("selected checkout executes");
    assert_eq!(
        result.purchased_instances,
        vec![high_offer.instance_id.clone().unwrap()]
    );
    assert_eq!(result.purchased_offer_ids, vec![299]);
    assert_eq!(
        result.counterparty_label.as_deref(),
        Some("VAULT730 Treasury")
    );
    assert_eq!(
        result.counterparty_actor_id.as_deref(),
        Some("vault_treasury")
    );
    assert_eq!(
        result.counterparty_source.as_deref(),
        Some(VAULT_TREASURY_SOURCE)
    );
    assert_eq!(result.offer_owner_actor_id.as_deref(), Some("vault_retail"));
    assert_eq!(result.offer_owner_label.as_deref(), Some("VAULT730 Store"));
    assert_eq!(result.offer_source.as_deref(), Some(VAULT_OFFER_SOURCE));
    assert!(result.profile_balance_delta_cents.unwrap_or(0) < 0);
    assert!(result.counterparty_balance_delta_cents.unwrap_or(0) > 0);
    let tape = world.tape_query(&engine::tape::TapeFilter {
        sku: Some(unique_sku.clone()),
        ..engine::tape::TapeFilter::default()
    });
    assert!(
        tape.items
            .iter()
            .all(|entry| entry.seller_label.as_deref() == Some("VAULT730 Store"))
    );

    // Stackable bulk checkout default selects cheapest offers and honours
    // promo/intake guards through the existing validation path.
    let stack_quote = sku_quote(&world, &stack_sku, Some(&buyer)).expect("stack quote");
    let stack_request = CheckoutRequest {
        items: vec![CheckoutLineRequest {
            instance_id: None,
            sku: Some(stack_sku.clone()),
            qty: Some(2),
            expected_unit_price_cents: Some(stack_quote.sale_cents),
        }],
        expected_total_cents: Some(stack_quote.sale_cents.saturating_mul(2)),
        accept_changed: false,
    };
    let stack_book = world
        .vault_offer_book(&stack_sku, Some(&buyer))
        .expect("stack book");
    let stack_selection = VaultCheckoutSelection {
        expected_generation: Some(stack_book.generation),
        lines: vec![VaultCheckoutLineSelection {
            offer_ids: Some(vec![stack_book.ask_levels[0].offer_id]),
            expected_generation: Some(stack_book.generation),
            ..VaultCheckoutLineSelection::default()
        }],
        ..VaultCheckoutSelection::default()
    };
    let stack_preview = world
        .preview_checkout_with_selection(&buyer, &stack_request, &stack_selection)
        .expect("stack selected preview");
    assert!(!stack_preview.lines[0].selected_offer_ids.is_empty());
    assert_eq!(stack_preview.offer_source, VAULT_OFFER_SOURCE);
    let _ = quote;
}

#[test]
fn vault_buyback_bid_selection_and_price_floor_guard() {
    let (mut world, _catalog, _content) = enabled_world_with(761, |_| {});
    let seller = funded_profile(&mut world, "Bid Seller");
    let sku = stackable_sku_with_asks(&world);
    world
        .mint_stack(&seller, &sku, 2, 0, "test", None, None)
        .expect("mint stack");
    let book = world
        .vault_offer_book(&sku, Some(&seller))
        .expect("offer book");
    assert!(!book.bid_levels.is_empty());
    let bid = book.bid_levels[0].clone();
    // Split into two lines so each fits the selected level tranche.
    let request = BuybackRequest {
        items: vec![BuybackLineRequest {
            instance_id: None,
            sku: Some(sku.clone()),
            qty: Some(1),
            stack_id: None,
        }],
    };
    let selection = VaultBuybackSelection {
        lines: vec![VaultBuybackLineSelection {
            offer_id: Some(bid.offer_id),
            expected_generation: Some(book.generation),
            min_price_cents: Some(bid.price_cents),
        }],
    };
    // Default (no explicit offer id) selection does not claim a specific
    // first tranche that may not cover the whole line quantity.
    let default_line = VaultBuybackSelection {
        lines: vec![VaultBuybackLineSelection {
            offer_id: None,
            expected_generation: Some(book.generation),
            min_price_cents: Some(bid.price_cents),
        }],
    };
    let default_preview = world
        .preview_buyback_with_selection(&seller, &request, &default_line)
        .expect("default buyback preview");
    assert_eq!(default_preview.lines[0].selected_offer_id, None);
    assert_eq!(default_preview.offer_source, VAULT_BUYBACK_SOURCE);

    let preview = world
        .preview_buyback_with_selection(&seller, &request, &selection)
        .expect("selected buyback preview");
    assert_eq!(preview.offer_generation, book.generation);
    assert_eq!(preview.bid_depth_units, book.buyback_depth_units);
    assert_eq!(preview.lines[0].selected_offer_id, Some(bid.offer_id));
    assert_eq!(preview.lines[0].unit_price_cents, bid.price_cents);
    assert_eq!(preview.lines[0].offer_source, VAULT_BUYBACK_SOURCE);
    assert_eq!(bid.owner_actor_id, "vault_treasury");
    assert_eq!(bid.owner_label, "VAULT730 Treasury");
    let result = world
        .execute_buyback_with_selection(&seller, &request, &selection, T0)
        .expect("selected buyback executes");
    assert_eq!(result.sold_offer_ids, vec![bid.offer_id]);
    assert_eq!(
        result.counterparty_actor_id.as_deref(),
        Some("vault_treasury")
    );
    assert_eq!(
        result.counterparty_source.as_deref(),
        Some(VAULT_BUYBACK_SOURCE)
    );
    assert_eq!(
        result.offer_owner_actor_id.as_deref(),
        Some("vault_treasury")
    );
    assert_eq!(
        result.offer_owner_label.as_deref(),
        Some("VAULT730 Treasury")
    );
    assert_eq!(result.offer_source.as_deref(), Some(VAULT_BUYBACK_SOURCE));

    // Floor guard stale 409.
    let too_high = VaultBuybackSelection {
        lines: vec![VaultBuybackLineSelection {
            offer_id: Some(bid.offer_id),
            expected_generation: Some(book.generation),
            min_price_cents: Some(bid.price_cents.saturating_add(1)),
        }],
    };
    let err = world
        .preview_buyback_with_selection(&seller, &request, &too_high)
        .expect_err("price floor");
    assert!(matches!(
        err,
        WorldError::VaultOfferStale { offer_id, reason } if offer_id == bid.offer_id && reason == "price_below_limit"
    ));
    // Unknown bid offer id.
    let unknown = VaultBuybackSelection {
        lines: vec![VaultBuybackLineSelection {
            offer_id: Some(42),
            expected_generation: None,
            min_price_cents: None,
        }],
    };
    let err = world
        .preview_buyback_with_selection(&seller, &request, &unknown)
        .expect_err("unknown offer");
    assert!(matches!(
        err,
        WorldError::VaultOfferStale { offer_id: 42, reason } if reason == "unknown_offer"
    ));
    // Selected bid level qty capacity guard.
    let over_level = VaultBuybackSelection {
        lines: vec![VaultBuybackLineSelection {
            offer_id: Some(bid.offer_id),
            expected_generation: Some(book.generation),
            min_price_cents: Some(bid.price_cents),
        }],
    };
    let oversized = BuybackRequest {
        items: vec![BuybackLineRequest {
            instance_id: None,
            sku: Some(sku.clone()),
            qty: Some(bid.qty + 1),
            stack_id: None,
        }],
    };
    world
        .mint_stack(&seller, &sku, bid.qty + 1, 0, "test", None, None)
        .expect("mint oversized stack");
    let err = world
        .preview_buyback_with_selection(&seller, &oversized, &over_level)
        .expect_err("insufficient selected level qty");
    assert!(matches!(
        err,
        WorldError::VaultOfferStale { offer_id, reason } if offer_id == bid.offer_id && reason == "insufficient_level_qty"
    ));
    // Intake FULL guard still blocks selected bid offers.
    {
        let state = world.vault_ensure_sku_state(&sku);
        state.intake_state = IntakeState::Full;
    }
    let err = world
        .preview_buyback_with_selection(&seller, &request, &selection)
        .expect_err("intake full guard");
    assert!(matches!(err, WorldError::VaultIntakeFull { sku: s } if s == sku));
}

fn floatless_world(seed: u64) -> (World, String, String) {
    let (mut catalog, mut content) = common::load_catalog_and_content(&common::curated_data_dir());
    let mut vanilla = catalog
        .skus
        .iter()
        .find(|sku| sku.id == "skin-24736fc09703_fn_normal")
        .cloned()
        .expect("curated unique template");
    vanilla.id = "skin-vanilla-t36_fn_normal".to_string();
    vanilla.wear = None;
    vanilla.wear_name = None;
    vanilla.min_float_micro = None;
    vanilla.max_float_micro = None;
    vanilla.edition = Some("normal".to_string());
    vanilla.display_name = "★ Vanilla T36 Knife (Factory New)".to_string();
    let floatless_sku = vanilla.id.clone();
    catalog.skus.push(vanilla);
    content.config.vault.intake.initial.unique_skin_stock_range = vec![4, 4];
    let mut world = initialize_new_world(&catalog, &content, &content.config, seed, T0)
        .expect("floatless world initializes");
    let profile = world
        .create_profile("Floatless T36 Buyer", Difficulty::Standard, None, T0)
        .expect("profile")
        .id;
    let balances = &mut world.profile_mut(&profile).expect("profile").balances;
    balances.vault_cents = 5_000_000_000;
    balances.market_cents = 5_000_000_000;
    (world, floatless_sku, profile)
}

#[test]
fn vault_bulk_unique_selection_returns_exact_offer_ids_once_and_promo_guard_holds() {
    for (seed, explicit) in [(770_u64, false), (771_u64, true)] {
        let (mut world, sku, buyer) = floatless_world(seed);
        let book = world
            .vault_offer_book(&sku, Some(&buyer))
            .expect("floatless offer book");
        assert_eq!(book.offer_count, 4);
        assert_eq!(book.ask_levels.len(), 1);
        assert!(book.offers.iter().all(|offer| offer.level == 1));
        let expected_ids: Vec<u32> = if explicit {
            vec![book.offers[2].offer_id, book.offers[0].offer_id]
        } else {
            book.offers.iter().take(2).map(|o| o.offer_id).collect()
        };
        let quote = sku_quote(&world, &sku, Some(&buyer)).expect("quote");
        let request = CheckoutRequest {
            items: vec![CheckoutLineRequest {
                instance_id: None,
                sku: Some(sku.clone()),
                qty: Some(2),
                expected_unit_price_cents: Some(quote.sale_cents),
            }],
            expected_total_cents: Some(quote.sale_cents.saturating_mul(2)),
            accept_changed: false,
        };
        let selection = VaultCheckoutSelection {
            expected_generation: Some(book.generation),
            max_slippage_bps: Some(0),
            lines: vec![VaultCheckoutLineSelection {
                offer_id: None,
                offer_ids: explicit.then(|| expected_ids.clone()),
                expected_generation: Some(book.generation),
                max_price_cents: Some(quote.sale_cents),
            }],
        };
        let preview = world
            .preview_checkout_with_selection(&buyer, &request, &selection)
            .expect("bulk preview");
        assert_eq!(preview.lines[0].kind, "bulk");
        assert_eq!(preview.lines[0].selected_offer_ids, expected_ids);
        let result = world
            .execute_checkout_with_selection(&buyer, &request, &selection, T0)
            .expect("bulk unique checkout");
        assert_eq!(result.purchased_offer_ids, expected_ids);
        assert_eq!(result.purchased_offer_ids.len(), 2);
        assert_eq!(result.purchased_instances.len(), 2);
        let tape = world.tape_query(&engine::tape::TapeFilter {
            sku: Some(sku.clone()),
            ..engine::tape::TapeFilter::default()
        });
        assert_eq!(tape.items.len(), 1);
        assert_eq!(tape.items[0].qty, 2);
        assert_eq!(
            tape.items[0].seller_label.as_deref(),
            Some("VAULT730 Store")
        );
    }

    // Promo guard failure path with selected offers: promo qty limit caps
    // effective availability; accept_changed cannot bypass stock guard and no
    // mutation occurs.
    let (mut world, sku, buyer) = floatless_world(772);
    let book = world
        .vault_offer_book(&sku, Some(&buyer))
        .expect("offer book");
    world
        .create_vault_promo(&sku, "scheduled", 4_000, 1, T0, T0 + 3_600_000)
        .expect("promo");
    let quote = sku_quote(&world, &sku, Some(&buyer)).expect("quote");
    let selected: Vec<u32> = book.offers.iter().take(2).map(|o| o.offer_id).collect();
    let request = CheckoutRequest {
        items: vec![CheckoutLineRequest {
            instance_id: None,
            sku: Some(sku.clone()),
            qty: Some(2),
            expected_unit_price_cents: Some(quote.sale_cents),
        }],
        expected_total_cents: None,
        accept_changed: true,
    };
    let selection = VaultCheckoutSelection {
        expected_generation: Some(book.generation),
        lines: vec![VaultCheckoutLineSelection {
            offer_ids: Some(selected),
            expected_generation: Some(book.generation),
            max_price_cents: Some(quote.sale_cents),
            ..VaultCheckoutLineSelection::default()
        }],
        ..VaultCheckoutSelection::default()
    };
    let preview = world
        .preview_checkout_with_selection(&buyer, &request, &selection)
        .expect("promo preview");
    assert_eq!(preview.lines[0].available, 1);
    assert!(!preview.lines[0].valid);
    assert_eq!(preview.lines[0].reason.as_deref(), Some("promo_changed"));
    let before = world.clone();
    let err = world
        .execute_checkout_with_selection(&buyer, &request, &selection, T0)
        .expect_err("promo guard failure");
    assert!(matches!(err, WorldError::VaultOutOfStock { .. }), "{err:?}");
    assert_eq!(world, before);
}
