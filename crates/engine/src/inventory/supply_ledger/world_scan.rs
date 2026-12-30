use std::collections::{BTreeMap, BTreeSet};

use crate::error::WorldError;
use crate::vault::state::{HOUSE_RETAIL_ACTOR, HOUSE_TRADE_DESK_ACTOR, HOUSE_TREASURY_ACTOR};
use crate::world::World;

use super::state::{SupplyLedgerError, SupplyOwnerBucket};

#[derive(Debug, Clone, Default)]
#[allow(clippy::struct_field_names)]
pub(super) struct ActualSkuSupply {
    pub(super) player_units: u64,
    pub(super) agent_units: u64,
    pub(super) house_units: u64,
    pub(super) venue_units: u64,
    pub(super) unique_units: u64,
}

impl ActualSkuSupply {
    pub(super) fn owner_units(&self, bucket: SupplyOwnerBucket) -> u64 {
        match bucket {
            SupplyOwnerBucket::Player => self.player_units,
            SupplyOwnerBucket::Agent => self.agent_units,
            SupplyOwnerBucket::House => self.house_units,
            SupplyOwnerBucket::Venue => self.venue_units,
        }
    }

    fn add_stack(&mut self, bucket: SupplyOwnerBucket, qty: u64) -> Result<(), SupplyLedgerError> {
        let slot = self.owner_units_mut(bucket);
        *slot = slot
            .checked_add(qty)
            .ok_or_else(|| SupplyLedgerError::Overflow("actual owner bucket".to_string()))?;
        Ok(())
    }

    fn add_unique_instance(&mut self, bucket: SupplyOwnerBucket) -> Result<(), SupplyLedgerError> {
        self.add_stack(bucket, 1)?;
        self.unique_units = self
            .unique_units
            .checked_add(1)
            .ok_or_else(|| SupplyLedgerError::Overflow("actual unique units".to_string()))?;
        Ok(())
    }

    fn owner_units_mut(&mut self, bucket: SupplyOwnerBucket) -> &mut u64 {
        match bucket {
            SupplyOwnerBucket::Player => &mut self.player_units,
            SupplyOwnerBucket::Agent => &mut self.agent_units,
            SupplyOwnerBucket::House => &mut self.house_units,
            SupplyOwnerBucket::Venue => &mut self.venue_units,
        }
    }

    pub(super) fn total(&self) -> Result<u64, SupplyLedgerError> {
        [
            self.player_units,
            self.agent_units,
            self.house_units,
            self.venue_units,
        ]
        .into_iter()
        .try_fold(0_u64, |acc, units| {
            acc.checked_add(units)
                .ok_or_else(|| SupplyLedgerError::Overflow("actual live total".to_string()))
        })
    }
}

#[derive(Debug, Default)]
pub(super) struct ActualWorldSupply {
    pub(super) skus: BTreeMap<String, ActualSkuSupply>,
    pub(super) unique_live: BTreeMap<String, (String, SupplyOwnerBucket)>,
}

impl World {
    /// Deterministic owner-bucket classification used by supply accounting.
    ///
    /// Order: local profiles -> Player; house/platform actors (`vault_*`,
    /// `house_*`, `trade_desk`, known house constants/liquidation desk) ->
    /// House; registered bot firms or bot/agent actor rules (`bot_*`, `bot:*`,
    /// `firm_*`, `entrant_*`) -> Agent; every other finite non-profile venue
    /// account -> Venue.
    fn classify_supply_owner(
        &self,
        owner_id: &str,
        registered_agents: &BTreeSet<&str>,
    ) -> SupplyOwnerBucket {
        if self.profile(owner_id).is_some() {
            return SupplyOwnerBucket::Player;
        }
        if is_house_supply_actor(owner_id) {
            return SupplyOwnerBucket::House;
        }
        if registered_agents.contains(owner_id)
            || owner_id.starts_with("bot_")
            || owner_id.starts_with("bot:")
            || owner_id.starts_with("firm_")
            || owner_id.starts_with("entrant_")
        {
            return SupplyOwnerBucket::Agent;
        }
        SupplyOwnerBucket::Venue
    }

