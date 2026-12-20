//! Lockers, partial stack moves with cost-basis conservation, ordered
//! auto-file rules with dry-run, and inventory valuation/P&L snapshots.

#![allow(clippy::too_many_lines)]

mod common;

use domain::enums::{Difficulty, LockKind};
use engine::inventory::{
    AutoFileConditions, AutoFileRuleInput, AutoFileRuleUpdate, MoveInventoryRequest,
    StackMoveRequest,
};
use engine::vault::{HOUSE_RETAIL_ACTOR, HouseState};
use engine::world::World;

const T0: i64 = 1_700_006_400_000;
const STICKER: &str = "sticker-34_stack";
const CASE: &str = "crate-4669_stack";
const CHEAP: &str = "skin-24736fc09703_fn_normal";

fn setup() -> (World, String) {
    let (mut world, _) = common::market_world(T0);
    let id = world
        .create_profile("Inv", Difficulty::Standard, None, T0)
        .expect("profile")
        .id;
    (world, id)
}

#[test]
fn lockers_crud_limits_and_contents_move_to_main_shelf() {
    let (mut world, profile) = setup();
    let initial = world.profile(&profile).expect("profile").lockers.clone();
    assert_eq!(initial.len(), 4);
    let mut created = Vec::new();
    for index in 0..8 {
        let locker = world
            .create_locker(&profile, &format!("Extra {index}"), "box", "#112233")
            .expect("create locker");
        created.push(locker.id);
    }
    let max = world.rules.lockers.max_lockers;
    assert_eq!(
        u32::try_from(world.profile(&profile).expect("profile").lockers.len()).expect("len"),
        max
    );
    assert!(matches!(
        world.create_locker(&profile, "Too many", "box", "#112233"),
        Err(engine::WorldError::LockerLimit { .. })
    ));
    // Rename/update keeps contents assigned to the same id.
    let stack_id = world
        .mint_stack(&profile, STICKER, 5, 50, "test", None, None)
        .expect("stack");
    world
        .move_inventory(
            &profile,
            &MoveInventoryRequest {
                instance_ids: vec![],
                stacks: vec![StackMoveRequest {
                    stack_id: stack_id.clone(),
                    qty: None,
                }],
                locker_id: Some("locker_2".into()),
            },
        )
        .expect("move to locker_2");
    let renamed = world
        .update_locker(&profile, "locker_2", Some("Renamed"), Some("box"), None)
        .expect("rename");
    assert_eq!(renamed.name, "Renamed");
    assert_eq!(
        world
            .inventory
            .stacks
            .get(&stack_id)
            .expect("stack")
            .locker_id
            .as_deref(),
        Some("locker_2")
    );
    // Invalid fields fail.
    assert!(matches!(
        world.create_locker(&profile, "", "box", "#112233"),
        Err(engine::WorldError::InvalidLocker(_))
    ));
    assert!(matches!(
        world.create_locker(&profile, "Bad color", "box", "red"),
        Err(engine::WorldError::InvalidLocker(_))
    ));
    // Main Shelf cannot be deleted.
    let main_id = initial[0].id.clone();
    assert!(matches!(
        world.delete_locker(&profile, &main_id),
        Err(engine::WorldError::InvalidLocker(_))
    ));
    // Deleting a locker moves contents back to Main Shelf (None) and disables
    // any rules that targeted the removed locker.
    let rule = world
        .create_auto_file_rule(
            &profile,
            &AutoFileRuleInput {
                name: None,
                enabled: true,
                locker_id: "locker_2".into(),
                conditions: AutoFileConditions {
                    category: Some("stickers".into()),
                    ..AutoFileConditions::default()
                },
            },
        )
        .expect("rule");
    let deleted = world
        .delete_locker(&profile, "locker_2")
        .expect("delete locker");
    assert_eq!(deleted.moved_stacks, 1);
    assert_eq!(deleted.disabled_rules, 1);
    assert_eq!(
        world
            .inventory
            .stacks
            .get(&stack_id)
            .expect("stack")
            .locker_id,
        None
    );
    let rules = &world.profile(&profile).expect("profile").auto_file_rules;
    assert!(
        rules
            .iter()
            .find(|r| r.id == rule.id)
            .is_some_and(|r| !r.enabled)
    );
    assert!(matches!(
        world.delete_locker(&profile, "missing"),
        Err(engine::WorldError::LockerNotFound)
    ));
}

