//! Prize minting, roll clamping, collision avoidance and stackable odds scenarios.

use std::collections::BTreeSet;

use domain::rng::StreamRng;
use engine::WorldError;
use engine::games::{
    OutcomeKind, RolledPrizeAttrs, UniqueCollisionSet, expected_float_premium_bps_exact,
    expected_intrinsic_sku_value_cents, expected_pattern_premium_bps_exact, mint_exact_sku_prize,
    mint_exact_sku_prize_prepared, roll_exact_sku_prize_attrs, world_expected_sku_value_cents,
    world_intrinsic_instance_value_cents,
};
use engine::inventory::{AutoFileConditions, AutoFileRuleInput};
use engine::mib::MibSignal;
use engine::vault::floats::resolve_float_bounds;
use engine::vault::unique::pattern_for_catalog;

use super::support::*;

type SampleSku = (
    &'static str,
    &'static str,
    &'static str,
    Option<&'static str>,
    Option<i64>,
    Option<i64>,
    Option<&'static str>,
);

#[test]
#[allow(clippy::cast_precision_loss)]
fn expected_value_matches_empirical_minted_sample_mean() {
    let (mut world, owner) = setup_world();
    let skus: [SampleSku; 8] = [
        (
            "sample_doppler",
            "base_sample_doppler",
            "★ Sample | Doppler",
            None,
            Some(0),
            Some(1_000_000),
            None,
        ),
        (
            "sample_gamma",
            "base_sample_gamma",
            "★ Sample | Gamma Doppler",
            None,
            Some(0),
            Some(1_000_000),
            None,
        ),
        (
            "sample_fade",
            "base_sample_fade",
            "★ Sample | Fade",
            None,
            Some(0),
            Some(800_000),
            None,
        ),
        (
            "sample_case_hardened",
            "base_sample_case_hardened",
            "AK-47 | Case Hardened",
            None,
            Some(0),
            Some(1_000_000),
            None,
        ),
        (
            "sample_crimson",
            "base_sample_crimson",
            "★ Sample | Crimson Web",
            None,
            Some(60_000),
            Some(800_000),
            None,
        ),
        (
            "sample_ruby",
            "base_sample_ruby",
            "★ Sample | Doppler",
            Some("fn"),
            Some(0),
            Some(70_000),
            Some("Ruby"),
        ),
        (
            "sample_phase2",
            "base_sample_phase2",
            "★ Sample | Doppler",
            Some("fn"),
            Some(0),
            Some(70_000),
            Some("Phase 2"),
        ),
        (
            "sample_low_tail",
            "base_sample_low_tail",
            "★ Sample | Lore",
            None,
            Some(0),
            Some(1_000_000),
            None,
        ),
    ];
    let reference = 25_000;
    for (sku, base_id, base_name, wear, min, max, phase) in skus {
        add_unique_to_world(&mut world, sku, base_id, base_name, wear, min, max, phase);
        world
            .market
            .pricebook_references
            .insert(sku.to_string(), reference);
    }
    let samples = 320usize;
    for (sku_index, (sku, _, _, _, _, _, _)) in skus.iter().enumerate() {
        let mut collisions = UniqueCollisionSet::from_inventory_for_skus(
            &world,
            std::iter::once((*sku).to_string()),
        );
        let expected = world_expected_sku_value_cents(&world, sku)
            .unwrap_or_else(|err| panic!("{sku}: {err}"));
        let mut total = 0i128;
        let mut seen_tiers = BTreeSet::new();
        for sample in 0..samples {
            let salt = u64::try_from(sku_index * 100_000 + sample).expect("salt");
            let mut rng = StreamRng::derive(world.seed, "games_value_sample", salt);
            let outcome = mint_exact_sku_prize(
                &mut world,
                &mut rng,
                &owner,
                sku,
                1_000,
                "game_case",
                "minted",
                "sample",
                None,
                true,
                &mut collisions,
            )
            .unwrap_or_else(|err| panic!("{sku} sample {sample}: {err}"));
            total += i128::from(outcome.estimated_value_cents);
            if let Some(tier) = outcome.pattern_tier {
                seen_tiers.insert(tier);
            }
        }
        let mean = total as f64 / samples as f64;
        let expected_f = expected as f64;
        let tolerance = expected_f * 0.015 + 2.0;
        assert!(
            (mean - expected_f).abs() <= tolerance,
            "{sku}: empirical mean {mean} vs expected {expected_f} outside tolerance {tolerance}"
        );
        if *sku == "sample_ruby" {
            assert_eq!(seen_tiers, BTreeSet::from(["ruby".to_string()]));
        }
        if *sku == "sample_phase2" {
            assert!(seen_tiers.is_empty());
        }
        if *sku == "sample_crimson" {
            assert!(seen_tiers.contains("crimson_web"));
        }
        if *sku == "sample_case_hardened" {
            assert!(seen_tiers.contains("gold"));
        }
    }
}

