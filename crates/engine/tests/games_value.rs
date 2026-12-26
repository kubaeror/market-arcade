//! Shared intrinsic game valuation and exact-SKU prize minting.
//!
//! The expected-value helpers are closed-form integer rationals over the real
//! engine float distribution (`FloatTailWeights::DEFAULT`) and `pattern_for`
//! rules. The empirical sample test documents the known approximations:
//! unique collision rerolls bias individual samples away from the independent
//! per-draw distribution by a negligible amount, and pattern seeds are drawn
//! from `u32` so modulo buckets carry standard modulo bias.

#![allow(clippy::too_many_lines)]

mod common;

use std::collections::BTreeSet;

use domain::content::{CraftingConfig, UniquePricingConfig};
use domain::enums::Difficulty;
use domain::pricebook::{
    APP_ID, Availability, CURRENCY, GAME, PRICE_UNIT, PRICEBOOK_VERSION, PriceBook,
    PriceBookCoverage, PriceBookEntry, PriceBookSource, SCHEMA_VERSION, SourceEndpoint,
};
use domain::rng::StreamRng;
use engine::WorldError;
use engine::catalog_index::{BaseMeta, CatalogIndex, SkuMeta};
use engine::games::{
    OutcomeKind, RolledPrizeAttrs, UniqueCollisionSet, expected_float_premium_bps_exact,
    expected_intrinsic_sku_value_cents, expected_pattern_premium_bps_exact,
    intrinsic_instance_value_cents, intrinsic_instance_value_cents_for_meta, is_games_eligible_sku,
    mint_exact_sku_prize, mint_exact_sku_prize_prepared, roll_exact_sku_prize_attrs,
    usable_pricebook_reference_cents, world_expected_sku_value_cents,
    world_intrinsic_instance_value_cents, world_usable_reference_price_cents,
};
use engine::inventory::{AppliedSticker, AutoFileConditions, AutoFileRuleInput};
use engine::items::provenance::{Certificate, CertificateTier, InstanceProvenance};
use engine::mib::MibSignal;
use engine::vault::floats::{FloatTailWeights, resolve_float_bounds};
use engine::vault::unique::{
    apply_premium, float_premium_bps, pattern_for, pattern_for_catalog, pattern_premium_bps,
};
use engine::world::World;

const T0: i64 = 1_700_006_400_000;
const STICKER_SKU: &str = "sticker-34_stack";
const CASE_SKU: &str = "crate-4669_stack";
const KEY_SKU: &str = "key-1385_stack";
const CURATED_UNIQUE: &str = "skin-24736fc09703_fn_normal";

type SampleSku = (
    &'static str,
    &'static str,
    &'static str,
    Option<&'static str>,
    Option<i64>,
    Option<i64>,
    Option<&'static str>,
);

fn crafting_config(float: u64, pattern: u64, total: u64) -> CraftingConfig {
    CraftingConfig {
        unique_pricing: UniquePricingConfig {
            float_premium_max_bps: float,
            pattern_premium_max_bps: pattern,
            total_premium_cap_bps: total,
        },
        ..CraftingConfig::default()
    }
}

fn gcd(mut a: i128, mut b: i128) -> i128 {
    a = a.abs();
    b = b.abs();
    while b != 0 {
        let r = a % b;
        a = b;
        b = r;
    }
    a.max(1)
}

fn add_fraction(acc_num: &mut i128, acc_den: &mut i128, num: i128, den: i128) {
    let g = gcd(den.abs(), acc_den.abs());
    let new_num = *acc_num * (den / g) + num * (*acc_den / g);
    let new_den = *acc_den * (den / g);
    let reduce = gcd(new_num, new_den);
    *acc_num = new_num / reduce;
    *acc_den = new_den / reduce;
}

fn assert_rational(actual: (i128, i128), expected_num: i128, expected_den: i128) {
    assert!(
        actual.1 > 0,
        "rational denominator must be positive: {actual:?}"
    );
    assert_eq!(
        actual.0 * expected_den,
        expected_num * actual.1,
        "expected {expected_num}/{expected_den}, got {}/{}",
        actual.0,
        actual.1
    );
}

