//! Preview validation, stake valuation, chance formula, and stack-lot rules.

use domain::enums::{Difficulty, LockKind};
use engine::WorldError;
use engine::games::{UpgradeRequest, UpgradeStackInput, world_intrinsic_instance_value_cents};
use engine::inventory::AppliedSticker;
use engine::items::provenance::{Certificate, CertificateTier, InstanceProvenance};
use engine::mib::MibSignal;
use engine::vault::pricing::instance_value_cents;
use engine::world::World;

use super::support::*;

#[test]
fn intrinsic_stake_excludes_sticker_and_provenance_premium() {
    let (mut world, profile) = setup();
    set_price(&mut world, UNIQUE_SKU, 25_000);
    if let Some(state) = world.market.skus.get_mut(UNIQUE_SKU) {
        state.fvm_cents = 50_000;
    }
    if let Some(seed) = world.market.seeds.get_mut(UNIQUE_SKU) {
        seed.seed_price_cents = 50_000;
    }
    let instance_id = mint_unique(&mut world, &profile, UNIQUE_SKU, 42_000, 1_000);
    {
        let instance = world
            .inventory
            .instances
            .get_mut(&instance_id)
            .expect("instance exists");
        instance.pattern_seed = Some(17);
        instance.pattern_tier = Some("ruby".to_string());
        instance.pattern_label = Some("Ruby".to_string());
    }
    let plain = world
        .inventory
        .instances
        .get(&instance_id)
        .expect("instance")
        .clone();
    let intrinsic_before = world_intrinsic_instance_value_cents(&world, &plain);
    assert_eq!(
        intrinsic_before,
        world_intrinsic_instance_value_cents(&world, &plain)
    );
    {
        let instance = world
            .inventory
            .instances
            .get_mut(&instance_id)
            .expect("instance exists");
        instance.stickers.push(AppliedSticker {
            slot: 0,
            sticker_sku: STAKE_STACK.to_string(),
            applied_at_ms: T0,
            cost_basis_cents: 250_000,
        });
        instance.provenance = InstanceProvenance {
            eligible: true,
            activated_at_ms: Some(T0),
            backfilled: true,
            certificate: Some(Certificate {
                id: "cert_00000001".to_string(),
                tier: CertificateTier::Masterwork,
                score: 9_500,
                certified_at_ms: T0,
                premium_bps: 1_500,
            }),
            featured: true,
            entries: Vec::new(),
        };
    }
    let decorated = world
        .inventory
        .instances
        .get(&instance_id)
        .expect("instance")
        .clone();
    let intrinsic = world_intrinsic_instance_value_cents(&world, &decorated);
    assert_eq!(intrinsic, intrinsic_before);
    let display = instance_value_cents(&world, &decorated);
    assert!(
        display > intrinsic,
        "display value includes stickers/provenance: {display} vs {intrinsic}"
    );

    set_price(&mut world, TARGET_STACK_A, 100_000);
    let request = UpgradeRequest {
        instance_ids: vec![instance_id.clone()],
        stacks: Vec::new(),
        target_sku: Some(TARGET_STACK_A.to_string()),
        steps: None,
    };
    let preview = world
        .preview_upgrade(&profile, &request)
        .expect("preview succeeds");
    assert!(preview.valid, "errors: {:?}", preview.errors);
    let data = preview.preview.expect("preview data");
    assert_eq!(data.stake_value_cents, intrinsic);
    assert_ne!(data.stake_value_cents, display);
    let step = &data.steps[0];
    let expected_raw =
        i64::try_from(i128::from(intrinsic) * 9_500 / i128::from(100_000_i64)).expect("raw fits");
    assert_eq!(step.raw_chance_bps, expected_raw);
    assert_eq!(step.chance_bps, expected_raw);
    assert_eq!(
        data.input_summaries[0].unit_intrinsic_value_cents,
        intrinsic
    );
    assert_eq!(
        data.input_summaries[0].total_intrinsic_value_cents,
        intrinsic
    );

    // A target at or below the intrinsic stake is too cheap even though the
    // inflated display value would cover it.
    set_price(&mut world, TARGET_STACK_B, intrinsic);
    let too_cheap = UpgradeRequest {
        instance_ids: vec![instance_id.clone()],
        stacks: Vec::new(),
        target_sku: Some(TARGET_STACK_B.to_string()),
        steps: None,
    };
    let result = world
        .preview_upgrade(&profile, &too_cheap)
        .expect("preview succeeds");
    assert!(!result.valid);
    assert_eq!(error_codes(&result), vec!["upgrade_target_too_cheap"]);
    assert!(result.preview.is_none());

    // Execute win uses the same intrinsic stake chance and basis (stickers and
    // provenance are ignored in execution too).
    let serial = world.games.next_serial;
    let (win_seed, win_rolls) = find_seed_for_pattern(serial, &[expected_raw], &[true]);
    world.seed = win_seed;
    let request_win = UpgradeRequest {
        instance_ids: vec![instance_id.clone()],
        stacks: Vec::new(),
        target_sku: Some(TARGET_STACK_A.to_string()),
        steps: None,
    };
    let win = world
        .execute_upgrade(&profile, &request_win, T0 + 111)
        .expect("execute win");
    assert!(win.won);
    assert_eq!(win.steps[0].roll_bps, Some(win_rolls[0]));
    assert_eq!(win.steps[0].chance_bps, expected_raw);
    assert_eq!(win.stake_value_cents, intrinsic);
    assert_eq!(win.consumed_basis_cents, 1_000);
    let delivered = win.delivered.expect("delivered wire");
    assert_eq!(delivered.sku, TARGET_STACK_A);
    assert_eq!(delivered.estimated_value_cents, 100_000);
    assert!(!world.inventory.instances.contains_key(&instance_id));

    // Execute loss also uses intrinsic chance, consumes the stake and mints
    // nothing.
    let second_id = mint_unique(&mut world, &profile, UNIQUE_SKU, 42_000, 1_000);
    {
        let instance = world
            .inventory
            .instances
            .get_mut(&second_id)
            .expect("second instance");
        instance.pattern_seed = Some(17);
        instance.pattern_tier = Some("ruby".to_string());
        instance.pattern_label = Some("Ruby".to_string());
    }
    let loss_serial = world.games.next_serial;
    let (loss_seed, loss_rolls) = find_seed_for_pattern(loss_serial, &[expected_raw], &[false]);
    world.seed = loss_seed;
    let stacks_before = world.inventory.stacks.len();
    let request_loss = UpgradeRequest {
        instance_ids: vec![second_id.clone()],
        stacks: Vec::new(),
        target_sku: Some(TARGET_STACK_A.to_string()),
        steps: None,
    };
    let loss = world
        .execute_upgrade(&profile, &request_loss, T0 + 222)
        .expect("execute loss");
    assert!(!loss.won);
    assert_eq!(loss.steps[0].chance_bps, expected_raw);
    assert_eq!(loss.steps[0].roll_bps, Some(loss_rolls[0]));
    assert_eq!(loss.steps[0].won, Some(false));
    assert!(loss.delivered.is_none());
    assert!(!world.inventory.instances.contains_key(&second_id));
    assert_eq!(world.inventory.stacks.len(), stacks_before);
}

