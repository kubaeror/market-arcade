//! Deterministic float generation, weighted rare low-float tails, unique
//! attribute collision avoidance and percentile / rarity badge helpers shared
//! by seeded stock, virtual offers, container openings and other generated
//! unique instances.
//!
//! # Weighted low-float tail
//!
//! Generated unique skin floats stay mostly uniform within the SKU variant's
//! `[min_float_micro, max_float_micro]` range intersected with its wear band,
//! with an explicit authored low-float tail:
//!
//! | Draw band | Author bps | Share | Range |
//! | --- | ---: | ---: | --- |
//! | Uniform | 9 450 | 94.50% | full resolved range (baseline chance inside rare bands remains) |
//! | Top 1% | 450 | 4.50% | first 1% of range (`span / 100`) |
//! | Top 0.1% | 80 | 0.80% | first 0.1% of range (`span / 1 000`) |
//! | Top 0.01% | 15 | 0.15% | first 0.01% of range (`span / 10 000`) |
//! | Top 0.001% | 5 | 0.05% | first 0.001% of range (`span / 100 000`) |
//!
//! Total tail weight is 5.50% (550 bps). Because each tail band draws
//! uniformly inside its top slice, the aggregate expected share at or below
//! the top-1% percentile threshold is ~6.45%, top-0.1% ~1.55%, top-0.01%
//! ~0.34% and top-0.001% ~0.08%. Ultra-rare draws therefore stay scarce
//! instead of flooding seeded/virtual stock, while clean low floats remain
//! meaningfully obtainable. Weights are compile-time constants (no dynamic
//! content/config or wall-clock randomness) and a zero-total custom weight set
//! falls back to a pure uniform draw.
//!
//! Vanilla / no-float SKUs (neither min nor max authored) keep the legacy
//! uniform fallback over the resolved default range instead of receiving the
//! tail. Known floatless unique catalog SKUs are then normalized consistently
//! by every mint path via `unique::normalize_unique_attributes` to
//! `float_micro = 0`, `pattern_seed = 0`, no pattern tier/label and no
//! float/pattern premiums. Trade-up outputs keep their separate
//! normalized-average float mapping.

use domain::money::mul_div_half_up;
use domain::rng::StreamRng;
use serde::{Deserialize, Serialize};

use crate::vault::unique::wear_band;

/// Float micro-unit scale (`1.0000` float = `1_000_000` micro-units).
pub const FLOAT_MICRO_SCALE: i64 = 1_000_000;

/// Maximum normal rerolls before the bounded deterministic salt phase.
pub const FLOAT_ATTRIBUTE_REROLL_ATTEMPTS: u32 = 8;
/// Bounded deterministic salt attempts used after rerolls collide.
pub const FLOAT_ATTRIBUTE_SALT_ATTEMPTS: u32 = 16;

/// Authored weights (basis points out of 10 000) for the weighted low-float
/// tail. See the module docs for the exact distribution rationale.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct FloatTailWeights {
    /// Full-range uniform draw weight in bps.
    pub uniform_bps: u32,
    /// Top 1% low-float band draw weight in bps.
    pub top_1_pct_bps: u32,
    /// Top 0.1% low-float band draw weight in bps.
    pub top_0_1_pct_bps: u32,
    /// Top 0.01% low-float band draw weight in bps.
    pub top_0_01_pct_bps: u32,
    /// Top 0.001% low-float band draw weight in bps.
    pub top_0_001_pct_bps: u32,
}

impl FloatTailWeights {
    /// Production authored defaults (94.5% uniform + 5.5% rare low tail).
    pub const DEFAULT: Self = Self {
        uniform_bps: 9_450,
        top_1_pct_bps: 450,
        top_0_1_pct_bps: 80,
        top_0_01_pct_bps: 15,
        top_0_001_pct_bps: 5,
    };

    /// Zero-total edge weights that make the helper fall back to uniform.
    pub const ZERO: Self = Self {
        uniform_bps: 0,
        top_1_pct_bps: 0,
        top_0_1_pct_bps: 0,
        top_0_01_pct_bps: 0,
        top_0_001_pct_bps: 0,
    };

    /// Total weight across every band (fits comfortably in `u64`).
    #[must_use]
    pub const fn total_bps(self) -> u64 {
        self.uniform_bps as u64
            + self.top_1_pct_bps as u64
            + self.top_0_1_pct_bps as u64
            + self.top_0_01_pct_bps as u64
            + self.top_0_001_pct_bps as u64
    }
}

