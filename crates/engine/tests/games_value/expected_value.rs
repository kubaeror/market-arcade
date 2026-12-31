//! Closed-form expected value helpers, crafting caps and rejection scenarios.

use engine::WorldError;
use engine::games::{
    expected_float_premium_bps_exact, expected_intrinsic_sku_value_cents,
    expected_pattern_premium_bps_exact, intrinsic_instance_value_cents,
    intrinsic_instance_value_cents_for_meta, world_expected_sku_value_cents,
    world_intrinsic_instance_value_cents,
};
use engine::vault::unique::{apply_premium, float_premium_bps, pattern_premium_bps};

use super::support::*;

#[test]
fn expected_value_matches_manual_vectors_for_stackable_and_pattern_families() {
    let catalog = math_catalog();
    let crafting = crafting_config(1_000, 2_000, 8_000);
    let reference = 10_000;

    // Stackable: exact reference price, no float/pattern premium.
    assert_rational(
        expected_float_premium_bps_exact(&catalog, &crafting, "stack").expect("stack float"),
        0,
        1,
    );
    assert_rational(
        expected_pattern_premium_bps_exact(&catalog, &crafting, "stack").expect("stack pattern"),
        0,
        1,
    );
    assert_eq!(
        expected_intrinsic_sku_value_cents(&catalog, &crafting, "stack", reference)
            .expect("stack value"),
        reference
    );

    // Exact float expectations match brute-force sums over micro ranges.
    for sku in [
        "ruby",
        "doppler",
        "fade",
        "case_hardened",
        "crimson",
        "phase2",
        "lore",
    ] {
        let meta = catalog.sku(sku).expect("meta");
        let brute = brute_expected_float_bps(meta, &crafting);
        let exact = expected_float_premium_bps_exact(&catalog, &crafting, sku)
            .unwrap_or_else(|err| panic!("{sku} float expectation: {err}"));
        assert_rational(exact, brute.0, brute.1);
    }
    // Wear-band intersection changes the float range and expectation.
    let mut banded = catalog.clone();
    banded.skus.get_mut("fade").expect("fade meta").wear = Some("mw".to_string());
    let banded_meta = banded.sku("fade").expect("meta");
    let banded_brute = brute_expected_float_bps(banded_meta, &crafting);
    let banded_exact =
        expected_float_premium_bps_exact(&banded, &crafting, "fade").expect("banded float");
    assert_rational(banded_exact, banded_brute.0, banded_brute.1);

    // Authored deterministic pattern premiums (pattern max = 2000 bps).
    let pattern_vectors: [(&str, i128, i128); 9] = [
        ("ruby", 2_000, 1),
        ("doppler", 80, 1),
        ("gamma", 80, 1),
        ("fade", 11_000, 31),
        ("case_hardened", 90, 1),
        ("crimson", 400, 1),
        ("phase2", 0, 1),
        ("lore", 0, 1),
        ("stack", 0, 1),
    ];
    for (sku, expected_num, expected_den) in pattern_vectors {
        let actual = expected_pattern_premium_bps_exact(&catalog, &crafting, sku)
            .unwrap_or_else(|err| panic!("{sku} pattern expectation: {err}"));
        assert_rational(actual, expected_num, expected_den);
        let brute_float = if catalog.sku(sku).expect("meta").stackable {
            (0, 1)
        } else {
            brute_expected_float_bps(catalog.sku(sku).expect("meta"), &crafting)
        };
        let manual_value = expected_value_from_parts(
            reference,
            brute_float,
            actual,
            i64::try_from(crafting.unique_pricing.total_premium_cap_bps).expect("cap"),
        );
        let expected_value = if sku == "stack" {
            reference
        } else {
            manual_value
        };
        assert_eq!(
            expected_intrinsic_sku_value_cents(&catalog, &crafting, sku, reference)
                .unwrap_or_else(|err| panic!("{sku} value: {err}")),
            expected_value,
            "manual expected value mismatch for {sku}"
        );
    }

    // Ruby phased unique equals the float expectation + 2000 bps premium
    // combined as one exact rational and rounded half-up once at the end.
    let ruby_float = expected_float_premium_bps_exact(&catalog, &crafting, "ruby").expect("ruby");
    assert_eq!(
        expected_intrinsic_sku_value_cents(&catalog, &crafting, "ruby", reference)
            .expect("ruby value"),
        expected_value_from_parts(reference, ruby_float, (2_000, 1), 8_000)
    );
}

