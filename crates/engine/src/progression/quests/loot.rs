//! Deterministic quest/reward loot minting with reward locks and FVM basis.

use std::collections::BTreeSet;

use domain::content::{
    GENERIC_LOOT_MAX_UNIT_FVM_CENTS, GENERIC_LOOT_MAX_WORST_CASE_TOTAL_FVM_CENTS,
    GENERIC_LOOT_MIN_UNIT_FVM_CENTS, LootSpec,
};
use domain::enums::{LockKind, TradePlatform};
use domain::rng::StreamRng;

use super::rewards::LootGrant;
use crate::error::WorldError;
use crate::mib::MibSignal;
use crate::vault::floats::draw_unique_float_attributes;
use crate::world::World;

pub(super) fn fnv1a(bytes: &[u8]) -> u64 {
    let mut hash: u64 = 0xCBF9_9CE4_8422_2325u64;
    for byte in bytes {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01B3);
    }
    hash
}

pub(super) fn cash_multiplier(world: &World, profile_id: &str) -> i64 {
    let key = world
        .profile(profile_id)
        .map_or("standard", |profile| profile.difficulty.as_str());
    world
        .rules
        .difficulties
        .get(key)
        .map_or(1_000_000, |anchors| {
            anchors.quest_cash_reward_multiplier_micro.max(1)
        })
}

/// Maximum possible combined float + pattern attribute premium (bps) for a
/// freshly minted non-stackable unique.
fn max_unique_attribute_premium_bps(world: &World) -> i64 {
    i64::try_from(
        world
            .rules
            .crafting
            .unique_pricing
            .max_attribute_premium_bps(),
    )
    .unwrap_or(0)
}

/// Conservative unit-value bound for generic loot: stackables use FVM as-is;
/// uniques include the maximum possible float/pattern attribute premium that
/// is applied to `instance_value_cents` cost basis at mint time.
fn generic_loot_unit_bound_cents(world: &World, sku: &str, stackable: bool) -> i64 {
    let fvm = world.sku_fvm_cents(sku).max(1);
    if stackable {
        fvm
    } else {
        crate::vault::unique::apply_premium(fvm, max_unique_attribute_premium_bps(world))
    }
}

/// Whether a catalog SKU is inside the bounded generic loot value band.
fn generic_loot_value_in_band(world: &World, sku: &str, stackable: bool) -> bool {
    let bound = generic_loot_unit_bound_cents(world, sku, stackable);
    (GENERIC_LOOT_MIN_UNIT_FVM_CENTS..=GENERIC_LOOT_MAX_UNIT_FVM_CENTS).contains(&bound)
}

/// Resolves a loot spec to a concrete SKU deterministically.
fn resolve_loot_sku(world: &World, spec: &LootSpec, rng: &mut StreamRng) -> Option<(String, bool)> {
    if let Some(sku) = spec.sku.as_deref() {
        let meta = world.catalog.sku(sku)?;
        if !world.is_sku_tradable(sku) {
            return None;
        }
        return Some((sku.to_string(), meta.stackable));
    }
    if let Some(base_id) = spec.base_id.as_deref() {
        let mut candidates: Vec<(&String, bool)> = world
            .catalog
            .skus
            .iter()
            .filter(|(sku, meta)| {
                meta.base_id == base_id
                    && world.is_sku_tradable(sku)
                    && generic_loot_value_in_band(world, sku, meta.stackable)
            })
            .map(|(sku, meta)| (sku, meta.stackable))
            .collect();
        candidates.sort_by(|a, b| a.0.cmp(b.0));
        if candidates.is_empty() {
            return None;
        }
        let index = usize::try_from(rng.below(candidates.len() as u64)).unwrap_or(0);
        let (sku, stackable) = candidates[index.min(candidates.len() - 1)];
        return Some((sku.clone(), stackable));
    }
    let mut candidates: Vec<(&String, bool)> = world
        .catalog
        .skus
        .iter()
        .filter(|(sku, meta)| {
            world.is_sku_tradable(sku)
                && generic_loot_value_in_band(world, sku, meta.stackable)
                && spec
                    .category
                    .as_deref()
                    .is_none_or(|category| meta.category == category)
                && spec
                    .rarity
                    .as_deref()
                    .is_none_or(|rarity| meta.rarity == rarity)
        })
        .map(|(sku, meta)| (sku, meta.stackable))
        .collect();
    if candidates.is_empty() {
        return None;
    }
    candidates.sort_by(|a, b| a.0.cmp(b.0));
    let index = usize::try_from(rng.below(candidates.len() as u64)).unwrap_or(0);
    let (sku, stackable) = candidates[index.min(candidates.len() - 1)];
    Some((sku.clone(), stackable))
}

