//! Conserved world-wide item supply ledger (Task T41a).
//!
//! Distinct from [`crate::vault::supply`] (which models `PriceBook` supply
//! tiers). This ledger tracks sparse per-SKU unit accounting:
//!
//! ```text
//! minted_units - burned_units = live_units
//! player_units + agent_units + house_units + venue_units = live_units
//! ```
//!
//! Owner buckets partition live units by economic owner. Escrow, trade locks
//! and collateral markers are *subsets* of an owner bucket and are never added
//! as separate buckets, so they cannot double-count supply. Unique concrete
//! instances are registered globally by instance id (live and burned
//! tombstones) and are a subset (`unique_units`) of live units.
//!
//! T41a establishes the ledger core, central mint hooks and hydration
//! reconciliation. Task T41b completes Vault/house lazy materialization,
//! venue/item mint/burn/transfer wiring, storage coverage and real float/
//! supply read models derived from this ledger.

use std::collections::{BTreeMap, BTreeSet};

use domain::content::config::VaultConfig;
use serde::{Deserialize, Serialize};

use crate::error::WorldError;
use crate::vault::state::{HOUSE_RETAIL_ACTOR, HOUSE_TRADE_DESK_ACTOR, HOUSE_TREASURY_ACTOR};
use crate::vault::supply::SupplyTier;
use crate::vault::virtual_stock::virtual_base_stock_with_profile;
use crate::world::World;

/// Format version of the persisted supply ledger counters.
pub const SUPPLY_LEDGER_VERSION: u32 = 1;
/// Version of the deterministic lazy house baseline issuance rule.
pub const LAZY_HOUSE_BASELINE_VERSION: u32 = 1;

const fn default_ledger_version() -> u32 {
    SUPPLY_LEDGER_VERSION
}

/// Owner bucket partitioning live supply units. Every live unit belongs to
/// exactly one bucket; escrow/lock/collateral states are subsets within it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SupplyOwnerBucket {
    /// Local player profiles (`World.profiles`).
    Player,
    /// Registered simulation firms/agents and bot actor rules.
    Agent,
    /// House/platform actors (VAULT730 Retail/Trade Desk/Treasury,
    /// liquidation desk and `vault_`/`house_` aliases).
    House,
    /// Other finite non-profile venue accounts (contacts, partner desks,
    /// quiet counterparties, generic venue actors).
    Venue,
}

impl SupplyOwnerBucket {
    /// All buckets in deterministic order.
    pub const ALL: [Self; 4] = [Self::Player, Self::Agent, Self::House, Self::Venue];

    /// Stable lowercase label.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Player => "player",
            Self::Agent => "agent",
            Self::House => "house",
            Self::Venue => "venue",
        }
    }
}

/// Sparse per-SKU supply counters and deterministic lazy issuance metadata.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct SkuSupply {
    /// Cumulative units ever minted into the world for this SKU.
    #[serde(default)]
    pub minted_units: u64,
    /// Cumulative units permanently destroyed/burned for this SKU.
    #[serde(default)]
    pub burned_units: u64,
    /// Live units owned by player profiles.
    #[serde(default)]
    pub player_units: u64,
    /// Live units owned by simulation agents/bots.
    #[serde(default)]
    pub agent_units: u64,
    /// Live units owned by house/platform accounts.
    #[serde(default)]
    pub house_units: u64,
    /// Live units owned by other non-profile venue accounts.
    #[serde(default)]
    pub venue_units: u64,
    /// Live concrete unique instances (subset of `live_units`).
    #[serde(default)]
    pub unique_units: u64,
    /// Recorded deterministic lazy house baseline capacity plan for this SKU
    /// (unmaterialized; NOT included in `minted_units`/live owner buckets until
    /// T41b materializes the planned units via `record_mint`).
    #[serde(default)]
    pub lazy_house_issued_units: u64,
    /// Last recorded lazy baseline plan key (seed/version) and planned units.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lazy_issuance: Option<LazyHouseIssuance>,
}

/// Recorded deterministic lazy house baseline plan for one SKU.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LazyHouseIssuance {
    /// World seed the baseline was derived for.
    pub seed: u64,
    /// Baseline formula version.
    pub version: u32,
    /// Deterministic baseline capacity units for this SKU (plan only, not
    /// minted/live until materialized by T41b).
    pub baseline_units: u64,
}

impl SkuSupply {
    /// Whether all counters are zero and no lazy issuance is recorded.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.minted_units == 0
            && self.burned_units == 0
            && self.player_units == 0
            && self.agent_units == 0
            && self.house_units == 0
            && self.venue_units == 0
            && self.unique_units == 0
            && self.lazy_house_issued_units == 0
            && self.lazy_issuance.is_none()
    }

    /// Live units (`minted_units - burned_units`, saturating; validation
    /// reports underflow when `burned_units > minted_units`).
    #[must_use]
    pub fn live_units(&self) -> u64 {
        self.minted_units.saturating_sub(self.burned_units)
    }

    /// Live units in one owner bucket.
    #[must_use]
    pub fn owner_units(&self, bucket: SupplyOwnerBucket) -> u64 {
        match bucket {
            SupplyOwnerBucket::Player => self.player_units,
            SupplyOwnerBucket::Agent => self.agent_units,
            SupplyOwnerBucket::House => self.house_units,
            SupplyOwnerBucket::Venue => self.venue_units,
        }
    }

    fn owner_units_mut(&mut self, bucket: SupplyOwnerBucket) -> &mut u64 {
        match bucket {
            SupplyOwnerBucket::Player => &mut self.player_units,
            SupplyOwnerBucket::Agent => &mut self.agent_units,
            SupplyOwnerBucket::House => &mut self.house_units,
            SupplyOwnerBucket::Venue => &mut self.venue_units,
        }
    }

    /// Sum of the four owner buckets (checked).
    ///
    /// # Errors
    ///
    /// Returns [`SupplyLedgerError::Overflow`] when the sum overflows `u64`.
    pub fn checked_bucket_total(&self) -> Result<u64, SupplyLedgerError> {
        [
            self.player_units,
            self.agent_units,
            self.house_units,
            self.venue_units,
        ]
        .into_iter()
        .try_fold(0_u64, |acc, units| {
            acc.checked_add(units)
                .ok_or_else(|| SupplyLedgerError::Overflow("bucket total".to_string()))
        })
    }
}

/// Lifecycle status of a globally registered unique instance id.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UniqueInstanceStatus {
    /// Concrete inventory instance is live.
    #[default]
    Live,
    /// Instance was burned; the id tombstone prevents re-use/forgery.
    Burned,
}

/// Global unique-instance ownership record keyed by concrete instance id.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UniqueInstanceRecord {
    /// SKU id of the concrete instance.
    pub sku: String,
    /// Current owner bucket while live (last bucket when burned).
    pub owner_bucket: SupplyOwnerBucket,
    /// Lifecycle status.
    #[serde(default)]
    pub status: UniqueInstanceStatus,
}

/// Persisted supply ledger stored sparsely on [`World`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SupplyLedger {
    /// Persisted counter format version.
    #[serde(default = "default_ledger_version")]
    pub version: u32,
    /// Sparse per-SKU counters (only SKUs with recorded history).
    #[serde(default)]
    pub skus: BTreeMap<String, SkuSupply>,
    /// Global unique instance registry (live entries plus burned tombstones).
    #[serde(default)]
    pub unique_instances: BTreeMap<String, UniqueInstanceRecord>,
}

impl Default for SupplyLedger {
    fn default() -> Self {
        Self {
            version: SUPPLY_LEDGER_VERSION,
            skus: BTreeMap::new(),
            unique_instances: BTreeMap::new(),
        }
    }
}

