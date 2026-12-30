use domain::content::config::VaultConfig;
use domain::rng::StreamRng;

use crate::util::fnv1a;
use crate::vault::state::IntakeState;
use crate::vault::supply::{
    LIMITED_CONTAINER_STOCK_UNITS, STICKER_CATEGORY, STICKER_STACKABLE_FALLBACK_RANGE, SupplyTier,
    effective_base_units, effective_target_units, fallback_effective_units,
    is_limited_container_sku,
};

/// Cascades to virtual stock when the loaded catalog has at least this many
/// SKUs. Small curated fixtures stay on the eager concrete path; the full
/// catalog (38,330 SKUs) uses virtual stock.
pub const VIRTUAL_STOCK_SKU_THRESHOLD: usize = 6_000;

/// Prefix of deterministic virtual unique offer ids (`vinst_<slot>_<sku>`).
pub const VIRTUAL_INSTANCE_PREFIX: &str = "vinst_";

pub(super) fn range_pick(low: u64, high: u64, rng: &mut StreamRng) -> u64 {
    let lo = low.min(high);
    let hi = high.max(low);
    let span = hi.saturating_sub(lo).saturating_add(1);
    lo.saturating_add(rng.below(span))
}

fn initial_ranges(rules: &VaultConfig) -> ((u64, u64), (u64, u64)) {
    let initial = &rules.intake.initial;
    let unique = (
        initial
            .unique_skin_stock_range
            .first()
            .copied()
            .unwrap_or(1),
        initial.unique_skin_stock_range.get(1).copied().unwrap_or(6),
    );
    let stack = (
        initial.stackable_stock_range.first().copied().unwrap_or(10),
        initial.stackable_stock_range.get(1).copied().unwrap_or(60),
    );
    (unique, stack)
}

pub(super) fn virtual_rng(seed: u64, sku: &str) -> StreamRng {
    StreamRng::derive(seed, "vault_seed", fnv1a(sku.as_bytes()))
}

pub(super) fn fallback_stock_range(
    rules: &VaultConfig,
    stackable: bool,
    category: &str,
) -> (u64, u64) {
    let (unique_range, stack_range) = initial_ranges(rules);
    if stackable {
        if category == STICKER_CATEGORY {
            STICKER_STACKABLE_FALLBACK_RANGE
        } else {
            stack_range
        }
    } else {
        unique_range
    }
}

/// Deterministic baseline stock for one SKU in virtual mode using the
/// existing seed-derived config ranges (unmapped/fallback path, uncapped;
/// callers with metadata must use [`virtual_base_stock_with_profile`]).
#[must_use]
pub fn virtual_base_stock(seed: u64, rules: &VaultConfig, sku: &str, stackable: bool) -> u64 {
    virtual_base_stock_with_tier_for_category(seed, rules, sku, stackable, "", None)
}

/// Deterministic baseline stock for one SKU in virtual mode with category-aware
/// sticker fallback ranges (uncapped; prefer [`virtual_base_stock_with_profile`]).
#[must_use]
pub fn virtual_base_stock_for_category(
    seed: u64,
    rules: &VaultConfig,
    sku: &str,
    stackable: bool,
    category: &str,
) -> u64 {
    virtual_base_stock_with_tier_for_category(seed, rules, sku, stackable, category, None)
}

/// Deterministic baseline stock for one SKU in virtual mode without
/// price/rarity metadata (uncapped; prefer [`virtual_base_stock_with_profile`]).
#[must_use]
pub fn virtual_base_stock_with_tier(
    seed: u64,
    rules: &VaultConfig,
    sku: &str,
    stackable: bool,
    tier: Option<SupplyTier>,
) -> u64 {
    virtual_base_stock_with_tier_for_category(seed, rules, sku, stackable, "", tier)
}

