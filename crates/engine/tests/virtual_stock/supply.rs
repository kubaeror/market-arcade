use std::collections::BTreeSet;

use domain::enums::LockKind;
use engine::vault::{
    BuybackLineRequest, BuybackRequest, CheckoutLineRequest, CheckoutRequest, HOUSE_RETAIL_ACTOR,
    instance_quote, parse_virtual_instance_id, sku_quote, virtual_instance_id,
};
use engine::world::World;

use super::support::*;

#[test]
fn virtual_init_is_sparse_compact_and_exposes_virtual_stock() {
    let fixture = synthetic_virtual_fixture(730);
    let world = &fixture.world;
    assert!(world.vault_virtual_stock_enabled());
    assert!(
        world.vault.skus.len() < 64,
        "no per-SKU state at init: {} keys {:?}",
        world.vault.skus.len(),
        world.vault.skus.keys().take(10).collect::<Vec<_>>()
    );
    assert!(
        world.vault.stock_units.len() < 64,
        "no per-SKU stock map at init: {:?}",
        world.vault.stock_units.keys().take(10).collect::<Vec<_>>()
    );
    let house_instances: Vec<_> = world
        .inventory
        .instances
        .values()
        .filter(|instance| instance.owner_id == HOUSE_RETAIL_ACTOR)
        .map(|instance| (instance.sku.clone(), instance.source.clone()))
        .collect();
    assert!(
        house_instances.is_empty(),
        "no concrete house instances at init: {house_instances:?}"
    );
    let house_stacks: Vec<_> = world
        .inventory
        .stacks
        .values()
        .filter(|stack| stack.owner_id == HOUSE_RETAIL_ACTOR)
        .map(|stack| (stack.sku.clone(), stack.source.clone()))
        .collect();
    assert!(
        house_stacks.is_empty(),
        "no concrete house stacks at init: {house_stacks:?}"
    );
    let stack_stock = world.vault_stock_units(&fixture.stack_sku);
    assert!(stack_stock > 0);
    let stack_quote = sku_quote(world, &fixture.stack_sku, None).expect("stack quote");
    assert_eq!(stack_quote.stock_units, stack_stock);
    assert!(stack_quote.sale_cents > 0);
    let unique_stock = world.vault_stock_units(&fixture.unique_sku);
    assert!(unique_stock > 0);
    let offers = world.vault_available_offer_instances(&fixture.unique_sku);
    assert!(!offers.is_empty());
    assert_eq!(
        u64::try_from(offers.len()).unwrap_or(0),
        unique_stock,
        "virtual offers match tracked stock"
    );
    for offer in &offers {
        assert_eq!(offer.owner_id, HOUSE_RETAIL_ACTOR);
        assert!(offer.id.starts_with(engine::vault::VIRTUAL_INSTANCE_PREFIX));
        let (sku, slot) = parse_virtual_instance_id(&offer.id).expect("virtual id parses");
        assert_eq!(sku, fixture.unique_sku);
        assert_eq!(offer.id, virtual_instance_id(&fixture.unique_sku, slot));
    }
    let vanilla_offers = world.vault_available_offer_instances(&fixture.vanilla_sku);
    assert!(!vanilla_offers.is_empty());
    assert!(
        vanilla_offers.iter().all(|offer| offer.wear.is_none()),
        "optional-wear vanilla offers keep wear None"
    );
    let value = world.to_snapshot_value().expect("snapshot value");
    assert!(
        value["vault"]["skus"]
            .as_object()
            .map_or(0, serde_json::Map::len)
            < 64
    );
    assert!(
        value["vault"]["stock_units"]
            .as_object()
            .map_or(0, serde_json::Map::len)
            < 64
    );
    let encoded = serde_json::to_vec(&value).expect("snapshot encode");
    assert!(
        encoded.len() < 8 * 1024 * 1024,
        "synthetic virtual snapshot is {} bytes",
        encoded.len()
    );
}

