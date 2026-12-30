//! Deterministic virtual supply tiers derived from offline `PriceBook`
//! listing quantities.
//!
//! In virtual/large-catalog mode the VAULT730 Retail Book does not materialize
//! per-SKU house stock at boot. Baseline supply is derived on demand. When a
//! validated `PriceBook` is applied, mapped catalog SKUs also receive a
//! compact supply tier derived from the real active listing `quantity` of
//! their mapped `(market_hash_name, phase?)` row:
//!
//! | Tier | Quantity | Meaning |
//! | --- | --- | --- |
//! | 0 `Finite` | `0` / no live listing | finite/illiquid floor supply, no event/campaign restock |
//! | 1 `Scarce` | `1..=5` | thin listing depth |
//! | 2 `Thin` | `6..=20` | shallow listing depth |
//! | 3 `Moderate` | `21..=100` | normal listing depth |
//! | 4 `Deep` | `101..=500` | deep listing depth |
//! | 5 `Abundant` | `501+` | deepest listing depth |
//!
//! Mapped SKUs get a deterministic fixed baseline stock count per tier
//! (unique instances vs stackable units; sticker stackables use
//! `[0, 8, 24, 64, 160, 400]`, other stackables `[0, 4, 8, 16, 36, 80]` and
//! uniques `[0, 2, 3, 4, 6, 10]`). Tier 0 is a finite zero-stock floor and
//! tiers 1..=5 are additionally capped by the effective reference price
//! (`>= $1,000` -> 1, `>= $100` -> 2, `>= $10` -> 8, `>= $1` -> 40, `< $1`
//! uncapped) and, for non-stickers, rarity (`R >= 6` -> 4, `R == 5` -> 6).
//! Target stock is always `max(1, effective_baseline + 1)` so the initial
//! derived intake state stays `Open` with a small scarcity pressure.
//!
//! Unmapped/missing `PriceBook` rows keep deterministic seed-derived fallback
//! ranges (unique `1..=6`, stackable/sticker `10..=60`), apply the same price
//! and rarity caps, and use `effective + 1` as their target (`>= 1`). The ten
//! limited/unmapped `cases_capsules` containers (listed in
//! [`LIMITED_CONTAINER_SKUS`]) are a finite single-unit exception: they always
//! receive baseline `LIMITED_CONTAINER_STOCK_UNITS` (`1`) with no fallback RNG
//! and are excluded from restock/event/campaign/promo paths. Curated (<6,000
//! SKUs) worlds use the same eager fallback/cap/target rules even when
//! `PriceBook` tier metadata is persisted.

use std::fmt;

use serde::de::Error as _;
use serde::{Deserialize, Deserializer, Serialize, Serializer};

/// Format version of persisted supply-tier metadata.
///
/// Stored on [`crate::market::AppliedPriceBook`] so snapshots produced before
/// supply tiers existed (format `0`) re-apply the same artifact once to fill
/// missing tier metadata.
pub const SUPPLY_TIER_FORMAT_VERSION: u32 = 1;

/// Number of supply tiers (`0..=5`).
pub const SUPPLY_TIER_COUNT: usize = 6;

const UNIQUE_BASE_UNITS: [u64; SUPPLY_TIER_COUNT] = [0, 2, 3, 4, 6, 10];
const STACKABLE_BASE_UNITS: [u64; SUPPLY_TIER_COUNT] = [0, 4, 8, 16, 36, 80];
const STICKER_STACKABLE_BASE_UNITS: [u64; SUPPLY_TIER_COUNT] = [0, 8, 24, 64, 160, 400];

/// Catalog category id for stickers, which use deeper virtual supply.
pub const STICKER_CATEGORY: &str = "stickers";

/// Deterministic fallback stock range `[min, max]` for unmapped sticker SKUs.
pub const STICKER_STACKABLE_FALLBACK_RANGE: (u64, u64) = (10, 60);

/// Deterministic finite baseline stock for the limited/unmapped containers
/// (single copy, no fallback RNG, never restocked by events/campaigns/promos).
pub const LIMITED_CONTAINER_STOCK_UNITS: u64 = 1;

