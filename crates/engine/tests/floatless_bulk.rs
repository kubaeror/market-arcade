//! Floatless unique SKU helpers, uniform offers/premiums and bulk purchase
//! checkout/shop-trade paths.

#![allow(clippy::too_many_lines, clippy::similar_names)]

mod common;

use std::collections::BTreeSet;

use domain::enums::{ContactId, Difficulty, LockKind, Venue};
use engine::exchange::{
    ShopGiveStackLine, ShopReceiveLine, ShopTradeRequest, TradeQuery, query_trade_inventory,
    resolve_partner,
};
use engine::tape::TapeFilter;
use engine::vault::unique::{sku_is_floatless_unique, unique_premiums, unique_premiums_cashout};
use engine::vault::{
    CheckoutLineRequest, CheckoutRequest, instance_quote, sku_bulk_purchasable, sku_quote,
};
use engine::world::{World, initialize_new_world};

const T0: i64 = 1_700_006_400_000;
const STICKER: &str = "sticker-34_stack";

fn floatless_world(seed: u64) -> (World, String, String) {
    let (mut catalog, mut content) = common::load_catalog_and_content(&common::curated_data_dir());
    let mut vanilla = catalog
        .skus
        .iter()
        .find(|sku| sku.id == "skin-24736fc09703_fn_normal")
        .cloned()
        .expect("curated unique template");
    vanilla.id = "skin-vanilla-test_fn_normal".to_string();
    vanilla.wear = None;
    vanilla.wear_name = None;
    vanilla.min_float_micro = None;
    vanilla.max_float_micro = None;
    vanilla.edition = Some("normal".to_string());
    vanilla.display_name = "★ Vanilla Test Knife (Factory New)".to_string();
    let floatless_sku = vanilla.id.clone();
    catalog.skus.push(vanilla);
    content.config.vault.intake.initial.unique_skin_stock_range = vec![4, 4];
    let mut world = initialize_new_world(&catalog, &content, &content.config, seed, T0)
        .expect("floatless world initializes");
    let profile = world
        .create_profile("Floatless Buyer", Difficulty::Standard, None, T0)
        .expect("profile")
        .id;
    world
        .profile_mut(&profile)
        .expect("profile exists")
        .balances
        .vault_cents = 5_000_000_000;
    (world, floatless_sku, profile)
}

#[test]
fn floatless_offers_are_identical_and_premium_free() {
    let (world, sku, _profile) = floatless_world(730);
    let meta = world.catalog.sku(&sku).expect("floatless meta");
    assert!(sku_is_floatless_unique(meta));
    assert!(sku_bulk_purchasable(meta));
    let stack_meta = world.catalog.sku(STICKER).expect("stack meta");
    assert!(!sku_is_floatless_unique(stack_meta));
    assert!(sku_bulk_purchasable(stack_meta));

    let offers = world.vault_available_offer_instances(&sku);
    assert_eq!(offers.len(), 4);
    assert_eq!(world.vault_stock_units(&sku), 4);
    let ids: BTreeSet<String> = offers.iter().map(|offer| offer.id.clone()).collect();
    assert_eq!(ids.len(), 4);
    let sku_q = sku_quote(&world, &sku, None).expect("sku quote");
    for offer in &offers {
        assert_eq!(offer.float_micro, 0);
        assert_eq!(offer.pattern_seed, Some(0));
        assert!(offer.pattern_tier.is_none());
        assert!(offer.pattern_label.is_none());
        let quote = instance_quote(&world, offer, None).expect("instance quote");
        assert_eq!(quote.sale_cents, sku_q.sale_cents);
        assert_eq!(quote.premiums.float_bps, 0);
        assert_eq!(quote.premiums.pattern_bps, 0);
        assert_eq!(quote.premiums.total_bps, 0);
        let display = unique_premiums(&world, offer, sku_q.sale_cents);
        assert_eq!(display.float_bps, 0);
        assert_eq!(display.pattern_bps, 0);
        assert_eq!(display.total_bps, 0);
        let cashout = unique_premiums_cashout(&world, offer, sku_q.sale_cents);
        assert_eq!(cashout.float_bps, 0);
        assert_eq!(cashout.pattern_bps, 0);
        assert_eq!(cashout.total_bps, 0);
    }
}

