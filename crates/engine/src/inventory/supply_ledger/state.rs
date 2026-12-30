use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::error::WorldError;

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

    pub(super) fn owner_units_mut(&mut self, bucket: SupplyOwnerBucket) -> &mut u64 {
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

/// Persisted supply ledger stored sparsely on [`crate::world::World`].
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

pub(super) fn check_mint_overflow(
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

impl SupplyLedger {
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
}