    #[must_use]
    pub fn supply_owner_bucket(&self, owner_id: &str) -> SupplyOwnerBucket {
        let registered_agents: BTreeSet<&str> = self
            .bots
            .bots
            .values()
            .map(|bot| bot.actor_id.as_str())
            .collect();
        self.classify_supply_owner(owner_id, &registered_agents)
    }

    /// Records a mint for `owner_id` via the World ledger wrapper (T28/T41b
    /// entry point). Uses the catalog stackable flag when available.
    ///
    /// # Errors
    ///
    /// Returns [`WorldError::InvalidQty`] on ledger validation failure.
    pub fn record_supply_mint(
        &mut self,
        sku: &str,
        qty: u64,
        owner_id: &str,
        unique_id: Option<&str>,
        source: &str,
    ) -> Result<(), WorldError> {
        let stackable = self.catalog.sku(sku).map(|meta| meta.stackable);
        let bucket = self.supply_owner_bucket(owner_id);
        self.supply_ledger
            .record_mint_with_stackable(sku, qty, bucket, unique_id, source, stackable)
            .map_err(WorldError::from)
    }

    /// Records a burn for `owner_id` via the World ledger wrapper.
    ///
    /// # Errors
    ///
    /// Returns [`WorldError::InvalidQty`] on ledger validation failure.
    pub fn record_supply_burn(
        &mut self,
        sku: &str,
        qty: u64,
        owner_id: &str,
        unique_id: Option<&str>,
        sink: &str,
    ) -> Result<(), WorldError> {
        let bucket = self.supply_owner_bucket(owner_id);
        self.supply_ledger
            .record_burn(sku, qty, bucket, unique_id, sink)
            .map_err(WorldError::from)
    }

    /// Records a transfer between owner actors via the World ledger wrapper.
    ///
    /// # Errors
    ///
    /// Returns [`WorldError::InvalidQty`] on ledger validation failure.
    pub fn record_supply_transfer(
        &mut self,
        sku: &str,
        qty: u64,
        from_owner_id: &str,
        to_owner_id: &str,
        unique_id: Option<&str>,
    ) -> Result<(), WorldError> {
        let from = self.supply_owner_bucket(from_owner_id);
        let to = self.supply_owner_bucket(to_owner_id);
        self.supply_ledger
            .record_transfer(sku, qty, from, to, unique_id)
            .map_err(WorldError::from)
    }

    /// Deterministically records (once) the lazy house baseline supply for a
    /// catalog SKU using the existing virtual stock/config helpers and the
    /// current seed/effective supply tier. Returns the deterministic baseline
    /// units.
    ///
    /// # Errors
    ///
    /// Returns [`WorldError::InvalidSku`] for unknown SKUs or ledger errors.
    pub fn ensure_lazy_house_supply_baseline(&mut self, sku: &str) -> Result<u64, WorldError> {
        let Some(meta) = self.catalog.sku(sku).cloned() else {
            return Err(WorldError::InvalidSku(sku.to_string()));
        };
        let supply_tier = self.vault_supply_tier(sku);
        let price_cents =
            crate::vault::virtual_stock::effective_reference_price_cents(&self.market, sku, &meta);
        let rarity_tier = self.catalog.sku_rarity_tier(&meta);
        self.supply_ledger
            .ensure_lazy_house_baseline(
                &self.rules.vault,
                self.seed,
                sku,
                meta.stackable,
                &meta.category,
                price_cents,
                rarity_tier,
                supply_tier,
            )
            .map_err(WorldError::from)
    }