#[test]
fn virtual_unique_offer_checkout_mints_one_deterministic_concrete_instance() {
    let mut fixture = synthetic_virtual_fixture(731);
    let profile = funded_profile(&mut fixture.world, "Virtual Unique Buyer");
    let world = &mut fixture.world;
    let offers = world.vault_available_offer_instances(&fixture.unique_sku);
    let offers_again = world.vault_available_offer_instances(&fixture.unique_sku);
    assert_eq!(offers, offers_again, "virtual offers are deterministic");
    let offer = offers[0].clone();
    let quote = instance_quote(world, &offer, Some(&profile)).expect("instance quote");
    let stock_before = world.vault_stock_units(&fixture.unique_sku);
    let balance_before = world
        .profile(&profile)
        .expect("profile")
        .balances
        .vault_cents;
    let request = CheckoutRequest {
        items: vec![CheckoutLineRequest {
            instance_id: Some(offer.id.clone()),
            sku: None,
            qty: Some(1),
            expected_unit_price_cents: Some(quote.sale_cents),
        }],
        expected_total_cents: Some(quote.sale_cents),
        accept_changed: false,
    };
    let preview = world.preview_checkout(&profile, &request).expect("preview");
    assert!(preview.all_available);
    assert_eq!(preview.lines[0].available, 1);
    assert_eq!(preview.total_cents, quote.sale_cents);
    let result = world
        .execute_checkout(&profile, &request, world.world_time_ms)
        .expect("checkout");
    assert_eq!(result.purchased_instances, vec![offer.id.clone()]);
    let purchased_id = result.purchased_instances[0].clone();
    assert!(purchased_id.starts_with("vinst_"));
    let instance = world.instance(&purchased_id).expect("minted instance");
    assert_eq!(instance.owner_id, profile);
    assert_eq!(instance.sku, fixture.unique_sku);
    assert_eq!(instance.float_micro, offer.float_micro);
    assert_eq!(instance.wear, offer.wear);
    assert_eq!(instance.edition, offer.edition);
    assert_eq!(instance.pattern_seed, offer.pattern_seed);
    assert_eq!(instance.pattern_tier, offer.pattern_tier);
    assert_eq!(instance.pattern_label, offer.pattern_label);
    assert_eq!(instance.cost_basis_cents, quote.sale_cents);
    assert_eq!(instance.source, "vault");
    assert_eq!(instance.origin_source, "vault_initial");
    assert_eq!(instance.unlock_at_ms, Some(result.lock_until_ms));
    assert_eq!(instance.lock_kind, Some(LockKind::Purchase));
    assert!(!instance.promo_purchase);
    assert_eq!(
        world.vault_stock_units(&fixture.unique_sku),
        stock_before - 1
    );
    assert_eq!(world.vault_concrete_house_qty(&fixture.unique_sku), 0);
    let remaining = world.vault_available_offer_instances(&fixture.unique_sku);
    assert!(remaining.iter().all(|item| item.id != offer.id));
    assert_eq!(
        u64::try_from(remaining.len()).unwrap_or(0),
        stock_before - 1
    );
    assert_eq!(
        world
            .profile(&profile)
            .expect("profile")
            .balances
            .vault_cents,
        balance_before - result.total_cents
    );
    assert!(world.vault.house.treasury.sales_cents >= result.total_cents);
    // Sold virtual offer cannot be bought twice.
    assert!(
        world
            .execute_checkout(&profile, &request, world.world_time_ms)
            .is_err()
    );
}

