//! Live meta: mean-reverting popularity per category/collection/family/weapon,
//! deterministic `demand_score(SKU)` tick updates, event hooks and clearance
//! candidate detection from overstock / days of supply.

use serde::{Deserialize, Serialize};

use crate::mib::MibSignal;
use crate::valuation::mul_div_sat;

/// Neutral popularity/demand baseline in bps (1.0x).
pub const NEUTRAL_BPS: i64 = 10_000;
/// Minimum popularity value.
pub const MIN_POPULARITY_BPS: i64 = 2_000;
/// Maximum popularity value.
pub const MAX_POPULARITY_BPS: i64 = 30_000;

/// Clearance promo candidate derived from overstock or flood days-of-supply.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClearanceCandidate {
    /// SKU id.
    pub sku: String,
    /// Category id.
    pub category: String,
    /// `overstock` or `flood`.
    pub reason: String,
    /// Estimated days of supply.
    pub days_of_supply: u64,
    /// Current retail stock units.
    pub stock_units: u64,
    /// Soft cap in units.
    pub soft_cap_units: u64,
    /// Suggested discount in bps.
    pub suggested_discount_bps: u64,
}

impl crate::world::World {
    /// Popularity key for a category.
    #[must_use]
    pub fn meta_category_key(category: &str) -> String {
        format!("category:{category}")
    }

    /// Popularity key for a collection.
    #[must_use]
    pub fn meta_collection_key(collection: &str) -> String {
        format!("collection:{collection}")
    }

    /// Popularity key for a base skin family.
    #[must_use]
    pub fn meta_family_key(base_id: &str) -> String {
        format!("family:{base_id}")
    }

    /// Popularity key for a weapon family.
    #[must_use]
    pub fn meta_weapon_key(weapon: &str) -> String {
        format!("weapon:{weapon}")
    }

    /// Popularity keys contributing to `demand_score(sku)`.
    #[must_use]
    pub fn vault_meta_keys_for_sku(&self, sku: &str) -> Vec<String> {
        let Some(meta) = self.catalog.sku(sku) else {
            return Vec::new();
        };
        let mut keys = vec![Self::meta_category_key(&meta.category)];
        if let Some(collection) = &meta.collection {
            keys.push(Self::meta_collection_key(collection));
        }
        keys.push(Self::meta_family_key(&meta.base_id));
        if let Some(base) = self.catalog.base(&meta.base_id)
            && let Some(weapon) = &base.weapon
        {
            keys.push(Self::meta_weapon_key(weapon));
        }
        keys
    }

    /// Initializes the meta popularity maps with neutral values for every
    /// category, collection, family and weapon in the catalog index.
    pub fn ensure_vault_meta_initialized(&mut self) {
        if self.vault.meta.seeded_catalog_skus == self.catalog.skus.len()
            && self.vault.meta.seeded_catalog_bases == self.catalog.bases.len()
        {
            return;
        }
        let meta = &mut self.vault.meta;
        let catalog = &self.catalog;
        for meta_sku in catalog.skus.values() {
            meta.category_bps
                .entry(meta_sku.category.clone())
                .or_insert(NEUTRAL_BPS);
            if let Some(collection) = &meta_sku.collection {
                meta.collection_bps
                    .entry(collection.clone())
                    .or_insert(NEUTRAL_BPS);
            }
            meta.family_bps
                .entry(meta_sku.base_id.clone())
                .or_insert(NEUTRAL_BPS);
        }
        for base in catalog.bases.values() {
            if let Some(weapon) = &base.weapon {
                meta.weapon_bps.entry(weapon.clone()).or_insert(NEUTRAL_BPS);
            }
        }
        meta.seeded_catalog_skus = catalog.skus.len();
        meta.seeded_catalog_bases = catalog.bases.len();
    }

    /// Popularity value in bps for a prefixed key (`category:…`,
    /// `collection:…`, `family:…`, `weapon:…`), or a raw id resolved lazily.
    #[must_use]
    pub fn vault_popularity_bps(&self, key: &str) -> i64 {
        let meta = &self.vault.meta;
        if let Some(id) = key.strip_prefix("category:") {
            return meta.category_bps.get(id).copied().unwrap_or(NEUTRAL_BPS);
        }
        if let Some(id) = key.strip_prefix("collection:") {
            return meta.collection_bps.get(id).copied().unwrap_or(NEUTRAL_BPS);
        }
        if let Some(id) = key.strip_prefix("family:") {
            return meta.family_bps.get(id).copied().unwrap_or(NEUTRAL_BPS);
        }
        if let Some(id) = key.strip_prefix("weapon:") {
            return meta.weapon_bps.get(id).copied().unwrap_or(NEUTRAL_BPS);
        }
        meta.category_bps
            .get(key)
            .or_else(|| meta.collection_bps.get(key))
            .or_else(|| meta.family_bps.get(key))
            .or_else(|| meta.weapon_bps.get(key))
            .copied()
            .unwrap_or(NEUTRAL_BPS)
    }