/// Resolves the effective inclusive float range for a SKU/variant range and
/// optional requested wear band, clamped to `[0, 1_000_000]`.
///
/// Mirrors the historical seeder semantics: missing min defaults to `0`,
/// missing max to `1_000_000`, and the wear band intersection is applied even
/// for optional-wear rows.
#[must_use]
pub fn resolve_float_bounds(
    min_float_micro: Option<i64>,
    max_float_micro: Option<i64>,
    wear: Option<&str>,
) -> (i64, i64) {
    let meta_min = min_float_micro.unwrap_or(0).clamp(0, FLOAT_MICRO_SCALE);
    let meta_max = max_float_micro
        .unwrap_or(FLOAT_MICRO_SCALE)
        .clamp(0, FLOAT_MICRO_SCALE);
    let (band_min, band_max) = wear_band(wear);
    let lo = meta_min.max(band_min).min(FLOAT_MICRO_SCALE);
    let hi = meta_max.min(band_max).max(lo).clamp(0, FLOAT_MICRO_SCALE);
    (lo, hi)
}

fn clamp_bounds(lo: i64, hi: i64) -> (i64, i64) {
    let lo = lo.clamp(0, FLOAT_MICRO_SCALE);
    let hi = hi.clamp(lo, FLOAT_MICRO_SCALE);
    (lo, hi)
}

/// Draws one uniform integer in `[lo, hi]` inclusive.
fn draw_uniform(rng: &mut StreamRng, lo: i64, hi: i64) -> i64 {
    let (lo, hi) = clamp_bounds(lo, hi);
    rng.range_i64(lo, hi.saturating_add(1)).clamp(lo, hi)
}

fn band_upper(lo: i64, hi: i64, denominator: i64) -> i64 {
    let span = hi.saturating_sub(lo).max(0);
    let width = i64::try_from(i128::from(span) / i128::from(denominator.max(1))).unwrap_or(0);
    lo.saturating_add(width).clamp(lo, hi)
}

fn draw_with_weights(rng: &mut StreamRng, lo: i64, hi: i64, weights: FloatTailWeights) -> i64 {
    let (lo, hi) = clamp_bounds(lo, hi);
    if hi <= lo {
        return lo;
    }
    let total = weights.total_bps();
    if total == 0 {
        return draw_uniform(rng, lo, hi);
    }
    let roll = rng.below(total);
    let uniform = u64::from(weights.uniform_bps);
    if roll < uniform {
        return draw_uniform(rng, lo, hi);
    }
    let mut cursor = roll - uniform;
    for (weight, denominator) in [
        (weights.top_1_pct_bps, 100_i64),
        (weights.top_0_1_pct_bps, 1_000_i64),
        (weights.top_0_01_pct_bps, 10_000_i64),
        (weights.top_0_001_pct_bps, 100_000_i64),
    ] {
        let weight = u64::from(weight);
        if cursor < weight {
            let band_hi = band_upper(lo, hi, denominator);
            return draw_uniform(rng, lo, band_hi);
        }
        cursor = cursor.saturating_sub(weight);
    }
    // Only reachable when a custom weight total overflowed u64 math; stay in
    // bounds with a uniform draw.
    draw_uniform(rng, lo, hi)
}

/// Draws a float in micro-units using explicit band weights, clamped to
/// `[lo, hi]`. A zero-total weight set falls back to a uniform draw.
#[must_use]
pub fn draw_float_micro_in_range(
    rng: &mut StreamRng,
    lo: i64,
    hi: i64,
    weights: FloatTailWeights,
) -> i64 {
    let (lo, hi) = clamp_bounds(lo, hi);
    if hi <= lo {
        return lo;
    }
    draw_with_weights(rng, lo, hi, weights)
}

/// Draws a deterministic weighted-tail float for a SKU/variant range and wear
/// band. Vanilla / no-float SKUs (both bounds `None`) keep a uniform draw over
/// the resolved fallback range without applying the tail.
#[must_use]
pub fn draw_float_micro(
    rng: &mut StreamRng,
    min_float_micro: Option<i64>,
    max_float_micro: Option<i64>,
    wear: Option<&str>,
) -> i64 {
    draw_float_micro_with_weights(
        rng,
        min_float_micro,
        max_float_micro,
        wear,
        FloatTailWeights::DEFAULT,
    )
}

