use std::collections::{BTreeMap, BTreeSet};
use std::ops::Bound;

use crate::error::WorldError;
use crate::vault::state::{HOUSE_RETAIL_ACTOR, HOUSE_TRADE_DESK_ACTOR, HOUSE_TREASURY_ACTOR};
use crate::world::World;

use super::state::{SupplyLedgerError, SupplyOwnerBucket};

/// Storage collection a [`SupplyStorageEntry`] was reached through.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(super) enum SupplyStorageSource {
    InventoryInstance,
    InventoryStack,
    MarketOrderEscrow,
    MarketIcebergEscrow,
    LiveLotHouseStack,
    QuietDealEscrow,
    RfqQuoteEscrow,
}

/// Effective per-unit storage markers at `world_time_ms`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(super) struct SupplyStorageFlags {
    pub(super) escrow: bool,
    pub(super) collateral: bool,
    pub(super) locked: bool,
}

/// One storage item/lot yielded by [`World::visit_supply_storage`].
#[derive(Debug, Clone, Copy)]
pub(super) struct SupplyStorageEntry<'a> {
    #[allow(dead_code)]
    pub(super) source: SupplyStorageSource,
    pub(super) sku: &'a str,
    pub(super) owner_id: &'a str,
    /// `Some` for concrete unique inventory instances; `None` for stack lots.
    pub(super) unique_instance_id: Option<&'a str>,
    pub(super) qty: u64,
    pub(super) flags: SupplyStorageFlags,
}

/// Owner classifier with the registered-agent set built once per traversal.
pub(super) struct SupplyStorageOwnerClassifier<'a> {
    world: &'a World,
    registered_agents: BTreeSet<&'a str>,
}

impl<'a> SupplyStorageOwnerClassifier<'a> {
    pub(super) fn new(world: &'a World) -> Self {
        let registered_agents: BTreeSet<&str> = world
            .bots
            .bots
            .values()
            .map(|bot| bot.actor_id.as_str())
            .collect();
        Self {
            world,
            registered_agents,
        }
    }