/// The ten limited/unmapped `cases_capsules` containers in the full catalog:
/// five sticker collections, two Rio 2022 storage units, two patch
/// collections and the Austin 2025 Ancient Souvenir Highlight Package (nine
/// have `market_hash_name: null`; the highlight package is absent from the
/// committed `PriceBook`). They stay tradable and listed in Vault with a
/// single finite copy.
pub const LIMITED_CONTAINER_SKUS: [&str; 10] = [
    "crate-4600_stack",           // Shattered Web Sticker Collection
    "crate-4614_stack",           // Metal Skill Group Patch Collection
    "crate-4719_stack",           // Recoil Sticker Collection
    "crate-4729_stack",           // Broken Fang Sticker Collection
    "crate-4779_stack",           // Riptide Surf Shop Sticker Collection
    "crate-4783_stack",           // Operation Riptide Sticker Collection
    "crate-4795_stack",           // Operation Riptide Patch Collection
    "crate-4871_stack",           // Rio 2022 Storage Unit with Paper Stickers
    "crate-4872_stack",           // Rio 2022 Storage Unit with Glitter Stickers
    "crate-5124_highlight_stack", // Austin 2025 Ancient Souvenir Highlight Package
];

/// Price cap thresholds in cents and their maximum effective baseline units.
/// Tiers `>= 1` are capped by the effective reference price; `< $1` has no
/// price cap.
const PRICE_CAP_BANDS: [(i64, u64); 4] = [(100_000, 1), (10_000, 2), (1_000, 8), (100, 40)];

/// Rarity tier caps for non-sticker items (`R == 5` -> 6, `R >= 6` -> 4).
const RARITY_CAP_LEGENDARY: u64 = 6;
const RARITY_CAP_ANCIENT: u64 = 4;
const RARITY_TIER_LEGENDARY: i64 = 5;
const RARITY_TIER_ANCIENT: i64 = 6;

const fn category_is_stickers(category: &str) -> bool {
    let expected = b"stickers";
    let bytes = category.as_bytes();
    if bytes.len() != expected.len() {
        return false;
    }
    let mut index = 0;
    while index < expected.len() {
        if bytes[index] != expected[index] {
            return false;
        }
        index += 1;
    }
    true
}

fn bytes_eq(left: &[u8], right: &[u8]) -> bool {
    if left.len() != right.len() {
        return false;
    }
    let mut index = 0;
    while index < left.len() {
        if left[index] != right[index] {
            return false;
        }
        index += 1;
    }
    true
}

fn category_is_cases_capsules(category: &str) -> bool {
    bytes_eq(category.as_bytes(), b"cases_capsules")
}

/// Whether `sku` is one of the catalog's limited/unmapped containers
/// ([`LIMITED_CONTAINER_SKUS`]). Classification is deterministic catalog
/// metadata (`cases_capsules` stackable SKU ids) and never uses RNG.
#[must_use]
pub fn is_limited_container_sku(sku: &str, stackable: bool, category: &str) -> bool {
    if !stackable || !category_is_cases_capsules(category) {
        return false;
    }
    let bytes = sku.as_bytes();
    let mut index = 0;
    while index < LIMITED_CONTAINER_SKUS.len() {
        if bytes_eq(bytes, LIMITED_CONTAINER_SKUS[index].as_bytes()) {
            return true;
        }
        index += 1;
    }
    false
}

/// Shared finite-supply predicate: tier 0 (`Finite`), effective baseline `0`,
/// or a limited container. Finite SKUs must not receive event/campaign/promo
/// supply or offers in virtual mode.
#[must_use]
pub const fn is_finite_supply(
    tier: Option<SupplyTier>,
    effective_base_units: u64,
    limited_container: bool,
) -> bool {
    limited_container || matches!(tier, Some(SupplyTier::Finite)) || effective_base_units == 0
}

/// Shared finite-or-scarce predicate: finite supply, a `Scarce` listing tier,
/// or an effective baseline of at most one unit (price/rarity-capped expensive
/// SKUs, tier-0 zero floor, limited containers). Events, campaigns and other
/// restock/MM paths use this single predicate so they never inject supply into
/// scarce or price-capped SKUs.
#[must_use]
pub const fn is_finite_or_scarce_supply(
    tier: Option<SupplyTier>,
    effective_base_units: u64,
) -> bool {
    is_finite_supply(tier, effective_base_units, false)
        || matches!(tier, Some(SupplyTier::Scarce))
        || effective_base_units <= 1
}