#[test]
fn virtual_noncanonical_offer_ids_are_rejected_atomically() {
    let mut fixture = synthetic_virtual_fixture_relaxed_caps(734);
    let profile = funded_profile(&mut fixture.world, "Virtual Canonical");
    let world = &mut fixture.world;
    let unique_sku = fixture.unique_sku.clone();
    let offer = world.vault_available_offer_instances(&unique_sku)[0].clone();
    let (parsed_sku, parsed_slot) =
        parse_virtual_instance_id(&offer.id).expect("canonical id parses");
    assert_eq!(offer.id, virtual_instance_id(parsed_sku, parsed_slot));
    let alias = offer.id.replacen("vinst_", "vinst_0", 1);
    assert_ne!(alias, offer.id);
    assert_eq!(
        parse_virtual_instance_id(&alias),
        Some((parsed_sku, parsed_slot)),
        "non-canonical alias parses to the same offer slot"
    );
    assert!(
        world.vault_lookup_offer_instance(&offer.id).is_some(),
        "canonical offer resolves"
    );
    assert!(
        world.vault_lookup_offer_instance(&alias).is_none(),
        "non-canonical alias is not accepted by checkout lookup"
    );
    let quote = instance_quote(world, &offer, Some(&profile)).expect("instance quote");
    let duplicate_request = CheckoutRequest {
        items: vec![
            CheckoutLineRequest {
                instance_id: Some(offer.id.clone()),
                sku: None,
                qty: Some(1),
                expected_unit_price_cents: Some(quote.sale_cents),
            },
            CheckoutLineRequest {
                instance_id: Some(alias.clone()),
                sku: None,
                qty: Some(1),
                expected_unit_price_cents: Some(quote.sale_cents),
            },
        ],
        expected_total_cents: Some(quote.sale_cents.saturating_mul(2)),
        accept_changed: false,
    };
    let before = world.clone();
    let err = world
        .preview_checkout(&profile, &duplicate_request)
        .expect_err("canonical + alias should be a duplicate line");
    assert!(
        matches!(err, engine::WorldError::InvalidQty(ref msg) if msg.contains("duplicate")),
        "{err:?}"
    );
    let err = world
        .execute_checkout(&profile, &duplicate_request, world.world_time_ms)
        .expect_err("duplicate canonical alias checkout rejected");
    assert!(matches!(err, engine::WorldError::InvalidQty(_)));
    assert_eq!(*world, before, "duplicate rejection leaves world unchanged");

    let alias_request = CheckoutRequest {
        items: vec![CheckoutLineRequest {
            instance_id: Some(alias),
            sku: None,
            qty: Some(1),
            expected_unit_price_cents: Some(quote.sale_cents),
        }],
        expected_total_cents: Some(quote.sale_cents),
        accept_changed: true,
    };
    let preview = world
        .preview_checkout(&profile, &alias_request)
        .expect("alias preview reports unavailable line");
    assert!(!preview.all_available);
    assert_eq!(preview.lines[0].available, 0);
    let err = world
        .execute_checkout(&profile, &alias_request, world.world_time_ms)
        .expect_err("alias checkout rejected before mutation");
    assert!(
        matches!(err, engine::WorldError::VaultOutOfStock { .. }),
        "{err:?}"
    );
    assert_eq!(
        *world, before,
        "failed alias checkout leaves world unchanged"
    );
}

