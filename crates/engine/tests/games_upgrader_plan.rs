//! Engine Upgrader plan execution stream, serial/revision invariants and
//! compact history budget tests.
#![allow(clippy::too_many_lines)]

mod common;

use std::sync::Arc;

use domain::enums::Difficulty;
use domain::games::GAME_HISTORY_RECORD_MAX_BYTES;
use domain::rng::StreamRng;
use engine::WorldError;
use engine::catalog_index::{BaseMeta, SkuMeta};
use engine::games::{
    GameRecord, OutcomeKind, UniqueCollisionSet, UpgradeRequest, UpgradeStackInput,
    UpgradeStepRequest, roll_exact_sku_prize_attrs, world_intrinsic_instance_value_cents,
};
use engine::vault::unique::pattern_for;
use engine::world::World;

const T0: i64 = 1_700_006_400_000;
const STAKE_STACK: &str = "sticker-34_stack";
const TARGET_A: &str = "keychain-5_stack";
const TARGET_B: &str = "agent-4619_stack";
const TARGET_C: &str = "music_kit-29_stack";

fn setup() -> (World, String) {
    let (mut world, _) = common::market_world(T0);
    world
        .attach_games_catalog(common::games_artifact::valid_artifact())
        .expect("games artifact attaches");
    let profile = world
        .create_profile("Plan Tester", Difficulty::Standard, None, T0)
        .expect("profile creates")
        .id;
    world
        .profile_mut(&profile)
        .expect("profile exists")
        .balances
        .vault_cents = 100_000_000;
    (world, profile)
}

fn set_price(world: &mut World, sku: &str, cents: i64) {
    world
        .market
        .pricebook_references
        .insert(sku.to_string(), cents);
}

fn mint_stake_stack(world: &mut World, profile: &str, qty: u64, basis: i64) -> String {
    world
        .mint_stack(profile, STAKE_STACK, qty, basis, "market", None, None)
        .expect("mint stake stack")
}

#[allow(clippy::too_many_arguments)]
fn insert_synthetic_sku(
    world: &mut World,
    sku: &str,
    base_name: &str,
    category: &str,
    stackable: bool,
    min: Option<i64>,
    max: Option<i64>,
) {
    let index = Arc::make_mut(&mut world.catalog);
    let base_id = format!("base_{sku}");
    index.bases.insert(
        base_id.clone(),
        BaseMeta {
            id: base_id.clone(),
            name: base_name.to_string(),
            item_type: if stackable { "sticker" } else { "skin" }.to_string(),
            category: category.to_string(),
            rarity: "rarity_rare".to_string(),
            stackable,
            ..BaseMeta::default()
        },
    );
    index.skus.insert(
        sku.to_string(),
        SkuMeta {
            base_id,
            category: category.to_string(),
            rarity: "rarity_rare".to_string(),
            stackable,
            kind: if stackable {
                "stackable"
            } else {
                "unique_skin_variant"
            }
            .to_string(),
            wear: (!stackable).then(|| "fn".to_string()),
            edition: (!stackable).then(|| "normal".to_string()),
            min_float_micro: min,
            max_float_micro: max,
            market_hash_name: Some(format!("{base_name} ({sku})")),
            display_name: format!("{base_name} ({sku})"),
            image: format!("{sku}.png"),
            ..SkuMeta::default()
        },
    );
}

fn find_seed_for_pattern(serial: u64, chances: &[i64], wins: &[bool]) -> (u64, Vec<i64>) {
    assert!(wins.len() <= chances.len());
    for seed in 0..=2_000_000_u64 {
        let mut rng = StreamRng::derive(seed, "games_upgrade", serial);
        let mut rolls = Vec::with_capacity(wins.len());
        let mut matched = true;
        for (chance, want_win) in chances.iter().zip(wins) {
            let roll = i64::try_from(rng.below(10_000)).expect("roll fits i64");
            rolls.push(roll);
            if (roll < *chance) != *want_win {
                matched = false;
                break;
            }
        }
        if matched {
            return (seed, rolls);
        }
    }
    panic!("no seed found for roll pattern");
}

fn plan_request(steps: &[&str]) -> UpgradeRequest {
    UpgradeRequest {
        instance_ids: Vec::new(),
        stacks: vec![UpgradeStackInput {
            sku: STAKE_STACK.to_string(),
            qty: 1,
        }],
        target_sku: None,
        steps: Some(
            steps
                .iter()
                .map(|sku| UpgradeStepRequest {
                    target_sku: (*sku).to_string(),
                })
                .collect(),
        ),
    }
}

