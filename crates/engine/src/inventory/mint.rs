//! Minting helpers for unique items and stackable lots.

use domain::enums::LockKind;

use crate::error::WorldError;
use crate::items::provenance::InstanceProvenance;

use super::state::{ItemInstance, ItemStack, StackLot};

impl crate::world::World {
    /// Mints a unique instance for `owner_id` (tests, rewards, bots).
    ///
    /// # Errors
    ///
    /// Returns [`WorldError::InvalidQty`] when the owner or SKU is empty or
    /// when cost basis is negative.
    #[allow(clippy::too_many_arguments)]
    pub fn mint_instance(
        &mut self,
        owner_id: &str,
        sku: &str,
        float_micro: i64,
        wear: Option<String>,
        edition: Option<String>,
        cost_basis_cents: i64,
        source: &str,
        unlock_at_ms: Option<i64>,
        lock_kind: Option<LockKind>,
    ) -> Result<String, WorldError> {
        if owner_id.trim().is_empty() || sku.trim().is_empty() {
            return Err(WorldError::InvalidQty(
                "owner_id and sku must not be empty".to_string(),
            ));
        }
        if cost_basis_cents < 0 {
            return Err(WorldError::InvalidQty(
                "cost basis must not be negative".to_string(),
            ));
        }
        let id = loop {
            let serial = self.inventory.next_instance_serial;
            self.inventory.next_instance_serial = serial.saturating_add(1);
            let candidate = format!("inst_{serial:08}");
            if !self.inventory.instances.contains_key(&candidate) {
                break candidate;
            }
        };
        self.inventory.instances.insert(
            id.clone(),
            ItemInstance {
                id: id.clone(),
                sku: sku.to_string(),
                owner_id: owner_id.to_string(),
                float_micro: float_micro.clamp(0, 1_000_000),
                wear,
                edition,
                pattern_seed: None,
                acquired_at_ms: self.world_time_ms,
                unlock_at_ms,
                lock_kind,
                cost_basis_cents,
                source: source.to_string(),
                origin_source: source.to_string(),
                escrow_order_id: None,
                collateral_id: None,
                pattern_label: None,
                pattern_tier: None,
                stickers: Vec::new(),
                locker_id: None,
                provenance: InstanceProvenance::default(),
                promo_purchase: false,
            },
        );
        self.inventory.on_instance_inserted(&id, owner_id, sku);
        // Newly minted provenance-candidate instances (post-seed) are queued
        // for a prompt bounded activation check on the next vault tick. Seed
        // stock is covered by the bounded round-robin cursor instead.
        if self.vault.seeded && self.is_provenance_meta_candidate(sku) {
            if self.vault.provenance_pending.len()
                >= crate::items::provenance::MAX_PROVENANCE_PENDING_QUEUE
            {
                self.vault.provenance_pending.pop_front();
            }
            self.vault.provenance_pending.push_back(id.clone());
        }
        Ok(id)
    }

    /// Mints a stack of stackable items for `owner_id` (tests, rewards, bots).
    ///
    /// # Errors
    ///
    /// Returns [`WorldError::InvalidQty`] for zero quantity or negative basis.
    #[allow(clippy::too_many_arguments)]
    pub fn mint_stack(
        &mut self,
        owner_id: &str,
        sku: &str,
        qty: u64,
        cost_basis_total_cents: i64,
        source: &str,
        unlock_at_ms: Option<i64>,
        lock_kind: Option<LockKind>,
    ) -> Result<String, WorldError> {
        if owner_id.trim().is_empty() || sku.trim().is_empty() {
            return Err(WorldError::InvalidQty(
                "owner_id and sku must not be empty".to_string(),
            ));
        }
        if qty == 0 {
            return Err(WorldError::InvalidQty(
                "stack quantity must be positive".to_string(),
            ));
        }
        if cost_basis_total_cents < 0 {
            return Err(WorldError::InvalidQty(
                "cost basis must not be negative".to_string(),
            ));
        }
        self.mint_stack_with_origin(
            owner_id,
            sku,
            qty,
            cost_basis_total_cents,
            source,
            source,
            unlock_at_ms,
            lock_kind,
        )
    }

    /// Mints a stack preserving a specific provenance `origin_source` while
    /// recording `source` as the latest acquisition label.
    ///
    /// # Errors
    ///
    /// Returns [`WorldError::InvalidQty`] for invalid owner/SKU/quantity/basis.
    #[allow(clippy::too_many_arguments)]
    pub fn mint_stack_with_origin(
        &mut self,
        owner_id: &str,
        sku: &str,
        qty: u64,
        cost_basis_total_cents: i64,
        source: &str,
        origin_source: &str,
        unlock_at_ms: Option<i64>,
        lock_kind: Option<LockKind>,
    ) -> Result<String, WorldError> {
        if owner_id.trim().is_empty() || sku.trim().is_empty() {
            return Err(WorldError::InvalidQty(
                "owner_id and sku must not be empty".to_string(),
            ));
        }
        if qty == 0 {
            return Err(WorldError::InvalidQty(
                "stack quantity must be positive".to_string(),
            ));
        }
        if cost_basis_total_cents < 0 {
            return Err(WorldError::InvalidQty(
                "cost basis must not be negative".to_string(),
            ));
        }
        let origin = if origin_source.is_empty() {
            source
        } else {
            origin_source
        };
        Ok(self.insert_stack(
            owner_id,
            sku,
            qty,
            cost_basis_total_cents,
            source,
            origin,
            unlock_at_ms,
            lock_kind,
        ))
    }

    #[allow(clippy::too_many_arguments)]
    fn insert_stack(
        &mut self,
        owner_id: &str,
        sku: &str,
        qty: u64,
        cost_basis_total_cents: i64,
        source: &str,
        origin_source: &str,
        unlock_at_ms: Option<i64>,
        lock_kind: Option<LockKind>,
    ) -> String {
        let id = loop {
            let serial = self.inventory.next_stack_serial;
            self.inventory.next_stack_serial = serial.saturating_add(1);
            let candidate = format!("stk_{serial:08}");
            if !self.inventory.stacks.contains_key(&candidate) {
                break candidate;
            }
        };
        self.inventory.stacks.insert(
            id.clone(),
            ItemStack {
                id: id.clone(),
                owner_id: owner_id.to_string(),
                sku: sku.to_string(),
                qty,
                cost_basis_total_cents,
                acquired_at_ms: self.world_time_ms,
                unlock_at_ms,
                lock_kind,
                source: source.to_string(),
                origin_source: origin_source.to_string(),
                locker_id: None,
                collateral_id: None,
                promo_purchase: false,
            },
        );
        self.inventory.on_stack_inserted(&id, owner_id, sku);
        id
    }

    /// Returns stack lots to `owner_id` as fresh unlocked stacks.
    pub fn return_stack_lots(&mut self, owner_id: &str, lots: &[StackLot], source: &str) {
        for lot in lots {
            if lot.qty == 0 {
                continue;
            }
            let origin = if lot.origin_source.is_empty() {
                source
            } else {
                lot.origin_source.as_str()
            };
            let id = self.insert_stack(
                owner_id,
                &lot.sku,
                lot.qty,
                lot.cost_basis_cents,
                source,
                origin,
                None,
                None,
            );
            if lot.promo_purchase
                && let Some(stack) = self.inventory.stacks.get_mut(&id)
            {
                stack.promo_purchase = true;
            }
        }
    }
}
