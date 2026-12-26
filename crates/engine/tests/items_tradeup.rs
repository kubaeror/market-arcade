//! Trade-Up contract constraints, collection shares, float mapping,
//! StatTrak/Souvenir handling, Covert knife/glove ruling and execution.

#![allow(clippy::too_many_lines)]

mod common;

use domain::enums::{Difficulty, LockKind, LockScope};
use engine::items::{TradeUpPreview, TradeUpRequest};
use engine::vault::pricing::wear_from_float;
use engine::world::World;

const T0: i64 = 1_700_006_400_000;
const CONSUMER_VERTIGO: &str = "skin-93c8e6d94f2a_fn_normal";
const CONSUMER_INFERNO: &str = "skin-02ab67711447_fn_normal";
const CONSUMER_SOUVENIR: &str = "skin-93c8e6d94f2a_fn_souvenir";
const MILSPEC_ST: &str = "skin-5f1459fc89ae_fn_stattrak";
const MILSPEC_NORMAL: &str = "skin-5f1459fc89ae_fn_normal";
const UNCOMMON: &str = "skin-7f6fd04e5efe_fn_normal";
const COVERT_NORMAL: &str = "skin-82dc98e09ba6_fn_normal";
const COVERT_ST: &str = "skin-82dc98e09ba6_fn_stattrak";

fn setup() -> (World, String) {
    let (mut world, _) = common::market_world(T0);
    let id = world
        .create_profile("Alchemy", Difficulty::Casual, None, T0)
        .expect("profile")
        .id;
    (world, id)
}

fn mint(world: &mut World, profile: &str, sku: &str, float: i64, index: usize) -> String {
    world
        .mint_instance(profile, sku, float, None, None, 100, "test", None, None)
        .unwrap_or_else(|err| panic!("mint {sku} #{index}: {err}"))
}

fn mint_many(world: &mut World, profile: &str, sku: &str, count: usize, float: i64) -> Vec<String> {
    (0..count)
        .map(|index| mint(world, profile, sku, float, index))
        .collect()
}

fn normalized(world: &World, sku: &str, float: i64) -> i64 {
    let meta = world.catalog.sku(sku).expect("meta");
    let min = meta.min_float_micro.unwrap_or(0).clamp(0, 1_000_000);
    let max = meta
        .max_float_micro
        .unwrap_or(1_000_000)
        .clamp(min, 1_000_000);
    let span = (max - min).max(1);
    engine::valuation::mul_div_sat((float - min).clamp(0, span), 1_000_000, span)
}

#[test]
fn preview_collection_shares_probabilities_and_float_mapping() {
    let (mut world, profile) = setup();
    let mut ids = Vec::new();
    for _ in 0..6 {
        ids.push(mint(&mut world, &profile, CONSUMER_VERTIGO, 0, ids.len()));
    }
    for _ in 0..4 {
        ids.push(mint(
            &mut world,
            &profile,
            CONSUMER_INFERNO,
            1_000_000,
            ids.len(),
        ));
    }
    let preview = world
        .preview_trade_up(
            &profile,
            &TradeUpRequest {
                instance_ids: ids.clone(),
            },
        )
        .expect("preview");
    assert_eq!(preview.required_inputs, 10);
    assert_eq!(preview.contract_kind, "standard");
    assert!(!preview.stat_trak);
    assert_eq!(preview.edition, "normal");
    let share_sum: i64 = preview
        .collections
        .iter()
        .map(|row| row.probability_bps)
        .sum();
    assert_eq!(share_sum, 10_000);
    let vertigo = preview
        .collections
        .iter()
        .find(|row| row.collection.as_deref() == Some("collection-set-vertigo"))
        .expect("vertigo row");
    let inferno = preview
        .collections
        .iter()
        .find(|row| row.collection.as_deref() == Some("collection-set-inferno"))
        .expect("inferno row");
    assert_eq!(vertigo.inputs, 6);
    assert_eq!(vertigo.probability_bps, 6_000);
    assert_eq!(inferno.inputs, 4);
    assert_eq!(inferno.probability_bps, 4_000);
    assert!(vertigo.eligible_outputs >= 1 && inferno.eligible_outputs >= 1);
    let prob_sum: i64 = preview
        .possible_outputs
        .iter()
        .map(|out| out.probability_bps)
        .sum();
    assert_eq!(prob_sum, 10_000);
    assert!(preview.ev_cents > 0);
    let cost_basis_sum: i64 = ids.iter().map(|_| 100).sum();
    assert_eq!(preview.input_cost_basis_cents, cost_basis_sum);
    let expected_average = (6 * normalized(&world, CONSUMER_VERTIGO, 0)
        + 4 * normalized(&world, CONSUMER_INFERNO, 1_000_000))
        / 10;
    assert_eq!(preview.normalized_float_avg_micro, expected_average);
    // Every possible outcome has the mapped float and derived wear.
    for out in &preview.possible_outputs {
        let base = world.catalog.base(&out.base_id).expect("base");
        let min = base.min_float_micro.unwrap_or(0);
        let max = base.max_float_micro.unwrap_or(1_000_000).max(min);
        let expected = min + engine::valuation::mul_div_sat(expected_average, max - min, 1_000_000);
        assert_eq!(out.float_micro, expected);
        assert_eq!(out.wear, wear_from_float(expected));
        assert_eq!(out.edition, "normal");
        assert!(out.probability_bps > 0);
    }
}