/// [`draw_float_micro`] with explicit authored weights (tests/tuning).
#[must_use]
pub fn draw_float_micro_with_weights(
    rng: &mut StreamRng,
    min_float_micro: Option<i64>,
    max_float_micro: Option<i64>,
    wear: Option<&str>,
    weights: FloatTailWeights,
) -> i64 {
    let (lo, hi) = resolve_float_bounds(min_float_micro, max_float_micro, wear);
    if hi <= lo {
        return lo;
    }
    let has_authored_range = min_float_micro.is_some() || max_float_micro.is_some();
    if has_authored_range {
        draw_with_weights(rng, lo, hi, weights)
    } else {
        draw_uniform(rng, lo, hi)
    }
}

/// Draws a float + pattern seed pair that does not collide according to
/// `is_taken(float_micro, pattern_seed)`.
///
/// The first [`FLOAT_ATTRIBUTE_REROLL_ATTEMPTS`] attempts redraw both values
/// from the stream. If every reroll collides, a bounded deterministic salt
/// phase shifts both the in-range float and pattern seed up to
/// [`FLOAT_ATTRIBUTE_SALT_ATTEMPTS`] times. The stream/seed/sku/slot inputs
/// therefore fully determine the result and retries/restarts reproduce it.
#[must_use]
pub fn draw_unique_float_attributes(
    rng: &mut StreamRng,
    min_float_micro: Option<i64>,
    max_float_micro: Option<i64>,
    wear: Option<&str>,
    mut is_taken: impl FnMut(i64, u32) -> bool,
) -> (i64, u32) {
    draw_unique_float_attributes_with_weights(
        rng,
        min_float_micro,
        max_float_micro,
        wear,
        FloatTailWeights::DEFAULT,
        &mut is_taken,
    )
}

/// [`draw_unique_float_attributes`] with explicit band weights.
#[must_use]
pub fn draw_unique_float_attributes_with_weights(
    rng: &mut StreamRng,
    min_float_micro: Option<i64>,
    max_float_micro: Option<i64>,
    wear: Option<&str>,
    weights: FloatTailWeights,
    is_taken: &mut impl FnMut(i64, u32) -> bool,
) -> (i64, u32) {
    let (lo, hi) = resolve_float_bounds(min_float_micro, max_float_micro, wear);
    draw_unique_with_sampler(
        rng,
        lo,
        hi,
        |rng| draw_float_micro_with_weights(rng, min_float_micro, max_float_micro, wear, weights),
        is_taken,
    )
}

/// Draws a float + pattern seed pair preserving caller-specific legacy vanilla
/// fallback bounds.
///
/// When neither catalog bound is authored (`min_float_micro` and
/// `max_float_micro` are both `None`, i.e. a vanilla/no-float SKU), the draw
/// stays a pure uniform draw over `[fallback_min_micro, fallback_max_micro]`
/// with no tail weighting and no wear-band clamp, matching legacy seeder
/// behavior for those call sites. Authored-range SKUs use the normal weighted
/// tail helper with wear-band clamping.
#[must_use]
pub fn draw_unique_float_attributes_with_fallback(
    rng: &mut StreamRng,
    min_float_micro: Option<i64>,
    max_float_micro: Option<i64>,
    wear: Option<&str>,
    fallback_min_micro: i64,
    fallback_max_micro: i64,
    mut is_taken: impl FnMut(i64, u32) -> bool,
) -> (i64, u32) {
    if min_float_micro.is_some() || max_float_micro.is_some() {
        return draw_unique_float_attributes_with_weights(
            rng,
            min_float_micro,
            max_float_micro,
            wear,
            FloatTailWeights::DEFAULT,
            &mut is_taken,
        );
    }
    let (lo, hi) = clamp_bounds(fallback_min_micro, fallback_max_micro);
    draw_unique_with_sampler(rng, lo, hi, |rng| draw_uniform(rng, lo, hi), &mut is_taken)
}

