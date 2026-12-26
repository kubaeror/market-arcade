//! Display projection for deterministic float percentile / rare-float badges.
//!
//! All thresholds and percentile rounding come from the engine helper
//! (`engine::vault::floats`) so market, vault, inventory, containers and the
//! Hall of Fame never diverge on badge names or boundaries.

use engine::catalog_index::SkuMeta;
use engine::vault::unique::sku_is_floatless_unique;
use engine::vault::{FloatRarity, float_rarity_for_bounds};

/// Projected float metadata used by read DTOs.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(crate) struct FloatViewFields {
    /// Whether the SKU is floatless unique (no float/pattern attributes).
    pub floatless: bool,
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
            floatless: false,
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

    /// Explicit floatless metadata: suppresses percentile/tier/badges and
    /// tells clients not to render a fake `0.0000` float.
    #[must_use]
    pub(crate) fn floatless() -> Self {
        Self {
            floatless: true,
            ..Self::default()
        }
    }

    /// Projects an optional instance float against its SKU variant bounds,
    /// suppressing all float metadata for floatless unique SKUs.
    #[must_use]
    pub(crate) fn for_sku(
        float_micro: Option<i64>,
        meta: Option<&SkuMeta>,
        min_float_micro: Option<i64>,
        max_float_micro: Option<i64>,
    ) -> Self {
        if meta.is_some_and(sku_is_floatless_unique) {
            return Self::floatless();
        }
        float_micro.map_or_else(Self::empty, |float| {
            float_rarity_for_bounds(float, min_float_micro, max_float_micro).into()
        })
    }

    /// Effective float in micro-units for display: `None` for floatless rows.
    #[must_use]
    pub(crate) fn display_float_micro(&self, float_micro: Option<i64>) -> Option<i64> {
        if self.floatless { None } else { float_micro }
    }
}
