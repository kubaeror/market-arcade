//! Inventory primitives owned by Task 5: unique skin instances, stackable
//! items, ownership, escrow markers and trade locks.
//!
//! Task 6 extends these structures with lockers, containers, stickers,
//! provenance and tooling. Keeping the base types here lets the market escrow
//! and transfer items without depending on the vault storefront.

pub mod lockers;
pub mod queries;
mod sell;
pub mod watchlist;

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use domain::enums::LockKind;

use crate::error::WorldError;
use crate::items::provenance::InstanceProvenance;

pub use lockers::{
    ApplyAutoFileResult, AutoFileConditions, AutoFileMove, AutoFileRule, AutoFileRuleInput,
    AutoFileRuleUpdate, DeleteLockerResult, MoveInventoryRequest, MoveInventoryResult,
    StackMoveRequest,
};
pub use queries::{
    InventoryInstanceView, InventorySnapshot, InventoryStackView, LockerSummaryView,
};
pub use sell::{SellPlan, StackTake};
pub use watchlist::WatchlistToggleResult;

/// One sticker applied to a unique instance slot (no removal/scraping).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppliedSticker {
    /// Slot index (`0..=3`, empty slots are absent entries).
    pub slot: u8,
    /// Sticker SKU applied.
    pub sticker_sku: String,
    /// Game-time application timestamp.
    pub applied_at_ms: i64,
    /// Cost basis contribution of this sticker in cents.
    #[serde(default)]
    pub cost_basis_cents: i64,
}

/// One unique item instance (a specific skin variant copy).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ItemInstance {
    /// Stable instance id (`inst_00000001`).
    pub id: String,
    /// SKU id (`unique_skin_variant`).
    pub sku: String,
    /// Profile or bot actor id currently owning the instance.
    pub owner_id: String,
    /// Float in micro-units (`0..=1_000_000`).
    #[serde(default)]
    pub float_micro: i64,
    /// Wear code (`fn`, `mw`, `ft`, `ww`, `bs`) when applicable.
    #[serde(default)]
    pub wear: Option<String>,
    /// Edition (`normal`, `stattrak`, `souvenir`) when applicable.
    #[serde(default)]
    pub edition: Option<String>,
    /// Deterministic pattern seed (Task 6 pattern families).
    #[serde(default)]
    pub pattern_seed: Option<u32>,
    /// Game-time acquisition timestamp.
    #[serde(default)]
    pub acquired_at_ms: i64,
    /// Game-time lock expiry (`None` or `<= world_time_ms` means unlocked).
    #[serde(default)]
    pub unlock_at_ms: Option<i64>,
    /// Kind of lock currently applied.
    #[serde(default)]
    pub lock_kind: Option<LockKind>,
    /// Cost basis in integer USD cents.
    #[serde(default)]
    pub cost_basis_cents: i64,
    /// Source label (`market`, `reward`, `container`, …).
    #[serde(default)]
    pub source: String,
    /// Preserved provenance origin source across transfers (`armory`,
    /// `liquidation`, `market`, `vault`, …). Empty on older snapshots falls
    /// back to `source`.
    #[serde(default)]
    pub origin_source: String,
    /// Order/iceberg group holding this instance in escrow, if any.
    #[serde(default)]
    pub escrow_order_id: Option<String>,
    /// Credit collateral marker (`Some` while pledged to Lombard).
    #[serde(default)]
    pub collateral_id: Option<String>,
    /// Pattern label (Doppler phase, Fade %, Case Hardened tier, …).
    #[serde(default)]
    pub pattern_label: Option<String>,
    /// Pattern tier key (`ruby`, `sapphire`, `blue_gem`, `fade`, …).
    #[serde(default)]
    pub pattern_tier: Option<String>,
    /// Applied stickers (slots are immutable once filled).
    #[serde(default)]
    pub stickers: Vec<AppliedSticker>,
    /// Locker assignment (`None` is the Main Shelf).
    #[serde(default)]
    pub locker_id: Option<String>,
    /// Provenance/pedigree state (rare & expensive items only).
    #[serde(default)]
    pub provenance: InstanceProvenance,
    /// True when bought from VAULT730 at a promo price; Vault buyback is
    /// capped to the purchase basis so promos cannot form riskless loops.
    #[serde(default)]
    pub promo_purchase: bool,
}