#[test]
fn unique_prize_roll_clamps_to_exact_sku_bounds_and_never_re_resolves_variant() {
    let (mut world, profile) = setup_world();
    let sku = "test_exact_unique";
    // Authored [10k, 500k] intersected with wear ft [150k, 380k].
    add_unique_to_world(
        &mut world,
        sku,
        "base_test_exact_unique",
        "★ Bayonet | Fade",
        Some("ft"),
        Some(10_000),
        Some(500_000),
        None,
    );
    let reference = 50_000;
    world
        .market
        .pricebook_references
        .insert(sku.to_string(), reference);
    let meta = world.catalog.sku(sku).expect("meta").clone();
    let expected_band = resolve_float_bounds(
        meta.min_float_micro,
        meta.max_float_micro,
        meta.wear.as_deref(),
    );
    assert_eq!(expected_band, (150_000, 380_000));

    let mut collisions =
        UniqueCollisionSet::from_inventory_for_skus(&world, std::iter::once(sku.to_string()));
    let mut keys = BTreeSet::new();
    for seed_index in 0..50u64 {
        let mut rng = StreamRng::derive(world.seed, "games_exact_unique", seed_index);
        let outcome = mint_exact_sku_prize(
            &mut world,
            &mut rng,
            &profile,
            sku,
            1_234,
            "game_case",
            "unboxed",
            "Exact prize",
            None,
            false,
            &mut collisions,
        )
        .expect("mint unique prize");
        assert_eq!(outcome.kind, OutcomeKind::Instance);
        assert_eq!(outcome.sku, sku, "variant must never be re-resolved");
        assert!(outcome.estimated_value_cents >= reference);
        let instance = world
            .inventory
            .instances
            .get(&outcome.item_id)
            .expect("instance exists");
        assert_eq!(instance.id, outcome.item_id);
        assert_eq!(instance.sku, sku);
        assert_eq!(instance.owner_id, profile);
        assert_eq!(instance.wear.as_deref(), Some("ft"));
        assert_eq!(instance.edition.as_deref(), Some("normal"));
        assert!(
            instance.float_micro >= expected_band.0 && instance.float_micro <= expected_band.1,
            "float {} outside {expected_band:?}",
            instance.float_micro
        );
        assert_eq!(outcome.float_micro, Some(instance.float_micro));
        let pattern_seed = instance.pattern_seed.expect("pattern seed set");
        assert_eq!(outcome.pattern_seed, Some(pattern_seed));
        let (tier, label) = pattern_for_catalog(&world.catalog, sku, pattern_seed);
        assert_eq!(instance.pattern_tier, tier);
        assert_eq!(instance.pattern_label, label);
        assert_eq!(outcome.pattern_tier, tier);
        assert_eq!(instance.unlock_at_ms, None);
        assert_eq!(instance.lock_kind, None);
        assert_eq!(instance.source, "game_case");
        assert_eq!(instance.origin_source, "game_case");
        assert_eq!(instance.cost_basis_cents, 1_234);
        assert!(!instance.promo_purchase);
        assert_eq!(instance.stickers.len(), 0);
        assert_eq!(
            outcome.estimated_value_cents,
            world_intrinsic_instance_value_cents(&world, instance)
        );
        assert!(
            keys.insert((instance.float_micro, pattern_seed)),
            "duplicate unique attributes minted"
        );
    }

    // Prepared minting normalizes out-of-band attrs to the SKU bounds ∩ wear
    // band and keeps the exact requested SKU.
    let low = mint_exact_sku_prize_prepared(
        &mut world,
        &profile,
        sku,
        250,
        "upgrader",
        "forged",
        "clamped low",
        None,
        true,
        Some(RolledPrizeAttrs {
            float_micro: -50_000,
            pattern_seed: 7,
        }),
    )
    .expect("prepared low clamp");
    let low_instance = world
        .inventory
        .instances
        .get(&low.item_id)
        .expect("low instance");
    assert_eq!(low.sku, sku);
    assert_eq!(low_instance.sku, sku);
    assert_eq!(low_instance.float_micro, expected_band.0);
    assert_eq!(low.pattern_seed, Some(7));
    assert_eq!(low_instance.pattern_seed, Some(7));
    assert_eq!(low_instance.unlock_at_ms, None);
    assert_eq!(low_instance.lock_kind, None);
    assert_eq!(low_instance.source, "upgrader");
    assert_eq!(low_instance.cost_basis_cents, 250);
    assert!(!low_instance.promo_purchase);

    let high = mint_exact_sku_prize_prepared(
        &mut world,
        &profile,
        sku,
        333,
        "game_battle",
        "battle_win",
        "clamped high",
        None,
        true,
        Some(RolledPrizeAttrs {
            float_micro: 999_999,
            pattern_seed: 8,
        }),
    )
    .expect("prepared high clamp");
    let high_instance = world
        .inventory
        .instances
        .get(&high.item_id)
        .expect("high instance");
    assert_eq!(high_instance.sku, sku);
    assert_eq!(high_instance.float_micro, expected_band.1);
    assert_eq!(high.pattern_seed, Some(8));

    // Unique prepared minting requires pre-rolled attrs.
    assert!(matches!(
        mint_exact_sku_prize_prepared(
            &mut world,
            &profile,
            sku,
            100,
            "game_case",
            "minted",
            "missing attrs",
            None,
            true,
            None
        ),
        Err(WorldError::InvalidGameRequest(_))
    ));
}

