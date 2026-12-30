use std::collections::BTreeSet;

use crate::error::WorldError;
use crate::world::World;

use super::state::{
    LAZY_HOUSE_BASELINE_VERSION, LazyHouseIssuance, SUPPLY_LEDGER_VERSION, UniqueInstanceRecord,
    UniqueInstanceStatus,
};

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

impl World {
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