/// Supply tier derived from a `PriceBook` row's active listing quantity.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[repr(u8)]
pub enum SupplyTier {
    /// Tier 0: `quantity == 0` / illiquid (no live listing). Finite floor
    /// supply with no campaign/event restock in virtual mode.
    Finite = 0,
    /// Tier 1: `1..=5` active listings.
    Scarce = 1,
    /// Tier 2: `6..=20` active listings.
    Thin = 2,
    /// Tier 3: `21..=100` active listings.
    Moderate = 3,
    /// Tier 4: `101..=500` active listings.
    Deep = 4,
    /// Tier 5: `501+` active listings.
    Abundant = 5,
}

impl SupplyTier {
    /// All tiers in ascending order.
    pub const ALL: [Self; SUPPLY_TIER_COUNT] = [
        Self::Finite,
        Self::Scarce,
        Self::Thin,
        Self::Moderate,
        Self::Deep,
        Self::Abundant,
    ];

    /// Classifies a non-negative `PriceBook` quantity into its supply tier.
    ///
    /// Negative quantities (rejected by `validate_pricebook`) also map to
    /// [`Self::Finite`] defensively.
    #[must_use]
    pub const fn from_quantity(quantity: i64) -> Self {
        if quantity <= 0 {
            Self::Finite
        } else if quantity <= 5 {
            Self::Scarce
        } else if quantity <= 20 {
            Self::Thin
        } else if quantity <= 100 {
            Self::Moderate
        } else if quantity <= 500 {
            Self::Deep
        } else {
            Self::Abundant
        }
    }

    /// Numeric tier code (`0..=5`), also used for compact snapshot storage.
    #[must_use]
    pub const fn number(self) -> u8 {
        self as u8
    }

    /// Parses a numeric tier code (`0..=5`).
    #[must_use]
    pub const fn from_number(number: u8) -> Option<Self> {
        match number {
            0 => Some(Self::Finite),
            1 => Some(Self::Scarce),
            2 => Some(Self::Thin),
            3 => Some(Self::Moderate),
            4 => Some(Self::Deep),
            5 => Some(Self::Abundant),
            _ => None,
        }
    }

    /// Stable lowercase label (`finite`, `scarce`, …).
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Finite => "finite",
            Self::Scarce => "scarce",
            Self::Thin => "thin",
            Self::Moderate => "moderate",
            Self::Deep => "deep",
            Self::Abundant => "abundant",
        }
    }

    /// Whether this tier has finite floor supply and must not be restocked by
    /// campaigns or events in virtual mode.
    #[must_use]
    pub const fn is_finite(self) -> bool {
        matches!(self, Self::Finite)
    }

    /// Raw deterministic table stock units for one mapped SKU (uncapped;
    /// callers with price/rarity metadata must use [`Self::effective_base_units`]).
    #[must_use]
    pub const fn base_units(self, stackable: bool) -> u64 {
        let index = self as usize;
        if stackable {
            STACKABLE_BASE_UNITS[index]
        } else {
            UNIQUE_BASE_UNITS[index]
        }
    }

    /// Raw category-aware table stock units for one mapped SKU (uncapped;
    /// sticker stackables use the deeper sticker table).
    #[must_use]
    pub const fn base_units_for_category(self, stackable: bool, category: &str) -> u64 {
        let index = self as usize;
        if stackable && category_is_stickers(category) {
            STICKER_STACKABLE_BASE_UNITS[index]
        } else {
            self.base_units(stackable)
        }
    }

    /// Raw deterministic table target stock (`S*`) units (uncapped; price and
    /// rarity-aware callers must use [`Self::effective_target_units`]).
    #[must_use]
    pub const fn target_units(self, stackable: bool) -> u64 {
        effective_target_units(self.base_units(stackable))
    }

    /// Raw category-aware table target stock (`S*`) units (uncapped).
    #[must_use]
    pub const fn target_units_for_category(self, stackable: bool, category: &str) -> u64 {
        effective_target_units(self.base_units_for_category(stackable, category))
    }

    /// Effective virtual baseline stock units for one mapped SKU after tier,
    /// effective reference price and rarity caps.
    #[must_use]
    pub const fn effective_base_units(
        self,
        stackable: bool,
        category: &str,
        price_cents: i64,
        rarity_tier: i64,
    ) -> u64 {
        effective_base_units(self, stackable, category, price_cents, rarity_tier)
    }

    /// Effective virtual target stock (`S*`) units for one mapped SKU:
    /// `max(1, effective_baseline + 1)`.
    #[must_use]
    pub const fn effective_target_units(
        self,
        stackable: bool,
        category: &str,
        price_cents: i64,
        rarity_tier: i64,
    ) -> u64 {
        effective_target_units(effective_base_units(
            self,
            stackable,
            category,
            price_cents,
            rarity_tier,
        ))
    }
}