#[test]
fn vanilla_and_stackable_prize_roll_behaviors() {
    let (mut world, profile) = setup_world();
    world
        .create_auto_file_rule(
            &profile,
            &AutoFileRuleInput {
                name: None,
                enabled: true,
                locker_id: "locker_2".to_string(),
                conditions: AutoFileConditions {
                    category: Some("stickers".to_string()),
                    ..AutoFileConditions::default()
                },
            },
        )
        .expect("auto-file rule");

    // Vanilla/no-float unique is never rolled, minted or valued.
    add_unique_to_world(
        &mut world,
        "test_vanilla",
        "base_test_vanilla",
        "★ Test | Vanilla",
        Some("fn"),
        None,
        None,
        None,
    );
    world
        .market
        .pricebook_references
        .insert("test_vanilla".to_string(), 12_345);
    let before_instances = world.inventory.instances.len();
    let mut collisions = UniqueCollisionSet::default();
    let mut rng = StreamRng::derive(world.seed, "games_vanilla", 0);
    for err in [
        mint_exact_sku_prize(
            &mut world,
            &mut rng,
            &profile,
            "test_vanilla",
            100,
            "game_case",
            "minted",
            "bad",
            None,
            true,
            &mut collisions,
        )
        .expect_err("vanilla mint rejects"),
        roll_exact_sku_prize_attrs(&world, &mut rng, "test_vanilla", &mut collisions)
            .expect_err("vanilla roll rejects"),
        expected_intrinsic_sku_value_cents(
            &world.catalog,
            &world.rules.crafting,
            "test_vanilla",
            12_345,
        )
        .expect_err("vanilla expected value rejects"),
    ] {
        match err {
            WorldError::InvalidGameRequest(message) => {
                assert_eq!(message, "vanilla/no-float unique SKU excluded");
            }
            other => panic!("unexpected vanilla error: {other}"),
        }
    }
    assert_eq!(world.inventory.instances.len(), before_instances);
    assert!(!collisions.is_taken("test_vanilla", 0, 0));

    // Stackable: reference valuation, stack qty 1, auto-file vs bot-safe.
    world
        .market
        .pricebook_references
        .insert(STICKER_SKU.to_string(), 777);
    assert_rational(
        expected_float_premium_bps_exact(&world.catalog, &world.rules.crafting, STICKER_SKU)
            .expect("stack float"),
        0,
        1,
    );
    assert_rational(
        expected_pattern_premium_bps_exact(&world.catalog, &world.rules.crafting, STICKER_SKU)
            .expect("stack pattern"),
        0,
        1,
    );
    assert_eq!(
        expected_intrinsic_sku_value_cents(
            &world.catalog,
            &world.rules.crafting,
            STICKER_SKU,
            777,
        )
        .expect("stack expected"),
        777
    );
    assert_eq!(
        world_expected_sku_value_cents(&world, STICKER_SKU).expect("world stack expected"),
        777
    );
    assert!(
        roll_exact_sku_prize_attrs(&world, &mut rng, STICKER_SKU, &mut collisions,)
            .expect("stack roll")
            .is_none()
    );

    world.mib.pending.clear();
    let mut rng = StreamRng::derive(world.seed, "games_stack_prize", 1);
    let profile_prize = mint_exact_sku_prize(
        &mut world,
        &mut rng,
        &profile,
        STICKER_SKU,
        500,
        "game_case",
        "minted",
        "stack prize",
        Some(777),
        false,
        &mut collisions,
    )
    .expect("stack prize");
    assert_eq!(profile_prize.kind, OutcomeKind::Stack);
    assert_eq!(profile_prize.sku, STICKER_SKU);
    assert_eq!(profile_prize.estimated_value_cents, 777);
    assert!(profile_prize.big_pull, "value == threshold flags big pull");
    assert_eq!(profile_prize.float_micro, None);
    assert_eq!(profile_prize.pattern_tier, None);
    assert_eq!(profile_prize.pattern_seed, None);
    let stack = world
        .inventory
        .stacks
        .get(&profile_prize.item_id)
        .expect("stack exists");
    assert_eq!(stack.owner_id, profile);
    assert_eq!(stack.sku, STICKER_SKU);
    assert_eq!(stack.qty, 1);
    assert_eq!(stack.cost_basis_total_cents, 500);
    assert_eq!(stack.source, "game_case");
    assert_eq!(stack.origin_source, "game_case");
    assert_eq!(stack.unlock_at_ms, None);
    assert_eq!(stack.lock_kind, None);
    assert!(!stack.promo_purchase);
    assert_eq!(stack.locker_id.as_deref(), Some("locker_2"));
    assert!(world.mib.pending.iter().any(|signal| matches!(
        signal,
        MibSignal::SupplyChange { sku, delta_qty: 1, source, related_id: Some(id) }
            if sku == STICKER_SKU && source == "game_case" && id == &profile_prize.item_id
    )));
    assert!(world.mib.pending.iter().any(|signal| matches!(
        signal,
        MibSignal::AttentionSignal { sku: Some(sku), score_bps: 9_000, reason, related_id: Some(id) }
            if sku == STICKER_SKU && reason == "big_pull" && id == &profile_prize.item_id
    )));

    // bot_safe skips auto-file and below-threshold stays non-big-pull.
    world.mib.pending.clear();
    let bot_safe_prize = mint_exact_sku_prize(
        &mut world,
        &mut rng,
        &profile,
        STICKER_SKU,
        321,
        "game_battle",
        "battle_win",
        "bot safe",
        Some(10_000),
        true,
        &mut collisions,
    )
    .expect("bot safe stack prize");
    assert!(!bot_safe_prize.big_pull);
    let safe_stack = world
        .inventory
        .stacks
        .get(&bot_safe_prize.item_id)
        .expect("safe stack");
    assert_eq!(safe_stack.locker_id, None);
    assert_eq!(safe_stack.source, "game_battle");
    assert_eq!(safe_stack.cost_basis_total_cents, 321);
    assert!(world.mib.pending.iter().any(|signal| matches!(
        signal,
        MibSignal::SupplyChange { sku, delta_qty: 1, source, related_id: Some(id) }
            if sku == STICKER_SKU && source == "game_battle" && id == &bot_safe_prize.item_id
    )));
    assert!(!world.mib.pending.iter().any(|signal| matches!(
        signal,
        MibSignal::AttentionSignal { related_id: Some(id), .. } if id == &bot_safe_prize.item_id
    )));

    // Prepared stackable branch (attrs None) for a bot actor takes no
    // profile-only auto-file path.
    let bot_prize = mint_exact_sku_prize_prepared(
        &mut world,
        "bot_actor_1",
        STICKER_SKU,
        222,
        "game_battle",
        "battle_win",
        "bot actor",
        None,
        true,
        None,
    )
    .expect("bot actor stack");
    assert_eq!(bot_prize.kind, OutcomeKind::Stack);
    let bot_stack = world
        .inventory
        .stacks
        .get(&bot_prize.item_id)
        .expect("bot stack");
    assert_eq!(bot_stack.owner_id, "bot_actor_1");
    assert_eq!(bot_stack.locker_id, None);

    // Missing usable reference fails closed without minting.
    let stacks_before = world.inventory.stacks.len();
    let mut missing_rng = StreamRng::derive(world.seed, "games_stack_missing", 0);
    let missing = mint_exact_sku_prize(
        &mut world,
        &mut missing_rng,
        &profile,
        CASE_SKU,
        100,
        "game_case",
        "minted",
        "missing price",
        None,
        true,
        &mut collisions,
    )
    .expect_err("missing stack reference fails closed");
    assert!(matches!(missing, WorldError::GamesUnavailable));
    assert_eq!(world.inventory.stacks.len(), stacks_before);
}

