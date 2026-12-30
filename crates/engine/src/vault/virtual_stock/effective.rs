use crate::vault::state::{IntakeState, SkuVaultState};
use crate::world::World;

use super::baseline::{
    derived_intake_state_with_supply_tier, intake_state_for_target, target_units_micro_for_sku,
};

/// Effective reference price in cents for `sku`: the applied `PriceBook` live
/// median stored in `market.seeds` when present, else the catalog heuristic.
#[must_use]
pub(crate) fn effective_reference_price_cents(
    market: &crate::market::MarketState,
    sku: &str,
    meta: &crate::catalog_index::SkuMeta,
) -> i64 {
    market.seeds.get(sku).map_or_else(
        || meta.seed_price_cents.max(1),
        |seed| seed.seed_price_cents.max(1),
    )
}

impl World {
    pub(super) fn vault_derived_sku_state(&self, sku: &str) -> SkuVaultState {
        let target_micro = match self.catalog.sku(sku) {
            Some(meta) => target_units_micro_for_sku(
                &self.rules.vault,
                self.seed,
                sku,
                meta.stackable,
                &meta.category,
                effective_reference_price_cents(&self.market, sku, meta),
                self.catalog.sku_rarity_tier(meta),
                self.vault_supply_tier(sku),
            ),
            None => 6_000_000,
        };
        let stock = self.vault_stock_units(sku);
        let intake_state = intake_state_for_target(&self.rules.vault, target_micro, stock);
        SkuVaultState {
            target_units_micro: target_micro,
            demand_bps: 10_000,
            intake_state,
            state_since_ms: self.created_at_ms,
            ..SkuVaultState::default()
        }
    }

    /// Effective per-SKU vault state without materializing an entry for
    /// untouched virtual SKUs.
    #[must_use]
    pub fn vault_effective_sku_state(&self, sku: &str) -> SkuVaultState {
        if let Some(state) = self.vault.skus.get(sku) {
            return state.clone();
        }
        if self.vault_virtual_stock_enabled() {
            self.vault_derived_sku_state(sku)
        } else {
            SkuVaultState::default()
        }
    }

    /// Borrowed/derived sale-pricing inputs without cloning per-SKU history
    /// vectors: `(target_units_micro, demand_bps, buyback_pressure_bps)`.
    #[must_use]
    pub(crate) fn vault_effective_sale_inputs(&self, sku: &str) -> (i64, i64, i64) {
        if let Some(state) = self.vault.skus.get(sku) {
            return (
                state.target_units_micro,
                state.demand_bps,
                state.buyback_pressure_bps,
            );
        }
        if self.vault_virtual_stock_enabled() {
            let baseline = crate::vault::intake::caps::cached_vault_virtual_baseline(
                &self.catalog,
                &self.market,
                &self.rules,
                self.seed,
            );
            if let Some(base) = baseline.sku_baseline(sku) {
                return (base.target_units_micro, 10_000, 0);
            }
            let target = self.catalog.sku(sku).map_or(6_000_000, |meta| {
                target_units_micro_for_sku(
                    &self.rules.vault,
                    self.seed,
                    sku,
                    meta.stackable,
                    &meta.category,
                    effective_reference_price_cents(&self.market, sku, meta),
                    self.catalog.sku_rarity_tier(meta),
                    self.vault_supply_tier(sku),
                )
            });
            return (target, 10_000, 0);
        }
        let default = SkuVaultState::default();
        (
            default.target_units_micro,
            default.demand_bps,
            default.buyback_pressure_bps,
        )
    }

    /// Effective per-SKU intake state without cloning full state.
    #[must_use]
    pub fn vault_effective_intake_state(&self, sku: &str) -> IntakeState {
        if let Some(state) = self.vault.skus.get(sku) {
            return state.intake_state;
        }
        if self.vault_virtual_stock_enabled() {
            if !self.vault.stock_units.contains_key(sku) {
                let baseline = crate::vault::intake::caps::cached_vault_virtual_baseline(
                    &self.catalog,
                    &self.market,
                    &self.rules,
                    self.seed,
                );
                if let Some(state) = baseline.state_for(sku) {
                    return state;
                }
            }
            let Some(meta) = self.catalog.sku(sku) else {
                return IntakeState::Open;
            };
            return derived_intake_state_with_supply_tier(
                &self.rules.vault,
                self.seed,
                sku,
                meta.stackable,
                &meta.category,
                effective_reference_price_cents(&self.market, sku, meta),
                self.catalog.sku_rarity_tier(meta),
                self.vault_supply_tier(sku),
                self.vault_stock_units(sku),
            );
        }
        IntakeState::Open
    }

    /// Effective per-SKU intake state using a pre-fetched virtual baseline.
    pub(crate) fn vault_effective_intake_state_with_baseline(
        &self,
        sku: &str,
        baseline: Option<&crate::vault::intake::caps::VaultVirtualBaseline>,
    ) -> IntakeState {
        if let Some(state) = self.vault.skus.get(sku) {
            return state.intake_state;
        }
        if self.vault_virtual_stock_enabled() {
            if !self.vault.stock_units.contains_key(sku)
                && let Some(state) = baseline.and_then(|baseline| baseline.state_for(sku))
            {
                return state;
            }
            let Some(meta) = self.catalog.sku(sku) else {
                return IntakeState::Open;
            };
            return derived_intake_state_with_supply_tier(
                &self.rules.vault,
                self.seed,
                sku,
                meta.stackable,
                &meta.category,
                effective_reference_price_cents(&self.market, sku, meta),
                self.catalog.sku_rarity_tier(meta),
                self.vault_supply_tier(sku),
                self.vault_stock_units(sku),
            );
        }
        IntakeState::Open
    }

    /// Ensures a stored per-SKU state entry exists and returns it. In virtual
    /// mode the first touch materializes the derived default.
    pub fn vault_ensure_sku_state(&mut self, sku: &str) -> &mut SkuVaultState {
        let derived = if self.vault.skus.contains_key(sku) {
            None
        } else if self.vault_virtual_stock_enabled() {
            Some(self.vault_derived_sku_state(sku))
        } else {
            Some(SkuVaultState::default())
        };
        self.vault
            .skus
            .entry(sku.to_string())
            .or_insert_with(|| derived.unwrap_or_default())
    }
}
