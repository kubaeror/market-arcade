//! Batch 3 engine stacking invariants: metadata merge key, auto-file locker
//! resolution before mint, and deterministic hydration consolidation.

#![allow(clippy::too_many_lines)]

mod common;

use domain::enums::{Difficulty, LockKind, LockScope, TradePlatform};
use engine::credit::CreditAccount;
use engine::games::mint_exact_sku_prize_prepared;
use engine::inventory::{
    AutoFileConditions, AutoFileRuleInput, ItemStack, MoveInventoryRequest, StackLot,
    StackMintSpec, StackMoveRequest, StackTake,
};
use engine::lots::{CreateBundleRequest, LotStatus};
use engine::venues::StackLine;
use engine::world::World;

const T0: i64 = 1_700_006_400_000;
const STICKER: &str = "sticker-34_stack";
const KEY: &str = "key-1385_stack";

fn setup(name: &str) -> (World, String) {
    let (mut world, _) = common::market_world(T0);
    let id = world
        .create_profile(name, Difficulty::Standard, None, T0)
        .expect("profile")
        .id;
    (world, id)
}

fn stack_spec(owner: &str, sku: &str, qty: u64, basis: i64) -> StackMintSpec {
    StackMintSpec {
        owner_id: owner.to_string(),
        sku: sku.to_string(),
        qty,
        cost_basis_total_cents: basis,
        source: "vault".to_string(),
        origin_source: "vault".to_string(),
        ..StackMintSpec::default()
    }
}

#[test]
fn mint_merges_only_exact_merge_key_and_keeps_earliest_acquired() {
    let (mut world, profile) = setup("Merge");
    let first = world
        .mint_stack_with_metadata(StackMintSpec {
            acquired_at_ms: Some(200),
            ..stack_spec(&profile, STICKER, 2, 200)
        })
        .expect("first");
    let merged = world
        .mint_stack_with_metadata(StackMintSpec {
            acquired_at_ms: Some(100),
            ..stack_spec(&profile, STICKER, 3, 450)
        })
        .expect("merge");
    assert_eq!(merged, first);
    let stack = world.inventory.stacks.get(&first).expect("stack");
    assert_eq!(stack.qty, 5);
    assert_eq!(stack.cost_basis_total_cents, 650);
    assert_eq!(stack.acquired_at_ms, 100);

    // Every merge-key difference keeps a separate stack.
    let variants = [
        StackMintSpec {
            source: "other".to_string(),
            origin_source: "other".to_string(),
            ..stack_spec(&profile, STICKER, 1, 10)
        },
        StackMintSpec {
            origin_source: "different_origin".to_string(),
            ..stack_spec(&profile, STICKER, 1, 10)
        },
        StackMintSpec {
            unlock_at_ms: Some(T0 + 10_000),
            lock_kind: Some(LockKind::Purchase),
            lock_scope: LockScope::Market,
            ..stack_spec(&profile, STICKER, 1, 10)
        },
        StackMintSpec {
            locker_id: world
                .profile(&profile)
                .and_then(|p| p.lockers.get(1).map(|locker| locker.id.clone())),
            ..stack_spec(&profile, STICKER, 1, 10)
        },
        StackMintSpec {
            promo_purchase: true,
            ..stack_spec(&profile, STICKER, 1, 10)
        },
        StackMintSpec {
            collateral_id: Some("credit".to_string()),
            ..stack_spec(&profile, STICKER, 1, 10)
        },
    ];
    let mut ids = vec![first.clone()];
    for spec in variants {
        let id = world.mint_stack_with_metadata(spec).expect("variant mint");
        assert!(!ids.contains(&id), "variant unexpectedly merged into {id}");
        ids.push(id);
    }
    // Same normalized lock scope merges; an incomplete lock normalizes to Both.
    let unlocked = world
        .mint_stack_with_metadata(StackMintSpec {
            unlock_at_ms: None,
            lock_kind: None,
            lock_scope: LockScope::Market,
            ..stack_spec(&profile, STICKER, 1, 10)
        })
        .expect("unlocked mint");
    assert_eq!(unlocked, first);
}

