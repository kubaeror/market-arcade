use std::collections::BTreeMap;

use super::{
    CURATED_CATALOG_BASELINE_SKUS, CURATED_CATEGORY_BASELINE_SKUS, VIRTUAL_SHARE_HOUSE_BPS_CEILING,
    effective_virtual_category_cap, reference_price_scale_bps, scale_i64_ratio, scale_u64_ratio,
};
use domain::content::CategoryCapConfig;

#[test]
fn curated_category_baseline_counts_match_curated_catalog() {
    let sum: u64 = CURATED_CATEGORY_BASELINE_SKUS
        .iter()
        .map(|(_, count)| *count)
        .sum();
    assert_eq!(sum, CURATED_CATALOG_BASELINE_SKUS);
    let path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../testdata/curated/catalog.json");
    let text = std::fs::read_to_string(&path).expect("read curated catalog fixture");
    let catalog = domain::catalog::parse_catalog(&text).expect("curated catalog parses");
    let mut counts: BTreeMap<String, u64> = BTreeMap::new();
    for sku in &catalog.skus {
        *counts.entry(sku.category.clone()).or_insert(0) += 1;
    }
    assert_eq!(
        u64::try_from(catalog.skus.len()).expect("catalog SKU count"),
        CURATED_CATALOG_BASELINE_SKUS
    );
    assert_eq!(counts.len(), CURATED_CATEGORY_BASELINE_SKUS.len());
    for (category, baseline) in CURATED_CATEGORY_BASELINE_SKUS {
        assert_eq!(
            counts.get(*category).copied().unwrap_or(0),
            *baseline,
            "curated baseline count for category {category}"
        );
    }
}

#[test]
fn virtual_cap_scaling_tracks_catalog_and_category_growth() {
    let configured = CategoryCapConfig {
        max_units: 4_000,
        max_fvm_cents: 3_000_000,
        max_share_house_bps: 600,
    };
    // At curated size (82 sticker SKUs) caps are unchanged.
    let baseline = effective_virtual_category_cap(&configured, "stickers", 82, 4_108, 10_000);
    assert_eq!(baseline, configured);
    // Large catalog (11,927 sticker SKUs) scales by 11927/82 and clamps
    // share to the active virtual ceiling (below 100%); FVM scales with
    // the same ratio.
    let large = effective_virtual_category_cap(&configured, "stickers", 11_927, 38_330, 10_000);
    assert_eq!(large.max_units, 4_000 * 11_927 / 82);
    assert_eq!(large.max_fvm_cents, 3_000_000 * 11_927 / 82);
    assert_eq!(large.max_share_house_bps, VIRTUAL_SHARE_HOUSE_BPS_CEILING);
    // Small catalog scales down proportionally.
    let small = effective_virtual_category_cap(&configured, "stickers", 41, 2_054, 10_000);
    assert_eq!(small.max_units, 2_000);
    assert_eq!(small.max_fvm_cents, 1_500_000);
    assert_eq!(small.max_share_house_bps, 300);
    // Unknown categories use the whole-catalog ratio.
    let unknown = effective_virtual_category_cap(&configured, "equipment", 80, 38_330, 10_000);
    assert_eq!(unknown.max_units, 4_000 * 38_330 / 4_108);
    assert_eq!(unknown.max_share_house_bps, 600 * 38_330 / 4_108);
    // Higher reference price level (e.g. live PriceBook medians) scales
    // the FVM cap without loosening unit/share guards; lower references
    // never tighten below the count-scaled cap.
    let priced = effective_virtual_category_cap(&configured, "stickers", 11_927, 38_330, 63_700);
    assert_eq!(priced.max_units, large.max_units);
    assert_eq!(priced.max_fvm_cents, large.max_fvm_cents * 63_700 / 10_000);
    assert_eq!(priced.max_share_house_bps, large.max_share_house_bps);
    let lowered = effective_virtual_category_cap(&configured, "stickers", 11_927, 38_330, 5_000);
    assert_eq!(lowered.max_fvm_cents, large.max_fvm_cents);
    assert_eq!(reference_price_scale_bps(63_700, 10_000), 63_700);
    assert_eq!(reference_price_scale_bps(5_000, 10_000), 10_000);
    assert_eq!(reference_price_scale_bps(0, 10_000), 10_000);
    // Explicitly relaxed share caps stay relaxed.
    let relaxed = effective_virtual_category_cap(
        &CategoryCapConfig {
            max_units: 4_000,
            max_fvm_cents: 3_000_000,
            max_share_house_bps: 20_000,
        },
        "stickers",
        11_927,
        38_330,
        10_000,
    );
    assert_eq!(relaxed.max_share_house_bps, 20_000);
}