    /// Event hook: bumps a category/collection/family/weapon popularity key.
    /// Accepts either a bare id (`rifles`, `crate-…`) or a prefixed key.
    pub fn bump_vault_popularity(&mut self, key: &str, delta_bps: i64) -> i64 {
        let resolved = if key.contains(':') {
            key.to_string()
        } else if self.catalog.skus.values().any(|m| m.category == key) {
            Self::meta_category_key(key)
        } else if self.catalog.bases.contains_key(key) {
            Self::meta_family_key(key)
        } else if self
            .catalog
            .skus
            .values()
            .any(|m| m.collection.as_deref() == Some(key))
        {
            Self::meta_collection_key(key)
        } else {
            key.to_string()
        };
        let current = self.vault_popularity_bps(&resolved);
        let next = current
            .saturating_add(delta_bps)
            .clamp(MIN_POPULARITY_BPS, MAX_POPULARITY_BPS);
        let meta = &mut self.vault.meta;
        if let Some(id) = resolved.strip_prefix("category:") {
            meta.category_bps.insert(id.to_string(), next);
        } else if let Some(id) = resolved.strip_prefix("collection:") {
            meta.collection_bps.insert(id.to_string(), next);
        } else if let Some(id) = resolved.strip_prefix("family:") {
            meta.family_bps.insert(id.to_string(), next);
        } else if let Some(id) = resolved.strip_prefix("weapon:") {
            meta.weapon_bps.insert(id.to_string(), next);
        } else {
            meta.category_bps.insert(resolved, next);
        }
        next
    }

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