#[test]
fn partial_stack_move_preserves_cost_basis_locks_and_valuation() {
    let (mut world, profile) = setup();
    let unlock = T0 + 10_000_000;
    let stack_id = world
        .mint_stack(
            &profile,
            STICKER,
            7,
            100,
            "reward",
            Some(unlock),
            Some(LockKind::Reward),
        )
        .expect("stack");
    let instance_id = world
        .mint_instance(
            &profile,
            CHEAP,
            42_000,
            Some("fn".into()),
            Some("normal".into()),
            250,
            "reward",
            Some(unlock),
            Some(LockKind::Reward),
        )
        .expect("instance");
    let before = world.inventory_snapshot(&profile);
    let before_value = before.total_value_cents;
    let result = world
        .move_inventory(
            &profile,
            &MoveInventoryRequest {
                instance_ids: vec![instance_id.clone()],
                stacks: vec![StackMoveRequest {
                    stack_id: stack_id.clone(),
                    qty: Some(3),
                }],
                locker_id: Some("locker_3".into()),
            },
        )
        .expect("partial move");
    assert_eq!(result.moved_stack_units, 3);
    assert_eq!(result.moved_instances, vec![instance_id.clone()]);
    let stacks: Vec<_> = world
        .inventory
        .stacks
        .values()
        .filter(|stack| stack.owner_id == profile && stack.sku == STICKER)
        .collect();
    assert_eq!(stacks.len(), 2);
    let total_qty: u64 = stacks.iter().map(|s| s.qty).sum();
    let total_basis: i64 = stacks.iter().map(|s| s.cost_basis_total_cents).sum();
    assert_eq!(total_qty, 7);
    assert_eq!(total_basis, 100);
    for stack in &stacks {
        assert_eq!(stack.owner_id, profile);
        assert_eq!(stack.unlock_at_ms, Some(unlock));
        assert_eq!(stack.lock_kind, Some(LockKind::Reward));
        assert_eq!(stack.source, "reward");
    }
    let moved = stacks
        .iter()
        .find(|s| s.locker_id.as_deref() == Some("locker_3"))
        .expect("moved stack");
    let remaining = stacks
        .iter()
        .find(|s| s.locker_id.is_none())
        .expect("remaining stack");
    assert_eq!(moved.qty, 3);
    assert_eq!(remaining.qty, 4);
    assert_eq!(
        moved.cost_basis_total_cents + remaining.cost_basis_total_cents,
        100
    );
    let instance = world
        .inventory
        .instances
        .get(&instance_id)
        .expect("instance");
    assert_eq!(instance.owner_id, profile);
    assert_eq!(instance.unlock_at_ms, Some(unlock));
    assert_eq!(instance.lock_kind, Some(LockKind::Reward));
    assert_eq!(instance.locker_id.as_deref(), Some("locker_3"));
    let after = world.inventory_snapshot(&profile);
    assert_eq!(after.total_value_cents, before_value);
    assert_eq!(after.total_cost_basis_cents, before.total_cost_basis_cents);
    assert_eq!(after.total_pnl_cents, before.total_pnl_cents);
    // Unknown locker / foreign instance are rejected without mutation.
    assert!(matches!(
        world.move_inventory(
            &profile,
            &MoveInventoryRequest {
                instance_ids: vec![instance_id],
                stacks: vec![],
                locker_id: Some("nope".into()),
            }
        ),
        Err(engine::WorldError::LockerNotFound)
    ));
    assert!(matches!(
        world.move_inventory(
            &profile,
            &MoveInventoryRequest {
                instance_ids: vec!["inst_missing".into()],
                stacks: vec![],
                locker_id: None,
            }
        ),
        Err(engine::WorldError::InstanceNotFound { .. })
    ));
}