#[test]
fn plan_rolls_sequential_from_single_stream_and_no_intermediate_mint() {
    // Two-step stackable all-wins plan: rolls equal consecutive draws from the
    // single games_upgrade stream.
    let (mut world, profile) = setup();
    set_price(&mut world, STAKE_STACK, 10_000);
    set_price(&mut world, TARGET_A, 20_000);
    set_price(&mut world, TARGET_B, 50_000);
    let stake_id = mint_stake_stack(&mut world, &profile, 1, 123);
    let serial = world.games.next_serial;
    let (seed, rolls) = find_seed_for_pattern(serial, &[4_750, 3_800], &[true, true]);
    world.seed = seed;
    let rng_before = world.rng;
    let stack_keys_before: std::collections::BTreeSet<String> =
        world.inventory.stacks.keys().cloned().collect();
    let instance_keys_before: std::collections::BTreeSet<String> =
        world.inventory.instances.keys().cloned().collect();
    let result = world
        .execute_upgrade(&profile, &plan_request(&[TARGET_A, TARGET_B]), T0 + 10)
        .expect("two-step plan");
    assert!(result.won);
    assert_eq!(result.serial, serial);
    assert_eq!(result.terminal_step, Some(2));
    assert_eq!(result.steps.len(), 2);
    assert_eq!(result.steps[0].roll_bps, Some(rolls[0]));
    assert_eq!(result.steps[1].roll_bps, Some(rolls[1]));
    assert_eq!(result.steps[0].won, Some(true));
    assert_eq!(result.steps[1].won, Some(true));
    assert_eq!(world.rng, rng_before);
    assert_eq!(world.games.next_serial, serial + 1);
    assert!(!world.inventory.stacks.contains_key(&stake_id));
    let new_stacks: Vec<&String> = world
        .inventory
        .stacks
        .keys()
        .filter(|id| !stack_keys_before.contains(*id))
        .collect();
    assert_eq!(new_stacks.len(), 1);
    assert_eq!(
        world.inventory.stacks.get(new_stacks[0]).expect("new").sku,
        TARGET_B,
        "intermediate target must not be minted"
    );
    assert!(
        world
            .inventory
            .instances
            .keys()
            .all(|id| instance_keys_before.contains(id))
    );
    let delivered = result.delivered.expect("delivered");
    assert_eq!(delivered.sku, TARGET_B);
    assert_eq!(delivered.estimated_value_cents, 50_000);
    let minted = world
        .inventory
        .stacks
        .get(&delivered.item_id)
        .expect("minted final");
    assert_eq!(minted.qty, 1);
    assert_eq!(minted.cost_basis_total_cents, 123);

    // Loss at step 2 of a 3-step plan: only two rolls occur; step 3 remains
    // unattempted and nothing is minted.
    let (mut world, profile) = setup();
    set_price(&mut world, STAKE_STACK, 10_000);
    set_price(&mut world, TARGET_A, 20_000);
    set_price(&mut world, TARGET_B, 50_000);
    set_price(&mut world, TARGET_C, 150_000);
    let _stake = mint_stake_stack(&mut world, &profile, 1, 123);
    let serial = world.games.next_serial;
    let chances = [4_750_i64, 3_800, 3_166];
    let (seed, rolls) = find_seed_for_pattern(serial, &chances, &[true, false]);
    world.seed = seed;
    let stack_keys_before: std::collections::BTreeSet<String> =
        world.inventory.stacks.keys().cloned().collect();
    let instance_keys_before: std::collections::BTreeSet<String> =
        world.inventory.instances.keys().cloned().collect();
    let mut direct_rng = StreamRng::derive(seed, "games_upgrade", serial);
    let direct_rolls: Vec<i64> = (0..2)
        .map(|_| i64::try_from(direct_rng.below(10_000)).expect("roll"))
        .collect();
    assert_eq!(rolls, direct_rolls);
    let result = world
        .execute_upgrade(
            &profile,
            &plan_request(&[TARGET_A, TARGET_B, TARGET_C]),
            T0 + 20,
        )
        .expect("partial plan");
    assert!(!result.won);
    assert_eq!(result.terminal_step, None);
    assert!(result.delivered.is_none());
    assert_eq!(result.steps.len(), 3);
    assert_eq!(result.steps[0].roll_bps, Some(direct_rolls[0]));
    assert_eq!(result.steps[0].won, Some(true));
    assert_eq!(result.steps[1].roll_bps, Some(direct_rolls[1]));
    assert_eq!(result.steps[1].won, Some(false));
    assert_eq!(result.steps[2].roll_bps, None);
    assert_eq!(result.steps[2].won, None);
    assert!(
        world
            .inventory
            .stacks
            .keys()
            .all(|id| stack_keys_before.contains(id))
    );
    assert!(
        world
            .inventory
            .instances
            .keys()
            .all(|id| instance_keys_before.contains(id))
    );
    assert_eq!(world.games.next_serial, serial + 1);

    // Unique terminal target attributes are drawn from the same stream after
    // all step rolls; intermediate targets are never minted.
    let mut world = {
        let (world, _) = common::market_world(T0);
        world
    };
    let unique_target = "upg_unique_final";
    insert_synthetic_sku(
        &mut world,
        unique_target,
        "Test Doppler Unique",
        "knives",
        false,
        Some(10_000),
        Some(60_000),
    );
    world
        .attach_games_catalog(common::games_artifact::valid_artifact())
        .expect("games artifact attaches");
    let profile = world
        .create_profile("Plan Tester", Difficulty::Standard, None, T0)
        .expect("profile creates")
        .id;
    set_price(&mut world, STAKE_STACK, 10_000);
    set_price(&mut world, TARGET_A, 20_000);
    set_price(&mut world, unique_target, 50_000);
    let _stake = mint_stake_stack(&mut world, &profile, 1, 555);
    let request = plan_request(&[TARGET_A, unique_target]);
    let preview = world
        .preview_upgrade(&profile, &request)
        .expect("preview plan");
    assert!(preview.valid, "{:?}", preview.errors);
    let chances: Vec<i64> = preview
        .preview
        .expect("preview data")
        .steps
        .iter()
        .map(|step| step.chance_bps)
        .collect();
    let serial = world.games.next_serial;
    let (seed, rolls) = find_seed_for_pattern(serial, &chances, &[true, true]);
    let sim_world = world.clone();
    let mut sim_rng = StreamRng::derive(seed, "games_upgrade", serial);
    let stack_keys_before: std::collections::BTreeSet<String> =
        world.inventory.stacks.keys().cloned().collect();
    let instance_keys_before: std::collections::BTreeSet<String> =
        world.inventory.instances.keys().cloned().collect();
    for _ in 0..rolls.len() {
        let _ = sim_rng.below(10_000);
    }
    let mut collisions =
        UniqueCollisionSet::from_inventory_for_skus(&sim_world, vec![unique_target.to_string()]);
    let expected_attrs =
        roll_exact_sku_prize_attrs(&sim_world, &mut sim_rng, unique_target, &mut collisions)
            .expect("roll unique attrs")
            .expect("unique attrs");
    world.seed = seed;
    let result = world
        .execute_upgrade(&profile, &request, T0 + 30)
        .expect("unique final plan executes");
    assert!(result.won, "{result:?}");
    assert_eq!(result.terminal_step, Some(2));
    assert_eq!(result.steps[0].roll_bps, Some(rolls[0]));
    assert_eq!(result.steps[1].roll_bps, Some(rolls[1]));
    let delivered = result.delivered.as_ref().expect("delivered");
    assert_eq!(delivered.kind, OutcomeKind::Instance);
    assert_eq!(delivered.sku, unique_target);
    assert_eq!(delivered.float_micro, Some(expected_attrs.float_micro));
    assert_eq!(delivered.pattern_seed, Some(expected_attrs.pattern_seed));
    let instance = world
        .inventory
        .instances
        .get(&delivered.item_id)
        .expect("delivered unique");
    assert_eq!(instance.sku, unique_target);
    assert_eq!(instance.float_micro, expected_attrs.float_micro);
    assert_eq!(instance.pattern_seed, Some(expected_attrs.pattern_seed));
    let (expected_tier, expected_label) =
        pattern_for(&world, unique_target, expected_attrs.pattern_seed);
    assert_eq!(instance.pattern_tier, expected_tier);
    assert_eq!(instance.pattern_label, expected_label);
    assert_eq!(instance.cost_basis_cents, 555);
    assert_eq!(instance.source, "upgrader");
    assert_eq!(
        result.delivered_actual_intrinsic_value_cents,
        Some(world_intrinsic_instance_value_cents(&world, instance))
    );
    assert!(
        world
            .inventory
            .stacks
            .keys()
            .all(|id| stack_keys_before.contains(id))
    );
    let new_instances: Vec<&String> = world
        .inventory
        .instances
        .keys()
        .filter(|id| !instance_keys_before.contains(*id))
        .collect();
    assert_eq!(new_instances.len(), 1);
    assert_eq!(new_instances[0], &delivered.item_id);
    let games_profile = world.games.profile(&profile).expect("games profile");
    let GameRecord::Upgrade {
        won,
        terminal_step,
        steps,
        delivered_actual_value_cents,
        ..
    } = &games_profile.history[0]
    else {
        panic!("expected Upgrade record");
    };
    assert!(*won);
    assert_eq!(*terminal_step, Some(2));
    assert_eq!(steps.len(), 2);
    assert_eq!(
        *delivered_actual_value_cents,
        result.delivered_actual_intrinsic_value_cents
    );
}