fn draw_unique_with_sampler(
    rng: &mut StreamRng,
    lo: i64,
    hi: i64,
    mut sample_float: impl FnMut(&mut StreamRng) -> i64,
    is_taken: &mut impl FnMut(i64, u32) -> bool,
) -> (i64, u32) {
    let (lo, hi) = clamp_bounds(lo, hi);
    let mut last = (lo, 0u32);
    for _ in 0..FLOAT_ATTRIBUTE_REROLL_ATTEMPTS {
        let float_micro = sample_float(rng).clamp(lo, hi);
        let pattern_seed = rng.next_u32();
        if !is_taken(float_micro, pattern_seed) {
            return (float_micro, pattern_seed);
        }
        last = (float_micro, pattern_seed);
    }
    let (base_float, base_seed) = last;
    let span = hi.saturating_sub(lo);
    let width = span.saturating_add(1).max(1);
    for salt in 1..=FLOAT_ATTRIBUTE_SALT_ATTEMPTS {
        let shift = i64::from(salt);
        let offset = base_float
            .saturating_sub(lo)
            .saturating_add(shift)
            .rem_euclid(width);
        let candidate_float = lo.saturating_add(offset).clamp(lo, hi);
        let candidate_seed = base_seed.wrapping_add(salt.wrapping_mul(0x9E37_79B9));
        if !is_taken(candidate_float, candidate_seed) {
            return (candidate_float, candidate_seed);
        }
    }
    // Bounded fallback: return the last deterministic salt candidate.
    let salt = FLOAT_ATTRIBUTE_SALT_ATTEMPTS;
    let offset = base_float
        .saturating_sub(lo)
        .saturating_add(i64::from(salt))
        .rem_euclid(width);
    (
        lo.saturating_add(offset).clamp(lo, hi),
        base_seed.wrapping_add(salt.wrapping_mul(0x9E37_79B9)),
    )
}

/// Deterministic normalized float position within a variant range in bps
/// (`0..=10_000`; `0` = absolute min, `10_000` = max), rounded half-up.
/// Degenerate/inverted ranges resolve to `0`.
#[must_use]
pub fn float_percentile_bps(float_micro: i64, min_float_micro: i64, max_float_micro: i64) -> i64 {
    let ceil = FLOAT_MICRO_SCALE;
    let lo = min_float_micro.clamp(0, ceil);
    let hi = max_float_micro.clamp(lo, ceil);
    if hi <= lo {
        return 0;
    }
    let value = float_micro.clamp(lo, hi);
    let offset = value.saturating_sub(lo);
    mul_div_half_up(offset, 10_000, hi - lo)
        .unwrap_or(0)
        .clamp(0, 10_000)
}

/// Deterministic derived float rarity metadata (percentile, best tier key and
/// achievement badges).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FloatRarity {
    /// Normalized position within the variant range in bps (`0..=10_000`).
    pub percentile_bps: i64,
    /// Best rare-float tier key (`min_float`, `top_0_01_pct`, `top_0_1_pct`,
    /// `top_1_pct`, `top_5_pct`, `top_10_pct`) or `None` for ordinary floats.
    pub tier: Option<String>,
    /// Deterministic achievement badges: `min_float` when the float equals the
    /// variant minimum exactly (percentile `0`) plus the strongest threshold
    /// badge (`top_0_01_pct` ≤ 1 bp, `top_0_1_pct` ≤ 10 bps,
    /// `top_1_pct` ≤ 100 bps, `top_5_pct` ≤ 500 bps, `top_10_pct` ≤ 1 000 bps).
    pub badges: Vec<String>,
}

impl FloatRarity {
    /// Empty rarity metadata for stackables / float-less rows.
    #[must_use]
    pub fn empty() -> Self {
        Self {
            percentile_bps: 0,
            tier: None,
            badges: Vec::new(),
        }
    }
}

/// Computes rarity metadata from an already-normalized percentile. Treats
/// percentile `0` as the exact minimum (use [`float_rarity`] when raw float
/// equality is needed so half-up rounding to `0` is not mislabeled as min).
#[must_use]
pub fn float_rarity_from_percentile(percentile_bps: i64) -> FloatRarity {
    rarity_from_percentile(percentile_bps, percentile_bps <= 0)
}

fn rarity_from_percentile(percentile_bps: i64, exact_min: bool) -> FloatRarity {
    let percentile_bps = percentile_bps.clamp(0, 10_000);
    let threshold = if percentile_bps <= 1 {
        Some("top_0_01_pct")
    } else if percentile_bps <= 10 {
        Some("top_0_1_pct")
    } else if percentile_bps <= 100 {
        Some("top_1_pct")
    } else if percentile_bps <= 500 {
        Some("top_5_pct")
    } else if percentile_bps <= 1_000 {
        Some("top_10_pct")
    } else {
        None
    };
    let mut badges = Vec::new();
    if exact_min {
        badges.push("min_float".to_string());
    }
    if let Some(badge) = threshold {
        badges.push(badge.to_string());
    }
    let tier = if exact_min {
        Some("min_float".to_string())
    } else {
        threshold.map(str::to_string)
    };
    FloatRarity {
        percentile_bps,
        tier,
        badges,
    }
}

