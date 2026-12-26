//! Virtual/lazy VAULT730 stock for large catalogs.
//!
//! Full-catalog worlds must not materialize per-SKU house instances/stacks or
//! per-SKU vault state maps upfront. Instead deterministic virtual stock is
//! derived on demand from `(world.seed, sku)`: mapped `PriceBook` supply tiers
//! use fixed per-tier baselines (with category-aware sticker stackable tiers
//! and deeper sticker fallback `200..=800` whose target is fallback baseline
//! `+ 1`), while other unmapped SKUs keep the curated eager seeder's config
//! ranges and targets. Curated worlds below the virtual threshold stay on the
//! eager concrete seeder. Only SKUs whose ownership or intake state changes
//! receive sparse persisted entries, and concrete inventory is minted
//! atomically when ownership actually changes.

use std::collections::{BTreeMap, BTreeSet};

use domain::content::config::VaultConfig;
use domain::enums::{LockKind, TradePlatform};
use domain::rng::StreamRng;

use crate::error::WorldError;
use crate::inventory::{ItemInstance, StackTake};
use crate::items::provenance::InstanceProvenance;
use crate::util::fnv1a;
use crate::vault::floats::draw_unique_float_attributes;
use crate::vault::state::{HOUSE_RETAIL_ACTOR, IntakeState, SkuVaultState};
use crate::vault::supply::{STICKER_CATEGORY, STICKER_STACKABLE_FALLBACK_RANGE, SupplyTier};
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

/// Deterministic baseline stock for one SKU in virtual mode using the
/// existing seed-derived config ranges (unmapped/fallback path).
#[must_use]
pub fn virtual_base_stock(seed: u64, rules: &VaultConfig, sku: &str, stackable: bool) -> u64 {
    virtual_base_stock_for_category(seed, rules, sku, stackable, "")
}

/// Deterministic baseline stock for one SKU in virtual mode with category-aware
/// sticker fallback ranges.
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

/// Deterministic baseline stock for one SKU in virtual mode (legacy helper
/// without category input; callers with catalog metadata must use
/// [`virtual_base_stock_with_tier_for_category`]).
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

/// Deterministic baseline stock for one SKU in virtual mode.
///
/// Mapped `PriceBook` supply tiers use fixed per-tier baseline counts (with
/// deeper sticker stackable tiers); `None` uses the deterministic seed/config
/// range fallback (with `200..=800` for unmapped sticker stackables).
#[must_use]
pub fn virtual_base_stock_with_tier_for_category(
    seed: u64,
    rules: &VaultConfig,
    sku: &str,
    stackable: bool,
    category: &str,
    tier: Option<SupplyTier>,
) -> u64 {
    if let Some(tier) = tier {
        return tier.base_units_for_category(stackable, category);
    }
    let (unique_range, stack_range) = initial_ranges(rules);
    let mut rng = virtual_rng(seed, sku);
    if stackable {
        let (low, high) = if category == STICKER_CATEGORY {
            STICKER_STACKABLE_FALLBACK_RANGE
        } else {
            stack_range
        };
        range_pick(low, high, &mut rng).max(1)
    } else {
        range_pick(unique_range.0, unique_range.1, &mut rng).max(1)
    }
}

/// Deterministic target stock units for a liquidity tier from config.
fn target_units_for_liquidity_tier(rules: &VaultConfig, tier: &str) -> u64 {
    rules
        .intake
        .base_target_units
        .get(tier)
        .copied()
        .unwrap_or(6)
        .max(1)
}

/// Deterministic target stock `S*` units for one SKU.
///
/// Mapped supply tiers use the category-aware tier target (`base + 1`).
/// Unmapped stickers use the same fallback baseline as their stock plus one
/// (so the initial derived intake state stays `Open`, never `Full`). Other
/// unmapped SKUs keep the configured catalog liquidity-tier target.
#[must_use]
pub(crate) fn target_units_for_sku(
    rules: &VaultConfig,
    seed: u64,
    sku: &str,
    stackable: bool,
    category: &str,
    catalog_tier: &str,
    supply_tier: Option<SupplyTier>,
) -> u64 {
    if let Some(tier) = supply_tier {
        return tier.target_units_for_category(stackable, category);
    }
    if category == STICKER_CATEGORY {
        return virtual_base_stock_with_tier_for_category(
            seed, rules, sku, stackable, category, None,
        )
        .saturating_add(1);
    }
    target_units_for_liquidity_tier(rules, catalog_tier)
}