#[test]
fn sticker_category_caps_scale_with_recalibrated_stock_and_activate_share_guard() {
    let configured = CategoryCapConfig {
        max_units: 5_000,
        max_fvm_cents: 800_000,
        max_share_house_bps: 4_000,
    };
    let scaled = effective_virtual_category_cap(&configured, "stickers", 11_927, 38_330, 10_000);
    assert_eq!(scaled.max_units, 5_000 * 11_927 / 82);
    assert_eq!(scaled.max_units, 727_256);
    assert_eq!(scaled.max_fvm_cents, 800_000 * 11_927 / 82);
    assert_eq!(scaled.max_fvm_cents, 116_360_975);
    assert_eq!(
        scaled.max_share_house_bps, VIRTUAL_SHARE_HOUSE_BPS_CEILING,
        "recalibrated sticker share cap scales to the active 80% ceiling instead of staying relaxed"
    );
    let priced = effective_virtual_category_cap(&configured, "stickers", 11_927, 38_330, 19_293);
    assert_eq!(priced.max_units, scaled.max_units);
    assert_eq!(priced.max_fvm_cents, scaled.max_fvm_cents * 19_293 / 10_000);
    assert_eq!(priced.max_share_house_bps, VIRTUAL_SHARE_HOUSE_BPS_CEILING);
}

#[test]
fn virtual_cap_scaling_saturates_without_overflow() {
    let configured = CategoryCapConfig {
        max_units: u64::MAX,
        max_fvm_cents: i64::MAX,
        max_share_house_bps: 10_000,
    };
    let scaled =
        effective_virtual_category_cap(&configured, "stickers", u64::MAX, u64::MAX, 10_000);
    assert_eq!(scaled.max_units, u64::MAX);
    assert_eq!(scaled.max_fvm_cents, i64::MAX);
    assert_eq!(scaled.max_share_house_bps, VIRTUAL_SHARE_HOUSE_BPS_CEILING);
    // Zero / negative configured caps stay non-positive for callers to clamp.
    let zero = effective_virtual_category_cap(
        &CategoryCapConfig {
            max_units: 0,
            max_fvm_cents: -5,
            max_share_house_bps: 0,
        },
        "stickers",
        123,
        6_000,
        10_000,
    );
    assert_eq!(zero.max_units, 0);
    assert_eq!(zero.max_fvm_cents, -5);
    assert_eq!(zero.max_share_house_bps, 0);
    // Positive configured caps scale to zero when the category has no SKUs.
    let positive = CategoryCapConfig {
        max_units: 4_000,
        max_fvm_cents: 3_000_000,
        max_share_house_bps: 600,
    };
    let empty = effective_virtual_category_cap(&positive, "stickers", 0, 4_108, 10_000);
    assert_eq!(empty.max_units, 0);
    assert_eq!(empty.max_fvm_cents, 0);
    assert_eq!(empty.max_share_house_bps, 0);
    assert_eq!(scale_u64_ratio(4_000, 0, 82), 0);
    assert_eq!(scale_i64_ratio(3_000_000, 0, 82), 0);
}

fn legacy_adjust_virtual_touched_sku(
    rules: &crate::world::WorldRules,
    base: &super::VaultVirtualSkuBaseline,
    stock: u64,
    market_fvm: Option<i64>,
    intake_state_override: Option<crate::vault::state::IntakeState>,
    entry: &mut super::CapAcc,
    stock_fvm_total: &mut i64,
) {
    let base_stock = base.base_stock;
    let base_stock_i64 = i64::try_from(base_stock).unwrap_or(i64::MAX);
    let base_fvm = base.base_fvm_cents;
    let stock_i64 = i64::try_from(stock).unwrap_or(i64::MAX);
    let unit_fvm = market_fvm.unwrap_or(base.seed_price_cents);
    let fvm = stock_i64.saturating_mul(unit_fvm);
    let intake_state = intake_state_override.unwrap_or_else(|| {
        super::intake_state_for_target(&rules.vault, base.target_units_micro, stock)
    });
    let heuristic_unit = base.heuristic_unit_cents;
    let reference_unit = base.reference_unit_cents;
    entry.identified = entry.identified.saturating_sub(1);
    entry.remove_state(base.state);
    entry.units = entry.units.saturating_sub(base_stock);
    entry.fvm_cents = entry.fvm_cents.saturating_sub(base_fvm);
    entry.heuristic_fvm_cents = entry
        .heuristic_fvm_cents
        .saturating_sub(base_stock_i64.saturating_mul(heuristic_unit));
    entry.reference_fvm_cents = entry
        .reference_fvm_cents
        .saturating_sub(base_stock_i64.saturating_mul(reference_unit));
    entry.identified = entry.identified.saturating_add(1);
    entry.add_state(intake_state);
    entry.units = entry.units.saturating_add(stock);
    entry.fvm_cents = entry.fvm_cents.saturating_add(fvm);
    entry.heuristic_fvm_cents = entry
        .heuristic_fvm_cents
        .saturating_add(stock_i64.saturating_mul(heuristic_unit));
    entry.reference_fvm_cents = entry
        .reference_fvm_cents
        .saturating_add(stock_i64.saturating_mul(reference_unit));
    *stock_fvm_total = stock_fvm_total.saturating_sub(base_fvm).saturating_add(fvm);
}