/// Deterministic baseline stock for one SKU in virtual mode using the shared
/// effective supply model with explicit price and rarity inputs.
///
/// Mapped `PriceBook` supply tiers use the price/rarity-capped per-tier
/// baseline; `None` uses the deterministic seed/config fallback range with the
/// same price/rarity caps applied. Limited containers bypass tier/fallback and
/// RNG with the deterministic single finite unit baseline.
#[allow(clippy::too_many_arguments)]
#[must_use]
pub fn virtual_base_stock_with_profile(
    seed: u64,
    rules: &VaultConfig,
    sku: &str,
    stackable: bool,
    category: &str,
    price_cents: i64,
    rarity_tier: i64,
    supply_tier: Option<SupplyTier>,
) -> u64 {
    if is_limited_container_sku(sku, stackable, category) {
        return LIMITED_CONTAINER_STOCK_UNITS;
    }
    if let Some(tier) = supply_tier {
        return effective_base_units(tier, stackable, category, price_cents, rarity_tier);
    }
    let (low, high) = fallback_stock_range(rules, stackable, category);
    let mut rng = virtual_rng(seed, sku);
    let raw = range_pick(low, high, &mut rng).max(1);
    fallback_effective_units(raw, stackable, category, price_cents, rarity_tier)
}

/// Deterministic baseline stock for one SKU in virtual mode with category-aware
/// fallback ranges but without price/rarity metadata (uncapped; prefer
/// [`virtual_base_stock_with_profile`]).
#[must_use]
pub fn virtual_base_stock_with_tier_for_category(
    seed: u64,
    rules: &VaultConfig,
    sku: &str,
    stackable: bool,
    category: &str,
    tier: Option<SupplyTier>,
) -> u64 {
    virtual_base_stock_with_profile(seed, rules, sku, stackable, category, 0, 0, tier)
}

/// Deterministic target stock `S*` units for one SKU: `max(1, effective + 1)`
/// for both mapped and unmapped/fallback paths.
#[allow(clippy::too_many_arguments)]
#[must_use]
pub(crate) fn target_units_for_sku(
    rules: &VaultConfig,
    seed: u64,
    sku: &str,
    stackable: bool,
    category: &str,
    price_cents: i64,
    rarity_tier: i64,
    supply_tier: Option<SupplyTier>,
) -> u64 {
    let baseline = virtual_base_stock_with_profile(
        seed,
        rules,
        sku,
        stackable,
        category,
        price_cents,
        rarity_tier,
        supply_tier,
    );
    effective_target_units(baseline)
}

/// Deterministic target stock `S*` in micro-units for one SKU.
#[allow(clippy::too_many_arguments)]
#[must_use]
pub(crate) fn target_units_micro_for_sku(
    rules: &VaultConfig,
    seed: u64,
    sku: &str,
    stackable: bool,
    category: &str,
    price_cents: i64,
    rarity_tier: i64,
    supply_tier: Option<SupplyTier>,
) -> i64 {
    let units = target_units_for_sku(
        rules,
        seed,
        sku,
        stackable,
        category,
        price_cents,
        rarity_tier,
        supply_tier,
    );
    i64::try_from(units)
        .unwrap_or(1)
        .max(1)
        .saturating_mul(1_000_000)
}

pub(crate) fn intake_state_for_target(
    rules: &VaultConfig,
    target_micro: i64,
    stock: u64,
) -> IntakeState {
    let k_soft = i64::try_from(rules.intake.k_soft_bps).unwrap_or(13_000);
    let k_hard = i64::try_from(rules.intake.k_hard_bps).unwrap_or(20_000);
    let soft = u64::try_from(
        (crate::valuation::mul_div_sat(target_micro, k_soft, 10_000) / 1_000_000).max(1),
    )
    .unwrap_or(1);
    let hard = u64::try_from(
        (crate::valuation::mul_div_sat(target_micro, k_hard, 10_000) / 1_000_000).max(1),
    )
    .unwrap_or(1);
    if stock >= hard {
        IntakeState::Full
    } else if stock >= soft {
        IntakeState::Limited
    } else {
        IntakeState::Open
    }
}

/// Deterministic derived intake state for an untouched virtual SKU that may
/// carry an applied supply tier.
#[must_use]
#[allow(clippy::too_many_arguments)]
pub(crate) fn derived_intake_state_with_supply_tier(
    rules: &VaultConfig,
    seed: u64,
    sku: &str,
    stackable: bool,
    category: &str,
    price_cents: i64,
    rarity_tier: i64,
    supply_tier: Option<SupplyTier>,
    stock: u64,
) -> IntakeState {
    intake_state_for_target(
        rules,
        target_units_micro_for_sku(
            rules,
            seed,
            sku,
            stackable,
            category,
            price_cents,
            rarity_tier,
            supply_tier,
        ),
        stock,
    )
}
