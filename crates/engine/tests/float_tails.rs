//! Weighted rare float tails: generated stock/container attributes stay in
//! variant/wear bounds, avoid duplicate keys and remain deterministic across
//! restart/hydration/catch-up.

#![allow(clippy::too_many_lines)]

mod common;

use std::collections::{BTreeMap, BTreeSet};

use domain::enums::Difficulty;
use engine::inventory::ItemInstance;
use engine::items::ContainerOpenRequest;
use engine::vault::pricing::wear_from_float;
use engine::vault::{
    HOUSE_RETAIL_ACTOR, HOUSE_TRADE_DESK_ACTOR, float_percentile_bps, float_rarity_for_bounds,
    resolve_float_bounds,
};
use engine::world::World;

const T0: i64 = 1_700_006_400_000;
const CASE_SKU: &str = "crate-4669_stack";
const KEY_SKU: &str = "key-1385_stack";

fn initialize(seed: u64) -> (World, domain::catalog::Catalog) {
    let (catalog, content) = common::load_catalog_and_content(&common::curated_data_dir());
    let world = engine::world::initialize_new_world(&catalog, &content, &content.config, seed, T0)
        .expect("curated world initializes");
    (world, catalog)
}

fn assert_attrs_bounded(world: &World, instance: &ItemInstance) {
    let meta = world
        .catalog
        .sku(&instance.sku)
        .expect("instance SKU exists in index");
    let (lo, hi) = resolve_float_bounds(
        meta.min_float_micro,
        meta.max_float_micro,
        meta.wear.as_deref(),
    );
    assert!(
        instance.float_micro >= lo && instance.float_micro <= hi,
        "{} float {} outside resolved {lo}..={hi}",
        instance.sku,
        instance.float_micro
    );
    let rarity = float_rarity_for_bounds(
        instance.float_micro,
        meta.min_float_micro,
        meta.max_float_micro,
    );
    assert_eq!(
        rarity.percentile_bps,
        float_percentile_bps(
            instance.float_micro,
            meta.min_float_micro.unwrap_or(0),
            meta.max_float_micro.unwrap_or(1_000_000)
        )
    );
    assert!(rarity.percentile_bps >= 0 && rarity.percentile_bps <= 10_000);
    assert!(rarity.tier.is_none() || !rarity.badges.is_empty());
}

fn open_request(sku: &str, qty: u64) -> ContainerOpenRequest {
    ContainerOpenRequest {
        sku: sku.to_string(),
        qty: Some(qty),
        all_possible: None,
    }
}

#[test]
fn seeded_concrete_and_trade_desk_pools_have_unique_bounded_attributes() {
    let (world, _catalog) = initialize(730);
    let mut seen: BTreeMap<(String, String), BTreeSet<(i64, u32)>> = BTreeMap::new();
    let mut owners: BTreeMap<String, usize> = BTreeMap::new();
    for instance in world.inventory.instances.values() {
        if instance.owner_id != HOUSE_RETAIL_ACTOR && instance.owner_id != HOUSE_TRADE_DESK_ACTOR {
            continue;
        }
        assert_attrs_bounded(&world, instance);
        let pattern_seed = instance.pattern_seed.expect("generated pattern seed");
        let inserted = seen
            .entry((instance.owner_id.clone(), instance.sku.clone()))
            .or_default()
            .insert((instance.float_micro, pattern_seed));
        assert!(
            inserted,
            "duplicate generated attribute key for {} / {}: float {} seed {}",
            instance.owner_id, instance.sku, instance.float_micro, pattern_seed
        );
        *owners.entry(instance.owner_id.clone()).or_insert(0) += 1;
    }
    assert!(
        owners.get(HOUSE_RETAIL_ACTOR).copied().unwrap_or(0) > 0,
        "seeded retail unique stock present"
    );
    assert!(
        owners.get(HOUSE_TRADE_DESK_ACTOR).copied().unwrap_or(0) > 0,
        "seeded trade desk unique stock present"
    );
}