#[test]
fn virtual_stack_checkout_buyback_and_unique_buyback_update_supply() {
    let mut fixture = synthetic_virtual_fixture_relaxed_caps(732);
    let profile = funded_profile(&mut fixture.world, "Virtual Supply Trader");
    let stack_sku = ready_stackable_sku(&fixture.world, &fixture.catalog);
    let unique_sku = fixture.unique_sku.clone();
    let world = &mut fixture.world;
    let initial_balance = world
        .profile(&profile)
        .expect("profile")
        .balances
        .vault_cents;
    let stack_category = fixture
        .catalog
        .sku(&stack_sku)
        .expect("stack meta")
        .category
        .clone();
    let stack_stock_before = world.vault_stock_units(&stack_sku);
    let bought_stack = checkout_stack(world, &profile, &stack_sku, 3);
    assert_eq!(bought_stack.purchased_stacks.len(), 1);
    let stack_id = bought_stack.purchased_stacks[0].stack_id.clone();
    let player_stack = world
        .inventory
        .stacks
        .get(&stack_id)
        .expect("player stack")
        .clone();
    assert_eq!(player_stack.owner_id, profile);
    assert_eq!(player_stack.qty, 3);
    assert_eq!(
        player_stack.cost_basis_total_cents,
        bought_stack.total_cents
    );
    assert_eq!(player_stack.source, "vault");
    assert_eq!(world.vault_concrete_house_qty(&stack_sku), 0);
    assert_eq!(world.vault_stock_units(&stack_sku), stack_stock_before - 3);

    // Vault checkout acquisition blocks Market only: same-platform Vault
    // buyback is available immediately while a Market sell is locked until
    // the purchase lock expires.
    assert_eq!(
        player_stack.lock_scope,
        domain::enums::LockScope::Market,
        "Vault checkout blocks Market only"
    );
    assert_eq!(
        world
            .plan_sell_for(
                domain::enums::TradePlatform::Market,
                &profile,
                &stack_sku,
                true,
                1,
                None,
            )
            .expect_err("market blocked")
            .code(),
        "item_locked"
    );
    let stack_buyback = BuybackRequest {
        items: vec![BuybackLineRequest {
            instance_id: None,
            sku: Some(stack_sku.clone()),
            qty: Some(2),
            stack_id: None,
        }],
    };
    let immediate_buyback = world
        .preview_buyback(&profile, &stack_buyback)
        .expect("same-platform buyback preview allowed immediately");
    assert_eq!(
        immediate_buyback.total_cents,
        immediate_buyback.lines[0].unit_price_cents * 2
    );
    world.world_time_ms = T0 + i64::try_from(world.rules.purchase_lock_ms).unwrap_or(0) + 1;
    let category_units_before_buyback = world.vault_category_cap_status(&stack_category).units;
    let preview = world
        .preview_buyback(&profile, &stack_buyback)
        .expect("stack buyback preview");
    assert_eq!(preview.total_cents, preview.lines[0].unit_price_cents * 2);
    let sold = world
        .execute_buyback(&profile, &stack_buyback, world.world_time_ms)
        .expect("stack buyback");
    assert_eq!(sold.sold_stacks.len(), 1);
    assert_eq!(sold.sold_stacks[0].qty, 2);
    assert_eq!(world.vault_stock_units(&stack_sku), stack_stock_before - 1);
    assert_eq!(world.vault_concrete_house_qty(&stack_sku), 2);
    let category_units_after_buyback = world.vault_category_cap_status(&stack_category).units;
    assert_eq!(
        category_units_after_buyback,
        category_units_before_buyback.saturating_add(2),
        "buyback adds tracked stock once (no virtual baseline double count)"
    );
    let concrete_house: u64 = world
        .inventory
        .stacks
        .values()
        .filter(|stack| {
            stack.owner_id == HOUSE_RETAIL_ACTOR
                && stack.sku == stack_sku
                && stack.qty > 0
                && stack.source == "vault_buyback"
        })
        .map(|stack| stack.qty)
        .sum();
    assert_eq!(concrete_house, 2);
    // Checkout consumes the concrete house stack first.
    let _ = checkout_stack(world, &profile, &stack_sku, 1);
    assert_eq!(world.vault_concrete_house_qty(&stack_sku), 1);
    assert_eq!(world.vault_stock_units(&stack_sku), stack_stock_before - 2);

    // Unique virtual offer checkout then buyback creates one concrete house instance.
    let unique_stock_before = world.vault_stock_units(&unique_sku);
    let offer = world.vault_available_offer_instances(&unique_sku)[0].clone();
    let quote = instance_quote(world, &offer, Some(&profile)).expect("instance quote");
    let unique_request = CheckoutRequest {
        items: vec![CheckoutLineRequest {
            instance_id: Some(offer.id.clone()),
            sku: None,
            qty: Some(1),
            expected_unit_price_cents: Some(quote.sale_cents),
        }],
        expected_total_cents: Some(quote.sale_cents),
        accept_changed: false,
    };
    let unique_bought = world
        .execute_checkout(&profile, &unique_request, world.world_time_ms)
        .expect("unique checkout");
    let instance_id = unique_bought.purchased_instances[0].clone();
    world.world_time_ms =
        world.world_time_ms + i64::try_from(world.rules.purchase_lock_ms).unwrap_or(0) + 1;
    let unique_buyback = BuybackRequest {
        items: vec![BuybackLineRequest {
            instance_id: Some(instance_id.clone()),
            sku: None,
            qty: Some(1),
            stack_id: None,
        }],
    };
    let unique_preview = world
        .preview_buyback(&profile, &unique_buyback)
        .expect("unique buyback preview");
    assert!(unique_preview.total_cents <= quote.sale_cents);
    let unique_sold = world
        .execute_buyback(&profile, &unique_buyback, world.world_time_ms)
        .expect("unique buyback");
    assert_eq!(unique_sold.sold_instances, vec![instance_id.clone()]);
    assert_eq!(world.vault_stock_units(&unique_sku), unique_stock_before);
    assert_eq!(world.vault_concrete_house_qty(&unique_sku), 1);
    let house_instance = world.instance(&instance_id).expect("house instance");
    assert_eq!(house_instance.owner_id, HOUSE_RETAIL_ACTOR);
    let listed = world.vault_available_offer_instances(&unique_sku);
    assert_eq!(
        u64::try_from(listed.len()).unwrap_or(0),
        unique_stock_before
    );
    assert!(listed.iter().any(|item| item.id == instance_id));
    // Round-trip cannot create free money (purchase lock/buyback guard).
    let final_balance = world
        .profile(&profile)
        .expect("profile")
        .balances
        .vault_cents;
    assert!(final_balance < initial_balance);
    // No duplicate virtual offer ids in the listed book.
    let ids: BTreeSet<&str> = listed.iter().map(|item| item.id.as_str()).collect();
    assert_eq!(ids.len(), listed.len());
}

