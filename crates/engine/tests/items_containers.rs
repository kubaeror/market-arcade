//! Container Bay preview, EV, key requirements, bulk/all-possible openings,
//! atomicity, determinism, locks, cost basis and MIB signals.

#![allow(clippy::too_many_lines)]

mod common;

use domain::catalog::DropEntry;
use domain::enums::{Difficulty, LockKind, LockScope};
use engine::items::{ContainerOpenRequest, ContainerPreview};
use engine::mib::MibSignal;
use engine::world::World;

const T0: i64 = 1_700_006_400_000;
const CASE_SKU: &str = "crate-4669_stack";
const KEY_SKU: &str = "key-1385_stack";
const KEYLESS_SKU: &str = "crate-4090_stack";

fn setup(name: &str) -> (World, String) {
    let (mut world, _) = common::market_world(T0);
    let id = world
        .create_profile(name, Difficulty::Casual, None, T0)
        .expect("profile")
        .id;
    (world, id)
}

fn request(sku: &str, qty: Option<u64>, all_possible: bool) -> ContainerOpenRequest {
    ContainerOpenRequest {
        sku: sku.to_string(),
        qty,
        all_possible: if all_possible { Some(true) } else { None },
    }
}

#[test]
fn preview_reports_odds_ev_keys_and_missing_key_errors() {
    let (mut world, profile) = setup("Preview");
    world
        .mint_stack(&profile, CASE_SKU, 5, 500, "test", None, None)
        .expect("cases");
    world
        .mint_stack(&profile, KEY_SKU, 3, 300, "test", None, None)
        .expect("keys");
    let preview: ContainerPreview = world
        .preview_container_open(&profile, &request(CASE_SKU, Some(2), false))
        .expect("preview");
    assert!(preview.requires_key);
    assert_eq!(preview.key_sku.as_deref(), Some(KEY_SKU));
    assert_eq!(preview.container_qty, 5);
    assert_eq!(preview.key_qty, 3);
    assert_eq!(preview.max_opens, 3);
    assert!(preview.can_open);
    let odds_sum: i64 = preview.odds.iter().map(|entry| entry.probability_bps).sum();
    assert_eq!(odds_sum, 10_000);
    assert!(
        preview
            .odds
            .iter()
            .all(|row| !row.target_name.is_empty() && !row.target_image.is_empty())
    );
    assert!(preview.ev_per_open_cents > 0);
    assert_eq!(preview.ev_total_cents, preview.ev_per_open_cents * 2);
    assert_eq!(preview.requested_qty, 2);
    assert!(preview.lock_ms > 0);
    // Requesting more than owned keys fails preview with missing_keys reason.
    let blocked = world
        .preview_container_open(&profile, &request(CASE_SKU, Some(4), false))
        .expect("blocked preview");
    assert!(!blocked.can_open);
    assert_eq!(blocked.reason.as_deref(), Some("missing_keys"));
    let err = world
        .open_containers(&profile, &request(CASE_SKU, Some(4), false), T0)
        .expect_err("missing keys");
    match err {
        engine::WorldError::MissingKeys {
            container_sku,
            key_sku,
            required,
            available,
        } => {
            assert_eq!(container_sku, CASE_SKU);
            assert_eq!(key_sku, KEY_SKU);
            assert_eq!(required, 4);
            assert_eq!(available, 3);
        }
        other => panic!("unexpected error: {other:?}"),
    }
    // State is untouched after the failed open.
    assert_eq!(
        world
            .inventory
            .stacks
            .values()
            .filter(|s| s.owner_id == profile && s.sku == CASE_SKU)
            .map(|s| s.qty)
            .sum::<u64>(),
        5
    );
    assert_eq!(
        world
            .inventory
            .stacks
            .values()
            .filter(|s| s.owner_id == profile && s.sku == KEY_SKU)
            .map(|s| s.qty)
            .sum::<u64>(),
        3
    );
    // Keyless containers do not need keys.
    world
        .mint_stack(&profile, KEYLESS_SKU, 2, 100, "test", None, None)
        .expect("capsule");
    let keyless = world
        .preview_container_open(&profile, &request(KEYLESS_SKU, None, false))
        .expect("keyless preview");
    assert!(!keyless.requires_key);
    assert_eq!(keyless.key_qty, 0);
    assert!(keyless.can_open);
    assert_eq!(keyless.requested_qty, 1);
}