impl ItemInstance {
    /// Effective provenance source for quest/trade filters.
    #[must_use]
    pub fn effective_origin_source(&self) -> &str {
        if self.origin_source.is_empty() {
            &self.source
        } else {
            &self.origin_source
        }
    }

    /// Preserves the current source as provenance origin before a transfer
    /// overwrites `source` with the new acquisition label.
    pub fn preserve_origin_before_transfer(&mut self) {
        if self.origin_source.is_empty() {
            self.origin_source.clone_from(&self.source);
        }
    }

    /// Whether the instance is locked at game time `world_time_ms`.
    #[must_use]
    pub fn is_locked(&self, world_time_ms: i64) -> bool {
        self.unlock_at_ms.is_some_and(|until| until > world_time_ms)
    }

    /// Whether the instance is currently escrowed by an order or pledged as
    /// credit collateral.
    #[must_use]
    pub fn is_escrowed(&self) -> bool {
        self.escrow_order_id.is_some() || self.collateral_id.is_some()
    }

    /// Whether the instance is pledged as credit collateral.
    #[must_use]
    pub fn is_collateral(&self) -> bool {
        self.collateral_id.is_some()
    }
}

/// One stack of identical stackable items (stickers, cases, keys, …).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ItemStack {
    /// Stable stack id (`stk_00000001`).
    pub id: String,
    /// Profile or bot actor id currently owning the stack.
    pub owner_id: String,
    /// Stackable SKU id.
    pub sku: String,
    /// Number of units in the stack.
    pub qty: u64,
    /// Total cost basis of the stack in integer USD cents.
    #[serde(default)]
    pub cost_basis_total_cents: i64,
    /// Game-time acquisition timestamp.
    #[serde(default)]
    pub acquired_at_ms: i64,
    /// Game-time lock expiry.
    #[serde(default)]
    pub unlock_at_ms: Option<i64>,
    /// Kind of lock currently applied.
    #[serde(default)]
    pub lock_kind: Option<LockKind>,
    /// Source label.
    #[serde(default)]
    pub source: String,
    /// Preserved provenance origin source across transfers.
    #[serde(default)]
    pub origin_source: String,
    /// Locker assignment (Task 6 extends lockers).
    #[serde(default)]
    pub locker_id: Option<String>,
    /// Credit collateral marker (`Some` while pledged to Lombard).
    #[serde(default)]
    pub collateral_id: Option<String>,
    /// True when bought from VAULT730 at a promo price; Vault buyback is
    /// capped to the purchase basis so promos cannot form riskless loops.
    #[serde(default)]
    pub promo_purchase: bool,
}

impl ItemStack {
    /// Effective provenance source for quest/trade filters.
    #[must_use]
    pub fn effective_origin_source(&self) -> &str {
        if self.origin_source.is_empty() {
            &self.source
        } else {
            &self.origin_source
        }
    }

    /// Whether the stack is locked at game time `world_time_ms`.
    #[must_use]
    pub fn is_locked(&self, world_time_ms: i64) -> bool {
        self.unlock_at_ms.is_some_and(|until| until > world_time_ms)
    }

    /// Whether the stack is pledged as credit collateral.
    #[must_use]
    pub fn is_collateral(&self) -> bool {
        self.collateral_id.is_some()
    }
}

/// A quantity lot detached from a stack (held in order escrow or returned).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StackLot {
    /// SKU the lot belongs to.
    pub sku: String,
    /// Units in the lot.
    pub qty: u64,
    /// Proportional cost basis in cents.
    #[serde(default)]
    pub cost_basis_cents: i64,
    /// Preserved provenance origin source of the detached stack units.
    #[serde(default)]
    pub origin_source: String,
    /// Promo-purchase marker preserved across escrow and returns.
    #[serde(default)]
    pub promo_purchase: bool,
}