#[test]
fn preview_and_failed_execute_do_not_advance_serial_or_revision() {
    let (mut world, profile) = setup();
    set_price(&mut world, STAKE_STACK, 10_000);
    set_price(&mut world, TARGET_A, 20_000);
    set_price(&mut world, TARGET_B, 50_000);
    let _stake = mint_stake_stack(&mut world, &profile, 1, 1_000);
    let snapshot_before = serde_json::to_vec(&world).expect("snapshot");
    let serial_before = world.games.next_serial;
    let revision_before = world.revision;

    let valid = UpgradeRequest {
        instance_ids: Vec::new(),
        stacks: vec![UpgradeStackInput {
            sku: STAKE_STACK.to_string(),
            qty: 1,
        }],
        target_sku: Some(TARGET_A.to_string()),
        steps: None,
    };
    let preview = world.preview_upgrade(&profile, &valid).expect("preview");
    assert!(preview.valid, "{:?}", preview.errors);
    let invalid_preview = world
        .preview_upgrade(&profile, &plan_request(&[TARGET_A, "missing_target"]))
        .expect("invalid preview");
    assert!(!invalid_preview.valid);
    assert_eq!(
        serde_json::to_vec(&world).expect("snapshot"),
        snapshot_before
    );
    assert_eq!(world.games.next_serial, serial_before);
    assert_eq!(world.revision, revision_before);

    // Failed execute (invalid plan and invalid target) does not mutate.
    let invalid_plan = UpgradeRequest {
        instance_ids: Vec::new(),
        stacks: vec![UpgradeStackInput {
            sku: STAKE_STACK.to_string(),
            qty: 1,
        }],
        target_sku: None,
        steps: None,
    };
    let error = world
        .execute_upgrade(&profile, &invalid_plan, T0 + 1)
        .expect_err("invalid plan");
    assert!(matches!(error, WorldError::InvalidUpgradePlan(_)));
    assert_eq!(
        serde_json::to_vec(&world).expect("snapshot"),
        snapshot_before
    );
    let invalid_target = UpgradeRequest {
        instance_ids: Vec::new(),
        stacks: vec![UpgradeStackInput {
            sku: STAKE_STACK.to_string(),
            qty: 1,
        }],
        target_sku: Some("missing_target".to_string()),
        steps: None,
    };
    let error = world
        .execute_upgrade(&profile, &invalid_target, T0 + 2)
        .expect_err("invalid target");
    assert!(matches!(error, WorldError::UpgradeTargetInvalid(_)));
    let target_error = error.to_string();
    assert!(target_error.contains("unknown upgrade target"));
    assert!(!target_error.contains("missing_target"));
    assert_eq!(
        serde_json::to_vec(&world).expect("snapshot"),
        snapshot_before
    );
    assert_eq!(world.games.next_serial, serial_before);
    assert_eq!(world.revision, revision_before);

    // Successful execute advances serial/revision once and persists history.
    let (seed, _) = find_seed_for_pattern(serial_before, &[4_750], &[true]);
    world.seed = seed;
    let result = world
        .execute_upgrade(&profile, &valid, T0 + 3)
        .expect("successful execute");
    assert!(result.won);
    assert_eq!(result.serial, serial_before);
    assert_eq!(world.games.next_serial, serial_before + 1);
    assert_eq!(world.revision, revision_before + 1);
    assert_eq!(
        world
            .games
            .profile(&profile)
            .expect("games profile")
            .history
            .len(),
        1
    );
}