#[test]
fn return_stack_lot_restores_original_locker_metadata_and_merges() {
    let (mut world, profile) = setup("Return");
    let locker = world.profile(&profile).expect("profile").lockers[1]
        .id
        .clone();
    let stack_id = world
        .mint_stack_with_metadata(StackMintSpec {
            locker_id: Some(locker.clone()),
            promo_purchase: true,
            acquired_at_ms: Some(123),
            source: "container".to_string(),
            origin_source: "container".to_string(),
            ..stack_spec(&profile, STICKER, 4, 400)
        })
        .expect("mint");
    let plan = world
        .plan_sell_for(TradePlatform::NonMarket, &profile, STICKER, true, 2, None)
        .expect("plan");
    let engine::inventory::SellPlan::Stacks(takes) = plan else {
        panic!("expected stack plan");
    };
    let lots = world
        .apply_stack_plan(&profile, STICKER, &takes)
        .expect("detach");
    assert_eq!(lots.len(), 1);
    let lot = &lots[0];
    assert_eq!(lot.locker_id.as_deref(), Some(locker.as_str()));
    assert!(lot.promo_purchase);
    assert_eq!(lot.acquired_at_ms, Some(123));
    assert_eq!(lot.source, "container");
    assert_eq!(lot.origin_source, "container");

    // Returning the lot restores/merges into the original locker stack.
    world.return_stack_lots(&profile, &lots, "order_cancel");
    let stack = world
        .inventory
        .stacks
        .get(&stack_id)
        .expect("original stack");
    assert_eq!(stack.qty, 4);
    assert_eq!(stack.cost_basis_total_cents, 400);
    assert_eq!(stack.locker_id.as_deref(), Some(locker.as_str()));
    assert!(stack.promo_purchase);
    assert_eq!(stack.acquired_at_ms, 123);
    assert_eq!(stack.source, "container");
}

#[test]
fn apply_stack_plan_validation_failure_leaves_inventory_unchanged() {
    let (mut world, profile) = setup("PlanAtomic");
    let stack_id = world
        .mint_stack(&profile, STICKER, 4, 400, "test", None, None)
        .expect("stack");
    let before = world.inventory.stacks.clone();
    let takes = vec![
        StackTake {
            stack_id: stack_id.clone(),
            qty: 1,
            cost_basis_cents: 100,
        },
        StackTake {
            stack_id,
            qty: 99,
            cost_basis_cents: 9_900,
        },
    ];
    assert!(
        world.apply_stack_plan(&profile, STICKER, &takes).is_err(),
        "plan exceeding stack quantity must fail validation"
    );
    assert_eq!(
        world.inventory.stacks, before,
        "failed stack plan must not partially deduct inventory"
    );
}

#[test]
fn return_stack_lots_skips_zero_qty_and_returns_metadata_infallibly() {
    let (mut world, profile) = setup("ReturnInfallible");
    let base_lot = StackLot {
        sku: STICKER.to_string(),
        qty: 2,
        cost_basis_cents: 200,
        source: "order".to_string(),
        origin_source: "order".to_string(),
        promo_purchase: false,
        unlock_at_ms: None,
        lock_kind: None,
        lock_scope: LockScope::Both,
        locker_id: None,
        collateral_id: None,
        acquired_at_ms: Some(50),
    };
    let mut zero = base_lot.clone();
    zero.qty = 0;
    world.return_stack_lots(&profile, &[zero], "order_cancel");
    assert!(
        world
            .inventory
            .stacks
            .values()
            .all(|stack| stack.owner_id != profile),
        "zero-qty lots are skipped"
    );
    world.return_stack_lots(&profile, &[base_lot.clone(), base_lot], "order_cancel");
    let stacks: Vec<&ItemStack> = world
        .inventory
        .stacks
        .values()
        .filter(|stack| stack.owner_id == profile && stack.sku == STICKER)
        .collect();
    assert_eq!(stacks.len(), 1);
    assert_eq!(stacks[0].qty, 4);
    assert_eq!(stacks[0].cost_basis_total_cents, 400);
    assert_eq!(stacks[0].source, "order");
    assert_eq!(stacks[0].acquired_at_ms, 50);
}