/// Structured supply ledger validation/operation errors.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum SupplyLedgerError {
    /// Malformed input (empty SKU/source/id or invalid version/state).
    #[error("invalid supply ledger input: {0}")]
    InvalidInput(String),
    /// Quantity must be positive.
    #[error("supply ledger quantity must be positive")]
    ZeroQuantity,
    /// Checked arithmetic overflow.
    #[error("supply ledger overflow: {0}")]
    Overflow(String),
    /// `burned_units` exceeds `minted_units`.
    #[error("supply underflow for SKU `{sku}`: minted {minted_units} < burned {burned_units}")]
    Underflow {
        /// SKU id.
        sku: String,
        /// Minted counter.
        minted_units: u64,
        /// Burned counter.
        burned_units: u64,
    },
    /// Owner buckets do not sum to live units.
    #[error(
        "supply partition mismatch for SKU `{sku}`: live {live_units} != buckets {bucket_total}"
    )]
    PartitionMismatch {
        /// SKU id.
        sku: String,
        /// Expected live units.
        live_units: u64,
        /// Actual bucket sum.
        bucket_total: u64,
    },
    /// `unique_units` exceeds live units.
    #[error(
        "unique unit subset exceeded for SKU `{sku}`: unique {unique_units} > live {live_units}"
    )]
    UniqueSubsetExceeded {
        /// SKU id.
        sku: String,
        /// Unique live count.
        unique_units: u64,
        /// Live units.
        live_units: u64,
    },
    /// Lazy baseline plan record is inconsistent with its key/capacity fields.
    #[error("lazy baseline plan mismatch for SKU `{sku}`: {detail}")]
    LazyIssuanceMismatch {
        /// SKU id.
        sku: String,
        /// Mismatch description.
        detail: String,
    },
    /// Insufficient live units in an owner bucket.
    #[error(
        "insufficient {bucket:?} units for SKU `{sku}`: requested {requested}, available {available}"
    )]
    InsufficientBucketUnits {
        /// SKU id.
        sku: String,
        /// Owner bucket.
        bucket: SupplyOwnerBucket,
        /// Requested units.
        requested: u64,
        /// Available units in the bucket.
        available: u64,
    },
    /// Unique instance id already exists (live or burned tombstone).
    #[error("duplicate unique supply instance id `{id}`")]
    DuplicateUniqueId {
        /// Duplicate instance id.
        id: String,
    },
    /// Unique instance operation must use quantity 1.
    #[error("unique instance `{id}` requires quantity 1, got {qty}")]
    UniqueQuantityMismatch {
        /// Unique id.
        id: String,
        /// Supplied quantity.
        qty: u64,
    },
    /// Unique/stackable flag conflicts with unique id presence.
    #[error(
        "unique/stackable mismatch for SKU `{sku}`: stackable {stackable}, unique id present {has_unique_id}"
    )]
    UniqueStackableMismatch {
        /// SKU id.
        sku: String,
        /// Catalog stackable flag when known.
        stackable: bool,
        /// Whether a unique id was supplied.
        has_unique_id: bool,
    },
    /// Unique instance id is not registered.
    #[error("unique supply instance `{id}` not found")]
    UniqueNotFound {
        /// Missing instance id.
        id: String,
    },
    /// Unique instance was already burned.
    #[error("unique supply instance `{id}` is not live")]
    UniqueNotLive {
        /// Burned instance id.
        id: String,
    },
    /// Unique instance SKU/bucket does not match its registry record.
    #[error("unique supply instance `{id}` ownership/SKU mismatch: {detail}")]
    UniqueOwnershipMismatch {
        /// Instance id.
        id: String,
        /// Mismatch description.
        detail: String,
    },
    /// Unique registry disagrees with per-SKU unique counts/buckets.
    #[error("unique supply registry mismatch for SKU `{sku}`: {detail}")]
    UniqueRegistryMismatch {
        /// SKU id.
        sku: String,
        /// Mismatch description.
        detail: String,
    },
}

impl From<SupplyLedgerError> for WorldError {
    fn from(err: SupplyLedgerError) -> Self {
        Self::InvalidQty(format!("supply ledger: {err}"))
    }
}

fn check_mint_overflow(
    supply: &mut SkuSupply,
    qty: u64,
    bucket: SupplyOwnerBucket,
    unique: bool,
) -> Result<(), SupplyLedgerError> {
    supply.minted_units = supply
        .minted_units
        .checked_add(qty)
        .ok_or_else(|| SupplyLedgerError::Overflow("minted_units".to_string()))?;
    let slot = supply.owner_units_mut(bucket);
    *slot = slot
        .checked_add(qty)
        .ok_or_else(|| SupplyLedgerError::Overflow("owner bucket units".to_string()))?;
    if unique {
        supply.unique_units = supply
            .unique_units
            .checked_add(1)
            .ok_or_else(|| SupplyLedgerError::Overflow("unique_units".to_string()))?;
    }
    Ok(())
}

/// Sparse read-through view used to prevalidate transfer batches without
/// deep-copying the full supply ledger.
#[derive(Debug)]
pub(crate) struct SupplyLedgerOverlay<'a> {
    base: &'a SupplyLedger,
    skus: BTreeMap<String, SkuSupply>,
    unique_instances: BTreeMap<String, UniqueInstanceRecord>,
}

impl<'a> SupplyLedgerOverlay<'a> {
    fn new(base: &'a SupplyLedger) -> Self {
        Self {
            base,
            skus: BTreeMap::new(),
            unique_instances: BTreeMap::new(),
        }
    }

    /// Validates and applies one transfer to the sparse overlay only.
    ///
    /// # Errors
    ///
    /// Returns the same errors as [`SupplyLedger::record_transfer`].
    pub(crate) fn record_transfer(
        &mut self,
        sku: &str,
        qty: u64,
        from: SupplyOwnerBucket,
        to: SupplyOwnerBucket,
        unique_id: Option<&str>,
    ) -> Result<(), SupplyLedgerError> {
        record_transfer_in(self, sku, qty, from, to, unique_id)
    }
}

trait TransferLedger {
    fn sku_supply_ref(&self, sku: &str) -> Option<&SkuSupply>;
    fn unique_record_ref(&self, id: &str) -> Option<&UniqueInstanceRecord>;
    fn live_unique_in_bucket_ref(&self, sku: &str, bucket: SupplyOwnerBucket) -> u64;
    fn put_sku_supply(&mut self, sku: &str, supply: SkuSupply);
    fn set_unique_owner(&mut self, id: &str, bucket: SupplyOwnerBucket);
}

impl TransferLedger for SupplyLedger {
    fn sku_supply_ref(&self, sku: &str) -> Option<&SkuSupply> {
        self.skus.get(sku)
    }

    fn unique_record_ref(&self, id: &str) -> Option<&UniqueInstanceRecord> {
        self.unique_instances.get(id)
    }

    fn live_unique_in_bucket_ref(&self, sku: &str, bucket: SupplyOwnerBucket) -> u64 {
        self.live_unique_in_bucket(sku, bucket)
    }

    fn put_sku_supply(&mut self, sku: &str, supply: SkuSupply) {
        self.skus.insert(sku.to_string(), supply);
    }

    fn set_unique_owner(&mut self, id: &str, bucket: SupplyOwnerBucket) {
        if let Some(record) = self.unique_instances.get_mut(id) {
            record.owner_bucket = bucket;
        }
    }
}

impl TransferLedger for SupplyLedgerOverlay<'_> {
    fn sku_supply_ref(&self, sku: &str) -> Option<&SkuSupply> {
        self.skus.get(sku).or_else(|| self.base.skus.get(sku))
    }

    fn unique_record_ref(&self, id: &str) -> Option<&UniqueInstanceRecord> {
        self.unique_instances
            .get(id)
            .or_else(|| self.base.unique_instances.get(id))
    }

    fn live_unique_in_bucket_ref(&self, sku: &str, bucket: SupplyOwnerBucket) -> u64 {
        let matches = |record: &UniqueInstanceRecord| {
            record.status == UniqueInstanceStatus::Live
                && record.sku == sku
                && record.owner_bucket == bucket
        };
        let mut count = 0_u64;
        for (id, base_record) in &self.base.unique_instances {
            let record = self.unique_instances.get(id).unwrap_or(base_record);
            if matches(record) {
                count = count.saturating_add(1);
            }
        }
        for (id, record) in &self.unique_instances {
            if !self.base.unique_instances.contains_key(id) && matches(record) {
                count = count.saturating_add(1);
            }
        }
        count
    }

    fn put_sku_supply(&mut self, sku: &str, supply: SkuSupply) {
        self.skus.insert(sku.to_string(), supply);
    }

    fn set_unique_owner(&mut self, id: &str, bucket: SupplyOwnerBucket) {
        if let Some(record) = self.unique_instances.get_mut(id) {
            record.owner_bucket = bucket;
            return;
        }
        if let Some(record) = self.base.unique_instances.get(id) {
            let mut updated = record.clone();
            updated.owner_bucket = bucket;
            self.unique_instances.insert(id.to_string(), updated);
        }
    }
}

#[allow(clippy::too_many_lines)]
fn record_transfer_in<L: TransferLedger + ?Sized>(
    ledger: &mut L,
    sku: &str,
    qty: u64,
    from: SupplyOwnerBucket,
    to: SupplyOwnerBucket,
    unique_id: Option<&str>,
) -> Result<(), SupplyLedgerError> {
    if sku.trim().is_empty() {
        return Err(SupplyLedgerError::InvalidInput(
            "SKU id must not be empty".to_string(),
        ));
    }
    if qty == 0 {
        return Err(SupplyLedgerError::ZeroQuantity);
    }
    if let Some(id) = unique_id {
        if id.trim().is_empty() {
            return Err(SupplyLedgerError::InvalidInput(
                "unique instance id must not be empty".to_string(),
            ));
        }
        if qty != 1 {
            return Err(SupplyLedgerError::UniqueQuantityMismatch {
                id: id.to_string(),
                qty,
            });
        }
        let Some(record) = ledger.unique_record_ref(id) else {
            return Err(SupplyLedgerError::UniqueNotFound { id: id.to_string() });
        };
        if record.status != UniqueInstanceStatus::Live {
            return Err(SupplyLedgerError::UniqueNotLive { id: id.to_string() });
        }
        if record.sku != sku {
            return Err(SupplyLedgerError::UniqueOwnershipMismatch {
                id: id.to_string(),
                detail: format!("record SKU `{}` != `{sku}`", record.sku),
            });
        }
        if record.owner_bucket != from {
            return Err(SupplyLedgerError::UniqueOwnershipMismatch {
                id: id.to_string(),
                detail: format!(
                    "record owner bucket {:?} != transfer source {from:?}",
                    record.owner_bucket
                ),
            });
        }
    }

    let mut next = ledger.sku_supply_ref(sku).cloned().ok_or_else(|| {
        SupplyLedgerError::InsufficientBucketUnits {
            sku: sku.to_string(),
            bucket: from,
            requested: qty,
            available: 0,
        }
    })?;
    let available = next.owner_units(from);
    if available < qty {
        return Err(SupplyLedgerError::InsufficientBucketUnits {
            sku: sku.to_string(),
            bucket: from,
            requested: qty,
            available,
        });
    }
    if from != to {
        if unique_id.is_none() && next.unique_units > 0 {
            let unique_in_from = ledger.live_unique_in_bucket_ref(sku, from);
            let remaining_from = available - qty;
            if remaining_from < unique_in_from {
                return Err(SupplyLedgerError::UniqueSubsetExceeded {
                    sku: sku.to_string(),
                    unique_units: unique_in_from,
                    live_units: remaining_from,
                });
            }
        }
        let target = next.owner_units(to);
        let next_target = target
            .checked_add(qty)
            .ok_or_else(|| SupplyLedgerError::Overflow("owner bucket units".to_string()))?;
        *next.owner_units_mut(from) = available - qty;
        *next.owner_units_mut(to) = next_target;
    }
    ledger.put_sku_supply(sku, next);
    if let Some(id) = unique_id {
        ledger.set_unique_owner(id, to);
    }
    Ok(())
}

