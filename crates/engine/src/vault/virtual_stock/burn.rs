use crate::error::WorldError;
use crate::world::World;

use super::offers::{insert_sold_slot, parse_virtual_instance_id};

impl World {
    /// Deterministically burns `qty` house-owned units for `sku`, preferring
    /// lazy baseline units (so concrete buyback/event stock is preserved) and
    /// validating the complete ledger burn on a clone before mutating storage.
    #[allow(clippy::too_many_lines)]
    pub(super) fn burn_vault_house_units(
        &mut self,
        sku: &str,
        qty: u64,
        sink: &str,
    ) -> Result<(), WorldError> {
        if qty == 0 {
            return Ok(());
        }
        let Some(meta) = self.catalog.sku(sku) else {
            return Err(WorldError::InvalidSku(sku.to_string()));
        };
        let mut next_ledger = self.supply_ledger.clone();
        if meta.stackable {
            let mut candidates: Vec<(String, u64, bool)> = Vec::new();
            self.visit_house_stacks_for_sku(sku, |stack| {
                candidates.push((
                    stack.id.clone(),
                    stack.qty,
                    self.vault_is_lazy_baseline_stack(stack),
                ));
            });
            // Prefer lazy-baseline stacks first (true before false) so
            // concrete buyback/event stock is preserved.
            candidates.sort_by(|a, b| b.2.cmp(&a.2).then_with(|| a.0.cmp(&b.0)));
            let mut left = qty;
            let mut takes: Vec<(String, u64, bool)> = Vec::new();
            for (id, available, lazy) in candidates {
                if left == 0 {
                    break;
                }
                let take = left.min(available);
                takes.push((id, take, lazy));
                left -= take;
            }
            if left > 0 {
                return Err(WorldError::InvalidQty(format!(
                    "cannot burn {qty} house stack units of `{sku}`: missing {left}"
                )));
            }
            for (_, take, lazy) in &takes {
                if *lazy {
                    next_ledger
                        .retract_lazy_house_mint(sku, *take, None, sink)
                        .map_err(WorldError::from)?;
                } else {
                    next_ledger
                        .record_burn(
                            sku,
                            *take,
                            crate::inventory::SupplyOwnerBucket::House,
                            None,
                            sink,
                        )
                        .map_err(WorldError::from)?;
                }
            }
            self.supply_ledger = next_ledger;
            for (id, take, _) in takes {
                if let Some(stack) = self.inventory.stacks.get_mut(&id) {
                    let basis_take = crate::valuation::mul_div_sat(
                        stack.cost_basis_total_cents,
                        i64::try_from(take).unwrap_or(i64::MAX),
                        i64::try_from(stack.qty).unwrap_or(1),
                    );
                    stack.qty = stack.qty.saturating_sub(take);
                    stack.cost_basis_total_cents = stack
                        .cost_basis_total_cents
                        .saturating_sub(basis_take)
                        .max(0);
                    if stack.qty == 0 {
                        let owner = stack.owner_id.clone();
                        let stack_sku = stack.sku.clone();
                        self.inventory.stacks.remove(&id);
                        self.inventory.on_stack_removed(&id, &owner, &stack_sku);
                    }
                }
            }
        } else {
            let mut candidates: Vec<(String, u32, bool)> = Vec::new();
            self.visit_house_instances_for_sku(sku, |instance| {
                let slot = parse_virtual_instance_id(&instance.id).map_or(0, |(_, slot)| slot);
                candidates.push((
                    instance.id.clone(),
                    slot,
                    self.vault_is_lazy_baseline_instance(instance),
                ));
            });
            // Prefer lazy-baseline offers first (true before false), highest
            // slots first so concrete buyback instances and low slots stay.
            candidates.sort_by(|a, b| {
                b.2.cmp(&a.2)
                    .then_with(|| b.1.cmp(&a.1))
                    .then_with(|| a.0.cmp(&b.0))
            });
            if u64::try_from(candidates.len()).unwrap_or(0) < qty {
                return Err(WorldError::InvalidQty(format!(
                    "cannot burn {qty} house instances of `{sku}`"
                )));
            }
            let selected: Vec<(String, bool)> = candidates
                .into_iter()
                .take(usize::try_from(qty).unwrap_or(usize::MAX))
                .map(|(id, _, lazy)| (id, lazy))
                .collect();
            for (id, lazy) in &selected {
                if *lazy {
                    next_ledger
                        .retract_lazy_house_mint(sku, 1, Some(id), sink)
                        .map_err(WorldError::from)?;
                } else {
                    next_ledger
                        .record_burn(
                            sku,
                            1,
                            crate::inventory::SupplyOwnerBucket::House,
                            Some(id),
                            sink,
                        )
                        .map_err(WorldError::from)?;
                }
            }
            self.supply_ledger = next_ledger;
            for (id, _) in selected {
                if let Some(removed) = self.inventory.instances.remove(&id) {
                    self.inventory.on_instance_removed(
                        &removed.id,
                        &removed.owner_id,
                        &removed.sku,
                    );
                }
            }
        }
        Ok(())
    }

    /// Records cumulative lazy-baseline stackable units sold by checkout.
    pub(crate) fn vault_record_virtual_stack_sale(&mut self, sku: &str, qty: u64) {
        if qty == 0 {
            return;
        }
        let state = self.vault_ensure_sku_state(sku);
        let current = state.virtual_sold_units.unwrap_or(0);
        state.virtual_sold_units = Some(current.saturating_add(qty));
    }

    /// Marks one lazy-baseline unique slot sold (without changing stock; stock
    /// is adjusted separately by the concrete inventory transfer).
    pub(crate) fn vault_mark_offer_slot_sold(&mut self, sku: &str, slot: u32) {
        let state = self.vault_ensure_sku_state(sku);
        insert_sold_slot(&mut state.virtual_sold_slots, slot);
    }
}
