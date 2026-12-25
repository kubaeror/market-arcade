//! Deterministic Trade Desk assortment seeding/backfill.

use std::collections::BTreeSet;

use domain::enums::LockKind;
use domain::rng::StreamRng;

use crate::error::WorldError;
use crate::vault::floats::draw_unique_float_attributes;

use super::data::{
    TRADE_DESK_CATEGORY_TARGETS, TRADE_DESK_SOURCE, TRADE_DESK_STACK_SEED, TRADE_DESK_UNIQUE_SEED,
    TRADE_DESK_UNLOCK_OFFSETS,
};
use super::util::{CandidateUnique, PlannedUnique, fnv1a};

/// Bounded Trade Desk stackable shelf in large-catalog virtual mode.
const VIRTUAL_TRADE_DESK_STACK_LIMIT: usize = 256;

fn trade_desk_stackables(world: &crate::world::World) -> Vec<(String, String, i64)> {
    let mut stackables: Vec<(String, String, i64)> = world
        .catalog
        .skus
        .iter()
        .filter(|(id, meta)| meta.stackable && world.is_sku_tradable(id))
        .map(|(id, meta)| {
            (
                id.clone(),
                meta.base_id.clone(),
                meta.seed_price_cents.max(1),
            )
        })
        .collect();
    stackables.sort_by(|a, b| a.0.cmp(&b.0));
    stackables
}

fn seed_missing_trade_desk_stacks(
    world: &mut crate::world::World,
    actor: &str,
    stackables: &[(String, String, i64)],
) -> Result<(), WorldError> {
    let existing_stack_skus: BTreeSet<String> = world
        .inventory
        .stacks
        .values()
        .filter(|stack| stack.owner_id == actor && stack.qty > 0)
        .map(|stack| stack.sku.clone())
        .collect();
    // In large-catalog virtual mode keep the Trade Desk stackable shelf
    // bounded instead of minting every stackable SKU (Vault supply itself is
    // virtual); curated worlds keep the full shelf unchanged.
    let bounded: Vec<(String, String, i64)> = if world.vault_virtual_stock_enabled()
        && stackables.len() > VIRTUAL_TRADE_DESK_STACK_LIMIT
    {
        (0..VIRTUAL_TRADE_DESK_STACK_LIMIT)
            .filter_map(|index| {
                let pick = index.saturating_mul(stackables.len()) / VIRTUAL_TRADE_DESK_STACK_LIMIT;
                stackables.get(pick).cloned()
            })
            .collect()
    } else {
        stackables.to_vec()
    };
    for (sku, _, seed_price) in &bounded {
        if existing_stack_skus.contains(sku) {
            continue;
        }
        let mut rng = StreamRng::derive(world.seed, TRADE_DESK_STACK_SEED, fnv1a(sku.as_bytes()));
        let qty = 3 + rng.below(38);
        let basis = i64::try_from(qty).unwrap_or(1).saturating_mul(*seed_price);
        world.mint_stack(actor, sku, qty, basis, TRADE_DESK_SOURCE, None, None)?;
    }
    Ok(())
}

/// Backfills newly added stackable catalog coverage on an already-seeded
/// Trade Desk without re-running unique showcase seeding. This keeps sold or
/// removed showcase uniques from being re-minted while still covering
/// genuine structural catalog expansion (and legacy snapshots with unknown
/// catalog structure).
///
/// # Errors
///
/// Returns inventory validation errors if deterministic stock parameters are
/// malformed.
pub fn backfill_trade_desk_assortment(world: &mut crate::world::World) -> Result<(), WorldError> {
    if !world.venue_accounts.trade_desk_assortment_seeded {
        return ensure_trade_desk_assortment(world);
    }
    let actor = crate::venues::trade_desk_actor().to_string();
    let stackables = trade_desk_stackables(world);
    seed_missing_trade_desk_stacks(world, &actor, &stackables)
}

