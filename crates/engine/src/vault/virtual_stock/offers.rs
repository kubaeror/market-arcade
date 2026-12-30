use std::collections::BTreeSet;

use domain::enums::TradePlatform;

use crate::inventory::ItemInstance;
use crate::items::provenance::InstanceProvenance;
use crate::vault::floats::draw_unique_float_attributes;
use crate::vault::state::HOUSE_RETAIL_ACTOR;
use crate::vault::supply::{effective_base_units, fallback_effective_units};
use crate::vault::unique::sku_is_floatless_unique;
use crate::world::World;

use super::baseline::{VIRTUAL_INSTANCE_PREFIX, fallback_stock_range, range_pick, virtual_rng};
use super::effective::effective_reference_price_cents;

/// Records one sold virtual slot once in ascending u32 order.
pub(super) fn insert_sold_slot(slots: &mut Vec<u32>, slot: u32) {
    if !slots.contains(&slot) {
        slots.push(slot);
        slots.sort_unstable();
    }
}

/// Deterministic stable id for virtual unique offer `slot` of `sku`.
#[must_use]
pub fn virtual_instance_id(sku: &str, slot: u32) -> String {
    format!("{VIRTUAL_INSTANCE_PREFIX}{slot}_{sku}")
}

/// Parses a virtual unique offer id back into `(sku, slot)`.
#[must_use]
pub fn parse_virtual_instance_id(id: &str) -> Option<(&str, u32)> {
    let rest = id.strip_prefix(VIRTUAL_INSTANCE_PREFIX)?;
    let (slot_raw, sku) = rest.split_once('_')?;
    if sku.is_empty() || slot_raw.is_empty() {
        return None;
    }
    if !slot_raw.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    let slot = slot_raw.parse::<u32>().ok()?;
    Some((sku, slot))
}

#[allow(clippy::too_many_arguments)]
fn construct_offer(
    world: &World,
    sku: &str,
    slot: u32,
    float_micro: i64,
    pattern_seed: u32,
    wear: Option<String>,
    edition: Option<String>,
    cost_cents: i64,
) -> ItemInstance {
    let (tier, label) = world.catalog.sku(sku).map_or((None, None), |meta| {
        crate::vault::unique::unique_pattern_attributes(&world.catalog, meta, sku, pattern_seed)
    });
    ItemInstance {
        id: virtual_instance_id(sku, slot),
        sku: sku.to_string(),
        owner_id: HOUSE_RETAIL_ACTOR.to_string(),
        float_micro,
        wear,
        edition,
        pattern_seed: Some(pattern_seed),
        acquired_at_ms: world.created_at_ms,
        unlock_at_ms: None,
        lock_kind: None,
        lock_scope: domain::enums::LockScope::Both,
        cost_basis_cents: cost_cents,
        source: "vault_initial".to_string(),
        origin_source: "vault_initial".to_string(),
        escrow_order_id: None,
        collateral_id: None,
        pattern_label: label,
        pattern_tier: tier,
        stickers: Vec::new(),
        locker_id: None,
        provenance: InstanceProvenance::default(),
        promo_purchase: false,
    }
}

/// Generates the deterministic virtual unique pool for a non-stackable SKU.
/// Each slot has concrete float/wear/edition/pattern attributes derived from
/// the same RNG sequence as the curated seeder.
#[must_use]
pub fn virtual_offer_pool(world: &World, sku: &str) -> Vec<ItemInstance> {
    virtual_offer_pool_inner(world, sku, None)
}

/// Generates at least `count` deterministic unique offers for a non-stackable
/// SKU slot sequence `0..` using the same per-slot RNG sequence as
/// [`virtual_offer_pool`] (extra slots support lazy materialization past
/// burned tombstones without a 255-slot cap).
#[must_use]
pub fn virtual_offer_pool_with_count(world: &World, sku: &str, count: u64) -> Vec<ItemInstance> {
    virtual_offer_pool_inner(world, sku, Some(count))
}

fn virtual_offer_pool_inner(
    world: &World,
    sku: &str,
    requested_count: Option<u64>,
) -> Vec<ItemInstance> {
    if !world.is_sku_retail_sellable(sku) {
        return Vec::new();
    }
    let Some(meta) = world.catalog.sku(sku) else {
        return Vec::new();
    };
    if meta.stackable {
        return Vec::new();
    }
    let supply_tier = world.vault_supply_tier(sku);
    let rarity_tier = world.catalog.sku_rarity_tier(meta);
    let price_cents = effective_reference_price_cents(&world.market, sku, meta);
    let mut rng = virtual_rng(world.seed, sku);
    let baseline_count = if let Some(tier) = supply_tier {
        effective_base_units(tier, false, &meta.category, price_cents, rarity_tier)
    } else {
        let (low, high) = fallback_stock_range(&world.rules.vault, false, &meta.category);
        let raw = range_pick(low, high, &mut rng).max(1);
        fallback_effective_units(raw, false, &meta.category, price_cents, rarity_tier)
    };
    let count = requested_count.unwrap_or(baseline_count);
    let cost = meta.seed_price_cents.max(1);
    let take = usize::try_from(count.min(u64::from(u32::MAX))).unwrap_or(usize::MAX);
    let mut offers = Vec::with_capacity(take);
    if sku_is_floatless_unique(meta) {
        // Floatless uniques have no float/pattern attributes: build count
        // identical offers directly instead of the colliding dedupe loop.
        for index in 0..take {
            let slot = u32::try_from(index).unwrap_or(u32::MAX);
            let mut offer = construct_offer(
                world,
                sku,
                slot,
                0,
                0,
                meta.wear.clone(),
                meta.edition.clone(),
                cost,
            );
            offer.pattern_seed = Some(0);
            offer.pattern_tier = None;
            offer.pattern_label = None;
            offers.push(offer);
        }
        return offers;
    }
    let mut seen_attrs: BTreeSet<(i64, u32)> = BTreeSet::new();
    for index in 0..take {
        let (float_micro, pattern_seed) = draw_unique_float_attributes(
            &mut rng,
            meta.min_float_micro,
            meta.max_float_micro,
            meta.wear.as_deref(),
            |float, seed| seen_attrs.contains(&(float, seed)),
        );
        seen_attrs.insert((float_micro, pattern_seed));
        let slot = u32::try_from(index).unwrap_or(u32::MAX);
        offers.push(construct_offer(
            world,
            sku,
            slot,
            float_micro,
            pattern_seed,
            meta.wear.clone(),
            meta.edition.clone(),
            cost,
        ));
    }
    offers
}