#[test]
fn max_20_unit_inputs_and_five_step_ladder_fits_history_budget() {
    let mut world = {
        let (world, _) = common::market_world(T0);
        world
    };
    let long_suffix = "x".repeat(80);
    let input_skus: Vec<String> = (0..20)
        .map(|index| format!("upg_budget_in_{index:02}_{long_suffix}"))
        .collect();
    let target_skus: Vec<String> = (0..5)
        .map(|index| format!("upg_budget_out_{index}_{long_suffix}"))
        .collect();
    for sku in &input_skus {
        insert_synthetic_sku(
            &mut world,
            sku,
            "Budget Input",
            "stickers",
            true,
            None,
            None,
        );
    }
    for sku in &target_skus {
        insert_synthetic_sku(
            &mut world,
            sku,
            "Budget Output",
            "stickers",
            true,
            None,
            None,
        );
    }
    world
        .attach_games_catalog(common::games_artifact::valid_artifact())
        .expect("games artifact attaches");
    let profile = world
        .create_profile("Budget Tester", Difficulty::Standard, None, T0)
        .expect("profile creates")
        .id;
    for sku in &input_skus {
        set_price(&mut world, sku, 100);
    }
    for (sku, price) in target_skus
        .iter()
        .zip([2_200_i64, 2_420, 2_662, 2_928, 3_220])
    {
        set_price(&mut world, sku, price);
    }
    let mut stacks = Vec::new();
    for sku in &input_skus {
        let id = world
            .mint_stack(&profile, sku, 1, 50, "market", None, None)
            .expect("mint input stack");
        stacks.push(id);
    }
    let request = UpgradeRequest {
        instance_ids: Vec::new(),
        stacks: input_skus
            .iter()
            .map(|sku| UpgradeStackInput {
                sku: sku.clone(),
                qty: 1,
            })
            .collect(),
        target_sku: None,
        steps: Some(
            target_skus
                .iter()
                .map(|sku| UpgradeStepRequest {
                    target_sku: sku.clone(),
                })
                .collect(),
        ),
    };
    let serial = world.games.next_serial;
    let (seed, _rolls) =
        find_seed_for_pattern(serial, &[8_000; 5], &[true, true, true, true, true]);
    world.seed = seed;
    let stack_keys_before: std::collections::BTreeSet<String> =
        world.inventory.stacks.keys().cloned().collect();
    let instance_keys_before: std::collections::BTreeSet<String> =
        world.inventory.instances.keys().cloned().collect();
    let result = world
        .execute_upgrade(&profile, &request, T0 + 400)
        .expect("max-shape ladder executes");
    assert!(result.won, "{result:?}");
    assert_eq!(result.input_summaries.len(), 20);
    assert_eq!(result.steps.len(), 5);
    assert_eq!(result.consumed_basis_cents, 1_000);
    for stack in stacks {
        assert!(!world.inventory.stacks.contains_key(&stack));
    }
    let games_profile = world.games.profile(&profile).expect("games profile");
    assert_eq!(games_profile.history.len(), 1);
    let record = &games_profile.history[0];
    let serialized_len = record.serialized_len();
    assert!(
        serialized_len <= GAME_HISTORY_RECORD_MAX_BYTES,
        "upgrade record is {serialized_len} bytes, max {GAME_HISTORY_RECORD_MAX_BYTES}"
    );
    world
        .games
        .validate_invariants()
        .expect("games state invariants hold for max-shape record");
    let delivered = result.delivered.expect("delivered");
    assert_eq!(delivered.sku, target_skus[4]);
    let new_stacks: Vec<&String> = world
        .inventory
        .stacks
        .keys()
        .filter(|id| !stack_keys_before.contains(*id))
        .collect();
    assert_eq!(new_stacks.len(), 1);
    assert_eq!(new_stacks[0], &delivered.item_id);
    assert!(
        world
            .inventory
            .instances
            .keys()
            .all(|id| instance_keys_before.contains(id))
    );
    assert_eq!(
        world
            .inventory
            .stacks
            .get(&delivered.item_id)
            .expect("minted")
            .cost_basis_total_cents,
        1_000
    );
}
