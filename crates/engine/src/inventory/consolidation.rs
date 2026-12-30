//! Deterministic, idempotent consolidation of duplicate compatible stacks.

use std::collections::{BTreeMap, BTreeSet};

use domain::enums::{LockKind, LockScope};

use super::state::normalized_lock_scope;

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
struct StackMergeKey {
    owner_id: String,
    sku: String,
    source: String,
    origin_source: String,
    unlock_at_ms: Option<i64>,
    lock_kind: Option<LockKind>,
    lock_scope: LockScope,
    locker_id: Option<String>,
    promo_purchase: bool,
    collateral_id: Option<String>,
}

impl crate::world::World {
    /// Consolidates all compatible duplicate stacks deterministically.
    ///
    /// Stacks are grouped by the exact merge key (owner, SKU, source and
    /// effective origin, normalized locks, locker, promo and collateral
    /// markers). Each group keeps its lowest stack id as canonical, sums
    /// quantity and cost basis (saturating), keeps the earliest acquisition
    /// timestamp, and remaps any credit collateral stack references to the
    /// canonical id. The transient owner index is rebuilt when it was
    /// materialized. Revision-neutral and idempotent.
    pub fn consolidate_stacks(&mut self) -> usize {
        let revision = self.revision;
        let had_owner_index = self.inventory.owner_index.is_some();
        let owner_index_hidden = self.inventory.owner_index_hidden;
        let mut groups: BTreeMap<StackMergeKey, Vec<String>> = BTreeMap::new();
        for (id, stack) in &self.inventory.stacks {
            let key = StackMergeKey {
                owner_id: stack.owner_id.clone(),
                sku: stack.sku.clone(),
                source: stack.source.clone(),
                origin_source: stack.effective_origin_source().to_string(),
                unlock_at_ms: stack.unlock_at_ms,
                lock_kind: stack.lock_kind,
                lock_scope: normalized_lock_scope(
                    stack.unlock_at_ms,
                    stack.lock_kind,
                    stack.lock_scope,
                ),
                locker_id: stack.locker_id.clone(),
                promo_purchase: stack.promo_purchase,
                collateral_id: stack.collateral_id.clone(),
            };
            groups.entry(key).or_default().push(id.clone());
        }
        let mut remap: BTreeMap<String, String> = BTreeMap::new();
        let mut merged = 0usize;
        for ids in groups.values_mut() {
            if ids.len() < 2 {
                continue;
            }
            ids.sort();
            let canonical = ids[0].clone();
            let mut total_qty = 0u64;
            let mut total_basis = 0i64;
            let mut earliest = i64::MAX;
            let mut remove_ids = Vec::new();
            for id in ids.iter() {
                let Some(stack) = self.inventory.stacks.get(id) else {
                    continue;
                };
                total_qty = total_qty.saturating_add(stack.qty);
                total_basis = total_basis.saturating_add(stack.cost_basis_total_cents);
                earliest = earliest.min(stack.acquired_at_ms);
                if id != &canonical {
                    remove_ids.push(id.clone());
                }
            }
            if remove_ids.is_empty() {
                continue;
            }
            if let Some(stack) = self.inventory.stacks.get_mut(&canonical) {
                stack.qty = total_qty;
                stack.cost_basis_total_cents = total_basis;
                if earliest != i64::MAX {
                    stack.acquired_at_ms = earliest;
                }
            }
            for id in remove_ids {
                self.inventory.stacks.remove(&id);
                remap.insert(id, canonical.clone());
                merged = merged.saturating_add(1);
            }
        }
        if !remap.is_empty() {
            for account in self.credit.accounts.values_mut() {
                let mut seen = BTreeSet::new();
                account.collateral_stacks = account
                    .collateral_stacks
                    .iter()
                    .map(|id| remap.get(id).cloned().unwrap_or_else(|| id.clone()))
                    .filter(|id| seen.insert(id.clone()))
                    .collect();
            }
        }
        self.inventory.owner_index = None;
        if had_owner_index {
            self.inventory.ensure_owner_index();
        }
        self.inventory.owner_index_hidden = owner_index_hidden;
        self.revision = revision;
        merged
    }
}

#[cfg(test)]
mod tests {
    use crate::world::initialize_new_world;

    const T0: i64 = 1_700_006_400_000;

    #[test]
    fn consolidate_stacks_preserves_hidden_owner_index_visibility() {
        let (catalog, content) = crate::test_support::load_curated_catalog_and_content();
        let config = content.config.clone();
        let mut world = initialize_new_world(&catalog, &content, &config, 730, T0).expect("world");
        world.inventory.ensure_owner_index();
        world.inventory.owner_index_hidden = true;
        assert!(world.inventory.visible_owner_index().is_none());

        world.consolidate_stacks();
        assert!(world.inventory.owner_index.is_some());
        assert!(
            world.inventory.visible_owner_index().is_none(),
            "consolidate_stacks must preserve the hidden owner-index state"
        );

        world.inventory.ensure_owner_index();
        assert!(world.inventory.visible_owner_index().is_some());
    }
}