/// Price cap for effective baseline units at tiers `>= 1`.
///
/// `None` means no price cap (`< $1`). Prices are effective reference prices
/// in integer cents.
#[must_use]
pub const fn price_cap_units(price_cents: i64) -> Option<u64> {
    let mut index = 0;
    while index < PRICE_CAP_BANDS.len() {
        let (threshold, cap) = PRICE_CAP_BANDS[index];
        if price_cents >= threshold {
            return Some(cap);
        }
        index += 1;
    }
    None
}

/// Rarity cap for non-sticker items (`R == 5` -> 6, `R >= 6` -> 4).
///
/// Stickers are intentionally excluded because all stickers are high rarity.
/// Non-positive/unknown rarity tiers have no extra rarity cap.
#[must_use]
pub const fn rarity_cap_units(stackable: bool, category: &str, rarity_tier: i64) -> Option<u64> {
    if stackable && category_is_stickers(category) {
        return None;
    }
    if rarity_tier >= RARITY_TIER_ANCIENT {
        Some(RARITY_CAP_ANCIENT)
    } else if rarity_tier == RARITY_TIER_LEGENDARY {
        Some(RARITY_CAP_LEGENDARY)
    } else {
        None
    }
}

/// Applies the price and rarity caps to a raw baseline count.
#[must_use]
pub const fn capped_effective_units(
    raw_units: u64,
    stackable: bool,
    category: &str,
    price_cents: i64,
    rarity_tier: i64,
) -> u64 {
    let mut units = raw_units;
    if let Some(cap) = price_cap_units(price_cents)
        && units > cap
    {
        units = cap;
    }
    if let Some(cap) = rarity_cap_units(stackable, category, rarity_tier)
        && units > cap
    {
        units = cap;
    }
    units
}

/// Central effective baseline stock for one mapped SKU.
///
/// Tier 0 (`Finite`) always yields `0` units (finite floor; buybacks may add
/// supply). Tiers `1..=5` start from the class table and are capped by the
/// effective reference price and (for non-stickers) rarity tier.
#[must_use]
pub const fn effective_base_units(
    tier: SupplyTier,
    stackable: bool,
    category: &str,
    price_cents: i64,
    rarity_tier: i64,
) -> u64 {
    if tier.is_finite() {
        return 0;
    }
    capped_effective_units(
        tier.base_units_for_category(stackable, category),
        stackable,
        category,
        price_cents,
        rarity_tier,
    )
}

/// Effective baseline for deterministic unmapped fallback stock: applies the
/// same price and rarity caps to the seed-derived raw fallback count.
#[must_use]
pub const fn fallback_effective_units(
    raw_units: u64,
    stackable: bool,
    category: &str,
    price_cents: i64,
    rarity_tier: i64,
) -> u64 {
    let units = capped_effective_units(raw_units, stackable, category, price_cents, rarity_tier);
    if units == 0 { 1 } else { units }
}

/// Target stock `S*` derived from effective baseline: `max(1, base + 1)`.
#[must_use]
pub const fn effective_target_units(effective_base: u64) -> u64 {
    if effective_base == 0 {
        1
    } else {
        effective_base.saturating_add(1)
    }
}

impl fmt::Display for SupplyTier {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.label())
    }
}

impl Serialize for SupplyTier {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        serializer.serialize_u8(self.number())
    }
}

