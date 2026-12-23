//! Virtual/lazy VAULT730 stock for large catalogs.
//!
//! Full-catalog worlds must not materialize per-SKU house instances/stacks or
//! per-SKU vault state maps upfront. Instead deterministic virtual stock is
//! derived on demand from `(world.seed, sku)` using the same ranges as the
//! curated eager seeder; only SKUs whose ownership or intake state changes
//! receive sparse persisted entries, and concrete inventory is minted
//! atomically when ownership actually changes.

use std::collections::{BTreeMap, BTreeSet};

use domain::content::config::VaultConfig;
use domain::enums::LockKind;
use domain::rng::StreamRng;

use crate::error::WorldError;
use crate::inventory::{ItemInstance, StackTake};
use crate::items::provenance::InstanceProvenance;
use crate::util::fnv1a;
use crate::vault::pricing::{pattern_for, wear_band};
use crate::vault::state::{HOUSE_RETAIL_ACTOR, IntakeState, SkuVaultState};
use crate::world::World;

/// Cascades to virtual stock when the loaded catalog has at least this many
/// SKUs. The curated catalog (4,108 SKUs) stays on the eager concrete path;
/// the full catalog (38,346 SKUs) uses virtual stock.
pub const VIRTUAL_STOCK_SKU_THRESHOLD: usize = 6_000;

/// Prefix of deterministic virtual unique offer ids (`vinst_<slot>_<sku>`).
pub const VIRTUAL_INSTANCE_PREFIX: &str = "vinst_";

fn range_pick(low: u64, high: u64, rng: &mut StreamRng) -> u64 {
    let lo = low.min(high);
    let hi = high.max(low);
    let span = hi.saturating_sub(lo).saturating_add(1);
    lo.saturating_add(rng.below(span))
}

fn initial_ranges(rules: &VaultConfig) -> ((u64, u64), (u64, u64)) {
    let initial = &rules.intake.initial;
    let unique = (
        initial
            .unique_skin_stock_range
            .first()
            .copied()
            .unwrap_or(1),
        initial.unique_skin_stock_range.get(1).copied().unwrap_or(6),
    );
    let stack = (
        initial.stackable_stock_range.first().copied().unwrap_or(10),
        initial.stackable_stock_range.get(1).copied().unwrap_or(60),
    );
    (unique, stack)
}

fn virtual_rng(seed: u64, sku: &str) -> StreamRng {
    StreamRng::derive(seed, "vault_seed", fnv1a(sku.as_bytes()))
}

/// Deterministic baseline stock for one SKU in virtual mode.
#[must_use]
pub fn virtual_base_stock(seed: u64, rules: &VaultConfig, sku: &str, stackable: bool) -> u64 {
    let (unique_range, stack_range) = initial_ranges(rules);
    let mut rng = virtual_rng(seed, sku);
    if stackable {
        range_pick(stack_range.0, stack_range.1, &mut rng).max(1)
    } else {
        range_pick(unique_range.0, unique_range.1, &mut rng).max(1)
    }
}

/// Deterministic target stock `S*` in micro-units for a catalog tier.
#[must_use]
pub(crate) fn target_units_micro_for_tier(rules: &VaultConfig, tier: &str) -> i64 {
    let base_units = rules
        .intake
        .base_target_units
        .get(tier)
        .copied()
        .unwrap_or(6)
        .max(1);
    i64::try_from(base_units)
        .unwrap_or(6)
        .saturating_mul(1_000_000)
}

/// Deterministic derived intake state for an untouched virtual SKU.
#[must_use]
pub(crate) fn derived_intake_state(rules: &VaultConfig, tier: &str, stock: u64) -> IntakeState {
    let target_micro = target_units_micro_for_tier(rules, tier);
    let k_soft = i64::try_from(rules.intake.k_soft_bps).unwrap_or(13_000);
    let k_hard = i64::try_from(rules.intake.k_hard_bps).unwrap_or(20_000);
    let soft = u64::try_from(
        (crate::valuation::mul_div_sat(target_micro, k_soft, 10_000) / 1_000_000).max(1),
    )
    .unwrap_or(1);
    let hard = u64::try_from(
        (crate::valuation::mul_div_sat(target_micro, k_hard, 10_000) / 1_000_000).max(1),
    )
    .unwrap_or(1);
    if stock >= hard {
        IntakeState::Full
    } else if stock >= soft {
        IntakeState::Limited
    } else {
        IntakeState::Open
    }
}