#[test]
fn credit_collateral_merges_into_canonical_stack_and_keeps_account_id() {
    let (mut world, profile) = setup("Collateral");
    let free = world
        .mint_stack_with_metadata(StackMintSpec {
            acquired_at_ms: Some(500),
            ..stack_spec(&profile, STICKER, 2, 200)
        })
        .expect("free one");
    let request = engine::credit::CreditCollateralRequest {
        instance_ids: Vec::new(),
        stacks: vec![StackLine {
            sku: STICKER.to_string(),
            qty: 2,
        }],
    };
    let first = world
        .add_credit_collateral(&profile, &request, T0)
        .expect("pledge one");
    assert_eq!(first.added_or_removed_stacks.len(), 1);
    let collateral_id = first.added_or_removed_stacks[0].clone();
    assert_ne!(collateral_id, free);

    // A second free lot with the same pins/order metadata re-pledges into the
    // existing collateral stack instead of creating a duplicate row.
    let second_free = world
        .mint_stack_with_metadata(StackMintSpec {
            acquired_at_ms: Some(400),
            ..stack_spec(&profile, STICKER, 3, 300)
        })
        .expect("free two");
    assert_ne!(second_free, free);
    let second = world
        .add_credit_collateral(
            &profile,
            &engine::credit::CreditCollateralRequest {
                instance_ids: Vec::new(),
                stacks: vec![StackLine {
                    sku: STICKER.to_string(),
                    qty: 3,
                }],
            },
            T0,
        )
        .expect("pledge two");
    assert_eq!(second.added_or_removed_stacks, vec![collateral_id.clone()]);
    let account = world.credit.accounts.get(&profile).expect("account");
    assert_eq!(account.collateral_stacks, vec![collateral_id.clone()]);
    let stack = world
        .inventory
        .stacks
        .get(&collateral_id)
        .expect("collateral stack");
    assert_eq!(stack.qty, 5);
    assert_eq!(stack.cost_basis_total_cents, 500);
    assert_eq!(stack.acquired_at_ms, 400);
    assert_eq!(stack.collateral_id.as_deref(), Some("credit"));
}

#[test]
fn partial_locker_move_preserves_provenance_acquired_and_promo() {
    let (mut world, profile) = setup("Move");
    let locker_2 = world.profile(&profile).expect("profile").lockers[1]
        .id
        .clone();
    let source_id = world
        .mint_stack_with_metadata(StackMintSpec {
            source: "reward".to_string(),
            origin_source: "armory".to_string(),
            promo_purchase: true,
            acquired_at_ms: Some(777),
            ..stack_spec(&profile, STICKER, 5, 500)
        })
        .expect("source");
    let moved = world
        .move_inventory(
            &profile,
            &MoveInventoryRequest {
                instance_ids: Vec::new(),
                stacks: vec![StackMoveRequest {
                    stack_id: source_id.clone(),
                    qty: Some(2),
                }],
                locker_id: Some(locker_2.clone()),
            },
        )
        .expect("move");
    let new_id = moved
        .moved_stacks
        .iter()
        .find(|id| **id != source_id)
        .expect("split stack id")
        .clone();
    for id in [&source_id, &new_id] {
        let stack = world.inventory.stacks.get(id).expect("stack");
        assert_eq!(stack.source, "reward");
        assert_eq!(stack.origin_source, "armory");
        assert!(stack.promo_purchase);
        assert_eq!(stack.acquired_at_ms, 777);
    }
    assert_eq!(world.inventory.stacks[&new_id].locker_id, Some(locker_2));
    assert_eq!(world.inventory.stacks[&source_id].qty, 3);
    assert_eq!(world.inventory.stacks[&new_id].qty, 2);
}

#[test]
fn auto_file_resolves_locker_before_mint_and_never_moves_existing_unlocked_stack() {
    let (mut world, profile) = setup("AutoFile");
    world
        .market
        .pricebook_references
        .insert(STICKER.to_string(), 300);
    let locker_2 = world.profile(&profile).expect("profile").lockers[1]
        .id
        .clone();
    world
        .create_auto_file_rule(
            &profile,
            &AutoFileRuleInput {
                name: Some("Stickers".into()),
                enabled: true,
                locker_id: locker_2.clone(),
                conditions: AutoFileConditions {
                    category: Some("stickers".into()),
                    ..AutoFileConditions::default()
                },
            },
        )
        .expect("rule");
    // Pre-existing Main Shelf stack with the same source/SKU as the new drop.
    let existing = world
        .mint_stack_with_metadata(StackMintSpec {
            source: "game_case".to_string(),
            origin_source: "game_case".to_string(),
            ..stack_spec(&profile, STICKER, 2, 200)
        })
        .expect("existing");
    assert_eq!(world.inventory.stacks[&existing].locker_id, None);

    let prize = mint_exact_sku_prize_prepared(
        &mut world,
        &profile,
        STICKER,
        100,
        "game_case",
        "game_case",
        "auto file regression",
        None,
        false,
        None,
    )
    .expect("new droppable prize");
    assert_ne!(prize.item_id, existing);
    let existing_after = &world.inventory.stacks[&existing];
    assert_eq!(existing_after.qty, 2);
    assert_eq!(existing_after.locker_id, None);
    assert_eq!(
        world.inventory.stacks[&prize.item_id].locker_id.as_deref(),
        Some(locker_2.as_str())
    );
    // auto_file_stack is a no-op when the locker already matches.
    let before = world.inventory.stacks[&prize.item_id].clone();
    assert_eq!(
        world.auto_file_stack(&profile, &prize.item_id),
        Some(locker_2)
    );
    assert_eq!(world.inventory.stacks[&prize.item_id], before);
}