impl SupplyLedger {
    /// Creates a sparse overlay for transfer-batch prevalidation without
    /// cloning the full ledger.
    #[must_use]
    pub(crate) fn overlay(&self) -> SupplyLedgerOverlay<'_> {
        SupplyLedgerOverlay::new(self)
    }

    /// Whether no SKU counters or unique records are stored.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.skus.is_empty() && self.unique_instances.is_empty()
    }

    /// Sparse supply entry for `sku`.
    #[must_use]
    pub fn sku_supply(&self, sku: &str) -> Option<&SkuSupply> {
        self.skus.get(sku)
    }

    /// Unique instance record (live or burned tombstone).
    #[must_use]
    pub fn unique_instance(&self, id: &str) -> Option<&UniqueInstanceRecord> {
        self.unique_instances.get(id)
    }

    /// Whether a unique id is already registered (live or burned).
    #[must_use]
    pub fn contains_unique_instance(&self, id: &str) -> bool {
        self.unique_instances.contains_key(id)
    }

    /// Total cumulative minted units across all SKUs.
    #[must_use]
    pub fn total_minted_units(&self) -> u64 {
        self.skus
            .values()
            .fold(0_u64, |acc, supply| acc.saturating_add(supply.minted_units))
    }

    /// Total cumulative burned units across all SKUs.
    #[must_use]
    pub fn total_burned_units(&self) -> u64 {
        self.skus
            .values()
            .fold(0_u64, |acc, supply| acc.saturating_add(supply.burned_units))
    }

    /// Total live units across all SKUs.
    #[must_use]
    pub fn total_live_units(&self) -> u64 {
        self.skus
            .values()
            .fold(0_u64, |acc, supply| acc.saturating_add(supply.live_units()))
    }

    /// Total live unique concrete instances known to the registry.
    #[must_use]
    pub fn total_live_unique_instances(&self) -> u64 {
        self.skus
            .values()
            .fold(0_u64, |acc, supply| acc.saturating_add(supply.unique_units))
    }

    /// Validates every per-SKU accounting partition and subset invariant.
    ///
    /// # Errors
    ///
    /// Returns [`SupplyLedgerError`] on underflow, overflow, partition or
    /// subset violations.
    pub fn validate_partition(&self) -> Result<(), SupplyLedgerError> {
        for (sku, supply) in &self.skus {
            if sku.trim().is_empty() {
                return Err(SupplyLedgerError::InvalidInput(
                    "SKU id must not be empty".to_string(),
                ));
            }
            if supply.burned_units > supply.minted_units {
                return Err(SupplyLedgerError::Underflow {
                    sku: sku.clone(),
                    minted_units: supply.minted_units,
                    burned_units: supply.burned_units,
                });
            }
            let live_units = supply.minted_units - supply.burned_units;
            let bucket_total = supply.checked_bucket_total()?;
            if bucket_total != live_units {
                return Err(SupplyLedgerError::PartitionMismatch {
                    sku: sku.clone(),
                    live_units,
                    bucket_total,
                });
            }
            if supply.unique_units > live_units {
                return Err(SupplyLedgerError::UniqueSubsetExceeded {
                    sku: sku.clone(),
                    unique_units: supply.unique_units,
                    live_units,
                });
            }
            if let Some(lazy) = &supply.lazy_issuance {
                if lazy.version == 0 {
                    return Err(SupplyLedgerError::LazyIssuanceMismatch {
                        sku: sku.clone(),
                        detail: "lazy issuance version 0".to_string(),
                    });
                }
                if lazy.baseline_units != supply.lazy_house_issued_units {
                    return Err(SupplyLedgerError::LazyIssuanceMismatch {
                        sku: sku.clone(),
                        detail: format!(
                            "recorded baseline {} != lazy_house_issued_units {}",
                            lazy.baseline_units, supply.lazy_house_issued_units
                        ),
                    });
                }
            } else if supply.lazy_house_issued_units > 0 {
                return Err(SupplyLedgerError::LazyIssuanceMismatch {
                    sku: sku.clone(),
                    detail: format!(
                        "lazy_house_issued_units {} without a lazy issuance record",
                        supply.lazy_house_issued_units
                    ),
                });
            }
        }
        Ok(())
    }

    /// Validates partition invariants plus unique registry consistency.
    ///
    /// # Errors
    ///
    /// Returns [`SupplyLedgerError`] on any invariant violation.
    pub fn validate(&self) -> Result<(), SupplyLedgerError> {
        if self.version == 0 || self.version > SUPPLY_LEDGER_VERSION {
            return Err(SupplyLedgerError::InvalidInput(format!(
                "unsupported supply ledger version {}",
                self.version
            )));
        }
        self.validate_partition()?;
        let mut live_by_sku: BTreeMap<&str, u64> = BTreeMap::new();
        let mut live_by_sku_bucket: BTreeMap<(&str, SupplyOwnerBucket), u64> = BTreeMap::new();
        for (id, record) in &self.unique_instances {
            if id.trim().is_empty() || record.sku.trim().is_empty() {
                return Err(SupplyLedgerError::InvalidInput(
                    "unique registry id/SKU must not be empty".to_string(),
                ));
            }
            if !self.skus.contains_key(&record.sku) {
                return Err(SupplyLedgerError::UniqueRegistryMismatch {
                    sku: record.sku.clone(),
                    detail: format!(
                        "unique registry record `{id}` references SKU absent from skus counters"
                    ),
                });
            }
            if record.status == UniqueInstanceStatus::Live {
                let count = live_by_sku.entry(&record.sku).or_insert(0);
                *count = count
                    .checked_add(1)
                    .ok_or_else(|| SupplyLedgerError::Overflow("unique_sku_count".to_string()))?;
                let bucket_count = live_by_sku_bucket
                    .entry((&record.sku, record.owner_bucket))
                    .or_insert(0);
                *bucket_count = bucket_count.checked_add(1).ok_or_else(|| {
                    SupplyLedgerError::Overflow("unique_bucket_count".to_string())
                })?;
            }
        }
        for (sku, registry_live) in &live_by_sku {
            let Some(supply) = self.skus.get(*sku) else {
                return Err(SupplyLedgerError::UniqueRegistryMismatch {
                    sku: (*sku).to_string(),
                    detail: format!(
                        "live registry records {registry_live} exist without skus counters entry"
                    ),
                });
            };
            if *registry_live != supply.unique_units {
                return Err(SupplyLedgerError::UniqueRegistryMismatch {
                    sku: (*sku).to_string(),
                    detail: format!(
                        "ledger unique_units {} != live registry records {registry_live}",
                        supply.unique_units
                    ),
                });
            }
        }
        for (sku, supply) in &self.skus {
            let registry_live = live_by_sku.get(sku.as_str()).copied().unwrap_or(0);
            if registry_live != supply.unique_units {
                return Err(SupplyLedgerError::UniqueRegistryMismatch {
                    sku: sku.clone(),
                    detail: format!(
                        "ledger unique_units {} != live registry records {registry_live}",
                        supply.unique_units
                    ),
                });
            }
            for bucket in SupplyOwnerBucket::ALL {
                let unique_in_bucket = live_by_sku_bucket
                    .get(&(sku.as_str(), bucket))
                    .copied()
                    .unwrap_or(0);
                if unique_in_bucket > supply.owner_units(bucket) {
                    return Err(SupplyLedgerError::UniqueRegistryMismatch {
                        sku: sku.clone(),
                        detail: format!(
                            "bucket {bucket:?} has {unique_in_bucket} live unique records but only {} live units",
                            supply.owner_units(bucket)
                        ),
                    });
                }
            }
        }
        Ok(())
    }

    /// Counts live unique-instance registry records owned in one bucket.
    fn live_unique_in_bucket(&self, sku: &str, bucket: SupplyOwnerBucket) -> u64 {
        let count = self
            .unique_instances
            .values()
            .filter(|record| {
                record.status == UniqueInstanceStatus::Live
                    && record.sku == sku
                    && record.owner_bucket == bucket
            })
            .count();
        u64::try_from(count).unwrap_or(u64::MAX)
    }

    /// Records minted units atomically.
    ///
    /// # Errors
    ///
    /// Returns [`SupplyLedgerError`] without mutating the ledger when inputs
    /// are invalid, capacity overflows, or a unique id is duplicated.
    pub fn record_mint(
        &mut self,
        sku: &str,
        qty: u64,
        bucket: SupplyOwnerBucket,
        unique_id: Option<&str>,
        source: &str,
    ) -> Result<(), SupplyLedgerError> {
        self.record_mint_with_stackable(sku, qty, bucket, unique_id, source, None)
    }

    /// Records minted units with an optional catalog `stackable` hint.
    ///
    /// A stackable SKU rejects unique ids; a non-stackable SKU requires one.
    ///
    /// # Errors
    ///
    /// Same as [`Self::record_mint`] plus unique/stackable mismatch errors.
    pub fn record_mint_with_stackable(
        &mut self,
        sku: &str,
        qty: u64,
        bucket: SupplyOwnerBucket,
        unique_id: Option<&str>,
        source: &str,
        stackable: Option<bool>,
    ) -> Result<(), SupplyLedgerError> {
        if sku.trim().is_empty() {
            return Err(SupplyLedgerError::InvalidInput(
                "SKU id must not be empty".to_string(),
            ));
        }
        if qty == 0 {
            return Err(SupplyLedgerError::ZeroQuantity);
        }
        if source.trim().is_empty() {
            return Err(SupplyLedgerError::InvalidInput(
                "mint source must not be empty".to_string(),
            ));
        }
        if let Some(id) = unique_id {
            if id.trim().is_empty() {
                return Err(SupplyLedgerError::InvalidInput(
                    "unique instance id must not be empty".to_string(),
                ));
            }
            if qty != 1 {
                return Err(SupplyLedgerError::UniqueQuantityMismatch {
                    id: id.to_string(),
                    qty,
                });
            }
            if stackable == Some(true) {
                return Err(SupplyLedgerError::UniqueStackableMismatch {
                    sku: sku.to_string(),
                    stackable: true,
                    has_unique_id: true,
                });
            }
            if self.unique_instances.contains_key(id) {
                return Err(SupplyLedgerError::DuplicateUniqueId { id: id.to_string() });
            }
        } else if stackable == Some(false) {
            return Err(SupplyLedgerError::UniqueStackableMismatch {
                sku: sku.to_string(),
                stackable: false,
                has_unique_id: false,
            });
        }

        let mut next = self.skus.get(sku).cloned().unwrap_or_default();
        check_mint_overflow(&mut next, qty, bucket, unique_id.is_some())?;
        self.skus.insert(sku.to_string(), next);
        if let Some(id) = unique_id {
            self.unique_instances.insert(
                id.to_string(),
                UniqueInstanceRecord {
                    sku: sku.to_string(),
                    owner_bucket: bucket,
                    status: UniqueInstanceStatus::Live,
                },
            );
        }
        Ok(())
    }

    /// Records burned units atomically.
    ///
    /// # Errors
    ///
    /// Returns [`SupplyLedgerError`] without mutating on invalid input,
    /// insufficient bucket balance, unique record mismatch or overflow.
    #[allow(clippy::too_many_lines)]
    pub fn record_burn(
        &mut self,
        sku: &str,
        qty: u64,
        bucket: SupplyOwnerBucket,
        unique_id: Option<&str>,
        sink: &str,
    ) -> Result<(), SupplyLedgerError> {
        if sku.trim().is_empty() {
            return Err(SupplyLedgerError::InvalidInput(
                "SKU id must not be empty".to_string(),
            ));
        }
        if qty == 0 {
            return Err(SupplyLedgerError::ZeroQuantity);
        }
        if sink.trim().is_empty() {
            return Err(SupplyLedgerError::InvalidInput(
                "burn sink must not be empty".to_string(),
            ));
        }
        if let Some(id) = unique_id {
            if id.trim().is_empty() {
                return Err(SupplyLedgerError::InvalidInput(
                    "unique instance id must not be empty".to_string(),
                ));
            }
            if qty != 1 {
                return Err(SupplyLedgerError::UniqueQuantityMismatch {
                    id: id.to_string(),
                    qty,
                });
            }
            let Some(record) = self.unique_instances.get(id) else {
                return Err(SupplyLedgerError::UniqueNotFound { id: id.to_string() });
            };
            if record.status != UniqueInstanceStatus::Live {
                return Err(SupplyLedgerError::UniqueNotLive { id: id.to_string() });
            }
            if record.sku != sku {
                return Err(SupplyLedgerError::UniqueOwnershipMismatch {
                    id: id.to_string(),
                    detail: format!("record SKU `{}` != `{sku}`", record.sku),
                });
            }
            if record.owner_bucket != bucket {
                return Err(SupplyLedgerError::UniqueOwnershipMismatch {
                    id: id.to_string(),
                    detail: format!(
                        "record owner bucket {:?} != requested {bucket:?}",
                        record.owner_bucket
                    ),
                });
            }
        }

        let mut next = self.skus.get(sku).cloned().ok_or_else(|| {
            SupplyLedgerError::InsufficientBucketUnits {
                sku: sku.to_string(),
                bucket,
                requested: qty,
                available: 0,
            }
        })?;
        let available = next.owner_units(bucket);
        if available < qty {
            return Err(SupplyLedgerError::InsufficientBucketUnits {
                sku: sku.to_string(),
                bucket,
                requested: qty,
                available,
            });
        }
        if unique_id.is_some() && next.unique_units == 0 {
            return Err(SupplyLedgerError::UniqueSubsetExceeded {
                sku: sku.to_string(),
                unique_units: 0,
                live_units: next.live_units(),
            });
        }
        let next_burned = next
            .burned_units
            .checked_add(qty)
            .ok_or_else(|| SupplyLedgerError::Overflow("burned_units".to_string()))?;
        if next_burned > next.minted_units {
            return Err(SupplyLedgerError::Underflow {
                sku: sku.to_string(),
                minted_units: next.minted_units,
                burned_units: next_burned,
            });
        }
        if unique_id.is_none() {
            let live_after = next.live_units() - qty;
            if next.unique_units > live_after {
                return Err(SupplyLedgerError::UniqueSubsetExceeded {
                    sku: sku.to_string(),
                    unique_units: next.unique_units,
                    live_units: live_after,
                });
            }
            if next.unique_units > 0 {
                let unique_in_bucket = self.live_unique_in_bucket(sku, bucket);
                let remaining_bucket = available - qty;
                if remaining_bucket < unique_in_bucket {
                    return Err(SupplyLedgerError::UniqueSubsetExceeded {
                        sku: sku.to_string(),
                        unique_units: unique_in_bucket,
                        live_units: remaining_bucket,
                    });
                }
            }
        }
        next.burned_units = next_burned;
        *next.owner_units_mut(bucket) = available - qty;
        if unique_id.is_some() {
            next.unique_units -= 1;
        }
        self.skus.insert(sku.to_string(), next);
        if let Some(id) = unique_id
            && let Some(record) = self.unique_instances.get_mut(id)
        {
            record.status = UniqueInstanceStatus::Burned;
        }
        Ok(())
    }

    /// Retracts previously materialized lazy-baseline house supply (capacity
    /// plan reduction, e.g. `PriceBook` supply-tier shrink) by reducing
    /// cumulative `minted_units` and the house bucket (and removing the lazy
    /// unique registry record when `unique_id` is supplied) instead of creating
    /// permanent burn tombstones. Only valid for `House` bucket live units;
    /// concrete/user burns must use [`Self::record_burn`].
    ///
    /// # Errors
    ///
    /// Returns [`SupplyLedgerError`] without mutating on invalid input,
    /// underflow, missing/mismatched unique record or overflow.
    pub fn retract_lazy_house_mint(
        &mut self,
        sku: &str,
        qty: u64,
        unique_id: Option<&str>,
        source: &str,
    ) -> Result<(), SupplyLedgerError> {
        if sku.trim().is_empty() {
            return Err(SupplyLedgerError::InvalidInput(
                "SKU id must not be empty".to_string(),
            ));
        }
        if qty == 0 {
            return Err(SupplyLedgerError::ZeroQuantity);
        }
        if source.trim().is_empty() {
            return Err(SupplyLedgerError::InvalidInput(
                "retract source must not be empty".to_string(),
            ));
        }
        if let Some(id) = unique_id {
            if id.trim().is_empty() {
                return Err(SupplyLedgerError::InvalidInput(
                    "unique instance id must not be empty".to_string(),
                ));
            }
            if qty != 1 {
                return Err(SupplyLedgerError::UniqueQuantityMismatch {
                    id: id.to_string(),
                    qty,
                });
            }
            let Some(record) = self.unique_instances.get(id) else {
                return Err(SupplyLedgerError::UniqueNotFound { id: id.to_string() });
            };
            if record.status != UniqueInstanceStatus::Live {
                return Err(SupplyLedgerError::UniqueNotLive { id: id.to_string() });
            }
            if record.sku != sku || record.owner_bucket != SupplyOwnerBucket::House {
                return Err(SupplyLedgerError::UniqueOwnershipMismatch {
                    id: id.to_string(),
                    detail: format!(
                        "record (`{}`, {:?}) is not live House supply for `{sku}`",
                        record.sku, record.owner_bucket
                    ),
                });
            }
        }
        let mut next = self.skus.get(sku).cloned().ok_or_else(|| {
            SupplyLedgerError::InsufficientBucketUnits {
                sku: sku.to_string(),
                bucket: SupplyOwnerBucket::House,
                requested: qty,
                available: 0,
            }
        })?;
        let available = next.house_units;
        if available < qty || next.minted_units < qty {
            return Err(SupplyLedgerError::InsufficientBucketUnits {
                sku: sku.to_string(),
                bucket: SupplyOwnerBucket::House,
                requested: qty,
                available,
            });
        }
        let next_minted = next.minted_units - qty;
        if next.burned_units > next_minted {
            return Err(SupplyLedgerError::Underflow {
                sku: sku.to_string(),
                minted_units: next_minted,
                burned_units: next.burned_units,
            });
        }
        if unique_id.is_some() && next.unique_units == 0 {
            return Err(SupplyLedgerError::UniqueSubsetExceeded {
                sku: sku.to_string(),
                unique_units: 0,
                live_units: next.live_units(),
            });
        }
        next.minted_units = next_minted;
        next.house_units = available - qty;
        if unique_id.is_some() {
            next.unique_units -= 1;
        }
        self.skus.insert(sku.to_string(), next);
        if let Some(id) = unique_id {
            self.unique_instances.remove(id);
        }
        Ok(())
    }

    /// Moves live units between owner buckets without changing supply totals.
    ///
    /// # Errors
    ///
    /// Returns [`SupplyLedgerError`] without mutating on invalid input,
    /// insufficient balance, unique ownership mismatch or overflow.
    pub fn record_transfer(
        &mut self,
        sku: &str,
        qty: u64,
        from: SupplyOwnerBucket,
        to: SupplyOwnerBucket,
        unique_id: Option<&str>,
    ) -> Result<(), SupplyLedgerError> {
        record_transfer_in(self, sku, qty, from, to, unique_id)
    }

    /// Records/deterministically derives the lazy house baseline capacity plan
    /// for one SKU from its effective baseline inputs (`seed`, formula version,
    /// SKU, stackable/category, effective supply tier and vault rules). The
    /// plan is refreshed whenever the derived baseline or input key changes
    /// (for example a `PriceBook` supply-tier rotation/growth), and is a no-op
    /// when all derived values match.
    ///
    /// The baseline quantity reuses [`virtual_base_stock_with_profile`] from
    /// the shared price/rarity-aware virtual stock model. It is a
    /// deterministic capacity/plan record only:
    /// it NEVER increments `minted_units`, owner buckets, live units or unique
    /// registry entries, and never materializes per-SKU inventory. T41b
    /// materializes planned units via `record_mint`/transfer when stock is
    /// actually issued.
    ///
    /// # Errors
    ///
    /// Returns [`SupplyLedgerError`] on empty SKU.
    #[allow(clippy::too_many_arguments)]
    pub fn ensure_lazy_house_baseline(
        &mut self,
        rules: &VaultConfig,
        seed: u64,
        sku: &str,
        stackable: bool,
        category: &str,
        price_cents: i64,
        rarity_tier: i64,
        supply_tier: Option<SupplyTier>,
    ) -> Result<u64, SupplyLedgerError> {
        if sku.trim().is_empty() {
            return Err(SupplyLedgerError::InvalidInput(
                "SKU id must not be empty".to_string(),
            ));
        }
        // Preserve the effective baseline exactly, including zero-unit tier-0 /
        // finite plans, so the lazy capacity record matches virtual supply.
        let baseline = virtual_base_stock_with_profile(
            seed,
            rules,
            sku,
            stackable,
            category,
            price_cents,
            rarity_tier,
            supply_tier,
        );
        let existing = self.skus.get(sku).cloned();
        let next_issuance = LazyHouseIssuance {
            seed,
            version: LAZY_HOUSE_BASELINE_VERSION,
            baseline_units: baseline,
        };
        if let Some(supply) = &existing
            && supply.lazy_house_issued_units == baseline
            && supply.lazy_issuance.as_ref() == Some(&next_issuance)
        {
            return Ok(baseline);
        }
        let mut next = existing.unwrap_or_default();
        next.lazy_house_issued_units = baseline;
        next.lazy_issuance = Some(next_issuance);
        self.skus.insert(sku.to_string(), next);
        Ok(baseline)
    }
}

