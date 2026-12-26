//! Shared intrinsic game valuation contract.
//!
//! All game chance, expected-value, basis and reporting math uses these
//! helpers. Stickers and provenance never contribute: stackables are valued at
//! their usable reference price and uniques at
//! `reference * (10_000 + float_premium_bps + pattern_premium_bps) / 10_000`
//! with the combined premium capped by `crafting.unique_pricing`.
//!
//! Expected uniques use exact integer rationals over the real engine float
//! distribution ([`FloatTailWeights::DEFAULT`]) and `pattern_for` rules, with
//! per-micro float rounding preserved via closed-form arithmetic (no per-micro
//! loops and no floating point).

use domain::content::config::CraftingConfig;
use domain::games::{ELIGIBLE_GAME_CATEGORIES, is_usable_pricebook_entry, pricebook_version_for};
use domain::pricebook::PriceBook;

use crate::catalog_index::{CatalogIndex, SkuMeta};
use crate::error::WorldError;
use crate::inventory::ItemInstance;
use crate::vault::floats::{FloatTailWeights, resolve_float_bounds};
use crate::vault::unique::{
    apply_premium, float_premium_bps, pattern_from_phase, pattern_premium_bps,
    sku_is_floatless_unique,
};
use crate::world::World;

/// Float micro scale used by `float_premium_bps` rounding.
const FLOAT_PREMIUM_WINDOW_MICRO: i64 = 500_000;
/// Denominator used by `float_premium_bps` half-up scaling.
const FLOAT_PREMIUM_DENOMINATOR: i128 = 500_000;
/// Half of [`FLOAT_PREMIUM_DENOMINATOR`] for half-up rounding.
const FLOAT_PREMIUM_HALF: i128 = 250_000;
/// Basis-point denominator for value scaling.
const BPS_DENOMINATOR: i128 = 10_000;

fn arithmetic_error() -> WorldError {
    WorldError::InvalidGameRequest("expected valuation arithmetic overflow".to_string())
}

fn gcd_u128(mut a: u128, mut b: u128) -> u128 {
    while b != 0 {
        let remainder = a % b;
        a = b;
        b = remainder;
    }
    a
}

fn reduce_fraction(num: i128, den: i128) -> Result<(i128, i128), WorldError> {
    if den == 0 {
        return Err(arithmetic_error());
    }
    if num == 0 {
        return Ok((0, 1));
    }
    let divisor = gcd_u128(num.unsigned_abs(), den.unsigned_abs());
    let divisor = i128::try_from(divisor).map_err(|_| arithmetic_error())?;
    Ok((num / divisor, den / divisor))
}

fn add_fractions(left: (i128, i128), right: (i128, i128)) -> Result<(i128, i128), WorldError> {
    let (left_num, left_den) = left;
    let (right_num, right_den) = right;
    if right_num == 0 {
        return Ok(left);
    }
    if left_num == 0 {
        return reduce_fraction(right_num, right_den);
    }
    let common = i128::try_from(gcd_u128(left_den.unsigned_abs(), right_den.unsigned_abs()))
        .map_err(|_| arithmetic_error())?;
    let left_scale = right_den / common;
    let right_scale = left_den / common;
    let num = left_num
        .checked_mul(left_scale)
        .and_then(|value| value.checked_add(right_num.checked_mul(right_scale)?))
        .ok_or_else(arithmetic_error)?;
    let den = left_den
        .checked_mul(left_scale)
        .ok_or_else(arithmetic_error)?;
    reduce_fraction(num, den)
}

fn round_half_up_i128(num: i128, den: i128) -> Result<i64, WorldError> {
    if den <= 0 || num < 0 {
        return Err(arithmetic_error());
    }
    let rounded = num.checked_add(den / 2).ok_or_else(arithmetic_error)? / den;
    i64::try_from(rounded).map_err(|_| arithmetic_error())
}

