//! Ladder validation/preview/execution, failed-validation rollback, and
//! upgrader opt-in auto-sell.

use domain::games::GAME_HISTORY_RECORD_MAX_BYTES;
use engine::WorldError;
use engine::games::{
    GameRecord, OutcomeKind, UpgradeRequest, UpgradeStackInput, UpgradeStepRequest,
};
use engine::ledger::LedgerKind;
use engine::world::World;

use super::support::*;

#[test]
fn all_or_nothing_ladder_validates_all_steps_before_mutation_and_previews_cumulative() {
    let (mut world, profile) = setup();
    mint_stake_stack(&mut world, &profile, 1, 10_000);
    set_price(&mut world, STAKE_STACK, 10_000);
    set_price(&mut world, TARGET_STACK_A, 20_000);
    set_price(&mut world, TARGET_STACK_B, 50_000);
    set_price(&mut world, TARGET_STACK_C, 150_000);
    set_price(&mut world, TARGET_STACK_D, 500_000);
    set_price(&mut world, TARGET_STACK_E, 2_000_000);
    set_price(&mut world, "crate-4669_stack", 1_000_000);

    let request_with_steps = |steps: Vec<&str>| UpgradeRequest {
        instance_ids: Vec::new(),
        stacks: vec![UpgradeStackInput {
            sku: STAKE_STACK.to_string(),
            qty: 1,
        }],
        target_sku: None,
        steps: Some(
            steps
                .into_iter()
                .map(|sku| UpgradeStepRequest {
                    target_sku: sku.to_string(),
                })
                .collect(),
        ),
    };

    // One-step plan is identical to the single target path.
    let single = world
        .preview_upgrade(&profile, &request_with_steps(vec![TARGET_STACK_A]))
        .expect("preview");
    assert!(single.valid, "{:?}", single.errors);
    let single = single.preview.expect("data");
    assert_eq!(single.steps.len(), 1);
    assert_eq!(single.steps[0].chance_bps, 4_750);
    assert_eq!(single.cumulative_success_bps, 4_750);
    assert_eq!(single.cumulative_expected_prize_value_cents, 9_500);

    // Two-step plan: second stake is previous target expected value.
    let two = world
        .preview_upgrade(
            &profile,
            &request_with_steps(vec![TARGET_STACK_A, TARGET_STACK_B]),
        )
        .expect("preview");
    assert!(two.valid, "{:?}", two.errors);
    let data = two.preview.expect("data");
    assert_eq!(data.steps.len(), 2);
    assert_eq!(data.steps[0].step, 1);
    assert_eq!(data.steps[1].step, 2);
    assert_eq!(data.steps[0].stake_value_cents, 10_000);
    assert_eq!(data.steps[0].raw_chance_bps, 4_750);
    assert_eq!(data.steps[1].stake_value_cents, 20_000);
    assert_eq!(data.steps[1].raw_chance_bps, 3_800);
    assert_eq!(data.steps[1].expected_prize_value_cents, 19_000);
    // Cumulative: floor(4750 * 3800 / 10000) = 1805.
    assert_eq!(data.cumulative_success_bps, 1_805);
    // Cumulative EV: floor(4750 * 3800 * 50_000 / 10000^2) = 9_025.
    assert_eq!(data.cumulative_expected_prize_value_cents, 9_025);

    // Five steps allowed; all-or-nothing multi-step with cap/floor per step.
    let five = world
        .preview_upgrade(
            &profile,
            &request_with_steps(vec![
                TARGET_STACK_A,
                TARGET_STACK_B,
                TARGET_STACK_C,
                TARGET_STACK_D,
                TARGET_STACK_E,
            ]),
        )
        .expect("preview");
    assert!(five.valid, "{:?}", five.errors);
    let data = five.preview.expect("data");
    assert_eq!(data.steps.len(), 5);
    assert_eq!(data.steps[2].stake_value_cents, 50_000);
    assert_eq!(data.steps[3].stake_value_cents, 150_000);
    assert_eq!(data.steps[4].stake_value_cents, 500_000);
    let chances: Vec<i128> = data
        .steps
        .iter()
        .map(|s| i128::from(s.chance_bps))
        .collect();
    let product = chances.iter().product::<i128>();
    let denominator = 10_000_i128.pow(5);
    assert_eq!(
        i128::from(data.cumulative_success_bps),
        product * 10_000 / denominator
    );
    assert_eq!(
        i128::from(data.cumulative_expected_prize_value_cents),
        product * 2_000_000 / denominator
    );

    // Invalid plan shapes.
    let snapshot_before = serde_json::to_vec(&world).expect("snapshot");
    let invalid_shapes = [
        UpgradeRequest {
            instance_ids: Vec::new(),
            stacks: vec![UpgradeStackInput {
                sku: STAKE_STACK.to_string(),
                qty: 1,
            }],
            target_sku: Some(TARGET_STACK_A.to_string()),
            steps: Some(vec![UpgradeStepRequest {
                target_sku: TARGET_STACK_B.to_string(),
            }]),
        },
        UpgradeRequest {
            instance_ids: Vec::new(),
            stacks: vec![UpgradeStackInput {
                sku: STAKE_STACK.to_string(),
                qty: 1,
            }],
            target_sku: None,
            steps: None,
        },
        request_with_steps(Vec::new()),
        request_with_steps(vec![
            TARGET_STACK_A,
            TARGET_STACK_A,
            TARGET_STACK_A,
            TARGET_STACK_A,
            TARGET_STACK_A,
            TARGET_STACK_A,
        ]),
    ];
    for request in invalid_shapes {
        let result = world.preview_upgrade(&profile, &request).expect("preview");
        assert!(!result.valid);
        assert_eq!(error_codes(&result), vec!["invalid_upgrade_plan"]);
        assert!(result.preview.is_none());
    }

    // Any bad step invalidates the whole preview: step 2 too cheap after cap
    // or raw chance below floor.
    set_price(&mut world, TARGET_STACK_B, 5_000); // T <= stake 20_000 at step 2
    let result = world
        .preview_upgrade(
            &profile,
            &request_with_steps(vec![TARGET_STACK_A, TARGET_STACK_B]),
        )
        .expect("preview");
    assert!(!result.valid);
    assert_eq!(error_codes(&result), vec!["upgrade_target_too_cheap"]);
    // Target invalid in second step.
    set_price(&mut world, TARGET_STACK_B, 50_000);
    let result = world
        .preview_upgrade(
            &profile,
            &request_with_steps(vec![TARGET_STACK_A, "crate-4669_stack"]),
        )
        .expect("preview");
    assert!(!result.valid);
    assert_eq!(error_codes(&result), vec!["upgrade_target_invalid"]);
    // Raw chance too low at a later step.
    set_price(&mut world, TARGET_STACK_B, 50_000_000);
    let result = world
        .preview_upgrade(
            &profile,
            &request_with_steps(vec![TARGET_STACK_A, TARGET_STACK_B]),
        )
        .expect("preview");
    assert!(!result.valid);
    assert_eq!(error_codes(&result), vec!["upgrade_chance_too_low"]);
    set_price(&mut world, TARGET_STACK_B, 50_000);
    assert_eq!(
        serde_json::to_vec(&world).expect("snapshot"),
        snapshot_before
    );

    // Unknown fields including `stop_on_win` are rejected by serde before the
    // engine sees the request.
    let stop_on_win = r#"{
        "stacks": [{"sku":"sticker-34_stack","qty":1}],
        "steps": [{"target_sku":"keychain-5_stack"}],
        "stop_on_win": true
    }"#;
    assert!(serde_json::from_str::<UpgradeRequest>(stop_on_win).is_err());
    let unknown_stack = r#"{"stacks":[{"sku":"sticker-34_stack","qty":1,"extra":1}],"target_sku":"keychain-5_stack"}"#;
    assert!(serde_json::from_str::<UpgradeRequest>(unknown_stack).is_err());
    let unknown_step = r#"{"stacks":[{"sku":"sticker-34_stack","qty":1}],"steps":[{"target_sku":"keychain-5_stack","stop":true}]}"#;
    assert!(serde_json::from_str::<UpgradeRequest>(unknown_step).is_err());
    let parsed: UpgradeRequest = serde_json::from_str(
        r#"{"stacks":[{"sku":"sticker-34_stack","qty":1}],"steps":[{"target_sku":"keychain-5_stack"}]}"#,
    )
    .expect("valid request parses");
    let value = serde_json::to_value(&parsed).expect("request serializes");
    assert!(value.get("stop_on_win").is_none());
}