#[test]
#[allow(clippy::too_many_lines)]
fn adjusted_virtual_touched_sku_matches_legacy_and_preserves_noops() {
    let (catalog, content) = crate::test_support::load_curated_catalog_and_content();
    let world = crate::world::initialize_new_world(
        &catalog,
        &content,
        &content.config,
        730,
        1_700_006_400_000,
    )
    .expect("world");
    let rules = &world.rules;
    let state = super::intake_state_for_target(&rules.vault, 10_000_000, 13);
    let base = super::VaultVirtualSkuBaseline {
        sku: "test-sku".to_string(),
        state,
        base_stock: 13,
        seed_price_cents: 100,
        seed_liquidity_tier: "high".to_string(),
        supply_tier: None,
        has_seed: true,
        target_units_micro: 10_000_000,
        category: "rifles".to_string(),
        collection: None,
        tradable: true,
        anchor_cents: 100,
        collar_min_cents: 35,
        collar_max_cents: 250,
        untouched_sale_bps: 10_000,
        heuristic_unit_cents: 90,
        reference_unit_cents: 110,
        base_fvm_cents: 1_300,
    };
    let initial = super::CapAcc {
        skus: 1,
        identified: 1,
        open: u64::from(state == crate::vault::IntakeState::Open),
        full: u64::from(state == crate::vault::IntakeState::Full),
        limited: u64::from(state == crate::vault::IntakeState::Limited),
        reopening: u64::from(state == crate::vault::IntakeState::Reopening),
        units: base.base_stock,
        fvm_cents: base.base_fvm_cents,
        reference_fvm_cents: i64::try_from(base.base_stock)
            .unwrap_or(i64::MAX)
            .saturating_mul(base.reference_unit_cents),
        heuristic_fvm_cents: i64::try_from(base.base_stock)
            .unwrap_or(i64::MAX)
            .saturating_mul(base.heuristic_unit_cents),
    };
    let cases = [
        (13u64, None, None),
        (13, Some(120), Some(crate::vault::IntakeState::Full)),
        (20, Some(90), None),
        (5, None, Some(crate::vault::IntakeState::Open)),
    ];
    for (stock, market_fvm, override_state) in cases {
        let mut optimized = initial;
        let mut optimized_total = base.base_fvm_cents;
        super::adjust_virtual_touched_sku(
            rules,
            &base,
            stock,
            market_fvm,
            override_state,
            &mut optimized,
            &mut optimized_total,
        );
        let mut legacy = initial;
        let mut legacy_total = base.base_fvm_cents;
        legacy_adjust_virtual_touched_sku(
            rules,
            &base,
            stock,
            market_fvm,
            override_state,
            &mut legacy,
            &mut legacy_total,
        );
        assert_eq!(
            (
                optimized.skus,
                optimized.identified,
                optimized.open,
                optimized.full,
                optimized.limited,
                optimized.reopening,
                optimized.units,
                optimized.fvm_cents,
                optimized.reference_fvm_cents,
                optimized.heuristic_fvm_cents,
            ),
            (
                legacy.skus,
                legacy.identified,
                legacy.open,
                legacy.full,
                legacy.limited,
                legacy.reopening,
                legacy.units,
                legacy.fvm_cents,
                legacy.reference_fvm_cents,
                legacy.heuristic_fvm_cents,
            ),
            "stock={stock} market_fvm={market_fvm:?} override={override_state:?}"
        );
        assert_eq!(optimized_total, legacy_total);
    }
}
