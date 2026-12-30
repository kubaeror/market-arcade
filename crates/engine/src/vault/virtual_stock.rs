//! Virtual/lazy VAULT730 stock for large catalogs.
//!
//! Full-catalog worlds must not materialize per-SKU house instances/stacks or
//! per-SKU vault state maps upfront. Instead deterministic virtual stock is
//! derived on demand from `(world.seed, sku)`: mapped `PriceBook` supply tiers
//! use fixed price/rarity-aware per-tier baselines (with category-aware sticker
//! stackable tiers and capped unmapped fallback ranges whose target is always
//! `max(1, effective + 1)`), limited containers use a deterministic single
//! finite unit, and other unmapped SKUs keep deterministic seed-derived
//! fallback ranges with the same caps applied. Curated worlds below the
//! virtual threshold stay on the eager concrete seeder. Only SKUs whose
//! ownership or intake state changes receive sparse persisted entries, and
//! concrete inventory is minted atomically when ownership actually changes.

use std::collections::{BTreeMap, BTreeSet};

use domain::content::config::VaultConfig;
use domain::enums::TradePlatform;
use domain::rng::StreamRng;

use crate::error::WorldError;
use crate::inventory::{ItemInstance, ItemStack, SellPlan, StackMintSpec, StackTake};
use crate::items::provenance::InstanceProvenance;
use crate::util::fnv1a;
use crate::vault::floats::draw_unique_float_attributes;
use crate::vault::state::{HOUSE_RETAIL_ACTOR, IntakeState, SkuVaultState};
use crate::vault::supply::{
    LIMITED_CONTAINER_STOCK_UNITS, STICKER_CATEGORY, STICKER_STACKABLE_FALLBACK_RANGE, SupplyTier,
    effective_base_units, effective_target_units, fallback_effective_units,
    is_finite_or_scarce_supply, is_finite_supply, is_limited_container_sku,
};
use crate::vault::unique::sku_is_floatless_unique;
use crate::world::World;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum VirtualStockOverride {
    Unchanged,
    Remove,
    Set(u64),
}

struct VirtualReconcilePlan {
    sku: String,
    stock_override: VirtualStockOverride,
    affected: bool,
    discontinued: bool,
    base_target_micro: i64,
    persist_sold_units: Option<u64>,
}

/// Cascades to virtual stock when the loaded catalog has at least this many
/// SKUs. Small curated fixtures stay on the eager concrete path; the full
/// catalog (38,330 SKUs) uses virtual stock.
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

/// Effective reference price in cents for `sku`: the applied `PriceBook` live
/// median stored in `market.seeds` when present, else the catalog heuristic.
#[must_use]
pub(crate) fn effective_reference_price_cents(
    market: &crate::market::MarketState,
    sku: &str,
    meta: &crate::catalog_index::SkuMeta,
) -> i64 {
    market.seeds.get(sku).map_or_else(
        || meta.seed_price_cents.max(1),
        |seed| seed.seed_price_cents.max(1),
    )
}

fn fallback_stock_range(rules: &VaultConfig, stackable: bool, category: &str) -> (u64, u64) {
    let (unique_range, stack_range) = initial_ranges(rules);
    if stackable {
        if category == STICKER_CATEGORY {
            STICKER_STACKABLE_FALLBACK_RANGE
        } else {
            stack_range
        }
    } else {
        unique_range
    }
}

/// Deterministic baseline stock for one SKU in virtual mode using the
/// existing seed-derived config ranges (unmapped/fallback path, uncapped;
/// callers with metadata must use [`virtual_base_stock_with_profile`]).
#[must_use]
pub fn virtual_base_stock(seed: u64, rules: &VaultConfig, sku: &str, stackable: bool) -> u64 {
    virtual_base_stock_with_tier_for_category(seed, rules, sku, stackable, "", None)
}

/// Deterministic baseline stock for one SKU in virtual mode with category-aware
/// sticker fallback ranges (uncapped; prefer [`virtual_base_stock_with_profile`]).
#[must_use]
pub fn virtual_base_stock_for_category(
    seed: u64,
    rules: &VaultConfig,
    sku: &str,
    stackable: bool,
    category: &str,
) -> u64 {
    virtual_base_stock_with_tier_for_category(seed, rules, sku, stackable, category, None)
}

/// Deterministic baseline stock for one SKU in virtual mode without
/// price/rarity metadata (uncapped; prefer [`virtual_base_stock_with_profile`]).
#[must_use]
pub fn virtual_base_stock_with_tier(
    seed: u64,
    rules: &VaultConfig,
    sku: &str,
    stackable: bool,
    tier: Option<SupplyTier>,
) -> u64 {
    virtual_base_stock_with_tier_for_category(seed, rules, sku, stackable, "", tier)
}

/// Deterministic baseline stock for one SKU in virtual mode using the shared
/// effective supply model with explicit price and rarity inputs.
///
/// Mapped `PriceBook` supply tiers use the price/rarity-capped per-tier
/// baseline; `None` uses the deterministic seed/config fallback range with the
/// same price/rarity caps applied. Limited containers bypass tier/fallback and
/// RNG with the deterministic single finite unit baseline.
#[allow(clippy::too_many_arguments)]
#[must_use]
pub fn virtual_base_stock_with_profile(
    seed: u64,
    rules: &VaultConfig,
    sku: &str,
    stackable: bool,
    category: &str,
    price_cents: i64,
    rarity_tier: i64,
    supply_tier: Option<SupplyTier>,
) -> u64 {
    if is_limited_container_sku(sku, stackable, category) {
        return LIMITED_CONTAINER_STOCK_UNITS;
    }
    if let Some(tier) = supply_tier {
        return effective_base_units(tier, stackable, category, price_cents, rarity_tier);
    }
    let (low, high) = fallback_stock_range(rules, stackable, category);
    let mut rng = virtual_rng(seed, sku);
    let raw = range_pick(low, high, &mut rng).max(1);
    fallback_effective_units(raw, stackable, category, price_cents, rarity_tier)
}

/// Deterministic baseline stock for one SKU in virtual mode with category-aware
/// fallback ranges but without price/rarity metadata (uncapped; prefer
/// [`virtual_base_stock_with_profile`]).
#[must_use]
pub fn virtual_base_stock_with_tier_for_category(
    seed: u64,
    rules: &VaultConfig,
    sku: &str,
    stackable: bool,
    category: &str,
    tier: Option<SupplyTier>,
) -> u64 {
    virtual_base_stock_with_profile(seed, rules, sku, stackable, category, 0, 0, tier)
}

/// Deterministic target stock `S*` units for one SKU: `max(1, effective + 1)`
/// for both mapped and unmapped/fallback paths.
#[allow(clippy::too_many_arguments)]
#[must_use]
pub(crate) fn target_units_for_sku(
    rules: &VaultConfig,
    seed: u64,
    sku: &str,
    stackable: bool,
    category: &str,
    price_cents: i64,
    rarity_tier: i64,
    supply_tier: Option<SupplyTier>,
) -> u64 {
    let baseline = virtual_base_stock_with_profile(
        seed,
        rules,
        sku,
        stackable,
        category,
        price_cents,
        rarity_tier,
        supply_tier,
    );
    effective_target_units(baseline)
}