#[test]
fn auto_file_rules_respect_order_conditions_and_dry_run() {
    let (mut world, profile) = setup();
    let first = world
        .create_auto_file_rule(
            &profile,
            &AutoFileRuleInput {
                name: Some("Stickers".into()),
                enabled: true,
                locker_id: "locker_2".into(),
                conditions: AutoFileConditions {
                    category: Some("stickers".into()),
                    ..AutoFileConditions::default()
                },
            },
        )
        .expect("rule");
    let second = world
        .create_auto_file_rule(
            &profile,
            &AutoFileRuleInput {
                name: Some("Cases".into()),
                enabled: true,
                locker_id: "locker_3".into(),
                conditions: AutoFileConditions {
                    container_type: Some("case".into()),
                    ..AutoFileConditions::default()
                },
            },
        )
        .expect("rule");
    let third = world
        .create_auto_file_rule(
            &profile,
            &AutoFileRuleInput {
                name: Some("Armory".into()),
                enabled: true,
                locker_id: "locker_4".into(),
                conditions: AutoFileConditions {
                    source: Some("armory".into()),
                    armory: Some(true),
                    ..AutoFileConditions::default()
                },
            },
        )
        .expect("rule");
    // New acquisitions auto-file to the first matching rule.
    let sticker_stack = world
        .mint_stack(&profile, STICKER, 2, 20, "container", None, None)
        .expect("sticker stack");
    assert_eq!(
        world.auto_file_stack(&profile, &sticker_stack),
        Some("locker_2".into())
    );
    let case_stack = world
        .mint_stack(&profile, CASE, 2, 20, "container", None, None)
        .expect("case stack");
    assert_eq!(
        world.auto_file_stack(&profile, &case_stack),
        Some("locker_3".into())
    );
    let armory_instance = world
        .mint_instance(
            &profile,
            CHEAP,
            10_000,
            Some("fn".into()),
            Some("normal".into()),
            100,
            "armory",
            None,
            None,
        )
        .expect("armory instance");
    assert_eq!(
        world.auto_file_instance(&profile, &armory_instance),
        Some("locker_4".into())
    );
    // A non-matching item stays on Main Shelf.
    let plain_instance = world
        .mint_instance(
            &profile,
            CHEAP,
            20_000,
            Some("fn".into()),
            Some("normal".into()),
            100,
            "market",
            None,
            None,
        )
        .expect("plain instance");
    assert_eq!(world.auto_file_instance(&profile, &plain_instance), None);

    // Dry-run preview shows moves for unmatched items without mutating them.
    let existing = world
        .mint_stack(&profile, STICKER, 1, 10, "container", None, None)
        .expect("existing sticker");
    let dry = world
        .apply_auto_file_rules(&profile, true)
        .expect("dry run");
    assert!(dry.dry_run);
    assert!(dry.moves.iter().any(|mv| mv.item_id == existing));
    assert_eq!(
        world
            .inventory
            .stacks
            .get(&existing)
            .expect("stack")
            .locker_id,
        None
    );
    // Execute applies the move; a second execute is a no-op.
    let applied = world.apply_auto_file_rules(&profile, false).expect("apply");
    assert!(!applied.dry_run);
    assert_eq!(applied.moved_stacks, 1);
    assert_eq!(
        world
            .inventory
            .stacks
            .get(&existing)
            .expect("stack")
            .locker_id
            .as_deref(),
        Some("locker_2")
    );
    let again = world
        .apply_auto_file_rules(&profile, false)
        .expect("apply again");
    assert!(again.moves.is_empty());

    // Reorder changes precedence: case matching container type now hits stickers
    // rule only when first; test explicit order with a broad rule first.
    let broad = world
        .create_auto_file_rule(
            &profile,
            &AutoFileRuleInput {
                name: Some("Everything from container".into()),
                enabled: true,
                locker_id: "locker_1".into(),
                conditions: AutoFileConditions {
                    source: Some("container".into()),
                    ..AutoFileConditions::default()
                },
            },
        )
        .expect("broad rule");
    world
        .reorder_auto_file_rules(
            &profile,
            &[
                broad.id.clone(),
                first.id.clone(),
                second.id.clone(),
                third.id.clone(),
            ],
        )
        .expect("reorder");
    let new_stack = world
        .mint_stack(&profile, STICKER, 1, 10, "container", None, None)
        .expect("new stack");
    assert_eq!(
        world.auto_file_stack(&profile, &new_stack),
        Some("locker_1".into())
    );
    // Updating and deleting rules work and validation rejects empty conditions.
    let updated = world
        .update_auto_file_rule(
            &profile,
            &broad.id,
            &AutoFileRuleUpdate {
                enabled: Some(false),
                ..AutoFileRuleUpdate::default()
            },
        )
        .expect("disable");
    assert!(!updated.enabled);
    assert!(
        world
            .create_auto_file_rule(
                &profile,
                &AutoFileRuleInput {
                    name: None,
                    enabled: true,
                    locker_id: "locker_2".into(),
                    conditions: AutoFileConditions::default(),
                }
            )
            .is_err()
    );
    world
        .delete_auto_file_rule(&profile, &broad.id)
        .expect("delete");
    assert!(matches!(
        world.delete_auto_file_rule(&profile, "missing"),
        Err(engine::WorldError::RuleNotFound)
    ));
    let _ = HouseState::default();
    let _ = HOUSE_RETAIL_ACTOR;
}