/// Deterministic target stock `S*` in micro-units for one SKU.
#[must_use]
pub(crate) fn target_units_micro_for_sku(
    rules: &VaultConfig,
    seed: u64,
    sku: &str,
    stackable: bool,
    category: &str,
    catalog_tier: &str,
    supply_tier: Option<SupplyTier>,
) -> i64 {
    let units = target_units_for_sku(
        rules,
        seed,
        sku,
        stackable,
        category,
        catalog_tier,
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
    catalog_tier: &str,
    stackable: bool,
    category: &str,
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
            catalog_tier,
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
    let (unique_range, _) = initial_ranges(&world.rules.vault);
    let mut rng = virtual_rng(world.seed, sku);
    let count = if let Some(tier) = supply_tier {
        tier.base_units_for_category(false, &meta.category)
    } else {
        range_pick(unique_range.0, unique_range.1, &mut rng).max(1)
    };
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

    /// Whether virtual supply for `sku` is a finite tier-0 floor that must not
    /// be restocked by campaigns or events. Always `false` outside virtual
    /// mode.
    #[must_use]
    pub fn vault_finite_supply(&self, sku: &str) -> bool {
        self.vault_supply_tier(sku)
            .is_some_and(SupplyTier::is_finite)
    }

    fn vault_derived_sku_state(&self, sku: &str) -> SkuVaultState {
        let (catalog_tier, stackable, category) =
            self.catalog.sku(sku).map_or(("low", false, ""), |meta| {
                (
                    meta.liquidity_tier.as_str(),
                    meta.stackable,
                    meta.category.as_str(),
                )
            });
        let target_micro = target_units_micro_for_sku(
            &self.rules.vault,
            self.seed,
            sku,
            stackable,
            category,
            catalog_tier,
            self.vault_supply_tier(sku),
        );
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
    ) {
        if !self.vault_virtual_stock_enabled() {
            return;
        }
        let concrete = self.vault_concrete_house_stock();
        let mut touched: BTreeSet<String> = self.vault.stock_units.keys().cloned().collect();
        touched.extend(self.vault.skus.keys().cloned());
        let seed = self.seed;
        let mut plans: Vec<VirtualReconcilePlan> = Vec::with_capacity(touched.len());
        {
            let catalog = &self.catalog;
            let rules = &self.rules;
            let new_supply_tiers = &self.market.supply_tiers;
            for sku in &touched {
                let Some(meta) = catalog.sku(sku) else {
                    continue;
                };
                if !catalog.sku_meta_is_retail_sellable(meta) {
                    continue;
                }
                let old_supply_tier = old_supply_tiers.get(sku).copied();
                let new_supply_tier = new_supply_tiers.get(sku).copied();
                let old_baseline = virtual_base_stock_with_tier_for_category(
                    seed,
                    &rules.vault,
                    sku,
                    meta.stackable,
                    &meta.category,
                    old_supply_tier,
                );
                let new_baseline = virtual_base_stock_with_tier_for_category(
                    seed,
                    &rules.vault,
                    sku,
                    meta.stackable,
                    &meta.category,
                    new_supply_tier,
                );
                let base_target_micro = target_units_micro_for_sku(
                    &rules.vault,
                    seed,
                    sku,
                    meta.stackable,
                    &meta.category,
                    &meta.liquidity_tier,
                    new_supply_tier,
                );
                let concrete_qty = concrete.get(sku).copied().unwrap_or(0);
                let affected = old_supply_tier != new_supply_tier || old_baseline != new_baseline;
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
                let (sold_units, persist_sold_units) = if meta.stackable {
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
                let stock_override = if affected {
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
            let baseline = virtual_base_stock_with_tier_for_category(
                self.seed,
                &self.rules.vault,
                sku,
                true,
                &meta.category,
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
            return derived_intake_state_with_supply_tier(
                &self.rules.vault,
                self.seed,
                sku,
                &meta.liquidity_tier,
                meta.stackable,
                &meta.category,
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

    /// Lists currently available house retail unique offers for a SKU at the
    /// stored world time: concrete owned instances plus unsold deterministic
    /// virtual offers.
    #[must_use]
    pub fn vault_available_offer_instances(&self, sku: &str) -> Vec<ItemInstance> {
        self.vault_available_offer_instances_at(sku, self.world_time_ms)
    }

    /// Lists currently available house retail unique offers for a SKU
    /// evaluated at an explicit time: concrete owned instances unlocked and
    /// unescrowed at `now_ms`, plus unsold deterministic virtual offers.
    #[must_use]
    pub fn vault_available_offer_instances_at(&self, sku: &str, now_ms: i64) -> Vec<ItemInstance> {
        let mut out: Vec<ItemInstance> = self
            .inventory
            .instances
            .values()
            .filter(|instance| {
                instance.owner_id == HOUSE_RETAIL_ACTOR
                    && instance.sku == sku
                    && !instance.is_locked_for(now_ms, TradePlatform::NonMarket)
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

    /// Records cumulative virtual stackable units sold by a virtual checkout.
    pub(crate) fn vault_record_virtual_stack_sale(&mut self, sku: &str, qty: u64) {
        if qty == 0 {
            return;
        }
        let state = self.vault_ensure_sku_state(sku);
        let current = state.virtual_sold_units.unwrap_or(0);
        state.virtual_sold_units = Some(current.saturating_add(qty));
    }

    /// Marks one virtual unique slot sold and decrements tracked stock.
    pub(crate) fn vault_sell_virtual_slot(&mut self, sku: &str, slot: u32) {
        let state = self.vault_ensure_sku_state(sku);
        insert_sold_slot(&mut state.virtual_sold_slots, slot);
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
        let unlocked_concrete =
            self.available_units_for(TradePlatform::NonMarket, HOUSE_RETAIL_ACTOR, sku, true);
        let take_concrete = qty.min(unlocked_concrete);
        let takes = if take_concrete > 0 {
            match self.plan_sell_house(HOUSE_RETAIL_ACTOR, sku, true, take_concrete, None)? {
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
        let id = self.mint_instance_scoped(
            buyer_id,
            &offer.sku,
            offer.float_micro,
            offer.wear.clone(),
            offer.edition.clone(),
            price_cents,
            "vault_initial",
            Some(unlock_at_ms),
            Some(LockKind::Purchase),
            TradePlatform::NonMarket.acquisition_lock_scope(),
        )?;
        self.apply_instance_attributes(
            &id,
            offer.pattern_seed.unwrap_or(0),
            offer.pattern_tier.clone(),
            offer.pattern_label.clone(),
        );
        if let Some(instance) = self.inventory.instances.get_mut(&id) {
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
        if !self.is_sku_retail_sellable(sku) {
            return None;
        }
        let meta = self.catalog.sku(sku)?;
        Some(virtual_base_stock_with_tier_for_category(
            self.seed,
            &self.rules.vault,
            sku,
            meta.stackable,
            &meta.category,
            self.vault_supply_tier(sku),
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::{insert_sold_slot, parse_virtual_instance_id, virtual_instance_id};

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