    /// Demand label for UI cards (`heating`, `steady`, `cooling`).
    #[must_use]
    pub fn demand_label(demand_bps: i64) -> &'static str {
        if demand_bps >= 11_000 {
            "heating"
        } else if demand_bps <= 9_000 {
            "cooling"
        } else {
            "steady"
        }
    }

    /// Deterministic meta tick: mean-reverts popularity, folds event hooks,
    /// updates every SKU's `demand_score` and smooths `S*`.
    #[allow(clippy::too_many_lines)]
    pub fn update_vault_meta_tick(&mut self, tick_index: u64) {
        self.ensure_vault_meta_initialized();
        self.apply_vault_meta_events();
        // Mean reversion across popularity maps (no allocation per SKU).
        for map in [
            &mut self.vault.meta.category_bps,
            &mut self.vault.meta.collection_bps,
            &mut self.vault.meta.family_bps,
            &mut self.vault.meta.weapon_bps,
        ] {
            for value in map.values_mut() {
                let diff = NEUTRAL_BPS - *value;
                if diff == 0 {
                    continue;
                }
                let mut step = diff / 256;
                if step == 0 {
                    step = diff.signum();
                }
                *value = value
                    .saturating_add(step)
                    .clamp(MIN_POPULARITY_BPS, MAX_POPULARITY_BPS);
            }
        }
        let now = self.world_time_ms;
        let cutoff = now.saturating_sub(crate::vault::intake::DAY_MS);
        let all_neutral = {
            let meta = &self.vault.meta;
            meta.category_bps
                .values()
                .all(|value| *value == NEUTRAL_BPS)
                && meta
                    .collection_bps
                    .values()
                    .all(|value| *value == NEUTRAL_BPS)
                && meta.family_bps.values().all(|value| *value == NEUTRAL_BPS)
                && meta.weapon_bps.values().all(|value| *value == NEUTRAL_BPS)
        };
        let configured = &self.rules.vault.intake.base_target_units;
        let base_high = configured.get("high").copied().unwrap_or(6).max(1);
        let base_medium = configured.get("medium").copied().unwrap_or(6).max(1);
        let base_low = configured.get("low").copied().unwrap_or(6).max(1);
        let catalog = &self.catalog;
        let market = &self.market;
        let vault = &mut self.vault;
        let meta = &vault.meta;
        let skus = &mut vault.skus;
        // All popularity components (category, collection, family, weapon)
        // are determined by the base item, so compute one composite per base
        // (~550) instead of four lookups per SKU (~4k).
        let composite_by_base: std::collections::HashMap<&str, i64> = if all_neutral {
            std::collections::HashMap::new()
        } else {
            let mut map = std::collections::HashMap::with_capacity(catalog.bases.len());
            for (base_id, base) in &catalog.bases {
                let mut sum = meta
                    .category_bps
                    .get(&base.category)
                    .copied()
                    .unwrap_or(NEUTRAL_BPS);
                let mut count = 1i64;
                if let Some(collection) = &base.collection {
                    sum = sum.saturating_add(
                        meta.collection_bps
                            .get(collection)
                            .copied()
                            .unwrap_or(NEUTRAL_BPS),
                    );
                    count += 1;
                }
                sum = sum
                    .saturating_add(meta.family_bps.get(base_id).copied().unwrap_or(NEUTRAL_BPS));
                count += 1;
                if let Some(weapon) = &base.weapon {
                    sum = sum.saturating_add(
                        meta.weapon_bps
                            .get(weapon.as_str())
                            .copied()
                            .unwrap_or(NEUTRAL_BPS),
                    );
                    count += 1;
                }
                map.insert(base_id.as_str(), sum / count.max(1));
            }
            map
        };
        let mut seed_iter = market.seeds.iter().peekable();
        let mut market_iter = market.skus.iter().peekable();
        let mut catalog_iter = catalog.skus.iter().peekable();
        for (sku, state) in skus.iter_mut() {
            while catalog_iter
                .peek()
                .is_some_and(|(key, _)| key.as_str() < sku.as_str())
            {
                catalog_iter.next();
            }
            let Some(meta_sku) = catalog_iter
                .peek()
                .filter(|(key, _)| key.as_str() == sku.as_str())
                .map(|(_, meta)| *meta)
            else {
                continue;
            };
            while seed_iter
                .peek()
                .is_some_and(|(key, _)| key.as_str() < sku.as_str())
            {
                seed_iter.next();
            }
            let seed_price = seed_iter
                .peek()
                .filter(|(key, _)| key.as_str() == sku.as_str())
                .map(|(_, seed)| seed.seed_price_cents.max(1));
            while market_iter
                .peek()
                .is_some_and(|(key, _)| key.as_str() < sku.as_str())
            {
                market_iter.next();
            }
            let market_state = market_iter
                .peek()
                .filter(|(key, _)| key.as_str() == sku.as_str())
                .map(|(_, state)| *state);
            let base_units = match meta_sku.liquidity_tier.as_str() {
                "high" => base_high,
                "medium" => base_medium,
                "low" => base_low,
                _ => 6,
            };
            let composite = if all_neutral {
                NEUTRAL_BPS
            } else if let Some(composite) =
                composite_by_base.get(meta_sku.base_id.as_str()).copied()
            {
                composite
            } else {
                let mut sum = meta
                    .category_bps
                    .get(&meta_sku.category)
                    .copied()
                    .unwrap_or(NEUTRAL_BPS);
                let mut count = 1i64;
                if let Some(collection) = &meta_sku.collection {
                    sum = sum.saturating_add(
                        meta.collection_bps
                            .get(collection)
                            .copied()
                            .unwrap_or(NEUTRAL_BPS),
                    );
                    count += 1;
                }
                sum = sum.saturating_add(
                    meta.family_bps
                        .get(&meta_sku.base_id)
                        .copied()
                        .unwrap_or(NEUTRAL_BPS),
                );
                count += 1;
                if let Some(weapon) = catalog
                    .base(&meta_sku.base_id)
                    .and_then(|base| base.weapon.as_ref())
                {
                    sum = sum.saturating_add(
                        meta.weapon_bps
                            .get(weapon.as_str())
                            .copied()
                            .unwrap_or(NEUTRAL_BPS),
                    );
                    count += 1;
                }
                sum / count.max(1)
            };
            let sold_24h: u64 = state
                .recent_sales
                .iter()
                .filter(|sample| sample.at_ms > cutoff)
                .map(|sample| sample.qty)
                .fold(0u64, u64::saturating_add);
            let current_demand = state.demand_bps;
            let target_units = (state.target_units_micro / 1_000_000).max(1);
            let (fvm, reference) = if let Some(sku_state) = market_state {
                (
                    sku_state.fvm_cents.max(1),
                    sku_state.reference_price_cents.max(1),
                )
            } else {
                let fvm = seed_price.unwrap_or(1);
                (fvm, fvm)
            };
            let velocity = mul_div_sat(
                i64::try_from(sold_24h.min(10_000))
                    .unwrap_or(0)
                    .saturating_mul(4_000),
                1,
                target_units,
            )
            .clamp(0, 4_000);
            let velocity_delta = if sold_24h == 0 {
                -500
            } else {
                velocity.saturating_sub(1_000)
            };
            let momentum = mul_div_sat(fvm.saturating_sub(reference), 10_000, reference.max(1))
                .clamp(-2_000, 2_000);
            let target_demand = composite
                .saturating_add(velocity_delta)
                .saturating_add(momentum)
                .clamp(4_000, 20_000);
            let diff = target_demand.saturating_sub(current_demand);
            let mut step = diff / 16;
            if step == 0 && diff != 0 {
                step = diff.signum();
            }
            let new_demand = current_demand.saturating_add(step).clamp(4_000, 20_000);
            state.demand_bps = new_demand;
            let desired_micro = mul_div_sat(
                i64::try_from(base_units)
                    .unwrap_or(6)
                    .saturating_mul(1_000_000),
                new_demand,
                10_000,
            )
            .max(1_000_000);
            let current = state.target_units_micro.max(1_000_000);
            let desired = desired_micro.max(1_000_000);
            let target_diff = desired.saturating_sub(current);
            let target_step = match target_diff.cmp(&0) {
                std::cmp::Ordering::Greater => (target_diff / 64).max(1),
                std::cmp::Ordering::Less => (target_diff / 64).min(-1),
                std::cmp::Ordering::Equal => 0,
            };
            state.target_units_micro = current.saturating_add(target_step).max(1_000_000);
        }
        self.vault.meta.last_tick_index = i64::try_from(tick_index).unwrap_or(i64::MAX);
    }

    /// Lists deterministic clearance promo candidates ordered by SKU id.
    #[must_use]
    pub fn vault_clearance_candidates(&self) -> Vec<ClearanceCandidate> {
        let mut candidates = Vec::new();
        let pins = &self.rules.vault.intake.initial;
        let discount = self.rules.promos.clearance_discount_bps;
        let now = self.world_time_ms;
        let active_skus: std::collections::BTreeSet<&str> = self
            .vault
            .promos
            .iter()
            .filter(|promo| promo.is_active(now))
            .map(|promo| promo.sku.as_str())
            .collect();
        let cutoff = now.saturating_sub(crate::vault::intake::DAY_MS);
        let k_soft = i64::try_from(self.rules.vault.intake.k_soft_bps).unwrap_or(13_000);
        let mut stock_iter = self.vault.stock_units.iter().peekable();
        let mut state_iter = self.vault.skus.iter().peekable();
        for (sku, meta) in &self.catalog.skus {
            while stock_iter
                .peek()
                .is_some_and(|(key, _)| key.as_str() < sku.as_str())
            {
                stock_iter.next();
            }
            let stock = stock_iter
                .peek()
                .filter(|(key, _)| key.as_str() == sku.as_str())
                .map_or(0, |(_, qty)| **qty);
            while state_iter
                .peek()
                .is_some_and(|(key, _)| key.as_str() < sku.as_str())
            {
                state_iter.next();
            }
            let state = state_iter
                .peek()
                .filter(|(key, _)| key.as_str() == sku.as_str())
                .map(|(_, state)| *state);
            if active_skus.contains(sku.as_str()) {
                continue;
            }
            let target_micro = state.map_or_else(
                || {
                    i64::try_from(
                        self.rules
                            .vault
                            .intake
                            .base_target_units
                            .get(&meta.liquidity_tier)
                            .copied()
                            .unwrap_or(6),
                    )
                    .unwrap_or(6)
                    .max(1)
                    .saturating_mul(1_000_000)
                },
                |state| state.target_units_micro.max(1_000_000),
            );
            let soft =
                u64::try_from((mul_div_sat(target_micro, k_soft, 10_000) / 1_000_000).max(1))
                    .unwrap_or(1);
            let sold: u64 = state.map_or(0, |state| {
                state
                    .recent_sales
                    .iter()
                    .filter(|sample| sample.at_ms > cutoff)
                    .map(|sample| sample.qty)
                    .fold(0u64, u64::saturating_add)
            });
            let days = if sold == 0 {
                crate::vault::intake::NO_SALES_DAYS_OF_SUPPLY
            } else {
                stock.checked_div(sold).unwrap_or(0).max(1)
            };
            let overstock = stock >= soft.max(1);
            let flood = days >= pins.clearance_candidate_days_of_supply;
            if !overstock && !flood {
                continue;
            }
            let reason = if overstock {
                "overstock".to_string()
            } else {
                "flood".to_string()
            };
            candidates.push(ClearanceCandidate {
                sku: sku.clone(),
                category: meta.category.clone(),
                reason,
                days_of_supply: days,
                stock_units: stock,
                soft_cap_units: soft,
                suggested_discount_bps: discount.max(self.rules.promos.min_discount_bps),
            });
        }
        candidates
    }
}