impl World {
    /// Sold virtual unique slot indices recorded for a SKU (sparse, only for
    /// touched SKUs in virtual mode).
    #[must_use]
    pub fn vault_virtual_sold_slots(&self, sku: &str) -> BTreeSet<u32> {
        match self.vault.skus.get(sku) {
            Some(state) => state.virtual_sold_slots.iter().copied().collect(),
            None => BTreeSet::new(),
        }
    }

    fn vault_offer_instance(&self, sku: &str, slot: u32) -> Option<ItemInstance> {
        if self.vault_virtual_sold_slots(sku).contains(&slot) {
            return None;
        }
        let concrete = self.vault_concrete_house_qty(sku);
        let virtual_available = self.vault_stock_units(sku).saturating_sub(concrete);
        let target_id = virtual_instance_id(sku, slot);
        let sold = self.vault_virtual_sold_slots(sku);
        virtual_offer_pool(self, sku)
            .into_iter()
            .filter(|offer| {
                parse_virtual_instance_id(&offer.id).is_some_and(|(_, offer_slot)| {
                    !sold.contains(&offer_slot)
                        && !self.inventory.instances.contains_key(&offer.id)
                        && !self.supply_ledger.contains_unique_instance(&offer.id)
                })
            })
            .take(usize::try_from(virtual_available).unwrap_or(usize::MAX))
            .find(|offer| offer.id == target_id)
    }

    /// Resolves either a concrete house offer instance or an available virtual
    /// unique offer by id. Concrete inventory and registered unique ids are
    /// authoritative; only untouched lazy baseline SKUs synthesize read-only
    /// preview offers.
    #[must_use]
    pub fn vault_lookup_offer_instance(&self, instance_id: &str) -> Option<ItemInstance> {
        if let Some(instance) = self.inventory.instances.get(instance_id) {
            return Some(instance.clone());
        }
        let (sku, slot) = parse_virtual_instance_id(instance_id)?;
        if !self.vault_virtual_stock_enabled()
            || instance_id != virtual_instance_id(sku, slot)
            || self.supply_ledger.contains_unique_instance(instance_id)
        {
            return None;
        }
        self.vault_offer_instance(sku, slot)
    }

    /// Lists currently available house retail unique offers for a SKU at the
    /// stored world time: concrete owned instances plus unsold deterministic
    /// lazy baseline offers for untouched SKUs.
    #[must_use]
    pub fn vault_available_offer_instances(&self, sku: &str) -> Vec<ItemInstance> {
        self.vault_available_offer_instances_at(sku, self.world_time_ms)
    }

    /// Lists currently available house retail unique offers for a SKU
    /// evaluated at an explicit time: concrete owned instances unlocked and
    /// unescrowed at `now_ms`, plus unsold deterministic lazy baseline offers
    /// that have not been materialized into inventory or the unique registry.
    #[must_use]
    pub fn vault_available_offer_instances_at(&self, sku: &str, now_ms: i64) -> Vec<ItemInstance> {
        let mut out: Vec<ItemInstance> = Vec::new();
        self.visit_house_instances_for_sku(sku, |instance| {
            if !instance.is_locked_for(now_ms, TradePlatform::NonMarket) && !instance.is_escrowed()
            {
                out.push(instance.clone());
            }
        });
        if self.vault_virtual_stock_enabled() {
            let sold = self.vault_virtual_sold_slots(sku);
            let concrete = self.vault_concrete_house_qty(sku);
            let virtual_available = self.vault_stock_units(sku).saturating_sub(concrete);
            out.extend(
                virtual_offer_pool(self, sku)
                    .into_iter()
                    .filter(|offer| {
                        parse_virtual_instance_id(&offer.id).is_some_and(|(_, slot)| {
                            !sold.contains(&slot)
                                && !self.inventory.instances.contains_key(&offer.id)
                                && !self.supply_ledger.contains_unique_instance(&offer.id)
                        })
                    })
                    .take(usize::try_from(virtual_available).unwrap_or(usize::MAX)),
            );
        }
        out.sort_by(|a, b| a.id.cmp(&b.id));
        out
    }
}
