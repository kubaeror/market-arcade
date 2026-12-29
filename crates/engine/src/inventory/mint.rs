//! Minting helpers for unique items and stackable lots.

use domain::enums::{LockKind, LockScope};

use crate::error::WorldError;
use crate::items::provenance::InstanceProvenance;

use super::sell::StackTake;
use super::state::{ItemInstance, ItemStack, StackLot, normalized_lock_scope};

/// Targeted undo record for one stack mint/merge (used by supply-chain action
/// rollback without cloning all inventory).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum StackInsertUndo {
    /// A new stack was inserted by id.
    Inserted(String),
    /// An existing stack was merged into; holds its exact previous value.
    Merged(ItemStack),
}

impl StackInsertUndo {
    /// Reverts this stack mutation on the world inventory.
    pub(crate) fn apply_undo(self, world: &mut crate::world::World) {
        match self {
            Self::Inserted(id) => {
                if let Some(removed) = world.inventory.stacks.remove(&id) {
                    world
                        .inventory
                        .on_stack_removed(&removed.id, &removed.owner_id, &removed.sku);
                }
            }
            Self::Merged(previous) => {
                world
                    .inventory
                    .stacks
                    .insert(previous.id.clone(), previous.clone());
                world
                    .inventory
                    .on_stack_inserted(&previous.id, &previous.owner_id, &previous.sku);
            }
        }
    }
}

/// Complete metadata for minting (or merging into) an inventory stack.
///
/// This is the single metadata-bearing stack constructor input: merge-key
/// fields (`source`, effective origin, normalized locks, `locker_id`,
/// `promo_purchase`, `collateral_id`) are fixed before insert so callers
/// cannot post-mutate them.
#[derive(Debug, Clone)]
pub struct StackMintSpec {
    /// Profile or bot actor id that will own the stack.
    pub owner_id: String,
    /// Stackable SKU id.
    pub sku: String,
    /// Units to mint.
    pub qty: u64,
    /// Total cost basis in integer USD cents.
    pub cost_basis_total_cents: i64,
    /// Latest acquisition source label.
    pub source: String,
    /// Provenance origin source (empty falls back to `source`).
    pub origin_source: String,
    /// Lock expiry.
    pub unlock_at_ms: Option<i64>,
    /// Lock kind.
    pub lock_kind: Option<LockKind>,
    /// Lock platform scope (normalized to `Both` when incomplete).
    pub lock_scope: LockScope,
    /// Locker assignment (`None` is the Main Shelf).
    pub locker_id: Option<String>,
    /// Promo-purchase marker.
    pub promo_purchase: bool,
    /// Credit collateral marker.
    pub collateral_id: Option<String>,
    /// Original acquisition timestamp (`None` defaults to world time).
    pub acquired_at_ms: Option<i64>,
}