/// Sum of `floor((a * i + b) / m)` for `i` in `0..n` (non-negative inputs).
fn floor_sum(n: i128, m: i128, mut a: i128, mut b: i128) -> i128 {
    let mut ans = 0i128;
    let mut n = n;
    let mut m = m;
    loop {
        if a >= m {
            ans += (n - 1) * n * (a / m) / 2;
            a %= m;
        }
        if b >= m {
            ans += n * (b / m);
            b %= m;
        }
        let y_max = a * n + b;
        if y_max < m {
            break;
        }
        n = y_max / m;
        b = y_max % m;
        std::mem::swap(&mut m, &mut a);
    }
    ans
}

fn float_cap_bps(crafting: &CraftingConfig) -> i64 {
    i64::try_from(crafting.unique_pricing.float_premium_max_bps)
        .unwrap_or(1_000)
        .max(0)
}

fn total_cap_bps(crafting: &CraftingConfig) -> i64 {
    i64::try_from(crafting.unique_pricing.total_premium_cap_bps)
        .unwrap_or(8_000)
        .max(0)
}

/// Rejects vanilla/no-float uniques (missing either authored bound).
pub(crate) fn unique_authored_bounds(meta: &SkuMeta) -> Result<(i64, i64), WorldError> {
    if sku_is_floatless_unique(meta) {
        return Err(WorldError::InvalidGameRequest(
            "vanilla/no-float unique SKU excluded".to_string(),
        ));
    }
    match (meta.min_float_micro, meta.max_float_micro) {
        (Some(min), Some(max)) => Ok((min, max)),
        _ => Err(WorldError::InvalidGameRequest(
            "vanilla/no-float unique SKU excluded".to_string(),
        )),
    }
}

/// Closed-form sum of `float_premium_bps(f, crafting)` over inclusive `[lo, hi]`.
///
/// `float_premium_bps` is `round_half_up(cap * (500_000 - f) / 500_000)` for
/// `f <= 500_000` and zero above. Summing over the reversed distance
/// `d = 500_000 - f` becomes a standard floor-sum, preserving the per-micro
/// integer rounding without visiting every micro value.
fn sum_float_premium_inclusive(lo: i64, hi: i64, cap_bps: i64) -> i128 {
    if cap_bps <= 0 || hi < lo {
        return 0;
    }
    let start = lo.max(0);
    let end = hi.min(FLOAT_PREMIUM_WINDOW_MICRO);
    if start > end {
        return 0;
    }
    let count = i128::from(end - start + 1);
    let lowest_distance = i128::from(FLOAT_PREMIUM_WINDOW_MICRO - end);
    let a = i128::from(cap_bps);
    let b = a * lowest_distance + FLOAT_PREMIUM_HALF;
    floor_sum(count, FLOAT_PREMIUM_DENOMINATOR, a, b)
}

/// Exact expected low-float premium in basis points for `sku` as a reduced
/// integer rational `(numerator, denominator)`.
///
/// Uses the engine's authored [`FloatTailWeights::DEFAULT`] weighted-tail
/// distribution over the variant's resolved bounds ∩ wear band and preserves
/// the runtime per-micro half-up rounding of `float_premium_bps`. Stackables
/// return `(0, 1)`.
///
/// # Errors
///
/// Returns [`WorldError::InvalidSku`] for unknown SKUs and
/// [`WorldError::InvalidGameRequest`] for vanilla/no-float uniques.
pub fn expected_float_premium_bps_exact(
    catalog: &CatalogIndex,
    crafting: &CraftingConfig,
    sku: &str,
) -> Result<(i128, i128), WorldError> {
    let meta = catalog
        .sku(sku)
        .ok_or_else(|| WorldError::InvalidSku(sku.to_string()))?;
    if meta.stackable {
        return Ok((0, 1));
    }
    let (min, max) = unique_authored_bounds(meta)?;
    let (lo, hi) = resolve_float_bounds(Some(min), Some(max), meta.wear.as_deref());
    if hi <= lo {
        return reduce_fraction(i128::from(float_premium_bps(lo, crafting)), 1);
    }
    let cap_bps = float_cap_bps(crafting);
    let weights = FloatTailWeights::DEFAULT;
    let total = i128::from(weights.total_bps());
    let span = hi - lo;
    if total <= 0 {
        let count = i128::from(hi - lo + 1);
        let sum = sum_float_premium_inclusive(lo, hi, cap_bps);
        return reduce_fraction(sum, count);
    }
    let mut expected = (0i128, 1i128);
    let uniform_count = i128::from(hi - lo + 1);
    let uniform_sum = sum_float_premium_inclusive(lo, hi, cap_bps);
    expected = add_fractions(
        expected,
        (
            i128::from(weights.uniform_bps) * uniform_sum,
            total * uniform_count,
        ),
    )?;
    for (weight, divisor) in [
        (weights.top_1_pct_bps, 100i64),
        (weights.top_0_1_pct_bps, 1_000i64),
        (weights.top_0_01_pct_bps, 10_000i64),
        (weights.top_0_001_pct_bps, 100_000i64),
    ] {
        if weight == 0 {
            continue;
        }
        let band_hi = lo.saturating_add(span / divisor).min(hi);
        let count = i128::from(band_hi - lo + 1);
        let sum = sum_float_premium_inclusive(lo, band_hi, cap_bps);
        expected = add_fractions(expected, (i128::from(weight) * sum, total * count))?;
    }
    reduce_fraction(expected.0, expected.1)
}