#[test]
fn checkout_bulk_selects_distinct_offers_and_bounds_stock() {
    let (mut world, sku, profile) = floatless_world(731);
    let offers = world.vault_available_offer_instances(&sku);
    let first_two: Vec<String> = offers
        .iter()
        .take(2)
        .map(|offer| offer.id.clone())
        .collect();
    let quote = sku_quote(&world, &sku, Some(&profile)).expect("quote");
    let stock_before = world.vault_stock_units(&sku);
    let make_request = |qty: u64| CheckoutRequest {
        items: vec![CheckoutLineRequest {
            instance_id: None,
            sku: Some(sku.clone()),
            qty: Some(qty),
            expected_unit_price_cents: Some(quote.sale_cents),
        }],
        expected_total_cents: None,
        accept_changed: false,
    };

    let too_many = world
        .preview_checkout(&profile, &make_request(5))
        .expect("preview too many");
    assert!(!too_many.all_available);
    assert_eq!(too_many.lines[0].reason.as_deref(), Some("out_of_stock"));
    assert_eq!(too_many.lines[0].available, 4);

    let request = make_request(2);
    let preview = world.preview_checkout(&profile, &request).expect("preview");
    assert!(preview.all_available);
    assert_eq!(preview.lines[0].kind, "bulk");
    assert_eq!(preview.lines[0].instance_id, None);
    assert_eq!(preview.lines[0].unit_price_cents, quote.sale_cents);
    assert_eq!(preview.lines[0].available, 4);
    assert_eq!(preview.lines[0].line_total_cents, quote.sale_cents * 2);
    assert_eq!(preview.item_count, 2);
    assert_eq!(preview.total_cents, quote.sale_cents * 2);

    let result = world
        .execute_checkout(&profile, &request, T0)
        .expect("bulk checkout");
    assert_eq!(result.purchased_instances, first_two);
    assert_eq!(result.purchased_stacks, Vec::new());
    assert_eq!(result.item_count, 2);
    assert_eq!(result.total_cents, preview.total_cents);
    assert_eq!(world.vault_stock_units(&sku), stock_before - 2);
    for id in &result.purchased_instances {
        let instance = world
            .inventory
            .instances
            .get(id)
            .expect("purchased instance");
        assert_eq!(instance.owner_id, profile);
        assert_eq!(instance.cost_basis_cents, quote.sale_cents);
        assert_eq!(instance.source, "vault");
        assert_eq!(instance.float_micro, 0);
        assert!(!instance.promo_purchase);
        assert_eq!(instance.lock_kind, Some(LockKind::Purchase));
        assert!(instance.unlock_at_ms.unwrap_or(0) > world.world_time_ms);
    }
    let tape = world.tape_query(&TapeFilter {
        sku: Some(sku.clone()),
        venue: Some(Venue::VaultRetail),
        ..TapeFilter::default()
    });
    assert_eq!(tape.total, 1);
    assert_eq!(tape.items[0].qty, 2);
    assert_eq!(tape.items[0].unit_price_cents, quote.sale_cents);
    assert_eq!(
        tape.items[0].gross_cents,
        quote.sale_cents.saturating_mul(2)
    );
}

#[test]
fn checkout_bulk_promo_caps_consumption_and_uniform_price() {
    let (mut world, sku, profile) = floatless_world(732);
    let promo_id = world
        .create_vault_promo(&sku, "scheduled", 4_000, 2, T0, T0 + 3_600_000)
        .expect("promo")
        .id;
    let normal = engine::vault::pricing::sku_normal_sale_cents(&world, &sku, Some(&profile))
        .expect("normal quote");
    let request_for = |qty: u64| CheckoutRequest {
        items: vec![CheckoutLineRequest {
            instance_id: None,
            sku: Some(sku.clone()),
            qty: Some(qty),
            expected_unit_price_cents: None,
        }],
        expected_total_cents: None,
        accept_changed: false,
    };

    let capped = world
        .preview_checkout(&profile, &request_for(3))
        .expect("preview capped");
    assert!(!capped.all_available);
    assert_eq!(capped.lines[0].available, 2);
    assert_eq!(capped.lines[0].promo_available_units, Some(2));
    assert_eq!(capped.lines[0].promo_qty_limit, Some(2));
    assert_eq!(capped.lines[0].reason.as_deref(), Some("promo_changed"));
    assert!(capped.lines[0].unit_price_cents < normal);
    assert_eq!(
        capped.lines[0].line_total_cents,
        capped.lines[0].unit_price_cents * 3
    );

    let request = request_for(2);
    let preview = world.preview_checkout(&profile, &request).expect("preview");
    assert!(preview.all_available);
    assert_eq!(
        preview.lines[0].promo_id.as_deref(),
        Some(promo_id.as_str())
    );
    assert_eq!(
        preview.lines[0].unit_price_cents,
        capped.lines[0].unit_price_cents
    );
    assert_eq!(preview.item_count, 2);
    let result = world
        .execute_checkout(&profile, &request, T0)
        .expect("promo bulk checkout");
    assert_eq!(result.purchased_instances.len(), 2);
    assert_eq!(result.purchased_stacks, Vec::new());
    assert_eq!(result.total_cents, preview.lines[0].line_total_cents);
    let promo = world
        .vault
        .promos
        .iter()
        .find(|promo| promo.id == promo_id)
        .expect("promo");
    assert_eq!(promo.qty_sold, 2);
    assert_eq!(promo.remaining(), 0);
    for id in &result.purchased_instances {
        let instance = world
            .inventory
            .instances
            .get(id)
            .expect("purchased instance");
        assert!(instance.promo_purchase);
        assert_eq!(instance.cost_basis_cents, preview.lines[0].unit_price_cents);
    }
    let tape = world.tape_query(&TapeFilter {
        sku: Some(sku.clone()),
        venue: Some(Venue::VaultRetail),
        ..TapeFilter::default()
    });
    assert_eq!(tape.total, 1);
    assert_eq!(tape.items[0].qty, 2);
    assert!(tape.items[0].related_ids.contains(&promo_id));
    assert_eq!(
        tape.items[0].unit_price_cents,
        preview.lines[0].unit_price_cents
    );
}

