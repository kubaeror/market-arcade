//! Deterministic finite-venue account/inventory seeding for legacy bots,
//! contacts and desks.

use std::collections::BTreeSet;

use domain::enums::ContactId;
use domain::rng::StreamRng;

use crate::error::WorldError;
use crate::vault::floats::draw_unique_float_attributes_with_fallback;
use crate::venues::{bot_actor, contact_actor};

use super::data::{
    SECONDARY_BOT_PROFILE, SECONDARY_CONTACT_PROFILE, SECONDARY_DESK_PROFILE, SECONDARY_SEED_LABEL,
    VENUE_BOTS, VENUE_INITIAL_SOURCE, is_desk_contact,
};
use super::util::{fnv1a, select_skus};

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
        let now_ms = world.world_time_ms;
        crate::economy::ensure_funded_venue_seed_account(world, &actor, now_ms)?;
        let (stack_count, unique_count, stack_qty, deep) = if is_desk_contact(contact) {
            SECONDARY_DESK_PROFILE
        } else {
            SECONDARY_CONTACT_PROFILE
        };
        actors.push((actor, stack_count, unique_count, stack_qty, deep));
    }
    for bot in VENUE_BOTS {
        let actor = bot_actor(bot.trim_start_matches("bot_"));
        let now_ms = world.world_time_ms;
        crate::economy::ensure_funded_venue_seed_account(world, &actor, now_ms)?;
        let (stack_count, unique_count, stack_qty, deep) = SECONDARY_BOT_PROFILE;
        actors.push((actor, stack_count, unique_count, stack_qty, deep));
    }
    for (actor, stack_count, unique_count, stack_qty, deep) in actors {
        let mut rng = StreamRng::derive(world.seed, SECONDARY_SEED_LABEL, fnv1a(actor.as_bytes()));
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
            world.mint_stack(&actor, sku, qty, basis, VENUE_INITIAL_SOURCE, None, None)?;
        }
        let mut seen_unique = BTreeSet::new();
        let mut seen_attrs: BTreeSet<(String, i64, u32)> = BTreeSet::new();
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
                let (float_micro, seed) = draw_unique_float_attributes_with_fallback(
                    &mut rng,
                    meta.min_float_micro,
                    meta.max_float_micro,
                    meta.wear.as_deref(),
                    50_000,
                    250_000,
                    |float, seed| seen_attrs.contains(&(sku.clone(), float, seed)),
                );
                let (float_micro, seed) =
                    crate::vault::unique::normalize_unique_attributes(&meta, float_micro, seed);
                seen_attrs.insert((sku.clone(), float_micro, seed));
                let id = world.mint_instance(
                    &actor,
                    sku,
                    float_micro,
                    meta.wear.clone(),
                    meta.edition.clone(),
                    meta.seed_price_cents.max(1),
                    VENUE_INITIAL_SOURCE,
                    None,
                    None,
                )?;
                let (tier, label) = crate::vault::unique::unique_pattern_attributes(
                    &world.catalog,
                    &meta,
                    sku,
                    seed,
                );
                world.apply_instance_attributes(&id, seed, tier, label);
            }
        }
    }
    world.venue_accounts.secondary_seeded = true;
    Ok(())
}
