//! Sticker slot eligibility (5 on weapon skins, 0 on knives/gloves/agents):
//! craft validation, seeders, bots, valuation, scrape cleanup and hydration.

#![allow(clippy::too_many_lines)]

mod common;

use domain::enums::Difficulty;
use engine::inventory::AppliedSticker;
use engine::items::stickers::{
    sticker_cashout_uplift_cents, sticker_slots_for_sku, sticker_uplift_cents,
};
use engine::items::{StickerCraftRequest, StickerLineRequest, StickerScrapeRequest};
use engine::world::World;

const T0: i64 = 1_700_006_400_000;
const SKIN: &str = "skin-24736fc09703_fn_normal";
const KNIFE: &str = "skin-41061f8a5cc4_fn_normal";
const GLOVE: &str = "skin-82516a2fa315_fn_normal";
const AGENT_STACK: &str = "agent-4619_stack";
const STICKER_A: &str = "sticker-34_stack";

fn setup() -> (World, String) {
    let (mut world, _) = common::market_world(T0);
    let id = world
        .create_profile("Eligibility", Difficulty::Standard, None, T0)
        .expect("profile")
        .id;
    (world, id)
}

fn mint_unique(world: &mut World, profile: &str, sku: &str) -> String {
    world
        .mint_instance(
            profile,
            sku,
            100_000,
            Some("fn".into()),
            Some("normal".into()),
            300,
            "test",
            None,
            None,
        )
        .expect("instance")
}

fn craft_one() -> StickerCraftRequest {
    StickerCraftRequest {
        stickers: vec![StickerLineRequest {
            sku: STICKER_A.into(),
            qty: 1,
        }],
    }
}

#[test]
fn helper_returns_five_for_weapon_skins_and_zero_for_ineligible() {
    let (world, _) = setup();
    assert_eq!(sticker_slots_for_sku(&world.catalog, SKIN), 5);
    assert_eq!(sticker_slots_for_sku(&world.catalog, KNIFE), 0);
    assert_eq!(sticker_slots_for_sku(&world.catalog, GLOVE), 0);
    assert_eq!(sticker_slots_for_sku(&world.catalog, AGENT_STACK), 0);
    assert_eq!(sticker_slots_for_sku(&world.catalog, STICKER_A), 0);
    assert_eq!(sticker_slots_for_sku(&world.catalog, "skin-unknown"), 0);
}

#[test]
fn eligible_skin_accepts_five_and_rejects_sixth() {
    let (mut world, profile) = setup();
    let skin_id = mint_unique(&mut world, &profile, SKIN);
    world
        .mint_stack(&profile, STICKER_A, 7, 700, "test", None, None)
        .expect("sticker stack");
    let five = StickerCraftRequest {
        stickers: vec![StickerLineRequest {
            sku: STICKER_A.into(),
            qty: 5,
        }],
    };
    let preview = world
        .preview_sticker_craft(&profile, &skin_id, &five)
        .expect("preview five");
    assert_eq!(preview.slots_total, 5);
    assert_eq!(preview.slots_used, 0);
    assert_eq!(preview.slots_free, 5);
    assert_eq!(
        preview
            .planned
            .iter()
            .map(|item| item.slot)
            .collect::<Vec<_>>(),
        vec![0, 1, 2, 3, 4]
    );
    let result = world
        .apply_sticker_craft(&profile, &skin_id, &five, T0)
        .expect("apply five");
    assert_eq!(result.applied_qty, 5);
    assert_eq!(result.slots_used, 5);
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
    let err = world
        .preview_sticker_craft(&profile, &skin_id, &craft_one())
        .expect_err("sixth rejected");
    assert_eq!(err.code(), "invalid_sticker_craft");
}