#[test]
fn expected_helpers_use_crafting_caps_and_mutation_matches_runtime_cap() {
    let (mut world, profile) = setup_world();
    let sku = "test_cap_doppler";
    add_unique_to_world(
        &mut world,
        sku,
        "base_cap_doppler",
        "★ Test | Doppler",
        Some("fn"),
        Some(0),
        Some(200_000),
        None,
    );
    let reference = 20_000;
    world
        .market
        .pricebook_references
        .insert(sku.to_string(), reference);
    let catalog = world.catalog.clone();

    let config_a = crafting_config(1_000, 2_000, 8_000);
    let config_b = crafting_config(4_000, 6_000, 9_000);
    let config_cap = crafting_config(1_000, 2_000, 50);
    let meta = catalog.sku(sku).expect("meta").clone();

    // Float cap mutation changes expected float and matches brute force.
    let brute_a = brute_expected_float_bps(&meta, &config_a);
    let brute_b = brute_expected_float_bps(&meta, &config_b);
    let float_a = expected_float_premium_bps_exact(&catalog, &config_a, sku).expect("float a");
    let float_b = expected_float_premium_bps_exact(&catalog, &config_b, sku).expect("float b");
    assert_rational(float_a, brute_a.0, brute_a.1);
    assert_rational(float_b, brute_b.0, brute_b.1);
    assert_ne!(float_a, float_b);

    // Pattern cap mutation changes expected pattern (4% of max).
    let pattern_a = expected_pattern_premium_bps_exact(&catalog, &config_a, sku).expect("pat a");
    let pattern_b = expected_pattern_premium_bps_exact(&catalog, &config_b, sku).expect("pat b");
    assert_rational(pattern_a, 80, 1);
    assert_rational(pattern_b, 240, 1);
    assert_ne!(pattern_a, pattern_b);

    // Expected intrinsic values follow the mutated caps exactly.
    let value_a =
        expected_intrinsic_sku_value_cents(&catalog, &config_a, sku, reference).expect("value a");
    let value_b =
        expected_intrinsic_sku_value_cents(&catalog, &config_b, sku, reference).expect("value b");
    assert_eq!(
        value_a,
        expected_value_from_parts(reference, float_a, pattern_a, 8_000)
    );
    assert_eq!(
        value_b,
        expected_value_from_parts(reference, float_b, pattern_b, 9_000)
    );
    assert_ne!(value_a, value_b);
    let capped = expected_intrinsic_sku_value_cents(&catalog, &config_cap, sku, reference)
        .expect("capped value");
    assert_eq!(capped, apply_premium(reference, 50));
    assert_ne!(capped, value_a);

    // Runtime intrinsic helper and world helpers use the same live config.
    let instance_id = world
        .mint_instance(
            &profile,
            sku,
            42_000,
            Some("fn".to_string()),
            Some("normal".to_string()),
            500,
            "game_case",
            None,
            None,
        )
        .expect("mint instance");
    {
        let instance = world
            .inventory
            .instances
            .get_mut(&instance_id)
            .expect("instance");
        instance.pattern_tier = Some("ruby".to_string());
        instance.pattern_label = Some("Ruby".to_string());
    }
    let instance = world
        .inventory
        .instances
        .get(&instance_id)
        .expect("instance")
        .clone();

    for (config, expected_world_value) in [
        (config_a.clone(), value_a),
        (config_b.clone(), value_b),
        (config_cap.clone(), capped),
    ] {
        world.rules.crafting = config.clone();
        assert_eq!(
            world_expected_sku_value_cents(&world, sku).expect("world expected"),
            expected_world_value
        );
        let runtime = world_intrinsic_instance_value_cents(&world, &instance);
        let direct = intrinsic_instance_value_cents(
            &config,
            reference,
            instance.float_micro,
            instance.pattern_tier.as_deref(),
        );
        assert_eq!(runtime, direct);
        assert_eq!(
            runtime,
            apply_premium(
                reference,
                (float_premium_bps(instance.float_micro, &config)
                    + pattern_premium_bps(instance.pattern_tier.as_deref(), &config))
                .clamp(
                    0,
                    i64::try_from(config.unique_pricing.total_premium_cap_bps).expect("cap")
                )
            )
        );
    }
    // Mutating the runtime world cap changes the delivered intrinsic value.
    let value_under_a = intrinsic_instance_value_cents(
        &config_a,
        reference,
        instance.float_micro,
        instance.pattern_tier.as_deref(),
    );
    let value_under_b = intrinsic_instance_value_cents(
        &config_b,
        reference,
        instance.float_micro,
        instance.pattern_tier.as_deref(),
    );
    let value_under_cap = intrinsic_instance_value_cents(
        &config_cap,
        reference,
        instance.float_micro,
        instance.pattern_tier.as_deref(),
    );
    assert_eq!(value_under_cap, apply_premium(reference, 50));
    assert_ne!(value_under_a, value_under_cap);
    assert_ne!(value_under_b, value_under_cap);
}

