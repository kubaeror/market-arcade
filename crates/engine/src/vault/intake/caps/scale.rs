use domain::content::CategoryCapConfig;

/// Committed curated catalog SKU count used as the reference for scaling
/// configured category caps in virtual/large-catalog mode.
pub(super) const CURATED_CATALOG_BASELINE_SKUS: u64 = 4_108;

/// Curated per-category SKU counts. In virtual mode the configured caps were
/// sized for the curated catalog; each category's effective cap scales with
/// its SKU count relative to this reference. Categories not present in the
/// curated catalog (e.g. `equipment`) fall back to the whole-catalog ratio.
pub(super) const CURATED_CATEGORY_BASELINE_SKUS: &[(&str, u64)] = &[
    ("knives", 160),
    ("gloves", 80),
    ("rifles", 1_284),
    ("pistols", 1_046),
    ("smgs", 765),
    ("heavy", 522),
    ("stickers", 82),
    ("cases_capsules", 29),
    ("keys", 19),
    ("collectibles", 8),
    ("charms", 20),
    ("agents", 16),
    ("music_kits", 20),
    ("pins", 22),
    ("patches", 18),
    ("graffiti", 17),
];

/// Active ceiling for scaled virtual-mode house-capital share caps (80% of
/// house capital). Proportional scaling of curated caps can exceed 100% for
/// high-growth categories; clamping at 10,000 bps would make the share guard
/// unreachable because `capital_share_bps` never exceeds 10,000. This ceiling
/// keeps every default full-catalog category with headroom (the highest
/// observed share is `knives` at ~6,547 bps) while still rejecting
/// concentration before full house-capital control.
pub(super) const VIRTUAL_SHARE_HOUSE_BPS_CEILING: u64 = 8_000;

/// Saturating rational scaling for non-negative `u64` caps.
pub(super) fn scale_u64_ratio(value: u64, numerator: u64, denominator: u64) -> u64 {
    if value == 0 || numerator == 0 {
        return 0;
    }
    let scaled =
        u128::from(value).saturating_mul(u128::from(numerator)) / u128::from(denominator.max(1));
    u64::try_from(scaled).unwrap_or(u64::MAX)
}

/// Saturating rational scaling for `i64` FVM caps; non-positive caps are kept.
pub(super) fn scale_i64_ratio(value: i64, numerator: u64, denominator: u64) -> i64 {
    if value <= 0 {
        return value;
    }
    if numerator == 0 {
        return 0;
    }
    let scaled =
        i128::from(value).saturating_mul(i128::from(numerator)) / i128::from(denominator.max(1));
    i64::try_from(scaled).unwrap_or(i64::MAX)
}

/// Scales a configured category cap proportionally to catalog SKU count and
/// reference price level in virtual/large-catalog mode.
///
/// The curated catalog's configured caps (sized for 4,108 SKUs and curated
/// heuristic seed prices) are kept unchanged outside virtual mode. In virtual
/// mode:
/// - unit caps multiply by `category_skus / baseline_category_skus`;
/// - FVM caps multiply by the same SKU ratio and by the category reference
///   price scale `reference_scale_bps / 10,000` (at least 10,000 bps, so a
///   lower live reference never tightens the configured cap). This keeps the
///   configured headroom when an offline `PriceBook` replaces heuristic seed
///   prices with higher live medians;
/// - house-capital share caps multiply by the SKU ratio, clamped to
///   [`VIRTUAL_SHARE_HOUSE_BPS_CEILING`] (80%) so the guard stays active;
///   explicitly relaxed caps above 10,000 bps stay relaxed;
/// - unknown categories scale by `total_skus / 4,108`.
///
/// All arithmetic saturates so extreme configured values cannot overflow.
pub(super) fn effective_virtual_category_cap(
    configured: &CategoryCapConfig,
    category: &str,
    category_skus: u64,
    total_skus: u64,
    reference_scale_bps: u64,
) -> CategoryCapConfig {
    let (numerator, denominator) = CURATED_CATEGORY_BASELINE_SKUS
        .iter()
        .find_map(|(id, baseline)| {
            (*id == category && *baseline > 0).then_some((category_skus, *baseline))
        })
        .unwrap_or((total_skus, CURATED_CATALOG_BASELINE_SKUS));
    let max_share_house_bps = if configured.max_share_house_bps > 10_000 {
        configured.max_share_house_bps
    } else {
        scale_u64_ratio(configured.max_share_house_bps, numerator, denominator)
            .min(VIRTUAL_SHARE_HOUSE_BPS_CEILING)
    };
    let price_scaled_fvm = scale_i64_ratio(configured.max_fvm_cents, numerator, denominator);
    CategoryCapConfig {
        max_units: scale_u64_ratio(configured.max_units, numerator, denominator),
        max_fvm_cents: scale_i64_ratio(price_scaled_fvm, reference_scale_bps.max(10_000), 10_000),
        max_share_house_bps,
    }
}

/// Ratio (bps) between the current reference stock FVM and the catalog
/// heuristic stock FVM for one category. Clamped below at 10,000 bps so
/// price scaling only preserves or increases virtual FVM headroom.
pub(super) fn reference_price_scale_bps(reference_fvm_cents: i64, heuristic_fvm_cents: i64) -> u64 {
    if reference_fvm_cents <= 0 || heuristic_fvm_cents <= 0 {
        return 10_000;
    }
    let ratio =
        i128::from(reference_fvm_cents).saturating_mul(10_000) / i128::from(heuristic_fvm_cents);
    u64::try_from(ratio.max(10_000)).unwrap_or(u64::MAX)
}
