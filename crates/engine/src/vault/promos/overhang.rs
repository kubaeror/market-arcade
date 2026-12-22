//! Post-promo overhang bookkeeping used for bot buy-price cooling.

use crate::vault::state::{Promo, PromoOverhang};

impl crate::world::World {
    /// Records a promo's end/discount for post-promo bot buy-price cooling.
    /// Keeps the latest-ending (then deepest) promo per SKU; an early
    /// exhaustion lowers the cooling start for the same promo id.
    pub(crate) fn record_promo_overhang(&mut self, promo: &Promo) {
        let entry = self
            .vault
            .promo_overhangs
            .entry(promo.sku.clone())
            .or_insert_with(|| PromoOverhang {
                promo_id: promo.id.clone(),
                end_at_ms: promo.end_at_ms,
                discount_bps: promo.discount_bps,
            });
        if entry.promo_id == promo.id {
            entry.end_at_ms = entry.end_at_ms.min(promo.end_at_ms);
            entry.discount_bps = entry.discount_bps.max(promo.discount_bps);
        } else if promo.end_at_ms > entry.end_at_ms
            || (promo.end_at_ms == entry.end_at_ms && promo.discount_bps >= entry.discount_bps)
        {
            entry.promo_id.clone_from(&promo.id);
            entry.end_at_ms = promo.end_at_ms;
            entry.discount_bps = promo.discount_bps;
        }
    }

    /// Marks a promo as early-exhausted so its cooling window starts now.
    pub(super) fn record_promo_exhausted_overhang(&mut self, promo_id: &str, now_ms: i64) {
        let Some(promo) = self
            .vault
            .promos
            .iter()
            .find(|promo| promo.id == promo_id)
            .cloned()
        else {
            return;
        };
        let cooling_start = now_ms.min(promo.end_at_ms);
        let entry = self
            .vault
            .promo_overhangs
            .entry(promo.sku.clone())
            .or_insert_with(|| PromoOverhang {
                promo_id: promo.id.clone(),
                end_at_ms: cooling_start,
                discount_bps: promo.discount_bps,
            });
        if entry.promo_id == promo.id {
            entry.end_at_ms = entry.end_at_ms.min(cooling_start);
            entry.discount_bps = entry.discount_bps.max(promo.discount_bps);
        } else if cooling_start >= entry.end_at_ms {
            entry.promo_id.clone_from(&promo.id);
            entry.end_at_ms = cooling_start;
            entry.discount_bps = promo.discount_bps;
        }
    }

    /// Deterministic tick maintenance for promo cooling: records any promo
    /// history not yet in the persisted map (legacy snapshots/exhaustion) and
    /// prunes entries whose cooling window has fully elapsed.
    pub fn sync_promo_overhangs_tick(&mut self, now_ms: i64) {
        let promos = self.vault.promos.clone();
        for promo in promos {
            if promo.remaining() == 0 && now_ms >= promo.start_at_ms && now_ms < promo.end_at_ms {
                // Clamp the record's effective end so the history fallback
                // cannot restart cooling at the original end timestamp once
                // the map entry has been pruned.
                if let Some(stored) = self
                    .vault
                    .promos
                    .iter_mut()
                    .find(|stored| stored.id == promo.id)
                {
                    stored.end_at_ms = stored.end_at_ms.min(now_ms);
                }
                self.record_promo_exhausted_overhang(&promo.id, now_ms);
            } else {
                self.record_promo_overhang(&promo);
            }
        }
        let window = i64::try_from(self.rules.promos.promo_overhang_ms).unwrap_or(0);
        if window > 0 {
            self.vault
                .promo_overhangs
                .retain(|_, overhang| now_ms < overhang.end_at_ms.saturating_add(window));
        }
    }

    /// Returns the post-promo cooling `(end_at_ms, discount_bps)` for a SKU
    /// when its cooling window is active at `now_ms`.
    pub(super) fn promo_overhang_for_sku(&self, sku: &str, now_ms: i64) -> Option<(i64, u64)> {
        let window = i64::try_from(self.rules.promos.promo_overhang_ms).unwrap_or(0);
        if window <= 0 {
            return None;
        }
        let in_window =
            |end_at_ms: i64| now_ms >= end_at_ms && now_ms < end_at_ms.saturating_add(window);
        // The persisted map is authoritative (including early exhaustion).
        // Promo history is only a legacy fallback for snapshots that predate
        // the map; otherwise an exhausted promo's original end timestamp would
        // re-trigger cooling after the real window already elapsed.
        if let Some(overhang) = self.vault.promo_overhangs.get(sku) {
            return in_window(overhang.end_at_ms)
                .then_some((overhang.end_at_ms, overhang.discount_bps));
        }
        self.vault
            .promos
            .iter()
            .filter(|promo| promo.sku == sku && promo.remaining() > 0 && in_window(promo.end_at_ms))
            .max_by(|a, b| {
                a.end_at_ms
                    .cmp(&b.end_at_ms)
                    .then_with(|| a.discount_bps.cmp(&b.discount_bps))
            })
            .map(|promo| (promo.end_at_ms, promo.discount_bps))
    }
}
