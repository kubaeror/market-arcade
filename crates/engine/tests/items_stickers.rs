//! Sticker craft: slot limits, no removal, stack consumption, cost basis
//! update, valuation uplift heuristic and qualification errors.

#![allow(clippy::too_many_lines)]

mod common;

use domain::enums::{Difficulty, LockKind};
use engine::items::stickers::{
    sticker_cashout_uplift_cents, sticker_tier_rate_bps, sticker_uplift_cents,
};
use engine::items::{StickerCraftRequest, StickerLineRequest};
use engine::world::World;

const T0: i64 = 1_700_006_400_000;
const SKIN: &str = "skin-24736fc09703_fn_normal";
const STICKER_A: &str = "sticker-34_stack";
const STICKER_B: &str = "sticker-31_stack";

fn setup() -> (World, String) {
    let (mut world, _) = common::market_world(T0);
    let id = world
        .create_profile("Crafter", Difficulty::Standard, None, T0)
        .expect("profile")
        .id;
    (world, id)
}

fn mint_skin(world: &mut World, profile: &str) -> String {
    world
        .mint_instance(
            profile,
            SKIN,
            100_000,
            Some("fn".into()),
            Some("normal".into()),
            300,
            "test",
            None,
            None,
        )
        .expect("skin")
}

#[test]
fn apply_stickers_consumes_stacks_updates_basis_and_enforces_slots() {
    let (mut world, profile) = setup();
    let skin_id = mint_skin(&mut world, &profile);
    world
        .mint_stack(&profile, STICKER_A, 5, 151, "test", None, None)
        .expect("stack A");
    world
        .mint_stack(&profile, STICKER_B, 3, 60, "test", None, None)
        .expect("stack B");
    let request = StickerCraftRequest {
        stickers: vec![
            StickerLineRequest {
                sku: STICKER_A.into(),
                qty: 2,
            },
            StickerLineRequest {
                sku: STICKER_B.into(),
                qty: 1,
            },
        ],
    };
    let preview = world
        .preview_sticker_craft(&profile, &skin_id, &request)
        .expect("preview");
    assert_eq!(preview.slots_total, 4);
    assert_eq!(preview.slots_used, 0);
    assert_eq!(preview.slots_free, 4);
    assert_eq!(preview.requested_qty, 3);
    assert_eq!(preview.planned.len(), 3);
    assert_eq!(preview.planned[0].slot, 0);
    assert_eq!(preview.planned[1].slot, 1);
    assert_eq!(preview.planned[2].slot, 2);
    assert_eq!(
        preview.new_basis_cents,
        preview.current_basis_cents + preview.sticker_cost_basis_cents
    );
    assert!(preview.sticker_cost_basis_cents > 0);
    assert!(preview.sticker_uplift_cents > 0);
    assert!(preview.sticker_premium_bps > 0);
    let result = world
        .apply_sticker_craft(&profile, &skin_id, &request, T0)
        .expect("apply");
    assert_eq!(result.applied_qty, 3);
    assert_eq!(result.slots_used, 3);
    assert_eq!(
        result.cost_basis_cents,
        300 + preview.sticker_cost_basis_cents
    );
    let instance = world.inventory.instances.get(&skin_id).expect("skin");
    assert_eq!(instance.stickers.len(), 3);
    assert_eq!(
        instance.cost_basis_cents,
        300 + preview.sticker_cost_basis_cents
    );
    assert_eq!(instance.stickers[0].slot, 0);
    assert_eq!(instance.stickers[0].sticker_sku, STICKER_A);
    assert_eq!(instance.stickers[2].slot, 2);
    assert_eq!(instance.stickers[2].sticker_sku, STICKER_B);
    assert_eq!(
        instance
            .stickers
            .iter()
            .map(|s| s.applied_at_ms)
            .collect::<Vec<_>>(),
        vec![T0, T0, T0]
    );
    // Stacks consumed, remaining quantities preserved.
    assert_eq!(
        world
            .inventory
            .stacks
            .values()
            .filter(|s| s.owner_id == profile && s.sku == STICKER_A)
            .map(|s| s.qty)
            .sum::<u64>(),
        3
    );
    assert_eq!(
        world
            .inventory
            .stacks
            .values()
            .filter(|s| s.owner_id == profile && s.sku == STICKER_B)
            .map(|s| s.qty)
            .sum::<u64>(),
        2
    );
    // Four slots max, no removal: only one free slot remains.
    let too_many = StickerCraftRequest {
        stickers: vec![StickerLineRequest {
            sku: STICKER_A.into(),
            qty: 2,
        }],
    };
    let err = world
        .preview_sticker_craft(&profile, &skin_id, &too_many)
        .expect_err("slots");
    assert_eq!(err.code(), "invalid_sticker_craft");
    let last = StickerCraftRequest {
        stickers: vec![StickerLineRequest {
            sku: STICKER_A.into(),
            qty: 1,
        }],
    };
    let result = world
        .apply_sticker_craft(&profile, &skin_id, &last, T0)
        .expect("last slot");
    assert_eq!(result.slots_used, 4);
    let err = world
        .preview_sticker_craft(&profile, &skin_id, &last)
        .expect_err("full");
    assert_eq!(err.code(), "invalid_sticker_craft");
    // No removal operation exists in the public surface; applied stickers stay.
    assert_eq!(
        world
            .inventory
            .instances
            .get(&skin_id)
            .expect("skin")
            .stickers
            .len(),
        4
    );
}