#[test]
fn shop_trade_receive_bulk_transfers_offers_and_caps_promo() {
    let (mut world, sku, profile) = floatless_world(733);
    world
        .mint_stack(&profile, STICKER, 1, 33, "test", None, None)
        .expect("give stack");
    let promo_id = world
        .create_vault_promo(&sku, "scheduled", 4_000, 2, T0, T0 + 3_600_000)
        .expect("promo")
        .id;
    let offers = world.vault_available_offer_instances(&sku);
    let first_two: Vec<String> = offers
        .iter()
        .take(2)
        .map(|offer| offer.id.clone())
        .collect();
    let quote = sku_quote(&world, &sku, Some(&profile)).expect("sku quote");
    let normal = engine::vault::pricing::sku_normal_sale_cents(&world, &sku, Some(&profile))
        .expect("normal quote");
    let make_request = |qty: u64| ShopTradeRequest {
        give_instances: Vec::new(),
        give_stacks: vec![ShopGiveStackLine {
            sku: STICKER.to_string(),
            qty: 1,
        }],
        receive_items: vec![ShopReceiveLine {
            instance_id: None,
            sku: Some(sku.clone()),
            qty: Some(qty),
            expected_unit_price_cents: None,
        }],
        expected_give_value_cents: None,
        expected_receive_value_cents: None,
        expected_topup_cents: None,
    };

    let capped = world
        .preview_shop_trade(&profile, &make_request(3))
        .expect("preview capped");
    let line = &capped.receive_lines[0];
    assert_eq!(line.kind, "bulk");
    assert_eq!(line.instance_id, None);
    assert!(!line.valid);
    assert_eq!(line.reason.as_deref(), Some("promo_changed"));
    assert_eq!(line.available, 2);
    assert_eq!(line.promo_available_units, Some(2));
    assert_eq!(line.unit_price_cents, quote.sale_cents);
    assert!(line.unit_price_cents < normal);
    assert_eq!(line.line_total_cents, line.unit_price_cents * 3);

    let request = make_request(2);
    let preview = world
        .preview_shop_trade(&profile, &request)
        .expect("preview");
    assert!(preview.all_available);
    assert_eq!(preview.receive_item_count, 2);
    assert_eq!(preview.receive_lines[0].kind, "bulk");
    assert_eq!(preview.receive_lines[0].instance_id, None);
    let result = world
        .execute_shop_trade(&profile, &request, T0)
        .expect("bulk shop trade");
    let received = &result.receive_lines[0];
    assert_eq!(received.kind, "bulk");
    assert_eq!(received.instance_id, None);
    assert_eq!(received.stack_id, None);
    assert_eq!(received.qty, 2);
    assert_eq!(
        received.line_total_cents,
        preview.receive_lines[0].line_total_cents
    );
    assert_eq!(result.purchased_instances, first_two);
    assert_eq!(result.purchased_stacks, Vec::new());
    assert_eq!(result.receive_item_count, 2);
    assert_eq!(result.receive_value_cents, preview.receive_value_cents);
    assert_eq!(world.vault_stock_units(&sku), 2);
    for id in &result.purchased_instances {
        let instance = world
            .inventory
            .instances
            .get(id)
            .expect("received instance");
        assert_eq!(instance.owner_id, profile);
        assert_eq!(
            instance.cost_basis_cents,
            preview.receive_lines[0].unit_price_cents
        );
        assert!(instance.promo_purchase);
        assert_eq!(instance.lock_kind, Some(LockKind::Purchase));
    }
    let promo = world
        .vault
        .promos
        .iter()
        .find(|promo| promo.id == promo_id)
        .expect("promo");
    assert_eq!(promo.qty_sold, 2);
    let tape = world.tape_query(&TapeFilter {
        sku: Some(sku),
        venue: Some(Venue::VaultRetail),
        ..TapeFilter::default()
    });
    assert_eq!(tape.total, 1);
    assert_eq!(tape.items[0].qty, 2);
}

