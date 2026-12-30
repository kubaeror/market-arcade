use std::collections::BTreeMap;

use crate::error::WorldError;
use crate::inventory::{ItemInstance, ItemStack, StackMintSpec};
use crate::vault::state::HOUSE_RETAIL_ACTOR;
use crate::world::World;

use super::offers::{parse_virtual_instance_id, virtual_offer_pool_with_count};

impl World {
    /// Visits house-owned instances for `sku`. The transient `owner_index` is
    /// only a candidate-id locator: each hit is revalidated against canonical
    /// owner/SKU fields so stale direct mutations cannot leak into results; a
    /// missing index falls back to the full map scan with the same predicate.
    pub(super) fn visit_house_instances_for_sku(
        &self,
        sku: &str,
        mut visit: impl FnMut(&ItemInstance),
    ) {
        let matches = |instance: &ItemInstance| {
            instance.owner_id == HOUSE_RETAIL_ACTOR && instance.sku == sku
        };
        if let Some(ids) = self
            .inventory
            .indexed_instance_ids_for(HOUSE_RETAIL_ACTOR, sku)
        {
            for id in ids {
                if let Some(instance) = self.inventory.instances.get(id)
                    && matches(instance)
                {
                    visit(instance);
                }
            }
        } else {
            for instance in self.inventory.instances.values() {
                if matches(instance) {
                    visit(instance);
                }
            }
        }
    }

    /// Visits positive-quantity house-owned stacks for `sku` with the same
    /// indexed-hit revalidation and full-scan fallback contract as
    /// [`Self::visit_house_instances_for_sku`].
    pub(super) fn visit_house_stacks_for_sku(&self, sku: &str, mut visit: impl FnMut(&ItemStack)) {
        let matches = |stack: &ItemStack| {
            stack.owner_id == HOUSE_RETAIL_ACTOR && stack.sku == sku && stack.qty > 0
        };
        if let Some(ids) = self
            .inventory
            .indexed_stack_ids_for(HOUSE_RETAIL_ACTOR, sku)
        {
            for id in ids {
                if let Some(stack) = self.inventory.stacks.get(id)
                    && matches(stack)
                {
                    visit(stack);
                }
            }
        } else {
            for stack in self.inventory.stacks.values() {
                if matches(stack) {
                    visit(stack);
                }
            }
        }
    }

    /// Total live house-owned units for one SKU (lazy baseline + concrete).
    #[must_use]
    pub(crate) fn vault_total_house_qty(&self, sku: &str) -> u64 {
        let mut total = 0u64;
        self.visit_house_instances_for_sku(sku, |_| {
            total = total.saturating_add(1);
        });
        self.visit_house_stacks_for_sku(sku, |stack| {
            total = total.saturating_add(stack.qty);
        });
        total
    }

    /// Sum of concrete house-owned units per SKU (house inventory excluding the
    /// unmaterialized/baseline virtual allocation).
    #[must_use]
    pub fn vault_concrete_house_stock(&self) -> BTreeMap<String, u64> {
        let mut out = BTreeMap::new();
        for instance in self.inventory.instances.values() {
            if instance.owner_id == HOUSE_RETAIL_ACTOR
                && !self.vault_is_lazy_baseline_instance(instance)
            {
                *out.entry(instance.sku.clone()).or_insert(0) += 1;
            }
        }
        for stack in self.inventory.stacks.values() {
            if stack.owner_id == HOUSE_RETAIL_ACTOR
                && stack.qty > 0
                && !self.vault_is_lazy_baseline_stack(stack)
            {
                *out.entry(stack.sku.clone()).or_insert(0) += stack.qty;
            }
        }
        out
    }

    /// Concrete house-owned quantity for one SKU (excluding lazy baseline).
    #[must_use]
    pub fn vault_concrete_house_qty(&self, sku: &str) -> u64 {
        let mut total = 0u64;
        self.visit_house_instances_for_sku(sku, |instance| {
            if !self.vault_is_lazy_baseline_instance(instance) {
                total = total.saturating_add(1);
            }
        });
        self.visit_house_stacks_for_sku(sku, |stack| {
            if !self.vault_is_lazy_baseline_stack(stack) {
                total = total.saturating_add(stack.qty);
            }
        });
        total
    }