#[test]
fn chance_formula_applies_5pct_edge_floor_80pct_cap() {
    let (mut world, profile) = setup();
    mint_stake_stack(&mut world, &profile, 1, 10_000);
    set_price(&mut world, STAKE_STACK, 10_000);
    set_price(&mut world, TARGET_STACK_A, 20_000);
    let request = single_request(1, TARGET_STACK_A);
    let preview = world.preview_upgrade(&profile, &request).expect("preview");
    assert!(preview.valid, "{:?}", preview.errors);
    let step = &preview.preview.expect("data").steps[0];
    assert_eq!(step.stake_value_cents, 10_000);
    assert_eq!(step.target_expected_value_cents, 20_000);
    assert_eq!(step.raw_chance_bps, 4_750);
    assert_eq!(step.chance_bps, 4_750);
    assert!(!step.capped);
    assert_eq!(step.expected_prize_value_cents, 9_500);

    // Exact floor, non-trivial division: floor(10000 * 9500 / 30000) = 3166.
    set_price(&mut world, TARGET_STACK_A, 30_000);
    let preview = world.preview_upgrade(&profile, &request).expect("preview");
    assert!(preview.valid, "{:?}", preview.errors);
    let step = &preview.preview.expect("data").steps[0];
    assert_eq!(step.raw_chance_bps, 3_166);
    assert_eq!(step.chance_bps, 3_166);
    assert!(!step.capped);
    assert_eq!(step.expected_prize_value_cents, 9_498);

    // High raw chance caps at 8000 bps (floor(10000*9500/11000) = 8636).
    set_price(&mut world, TARGET_STACK_A, 11_000);
    let preview = world.preview_upgrade(&profile, &request).expect("preview");
    assert!(preview.valid, "{:?}", preview.errors);
    let step = &preview.preview.expect("data").steps[0];
    assert_eq!(step.raw_chance_bps, 8_636);
    assert_eq!(step.chance_bps, 8_000);
    assert!(step.capped);
    assert_eq!(step.expected_prize_value_cents, 8_800);

    // Target expected value <= stake rejects (strictly greater required).
    for price in [10_000_i64, 9_999] {
        set_price(&mut world, TARGET_STACK_A, price);
        let result = world.preview_upgrade(&profile, &request).expect("preview");
        assert!(!result.valid);
        assert_eq!(error_codes(&result), vec!["upgrade_target_too_cheap"]);
    }

    // Low raw chance rejects instead of clamping up to 1%.
    set_price(&mut world, STAKE_STACK, 100);
    set_price(&mut world, TARGET_STACK_A, 20_000);
    let result = world.preview_upgrade(&profile, &request).expect("preview");
    assert!(!result.valid);
    assert_eq!(error_codes(&result), vec!["upgrade_chance_too_low"]);

    // Raw exactly 100 bps is accepted (floor(100*9500/9500)=100).
    set_price(&mut world, STAKE_STACK, 100);
    set_price(&mut world, TARGET_STACK_A, 9_500);
    let preview = world.preview_upgrade(&profile, &request).expect("preview");
    assert!(preview.valid, "{:?}", preview.errors);
    assert_eq!(preview.preview.expect("data").steps[0].raw_chance_bps, 100);
}

