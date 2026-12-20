//! Per-profile rolling intake quotas, Mina Priority bonus and buyback
//! availability snapshots.

use std::collections::BTreeMap;

use domain::enums::ContactId;

use super::{BuybackAvailability, DAY_MS, IntakeState, MAX_QUOTA_SAMPLES, QuotaSummary};
use crate::error::WorldError;
use crate::valuation::mul_div_sat;
use crate::vault::state::QuotaUsage;

impl crate::world::World {
    /// Per-profile quota limits, including Mina's `Intake Priority` bonus.
    #[must_use]
    pub fn vault_quota_limits(&self, profile_id: &str) -> QuotaSummary {
        let quota = &self.rules.vault.intake.quota;
        let profile = self.profile(profile_id);
        let difficulty = profile.map_or("standard", |p| p.difficulty.as_str());
        let capacity = self
            .rules
            .difficulties
            .get(difficulty)
            .map_or(1_000_000, |a| {
                a.intake_capacity_multiplier_micro.max(1_000_000 / 2)
            });
        let content_bonus = crate::progression::perks::intake_priority_bonus_bps(self, profile_id);
        let mina_bonus_bps = if profile.is_some_and(|_| content_bonus > 0) {
            content_bonus
        } else {
            profile.map_or(0, |profile| {
                let Some(state) = profile.contacts.get(&ContactId::MinaPark) else {
                    return 0;
                };
                if !state.unlocked {
                    return 0;
                }
                let bonuses = &quota.mina_priority_bps;
                let index = if state.level >= 4 {
                    bonuses.len().saturating_sub(1)
                } else if state.level >= 2 {
                    0
                } else {
                    return 0;
                };
                i64::try_from(bonuses.get(index).copied().unwrap_or(0)).unwrap_or(0)
            })
        };
        let macro_quota = self
            .vault_intake_quota_multiplier_bps()
            .clamp(2_500, 10_000);
        let base_units = i64::try_from(quota.base_units_per_window).unwrap_or(100);
        let scaled_units = mul_div_sat(base_units, capacity, 1_000_000);
        let boosted_units = mul_div_sat(
            mul_div_sat(scaled_units, 10_000 + mina_bonus_bps, 10_000),
            macro_quota,
            10_000,
        );
        let limit_units = u64::try_from(boosted_units.max(1)).unwrap_or(1);
        let limit_value_cents = mul_div_sat(
            mul_div_sat(
                mul_div_sat(
                    quota.base_value_cents_per_window.max(1),
                    capacity,
                    1_000_000,
                ),
                10_000 + mina_bonus_bps,
                10_000,
            ),
            macro_quota,
            10_000,
        )
        .max(1);
        let per_sku = mul_div_sat(
            mul_div_sat(
                i64::try_from(quota.per_sku_units_per_window).unwrap_or(40),
                capacity,
                1_000_000,
            ),
            macro_quota,
            10_000,
        )
        .max(1);
        let now = self.world_time_ms;
        let window = i64::try_from(quota.window_ms).unwrap_or(DAY_MS).max(1);
        let cutoff = now.saturating_sub(window);
        let entries = self.vault.quotas.get(profile_id);
        let mut used_units = 0u64;
        let mut used_value_cents = 0i64;
        let mut used_sku_units = BTreeMap::new();
        let mut oldest: Option<i64> = None;
        if let Some(entries) = entries {
            for entry in entries {
                if entry.at_ms <= cutoff {
                    continue;
                }
                used_units = used_units.saturating_add(entry.units);
                used_value_cents = used_value_cents.saturating_add(entry.value_cents);
                *used_sku_units.entry(entry.sku.clone()).or_insert(0) += entry.units;
                oldest = Some(oldest.map_or(entry.at_ms, |old| old.min(entry.at_ms)));
            }
        }
        QuotaSummary {
            used_units,
            used_value_cents,
            used_sku_units,
            limit_units,
            limit_value_cents,
            per_sku_limit_units: u64::try_from(per_sku).unwrap_or(1),
            mina_bonus_bps,
            window_ms: window,
            reset_at_ms: oldest.map(|at| at.saturating_add(window)),
        }
    }

    /// Effective per-SKU quota limit, scaled during `REOPENING`.
    #[must_use]
    pub fn vault_sku_quota_limit(&self, summary: &QuotaSummary, sku: &str) -> u64 {
        let base = summary.per_sku_limit_units;
        let reopening = self
            .vault
            .skus
            .get(sku)
            .is_some_and(|state| state.intake_state == IntakeState::Reopening);
        if reopening {
            let factor =
                i64::try_from(self.rules.vault.intake.states.reopen_quota_bps).unwrap_or(3_500);
            u64::try_from(mul_div_sat(
                i64::try_from(base).unwrap_or(1),
                factor,
                10_000,
            ))
            .unwrap_or(1)
            .max(1)
        } else {
            base
        }
    }

