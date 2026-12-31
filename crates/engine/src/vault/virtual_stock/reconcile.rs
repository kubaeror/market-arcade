use std::collections::{BTreeMap, BTreeSet};

use crate::error::WorldError;
use crate::vault::supply::SupplyTier;
use crate::world::World;

use super::baseline::{target_units_micro_for_sku, virtual_base_stock_with_profile};
use super::effective::effective_reference_price_cents;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum VirtualStockOverride {
    Unchanged,
    Remove,
    Set(u64),
}

struct VirtualReconcilePlan {
    sku: String,
    stock_override: VirtualStockOverride,
    affected: bool,
    discontinued: bool,
    base_target_micro: i64,
    persist_sold_units: Option<u64>,
}

impl World {
    /// Reconciles touched virtual SKUs and materialized intake state after a
    /// changed `PriceBook` supply-tier map is installed.
    ///
    /// Policy for SKUs whose effective baseline changed:
    /// - concrete house-owned stock (buybacks / event supply) is preserved;
    /// - unique virtual sold slot IDs are preserved (previously sold offers are
    ///   never re-issued), and virtual remaining supply becomes
    ///   `max(new_baseline - sold_slot_count, 0)`;
    /// - stackable virtual remaining becomes
    ///   `max(new_baseline - cumulative_sold_units, 0)`, where
    ///   `cumulative_sold_units` is the persisted
    ///   `SkuVaultState::virtual_sold_units` (derived once for legacy
    ///   snapshots and incremented by virtual stack checkouts, never
    ///   truncated by a smaller intermediate tier);
    /// - the persisted stock override is `concrete + virtual_remaining` (and
    ///   is dropped when it equals the new baseline).
    ///
    /// Every materialized `SkuVaultState` then gets its target recomputed for
    /// the new tier/fallback and its `intake_state` synchronized from the new
    /// target/stock using the normal transition helper (`state_since_ms` and
    /// MIB transition signals preserved). Existing demand, history and price
    /// observations are kept.
    #[allow(clippy::too_many_lines)]
    pub(crate) fn reconcile_virtual_supply_after_pricebook_apply(
        &mut self,
        old_supply_tiers: &BTreeMap<String, SupplyTier>,
        old_effective_references: &BTreeMap<String, i64>,
    ) -> Result<(), WorldError> {
        if !self.vault_virtual_stock_enabled() {
            // Curated worlds seed eagerly from catalog heuristics before an
            // optional boot PriceBook apply; their concrete stock is intentionally
            // not reconciled here (production/full-catalog worlds are virtual and
            // use the effective applied references through this reconciliation).
            return Ok(());
        }
        let concrete = self.vault_concrete_house_stock();
        let mut touched: BTreeSet<String> = self.vault.stock_units.keys().cloned().collect();
        touched.extend(self.vault.skus.keys().cloned());
        touched.extend(self.world_events.discontinued_containers.iter().cloned());
        // Include materialized/planned Vault house supply even when no sparse
        // Vault state entry exists yet (lazy materialization alone must stay
        // synchronized across PriceBook rotations).
        touched.extend(
            self.supply_ledger
                .skus
                .iter()
                .filter(|(_, supply)| supply.lazy_issuance.is_some() || supply.house_units > 0)
                .map(|(sku, _)| sku.clone()),
        );
        let seed = self.seed;
        let mut plans: Vec<VirtualReconcilePlan> = Vec::with_capacity(touched.len());
        {
            let catalog = &self.catalog;
            let rules = &self.rules;
            let market = &self.market;
            let new_supply_tiers = &market.supply_tiers;
            for sku in &touched {
                let Some(meta) = catalog.sku(sku) else {
                    continue;
                };
                if !catalog.sku_meta_is_retail_sellable(meta) {
                    continue;
                }
                let rarity_tier = catalog.sku_rarity_tier(meta);
                let old_price = old_effective_references
                    .get(sku)
                    .copied()
                    .unwrap_or_else(|| meta.seed_price_cents.max(1))
                    .max(1);
                let new_price = effective_reference_price_cents(market, sku, meta);
                let old_supply_tier = old_supply_tiers.get(sku).copied();
                let new_supply_tier = new_supply_tiers.get(sku).copied();
                let old_baseline = virtual_base_stock_with_profile(
                    seed,
                    &rules.vault,
                    sku,
                    meta.stackable,
                    &meta.category,
                    old_price,
                    rarity_tier,
                    old_supply_tier,
                );
                let new_baseline = virtual_base_stock_with_profile(
                    seed,
                    &rules.vault,
                    sku,
                    meta.stackable,
                    &meta.category,
                    new_price,
                    rarity_tier,
                    new_supply_tier,
                );
                let base_target_micro = target_units_micro_for_sku(
                    &rules.vault,
                    seed,
                    sku,
                    meta.stackable,
                    &meta.category,
                    new_price,
                    rarity_tier,
                    new_supply_tier,
                );
                let concrete_qty = concrete.get(sku).copied().unwrap_or(0);
                let affected = old_supply_tier != new_supply_tier
                    || old_price != new_price
                    || old_baseline != new_baseline;
                let discontinued = self.vault_discontinued_supply(sku);
                let old_stock = self
                    .vault
                    .stock_units
                    .get(sku)
                    .copied()
                    .unwrap_or(old_baseline);
                let stored_sold_units = self
                    .vault
                    .skus
                    .get(sku)
                    .and_then(|state| state.virtual_sold_units);
                let (sold_units, persist_sold_units) = if meta.stackable && !discontinued {
                    if let Some(sold) = stored_sold_units {
                        (sold, None)
                    } else {
                        let old_virtual_remaining = old_stock.saturating_sub(concrete_qty);
                        let derived = old_baseline.saturating_sub(old_virtual_remaining);
                        (derived, (derived > 0).then_some(derived))
                    }
                } else {
                    (0, None)
                };
                let stock_override = if discontinued {
                    // Permanently removed supply never resurrects on PriceBook
                    // rotations regardless of baseline tier/price changes.
                    VirtualStockOverride::Set(0)
                } else if affected {
                    let virtual_remaining = if meta.stackable {
                        new_baseline.saturating_sub(sold_units)
                    } else {
                        let sold_slots = self.vault.skus.get(sku).map_or(0_u64, |state| {
                            u64::try_from(state.virtual_sold_slots.len()).unwrap_or(u64::MAX)
                        });
                        new_baseline.saturating_sub(sold_slots)
                    };
                    let new_stock = concrete_qty.saturating_add(virtual_remaining);
                    if new_stock == new_baseline {
                        VirtualStockOverride::Remove
                    } else {
                        VirtualStockOverride::Set(new_stock)
                    }
                } else {
                    VirtualStockOverride::Unchanged
                };
                plans.push(VirtualReconcilePlan {
                    sku: sku.clone(),
                    stock_override,
                    affected,
                    discontinued,
                    base_target_micro,
                    persist_sold_units,
                });
            }
        }
        // Apply stock/override reconciliation first so category cap status and
        // materialized intake sync observe the reconciled supply.
        for plan in &plans {
            match plan.stock_override {
                VirtualStockOverride::Unchanged => {}
                VirtualStockOverride::Remove => {
                    self.vault.stock_units.remove(&plan.sku);
                }
                VirtualStockOverride::Set(stock) => {
                    self.vault.stock_units.insert(plan.sku.clone(), stock);
                }
            }
            if let Some(sold_units) = plan.persist_sold_units {
                if !self.vault.skus.contains_key(&plan.sku) {
                    let derived = self.vault_derived_sku_state(&plan.sku);
                    self.vault.skus.insert(plan.sku.clone(), derived);
                }
                if let Some(state) = self.vault.skus.get_mut(&plan.sku) {
                    state.virtual_sold_units = Some(sold_units);
                }
            }
        }
        for plan in &plans {
            if !plan.affected || plan.discontinued {
                continue;
            }
            let materialized = self.vault_total_house_qty(&plan.sku) > 0
                || self
                    .supply_ledger
                    .sku_supply(&plan.sku)
                    .is_some_and(|supply| supply.minted_units > 0);
            if materialized {
                self.ensure_vault_house_supply(&plan.sku)?;
            } else if self
                .supply_ledger
                .sku_supply(&plan.sku)
                .is_some_and(|supply| supply.lazy_issuance.is_some())
            {
                // Keep a plan-only lazy baseline current without materializing
                // untouched SKUs.
                let _ = self.ensure_lazy_house_supply_baseline(&plan.sku)?;
            }
        }
        let category_statuses = self.vault_all_category_statuses();
        for plan in plans {
            if !plan.affected || !self.vault.skus.contains_key(&plan.sku) {
                continue;
            }
            let category = self
                .catalog
                .sku(&plan.sku)
                .map(|meta| meta.category.clone());
            let status = category
                .as_deref()
                .and_then(|category| category_statuses.get(category));
            self.sync_materialized_virtual_state(&plan.sku, plan.base_target_micro, status);
        }
        Ok(())
    }