#[test]
fn virtual_tick_catchup_and_snapshot_restart_roundtrip_preserve_state() {
    let mut fixture = synthetic_virtual_fixture_relaxed_caps(733);
    let profile = funded_profile(&mut fixture.world, "Virtual Restart");
    let stack_sku = ready_stackable_sku(&fixture.world, &fixture.catalog);
    let unique_sku = fixture.unique_sku.clone();
    let world = &mut fixture.world;
    let stack_before = world.vault_stock_units(&stack_sku);
    let unique_before = world.vault_stock_units(&unique_sku);
    let _ = checkout_stack(world, &profile, &stack_sku, 2);
    let offer = world.vault_available_offer_instances(&unique_sku)[0].clone();
    let quote = instance_quote(world, &offer, Some(&profile)).expect("quote");
    let request = CheckoutRequest {
        items: vec![CheckoutLineRequest {
            instance_id: Some(offer.id.clone()),
            sku: None,
            qty: Some(1),
            expected_unit_price_cents: Some(quote.sale_cents),
        }],
        expected_total_cents: Some(quote.sale_cents),
        accept_changed: false,
    };
    let bought = world
        .execute_checkout(&profile, &request, world.world_time_ms)
        .expect("unique checkout");
    let purchased_id = bought.purchased_instances[0].clone();
    let tick_ms = world.rules.tick_ms.max(1);
    let summary = world.catch_up_offline(world.last_clock_real_ms + tick_ms);
    assert!(summary.ticks >= 1, "catch-up crossed a tick");
    assert!(
        world.vault.skus.len() < 256,
        "vault SKU states remain sparse: {}",
        world.vault.skus.len()
    );
    assert!(
        world.vault.stock_units.len() < 256,
        "vault stock overrides remain sparse: {}",
        world.vault.stock_units.len()
    );
    let sold_slots = world.vault_virtual_sold_slots(&unique_sku);
    assert!(sold_slots.contains(&0));
    assert_eq!(world.vault_stock_units(&stack_sku), stack_before - 2);
    assert_eq!(world.vault_stock_units(&unique_sku), unique_before - 1);
    assert!(world.instance(&purchased_id).is_some());
    let encoded =
        serde_json::to_vec(&world.to_snapshot_value().expect("snapshot")).expect("encode snapshot");
    assert!(encoded.len() < 8 * 1024 * 1024);
    let loaded_main =
        World::from_snapshot_value(world.to_snapshot_value().expect("snapshot value"))
            .expect("decode snapshot");
    let mut loaded = loaded_main;
    loaded
        .hydrate_loaded_snapshot(&fixture.catalog, &fixture.content)
        .expect("hydrate loaded snapshot");
    assert!(loaded.vault_virtual_stock_enabled());
    assert_eq!(loaded.vault.skus, world.vault.skus);
    assert_eq!(loaded.vault.stock_units, world.vault.stock_units);
    assert_eq!(
        loaded.vault_stock_units(&stack_sku),
        world.vault_stock_units(&stack_sku)
    );
    assert_eq!(
        loaded.vault_stock_units(&unique_sku),
        world.vault_stock_units(&unique_sku)
    );
    assert_eq!(loaded.vault_virtual_sold_slots(&unique_sku), sold_slots);
    assert_eq!(
        loaded.instance(&purchased_id).map(|instance| {
            (
                instance.owner_id.clone(),
                instance.float_micro,
                instance.pattern_seed,
                instance.lock_kind,
            )
        }),
        world.instance(&purchased_id).map(|instance| {
            (
                instance.owner_id.clone(),
                instance.float_micro,
                instance.pattern_seed,
                instance.lock_kind,
            )
        })
    );
    assert_eq!(loaded, *world);
    // Restart remains fully functional for virtual checkouts.
    let stack_after = loaded.vault_stock_units(&stack_sku);
    let _ = checkout_stack(&mut loaded, &profile, &stack_sku, 1);
    assert_eq!(loaded.vault_stock_units(&stack_sku), stack_after - 1);
}