/// Transient owner/sku → item-id index used for bounded inventory queries.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct OwnerIndex {
    /// owner → sku → instance ids.
    pub instances: BTreeMap<String, BTreeMap<String, BTreeSet<String>>>,
    /// owner → sku → stack ids.
    pub stacks: BTreeMap<String, BTreeMap<String, BTreeSet<String>>>,
}

/// All inventory primitives stored in the world snapshot.
#[derive(Serialize, Deserialize)]
pub struct InventoryState {
    /// Next instance serial.
    #[serde(default = "one")]
    pub next_instance_serial: u64,
    /// Next stack serial.
    #[serde(default = "one")]
    pub next_stack_serial: u64,
    /// Unique instances keyed by id.
    #[serde(default)]
    pub instances: BTreeMap<String, ItemInstance>,
    /// Stackable stacks keyed by id.
    #[serde(default)]
    pub stacks: BTreeMap<String, ItemStack>,
    /// Transient derived index (rebuilt lazily after load/clone).
    #[serde(skip, default)]
    pub(crate) owner_index: Option<OwnerIndex>,
}

const fn one() -> u64 {
    1
}

impl Default for InventoryState {
    fn default() -> Self {
        Self {
            next_instance_serial: 1,
            next_stack_serial: 1,
            instances: BTreeMap::new(),
            stacks: BTreeMap::new(),
            owner_index: None,
        }
    }
}

impl Clone for InventoryState {
    fn clone(&self) -> Self {
        Self {
            next_instance_serial: self.next_instance_serial,
            next_stack_serial: self.next_stack_serial,
            instances: self.instances.clone(),
            stacks: self.stacks.clone(),
            owner_index: None,
        }
    }
}

impl PartialEq for InventoryState {
    fn eq(&self, other: &Self) -> bool {
        self.next_instance_serial == other.next_instance_serial
            && self.next_stack_serial == other.next_stack_serial
            && self.instances == other.instances
            && self.stacks == other.stacks
    }
}

impl Eq for InventoryState {}

#[allow(clippy::missing_fields_in_debug)]
impl std::fmt::Debug for InventoryState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("InventoryState")
            .field("next_instance_serial", &self.next_instance_serial)
            .field("next_stack_serial", &self.next_stack_serial)
            .field("instances", &self.instances)
            .field("stacks", &self.stacks)
            .finish()
    }
}

