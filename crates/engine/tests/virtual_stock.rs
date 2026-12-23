//! Large-catalog virtual/lazy VAULT730 stock tests.

#![allow(clippy::too_many_lines)]

mod common;

use std::collections::BTreeSet;
use std::time::Instant;

use domain::catalog::{Catalog, parse_catalog};
use domain::enums::{Difficulty, LockKind};
use engine::vault::{
    BuybackLineRequest, BuybackRequest, CheckoutLineRequest, CheckoutRequest, HOUSE_RETAIL_ACTOR,
    IntakeState, VIRTUAL_STOCK_SKU_THRESHOLD, instance_quote, parse_virtual_instance_id, sku_quote,
    virtual_instance_id,
};
use engine::world::{World, initialize_new_world};

const T0: i64 = 1_700_006_400_000;

struct VirtualFixture {
    catalog: Catalog,
    content: domain::content::ContentBundle,
    world: World,
    stack_sku: String,
    unique_sku: String,
    vanilla_sku: String,
}

fn repository_data_dir() -> std::path::PathBuf {
    std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../data")
}

fn synthetic_virtual_fixture(seed: u64) -> VirtualFixture {
    let (base_catalog, content) = common::load_catalog_and_content(&repository_data_dir());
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
    let mut vanilla = unique_template.clone();
    vanilla.id = format!("{}_virt_vanilla_variant", unique_template.id);
    vanilla.wear = None;
    vanilla.wear_name = None;
    vanilla.min_float_micro = None;
    vanilla.max_float_micro = None;
    vanilla.edition = Some("normal".to_string());
    vanilla.display_name = format!("{} (Vanilla)", vanilla.display_name);
    let vanilla_sku = vanilla.id.clone();
    catalog.skus.push(vanilla);
    let mut index = 0usize;
    while catalog.skus.len() < VIRTUAL_STOCK_SKU_THRESHOLD + 7 {
        let mut sku = if index.is_multiple_of(2) {
            stack_template.clone()
        } else {
            unique_template.clone()
        };
        sku.id = format!("{}_virt_fill_{index}", sku.id);
        catalog.skus.push(sku);
        index += 1;
    }
    let world = initialize_new_world(&catalog, &content, &content.config, seed, T0)
        .expect("virtual synthetic world initializes");
    VirtualFixture {
        catalog,
        content,
        world,
        stack_sku,
        unique_sku,
        vanilla_sku,
    }
}

fn funded_profile(world: &mut World, name: &str) -> String {
    let id = world
        .create_profile(name, Difficulty::Standard, None, T0)
        .expect("profile")
        .id;
    world
        .profile_mut(&id)
        .expect("profile exists")
        .balances
        .vault_cents = 5_000_000_000;
    id
}

fn ready_stackable_sku(world: &World, catalog: &Catalog) -> String {
    catalog
        .skus
        .iter()
        .filter(|sku| sku.stackable)
        .find(|sku| {
            world.vault_effective_sku_state(&sku.id).intake_state == IntakeState::Open
                && world.vault_stock_units(&sku.id) >= 6
                && sku_quote(world, &sku.id, None).is_ok_and(|quote| quote.buyback_cents.is_some())
        })
        .map(|sku| sku.id.clone())
        .expect("open stackable with buyback")
}