#[test]
fn virtual_offer_pool_attributes_are_unique_bounded_and_deterministic() {
    let fixture = synthetic_virtual_fixture(735);
    let world = &fixture.world;
    let sku = &fixture.unique_sku;
    let meta = world.catalog.sku(sku).expect("virtual sku meta");
    let (lo, hi) = engine::vault::resolve_float_bounds(
        meta.min_float_micro,
        meta.max_float_micro,
        meta.wear.as_deref(),
    );
    let offers = engine::vault::virtual_offer_pool(world, sku);
    assert!(!offers.is_empty(), "virtual pool for {sku}");
    let mut seen_keys = BTreeSet::new();
    for offer in &offers {
        assert!(
            offer.float_micro >= lo && offer.float_micro <= hi,
            "{} float {} outside {lo}..={hi}",
            offer.id,
            offer.float_micro
        );
        let pattern_seed = offer.pattern_seed.expect("virtual pattern seed");
        assert!(
            seen_keys.insert((offer.float_micro, pattern_seed)),
            "duplicate virtual offer attribute key for {}: float {} seed {}",
            offer.id,
            offer.float_micro,
            pattern_seed
        );
    }
    assert_eq!(
        offers,
        engine::vault::virtual_offer_pool(world, sku),
        "virtual pool is deterministic"
    );
    let available = world.vault_available_offer_instances(sku);
    assert_eq!(
        available,
        world.vault_available_offer_instances(sku),
        "available virtual offers are stable"
    );
    assert!(
        available
            .iter()
            .all(|offer| { offer.float_micro >= lo && offer.float_micro <= hi }),
        "available virtual offers stay bounded"
    );

    // Floatless uniques bypass the dedupe loop and build identical offers.
    let vanilla_offers = engine::vault::virtual_offer_pool(world, &fixture.vanilla_sku);
    assert!(!vanilla_offers.is_empty());
    assert!(vanilla_offers.iter().all(|offer| {
        offer.float_micro == 0
            && offer.pattern_seed == Some(0)
            && offer.pattern_tier.is_none()
            && offer.pattern_label.is_none()
    }));
    assert_eq!(
        vanilla_offers,
        engine::vault::virtual_offer_pool(world, &fixture.vanilla_sku),
        "floatless virtual pool is deterministic"
    );
    let vanilla_slots: BTreeSet<u32> = vanilla_offers
        .iter()
        .map(|offer| parse_virtual_instance_id(&offer.id).expect("slot").1)
        .collect();
    assert_eq!(vanilla_slots.len(), vanilla_offers.len());
}

