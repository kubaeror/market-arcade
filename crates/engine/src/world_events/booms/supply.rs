//! Boom meta key scoping and hard-cap-aware supply wave injection.

use std::collections::BTreeSet;

use super::super::state::BoomRuntime;
use crate::mib::MibSignal;
use crate::util::fnv1a;
use crate::vault::floats::draw_unique_float_attributes_with_fallback;
use crate::vault::state::HOUSE_RETAIL_ACTOR;
use crate::world::World;

impl World {
    /// Meta popularity keys targeted by a boom. Collection-scoped booms only
    /// bump their collection/family keys (never global category or weapon keys
    /// that would leak demand to SKUs outside the collection).
    pub(super) fn boom_meta_keys(&self, boom: &BoomRuntime) -> Vec<String> {
        let collection_scoped = boom.target_mode == "collection" || !boom.collections.is_empty();
        let mut keys: BTreeSet<String> = BTreeSet::new();
        if collection_scoped {
            for collection in &boom.collections {
                keys.insert(Self::meta_collection_key(collection));
            }
            for sku in &boom.targets {
                if let Some(meta) = self.catalog.sku(sku) {
                    keys.insert(Self::meta_family_key(&meta.base_id));
                }
            }
            return keys.into_iter().collect();
        }
        for category in &boom.categories {
            keys.insert(Self::meta_category_key(category));
        }
        for collection in &boom.collections {
            keys.insert(Self::meta_collection_key(collection));
        }
        for sku in &boom.targets {
            for key in self.vault_meta_keys_for_sku(sku) {
                keys.insert(key);
            }
        }
        keys.into_iter().collect()
    }

    /// Injects the bounded supply wave while never breaching SKU hard caps,
    /// category unit/FVM caps or the house capital-share cap. Stays strictly
    /// below caps so the wave cannot itself trigger a new FULL intake state.
    #[allow(clippy::too_many_lines)]
    pub(super) fn inject_boom_supply_wave(&mut self, boom: &mut BoomRuntime, now_ms: i64) {
        let remaining = boom
            .supply_wave_qty
            .saturating_sub(boom.supply_injected_qty);
        if remaining == 0 || boom.targets.is_empty() {
            return;
        }
        let mut left = remaining;
        let mut injected_total = 0u64;
        let mut targets = boom.targets.clone();
        targets.sort();
        for (index, sku) in targets.iter().enumerate() {
            if left == 0 {
                break;
            }
            let Some(meta) = self.catalog.sku(sku).cloned() else {
                continue;
            };
            if !self.is_sku_tradable(sku) {
                continue;
            }
            if self.vault_finite_or_scarce_supply(sku) {
                // Tier-0 finite floors, scarce listing-depth tiers, price/rarity
                // capped one-unit SKUs and limited containers must never receive
                // event supply waves.
                continue;
            }
            let current_stock = self.vault_stock_units(sku);
            let hard_cap = self.vault_hard_cap_units(sku);
            let target_units =
                u64::try_from((self.vault_target_units_micro(sku) / 1_000_000).max(1)).unwrap_or(1);
            // Keep at least one unit of room below the hard cap AND never
            // inject above the pre-boom target stock: boom demand inflates
            // targets during the rise, and once demand mean-reverts a wave
            // sized to the inflated target could leave stock above the hard
            // cap (a new FULL state).
            let safe_target = boom
                .entry_target_units
                .get(sku)
                .copied()
                .unwrap_or(target_units)
                .min(target_units);
            let sku_room = hard_cap
                .saturating_sub(current_stock)
                .saturating_sub(1)
                .min(safe_target.saturating_sub(current_stock));
            if sku_room == 0 {
                continue;
            }
            let unit_value = self.sku_fvm_cents(sku).max(1);
            let category_room =
                self.vault_category_supply_headroom_units(&meta.category, unit_value);
            if category_room == 0 {
                continue;
            }
            let targets_left = u64::try_from(targets.len().saturating_sub(index))
                .unwrap_or(1)
                .max(1);
            let share = left
                .div_ceil(targets_left)
                .max(1)
                .min(left)
                .min(sku_room)
                .min(category_room);
            if share == 0 {
                continue;
            }
            let seed_price = meta.seed_price_cents.max(1);
            let mut injected = 0u64;
            if meta.stackable {
                let basis = seed_price.saturating_mul(i64::try_from(share).unwrap_or(i64::MAX));
                if self
                    .mint_stack(
                        HOUSE_RETAIL_ACTOR,
                        sku,
                        share,
                        basis,
                        "boom_supply_wave",
                        None,
                        None,
                    )
                    .is_ok()
                {
                    self.vault_adjust_stock(sku, i64::try_from(share).unwrap_or(0));
                    injected = share;
                }
            } else {
                let mut seen_attrs: BTreeSet<(i64, u32)> = self
                    .inventory
                    .instances
                    .values()
                    .filter(|instance| instance.sku == *sku)
                    .filter_map(|instance| {
                        instance
                            .pattern_seed
                            .map(|seed| (instance.float_micro, seed))
                    })
                    .collect();
                let mut rng = domain::rng::StreamRng::derive(
                    self.seed,
                    "boom_supply_wave",
                    fnv1a(format!("{}:{sku}", boom.id).as_bytes()),
                );
                let (float_micro, pattern_seed) = draw_unique_float_attributes_with_fallback(
                    &mut rng,
                    meta.min_float_micro,
                    meta.max_float_micro,
                    meta.wear.as_deref(),
                    // Legacy fallback for synthetic no-float SKUs missing
                    // from the catalog; known floatless SKUs normalize to
                    // (0, 0) below.
                    100_000,
                    100_000,
                    |float, seed| seen_attrs.contains(&(float, seed)),
                );
                let (float_micro, pattern_seed) = crate::vault::unique::normalize_unique_attributes(
                    &meta,
                    float_micro,
                    pattern_seed,
                );
                seen_attrs.insert((float_micro, pattern_seed));
                if let Ok(id) = self.mint_instance(
                    HOUSE_RETAIL_ACTOR,
                    sku,
                    float_micro,
                    meta.wear.clone(),
                    meta.edition.clone(),
                    seed_price,
                    "boom_supply_wave",
                    None,
                    None,
                ) {
                    let (tier, label) = crate::vault::unique::unique_pattern_attributes(
                        &self.catalog,
                        &meta,
                        sku,
                        pattern_seed,
                    );
                    self.apply_instance_attributes(&id, pattern_seed, tier, label);
                    self.vault_adjust_stock(sku, 1);
                    injected = 1;
                }
            }
            if injected > 0 {
                let _ = self.refresh_vault_intake_sku_and_category(sku, now_ms);
                self.emit_mib(MibSignal::SupplyChange {
                    sku: sku.clone(),
                    delta_qty: i64::try_from(injected).unwrap_or(0),
                    source: "boom_supply_wave".to_string(),
                    related_id: Some(boom.id.clone()),
                });
                left = left.saturating_sub(injected);
                injected_total = injected_total.saturating_add(injected);
            }
        }
        boom.supply_injected_qty = boom.supply_injected_qty.saturating_add(injected_total);
        if injected_total > 0
            && let Some(event) = self
                .world_events
                .events
                .iter_mut()
                .find(|event| event.id == boom.event_id)
        {
            event.effects.supply_injected_qty = event
                .effects
                .supply_injected_qty
                .saturating_add(injected_total);
        }
    }
}
