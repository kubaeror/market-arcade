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
//! (unique instances vs stackable units; sticker stackables use the deeper
//! `[200, 400, 800, 1600, 3200, 6400]` table) and a slightly higher target
//! stock (`baseline + 1`) so the initial derived intake state stays `Open`
//! with a small scarcity pressure. Unmapped sticker stackables use the
//! deterministic `200..=800` fallback stock with a matching category-aware
//! fallback target (`fallback baseline + 1`), never catalog-tier targets;
//! other unmapped/missing rows keep the existing seed-derived stock ranges and
//! configured catalog-tier targets unchanged. Curated (<6,000 SKUs) worlds
//! never use virtual stock, so their behavior is unchanged even when tier
//! metadata is persisted.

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

const UNIQUE_BASE_UNITS: [u64; SUPPLY_TIER_COUNT] = [1, 2, 3, 4, 6, 10];
const STACKABLE_BASE_UNITS: [u64; SUPPLY_TIER_COUNT] = [1, 4, 8, 16, 36, 80];
const STICKER_STACKABLE_BASE_UNITS: [u64; SUPPLY_TIER_COUNT] = [200, 400, 800, 1_600, 3_200, 6_400];

/// Catalog category id for stickers, which use deeper virtual supply.
pub const STICKER_CATEGORY: &str = "stickers";

/// Deterministic fallback stock range `[min, max]` for unmapped sticker SKUs.
pub const STICKER_STACKABLE_FALLBACK_RANGE: (u64, u64) = (200, 800);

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

    /// Deterministic virtual baseline stock units for one mapped SKU.
    #[must_use]
    pub const fn base_units(self, stackable: bool) -> u64 {
        let index = self as usize;
        if stackable {
            STACKABLE_BASE_UNITS[index]
        } else {
            UNIQUE_BASE_UNITS[index]
        }
    }

    /// Deterministic virtual baseline stock units for one mapped SKU,
    /// category-aware: sticker stackables use the deeper sticker table while
    /// every other category and unique SKU keeps its existing baseline.
    #[must_use]
    pub const fn base_units_for_category(self, stackable: bool, category: &str) -> u64 {
        let index = self as usize;
        if stackable && category_is_stickers(category) {
            STICKER_STACKABLE_BASE_UNITS[index]
        } else {
            self.base_units(stackable)
        }
    }

    /// Deterministic virtual target stock (`S*`) units for one mapped SKU.
    ///
    /// One unit above the baseline keeps the initial derived intake state
    /// `Open` for every tier (including tier 0) while preserving a mild
    /// scarcity signal in quotes.
    #[must_use]
    pub const fn target_units(self, stackable: bool) -> u64 {
        self.base_units(stackable).saturating_add(1)
    }

    /// Category-aware deterministic virtual target stock (`S*`) units: one
    /// unit above the category-aware baseline so the initial derived intake
    /// state stays `Open`.
    #[must_use]
    pub const fn target_units_for_category(self, stackable: bool, category: &str) -> u64 {
        self.base_units_for_category(stackable, category)
            .saturating_add(1)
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
    use super::{STICKER_STACKABLE_BASE_UNITS, SUPPLY_TIER_COUNT, SupplyTier};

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
        let mut previous_unique = 0;
        let mut previous_stackable = 0;
        for (index, tier) in SupplyTier::ALL.into_iter().enumerate() {
            assert_eq!(usize::from(tier.number()), index);
            assert_eq!(SupplyTier::from_number(tier.number()), Some(tier));
            let unique = tier.base_units(false);
            let stackable = tier.base_units(true);
            assert!(unique > previous_unique, "unique stock grows by tier");
            assert!(
                stackable > previous_stackable,
                "stackable stock grows by tier"
            );
            assert_eq!(tier.target_units(false), unique + 1);
            assert_eq!(tier.target_units(true), stackable + 1);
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
        assert_eq!(
            STICKER_STACKABLE_BASE_UNITS,
            [200, 400, 800, 1_600, 3_200, 6_400]
        );
        for (index, tier) in SupplyTier::ALL.into_iter().enumerate() {
            assert_eq!(
                tier.base_units_for_category(true, "stickers"),
                STICKER_STACKABLE_BASE_UNITS[index]
            );
            assert_eq!(
                tier.target_units_for_category(true, "stickers"),
                STICKER_STACKABLE_BASE_UNITS[index] + 1
            );
            // Unique tiers and non-sticker stackables keep the existing table.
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
    fn tier_serialization_is_compact_numeric_and_rejects_invalid_codes() {
        let encoded = serde_json::to_string(&SupplyTier::Abundant).expect("serialize tier");
        assert_eq!(encoded, "5");
        let decoded: SupplyTier = serde_json::from_str("0").expect("deserialize tier");
        assert_eq!(decoded, SupplyTier::Finite);
        let err = serde_json::from_str::<SupplyTier>("6").expect_err("invalid tier code");
        assert!(err.to_string().contains("invalid supply tier 6"), "{err}");
    }
}