#[test]
fn container_open_attributes_are_unique_bounded_and_deterministic() {
    let (mut first, _) = initialize(732);
    let (mut second, _) = initialize(732);
    let setup = |world: &mut World, name: &str| {
        let profile = world
            .create_profile(name, Difficulty::Standard, None, T0)
            .expect("profile")
            .id;
        let current = world
            .profile(&profile)
            .expect("profile")
            .balances
            .vault_cents;
        if 10_000_000 > current {
            let now = world.world_time_ms;
            engine::economy::fund_external_contribution(
                world,
                &profile,
                domain::enums::Wallet::Vault,
                10_000_000 - current,
                engine::economy::ExternalFundingKind::EntrantCapital,
                Some("test_float_funding".to_string()),
                "test float funding",
                now,
            )
            .expect("fund test profile");
        }
        world
            .mint_stack(&profile, CASE_SKU, 24, 2_400, "test", None, None)
            .expect("cases");
        world
            .mint_stack(&profile, KEY_SKU, 24, 3_600, "test", None, None)
            .expect("keys");
        profile
    };
    let profile_a = setup(&mut first, "Float Open");
    let profile_b = setup(&mut second, "Float Open");
    let existing: BTreeSet<(String, i64, u32)> = first
        .inventory
        .instances
        .values()
        .filter_map(|instance| {
            instance
                .pattern_seed
                .map(|seed| (instance.sku.clone(), instance.float_micro, seed))
        })
        .collect();
    let request = open_request(CASE_SKU, 20);
    let result_a = first
        .open_containers(&profile_a, &request, T0)
        .expect("first open");
    let result_b = second
        .open_containers(&profile_b, &request, T0)
        .expect("second open");
    assert_eq!(result_a, result_b, "container open rolls are deterministic");
    assert_eq!(result_a.opened_qty, 20);
    let mut new_keys: BTreeSet<(String, i64, u32)> = BTreeSet::new();
    let mut unique_checked = 0usize;
    for outcome in &result_a.results {
        if let Some(instance_id) = &outcome.instance_id {
            unique_checked += 1;
            let instance = first
                .inventory
                .instances
                .get(instance_id)
                .expect("opened instance");
            assert_attrs_bounded(&first, instance);
            let seed = instance.pattern_seed.expect("pattern seed");
            let key = (instance.sku.clone(), instance.float_micro, seed);
            assert!(
                !existing.contains(&key),
                "opened attribute key collides with existing inventory: {key:?}"
            );
            assert!(
                new_keys.insert(key.clone()),
                "duplicate opened attribute key in batch: {key:?}"
            );
            let meta = first.catalog.sku(&instance.sku).expect("meta");
            let rarity = float_rarity_for_bounds(
                instance.float_micro,
                meta.min_float_micro,
                meta.max_float_micro,
            );
            assert_eq!(outcome.float_percentile_bps, Some(rarity.percentile_bps));
            assert_eq!(outcome.float_tier, rarity.tier);
            assert_eq!(outcome.float_badges, rarity.badges);
        } else {
            assert!(outcome.stack_id.is_some());
            assert!(outcome.float_percentile_bps.is_none());
            assert!(outcome.float_badges.is_empty());
        }
    }
    assert!(
        unique_checked > 0,
        "curated case opens include unique skin outcomes"
    );
    // Reopening with deterministic world state matches across restarts.
    let snapshot = first.to_snapshot_value().expect("snapshot");
    let mut loaded = World::from_snapshot_value(snapshot).expect("decode");
    let (catalog, content) = common::load_catalog_and_content(&common::curated_data_dir());
    loaded
        .hydrate_loaded_snapshot(&catalog, &content)
        .expect("hydrate");
    assert_eq!(
        loaded.inventory.instances, first.inventory.instances,
        "opened attributes survive snapshot hydration"
    );
}