    pub(super) fn bucket_for(&self, owner_id: &str) -> SupplyOwnerBucket {
        self.world
            .classify_supply_owner(owner_id, &self.registered_agents)
    }
}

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

    /// Walks every supply-bearing storage source exactly once in deterministic
    /// key order, yielding typed entries with effective escrow/collateral/lock
    /// flags at [`World::world_time_ms`].
    ///
    /// # Errors
    ///
    /// Propagates the first error returned by `visit`.
    #[allow(clippy::too_many_lines)]
    pub(super) fn visit_supply_storage(
        &self,
        mut visit: impl FnMut(SupplyStorageEntry<'_>) -> Result<(), SupplyLedgerError>,
    ) -> Result<(), SupplyLedgerError> {
        let now = self.world_time_ms;
        for (id, instance) in &self.inventory.instances {
            visit(SupplyStorageEntry {
                source: SupplyStorageSource::InventoryInstance,
                sku: &instance.sku,
                owner_id: &instance.owner_id,
                unique_instance_id: Some(id.as_str()),
                qty: 1,
                flags: SupplyStorageFlags {
                    escrow: instance.escrow_order_id.is_some(),
                    collateral: instance.collateral_id.is_some(),
                    locked: instance.unlock_at_ms.is_some_and(|until| until > now),
                },
            })?;
        }
        for stack in self.inventory.stacks.values() {
            if stack.qty == 0 {
                continue;
            }
            visit(SupplyStorageEntry {
                source: SupplyStorageSource::InventoryStack,
                sku: &stack.sku,
                owner_id: &stack.owner_id,
                unique_instance_id: None,
                qty: stack.qty,
                flags: SupplyStorageFlags {
                    escrow: false,
                    collateral: stack.collateral_id.is_some(),
                    locked: stack.unlock_at_ms.is_some_and(|until| until > now),
                },
            })?;
        }
        // Detached stack lots that remain owned by an actor while in open
        // venue escrow. Unique instances stay in `inventory.instances` with an
        // escrow marker, so their ids are already counted above.
        for order in self.market.orders.values() {
            for lot in &order.escrow.stack_lots {
                if lot.qty == 0 {
                    continue;
                }
                visit(SupplyStorageEntry {
                    source: SupplyStorageSource::MarketOrderEscrow,
                    sku: &lot.sku,
                    owner_id: &order.owner_id,
                    unique_instance_id: None,
                    qty: lot.qty,
                    flags: SupplyStorageFlags {
                        escrow: true,
                        collateral: false,
                        locked: lot.unlock_at_ms.is_some_and(|until| until > now),
                    },
                })?;
            }
        }
        for iceberg in self.market.icebergs.values() {
            for lot in &iceberg.hidden_escrow.stack_lots {
                if lot.qty == 0 {
                    continue;
                }
                visit(SupplyStorageEntry {
                    source: SupplyStorageSource::MarketIcebergEscrow,
                    sku: &lot.sku,
                    owner_id: &iceberg.owner_id,
                    unique_instance_id: None,
                    qty: lot.qty,
                    flags: SupplyStorageFlags {
                        escrow: true,
                        collateral: false,
                        locked: lot.unlock_at_ms.is_some_and(|until| until > now),
                    },
                })?;
            }
        }
        let lots_lower = self
            .venue_expiry_cursors
            .lots_live
            .as_deref()
            .map_or(Bound::Unbounded, Bound::Included);
        for (_, lot) in self
            .lots
            .lots
            .range::<str, _>((lots_lower, Bound::Unbounded))
        {
            if !lot.is_live() {
                continue;
            }
            for item in &lot.items {
                if item.kind != "stack" || item.qty == 0 {
                    continue;
                }
                visit(SupplyStorageEntry {
                    source: SupplyStorageSource::LiveLotHouseStack,
                    sku: &item.sku,
                    owner_id: &lot.owner_id,
                    unique_instance_id: None,
                    qty: item.qty,
                    flags: SupplyStorageFlags {
                        escrow: true,
                        collateral: item.collateral_id.is_some(),
                        locked: item.unlock_at_ms.is_some_and(|until| until > now),
                    },
                })?;
            }
        }
        let quiet_lower = self
            .venue_expiry_cursors
            .quiet_deals
            .as_deref()
            .map_or(Bound::Unbounded, Bound::Included);
        for (_, deal) in self
            .quiet
            .deals
            .range::<str, _>((quiet_lower, Bound::Unbounded))
        {
            let Some(escrow) = &deal.escrow else {
                continue;
            };
            for lot in &escrow.stack_lots {
                if lot.qty == 0 {
                    continue;
                }
                visit(SupplyStorageEntry {
                    source: SupplyStorageSource::QuietDealEscrow,
                    sku: &lot.sku,
                    owner_id: &deal.profile_id,
                    unique_instance_id: None,
                    qty: lot.qty,
                    flags: SupplyStorageFlags {
                        escrow: true,
                        collateral: lot.collateral_id.is_some(),
                        locked: lot.unlock_at_ms.is_some_and(|until| until > now),
                    },
                })?;
            }
        }
        for quote in self.rfq.quotes.values() {
            for lot in &quote.escrow.stack_lots {
                if lot.qty == 0 {
                    continue;
                }
                visit(SupplyStorageEntry {
                    source: SupplyStorageSource::RfqQuoteEscrow,
                    sku: &lot.sku,
                    owner_id: &quote.provider_id,
                    unique_instance_id: None,
                    qty: lot.qty,
                    flags: SupplyStorageFlags {
                        escrow: true,
                        collateral: false,
                        locked: lot.unlock_at_ms.is_some_and(|until| until > now),
                    },
                })?;
            }
        }
        Ok(())
    }

    pub(super) fn derive_supply_from_storage(
        &self,
    ) -> Result<ActualWorldSupply, SupplyLedgerError> {
        let mut actual = ActualWorldSupply::default();
        let classifier = SupplyStorageOwnerClassifier::new(self);
        self.visit_supply_storage(|entry| {
            let bucket = classifier.bucket_for(entry.owner_id);
            if let Some(instance_id) = entry.unique_instance_id {
                actual
                    .skus
                    .entry(entry.sku.to_string())
                    .or_default()
                    .add_unique_instance(bucket)?;
                actual
                    .unique_live
                    .insert(instance_id.to_string(), (entry.sku.to_string(), bucket));
            } else {
                actual
                    .skus
                    .entry(entry.sku.to_string())
                    .or_default()
                    .add_stack(bucket, entry.qty)?;
            }
            Ok(())
        })?;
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
