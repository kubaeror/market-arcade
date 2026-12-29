//! Server-side inventory valuation views: cost basis, FVM, P&L per instance
//! and stack, plus locker overview summaries (Task 6).

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::inventory::AppliedSticker;
use crate::items::provenance::InstanceProvenance;
use crate::vault::pricing;

/// One unique instance with cost basis, FVM value and P&L.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[allow(clippy::struct_excessive_bools)]
pub struct InventoryInstanceView {
    /// Instance id.
    pub id: String,
    /// SKU id.
    pub sku: String,
    /// Base item id.
    pub base_id: String,
    /// Category id.
    pub category: String,
    /// Rarity id.
    pub rarity: String,
    /// Collection id when applicable.
    pub collection: Option<String>,
    /// Float in micro-units.
    pub float_micro: i64,
    /// Wear code.
    pub wear: Option<String>,
    /// Edition code.
    pub edition: Option<String>,
    /// Pattern seed.
    pub pattern_seed: Option<u32>,
    /// Pattern label.
    pub pattern_label: Option<String>,
    /// Pattern tier.
    pub pattern_tier: Option<String>,
    /// Acquired game time.
    pub acquired_at_ms: i64,
    /// Unlock game time.
    pub unlock_at_ms: Option<i64>,
    /// Lock kind.
    pub lock_kind: Option<domain::enums::LockKind>,
    /// Whether the instance is locked now (any active lock, legacy flag).
    pub locked: bool,
    /// Platform scope of the active lock (`both` for legacy/unlocked records).
    pub lock_scope: domain::enums::LockScope,
    /// Whether the instance is locked for Market actions now.
    pub locked_market: bool,
    /// Whether the instance is locked for non-Market (Platform 2) actions now.
    pub locked_non_market: bool,
    /// Escrow order id when listed.
    pub escrow_order_id: Option<String>,
    /// Cost basis in cents.
    pub cost_basis_cents: i64,
    /// Fair value in cents.
    pub value_cents: i64,
    /// Unrealized P&L in cents.
    pub pnl_cents: i64,
    /// Source label.
    pub source: String,
    /// Locker assignment (`None` = Main Shelf).
    pub locker_id: Option<String>,
    /// Applied stickers.
    pub stickers: Vec<AppliedSticker>,
    /// Provenance state.
    pub provenance: InstanceProvenance,
    /// Catalog tags.
    pub tags: Vec<String>,
    /// Promo-purchase marker (capped Vault buyback for life).
    #[serde(default)]
    pub promo_purchase: bool,
    /// Whether the SKU is tradable at player venues (false for keys and the
    /// collectibles and souvenir-only stickers; legacy owned items remain
    /// owned). SKU-level buyback/retail eligibility follows the same
    /// tradability classification; entry lock/escrow state is separate.
    #[serde(default)]
    pub tradable: bool,
}

/// One stack with average cost, FVM value and P&L.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[allow(clippy::struct_excessive_bools)]
pub struct InventoryStackView {
    /// Stack id.
    pub id: String,
    /// Stackable SKU id.
    pub sku: String,
    /// Base item id.
    pub base_id: String,
    /// Category id.
    pub category: String,
    /// Rarity id.
    pub rarity: String,
    /// Collection id when applicable.
    pub collection: Option<String>,
    /// Stack quantity.
    pub qty: u64,
    /// Total cost basis in cents.
    pub cost_basis_total_cents: i64,
    /// Average unit cost in cents.
    pub unit_cost_cents: i64,
    /// Unit FVM value in cents.
    pub unit_value_cents: i64,
    /// Total stack FVM value in cents.
    pub total_value_cents: i64,
    /// Unrealized P&L in cents.
    pub pnl_cents: i64,
    /// Acquired game time.
    pub acquired_at_ms: i64,
    /// Unlock game time.
    pub unlock_at_ms: Option<i64>,
    /// Lock kind.
    pub lock_kind: Option<domain::enums::LockKind>,
    /// Whether the stack is locked now (any active lock, legacy flag).
    pub locked: bool,
    /// Platform scope of the active lock (`both` for legacy/unlocked records).
    pub lock_scope: domain::enums::LockScope,
    /// Whether the stack is locked for Market actions now.
    pub locked_market: bool,
    /// Whether the stack is locked for non-Market (Platform 2) actions now.
    pub locked_non_market: bool,
    /// Source label.
    pub source: String,
    /// Locker assignment (`None` = Main Shelf).
    pub locker_id: Option<String>,
    /// Catalog tags.
    pub tags: Vec<String>,
    /// Item type from the base (`sticker`, `container`, `key`, `collectible`).
    pub item_type: String,
    /// Container kind when the base is a container.
    pub container_type: Option<String>,
    /// Whether the SKU is an openable container.
    pub is_container: bool,
    /// Promo-purchase marker (capped Vault buyback for life).
    #[serde(default)]
    pub promo_purchase: bool,
    /// Whether the SKU is tradable at player venues (false for keys and the
    /// collectibles and souvenir-only stickers; legacy owned items remain
    /// owned). SKU-level buyback/retail eligibility follows the same
    /// tradability classification; entry lock/escrow state is separate.
    #[serde(default)]
    pub tradable: bool,
}