/// Exact expected pattern-tier premium in basis points for `sku` as a reduced
/// integer rational `(numerator, denominator)`.
///
/// Mirrors `pattern_for`/`pattern_for_catalog`:
/// - authored phases: Ruby/Sapphire/Black Pearl/Emerald use
///   `pattern_premium_max_bps`, Phase 1–4 use zero;
/// - Doppler/Gamma Doppler: `4% × max` (four 1% rare-phase buckets);
/// - Fade: `11/31 × (max / 2)`;
/// - Case Hardened: `2% × max + 10% × (max / 4)`;
/// - Crimson Web: `2/5 × (max / 2)`;
/// - otherwise zero.
///
/// Every branch uses the runtime integer `pattern_premium_bps` helper values.
/// Stackables return `(0, 1)`.
///
/// # Errors
///
/// Returns [`WorldError::InvalidSku`] for unknown SKUs and
/// [`WorldError::InvalidGameRequest`] for vanilla/no-float uniques.
pub fn expected_pattern_premium_bps_exact(
    catalog: &CatalogIndex,
    crafting: &CraftingConfig,
    sku: &str,
) -> Result<(i128, i128), WorldError> {
    let meta = catalog
        .sku(sku)
        .ok_or_else(|| WorldError::InvalidSku(sku.to_string()))?;
    if meta.stackable {
        return Ok((0, 1));
    }
    let _ = unique_authored_bounds(meta)?;
    let base = catalog.base(&meta.base_id);
    let phase = base
        .and_then(|base| base.phase.as_deref())
        .or(meta.phase.as_deref());
    if let Some(phase) = phase
        && let Some((tier, _label)) = pattern_from_phase(phase)
    {
        let premium = pattern_premium_bps(tier.as_deref(), crafting);
        return reduce_fraction(i128::from(premium), 1);
    }
    let Some(base) = base else {
        return Ok((0, 1));
    };
    let name = base.name.as_str();
    let max_premium = i128::from(pattern_premium_bps(Some("ruby"), crafting));
    let fade_premium = i128::from(pattern_premium_bps(Some("fade"), crafting));
    let blue_gem_premium = i128::from(pattern_premium_bps(Some("blue_gem"), crafting));
    let gold_premium = i128::from(pattern_premium_bps(Some("gold"), crafting));
    let crimson_premium = i128::from(pattern_premium_bps(Some("crimson_web"), crafting));
    let (num, den) = if name.contains("Doppler") {
        (max_premium * 40, 1_000)
    } else if name.contains("Fade") {
        (fade_premium * 11, 31)
    } else if name.contains("Case Hardened") {
        (blue_gem_premium * 20 + gold_premium * 100, 1_000)
    } else if name.contains("Crimson Web") {
        (crimson_premium * 2, 5)
    } else {
        (0, 1)
    };
    reduce_fraction(num, den)
}

