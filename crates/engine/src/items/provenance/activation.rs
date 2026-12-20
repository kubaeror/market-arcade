//! Bounded automatic provenance activation for existing instances.
//!
//! Strategy (documented in docs/API.md and Task 6 fix report):
//! 1. Profile-owned candidate instances are checked first every tick so items
//!    in player inventories never wait for a catalog sweep.
//! 2. Remaining activation budget is filled by a deterministic round-robin
//!    cursor over at most `PROVENANCE_SCAN_BATCH` instances per tick, capped by
//!    `MAX_PROVENANCE_ACTIVATIONS_PER_TICK` activations.
//! 3. `GET /api/items/:id/pedigree` (and certification execution) lazily
//!    activates the requested instance immediately, independent of the tick
//!    cursor. Every path shares `activate_instance_provenance`, which writes
//!    the one-time activation/backfill marker and is idempotent.

use std::collections::BTreeSet;
use std::ops::Bound;

/// Maximum provenance activations performed per vault tick.
pub const MAX_PROVENANCE_ACTIVATIONS_PER_TICK: usize = 64;
/// Maximum non-owned instances examined per tick via the round-robin cursor.
pub const PROVENANCE_SCAN_BATCH: usize = 256;

impl crate::world::World {
    fn is_provenance_meta_candidate(&self, sku: &str) -> bool {
        let Some(meta) = self.catalog.sku(sku) else {
            return false;
        };
        let rules = &self.rules.provenance;
        rules.eligible_rarities.iter().any(|r| r == &meta.rarity)
            && rules
                .eligible_classes
                .iter()
                .any(|class| class == &meta.provenance_class)
    }

    fn try_activate_candidate(&mut self, instance_id: &str) -> bool {
        let candidate = match self.inventory.instances.get(instance_id) {
            Some(instance) => {
                !instance.provenance.eligible && self.is_provenance_meta_candidate(&instance.sku)
            }
            None => false,
        };
        if !candidate {
            return false;
        }
        self.activate_instance_provenance(instance_id)
            .unwrap_or(false)
    }

    /// Runs the bounded provenance activation tick pass. Returns the number of
    /// instances newly activated. Idempotent: already-active instances are
    /// skipped and no full catalog scan is performed.
    pub fn refresh_provenance_tick(&mut self, max_activations: usize) -> usize {
        let limit = max_activations.max(1);
        let mut activated = 0usize;
        let profile_ids: BTreeSet<String> = self
            .profiles
            .iter()
            .map(|profile| profile.id.clone())
            .collect();
        // 1) Hot path: instances owned by profiles.
        let owned_ids: Vec<String> = self
            .inventory
            .instances
            .iter()
            .filter(|(_, instance)| {
                profile_ids.contains(&instance.owner_id)
                    && !instance.provenance.eligible
                    && self.is_provenance_meta_candidate(&instance.sku)
            })
            .map(|(id, _)| id.clone())
            .collect();
        for id in owned_ids {
            if activated >= limit {
                return activated;
            }
            if self.try_activate_candidate(&id) {
                activated += 1;
            }
        }
        if activated >= limit {
            return activated;
        }
        // 2) Bounded round-robin over remaining instances.
        let total = self.inventory.instances.len();
        if total == 0 {
            return activated;
        }
        if total <= PROVENANCE_SCAN_BATCH {
            let ids: Vec<String> = self.inventory.instances.keys().cloned().collect();
            for id in ids {
                if activated >= limit {
                    break;
                }
                if self.try_activate_candidate(&id) {
                    activated += 1;
                }
            }
            self.vault.provenance_scan_after = None;
            return activated;
        }
        let cursor = self.vault.provenance_scan_after.clone();
        let mut scanned_ids: Vec<String> = Vec::with_capacity(PROVENANCE_SCAN_BATCH);
        let start = match cursor {
            Some(after) => Bound::Excluded(after),
            None => Bound::Unbounded,
        };
        for (id, _) in self
            .inventory
            .instances
            .range((start, Bound::Unbounded))
            .take(PROVENANCE_SCAN_BATCH)
        {
            scanned_ids.push(id.clone());
        }
        if scanned_ids.len() < PROVENANCE_SCAN_BATCH {
            let remaining = PROVENANCE_SCAN_BATCH - scanned_ids.len();
            for (id, _) in self.inventory.instances.iter().take(remaining) {
                scanned_ids.push(id.clone());
            }
        }
        let last_id = scanned_ids.last().cloned();
        for id in scanned_ids {
            if activated >= limit {
                break;
            }
            if self.try_activate_candidate(&id) {
                activated += 1;
            }
        }
        self.vault.provenance_scan_after = last_id;
        activated
    }
}
