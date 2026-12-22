//! Pure regime-adjusted clearance weighting and discount helpers.

use crate::vault::meta::ClearanceCandidate;

/// Regime-adjusted clearance candidate weight. Fear/crash markets favor
/// clearing the deepest overstock, while bull/euphoria clear the smallest
/// overhang first; calm keeps the base overstock ranking.
#[must_use]
pub(super) fn regime_weight_bps(candidate: &ClearanceCandidate, regime: &str) -> i64 {
    let days = i64::try_from(candidate.days_of_supply)
        .unwrap_or(i64::MAX)
        .clamp(1, 365);
    let stock = i64::try_from(candidate.stock_units)
        .unwrap_or(i64::MAX)
        .clamp(1, 10_000);
    let base = 1_000i64
        .saturating_add(days.saturating_mul(10))
        .saturating_add(stock / 10);
    match regime {
        "fear" | "crash" => base
            .saturating_mul(2)
            .saturating_add(days.saturating_mul(days).min(200_000)),
        "bull" | "euphoria" => (1_000_000i64 / days.saturating_mul(stock / 10 + 1).max(1)).max(1),
        "recovery" => base.saturating_add(days.saturating_mul(5)),
        _ => base,
    }
}

/// Regime-adjusted clearance discount in bps (clamped 100..9000).
#[must_use]
pub(super) fn regime_discount_bps(base_discount_bps: i64, regime: &str) -> i64 {
    let delta = match regime {
        "fear" => 400,
        "crash" => 700,
        "recovery" => 200,
        "bull" => -100,
        "euphoria" => -200,
        _ => 0,
    };
    base_discount_bps.saturating_add(delta).clamp(100, 9_000)
}

impl crate::world::World {
    /// Regime-adjusted clearance candidate weight. Fear/crash markets favor
    /// clearing the deepest overstock, while bull/euphoria clear the smallest
    /// overhang first; calm keeps the base overstock ranking.
    #[must_use]
    pub fn vault_promo_regime_weight_bps(
        &self,
        candidate: &ClearanceCandidate,
        regime: &str,
    ) -> i64 {
        regime_weight_bps(candidate, regime)
    }

    /// Regime-adjusted clearance discount in bps (clamped 100..9000).
    #[must_use]
    pub fn vault_promo_regime_discount_bps(&self, base_discount_bps: i64, regime: &str) -> i64 {
        regime_discount_bps(base_discount_bps, regime)
    }
}

#[cfg(test)]
mod tests {
    use super::{regime_discount_bps, regime_weight_bps};
    use crate::vault::meta::ClearanceCandidate;

    fn candidate(days: u64, stock: u64) -> ClearanceCandidate {
        ClearanceCandidate {
            sku: "sku-test".to_string(),
            category: "rifles".to_string(),
            reason: "overstock".to_string(),
            days_of_supply: days,
            stock_units: stock,
            soft_cap_units: 10,
            suggested_discount_bps: 2_000,
        }
    }

    #[test]
    fn regime_weight_matches_each_branch_and_clamps_inputs() {
        let normal = candidate(10, 100);
        // base = 1_000 + 10*10 + 100/10 = 1_110.
        assert_eq!(regime_weight_bps(&normal, "calm"), 1_110);
        assert_eq!(regime_weight_bps(&normal, "fear"), 2_320);
        assert_eq!(regime_weight_bps(&normal, "crash"), 2_320);
        assert_eq!(regime_weight_bps(&normal, "recovery"), 1_160);
        assert_eq!(regime_weight_bps(&normal, "bull"), 9_090);
        assert_eq!(regime_weight_bps(&normal, "euphoria"), 9_090);

        // Days clamp to 1..365 and stock clamps to 1..10_000.
        assert_eq!(regime_weight_bps(&candidate(0, 0), "calm"), 1_010);
        assert_eq!(regime_weight_bps(&candidate(1_000, 99_999), "bull"), 2);
        assert_eq!(regime_weight_bps(&candidate(365, 10_000), "bull"), 2);
    }

    #[test]
    fn regime_discount_applies_delta_and_clamps_range() {
        assert_eq!(regime_discount_bps(2_000, "fear"), 2_400);
        assert_eq!(regime_discount_bps(2_000, "crash"), 2_700);
        assert_eq!(regime_discount_bps(2_000, "recovery"), 2_200);
        assert_eq!(regime_discount_bps(2_000, "bull"), 1_900);
        assert_eq!(regime_discount_bps(2_000, "euphoria"), 1_800);
        assert_eq!(regime_discount_bps(2_000, "calm"), 2_000);
        assert_eq!(regime_discount_bps(50, "fear"), 450);
        assert_eq!(regime_discount_bps(-500, "fear"), 100);
        assert_eq!(regime_discount_bps(9_000, "crash"), 9_000);
    }
}
