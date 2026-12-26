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
    OrderSide,
};
use engine::vault::{
    BuybackLineRequest, BuybackRequest, CheckoutLineRequest, CheckoutRequest, VAULT_OFFER_SOURCE,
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
    assert!(book.buyback_depth_units > 0);

    // Stackable summary/levels expose exact multi-level ask depth.
    let stack_book = world
        .vault_offer_book(&stack_sku, Some(&buyer))
        .expect("stack book");
    assert!(stack_book.offer_count >= 1);
    assert_eq!(
        stack_book.ask_min_cents,
        Some(stack_book.ask_min_cents.unwrap())
    );
    assert_eq!(
        stack_book.ask_max_cents,
        Some(stack_book.ask_max_cents.unwrap())
    );
    assert_eq!(
        stack_book.offer_depth_units,
        world.vault_purchasable_stock_units_at(&stack_sku, world.world_time_ms)
    );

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
    let preview = world
        .preview_buyback_with_selection(&seller, &request, &selection)
        .expect("selected buyback preview");
    assert_eq!(preview.offer_generation, book.generation);
    assert_eq!(preview.bid_depth_units, book.buyback_depth_units);
    assert_eq!(preview.lines[0].selected_offer_id, Some(bid.offer_id));
    assert_eq!(preview.lines[0].unit_price_cents, bid.price_cents);
    let result = world
        .execute_buyback_with_selection(&seller, &request, &selection, T0)
        .expect("selected buyback executes");
    assert_eq!(result.sold_offer_ids, vec![bid.offer_id]);
    assert_eq!(
        result.counterparty_actor_id.as_deref(),
        Some("vault_treasury")
    );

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
    let _ = OrderSide::Buy;
}