#[test]
fn execute_consumes_inputs_mints_locked_output_and_is_deterministic() {
    let (mut world, profile) = setup();
    let ids = mint_many(&mut world, &profile, CONSUMER_VERTIGO, 10, 500_000);
    let preview: TradeUpPreview = world
        .preview_trade_up(
            &profile,
            &TradeUpRequest {
                instance_ids: ids.clone(),
            },
        )
        .expect("preview");
    let result = world
        .execute_trade_up(
            &profile,
            &TradeUpRequest {
                instance_ids: ids.clone(),
            },
            T0,
        )
        .expect("execute");
    world
        .validate_supply_ledger()
        .expect("ledger valid after trade-up");
    assert_eq!(result.consumed_instance_ids.len(), 10);
    for id in &ids {
        assert!(!world.inventory.instances.contains_key(id));
    }
    let output = world
        .inventory
        .instances
        .get(&result.output_instance_id)
        .expect("output");
    assert_eq!(output.owner_id, profile);
    assert_eq!(output.source, "trade_up");
    assert_eq!(output.cost_basis_cents, 1_000);
    assert_eq!(output.lock_kind, Some(LockKind::TradeUp));
    assert_eq!(output.lock_scope, LockScope::Market);
    assert_eq!(output.unlock_at_ms, Some(result.lock_until_ms));
    assert!(output.is_locked(world.world_time_ms));
    assert_eq!(result.cost_basis_cents, 1_000);
    assert_eq!(result.edition, "normal");
    let output_name = world
        .catalog
        .display_name_for_sku(&result.output_sku)
        .expect("output catalog display name");
    assert!(result.message.contains(&output_name));
    assert!(!result.message.contains(&result.output_sku));
    assert!(!result.message.contains("skin-"));
    let base = world
        .catalog
        .base(&result.output_base_id)
        .expect("output base");
    let min = base.min_float_micro.unwrap_or(0);
    let max = base.max_float_micro.unwrap_or(1_000_000).max(min);
    let expected_float = min
        + engine::valuation::mul_div_sat(preview.normalized_float_avg_micro, max - min, 1_000_000);
    assert_eq!(result.float_micro, expected_float);
    assert_eq!(result.wear, wear_from_float(expected_float));
    assert!(result.output_sku.starts_with(&result.output_base_id));
    // Deterministic across identical worlds/seeds.
    let run = || {
        let (mut w, p) = setup();
        let ids = mint_many(&mut w, &p, CONSUMER_VERTIGO, 10, 500_000);
        let r = w
            .execute_trade_up(&p, &TradeUpRequest { instance_ids: ids }, T0)
            .expect("execute");
        (
            r.output_sku,
            r.float_micro,
            r.wear,
            r.pattern_seed,
            r.collection,
        )
    };
    assert_eq!(run(), run());
}

#[test]
fn stattrak_contract_yields_stattrak_outputs() {
    let (mut world, profile) = setup();
    let ids = mint_many(&mut world, &profile, MILSPEC_ST, 10, 200_000);
    let preview = world
        .preview_trade_up(
            &profile,
            &TradeUpRequest {
                instance_ids: ids.clone(),
            },
        )
        .expect("preview");
    assert!(preview.stat_trak);
    assert_eq!(preview.edition, "stattrak");
    assert!(
        preview
            .possible_outputs
            .iter()
            .all(|out| out.edition == "stattrak" && out.sku.ends_with("_stattrak"))
    );
    let result = world
        .execute_trade_up(&profile, &TradeUpRequest { instance_ids: ids }, T0)
        .expect("execute");
    assert_eq!(result.edition, "stattrak");
    let output = world
        .inventory
        .instances
        .get(&result.output_instance_id)
        .expect("output");
    assert_eq!(output.edition.as_deref(), Some("stattrak"));
}