/// Deterministic target stock `S*` in micro-units for one SKU.
#[allow(clippy::too_many_arguments)]
#[must_use]
pub(crate) fn target_units_micro_for_sku(
    rules: &VaultConfig,
    seed: u64,
    sku: &str,
    stackable: bool,
    category: &str,
    price_cents: i64,
    rarity_tier: i64,
    supply_tier: Option<SupplyTier>,
) -> i64 {
    let units = target_units_for_sku(
        rules,
        seed,
        sku,
        stackable,
        category,
        price_cents,
        rarity_tier,
        supply_tier,
    );
    i64::try_from(units)
        .unwrap_or(1)
        .max(1)
        .saturating_mul(1_000_000)
}

pub(crate) fn intake_state_for_target(
    rules: &VaultConfig,
    target_micro: i64,
    stock: u64,
) -> IntakeState {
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

/// Deterministic derived intake state for an untouched virtual SKU that may
/// carry an applied supply tier.
#[must_use]
#[allow(clippy::too_many_arguments)]
pub(crate) fn derived_intake_state_with_supply_tier(
    rules: &VaultConfig,
    seed: u64,
    sku: &str,
    stackable: bool,
    category: &str,
    price_cents: i64,
    rarity_tier: i64,
    supply_tier: Option<SupplyTier>,
    stock: u64,
) -> IntakeState {
    intake_state_for_target(
        rules,
        target_units_micro_for_sku(
            rules,
            seed,
            sku,
            stackable,
            category,
            price_cents,
            rarity_tier,
            supply_tier,
        ),
        stock,
    )
}

/// Records one sold virtual slot once in ascending u32 order.
fn insert_sold_slot(slots: &mut Vec<u32>, slot: u32) {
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
    /// Whether this world uses virtual/lazy VAULT730 supply.
    #[must_use]
    pub fn vault_virtual_stock_enabled(&self) -> bool {
        self.catalog.skus.len() >= VIRTUAL_STOCK_SKU_THRESHOLD
    }

    /// Applied `PriceBook` supply tier for `sku`, regardless of whether the
    /// current catalog uses virtual stock (metadata-only accessor).
    #[must_use]
    pub fn applied_supply_tier(&self, sku: &str) -> Option<SupplyTier> {
        self.market.supply_tiers.get(sku).copied()
    }

    /// Effective supply tier for virtual stock computation. Always `None` for
    /// curated (<6,000 SKU) worlds so curated supply behavior is unchanged.
    #[must_use]
    pub fn vault_supply_tier(&self, sku: &str) -> Option<SupplyTier> {
        if !self.vault_virtual_stock_enabled() {
            return None;
        }
        self.market.supply_tiers.get(sku).copied()
    }

    /// Whether `sku` is one of the catalog's limited/unmapped containers
    /// (finite single-unit supply, never restocked or promoted).
    #[must_use]
    pub fn vault_limited_supply(&self, sku: &str) -> bool {
        let Some(meta) = self.catalog.sku(sku) else {
            return false;
        };
        is_limited_container_sku(sku, meta.stackable, &meta.category)
    }

    /// Whether `sku` was permanently removed from Vault supply by a
    /// `case_discontinued` world event. Discontinued SKUs receive no new
    /// Vault stock (restock/events/campaigns/booms/promos/buyback) and are no
    /// longer sold from Vault retail; existing held copies stay tradable and
    /// openable.
    #[must_use]
    pub fn vault_discontinued_supply(&self, sku: &str) -> bool {
        self.world_events.discontinued_containers.contains(sku)
    }

    /// Whether supply for `sku` is finite: tier 0 (`Finite`), a limited
    /// container, a discontinued container, or an effective baseline of zero.
    /// Finite SKUs must not be restocked by campaigns/events or receive promo
    /// offers. Tier-0 metadata is only consulted in virtual mode (curated
    /// worlds keep their eager stock rules); limited-container and
    /// discontinued classification are metadata/event state.
    #[must_use]
    pub fn vault_finite_supply(&self, sku: &str) -> bool {
        if self.vault_limited_supply(sku) || self.vault_discontinued_supply(sku) {
            return true;
        }
        // Shared predicate includes the tier-0 zero baseline and any explicit
        // effective baseline of zero. Non-retail SKUs have no baseline and are
        // treated as unbounded here (they are rejected by promo/tradability
        // guards separately).
        let tier = self.vault_supply_tier(sku);
        let effective_base = self.vault_virtual_base_stock_for(sku).unwrap_or(u64::MAX);
        is_finite_supply(tier, effective_base, false)
    }

    /// Whether supply for `sku` is finite or scarce: finite supply, a
    /// `Scarce` tier, or an effective baseline of at most one unit (for
    /// example a price-capped `>= $1,000` item or a limited container).
    /// Curated worlds without persisted tier metadata and no limited SKUs
    /// always return `false` unless the SKU was discontinued by an event.
    #[must_use]
    pub fn vault_finite_or_scarce_supply(&self, sku: &str) -> bool {
        if self.vault_limited_supply(sku) || self.vault_discontinued_supply(sku) {
            return true;
        }
        if !self.vault_virtual_stock_enabled() {
            return false;
        }
        let tier = self.vault_supply_tier(sku);
        let base = self.vault_virtual_base_stock_for(sku).unwrap_or(u64::MAX);
        is_finite_or_scarce_supply(tier, base)
    }

    /// Whether `instance` is an unmaterialized-plan Vault house offer still in
    /// the Retail Book's lazy baseline allocation.
    #[must_use]
    pub(crate) fn vault_is_lazy_baseline_instance(&self, instance: &ItemInstance) -> bool {
        self.vault_virtual_stock_enabled()
            && instance.owner_id == HOUSE_RETAIL_ACTOR
            && instance.source == "vault_initial"
            && parse_virtual_instance_id(&instance.id).is_some()
    }

    /// Whether `stack` is part of the Retail Book's lazy baseline allocation.
    #[must_use]
    pub(crate) fn vault_is_lazy_baseline_stack(&self, stack: &crate::inventory::ItemStack) -> bool {
        self.vault_virtual_stock_enabled()
            && stack.owner_id == HOUSE_RETAIL_ACTOR
            && stack.source == "vault_initial"
    }

    /// Visits house-owned instances for `sku`. The transient `owner_index` is
    /// only a candidate-id locator: each hit is revalidated against canonical
    /// owner/SKU fields so stale direct mutations cannot leak into results; a
    /// missing index falls back to the full map scan with the same predicate.
    fn visit_house_instances_for_sku(&self, sku: &str, mut visit: impl FnMut(&ItemInstance)) {
        let matches = |instance: &ItemInstance| {
            instance.owner_id == HOUSE_RETAIL_ACTOR && instance.sku == sku
        };
        if let Some(ids) = self
            .inventory
            .indexed_instance_ids_for(HOUSE_RETAIL_ACTOR, sku)
        {
            for id in ids {
                if let Some(instance) = self.inventory.instances.get(id)
                    && matches(instance)
                {
                    visit(instance);
                }
            }
        } else {
            for instance in self.inventory.instances.values() {
                if matches(instance) {
                    visit(instance);
                }
            }
        }
    }

    /// Visits positive-quantity house-owned stacks for `sku` with the same
    /// indexed-hit revalidation and full-scan fallback contract as
    /// [`Self::visit_house_instances_for_sku`].
    fn visit_house_stacks_for_sku(&self, sku: &str, mut visit: impl FnMut(&ItemStack)) {
        let matches = |stack: &ItemStack| {
            stack.owner_id == HOUSE_RETAIL_ACTOR && stack.sku == sku && stack.qty > 0
        };
        if let Some(ids) = self
            .inventory
            .indexed_stack_ids_for(HOUSE_RETAIL_ACTOR, sku)
        {
            for id in ids {
                if let Some(stack) = self.inventory.stacks.get(id)
                    && matches(stack)
                {
                    visit(stack);
                }
            }
        } else {
            for stack in self.inventory.stacks.values() {
                if matches(stack) {
                    visit(stack);
                }
            }
        }
    }

    /// Total live house-owned units for one SKU (lazy baseline + concrete).
    #[must_use]
    pub(crate) fn vault_total_house_qty(&self, sku: &str) -> u64 {
        let mut total = 0u64;
        self.visit_house_instances_for_sku(sku, |_| {
            total = total.saturating_add(1);
        });
        self.visit_house_stacks_for_sku(sku, |stack| {
            total = total.saturating_add(stack.qty);
        });
        total
    }

    fn vault_derived_sku_state(&self, sku: &str) -> SkuVaultState {
        let target_micro = match self.catalog.sku(sku) {
            Some(meta) => target_units_micro_for_sku(
                &self.rules.vault,
                self.seed,
                sku,
                meta.stackable,
                &meta.category,
                effective_reference_price_cents(&self.market, sku, meta),
                self.catalog.sku_rarity_tier(meta),
                self.vault_supply_tier(sku),
            ),
            None => 6_000_000,
        };
        let stock = self.vault_stock_units(sku);
        let intake_state = intake_state_for_target(&self.rules.vault, target_micro, stock);
        SkuVaultState {
            target_units_micro: target_micro,
            demand_bps: 10_000,
            intake_state,
            state_since_ms: self.created_at_ms,
            ..SkuVaultState::default()
        }
    }

    /// Reconciles touched virtual SKUs and materialized intake state after a
    /// changed `PriceBook` supply-tier map is installed.
    ///
    /// Policy for SKUs whose effective baseline changed:
    /// - concrete house-owned stock (buybacks / event supply) is preserved;
    /// - unique virtual sold slot IDs are preserved (previously sold offers are
    ///   never re-issued), and virtual remaining supply becomes
    ///   `max(new_baseline - sold_slot_count, 0)`;
    /// - stackable virtual remaining becomes
    ///   `max(new_baseline - cumulative_sold_units, 0)`, where
    ///   `cumulative_sold_units` is the persisted
    ///   `SkuVaultState::virtual_sold_units` (derived once for legacy
    ///   snapshots and incremented by virtual stack checkouts, never
    ///   truncated by a smaller intermediate tier);
    /// - the persisted stock override is `concrete + virtual_remaining` (and
    ///   is dropped when it equals the new baseline).
    ///
    /// Every materialized `SkuVaultState` then gets its target recomputed for
    /// the new tier/fallback and its `intake_state` synchronized from the new
    /// target/stock using the normal transition helper (`state_since_ms` and
    /// MIB transition signals preserved). Existing demand, history and price
    /// observations are kept.
    #[allow(clippy::too_many_lines)]
    pub(crate) fn reconcile_virtual_supply_after_pricebook_apply(
        &mut self,
        old_supply_tiers: &BTreeMap<String, SupplyTier>,
        old_effective_references: &BTreeMap<String, i64>,
    ) -> Result<(), WorldError> {
        if !self.vault_virtual_stock_enabled() {
            // Curated worlds seed eagerly from catalog heuristics before an
            // optional boot PriceBook apply; their concrete stock is intentionally
            // not reconciled here (production/full-catalog worlds are virtual and
            // use the effective applied references through this reconciliation).
            return Ok(());
        }
        let concrete = self.vault_concrete_house_stock();
        let mut touched: BTreeSet<String> = self.vault.stock_units.keys().cloned().collect();
        touched.extend(self.vault.skus.keys().cloned());
        touched.extend(self.world_events.discontinued_containers.iter().cloned());
        // Include materialized/planned Vault house supply even when no sparse
        // Vault state entry exists yet (lazy materialization alone must stay
        // synchronized across PriceBook rotations).
        touched.extend(
            self.supply_ledger
                .skus
                .iter()
                .filter(|(_, supply)| supply.lazy_issuance.is_some() || supply.house_units > 0)
                .map(|(sku, _)| sku.clone()),
        );
        let seed = self.seed;
        let mut plans: Vec<VirtualReconcilePlan> = Vec::with_capacity(touched.len());
        {
            let catalog = &self.catalog;
            let rules = &self.rules;
            let market = &self.market;
            let new_supply_tiers = &market.supply_tiers;
            for sku in &touched {
                let Some(meta) = catalog.sku(sku) else {
                    continue;
                };
                if !catalog.sku_meta_is_retail_sellable(meta) {
                    continue;
                }
                let rarity_tier = catalog.sku_rarity_tier(meta);
                let old_price = old_effective_references
                    .get(sku)
                    .copied()
                    .unwrap_or_else(|| meta.seed_price_cents.max(1))
                    .max(1);
                let new_price = effective_reference_price_cents(market, sku, meta);
                let old_supply_tier = old_supply_tiers.get(sku).copied();
                let new_supply_tier = new_supply_tiers.get(sku).copied();
                let old_baseline = virtual_base_stock_with_profile(
                    seed,
                    &rules.vault,
                    sku,
                    meta.stackable,
                    &meta.category,
                    old_price,
                    rarity_tier,
                    old_supply_tier,
                );
                let new_baseline = virtual_base_stock_with_profile(
                    seed,
                    &rules.vault,
                    sku,
                    meta.stackable,
                    &meta.category,
                    new_price,
                    rarity_tier,
                    new_supply_tier,
                );
                let base_target_micro = target_units_micro_for_sku(
                    &rules.vault,
                    seed,
                    sku,
                    meta.stackable,
                    &meta.category,
                    new_price,
                    rarity_tier,
                    new_supply_tier,
                );
                let concrete_qty = concrete.get(sku).copied().unwrap_or(0);
                let affected = old_supply_tier != new_supply_tier
                    || old_price != new_price
                    || old_baseline != new_baseline;
                let discontinued = self.vault_discontinued_supply(sku);
                let old_stock = self
                    .vault
                    .stock_units
                    .get(sku)
                    .copied()
                    .unwrap_or(old_baseline);
                let stored_sold_units = self
                    .vault
                    .skus
                    .get(sku)
                    .and_then(|state| state.virtual_sold_units);
                let (sold_units, persist_sold_units) = if meta.stackable && !discontinued {
                    if let Some(sold) = stored_sold_units {
                        (sold, None)
                    } else {
                        let old_virtual_remaining = old_stock.saturating_sub(concrete_qty);
                        let derived = old_baseline.saturating_sub(old_virtual_remaining);
                        (derived, (derived > 0).then_some(derived))
                    }
                } else {
                    (0, None)
                };
                let stock_override = if discontinued {
                    // Permanently removed supply never resurrects on PriceBook
                    // rotations regardless of baseline tier/price changes.
                    VirtualStockOverride::Set(0)
                } else if affected {
                    let virtual_remaining = if meta.stackable {
                        new_baseline.saturating_sub(sold_units)
                    } else {
                        let sold_slots = self.vault.skus.get(sku).map_or(0_u64, |state| {
                            u64::try_from(state.virtual_sold_slots.len()).unwrap_or(u64::MAX)
                        });
                        new_baseline.saturating_sub(sold_slots)
                    };
                    let new_stock = concrete_qty.saturating_add(virtual_remaining);
                    if new_stock == new_baseline {
                        VirtualStockOverride::Remove
                    } else {
                        VirtualStockOverride::Set(new_stock)
                    }
                } else {
                    VirtualStockOverride::Unchanged
                };
                plans.push(VirtualReconcilePlan {
                    sku: sku.clone(),
                    stock_override,
                    affected,
                    discontinued,
                    base_target_micro,
                    persist_sold_units,
                });
            }
        }
        // Apply stock/override reconciliation first so category cap status and
        // materialized intake sync observe the reconciled supply.
        for plan in &plans {
            match plan.stock_override {
                VirtualStockOverride::Unchanged => {}
                VirtualStockOverride::Remove => {
                    self.vault.stock_units.remove(&plan.sku);
                }
                VirtualStockOverride::Set(stock) => {
                    self.vault.stock_units.insert(plan.sku.clone(), stock);
                }
            }
            if let Some(sold_units) = plan.persist_sold_units {
                if !self.vault.skus.contains_key(&plan.sku) {
                    let derived = self.vault_derived_sku_state(&plan.sku);
                    self.vault.skus.insert(plan.sku.clone(), derived);
                }
                if let Some(state) = self.vault.skus.get_mut(&plan.sku) {
                    state.virtual_sold_units = Some(sold_units);
                }
            }
        }
        for plan in &plans {
            if !plan.affected || plan.discontinued {
                continue;
            }
            let materialized = self.vault_total_house_qty(&plan.sku) > 0
                || self
                    .supply_ledger
                    .sku_supply(&plan.sku)
                    .is_some_and(|supply| supply.minted_units > 0);
            if materialized {
                self.ensure_vault_house_supply(&plan.sku)?;
            } else if self
                .supply_ledger
                .sku_supply(&plan.sku)
                .is_some_and(|supply| supply.lazy_issuance.is_some())
            {
                // Keep a plan-only lazy baseline current without materializing
                // untouched SKUs.
                let _ = self.ensure_lazy_house_supply_baseline(&plan.sku)?;
            }
        }
        let category_statuses = self.vault_all_category_statuses();
        for plan in plans {
            if !plan.affected || !self.vault.skus.contains_key(&plan.sku) {
                continue;
            }
            let category = self
                .catalog
                .sku(&plan.sku)
                .map(|meta| meta.category.clone());
            let status = category
                .as_deref()
                .and_then(|category| category_statuses.get(category));
            self.sync_materialized_virtual_state(&plan.sku, plan.base_target_micro, status);
        }
        Ok(())
    }

    /// Derives `SkuVaultState::virtual_sold_units` once for legacy virtual
    /// snapshots that predate the persisted counter. Only stackable states
    /// with an absent field and observable sold units (baseline minus current
    /// virtual remaining) are populated; subsequent hydration is a no-op.
    pub(crate) fn hydrate_virtual_sold_units(&mut self) {
        if !self.vault_virtual_stock_enabled() {
            return;
        }
        let concrete = self.vault_concrete_house_stock();
        let mut updates = Vec::new();
        for (sku, state) in &self.vault.skus {
            if state.virtual_sold_units.is_some() {
                continue;
            }
            let Some(meta) = self.catalog.sku(sku) else {
                continue;
            };
            if !self.catalog.sku_meta_is_retail_sellable(meta) || !meta.stackable {
                continue;
            }
            let baseline = virtual_base_stock_with_profile(
                self.seed,
                &self.rules.vault,
                sku,
                true,
                &meta.category,
                effective_reference_price_cents(&self.market, sku, meta),
                self.catalog.sku_rarity_tier(meta),
                self.market.supply_tiers.get(sku).copied(),
            );
            let stock = self.vault.stock_units.get(sku).copied().unwrap_or(baseline);
            let concrete_qty = concrete.get(sku).copied().unwrap_or(0);
            let sold = baseline.saturating_sub(stock.saturating_sub(concrete_qty));
            if sold > 0 {
                updates.push((sku.clone(), sold));
            }
        }
        for (sku, sold) in updates {
            if let Some(state) = self.vault.skus.get_mut(&sku) {
                state.virtual_sold_units = Some(sold);
            }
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

    /// Borrowed/derived sale-pricing inputs without cloning per-SKU history
    /// vectors: `(target_units_micro, demand_bps, buyback_pressure_bps)`.
    #[must_use]
    pub(crate) fn vault_effective_sale_inputs(&self, sku: &str) -> (i64, i64, i64) {
        if let Some(state) = self.vault.skus.get(sku) {
            return (
                state.target_units_micro,
                state.demand_bps,
                state.buyback_pressure_bps,
            );
        }
        if self.vault_virtual_stock_enabled() {
            let baseline = crate::vault::intake::caps::cached_vault_virtual_baseline(
                &self.catalog,
                &self.market,
                &self.rules,
                self.seed,
            );
            if let Some(base) = baseline.sku_baseline(sku) {
                return (base.target_units_micro, 10_000, 0);
            }
            let target = self.catalog.sku(sku).map_or(6_000_000, |meta| {
                target_units_micro_for_sku(
                    &self.rules.vault,
                    self.seed,
                    sku,
                    meta.stackable,
                    &meta.category,
                    effective_reference_price_cents(&self.market, sku, meta),
                    self.catalog.sku_rarity_tier(meta),
                    self.vault_supply_tier(sku),
                )
            });
            return (target, 10_000, 0);
        }
        let default = SkuVaultState::default();
        (
            default.target_units_micro,
            default.demand_bps,
            default.buyback_pressure_bps,
        )
    }

    /// Effective per-SKU intake state without cloning full state.
    #[must_use]
    pub fn vault_effective_intake_state(&self, sku: &str) -> IntakeState {
        if let Some(state) = self.vault.skus.get(sku) {
            return state.intake_state;
        }
        if self.vault_virtual_stock_enabled() {
            if !self.vault.stock_units.contains_key(sku) {
                let baseline = crate::vault::intake::caps::cached_vault_virtual_baseline(
                    &self.catalog,
                    &self.market,
                    &self.rules,
                    self.seed,
                );
                if let Some(state) = baseline.state_for(sku) {
                    return state;
                }
            }
            let Some(meta) = self.catalog.sku(sku) else {
                return IntakeState::Open;
            };
            return derived_intake_state_with_supply_tier(
                &self.rules.vault,
                self.seed,
                sku,
                meta.stackable,
                &meta.category,
                effective_reference_price_cents(&self.market, sku, meta),
                self.catalog.sku_rarity_tier(meta),
                self.vault_supply_tier(sku),
                self.vault_stock_units(sku),
            );
        }
        IntakeState::Open
    }

    /// Effective per-SKU intake state using a pre-fetched virtual baseline.
    pub(crate) fn vault_effective_intake_state_with_baseline(
        &self,
        sku: &str,
        baseline: Option<&crate::vault::intake::caps::VaultVirtualBaseline>,
    ) -> IntakeState {
        if let Some(state) = self.vault.skus.get(sku) {
            return state.intake_state;
        }
        if self.vault_virtual_stock_enabled() {
            if !self.vault.stock_units.contains_key(sku)
                && let Some(state) = baseline.and_then(|baseline| baseline.state_for(sku))
            {
                return state;
            }
            let Some(meta) = self.catalog.sku(sku) else {
                return IntakeState::Open;
            };
            return derived_intake_state_with_supply_tier(
                &self.rules.vault,
                self.seed,
                sku,
                meta.stackable,
                &meta.category,
                effective_reference_price_cents(&self.market, sku, meta),
                self.catalog.sku_rarity_tier(meta),
                self.vault_supply_tier(sku),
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

    /// Records cumulative lazy-baseline stackable units sold by checkout.
    pub(crate) fn vault_record_virtual_stack_sale(&mut self, sku: &str, qty: u64) {
        if qty == 0 {
            return;
        }
        let state = self.vault_ensure_sku_state(sku);
        let current = state.virtual_sold_units.unwrap_or(0);
        state.virtual_sold_units = Some(current.saturating_add(qty));
    }

    /// Marks one lazy-baseline unique slot sold (without changing stock; stock
    /// is adjusted separately by the concrete inventory transfer).
    pub(crate) fn vault_mark_offer_slot_sold(&mut self, sku: &str, slot: u32) {
        let state = self.vault_ensure_sku_state(sku);
        insert_sold_slot(&mut state.virtual_sold_slots, slot);
    }

    /// Sum of concrete house-owned units per SKU (house inventory excluding the
    /// unmaterialized/baseline virtual allocation).
    #[must_use]
    pub fn vault_concrete_house_stock(&self) -> BTreeMap<String, u64> {
        let mut out = BTreeMap::new();
        for instance in self.inventory.instances.values() {
            if instance.owner_id == HOUSE_RETAIL_ACTOR
                && !self.vault_is_lazy_baseline_instance(instance)
            {
                *out.entry(instance.sku.clone()).or_insert(0) += 1;
            }
        }
        for stack in self.inventory.stacks.values() {
            if stack.owner_id == HOUSE_RETAIL_ACTOR
                && stack.qty > 0
                && !self.vault_is_lazy_baseline_stack(stack)
            {
                *out.entry(stack.sku.clone()).or_insert(0) += stack.qty;
            }
        }
        out
    }

    /// Concrete house-owned quantity for one SKU (excluding lazy baseline).
    #[must_use]
    pub fn vault_concrete_house_qty(&self, sku: &str) -> u64 {
        let mut total = 0u64;
        self.visit_house_instances_for_sku(sku, |instance| {
            if !self.vault_is_lazy_baseline_instance(instance) {
                total = total.saturating_add(1);
            }
        });
        self.visit_house_stacks_for_sku(sku, |stack| {
            if !self.vault_is_lazy_baseline_stack(stack) {
                total = total.saturating_add(stack.qty);
            }
        });
        total
    }

    /// Materializes/records the deterministic house allocation for one SKU
    /// into concrete house inventory and the supply ledger, or reconciles an
    /// already-materialized house allocation to the current tracked stock
    /// after tier/campaign/buyback changes. O(delta) and sparse: only touched
    /// SKUs receive materialized stock. Returns the deterministic baseline
    /// capacity units recorded in the ledger plan.
    ///
    /// # Errors
    ///
    /// Returns [`WorldError::InvalidSku`] for unknown SKUs or ledger/validation
    /// errors; nothing is mutated on ledger failure.
    #[allow(clippy::too_many_lines)]
    pub fn ensure_vault_house_supply(&mut self, sku: &str) -> Result<u64, WorldError> {
        if !self.vault_virtual_stock_enabled() || !self.is_sku_retail_sellable(sku) {
            return Ok(0);
        }
        let Some(meta) = self.catalog.sku(sku).cloned() else {
            return Err(WorldError::InvalidSku(sku.to_string()));
        };
        let baseline = self.ensure_lazy_house_supply_baseline(sku)?;
        let desired = self.vault_stock_units(sku);
        let current = self.vault_total_house_qty(sku);
        if desired > current {
            let mut delta = desired.saturating_sub(current);
            // Never lazily issue more than the deterministic baseline plan;
            // extra concrete supply must come from real transfers/events.
            delta = delta.min(baseline);
            if delta > 0 {
                if meta.stackable {
                    let unit = meta.seed_price_cents.max(1);
                    let basis = unit.saturating_mul(i64::try_from(delta).unwrap_or(i64::MAX));
                    let _ = self.mint_stack_with_metadata(StackMintSpec {
                        owner_id: HOUSE_RETAIL_ACTOR.to_string(),
                        sku: sku.to_string(),
                        qty: delta,
                        cost_basis_total_cents: basis,
                        source: "vault_initial".to_string(),
                        origin_source: "vault_initial".to_string(),
                        ..StackMintSpec::default()
                    })?;
                } else {
                    let sold = self.vault_virtual_sold_slots(sku);
                    let mut requested = delta
                        .saturating_add(u64::try_from(sold.len()).unwrap_or(0))
                        .saturating_add(16);
                    let mut selected: Vec<ItemInstance> = Vec::new();
                    for _ in 0..8 {
                        selected.clear();
                        for offer in virtual_offer_pool_with_count(self, sku, requested) {
                            let Some((_, slot)) = parse_virtual_instance_id(&offer.id) else {
                                continue;
                            };
                            if sold.contains(&slot)
                                || self.inventory.instances.contains_key(&offer.id)
                                || self.supply_ledger.contains_unique_instance(&offer.id)
                            {
                                continue;
                            }
                            selected.push(offer);
                            if u64::try_from(selected.len()).unwrap_or(0) >= delta {
                                break;
                            }
                        }
                        if u64::try_from(selected.len()).unwrap_or(0) >= delta {
                            break;
                        }
                        requested = requested.saturating_add(delta.saturating_add(16));
                    }
                    if u64::try_from(selected.len()).unwrap_or(0) < delta {
                        return Err(WorldError::InvalidQty(format!(
                            "unable to materialize {delta} unique house offers for `{sku}`"
                        )));
                    }
                    selected.truncate(usize::try_from(delta).unwrap_or(usize::MAX));
                    let mut next_ledger = self.supply_ledger.clone();
                    for offer in &selected {
                        next_ledger
                            .record_mint_with_stackable(
                                sku,
                                1,
                                crate::inventory::SupplyOwnerBucket::House,
                                Some(&offer.id),
                                "vault_initial",
                                Some(false),
                            )
                            .map_err(WorldError::from)?;
                    }
                    self.supply_ledger = next_ledger;
                    for offer in selected {
                        let id = offer.id.clone();
                        self.inventory.instances.insert(id.clone(), offer);
                        self.inventory
                            .on_instance_inserted(&id, HOUSE_RETAIL_ACTOR, sku);
                    }
                }
            }
        } else if desired < current {
            self.burn_vault_house_units(sku, current - desired, "vault_supply_reconcile")?;
        }
        Ok(baseline)
    }

    /// Deterministically burns `qty` house-owned units for `sku`, preferring
    /// lazy baseline units (so concrete buyback/event stock is preserved) and
    /// validating the complete ledger burn on a clone before mutating storage.
    #[allow(clippy::too_many_lines)]
    fn burn_vault_house_units(
        &mut self,
        sku: &str,
        qty: u64,
        sink: &str,
    ) -> Result<(), WorldError> {
        if qty == 0 {
            return Ok(());
        }
        let Some(meta) = self.catalog.sku(sku) else {
            return Err(WorldError::InvalidSku(sku.to_string()));
        };
        let mut next_ledger = self.supply_ledger.clone();
        if meta.stackable {
            let mut candidates: Vec<(String, u64, bool)> = Vec::new();
            self.visit_house_stacks_for_sku(sku, |stack| {
                candidates.push((
                    stack.id.clone(),
                    stack.qty,
                    self.vault_is_lazy_baseline_stack(stack),
                ));
            });
            // Prefer lazy-baseline stacks first (true before false) so
            // concrete buyback/event stock is preserved.
            candidates.sort_by(|a, b| b.2.cmp(&a.2).then_with(|| a.0.cmp(&b.0)));
            let mut left = qty;
            let mut takes: Vec<(String, u64, bool)> = Vec::new();
            for (id, available, lazy) in candidates {
                if left == 0 {
                    break;
                }
                let take = left.min(available);
                takes.push((id, take, lazy));
                left -= take;
            }
            if left > 0 {
                return Err(WorldError::InvalidQty(format!(
                    "cannot burn {qty} house stack units of `{sku}`: missing {left}"
                )));
            }
            for (_, take, lazy) in &takes {
                if *lazy {
                    next_ledger
                        .retract_lazy_house_mint(sku, *take, None, sink)
                        .map_err(WorldError::from)?;
                } else {
                    next_ledger
                        .record_burn(
                            sku,
                            *take,
                            crate::inventory::SupplyOwnerBucket::House,
                            None,
                            sink,
                        )
                        .map_err(WorldError::from)?;
                }
            }
            self.supply_ledger = next_ledger;
            for (id, take, _) in takes {
                if let Some(stack) = self.inventory.stacks.get_mut(&id) {
                    let basis_take = crate::valuation::mul_div_sat(
                        stack.cost_basis_total_cents,
                        i64::try_from(take).unwrap_or(i64::MAX),
                        i64::try_from(stack.qty).unwrap_or(1),
                    );
                    stack.qty = stack.qty.saturating_sub(take);
                    stack.cost_basis_total_cents = stack
                        .cost_basis_total_cents
                        .saturating_sub(basis_take)
                        .max(0);
                    if stack.qty == 0 {
                        let owner = stack.owner_id.clone();
                        let stack_sku = stack.sku.clone();
                        self.inventory.stacks.remove(&id);
                        self.inventory.on_stack_removed(&id, &owner, &stack_sku);
                    }
                }
            }
        } else {
            let mut candidates: Vec<(String, u32, bool)> = Vec::new();
            self.visit_house_instances_for_sku(sku, |instance| {
                let slot = parse_virtual_instance_id(&instance.id).map_or(0, |(_, slot)| slot);
                candidates.push((
                    instance.id.clone(),
                    slot,
                    self.vault_is_lazy_baseline_instance(instance),
                ));
            });
            // Prefer lazy-baseline offers first (true before false), highest
            // slots first so concrete buyback instances and low slots stay.
            candidates.sort_by(|a, b| {
                b.2.cmp(&a.2)
                    .then_with(|| b.1.cmp(&a.1))
                    .then_with(|| a.0.cmp(&b.0))
            });
            if u64::try_from(candidates.len()).unwrap_or(0) < qty {
                return Err(WorldError::InvalidQty(format!(
                    "cannot burn {qty} house instances of `{sku}`"
                )));
            }
            let selected: Vec<(String, bool)> = candidates
                .into_iter()
                .take(usize::try_from(qty).unwrap_or(usize::MAX))
                .map(|(id, _, lazy)| (id, lazy))
                .collect();
            for (id, lazy) in &selected {
                if *lazy {
                    next_ledger
                        .retract_lazy_house_mint(sku, 1, Some(id), sink)
                        .map_err(WorldError::from)?;
                } else {
                    next_ledger
                        .record_burn(
                            sku,
                            1,
                            crate::inventory::SupplyOwnerBucket::House,
                            Some(id),
                            sink,
                        )
                        .map_err(WorldError::from)?;
                }
            }
            self.supply_ledger = next_ledger;
            for (id, _) in selected {
                if let Some(removed) = self.inventory.instances.remove(&id) {
                    self.inventory.on_instance_removed(
                        &removed.id,
                        &removed.owner_id,
                        &removed.sku,
                    );
                }
            }
        }
        Ok(())
    }

    /// Plans a stack sale from the materialized house inventory. Callers
    /// materialize lazy baseline supply first; no phantom virtual units are
    /// ever sold or minted on checkout.
    ///
    /// # Errors
    ///
    /// Returns structured ownership/lock/insufficient errors for house stacks.
    pub(crate) fn vault_stack_supply_plan(
        &self,
        sku: &str,
        qty: u64,
    ) -> Result<(Vec<StackTake>, u64), WorldError> {
        let unlocked =
            self.available_units_for(TradePlatform::NonMarket, HOUSE_RETAIL_ACTOR, sku, true);
        let available = self.vault_total_house_qty(sku).min(unlocked);
        if available < qty {
            return Err(WorldError::VaultOutOfStock {
                sku: sku.to_string(),
                requested: qty,
                available,
            });
        }
        let takes = match self.plan_sell_house(HOUSE_RETAIL_ACTOR, sku, true, qty, None)? {
            SellPlan::Stacks(takes) => takes,
            SellPlan::Instances(_) => Vec::new(),
        };
        if takes.iter().map(|take| take.qty).sum::<u64>() != qty {
            return Err(WorldError::VaultOutOfStock {
                sku: sku.to_string(),
                requested: qty,
                available,
            });
        }
        Ok((takes, 0))
    }

    /// Deterministic virtual baseline stock for `sku` if it exists.
    #[must_use]
    pub fn vault_virtual_base_stock_for(&self, sku: &str) -> Option<u64> {
        if !self.is_sku_retail_sellable(sku) {
            return None;
        }
        let meta = self.catalog.sku(sku)?;
        Some(virtual_base_stock_with_profile(
            self.seed,
            &self.rules.vault,
            sku,
            meta.stackable,
            &meta.category,
            effective_reference_price_cents(&self.market, sku, meta),
            self.catalog.sku_rarity_tier(meta),
            self.vault_supply_tier(sku),
        ))
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use domain::enums::{LockKind, LockScope};

    use super::{insert_sold_slot, parse_virtual_instance_id, virtual_instance_id};
    use crate::inventory::{ItemInstance, ItemStack};
    use crate::vault::state::HOUSE_RETAIL_ACTOR;
    use crate::world::{World, initialize_new_world};

    const T0: i64 = 1_700_006_400_000;

    fn parity_world() -> World {
        let (mut catalog, content) = crate::test_support::load_curated_catalog_and_content();
        let template = catalog
            .skus
            .iter()
            .find(|sku| sku.stackable)
            .cloned()
            .expect("stackable template");
        let mut fill = 0usize;
        while catalog.skus.len() < super::VIRTUAL_STOCK_SKU_THRESHOLD + 7 {
            let mut sku = template.clone();
            sku.id = format!("{}_vault_parity_fill_{fill}", sku.id);
            catalog.skus.push(sku);
            fill += 1;
        }
        let config = content.config.clone();
        initialize_new_world(&catalog, &content, &config, 730, T0).expect("world")
    }

    fn parity_instance(id: &str, sku: &str, owner: &str, source: &str) -> ItemInstance {
        ItemInstance {
            id: id.to_string(),
            sku: sku.to_string(),
            owner_id: owner.to_string(),
            float_micro: 0,
            wear: None,
            edition: None,
            pattern_seed: None,
            acquired_at_ms: T0,
            unlock_at_ms: None,
            lock_kind: None,
            lock_scope: LockScope::Both,
            cost_basis_cents: 0,
            source: source.to_string(),
            origin_source: source.to_string(),
            escrow_order_id: None,
            collateral_id: None,
            pattern_label: None,
            pattern_tier: None,
            stickers: Vec::new(),
            locker_id: None,
            provenance: crate::items::provenance::InstanceProvenance::default(),
            promo_purchase: false,
        }
    }

    fn parity_stack(id: &str, sku: &str, owner: &str, qty: u64, source: &str) -> ItemStack {
        ItemStack {
            id: id.to_string(),
            owner_id: owner.to_string(),
            sku: sku.to_string(),
            qty,
            cost_basis_total_cents: 0,
            acquired_at_ms: T0,
            unlock_at_ms: None,
            lock_kind: None,
            lock_scope: LockScope::Both,
            source: source.to_string(),
            origin_source: source.to_string(),
            locker_id: None,
            collateral_id: None,
            promo_purchase: false,
        }
    }

    #[test]
    #[allow(clippy::too_many_lines)]
    fn vault_house_queries_match_indexed_and_full_scan_paths() {
        let mut world = parity_world();
        assert!(world.vault_virtual_stock_enabled());
        let unique_sku = "vault_parity_unique_sku".to_string();
        let stack_sku = "vault_parity_stack_sku".to_string();
        let other_sku = "vault_parity_other_sku".to_string();
        let now = world.world_time_ms;

        let concrete = parity_instance(
            "inst_parity_001",
            &unique_sku,
            HOUSE_RETAIL_ACTOR,
            "vault_buyback",
        );
        let mut locked = parity_instance(
            "inst_parity_002",
            &unique_sku,
            HOUSE_RETAIL_ACTOR,
            "vault_buyback",
        );
        locked.unlock_at_ms = Some(now + 1_000);
        locked.lock_kind = Some(LockKind::Purchase);
        locked.lock_scope = LockScope::Both;
        let mut escrowed = parity_instance(
            "inst_parity_003",
            &unique_sku,
            HOUSE_RETAIL_ACTOR,
            "vault_buyback",
        );
        escrowed.escrow_order_id = Some("order-1".to_string());
        let mut market_locked = parity_instance(
            "inst_parity_004",
            &unique_sku,
            HOUSE_RETAIL_ACTOR,
            "vault_buyback",
        );
        market_locked.unlock_at_ms = Some(now + 1_000);
        market_locked.lock_kind = Some(LockKind::Purchase);
        market_locked.lock_scope = LockScope::Market;
        let lazy_instance = parity_instance(
            &virtual_instance_id(&unique_sku, 0),
            &unique_sku,
            HOUSE_RETAIL_ACTOR,
            "vault_initial",
        );
        let other_owner =
            parity_instance("inst_parity_006", &unique_sku, "p_other", "vault_buyback");
        let other_item = parity_instance(
            "inst_parity_007",
            &other_sku,
            HOUSE_RETAIL_ACTOR,
            "vault_buyback",
        );
        for instance in [
            concrete,
            locked,
            escrowed,
            market_locked,
            lazy_instance,
            other_owner,
            other_item,
        ] {
            world
                .inventory
                .instances
                .insert(instance.id.clone(), instance);
        }

        let stacks = [
            parity_stack(
                "stk_parity_001",
                &stack_sku,
                HOUSE_RETAIL_ACTOR,
                3,
                "vault_buyback",
            ),
            parity_stack(
                "stk_parity_002",
                &stack_sku,
                HOUSE_RETAIL_ACTOR,
                4,
                "vault_buyback",
            ),
            parity_stack(
                "stk_parity_003",
                &stack_sku,
                HOUSE_RETAIL_ACTOR,
                5,
                "vault_initial",
            ),
            parity_stack(
                "stk_parity_004",
                &stack_sku,
                HOUSE_RETAIL_ACTOR,
                0,
                "vault_buyback",
            ),
            parity_stack("stk_parity_005", &stack_sku, "p_other", 2, "vault_buyback"),
            parity_stack(
                "stk_parity_006",
                &other_sku,
                HOUSE_RETAIL_ACTOR,
                6,
                "vault_buyback",
            ),
        ];
        for stack in stacks {
            world.inventory.stacks.insert(stack.id.clone(), stack);
        }

        world.inventory.clear_owner_index_for_test();
        world.inventory.ensure_owner_index();
        assert!(world.inventory.owner_index.is_some());
        assert!(
            world
                .inventory
                .indexed_instance_ids_for(HOUSE_RETAIL_ACTOR, "vault_parity_missing")
                .is_some_and(BTreeSet::is_empty)
        );
        assert!(
            world
                .inventory
                .indexed_stack_ids_for(HOUSE_RETAIL_ACTOR, "vault_parity_missing")
                .is_some_and(BTreeSet::is_empty)
        );

        let snapshot = |world: &World| {
            (
                world.vault_total_house_qty(&unique_sku),
                world.vault_concrete_house_qty(&unique_sku),
                world.vault_total_house_qty(&stack_sku),
                world.vault_concrete_house_qty(&stack_sku),
                world.vault_available_offer_instances_at(&unique_sku, now),
                world.vault_available_offer_instances_at(&unique_sku, now + 2_000),
                world.vault_available_offer_instances_at(&stack_sku, now),
                world.vault_available_offer_instances_at("vault_parity_missing_sku", now),
            )
        };

        let indexed = snapshot(&world);
        assert_eq!(indexed.0, 5);
        assert_eq!(indexed.1, 4);
        assert_eq!(indexed.2, 12);
        assert_eq!(indexed.3, 7);
        let lazy_id = virtual_instance_id(&unique_sku, 0);
        let now_ids: Vec<&str> = indexed.4.iter().map(|item| item.id.as_str()).collect();
        assert_eq!(
            now_ids,
            vec!["inst_parity_001", "inst_parity_004", lazy_id.as_str()]
        );
        assert_eq!(indexed.5.len(), 4);
        assert!(indexed.6.is_empty());
        assert!(indexed.7.is_empty());

        world.inventory.clear_owner_index_for_test();
        let scanned = snapshot(&world);
        assert_eq!(
            indexed, scanned,
            "indexed and fallback full scans must match"
        );
    }

    #[test]
    fn burn_vault_house_units_matches_indexed_and_full_scan_paths() {
        let mut world = parity_world();
        let stack_sku = world
            .catalog
            .skus
            .iter()
            .find(|(_, meta)| meta.stackable)
            .map(|(id, _)| id.clone())
            .expect("stackable sku");
        let unique_sku = world
            .catalog
            .skus
            .iter()
            .find(|(_, meta)| !meta.stackable)
            .map(|(id, _)| id.clone())
            .expect("unique sku");
        let stack_id = world
            .mint_stack(
                HOUSE_RETAIL_ACTOR,
                &stack_sku,
                4,
                400,
                "vault_buyback",
                None,
                None,
            )
            .expect("mint house stack");
        let instance_id = world
            .mint_instance(
                HOUSE_RETAIL_ACTOR,
                &unique_sku,
                100,
                None,
                None,
                100,
                "vault_buyback",
                None,
                None,
            )
            .expect("mint house instance");

        let mut indexed = world.clone();
        indexed.inventory.clear_owner_index_for_test();
        indexed.inventory.ensure_owner_index();
        let mut scanned = world.clone();
        scanned.inventory.clear_owner_index_for_test();
        assert!(indexed.inventory.owner_index.is_some());
        assert!(scanned.inventory.owner_index.is_none());

        indexed
            .burn_vault_house_units(&stack_sku, 2, "parity_sink")
            .expect("indexed stack burn");
        scanned
            .burn_vault_house_units(&stack_sku, 2, "parity_sink")
            .expect("scanned stack burn");
        assert_eq!(indexed.inventory.stacks, scanned.inventory.stacks);
        assert_eq!(indexed.supply_ledger, scanned.supply_ledger);
        assert!(
            indexed
                .inventory
                .indexed_stack_ids_for(HOUSE_RETAIL_ACTOR, &stack_sku)
                .is_some_and(|ids| ids.contains(&stack_id))
        );
        assert_eq!(
            indexed.vault_total_house_qty(&stack_sku),
            scanned.vault_total_house_qty(&stack_sku)
        );

        indexed
            .burn_vault_house_units(&stack_sku, 2, "parity_sink")
            .expect("indexed remaining stack burn");
        scanned
            .burn_vault_house_units(&stack_sku, 2, "parity_sink")
            .expect("scanned remaining stack burn");
        assert_eq!(indexed.inventory.stacks, scanned.inventory.stacks);
        assert!(!indexed.inventory.stacks.contains_key(&stack_id));
        assert!(
            indexed
                .inventory
                .indexed_stack_ids_for(HOUSE_RETAIL_ACTOR, &stack_sku)
                .is_some_and(BTreeSet::is_empty)
        );

        indexed
            .burn_vault_house_units(&unique_sku, 1, "parity_sink")
            .expect("indexed instance burn");
        scanned
            .burn_vault_house_units(&unique_sku, 1, "parity_sink")
            .expect("scanned instance burn");
        assert_eq!(indexed.inventory.instances, scanned.inventory.instances);
        assert!(!indexed.inventory.instances.contains_key(&instance_id));
        assert!(
            indexed
                .inventory
                .indexed_instance_ids_for(HOUSE_RETAIL_ACTOR, &unique_sku)
                .is_some_and(BTreeSet::is_empty)
        );
        assert_eq!(indexed.supply_ledger, scanned.supply_ledger);
        assert_eq!(
            indexed.vault_concrete_house_qty(&unique_sku),
            scanned.vault_concrete_house_qty(&unique_sku)
        );
    }

    #[test]
    fn sold_slot_tracking_keeps_u32_slots_sorted_above_255() {
        let mut slots = Vec::new();
        insert_sold_slot(&mut slots, 300);
        insert_sold_slot(&mut slots, 256);
        insert_sold_slot(&mut slots, 0);
        insert_sold_slot(&mut slots, 256);
        assert_eq!(slots, vec![0, 256, 300]);
    }

    #[test]
    fn virtual_instance_ids_roundtrip_u32_slots_above_255() {
        for slot in [256_u32, 300, u32::MAX] {
            let id = virtual_instance_id("AK-47 | Redline", slot);
            assert_eq!(
                parse_virtual_instance_id(&id),
                Some(("AK-47 | Redline", slot))
            );
        }
        assert_eq!(parse_virtual_instance_id("vinst_4294967296_sku"), None);
    }
}
