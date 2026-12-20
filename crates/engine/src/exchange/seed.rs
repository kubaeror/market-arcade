//! Deterministic partner/desk inventory and finite-account seeding.

use std::collections::BTreeSet;

use domain::enums::ContactId;
use domain::rng::StreamRng;

use crate::error::WorldError;
use crate::venues::{bot_actor, contact_actor};

fn fnv1a(bytes: &[u8]) -> u64 {
    let mut hash = 0xCBF2_9CE4_8422_2325u64;
    for byte in bytes {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01B3);
    }
    hash
}

fn select_skus(world: &crate::world::World) -> (Vec<String>, Vec<String>) {
    let mut stackables: Vec<String> = world
        .catalog
        .skus
        .iter()
        .filter(|(_, meta)| meta.stackable)
        .map(|(id, _)| id.clone())
        .collect();
    stackables.sort();
    let mut uniques: Vec<String> = world
        .catalog
        .skus
        .iter()
        .filter(|(_, meta)| !meta.stackable)
        .map(|(id, _)| id.clone())
        .collect();
    uniques.sort();
    (stackables, uniques)
}

/// Seeds deterministic finite partner/desk stock and accounts. Idempotent.
///
/// # Errors
///
/// Returns inventory errors when deterministic stock parameters are invalid.
#[allow(clippy::too_many_lines)]
pub fn seed_secondary_venues(world: &mut crate::world::World) -> Result<(), WorldError> {
    if world.venue_accounts.secondary_seeded {
        return Ok(());
    }
    let (stackables, uniques) = select_skus(world);
    if stackables.is_empty() || uniques.is_empty() {
        world.venue_accounts.secondary_seeded = true;
        return Ok(());
    }
    let mut actors: Vec<(String, usize, usize, u64, bool)> = Vec::new();
    for contact in ContactId::ALL {
        let actor = contact_actor(contact);
        world.ensure_venue_account(&actor);
        let is_desk = matches!(contact, ContactId::MaraVoss | ContactId::ViktorOrlov);
        if is_desk {
            actors.push((actor, 8, 4, 200, true));
        } else {
            actors.push((actor, 3, 2, 12, false));
        }
    }
    for bot in ["bot_collector", "bot_flipper", "bot_whale", "bot_sniper"] {
        let actor = bot_actor(bot.trim_start_matches("bot_"));
        world.ensure_venue_account(&actor);
        actors.push((actor, 4, 3, 20, false));
    }
    for (actor, stack_count, unique_count, stack_qty, deep) in actors {
        let mut rng = StreamRng::derive(world.seed, "venue_seed", fnv1a(actor.as_bytes()));
        let s_len = u64::try_from(stackables.len()).unwrap_or(1).max(1);
        let u_len = u64::try_from(uniques.len()).unwrap_or(1).max(1);
        let mut seen_skus = BTreeSet::new();
        for index in 0..stack_count {
            let pick = if deep {
                u64::try_from(index)
                    .unwrap_or(0)
                    .min(s_len.saturating_sub(1))
            } else {
                rng.below(s_len)
            };
            let Some(sku) = stackables.get(usize::try_from(pick).unwrap_or(0)) else {
                continue;
            };
            if !seen_skus.insert(sku.clone()) {
                continue;
            }
            let meta_price = world
                .catalog
                .sku(sku)
                .map_or(100, |meta| meta.seed_price_cents.max(1));
            let qty = if deep {
                stack_qty.saturating_add(rng.below(100))
            } else {
                stack_qty.saturating_add(rng.below(10))
            }
            .max(1);
            let basis = i64::try_from(qty).unwrap_or(1).saturating_mul(meta_price);
            world.mint_stack(&actor, sku, qty, basis, "venue_initial", None, None)?;
        }
        let mut seen_unique = BTreeSet::new();
        for _ in 0..unique_count {
            let pick = if deep {
                u64::try_from(seen_unique.len()).unwrap_or(0)
            } else {
                rng.below(u_len)
            };
            let Some(sku) = uniques.get(usize::try_from(pick).unwrap_or(0)) else {
                continue;
            };
            if !seen_unique.insert(sku.clone()) {
                continue;
            }
            let Some(meta) = world.catalog.sku(sku).cloned() else {
                continue;
            };
            let count = if deep { 4 } else { 1 };
            for _ in 0..count {
                let min = meta.min_float_micro.unwrap_or(50_000).clamp(0, 1_000_000);
                let max = meta
                    .max_float_micro
                    .unwrap_or(250_000)
                    .clamp(min, 1_000_000);
                let float_micro = rng
                    .range_i64(min, max.saturating_add(1))
                    .clamp(0, 1_000_000);
                let seed = rng.next_u32();
                let id = world.mint_instance(
                    &actor,
                    sku,
                    float_micro,
                    meta.wear.clone(),
                    meta.edition.clone(),
                    meta.seed_price_cents.max(1),
                    "venue_initial",
                    None,
                    None,
                )?;
                let (tier, label) = crate::vault::pricing::pattern_for(world, sku, seed);
                if let Some(instance) = world.inventory.instances.get_mut(&id) {
                    instance.pattern_seed = Some(seed);
                    instance.pattern_tier = tier;
                    instance.pattern_label = label;
                }
            }
        }
    }
    world.venue_accounts.secondary_seeded = true;
    Ok(())
}
