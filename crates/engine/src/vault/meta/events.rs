//! MIB event hooks that apply bounded popularity deltas.

use std::collections::BTreeMap;

use crate::mib::MibSignal;

use super::state::{MAX_POPULARITY_BPS, MIN_POPULARITY_BPS};

/// Maximum total downward popularity delta a meta key takes from routine
/// (non-event) positive `SupplyChange` signals per tick. High-agent
/// populations mint routine supply (for example unboxing containers) every
/// tick; without this bound the additive per-signal pressure pins category
/// popularity at the floor and swamps boom demand ramps.
const ROUTINE_SUPPLY_META_TICK_CAP_BPS: i64 = 20;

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
        let per_unit = if armory { 160 } else { 80 };
        let cap = if armory { 1_200 } else { 600 };
        let pressure = i64::try_from(qty.min(20))
            .unwrap_or(0)
            .saturating_mul(per_unit)
            .clamp(per_unit, cap);
        -pressure
    }

    /// Event-driven supply sources keep their intended per-signal shock
    /// weight; routine supply is aggregated under a per-key tick cap.
    fn is_event_supply_source(source: &str) -> bool {
        source.starts_with("armory") || source == "boom_supply_wave"
    }

    fn is_meta_key(&self, key: &str) -> bool {
        if key.starts_with("category:")
            || key.starts_with("collection:")
            || key.starts_with("family:")
            || key.starts_with("weapon:")
        {
            return true;
        }
        self.catalog.category_skus.contains_key(key)
            || self.catalog.bases.contains_key(key)
            || self.catalog.collection_skus.contains_key(key)
    }

    fn bump_sku_and_family(&mut self, sku: &str, delta: i64) {
        let catalog = &self.catalog;
        let Some(meta_sku) = catalog.sku(sku) else {
            return;
        };
        let weapon_key = catalog
            .base(&meta_sku.base_id)
            .and_then(|base| base.weapon.as_deref());
        let clamp_add = |current: i64| {
            current
                .saturating_add(delta)
                .clamp(MIN_POPULARITY_BPS, MAX_POPULARITY_BPS)
        };
        let meta = &mut self.vault.meta;
        if let Some(value) = meta.category_bps.get_mut(&meta_sku.category) {
            *value = clamp_add(*value);
        }
        if let Some(collection) = meta_sku.collection.as_deref()
            && let Some(value) = meta.collection_bps.get_mut(collection)
        {
            *value = clamp_add(*value);
        }
        if let Some(value) = meta.family_bps.get_mut(&meta_sku.base_id) {
            *value = clamp_add(*value);
        }
        if let Some(weapon) = weapon_key
            && let Some(value) = meta.weapon_bps.get_mut(weapon)
        {
            *value = clamp_add(*value);
        }
    }

    /// Applies event-driven meta deltas from buffered MIB signals without
    /// draining the buffer (the Market tick collector drains right after).
    pub fn apply_vault_meta_events(&mut self) -> usize {
        // Move pending signals out without cloning; Vault reads them without
        // draining, so they are restored for the Market tick collector.
        let mut signals = std::mem::take(&mut self.mib.pending);
        let mut applied = 0usize;
        let mut routine_supply_by_sku: BTreeMap<&str, i64> = BTreeMap::new();
        for signal in &signals {
            match signal {
                MibSignal::AttentionSignal {
                    sku: Some(sku),
                    score_bps,
                    ..
                } => {
                    let delta = (*score_bps / 50).clamp(-1_000, 1_000);
                    if delta != 0 && self.catalog.sku(sku).is_some() {
                        self.bump_sku_and_family(sku, delta);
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
                    let base = (*strength_bps / 25).clamp(-800, 800);
                    let sign = if *strength_bps >= 0 { 1 } else { -1 };
                    let qty_bonus = i64::try_from((*qty).min(500))
                        .unwrap_or(0)
                        .saturating_mul(4)
                        .saturating_mul(sign);
                    let delta = base.saturating_add(qty_bonus).clamp(-1_000, 1_000);
                    if delta == 0 {
                        continue;
                    }
                    if self.catalog.sku(target).is_some() {
                        self.bump_sku_and_family(target, delta / 2);
                        applied += 1;
                    } else if self.is_meta_key(target) {
                        self.bump_vault_popularity(target, delta);
                        applied += 1;
                    }
                }
                MibSignal::SupplyChange {
                    sku,
                    delta_qty,
                    source,
                    ..
                } if *delta_qty > 0 => {
                    let pressure = Self::supply_meta_pressure(*delta_qty, source);
                    if pressure == 0 || self.catalog.sku(sku).is_none() {
                        continue;
                    }
                    if Self::is_event_supply_source(source) {
                        self.bump_sku_and_family(sku, pressure);
                    } else {
                        let entry = routine_supply_by_sku.entry(sku.as_str()).or_insert(0);
                        *entry = entry.saturating_add(pressure);
                    }
                    applied += 1;
                }
                _ => {}
            }
        }
        let mut routine_supply: BTreeMap<String, i64> = BTreeMap::new();
        for (sku, pressure) in routine_supply_by_sku {
            if pressure == 0 {
                continue;
            }
            self.vault_meta_keys_for_sku_visit(sku, |key| {
                let entry = routine_supply.entry(key.to_string()).or_insert(0);
                *entry = entry.saturating_add(pressure);
            });
        }
        let appended = std::mem::take(&mut self.mib.pending);
        signals.extend(appended);
        self.mib.pending = signals;
        for (key, pressure) in routine_supply {
            let bounded = pressure.max(-ROUTINE_SUPPLY_META_TICK_CAP_BPS);
            if bounded != 0 {
                self.bump_vault_popularity(&key, bounded);
            }
        }
        applied
    }
}