fn manual_stack(
    id: &str,
    owner: &str,
    sku: &str,
    qty: u64,
    basis: i64,
    acquired_at_ms: i64,
    locker_id: Option<String>,
) -> ItemStack {
    ItemStack {
        id: id.to_string(),
        owner_id: owner.to_string(),
        sku: sku.to_string(),
        qty,
        cost_basis_total_cents: basis,
        acquired_at_ms,
        unlock_at_ms: Some(T0 + 50_000),
        lock_kind: Some(LockKind::Purchase),
        lock_scope: LockScope::Market,
        source: "vault".to_string(),
        origin_source: "vault".to_string(),
        locker_id,
        collateral_id: Some("credit".to_string()),
        promo_purchase: true,
    }
}

#[test]
fn consolidation_is_deterministic_idempotent_and_remaps_collateral_ids() {
    let (mut world, profile) = setup("Consolidate");
    let locker = world.profile(&profile).expect("profile").lockers[1]
        .id
        .clone();
    let canonical = "stk_00000000".to_string();
    let duplicate = "stk_99999999".to_string();
    let incompatible = "stk_99999998".to_string();
    world.inventory.stacks.insert(
        canonical.clone(),
        manual_stack(
            &canonical,
            &profile,
            STICKER,
            2,
            200,
            300,
            Some(locker.clone()),
        ),
    );
    world.inventory.stacks.insert(
        duplicate.clone(),
        manual_stack(
            &duplicate,
            &profile,
            STICKER,
            3,
            450,
            100,
            Some(locker.clone()),
        ),
    );
    let mut other = manual_stack(
        &incompatible,
        &profile,
        STICKER,
        4,
        400,
        200,
        Some(locker.clone()),
    );
    other.promo_purchase = false;
    world.inventory.stacks.insert(incompatible.clone(), other);
    world.credit.accounts.insert(
        profile.clone(),
        CreditAccount {
            collateral_stacks: vec![duplicate.clone(), canonical.clone()],
            ..CreditAccount::default()
        },
    );
    let revision = world.revision;
    let merged = world.consolidate_stacks();
    assert_eq!(merged, 1);
    assert_eq!(world.revision, revision);
    assert!(!world.inventory.stacks.contains_key(&duplicate));
    assert!(world.inventory.stacks.contains_key(&canonical));
    assert!(world.inventory.stacks.contains_key(&incompatible));
    let remaining = world
        .inventory
        .stacks
        .get(&canonical)
        .expect("merged stack");
    assert_eq!(remaining.qty, 5);
    assert_eq!(remaining.cost_basis_total_cents, 650);
    assert_eq!(remaining.acquired_at_ms, 100);
    assert_eq!(remaining.locker_id.as_deref(), Some(locker.as_str()));
    assert_eq!(remaining.collateral_id.as_deref(), Some("credit"));
    assert_eq!(remaining.unlock_at_ms, Some(T0 + 50_000));
    assert_eq!(remaining.lock_kind, Some(LockKind::Purchase));
    assert_eq!(remaining.lock_scope, LockScope::Market);
    let account = world.credit.accounts.get(&profile).expect("account");
    assert_eq!(account.collateral_stacks, vec![canonical.clone()]);
    // Owner index queries see only canonical rows.
    let owned = world.owned_stacks(&profile);
    assert_eq!(
        owned
            .iter()
            .filter(|stack| stack.sku == STICKER && stack.promo_purchase)
            .map(|stack| stack.qty)
            .sum::<u64>(),
        5
    );
    // Second pass is a no-op.
    let snapshot = world.to_snapshot_value().expect("snapshot");
    assert_eq!(world.consolidate_stacks(), 0);
    assert_eq!(world.to_snapshot_value().expect("snapshot"), snapshot);
}