#[test]
fn expected_value_rejects_unknown_vanilla_and_nonpositive_reference() {
    let catalog = math_catalog();
    let crafting = crafting_config(1_000, 2_000, 8_000);
    assert!(matches!(
        expected_intrinsic_sku_value_cents(&catalog, &crafting, "missing", 100),
        Err(WorldError::InvalidSku(_))
    ));
    assert!(matches!(
        expected_float_premium_bps_exact(&catalog, &crafting, "missing"),
        Err(WorldError::InvalidSku(_))
    ));
    assert!(matches!(
        expected_pattern_premium_bps_exact(&catalog, &crafting, "missing"),
        Err(WorldError::InvalidSku(_))
    ));
    for sku in ["doppler", "vanilla"] {
        for reference in [0, -1] {
            match expected_intrinsic_sku_value_cents(&catalog, &crafting, sku, reference) {
                Err(WorldError::InvalidGameRequest(message)) => {
                    assert_eq!(message, "usable reference price required");
                }
                other => panic!("unexpected error for {sku} {reference}: {other:?}"),
            }
        }
    }
    {
        let err = expected_intrinsic_sku_value_cents(&catalog, &crafting, "vanilla", 100)
            .expect_err("vanilla unique excluded");
        match err {
            WorldError::InvalidGameRequest(message) => {
                assert_eq!(message, "vanilla/no-float unique SKU excluded");
            }
            other => panic!("unexpected error: {other}"),
        }
    }
    for err in [
        expected_float_premium_bps_exact(&catalog, &crafting, "vanilla")
            .expect_err("vanilla float excludes"),
        expected_pattern_premium_bps_exact(&catalog, &crafting, "vanilla")
            .expect_err("vanilla pattern excludes"),
    ] {
        match err {
            WorldError::InvalidGameRequest(message) => {
                assert_eq!(message, "vanilla/no-float unique SKU excluded");
            }
            other => panic!("unexpected error: {other}"),
        }
    }
    // Stackables and valid uniques accept positive references.
    assert_eq!(
        expected_intrinsic_sku_value_cents(&catalog, &crafting, "stack", 1).expect("stack"),
        1
    );
    assert!(expected_intrinsic_sku_value_cents(&catalog, &crafting, "doppler", 1).is_ok());
}

#[test]
fn floatless_intrinsic_instance_value_skips_float_and_pattern_premiums() {
    let catalog = math_catalog();
    let crafting = crafting_config(1_000, 2_000, 8_000);
    let vanilla = catalog.sku("vanilla").expect("vanilla meta");
    assert_eq!(
        intrinsic_instance_value_cents_for_meta(&crafting, 10_000, vanilla, 0, Some("ruby")),
        10_000
    );
    let doppler = catalog.sku("doppler").expect("doppler meta");
    assert!(
        intrinsic_instance_value_cents_for_meta(&crafting, 10_000, doppler, 0, Some("ruby"))
            > 10_000
    );
    // Games expected-value helpers keep rejecting floatless/vanilla SKUs.
    assert!(matches!(
        expected_intrinsic_sku_value_cents(&catalog, &crafting, "vanilla", 10_000),
        Err(WorldError::InvalidGameRequest(_))
    ));
}