/// Deterministically mints loot with reward lock 6h × multiplier and cost
/// basis equal to FVM at receipt.
///
/// # Errors
///
/// Returns structured catalog/loot or inventory errors.
#[allow(clippy::too_many_arguments)]
#[allow(clippy::too_many_lines)]
pub fn mint_loot(
    world: &mut World,
    profile_id: &str,
    spec: &LootSpec,
    salt_label: &str,
    salt: u64,
    source: &str,
    now_ms: i64,
) -> Result<LootGrant, WorldError> {
    let mut rng = StreamRng::derive(world.seed, salt_label, salt);
    let (sku, stackable) = resolve_loot_sku(world, spec, &mut rng).ok_or_else(|| {
        WorldError::QuestNotAvailable("loot reward has no eligible catalog item".to_string())
    })?;
    let qty = spec.quantity.max(1);
    if spec.sku.is_none() {
        let unit_bound = generic_loot_unit_bound_cents(world, &sku, stackable);
        let total_bound = unit_bound.saturating_mul(i64::try_from(qty).unwrap_or(i64::MAX));
        if !(GENERIC_LOOT_MIN_UNIT_FVM_CENTS..=GENERIC_LOOT_MAX_UNIT_FVM_CENTS)
            .contains(&unit_bound)
            || total_bound > GENERIC_LOOT_MAX_WORST_CASE_TOTAL_FVM_CENTS
        {
            return Err(WorldError::QuestNotAvailable(format!(
                "generic loot value bound exceeded for `{sku}`"
            )));
        }
    }
    let unlock_at_ms = crate::items::containers::reward_lock_until_ms(world);
    let grant = if stackable {
        let unit_fvm = world.sku_fvm_cents(&sku).max(1);
        let basis = unit_fvm.saturating_mul(i64::try_from(qty).unwrap_or(i64::MAX));
        let locker_id = world.resolve_auto_file_stack_locker(profile_id, &sku, source);
        let stack_id = world.mint_stack_with_metadata(crate::inventory::StackMintSpec {
            owner_id: profile_id.to_string(),
            sku: sku.clone(),
            qty,
            cost_basis_total_cents: basis,
            source: source.to_string(),
            origin_source: source.to_string(),
            unlock_at_ms: Some(unlock_at_ms),
            lock_kind: Some(LockKind::Reward),
            lock_scope: TradePlatform::NonMarket.acquisition_lock_scope(),
            locker_id,
            ..crate::inventory::StackMintSpec::default()
        })?;
        LootGrant {
            sku,
            qty,
            instance_id: None,
            stack_id: Some(stack_id),
            cost_basis_cents: basis,
            unlock_at_ms,
        }
    } else {
        let meta = world
            .catalog
            .sku(&sku)
            .cloned()
            .ok_or_else(|| WorldError::InvalidSku(sku.clone()))?;
        let mut seen_attrs: BTreeSet<(i64, u32)> = world
            .inventory
            .instances
            .values()
            .filter(|instance| instance.sku == sku)
            .filter_map(|instance| {
                instance
                    .pattern_seed
                    .map(|seed| (instance.float_micro, seed))
            })
            .collect();
        let (float_micro, pattern_seed) = draw_unique_float_attributes(
            &mut rng,
            meta.min_float_micro,
            meta.max_float_micro,
            meta.wear.as_deref(),
            |float, seed| seen_attrs.contains(&(float, seed)),
        );
        let (float_micro, pattern_seed) =
            crate::vault::unique::normalize_unique_attributes(&meta, float_micro, pattern_seed);
        seen_attrs.insert((float_micro, pattern_seed));
        let wear = meta.wear.clone();
        let edition = meta.edition.clone();
        let instance_id = world.mint_instance_scoped(
            profile_id,
            &sku,
            float_micro,
            wear,
            edition,
            0,
            source,
            Some(unlock_at_ms),
            Some(LockKind::Reward),
            TradePlatform::NonMarket.acquisition_lock_scope(),
        )?;
        let (tier, label) = crate::vault::unique::unique_pattern_attributes(
            &world.catalog,
            &meta,
            &sku,
            pattern_seed,
        );
        world.apply_instance_attributes(&instance_id, pattern_seed, tier, label);
        let basis = world
            .inventory
            .instances
            .get(&instance_id)
            .map_or(world.sku_fvm_cents(&sku).max(1), |instance| {
                crate::vault::pricing::instance_value_cents(world, instance).max(1)
            });
        if let Some(instance) = world.inventory.instances.get_mut(&instance_id) {
            instance.cost_basis_cents = basis;
        }
        let _ = world.auto_file_instance(profile_id, &instance_id);
        LootGrant {
            sku,
            qty: 1,
            instance_id: Some(instance_id),
            stack_id: None,
            cost_basis_cents: basis,
            unlock_at_ms,
        }
    };
    crate::progression::emit_progression_signal(
        world,
        MibSignal::SupplyChange {
            sku: grant.sku.clone(),
            delta_qty: i64::try_from(grant.qty).unwrap_or(i64::MAX),
            source: source.to_string(),
            related_id: grant.instance_id.clone().or_else(|| grant.stack_id.clone()),
        },
    );
    crate::progression::emit_progression_signal(
        world,
        MibSignal::DemandSignal {
            sku: Some(grant.sku.clone()),
            qty: grant.qty,
            gross_cents: grant.cost_basis_cents,
            side: None,
            source: source.to_string(),
            strength_bps: 1_000,
        },
    );
    let _ = now_ms;
    Ok(grant)
}