/// Test-only brute-force reference for the closed-form float expectation: sums
/// `float_premium_bps` over every inclusive micro value in every tail band.
fn brute_expected_float_bps(meta: &SkuMeta, crafting: &CraftingConfig) -> (i128, i128) {
    let (lo, hi) = resolve_float_bounds(
        meta.min_float_micro,
        meta.max_float_micro,
        meta.wear.as_deref(),
    );
    if hi <= lo {
        return (i128::from(float_premium_bps(lo, crafting)), 1);
    }
    let weights = FloatTailWeights::DEFAULT;
    let total = i128::from(weights.total_bps());
    let span = hi - lo;
    let sum_range = |start: i64, end: i64| -> i128 {
        (start..=end)
            .map(|value| i128::from(float_premium_bps(value, crafting)))
            .sum()
    };
    let mut num = 0i128;
    let mut den = 1i128;
    // Uniform full-range band.
    let uniform_count = i128::from(hi - lo + 1);
    let uniform_sum = sum_range(lo, hi);
    add_fraction(
        &mut num,
        &mut den,
        i128::from(weights.uniform_bps) * uniform_sum,
        total * uniform_count,
    );
    // Top-slice bands use the same floor(span / denominator) width as
    // `float::draw_with_weights`.
    for (weight, divisor) in [
        (weights.top_1_pct_bps, 100i64),
        (weights.top_0_1_pct_bps, 1_000i64),
        (weights.top_0_01_pct_bps, 10_000i64),
        (weights.top_0_001_pct_bps, 100_000i64),
    ] {
        let band_hi = lo.saturating_add(span / divisor).min(hi);
        let count = i128::from(band_hi - lo + 1);
        let sum = sum_range(lo, band_hi);
        add_fraction(&mut num, &mut den, i128::from(weight) * sum, total * count);
    }
    (num, den)
}

fn expected_value_from_parts(
    reference_cents: i64,
    e_float: (i128, i128),
    e_pattern: (i128, i128),
    total_cap_bps: i64,
) -> i64 {
    let (fn_, fd) = e_float;
    let (pn, pd) = e_pattern;
    let mut num = fn_ * pd + pn * fd;
    let mut den = fd * pd;
    let cap = i128::from(total_cap_bps);
    if num > cap * den {
        num = cap;
        den = 1;
    }
    let value_num = i128::from(reference_cents) * (10_000 * den + num);
    let value_den = 10_000 * den;
    let rounded = (value_num + value_den / 2) / value_den;
    i64::try_from(rounded).expect("manual expected value fits i64")
}

#[allow(clippy::too_many_arguments)]
fn insert_catalog_sku(
    index: &mut CatalogIndex,
    sku: &str,
    base_id: &str,
    base_name: &str,
    wear: Option<&str>,
    min: Option<i64>,
    max: Option<i64>,
    phase: Option<&str>,
    stackable: bool,
    category: &str,
) {
    index.bases.insert(
        base_id.to_string(),
        BaseMeta {
            id: base_id.to_string(),
            name: base_name.to_string(),
            item_type: if stackable { "sticker" } else { "skin" }.to_string(),
            category: category.to_string(),
            rarity: "rarity_rare_weapon".to_string(),
            stackable,
            phase: phase.map(str::to_string),
            ..BaseMeta::default()
        },
    );
    index.skus.insert(
        sku.to_string(),
        SkuMeta {
            base_id: base_id.to_string(),
            category: category.to_string(),
            rarity: "rarity_rare_weapon".to_string(),
            stackable,
            kind: if stackable {
                "stackable"
            } else {
                "unique_skin_variant"
            }
            .to_string(),
            wear: wear.map(str::to_string),
            edition: (!stackable).then(|| "normal".to_string()),
            min_float_micro: min,
            max_float_micro: max,
            phase: phase.map(str::to_string),
            market_hash_name: Some(format!("{base_name} ({sku})")),
            display_name: base_name.to_string(),
            ..SkuMeta::default()
        },
    );
}

#[allow(clippy::too_many_arguments)]
fn add_unique_to_world(
    world: &mut World,
    sku: &str,
    base_id: &str,
    base_name: &str,
    wear: Option<&str>,
    min: Option<i64>,
    max: Option<i64>,
    phase: Option<&str>,
) {
    let index = std::sync::Arc::make_mut(&mut world.catalog);
    insert_catalog_sku(
        index, sku, base_id, base_name, wear, min, max, phase, false, "knives",
    );
}