/// Ensures the Trade Desk holds a rich deterministic assortment: every
/// stackable catalog SKU (stickers, cases/capsules, keys, collectibles) plus
/// varied unique skin variants across knives, gloves, pistols, rifles, SMGs
/// and heavy weapons, with deterministic floats, patterns, applied stickers
/// and a small set of trade-locked showcase positions. Backfills legacy worlds
/// that only carry the old starter stock without removing existing inventory
/// or minting anything to profiles. Idempotent.
///
/// # Errors
///
/// Returns inventory validation errors if deterministic stock parameters are
/// malformed.
#[allow(clippy::too_many_lines)]
pub fn ensure_trade_desk_assortment(world: &mut crate::world::World) -> Result<(), WorldError> {
    if world.venue_accounts.trade_desk_assortment_seeded {
        return Ok(());
    }
    let actor = crate::venues::trade_desk_actor().to_string();
    let stackables = trade_desk_stackables(world);
    seed_missing_trade_desk_stacks(world, &actor, &stackables)?;
    let sticker_skus: Vec<String> = stackables
        .iter()
        .filter(|(_, base_id, _)| {
            world
                .catalog
                .base(base_id)
                .is_some_and(|base| base.item_type == "sticker")
        })
        .map(|(id, _, _)| id.clone())
        .collect();

    let mut planned: Vec<PlannedUnique> = Vec::new();
    for (category, target) in TRADE_DESK_CATEGORY_TARGETS {
        let mut list: Vec<CandidateUnique> = world
            .catalog
            .skus
            .iter()
            .filter(|(id, meta)| {
                !meta.stackable
                    && world.is_sku_tradable(id)
                    && meta.category == category
                    && (world.vault_virtual_stock_enabled() || meta.wear.is_some())
            })
            .map(|(id, meta)| {
                (
                    id.clone(),
                    meta.wear.clone(),
                    meta.edition.clone(),
                    meta.min_float_micro,
                    meta.max_float_micro,
                )
            })
            .collect();
        list.sort_by(|a, b| a.0.cmp(&b.0));
        let len = list.len();
        if len == 0 {
            continue;
        }
        let take = target.min(len);
        let mut chosen = BTreeSet::new();
        for index in 0..take {
            let raw = index.saturating_mul(len) / take;
            let mut pick = raw.min(len.saturating_sub(1));
            while !chosen.insert(pick) {
                pick = (pick + 1) % len;
            }
            let (sku, wear, edition, min_float, max_float) = list[pick].clone();
            planned.push((
                sku,
                category.to_string(),
                wear,
                edition,
                min_float,
                max_float,
            ));
        }
    }

    let locked_start = planned
        .len()
        .saturating_sub(TRADE_DESK_UNLOCK_OFFSETS.len());
    // A legacy world seeded from an older catalog already carries its full
    // unique showcase set; only add stackable SKUs that were missing, else a
    // catalog upgrade would append a second unique set on top of the old one.
    let existing_uniques = world
        .inventory
        .instances
        .values()
        .filter(|instance| instance.owner_id == actor)
        .count();
    let planned_uniques = if existing_uniques >= planned.len() {
        Vec::new()
    } else {
        planned
    };
    let mut seen_unique_attrs: BTreeSet<(String, i64, u32)> = BTreeSet::new();
    for (index, (sku, _category, wear, edition, min_float, max_float)) in
        planned_uniques.into_iter().enumerate()
    {
        let Some(meta) = world.catalog.sku(&sku).cloned() else {
            continue;
        };
        let mut rng = StreamRng::derive(
            world.seed,
            TRADE_DESK_UNIQUE_SEED,
            fnv1a(format!("{sku}:{index}").as_bytes()),
        );
        let (float_micro, pattern_seed) = draw_unique_float_attributes(
            &mut rng,
            min_float.or(meta.min_float_micro),
            max_float.or(meta.max_float_micro),
            wear.as_deref().or(meta.wear.as_deref()),
            |float, seed| seen_unique_attrs.contains(&(sku.clone(), float, seed)),
        );
        let (float_micro, pattern_seed) =
            crate::vault::unique::normalize_unique_attributes(&meta, float_micro, pattern_seed);
        seen_unique_attrs.insert((sku.clone(), float_micro, pattern_seed));
        let locked = index >= locked_start;
        let unlock_at_ms = if locked {
            Some(
                world
                    .world_time_ms
                    .saturating_add(TRADE_DESK_UNLOCK_OFFSETS[index - locked_start]),
            )
        } else {
            None
        };
        // Dedupe by the deterministic content key (not unlock_at_ms, which
        // depends on world time) so retrying after a partial failure at a
        // later world time never duplicates locked instances.
        let exists = world.inventory.instances.values().any(|instance| {
            instance.owner_id == actor
                && instance.sku == sku
                && instance.float_micro == float_micro
                && instance.edition == edition
                && instance.wear == wear
                && instance.pattern_seed == Some(pattern_seed)
        });
        if exists {
            continue;
        }
        let cost = meta.seed_price_cents.max(1);
        let id = world.mint_instance(
            &actor,
            &sku,
            float_micro,
            wear,
            edition,
            cost,
            TRADE_DESK_SOURCE,
            unlock_at_ms,
            locked.then_some(LockKind::Purchase),
        )?;
        let (tier, label) = crate::vault::unique::unique_pattern_attributes(
            &world.catalog,
            &meta,
            &sku,
            pattern_seed,
        );
        world.apply_instance_attributes(&id, pattern_seed, tier, label);
        let sticker_slots = if index % 2 == 0 && !sticker_skus.is_empty() {
            1 + (index / 2) % 4
        } else {
            0
        };
        let mut chosen = Vec::with_capacity(sticker_slots);
        for _ in 0..sticker_slots {
            let pick = rng.below(u64::try_from(sticker_skus.len()).unwrap_or(1).max(1));
            if let Some(sticker_sku) = sticker_skus.get(usize::try_from(pick).unwrap_or(0)) {
                chosen.push(sticker_sku.clone());
            }
        }
        if !chosen.is_empty() {
            let applied_at_ms = world.world_time_ms;
            crate::items::stickers::apply_seed_stickers(world, &id, &chosen, applied_at_ms)?;
        }
    }
    world.venue_accounts.trade_desk_assortment_seeded = true;
    Ok(())
}