#[test]
fn souvenir_inputs_are_allowed_and_accepted_without_souvenir_output() {
    let (mut world, profile) = setup();
    // Since 2026-05-22 Souvenir skins are eligible; attributes strip and the
    // contract outputs a normal-quality item one rarity higher.
    let souvenirs = mint_many(&mut world, &profile, CONSUMER_SOUVENIR, 10, 100_000);
    let preview = world
        .preview_trade_up(
            &profile,
            &TradeUpRequest {
                instance_ids: souvenirs.clone(),
            },
        )
        .expect("souvenir allowed");
    assert!(!preview.stat_trak);
    assert_eq!(preview.edition, "normal");
    assert!(!preview.possible_outputs.is_empty());
    assert!(
        preview
            .possible_outputs
            .iter()
            .all(|out| out.edition == "normal" && !out.sku.ends_with("_souvenir"))
    );
    let result = world
        .execute_trade_up(
            &profile,
            &TradeUpRequest {
                instance_ids: souvenirs,
            },
            T0,
        )
        .expect("souvenir contract executes");
    assert_eq!(result.edition, "normal");
    let output = world
        .inventory
        .instances
        .get(&result.output_instance_id)
        .expect("output");
    assert_eq!(output.edition.as_deref(), Some("normal"));
    assert!(!result.output_sku.ends_with("_souvenir"));

    // Mixed normal + Souvenir is also allowed (both regular-quality group).
    let mut mixed_souvenir = mint_many(&mut world, &profile, CONSUMER_VERTIGO, 5, 100_000);
    mixed_souvenir.extend(mint_many(
        &mut world,
        &profile,
        CONSUMER_SOUVENIR,
        5,
        100_000,
    ));
    let preview = world
        .preview_trade_up(
            &profile,
            &TradeUpRequest {
                instance_ids: mixed_souvenir,
            },
        )
        .expect("mixed normal/souvenir preview");
    assert_eq!(preview.edition, "normal");
    assert!(!preview.stat_trak);
}

#[test]
fn invalid_inputs_mixed_editions_rarity_locks_escrow_and_count() {
    let (mut world, profile) = setup();
    // Mixed normal + StatTrak rejected.
    let mut mixed = mint_many(&mut world, &profile, MILSPEC_NORMAL, 9, 100_000);
    mixed.push(mint(&mut world, &profile, MILSPEC_ST, 100_000, 9));
    let err = world
        .preview_trade_up(
            &profile,
            &TradeUpRequest {
                instance_ids: mixed,
            },
        )
        .expect_err("mixed edition");
    assert_eq!(err.code(), "invalid_trade_up");
    // Mixed rarities rejected.
    let mut rarities = mint_many(&mut world, &profile, CONSUMER_VERTIGO, 9, 100_000);
    rarities.push(mint(&mut world, &profile, UNCOMMON, 100_000, 9));
    let err = world
        .preview_trade_up(
            &profile,
            &TradeUpRequest {
                instance_ids: rarities,
            },
        )
        .expect_err("mixed rarity");
    assert_eq!(err.code(), "invalid_trade_up");
    // Wrong count rejected.
    let nine = mint_many(&mut world, &profile, CONSUMER_VERTIGO, 9, 100_000);
    let err = world
        .preview_trade_up(&profile, &TradeUpRequest { instance_ids: nine })
        .expect_err("count");
    assert_eq!(err.code(), "invalid_trade_up");
    // Locked and escrowed inputs rejected.
    let mut locked_ids = mint_many(&mut world, &profile, CONSUMER_VERTIGO, 9, 100_000);
    let locked_id = world
        .mint_instance(
            &profile,
            CONSUMER_VERTIGO,
            100_000,
            None,
            None,
            100,
            "test",
            Some(T0 + 1_000_000),
            Some(LockKind::Purchase),
        )
        .expect("locked");
    locked_ids.push(locked_id);
    let err = world
        .preview_trade_up(
            &profile,
            &TradeUpRequest {
                instance_ids: locked_ids,
            },
        )
        .expect_err("locked");
    assert_eq!(err.code(), "item_locked");
    let mut escrowed = mint_many(&mut world, &profile, CONSUMER_VERTIGO, 10, 100_000);
    world.set_instances_escrow(&[escrowed[0].clone()], Some("order_1"));
    let err = world
        .preview_trade_up(
            &profile,
            &TradeUpRequest {
                instance_ids: std::mem::take(&mut escrowed),
            },
        )
        .expect_err("escrowed");
    assert_eq!(err.code(), "invalid_trade_up");
}

