//! Bounded automatic provenance activation for existing and newly minted
//! instances.
//!
//! Strategy (documented in `docs/API.md` and the Task 6 report):
//! 1. Newly minted provenance-candidate instances are queued in a bounded
//!    FIFO (`VaultState.provenance_pending`, cap
//!    `MAX_PROVENANCE_PENDING_QUEUE = 2048`, dropped-oldest overflow). Each
//!    vault tick drains and checks at most `PROVENANCE_SCAN_BATCH = 256`
//!    pending ids first (bounded separately), so fresh player/container/
//!    trade-up items are examined on the next tick without scanning the whole
//!    warehouse.
//! 2. The remaining activation budget is filled by a deterministic
//!    round-robin cursor over the sorted inventory map, examining at most
//!    `PROVENANCE_SCAN_BATCH = 256` instances per tick (separate from the
//!    pending drain, so up to 512 ids are examined per tick) and activating at
//!    most `MAX_PROVENANCE_ACTIVATIONS_PER_TICK = 64` instances per tick. The
//!    cursor advances only to the last id actually examined, so a batch cut
//!    short by the activation limit resumes at the next unexamined id.
//! 3. `GET /api/items/:id/pedigree` (and certification execution) lazily
//!    activates the requested instance immediately, independent of the tick
//!    cursors. Every path shares the same idempotent activation helper.
//!
//! Each tick is O(bound): bounded pending drain plus at most one bounded
//! inventory slice; no full-inventory or catalog scan is performed. Every
//! existing instance is examined by the cursor within
//! `ceil(inventory_len / PROVENANCE_SCAN_BATCH)` ticks.

use std::ops::Bound;

/// Maximum provenance activations performed per vault tick.
pub const MAX_PROVENANCE_ACTIVATIONS_PER_TICK: usize = 64;
/// Maximum instances examined per tick for the pending drain and, separately,
/// for the cursor scan (so each bounds its own slice).
pub const PROVENANCE_SCAN_BATCH: usize = 256;
/// Maximum queued newly minted candidate instance ids retained in state.
pub const MAX_PROVENANCE_PENDING_QUEUE: usize = 2048;

impl crate::world::World {
    /// Whether the SKU's rarity/class can ever be provenance eligible (the FVM
    /// threshold is checked separately at activation time).
    pub(crate) fn is_provenance_meta_candidate(&self, sku: &str) -> bool {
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
        // 1) Bounded drain of newly minted candidate ids (prompt activation).
        // Reserve at least half of the activation budget for the cursor scan
        // when possible so a busy pending queue cannot starve existing items.
        let pending_budget = (limit / 2).max(1);
        let mut pending_checked = 0usize;
        while activated < pending_budget && pending_checked < PROVENANCE_SCAN_BATCH {
            let Some(id) = self.vault.provenance_pending.pop_front() else {
                break;
            };
            pending_checked += 1;
            if self.try_activate_candidate(&id) {
                activated += 1;
            }
        }
        if activated >= limit {
            return activated;
        }
        // 2) Bounded round-robin over the sorted inventory map.
        let total = self.inventory.instances.len();
        if total == 0 {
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
        if scanned_ids.len() < PROVENANCE_SCAN_BATCH && total > scanned_ids.len() {
            let remaining = PROVENANCE_SCAN_BATCH - scanned_ids.len();
            let wrap_take = remaining.min(total - scanned_ids.len());
            for (id, _) in self.inventory.instances.iter().take(wrap_take) {
                scanned_ids.push(id.clone());
            }
        }
        let mut last_processed: Option<String> = None;
        for id in scanned_ids {
            if activated >= limit {
                break;
            }
            last_processed = Some(id.clone());
            if self.try_activate_candidate(&id) {
                activated += 1;
            }
        }
        if let Some(last_id) = last_processed {
            self.vault.provenance_scan_after = Some(last_id);
        }
        activated
    }
}