impl<'de> Deserialize<'de> for SupplyTier {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let raw = u8::deserialize(deserializer)?;
        Self::from_number(raw).ok_or_else(|| {
            D::Error::custom(format!(
                "invalid supply tier {raw} (expected 0..={})",
                SUPPLY_TIER_COUNT.saturating_sub(1)
            ))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::{
        LIMITED_CONTAINER_SKUS, STACKABLE_BASE_UNITS, STICKER_STACKABLE_BASE_UNITS,
        STICKER_STACKABLE_FALLBACK_RANGE, SUPPLY_TIER_COUNT, SupplyTier, UNIQUE_BASE_UNITS,
        capped_effective_units, effective_base_units, effective_target_units,
        fallback_effective_units, is_finite_or_scarce_supply, is_finite_supply,
        is_limited_container_sku, price_cap_units, rarity_cap_units,
    };

    #[test]
    fn tier_boundaries_match_plan_v6_quantities() {
        let cases = [
            (-1, SupplyTier::Finite),
            (0, SupplyTier::Finite),
            (1, SupplyTier::Scarce),
            (5, SupplyTier::Scarce),
            (6, SupplyTier::Thin),
            (20, SupplyTier::Thin),
            (21, SupplyTier::Moderate),
            (100, SupplyTier::Moderate),
            (101, SupplyTier::Deep),
            (500, SupplyTier::Deep),
            (501, SupplyTier::Abundant),
            (1_000_000_000, SupplyTier::Abundant),
        ];
        for (quantity, expected) in cases {
            assert_eq!(
                SupplyTier::from_quantity(quantity),
                expected,
                "quantity {quantity}"
            );
        }
    }

    #[test]
    fn tier_numbers_roundtrip_and_units_grow_strictly() {
        assert_eq!(SupplyTier::ALL.len(), SUPPLY_TIER_COUNT);
        assert_eq!(UNIQUE_BASE_UNITS, [0, 2, 3, 4, 6, 10]);
        assert_eq!(STACKABLE_BASE_UNITS, [0, 4, 8, 16, 36, 80]);
        let mut previous_unique = 0;
        let mut previous_stackable = 0;
        for (index, tier) in SupplyTier::ALL.into_iter().enumerate() {
            assert_eq!(usize::from(tier.number()), index);
            assert_eq!(SupplyTier::from_number(tier.number()), Some(tier));
            let unique = tier.base_units(false);
            let stackable = tier.base_units(true);
            if index == 0 {
                assert_eq!(unique, 0);
                assert_eq!(stackable, 0);
            } else {
                assert!(unique > previous_unique, "unique stock grows by tier");
                assert!(
                    stackable > previous_stackable,
                    "stackable stock grows by tier"
                );
            }
            assert_eq!(tier.target_units(false), effective_target_units(unique));
            assert_eq!(tier.target_units(true), effective_target_units(stackable));
            previous_unique = unique;
            previous_stackable = stackable;
        }
        assert_eq!(SupplyTier::from_number(6), None);
        assert!(SupplyTier::Finite.is_finite());
        assert!(!SupplyTier::Scarce.is_finite());
        assert_eq!(SupplyTier::Finite.label(), "finite");
    }

    #[test]
    fn sticker_category_uses_deeper_stackable_tiers_but_unique_tiers_unchanged() {
        assert_eq!(STICKER_STACKABLE_BASE_UNITS, [0, 8, 24, 64, 160, 400]);
        for (index, tier) in SupplyTier::ALL.into_iter().enumerate() {
            assert_eq!(
                tier.base_units_for_category(true, "stickers"),
                STICKER_STACKABLE_BASE_UNITS[index]
            );
            assert_eq!(
                tier.target_units_for_category(true, "stickers"),
                effective_target_units(STICKER_STACKABLE_BASE_UNITS[index])
            );
            // Unique tiers and non-sticker stackables keep the standard table.
            assert_eq!(
                tier.base_units_for_category(false, "stickers"),
                tier.base_units(false)
            );
            assert_eq!(
                tier.target_units_for_category(false, "stickers"),
                tier.target_units(false)
            );
            assert_eq!(
                tier.base_units_for_category(true, "rifles"),
                tier.base_units(true)
            );
            assert_eq!(
                tier.target_units_for_category(true, "rifles"),
                tier.target_units(true)
            );
            assert_eq!(
                tier.base_units_for_category(true, "sticker"),
                tier.base_units(true),
                "only the exact stickers category gets the deeper table"
            );
        }
    }

    #[test]
    fn price_caps_apply_band_boundaries_and_sub_dollar_is_uncapped() {
        let cases = [
            (100_000, Some(1)),
            (3_796_685, Some(1)),
            (99_999, Some(2)),
            (10_000, Some(2)),
            (9_999, Some(8)),
            (1_000, Some(8)),
            (999, Some(40)),
            (100, Some(40)),
            (99, None),
            (1, None),
            (0, None),
            (-5, None),
        ];
        for (price, expected) in cases {
            assert_eq!(price_cap_units(price), expected, "price {price}");
        }
    }

    #[test]
    fn rarity_caps_skip_stickers_and_only_tighten_high_rarity() {
        assert_eq!(rarity_cap_units(false, "rifles", 7), Some(4));
        assert_eq!(rarity_cap_units(false, "rifles", 6), Some(4));
        assert_eq!(rarity_cap_units(false, "rifles", 5), Some(6));
        assert_eq!(rarity_cap_units(false, "rifles", 4), None);
        assert_eq!(rarity_cap_units(false, "rifles", 0), None);
        assert_eq!(rarity_cap_units(false, "rifles", -1), None);
        // Stickers are excluded from rarity caps even at the top tiers.
        assert_eq!(rarity_cap_units(true, "stickers", 7), None);
        assert_eq!(rarity_cap_units(true, "stickers", 6), None);
        // Non-sticker stackables still receive rarity caps.
        assert_eq!(rarity_cap_units(true, "graffiti", 6), Some(4));
        assert_eq!(rarity_cap_units(true, "cases_capsules", 0), None);
    }

    #[test]
    fn effective_base_units_applies_table_price_and_rarity_caps() {
        // Tier 0 is always a finite zero-stock floor regardless of caps.
        for stackable in [false, true] {
            for category in ["stickers", "rifles", "graffiti"] {
                assert_eq!(
                    effective_base_units(SupplyTier::Finite, stackable, category, 1, 0),
                    0
                );
                assert_eq!(
                    effective_target_units(effective_base_units(
                        SupplyTier::Finite,
                        stackable,
                        category,
                        1,
                        0
                    )),
                    1
                );
            }
        }
        // Other stackables table: [0,4,8,16,36,80].
        let other = "cases_capsules";
        let expected = [0_u64, 4, 8, 16, 36, 80];
        for (tier, base) in SupplyTier::ALL.into_iter().zip(expected) {
            assert_eq!(
                effective_base_units(tier, true, other, 99, 0),
                base,
                "tier {tier}"
            );
            assert_eq!(
                effective_target_units(base),
                if base == 0 { 1 } else { base + 1 }
            );
        }
        // Sticker stackable table: [0,8,24,64,160,400] with no rarity cap.
        let expected = [0_u64, 8, 24, 64, 160, 400];
        for (tier, base) in SupplyTier::ALL.into_iter().zip(expected) {
            assert_eq!(
                effective_base_units(tier, true, "stickers", 99, 7),
                base,
                "tier {tier}"
            );
        }
        // Unique table: [0,2,3,4,6,10].
        let expected = [0_u64, 2, 3, 4, 6, 10];
        for (tier, base) in SupplyTier::ALL.into_iter().zip(expected) {
            assert_eq!(
                effective_base_units(tier, false, "rifles", 99, 0),
                base,
                "tier {tier}"
            );
        }
        // Price caps clamp table/tier values across all classes.
        assert_eq!(
            effective_base_units(SupplyTier::Abundant, true, "stickers", 100_000, 7),
            1
        );
        assert_eq!(
            effective_base_units(SupplyTier::Deep, true, "stickers", 10_000, 7),
            2
        );
        assert_eq!(
            effective_base_units(SupplyTier::Abundant, true, "stickers", 1_000, 7),
            8
        );
        assert_eq!(
            effective_base_units(SupplyTier::Abundant, true, "stickers", 100, 7),
            40
        );
        assert_eq!(
            effective_base_units(SupplyTier::Abundant, true, "stickers", 99, 7),
            400
        );
        // Rarity caps apply to non-sticker stackables and uniques.
        assert_eq!(
            effective_base_units(SupplyTier::Abundant, true, "graffiti", 99, 6),
            4
        );
        assert_eq!(
            effective_base_units(SupplyTier::Abundant, true, "graffiti", 99, 5),
            6
        );
        assert_eq!(
            effective_base_units(SupplyTier::Abundant, false, "rifles", 99, 6),
            4
        );
        assert_eq!(
            effective_base_units(SupplyTier::Abundant, false, "rifles", 99, 5),
            6
        );
        // Raw helper allows composing the caps before target derivation.
        assert_eq!(capped_effective_units(80, true, "agents", 1_738, 0), 8);
    }

    #[test]
    fn research_examples_match_owner_approved_model() {
        // Vox Eminor (Holo) Katowice 2014: t1, $37,966.85 -> 1 (target 2).
        let base = effective_base_units(SupplyTier::Scarce, true, "stickers", 3_796_685, 5);
        assert_eq!(base, 1);
        assert_eq!(effective_target_units(base), 2);
        // Autograph Capsule Dignitas Cologne 2016: t1, $32,471.51 -> 1.
        assert_eq!(
            effective_base_units(SupplyTier::Scarce, true, "cases_capsules", 3_247_151, 0),
            1
        );
        // Krakow 2017 Cobblestone: t2, $1,430.97 -> 1.
        assert_eq!(
            effective_base_units(SupplyTier::Thin, true, "cases_capsules", 143_097, 0),
            1
        );
        // Vox Eminor Cologne 2014: t2, $34.86 -> 8 (price band $10-$99).
        assert_eq!(
            effective_base_units(SupplyTier::Thin, true, "stickers", 3_486, 5),
            8
        );
        // Cheap abundant sticker: t5, $0.02 -> 400.
        assert_eq!(
            effective_base_units(SupplyTier::Abundant, true, "stickers", 2, 5),
            400
        );
        // Tier-0 normal sticker: $0.31 but no live listings -> 0 (target 1).
        let base = effective_base_units(SupplyTier::Finite, true, "stickers", 31, 5);
        assert_eq!(base, 0);
        assert_eq!(effective_target_units(base), 1);
        // Cheap abundant capsule: t5, $0.28 -> 80.
        assert_eq!(
            effective_base_units(SupplyTier::Abundant, true, "cases_capsules", 28, 0),
            80
        );
        // DreamHack 2014 Legends (Holo-Foil): t3, $817.70 -> 2.
        assert_eq!(
            effective_base_units(SupplyTier::Moderate, true, "cases_capsules", 81_770, 0),
            2
        );
        // AWP Dragon Lore FN: t1, $10,247.44 (rarity 6) -> 1.
        assert_eq!(
            effective_base_units(SupplyTier::Scarce, false, "rifles", 1_024_744, 6),
            1
        );
        // Butterfly Doppler FN: t2, $6,023.18 -> 1.
        assert_eq!(
            effective_base_units(SupplyTier::Thin, false, "knives", 602_318, 6),
            1
        );
        // Butterfly Blue Steel BS: t0 -> 0.
        assert_eq!(
            effective_base_units(SupplyTier::Finite, false, "knives", 9_529, 6),
            0
        );
        // AUG Storm BS: t5, $0.02 -> 10.
        assert_eq!(
            effective_base_units(SupplyTier::Abundant, false, "rifles", 2, 3),
            10
        );
        // Agent Blueberries Buckshot: t4, $17.38 -> 8 (price cap $10+).
        assert_eq!(
            effective_base_units(SupplyTier::Deep, true, "agents", 1_738, 4),
            8
        );
        // Agent Dragomir Sabre: t4, $8.96 -> 36 (under $10, rarity below cap).
        assert_eq!(
            effective_base_units(SupplyTier::Deep, true, "agents", 896, 4),
            36
        );
        // Cheap graffiti/patch/key/music kit (under $1) keeps table depth.
        assert_eq!(
            effective_base_units(SupplyTier::Abundant, true, "graffiti", 50, 4),
            80
        );
        assert_eq!(
            effective_base_units(SupplyTier::Deep, true, "keys", 250, 4),
            36
        );
        assert_eq!(
            effective_base_units(SupplyTier::Moderate, true, "patches", 50, 4),
            16
        );
    }

    #[test]
    fn fallback_caps_match_mapped_caps_and_sticker_range_is_smaller() {
        assert_eq!(STICKER_STACKABLE_FALLBACK_RANGE, (10, 60));
        // Raw fallback 60 with $34.86 price -> capped to 8.
        assert_eq!(fallback_effective_units(60, true, "stickers", 3_486, 5), 8);
        // Cheap fallback keeps range value; high price/rarity caps apply.
        assert_eq!(fallback_effective_units(35, true, "stickers", 50, 5), 35);
        assert_eq!(
            fallback_effective_units(35, true, "cases_capsules", 50, 0),
            35
        );
        assert_eq!(
            fallback_effective_units(35, true, "cases_capsules", 3_000_000, 0),
            1
        );
        assert_eq!(fallback_effective_units(6, false, "rifles", 50, 6), 4);
        assert_eq!(fallback_effective_units(6, false, "rifles", 50, 5), 6);
        // Fallback raw 0 is clamped to the one-unit minimum.
        assert_eq!(fallback_effective_units(0, true, "stickers", 0, 0), 1);
        assert_eq!(fallback_effective_units(0, false, "rifles", -100, 7), 1);
        // Fallback target is always effective + 1 (at least 1) and saturates.
        assert_eq!(effective_target_units(0), 1);
        assert_eq!(effective_target_units(1), 2);
        assert_eq!(effective_target_units(8), 9);
        assert_eq!(effective_target_units(u64::MAX), u64::MAX);
    }

    #[test]
    fn limited_container_classification_lists_exactly_the_ten_full_catalog_skus() {
        assert_eq!(LIMITED_CONTAINER_SKUS.len(), 10);
        let mut unique = LIMITED_CONTAINER_SKUS.to_vec();
        unique.sort_unstable();
        unique.dedup();
        assert_eq!(unique.len(), LIMITED_CONTAINER_SKUS.len());
        for sku in LIMITED_CONTAINER_SKUS {
            assert!(
                is_limited_container_sku(sku, true, "cases_capsules"),
                "{sku} must classify as a limited container"
            );
            assert!(!is_limited_container_sku(sku, false, "cases_capsules"));
            assert!(!is_limited_container_sku(sku, true, "stickers"));
        }
        assert!(!is_limited_container_sku(
            "crate-4273_stack",
            true,
            "cases_capsules"
        ));
        assert!(!is_limited_container_sku(
            "sticker-34_stack",
            true,
            "stickers"
        ));
    }

    #[test]
    fn finite_and_scarce_predicates_cover_tier0_price_caps_and_limited() {
        assert!(is_finite_supply(Some(SupplyTier::Finite), 0, false));
        assert!(is_finite_supply(None, 0, false));
        assert!(is_finite_supply(None, 1, true));
        assert!(!is_finite_supply(None, 1, false));
        assert!(!is_finite_supply(Some(SupplyTier::Abundant), 1, false));

        assert!(is_finite_or_scarce_supply(Some(SupplyTier::Finite), 0));
        assert!(is_finite_or_scarce_supply(Some(SupplyTier::Scarce), 8));
        assert!(is_finite_or_scarce_supply(None, 1));
        assert!(is_finite_or_scarce_supply(Some(SupplyTier::Abundant), 1));
        assert!(!is_finite_or_scarce_supply(Some(SupplyTier::Abundant), 8));
        assert!(!is_finite_or_scarce_supply(Some(SupplyTier::Thin), 3));
        assert!(!is_finite_or_scarce_supply(None, 10));
    }

    #[test]
    fn tier_serialization_is_compact_numeric_and_rejects_invalid_codes() {
        let encoded = serde_json::to_string(&SupplyTier::Abundant).expect("serialize tier");
        assert_eq!(encoded, "5");
        let decoded: SupplyTier = serde_json::from_str("0").expect("deserialize tier");
        assert_eq!(decoded, SupplyTier::Finite);
        let err = serde_json::from_str::<SupplyTier>("6").expect_err("invalid tier code");
        assert!(err.to_string().contains("invalid supply tier 6"), "{err}");
    }
}
