//! Moving instances and whole/partial stacks between lockers without changing
//! ownership, locks or valuation.

use std::collections::BTreeSet;

use domain::money::mul_div_half_up;
use serde::{Deserialize, Serialize};

use crate::error::WorldError;

/// One stack move inside a locker move request.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StackMoveRequest {
    /// Source stack id.
    pub stack_id: String,
    /// Units to move (defaults to the whole stack).
    #[serde(default)]
    pub qty: Option<u64>,
}

/// Request to move instances and/or stacks to a locker.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MoveInventoryRequest {
    /// Unique instance ids to move.
    #[serde(default)]
    pub instance_ids: Vec<String>,
    /// Stack moves.
    #[serde(default)]
    pub stacks: Vec<StackMoveRequest>,
    /// Target locker id (`None` = Main Shelf).
    #[serde(default)]
    pub locker_id: Option<String>,
}

/// Result of moving inventory between lockers.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MoveInventoryResult {
    /// Instance ids moved.
    pub moved_instances: Vec<String>,
    /// Stack ids affected (original ids and new split stack ids).
    pub moved_stacks: Vec<String>,
    /// Target locker id, if not Main Shelf.
    pub locker_id: Option<String>,
    /// Units moved from stacks.
    pub moved_stack_units: u64,
}

impl crate::world::World {
    fn validate_locker_target(
        &self,
        profile_id: &str,
        locker_id: Option<&str>,
    ) -> Result<Option<String>, WorldError> {
        match locker_id {
            None => Ok(None),
            Some(id) => {
                let profile = self
                    .profile(profile_id)
                    .ok_or(WorldError::ProfileNotFound)?;
                if profile.lockers.iter().any(|locker| locker.id == id) {
                    Ok(Some(id.to_string()))
                } else {
                    Err(WorldError::LockerNotFound)
                }
            }
        }
    }

