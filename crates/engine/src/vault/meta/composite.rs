//! Pure composite popularity and tick smoothing math extracted from
//! [`super::tick::update_vault_meta_tick`].

use std::collections::HashMap;

use crate::catalog_index::CatalogIndex;
use crate::valuation::mul_div_sat;
use crate::vault::state::{MetaState, SkuVaultState};

use super::state::{MAX_POPULARITY_BPS, MIN_POPULARITY_BPS, NEUTRAL_BPS};

/// One mean-reversion step toward [`NEUTRAL_BPS`], preserving the historical
/// minimum step of one bp.
#[must_use]
pub(super) fn mean_revert_popularity(value: i64) -> i64 {
    let diff = NEUTRAL_BPS - value;
    if diff == 0 {
        return value;
    }
    let mut step = diff / 256;
    if step == 0 {
        step = diff.signum();
    }
    value
        .saturating_add(step)
        .clamp(MIN_POPULARITY_BPS, MAX_POPULARITY_BPS)
}

/// Whether every popularity map is at the neutral baseline.
#[must_use]
pub(super) fn all_popularity_neutral(meta: &MetaState) -> bool {
    meta.category_bps
        .values()
        .all(|value| *value == NEUTRAL_BPS)
        && meta
            .collection_bps
            .values()
            .all(|value| *value == NEUTRAL_BPS)
        && meta.family_bps.values().all(|value| *value == NEUTRAL_BPS)
        && meta.weapon_bps.values().all(|value| *value == NEUTRAL_BPS)
}

/// Composite popularity in bps: the saturating average of the present
/// category, collection, family and weapon components.
#[must_use]
pub(super) fn composite_popularity_bps(
    meta: &MetaState,
    category: &str,
    collection: Option<&str>,
    family: &str,
    weapon: Option<&str>,
) -> i64 {
    let mut sum = meta
        .category_bps
        .get(category)
        .copied()
        .unwrap_or(NEUTRAL_BPS);
    let mut count = 1i64;
    if let Some(collection) = collection {
        sum = sum.saturating_add(
            meta.collection_bps
                .get(collection)
                .copied()
                .unwrap_or(NEUTRAL_BPS),
        );
        count += 1;
    }
    sum = sum.saturating_add(meta.family_bps.get(family).copied().unwrap_or(NEUTRAL_BPS));
    count += 1;
    if let Some(weapon) = weapon {
        sum = sum.saturating_add(meta.weapon_bps.get(weapon).copied().unwrap_or(NEUTRAL_BPS));
        count += 1;
    }
    sum / count.max(1)
}

/// Computes one composite popularity value per catalog base item.
#[must_use]
pub(super) fn composite_by_base<'a>(
    catalog: &'a CatalogIndex,
    meta: &MetaState,
) -> HashMap<&'a str, i64> {
    let mut map = HashMap::with_capacity(catalog.bases.len());
    for (base_id, base) in &catalog.bases {
        map.insert(
            base_id.as_str(),
            composite_popularity_bps(
                meta,
                &base.category,
                base.collection.as_deref(),
                base_id,
                base.weapon.as_deref(),
            ),
        );
    }
    map
}

/// Windowed sold units over the 24h cutoff (`at_ms > cutoff`).
#[must_use]
pub(super) fn sold_24h(state: &SkuVaultState, cutoff: i64) -> u64 {
    state
        .recent_sales
        .iter()
        .filter(|sample| sample.at_ms > cutoff)
        .map(|sample| sample.qty)
        .fold(0u64, u64::saturating_add)
}

/// Velocity contribution to demand in bps.
#[must_use]
pub(super) fn velocity_delta_bps(sold_24h: u64, target_units: i64) -> i64 {
    let velocity = mul_div_sat(
        i64::try_from(sold_24h.min(10_000))
            .unwrap_or(0)
            .saturating_mul(4_000),
        1,
        target_units,
    )
    .clamp(0, 4_000);
    if sold_24h == 0 {
        -500
    } else {
        velocity.saturating_sub(1_000)
    }
}

/// Market momentum contribution to demand in bps.
#[must_use]
pub(super) fn momentum_bps(fvm: i64, reference: i64) -> i64 {
    mul_div_sat(fvm.saturating_sub(reference), 10_000, reference.max(1)).clamp(-2_000, 2_000)
}

/// Next smoothed demand score after applying composite, velocity and momentum.
#[must_use]
pub(super) fn next_demand_bps(
    composite: i64,
    current_demand: i64,
    sold_24h: u64,
    target_units: i64,
    fvm: i64,
    reference: i64,
) -> i64 {
    let velocity_delta = velocity_delta_bps(sold_24h, target_units);
    let momentum = momentum_bps(fvm, reference);
    let target_demand = composite
        .saturating_add(velocity_delta)
        .saturating_add(momentum)
        .clamp(4_000, 20_000);
    let diff = target_demand.saturating_sub(current_demand);
    let mut step = diff / 16;
    if step == 0 && diff != 0 {
        step = diff.signum();
    }
    current_demand.saturating_add(step).clamp(4_000, 20_000)
}

/// Base stock target units for a catalog liquidity tier.
#[must_use]
pub(super) fn base_target_units(liquidity_tier: &str, high: u64, medium: u64, low: u64) -> u64 {
    match liquidity_tier {
        "high" => high,
        "medium" => medium,
        "low" => low,
        _ => 6,
    }
}

/// Demand-scaled desired `S*` in micro-units.
#[must_use]
pub(super) fn desired_target_units_micro(base_units: u64, demand_bps: i64) -> i64 {
    mul_div_sat(
        i64::try_from(base_units)
            .unwrap_or(6)
            .saturating_mul(1_000_000),
        demand_bps,
        10_000,
    )
    .max(1_000_000)
}

