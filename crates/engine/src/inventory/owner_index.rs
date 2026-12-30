//! Transient owner/SKU inventory index maintenance.
//!
//! The index is derived from `instances`/`stacks` and rebuilt lazily after
//! snapshot load or clone; callers keep it in sync on insert, move and remove.

use std::collections::{BTreeMap, BTreeSet};

use super::state::InventoryState;

/// Transient owner/sku → item-id index used for bounded inventory queries.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct OwnerIndex {
    /// owner → sku → instance ids.
    pub instances: BTreeMap<String, BTreeMap<String, BTreeSet<String>>>,
    /// owner → sku → stack ids.
    pub stacks: BTreeMap<String, BTreeMap<String, BTreeSet<String>>>,
}

static EMPTY_IDS: BTreeSet<String> = BTreeSet::new();

impl InventoryState {
    /// Index visible to bot decision helpers and order-sensitive legacy
    /// fallback paths. A trial commit may keep a rebuilt index for
    /// read/accounting helpers while these consumers must keep observing the
    /// clone-default absence until the next explicit `ensure_owner_index()`
    /// call (normally the next tick boundary), which also clears the hidden
    /// flag.
    pub(crate) fn visible_owner_index(&self) -> Option<&OwnerIndex> {
        if self.owner_index_hidden {
            None
        } else {
            self.owner_index.as_ref()
        }
    }

    /// Indexed instance ids for `(owner, sku)`, or `None` when the index is
    /// not built (callers must fall back to a full scan). A missing pair under
    /// a built index yields `Some` with an empty set.
    pub(crate) fn indexed_instance_ids_for(
        &self,
        owner: &str,
        sku: &str,
    ) -> Option<&BTreeSet<String>> {
        self.owner_index.as_ref().map(|index| {
            index
                .instances
                .get(owner)
                .and_then(|by_sku| by_sku.get(sku))
                .unwrap_or(&EMPTY_IDS)
        })
    }

    /// Indexed stack ids for `(owner, sku)`, or `None` when the index is not
    /// built (callers must fall back to a full scan). A missing pair under a
    /// built index yields `Some` with an empty set.
    pub(crate) fn indexed_stack_ids_for(
        &self,
        owner: &str,
        sku: &str,
    ) -> Option<&BTreeSet<String>> {
        self.owner_index.as_ref().map(|index| {
            index
                .stacks
                .get(owner)
                .and_then(|by_sku| by_sku.get(sku))
                .unwrap_or(&EMPTY_IDS)
        })
    }

    fn remove_from_index_map(
        map: &mut BTreeMap<String, BTreeMap<String, BTreeSet<String>>>,
        owner: &str,
        sku: &str,
        id: &str,
    ) {
        let mut remove_owner = false;
        if let Some(by_sku) = map.get_mut(owner) {
            if let Some(ids) = by_sku.get_mut(sku) {
                ids.remove(id);
                if ids.is_empty() {
                    by_sku.remove(sku);
                }
            }
            if by_sku.is_empty() {
                remove_owner = true;
            }
        }
        if remove_owner {
            map.remove(owner);
        }
    }

    /// Builds the transient owner/sku index when absent.
    /// Drops the transient index for tests that exercise full-scan fallbacks.
    #[cfg(test)]
    pub(crate) fn clear_owner_index_for_test(&mut self) {
        self.owner_index = None;
    }

    pub(crate) fn ensure_owner_index(&mut self) {
        self.owner_index_hidden = false;
        if self.owner_index.is_some() {
            return;
        }
        let mut index = OwnerIndex::default();
        for (id, instance) in &self.instances {
            index
                .instances
                .entry(instance.owner_id.clone())
                .or_default()
                .entry(instance.sku.clone())
                .or_default()
                .insert(id.clone());
        }
        for (id, stack) in &self.stacks {
            index
                .stacks
                .entry(stack.owner_id.clone())
                .or_default()
                .entry(stack.sku.clone())
                .or_default()
                .insert(id.clone());
        }
        self.owner_index = Some(index);
    }

    pub(crate) fn on_instance_inserted(&mut self, id: &str, owner: &str, sku: &str) {
        if let Some(index) = &mut self.owner_index {
            index
                .instances
                .entry(owner.to_string())
                .or_default()
                .entry(sku.to_string())
                .or_default()
                .insert(id.to_string());
        }
    }

    pub(crate) fn on_instance_removed(&mut self, id: &str, owner: &str, sku: &str) {
        if let Some(index) = &mut self.owner_index {
            Self::remove_from_index_map(&mut index.instances, owner, sku, id);
        }
    }