impl Default for StackMintSpec {
    fn default() -> Self {
        Self {
            owner_id: String::new(),
            sku: String::new(),
            qty: 0,
            cost_basis_total_cents: 0,
            source: String::new(),
            origin_source: String::new(),
            unlock_at_ms: None,
            lock_kind: None,
            lock_scope: LockScope::Both,
            locker_id: None,
            promo_purchase: false,
            collateral_id: None,
            acquired_at_ms: None,
        }
    }
}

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
        self.mint_instance_scoped(
            owner_id,
            sku,
            float_micro,
            wear,
            edition,
            cost_basis_cents,
            source,
            unlock_at_ms,
            lock_kind,
            LockScope::Both,
        )
    }

    /// Mints a unique instance with an explicit lock platform scope. Legacy
    /// callers use [`Self::mint_instance`] which defaults to `Both`.
    ///
    /// # Errors
    ///
    /// Returns [`WorldError::InvalidQty`] when the owner or SKU is empty or
    /// when cost basis is negative.
    #[allow(clippy::too_many_arguments)]
    pub fn mint_instance_scoped(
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
        lock_scope: LockScope,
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
        let floatless = self
            .catalog
            .sku(sku)
            .is_some_and(crate::vault::unique::sku_is_floatless_unique);
        let float_micro = if floatless {
            0
        } else {
            float_micro.clamp(0, 1_000_000)
        };
        let pattern_seed = floatless.then_some(0);
        let (next_serial, id) = {
            let mut serial = self.inventory.next_instance_serial;
            loop {
                let candidate = format!("inst_{serial:08}");
                let next = serial.saturating_add(1);
                if !self.inventory.instances.contains_key(&candidate)
                    && !self.supply_ledger.contains_unique_instance(&candidate)
                {
                    break (next, candidate);
                }
                serial = next;
            }
        };
        let ledger_source = if source.trim().is_empty() {
            "mint_instance"
        } else {
            source
        };
        self.record_supply_mint(sku, 1, owner_id, Some(&id), ledger_source)?;
        self.inventory.next_instance_serial = next_serial;
        self.inventory.instances.insert(
            id.clone(),
            ItemInstance {
                id: id.clone(),
                sku: sku.to_string(),
                owner_id: owner_id.to_string(),
                float_micro,
                wear,
                edition,
                pattern_seed,
                acquired_at_ms: self.world_time_ms,
                unlock_at_ms,
                lock_kind,
                lock_scope: if unlock_at_ms.is_some() && lock_kind.is_some() {
                    lock_scope
                } else {
                    LockScope::Both
                },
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
        self.mint_stack_scoped(
            owner_id,
            sku,
            qty,
            cost_basis_total_cents,
            source,
            unlock_at_ms,
            lock_kind,
            LockScope::Both,
        )
    }

    /// Mints a stack with an explicit lock platform scope. Legacy callers
    /// use [`Self::mint_stack`] which defaults to `Both`.
    ///
    /// # Errors
    ///
    /// Returns [`WorldError::InvalidQty`] for zero quantity or negative basis.
    #[allow(clippy::too_many_arguments)]
    pub fn mint_stack_scoped(
        &mut self,
        owner_id: &str,
        sku: &str,
        qty: u64,
        cost_basis_total_cents: i64,
        source: &str,
        unlock_at_ms: Option<i64>,
        lock_kind: Option<LockKind>,
        lock_scope: LockScope,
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
        self.mint_stack_with_origin_scoped(
            owner_id,
            sku,
            qty,
            cost_basis_total_cents,
            source,
            source,
            unlock_at_ms,
            lock_kind,
            lock_scope,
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
        self.mint_stack_with_origin_scoped(
            owner_id,
            sku,
            qty,
            cost_basis_total_cents,
            source,
            origin_source,
            unlock_at_ms,
            lock_kind,
            LockScope::Both,
        )
    }

    /// Mints a stack preserving provenance while applying an explicit lock
    /// platform scope.
    ///
    /// # Errors
    ///
    /// Returns [`WorldError::InvalidQty`] for invalid owner/SKU/quantity/basis.
    #[allow(clippy::too_many_arguments)]
    pub fn mint_stack_with_origin_scoped(
        &mut self,
        owner_id: &str,
        sku: &str,
        qty: u64,
        cost_basis_total_cents: i64,
        source: &str,
        origin_source: &str,
        unlock_at_ms: Option<i64>,
        lock_kind: Option<LockKind>,
        lock_scope: LockScope,
    ) -> Result<String, WorldError> {
        self.mint_stack_with_metadata(StackMintSpec {
            owner_id: owner_id.to_string(),
            sku: sku.to_string(),
            qty,
            cost_basis_total_cents,
            source: source.to_string(),
            origin_source: origin_source.to_string(),
            unlock_at_ms,
            lock_kind,
            lock_scope,
            ..StackMintSpec::default()
        })
    }

    /// Validates and normalizes a stack constructor input without recording
    /// supply issuance.
    fn normalize_stack_spec(spec: &mut StackMintSpec) -> Result<(), WorldError> {
        if spec.owner_id.trim().is_empty() || spec.sku.trim().is_empty() {
            return Err(WorldError::InvalidQty(
                "owner_id and sku must not be empty".to_string(),
            ));
        }
        if spec.qty == 0 {
            return Err(WorldError::InvalidQty(
                "stack quantity must be positive".to_string(),
            ));
        }
        if spec.cost_basis_total_cents < 0 {
            return Err(WorldError::InvalidQty(
                "cost basis must not be negative".to_string(),
            ));
        }
        if spec.origin_source.is_empty() {
            spec.origin_source.clone_from(&spec.source);
        }
        spec.lock_scope = normalized_lock_scope(spec.unlock_at_ms, spec.lock_kind, spec.lock_scope);
        Ok(())
    }

    /// Mints a stack from complete lot metadata or merges into an existing
    /// compatible stack. This is a true issuance entry point and records the
    /// minted units in the supply ledger atomically.
    ///
    /// # Errors
    ///
    /// Returns [`WorldError::InvalidQty`] for invalid owner/SKU/quantity/basis.
    pub fn mint_stack_with_metadata(&mut self, spec: StackMintSpec) -> Result<String, WorldError> {
        let (id, _undo) = self.mint_stack_with_metadata_tracked(spec)?;
        Ok(id)
    }

    /// Mints a stack while returning a targeted undo record for the stack map
    /// mutation (new-stack id or previous merged-stack value).
    ///
    /// # Errors
    ///
    /// Same as [`Self::mint_stack_with_metadata`].
    pub(crate) fn mint_stack_with_metadata_tracked(
        &mut self,
        mut spec: StackMintSpec,
    ) -> Result<(String, StackInsertUndo), WorldError> {
        Self::normalize_stack_spec(&mut spec)?;
        let ledger_source = if spec.source.trim().is_empty() {
            "mint_stack"
        } else {
            spec.source.as_str()
        };
        self.record_supply_mint(&spec.sku, spec.qty, &spec.owner_id, None, ledger_source)?;
        Ok(self.insert_stack_tracked(spec))
    }

    /// Constructs/merges a stack for already-counted units (moves, splits,
    /// escrow returns, collateral re-inserts) without recording new supply.
    ///
    /// # Errors
    ///
    /// Returns [`WorldError::InvalidQty`] for invalid owner/SKU/quantity/basis.
    pub(crate) fn construct_stack_with_metadata(
        &mut self,
        mut spec: StackMintSpec,
    ) -> Result<String, WorldError> {
        Self::normalize_stack_spec(&mut spec)?;
        Ok(self.insert_stack(spec))
    }

    /// Moves already-counted stack units between two owners/buckets and
    /// constructs the receiver stack without changing minted/burned totals.
    ///
    /// # Errors
    ///
    /// Returns [`WorldError::InvalidQty`] for invalid spec or insufficient
    /// ledger balance.
    pub(crate) fn transfer_stack_with_metadata(
        &mut self,
        from_owner_id: &str,
        mut spec: StackMintSpec,
    ) -> Result<String, WorldError> {
        Self::normalize_stack_spec(&mut spec)?;
        let from_bucket = self.supply_owner_bucket(from_owner_id);
        let to_bucket = self.supply_owner_bucket(&spec.owner_id);
        self.supply_ledger
            .record_transfer(&spec.sku, spec.qty, from_bucket, to_bucket, None)
            .map_err(WorldError::from)?;
        Ok(self.insert_stack(spec))
    }

    /// Atomically moves already-counted stack units described by `takes` from
    /// `from_owner_id` to the receiver `spec`: prevalidates the ledger transfer
    /// and stack plan before mutating either, then commits both and inserts the
    /// receiver stack.
    ///
    /// # Errors
    ///
    /// Returns [`WorldError::InvalidQty`] for invalid spec, mismatched plan
    /// quantity/SKU, insufficient/conflicting ledger records or plan failure.
    pub(crate) fn transfer_stack_plan_with_metadata(
        &mut self,
        from_owner_id: &str,
        sku: &str,
        takes: &[StackTake],
        mut spec: StackMintSpec,
    ) -> Result<(String, Vec<StackLot>), WorldError> {
        Self::normalize_stack_spec(&mut spec)?;
        if spec.sku != sku {
            return Err(WorldError::InvalidQty(format!(
                "stack transfer plan SKU `{sku}` does not match spec `{}`",
                spec.sku
            )));
        }
        let planned_qty = takes
            .iter()
            .map(|take| take.qty)
            .try_fold(0_u64, u64::checked_add)
            .ok_or_else(|| WorldError::InvalidQty("stack plan quantity overflow".to_string()))?;
        if planned_qty != spec.qty {
            return Err(WorldError::InvalidQty(format!(
                "stack transfer plan quantity {planned_qty} does not match stack quantity {}",
                spec.qty
            )));
        }
        let from_bucket = self.supply_owner_bucket(from_owner_id);
        let to_bucket = self.supply_owner_bucket(&spec.owner_id);
        {
            let mut ledger = self.supply_ledger.overlay();
            ledger
                .record_transfer(&spec.sku, spec.qty, from_bucket, to_bucket, None)
                .map_err(WorldError::from)?;
        }
        self.validate_stack_plan_takes(from_owner_id, sku, takes)?;
        self.supply_ledger
            .record_transfer(&spec.sku, spec.qty, from_bucket, to_bucket, None)
            .map_err(WorldError::from)?;
        let lots = self.apply_stack_plan_validated(from_owner_id, sku, takes);
        let id = self.insert_stack(spec);
        Ok((id, lots))
    }

    /// Atomically applies a stack sale plan to the buyer: prevalidates the
    /// ledger transfer and stack plan before mutating either, then commits both
    /// and inserts the receiver stack. No virtual remainder may be minted;
    /// `takes` must cover the full `spec.qty`.
    ///
    /// # Errors
    ///
    /// Returns [`WorldError::InvalidQty`] for invalid spec or mismatched plan
    /// quantity/SKU, [`WorldError::InsufficientItems`] for plan failure or
    /// ledger transfer errors.
    pub(crate) fn deliver_stack_sale_plan_with_metadata(
        &mut self,
        from_owner_id: &str,
        sku: &str,
        takes: &[StackTake],
        mut spec: StackMintSpec,
    ) -> Result<(String, Vec<StackLot>), WorldError> {
        Self::normalize_stack_spec(&mut spec)?;
        if spec.sku != sku {
            return Err(WorldError::InvalidQty(format!(
                "stack sale plan SKU `{sku}` does not match spec `{}`",
                spec.sku
            )));
        }
        let planned_qty = takes
            .iter()
            .map(|take| take.qty)
            .try_fold(0_u64, u64::checked_add)
            .ok_or_else(|| WorldError::InvalidQty("stack sale quantity overflow".to_string()))?;
        if planned_qty != spec.qty {
            return Err(WorldError::InvalidQty(format!(
                "concrete sale quantity {planned_qty} does not match stack quantity {}",
                spec.qty
            )));
        }
        let from_bucket = self.supply_owner_bucket(from_owner_id);
        let to_bucket = self.supply_owner_bucket(&spec.owner_id);
        {
            let mut ledger = self.supply_ledger.overlay();
            ledger
                .record_transfer(&spec.sku, spec.qty, from_bucket, to_bucket, None)
                .map_err(WorldError::from)?;
        }
        self.validate_stack_plan_takes(from_owner_id, sku, takes)?;
        self.supply_ledger
            .record_transfer(&spec.sku, spec.qty, from_bucket, to_bucket, None)
            .map_err(WorldError::from)?;
        let lots = self.apply_stack_plan_validated(from_owner_id, sku, takes);
        let id = self.insert_stack(spec);
        Ok((id, lots))
    }

    fn insert_stack(&mut self, spec: StackMintSpec) -> String {
        self.insert_stack_tracked(spec).0
    }

    fn insert_stack_tracked(&mut self, spec: StackMintSpec) -> (String, StackInsertUndo) {
        let origin = if spec.origin_source.is_empty() {
            spec.source.clone()
        } else {
            spec.origin_source.clone()
        };
        let effective_scope =
            normalized_lock_scope(spec.unlock_at_ms, spec.lock_kind, spec.lock_scope);
        let acquired = spec.acquired_at_ms.unwrap_or(self.world_time_ms);
        let matches_spec = |stack: &ItemStack| {
            stack.owner_id == spec.owner_id
                && stack.sku == spec.sku
                && stack.source == spec.source
                && stack.effective_origin_source() == origin.as_str()
                && stack.unlock_at_ms == spec.unlock_at_ms
                && stack.lock_kind == spec.lock_kind
                && normalized_lock_scope(stack.unlock_at_ms, stack.lock_kind, stack.lock_scope)
                    == effective_scope
                && stack.locker_id == spec.locker_id
                && stack.promo_purchase == spec.promo_purchase
                && stack.collateral_id == spec.collateral_id
        };
        let existing = if let Some(ids) = self
            .inventory
            .indexed_stack_ids_for(&spec.owner_id, &spec.sku)
        {
            ids.iter()
                .filter_map(|id| self.inventory.stacks.get(id))
                .find(|stack| matches_spec(stack))
                .cloned()
        } else {
            self.inventory
                .stacks
                .values()
                .find(|stack| matches_spec(stack))
                .cloned()
        };
        if let Some(previous) = existing {
            let id = previous.id.clone();
            if let Some(stack) = self.inventory.stacks.get_mut(&id) {
                stack.qty = stack.qty.saturating_add(spec.qty);
                stack.cost_basis_total_cents = stack
                    .cost_basis_total_cents
                    .saturating_add(spec.cost_basis_total_cents);
                stack.acquired_at_ms = stack.acquired_at_ms.min(acquired);
            }
            return (id, StackInsertUndo::Merged(previous));
        }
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
                owner_id: spec.owner_id.clone(),
                sku: spec.sku.clone(),
                qty: spec.qty,
                cost_basis_total_cents: spec.cost_basis_total_cents,
                acquired_at_ms: acquired,
                unlock_at_ms: spec.unlock_at_ms,
                lock_kind: spec.lock_kind,
                lock_scope: effective_scope,
                source: spec.source,
                origin_source: origin,
                locker_id: spec.locker_id,
                collateral_id: spec.collateral_id,
                promo_purchase: spec.promo_purchase,
            },
        );
        self.inventory
            .on_stack_inserted(&id, &spec.owner_id, &spec.sku);
        (id.clone(), StackInsertUndo::Inserted(id))
    }

    /// Sets pattern metadata on a minted instance, normalizing floatless
    /// unique SKUs to `float_micro = 0`, `pattern_seed = Some(0)` and no
    /// pattern tier/label regardless of the caller's drawn attributes.
    pub fn apply_instance_attributes(
        &mut self,
        instance_id: &str,
        pattern_seed: u32,
        tier: Option<String>,
        label: Option<String>,
    ) {
        let Some(sku) = self
            .inventory
            .instances
            .get(instance_id)
            .map(|instance| instance.sku.clone())
        else {
            return;
        };
        let floatless = self
            .catalog
            .sku(&sku)
            .is_some_and(crate::vault::unique::sku_is_floatless_unique);
        if let Some(instance) = self.inventory.instances.get_mut(instance_id) {
            if floatless {
                instance.float_micro = 0;
                instance.pattern_seed = Some(0);
                instance.pattern_tier = None;
                instance.pattern_label = None;
            } else {
                instance.pattern_seed = Some(pattern_seed);
                instance.pattern_tier = tier;
                instance.pattern_label = label;
            }
        }
    }

    /// Returns stack lots to `owner_id`, preserving each lot's acquisition
    /// metadata, lock fields (`unlock_at_ms`, `lock_kind`, `lock_scope`),
    /// provenance, locker/collateral marker and promo flag. `source` is used
    /// only for legacy lots without a recorded source.
    ///
    /// Lots only originate from detached escrow rows of previously validated
    /// inventory stacks, so this inserts/merges directly through the
    /// infallible [`Self::insert_stack`] path (no mint error can be dropped).
    pub fn return_stack_lots(&mut self, owner_id: &str, lots: &[StackLot], source: &str) {
        for lot in lots {
            if lot.qty == 0 {
                continue;
            }
            let lot_source = if lot.source.is_empty() {
                source
            } else {
                lot.source.as_str()
            };
            let origin = if lot.origin_source.is_empty() {
                lot_source
            } else {
                lot.origin_source.as_str()
            };
            debug_assert!(!owner_id.trim().is_empty() && !lot.sku.trim().is_empty());
            debug_assert!(lot.cost_basis_cents >= 0);
            self.insert_stack(StackMintSpec {
                owner_id: owner_id.to_string(),
                sku: lot.sku.clone(),
                qty: lot.qty,
                cost_basis_total_cents: lot.cost_basis_cents,
                source: lot_source.to_string(),
                origin_source: origin.to_string(),
                unlock_at_ms: lot.unlock_at_ms,
                lock_kind: lot.lock_kind,
                lock_scope: lot.lock_scope,
                locker_id: lot.locker_id.clone(),
                promo_purchase: lot.promo_purchase,
                collateral_id: lot.collateral_id.clone(),
                acquired_at_ms: lot.acquired_at_ms,
            });
        }
    }
}