#[test]
fn virtual_floatless_bulk_checkout_mints_distinct_concrete_instances() {
    let mut fixture = synthetic_virtual_fixture(737);
    fixture
        .world
        .rules
        .vault
        .intake
        .initial
        .unique_skin_stock_range = vec![4, 4];
    let profile = funded_profile(&mut fixture.world, "Virtual Floatless Buyer");
    let world = &mut fixture.world;
    let sku = fixture.vanilla_sku.clone();
    let offers = engine::vault::virtual_offer_pool(world, &sku);
    assert_eq!(offers.len(), 4);
    assert!(offers.iter().all(|offer| {
        offer.float_micro == 0
            && offer.pattern_seed == Some(0)
            && offer.pattern_tier.is_none()
            && offer.pattern_label.is_none()
    }));
    let quote = sku_quote(world, &sku, Some(&profile)).expect("sku quote");
    for offer in &offers {
        let instance_q = instance_quote(world, offer, Some(&profile)).expect("instance quote");
        assert_eq!(instance_q.sale_cents, quote.sale_cents);
        assert_eq!(instance_q.premiums.float_bps, 0);
        assert_eq!(instance_q.premiums.pattern_bps, 0);
        assert_eq!(instance_q.premiums.total_bps, 0);
    }
    let stock_before = world.vault_stock_units(&sku);
    assert_eq!(stock_before, 4);
    let request = CheckoutRequest {
        items: vec![CheckoutLineRequest {
            instance_id: None,
            sku: Some(sku.clone()),
            qty: Some(2),
            expected_unit_price_cents: Some(quote.sale_cents),
        }],
        expected_total_cents: None,
        accept_changed: false,
    };
    let too_many = CheckoutRequest {
        items: vec![CheckoutLineRequest {
            instance_id: None,
            sku: Some(sku.clone()),
            qty: Some(5),
            expected_unit_price_cents: None,
        }],
        expected_total_cents: None,
        accept_changed: false,
    };
    let oos = world
        .preview_checkout(&profile, &too_many)
        .expect("preview");
    assert!(!oos.all_available);
    assert_eq!(oos.lines[0].reason.as_deref(), Some("out_of_stock"));
    assert_eq!(oos.lines[0].available, 4);
    let preview = world.preview_checkout(&profile, &request).expect("preview");
    assert!(preview.all_available);
    assert_eq!(preview.lines[0].kind, "bulk");
    assert_eq!(preview.lines[0].unit_price_cents, quote.sale_cents);
    assert_eq!(preview.lines[0].available, 4);
    assert_eq!(preview.item_count, 2);
    let result = world
        .execute_checkout(&profile, &request, world.world_time_ms)
        .expect("bulk checkout");
    assert_eq!(result.purchased_instances.len(), 2);
    assert!(result.purchased_stacks.is_empty());
    let unique_ids: BTreeSet<&String> = result.purchased_instances.iter().collect();
    assert_eq!(unique_ids.len(), 2);
    for id in &result.purchased_instances {
        assert!(id.starts_with("vinst_"));
        let instance = world.instance(id).expect("minted instance");
        assert_eq!(instance.owner_id, profile);
        assert_eq!(instance.sku, sku);
        assert_eq!(instance.float_micro, 0);
        assert_eq!(instance.pattern_seed, Some(0));
        assert!(instance.pattern_tier.is_none());
        assert!(instance.pattern_label.is_none());
        assert_eq!(instance.cost_basis_cents, quote.sale_cents);
        assert_eq!(instance.lock_kind, Some(LockKind::Purchase));
        assert!(!instance.promo_purchase);
    }
    assert_eq!(world.vault_stock_units(&sku), stock_before - 2);
    let sold = world.vault_virtual_sold_slots(&sku);
    assert_eq!(sold, BTreeSet::from([0, 1]));
    let remaining = world.vault_available_offer_instances(&sku);
    assert_eq!(remaining.len(), 2);
    assert!(remaining.iter().all(|offer| {
        parse_virtual_instance_id(&offer.id).is_some_and(|(_, slot)| !sold.contains(&slot))
    }));
}