/// Expected intrinsic value in cents for one unit of `sku` at `reference_cents`.
///
/// Stackables return `reference_cents`. Uniques use the exact combined
/// expected float + pattern premium capped by `total_premium_cap_bps` and
/// rounded half-up once at the end using `i128` rational arithmetic.
///
/// # Errors
///
/// Returns [`WorldError::InvalidSku`] for unknown SKUs,
/// [`WorldError::InvalidGameRequest`] for a non-positive reference price or a
/// vanilla/no-float unique, and an arithmetic error on overflow.
pub fn expected_intrinsic_sku_value_cents(
    catalog: &CatalogIndex,
    crafting: &CraftingConfig,
    sku: &str,
    reference_cents: i64,
) -> Result<i64, WorldError> {
    let meta = catalog
        .sku(sku)
        .ok_or_else(|| WorldError::InvalidSku(sku.to_string()))?;
    if reference_cents <= 0 {
        return Err(WorldError::InvalidGameRequest(
            "usable reference price required".to_string(),
        ));
    }
    if meta.stackable {
        return Ok(reference_cents);
    }
    let _ = unique_authored_bounds(meta)?;
    let float_expectation = expected_float_premium_bps_exact(catalog, crafting, sku)?;
    let pattern_expectation = expected_pattern_premium_bps_exact(catalog, crafting, sku)?;
    expected_intrinsic_value_cents_from_premiums(
        crafting,
        reference_cents,
        float_expectation,
        pattern_expectation,
    )
}

/// Shared closed-form intrinsic value for one unit given exact expected
/// float/pattern premium rationals in bps.
///
/// Used by both direct valuation and the runtime catalog's bounded premium
/// cache so there is a single valuation formula.
pub(crate) fn expected_intrinsic_value_cents_from_premiums(
    crafting: &CraftingConfig,
    reference_cents: i64,
    float_expectation: (i128, i128),
    pattern_expectation: (i128, i128),
) -> Result<i64, WorldError> {
    if reference_cents <= 0 {
        return Err(WorldError::InvalidGameRequest(
            "usable reference price required".to_string(),
        ));
    }
    let (mut num, mut den) = add_fractions(float_expectation, pattern_expectation)?;
    if num < 0 {
        num = 0;
        den = 1;
    }
    let cap = i128::from(total_cap_bps(crafting));
    let capped_limit = cap.checked_mul(den).ok_or_else(arithmetic_error)?;
    if num > capped_limit {
        num = cap;
        den = 1;
    }
    let premium_scale = BPS_DENOMINATOR
        .checked_mul(den)
        .and_then(|value| value.checked_add(num))
        .ok_or_else(arithmetic_error)?;
    let value_num = i128::from(reference_cents)
        .checked_mul(premium_scale)
        .ok_or_else(arithmetic_error)?;
    let value_den = BPS_DENOMINATOR
        .checked_mul(den)
        .ok_or_else(arithmetic_error)?;
    round_half_up_i128(value_num, value_den)
}

/// Runtime intrinsic value in cents for one unique instance's float and
/// pattern tier at `reference_cents`.
///
/// Applies `apply_premium` with `(float_premium_bps + pattern_premium_bps)`
/// clamped to `[0, total_premium_cap_bps]`. Stickers and provenance are never
/// included.
#[must_use]
pub fn intrinsic_instance_value_cents(
    crafting: &CraftingConfig,
    reference_cents: i64,
    float_micro: i64,
    pattern_tier: Option<&str>,
) -> i64 {
    let float_bps = float_premium_bps(float_micro, crafting);
    let pattern_bps = pattern_premium_bps(pattern_tier, crafting);
    let cap = total_cap_bps(crafting);
    let premium = float_bps.saturating_add(pattern_bps).clamp(0, cap);
    apply_premium(reference_cents, premium)
}