/// Locker summary with item counters and FVM.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LockerSummaryView {
    /// Locker id.
    pub id: String,
    /// Display name.
    pub name: String,
    /// Icon key.
    pub icon: String,
    /// Accent color.
    pub color: String,
    /// Whether this is the Main Shelf.
    pub is_main: bool,
    /// Instance count in this locker.
    pub instance_count: usize,
    /// Stack line count in this locker.
    pub stack_count: usize,
    /// Total units (instances + stack quantities).
    pub total_units: u64,
    /// Total FVM value in cents.
    pub total_value_cents: i64,
}

/// Full inventory snapshot for server grouping/sorting/filtering.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InventorySnapshot {
    /// All owned non-escrowed instances (ordered by id).
    pub instances: Vec<InventoryInstanceView>,
    /// Owned stacks (ordered by id).
    pub stacks: Vec<InventoryStackView>,
    /// Total inventory FVM value in cents.
    pub total_value_cents: i64,
    /// Total cost basis in cents.
    pub total_cost_basis_cents: i64,
    /// Total unrealized P&L in cents.
    pub total_pnl_cents: i64,
    /// Locker summaries with Main Shelf first.
    pub lockers: Vec<LockerSummaryView>,
    /// Main Shelf locker id.
    pub main_locker_id: Option<String>,
}