#[test]
fn knife_glove_and_agent_reject_craft_and_seed_application() {
    let (mut world, profile) = setup();
    world
        .mint_stack(&profile, STICKER_A, 6, 600, "test", None, None)
        .expect("sticker stack");
    for sku in [KNIFE, GLOVE] {
        let id = mint_unique(&mut world, &profile, sku);
        let err = world
            .preview_sticker_craft(&profile, &id, &craft_one())
            .expect_err("ineligible preview");
        assert_eq!(err.code(), "invalid_sticker_craft", "{sku}: {err}");
        let err = world
            .apply_sticker_craft(&profile, &id, &craft_one(), T0)
            .expect_err("ineligible apply");
        assert_eq!(err.code(), "invalid_sticker_craft", "{sku}: {err}");
        let before_basis = world
            .inventory
            .instances
            .get(&id)
            .expect("instance")
            .cost_basis_cents;
        let applied = engine::items::stickers::apply_seed_stickers(
            &mut world,
            &id,
            &[STICKER_A.to_string()],
            T0,
        )
        .expect("seed skips ineligible");
        assert_eq!(applied, 0, "{sku}");
        let stored = world.inventory.instances.get(&id).expect("instance");
        assert!(stored.stickers.is_empty(), "{sku}");
        assert_eq!(stored.cost_basis_cents, before_basis, "{sku}");
    }
    // Agents are stackable catalog items (zero sticker slots): they must not
    // materialize as unique instances, and a stack id is not a valid craft
    // target. This exercises the real rejection paths without bypassing the
    // supply-ledger stackable/unique invariant.
    let meta = world.catalog.sku(AGENT_STACK).expect("agent meta").clone();
    let err = world
        .mint_instance(
            &profile,
            AGENT_STACK,
            100_000,
            meta.wear.clone(),
            meta.edition.clone(),
            300,
            "test",
            None,
            None,
        )
        .expect_err("stackable agent cannot be minted as a sticker instance");
    assert!(matches!(err, engine::WorldError::InvalidQty(_)), "{err:?}");
    world
        .mint_stack(&profile, AGENT_STACK, 1, 300, "test", None, None)
        .expect("agent stack");
    let stack_id = world
        .inventory
        .stacks
        .values()
        .find(|stack| stack.owner_id == profile && stack.sku == AGENT_STACK)
        .expect("agent stack exists")
        .id
        .clone();
    let err = world
        .preview_sticker_craft(&profile, &stack_id, &craft_one())
        .expect_err("agent stack is not a craft target");
    assert!(
        matches!(err, engine::WorldError::InstanceNotFound { .. }),
        "{err:?}"
    );
}

#[test]
fn fresh_seeded_world_contains_zero_illegal_stickers() {
    let (world, _) = common::market_world(T0);
    let mut stickered = 0usize;
    let mut ineligible = 0usize;
    for instance in world.inventory.instances.values() {
        let slots = sticker_slots_for_sku(&world.catalog, &instance.sku);
        if slots == 0 {
            ineligible += 1;
            assert!(
                instance.stickers.is_empty(),
                "ineligible {} has stickers: {:?}",
                instance.sku,
                instance.stickers
            );
        }
        if !instance.stickers.is_empty() {
            stickered += 1;
        }
        assert!(
            instance.stickers.len() <= usize::from(slots),
            "{} has {} stickers > {} slots",
            instance.sku,
            instance.stickers.len(),
            slots
        );
        let mut seen_slots = std::collections::BTreeSet::new();
        for sticker in &instance.stickers {
            assert!(
                sticker.slot < slots,
                "{} slot {} out of range {}",
                instance.sku,
                sticker.slot,
                slots
            );
            assert!(
                seen_slots.insert(sticker.slot),
                "{} duplicate slot {}",
                instance.sku,
                sticker.slot
            );
        }
    }
    assert!(
        stickered > 0,
        "seeded world should include stickered uniques"
    );
    assert!(
        ineligible > 0,
        "seeded world should include ineligible uniques"
    );
}

#[test]
fn valuation_ignores_illegal_slots_and_is_zero_for_ineligible_targets() {
    let (mut world, profile) = setup();
    let skin_id = mint_unique(&mut world, &profile, SKIN);
    world
        .mint_stack(&profile, STICKER_A, 6, 6_000, "test", None, None)
        .expect("sticker stack");
    let request = StickerCraftRequest {
        stickers: vec![StickerLineRequest {
            sku: STICKER_A.into(),
            qty: 1,
        }],
    };
    world
        .apply_sticker_craft(&profile, &skin_id, &request, T0)
        .expect("apply one");
    let base_ref = 1_000_000;
    let legal_instance = world
        .inventory
        .instances
        .get(&skin_id)
        .expect("skin")
        .clone();
    let legal_uplift = sticker_uplift_cents(&world, &legal_instance, base_ref);
    let legal_cashout = sticker_cashout_uplift_cents(&world, &legal_instance, base_ref);
    assert!(legal_uplift > 0);
    // Legacy out-of-range and duplicate slot entries must not affect either value.
    {
        let instance = world.inventory.instances.get_mut(&skin_id).expect("skin");
        instance.stickers.push(AppliedSticker {
            slot: 5,
            sticker_sku: STICKER_A.into(),
            applied_at_ms: T0,
            cost_basis_cents: 6_000,
        });
        instance.stickers.push(AppliedSticker {
            slot: 0,
            sticker_sku: STICKER_A.into(),
            applied_at_ms: T0,
            cost_basis_cents: 6_000,
        });
    }
    let polluted = world
        .inventory
        .instances
        .get(&skin_id)
        .expect("skin")
        .clone();
    assert_eq!(
        sticker_uplift_cents(&world, &polluted, base_ref),
        legal_uplift
    );
    assert_eq!(
        sticker_cashout_uplift_cents(&world, &polluted, base_ref),
        legal_cashout
    );

    let knife_id = mint_unique(&mut world, &profile, KNIFE);
    {
        let instance = world.inventory.instances.get_mut(&knife_id).expect("knife");
        instance.stickers.push(AppliedSticker {
            slot: 0,
            sticker_sku: STICKER_A.into(),
            applied_at_ms: T0,
            cost_basis_cents: 6_000,
        });
    }
    let knife = world.inventory.instances.get(&knife_id).expect("knife");
    assert_eq!(sticker_uplift_cents(&world, knife, base_ref), 0);
    assert_eq!(sticker_cashout_uplift_cents(&world, knife, base_ref), 0);
}