impl InventoryState {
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
    pub(crate) fn ensure_owner_index(&mut self) {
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

    /// Returns one owned instance.
    #[must_use]
    pub fn instance(&self, instance_id: &str) -> Option<&ItemInstance> {
        self.inventory.instances.get(instance_id)
    }

    /// Returns all instances owned by `owner_id`.
    #[must_use]
    pub fn owned_instances(&self, owner_id: &str) -> Vec<&ItemInstance> {
        if let Some(ids) = self.indexed_owned_instance_ids(owner_id) {
            let mut ids: Vec<&String> = ids.collect();
            ids.sort();
            return ids
                .into_iter()
                .filter_map(|id| self.inventory.instances.get(id))
                .collect();
        }
        self.inventory
            .instances
            .values()
            .filter(|instance| instance.owner_id == owner_id)
            .collect()
    }

    /// Returns all stacks owned by `owner_id`.
    #[must_use]
    pub fn owned_stacks(&self, owner_id: &str) -> Vec<&ItemStack> {
        if let Some(ids) = self.indexed_owned_stack_ids(owner_id) {
            let mut ids: Vec<&String> = ids.collect();
            ids.sort();
            return ids
                .into_iter()
                .filter_map(|id| self.inventory.stacks.get(id))
                .filter(|stack| stack.qty > 0)
                .collect();
        }
        self.inventory
            .stacks
            .values()
            .filter(|stack| stack.owner_id == owner_id && stack.qty > 0)
            .collect()
    }

    /// Counts unlocked, unescrowed units of `sku` owned by `owner_id`.
    #[must_use]
    pub fn available_units(&self, owner_id: &str, sku: &str, stackable: bool) -> u64 {
        let now = self.world_time_ms;
        if stackable {
            if let Some(by_sku) = self
                .inventory
                .owner_index
                .as_ref()
                .and_then(|index| index.stacks.get(owner_id))
            {
                let Some(ids) = by_sku.get(sku) else {
                    return 0;
                };
                return ids
                    .iter()
                    .filter_map(|id| self.inventory.stacks.get(id))
                    .filter(|stack| {
                        stack.qty > 0 && !stack.is_locked(now) && !stack.is_collateral()
                    })
                    .map(|stack| stack.qty)
                    .fold(0u64, u64::saturating_add);
            }
            self.inventory
                .stacks
                .values()
                .filter(|stack| {
                    stack.owner_id == owner_id
                        && stack.sku == sku
                        && stack.qty > 0
                        && !stack.is_locked(now)
                        && !stack.is_collateral()
                })
                .map(|stack| stack.qty)
                .fold(0u64, u64::saturating_add)
        } else {
            if let Some(by_sku) = self
                .inventory
                .owner_index
                .as_ref()
                .and_then(|index| index.instances.get(owner_id))
            {
                let Some(ids) = by_sku.get(sku) else {
                    return 0;
                };
                return u64::try_from(
                    ids.iter()
                        .filter_map(|id| self.inventory.instances.get(id))
                        .filter(|instance| !instance.is_escrowed() && !instance.is_locked(now))
                        .count(),
                )
                .unwrap_or(u64::MAX);
            }
            u64::try_from(
                self.inventory
                    .instances
                    .values()
                    .filter(|instance| {
                        instance.owner_id == owner_id
                            && instance.sku == sku
                            && !instance.is_escrowed()
                            && !instance.is_locked(now)
                    })
                    .count(),
            )
            .unwrap_or(u64::MAX)
        }
    }

    /// Owned instance ids from the transient index, when built. Owners with
    /// no indexed items yield an empty iterator (not a fallback scan).
    pub(crate) fn indexed_owned_instance_ids(
        &self,
        owner: &str,
    ) -> Option<impl Iterator<Item = &String>> {
        self.inventory.owner_index.as_ref().map(|index| {
            index
                .instances
                .get(owner)
                .into_iter()
                .flat_map(|by_sku| by_sku.values().flatten())
        })
    }

    /// Owned stack ids from the transient index, when built.
    pub(crate) fn indexed_owned_stack_ids(
        &self,
        owner: &str,
    ) -> Option<impl Iterator<Item = &String>> {
        self.inventory.owner_index.as_ref().map(|index| {
            index
                .stacks
                .get(owner)
                .into_iter()
                .flat_map(|by_sku| by_sku.values().flatten())
        })
    }

    /// Marks unique instances as escrowed by `order_id` (or clears with `None`).
    pub fn set_instances_escrow(&mut self, ids: &[String], order_id: Option<&str>) {
        for id in ids {
            if let Some(instance) = self.inventory.instances.get_mut(id) {
                instance.escrow_order_id = order_id.map(str::to_string);
            }
        }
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

    /// Credits or debits a non-profile actor's Market cash account. The
    /// canonical finite wallet is `venue_accounts`; `market.actor_cash` is kept
    /// as a synchronized mirror for matching/escrow code and legacy snapshots.
    pub fn adjust_actor_cash(&mut self, actor_id: &str, delta_cents: i64) -> i64 {
        let next = if let Some(account) = self.venue_accounts.accounts.get_mut(actor_id) {
            account.market_cents = account.market_cents.saturating_add(delta_cents);
            account.market_cents
        } else {
            let entry = self
                .market
                .actor_cash
                .entry(actor_id.to_string())
                .or_insert(0);
            *entry = entry.saturating_add(delta_cents);
            *entry
        };
        self.market.actor_cash.insert(actor_id.to_string(), next);
        next
    }

    /// Non-profile actor Market cash balance (venue account when present,
    /// otherwise the synchronized matching mirror).
    #[must_use]
    pub fn actor_cash(&self, actor_id: &str) -> i64 {
        if let Some(account) = self.venue_accounts.accounts.get(actor_id) {
            return account.market_cents;
        }
        self.market.actor_cash.get(actor_id).copied().unwrap_or(0)
    }
}