#[test]
fn hydration_consolidates_duplicates_revision_neutrally_and_is_idempotent() {
    let (mut world, profile) = setup("Hydrate");
    let canonical = "stk_00000000".to_string();
    let duplicate = "stk_99999999".to_string();
    world.inventory.stacks.insert(
        canonical.clone(),
        manual_stack(&canonical, &profile, STICKER, 1, 100, 50, None),
    );
    world.inventory.stacks.insert(
        duplicate.clone(),
        manual_stack(&duplicate, &profile, STICKER, 1, 100, 20, None),
    );
    world.credit.accounts.insert(
        profile.clone(),
        CreditAccount {
            collateral_stacks: vec![duplicate.clone()],
            ..CreditAccount::default()
        },
    );
    world
        .reconcile_supply_ledger_from_world()
        .expect("reconcile manual fixture stacks before snapshot");
    let snapshot = world.to_snapshot_value().expect("snapshot");
    let (catalog, content) = common::load_catalog_and_content(&common::curated_data_dir());
    let mut decoded = World::from_snapshot_value(snapshot).expect("decode");
    let revision_before = decoded.revision;
    decoded
        .hydrate_loaded_snapshot(&catalog, &content)
        .expect("hydrate");
    assert_eq!(decoded.revision, revision_before);
    assert!(!decoded.inventory.stacks.contains_key(&duplicate));
    let merged = decoded
        .inventory
        .stacks
        .get(&canonical)
        .expect("canonical stack");
    assert_eq!(merged.qty, 2);
    assert_eq!(merged.cost_basis_total_cents, 200);
    assert_eq!(merged.acquired_at_ms, 20);
    assert_eq!(
        decoded.credit.accounts[&profile].collateral_stacks,
        vec![canonical.clone()]
    );
    let once = decoded.to_snapshot_value().expect("snapshot once");
    let mut again = decoded.clone();
    again
        .hydrate_loaded_snapshot(&catalog, &content)
        .expect("second hydrate");
    assert_eq!(again.revision, revision_before);
    assert_eq!(again.to_snapshot_value().expect("snapshot again"), once);
}

#[test]
fn hydration_merges_cleanup_returned_lot_into_existing_stack() {
    let (mut world, profile) = setup("Cleanup");
    let existing_key = world
        .mint_stack_with_metadata(StackMintSpec {
            source: "test".to_string(),
            origin_source: "test".to_string(),
            ..stack_spec(&profile, KEY, 3, 300)
        })
        .expect("existing key stack");
    world
        .mint_stack_with_metadata(StackMintSpec {
            source: "test".to_string(),
            origin_source: "test".to_string(),
            ..stack_spec(&profile, STICKER, 2, 200)
        })
        .expect("lot source stack");
    let lot = world
        .create_bundle_lot(
            &profile,
            &CreateBundleRequest {
                stacks: vec![StackLine {
                    sku: STICKER.to_string(),
                    qty: 2,
                }],
                price_cents: 1_000,
                duration_days: 1,
                title: "Legacy non-tradable lot".to_string(),
                ..CreateBundleRequest::default()
            },
            T0,
        )
        .expect("bundle lot");
    // Simulate a legacy lot holding a now non-tradable key.
    world.lots.lots.get_mut(&lot.id).expect("lot").items[0].sku = KEY.to_string();
    world
        .reconcile_supply_ledger_from_world()
        .expect("reconcile manually mutated legacy lot fixture");
    let snapshot = world.to_snapshot_value().expect("snapshot");
    let (catalog, content) = common::load_catalog_and_content(&common::curated_data_dir());
    let mut decoded = World::from_snapshot_value(snapshot).expect("decode");
    let revision_before = decoded.revision;
    decoded
        .hydrate_loaded_snapshot(&catalog, &content)
        .expect("hydrate");
    assert_eq!(decoded.revision, revision_before);
    assert_eq!(decoded.lots.lots[&lot.id].status, LotStatus::Cancelled);
    let key_stacks: Vec<_> = decoded
        .inventory
        .stacks
        .values()
        .filter(|stack| stack.owner_id == profile && stack.sku == KEY)
        .collect();
    assert_eq!(key_stacks.len(), 1);
    assert_eq!(key_stacks[0].id, existing_key);
    assert_eq!(key_stacks[0].qty, 5);
    assert_eq!(key_stacks[0].cost_basis_total_cents, 500);
    assert_eq!(key_stacks[0].source, "test");
    assert_eq!(key_stacks[0].origin_source, "test");
    let once = decoded.to_snapshot_value().expect("snapshot once");
    let mut again = decoded.clone();
    again
        .hydrate_loaded_snapshot(&catalog, &content)
        .expect("second hydrate");
    assert_eq!(again.revision, revision_before);
    assert_eq!(again.to_snapshot_value().expect("snapshot again"), once);
    decoded.validate_invariants().expect("valid invariants");
}