/// Deterministic reconciliation summary returned by
/// [`World::reconcile_supply_ledger_from_world`].
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SupplyReconcileReport {
    /// Whether the ledger changed.
    pub changed: bool,
    /// Number of SKUs considered (union of ledger and actual inventory).
    pub skus_checked: usize,
    /// Sorted SKUs whose counters/registry changed.
    pub adjusted_skus: Vec<String>,
    /// Units added to cumulative minted counters.
    pub minted_delta_units: u64,
    /// Units added to cumulative burned counters.
    pub burned_delta_units: u64,
    /// Unique registry entries added for live inventory instances.
    pub unique_added: usize,
    /// Burned registry entries revived by live inventory evidence.
    pub unique_revived: usize,
    /// Unique registry entries marked burned because inventory no longer
    /// contains them.
    pub unique_marked_burned: usize,
    /// Existing live registry entries whose SKU/bucket changed.
    pub unique_updated: usize,
    /// Total live units after reconciliation.
    pub live_units_after: u64,
}

#[derive(Debug, Clone, Default)]
#[allow(clippy::struct_field_names)]
struct ActualSkuSupply {
    player_units: u64,
    agent_units: u64,
    house_units: u64,
    venue_units: u64,
    unique_units: u64,
}

impl ActualSkuSupply {
    fn owner_units(&self, bucket: SupplyOwnerBucket) -> u64 {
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

    fn total(&self) -> Result<u64, SupplyLedgerError> {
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
struct ActualWorldSupply {
    skus: BTreeMap<String, ActualSkuSupply>,
    unique_live: BTreeMap<String, (String, SupplyOwnerBucket)>,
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
    fn derive_supply_from_storage(&self) -> Result<ActualWorldSupply, SupplyLedgerError> {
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

    /// Validates the persisted supply ledger's internal invariants and checks
    /// that its live counts, owner buckets and unique registry exactly match
    /// current storage (inventory instances/stacks plus detached Market/lot/
    /// quiet stack escrow lots). T41b extends this check to venue-specific
    /// escrow invariants and flow wiring.
    ///
    /// # Errors
    ///
    /// Returns [`WorldError::Snapshot`] with the first deterministic mismatch.
    pub fn validate_supply_ledger(&self) -> Result<(), WorldError> {
        self.supply_ledger
            .validate()
            .map_err(|err| WorldError::Snapshot(format!("supply ledger invalid: {err}")))?;
        let actual = self
            .derive_supply_from_storage()
            .map_err(|err| WorldError::Snapshot(format!("supply ledger derivation: {err}")))?;
        let mut all_skus: BTreeSet<&str> = actual.skus.keys().map(String::as_str).collect();
        all_skus.extend(self.supply_ledger.skus.keys().map(String::as_str));
        for sku in all_skus {
            let target = actual.skus.get(sku).cloned().unwrap_or_default();
            let target_live = target
                .total()
                .map_err(|err| WorldError::Snapshot(err.to_string()))?;
            let ledger_supply = self.supply_ledger.sku_supply(sku);
            let ledger_live = ledger_supply.map_or(0, SkuSupply::live_units);
            if ledger_live != target_live {
                return Err(WorldError::Snapshot(format!(
                    "supply ledger live mismatch for SKU `{sku}`: ledger {ledger_live}, storage {target_live}"
                )));
            }
            for bucket in SupplyOwnerBucket::ALL {
                let ledger_units = ledger_supply.map_or(0, |supply| supply.owner_units(bucket));
                let storage_units = target.owner_units(bucket);
                if ledger_units != storage_units {
                    return Err(WorldError::Snapshot(format!(
                        "supply ledger bucket mismatch for SKU `{sku}` bucket {bucket:?}: ledger {ledger_units}, storage {storage_units}"
                    )));
                }
            }
            let ledger_unique = ledger_supply.map_or(0, |supply| supply.unique_units);
            if ledger_unique != target.unique_units {
                return Err(WorldError::Snapshot(format!(
                    "supply ledger unique mismatch for SKU `{sku}`: ledger {ledger_unique}, storage {}",
                    target.unique_units
                )));
            }
        }
        for (id, (sku, bucket)) in &actual.unique_live {
            match self.supply_ledger.unique_instance(id) {
                Some(record)
                    if record.status == UniqueInstanceStatus::Live
                        && record.sku == *sku
                        && record.owner_bucket == *bucket => {}
                Some(record) => {
                    return Err(WorldError::Snapshot(format!(
                        "supply ledger unique record `{id}` mismatch: registry ({}, {:?}, {:?}) vs storage (`{sku}`, {bucket:?}, Live)",
                        record.sku, record.owner_bucket, record.status
                    )));
                }
                None => {
                    return Err(WorldError::Snapshot(format!(
                        "supply ledger missing unique registry record `{id}` for live storage instance"
                    )));
                }
            }
        }
        for (id, record) in &self.supply_ledger.unique_instances {
            if record.status == UniqueInstanceStatus::Live {
                let Some((sku, bucket)) = actual.unique_live.get(id) else {
                    return Err(WorldError::Snapshot(format!(
                        "supply ledger live unique record `{id}` has no storage instance"
                    )));
                };
                if record.sku != *sku || record.owner_bucket != *bucket {
                    return Err(WorldError::Snapshot(format!(
                        "supply ledger live unique record `{id}` owner/SKU mismatch"
                    )));
                }
            } else if actual.unique_live.contains_key(id) {
                return Err(WorldError::Snapshot(format!(
                    "supply ledger burned unique record `{id}` still exists live in storage"
                )));
            }
        }
        Ok(())
    }

    /// Deterministically repairs the supply ledger from current storage:
    /// owner buckets and unique registry are rebuilt to match live inventory
    /// (including detached stack escrow), cumulative minted/burned counters
    /// are adjusted minimally to preserve recorded history while satisfying
    /// `minted - burned = live`, and burned unique ids remain as tombstones.
    /// Legacy snapshots without a ledger rebuild baseline counts from storage
    /// without panicking. Idempotent on an already consistent world.
    ///
    /// # Errors
    ///
    /// Returns [`WorldError::Snapshot`] on arithmetic overflow or if the
    /// repaired ledger fails internal validation.
    #[allow(clippy::too_many_lines)]
    pub fn reconcile_supply_ledger_from_world(
        &mut self,
    ) -> Result<SupplyReconcileReport, WorldError> {
        let actual = self
            .derive_supply_from_storage()
            .map_err(|err| WorldError::Snapshot(format!("supply ledger derivation: {err}")))?;
        let previous = self.supply_ledger.clone();
        let mut next = previous.clone();
        next.version = SUPPLY_LEDGER_VERSION;
        let mut report = SupplyReconcileReport::default();
        let mut all_skus: BTreeSet<String> = actual.skus.keys().cloned().collect();
        all_skus.extend(next.skus.keys().cloned());
        report.skus_checked = all_skus.len();
        let mut adjusted_skus = BTreeSet::new();
        for sku in all_skus {
            let target = actual.skus.get(&sku).cloned().unwrap_or_default();
            let target_live = target
                .total()
                .map_err(|err| WorldError::Snapshot(err.to_string()))?;
            let before = next.skus.get(&sku).cloned().unwrap_or_default();
            let mut supply = before.clone();
            if supply.burned_units > supply.minted_units {
                let delta = supply.burned_units - supply.minted_units;
                supply.minted_units = supply.burned_units;
                report.minted_delta_units = report
                    .minted_delta_units
                    .checked_add(delta)
                    .ok_or_else(|| WorldError::Snapshot("minted delta overflow".to_string()))?;
            }
            let old_live = supply.live_units();
            if target_live > old_live {
                let delta = target_live - old_live;
                supply.minted_units = supply
                    .minted_units
                    .checked_add(delta)
                    .ok_or_else(|| WorldError::Snapshot("minted overflow".to_string()))?;
                report.minted_delta_units = report
                    .minted_delta_units
                    .checked_add(delta)
                    .ok_or_else(|| WorldError::Snapshot("minted delta overflow".to_string()))?;
            } else if old_live > target_live {
                let delta = old_live - target_live;
                supply.burned_units = supply
                    .burned_units
                    .checked_add(delta)
                    .ok_or_else(|| WorldError::Snapshot("burned overflow".to_string()))?;
                report.burned_delta_units = report
                    .burned_delta_units
                    .checked_add(delta)
                    .ok_or_else(|| WorldError::Snapshot("burned delta overflow".to_string()))?;
            }
            supply.player_units = target.player_units;
            supply.agent_units = target.agent_units;
            supply.house_units = target.house_units;
            supply.venue_units = target.venue_units;
            supply.unique_units = target.unique_units;
            if let Some(lazy) = &mut supply.lazy_issuance {
                lazy.baseline_units = supply.lazy_house_issued_units;
                if lazy.version == 0 {
                    lazy.version = LAZY_HOUSE_BASELINE_VERSION;
                }
            } else if supply.lazy_house_issued_units > 0 {
                supply.lazy_issuance = Some(LazyHouseIssuance {
                    seed: self.seed,
                    version: LAZY_HOUSE_BASELINE_VERSION,
                    baseline_units: supply.lazy_house_issued_units,
                });
            }
            if supply.is_empty() {
                if next.skus.remove(&sku).is_some() {
                    adjusted_skus.insert(sku.clone());
                }
            } else {
                if supply != before {
                    adjusted_skus.insert(sku.clone());
                }
                next.skus.insert(sku.clone(), supply);
            }
        }

        let mut registry = next.unique_instances.clone();
        for (id, (sku, bucket)) in &actual.unique_live {
            if let Some(record) = registry.get_mut(id) {
                if record.status != UniqueInstanceStatus::Live {
                    record.status = UniqueInstanceStatus::Live;
                    report.unique_revived += 1;
                    adjusted_skus.insert(sku.clone());
                }
                if record.sku != *sku || record.owner_bucket != *bucket {
                    record.sku.clone_from(sku);
                    record.owner_bucket = *bucket;
                    report.unique_updated += 1;
                    adjusted_skus.insert(sku.clone());
                }
            } else {
                registry.insert(
                    id.clone(),
                    UniqueInstanceRecord {
                        sku: sku.clone(),
                        owner_bucket: *bucket,
                        status: UniqueInstanceStatus::Live,
                    },
                );
                report.unique_added += 1;
                adjusted_skus.insert(sku.clone());
            }
        }
        for (id, record) in &mut registry {
            if record.status == UniqueInstanceStatus::Live && !actual.unique_live.contains_key(id) {
                record.status = UniqueInstanceStatus::Burned;
                report.unique_marked_burned += 1;
                adjusted_skus.insert(record.sku.clone());
            }
        }
        next.unique_instances = registry;
        next.validate()
            .map_err(|err| WorldError::Snapshot(format!("reconciled ledger invalid: {err}")))?;
        report.changed = next != previous;
        report.adjusted_skus = adjusted_skus.into_iter().collect();
        self.supply_ledger = next;
        report.live_units_after = self.supply_ledger.total_live_units();
        Ok(report)
    }
}

/// Per-SKU real supply/float read model derived from the supply ledger plus
/// storage location flags (escrow/lock/collateral subsets).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct SkuSupplyFloatView {
    /// SKU id.
    pub sku: String,
    /// Cumulative minted units.
    pub minted_units: u64,
    /// Cumulative burned units.
    pub burned_units: u64,
    /// Live units (`minted - burned`).
    pub live_units: u64,
    /// Live player-owned units.
    pub player_units: u64,
    /// Live agent/bot-owned units.
    pub agent_units: u64,
    /// Live house-owned units (including Vault Retail Book stock).
    pub house_units: u64,
    /// Live other-venue-owned units.
    pub venue_units: u64,
    /// Live concrete unique instances (subset of `live_units`).
    pub unique_units: u64,
    /// Live units currently held in venue escrow (order/iceberg/lot/Quiet).
    pub escrowed_units: u64,
    /// Live units with an active time lock (subset; may overlap escrow).
    pub locked_units: u64,
    /// Live units pledged as credit collateral (subset).
    pub collateral_units: u64,
    /// Live non-house circulating units (`live - house`).
    pub float_units: u64,
    /// Recorded deterministic lazy house baseline capacity plan.
    pub lazy_baseline_units: u64,
}

/// World-wide aggregate supply ledger read model for metrics/dashboards.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct SupplyLedgerSummary {
    /// Number of SKUs with recorded ledger counters.
    pub skus: usize,
    /// Cumulative minted units across all SKUs.
    pub minted_units: u64,
    /// Cumulative burned units across all SKUs.
    pub burned_units: u64,
    /// Live units across all SKUs.
    pub live_units: u64,
    /// Live player-owned units.
    pub player_units: u64,
    /// Live agent/bot-owned units.
    pub agent_units: u64,
    /// Live house-owned units.
    pub house_units: u64,
    /// Live other-venue-owned units.
    pub venue_units: u64,
    /// Live concrete unique instances.
    pub unique_units: u64,
    /// Live units held in venue escrow.
    pub escrowed_units: u64,
    /// Live units with an active time lock.
    pub locked_units: u64,
    /// Live units pledged as credit collateral.
    pub collateral_units: u64,
    /// Live non-house circulating units (`live - house`).
    pub float_units: u64,
}

impl World {
    /// Computes `(escrowed, locked, collateral)` live-unit subset counts for
    /// one SKU across all item storage locations: inventory, Market order/
    /// iceberg escrow lots, live Lot House positions and Quiet deal escrow
    /// lots. Unique instances in venue escrow remain in inventory with an
    /// escrow marker so they are counted once.
    #[allow(clippy::too_many_lines)]
    fn supply_storage_unit_flags(&self, sku: &str) -> (u64, u64, u64) {
        let now = self.world_time_ms;
        let mut escrowed = 0u64;
        let mut locked = 0u64;
        let mut collateral = 0u64;
        for instance in self.inventory.instances.values() {
            if instance.sku != sku {
                continue;
            }
            if instance.escrow_order_id.is_some() {
                escrowed = escrowed.saturating_add(1);
            }
            if instance.collateral_id.is_some() {
                collateral = collateral.saturating_add(1);
            }
            if instance.is_locked_for_optional(now, None) {
                locked = locked.saturating_add(1);
            }
        }
        for stack in self.inventory.stacks.values() {
            if stack.sku != sku || stack.qty == 0 {
                continue;
            }
            if stack.collateral_id.is_some() {
                collateral = collateral.saturating_add(stack.qty);
            }
            if stack.is_locked_for_optional(now, None) {
                locked = locked.saturating_add(stack.qty);
            }
        }
        for order in self.market.orders.values() {
            for lot in &order.escrow.stack_lots {
                if lot.sku != sku || lot.qty == 0 {
                    continue;
                }
                escrowed = escrowed.saturating_add(lot.qty);
                if lot.unlock_at_ms.is_some_and(|until| until > now) {
                    locked = locked.saturating_add(lot.qty);
                }
            }
        }
        for iceberg in self.market.icebergs.values() {
            for lot in &iceberg.hidden_escrow.stack_lots {
                if lot.sku != sku || lot.qty == 0 {
                    continue;
                }
                escrowed = escrowed.saturating_add(lot.qty);
                if lot.unlock_at_ms.is_some_and(|until| until > now) {
                    locked = locked.saturating_add(lot.qty);
                }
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
            for item in &lot.items {
                if item.kind != "stack" || item.sku != sku || item.qty == 0 {
                    continue;
                }
                escrowed = escrowed.saturating_add(item.qty);
                if item.collateral_id.is_some() {
                    collateral = collateral.saturating_add(item.qty);
                }
                if item.unlock_at_ms.is_some_and(|until| until > now) {
                    locked = locked.saturating_add(item.qty);
                }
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
            for lot in &escrow.stack_lots {
                if lot.sku != sku || lot.qty == 0 {
                    continue;
                }
                escrowed = escrowed.saturating_add(lot.qty);
                if lot.collateral_id.is_some() {
                    collateral = collateral.saturating_add(lot.qty);
                }
                if lot.unlock_at_ms.is_some_and(|until| until > now) {
                    locked = locked.saturating_add(lot.qty);
                }
            }
        }
        for quote in self.rfq.quotes.values() {
            for lot in &quote.escrow.stack_lots {
                if lot.sku != sku || lot.qty == 0 {
                    continue;
                }
                escrowed = escrowed.saturating_add(lot.qty);
                if lot.unlock_at_ms.is_some_and(|until| until > now) {
                    locked = locked.saturating_add(lot.qty);
                }
            }
        }
        (escrowed, locked, collateral)
    }

    /// Real ledger-derived supply/float view for one SKU.
    #[must_use]
    pub fn supply_float_view(&self, sku: &str) -> SkuSupplyFloatView {
        let (escrowed_units, locked_units, collateral_units) = self.supply_storage_unit_flags(sku);
        self.supply_float_view_with_flags(sku, escrowed_units, locked_units, collateral_units)
    }

    /// Builds a compact per-SKU storage subset flag map with one pass over
    /// all item storage (used by bulk/read-model/tick callers).
    #[must_use]
    pub fn supply_storage_flag_map(&self) -> BTreeMap<String, (u64, u64, u64)> {
        let mut out: BTreeMap<String, (u64, u64, u64)> = BTreeMap::new();
        self.scan_storage_flags(|sku, escrow, lock, coll| {
            let entry = out.entry(sku.to_string()).or_insert((0, 0, 0));
            entry.0 = entry.0.saturating_add(escrow);
            entry.1 = entry.1.saturating_add(lock);
            entry.2 = entry.2.saturating_add(coll);
        });
        out
    }

    #[allow(clippy::too_many_lines)]
    fn scan_storage_flags(&self, mut add: impl FnMut(&str, u64, u64, u64)) {
        let now = self.world_time_ms;
        for instance in self.inventory.instances.values() {
            let escrow = u64::from(instance.escrow_order_id.is_some());
            let coll = u64::from(instance.collateral_id.is_some());
            let lock = u64::from(instance.unlock_at_ms.is_some_and(|until| until > now));
            if escrow > 0 || coll > 0 || lock > 0 {
                add(&instance.sku, escrow, lock, coll);
            }
        }
        for stack in self.inventory.stacks.values() {
            if stack.qty == 0 {
                continue;
            }
            let coll = u64::from(stack.collateral_id.is_some()).saturating_mul(stack.qty);
            let lock = u64::from(stack.unlock_at_ms.is_some_and(|until| until > now))
                .saturating_mul(stack.qty);
            if coll > 0 || lock > 0 {
                add(&stack.sku, 0, lock, coll);
            }
        }
        for order in self.market.orders.values() {
            if order.escrow.stack_lots.is_empty() {
                continue;
            }
            for lot in &order.escrow.stack_lots {
                if lot.qty == 0 {
                    continue;
                }
                let lock = u64::from(lot.unlock_at_ms.is_some_and(|until| until > now))
                    .saturating_mul(lot.qty);
                add(&lot.sku, lot.qty, lock, 0);
            }
        }
        for iceberg in self.market.icebergs.values() {
            for lot in &iceberg.hidden_escrow.stack_lots {
                if lot.qty == 0 {
                    continue;
                }
                let lock = u64::from(lot.unlock_at_ms.is_some_and(|until| until > now))
                    .saturating_mul(lot.qty);
                add(&lot.sku, lot.qty, lock, 0);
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
            for item in &lot.items {
                if item.kind != "stack" || item.qty == 0 {
                    continue;
                }
                let coll = u64::from(item.collateral_id.is_some()).saturating_mul(item.qty);
                let lock = u64::from(item.unlock_at_ms.is_some_and(|until| until > now))
                    .saturating_mul(item.qty);
                add(&item.sku, item.qty, lock, coll);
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
            for lot in &escrow.stack_lots {
                if lot.qty == 0 {
                    continue;
                }
                let coll = u64::from(lot.collateral_id.is_some()).saturating_mul(lot.qty);
                let lock = u64::from(lot.unlock_at_ms.is_some_and(|until| until > now))
                    .saturating_mul(lot.qty);
                add(&lot.sku, lot.qty, lock, coll);
            }
        }
        for quote in self.rfq.quotes.values() {
            for lot in &quote.escrow.stack_lots {
                if lot.qty == 0 {
                    continue;
                }
                let lock = u64::from(lot.unlock_at_ms.is_some_and(|until| until > now))
                    .saturating_mul(lot.qty);
                add(&lot.sku, lot.qty, lock, 0);
            }
        }
    }

    /// Real ledger-derived supply/float view for one SKU using explicit
    /// storage subset flags (from [`Self::supply_storage_flag_map`]).
    #[must_use]
    pub fn supply_float_view_with_flags(
        &self,
        sku: &str,
        escrowed_units: u64,
        locked_units: u64,
        collateral_units: u64,
    ) -> SkuSupplyFloatView {
        let supply = self
            .supply_ledger
            .sku_supply(sku)
            .cloned()
            .unwrap_or_default();
        let live_units = supply.live_units();
        SkuSupplyFloatView {
            sku: sku.to_string(),
            minted_units: supply.minted_units,
            burned_units: supply.burned_units,
            live_units,
            player_units: supply.player_units,
            agent_units: supply.agent_units,
            house_units: supply.house_units,
            venue_units: supply.venue_units,
            unique_units: supply.unique_units,
            escrowed_units,
            locked_units,
            collateral_units,
            float_units: live_units.saturating_sub(supply.house_units),
            lazy_baseline_units: supply.lazy_house_issued_units,
        }
    }

    /// Real ledger-derived supply/float views for a bounded set of SKUs using
    /// one storage scan shared across all entries.
    #[must_use]
    pub fn supply_float_views_for_skus(
        &self,
        skus: &[String],
    ) -> BTreeMap<String, SkuSupplyFloatView> {
        let mut wanted_index: SelectedSkuMap<'_> = SelectedSkuMap::default();
        wanted_index.reserve(skus.len());
        for (index, sku) in skus.iter().enumerate() {
            wanted_index.entry(sku.as_str()).or_insert(index);
        }
        let mut flags: Vec<(u64, u64, u64)> = vec![(0, 0, 0); skus.len()];
        self.scan_storage_flags(|sku, escrow, lock, coll| {
            if let Some(&index) = wanted_index.get(sku) {
                let entry = &mut flags[index];
                entry.0 = entry.0.saturating_add(escrow);
                entry.1 = entry.1.saturating_add(lock);
                entry.2 = entry.2.saturating_add(coll);
            }
        });
        let mut out = BTreeMap::new();
        for sku in skus {
            let (escrow, lock, coll) = wanted_index
                .get(sku.as_str())
                .and_then(|&index| flags.get(index).copied())
                .unwrap_or((0, 0, 0));
            out.insert(
                sku.clone(),
                self.supply_float_view_with_flags(sku, escrow, lock, coll),
            );
        }
        out
    }

    /// World-wide aggregate supply/float ledger view.
    #[must_use]
    pub fn supply_ledger_summary(&self) -> SupplyLedgerSummary {
        let flags = self.supply_storage_flag_map();
        let mut out = SupplyLedgerSummary {
            skus: self.supply_ledger.skus.len(),
            ..SupplyLedgerSummary::default()
        };
        for (sku, supply) in &self.supply_ledger.skus {
            let (escrowed, locked, collateral) = flags.get(sku).copied().unwrap_or((0, 0, 0));
            out.minted_units = out.minted_units.saturating_add(supply.minted_units);
            out.burned_units = out.burned_units.saturating_add(supply.burned_units);
            out.live_units = out.live_units.saturating_add(supply.live_units());
            out.player_units = out.player_units.saturating_add(supply.player_units);
            out.agent_units = out.agent_units.saturating_add(supply.agent_units);
            out.house_units = out.house_units.saturating_add(supply.house_units);
            out.venue_units = out.venue_units.saturating_add(supply.venue_units);
            out.unique_units = out.unique_units.saturating_add(supply.unique_units);
            out.escrowed_units = out.escrowed_units.saturating_add(escrowed);
            out.locked_units = out.locked_units.saturating_add(locked);
            out.collateral_units = out.collateral_units.saturating_add(collateral);
            out.float_units = out
                .float_units
                .saturating_add(supply.live_units().saturating_sub(supply.house_units));
        }
        out
    }
}

/// Fast local hasher for the bounded selected-SKU membership table used by
/// bulk float views (word-at-a-time over internal SKU ids; lookup-only map).
#[derive(Default)]
struct SelectedSkuHasher(u64);

impl std::hash::Hasher for SelectedSkuHasher {
    fn finish(&self) -> u64 {
        self.0 ^ (self.0 >> 32)
    }

    fn write(&mut self, bytes: &[u8]) {
        let mut hash = self.0 ^ 0xCBF2_9CE4_8422_2325u64 ^ u64::try_from(bytes.len()).unwrap_or(0);
        let (chunks, remainder) = bytes.as_chunks::<8>();
        for chunk in chunks {
            let word = u64::from_le_bytes(*chunk);
            hash = (hash ^ word).wrapping_mul(0x0000_0100_0000_01B3);
            hash = hash.rotate_left(27);
        }
        if !remainder.is_empty() {
            let mut tail = [0u8; 8];
            tail[..remainder.len()].copy_from_slice(remainder);
            let word = u64::from_le_bytes(tail);
            hash = (hash ^ word).wrapping_mul(0x0000_0100_0000_01B3);
        }
        self.0 = hash;
    }

    fn write_u8(&mut self, byte: u8) {
        self.0 = (self.0 ^ u64::from(byte)).wrapping_mul(0x0000_0100_0000_01B3);
    }

    fn write_usize(&mut self, value: usize) {
        self.write(&u64::try_from(value).unwrap_or(u64::MAX).to_le_bytes());
    }
}

type SelectedSkuMap<'a> =
    std::collections::HashMap<&'a str, usize, std::hash::BuildHasherDefault<SelectedSkuHasher>>;

fn is_house_supply_actor(actor_id: &str) -> bool {
    matches!(
        actor_id,
        HOUSE_RETAIL_ACTOR | HOUSE_TRADE_DESK_ACTOR | HOUSE_TREASURY_ACTOR
    ) || actor_id == crate::credit::HOUSE_LIQUIDATION_ACTOR
        || actor_id == "trade_desk"
        || actor_id.starts_with("vault_")
        || actor_id.starts_with("house_")
}

#[cfg(test)]
mod overlay_tests {
    use super::*;

    fn base_ledger() -> SupplyLedger {
        let mut ledger = SupplyLedger::default();
        ledger.skus.insert(
            "stack_sku".to_string(),
            SkuSupply {
                minted_units: 10,
                player_units: 4,
                agent_units: 2,
                house_units: 3,
                venue_units: 1,
                ..SkuSupply::default()
            },
        );
        ledger.skus.insert(
            "unique_sku".to_string(),
            SkuSupply {
                minted_units: 2,
                player_units: 1,
                house_units: 1,
                unique_units: 2,
                ..SkuSupply::default()
            },
        );
        ledger.unique_instances.insert(
            "inst_player".to_string(),
            UniqueInstanceRecord {
                sku: "unique_sku".to_string(),
                owner_bucket: SupplyOwnerBucket::Player,
                status: UniqueInstanceStatus::Live,
            },
        );
        ledger.unique_instances.insert(
            "inst_house".to_string(),
            UniqueInstanceRecord {
                sku: "unique_sku".to_string(),
                owner_bucket: SupplyOwnerBucket::House,
                status: UniqueInstanceStatus::Live,
            },
        );
        ledger
    }

    #[test]
    #[allow(clippy::type_complexity)]
    fn overlay_matches_full_ledger_for_transfer_sequences() {
        use SupplyOwnerBucket::{Agent, House, Player};

        let base = base_ledger();
        let cases: Vec<
            Vec<(
                &str,
                u64,
                SupplyOwnerBucket,
                SupplyOwnerBucket,
                Option<&str>,
            )>,
        > = vec![
            vec![
                ("stack_sku", 2, Player, House, None),
                ("stack_sku", 1, House, Agent, None),
            ],
            vec![("stack_sku", 5, Player, Agent, None)],
            vec![
                ("unique_sku", 1, Player, House, Some("inst_player")),
                ("unique_sku", 1, Player, Agent, Some("inst_player")),
            ],
            vec![("unique_sku", 1, House, Player, Some("inst_missing"))],
            vec![("unique_sku", 2, House, Player, None)],
            vec![("unique_sku", 1, Player, House, None)],
            vec![
                ("unique_sku", 1, House, Agent, Some("inst_house")),
                ("unique_sku", 1, Agent, Player, Some("inst_house")),
            ],
            vec![("missing_sku", 1, Player, House, None)],
        ];
        for case in cases {
            let mut full = base.clone();
            let mut overlay = base.overlay();
            for (sku, qty, from, to, unique) in case {
                let full_res = full.record_transfer(sku, qty, from, to, unique);
                let overlay_res = overlay.record_transfer(sku, qty, from, to, unique);
                assert_eq!(full_res, overlay_res, "result mismatch for {sku} qty {qty}");
                for key in base.skus.keys().chain(overlay.skus.keys()) {
                    assert_eq!(
                        overlay.skus.get(key).or_else(|| base.skus.get(key)),
                        full.skus.get(key),
                        "sku state mismatch for {key}"
                    );
                }
                for key in base
                    .unique_instances
                    .keys()
                    .chain(overlay.unique_instances.keys())
                {
                    assert_eq!(
                        overlay
                            .unique_instances
                            .get(key)
                            .or_else(|| base.unique_instances.get(key)),
                        full.unique_instances.get(key),
                        "unique state mismatch for {key}"
                    );
                }
            }
        }
    }

    #[test]
    fn selected_sku_hasher_mixes_prior_write_state() {
        use std::hash::Hasher;
        let mut first = SelectedSkuHasher::default();
        first.write(b"alpha");
        first.write(b"beta");
        let mut second = SelectedSkuHasher::default();
        second.write(b"gamma");
        second.write(b"beta");
        assert_ne!(first.finish(), second.finish());
        assert_ne!(first.finish(), {
            let mut third = SelectedSkuHasher::default();
            third.write(b"alpha");
            third.write_usize(7);
            third.finish()
        });
        assert_ne!(
            {
                let mut fourth = SelectedSkuHasher::default();
                fourth.write(b"alpha");
                fourth.write_usize(7);
                fourth.finish()
            },
            {
                let mut fifth = SelectedSkuHasher::default();
                fifth.write(b"gamma");
                fifth.write_usize(7);
                fifth.finish()
            }
        );
    }

    #[test]
    fn selected_float_views_match_per_sku_views_with_duplicates_and_zero_flags() {
        let (catalog, content) = crate::test_support::load_curated_catalog_and_content();
        let mut world = crate::world::initialize_new_world(
            &catalog,
            &content,
            &content.config,
            730,
            1_700_006_400_000,
        )
        .expect("world");
        let mut ledger = base_ledger();
        ledger.skus.insert(
            "unit_sku_a".to_string(),
            SkuSupply {
                minted_units: 10,
                player_units: 10,
                ..SkuSupply::default()
            },
        );
        ledger.skus.insert(
            "unit_sku_b".to_string(),
            SkuSupply {
                minted_units: 4,
                player_units: 3,
                house_units: 1,
                ..SkuSupply::default()
            },
        );
        world.supply_ledger = ledger.into();
        let now_ms = world.world_time_ms;
        let unlock_at_ms = now_ms.saturating_add(60_000);
        world.inventory.stacks.insert(
            "stk_unit_test".to_string(),
            crate::inventory::ItemStack {
                id: "stk_unit_test".to_string(),
                owner_id: "p_unit_test".to_string(),
                sku: "unit_sku_a".to_string(),
                qty: 3,
                cost_basis_total_cents: 0,
                acquired_at_ms: now_ms,
                unlock_at_ms: Some(unlock_at_ms),
                lock_kind: Some(domain::enums::LockKind::Purchase),
                lock_scope: domain::enums::LockScope::Both,
                source: "test".to_string(),
                origin_source: "test".to_string(),
                locker_id: None,
                collateral_id: Some("coll_unit_test".to_string()),
                promo_purchase: false,
            },
        );
        let requested = [
            "unit_sku_a",
            "unit_sku_b",
            "unit_sku_a",
            "missing_unit_sku",
            "unit_sku_b",
        ];
        let skus: Vec<String> = requested.iter().map(|sku| (*sku).to_string()).collect();
        let bulk = world.supply_float_views_for_skus(&skus);
        assert_eq!(bulk.len(), 3);
        assert!(bulk.contains_key("missing_unit_sku"));
        let flags = world.supply_storage_flag_map();
        let (escrow, lock, collateral) = flags.get("unit_sku_a").copied().unwrap_or((0, 0, 0));
        assert_eq!((escrow, lock, collateral), (0, 3, 3));
        assert_eq!(flags.get("unit_sku_b").copied(), None);
        assert_eq!(flags.get("missing_unit_sku").copied(), None);
        for sku in ["unit_sku_a", "unit_sku_b", "missing_unit_sku"] {
            let (escrow, lock, collateral) = flags.get(sku).copied().unwrap_or((0, 0, 0));
            let expected = world.supply_float_view(sku);
            assert_eq!(
                expected,
                world.supply_float_view_with_flags(sku, escrow, lock, collateral)
            );
            assert_eq!(
                bulk.get(sku),
                Some(&expected),
                "bulk view mismatch for {sku}"
            );
        }
    }
}