/// Computes rarity metadata from a raw float and clamped variant range.
/// `min_float` is awarded only when the clamped value equals the variant
/// minimum exactly; a non-min float that rounds to percentile `0` still gets
/// the threshold badge but not `min_float`.
#[must_use]
pub fn float_rarity(float_micro: i64, min_float_micro: i64, max_float_micro: i64) -> FloatRarity {
    let ceil = FLOAT_MICRO_SCALE;
    let lo = min_float_micro.clamp(0, ceil);
    let hi = max_float_micro.clamp(lo, ceil);
    let value = float_micro.clamp(lo, hi);
    let percentile_bps = float_percentile_bps(value, lo, hi);
    rarity_from_percentile(percentile_bps, value == lo)
}

/// Computes rarity metadata for a float using SKU/variant bounds (missing
/// bounds default to the full `[0, 1_000_000]` range). Wear-band clamping is
/// intentionally not part of the percentile denominator: the position is
/// always reported within the variant `[min, max]` range.
#[must_use]
pub fn float_rarity_for_bounds(
    float_micro: i64,
    min_float_micro: Option<i64>,
    max_float_micro: Option<i64>,
) -> FloatRarity {
    let lo = min_float_micro.unwrap_or(0).clamp(0, FLOAT_MICRO_SCALE);
    let hi = max_float_micro
        .unwrap_or(FLOAT_MICRO_SCALE)
        .clamp(lo, FLOAT_MICRO_SCALE);
    float_rarity(float_micro, lo, hi)
}