#[test]
fn rejects_too_many_units_duplicate_ids_promo_locked_escrowed_collateral_inputs() {
    let (mut world, profile) = setup();
    set_price(&mut world, STAKE_STACK, 1_000);
    set_price(&mut world, UNIQUE_SKU, 1_000);
    set_price(&mut world, TARGET_STACK_A, 50_000);

    let check = |world: &World, request: &UpgradeRequest, expected: &str, label: &str| {
        let snapshot_before = serde_json::to_vec(world).expect("snapshot");
        let result = world
            .preview_upgrade(&profile, request)
            .unwrap_or_else(|err| panic!("{label}: preview returned {err:?}"));
        assert!(!result.valid, "{label}: expected invalid");
        assert!(result.preview.is_none(), "{label}");
        assert!(
            error_codes(&result).contains(&expected),
            "{label}: errors {:?}, expected {expected}",
            result.errors
        );
        let snapshot_after = serde_json::to_vec(world).expect("snapshot");
        assert_eq!(snapshot_before, snapshot_after, "{label}: preview mutated");
    };

    // 21 total item units.
    let too_many = UpgradeRequest {
        instance_ids: Vec::new(),
        stacks: vec![UpgradeStackInput {
            sku: STAKE_STACK.to_string(),
            qty: 21,
        }],
        target_sku: Some(TARGET_STACK_A.to_string()),
        steps: None,
    };
    check(&world, &too_many, "upgrade_too_many_items", "21 units");

    let instance_id = mint_unique(&mut world, &profile, UNIQUE_SKU, 100_000, 500);
    let duplicate_instances = UpgradeRequest {
        instance_ids: vec![instance_id.clone(), instance_id.clone()],
        stacks: Vec::new(),
        target_sku: Some(TARGET_STACK_A.to_string()),
        steps: None,
    };
    check(
        &world,
        &duplicate_instances,
        "invalid_game_request",
        "duplicate instances",
    );

    let duplicate_stacks = UpgradeRequest {
        instance_ids: Vec::new(),
        stacks: vec![
            UpgradeStackInput {
                sku: STAKE_STACK.to_string(),
                qty: 1,
            },
            UpgradeStackInput {
                sku: STAKE_STACK.to_string(),
                qty: 1,
            },
        ],
        target_sku: Some(TARGET_STACK_A.to_string()),
        steps: None,
    };
    check(
        &world,
        &duplicate_stacks,
        "invalid_game_request",
        "duplicate stack sku",
    );

    let non_stackable = UpgradeRequest {
        instance_ids: Vec::new(),
        stacks: vec![UpgradeStackInput {
            sku: UNIQUE_SKU.to_string(),
            qty: 1,
        }],
        target_sku: Some(TARGET_STACK_A.to_string()),
        steps: None,
    };
    check(
        &world,
        &non_stackable,
        "invalid_game_request",
        "non-stackable stack input",
    );

    let zero_qty = UpgradeRequest {
        instance_ids: Vec::new(),
        stacks: vec![UpgradeStackInput {
            sku: STAKE_STACK.to_string(),
            qty: 0,
        }],
        target_sku: Some(TARGET_STACK_A.to_string()),
        steps: None,
    };
    check(&world, &zero_qty, "invalid_game_request", "zero qty");

    let zero_units = UpgradeRequest {
        instance_ids: Vec::new(),
        stacks: Vec::new(),
        target_sku: Some(TARGET_STACK_A.to_string()),
        steps: None,
    };
    check(&world, &zero_units, "invalid_game_request", "zero units");

    // Missing and not-owned instances.
    let missing_instance = UpgradeRequest {
        instance_ids: vec!["inst_99999999".to_string()],
        stacks: Vec::new(),
        target_sku: Some(TARGET_STACK_A.to_string()),
        steps: None,
    };
    check(
        &world,
        &missing_instance,
        "upgrade_item_unavailable",
        "missing instance",
    );
    let other_profile = world
        .create_profile("Other", Difficulty::Standard, None, T0)
        .expect("other profile")
        .id;
    let other_instance = mint_unique(&mut world, &other_profile, UNIQUE_SKU, 100_000, 500);
    let not_owned = UpgradeRequest {
        instance_ids: vec![other_instance],
        stacks: Vec::new(),
        target_sku: Some(TARGET_STACK_A.to_string()),
        steps: None,
    };
    check(
        &world,
        &not_owned,
        "upgrade_item_unavailable",
        "not owned instance",
    );

    // Promo instance blocks preview.
    {
        let instance = world
            .inventory
            .instances
            .get_mut(&instance_id)
            .expect("instance");
        instance.promo_purchase = true;
    }
    let instance_request = UpgradeRequest {
        instance_ids: vec![instance_id.clone()],
        stacks: Vec::new(),
        target_sku: Some(TARGET_STACK_A.to_string()),
        steps: None,
    };
    check(
        &world,
        &instance_request,
        "upgrade_item_unavailable",
        "promo instance",
    );
    world
        .inventory
        .instances
        .get_mut(&instance_id)
        .expect("instance")
        .promo_purchase = false;

    // Locked instance.
    {
        let instance = world
            .inventory
            .instances
            .get_mut(&instance_id)
            .expect("instance");
        instance.unlock_at_ms = Some(world.world_time_ms + 10_000);
    }
    check(
        &world,
        &instance_request,
        "upgrade_item_unavailable",
        "locked instance",
    );
    world
        .inventory
        .instances
        .get_mut(&instance_id)
        .expect("instance")
        .unlock_at_ms = None;

    // Escrowed instance.
    world
        .inventory
        .instances
        .get_mut(&instance_id)
        .expect("instance")
        .escrow_order_id = Some("order_1".to_string());
    check(
        &world,
        &instance_request,
        "upgrade_item_unavailable",
        "escrowed instance",
    );
    world
        .inventory
        .instances
        .get_mut(&instance_id)
        .expect("instance")
        .escrow_order_id = None;

    // Collateral instance.
    world
        .inventory
        .instances
        .get_mut(&instance_id)
        .expect("instance")
        .collateral_id = Some("credit_1".to_string());
    check(
        &world,
        &instance_request,
        "upgrade_item_unavailable",
        "collateral instance",
    );
    world
        .inventory
        .instances
        .get_mut(&instance_id)
        .expect("instance")
        .collateral_id = None;

    // Stack input promo / locked / collateral.
    let stack_id = world
        .mint_stack(&profile, STAKE_STACK, 3, 3_000, "market", None, None)
        .expect("mint stack");
    let stack_request = single_request(1, TARGET_STACK_A);
    {
        let stack = world.inventory.stacks.get_mut(&stack_id).expect("stack");
        stack.promo_purchase = true;
    }
    check(
        &world,
        &stack_request,
        "upgrade_item_unavailable",
        "promo stack",
    );
    {
        let stack = world.inventory.stacks.get_mut(&stack_id).expect("stack");
        stack.promo_purchase = false;
        stack.unlock_at_ms = Some(world.world_time_ms + 10_000);
    }
    check(
        &world,
        &stack_request,
        "upgrade_item_unavailable",
        "locked stack",
    );
    {
        let stack = world.inventory.stacks.get_mut(&stack_id).expect("stack");
        stack.unlock_at_ms = None;
        stack.collateral_id = Some("credit_1".to_string());
    }
    check(
        &world,
        &stack_request,
        "upgrade_item_unavailable",
        "collateral stack",
    );
    {
        let stack = world.inventory.stacks.get_mut(&stack_id).expect("stack");
        stack.collateral_id = None;
    }
    // Eligible after clearing blockers.
    let preview = world
        .preview_upgrade(&profile, &stack_request)
        .expect("preview");
    assert!(preview.valid, "{:?}", preview.errors);

    // Execute returns structured errors and leaves the world untouched.
    let snapshot_before = serde_json::to_vec(&world).expect("snapshot");
    let too_many_result = world.execute_upgrade(&profile, &too_many, T0 + 10);
    assert!(matches!(
        too_many_result,
        Err(WorldError::UpgradeTooManyItems)
    ));
    assert_eq!(
        serde_json::to_vec(&world).expect("snapshot"),
        snapshot_before
    );
    {
        let stack = world.inventory.stacks.get_mut(&stack_id).expect("stack");
        stack.promo_purchase = true;
    }
    let promo_snapshot = serde_json::to_vec(&world).expect("snapshot");
    let promo_result = world.execute_upgrade(&profile, &stack_request, T0 + 11);
    assert!(matches!(
        promo_result,
        Err(WorldError::UpgradeItemUnavailable(_))
    ));
    assert_eq!(
        serde_json::to_vec(&world).expect("snapshot"),
        promo_snapshot
    );
}

