//! Deterministic partner bot/contact book seeding.

use std::collections::{BTreeMap, BTreeSet};

use domain::enums::{ContactId, LockKind};
use domain::rng::StreamRng;

use crate::error::WorldError;
use crate::vault::floats::draw_unique_float_attributes;
use crate::venues::{bot_actor, contact_actor};

use super::data::{
    PARTNER_BOT_PROFILE, PARTNER_CONTACT_PROFILE, PARTNER_DESK_PROFILE, PARTNER_SEED_LABEL,
    PARTNER_SOURCE, PARTNER_UNLOCK_OFFSETS, VENUE_BOTS, is_desk_contact,
};
use super::util::{PartnerUniqueCandidate, fnv1a};

type ExistingUniqueKey = (String, i64, Option<String>, Option<String>, u32);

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
            .filter(|(id, meta)| meta.stackable && world.is_sku_tradable(id))
            .map(|(id, _)| id.clone())
            .collect();
        stacks.sort();
        let mut uniques: Vec<_> = world
            .catalog
            .skus
            .iter()
            .filter(|(id, meta)| {
                !meta.stackable
                    && world.is_sku_tradable(id)
                    && (world.vault_virtual_stock_enabled() || meta.wear.is_some())
            })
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
        let now_ms = world.world_time_ms;
        crate::economy::ensure_funded_venue_seed_account(world, &actor, now_ms)?;
        let mut rng = StreamRng::derive(world.seed, PARTNER_SEED_LABEL, fnv1a(actor.as_bytes()));
        let existing_stack_skus: BTreeSet<String> = world
            .inventory
            .stacks
            .values()
            .filter(|stack| {
                stack.owner_id == actor && stack.source == PARTNER_SOURCE && stack.qty > 0
            })
            .map(|stack| stack.sku.clone())
            .collect();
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
            // Content-key idempotence scoped to this seeder: a retry after a
            // partial seed failure or a reset flag must not add a second stack
            // for the same SKU, while legacy/venue_initial stock is preserved
            // and the fresh-world plan (176 stacks) is unchanged. All RNG
            // draws still happen so fresh-world output is unchanged.
            if existing_stack_skus.contains(&sku) {
                continue;
            }
            world.mint_stack(&actor, &sku, qty, basis, PARTNER_SOURCE, None, None)?;
        }
        let existing_unique_ids: BTreeMap<ExistingUniqueKey, String> = world
            .inventory
            .instances
            .values()
            .filter(|instance| instance.owner_id == actor && instance.source == PARTNER_SOURCE)
            .filter_map(|instance| {
                instance.pattern_seed.map(|pattern_seed| {
                    (
                        (
                            instance.sku.clone(),
                            instance.float_micro,
                            instance.wear.clone(),
                            instance.edition.clone(),
                            pattern_seed,
                        ),
                        instance.id.clone(),
                    )
                })
            })
            .collect();
        let u_len = unique_meta.len();
        let offset =
            usize::try_from(rng.below(u64::try_from(u_len).unwrap_or(1).max(1))).unwrap_or(0);
        let mut seen_unique = BTreeSet::new();
        let mut seen_attrs: BTreeSet<(String, i64, u32)> = BTreeSet::new();
        let mut instance_ids: Vec<String> = Vec::with_capacity(unique_count);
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
            let (float_micro, pattern_seed) = draw_unique_float_attributes(
                &mut rng,
                min_float,
                max_float,
                wear.as_deref(),
                |float, seed| seen_attrs.contains(&(sku.clone(), float, seed)),
            );
            let (float_micro, pattern_seed) =
                crate::vault::unique::normalize_unique_attributes(&meta, float_micro, pattern_seed);
            seen_attrs.insert((sku.clone(), float_micro, pattern_seed));
            let locked = index >= unique_count.saturating_sub(lock_count);
            let unlock_at_ms =
                if locked {
                    Some(world.world_time_ms.saturating_add(
                        PARTNER_UNLOCK_OFFSETS[index % PARTNER_UNLOCK_OFFSETS.len()],
                    ))
                } else {
                    None
                };
            let content_key = (
                sku.clone(),
                float_micro,
                wear.clone(),
                edition.clone(),
                pattern_seed,
            );
            let id = if let Some(existing_id) = existing_unique_ids.get(&content_key) {
                existing_id.clone()
            } else {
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
                let (tier, label) = crate::vault::unique::unique_pattern_attributes(
                    &world.catalog,
                    &meta,
                    &sku,
                    pattern_seed,
                );
                world.apply_instance_attributes(&id, pattern_seed, tier, label);
                id
            };
            instance_ids.push(id);
        }
        if !sticker_skus.is_empty() {
            // Draw sticker plans for every position in the original order even
            // when an instance already exists, so retries keep the same RNG
            // sequence and only fill an existing instance that has none yet.
            for (index, id) in instance_ids.iter().enumerate() {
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
                if chosen.is_empty() {
                    continue;
                }
                let needs_stickers = world.inventory.instances.get(id).is_some_and(|instance| {
                    crate::items::stickers::sticker_slots_for_sku(&world.catalog, &instance.sku) > 0
                        && crate::items::stickers::legal_stickers(world, instance).is_empty()
                });
                if needs_stickers {
                    let applied_at_ms = world.world_time_ms;
                    crate::items::stickers::apply_seed_stickers(world, id, &chosen, applied_at_ms)?;
                }
            }
        }
    }
    world.venue_accounts.partner_bots_assortment_seeded = true;
    Ok(())
}
