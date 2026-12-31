use std::collections::BTreeMap;

use domain::content::config::VaultConfig;

use crate::vault::supply::SupplyTier;
use crate::vault::virtual_stock::virtual_base_stock_with_profile;

use super::state::{
    LAZY_HOUSE_BASELINE_VERSION, LazyHouseIssuance, SkuSupply, SupplyLedger, SupplyLedgerError,
    SupplyOwnerBucket, UniqueInstanceRecord, UniqueInstanceStatus, check_mint_overflow,
};

/// Sparse read-through view used to prevalidate transfer batches without
/// deep-copying the full supply ledger.
#[derive(Debug)]
pub(crate) struct SupplyLedgerOverlay<'a> {
    base: &'a SupplyLedger,
    pub(super) skus: BTreeMap<String, SkuSupply>,
    pub(super) unique_instances: BTreeMap<String, UniqueInstanceRecord>,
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