impl crate::world::World {
    /// Builds the complete inventory valuation view for `profile_id`.
    #[must_use]
    #[allow(clippy::too_many_lines)]
    pub fn inventory_snapshot(&self, profile_id: &str) -> InventorySnapshot {
        let now = self.world_time_ms;
        let mut instances = Vec::new();
        let mut instance_ids: Vec<String> =
            if let Some(ids) = self.indexed_owned_instance_ids(profile_id) {
                ids.cloned().collect()
            } else {
                self.inventory
                    .instances
                    .values()
                    .filter(|instance| instance.owner_id == profile_id)
                    .map(|instance| instance.id.clone())
                    .collect()
            };
        instance_ids.sort();
        for id in instance_ids {
            let Some(instance) = self.inventory.instances.get(&id) else {
                continue;
            };
            let Some(meta) = self.catalog.sku(&instance.sku) else {
                continue;
            };
            let value = pricing::instance_value_cents(self, instance);
            instances.push(InventoryInstanceView {
                id: instance.id.clone(),
                sku: instance.sku.clone(),
                base_id: meta.base_id.clone(),
                category: meta.category.clone(),
                rarity: meta.rarity.clone(),
                collection: meta.collection.clone(),
                float_micro: instance.float_micro,
                wear: instance.wear.clone(),
                edition: instance.edition.clone(),
                pattern_seed: instance.pattern_seed,
                pattern_label: instance.pattern_label.clone(),
                pattern_tier: instance.pattern_tier.clone(),
                acquired_at_ms: instance.acquired_at_ms,
                unlock_at_ms: instance.unlock_at_ms,
                lock_kind: instance.lock_kind,
                locked: instance.is_locked(now),
                lock_scope: instance.lock_scope,
                locked_market: instance.is_locked_for(now, domain::enums::TradePlatform::Market),
                locked_non_market: instance
                    .is_locked_for(now, domain::enums::TradePlatform::NonMarket),
                escrow_order_id: instance.escrow_order_id.clone(),
                cost_basis_cents: instance.cost_basis_cents,
                value_cents: value,
                pnl_cents: value.saturating_sub(instance.cost_basis_cents),
                source: instance.source.clone(),
                locker_id: instance.locker_id.clone(),
                stickers: instance.stickers.clone(),
                provenance: instance.provenance.clone(),
                tags: meta.tags.clone(),
                promo_purchase: instance.promo_purchase,
                tradable: self.is_sku_tradable(&instance.sku),
            });
        }
        let mut stacks = Vec::new();
        let mut stack_ids: Vec<String> = if let Some(ids) = self.indexed_owned_stack_ids(profile_id)
        {
            ids.filter_map(|id| {
                self.inventory
                    .stacks
                    .get(id)
                    .filter(|stack| stack.qty > 0)
                    .map(|stack| stack.id.clone())
            })
            .collect()
        } else {
            self.inventory
                .stacks
                .values()
                .filter(|stack| stack.owner_id == profile_id && stack.qty > 0)
                .map(|stack| stack.id.clone())
                .collect()
        };
        stack_ids.sort();
        for id in stack_ids {
            let Some(stack) = self.inventory.stacks.get(&id) else {
                continue;
            };
            let Some(meta) = self.catalog.sku(&stack.sku) else {
                continue;
            };
            let unit_value = pricing::stack_unit_value_cents(self, &stack.sku);
            let total_value = i64::try_from(stack.qty)
                .unwrap_or(i64::MAX)
                .saturating_mul(unit_value);
            let unit_cost = if stack.qty > 0 {
                stack.cost_basis_total_cents / i64::try_from(stack.qty).unwrap_or(1).max(1)
            } else {
                0
            };
            let base = self.catalog.base(&meta.base_id);
            let container = self.catalog.container_by_sku(&stack.sku);
            stacks.push(InventoryStackView {
                id: stack.id.clone(),
                sku: stack.sku.clone(),
                base_id: meta.base_id.clone(),
                category: meta.category.clone(),
                rarity: meta.rarity.clone(),
                collection: meta.collection.clone(),
                qty: stack.qty,
                cost_basis_total_cents: stack.cost_basis_total_cents,
                unit_cost_cents: unit_cost,
                unit_value_cents: unit_value,
                total_value_cents: total_value,
                pnl_cents: total_value.saturating_sub(stack.cost_basis_total_cents),
                acquired_at_ms: stack.acquired_at_ms,
                unlock_at_ms: stack.unlock_at_ms,
                lock_kind: stack.lock_kind,
                locked: stack.is_locked(now),
                lock_scope: stack.lock_scope,
                locked_market: stack.is_locked_for(now, domain::enums::TradePlatform::Market),
                locked_non_market: stack
                    .is_locked_for(now, domain::enums::TradePlatform::NonMarket),
                source: stack.source.clone(),
                locker_id: stack.locker_id.clone(),
                tags: meta.tags.clone(),
                item_type: base.map_or_else(String::new, |base| base.item_type.clone()),
                container_type: base
                    .filter(|base| base.item_type == "container")
                    .and_then(|base| base.kind.clone()),
                is_container: container.is_some(),
                promo_purchase: stack.promo_purchase,
                tradable: self.is_sku_tradable(&stack.sku),
            });
        }
        let instances_value: i64 = instances
            .iter()
            .map(|item| item.value_cents)
            .fold(0i64, i64::saturating_add);
        let instances_cost: i64 = instances
            .iter()
            .map(|item| item.cost_basis_cents)
            .fold(0i64, i64::saturating_add);
        let stacks_value: i64 = stacks
            .iter()
            .map(|item| item.total_value_cents)
            .fold(0i64, i64::saturating_add);
        let stacks_cost: i64 = stacks
            .iter()
            .map(|item| item.cost_basis_total_cents)
            .fold(0i64, i64::saturating_add);
        let total_value_cents = instances_value.saturating_add(stacks_value);
        let total_cost_basis_cents = instances_cost.saturating_add(stacks_cost);
        let main_locker_id = self
            .profile(profile_id)
            .and_then(|profile| profile.lockers.first())
            .map(|locker| locker.id.clone());
        let mut lockers = Vec::new();
        if let Some(profile) = self.profile(profile_id) {
            for (index, locker) in profile.lockers.iter().enumerate() {
                let is_main = index == 0;
                let matches = |locker_id: &Option<String>| match locker_id {
                    Some(id) => id == &locker.id,
                    None => is_main,
                };
                let locker_instances: Vec<&InventoryInstanceView> = instances
                    .iter()
                    .filter(|item| matches(&item.locker_id))
                    .collect();
                let locker_stacks: Vec<&InventoryStackView> = stacks
                    .iter()
                    .filter(|item| matches(&item.locker_id))
                    .collect();
                let stack_units: u64 = locker_stacks
                    .iter()
                    .map(|stack| stack.qty)
                    .fold(0u64, u64::saturating_add);
                let value = locker_instances
                    .iter()
                    .map(|item| item.value_cents)
                    .chain(locker_stacks.iter().map(|item| item.total_value_cents))
                    .fold(0i64, i64::saturating_add);
                lockers.push(LockerSummaryView {
                    id: locker.id.clone(),
                    name: locker.name.clone(),
                    icon: locker.icon.clone(),
                    color: locker.color.clone(),
                    is_main,
                    instance_count: locker_instances.len(),
                    stack_count: locker_stacks.len(),
                    total_units: u64::try_from(locker_instances.len())
                        .unwrap_or(0)
                        .saturating_add(stack_units),
                    total_value_cents: value,
                });
            }
        }
        InventorySnapshot {
            instances,
            stacks,
            total_value_cents,
            total_cost_basis_cents,
            total_pnl_cents: total_value_cents.saturating_sub(total_cost_basis_cents),
            lockers,
            main_locker_id,
        }
    }