/// Runtime intrinsic value for a unique instance with catalog metadata:
/// floatless unique SKUs carry no float/pattern premium and value at the plain
/// reference price.
#[must_use]
pub fn intrinsic_instance_value_cents_for_meta(
    crafting: &CraftingConfig,
    reference_cents: i64,
    meta: &SkuMeta,
    float_micro: i64,
    pattern_tier: Option<&str>,
) -> i64 {
    if sku_is_floatless_unique(meta) {
        return apply_premium(reference_cents, 0);
    }
    intrinsic_instance_value_cents(crafting, reference_cents, float_micro, pattern_tier)
}

/// Usable live-listing median price from an offline `PriceBook` for `meta`.
///
/// Looks up the composite key `(market_hash_name, pricebook_version_for(phase))`
/// and accepts only positive `LiveListing` medians with positive quantity.
#[must_use]
pub fn usable_pricebook_reference_cents(book: &PriceBook, meta: &SkuMeta) -> Option<i64> {
    let hash = meta
        .market_hash_name
        .as_deref()
        .filter(|value| !value.is_empty())?;
    let version = pricebook_version_for(meta.phase.as_deref());
    let entry = book.entry(hash, version)?;
    is_usable_pricebook_entry(entry)
}

/// Positive usable world reference price from the runtime server price source
/// (`world.market.pricebook_references`), with no seed/`1` fallback.
#[must_use]
pub fn world_usable_reference_price_cents(world: &World, sku: &str) -> Option<i64> {
    world
        .market
        .pricebook_references
        .get(sku)
        .copied()
        .filter(|price| *price > 0)
}

/// Expected intrinsic prize value in cents for `sku` using the world's usable
/// reference price and the shared expected-value helper.
///
/// # Errors
///
/// Returns [`WorldError::GamesUnavailable`] when no positive usable world
/// reference exists, [`WorldError::InvalidSku`] for unknown catalog SKUs and
/// other shared valuation validation errors.
pub fn world_expected_sku_value_cents(world: &World, sku: &str) -> Result<i64, WorldError> {
    let reference =
        world_usable_reference_price_cents(world, sku).ok_or(WorldError::GamesUnavailable)?;
    expected_intrinsic_sku_value_cents(&world.catalog, &world.rules.crafting, sku, reference)
}

/// Runtime intrinsic value in cents for one unique instance, excluding
/// stickers and provenance.
///
/// Returns `0` when `instance.sku` has no positive usable world reference;
/// callers validate pricing first for fail-closed game mutations.
#[must_use]
pub fn world_intrinsic_instance_value_cents(world: &World, instance: &ItemInstance) -> i64 {
    let Some(reference) = world_usable_reference_price_cents(world, &instance.sku) else {
        return 0;
    };
    if world
        .catalog
        .sku(&instance.sku)
        .is_some_and(sku_is_floatless_unique)
    {
        return apply_premium(reference, 0);
    }
    intrinsic_instance_value_cents(
        &world.rules.crafting,
        reference,
        instance.float_micro,
        instance.pattern_tier.as_deref(),
    )
}

/// Whether `sku` is an eligible Upgrader target / game favorite SKU: present
/// in the catalog, tradable, in one of the 15 eligible categories, not a
/// vanilla/no-float unique, and carrying a positive usable world reference
/// price.
///
/// Non-tradable collectibles (and keys / souvenir-only stickers) are rejected
/// here because Upgrader cannot stake or target them. They may still be valid
/// passive game prize rewards (`games/prizes.rs` only rejects souvenir-only
/// SKUs), for example `collectible-5110_stack` in `data/games.json`.
#[must_use]
pub fn is_games_eligible_sku(world: &World, sku: &str) -> bool {
    let Some(meta) = world.catalog.sku(sku) else {
        return false;
    };
    if !world.is_sku_tradable(sku) || world.catalog.sku_is_souvenir_only(sku) {
        return false;
    }
    if !ELIGIBLE_GAME_CATEGORIES.contains(&meta.category.as_str()) {
        return false;
    }
    if !meta.stackable && unique_authored_bounds(meta).is_err() {
        return false;
    }
    world_usable_reference_price_cents(world, sku).is_some()
}