#[test]
fn ladder_all_or_nothing_rejects_partial_and_only_terminal_win_mints() {
    // Partial ladder: win step 1, lose step 2, step 3 unattempted.
    let (mut world, profile) = setup();
    set_price(&mut world, STAKE_STACK, 10_000);
    set_price(&mut world, TARGET_STACK_A, 20_000);
    set_price(&mut world, TARGET_STACK_B, 50_000);
    set_price(&mut world, TARGET_STACK_C, 150_000);
    let stake_stack_id = mint_stake_stack(&mut world, &profile, 1, 4_321);
    let serial = world.games.next_serial;
    let (seed, rolls) = find_seed_for_pattern(serial, &[4_750, 3_800, 3_166], &[true, false]);
    world.seed = seed;
    let stack_keys_before: std::collections::BTreeSet<String> =
        world.inventory.stacks.keys().cloned().collect();
    let instance_keys_before: std::collections::BTreeSet<String> =
        world.inventory.instances.keys().cloned().collect();
    let partial_request = UpgradeRequest {
        instance_ids: Vec::new(),
        stacks: vec![UpgradeStackInput {
            sku: STAKE_STACK.to_string(),
            qty: 1,
        }],
        target_sku: None,
        steps: Some(vec![
            UpgradeStepRequest {
                target_sku: TARGET_STACK_A.to_string(),
            },
            UpgradeStepRequest {
                target_sku: TARGET_STACK_B.to_string(),
            },
            UpgradeStepRequest {
                target_sku: TARGET_STACK_C.to_string(),
            },
        ]),
    };
    let partial = world
        .execute_upgrade(&profile, &partial_request, T0 + 100)
        .expect("partial ladder executes");
    assert!(!partial.won);
    assert_eq!(partial.terminal_step, None);
    assert!(partial.delivered.is_none());
    assert!(partial.delivered_expected_value_cents.is_none());
    assert!(partial.delivered_actual_intrinsic_value_cents.is_none());
    assert_eq!(partial.steps.len(), 3);
    assert_eq!(partial.steps[0].roll_bps, Some(rolls[0]));
    assert_eq!(partial.steps[0].won, Some(true));
    assert_eq!(partial.steps[1].roll_bps, Some(rolls[1]));
    assert_eq!(partial.steps[1].won, Some(false));
    assert_eq!(partial.steps[2].roll_bps, None);
    assert_eq!(partial.steps[2].won, None);
    assert_eq!(partial.steps[2].target_sku, TARGET_STACK_C);
    assert_eq!(partial.steps[2].stake_value_cents, 50_000);
    assert!(!world.inventory.stacks.contains_key(&stake_stack_id));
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
    let games_profile = world.games.profile(&profile).expect("games profile");
    let GameRecord::Upgrade {
        won,
        terminal_step,
        delivered,
        steps,
        ..
    } = &games_profile.history[0]
    else {
        panic!("expected Upgrade record");
    };
    assert!(!*won);
    assert_eq!(*terminal_step, None);
    assert!(delivered.is_none());
    assert_eq!(steps.len(), 3);
    assert_eq!(steps[2].roll_bps, None);
    assert_eq!(steps[2].won, None);
    assert_eq!(games_profile.stats.upgrade_wins, 0);
    assert_eq!(games_profile.stats.upgrade_plan_wins, 0);
    assert_eq!(games_profile.stats.upgrade_staked_value_cents, 10_000);
    assert_eq!(games_profile.stats.upgrade_target_expected_value_cents, 0);
    assert_eq!(games_profile.stats.upgrade_delivered_value_cents, 0);

    // Five-step all-wins ladder with capped 80% chances: only final target is
    // minted with the initial consumed basis.
    let (mut world, profile) = setup();
    set_price(&mut world, STAKE_STACK, 10_000);
    set_price(&mut world, TARGET_STACK_A, 11_000);
    set_price(&mut world, TARGET_STACK_B, 12_100);
    set_price(&mut world, TARGET_STACK_C, 13_310);
    set_price(&mut world, TARGET_STACK_D, 14_641);
    set_price(&mut world, TARGET_STACK_E, 16_105);
    let stake_stack_id = mint_stake_stack(&mut world, &profile, 1, 4_321);
    let serial = world.games.next_serial;
    let (seed, rolls) =
        find_seed_for_pattern(serial, &[8_000, 8_000, 8_000, 8_000, 8_000], &[true; 5]);
    world.seed = seed;
    let stack_keys_before: std::collections::BTreeSet<String> =
        world.inventory.stacks.keys().cloned().collect();
    let instance_keys_before: std::collections::BTreeSet<String> =
        world.inventory.instances.keys().cloned().collect();
    let ladder_targets = [
        TARGET_STACK_A,
        TARGET_STACK_B,
        TARGET_STACK_C,
        TARGET_STACK_D,
        TARGET_STACK_E,
    ];
    let all_wins_request = UpgradeRequest {
        instance_ids: Vec::new(),
        stacks: vec![UpgradeStackInput {
            sku: STAKE_STACK.to_string(),
            qty: 1,
        }],
        target_sku: None,
        steps: Some(
            ladder_targets
                .iter()
                .map(|sku| UpgradeStepRequest {
                    target_sku: (*sku).to_string(),
                })
                .collect(),
        ),
    };
    let all_wins = world
        .execute_upgrade(&profile, &all_wins_request, T0 + 200)
        .expect("all-wins ladder executes");
    assert!(all_wins.won, "{all_wins:?}");
    assert_eq!(all_wins.terminal_step, Some(5));
    assert_eq!(all_wins.steps.len(), 5);
    for (index, step) in all_wins.steps.iter().enumerate() {
        assert_eq!(step.step, u8::try_from(index + 1).unwrap());
        assert_eq!(step.roll_bps, Some(rolls[index]));
        assert_eq!(step.won, Some(true));
        assert_eq!(step.chance_bps, 8_000);
    }
    assert_eq!(all_wins.consumed_basis_cents, 4_321);
    assert_eq!(all_wins.delivered_expected_value_cents, Some(16_105));
    assert_eq!(
        all_wins.delivered_actual_intrinsic_value_cents,
        Some(16_105)
    );
    let delivered = all_wins.delivered.as_ref().expect("delivered");
    assert_eq!(delivered.kind, OutcomeKind::Stack);
    assert_eq!(delivered.sku, TARGET_STACK_E);
    assert_eq!(delivered.estimated_value_cents, 16_105);
    assert_eq!(delivered.roll_bps, rolls[4]);
    assert_eq!(world.games.next_serial, serial + 1);
    assert!(!world.inventory.stacks.contains_key(&stake_stack_id));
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
    for id in &new_stacks {
        let stack = world.inventory.stacks.get(*id).expect("new stack");
        for intermediate in &ladder_targets[..4] {
            assert_ne!(
                stack.sku, *intermediate,
                "intermediate target {intermediate} must not be minted"
            );
        }
    }
    let minted = world
        .inventory
        .stacks
        .get(&delivered.item_id)
        .expect("final stack");
    assert_eq!(minted.sku, TARGET_STACK_E);
    assert_eq!(minted.qty, 1);
    assert_eq!(minted.cost_basis_total_cents, 4_321);
    assert_eq!(minted.source, "upgrader");
    let games_profile = world.games.profile(&profile).expect("games profile");
    let GameRecord::Upgrade {
        won,
        terminal_step,
        delivered_expected_value_cents,
        delivered_actual_value_cents,
        steps,
        ..
    } = &games_profile.history[0]
    else {
        panic!("expected Upgrade record");
    };
    assert!(*won);
    assert_eq!(*terminal_step, Some(5));
    assert_eq!(*delivered_expected_value_cents, Some(16_105));
    assert_eq!(*delivered_actual_value_cents, Some(16_105));
    assert_eq!(steps.len(), 5);
    assert!(games_profile.history[0].serialized_len() <= GAME_HISTORY_RECORD_MAX_BYTES);
    assert_eq!(games_profile.stats.upgrade_attempts, 1);
    assert_eq!(games_profile.stats.upgrade_wins, 1);
    assert_eq!(games_profile.stats.upgrade_plan_wins, 1);
    assert_eq!(games_profile.stats.upgrade_staked_value_cents, 10_000);
    assert_eq!(
        games_profile.stats.upgrade_target_expected_value_cents,
        16_105
    );
    assert_eq!(games_profile.stats.upgrade_delivered_value_cents, 16_105);
    assert_eq!(games_profile.season.xp, 5);
    assert_eq!(
        games_profile.stats.best_upgrade_multiplier_bps,
        16_105_i64 * 10_000 / 10_000
    );

    // One-step plan form stops after its win with one mint and is not a plan win.
    let (mut world, profile) = setup();
    set_price(&mut world, STAKE_STACK, 10_000);
    set_price(&mut world, TARGET_STACK_A, 20_000);
    let _stake = mint_stake_stack(&mut world, &profile, 1, 100);
    let serial = world.games.next_serial;
    let (seed, rolls) = find_seed_for_pattern(serial, &[4_750], &[true]);
    world.seed = seed;
    let stack_keys_before: std::collections::BTreeSet<String> =
        world.inventory.stacks.keys().cloned().collect();
    let one_step = world
        .execute_upgrade(
            &profile,
            &UpgradeRequest {
                instance_ids: Vec::new(),
                stacks: vec![UpgradeStackInput {
                    sku: STAKE_STACK.to_string(),
                    qty: 1,
                }],
                target_sku: None,
                steps: Some(vec![UpgradeStepRequest {
                    target_sku: TARGET_STACK_A.to_string(),
                }]),
            },
            T0 + 300,
        )
        .expect("one-step plan executes");
    assert!(one_step.won);
    assert_eq!(one_step.terminal_step, Some(1));
    assert_eq!(one_step.steps[0].roll_bps, Some(rolls[0]));
    let new_stacks: Vec<&String> = world
        .inventory
        .stacks
        .keys()
        .filter(|id| !stack_keys_before.contains(*id))
        .collect();
    assert_eq!(new_stacks.len(), 1);
    assert_eq!(
        world
            .inventory
            .stacks
            .get(new_stacks[0])
            .expect("minted")
            .sku,
        TARGET_STACK_A
    );
    assert_eq!(
        world
            .games
            .profile(&profile)
            .expect("profile")
            .stats
            .upgrade_plan_wins,
        0
    );
}