    /// Derives `SkuVaultState::virtual_sold_units` once for legacy virtual
    /// snapshots that predate the persisted counter. Only stackable states
    /// with an absent field and observable sold units (baseline minus current
    /// virtual remaining) are populated; subsequent hydration is a no-op.
    pub(crate) fn hydrate_virtual_sold_units(&mut self) {
        if !self.vault_virtual_stock_enabled() {
            return;
        }
        let concrete = self.vault_concrete_house_stock();
        let mut updates = Vec::new();
        for (sku, state) in &self.vault.skus {
            if state.virtual_sold_units.is_some() {
                continue;
            }
            let Some(meta) = self.catalog.sku(sku) else {
                continue;
            };
            if !self.catalog.sku_meta_is_retail_sellable(meta) || !meta.stackable {
                continue;
            }
            let baseline = virtual_base_stock_with_profile(
                self.seed,
                &self.rules.vault,
                sku,
                true,
                &meta.category,
                effective_reference_price_cents(&self.market, sku, meta),
                self.catalog.sku_rarity_tier(meta),
                self.market.supply_tiers.get(sku).copied(),
            );
            let stock = self.vault.stock_units.get(sku).copied().unwrap_or(baseline);
            let concrete_qty = concrete.get(sku).copied().unwrap_or(0);
            let sold = baseline.saturating_sub(stock.saturating_sub(concrete_qty));
            if sold > 0 {
                updates.push((sku.clone(), sold));
            }
        }
        for (sku, sold) in updates {
            if let Some(state) = self.vault.skus.get_mut(&sku) {
                state.virtual_sold_units = Some(sold);
            }
        }
    }
}
