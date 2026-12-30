use std::collections::{BTreeMap, BTreeSet};

use crate::error::WorldError;
use crate::world::World;

use super::state::{
    SUPPLY_LEDGER_VERSION, SkuSupply, SupplyLedger, SupplyLedgerError, SupplyOwnerBucket,
    UniqueInstanceStatus,
};

impl SupplyLedger {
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
    pub(super) fn live_unique_in_bucket(&self, sku: &str, bucket: SupplyOwnerBucket) -> u64 {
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
}

impl World {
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
}
