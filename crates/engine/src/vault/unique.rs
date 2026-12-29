//! Shared unique-instance attribute premiums and deterministic float, wear,
//! pattern and sticker valuation helpers (used by pricing, inventory, container
//! EV, trade-up previews, provenance and sticker craft).

use domain::content::config::CraftingConfig;
use serde::{Deserialize, Serialize};

use crate::catalog_index::SkuMeta;
use crate::inventory::ItemInstance;
use crate::items::stickers::{sticker_cashout_uplift_cents, sticker_uplift_cents};
use crate::valuation::mul_div_sat;
use crate::vault::pricing::round_bps;

/// Whether `meta` is a floatless unique SKU: a non-stackable variant with
/// neither float bound authored (for example vanilla knives).
#[must_use]
pub fn sku_is_floatless_unique(meta: &SkuMeta) -> bool {
    !meta.stackable && meta.min_float_micro.is_none() && meta.max_float_micro.is_none()
}

/// Whether `meta` supports SKU + quantity purchase lines (stackables and
/// floatless uniques).
#[must_use]
pub fn sku_bulk_purchasable(meta: &SkuMeta) -> bool {
    meta.stackable || sku_is_floatless_unique(meta)
}

/// Normalizes generated `(float_micro, pattern_seed)` attributes for a SKU.
///
/// Floatless unique SKUs have no authored float/pattern attributes, so every
/// mint path stores `(0, 0)` instead of random generated values. Other SKUs
/// keep their drawn attributes unchanged.
#[must_use]
pub fn normalize_unique_attributes(
    meta: &SkuMeta,
    float_micro: i64,
    pattern_seed: u32,
) -> (i64, u32) {
    if sku_is_floatless_unique(meta) {
        (0, 0)
    } else {
        (float_micro, pattern_seed)
    }
}

/// Deterministic pattern `(tier, label)` for a SKU/seed, suppressed to
/// `(None, None)` for floatless unique SKUs.
#[must_use]
pub fn unique_pattern_attributes(
    catalog: &crate::catalog_index::CatalogIndex,
    meta: &SkuMeta,
    sku: &str,
    pattern_seed: u32,
) -> (Option<String>, Option<String>) {
    if sku_is_floatless_unique(meta) {
        (None, None)
    } else {
        pattern_for_catalog(catalog, sku, pattern_seed)
    }
}

/// Attribute premium breakdown for one unique instance.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct UniquePremiums {
    /// Low-float premium in bps.
    pub float_bps: i64,
    /// Pattern tier premium in bps.
    pub pattern_bps: i64,
    /// Sticker craft uplift in bps of the base price.
    pub sticker_bps: i64,
    /// Bounded provenance/pedigree premium in bps.
    pub provenance_bps: i64,
    /// Sum of all premiums after caps.
    pub total_bps: i64,
}

/// Deterministic float premium in bps (lower float = higher premium).
#[must_use]
pub fn float_premium_bps(float_micro: i64, cfg: &CraftingConfig) -> i64 {
    let cap = i64::try_from(cfg.unique_pricing.float_premium_max_bps).unwrap_or(1_000);
    let clamped = float_micro.clamp(0, 500_000);
    if cap <= 0 || clamped >= 500_000 {
        return 0;
    }
    mul_div_sat(cap, 500_000 - clamped, 500_000)
}

/// Derives the catalog wear code from a float micro value.
#[must_use]
pub fn wear_from_float(float_micro: i64) -> &'static str {
    if float_micro < 70_000 {
        "fn"
    } else if float_micro < 150_000 {
        "mw"
    } else if float_micro < 380_000 {
        "ft"
    } else if float_micro < 450_000 {
        "ww"
    } else {
        "bs"
    }
}

/// Wear band `(min, max)` for a wear code, intersected with a SKU range.
#[must_use]
pub fn wear_band(wear: Option<&str>) -> (i64, i64) {
    match wear {
        Some("fn") => (0, 70_000),
        Some("mw") => (70_000, 150_000),
        Some("ft") => (150_000, 380_000),
        Some("ww") => (380_000, 450_000),
        Some("bs") => (450_000, 1_000_000),
        _ => (0, 1_000_000),
    }
}

/// Maps a source-authored phase (`Ruby`, `Sapphire`, `Black Pearl`, `Emerald`,
/// `Phase 1`–`Phase 4`) to its deterministic `(tier, label)` pair.
///
/// Returns `None` when the phase is empty so callers can fall back to the
/// unphased paint-seed roll.
#[must_use]
pub fn pattern_from_phase(phase: &str) -> Option<(Option<String>, Option<String>)> {
    let trimmed = phase.trim();
    if trimmed.is_empty() {
        return None;
    }
    let lower = trimmed.to_ascii_lowercase();
    let (tier, label) = match lower.as_str() {
        "ruby" => (Some("ruby"), "Ruby".to_string()),
        "sapphire" => (Some("sapphire"), "Sapphire".to_string()),
        "black pearl" | "black_pearl" => (Some("black_pearl"), "Black Pearl".to_string()),
        "emerald" => (Some("emerald"), "Emerald".to_string()),
        _ => {
            if let Some(rest) = lower.strip_prefix("phase ")
                && let Ok(number) = rest.trim().parse::<u8>()
            {
                (None, format!("Phase {number}"))
            } else {
                (None, trimmed.to_string())
            }
        }
    };
    Some((tier.map(str::to_string), Some(label)))
}