#[test]
fn open_consumes_inputs_inherits_basis_locks_and_emits_signals() {
    let (mut world, profile) = setup("Open");
    world
        .mint_stack(&profile, CASE_SKU, 2, 200, "test", None, None)
        .expect("cases");
    world
        .mint_stack(&profile, KEY_SKU, 2, 300, "test", None, None)
        .expect("keys");
    world.mib.pending.clear();
    let before = world.world_time_ms;
    let result = world
        .open_containers(&profile, &request(CASE_SKU, Some(1), false), T0)
        .expect("open");
    world
        .validate_supply_ledger()
        .expect("ledger valid after container open");
    assert_eq!(result.opened_qty, 1);
    assert_eq!(result.consumed_containers, 1);
    assert_eq!(result.consumed_keys, 1);
    assert_eq!(result.results.len(), 1);
    assert!(result.lock_until_ms > before);
    let outcome = &result.results[0];
    assert_eq!(outcome.cost_basis_cents, 100 + 150);
    assert!(outcome.estimated_value_cents > 0);
    assert_eq!(
        result.total_estimated_value_cents,
        outcome.estimated_value_cents
    );
    assert_eq!(result.best_value_cents, outcome.estimated_value_cents);
    assert!(outcome.instance_id.is_some() || outcome.stack_id.is_some());
    if let Some(instance_id) = &outcome.instance_id {
        let instance = world
            .inventory
            .instances
            .get(instance_id)
            .expect("instance");
        assert_eq!(instance.owner_id, profile);
        assert_eq!(instance.source, "container");
        assert_eq!(instance.lock_kind, Some(LockKind::Container));
        assert_eq!(instance.lock_scope, LockScope::Market);
        assert!(!instance.is_escrowed());
        assert_eq!(instance.unlock_at_ms, Some(result.lock_until_ms));
        assert!(instance.is_locked(world.world_time_ms));
        let meta = world.catalog.sku(&instance.sku).expect("meta");
        assert!(instance.float_micro >= meta.min_float_micro.unwrap_or(0));
        assert!(instance.float_micro <= meta.max_float_micro.unwrap_or(1_000_000));
        assert_eq!(
            instance.wear.as_deref(),
            Some(engine::vault::pricing::wear_from_float(
                instance.float_micro
            ))
        );
    } else if let Some(stack_id) = &outcome.stack_id {
        let stack = world.inventory.stacks.get(stack_id).expect("stack");
        assert_eq!(stack.owner_id, profile);
        assert_eq!(stack.source, "container");
        assert_eq!(stack.lock_kind, Some(LockKind::Container));
        assert_eq!(stack.lock_scope, LockScope::Market);
        assert_eq!(stack.unlock_at_ms, Some(result.lock_until_ms));
    }
    assert_eq!(
        world
            .inventory
            .stacks
            .values()
            .filter(|s| s.owner_id == profile && s.sku == CASE_SKU)
            .map(|s| s.qty)
            .sum::<u64>(),
        1
    );
    assert_eq!(
        world
            .inventory
            .stacks
            .values()
            .filter(|s| s.owner_id == profile && s.sku == KEY_SKU)
            .map(|s| s.qty)
            .sum::<u64>(),
        1
    );
    assert!(world.mib.pending.iter().any(|signal| matches!(
        signal,
        MibSignal::SupplyChange { source, .. } if source == "container_open"
    )));
    // Locked containers are still openable (only the output gets locked), and
    // keyless capsules work without keys.
    world
        .mint_stack(
            &profile,
            KEYLESS_SKU,
            2,
            80,
            "test",
            Some(T0 + 10_000_000),
            Some(LockKind::Purchase),
        )
        .expect("locked capsule");
    let keyless = world
        .open_containers(&profile, &request(KEYLESS_SKU, Some(2), false), T0)
        .expect("open keyless");
    assert_eq!(keyless.opened_qty, 2);
    assert_eq!(keyless.consumed_keys, 0);
    assert_eq!(keyless.results.len(), 2);
}

