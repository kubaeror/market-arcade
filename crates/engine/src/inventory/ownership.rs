//! Inventory ownership queries, escrow markers and actor cash helpers.

use domain::enums::TradePlatform;

use super::state::{ItemInstance, ItemStack};

impl crate::world::World {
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

    /// Counts unlocked (for every platform), unescrowed units of `sku` owned
    /// by `owner_id` (legacy/generic compatibility helper).
    #[must_use]
    pub fn available_units(&self, owner_id: &str, sku: &str, stackable: bool) -> u64 {
        self.available_units_with_platform(owner_id, sku, stackable, None, self.world_time_ms)
    }

    /// Counts unescrowed units of `sku` owned by `owner_id` that are not
    /// locked for actions on `platform`.
    #[must_use]
    pub fn available_units_for(
        &self,
        platform: TradePlatform,
        owner_id: &str,
        sku: &str,
        stackable: bool,
    ) -> u64 {
        self.available_units_for_at(platform, owner_id, sku, stackable, self.world_time_ms)
    }

    /// Counts unescrowed units of `sku` owned by `owner_id` that are not
    /// locked for actions on `platform` at an explicit time.
    #[must_use]
    pub fn available_units_for_at(
        &self,
        platform: TradePlatform,
        owner_id: &str,
        sku: &str,
        stackable: bool,
        now_ms: i64,
    ) -> u64 {
        self.available_units_with_platform(owner_id, sku, stackable, Some(platform), now_ms)
    }

    fn available_units_with_platform(
        &self,
        owner_id: &str,
        sku: &str,
        stackable: bool,
        platform: Option<TradePlatform>,
        now_ms: i64,
    ) -> u64 {
        if stackable {
            if let Some(ids) = self.inventory.indexed_stack_ids_for(owner_id, sku) {
                return ids
                    .iter()
                    .filter_map(|id| self.inventory.stacks.get(id))
                    .filter(|stack| {
                        stack.qty > 0
                            && !stack.is_locked_for_optional(now_ms, platform)
                            && !stack.is_collateral()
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
                        && !stack.is_locked_for_optional(now_ms, platform)
                        && !stack.is_collateral()
                })
                .map(|stack| stack.qty)
                .fold(0u64, u64::saturating_add)
        } else {
            if let Some(ids) = self.inventory.indexed_instance_ids_for(owner_id, sku) {
                return u64::try_from(
                    ids.iter()
                        .filter_map(|id| self.inventory.instances.get(id))
                        .filter(|instance| {
                            !instance.is_escrowed()
                                && !instance.is_locked_for_optional(now_ms, platform)
                        })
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
                            && !instance.is_locked_for_optional(now_ms, platform)
                    })
                    .count(),
            )
            .unwrap_or(u64::MAX)
        }
    }

    /// Owned instance ids from the transient index, when built. Owners with
    /// no indexed items yield an empty iterator (not a fallback scan).
    /// Read/accounting caches use this raw view even when a trial commit has
    /// hidden the index from decision paths; use
    /// [`Self::visible_indexed_owned_instance_ids`] for bot decisions.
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
    /// Read/accounting caches use this raw view; bot decisions use
    /// [`Self::visible_indexed_owned_stack_ids`].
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

    /// Owned instance ids from the transient owner index only while it is
    /// visible to bot decision and order-sensitive legacy fallback paths
    /// (a trial commit hides the rebuilt index until the next explicit
    /// ensure/tick boundary).
    pub(crate) fn visible_indexed_owned_instance_ids(
        &self,
        owner: &str,
    ) -> Option<impl Iterator<Item = &String>> {
        let index = self.inventory.visible_owner_index()?;
        Some(
            index
                .instances
                .get(owner)
                .into_iter()
                .flat_map(|by_sku| by_sku.values().flatten()),
        )
    }

    /// Owned stack ids from the transient owner index only while it is
    /// visible to bot decision and order-sensitive legacy fallback paths.
    pub(crate) fn visible_indexed_owned_stack_ids(
        &self,
        owner: &str,
    ) -> Option<impl Iterator<Item = &String>> {
        let index = self.inventory.visible_owner_index()?;
        Some(
            index
                .stacks
                .get(owner)
                .into_iter()
                .flat_map(|by_sku| by_sku.values().flatten()),
        )
    }

    /// Marks unique instances as escrowed by `order_id` (or clears with `None`).
    pub fn set_instances_escrow(&mut self, ids: &[String], order_id: Option<&str>) {
        for id in ids {
            if let Some(instance) = self.inventory.instances.get_mut(id) {
                instance.escrow_order_id = order_id.map(str::to_string);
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