fn checkout_stack(
    world: &mut World,
    profile: &str,
    sku: &str,
    qty: u64,
) -> engine::vault::CheckoutResult {
    let quote = sku_quote(world, sku, Some(profile)).expect("stack quote");
    let request = CheckoutRequest {
        items: vec![CheckoutLineRequest {
            instance_id: None,
            sku: Some(sku.to_string()),
            qty: Some(qty),
            expected_unit_price_cents: Some(quote.sale_cents),
        }],
        expected_total_cents: Some(
            quote
                .sale_cents
                .saturating_mul(i64::try_from(qty).unwrap_or(i64::MAX)),
        ),
        accept_changed: false,
    };
    world
        .execute_checkout(profile, &request, world.world_time_ms)
        .expect("stack checkout")
}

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
    assert_eq!(result.purchased_instances.len(), 1);
    let purchased_id = result.purchased_instances[0].clone();
    assert_ne!(purchased_id, offer.id);
    assert!(!purchased_id.starts_with("vinst_"));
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
fn virtual_stack_checkout_buyback_and_unique_buyback_update_supply() {
    let mut fixture = synthetic_virtual_fixture(732);
    let profile = funded_profile(&mut fixture.world, "Virtual Supply Trader");
    let stack_sku = ready_stackable_sku(&fixture.world, &fixture.catalog);
    let unique_sku = fixture.unique_sku.clone();
    let world = &mut fixture.world;
    let initial_balance = world
        .profile(&profile)
        .expect("profile")
        .balances
        .vault_cents;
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

    // Still locked -> buyback rejected.
    let stack_buyback = BuybackRequest {
        items: vec![BuybackLineRequest {
            instance_id: None,
            sku: Some(stack_sku.clone()),
            qty: Some(2),
        }],
    };
    assert!(world.preview_buyback(&profile, &stack_buyback).is_err());
    world.world_time_ms = T0 + i64::try_from(world.rules.purchase_lock_ms).unwrap_or(0) + 1;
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
    let concrete_house: u64 = world
        .inventory
        .stacks
        .values()
        .filter(|stack| {
            stack.owner_id == HOUSE_RETAIL_ACTOR && stack.sku == stack_sku && stack.qty > 0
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
    let mut fixture = synthetic_virtual_fixture(733);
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
#[ignore = "manual full-catalog verification; requires /tmp/opencode/full-data/catalog.json"]
fn full_catalog_virtual_stock_manual_verification() {
    let full_path = std::path::PathBuf::from("/tmp/opencode/full-data/catalog.json");
    let catalog_text = std::fs::read_to_string(&full_path).expect("full catalog fixture");
    let catalog = parse_catalog(&catalog_text).expect("full catalog parses");
    let (_, content) = common::load_catalog_and_content(&repository_data_dir());
    let started = Instant::now();
    let mut world = initialize_new_world(&catalog, &content, &content.config, 730, T0)
        .expect("full catalog world initializes");
    let init_ms = started.elapsed().as_millis();
    assert!(catalog.skus.len() >= 38_000, "full catalog SKU count");
    assert!(world.vault_virtual_stock_enabled());
    assert!(
        world.vault.skus.len() < 128,
        "sparse per-SKU vault state at init: {}",
        world.vault.skus.len()
    );
    assert!(
        world.vault.stock_units.len() < 128,
        "sparse stock overrides at init: {}",
        world.vault.stock_units.len()
    );
    assert!(
        !world
            .inventory
            .instances
            .values()
            .any(|instance| instance.owner_id == HOUSE_RETAIL_ACTOR)
    );
    assert!(
        !world
            .inventory
            .stacks
            .values()
            .any(|stack| stack.owner_id == HOUSE_RETAIL_ACTOR)
    );
    let mut missing_stock = 0usize;
    let mut missing_offers = 0usize;
    let mut vanilla_count = 0usize;
    let mut equipment_count = 0usize;
    let mut equipment_sku = None;
    let mut vanilla_sku = None;
    for sku in &catalog.skus {
        if world.vault_stock_units(&sku.id) == 0 {
            missing_stock += 1;
        }
        if sku.category == "equipment" || sku.category == "Equipment" {
            equipment_count += 1;
            equipment_sku.get_or_insert_with(|| sku.id.clone());
        }
        if !sku.stackable {
            let offers = world.vault_available_offer_instances(&sku.id);
            if offers.is_empty() {
                missing_offers += 1;
            } else if offers.iter().any(|offer| offer.wear.is_none()) {
                vanilla_count += 1;
                vanilla_sku.get_or_insert_with(|| sku.id.clone());
            }
        }
    }
    assert_eq!(missing_stock, 0, "every SKU has virtual stock");
    assert_eq!(
        missing_offers, 0,
        "every unique SKU has concrete virtual offers"
    );
    assert!(vanilla_count > 0, "optional-wear vanilla uniques covered");
    assert!(equipment_count > 0, "Equipment category covered");
    for sku in [equipment_sku, vanilla_sku].into_iter().flatten() {
        let quote = sku_quote(&world, &sku, None).expect("edge SKU quote");
        assert!(quote.sale_cents > 0 && quote.stock_units > 0);
    }
    let snapshot_value = world.to_snapshot_value().expect("snapshot");
    let encoded = serde_json::to_vec(&snapshot_value).expect("encode snapshot");
    eprintln!(
        "full_catalog perf: init_ms={init_ms} snapshot_bytes={} vault_skus={} stock_overrides={} vanilla_uniques={} equipment_skus={}",
        encoded.len(),
        world.vault.skus.len(),
        world.vault.stock_units.len(),
        vanilla_count,
        equipment_count,
    );
    assert!(encoded.len() < 32 * 1024 * 1024, "snapshot under 32 MB");
    let profile = funded_profile(&mut world, "Full Catalog Tester");
    let stack_sku = ready_stackable_sku(&world, &catalog);
    let stack_before = world.vault_stock_units(&stack_sku);
    let unique_sku = catalog
        .skus
        .iter()
        .find(|sku| !sku.stackable && !world.vault_available_offer_instances(&sku.id).is_empty())
        .map(|sku| sku.id.clone())
        .expect("full catalog unique SKU");
    let unique_before = world.vault_stock_units(&unique_sku);
    let offer = world.vault_available_offer_instances(&unique_sku)[0].clone();
    let offer_quote = instance_quote(&world, &offer, Some(&profile)).expect("offer quote");
    let offer_request = CheckoutRequest {
        items: vec![CheckoutLineRequest {
            instance_id: Some(offer.id.clone()),
            sku: None,
            qty: Some(1),
            expected_unit_price_cents: Some(offer_quote.sale_cents),
        }],
        expected_total_cents: Some(offer_quote.sale_cents),
        accept_changed: false,
    };
    let bought = world
        .execute_checkout(&profile, &offer_request, world.world_time_ms)
        .expect("full catalog unique checkout");
    assert_eq!(bought.purchased_instances.len(), 1);
    assert_eq!(world.vault_stock_units(&unique_sku), unique_before - 1);
    assert!(world.instance(&bought.purchased_instances[0]).is_some());
    let tick_ms = world.rules.tick_ms.max(1);
    let tick_started = Instant::now();
    let catchup = world.catch_up_offline(world.last_clock_real_ms + tick_ms);
    let tick_ms = tick_started.elapsed().as_millis();
    assert!(catchup.ticks >= 1, "full catalog tick/catch-up ran");
    let _ = checkout_stack(&mut world, &profile, &stack_sku, 1);
    assert_eq!(world.vault_stock_units(&stack_sku), stack_before - 1);
    let reset_started = Instant::now();
    let reset_world = initialize_new_world(&catalog, &content, &content.config, 730, T0)
        .expect("full catalog world resets");
    let reset_ms = reset_started.elapsed().as_millis();
    let reset_bytes = serde_json::to_vec(&reset_world.to_snapshot_value().expect("reset snapshot"))
        .expect("encode reset snapshot")
        .len();
    assert!(reset_bytes < 32 * 1024 * 1024);
    assert!(reset_world.vault.stock_units.is_empty());
    eprintln!(
        "full_catalog perf: catchup_tick_ms={tick_ms} tick_count={} concrete_house_stacks={} concrete_house_instances={} reset_ms={reset_ms} reset_snapshot_bytes={reset_bytes}",
        catchup.ticks,
        world
            .inventory
            .stacks
            .values()
            .filter(|stack| stack.owner_id == HOUSE_RETAIL_ACTOR)
            .count(),
        world
            .inventory
            .instances
            .values()
            .filter(|instance| instance.owner_id == HOUSE_RETAIL_ACTOR)
            .count(),
    );
}