#[test]
fn bulk_limits_all_possible_and_deterministic_rng() {
    let (mut world, profile) = setup("Bulk");
    let max_bulk = world.rules.crafting.containers.max_bulk_open;
    world
        .mint_stack(
            &profile,
            KEYLESS_SKU,
            max_bulk + 5,
            i64::try_from((max_bulk + 5) * 10).expect("basis"),
            "test",
            None,
            None,
        )
        .expect("capsules");
    let err = world
        .open_containers(
            &profile,
            &request(KEYLESS_SKU, Some(max_bulk + 1), false),
            T0,
        )
        .expect_err("bulk limit");
    assert_eq!(err.code(), "invalid_qty");
    // all_possible is capped by the bulk limit.
    let result = world
        .open_containers(&profile, &request(KEYLESS_SKU, None, true), T0)
        .expect("all possible");
    assert_eq!(result.opened_qty, max_bulk);
    assert!(
        result
            .results
            .iter()
            .all(|outcome| !outcome.display_name.is_empty() && !outcome.image.is_empty())
    );
    let total_basis: i64 = result.results.iter().map(|r| r.cost_basis_cents).sum();
    assert_eq!(total_basis, i64::try_from(max_bulk).expect("qty") * 10);
    for outcome in &result.results {
        assert_eq!(outcome.cost_basis_cents, 10);
    }
    // Determinism: same seed and same operations yield identical results.
    let run = |seed_name: &str| -> Vec<String> {
        let (mut w, p) = setup(seed_name);
        w.mint_stack(&p, CASE_SKU, 3, 300, "test", None, None)
            .expect("cases");
        w.mint_stack(&p, KEY_SKU, 62, 620, "test", None, None)
            .expect("keys");
        let result = w
            .open_containers(&p, &request(CASE_SKU, Some(3), false), T0)
            .expect("open");
        result
            .results
            .into_iter()
            .map(|outcome| {
                format!(
                    "{}|{:?}|{:?}|{}",
                    outcome.sku, outcome.float_micro, outcome.instance_id, outcome.cost_basis_cents
                )
            })
            .collect()
    };
    let first = run("A");
    let second = run("B");
    assert_eq!(first, second);
}