#[test]
fn unique_collision_set_matches_inventory_and_avoids_duplicates() {
    let (mut world, profile) = setup_world();
    let sku = "test_collision_unique";
    add_unique_to_world(
        &mut world,
        sku,
        "base_test_collision_unique",
        "★ Bayonet | Fade",
        None,
        Some(0),
        Some(1_000_000),
        None,
    );
    world
        .market
        .pricebook_references
        .insert(sku.to_string(), 10_000);
    let meta = world.catalog.sku(sku).expect("meta").clone();

    // Compute the deterministic first candidate for the probe stream.
    let mut probe = StreamRng::derive(world.seed, "games_collision_probe", 99);
    let first = engine::vault::floats::draw_unique_float_attributes(
        &mut probe,
        meta.min_float_micro,
        meta.max_float_micro,
        meta.wear.as_deref(),
        |_, _| false,
    );
    let existing_id = world
        .mint_instance(
            &profile,
            sku,
            first.0,
            Some("fn".to_string()),
            Some("normal".to_string()),
            100,
            "game_case",
            None,
            None,
        )
        .expect("existing instance");
    {
        let instance = world
            .inventory
            .instances
            .get_mut(&existing_id)
            .expect("instance");
        instance.pattern_seed = Some(first.1);
    }
    // Unrelated SKU with the same (float, seed) is not included.
    let other_sku = "test_collision_other";
    add_unique_to_world(
        &mut world,
        other_sku,
        "base_test_collision_other",
        "★ Bayonet | Lore",
        None,
        Some(0),
        Some(1_000_000),
        None,
    );
    let other_id = world
        .mint_instance(
            &profile,
            other_sku,
            first.0,
            Some("fn".to_string()),
            Some("normal".to_string()),
            100,
            "game_case",
            None,
            None,
        )
        .expect("other instance");
    world
        .inventory
        .instances
        .get_mut(&other_id)
        .expect("other")
        .pattern_seed = Some(first.1);

    let mut collisions =
        UniqueCollisionSet::from_inventory_for_skus(&world, std::iter::once(sku.to_string()));
    assert!(collisions.is_taken(sku, first.0, first.1));
    assert!(!collisions.is_taken(other_sku, first.0, first.1));
    assert!(!collisions.is_taken(sku, first.0, first.1.wrapping_add(1)));

    // Direct record API.
    let mut manual = UniqueCollisionSet::default();
    assert!(!manual.is_taken(sku, 123, 456));
    manual.record(sku, 123, 456);
    assert!(manual.is_taken(sku, 123, 456));
    assert!(!manual.is_taken(other_sku, 123, 456));

    // Same probe stream collides with inventory and rerolls past it.
    let mut rng = StreamRng::derive(world.seed, "games_collision_probe", 99);
    let rolled = roll_exact_sku_prize_attrs(&world, &mut rng, sku, &mut collisions)
        .expect("roll")
        .expect("unique attrs");
    assert_ne!((rolled.float_micro, rolled.pattern_seed), first);
    assert!(rolled.float_micro >= 0 && rolled.float_micro <= 1_000_000);
    assert!(collisions.is_taken(sku, rolled.float_micro, rolled.pattern_seed));
    let second = roll_exact_sku_prize_attrs(&world, &mut rng, sku, &mut collisions)
        .expect("roll again")
        .expect("unique attrs");
    assert_ne!((second.float_micro, second.pattern_seed), first);
    assert_ne!(
        (second.float_micro, second.pattern_seed),
        (rolled.float_micro, rolled.pattern_seed)
    );

    // Subsequent mints in one batch all differ and avoid pre-existing keys.
    let mut keys = BTreeSet::from([first, (rolled.float_micro, rolled.pattern_seed)]);
    for seed in 0..10u64 {
        let mut rng = StreamRng::derive(world.seed, "games_collision_batch", seed);
        let outcome = mint_exact_sku_prize(
            &mut world,
            &mut rng,
            &profile,
            sku,
            100,
            "game_case",
            "minted",
            "collision batch",
            None,
            true,
            &mut collisions,
        )
        .expect("mint");
        let instance = world
            .inventory
            .instances
            .get(&outcome.item_id)
            .expect("instance");
        let key = (
            instance.float_micro,
            instance.pattern_seed.expect("pattern seed"),
        );
        assert!(keys.insert(key), "duplicate minted attribute key {key:?}");
        assert!(collisions.is_taken(sku, key.0, key.1));
    }
}