#[test]
fn stack_lots_filter_sort_half_up_basis_and_preserve_remaining() {
    let (mut world, profile) = setup();
    set_price(&mut world, STAKE_STACK, 1_000);
    set_price(&mut world, TARGET_STACK_A, 100_000);
    let other_profile = world
        .create_profile("Other", Difficulty::Standard, None, T0)
        .expect("other profile")
        .id;

    let locked_until = world.world_time_ms + 5_000;
    let spec = |owner: &str,
                qty: u64,
                basis: i64,
                source: &str,
                acquired_at_ms: i64,
                promo: bool,
                unlock: Option<i64>,
                collateral: Option<&str>| engine::StackMintSpec {
        owner_id: owner.to_string(),
        sku: STAKE_STACK.to_string(),
        qty,
        cost_basis_total_cents: basis,
        source: source.to_string(),
        origin_source: "market".to_string(),
        unlock_at_ms: unlock,
        lock_kind: unlock.map(|_| LockKind::Purchase),
        promo_purchase: promo,
        collateral_id: collateral.map(str::to_string),
        acquired_at_ms: Some(acquired_at_ms),
        ..engine::StackMintSpec::default()
    };
    let lot_a = world
        .mint_stack_with_metadata(spec(&profile, 3, 1_000, "market", 100, false, None, None))
        .expect("lot a");
    let lot_b = world
        .mint_stack_with_metadata(spec(&profile, 5, 9_999, "promo", 50, true, None, None))
        .expect("lot b");
    let lot_c = world
        .mint_stack_with_metadata(spec(
            &profile,
            5,
            9_999,
            "market",
            60,
            false,
            Some(locked_until),
            None,
        ))
        .expect("lot c");
    let lot_d = world
        .mint_stack_with_metadata(spec(
            &profile,
            5,
            9_999,
            "market",
            70,
            false,
            None,
            Some("credit_1"),
        ))
        .expect("lot d");
    let lot_e = world
        .mint_stack_with_metadata(spec(
            &profile,
            3,
            1_000,
            "market_alt",
            200,
            false,
            None,
            None,
        ))
        .expect("lot e");
    let lot_f = world
        .mint_stack_with_metadata(spec(&profile, 2, 500, "market_f", 200, false, None, None))
        .expect("lot f");
    let other_lot = world
        .mint_stack_with_metadata(spec(
            &other_profile,
            9,
            9_000,
            "market",
            10,
            false,
            None,
            None,
        ))
        .expect("other lot");

    let snapshot_before = serde_json::to_vec(&world).expect("snapshot");
    let request = UpgradeRequest {
        instance_ids: Vec::new(),
        stacks: vec![UpgradeStackInput {
            sku: STAKE_STACK.to_string(),
            qty: 5,
        }],
        target_sku: Some(TARGET_STACK_A.to_string()),
        steps: None,
    };
    let preview = world
        .preview_upgrade(&profile, &request)
        .expect("preview succeeds");
    assert!(preview.valid, "{:?}", preview.errors);
    let data = preview.preview.expect("preview data");
    assert_eq!(data.stake_value_cents, 5_000);
    assert_eq!(data.expected_basis_cents, 1_667);
    assert_eq!(data.eligible_units, 8);
    assert_eq!(data.requested_units, 5);
    assert_eq!(data.input_summaries.len(), 2);
    let first = &data.input_summaries[0];
    assert_eq!(first.stack_id.as_deref(), Some(lot_a.as_str()));
    assert_eq!(first.item_id, None);
    assert_eq!(first.sku, STAKE_STACK);
    assert_eq!(first.qty, 3);
    assert_eq!(first.unit_intrinsic_value_cents, 1_000);
    assert_eq!(first.total_intrinsic_value_cents, 3_000);
    assert_eq!(first.cost_basis_cents, 1_000);
    let second = &data.input_summaries[1];
    assert_eq!(second.stack_id.as_deref(), Some(lot_e.as_str()));
    assert_eq!(second.qty, 2);
    assert_eq!(second.total_intrinsic_value_cents, 2_000);
    assert_eq!(second.cost_basis_cents, 667);
    assert_eq!(
        serde_json::to_vec(&world).expect("snapshot"),
        snapshot_before
    );

    // Insufficient eligible units rejects the whole request.
    let insufficient = UpgradeRequest {
        instance_ids: Vec::new(),
        stacks: vec![UpgradeStackInput {
            sku: STAKE_STACK.to_string(),
            qty: 9,
        }],
        target_sku: Some(TARGET_STACK_A.to_string()),
        steps: None,
    };
    let result = world
        .preview_upgrade(&profile, &insufficient)
        .expect("preview");
    assert!(!result.valid);
    assert_eq!(error_codes(&result), vec!["upgrade_item_unavailable"]);
    assert_eq!(
        serde_json::to_vec(&world).expect("snapshot"),
        snapshot_before
    );

    // Executing consumes the exact planned takes, preserves remaining lot
    // basis, removes empty lots, leaves ineligible lots untouched and emits
    // negative MIB supply signals.
    let serial = world.games.next_serial;
    let (seed, rolls) = find_seed_for_pattern(serial, &[475], &[true]);
    world.seed = seed;
    world.mib.pending.clear();
    let executed = world
        .execute_upgrade(&profile, &request, T0 + 50)
        .expect("execute stack take");
    assert!(executed.won, "{executed:?}");
    assert_eq!(executed.steps[0].roll_bps, Some(rolls[0]));
    assert_eq!(executed.consumed_basis_cents, 1_667);
    assert_eq!(
        executed.delivered.as_ref().expect("delivered").sku,
        TARGET_STACK_A
    );
    assert!(!world.inventory.stacks.contains_key(&lot_a));
    let remaining_e = world.inventory.stacks.get(&lot_e).expect("lot e remains");
    assert_eq!(remaining_e.qty, 1);
    assert_eq!(remaining_e.cost_basis_total_cents, 333);
    let untouched_f = world.inventory.stacks.get(&lot_f).expect("lot f untouched");
    assert_eq!(untouched_f.qty, 2);
    assert_eq!(untouched_f.cost_basis_total_cents, 500);
    for untouched in [&lot_b, &lot_c, &lot_d, &other_lot] {
        let stack = world
            .inventory
            .stacks
            .get(untouched)
            .unwrap_or_else(|| panic!("lot {untouched} exists"));
        assert_eq!(stack.qty, if *untouched == other_lot { 9 } else { 5 });
        assert!(stack.cost_basis_total_cents > 0);
    }
    for (stack_id, qty) in [(&lot_a, 3_i64), (&lot_e, 2_i64)] {
        assert!(
            world.mib.pending.iter().any(|signal| matches!(
                signal,
                MibSignal::SupplyChange { sku, delta_qty, source, related_id }
                    if sku == STAKE_STACK
                        && *delta_qty == -qty
                        && source == "game_upgrade_consume"
                        && related_id.as_deref() == Some(stack_id.as_str())
            )),
            "missing consume MIB signal for {stack_id}"
        );
    }
    let delivered_stack = world
        .inventory
        .stacks
        .get(&executed.delivered.as_ref().expect("delivered").item_id)
        .expect("delivered stack");
    assert_eq!(delivered_stack.qty, 1);
    assert_eq!(delivered_stack.cost_basis_total_cents, 1_667);
    assert_eq!(delivered_stack.source, "upgrader");
}
