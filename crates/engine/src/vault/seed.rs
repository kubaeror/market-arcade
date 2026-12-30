//! Deterministic initial VAULT730 Retail Book stock, Trade Desk Book stock and
//! House Treasury account initialization from config.
//!
//! Curated eager seeding uses catalog heuristic prices. An optional boot
//! `PriceBook` applies after this seeding and does not re-seed concrete curated
//! stock; full-catalog production worlds are virtual and derive stock from the
//! applied effective references.

use domain::catalog::Catalog;
use domain::rng::StreamRng;

use crate::error::WorldError;
use crate::util::fnv1a;
use crate::vault::floats::draw_unique_float_attributes;
use crate::vault::state::{HOUSE_RETAIL_ACTOR, IntakeState, SkuVaultState};
use crate::vault::supply::{
    LIMITED_CONTAINER_STOCK_UNITS, STICKER_CATEGORY, STICKER_STACKABLE_FALLBACK_RANGE,
    fallback_effective_units, is_limited_container_sku,
};
use crate::vault::unique::sku_is_floatless_unique;
use crate::vault::virtual_stock::target_units_micro_for_sku;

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
        treasury.reserve_cents = 0;
        treasury.external_inflows_cents = 0;
    }
    world.vault.house.trade_desk.cash_cents = 0;
    world.vault.house.retail.cash_cents = 0;
    let now_ms = world.world_time_ms;
    crate::economy::fund_external_contribution(
        world,
        crate::vault::state::HOUSE_TREASURY_ACTOR,
        domain::enums::Wallet::Vault,
        target,
        crate::economy::ExternalFundingKind::HouseSeed,
        Some("vault_house_seed:treasury".to_string()),
        "House Treasury initial capital",
        now_ms,
    )?;
    crate::economy::fund_external_contribution(
        world,
        crate::vault::state::HOUSE_RETAIL_ACTOR,
        domain::enums::Wallet::Vault,
        target / 10,
        crate::economy::ExternalFundingKind::HouseSeed,
        Some("vault_house_seed:retail".to_string()),
        "Retail Book initial working capital",
        now_ms,
    )?;
    crate::economy::fund_external_contribution(
        world,
        crate::vault::state::HOUSE_TRADE_DESK_ACTOR,
        domain::enums::Wallet::Vault,
        target / 10,
        crate::economy::ExternalFundingKind::HouseSeed,
        Some("vault_house_seed:trade_desk".to_string()),
        "Trade Desk initial working capital",
        now_ms,
    )?;
    if world.vault_virtual_stock_enabled() {
        // Large/full catalog mode: derive deterministic supply lazily on
        // demand instead of materializing per-SKU concrete house stock and
        // huge `vault.skus` / `vault.stock_units` maps.
        world.vault.skus.clear();
        world.vault.stock_units.clear();
        world.ensure_vault_meta_initialized();
        crate::exchange::seed::ensure_trade_desk_assortment(world)?;
        world.vault.category_states = world
            .vault_all_category_statuses()
            .into_iter()
            .map(|(category, status)| (category, status.state))
            .collect();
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
        // Keys stay sellable at normal price; collectibles and souvenir-only
        // stickers are never stocked or listed in Vault retail.
        if !world.is_sku_retail_sellable(sku) {
            continue;
        }
        let mut rng = StreamRng::derive(world.seed, "vault_seed", fnv1a(sku.as_bytes()));
        // Curated eager seeding uses the catalog heuristic price: an optional
        // boot PriceBook applies after seeding and does not re-seed concrete
        // curated stock. Full-catalog production worlds are virtual and derive
        // stock from the applied effective references instead.
        let price_cents = meta.seed_price_cents.max(1);
        let rarity_tier = world.catalog.sku_rarity_tier(&meta);
        let mut stock = 0u64;
        if is_limited_container_sku(sku, meta.stackable, &meta.category) {
            let qty = LIMITED_CONTAINER_STOCK_UNITS;
            let basis = i64::try_from(qty).unwrap_or(1).saturating_mul(price_cents);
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
        } else if meta.stackable {
            let (low, high) = if meta.category == STICKER_CATEGORY {
                STICKER_STACKABLE_FALLBACK_RANGE
            } else {
                stack_range
            };
            let raw = range_pick(low, high, &mut rng).max(1);
            let qty = fallback_effective_units(raw, true, &meta.category, price_cents, rarity_tier);
            let basis = i64::try_from(qty).unwrap_or(1).saturating_mul(price_cents);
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
            let raw_count = range_pick(unique_range.0, unique_range.1, &mut rng).max(1);
            let count = fallback_effective_units(
                raw_count,
                false,
                &meta.category,
                price_cents,
                rarity_tier,
            )
            .max(1);
            let floatless = sku_is_floatless_unique(&meta);
            let mut seen_attrs = std::collections::BTreeSet::new();
            for _ in 0..count {
                let (float_micro, pattern_seed) = if floatless {
                    (0, 0)
                } else {
                    let attrs = draw_unique_float_attributes(
                        &mut rng,
                        meta.min_float_micro,
                        meta.max_float_micro,
                        meta.wear.as_deref(),
                        |float, seed| seen_attrs.contains(&(float, seed)),
                    );
                    seen_attrs.insert(attrs);
                    attrs
                };
                let cost = price_cents;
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
                let (tier, label) = crate::vault::unique::unique_pattern_attributes(
                    &world.catalog,
                    &meta,
                    sku,
                    pattern_seed,
                );
                world.apply_instance_attributes(&id, pattern_seed, tier, label);
                stock = stock.saturating_add(1);
            }
        }
        let target_micro = target_units_micro_for_sku(
            &world.rules.vault,
            world.seed,
            sku,
            meta.stackable,
            &meta.category,
            price_cents,
            rarity_tier,
            None,
        );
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