#[test]
fn sticker_craft_qualification_errors_and_empty_requests() {
    let (mut world, profile) = setup();
    let skin_id = mint_skin(&mut world, &profile);
    world
        .mint_stack(&profile, STICKER_A, 2, 60, "test", None, None)
        .expect("stack");
    let empty = StickerCraftRequest { stickers: vec![] };
    assert_eq!(
        world
            .preview_sticker_craft(&profile, &skin_id, &empty)
            .expect_err("empty")
            .code(),
        "invalid_sticker_craft"
    );
    // Non-sticker SKU rejected.
    let not_sticker = StickerCraftRequest {
        stickers: vec![StickerLineRequest {
            sku: "crate-4669_stack".into(),
            qty: 1,
        }],
    };
    assert_eq!(
        world
            .preview_sticker_craft(&profile, &skin_id, &not_sticker)
            .expect_err("not sticker")
            .code(),
        "invalid_sticker_craft"
    );
    // Stackable-only SKU cannot be used as a unique instance target.
    let stack_id = world
        .mint_instance(
            &profile,
            "crate-4669_stack",
            0,
            None,
            None,
            10,
            "test",
            None,
            None,
        )
        .expect("pseudo stack instance");
    assert_eq!(
        world
            .preview_sticker_craft(
                &profile,
                &stack_id,
                &StickerCraftRequest {
                    stickers: vec![StickerLineRequest {
                        sku: STICKER_A.into(),
                        qty: 1
                    }]
                }
            )
            .expect_err("stack instance")
            .code(),
        "invalid_sticker_craft"
    );
    // Insufficient sticker stack rejected.
    let request = StickerCraftRequest {
        stickers: vec![StickerLineRequest {
            sku: STICKER_A.into(),
            qty: 3,
        }],
    };
    assert_eq!(
        world
            .preview_sticker_craft(&profile, &skin_id, &request)
            .expect_err("insufficient stickers")
            .code(),
        "insufficient_items"
    );
    // Locked instance rejected.
    let locked_id = world
        .mint_instance(
            &profile,
            SKIN,
            100_000,
            Some("fn".into()),
            Some("normal".into()),
            300,
            "test",
            Some(T0 + 5_000_000),
            Some(LockKind::Reward),
        )
        .expect("locked skin");
    let one = StickerCraftRequest {
        stickers: vec![StickerLineRequest {
            sku: STICKER_A.into(),
            qty: 1,
        }],
    };
    assert_eq!(
        world
            .preview_sticker_craft(&profile, &locked_id, &one)
            .expect_err("locked")
            .code(),
        "item_locked"
    );
    // Escrowed instance rejected.
    world.set_instances_escrow(std::slice::from_ref(&skin_id), Some("order_1"));
    assert_eq!(
        world
            .preview_sticker_craft(&profile, &skin_id, &one)
            .expect_err("escrowed")
            .code(),
        "invalid_sticker_craft"
    );
}