#[test]
fn snapshot_reports_cost_basis_fvm_pnl_and_locker_summaries() {
    let (mut world, profile) = setup();
    let instance_id = world
        .mint_instance(
            &profile,
            CHEAP,
            50_000,
            Some("fn".into()),
            Some("normal".into()),
            100,
            "test",
            None,
            None,
        )
        .expect("instance");
    world
        .mint_stack(&profile, STICKER, 4, 40, "test", None, None)
        .expect("stack");
    let snapshot = world.inventory_snapshot(&profile);
    assert_eq!(snapshot.instances.len(), 1);
    assert_eq!(snapshot.stacks.len(), 1);
    let inst = &snapshot.instances[0];
    assert_eq!(inst.id, instance_id);
    assert_eq!(inst.cost_basis_cents, 100);
    assert!(inst.value_cents > 0);
    assert_eq!(inst.pnl_cents, inst.value_cents - 100);
    let stack = &snapshot.stacks[0];
    assert_eq!(stack.qty, 4);
    assert_eq!(stack.unit_cost_cents, 10);
    assert_eq!(stack.total_value_cents, stack.unit_value_cents * 4);
    assert_eq!(stack.pnl_cents, stack.total_value_cents - 40);
    assert_eq!(
        snapshot.total_value_cents,
        inst.value_cents + stack.total_value_cents
    );
    assert_eq!(snapshot.total_cost_basis_cents, 140);
    assert_eq!(snapshot.total_pnl_cents, snapshot.total_value_cents - 140);
    let main = snapshot
        .lockers
        .iter()
        .find(|locker| locker.is_main)
        .expect("main shelf");
    assert_eq!(main.instance_count, 1);
    assert_eq!(main.stack_count, 1);
    assert_eq!(main.total_value_cents, snapshot.total_value_cents);
    let fvm = world
        .refresh_profile_inventory_fvm(&profile)
        .expect("refresh");
    assert_eq!(fvm, snapshot.total_value_cents);
    assert_eq!(
        world
            .profile(&profile)
            .expect("profile")
            .inventory_fvm_cents,
        fvm
    );
}