fn math_catalog() -> CatalogIndex {
    let mut index = CatalogIndex::default();
    insert_catalog_sku(
        &mut index,
        "stack",
        "base_stack",
        "Sticker | Stack",
        None,
        None,
        None,
        None,
        true,
        "stickers",
    );
    insert_catalog_sku(
        &mut index,
        "ruby",
        "base_ruby",
        "★ Karambit | Doppler",
        None,
        Some(10_000),
        Some(250_000),
        Some("Ruby"),
        false,
        "knives",
    );
    insert_catalog_sku(
        &mut index,
        "doppler",
        "base_doppler",
        "★ Bayonet | Doppler",
        None,
        Some(10_000),
        Some(250_000),
        None,
        false,
        "knives",
    );
    insert_catalog_sku(
        &mut index,
        "gamma",
        "base_gamma",
        "★ Bayonet | Gamma Doppler",
        None,
        Some(10_000),
        Some(250_000),
        None,
        false,
        "knives",
    );
    insert_catalog_sku(
        &mut index,
        "fade",
        "base_fade",
        "★ Bayonet | Fade",
        None,
        Some(10_000),
        Some(250_000),
        None,
        false,
        "knives",
    );
    insert_catalog_sku(
        &mut index,
        "case_hardened",
        "base_case_hardened",
        "AK-47 | Case Hardened",
        None,
        Some(10_000),
        Some(250_000),
        None,
        false,
        "rifles",
    );
    insert_catalog_sku(
        &mut index,
        "crimson",
        "base_crimson",
        "★ Bayonet | Crimson Web",
        None,
        Some(10_000),
        Some(250_000),
        None,
        false,
        "knives",
    );
    insert_catalog_sku(
        &mut index,
        "phase2",
        "base_phase2",
        "★ Bayonet | Doppler",
        None,
        Some(10_000),
        Some(250_000),
        Some("Phase 2"),
        false,
        "knives",
    );
    insert_catalog_sku(
        &mut index,
        "lore",
        "base_lore",
        "★ Bayonet | Lore",
        None,
        Some(0),
        Some(1_000_000),
        None,
        false,
        "knives",
    );
    insert_catalog_sku(
        &mut index,
        "vanilla",
        "base_vanilla",
        "★ Bayonet | Vanilla",
        Some("fn"),
        None,
        None,
        None,
        false,
        "knives",
    );
    index
}

fn setup_world() -> (World, String) {
    let (mut world, _) = common::market_world(T0);
    let profile = world
        .create_profile("Games Value", Difficulty::Standard, None, T0)
        .expect("profile")
        .id;
    (world, profile)
}