#[test]
fn covert_tradeup_excludes_floatless_absent_bound_output_bases() {
    let (mut catalog, content) = common::load_catalog_and_content(&common::curated_data_dir());
    let floatless_base_id = "skin-41061f8a5cc4".to_string();
    let floatless_sku_id = "skin-41061f8a5cc4_fn_normal".to_string();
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
    let config = content.config.clone();
    let mut world = engine::world::initialize_new_world(&catalog, &content, &config, 730, T0)
        .expect("floatless-tradeup world initializes");
    let profile = world
        .create_profile("Alchemy Floatless", Difficulty::Casual, None, T0)
        .expect("profile")
        .id;
    let ids = mint_many(&mut world, &profile, COVERT_NORMAL, 5, 250_000);
    let preview = world
        .preview_trade_up(
            &profile,
            &TradeUpRequest {
                instance_ids: ids.clone(),
            },
        )
        .expect("covert preview");
    assert!(!preview.possible_outputs.is_empty());
    assert!(
        preview
            .possible_outputs
            .iter()
            .all(|out| out.base_id != floatless_base_id),
        "floatless vanilla base must be excluded from the covert output pool"
    );
    for out in &preview.possible_outputs {
        assert_ne!(out.sku, floatless_sku_id);
        let base = world.catalog.base(&out.base_id).expect("output base");
        assert!(base.min_float_micro.is_some() && base.max_float_micro.is_some());
        let meta = world.catalog.sku(&out.sku).expect("output sku");
        assert!(!engine::vault::unique::sku_is_floatless_unique(meta));
        assert!(!out.wear.is_empty());
    }
    assert_eq!(
        preview
            .possible_outputs
            .iter()
            .map(|out| out.probability_bps)
            .sum::<i64>(),
        10_000
    );

    let result = world
        .execute_trade_up(&profile, &TradeUpRequest { instance_ids: ids }, T0)
        .expect("covert execute");
    let output_meta = world.catalog.sku(&result.output_sku).expect("output meta");
    assert!(!engine::vault::unique::sku_is_floatless_unique(output_meta));
    assert!(!result.wear.is_empty());
}

#[test]
fn covert_contracts_use_knife_glove_pool_and_restrict_st_to_knives() {
    let (mut world, profile) = setup();
    // Normal Covert: 5 inputs -> knife or glove.
    let ids = mint_many(&mut world, &profile, COVERT_NORMAL, 5, 250_000);
    let preview = world
        .preview_trade_up(
            &profile,
            &TradeUpRequest {
                instance_ids: ids.clone(),
            },
        )
        .expect("covert preview");
    assert_eq!(preview.contract_kind, "covert");
    assert_eq!(preview.required_inputs, 5);
    assert_eq!(preview.output_rarity, "rarity_ancient_weapon");
    assert!(!preview.stat_trak);
    assert!(!preview.possible_outputs.is_empty());
    for out in &preview.possible_outputs {
        let base = world.catalog.base(&out.base_id).expect("base");
        assert!(base.category == "knives" || base.category == "gloves");
    }
    let preview_prob: i64 = preview
        .possible_outputs
        .iter()
        .map(|out| out.probability_bps)
        .sum();
    assert_eq!(preview_prob, 10_000);
    let result = world
        .execute_trade_up(&profile, &TradeUpRequest { instance_ids: ids }, T0)
        .expect("covert execute");
    let output_base = world
        .catalog
        .base(&result.output_base_id)
        .expect("output base");
    assert!(output_base.category == "knives" || output_base.category == "gloves");
    assert_eq!(result.edition, "normal");
    // StatTrak Covert: knives only.
    let ids = mint_many(&mut world, &profile, COVERT_ST, 5, 250_000);
    let preview = world
        .preview_trade_up(
            &profile,
            &TradeUpRequest {
                instance_ids: ids.clone(),
            },
        )
        .expect("covert ST preview");
    assert!(preview.stat_trak);
    for out in &preview.possible_outputs {
        let base = world.catalog.base(&out.base_id).expect("base");
        assert_eq!(base.category, "knives");
        assert_eq!(out.edition, "stattrak");
    }
    let result = world
        .execute_trade_up(&profile, &TradeUpRequest { instance_ids: ids }, T0)
        .expect("covert ST execute");
    let output_base = world
        .catalog
        .base(&result.output_base_id)
        .expect("output base");
    assert_eq!(output_base.category, "knives");
    assert_eq!(result.edition, "stattrak");
}