/// Deterministic pattern family classification for a SKU base and seed using
/// the compact catalog index directly (no `World` needed).
///
/// Phased skin bases honor their source-authored phase deterministically
/// (`Ruby`, `Sapphire`, `Black Pearl`, `Emerald`, `Phase 1`–`Phase 4`).
/// Unphased finish bases keep the paint-seed-derived roll behavior.
#[must_use]
pub fn pattern_for_catalog(
    catalog: &crate::catalog_index::CatalogIndex,
    sku: &str,
    seed: u32,
) -> (Option<String>, Option<String>) {
    let Some(meta) = catalog.sku(sku) else {
        return (None, None);
    };
    let Some(base) = catalog.base(&meta.base_id) else {
        return (None, None);
    };
    if let Some(phase) = base.phase.as_deref().or(meta.phase.as_deref())
        && let Some(derived) = pattern_from_phase(phase)
    {
        return derived;
    }
    let name = base.name.as_str();
    if name.contains("Doppler") {
        let roll = seed % 1_000;
        return match roll {
            0..=9 => (Some("ruby".into()), Some("Ruby".into())),
            10..=19 => (Some("sapphire".into()), Some("Sapphire".into())),
            20..=29 => (Some("black_pearl".into()), Some("Black Pearl".into())),
            30..=39 => (Some("emerald".into()), Some("Emerald".into())),
            other => {
                let phase = 1 + (other % 4);
                (None, Some(format!("Phase {phase}")))
            }
        };
    }
    if name.contains("Fade") {
        let pct = 70 + i64::from(seed % 31);
        let tier = if pct >= 90 { Some("fade".into()) } else { None };
        return (tier, Some(format!("Fade {pct}%")));
    }
    if name.contains("Case Hardened") {
        let roll = seed % 1_000;
        if roll < 20 {
            return (Some("blue_gem".into()), Some("Blue Gem".into()));
        }
        if roll < 120 {
            return (Some("gold".into()), Some("Case Hardened Gold".into()));
        }
        let tier = 1 + (roll % 5);
        return (None, Some(format!("Case Hardened Tier {tier}")));
    }
    if name.contains("Crimson Web") {
        let spiders = 1 + (seed % 5);
        let tier = if spiders >= 4 {
            Some("crimson_web".into())
        } else {
            None
        };
        return (tier, Some(format!("Crimson Web {spiders} webs")));
    }
    (None, None)
}

/// Deterministic pattern family classification for a SKU base and seed.
///
/// Phased skin bases honor their source-authored phase deterministically
/// (`Ruby`, `Sapphire`, `Black Pearl`, `Emerald`, `Phase 1`–`Phase 4`).
/// Unphased finish bases keep the paint-seed-derived roll behavior.
#[must_use]
pub fn pattern_for(
    world: &crate::world::World,
    sku: &str,
    seed: u32,
) -> (Option<String>, Option<String>) {
    pattern_for_catalog(&world.catalog, sku, seed)
}

/// Pattern tier premium in bps.
#[must_use]
pub fn pattern_premium_bps(tier: Option<&str>, cfg: &CraftingConfig) -> i64 {
    let max = i64::try_from(cfg.unique_pricing.pattern_premium_max_bps).unwrap_or(2_000);
    match tier {
        Some("ruby" | "sapphire" | "black_pearl" | "emerald" | "blue_gem") => max,
        Some("fade" | "crimson_web") => max / 2,
        Some("gold") => max / 4,
        _ => 0,
    }
}

fn is_floatless_instance(world: &crate::world::World, instance: &ItemInstance) -> bool {
    world
        .catalog
        .sku(&instance.sku)
        .is_some_and(sku_is_floatless_unique)
}

/// Float and pattern premiums for an instance in bps, each already zeroed for
/// floatless unique SKUs.
fn float_pattern_premium_bps(world: &crate::world::World, instance: &ItemInstance) -> (i64, i64) {
    if is_floatless_instance(world, instance) {
        return (0, 0);
    }
    let crafting = &world.rules.crafting;
    (
        float_premium_bps(instance.float_micro, crafting),
        pattern_premium_bps(instance.pattern_tier.as_deref(), crafting),
    )
}

/// Capped float + pattern attribute premium in bps for an instance (zero for
/// floatless unique SKUs), shared by display valuation callers.
#[must_use]
pub fn core_attribute_premium_bps(world: &crate::world::World, instance: &ItemInstance) -> i64 {
    let crafting = &world.rules.crafting;
    let attr_cap = i64::try_from(crafting.unique_pricing.total_premium_cap_bps).unwrap_or(8_000);
    let (float_bps, pattern_bps) = float_pattern_premium_bps(world, instance);
    float_bps.saturating_add(pattern_bps).clamp(0, attr_cap)
}

