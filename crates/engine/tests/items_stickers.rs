//! Sticker craft and scrape: slot limits, stack consumption, cost basis update,
//! destructive scrape without refund, valuation uplift heuristic and
//! qualification errors.

#![allow(clippy::too_many_lines)]

mod common;

use domain::enums::{Difficulty, LockKind};
use engine::items::stickers::{
    sticker_cashout_uplift_cents, sticker_tier_rate_bps, sticker_uplift_cents,
};
use engine::items::{StickerCraftRequest, StickerLineRequest, StickerScrapeRequest};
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
    assert_eq!(preview.slots_total, 5);
    assert_eq!(preview.slots_used, 0);
    assert_eq!(preview.slots_free, 5);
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
    world
        .validate_supply_ledger()
        .expect("ledger valid after sticker craft");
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
    // Five slots max, no removal: requesting three with only two free fails.
    let too_many = StickerCraftRequest {
        stickers: vec![StickerLineRequest {
            sku: STICKER_A.into(),
            qty: 3,
        }],
    };
    let err = world
        .preview_sticker_craft(&profile, &skin_id, &too_many)
        .expect_err("slots");
    assert_eq!(err.code(), "invalid_sticker_craft");
    let fill = StickerCraftRequest {
        stickers: vec![StickerLineRequest {
            sku: STICKER_A.into(),
            qty: 2,
        }],
    };
    let result = world
        .apply_sticker_craft(&profile, &skin_id, &fill, T0)
        .expect("last two slots");
    assert_eq!(result.applied_qty, 2);
    assert_eq!(result.slots_used, 5);
    let sixth = StickerCraftRequest {
        stickers: vec![StickerLineRequest {
            sku: STICKER_A.into(),
            qty: 1,
        }],
    };
    let err = world
        .preview_sticker_craft(&profile, &skin_id, &sixth)
        .expect_err("full");
    assert_eq!(err.code(), "invalid_sticker_craft");
    // Crafting never removes applied stickers.
    assert_eq!(
        world
            .inventory
            .instances
            .get(&skin_id)
            .expect("skin")
            .stickers
            .len(),
        5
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
    // Stackable-only SKU cannot be minted as a unique instance.
    let err = world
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
        .expect_err("stackable unique mint must fail ledger validation");
    assert_eq!(err.code(), "invalid_qty");
    // Non-stackable zero-slot SKU cannot be used as a sticker craft target.
    let zero_slot_id = world
        .mint_instance(
            &profile,
            "skin-41061f8a5cc4_fn_normal",
            100_000,
            Some("fn".into()),
            Some("normal".into()),
            10,
            "test",
            None,
            None,
        )
        .expect("zero-slot unique instance");
    assert_eq!(
        world
            .preview_sticker_craft(
                &profile,
                &zero_slot_id,
                &StickerCraftRequest {
                    stickers: vec![StickerLineRequest {
                        sku: STICKER_A.into(),
                        qty: 1
                    }]
                }
            )
            .expect_err("zero-slot instance")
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
    let five = StickerCraftRequest {
        stickers: vec![StickerLineRequest {
            sku: STICKER_A.into(),
            qty: 1,
        }],
    };
    world
        .apply_sticker_craft(&profile, &skin_id, &five, T0)
        .expect("one more for five");
    let after_five = world
        .inventory
        .instances
        .get(&skin_id)
        .expect("skin")
        .clone();
    let five_uplift = sticker_uplift_cents(&world, &after_five, base_ref);
    assert!(five_uplift > one_uplift);
    // Four identical stickers are not yet a full set (5 slots): weighted sum
    // without the bonus, capped strictly at 90% of the sticker reference sum.
    let per_sticker = engine::valuation::mul_div_sat(sticker_ref, tier_rate, 10_000);
    let four_weighted: i64 = [10_000_i64, 8_500, 7_000, 5_500]
        .iter()
        .map(|weight| engine::valuation::mul_div_sat(per_sticker, *weight, 10_000))
        .sum();
    let four_uplift = sticker_uplift_cents(&world, &after_four, base_ref);
    assert_eq!(
        four_uplift,
        four_weighted.min(engine::valuation::mul_div_sat(
            sticker_ref * 4,
            9_000,
            10_000
        ))
    );
    // Five identical stickers: weighted sum (100/85/70/55/40%) * tier + 10%
    // set bonus, capped strictly at 90% of the sticker reference sum.
    let five_weighted: i64 = [10_000_i64, 8_500, 7_000, 5_500, 4_000]
        .iter()
        .map(|weight| engine::valuation::mul_div_sat(per_sticker, *weight, 10_000))
        .sum();
    let bonus = engine::valuation::mul_div_sat(sticker_ref * 5, 1_000, 10_000);
    let cap = engine::valuation::mul_div_sat(sticker_ref * 5, 9_000, 10_000);
    assert_eq!(five_uplift, (five_weighted + bonus).min(cap));
    assert!(five_uplift * 10 <= sticker_ref * 5 * 9);
    let five_cashout = sticker_cashout_uplift_cents(&world, &after_five, base_ref);
    let five_basis: i64 = after_five.stickers.iter().map(|s| s.cost_basis_cents).sum();
    assert!(five_cashout <= engine::valuation::mul_div_sat(five_basis, 9_000, 10_000));
    assert!(five_cashout <= five_uplift);
}

#[test]
fn scrape_removes_slot_destroys_sticker_without_refund_or_value_gain() {
    let (mut world, profile) = setup();
    let skin_id = mint_skin(&mut world, &profile);
    world
        .mint_stack(&profile, STICKER_A, 4, 200, "test", None, None)
        .expect("stack A");
    world
        .mint_stack(&profile, STICKER_B, 2, 100, "test", None, None)
        .expect("stack B");
    let request = StickerCraftRequest {
        stickers: vec![
            StickerLineRequest {
                sku: STICKER_A.into(),
                qty: 1,
            },
            StickerLineRequest {
                sku: STICKER_B.into(),
                qty: 1,
            },
        ],
    };
    world
        .apply_sticker_craft(&profile, &skin_id, &request, T0)
        .expect("apply");
    let before_instance = world
        .inventory
        .instances
        .get(&skin_id)
        .expect("skin")
        .clone();
    let before_basis = before_instance.cost_basis_cents;
    let before_value = engine::vault::instance_value_cents(&world, &before_instance);
    let before_cashout = engine::vault::instance_cashout_value_cents(&world, &before_instance);
    let before_uplift = sticker_uplift_cents(&world, &before_instance, 1_000_000);
    let before_stacks: Vec<(String, String, u64)> = world
        .inventory
        .stacks
        .values()
        .map(|stack| (stack.id.clone(), stack.sku.clone(), stack.qty))
        .collect();
    let before_revision = world.revision;
    let preview = world
        .preview_sticker_scrape(&profile, &skin_id, &StickerScrapeRequest { slot: 0 })
        .expect("scrape preview");
    assert_eq!(preview.slot, 0);
    assert_eq!(preview.sticker_sku, STICKER_A);
    assert_eq!(preview.slots_total, 5);
    assert_eq!(preview.slots_used, 1);
    assert_eq!(preview.current_basis_cents, before_basis);
    assert_eq!(preview.new_basis_cents, before_basis);
    assert_eq!(preview.current_value_cents, before_value);
    assert!(preview.new_value_cents <= preview.current_value_cents);
    assert!(preview.new_sticker_uplift_cents <= preview.current_sticker_uplift_cents);
    assert_eq!(world.revision, before_revision, "preview must not mutate");
    let result = world
        .scrape_sticker(&profile, &skin_id, &StickerScrapeRequest { slot: 0 }, T0)
        .expect("scrape");
    assert_eq!(result.removed.slot, 0);
    assert_eq!(result.removed.sticker_sku, STICKER_A);
    assert_eq!(result.slots_used, 1);
    assert_eq!(result.cost_basis_cents, before_basis);
    assert!(result.value_cents <= before_value);
    assert!(result.sticker_uplift_cents <= before_uplift);
    assert!(world.revision > before_revision);
    let after_instance = world
        .inventory
        .instances
        .get(&skin_id)
        .expect("skin")
        .clone();
    assert_eq!(after_instance.owner_id, before_instance.owner_id);
    assert_eq!(after_instance.cost_basis_cents, before_basis);
    assert_eq!(after_instance.stickers.len(), 1);
    assert_eq!(after_instance.stickers[0].slot, 1);
    assert_eq!(after_instance.stickers[0].sticker_sku, STICKER_B);
    let after_value = engine::vault::instance_value_cents(&world, &after_instance);
    let after_cashout = engine::vault::instance_cashout_value_cents(&world, &after_instance);
    assert!(after_value <= before_value);
    assert!(after_cashout <= before_cashout);
    // Scraping destroys the sticker: no stack unit is returned, quantities unchanged.
    let after_stacks: Vec<(String, String, u64)> = world
        .inventory
        .stacks
        .values()
        .map(|stack| (stack.id.clone(), stack.sku.clone(), stack.qty))
        .collect();
    assert_eq!(after_stacks, before_stacks);
    // Snapshot shape loses only the removed sticker entry.
    let serialized = serde_json::to_value(&after_instance).expect("serialize instance");
    assert_eq!(serialized["stickers"].as_array().map(Vec::len), Some(1));
    assert_eq!(serialized["stickers"][0]["slot"], 1);
    // The freed slot can be filled again by a later craft.
    world
        .mint_stack(&profile, STICKER_A, 1, 50, "test", None, None)
        .expect("extra sticker");
    world
        .apply_sticker_craft(
            &profile,
            &skin_id,
            &StickerCraftRequest {
                stickers: vec![StickerLineRequest {
                    sku: STICKER_A.into(),
                    qty: 1,
                }],
            },
            T0,
        )
        .expect("refill freed slot");
    let refilled = world.inventory.instances.get(&skin_id).expect("skin");
    assert!(
        refilled
            .stickers
            .iter()
            .any(|sticker| sticker.slot == 0 && sticker.sticker_sku == STICKER_A)
    );
}

#[test]
fn scrape_rejects_invalid_slots_ownership_locks_escrow_collateral_and_retired() {
    let (mut world, profile) = setup();
    let other = world
        .create_profile("Other", Difficulty::Standard, None, T0)
        .expect("other profile")
        .id;
    let skin_id = mint_skin(&mut world, &profile);
    let empty_before = world.clone();
    // Empty slot and out-of-range slot fail without mutating state.
    for slot in [0, 5] {
        let err = world
            .scrape_sticker(&profile, &skin_id, &StickerScrapeRequest { slot }, T0)
            .expect_err("invalid slot");
        assert_eq!(err.code(), "invalid_sticker_scrape");
        assert_eq!(world, empty_before);
    }
    world
        .mint_stack(&profile, STICKER_A, 3, 90, "test", None, None)
        .expect("stack");
    let one = StickerCraftRequest {
        stickers: vec![StickerLineRequest {
            sku: STICKER_A.into(),
            qty: 1,
        }],
    };
    world
        .apply_sticker_craft(&profile, &skin_id, &one, T0)
        .expect("apply");
    let before = world.clone();
    let request = StickerScrapeRequest { slot: 0 };
    // Wrong owner is hidden as not found.
    assert_eq!(
        world
            .scrape_sticker(&other, &skin_id, &request, T0)
            .expect_err("owner")
            .code(),
        "instance_not_found"
    );
    assert_eq!(world, before);
    // Retired profile rejected.
    world.profile_mut(&profile).expect("profile").retired = true;
    assert_eq!(
        world
            .scrape_sticker(&profile, &skin_id, &request, T0)
            .expect_err("retired")
            .code(),
        "profile_retired"
    );
    world.profile_mut(&profile).expect("profile").retired = false;
    assert_eq!(world, before);
    // Escrowed instance rejected consistently with craft.
    world.set_instances_escrow(std::slice::from_ref(&skin_id), Some("order_1"));
    let escrowed = world.clone();
    assert_eq!(
        world
            .scrape_sticker(&profile, &skin_id, &request, T0)
            .expect_err("escrow")
            .code(),
        "invalid_sticker_craft"
    );
    assert_eq!(world, escrowed);
    world.set_instances_escrow(std::slice::from_ref(&skin_id), None);
    // Collateral instance rejected with structured collateral error.
    {
        let instance = world.inventory.instances.get_mut(&skin_id).expect("skin");
        instance.collateral_id = Some("coll_1".into());
    }
    let collateral = world.clone();
    assert_eq!(
        world
            .scrape_sticker(&profile, &skin_id, &request, T0)
            .expect_err("collateral")
            .code(),
        "collateral_locked"
    );
    assert_eq!(world, collateral);
    {
        let instance = world.inventory.instances.get_mut(&skin_id).expect("skin");
        instance.collateral_id = None;
    }
    // Locked instance rejected with unlock timestamp.
    {
        let instance = world.inventory.instances.get_mut(&skin_id).expect("skin");
        instance.unlock_at_ms = Some(T0 + 10_000);
        instance.lock_kind = Some(LockKind::Reward);
    }
    let locked = world.clone();
    assert_eq!(
        world
            .scrape_sticker(&profile, &skin_id, &request, T0)
            .expect_err("locked")
            .code(),
        "item_locked"
    );
    assert_eq!(world, locked);
    // Restore unlocked state, scrape once, then rescanning the cleared slot fails atomically.
    {
        let instance = world.inventory.instances.get_mut(&skin_id).expect("skin");
        instance.unlock_at_ms = None;
        instance.lock_kind = None;
    }
    let scraped = world
        .scrape_sticker(&profile, &skin_id, &request, T0)
        .expect("scrape");
    assert_eq!(scraped.removed.slot, 0);
    let after_scrape = world.clone();
    assert_eq!(
        world
            .scrape_sticker(&profile, &skin_id, &request, T0)
            .expect_err("cleared slot")
            .code(),
        "invalid_sticker_scrape"
    );
    assert_eq!(world, after_scrape);
    // Retired-profile preview is rejected too.
    world.profile_mut(&profile).expect("profile").retired = true;
    assert_eq!(
        world
            .preview_sticker_scrape(&profile, &skin_id, &request)
            .expect_err("retired preview")
            .code(),
        "profile_retired"
    );
}
