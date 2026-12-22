//! MIB event hooks that apply bounded popularity deltas.

use crate::mib::MibSignal;

use super::state::{MAX_POPULARITY_BPS, MIN_POPULARITY_BPS};

impl crate::world::World {
    /// Bounded negative meta pressure for newly minted/returned supply.
    /// Positive `SupplyChange` signals dilute theme demand; armory redemptions
    /// are weighted more strongly because they inject reward supply directly.
    fn supply_meta_pressure(delta_qty: i64, source: &str) -> i64 {
        if delta_qty <= 0 {
            return 0;
        }
        let qty = u64::try_from(delta_qty).unwrap_or(u64::MAX);
        let armory = source.starts_with("armory");
        let per_unit = if armory { 350 } else { 80 };
        let cap = if armory { 2_000 } else { 600 };
        let pressure = i64::try_from(qty.min(20))
            .unwrap_or(0)
            .saturating_mul(per_unit)
            .clamp(per_unit, cap);
        -pressure
    }

    fn is_meta_key(&self, key: &str) -> bool {
        if key.starts_with("category:")
            || key.starts_with("collection:")
            || key.starts_with("family:")
            || key.starts_with("weapon:")
        {
            return true;
        }
        self.catalog.skus.values().any(|meta| meta.category == key)
            || self.catalog.bases.contains_key(key)
            || self
                .catalog
                .skus
                .values()
                .any(|meta| meta.collection.as_deref() == Some(key))
    }

    fn bump_sku_and_family(&mut self, sku: &str, delta: i64) {
        let Some(meta_sku) = self.catalog.sku(sku).cloned() else {
            return;
        };
        let clamp_add = |current: i64| {
            current
                .saturating_add(delta)
                .clamp(MIN_POPULARITY_BPS, MAX_POPULARITY_BPS)
        };
        let meta = &mut self.vault.meta;
        if let Some(value) = meta.category_bps.get_mut(&meta_sku.category) {
            *value = clamp_add(*value);
        }
        if let Some(collection) = &meta_sku.collection
            && let Some(value) = meta.collection_bps.get_mut(collection)
        {
            *value = clamp_add(*value);
        }
        if let Some(value) = meta.family_bps.get_mut(&meta_sku.base_id) {
            *value = clamp_add(*value);
        }
        let weapon_key = self
            .catalog
            .base(&meta_sku.base_id)
            .and_then(|b| b.weapon.clone());
        if let Some(weapon) = weapon_key
            && let Some(value) = self.vault.meta.weapon_bps.get_mut(&weapon)
        {
            *value = clamp_add(*value);
        }
    }

    /// Applies event-driven meta deltas from buffered MIB signals without
    /// draining the buffer (the Market tick collector drains right after).
    pub fn apply_vault_meta_events(&mut self) -> usize {
        let signals: Vec<MibSignal> = self.mib.pending.clone();
        let mut applied = 0usize;
        for signal in signals {
            match signal {
                MibSignal::AttentionSignal {
                    sku: Some(sku),
                    score_bps,
                    ..
                } => {
                    let delta = (score_bps / 50).clamp(-1_000, 1_000);
                    if delta != 0 && self.catalog.sku(&sku).is_some() {
                        self.bump_sku_and_family(&sku, delta);
                        applied += 1;
                    }
                }
                MibSignal::DemandSignal {
                    sku: Some(target),
                    strength_bps,
                    qty,
                    source,
                    ..
                } => {
                    if source.contains("vault_intake_") {
                        continue;
                    }
                    let base = (strength_bps / 25).clamp(-800, 800);
                    let sign = if strength_bps >= 0 { 1 } else { -1 };
                    let qty_bonus = i64::try_from(qty.min(500))
                        .unwrap_or(0)
                        .saturating_mul(4)
                        .saturating_mul(sign);
                    let delta = base.saturating_add(qty_bonus).clamp(-1_000, 1_000);
                    if delta == 0 {
                        continue;
                    }
                    if self.catalog.sku(&target).is_some() {
                        self.bump_sku_and_family(&target, delta / 2);
                        applied += 1;
                    } else if self.is_meta_key(&target) {
                        self.bump_vault_popularity(&target, delta);
                        applied += 1;
                    }
                }
                MibSignal::SupplyChange {
                    sku,
                    delta_qty,
                    source,
                    ..
                } if delta_qty > 0 => {
                    let pressure = Self::supply_meta_pressure(delta_qty, &source);
                    if pressure != 0 && self.catalog.sku(&sku).is_some() {
                        self.bump_sku_and_family(&sku, pressure);
                        applied += 1;
                    }
                }
                _ => {}
            }
        }
        applied
    }
}