    #[allow(clippy::too_many_lines)]
    pub(super) fn derive_supply_from_storage(
        &self,
    ) -> Result<ActualWorldSupply, SupplyLedgerError> {
        let mut actual = ActualWorldSupply::default();
        let registered_agents: BTreeSet<&str> = self
            .bots
            .bots
            .values()
            .map(|bot| bot.actor_id.as_str())
            .collect();
        for (id, instance) in &self.inventory.instances {
            let bucket = self.classify_supply_owner(&instance.owner_id, &registered_agents);
            actual
                .skus
                .entry(instance.sku.clone())
                .or_default()
                .add_unique_instance(bucket)?;
            actual
                .unique_live
                .insert(id.clone(), (instance.sku.clone(), bucket));
        }
        for stack in self.inventory.stacks.values() {
            if stack.qty == 0 {
                continue;
            }
            let bucket = self.classify_supply_owner(&stack.owner_id, &registered_agents);
            actual
                .skus
                .entry(stack.sku.clone())
                .or_default()
                .add_stack(bucket, stack.qty)?;
        }
        // Detached stack lots that remain owned by an actor while in open
        // venue escrow. Unique instances stay in `inventory.instances` with an
        // escrow marker, so their ids are already counted above.
        for order in self.market.orders.values() {
            let bucket = self.classify_supply_owner(&order.owner_id, &registered_agents);
            for lot in &order.escrow.stack_lots {
                if lot.qty == 0 {
                    continue;
                }
                actual
                    .skus
                    .entry(lot.sku.clone())
                    .or_default()
                    .add_stack(bucket, lot.qty)?;
            }
        }
        for iceberg in self.market.icebergs.values() {
            let bucket = self.classify_supply_owner(&iceberg.owner_id, &registered_agents);
            for lot in &iceberg.hidden_escrow.stack_lots {
                if lot.qty == 0 {
                    continue;
                }
                actual
                    .skus
                    .entry(lot.sku.clone())
                    .or_default()
                    .add_stack(bucket, lot.qty)?;
            }
        }
        let lots_lower = self
            .venue_expiry_cursors
            .lots_live
            .as_deref()
            .map_or(std::ops::Bound::Unbounded, std::ops::Bound::Included);
        for (_, lot) in self
            .lots
            .lots
            .range::<str, _>((lots_lower, std::ops::Bound::Unbounded))
        {
            if !lot.is_live() {
                continue;
            }
            let bucket = self.classify_supply_owner(&lot.owner_id, &registered_agents);
            for item in &lot.items {
                if item.kind != "stack" || item.qty == 0 {
                    continue;
                }
                actual
                    .skus
                    .entry(item.sku.clone())
                    .or_default()
                    .add_stack(bucket, item.qty)?;
            }
        }
        let quiet_lower = self
            .venue_expiry_cursors
            .quiet_deals
            .as_deref()
            .map_or(std::ops::Bound::Unbounded, std::ops::Bound::Included);
        for (_, deal) in self
            .quiet
            .deals
            .range::<str, _>((quiet_lower, std::ops::Bound::Unbounded))
        {
            let Some(escrow) = &deal.escrow else {
                continue;
            };
            let bucket = self.classify_supply_owner(&deal.profile_id, &registered_agents);
            for lot in &escrow.stack_lots {
                if lot.qty == 0 {
                    continue;
                }
                actual
                    .skus
                    .entry(lot.sku.clone())
                    .or_default()
                    .add_stack(bucket, lot.qty)?;
            }
        }
        for quote in self.rfq.quotes.values() {
            let bucket = self.classify_supply_owner(&quote.provider_id, &registered_agents);
            for lot in &quote.escrow.stack_lots {
                if lot.qty == 0 {
                    continue;
                }
                actual
                    .skus
                    .entry(lot.sku.clone())
                    .or_default()
                    .add_stack(bucket, lot.qty)?;
            }
        }
        Ok(actual)
    }
}

fn is_house_supply_actor(actor_id: &str) -> bool {
    matches!(
        actor_id,
        HOUSE_RETAIL_ACTOR | HOUSE_TRADE_DESK_ACTOR | HOUSE_TREASURY_ACTOR
    ) || actor_id == crate::credit::HOUSE_LIQUIDATION_ACTOR
        || actor_id == "trade_desk"
        || actor_id.starts_with("vault_")
        || actor_id.starts_with("house_")
}
