//! Deterministic partner bot/contact book seeding.

use std::collections::BTreeSet;

use domain::enums::{ContactId, LockKind};
use domain::rng::StreamRng;

use crate::error::WorldError;
use crate::venues::{bot_actor, contact_actor};

use super::data::{
    PARTNER_BOT_PROFILE, PARTNER_CONTACT_PROFILE, PARTNER_DESK_PROFILE, PARTNER_SEED_LABEL,
    PARTNER_SOURCE, PARTNER_UNLOCK_OFFSETS, VENUE_BOTS, is_desk_contact,
};
use super::util::{PartnerUniqueCandidate, fnv1a};

/// Ensures the four legacy exchange bots and contact partners carry rich,
/// deterministic CS.MONEY-like books (stacks, varied unique skins with
/// floats/patterns/applied stickers and a few trade-locked showcase
/// positions). Fresh and legacy worlds both converge here; idempotent, mints
/// only to finite partner actors (never to profiles). Respects the universal
/// partner receive cap because valuation flows through
/// `partner_line_value_cents` on every read.
///
/// # Errors
///
/// Returns inventory validation errors if deterministic stock parameters are
/// malformed.
#[allow(clippy::too_many_lines)]
pub fn ensure_partner_bot_assortment(world: &mut crate::world::World) -> Result<(), WorldError> {
    if world.venue_accounts.partner_bots_assortment_seeded {
        return Ok(());
    }
    let (stackables, unique_meta): (Vec<String>, Vec<PartnerUniqueCandidate>) = {
        let mut stacks: Vec<String> = world
            .catalog
            .skus
            .iter()
            .filter(|(_, meta)| meta.stackable)
            .map(|(id, _)| id.clone())
            .collect();
        stacks.sort();
        let mut uniques: Vec<_> = world
            .catalog
            .skus
            .iter()
            .filter(|(_, meta)| !meta.stackable && meta.wear.is_some())
            .map(|(id, meta)| {
                (
                    id.clone(),
                    meta.category.clone(),
                    meta.wear.clone(),
                    meta.edition.clone(),
                    meta.min_float_micro,
                    meta.max_float_micro,
                )
            })
            .collect();
        uniques.sort_by(|a, b| {
            a.0.cmp(&b.0)
                .then_with(|| a.2.cmp(&b.2))
                .then_with(|| a.3.cmp(&b.3))
        });
        (stacks, uniques)
    };
    if stackables.is_empty() || unique_meta.is_empty() {
        world.venue_accounts.partner_bots_assortment_seeded = true;
        return Ok(());
    }
    let sticker_skus: Vec<String> = {
        let mut list: Vec<String> = stackables
            .iter()
            .filter(|sku| {
                world.catalog.sku(sku).is_some_and(|meta| {
                    world
                        .catalog
                        .base(&meta.base_id)
                        .is_some_and(|base| base.item_type == "sticker")
                })
            })
            .cloned()
            .collect();
        list.sort();
        list
    };
    let mut actors: Vec<(String, usize, usize, u64, usize)> = Vec::new();
    for bot in VENUE_BOTS {
        let (stack_count, unique_count, base_qty, lock_count) = PARTNER_BOT_PROFILE;
        actors.push((
            bot_actor(bot.trim_start_matches("bot_")),
            stack_count,
            unique_count,
            base_qty,
            lock_count,
        ));
    }
    for contact in ContactId::ALL {
        let (stack_count, unique_count, base_qty, lock_count) = if is_desk_contact(contact) {
            PARTNER_DESK_PROFILE
        } else {
            PARTNER_CONTACT_PROFILE
        };
        actors.push((
            contact_actor(contact),
            stack_count,
            unique_count,
            base_qty,
            lock_count,
        ));
    }
    for (actor, stack_count, unique_count, base_qty, lock_count) in actors {
        world.ensure_venue_account(&actor);
        let mut rng = StreamRng::derive(world.seed, PARTNER_SEED_LABEL, fnv1a(actor.as_bytes()));
        let s_len = u64::try_from(stackables.len()).unwrap_or(1).max(1);
        let mut seen_skus = BTreeSet::new();
        for _ in 0..stack_count {
            let mut pick = rng.below(s_len);
            let mut chosen_sku: Option<String> = None;
            for _ in 0..8 {
                if let Some(sku) = stackables.get(usize::try_from(pick).unwrap_or(0))
                    && seen_skus.insert(sku.clone())
                {
                    chosen_sku = Some(sku.clone());
                    break;
                }
                pick = (pick + 1) % s_len;
            }
            let Some(sku) = chosen_sku else {
                continue;
            };
            let meta_price = world
                .catalog
                .sku(&sku)
                .map_or(100, |meta| meta.seed_price_cents.max(1));
            let qty = base_qty + rng.below(40);
            let basis = i64::try_from(qty).unwrap_or(1).saturating_mul(meta_price);
            world.mint_stack(&actor, &sku, qty, basis, PARTNER_SOURCE, None, None)?;
        }
        let u_len = unique_meta.len();
        let offset =
            usize::try_from(rng.below(u64::try_from(u_len).unwrap_or(1).max(1))).unwrap_or(0);
        let mut seen_unique = BTreeSet::new();
        let mut minted_ids: Vec<String> = Vec::with_capacity(unique_count);
        for index in 0..unique_count {
            let raw = index.saturating_mul(u_len) / unique_count.max(1);
            let mut pick = (raw + offset) % u_len;
            while !seen_unique.insert(pick) {
                pick = (pick + 1) % u_len;
            }
            let Some((sku, _category, wear, edition, min_float, max_float)) =
                unique_meta.get(pick).cloned()
            else {
                continue;
            };
            let Some(meta) = world.catalog.sku(&sku).cloned() else {
                continue;
            };
            let min = min_float.unwrap_or(0).clamp(0, 1_000_000);
            let max = max_float.unwrap_or(1_000_000).clamp(min, 1_000_000);
            let float_micro = rng
                .range_i64(min, max.saturating_add(1))
                .clamp(0, 1_000_000);
            let pattern_seed = rng.next_u32();
            let locked = index >= unique_count.saturating_sub(lock_count);
            let unlock_at_ms =
                if locked {
                    Some(world.world_time_ms.saturating_add(
                        PARTNER_UNLOCK_OFFSETS[index % PARTNER_UNLOCK_OFFSETS.len()],
                    ))
                } else {
                    None
                };
            let cost = meta.seed_price_cents.max(1);
            let id = world.mint_instance(
                &actor,
                &sku,
                float_micro,
                wear,
                edition,
                cost,
                PARTNER_SOURCE,
                unlock_at_ms,
                locked.then_some(LockKind::Purchase),
            )?;
            let (tier, label) = crate::vault::pricing::pattern_for(world, &sku, pattern_seed);
            if let Some(instance) = world.inventory.instances.get_mut(&id) {
                instance.pattern_seed = Some(pattern_seed);
                instance.pattern_tier = tier;
                instance.pattern_label = label;
            }
            minted_ids.push(id);
        }
        if !sticker_skus.is_empty() {
            for (index, id) in minted_ids.iter().enumerate() {
                if index % 2 == 1 {
                    continue;
                }
                let slots = 1 + (index / 2) % 3;
                let mut chosen = Vec::with_capacity(slots);
                for _ in 0..slots {
                    let pick = rng.below(u64::try_from(sticker_skus.len()).unwrap_or(1).max(1));
                    if let Some(sticker_sku) = sticker_skus.get(usize::try_from(pick).unwrap_or(0))
                    {
                        chosen.push(sticker_sku.clone());
                    }
                }
                if !chosen.is_empty() {
                    let applied_at_ms = world.world_time_ms;
                    crate::items::stickers::apply_seed_stickers(world, id, &chosen, applied_at_ms)?;
                }
            }
        }
    }
    world.venue_accounts.partner_bots_assortment_seeded = true;
    Ok(())
}