#[test]
fn floatless_mint_and_seed_paths_normalize_attributes() {
    let (mut world, sku, profile) = floatless_world(734);
    let seeded: Vec<_> = world
        .inventory
        .instances
        .values()
        .filter(|instance| instance.sku == sku)
        .collect();
    assert!(!seeded.is_empty(), "floatless SKU has seeded instances");
    for instance in seeded {
        assert_eq!(instance.float_micro, 0);
        assert_eq!(instance.pattern_seed, Some(0));
        assert_eq!(instance.pattern_tier, None);
        assert_eq!(instance.pattern_label, None);
    }

    // Direct mints and post-mint attribute application stay normalized for
    // floatless unique SKUs.
    let id = world
        .mint_instance(
            &profile,
            &sku,
            777_777,
            None,
            Some("normal".to_string()),
            100,
            "test",
            None,
            None,
        )
        .expect("mint floatless");
    let instance = world
        .inventory
        .instances
        .get(&id)
        .expect("minted floatless instance");
    assert_eq!(instance.float_micro, 0);
    assert_eq!(instance.pattern_seed, Some(0));
    assert_eq!(instance.pattern_tier, None);
    assert_eq!(instance.pattern_label, None);

    world.apply_instance_attributes(&id, 99, Some("ruby".to_string()), Some("Ruby".to_string()));
    let instance = world
        .inventory
        .instances
        .get(&id)
        .expect("updated floatless instance");
    assert_eq!(instance.float_micro, 0);
    assert_eq!(instance.pattern_seed, Some(0));
    assert_eq!(instance.pattern_tier, None);
    assert_eq!(instance.pattern_label, None);
}

#[test]
fn shop_trade_reserved_instances_ignore_invalid_lines() {
    let (mut world, sku, profile) = floatless_world(736);
    let stock = world.vault_stock_units(&sku);
    assert!(stock >= 2);
    world
        .mint_stack(&profile, STICKER, 1, 33, "test", None, None)
        .expect("give stack");
    let invalid_instance = world
        .mint_instance(
            &profile,
            &sku,
            0,
            None,
            Some("normal".to_string()),
            100,
            "test",
            None,
            None,
        )
        .expect("player-owned invalid offer line");
    let request = ShopTradeRequest {
        give_instances: Vec::new(),
        give_stacks: vec![ShopGiveStackLine {
            sku: STICKER.to_string(),
            qty: 1,
        }],
        receive_items: vec![
            ShopReceiveLine {
                instance_id: Some(invalid_instance),
                sku: None,
                qty: Some(1),
                expected_unit_price_cents: None,
            },
            ShopReceiveLine {
                instance_id: None,
                sku: Some(sku.clone()),
                qty: Some(stock),
                expected_unit_price_cents: None,
            },
        ],
        expected_give_value_cents: None,
        expected_receive_value_cents: None,
        expected_topup_cents: None,
    };
    let preview = world
        .preview_shop_trade(&profile, &request)
        .expect("preview");
    assert_eq!(preview.receive_lines.len(), 2);
    assert!(!preview.receive_lines[0].valid);
    assert_eq!(
        preview.receive_lines[0].reason.as_deref(),
        Some("instance_unavailable")
    );
    assert!(
        preview.receive_lines[1].valid,
        "invalid instance line must not reserve floatless bulk stock: {:?}",
        preview.receive_lines[1]
    );
    assert_eq!(preview.receive_lines[1].available, stock);
    assert_eq!(preview.receive_lines[1].qty, stock);
}