#[test]
fn intrinsic_value_excludes_stickers_and_provenance() {
    let (mut world, profile) = setup_world();
    world
        .market
        .pricebook_references
        .insert(CURATED_UNIQUE.to_string(), 25_000);
    let instance_id = world
        .mint_instance(
            &profile,
            CURATED_UNIQUE,
            42_000,
            Some("fn".to_string()),
            Some("normal".to_string()),
            1_000,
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
    let intrinsic_plain = world_intrinsic_instance_value_cents(&world, &plain);
    let display_plain = engine::vault::pricing::instance_value_cents(&world, &plain);
    assert_eq!(
        intrinsic_plain,
        intrinsic_instance_value_cents(
            &world.rules.crafting,
            25_000,
            plain.float_micro,
            plain.pattern_tier.as_deref()
        )
    );

    {
        let instance = world
            .inventory
            .instances
            .get_mut(&instance_id)
            .expect("instance exists");
        instance.stickers.push(AppliedSticker {
            slot: 0,
            sticker_sku: STICKER_SKU.to_string(),
            applied_at_ms: T0,
            cost_basis_cents: 500,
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
                premium_bps: 500,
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
    assert_eq!(decorated.float_micro, plain.float_micro);
    assert_eq!(decorated.pattern_tier, plain.pattern_tier);
    let intrinsic_decorated = world_intrinsic_instance_value_cents(&world, &decorated);
    let display_decorated = engine::vault::pricing::instance_value_cents(&world, &decorated);
    assert_eq!(
        intrinsic_plain, intrinsic_decorated,
        "intrinsic value must ignore stickers and provenance"
    );
    assert!(
        display_decorated > display_plain,
        "display instance_value_cents includes stickers/provenance: {display_decorated} vs {display_plain}"
    );
    assert_eq!(
        intrinsic_decorated,
        intrinsic_instance_value_cents(
            &world.rules.crafting,
            25_000,
            decorated.float_micro,
            decorated.pattern_tier.as_deref()
        )
    );
}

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

#[test]
fn usable_pricebook_reference_uses_live_listing_median_and_phase_version() {
    let entry = |name: &str,
                 version: Option<&str>,
                 quantity: i64,
                 availability: Availability,
                 median: Option<i64>| PriceBookEntry {
        market_hash_name: name.to_string(),
        version: version.map(str::to_string),
        currency: CURRENCY.to_string(),
        quantity,
        availability,
        suggested_price_cents: Some(50),
        min_price_cents: median.map(|value| value - 1),
        median_price_cents: median,
        mean_price_cents: median,
        max_price_cents: median.map(|value| value + 1),
        updated_at: "2026-12-22T00:00:00Z".to_string(),
        history: None,
    };
    let mut entries = vec![
        entry(
            "AK-47 | Redline (Field-Tested)",
            None,
            4,
            Availability::LiveListing,
            Some(1_234),
        ),
        entry(
            "AK-47 | Redline (Field-Tested)",
            Some("Ruby"),
            0,
            Availability::SuggestedOnly,
            None,
        ),
        entry(
            "AK-47 | Redline (Field-Tested)",
            Some("Sapphire"),
            3,
            Availability::LiveListing,
            Some(5_000),
        ),
        entry("Suggested Only", None, 0, Availability::SuggestedOnly, None),
        entry("Zero Median", None, 2, Availability::LiveListing, Some(0)),
        entry(
            "Zero Qty Live Flag",
            None,
            0,
            Availability::LiveListing,
            Some(100),
        ),
    ];
    entries.sort_by(|a, b| {
        (a.market_hash_name.as_str(), a.version.as_deref())
            .cmp(&(b.market_hash_name.as_str(), b.version.as_deref()))
    });
    let book = PriceBook {
        schema_version: SCHEMA_VERSION,
        pricebook_version: PRICEBOOK_VERSION.to_string(),
        game: GAME.to_string(),
        app_id: APP_ID,
        currency: CURRENCY.to_string(),
        price_unit: PRICE_UNIT.to_string(),
        fetched_at: "2026-12-22T00:00:00Z".to_string(),
        source: PriceBookSource {
            name: "Test".to_string(),
            base_url: "https://example.invalid".to_string(),
            items: SourceEndpoint {
                url: "https://example.invalid/items".to_string(),
                sha256: "a".repeat(64),
                row_count: u64::try_from(entries.len()).expect("rows"),
            },
            history: SourceEndpoint {
                url: "https://example.invalid/history".to_string(),
                sha256: "b".repeat(64),
                row_count: 0,
            },
            snapshot_sha256: "c".repeat(64),
            attribution: "Test".to_string(),
            caveats: "Test".to_string(),
        },
        coverage: PriceBookCoverage::compute(&entries),
        entries,
    };
    let meta_for = |hash: Option<&str>, phase: Option<&str>| SkuMeta {
        market_hash_name: hash.map(str::to_string),
        phase: phase.map(str::to_string),
        ..SkuMeta::default()
    };
    assert_eq!(
        usable_pricebook_reference_cents(
            &book,
            &meta_for(Some("AK-47 | Redline (Field-Tested)"), None)
        ),
        Some(1_234)
    );
    assert_eq!(
        usable_pricebook_reference_cents(
            &book,
            &meta_for(Some("AK-47 | Redline (Field-Tested)"), Some("Ruby"))
        ),
        None
    );
    assert_eq!(
        usable_pricebook_reference_cents(
            &book,
            &meta_for(Some("AK-47 | Redline (Field-Tested)"), Some("Sapphire"))
        ),
        Some(5_000)
    );
    // Unknown phases fall back to the unversioned composite key.
    assert_eq!(
        usable_pricebook_reference_cents(
            &book,
            &meta_for(Some("AK-47 | Redline (Field-Tested)"), Some("Custom"))
        ),
        Some(1_234)
    );
    assert_eq!(
        usable_pricebook_reference_cents(&book, &meta_for(Some("Suggested Only"), None)),
        None
    );
    assert_eq!(
        usable_pricebook_reference_cents(&book, &meta_for(Some("Zero Median"), None)),
        None
    );
    assert_eq!(
        usable_pricebook_reference_cents(&book, &meta_for(Some("Zero Qty Live Flag"), None)),
        None
    );
    assert_eq!(
        usable_pricebook_reference_cents(&book, &meta_for(None, None)),
        None
    );
}

#[test]
fn world_reference_helpers_fail_closed_without_seed_fallback() {
    let (mut world, profile) = setup_world();
    let sku = CURATED_UNIQUE;
    assert!(world_usable_reference_price_cents(&world, sku).is_none());
    assert!(matches!(
        world_expected_sku_value_cents(&world, sku),
        Err(WorldError::GamesUnavailable)
    ));
    world.market.pricebook_references.insert(sku.to_string(), 0);
    assert!(world_usable_reference_price_cents(&world, sku).is_none());
    world
        .market
        .pricebook_references
        .insert(sku.to_string(), -50);
    assert!(world_usable_reference_price_cents(&world, sku).is_none());
    world
        .market
        .pricebook_references
        .insert(sku.to_string(), 7_654);
    assert_eq!(world_usable_reference_price_cents(&world, sku), Some(7_654));
    assert_eq!(
        world_expected_sku_value_cents(&world, sku).expect("expected"),
        expected_intrinsic_sku_value_cents(&world.catalog, &world.rules.crafting, sku, 7_654)
            .expect("helper")
    );
    // Unknown SKU with a reference still rejects as InvalidSku.
    world
        .market
        .pricebook_references
        .insert("missing-sku".to_string(), 100);
    assert!(matches!(
        world_expected_sku_value_cents(&world, "missing-sku"),
        Err(WorldError::InvalidSku(_))
    ));
    // No usable reference for the instance returns 0 from the intrinsic fallback.
    let instance_id = world
        .mint_instance(
            &profile,
            CURATED_UNIQUE,
            123_456,
            Some("fn".to_string()),
            Some("normal".to_string()),
            100,
            "game_case",
            None,
            None,
        )
        .expect("instance");
    world.market.pricebook_references.remove(CURATED_UNIQUE);
    let instance = world
        .inventory
        .instances
        .get(&instance_id)
        .expect("instance");
    assert_eq!(world_intrinsic_instance_value_cents(&world, instance), 0);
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

#[test]
fn is_games_eligible_sku_checks_category_bounds_and_reference() {
    let (mut world, _profile) = setup_world();
    // Curated unique rifle with no reference yet is not eligible.
    assert!(!is_games_eligible_sku(&world, CURATED_UNIQUE));
    world
        .market
        .pricebook_references
        .insert(CURATED_UNIQUE.to_string(), 1_000);
    assert!(is_games_eligible_sku(&world, CURATED_UNIQUE));
    // Stackable eligible categories pass; excluded categories fail.
    world
        .market
        .pricebook_references
        .insert(STICKER_SKU.to_string(), 100);
    world
        .market
        .pricebook_references
        .insert(CASE_SKU.to_string(), 100);
    world
        .market
        .pricebook_references
        .insert(KEY_SKU.to_string(), 100);
    assert!(is_games_eligible_sku(&world, STICKER_SKU));
    assert!(!is_games_eligible_sku(&world, CASE_SKU));
    assert!(!is_games_eligible_sku(&world, KEY_SKU));
    // Vanilla/no-float unique is excluded even with a usable reference.
    add_unique_to_world(
        &mut world,
        "test_vanilla_eligible",
        "base_test_vanilla_eligible",
        "★ Test | Vanilla",
        Some("fn"),
        None,
        None,
        None,
    );
    world
        .market
        .pricebook_references
        .insert("test_vanilla_eligible".to_string(), 1_000);
    assert!(!is_games_eligible_sku(&world, "test_vanilla_eligible"));
    // Unknown SKU never eligible.
    assert!(!is_games_eligible_sku(&world, "does-not-exist"));
}

#[test]
fn pattern_for_delegates_to_catalog_helper_and_outcome_wire_strings() {
    let (world, _profile) = setup_world();
    for sku in [
        CURATED_UNIQUE,
        "skin-e9fb2b0e49e8_fn_normal",
        "skin-352633fab46b_fn_normal",
    ] {
        for seed in [0u32, 1, 9, 10, 29, 30, 39, 40, 999, 1_000, 42_424] {
            assert_eq!(
                pattern_for(&world, sku, seed),
                pattern_for_catalog(&world.catalog, sku, seed),
                "delegation mismatch for {sku} seed {seed}"
            );
        }
    }
    assert_eq!(
        serde_json::to_string(&OutcomeKind::Instance).expect("serde"),
        "\"instance\""
    );
    assert_eq!(
        serde_json::to_string(&OutcomeKind::Stack).expect("serde"),
        "\"stack\""
    );
    let outcome = engine::games::GamePrizeOutcome {
        kind: OutcomeKind::Instance,
        item_id: "inst_00000001".to_string(),
        sku: "sku".to_string(),
        estimated_value_cents: 123,
        float_micro: Some(456),
        pattern_tier: Some("ruby".to_string()),
        pattern_seed: Some(789),
        big_pull: false,
    };
    let json = serde_json::to_string(&outcome).expect("serialize");
    let back: engine::games::GamePrizeOutcome = serde_json::from_str(&json).expect("deserialize");
    assert_eq!(back, outcome);
    let attrs = RolledPrizeAttrs {
        float_micro: 1,
        pattern_seed: 2,
    };
    assert_eq!(
        serde_json::from_str::<RolledPrizeAttrs>(&serde_json::to_string(&attrs).expect("serde"))
            .expect("back"),
        attrs
    );
}