    /// Moves instances and whole/partial stacks to a locker. Partial stack
    /// moves split the stack preserving average cost basis; ownership, locks
    /// and valuation are never changed.
    ///
    /// # Errors
    ///
    /// Returns structured locker, quantity, instance and item errors; state is
    /// unchanged on validation failure.
    #[allow(clippy::too_many_lines)]
    pub fn move_inventory(
        &mut self,
        profile_id: &str,
        request: &MoveInventoryRequest,
    ) -> Result<MoveInventoryResult, WorldError> {
        self.profile(profile_id)
            .ok_or(WorldError::ProfileNotFound)?;
        let target = self.validate_locker_target(profile_id, request.locker_id.as_deref())?;
        if request.instance_ids.is_empty() && request.stacks.is_empty() {
            return Err(WorldError::InvalidQty(
                "no inventory selected to move".to_string(),
            ));
        }
        // Validate everything first so the move is atomic. Duplicate targets
        // are rejected before any mutation so two lines can never race the
        // same source stack/instance and corrupt quantities or cost basis.
        let mut seen_instances = BTreeSet::new();
        for id in &request.instance_ids {
            if !seen_instances.insert(id.as_str()) {
                return Err(WorldError::InvalidQty(format!(
                    "duplicate instance id `{id}` in move request"
                )));
            }
            let Some(instance) = self.inventory.instances.get(id) else {
                return Err(WorldError::InstanceNotFound {
                    instance_id: id.clone(),
                });
            };
            if instance.owner_id != profile_id {
                return Err(WorldError::InstanceNotFound {
                    instance_id: id.clone(),
                });
            }
            if instance.is_collateral() {
                return Err(WorldError::CollateralLocked {
                    item_id: id.clone(),
                });
            }
        }
        let mut seen_stacks = BTreeSet::new();
        for move_req in &request.stacks {
            if !seen_stacks.insert(move_req.stack_id.as_str()) {
                return Err(WorldError::InvalidQty(format!(
                    "duplicate stack id `{}` in move request",
                    move_req.stack_id
                )));
            }
            let Some(stack) = self.inventory.stacks.get(&move_req.stack_id) else {
                return Err(WorldError::InsufficientItems {
                    sku: String::new(),
                    requested: move_req.qty.unwrap_or(1),
                    available: 0,
                });
            };
            if stack.owner_id != profile_id {
                return Err(WorldError::InsufficientItems {
                    sku: stack.sku.clone(),
                    requested: move_req.qty.unwrap_or(1),
                    available: 0,
                });
            }
            if stack.is_collateral() {
                return Err(WorldError::CollateralLocked {
                    item_id: stack.id.clone(),
                });
            }
            let qty = move_req.qty.unwrap_or(stack.qty);
            if qty == 0 || qty > stack.qty {
                return Err(WorldError::InvalidQty(format!(
                    "cannot move {qty} of {} from stack {}",
                    stack.sku, stack.id
                )));
            }
        }
        let mut moved_instances = Vec::new();
        for id in &request.instance_ids {
            if let Some(instance) = self.inventory.instances.get_mut(id) {
                instance.locker_id.clone_from(&target);
                moved_instances.push(id.clone());
            }
        }
        let mut moved_stacks = Vec::new();
        let mut moved_units = 0u64;
        for move_req in &request.stacks {
            let original = self
                .inventory
                .stacks
                .get(&move_req.stack_id)
                .cloned()
                .ok_or_else(|| WorldError::InsufficientItems {
                    sku: String::new(),
                    requested: move_req.qty.unwrap_or(1),
                    available: 0,
                })?;
            if original.owner_id != profile_id {
                return Err(WorldError::InsufficientItems {
                    sku: original.sku.clone(),
                    requested: move_req.qty.unwrap_or(1),
                    available: 0,
                });
            }
            let qty = move_req.qty.unwrap_or(original.qty);
            if qty == 0 || qty > original.qty {
                return Err(WorldError::InvalidQty(format!(
                    "cannot move {qty} of {} from stack {}",
                    original.sku, original.id
                )));
            }
            moved_units = moved_units.saturating_add(qty);
            if qty == original.qty {
                if let Some(stack) = self.inventory.stacks.get_mut(&original.id) {
                    stack.locker_id.clone_from(&target);
                }
                moved_stacks.push(original.id);
                continue;
            }
            let qty_i64 = i64::try_from(qty).map_err(|_| {
                WorldError::InvalidQty("stack move quantity exceeds supported range".to_string())
            })?;
            let original_qty_i64 = i64::try_from(original.qty).map_err(|_| {
                WorldError::InvalidQty("stack quantity exceeds supported range".to_string())
            })?;
            let taken_basis =
                mul_div_half_up(original.cost_basis_total_cents, qty_i64, original_qty_i64)
                    .ok_or_else(|| {
                        WorldError::Domain(domain::DomainError::arithmetic("stack move basis"))
                    })?
                    .max(0)
                    .min(original.cost_basis_total_cents.max(0));
            let remaining_qty = original.qty.checked_sub(qty).ok_or_else(|| {
                WorldError::InvalidQty(format!(
                    "cannot move {qty} of {} from stack {}",
                    original.sku, original.id
                ))
            })?;
            if remaining_qty == 0 {
                return Err(WorldError::InvalidQty(format!(
                    "partial move of stack {} would leave zero units",
                    original.id
                )));
            }
            let remaining_basis = original
                .cost_basis_total_cents
                .saturating_sub(taken_basis)
                .max(0);
            if let Some(stack) = self.inventory.stacks.get_mut(&original.id) {
                stack.qty = remaining_qty;
                stack.cost_basis_total_cents = remaining_basis;
            }
            let new_id = self.construct_stack_with_metadata(crate::inventory::StackMintSpec {
                owner_id: profile_id.to_string(),
                sku: original.sku.clone(),
                qty,
                cost_basis_total_cents: taken_basis,
                source: original.source.clone(),
                origin_source: original.effective_origin_source().to_string(),
                unlock_at_ms: original.unlock_at_ms,
                lock_kind: original.lock_kind,
                lock_scope: original.lock_scope,
                locker_id: target.clone(),
                promo_purchase: original.promo_purchase,
                collateral_id: None,
                acquired_at_ms: Some(original.acquired_at_ms),
            })?;
            moved_stacks.push(original.id.clone());
            moved_stacks.push(new_id);
        }
        if let Some(locker_id) = target.as_deref() {
            let moved_items = u64::try_from(moved_instances.len())
                .unwrap_or(u64::MAX)
                .saturating_add(moved_units);
            if moved_items > 0 {
                use crate::progression::events::ProgressEvent;
                use domain::enums::ObjectiveKind;
                let mut event = ProgressEvent::new(ObjectiveKind::PlaceLocker, moved_items);
                event.source = Some("locker".to_string());
                event.sku = Some(locker_id.to_string());
                event.at_ms = Some(self.world_time_ms);
                self.record_progress_event(profile_id, event);
            }
        }
        self.revision = self.revision.saturating_add(1);
        Ok(MoveInventoryResult {
            moved_instances,
            moved_stacks,
            locker_id: target,
            moved_stack_units: moved_units,
        })
    }
}