    /// Materializes/records the deterministic house allocation for one SKU
    /// into concrete house inventory and the supply ledger, or reconciles an
    /// already-materialized house allocation to the current tracked stock
    /// after tier/campaign/buyback changes. O(delta) and sparse: only touched
    /// SKUs receive materialized stock. Returns the deterministic baseline
    /// capacity units recorded in the ledger plan.
    ///
    /// # Errors
    ///
    /// Returns [`WorldError::InvalidSku`] for unknown SKUs or ledger/validation
    /// errors; nothing is mutated on ledger failure.
    #[allow(clippy::too_many_lines)]
    pub fn ensure_vault_house_supply(&mut self, sku: &str) -> Result<u64, WorldError> {
        if !self.vault_virtual_stock_enabled() || !self.is_sku_retail_sellable(sku) {
            return Ok(0);
        }
        let Some(meta) = self.catalog.sku(sku).cloned() else {
            return Err(WorldError::InvalidSku(sku.to_string()));
        };
        let baseline = self.ensure_lazy_house_supply_baseline(sku)?;
        let desired = self.vault_stock_units(sku);
        let current = self.vault_total_house_qty(sku);
        if desired > current {
            let mut delta = desired.saturating_sub(current);
            // Never lazily issue more than the deterministic baseline plan;
            // extra concrete supply must come from real transfers/events.
            delta = delta.min(baseline);
            if delta > 0 {
                if meta.stackable {
                    let unit = meta.seed_price_cents.max(1);
                    let basis = unit.saturating_mul(i64::try_from(delta).unwrap_or(i64::MAX));
                    let _ = self.mint_stack_with_metadata(StackMintSpec {
                        owner_id: HOUSE_RETAIL_ACTOR.to_string(),
                        sku: sku.to_string(),
                        qty: delta,
                        cost_basis_total_cents: basis,
                        source: "vault_initial".to_string(),
                        origin_source: "vault_initial".to_string(),
                        ..StackMintSpec::default()
                    })?;
                } else {
                    let sold = self.vault_virtual_sold_slots(sku);
                    let mut requested = delta
                        .saturating_add(u64::try_from(sold.len()).unwrap_or(0))
                        .saturating_add(16);
                    let mut selected: Vec<ItemInstance> = Vec::new();
                    for _ in 0..8 {
                        selected.clear();
                        for offer in virtual_offer_pool_with_count(self, sku, requested) {
                            let Some((_, slot)) = parse_virtual_instance_id(&offer.id) else {
                                continue;
                            };
                            if sold.contains(&slot)
                                || self.inventory.instances.contains_key(&offer.id)
                                || self.supply_ledger.contains_unique_instance(&offer.id)
                            {
                                continue;
                            }
                            selected.push(offer);
                            if u64::try_from(selected.len()).unwrap_or(0) >= delta {
                                break;
                            }
                        }
                        if u64::try_from(selected.len()).unwrap_or(0) >= delta {
                            break;
                        }
                        requested = requested.saturating_add(delta.saturating_add(16));
                    }
                    if u64::try_from(selected.len()).unwrap_or(0) < delta {
                        return Err(WorldError::InvalidQty(format!(
                            "unable to materialize {delta} unique house offers for `{sku}`"
                        )));
                    }
                    selected.truncate(usize::try_from(delta).unwrap_or(usize::MAX));
                    let mut next_ledger = self.supply_ledger.clone();
                    for offer in &selected {
                        next_ledger
                            .record_mint_with_stackable(
                                sku,
                                1,
                                crate::inventory::SupplyOwnerBucket::House,
                                Some(&offer.id),
                                "vault_initial",
                                Some(false),
                            )
                            .map_err(WorldError::from)?;
                    }
                    self.supply_ledger = next_ledger;
                    for offer in selected {
                        let id = offer.id.clone();
                        self.inventory.instances.insert(id.clone(), offer);
                        self.inventory
                            .on_instance_inserted(&id, HOUSE_RETAIL_ACTOR, sku);
                    }
                }
            }
        } else if desired < current {
            self.burn_vault_house_units(sku, current - desired, "vault_supply_reconcile")?;
        }
        Ok(baseline)
    }
}