#[test]
fn uplift_uses_slot_weights_tier_rate_and_strict_cost_caps() {
    let (mut world, profile) = setup();
    let skin_id = mint_skin(&mut world, &profile);
    world
        .mint_stack(&profile, STICKER_A, 8, 8_000, "test", None, None)
        .expect("stack");
    let base_ref = 1_000_000;
    let sticker_ref = world.sku_fvm_cents(STICKER_A).max(1);
    let tier_rate = sticker_tier_rate_bps(&world, STICKER_A);
    assert!((2_500..=9_000).contains(&tier_rate));
    let single = StickerCraftRequest {
        stickers: vec![StickerLineRequest {
            sku: STICKER_A.into(),
            qty: 1,
        }],
    };
    world
        .apply_sticker_craft(&profile, &skin_id, &single, T0)
        .expect("single");
    let after_one = world
        .inventory
        .instances
        .get(&skin_id)
        .expect("skin")
        .clone();
    let one_uplift = sticker_uplift_cents(&world, &after_one, base_ref);
    let expected_one = engine::valuation::mul_div_sat(sticker_ref, tier_rate, 10_000);
    assert_eq!(one_uplift, expected_one);
    assert!(one_uplift * 10 <= sticker_ref * 9);
    let one_cashout = sticker_cashout_uplift_cents(&world, &after_one, base_ref);
    let one_basis: i64 = after_one.stickers.iter().map(|s| s.cost_basis_cents).sum();
    assert!(one_cashout <= engine::valuation::mul_div_sat(one_basis, 9_000, 10_000));
    let four = StickerCraftRequest {
        stickers: vec![StickerLineRequest {
            sku: STICKER_A.into(),
            qty: 3,
        }],
    };
    world
        .apply_sticker_craft(&profile, &skin_id, &four, T0)
        .expect("three more");
    let after_four = world
        .inventory
        .instances
        .get(&skin_id)
        .expect("skin")
        .clone();
    let four_uplift = sticker_uplift_cents(&world, &after_four, base_ref);
    assert!(four_uplift > one_uplift);
    // Four identical stickers: weighted sum (100/85/70/55%) * tier + 10% set
    // bonus, capped strictly at 90% of the sticker reference sum.
    let per_sticker = engine::valuation::mul_div_sat(sticker_ref, tier_rate, 10_000);
    let weighted: i64 = [10_000_i64, 8_500, 7_000, 5_500]
        .iter()
        .map(|weight| engine::valuation::mul_div_sat(per_sticker, *weight, 10_000))
        .sum();
    let bonus = engine::valuation::mul_div_sat(sticker_ref * 4, 1_000, 10_000);
    let cap = engine::valuation::mul_div_sat(sticker_ref * 4, 9_000, 10_000);
    assert_eq!(four_uplift, (weighted + bonus).min(cap));
    assert!(four_uplift * 10 <= sticker_ref * 4 * 9);
    let four_cashout = sticker_cashout_uplift_cents(&world, &after_four, base_ref);
    let four_basis: i64 = after_four.stickers.iter().map(|s| s.cost_basis_cents).sum();
    assert!(four_cashout <= engine::valuation::mul_div_sat(four_basis, 9_000, 10_000));
    assert!(four_cashout <= four_uplift);
}