#[test]
fn duplicate_move_targets_are_rejected_atomically_and_do_not_corrupt_stacks() {
    let (mut world, profile) = setup();
    let stack_id = world
        .mint_stack(
            &profile,
            STICKER,
            7,
            100,
            "test",
            Some(T0 + 5_000_000),
            Some(LockKind::Reward),
        )
        .expect("stack");
    let instance_id = world
        .mint_instance(
            &profile,
            CHEAP,
            20_000,
            Some("fn".into()),
            Some("normal".into()),
            250,
            "test",
            None,
            None,
        )
        .expect("instance");
    let before = world.inventory_snapshot(&profile);
    let revision_before = world.revision;
    // Duplicate stack entries whose sum stays within the original quantity.
    let within = MoveInventoryRequest {
        instance_ids: vec![],
        stacks: vec![
            StackMoveRequest {
                stack_id: stack_id.clone(),
                qty: Some(2),
            },
            StackMoveRequest {
                stack_id: stack_id.clone(),
                qty: Some(3),
            },
        ],
        locker_id: Some("locker_2".into()),
    };
    let err = world
        .move_inventory(&profile, &within)
        .expect_err("duplicate within");
    assert_eq!(err.code(), "invalid_qty");
    assert!(err.to_string().contains("duplicate stack id"));
    // Duplicate stack entries whose sum exceeds the original quantity (the
    // previous underflow/corruption path) are also rejected before mutation.
    let exceeding = MoveInventoryRequest {
        instance_ids: vec![],
        stacks: vec![
            StackMoveRequest {
                stack_id: stack_id.clone(),
                qty: Some(5),
            },
            StackMoveRequest {
                stack_id: stack_id.clone(),
                qty: Some(5),
            },
        ],
        locker_id: Some("locker_2".into()),
    };
    let err = world
        .move_inventory(&profile, &exceeding)
        .expect_err("duplicate exceed");
    assert_eq!(err.code(), "invalid_qty");
    // Same rejection when targeting Main Shelf instead of another locker.
    let main_target = MoveInventoryRequest {
        instance_ids: vec![],
        stacks: vec![
            StackMoveRequest {
                stack_id: stack_id.clone(),
                qty: Some(1),
            },
            StackMoveRequest {
                stack_id: stack_id.clone(),
                qty: Some(1),
            },
        ],
        locker_id: None,
    };
    assert_eq!(
        world
            .move_inventory(&profile, &main_target)
            .expect_err("duplicate main")
            .code(),
        "invalid_qty"
    );
    // Duplicate instance ids are rejected as part of the same atomic guard.
    let duplicate_instances = MoveInventoryRequest {
        instance_ids: vec![instance_id.clone(), instance_id.clone()],
        stacks: vec![],
        locker_id: Some("locker_2".into()),
    };
    assert_eq!(
        world
            .move_inventory(&profile, &duplicate_instances)
            .expect_err("duplicate instances")
            .code(),
        "invalid_qty"
    );
    // No state changed at all from any rejected request.
    assert_eq!(world.revision, revision_before);
    let stack = world.inventory.stacks.get(&stack_id).expect("stack intact");
    assert_eq!(stack.qty, 7);
    assert_eq!(stack.cost_basis_total_cents, 100);
    assert_eq!(stack.locker_id, None);
    assert_eq!(
        world
            .inventory
            .instances
            .get(&instance_id)
            .expect("instance")
            .locker_id,
        None
    );
    let after_rejections = world.inventory_snapshot(&profile);
    assert_eq!(after_rejections, before);
    // Normal partial move still succeeds and preserves cost basis / locks.
    let valid = world
        .move_inventory(
            &profile,
            &MoveInventoryRequest {
                instance_ids: vec![instance_id],
                stacks: vec![StackMoveRequest {
                    stack_id: stack_id.clone(),
                    qty: Some(3),
                }],
                locker_id: Some("locker_2".into()),
            },
        )
        .expect("valid move after rejections");
    assert_eq!(valid.moved_stack_units, 3);
    let stacks: Vec<_> = world
        .inventory
        .stacks
        .values()
        .filter(|stack| stack.owner_id == profile && stack.sku == STICKER)
        .collect();
    assert_eq!(stacks.len(), 2);
    assert_eq!(stacks.iter().map(|s| s.qty).sum::<u64>(), 7);
    assert_eq!(
        stacks.iter().map(|s| s.cost_basis_total_cents).sum::<i64>(),
        100
    );
    assert!(
        stacks
            .iter()
            .all(|s| s.unlock_at_ms == Some(T0 + 5_000_000))
    );
    assert!(stacks.iter().all(|s| s.lock_kind == Some(LockKind::Reward)));
}
