//! Display projection for deterministic float percentile / rare-float badges.
//!
//! All thresholds and percentile rounding come from the engine helper
//! (`engine::vault::floats`) so market, vault, inventory, containers and the
//! Hall of Fame never diverge on badge names or boundaries.

use engine::vault::{FloatRarity, float_rarity_for_bounds};

/// Projected float metadata used by read DTOs.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(crate) struct FloatViewFields {
    /// Normalized percentile in bps (`0..=10_000`).
    pub percentile_bps: Option<i64>,
    /// Best rare-float tier key, if any.
    pub tier: Option<String>,
    /// Deterministic rare-float achievement badges.
    pub badges: Vec<String>,
}

impl From<FloatRarity> for FloatViewFields {
    fn from(rarity: FloatRarity) -> Self {
        Self {
            percentile_bps: Some(rarity.percentile_bps),
            tier: rarity.tier,
            badges: rarity.badges,
        }
    }
}

impl FloatViewFields {
    /// Empty metadata for stackables / rows without a float.
    #[must_use]
    pub(crate) fn empty() -> Self {
        Self::default()
    }

    /// Projects an optional instance float against its SKU variant bounds.
    #[must_use]
    pub(crate) fn optional(
        float_micro: Option<i64>,
        min_float_micro: Option<i64>,
        max_float_micro: Option<i64>,
    ) -> Self {
        float_micro.map_or_else(Self::empty, |float| {
            float_rarity_for_bounds(float, min_float_micro, max_float_micro).into()
        })
    }
}
