//! Shared constants, catalog fixtures and valuation helpers for games value tests.

use domain::content::{CraftingConfig, UniquePricingConfig};
use domain::enums::Difficulty;
use engine::catalog_index::{BaseMeta, CatalogIndex, SkuMeta};
use engine::vault::floats::{FloatTailWeights, resolve_float_bounds};
use engine::vault::unique::float_premium_bps;
use engine::world::World;

use crate::common;

pub(super) const T0: i64 = 1_700_006_400_000;
pub(super) const STICKER_SKU: &str = "sticker-34_stack";
pub(super) const CASE_SKU: &str = "crate-4669_stack";
pub(super) const KEY_SKU: &str = "key-1385_stack";
pub(super) const CURATED_UNIQUE: &str = "skin-24736fc09703_fn_normal";

pub(super) fn crafting_config(float: u64, pattern: u64, total: u64) -> CraftingConfig {
    CraftingConfig {
        unique_pricing: UniquePricingConfig {
            float_premium_max_bps: float,
            pattern_premium_max_bps: pattern,
            total_premium_cap_bps: total,
        },
        ..CraftingConfig::default()
    }
}

pub(super) fn gcd(mut a: i128, mut b: i128) -> i128 {
    a = a.abs();
    b = b.abs();
    while b != 0 {
        let r = a % b;
        a = b;
        b = r;
    }
    a.max(1)
}

pub(super) fn add_fraction(acc_num: &mut i128, acc_den: &mut i128, num: i128, den: i128) {
    let g = gcd(den.abs(), acc_den.abs());
    let new_num = *acc_num * (den / g) + num * (*acc_den / g);
    let new_den = *acc_den * (den / g);
    let reduce = gcd(new_num, new_den);
    *acc_num = new_num / reduce;
    *acc_den = new_den / reduce;
}

pub(super) fn assert_rational(actual: (i128, i128), expected_num: i128, expected_den: i128) {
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
pub(super) fn brute_expected_float_bps(meta: &SkuMeta, crafting: &CraftingConfig) -> (i128, i128) {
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

pub(super) fn expected_value_from_parts(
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
pub(super) fn insert_catalog_sku(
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
pub(super) fn add_unique_to_world(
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

pub(super) fn math_catalog() -> CatalogIndex {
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

pub(super) fn setup_world() -> (World, String) {
    let (mut world, _) = common::market_world(T0);
    let profile = world
        .create_profile("Games Value", Difficulty::Standard, None, T0)
        .expect("profile")
        .id;
    (world, profile)
}
