//! Deterministic initial VAULT730 Retail Book stock, Trade Desk Book stock and
//! House Treasury account initialization from config.

use domain::catalog::Catalog;
use domain::rng::StreamRng;

use crate::error::WorldError;
use crate::util::fnv1a;
use crate::vault::pricing::{pattern_for, wear_band};
use crate::vault::state::{HOUSE_RETAIL_ACTOR, IntakeState, SkuVaultState};

fn range_pick(low: u64, high: u64, rng: &mut StreamRng) -> u64 {
    let lo = low.min(high);
    let hi = high.max(low);
    let span = hi.saturating_sub(lo).saturating_add(1);
    lo.saturating_add(rng.below(span))
}

/// Seeds deterministic Retail Book stock (instances for unique skins, stack
/// quantities for stackables), Trade Desk Book starter stock and the three
/// house accounts. Idempotent: returns immediately when already seeded.
///
/// # Errors
///
/// Returns inventory validation errors if deterministic stock parameters are
/// malformed.
#[allow(clippy::too_many_lines)]
pub fn seed_initial_vault(
    world: &mut crate::world::World,
    catalog: &Catalog,
) -> Result<(), WorldError> {
    if world.vault.seeded {
        return Ok(());
    }
    if world.catalog.skus.is_empty() {
        world.catalog =
            std::sync::Arc::new(crate::catalog_index::CatalogIndex::from_catalog(catalog));
    }
    let house = &world.rules.vault.house;
    let target = house.reserve_target_cents.max(0);
    let min_operating = house.reserve_min_operating_cents.max(0);
    {
        let treasury = &mut world.vault.house.treasury;
        treasury.target_cents = target;
        treasury.min_operating_cents = min_operating;
        treasury.reserve_cents = target.max(0);
    }
    if world.vault.house.trade_desk.cash_cents == 0 {
        world.vault.house.trade_desk.cash_cents = target / 10;
    }
    if world.vault.house.retail.cash_cents == 0 {
        world.vault.house.retail.cash_cents = target / 10;
    }
    if world.vault_virtual_stock_enabled() {
        // Large/full catalog mode: derive deterministic supply lazily on
        // demand instead of materializing per-SKU concrete house stock and
        // huge `vault.skus` / `vault.stock_units` maps.
        world.vault.skus.clear();
        world.vault.stock_units.clear();
        world.ensure_vault_meta_initialized();
        crate::exchange::seed::ensure_trade_desk_assortment(world)?;
        let categories: std::collections::BTreeSet<String> = world
            .catalog
            .skus
            .values()
            .map(|meta| meta.category.clone())
            .collect();
        let mut category_states = std::collections::BTreeMap::new();
        for category in categories {
            let state = world.vault_category_state(&category);
            category_states.insert(category, state);
        }
        world.vault.category_states = category_states;
        world.vault.seeded = true;
        return Ok(());
    }
    let initial = world.rules.vault.intake.initial.clone();
    let unique_range = (
        initial
            .unique_skin_stock_range
            .first()
            .copied()
            .unwrap_or(1),
        initial.unique_skin_stock_range.get(1).copied().unwrap_or(6),
    );
    let stack_range = (
        initial.stackable_stock_range.first().copied().unwrap_or(10),
        initial.stackable_stock_range.get(1).copied().unwrap_or(60),
    );
    let now = world.world_time_ms;
    let sku_ids: Vec<String> = world.catalog.skus.keys().cloned().collect();
    let mut sku_states = std::collections::BTreeMap::new();
    let mut stock_units = std::collections::BTreeMap::new();
    for sku in &sku_ids {
        let Some(meta) = world.catalog.sku(sku).cloned() else {
            continue;
        };
        let mut rng = StreamRng::derive(world.seed, "vault_seed", fnv1a(sku.as_bytes()));
        let mut stock = 0u64;
        if meta.stackable {
            let qty = range_pick(stack_range.0, stack_range.1, &mut rng).max(1);
            let seed_price = meta.seed_price_cents.max(1);
            let basis = i64::try_from(qty).unwrap_or(1).saturating_mul(seed_price);
            world.mint_stack(
                HOUSE_RETAIL_ACTOR,
                sku,
                qty,
                basis,
                "vault_initial",
                None,
                None,
            )?;
            stock = qty;
        } else {
            let count = range_pick(unique_range.0, unique_range.1, &mut rng).max(1);
            let meta_min = meta.min_float_micro.unwrap_or(0).clamp(0, 1_000_000);
            let meta_max = meta
                .max_float_micro
                .unwrap_or(1_000_000)
                .clamp(0, 1_000_000);
            let (band_min, band_max) = wear_band(meta.wear.as_deref());
            let lo = meta_min.max(band_min).min(1_000_000);
            let hi = meta_max.min(band_max).max(lo);
            for _ in 0..count {
                let float_micro = rng.range_i64(lo, hi.saturating_add(1)).clamp(0, 1_000_000);
                let pattern_seed = rng.next_u32();
                let cost = meta.seed_price_cents.max(1);
                let id = world.mint_instance(
                    HOUSE_RETAIL_ACTOR,
                    sku,
                    float_micro,
                    meta.wear.clone(),
                    meta.edition.clone(),
                    cost,
                    "vault_initial",
                    None,
                    None,
                )?;
                let (tier, label) = pattern_for(world, sku, pattern_seed);
                if let Some(instance) = world.inventory.instances.get_mut(&id) {
                    instance.pattern_seed = Some(pattern_seed);
                    instance.pattern_tier = tier;
                    instance.pattern_label = label;
                }
                stock = stock.saturating_add(1);
            }
        }
        let base_units = world
            .rules
            .vault
            .intake
            .base_target_units
            .get(&meta.liquidity_tier)
            .copied()
            .unwrap_or(6)
            .max(1);
        let target_micro = i64::try_from(base_units)
            .unwrap_or(6)
            .saturating_mul(1_000_000);
        let mut state = SkuVaultState {
            target_units_micro: target_micro,
            demand_bps: 10_000,
            intake_state: IntakeState::Open,
            state_since_ms: now,
            ..SkuVaultState::default()
        };
        // Initial restrictive states are derived deterministically below via
        // the same caps as the tick refresher, without emitting MIB noise.
        let k_soft = i64::try_from(world.rules.vault.intake.k_soft_bps).unwrap_or(13_000);
        let k_hard = i64::try_from(world.rules.vault.intake.k_hard_bps).unwrap_or(20_000);
        let soft = u64::try_from(
            (crate::valuation::mul_div_sat(target_micro, k_soft, 10_000) / 1_000_000).max(1),
        )
        .unwrap_or(1);
        let hard = u64::try_from(
            (crate::valuation::mul_div_sat(target_micro, k_hard, 10_000) / 1_000_000).max(1),
        )
        .unwrap_or(1);
        if stock >= hard {
            state.intake_state = IntakeState::Full;
        } else if stock >= soft {
            state.intake_state = IntakeState::Limited;
        }
        sku_states.insert(sku.clone(), state);
        stock_units.insert(sku.clone(), stock);
    }
    world.vault.skus = sku_states;
    world.vault.stock_units = stock_units;
    world.ensure_vault_meta_initialized();
    // Seed the rich deterministic Trade Desk assortment (separate inventory
    // and sub-wallet from the Retail Book).
    crate::exchange::seed::ensure_trade_desk_assortment(world)?;
    // Aggregate category states without MIB noise.
    let categories: std::collections::BTreeSet<String> = world
        .catalog
        .skus
        .values()
        .map(|meta| meta.category.clone())
        .collect();
    let mut category_states = std::collections::BTreeMap::new();
    for category in categories {
        let state = world.vault_category_state(&category);
        category_states.insert(category, state);
    }
    world.vault.category_states = category_states;
    world.vault.seeded = true;
    Ok(())
}
