//! Armory Pass offer pricing/EV regression tests: live/reference FVM pricing,
//! bounded value-band selection, per-credit/pass/profile caps, long-tail
//! outlier exclusion, deterministic snapshots/replay and redemption limits.

#![allow(clippy::too_many_lines)]

mod common;

use domain::catalog::Catalog;
use domain::content::ContentBundle;
use domain::enums::Difficulty;
use domain::pricebook::parse_pricebook;
use engine::WorldError;
use engine::progression::armory::{
    self, ArmoryOffer, armory_offers, grant_armory_credits, redeem_armory_offer,
};
use engine::progression::time::{DAY_MS, rotation_start_ms};
use engine::world::{World, initialize_new_world, initialize_new_world_with_pricebook};

const SEED: u64 = 730;
const ROTATION_743: u32 = 743;
const T0: i64 = 7 * DAY_MS * 1_000;

fn full_pricebook_world(now_ms: i64) -> (World, Catalog, ContentBundle) {
    let dir = common::repository_data_dir();
    let (catalog, content) = common::load_catalog_and_content(&dir);
    let pricebook_text =
        std::fs::read_to_string(dir.join("pricebook.json")).expect("read pricebook.json");
    let book = parse_pricebook(&pricebook_text).expect("pricebook parses");
    let sha = "b".repeat(64);
    let (world, outcome) = initialize_new_world_with_pricebook(
        &catalog,
        &content,
        &content.config,
        SEED,
        now_ms,
        Some((&book, &sha)),
    )
    .expect("full pricebook world");
    assert!(outcome.is_some_and(|outcome| outcome.is_applied()));
    (world, catalog, content)
}

fn ceil_div_i128(value: i128, divisor: i128) -> i128 {
    (value + divisor - 1) / divisor
}

fn best_basket_fvm(world: &World, offers: &[ArmoryOffer], budget_credits: u64) -> i64 {
    let cap = usize::try_from(budget_credits).unwrap_or(0);
    let mut dp = vec![-1_i64; cap + 1];
    dp[0] = 0;
    for offer in offers {
        let cost = usize::try_from(offer.cost_credits).unwrap_or(cap + 1);
        if cost == 0 || cost > cap {
            continue;
        }
        let value = world.sku_fvm_cents(&offer.sku);
        for _ in 0..offer.profile_limit.max(1) {
            for slot in (cost..=cap).rev() {
                if dp[slot - cost] >= 0 {
                    dp[slot] = dp[slot].max(dp[slot - cost].saturating_add(value));
                }
            }
        }
    }
    dp.into_iter().max().unwrap_or(0)
}

fn assert_rotation_invariants(world: &World, rotation: u32) -> (i64, i64, i128, i128) {
    let rules = &world.rules.armory;
    let offers = armory_offers(world, rotation);
    assert_eq!(offers.len(), 12, "rotation {rotation} offer count");
    let min_credit = u64::from(rules.offer_cost_credits_range.first().copied().unwrap_or(5));
    let max_credit = u64::from(rules.offer_cost_credits_range.get(1).copied().unwrap_or(40));
    let min_limit = u64::from(
        rules
            .offer_profile_limit_range
            .first()
            .copied()
            .unwrap_or(5),
    );
    let max_limit = u64::from(
        rules
            .offer_profile_limit_range
            .get(1)
            .copied()
            .unwrap_or(20),
    );
    let credits_per_pass = u64::from(rules.credits_per_pass.max(1));
    let pass_price = i128::from(rules.pass_price_cents);
    let max_ev_bps = i128::from(rules.offer_max_ev_bps_per_pass);
    let target = i128::from(rules.offer_target_value_per_credit_cents.max(1));
    let mut total_fvm: i128 = 0;
    let mut total_credits: i128 = 0;
    let mut max_offer_fvm = 0_i64;
    let mut max_per_credit_cents = 0_i128;

    for offer in &offers {
        let fvm = world.sku_fvm_cents(&offer.sku);
        assert!(
            fvm >= rules.offer_min_fvm_cents && fvm <= rules.offer_max_fvm_cents,
            "rotation {rotation} sku {} fvm {fvm} outside band",
            offer.sku
        );
        assert!(
            offer.cost_credits >= min_credit && offer.cost_credits <= max_credit,
            "rotation {rotation} sku {} cost {} outside range",
            offer.sku,
            offer.cost_credits
        );
        let expected_cost = ceil_div_i128(i128::from(fvm), target)
            .min(i128::from(max_credit))
            .max(i128::from(min_credit));
        assert_eq!(
            i128::from(offer.cost_credits),
            expected_cost,
            "rotation {rotation} sku {} cost must derive from live FVM",
            offer.sku
        );
        assert!(
            i128::from(fvm) <= i128::from(offer.cost_credits) * target,
            "rotation {rotation} sku {} exceeds per-credit value",
            offer.sku
        );
        let per_credit_cents = i128::from(fvm) / i128::from(offer.cost_credits);
        max_per_credit_cents = max_per_credit_cents.max(per_credit_cents);
        assert!(
            offer.profile_limit >= min_limit && offer.profile_limit <= max_limit,
            "rotation {rotation} sku {} profile limit {} outside range",
            offer.sku,
            offer.profile_limit
        );
        assert!(
            i128::from(fvm) * i128::from(offer.profile_limit)
                <= i128::from(rules.offer_max_profile_redeemable_fvm_cents),
            "rotation {rotation} sku {} exceeds profile-redeemable cap",
            offer.sku
        );
        assert!(
            i128::from(fvm) * i128::from(credits_per_pass) * 10_000
                <= pass_price * max_ev_bps * i128::from(offer.cost_credits),
            "rotation {rotation} sku {} exceeds max per-pass EV multiple",
            offer.sku
        );
        max_offer_fvm = max_offer_fvm.max(fvm);
        total_fvm += i128::from(fvm) * i128::from(offer.profile_limit);
        total_credits += i128::from(offer.cost_credits) * i128::from(offer.profile_limit);
    }
    assert!(total_credits > 0);
    let passes_needed = ceil_div_i128(total_credits, i128::from(credits_per_pass));
    let pass_cost = passes_needed * pass_price;
    assert!(
        total_fvm * 10_000 <= pass_cost * max_ev_bps,
        "rotation {rotation} redeemable EV {total_fvm} exceeds pass cost multiple {pass_cost}"
    );
    let best_basket = best_basket_fvm(world, &offers, 5 * credits_per_pass);
    let five_pass_cost = 5 * pass_price;
    assert!(
        i128::from(best_basket) * 10_000 <= five_pass_cost * max_ev_bps,
        "rotation {rotation} best 5-pass basket {best_basket} exceeds EV multiple"
    );
    (max_offer_fvm, best_basket, total_fvm, total_credits)
}