#[test]
fn container_open_derives_variants_across_full_variant_range() {
    let (mut world, _) = initialize(736);
    let profile = world
        .create_profile("Float Container Variety", Difficulty::Standard, None, T0)
        .expect("profile")
        .id;
    world
        .profile_mut(&profile)
        .expect("profile exists")
        .balances
        .vault_cents = 10_000_000;
    let qty = world.rules.crafting.containers.max_bulk_open.clamp(24, 60);
    let qty_basis = i64::try_from(qty).unwrap_or(0);
    world
        .mint_stack(
            &profile,
            CASE_SKU,
            qty,
            qty_basis.saturating_mul(100),
            "test",
            None,
            None,
        )
        .expect("cases");
    world
        .mint_stack(
            &profile,
            KEY_SKU,
            qty,
            qty_basis.saturating_mul(150),
            "test",
            None,
            None,
        )
        .expect("keys");
    let result = world
        .open_containers(&profile, &open_request(CASE_SKU, qty), T0)
        .expect("open container batch");
    assert_eq!(result.results.len(), usize::try_from(qty).unwrap_or(0));
    let mut derived_wears = BTreeSet::new();
    let mut resolved_skus = BTreeSet::new();
    for outcome in &result.results {
        let Some(instance_id) = &outcome.instance_id else {
            continue;
        };
        let instance = world
            .inventory
            .instances
            .get(instance_id)
            .expect("opened instance");
        let derived = wear_from_float(instance.float_micro);
        assert_eq!(outcome.wear.as_deref(), Some(derived));
        assert_eq!(instance.wear.as_deref(), Some(derived));
        let meta = world
            .catalog
            .sku(&instance.sku)
            .expect("resolved variant meta");
        assert_eq!(
            meta.wear.as_deref(),
            Some(derived),
            "outcome {} resolved to {} with wear {:?} but float {} derives {}",
            outcome.sku,
            instance.sku,
            meta.wear,
            instance.float_micro,
            derived
        );
        let (lo, hi) = resolve_float_bounds(meta.min_float_micro, meta.max_float_micro, None);
        assert_eq!(outcome.min_float_micro, Some(lo));
        assert_eq!(outcome.max_float_micro, Some(hi));
        assert!(instance.float_micro >= lo && instance.float_micro <= hi);
        derived_wears.insert(derived.to_string());
        resolved_skus.insert(instance.sku.clone());
    }
    assert!(
        derived_wears.len() >= 2,
        "container outcomes must span multiple derived wear bands (not clamp to the row's FT band); got wears {derived_wears:?} skus {resolved_skus:?}"
    );
    assert!(
        resolved_skus.len() >= 2,
        "container outcomes must resolve to multiple variant SKUs; got {resolved_skus:?}"
    );
}