/// Checks whether another instance's generated `(sku, float, pattern_seed)`
/// key collides with a candidate. Convenience helper for pool uniqueness.
#[must_use]
pub fn attribute_key_taken(
    existing: impl Iterator<Item = (String, i64, Option<u32>)>,
    sku: &str,
    float_micro: i64,
    pattern_seed: u32,
) -> bool {
    existing
        .into_iter()
        .any(|(existing_sku, existing_float, existing_seed)| {
            existing_sku == sku
                && existing_float == float_micro
                && existing_seed == Some(pattern_seed)
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL_BOUNDS: (Option<i64>, Option<i64>, Option<&str>) = (Some(0), Some(1_000_000), None);

    #[test]
    fn bounds_clamp_to_sku_range_and_wear_band() {
        assert_eq!(
            resolve_float_bounds(Some(100_000), Some(700_000), Some("mw")),
            (100_000, 150_000)
        );
        assert_eq!(
            resolve_float_bounds(Some(100_000), Some(700_000), Some("fn")),
            (100_000, 100_000)
        );
        assert_eq!(
            resolve_float_bounds(Some(900_000), Some(200_000), Some("ft")),
            (900_000, 900_000)
        );
        assert_eq!(resolve_float_bounds(None, None, None), (0, 1_000_000));
        assert_eq!(
            resolve_float_bounds(Some(-5), Some(2_000_000), None),
            (0, 1_000_000)
        );
    }

    #[test]
    fn draws_stay_in_bounds_for_every_wear_and_range_edge() {
        let mut rng = StreamRng::derive(730, "float_bounds_test", 0);
        for (min, max, wear) in [
            (Some(0), Some(70_000), Some("fn")),
            (Some(100_000), Some(200_000), Some("mw")),
            (Some(150_000), Some(380_000), Some("ft")),
            (Some(380_000), Some(450_000), Some("ww")),
            (Some(450_000), Some(1_000_000), Some("bs")),
            (Some(900_000), Some(100_000), None),
            (Some(500_000), Some(500_000), None),
            (None, None, None),
            (Some(333_333), Some(333_334), Some("ft")),
        ] {
            let (lo, hi) = resolve_float_bounds(min, max, wear);
            for _ in 0..500 {
                let value = draw_float_micro(&mut rng, min, max, wear);
                assert!(value >= lo && value <= hi, "{value} outside {lo}..={hi}");
            }
        }
    }

    #[test]
    #[allow(clippy::similar_names)]
    fn weighted_tail_distribution_matches_authored_weights() {
        let mut rng = StreamRng::derive(20_261_224, "float_tail_distribution", 0);
        let draws = 200_000usize;
        let mut top_1 = 0usize;
        let mut top_0_1 = 0usize;
        let mut top_0_01 = 0usize;
        let mut top_0_001 = 0usize;
        let mut exact_min = 0usize;
        for _ in 0..draws {
            let value = draw_float_micro(&mut rng, Some(0), Some(1_000_000), None);
            let pct = float_percentile_bps(value, 0, 1_000_000);
            if pct <= 100 {
                top_1 += 1;
            }
            if pct <= 10 {
                top_0_1 += 1;
            }
            if pct <= 1 {
                top_0_01 += 1;
            }
            if value <= 10 {
                top_0_001 += 1;
            }
            if value == 0 {
                exact_min += 1;
            }
        }
        // Expected: ~6.45% top 1%, ~1.55% top 0.1%, ~0.34% top 0.01%,
        // ~0.08% top 0.001% (tail bands overlap lower percentile thresholds);
        // allow generous statistical tolerance (counts over 200 000 draws).
        assert!((11_000..=15_000).contains(&top_1), "top 1% count {top_1}");
        assert!(
            (2_400..=3_800).contains(&top_0_1),
            "top 0.1% count {top_0_1}"
        );
        assert!(
            (400..=1_000).contains(&top_0_01),
            "top 0.01% count {top_0_01}"
        );
        assert!(
            (80..=300).contains(&top_0_001),
            "top 0.001% count {top_0_001}"
        );
        assert!(
            exact_min < 2_000,
            "ultra-rare draws must not flood exact min: {exact_min}"
        );
        // Uniform body still covers the mid range.
        let mut middle = 0usize;
        for _ in 0..draws {
            let value = draw_float_micro(&mut rng, Some(0), Some(1_000_000), None);
            if (200_000..=800_000).contains(&value) {
                middle += 1;
            }
        }
        assert!(
            (104_000..=124_000).contains(&middle),
            "middle range share should approximate uniform 60%: {middle}"
        );
    }

    #[test]
    fn deterministic_draws_repeat_for_same_stream_and_change_with_salt() {
        let a: Vec<i64> = {
            let mut rng = StreamRng::derive(730, "fresh_virtual_determinism", 42);
            (0..64)
                .map(|_| draw_float_micro(&mut rng, Some(100_000), Some(200_000), Some("mw")))
                .collect()
        };
        let b: Vec<i64> = {
            let mut rng = StreamRng::derive(730, "fresh_virtual_determinism", 42);
            (0..64)
                .map(|_| draw_float_micro(&mut rng, Some(100_000), Some(200_000), Some("mw")))
                .collect()
        };
        let c: Vec<i64> = {
            let mut rng = StreamRng::derive(731, "fresh_virtual_determinism", 42);
            (0..64)
                .map(|_| draw_float_micro(&mut rng, Some(100_000), Some(200_000), Some("mw")))
                .collect()
        };
        assert_eq!(a, b);
        assert_ne!(a, c);
    }

    #[test]
    fn zero_weights_and_tail_only_weights_fall_back_predictably() {
        let (min, max, wear) = ALL_BOUNDS;
        let mut zero_a = StreamRng::derive(1, "zero_weights", 0);
        let mut uniform = StreamRng::derive(1, "zero_weights", 0);
        for _ in 0..100 {
            assert_eq!(
                draw_float_micro_with_weights(&mut zero_a, min, max, wear, FloatTailWeights::ZERO),
                uniform.range_i64(0, 1_000_001)
            );
            let mut fresh_a = StreamRng::derive(1, "zero_weights", 0);
            let mut fresh_b = StreamRng::derive(1, "zero_weights", 0);
            assert_eq!(
                draw_float_micro_with_weights(&mut fresh_a, min, max, wear, FloatTailWeights::ZERO),
                draw_float_micro_with_weights(&mut fresh_b, min, max, wear, FloatTailWeights::ZERO)
            );
        }
        // Tail-only weights never leave the top 1% band; uniform weight zero
        // is a valid configured edge.
        let tail_only = FloatTailWeights {
            uniform_bps: 0,
            top_1_pct_bps: 10_000,
            top_0_1_pct_bps: 0,
            top_0_01_pct_bps: 0,
            top_0_001_pct_bps: 0,
        };
        let mut rng = StreamRng::derive(9, "tail_only", 0);
        for _ in 0..1_000 {
            let value =
                draw_float_micro_with_weights(&mut rng, Some(0), Some(1_000_000), None, tail_only);
            assert!(value <= 10_000, "tail-only value {value}");
        }
    }

    #[test]
    fn vanilla_no_float_sku_keeps_uniform_fallback_without_tail() {
        // Both bounds None -> legacy uniform full range; no rare-tail skew.
        let mut rng = StreamRng::derive(77, "vanilla_uniform", 0);
        let mut low = 0usize;
        let draws = 20_000usize;
        for _ in 0..draws {
            let value = draw_float_micro(&mut rng, None, None, None);
            assert!((0..=1_000_000).contains(&value));
            if value <= 10_000 {
                low += 1;
            }
        }
        // ~1% in low 1% band => 160..240 of 20 000 draws.
        assert!(
            (160..=240).contains(&low),
            "vanilla fallback should be ~1% in low 1% band, got {low}"
        );
    }

    #[test]
    fn unique_attributes_reroll_and_salt_deterministically() {
        use std::collections::BTreeSet;

        let min = Some(100_000);
        let max = Some(200_000);
        let wear = Some("mw");
        // Simulate the expected first four draws from the stream.
        let mut expected_rng = StreamRng::derive(5, "unique_reroll", 0);
        let mut expected = Vec::new();
        for _ in 0..4 {
            let float = draw_float_micro(&mut expected_rng, min, max, wear);
            let seed = expected_rng.next_u32();
            expected.push((float, seed));
        }
        let mut rng = StreamRng::derive(5, "unique_reroll", 0);
        let mut calls = 0usize;
        let result = draw_unique_float_attributes(&mut rng, min, max, wear, |f, s| {
            let index = calls;
            calls += 1;
            assert_eq!((f, s), expected[index], "redraw sequence follows stream");
            index < 3
        });
        assert_eq!(calls, 4, "three collisions then accepted fourth draw");
        assert_eq!(result, expected[3]);
        assert!(result.0 >= 100_000 && result.0 <= 150_000);

        // Closure rejects every reroll; bounded salt returns a deterministic
        // candidate outside the rejected reroll set and inside bounds.
        let mut rejected = BTreeSet::new();
        let mut probe = StreamRng::derive(6, "unique_salt", 0);
        for _ in 0..FLOAT_ATTRIBUTE_REROLL_ATTEMPTS {
            let float = draw_float_micro(&mut probe, min, max, wear);
            let seed = probe.next_u32();
            rejected.insert((float, seed));
        }
        let salted = {
            let mut rng = StreamRng::derive(6, "unique_salt", 0);
            draw_unique_float_attributes(&mut rng, min, max, wear, |f, s| {
                rejected.contains(&(f, s))
            })
        };
        assert!(!rejected.contains(&salted));
        assert!(
            salted.0 >= 100_000 && salted.0 <= 150_000,
            "salted float stays in bounds"
        );
        let salted_again = {
            let mut rng = StreamRng::derive(6, "unique_salt", 0);
            draw_unique_float_attributes(&mut rng, min, max, wear, |f, s| {
                rejected.contains(&(f, s))
            })
        };
        assert_eq!(salted, salted_again);
    }

    #[test]
    fn percentile_and_badges_hit_threshold_boundaries() {
        assert_eq!(float_percentile_bps(0, 0, 1_000_000), 0);
        assert_eq!(float_percentile_bps(1_000_000, 0, 1_000_000), 10_000);
        assert_eq!(float_percentile_bps(500_000, 0, 1_000_000), 5_000);
        // Half-up: 0.005% -> 1 bp, 0.015% -> 2 bps.
        assert_eq!(float_percentile_bps(50, 0, 1_000_000), 1);
        assert_eq!(float_percentile_bps(150, 0, 1_000_000), 2);
        // Offset range min/max and inverted / degenerate ranges.
        assert_eq!(float_percentile_bps(150_000, 100_000, 200_000), 5_000);
        assert_eq!(float_percentile_bps(999_000, 100_000, 200_000), 10_000);
        assert_eq!(float_percentile_bps(0, 100_000, 200_000), 0);
        assert_eq!(float_percentile_bps(100_000, 100_000, 100_000), 0);
        assert_eq!(float_percentile_bps(50_000, 200_000, 100_000), 0);

        for (pct, tier, badges) in [
            (0, Some("min_float"), vec!["min_float", "top_0_01_pct"]),
            (1, Some("top_0_01_pct"), vec!["top_0_01_pct"]),
            (2, Some("top_0_1_pct"), vec!["top_0_1_pct"]),
            (10, Some("top_0_1_pct"), vec!["top_0_1_pct"]),
            (11, Some("top_1_pct"), vec!["top_1_pct"]),
            (100, Some("top_1_pct"), vec!["top_1_pct"]),
            (101, Some("top_5_pct"), vec!["top_5_pct"]),
            (500, Some("top_5_pct"), vec!["top_5_pct"]),
            (501, Some("top_10_pct"), vec!["top_10_pct"]),
            (1_000, Some("top_10_pct"), vec!["top_10_pct"]),
            (1_001, None, vec![]),
            (10_000, None, vec![]),
        ] {
            let rarity = float_rarity_from_percentile(pct);
            assert_eq!(rarity.percentile_bps, pct);
            assert_eq!(rarity.tier.as_deref(), tier, "pct {pct}");
            assert_eq!(rarity.badges, badges, "pct {pct}");
        }
        let clamped = float_rarity_from_percentile(20_000);
        assert_eq!(clamped.percentile_bps, 10_000);
        assert_eq!(clamped.tier, None);

        // Thresholds are inclusive at exact half-up boundaries over a range.
        let min_pct = float_rarity(100 + 1_000, 100, 100 + 1_000_000);
        assert_eq!(min_pct.percentile_bps, 10);
        assert_eq!(min_pct.tier.as_deref(), Some("top_0_1_pct"));
        // Exact min is required for min_float; non-min values that round to
        // percentile 0 get only the top_0_01_pct threshold badge.
        let exact_min = float_rarity(100_000, 100_000, 200_000);
        assert_eq!(exact_min.percentile_bps, 0);
        assert_eq!(exact_min.tier.as_deref(), Some("min_float"));
        assert_eq!(exact_min.badges, vec!["min_float", "top_0_01_pct"]);
        let rounded_zero = float_rarity(100_001, 100_000, 200_000);
        assert_eq!(rounded_zero.percentile_bps, 0);
        assert_eq!(rounded_zero.tier.as_deref(), Some("top_0_01_pct"));
        assert_eq!(rounded_zero.badges, vec!["top_0_01_pct"]);
        let max_exact = float_rarity(200_000, 100_000, 200_000);
        assert_eq!(max_exact.percentile_bps, 10_000);
        assert_eq!(max_exact.tier, None);
        assert!(max_exact.badges.is_empty());
    }

    #[test]
    fn fallback_helper_keeps_vanilla_uniform_and_authored_tail() {
        // Vanilla (both bounds None) stays uniform in the caller fallback
        // range without receiving the weighted low tail: 5% of [50k,250k]
        // lies in [50k,60k], ~1 000 of 20 000 draws (tail bug ~2 000).
        let draws = 20_000usize;
        let mut rng = StreamRng::derive(20_261_224, "fallback_vanilla", 0);
        let mut low = 0usize;
        for _ in 0..draws {
            let (value, _) = draw_unique_float_attributes_with_fallback(
                &mut rng,
                None,
                None,
                None,
                50_000,
                250_000,
                |_, _| false,
            );
            assert!((50_000..=250_000).contains(&value), "vanilla {value}");
            if value <= 60_000 {
                low += 1;
            }
        }
        assert!(
            (850..=1_150).contains(&low),
            "vanilla fallback low-band count must be ~1000 (uniform), got {low}"
        );

        // Legacy fixed fallback range for boom/dev-seed vanilla paths.
        let mut fixed_rng = StreamRng::derive(11, "fallback_fixed", 0);
        let fixed: Vec<(i64, u32)> = (0..8)
            .map(|_| {
                draw_unique_float_attributes_with_fallback(
                    &mut fixed_rng,
                    None,
                    None,
                    None,
                    100_000,
                    100_000,
                    |_, _| false,
                )
            })
            .collect();
        assert!(fixed.iter().all(|(value, _)| *value == 100_000));
        let mut fixed_rng_replay = StreamRng::derive(11, "fallback_fixed", 0);
        let fixed_replay: Vec<(i64, u32)> = (0..8)
            .map(|_| {
                draw_unique_float_attributes_with_fallback(
                    &mut fixed_rng_replay,
                    None,
                    None,
                    None,
                    100_000,
                    100_000,
                    |_, _| false,
                )
            })
            .collect();
        assert_eq!(fixed, fixed_replay);

        // Authored ranges still take the normal weighted tail path.
        let mut fallback_rng = StreamRng::derive(12, "fallback_authored", 0);
        let mut direct_rng = StreamRng::derive(12, "fallback_authored", 0);
        for _ in 0..32 {
            let fallback = draw_unique_float_attributes_with_fallback(
                &mut fallback_rng,
                Some(0),
                Some(1_000_000),
                None,
                50_000,
                250_000,
                |_, _| false,
            );
            let direct = draw_unique_float_attributes(
                &mut direct_rng,
                Some(0),
                Some(1_000_000),
                None,
                |_, _| false,
            );
            assert_eq!(fallback, direct);
        }
    }
}