#[test]
fn armory_rotation_ev_stays_below_configured_pass_multiple_seed_730() {
    let now = rotation_start_ms(ROTATION_743, 4);
    let (world, _catalog, _content) = full_pricebook_world(now);
    assert_eq!(armory::current_rotation_index(&world), ROTATION_743);
    let mut worst_ratio_bps = 0_i128;
    let mut worst_basket_ratio_bps = 0_i128;
    for rotation in ROTATION_743..ROTATION_743 + 24 {
        let (max_offer_fvm, best_basket, total_fvm, total_credits) =
            assert_rotation_invariants(&world, rotation);
        let credits_per_pass = u64::from(world.rules.armory.credits_per_pass.max(1));
        let pass_price = i128::from(world.rules.armory.pass_price_cents);
        let passes = ceil_div_i128(total_credits, i128::from(credits_per_pass));
        let ratio_bps = total_fvm * 10_000 / (passes * pass_price).max(1);
        worst_ratio_bps = worst_ratio_bps.max(ratio_bps);
        let basket_ratio_bps = i128::from(best_basket) * 10_000 / (5 * pass_price).max(1);
        worst_basket_ratio_bps = worst_basket_ratio_bps.max(basket_ratio_bps);
        if rotation == ROTATION_743 {
            eprintln!(
                "ARMORY_METRICS rotation={rotation} max_offer_fvm={max_offer_fvm} \
                 total_redeemable_fvm={total_fvm} total_credits={total_credits} \
                 passes={passes} pass_cost={} ratio_bps={ratio_bps} \
                 best_5pass_basket={best_basket} best_5pass_ratio_bps={basket_ratio_bps}",
                passes * pass_price
            );
        }
    }
    let rules = &world.rules.armory;
    eprintln!(
        "ARMORY_WORST worst_redeemable_ratio_bps={worst_ratio_bps} \
         worst_5pass_basket_ratio_bps={worst_basket_ratio_bps} \
         max_ev_bps={} target_per_credit={}",
        rules.offer_max_ev_bps_per_pass, rules.offer_target_value_per_credit_cents
    );
    assert!(worst_ratio_bps < i128::from(world.rules.armory.offer_max_ev_bps_per_pass));
    assert!(worst_basket_ratio_bps < i128::from(world.rules.armory.offer_max_ev_bps_per_pass));
}