pub(crate) fn provenance_premium_for_instance(
    world: &crate::world::World,
    instance: &ItemInstance,
) -> i64 {
    let rules = &world.rules.provenance;
    let total_cap = i64::try_from(
        rules
            .premium_caps_bps
            .get("total_cap")
            .copied()
            .unwrap_or(1_500),
    )
    .unwrap_or(1_500);
    let val_cap = world.rules.valuation.fvm.attribute_premium_cap_bps.max(0);
    let mut total = 0i64;
    if let Some(cert) = &instance.provenance.certificate {
        total = total.saturating_add(cert.premium_bps);
    }
    if instance.provenance.featured {
        let featured = rules
            .premium_caps_bps
            .get("featured")
            .copied()
            .unwrap_or(500);
        total = total.saturating_add(i64::try_from(featured).unwrap_or(500));
    }
    total.clamp(0, total_cap.min(val_cap))
}

fn premiums_from_sticker_cents(
    world: &crate::world::World,
    instance: &ItemInstance,
    base_reference_cents: i64,
    sticker_cents: i64,
) -> UniquePremiums {
    let crafting = &world.rules.crafting;
    let (float_bps, pattern_bps) = float_pattern_premium_bps(world, instance);
    let sticker_bps = if base_reference_cents > 0 {
        mul_div_sat(sticker_cents, 10_000, base_reference_cents)
    } else {
        0
    };
    let attr_cap = i64::try_from(crafting.unique_pricing.total_premium_cap_bps).unwrap_or(8_000);
    // The base-reference cap bounds float/pattern traits only. Sticker craft
    // value is capped separately against sticker value/cost basis so elite
    // crafts are not artificially flattened to a cheap skin's base price.
    let core_bps = float_bps.saturating_add(pattern_bps).clamp(0, attr_cap);
    let provenance_bps = provenance_premium_for_instance(world, instance);
    UniquePremiums {
        float_bps,
        pattern_bps,
        sticker_bps,
        provenance_bps,
        total_bps: core_bps
            .saturating_add(sticker_bps.max(0))
            .saturating_add(provenance_bps),
    }
}

/// Full display premium breakdown for a unique instance and a base price.
#[must_use]
pub fn unique_premiums(
    world: &crate::world::World,
    instance: &ItemInstance,
    base_reference_cents: i64,
) -> UniquePremiums {
    let sticker_cents = if instance.stickers.is_empty() {
        0
    } else {
        sticker_uplift_cents(world, instance, base_reference_cents)
    };
    premiums_from_sticker_cents(world, instance, base_reference_cents, sticker_cents)
}

/// Cash-out/collateral premium breakdown: sticker uplift is capped by the
/// actual sticker cost basis (90%), closing self-applied sticker loops.
#[must_use]
pub fn unique_premiums_cashout(
    world: &crate::world::World,
    instance: &ItemInstance,
    base_reference_cents: i64,
) -> UniquePremiums {
    let sticker_cents = if instance.stickers.is_empty() {
        0
    } else {
        sticker_cashout_uplift_cents(world, instance, base_reference_cents)
    };
    premiums_from_sticker_cents(world, instance, base_reference_cents, sticker_cents)
}

/// Applies a bps premium to a base price (round half-up, min 1).
#[must_use]
pub fn apply_premium(base_cents: i64, premium_bps: i64) -> i64 {
    let scale = 10_000i64.saturating_add(premium_bps.max(-10_000));
    round_bps(base_cents.max(1), scale).max(1)
}

/// Fair market display value of one instance (capped sticker collector value
/// included on top of the canonical SKU FVM).
#[must_use]
pub fn instance_value_cents(world: &crate::world::World, instance: &ItemInstance) -> i64 {
    let base = world.sku_fvm_cents(&instance.sku).max(1);
    let premiums = unique_premiums(world, instance, base);
    let attr = premiums.total_bps.saturating_sub(premiums.provenance_bps);
    apply_premium(base, attr)
}

/// Conservative cash-out/collateral value: sticker uplift is capped at 90% of
/// the recorded sticker cost basis, so applying stickers cannot create
/// riskless buyback, collateral or liquidation loops.
#[must_use]
pub fn instance_cashout_value_cents(world: &crate::world::World, instance: &ItemInstance) -> i64 {
    let base = world.sku_fvm_cents(&instance.sku).max(1);
    let premiums = unique_premiums_cashout(world, instance, base);
    let attr = premiums.total_bps.saturating_sub(premiums.provenance_bps);
    apply_premium(base, attr)
}

/// Unsigned unit fair value for a stack SKU.
#[must_use]
pub fn stack_unit_value_cents(world: &crate::world::World, sku: &str) -> i64 {
    world.sku_fvm_cents(sku).max(1)
}