#[test]
fn checkout_preview_counts_only_valid_lines_for_floatless_carts() {
    let (world, sku, profile) = floatless_world(735);
    let quote = sku_quote(&world, &sku, Some(&profile)).expect("quote");
    let stock = world.vault_stock_units(&sku);
    assert!(stock >= 2);

    let request = CheckoutRequest {
        items: vec![
            CheckoutLineRequest {
                instance_id: Some("inst_missing".to_string()),
                sku: None,
                qty: Some(1),
                expected_unit_price_cents: None,
            },
            CheckoutLineRequest {
                instance_id: None,
                sku: Some(sku.clone()),
                qty: Some(2),
                expected_unit_price_cents: None,
            },
        ],
        expected_total_cents: None,
        accept_changed: false,
    };
    let preview = world.preview_checkout(&profile, &request).expect("preview");
    assert!(!preview.all_available);
    assert_eq!(preview.lines.len(), 2);
    assert!(!preview.lines[0].valid);
    assert_eq!(
        preview.lines[0].reason.as_deref(),
        Some("instance_unavailable")
    );
    assert!(preview.lines[1].valid);
    assert_eq!(
        preview.item_count, 2,
        "invalid instance line must not add to item_count"
    );
    assert_eq!(
        preview.total_cents,
        quote.sale_cents.saturating_mul(2),
        "invalid instance line must not add to total"
    );

    // An invalid (out-of-stock) floatless bulk line keeps its quoted line
    // total for display but contributes zero to preview totals/count.
    let over = CheckoutRequest {
        items: vec![CheckoutLineRequest {
            instance_id: None,
            sku: Some(sku.clone()),
            qty: Some(stock.saturating_add(1)),
            expected_unit_price_cents: None,
        }],
        expected_total_cents: None,
        accept_changed: false,
    };
    let over_preview = world.preview_checkout(&profile, &over).expect("over");
    assert!(!over_preview.all_available);
    assert!(!over_preview.lines[0].valid);
    assert_eq!(
        over_preview.lines[0].reason.as_deref(),
        Some("out_of_stock")
    );
    assert_eq!(
        over_preview.lines[0].line_total_cents,
        quote
            .sale_cents
            .saturating_mul(i64::try_from(stock + 1).expect("qty fits"))
    );
    assert_eq!(over_preview.item_count, 0);
    assert_eq!(over_preview.total_cents, 0);
}

#[test]
fn trade_and_quiet_views_suppress_legacy_floatless_attributes() {
    let (mut world, sku, profile) = floatless_world(738);
    let contact = world
        .profile_mut(&profile)
        .expect("profile")
        .contacts
        .get_mut(&ContactId::CipherNowak)
        .expect("cipher contact");
    contact.unlocked = true;
    contact.level = 1;

    let trade_desk_actor = engine::vault::HOUSE_TRADE_DESK_ACTOR.to_string();
    let trade_id = world
        .mint_instance(
            &trade_desk_actor,
            &sku,
            0,
            None,
            Some("normal".to_string()),
            10_000,
            "test",
            None,
            None,
        )
        .expect("mint trade desk floatless");
    let quiet_actor = world
        .quiet
        .counterparties
        .get("qc_1")
        .expect("qc_1 seeded")
        .actor_id
        .clone();
    let quiet_id = world
        .mint_instance(
            &quiet_actor,
            &sku,
            0,
            None,
            Some("normal".to_string()),
            10_000,
            "test",
            None,
            None,
        )
        .expect("mint quiet floatless");
    for instance_id in [&trade_id, &quiet_id] {
        if let Some(instance) = world.inventory.instances.get_mut(instance_id) {
            instance.float_micro = 654_321;
            instance.pattern_seed = Some(42);
            instance.pattern_tier = Some("ruby".to_string());
            instance.pattern_label = Some("Ruby".to_string());
        }
    }

    let partner = resolve_partner(&world, "trade_desk", Some(&profile)).expect("trade desk");
    let page = query_trade_inventory(
        &world,
        &partner,
        Some(&profile),
        &TradeQuery {
            search: Some(sku.clone()),
            per_page: 60,
            ..TradeQuery::default()
        },
    );
    let trade_item = page
        .items
        .iter()
        .find(|item| item.instance_id.as_deref() == Some(trade_id.as_str()))
        .expect("trade desk floatless item");
    assert!(trade_item.floatless);
    assert!(trade_item.float_micro.is_none());
    assert!(trade_item.pattern_tier.is_none());
    assert!(trade_item.pattern_label.is_none());
    assert!(trade_item.pattern_seed.is_none());

    let inventories = world
        .quiet_counterparty_inventories(&profile)
        .expect("quiet counterparties");
    let quiet_item = inventories
        .iter()
        .flat_map(|counterparty| counterparty.items.iter())
        .find(|item| item.instance_id.as_deref() == Some(quiet_id.as_str()))
        .expect("quiet floatless item");
    assert!(quiet_item.floatless);
    assert!(quiet_item.float_micro.is_none());
    assert!(quiet_item.pattern_tier.is_none());
}