#[test]
fn long_tail_expensive_skus_cannot_be_offered_at_tiny_credit_cost() {
    let now = rotation_start_ms(ROTATION_743, 4);
    let (world, _catalog, _content) = full_pricebook_world(now);
    let vox = "sticker-80_stack";
    let meta = world.catalog.sku(vox).expect("Vox Eminor Holo sku");
    assert!(
        meta.seed_price_cents <= 200,
        "stale catalog heuristic would have priced {vox} at the 5-credit minimum"
    );
    let vox_fvm = world.sku_fvm_cents(vox);
    let max_fvm = world.rules.armory.offer_max_fvm_cents;
    assert!(
        vox_fvm > max_fvm,
        "Vox Eminor Holo live FVM {vox_fvm} must exceed the offer cap {max_fvm}"
    );
    for rotation in ROTATION_743..ROTATION_743 + 24 {
        let offers = armory_offers(&world, rotation);
        for offer in &offers {
            assert_ne!(offer.sku, vox, "rotation {rotation} offered long-tail SKU");
            let fvm = world.sku_fvm_cents(&offer.sku);
            assert!(
                fvm <= max_fvm,
                "rotation {rotation} offered expensive sku {} at {} credits (fvm {fvm})",
                offer.sku,
                offer.cost_credits
            );
            assert!(
                offer.cost_credits >= 5,
                "rotation {rotation} offered sku at sub-minimum cost"
            );
        }
    }
}

#[test]
fn armory_rotation_is_deterministic_across_snapshots_and_replay() {
    let now = rotation_start_ms(ROTATION_743, 4);
    let (mut world, catalog, content) = full_pricebook_world(now);
    let (replay_world, _catalog2, _content2) = full_pricebook_world(now);
    let rotations = ROTATION_743..ROTATION_743 + 8;
    for rotation in rotations.clone() {
        assert_eq!(
            armory_offers(&world, rotation),
            armory_offers(&world, rotation),
            "repeated generation must be deterministic"
        );
        assert_eq!(
            armory_offers(&world, rotation),
            armory_offers(&replay_world, rotation),
            "same seed/state must replay identically for rotation {rotation}"
        );
    }
    let current_before = armory_offers(&world, ROTATION_743);
    world.advance_ticks(3);
    assert_eq!(
        armory_offers(&world, ROTATION_743),
        current_before,
        "current rotation offer selection/costs stay fixed across ticks"
    );
    let next_before = armory_offers(&world, ROTATION_743 + 1);
    let saved = world.to_snapshot_value().expect("snapshot value");
    assert!(
        saved.get("armory_offer_cache").is_some(),
        "snapshot persists current rotation offer membership"
    );
    let mut resumed = World::from_snapshot_value(saved).expect("decode snapshot");
    resumed
        .hydrate_loaded_snapshot(&catalog, &content)
        .expect("hydrate snapshot");
    assert_eq!(
        armory_offers(&resumed, ROTATION_743),
        current_before,
        "snapshot reload preserves the current rotation offers"
    );
    assert_eq!(
        armory_offers(&resumed, ROTATION_743 + 1),
        next_before,
        "snapshot reload preserves deterministic future rotation generation"
    );
    let mut continued = world;
    continued.advance_ticks(4);
    resumed.advance_ticks(4);
    assert_eq!(
        continued.to_snapshot_value().expect("continued snapshot"),
        resumed.to_snapshot_value().expect("resumed snapshot"),
        "resumed world continues identically after snapshot parity"
    );
    assert_eq!(
        armory_offers(&continued, ROTATION_743),
        current_before,
        "continued world keeps the same current rotation offers"
    );
}

#[test]
fn armory_profile_redemption_limits_respect_offer_limits_and_cap() {
    let data_dir = common::curated_data_dir();
    let (catalog, content) = common::load_catalog_and_content(&data_dir);
    let config = content.config.clone();
    let mut world = initialize_new_world(&catalog, &content, &config, SEED, T0).expect("world");
    let alice = world
        .create_profile("ArmoryLimit", Difficulty::Standard, None, T0)
        .expect("profile")
        .id;
    let rotation = armory::current_rotation_index(&world);
    let offer = armory_offers(&world, rotation)
        .into_iter()
        .next()
        .expect("armory offer");
    let fvm = world.sku_fvm_cents(&offer.sku);
    assert!(
        fvm * i64::try_from(offer.profile_limit).unwrap_or(i64::MAX)
            <= world.rules.armory.offer_max_profile_redeemable_fvm_cents
    );
    let credits = offer
        .cost_credits
        .saturating_mul(offer.profile_limit)
        .saturating_add(100);
    grant_armory_credits(&mut world, &alice, credits, "test", T0);
    for _ in 0..offer.profile_limit {
        let _ = redeem_armory_offer(&mut world, &alice, &offer.id, T0)
            .expect("redeem within offer profile limit");
    }
    assert!(matches!(
        redeem_armory_offer(&mut world, &alice, &offer.id, T0),
        Err(WorldError::ArmoryRedeemLimit { .. })
    ));
}