/// Next smoothed `S*` in micro-units (steps by at most 1/64 of the gap).
#[must_use]
pub(super) fn next_target_units_micro(
    current_target_units_micro: i64,
    base_units: u64,
    demand_bps: i64,
) -> i64 {
    let desired_micro = desired_target_units_micro(base_units, demand_bps);
    let current = current_target_units_micro.max(1_000_000);
    let desired = desired_micro.max(1_000_000);
    let target_diff = desired.saturating_sub(current);
    let target_step = match target_diff.cmp(&0) {
        std::cmp::Ordering::Greater => (target_diff / 64).max(1),
        std::cmp::Ordering::Less => (target_diff / 64).min(-1),
        std::cmp::Ordering::Equal => 0,
    };
    current.saturating_add(target_step).max(1_000_000)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mean_reversion_matches_neutral_floor_and_min_step() {
        assert_eq!(mean_revert_popularity(NEUTRAL_BPS), NEUTRAL_BPS);
        assert_eq!(mean_revert_popularity(NEUTRAL_BPS + 1), NEUTRAL_BPS);
        assert_eq!(mean_revert_popularity(NEUTRAL_BPS - 1), NEUTRAL_BPS);
        assert_eq!(mean_revert_popularity(15_000), 14_981);
        assert_eq!(mean_revert_popularity(5_000), 5_019);
        assert_eq!(mean_revert_popularity(1_000), MIN_POPULARITY_BPS);
        assert_eq!(mean_revert_popularity(1_000_000), MAX_POPULARITY_BPS);
    }

    #[test]
    fn composite_averages_present_components_with_neutral_fallbacks() {
        let mut meta = MetaState::default();
        meta.category_bps.insert("rifles".to_string(), 15_000);
        meta.collection_bps
            .insert("collection-a".to_string(), 11_000);
        meta.family_bps.insert("base-a".to_string(), 9_000);
        meta.weapon_bps.insert("ak-47".to_string(), 13_000);
        assert_eq!(
            composite_popularity_bps(
                &meta,
                "rifles",
                Some("collection-a"),
                "base-a",
                Some("ak-47")
            ),
            12_000
        );
        assert_eq!(
            composite_popularity_bps(&meta, "rifles", None, "base-a", None),
            12_000
        );
        assert_eq!(
            composite_popularity_bps(&meta, "missing", Some("missing"), "missing", None),
            NEUTRAL_BPS
        );

        meta.category_bps.insert("rifles".to_string(), i64::MAX);
        meta.family_bps.insert("base-a".to_string(), i64::MAX);
        assert_eq!(
            composite_popularity_bps(&meta, "rifles", None, "base-a", None),
            i64::MAX / 2
        );
    }

    #[test]
    fn all_neutral_checks_every_map() {
        let mut meta = MetaState::default();
        assert!(all_popularity_neutral(&meta));
        meta.category_bps.insert("rifles".to_string(), NEUTRAL_BPS);
        assert!(all_popularity_neutral(&meta));
        meta.weapon_bps.insert("awp".to_string(), NEUTRAL_BPS + 1);
        assert!(!all_popularity_neutral(&meta));
    }

    #[test]
    fn sold_window_excludes_cutoff_and_saturates() {
        let mut state = SkuVaultState::default();
        state.recent_sales = vec![
            crate::vault::state::SaleSample { at_ms: 99, qty: 5 },
            crate::vault::state::SaleSample { at_ms: 100, qty: 1 },
            crate::vault::state::SaleSample {
                at_ms: 101,
                qty: u64::MAX,
            },
            crate::vault::state::SaleSample { at_ms: 102, qty: 2 },
        ];
        assert_eq!(sold_24h(&state, 100), u64::MAX);
        assert_eq!(sold_24h(&state, 101), 2);
    }

    #[test]
    fn demand_and_target_smoothing_match_exact_rounding() {
        assert_eq!(velocity_delta_bps(0, 5), -500);
        assert_eq!(velocity_delta_bps(100, 1), 3_000);
        assert_eq!(momentum_bps(110, 100), 1_000);
        assert_eq!(momentum_bps(90, 100), -1_000);
        assert_eq!(momentum_bps(100, 100), 0);

        assert_eq!(next_demand_bps(10_000, 10_000, 0, 5, 100, 100), 9_969);
        assert_eq!(next_demand_bps(10_000, 10_000, 100, 1, 100, 100), 10_187);
        assert_eq!(next_demand_bps(30_000, 20_000, 0, 1, 100, 100), 20_000);

        assert_eq!(base_target_units("high", 8, 6, 4), 8);
        assert_eq!(base_target_units("medium", 8, 6, 4), 6);
        assert_eq!(base_target_units("low", 8, 6, 4), 4);
        assert_eq!(base_target_units("other", 8, 6, 4), 6);
        assert_eq!(desired_target_units_micro(6, 10_000), 6_000_000);
        assert_eq!(desired_target_units_micro(6, 5_000), 3_000_000);
        assert_eq!(desired_target_units_micro(6, 1), 1_000_000);
        assert_eq!(next_target_units_micro(1_000_000, 6, 10_000), 1_078_125);
        assert_eq!(next_target_units_micro(6_000_000, 6, 5_000), 5_953_125);
        assert_eq!(next_target_units_micro(3_000_000, 6, 5_000), 3_000_000);
        assert_eq!(next_target_units_micro(1_000_000, 0, 10_000), 1_000_000);
        assert_eq!(next_target_units_micro(500_000, 1, 1), 1_000_000);
    }
}