    pub(crate) fn on_instance_owner_changed(&mut self, id: &str, old_owner: &str) {
        if self.owner_index.is_none() {
            return;
        }
        let Some(instance) = self.instances.get(id) else {
            return;
        };
        let new_owner = instance.owner_id.clone();
        if new_owner == old_owner {
            return;
        }
        let sku = instance.sku.clone();
        let old_owner = old_owner.to_string();
        if let Some(index) = &mut self.owner_index {
            Self::remove_from_index_map(&mut index.instances, &old_owner, &sku, id);
            index
                .instances
                .entry(new_owner)
                .or_default()
                .entry(sku)
                .or_default()
                .insert(id.to_string());
        }
    }

    pub(crate) fn on_stack_inserted(&mut self, id: &str, owner: &str, sku: &str) {
        if let Some(index) = &mut self.owner_index {
            index
                .stacks
                .entry(owner.to_string())
                .or_default()
                .entry(sku.to_string())
                .or_default()
                .insert(id.to_string());
        }
    }

    pub(crate) fn on_stack_removed(&mut self, id: &str, owner: &str, sku: &str) {
        if let Some(index) = &mut self.owner_index {
            Self::remove_from_index_map(&mut index.stacks, owner, sku, id);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::inventory::state::ItemInstance;

    #[test]
    fn indexed_sku_ids_distinguish_missing_index_from_empty_pair() {
        let mut state = InventoryState::default();
        let instance = ItemInstance {
            id: "inst_00000001".to_string(),
            sku: "skin_test".to_string(),
            owner_id: "p_0001".to_string(),
            float_micro: 0,
            wear: None,
            edition: None,
            pattern_seed: None,
            acquired_at_ms: 0,
            unlock_at_ms: None,
            lock_kind: None,
            lock_scope: domain::enums::LockScope::Both,
            cost_basis_cents: 0,
            source: String::new(),
            origin_source: String::new(),
            escrow_order_id: None,
            collateral_id: None,
            pattern_label: None,
            pattern_tier: None,
            stickers: Vec::new(),
            locker_id: None,
            provenance: crate::items::provenance::InstanceProvenance::default(),
            promo_purchase: false,
        };
        state
            .instances
            .insert(instance.id.clone(), instance.clone());

        assert!(
            state
                .indexed_instance_ids_for("p_0001", "skin_test")
                .is_none()
        );
        assert!(state.indexed_stack_ids_for("p_0001", "skin_test").is_none());

        state.ensure_owner_index();
        let ids = state
            .indexed_instance_ids_for("p_0001", "skin_test")
            .expect("indexed instance pair");
        assert_eq!(ids.len(), 1);
        assert!(ids.contains("inst_00000001"));
        let empty = state
            .indexed_instance_ids_for("p_0001", "missing_sku")
            .expect("missing pair under built index is empty");
        assert!(empty.is_empty());
        let stacks = state
            .indexed_stack_ids_for("p_0001", "skin_test")
            .expect("indexed stack pair");
        assert!(stacks.is_empty());
    }

    #[test]
    fn owner_index_tracks_build_moves_and_removals() {
        let mut state = InventoryState::default();
        let mut instance = ItemInstance {
            id: "inst_00000001".to_string(),
            sku: "skin_test".to_string(),
            owner_id: "p_0001".to_string(),
            float_micro: 0,
            wear: None,
            edition: None,
            pattern_seed: None,
            acquired_at_ms: 0,
            unlock_at_ms: None,
            lock_kind: None,
            lock_scope: domain::enums::LockScope::Both,
            cost_basis_cents: 0,
            source: String::new(),
            origin_source: String::new(),
            escrow_order_id: None,
            collateral_id: None,
            pattern_label: None,
            pattern_tier: None,
            stickers: Vec::new(),
            locker_id: None,
            provenance: crate::items::provenance::InstanceProvenance::default(),
            promo_purchase: false,
        };
        state
            .instances
            .insert(instance.id.clone(), instance.clone());
        state.ensure_owner_index();
        let index = state.owner_index.as_ref().expect("index");
        assert!(
            index
                .instances
                .get("p_0001")
                .and_then(|by_sku| by_sku.get("skin_test"))
                .is_some_and(|ids| ids.contains("inst_00000001"))
        );

        instance.owner_id = "p_0002".to_string();
        state
            .instances
            .insert("inst_00000001".to_string(), instance);
        state.on_instance_owner_changed("inst_00000001", "p_0001");
        let index = state.owner_index.as_ref().expect("index");
        assert!(!index.instances.contains_key("p_0001"));
        assert!(
            index
                .instances
                .get("p_0002")
                .and_then(|by_sku| by_sku.get("skin_test"))
                .is_some_and(|ids| ids.contains("inst_00000001"))
        );

        state.on_instance_removed("inst_00000001", "p_0002", "skin_test");
        assert!(
            state
                .owner_index
                .as_ref()
                .is_some_and(|index| index.instances.is_empty())
        );

        state.on_stack_inserted("stk_00000001", "p_0001", "sticker_test");
        state.on_stack_removed("stk_00000001", "p_0001", "sticker_test");
        assert!(
            state
                .owner_index
                .as_ref()
                .is_some_and(|index| index.stacks.is_empty())
        );
    }
}