    /// Checks that a profile can buy back `units` of `sku` worth `value_cents`.
    ///
    /// # Errors
    ///
    /// Returns [`WorldError::VaultQuotaExceeded`] with a scope/remaining hint.
    pub fn check_vault_quota(
        &self,
        profile_id: &str,
        sku: &str,
        units: u64,
        value_cents: i64,
    ) -> Result<(), WorldError> {
        let summary = self.vault_quota_limits(profile_id);
        let remaining_units = summary.limit_units.saturating_sub(summary.used_units);
        if units > remaining_units {
            return Err(WorldError::VaultQuotaExceeded {
                scope: "units".to_string(),
                remaining: remaining_units,
            });
        }
        let remaining_value = summary
            .limit_value_cents
            .saturating_sub(summary.used_value_cents)
            .max(0);
        if value_cents > remaining_value {
            return Err(WorldError::VaultQuotaExceeded {
                scope: "value".to_string(),
                remaining: u64::try_from(remaining_value.max(0)).unwrap_or(0),
            });
        }
        let sku_limit = self.vault_sku_quota_limit(&summary, sku);
        let used_sku = summary.used_sku_units.get(sku).copied().unwrap_or(0);
        let remaining_sku = sku_limit.saturating_sub(used_sku);
        if units > remaining_sku {
            return Err(WorldError::VaultQuotaExceeded {
                scope: "sku_units".to_string(),
                remaining: remaining_sku,
            });
        }
        Ok(())
    }

    /// Records a successful buyback in the profile's rolling quota.
    pub fn record_vault_quota(
        &mut self,
        profile_id: &str,
        sku: &str,
        units: u64,
        value_cents: i64,
    ) {
        let window = i64::try_from(self.rules.vault.intake.quota.window_ms)
            .unwrap_or(DAY_MS)
            .max(1);
        let now = self.world_time_ms;
        let cutoff = now.saturating_sub(window);
        let entries = self.vault.quotas.entry(profile_id.to_string()).or_default();
        entries.retain(|entry| entry.at_ms > cutoff);
        entries.push(QuotaUsage {
            at_ms: now,
            sku: sku.to_string(),
            units,
            value_cents,
        });
        if entries.len() > MAX_QUOTA_SAMPLES {
            let overflow = entries.len() - MAX_QUOTA_SAMPLES;
            entries.drain(0..overflow);
        }
    }

    /// Prunes expired rolling quota entries for all profiles.
    pub fn prune_vault_quotas(&mut self) {
        let window = i64::try_from(self.rules.vault.intake.quota.window_ms)
            .unwrap_or(DAY_MS)
            .max(1);
        let cutoff = self.world_time_ms.saturating_sub(window);
        for entries in self.vault.quotas.values_mut() {
            entries.retain(|entry| entry.at_ms > cutoff);
        }
    }

    /// Buyback availability snapshot (without computing prices).
    #[must_use]
    pub fn vault_buyback_availability(&self, profile_id: &str, sku: &str) -> BuybackAvailability {
        let state = self
            .vault
            .skus
            .get(sku)
            .map_or(IntakeState::Open, |state| state.intake_state);
        let category = self
            .catalog
            .sku(sku)
            .map_or_else(String::new, |meta| meta.category.clone());
        let category_state = self.vault_category_state(&category);
        let summary = self.vault_quota_limits(profile_id);
        let quota_units_remaining = summary.limit_units.saturating_sub(summary.used_units);
        let sku_limit = self.vault_sku_quota_limit(&summary, sku);
        let used_sku = summary.used_sku_units.get(sku).copied().unwrap_or(0);
        let quota_sku_units_remaining = sku_limit.saturating_sub(used_sku);
        let reserve_cents = self.vault_reserve_cents();
        let min_operating = self.rules.vault.house.reserve_min_operating_cents.max(0);
        let (available, reason) = if reserve_cents < min_operating {
            (false, Some("vault_reserve_low".to_string()))
        } else if !state.accepts_buyback() || !category_state.accepts_buyback() {
            (false, Some("vault_intake_full".to_string()))
        } else if quota_units_remaining == 0 || quota_sku_units_remaining == 0 {
            (false, Some("vault_quota_exceeded".to_string()))
        } else {
            (true, None)
        };
        BuybackAvailability {
            sku: sku.to_string(),
            intake_state: state,
            category_state,
            quota_units_remaining,
            quota_sku_units_remaining,
            reserve_cents,
            available,
            reason,
        }
    }
}