#[test]
fn failed_validation_leaves_world_byte_identical_and_consumes_no_rng() {
    let (mut world, profile) = setup();
    set_price(&mut world, STAKE_STACK, 1_000);
    set_price(&mut world, TARGET_STACK_A, 50_000);
    set_price(&mut world, TARGET_STACK_B, 1_000);
    set_price(&mut world, UNIQUE_SKU, 1_000);
    set_price(&mut world, "crate-4669_stack", 50_000);
    insert_synthetic_sku(
        &mut world,
        "upg_vanilla_after_attach",
        "Vanilla",
        "knives",
        false,
        None,
        None,
    );
    set_price(&mut world, "upg_vanilla_after_attach", 50_000);
    let stack_id = mint_stake_stack(&mut world, &profile, 1, 1_000);
    let valid = single_request(1, TARGET_STACK_A);
    let base_snapshot = serde_json::to_vec(&world).expect("snapshot");
    let serial_before = world.games.next_serial;
    let revision_before = world.revision;

    let assert_unchanged = |world: &World, label: &str| {
        assert_eq!(
            serde_json::to_vec(world).expect("snapshot"),
            base_snapshot,
            "{label}: world mutated"
        );
        assert_eq!(world.games.next_serial, serial_before, "{label}");
        assert_eq!(world.revision, revision_before, "{label}");
    };

    let invalid_cases: Vec<(&str, UpgradeRequest, &str)> = vec![
        (
            "neither target nor steps",
            UpgradeRequest {
                instance_ids: Vec::new(),
                stacks: vec![UpgradeStackInput {
                    sku: STAKE_STACK.to_string(),
                    qty: 1,
                }],
                target_sku: None,
                steps: None,
            },
            "invalid_upgrade_plan",
        ),
        (
            "both target and steps",
            UpgradeRequest {
                instance_ids: Vec::new(),
                stacks: vec![UpgradeStackInput {
                    sku: STAKE_STACK.to_string(),
                    qty: 1,
                }],
                target_sku: Some(TARGET_STACK_A.to_string()),
                steps: Some(vec![UpgradeStepRequest {
                    target_sku: TARGET_STACK_A.to_string(),
                }]),
            },
            "invalid_upgrade_plan",
        ),
        (
            "empty steps",
            UpgradeRequest {
                instance_ids: Vec::new(),
                stacks: vec![UpgradeStackInput {
                    sku: STAKE_STACK.to_string(),
                    qty: 1,
                }],
                target_sku: None,
                steps: Some(Vec::new()),
            },
            "invalid_upgrade_plan",
        ),
        (
            "six steps",
            UpgradeRequest {
                instance_ids: Vec::new(),
                stacks: vec![UpgradeStackInput {
                    sku: STAKE_STACK.to_string(),
                    qty: 1,
                }],
                target_sku: None,
                steps: Some(
                    (0..6)
                        .map(|_| UpgradeStepRequest {
                            target_sku: TARGET_STACK_A.to_string(),
                        })
                        .collect(),
                ),
            },
            "invalid_upgrade_plan",
        ),
        (
            "too many units",
            UpgradeRequest {
                instance_ids: Vec::new(),
                stacks: vec![UpgradeStackInput {
                    sku: STAKE_STACK.to_string(),
                    qty: 21,
                }],
                target_sku: Some(TARGET_STACK_A.to_string()),
                steps: None,
            },
            "upgrade_too_many_items",
        ),
        (
            "target too cheap",
            UpgradeRequest {
                instance_ids: Vec::new(),
                stacks: vec![UpgradeStackInput {
                    sku: STAKE_STACK.to_string(),
                    qty: 1,
                }],
                target_sku: Some(TARGET_STACK_B.to_string()),
                steps: None,
            },
            "upgrade_target_too_cheap",
        ),
        (
            "excluded category",
            UpgradeRequest {
                instance_ids: Vec::new(),
                stacks: vec![UpgradeStackInput {
                    sku: STAKE_STACK.to_string(),
                    qty: 1,
                }],
                target_sku: Some("crate-4669_stack".to_string()),
                steps: None,
            },
            "upgrade_target_invalid",
        ),
        (
            "vanilla unique",
            UpgradeRequest {
                instance_ids: Vec::new(),
                stacks: vec![UpgradeStackInput {
                    sku: STAKE_STACK.to_string(),
                    qty: 1,
                }],
                target_sku: Some("upg_vanilla_after_attach".to_string()),
                steps: None,
            },
            "upgrade_target_invalid",
        ),
        (
            "missing target",
            UpgradeRequest {
                instance_ids: Vec::new(),
                stacks: vec![UpgradeStackInput {
                    sku: STAKE_STACK.to_string(),
                    qty: 1,
                }],
                target_sku: Some("missing_target".to_string()),
                steps: None,
            },
            "upgrade_target_invalid",
        ),
    ];
    for (label, request, expected_code) in invalid_cases {
        let error = world
            .execute_upgrade(&profile, &request, T0 + 1)
            .expect_err(label);
        assert_eq!(error.code(), expected_code, "{label}: {error:?}");
        assert_unchanged(&world, label);
    }

    // Raw chance below 1% rejects without mutating or consuming RNG.
    set_price(&mut world, STAKE_STACK, 100);
    set_price(&mut world, TARGET_STACK_A, 20_000);
    let low_snapshot = serde_json::to_vec(&world).expect("snapshot");
    let low = world.execute_upgrade(&profile, &valid, T0 + 2);
    assert!(
        matches!(low, Err(WorldError::UpgradeChanceTooLow)),
        "{low:?}"
    );
    assert_eq!(serde_json::to_vec(&world).expect("snapshot"), low_snapshot);
    assert_eq!(world.games.next_serial, serial_before);
    assert_eq!(world.revision, revision_before);
    set_price(&mut world, STAKE_STACK, 1_000);
    set_price(&mut world, TARGET_STACK_A, 50_000);

    // Promo and locked stakes reject without mutation.
    {
        let stack = world.inventory.stacks.get_mut(&stack_id).expect("stack");
        stack.promo_purchase = true;
    }
    let promo_snapshot = serde_json::to_vec(&world).expect("snapshot");
    let promo = world.execute_upgrade(&profile, &valid, T0 + 3);
    assert!(matches!(promo, Err(WorldError::UpgradeItemUnavailable(_))));
    assert_eq!(
        serde_json::to_vec(&world).expect("snapshot"),
        promo_snapshot
    );
    {
        let stack = world.inventory.stacks.get_mut(&stack_id).expect("stack");
        stack.promo_purchase = false;
        stack.unlock_at_ms = Some(world.world_time_ms + 1_000);
    }
    let locked_snapshot = serde_json::to_vec(&world).expect("snapshot");
    let locked = world.execute_upgrade(&profile, &valid, T0 + 4);
    assert!(matches!(locked, Err(WorldError::UpgradeItemUnavailable(_))));
    assert_eq!(
        serde_json::to_vec(&world).expect("snapshot"),
        locked_snapshot
    );
}