#[test]
fn floatless_container_drop_normalizes_attributes_and_omits_wear() {
    let (mut catalog, content) = common::load_catalog_and_content(&common::curated_data_dir());
    let floatless_base_id = "skin-41061f8a5cc4".to_string();
    let floatless_sku_id = "skin-41061f8a5cc4_fn_normal".to_string();
    let rarity = catalog
        .base_items
        .iter()
        .find(|base| base.id == floatless_base_id)
        .expect("bayonet base")
        .rarity
        .clone();
    {
        let base = catalog
            .base_items
            .iter_mut()
            .find(|base| base.id == floatless_base_id)
            .expect("bayonet base");
        base.min_float_micro = None;
        base.max_float_micro = None;
    }
    for sku in catalog
        .skus
        .iter_mut()
        .filter(|sku| sku.base_id == floatless_base_id)
    {
        sku.min_float_micro = None;
        sku.max_float_micro = None;
        sku.wear = None;
        sku.wear_name = None;
    }
    {
        let container = catalog
            .containers
            .iter_mut()
            .find(|container| container.sku == KEYLESS_SKU)
            .expect("keyless container");
        container.requires_key = false;
        container.key_base_id = None;
        container.key_sku = None;
        container.key_name = None;
        container.stat_trak_chance_bps = 0;
        container.drop_table = vec![DropEntry {
            target_base_id: floatless_base_id.clone(),
            target_sku: floatless_sku_id.clone(),
            target_kind: "unique_skin_variant".to_string(),
            target_type: "skin".to_string(),
            rarity: rarity.clone(),
            group: rarity,
            probability_bps: 10_000,
            is_rare_special: true,
            stat_trak_chance_bps: 0,
            stat_trak_sku: None,
        }];
    }
    let config = content.config.clone();
    let mut world = engine::world::initialize_new_world(&catalog, &content, &config, 730, T0)
        .expect("floatless-container world initializes");
    let profile = world
        .create_profile("Floatless Container", Difficulty::Casual, None, T0)
        .expect("profile")
        .id;
    world
        .mint_stack(&profile, KEYLESS_SKU, 1, 100, "test", None, None)
        .expect("container stack");
    let result = world
        .open_containers(&profile, &request(KEYLESS_SKU, Some(1), false), T0)
        .expect("open floatless container");
    assert_eq!(result.results.len(), 1);
    let outcome = &result.results[0];
    assert_eq!(outcome.sku, floatless_sku_id);
    assert_eq!(outcome.float_micro, None);
    assert_eq!(outcome.wear, None);
    assert_eq!(outcome.min_float_micro, None);
    assert_eq!(outcome.max_float_micro, None);
    assert_eq!(outcome.float_percentile_bps, None);
    assert_eq!(outcome.float_tier, None);
    assert!(outcome.float_badges.is_empty());
    assert_eq!(outcome.pattern_seed, Some(0));
    assert_eq!(outcome.pattern_label, None);
    let instance_id = outcome.instance_id.as_ref().expect("unique instance");
    let instance = world
        .inventory
        .instances
        .get(instance_id)
        .expect("minted floatless instance");
    assert_eq!(instance.float_micro, 0);
    assert_eq!(instance.wear, None);
    assert_eq!(instance.pattern_seed, Some(0));
    assert_eq!(instance.pattern_tier, None);
    assert_eq!(instance.pattern_label, None);
}

#[test]
fn stackable_big_pull_counts_and_emits_attention_signal() {
    let (mut world, profile) = setup("StackBigPull");
    world.rules.crafting.containers.big_pull_threshold_cents = 1;
    world
        .mint_stack(&profile, KEYLESS_SKU, 1, 100, "test", None, None)
        .expect("capsule");
    world.mib.pending.clear();
    let result = world
        .open_containers(&profile, &request(KEYLESS_SKU, Some(1), false), T0)
        .expect("open keyless");
    let outcome = &result.results[0];
    assert!(outcome.stack_id.is_some(), "capsule outcome is stackable");
    assert!(outcome.big_pull);
    assert_eq!(result.big_pulls, 1);
    let stack_id = outcome.stack_id.clone().unwrap();
    assert!(world.mib.pending.iter().any(|signal| matches!(
        signal,
        MibSignal::AttentionSignal { reason, related_id: Some(id), .. }
            if reason == "big_pull" && id == &stack_id
    )));
}

#[test]
fn key_precheck_runs_after_bulk_limit_and_reports_key_sku() {
    let (mut world, profile) = setup("KeyOrder");
    let max_bulk = world.rules.crafting.containers.max_bulk_open;
    world
        .mint_stack(&profile, CASE_SKU, max_bulk + 2, 100, "test", None, None)
        .expect("cases");
    // No keys owned: oversized request must report invalid_qty, not missing_keys.
    let err = world
        .open_containers(&profile, &request(CASE_SKU, Some(max_bulk + 1), false), T0)
        .expect_err("bulk limit first");
    assert_eq!(err.code(), "invalid_qty");
    // all_possible with no keys reports missing_keys including the key SKU.
    let err = world
        .open_containers(&profile, &request(CASE_SKU, None, true), T0)
        .expect_err("missing keys");
    match err {
        engine::WorldError::MissingKeys {
            container_sku,
            key_sku,
            required,
            available,
        } => {
            assert_eq!(container_sku, CASE_SKU);
            assert_eq!(key_sku, KEY_SKU);
            assert_eq!(required, 1);
            assert_eq!(available, 0);
        }
        other => panic!("unexpected error: {other:?}"),
    }
}