    /// Refreshes the cached `Profile.inventory_fvm_cents` helper used by net
    /// worth summaries.
    ///
    /// # Errors
    ///
    /// Returns [`crate::WorldError::ProfileNotFound`] for unknown profiles.
    pub fn refresh_profile_inventory_fvm(
        &mut self,
        profile_id: &str,
    ) -> Result<i64, crate::WorldError> {
        if self.profile(profile_id).is_none() {
            return Err(crate::WorldError::ProfileNotFound);
        }
        let snapshot = self.inventory_snapshot(profile_id);
        if let Some(profile) = self.profile_mut(profile_id) {
            profile.inventory_fvm_cents = snapshot.total_value_cents;
            Ok(snapshot.total_value_cents)
        } else {
            Err(crate::WorldError::ProfileNotFound)
        }
    }

    /// Returns the unit average cost (half-up) for analytics.
    #[must_use]
    pub fn stack_unit_cost_half_up(total_cents: i64, qty: u64) -> i64 {
        if qty == 0 {
            return 0;
        }
        let q = i64::try_from(qty).unwrap_or(i64::MAX).max(1);
        domain::money::mul_div_half_up(total_cents, 1, q)
            .unwrap_or(0)
            .max(0)
    }

    /// Returns per-locker unit counts as a map (helper for tests/analytics).
    #[must_use]
    pub fn locker_value_map(&self, profile_id: &str) -> BTreeMap<String, i64> {
        self.inventory_snapshot(profile_id)
            .lockers
            .into_iter()
            .map(|locker| (locker.id, locker.total_value_cents))
            .collect()
    }
}

#[cfg(test)]
mod stack_cost_tests {
    use crate::world::World;

    #[test]
    fn stack_unit_cost_rounds_half_up() {
        assert_eq!(World::stack_unit_cost_half_up(5, 2), 3);
        assert_eq!(World::stack_unit_cost_half_up(4, 2), 2);
        assert_eq!(World::stack_unit_cost_half_up(5, 0), 0);
    }
}