#[test]
fn vanilla_secondary_and_quiet_seeders_keep_uniform_fallback_range() {
    let (mut catalog, content) = common::load_catalog_and_content(&common::curated_data_dir());
    let template = catalog
        .skus
        .iter()
        .find(|sku| !sku.stackable)
        .cloned()
        .expect("curated unique template");
    // Keep stackables plus one synthetic authored-vanilla unique (no catalog
    // float bounds, no wear) so every secondary/quiet unique pick lands on it.
    catalog.containers.clear();
    catalog.skus.retain(|sku| sku.stackable);
    let mut vanilla = template;
    vanilla.id = "skin-vanilla-fallback_normal".to_string();
    vanilla.wear = None;
    vanilla.wear_name = None;
    vanilla.min_float_micro = None;
    vanilla.max_float_micro = None;
    vanilla.edition = Some("normal".to_string());
    vanilla.stackable = false;
    vanilla.kind = "unique_skin_variant".to_string();
    vanilla.seed_price_cents = 1_000;
    vanilla.market_hash_name = None;
    vanilla.display_name = "Vanilla Fallback Test".to_string();
    let vanilla_sku = vanilla.id.clone();
    catalog.skus.push(vanilla);
    let world = engine::world::initialize_new_world(&catalog, &content, &content.config, 737, T0)
        .expect("synthetic vanilla world initializes");
    let mut secondary = Vec::new();
    let mut quiet = Vec::new();
    for instance in world
        .inventory
        .instances
        .values()
        .filter(|instance| instance.sku == vanilla_sku)
    {
        match instance.source.as_str() {
            "venue_initial" => secondary.push(instance.float_micro),
            "quiet_private" => quiet.push(instance.float_micro),
            _ => {}
        }
    }
    assert!(
        !secondary.is_empty(),
        "secondary venue seeding produced vanilla SKU instances"
    );
    assert!(
        !quiet.is_empty(),
        "quiet private books produced vanilla SKU instances"
    );
    for float_micro in secondary.iter().chain(quiet.iter()) {
        assert_eq!(
            *float_micro, 0,
            "floatless unique seeder instances must normalize to float_micro 0"
        );
    }
    for instance in world
        .inventory
        .instances
        .values()
        .filter(|instance| instance.sku == vanilla_sku)
    {
        assert_eq!(instance.float_micro, 0);
        assert_eq!(instance.pattern_seed, Some(0));
        assert_eq!(instance.pattern_tier, None);
        assert_eq!(instance.pattern_label, None);
    }
    // Dev-only deterministic liquidity helper also normalizes known floatless
    // SKUs to float 0 / pattern seed 0 with no pattern tier/label.
    catalog.skus.retain(|sku| sku.id == vanilla_sku);
    let mut seed_world =
        engine::world::initialize_new_world(&catalog, &content, &content.config, 738, T0)
            .expect("vanilla-only dev seed world initializes");
    seed_world
        .seed_deterministic_liquidity(1, 1, T0)
        .expect("dev liquidity seeds");
    let seed_maker_floats: Vec<i64> = seed_world
        .inventory
        .instances
        .values()
        .filter(|instance| instance.sku == vanilla_sku && instance.source == "seed")
        .map(|instance| instance.float_micro)
        .collect();
    assert_eq!(seed_maker_floats, vec![0]);
    assert!(seed_world.inventory.instances.values().all(|instance| {
        instance.sku != vanilla_sku
            || (instance.pattern_seed == Some(0)
                && instance.pattern_tier.is_none()
                && instance.pattern_label.is_none())
    }));
}

#[test]
fn restart_hydration_catchup_and_fresh_seed_reproduce_generated_attributes() {
    let (catalog, content) = common::load_catalog_and_content(&common::curated_data_dir());
    let original = initialize(733).0;
    let replay = initialize(733).0;
    assert_eq!(original.inventory.instances, replay.inventory.instances);

    let snapshot = original.to_snapshot_value().expect("snapshot");
    let mut loaded = World::from_snapshot_value(snapshot).expect("decode");
    loaded
        .hydrate_loaded_snapshot(&catalog, &content)
        .expect("hydrate");
    assert_eq!(loaded.inventory.instances, original.inventory.instances);

    let mut progressed = original.clone();
    let mut progressed_replay = replay.clone();
    let mut progressed_loaded = loaded.clone();
    progressed.advance_ticks(4);
    progressed_replay.advance_ticks(4);
    progressed_loaded.advance_ticks(4);
    assert_eq!(
        progressed.inventory.instances, progressed_replay.inventory.instances,
        "tick/catch-up progression reproduces deterministic attributes"
    );
    assert_eq!(
        progressed.inventory.instances, progressed_loaded.inventory.instances,
        "hydrated restart and catch-up preserve deterministic attributes"
    );
    for instance in progressed.inventory.instances.values().filter(|instance| {
        instance.owner_id == HOUSE_RETAIL_ACTOR || instance.owner_id == HOUSE_TRADE_DESK_ACTOR
    }) {
        assert_attrs_bounded(&progressed, instance);
    }
    // A different seed still produces different attribute draws.
    let other = initialize(734).0;
    assert_ne!(original.inventory.instances, other.inventory.instances);
}