#[test]
fn scrape_allows_legacy_illegal_stickers_as_cleanup() {
    let (mut world, profile) = setup();
    let knife_id = mint_unique(&mut world, &profile, KNIFE);
    {
        let instance = world.inventory.instances.get_mut(&knife_id).expect("knife");
        instance.stickers.push(AppliedSticker {
            slot: 2,
            sticker_sku: STICKER_A.into(),
            applied_at_ms: T0,
            cost_basis_cents: 50,
        });
    }
    let preview = world
        .preview_sticker_scrape(&profile, &knife_id, &StickerScrapeRequest { slot: 2 })
        .expect("legacy scrape preview");
    assert_eq!(preview.slots_total, 0);
    assert_eq!(preview.slots_used, 0);
    let result = world
        .scrape_sticker(&profile, &knife_id, &StickerScrapeRequest { slot: 2 }, T0)
        .expect("legacy scrape cleanup");
    assert_eq!(result.slots_used, 0);
    assert!(
        world
            .inventory
            .instances
            .get(&knife_id)
            .expect("knife")
            .stickers
            .is_empty()
    );

    // Eligible target: legacy slot >= 5 can still be scraped for cleanup.
    let skin_id = mint_unique(&mut world, &profile, SKIN);
    {
        let instance = world.inventory.instances.get_mut(&skin_id).expect("skin");
        instance.stickers.push(AppliedSticker {
            slot: 7,
            sticker_sku: STICKER_A.into(),
            applied_at_ms: T0,
            cost_basis_cents: 50,
        });
    }
    world
        .preview_sticker_scrape(&profile, &skin_id, &StickerScrapeRequest { slot: 7 })
        .expect("out-of-range legacy sticker scrape preview");
    world
        .scrape_sticker(&profile, &skin_id, &StickerScrapeRequest { slot: 7 }, T0)
        .expect("out-of-range legacy sticker cleanup");
}

#[test]
fn cleanup_strips_illegal_stickers_revision_neutrally_and_idempotently() {
    let (mut world, profile) = setup();
    let skin_id = mint_unique(&mut world, &profile, SKIN);
    world
        .mint_stack(&profile, STICKER_A, 2, 200, "test", None, None)
        .expect("sticker stack");
    world
        .apply_sticker_craft(&profile, &skin_id, &craft_one(), T0)
        .expect("apply legal");
    let knife_id = mint_unique(&mut world, &profile, KNIFE);
    {
        let skin = world.inventory.instances.get_mut(&skin_id).expect("skin");
        skin.stickers.push(AppliedSticker {
            slot: 5,
            sticker_sku: STICKER_A.into(),
            applied_at_ms: T0,
            cost_basis_cents: 50,
        });
        skin.stickers.push(AppliedSticker {
            slot: 0,
            sticker_sku: STICKER_A.into(),
            applied_at_ms: T0,
            cost_basis_cents: 50,
        });
    }
    {
        let knife = world.inventory.instances.get_mut(&knife_id).expect("knife");
        knife.stickers.push(AppliedSticker {
            slot: 1,
            sticker_sku: STICKER_A.into(),
            applied_at_ms: T0,
            cost_basis_cents: 50,
        });
    }
    let basis_before_skin = world
        .inventory
        .instances
        .get(&skin_id)
        .expect("skin")
        .cost_basis_cents;
    let basis_before_knife = world
        .inventory
        .instances
        .get(&knife_id)
        .expect("knife")
        .cost_basis_cents;
    let revision = world.revision;
    let cleanup = world.sanitize_non_tradable_state();
    assert_eq!(cleanup.removed_illegal_stickers, 3);
    assert!(cleanup.total() >= 3);
    assert_eq!(
        world.revision, revision,
        "cleanup must stay revision-neutral"
    );
    let skin = world.inventory.instances.get(&skin_id).expect("skin");
    assert_eq!(skin.stickers.len(), 1);
    assert_eq!(skin.stickers[0].slot, 0);
    assert_eq!(skin.cost_basis_cents, basis_before_skin);
    let knife = world.inventory.instances.get(&knife_id).expect("knife");
    assert!(knife.stickers.is_empty());
    assert_eq!(knife.cost_basis_cents, basis_before_knife);
    let after_first = world.clone();
    let second = world.sanitize_non_tradable_state();
    assert_eq!(second.removed_illegal_stickers, 0);
    assert_eq!(second.total(), 0);
    assert_eq!(world, after_first);
}