#[test]
fn upgrader_opt_in_auto_sell_sells_won_target_credits_and_respects_threshold_and_default_off() {
    // Default off: won target stays in inventory and no auto_sell summary.
    {
        let (mut world, profile) = setup();
        set_price(&mut world, STAKE_STACK, 10_000);
        set_price(&mut world, TARGET_STACK_A, 20_000);
        mint_stake_stack(&mut world, &profile, 1, 1_234);
        let serial = world.games.next_serial;
        let (seed, _) = find_seed_for_pattern(serial, &[4_750], &[true]);
        world.seed = seed;
        let balance_before = world.venue_balance(&profile, domain::enums::Wallet::Vault);
        let result = world
            .execute_upgrade(&profile, &single_request(1, TARGET_STACK_A), T0 + 2001)
            .expect("default-off win executes");
        assert!(result.won);
        assert!(result.auto_sell.is_none());
        let delivered = result.delivered.as_ref().expect("delivered target");
        assert_eq!(
            world
                .inventory
                .stacks
                .get(&delivered.item_id)
                .expect("retained delivered stack")
                .owner_id,
            profile
        );
        assert_eq!(
            world.venue_balance(&profile, domain::enums::Wallet::Vault),
            balance_before
        );
    }

    // Opt-in under threshold: delivered target auto-sells through buyback and
    // credits the recipient Vault wallet immediately.
    {
        let (mut world, profile) = setup();
        set_price(&mut world, STAKE_STACK, 10_000);
        set_price(&mut world, TARGET_STACK_A, 20_000);
        prepare_buyback(&mut world, &[TARGET_STACK_A]);
        set_auto_sell_threshold(&mut world, &profile, Some(25_000));
        mint_stake_stack(&mut world, &profile, 1, 1_234);
        let serial = world.games.next_serial;
        let (seed, _) = find_seed_for_pattern(serial, &[4_750], &[true]);
        world.seed = seed;
        let balance_before = world.venue_balance(&profile, domain::enums::Wallet::Vault);
        let ledger_before = world.ledger.len();
        let result = world
            .execute_upgrade(&profile, &single_request(1, TARGET_STACK_A), T0 + 2002)
            .expect("opt-in win executes");
        assert!(result.won);
        let auto_sell = result.auto_sell.as_ref().expect("auto-sell summary");
        assert_eq!(auto_sell.threshold_cents, 25_000);
        assert_eq!(auto_sell.sold_groups.len(), 1);
        let sold = &auto_sell.sold_groups[0];
        assert_eq!(sold.sku, TARGET_STACK_A);
        assert_eq!(sold.qty, 1);
        assert!(sold.proceeds_cents > 0);
        assert!(
            sold.display_name
                .as_deref()
                .is_some_and(|name| !name.is_empty())
        );
        assert!(auto_sell.skipped_groups.is_empty());
        assert_eq!(auto_sell.total_proceeds_cents, sold.proceeds_cents);
        assert_eq!(
            auto_sell.wallet_vault_after_cents,
            balance_before + auto_sell.total_proceeds_cents
        );
        assert_eq!(
            world.venue_balance(&profile, domain::enums::Wallet::Vault),
            auto_sell.wallet_vault_after_cents,
            "auto-sell proceeds credit Vault immediately"
        );
        let delivered = result.delivered.as_ref().expect("delivered target");
        assert!(
            world
                .inventory
                .stacks
                .get(&delivered.item_id)
                .is_none_or(|stack| stack.owner_id != profile),
            "auto-sold delivered stack must leave the profile"
        );
        let buyback_total: i64 = world.ledger[ledger_before..]
            .iter()
            .filter(|entry| entry.kind == LedgerKind::VaultBuyback)
            .map(|entry| entry.amount_cents)
            .sum();
        assert_eq!(buyback_total, auto_sell.total_proceeds_cents);
        assert_eq!(
            world
                .games
                .profile(&profile)
                .expect("games profile")
                .history
                .len(),
            1,
            "auto-sell does not pollute game history"
        );
        assert_eq!(world.games.next_serial, serial + 1);
    }

    // Threshold guard: when delivered value is >= threshold, skip with reason
    // and keep the item.
    {
        let (mut world, profile) = setup();
        set_price(&mut world, STAKE_STACK, 10_000);
        set_price(&mut world, TARGET_STACK_A, 20_000);
        prepare_buyback(&mut world, &[TARGET_STACK_A]);
        set_auto_sell_threshold(&mut world, &profile, Some(10_000));
        mint_stake_stack(&mut world, &profile, 1, 1_234);
        let serial = world.games.next_serial;
        let (seed, _) = find_seed_for_pattern(serial, &[4_750], &[true]);
        world.seed = seed;
        let balance_before = world.venue_balance(&profile, domain::enums::Wallet::Vault);
        let result = world
            .execute_upgrade(&profile, &single_request(1, TARGET_STACK_A), T0 + 2003)
            .expect("threshold-skipped win executes");
        assert!(result.won);
        let auto_sell = result.auto_sell.as_ref().expect("auto-sell summary");
        assert!(auto_sell.sold_groups.is_empty());
        let skipped = auto_sell
            .skipped_groups
            .iter()
            .find(|group| group.sku == TARGET_STACK_A)
            .expect("threshold skipped group");
        assert_eq!(skipped.qty, 1);
        assert_eq!(skipped.reason, "threshold_not_met");
        assert_eq!(auto_sell.total_proceeds_cents, 0);
        assert_eq!(
            world.venue_balance(&profile, domain::enums::Wallet::Vault),
            balance_before
        );
        let delivered = result.delivered.as_ref().expect("delivered target");
        assert_eq!(
            world
                .inventory
                .stacks
                .get(&delivered.item_id)
                .expect("retained delivered stack")
                .owner_id,
            profile
        );
    }

    // Loss with opt-in preference set: no outcome delivered, no auto_sell.
    {
        let (mut world, profile) = setup();
        set_price(&mut world, STAKE_STACK, 10_000);
        set_price(&mut world, TARGET_STACK_A, 20_000);
        prepare_buyback(&mut world, &[TARGET_STACK_A]);
        set_auto_sell_threshold(&mut world, &profile, Some(25_000));
        mint_stake_stack(&mut world, &profile, 1, 1_234);
        let serial = world.games.next_serial;
        let (seed, _) = find_seed_for_pattern(serial, &[4_750], &[false]);
        world.seed = seed;
        let balance_before = world.venue_balance(&profile, domain::enums::Wallet::Vault);
        let ledger_before = world.ledger.len();
        let result = world
            .execute_upgrade(&profile, &single_request(1, TARGET_STACK_A), T0 + 2004)
            .expect("loss executes");
        assert!(!result.won);
        assert!(result.delivered.is_none());
        assert!(
            result.auto_sell.is_none(),
            "loss has no delivered outcome and no auto_sell summary"
        );
        assert_eq!(
            world.venue_balance(&profile, domain::enums::Wallet::Vault),
            balance_before
        );
        assert!(
            !world.ledger[ledger_before..]
                .iter()
                .any(|entry| entry.kind == LedgerKind::VaultBuyback)
        );
    }
}