/// Deterministic stable id for virtual unique offer `slot` of `sku`.
#[must_use]
pub fn virtual_instance_id(sku: &str, slot: u8) -> String {
    format!("{VIRTUAL_INSTANCE_PREFIX}{slot}_{sku}")
}

/// Parses a virtual unique offer id back into `(sku, slot)`.
#[must_use]
pub fn parse_virtual_instance_id(id: &str) -> Option<(&str, u8)> {
    let rest = id.strip_prefix(VIRTUAL_INSTANCE_PREFIX)?;
    let (slot_raw, sku) = rest.split_once('_')?;
    if sku.is_empty() {
        return None;
    }
    let slot = slot_raw.parse::<u8>().ok()?;
    Some((sku, slot))
}

#[allow(clippy::too_many_arguments)]
fn construct_offer(
    world: &World,
    sku: &str,
    slot: u8,
    float_micro: i64,
    pattern_seed: u32,
    wear: Option<String>,
    edition: Option<String>,
    cost_cents: i64,
) -> ItemInstance {
    let (tier, label) = pattern_for(world, sku, pattern_seed);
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
    let Some(meta) = world.catalog.sku(sku) else {
        return Vec::new();
    };
    if meta.stackable {
        return Vec::new();
    }
    let (unique_range, _) = initial_ranges(&world.rules.vault);
    let mut rng = virtual_rng(world.seed, sku);
    let count = range_pick(unique_range.0, unique_range.1, &mut rng).max(1);
    let meta_min = meta.min_float_micro.unwrap_or(0).clamp(0, 1_000_000);
    let meta_max = meta
        .max_float_micro
        .unwrap_or(1_000_000)
        .clamp(0, 1_000_000);
    let (band_min, band_max) = wear_band(meta.wear.as_deref());
    let lo = meta_min.max(band_min).min(1_000_000);
    let hi = meta_max.min(band_max).max(lo);
    let cost = meta.seed_price_cents.max(1);
    let take = usize::try_from(count.min(255)).unwrap_or(255);
    let mut offers = Vec::with_capacity(take);
    for index in 0..take {
        let float_micro = rng.range_i64(lo, hi.saturating_add(1)).clamp(0, 1_000_000);
        let pattern_seed = rng.next_u32();
        let slot = u8::try_from(index).unwrap_or(0);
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
    /// Whether this world uses virtual/lazy VAULT730 supply.
    #[must_use]
    pub fn vault_virtual_stock_enabled(&self) -> bool {
        self.catalog.skus.len() >= VIRTUAL_STOCK_SKU_THRESHOLD
    }

    fn vault_derived_sku_state(&self, sku: &str) -> SkuVaultState {
        let tier = self
            .catalog
            .sku(sku)
            .map_or("low", |meta| meta.liquidity_tier.as_str());
        let target_micro = target_units_micro_for_tier(&self.rules.vault, tier);
        let stock = self.vault_stock_units(sku);
        let intake_state = derived_intake_state(&self.rules.vault, tier, stock);
        SkuVaultState {
            target_units_micro: target_micro,
            demand_bps: 10_000,
            intake_state,
            state_since_ms: self.created_at_ms,
            ..SkuVaultState::default()
        }
    }

    /// Effective per-SKU vault state without materializing an entry for
    /// untouched virtual SKUs.
    #[must_use]
    pub fn vault_effective_sku_state(&self, sku: &str) -> SkuVaultState {
        if let Some(state) = self.vault.skus.get(sku) {
            return state.clone();
        }
        if self.vault_virtual_stock_enabled() {
            self.vault_derived_sku_state(sku)
        } else {
            SkuVaultState::default()
        }
    }

    /// Effective per-SKU intake state without cloning full state.
    #[must_use]
    pub fn vault_effective_intake_state(&self, sku: &str) -> IntakeState {
        if let Some(state) = self.vault.skus.get(sku) {
            return state.intake_state;
        }
        if self.vault_virtual_stock_enabled() {
            let Some(meta) = self.catalog.sku(sku) else {
                return IntakeState::Open;
            };
            return derived_intake_state(
                &self.rules.vault,
                &meta.liquidity_tier,
                self.vault_stock_units(sku),
            );
        }
        IntakeState::Open
    }

    /// Ensures a stored per-SKU state entry exists and returns it. In virtual
    /// mode the first touch materializes the derived default.
    pub fn vault_ensure_sku_state(&mut self, sku: &str) -> &mut SkuVaultState {
        let derived = if self.vault.skus.contains_key(sku) {
            None
        } else if self.vault_virtual_stock_enabled() {
            Some(self.vault_derived_sku_state(sku))
        } else {
            Some(SkuVaultState::default())
        };
        self.vault
            .skus
            .entry(sku.to_string())
            .or_insert_with(|| derived.unwrap_or_default())
    }

    /// Sold virtual unique slot indices recorded for a SKU (sparse, only for
    /// touched SKUs in virtual mode).
    #[must_use]
    pub fn vault_virtual_sold_slots(&self, sku: &str) -> BTreeSet<u8> {
        self.vault
            .skus
            .get(sku)
            .map(|state| state.virtual_sold_slots.iter().copied().collect())
            .unwrap_or_default()
    }

    fn vault_offer_instance(&self, sku: &str, slot: u8) -> Option<ItemInstance> {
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
                parse_virtual_instance_id(&offer.id)
                    .is_some_and(|(_, offer_slot)| !sold.contains(&offer_slot))
            })
            .take(usize::try_from(virtual_available).unwrap_or(usize::MAX))
            .find(|offer| offer.id == target_id)
    }

    /// Resolves either a concrete house offer instance or an available virtual
    /// unique offer by id.
    #[must_use]
    pub fn vault_lookup_offer_instance(&self, instance_id: &str) -> Option<ItemInstance> {
        if let Some(instance) = self.inventory.instances.get(instance_id) {
            return Some(instance.clone());
        }
        let (sku, slot) = parse_virtual_instance_id(instance_id)?;
        if !self.vault_virtual_stock_enabled() || instance_id != virtual_instance_id(sku, slot) {
            return None;
        }
        self.vault_offer_instance(sku, slot)
    }

    /// Lists currently available house retail unique offers for a SKU:
    /// concrete owned instances plus unsold deterministic virtual offers.
    #[must_use]
    pub fn vault_available_offer_instances(&self, sku: &str) -> Vec<ItemInstance> {
        let now = self.world_time_ms;
        let mut out: Vec<ItemInstance> = self
            .inventory
            .instances
            .values()
            .filter(|instance| {
                instance.owner_id == HOUSE_RETAIL_ACTOR
                    && instance.sku == sku
                    && !instance.is_locked(now)
                    && !instance.is_escrowed()
            })
            .cloned()
            .collect();
        if self.vault_virtual_stock_enabled() {
            let sold = self.vault_virtual_sold_slots(sku);
            let concrete = self.vault_concrete_house_qty(sku);
            let virtual_available = self.vault_stock_units(sku).saturating_sub(concrete);
            out.extend(
                virtual_offer_pool(self, sku)
                    .into_iter()
                    .filter(|offer| {
                        parse_virtual_instance_id(&offer.id)
                            .is_some_and(|(_, slot)| !sold.contains(&slot))
                    })
                    .take(usize::try_from(virtual_available).unwrap_or(usize::MAX)),
            );
        }
        out.sort_by(|a, b| a.id.cmp(&b.id));
        out
    }

    /// Marks one virtual unique slot sold and decrements tracked stock.
    pub(crate) fn vault_sell_virtual_slot(&mut self, sku: &str, slot: u8) {
        let state = self.vault_ensure_sku_state(sku);
        if !state.virtual_sold_slots.contains(&slot) {
            state.virtual_sold_slots.push(slot);
            state.virtual_sold_slots.sort_unstable();
        }
        self.vault_adjust_stock(sku, -1);
    }

    /// Sum of concrete house-owned units per SKU (inventory actually owned by
    /// the Retail Book, excluding virtual baseline supply).
    #[must_use]
    pub fn vault_concrete_house_stock(&self) -> BTreeMap<String, u64> {
        let mut out = BTreeMap::new();
        for instance in self.inventory.instances.values() {
            if instance.owner_id == HOUSE_RETAIL_ACTOR {
                *out.entry(instance.sku.clone()).or_insert(0) += 1;
            }
        }
        for stack in self.inventory.stacks.values() {
            if stack.owner_id == HOUSE_RETAIL_ACTOR && stack.qty > 0 {
                *out.entry(stack.sku.clone()).or_insert(0) += stack.qty;
            }
        }
        out
    }

    /// Concrete house-owned quantity for one SKU.
    #[must_use]
    pub fn vault_concrete_house_qty(&self, sku: &str) -> u64 {
        let mut total = 0u64;
        for instance in self.inventory.instances.values() {
            if instance.owner_id == HOUSE_RETAIL_ACTOR && instance.sku == sku {
                total = total.saturating_add(1);
            }
        }
        for stack in self.inventory.stacks.values() {
            if stack.owner_id == HOUSE_RETAIL_ACTOR && stack.sku == sku && stack.qty > 0 {
                total = total.saturating_add(stack.qty);
            }
        }
        total
    }

    /// Plans a virtual-eligible stack sale from the house: consumes concrete
    /// house stacks first and returns the remaining quantity sourced from
    /// virtual baseline supply.
    ///
    /// # Errors
    ///
    /// Returns structured ownership/lock/insufficient errors for concrete
    /// stacks.
    pub(crate) fn vault_stack_supply_plan(
        &self,
        sku: &str,
        qty: u64,
    ) -> Result<(Vec<StackTake>, u64), WorldError> {
        let concrete_total = self.vault_concrete_house_qty(sku);
        let total_stock = self.vault_stock_units(sku);
        let virtual_remaining = total_stock.saturating_sub(concrete_total);
        let unlocked_concrete = self.available_units(HOUSE_RETAIL_ACTOR, sku, true);
        let take_concrete = qty.min(unlocked_concrete);
        let takes = if take_concrete > 0 {
            match self.plan_sell(HOUSE_RETAIL_ACTOR, sku, true, take_concrete, None)? {
                crate::inventory::SellPlan::Stacks(takes) => takes,
                crate::inventory::SellPlan::Instances(_) => Vec::new(),
            }
        } else {
            Vec::new()
        };
        let virtual_qty = qty.saturating_sub(take_concrete);
        if virtual_qty > virtual_remaining {
            return Err(WorldError::VaultOutOfStock {
                sku: sku.to_string(),
                requested: qty,
                available: total_stock,
            });
        }
        Ok((takes, virtual_qty))
    }

    /// Materializes a concrete buyer-owned unique instance from a virtual
    /// unique offer, preserving deterministic attributes and checkout metadata.
    ///
    /// # Errors
    ///
    /// Returns inventory validation errors for malformed parameters.
    #[allow(clippy::too_many_lines, clippy::too_many_arguments)]
    pub(crate) fn mint_virtual_purchase_instance(
        &mut self,
        buyer_id: &str,
        offer: &ItemInstance,
        price_cents: i64,
        unlock_at_ms: i64,
        promo_purchase: bool,
    ) -> Result<String, WorldError> {
        let id = self.mint_instance(
            buyer_id,
            &offer.sku,
            offer.float_micro,
            offer.wear.clone(),
            offer.edition.clone(),
            price_cents,
            "vault_initial",
            Some(unlock_at_ms),
            Some(LockKind::Purchase),
        )?;
        if let Some(instance) = self.inventory.instances.get_mut(&id) {
            instance.pattern_seed = offer.pattern_seed;
            instance.pattern_tier.clone_from(&offer.pattern_tier);
            instance.pattern_label.clone_from(&offer.pattern_label);
            instance.origin_source = "vault_initial".to_string();
            instance.source = "vault".to_string();
            instance.acquired_at_ms = self.world_time_ms;
            instance.promo_purchase = promo_purchase;
        }
        Ok(id)
    }

    /// Deterministic virtual baseline stock for `sku` if it exists.
    #[must_use]
    pub fn vault_virtual_base_stock_for(&self, sku: &str) -> Option<u64> {
        let meta = self.catalog.sku(sku)?;
        Some(virtual_base_stock(
            self.seed,
            &self.rules.vault,
            sku,
            meta.stackable,
        ))
    }
}
