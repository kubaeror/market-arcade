//! Deterministic partner/desk inventory and finite-account seeding.

use std::collections::BTreeSet;

use domain::enums::ContactId;
use domain::rng::StreamRng;

use crate::error::WorldError;
use crate::venues::{bot_actor, contact_actor};
use domain::enums::LockKind;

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
    let existing_stack_skus: BTreeSet<String> = world
        .inventory
        .stacks
        .values()
        .filter(|stack| stack.owner_id == actor && stack.qty > 0)
        .map(|stack| stack.sku.clone())
        .collect();
    let mut stackables: Vec<(String, String, i64)> = world
        .catalog
        .skus
        .iter()
        .filter(|(_, meta)| meta.stackable)
        .map(|(id, meta)| {
            (
                id.clone(),
                meta.base_id.clone(),
                meta.seed_price_cents.max(1),
            )
        })
        .collect();
    stackables.sort_by(|a, b| a.0.cmp(&b.0));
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
    for (sku, _, seed_price) in &stackables {
        if existing_stack_skus.contains(sku) {
            continue;
        }
        let mut rng = StreamRng::derive(world.seed, "trade_desk_stack", fnv1a(sku.as_bytes()));
        let qty = 3 + rng.below(38);
        let basis = i64::try_from(qty).unwrap_or(1).saturating_mul(*seed_price);
        world.mint_stack(&actor, sku, qty, basis, "trade_desk_assortment", None, None)?;
    }

    let category_targets: [(&str, usize); 6] = [
        ("knives", 10),
        ("gloves", 8),
        ("pistols", 10),
        ("rifles", 12),
        ("smgs", 8),
        ("heavy", 8),
    ];
    let mut planned: Vec<(
        String,
        String,
        Option<String>,
        Option<String>,
        Option<i64>,
        Option<i64>,
    )> = Vec::new();
    for (category, target) in category_targets {
        let mut list: Vec<(
            String,
            Option<String>,
            Option<String>,
            Option<i64>,
            Option<i64>,
        )> = world
            .catalog
            .skus
            .iter()
            .filter(|(_, meta)| !meta.stackable && meta.category == category && meta.wear.is_some())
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

    let unlock_offsets = [
        42 * 60_000i64,
        14 * 3_600_000,
        2 * 86_400_000,
        3 * 86_400_000,
    ];
    let locked_start = planned.len().saturating_sub(unlock_offsets.len());
    for (index, (sku, _category, wear, edition, min_float, max_float)) in
        planned.into_iter().enumerate()
    {
        let Some(meta) = world.catalog.sku(&sku).cloned() else {
            continue;
        };
        let mut rng = StreamRng::derive(
            world.seed,
            "trade_desk_unique",
            fnv1a(format!("{sku}:{index}").as_bytes()),
        );
        let min = min_float.unwrap_or(0).clamp(0, 1_000_000);
        let max = max_float.unwrap_or(1_000_000).clamp(min, 1_000_000);
        let (band_min, band_max) = crate::vault::pricing::wear_band(wear.as_deref());
        let lo = min.max(band_min).min(1_000_000);
        let hi = max.min(band_max).max(lo).min(1_000_000);
        let float_micro = rng.range_i64(lo, hi.saturating_add(1)).clamp(0, 1_000_000);
        let pattern_seed = rng.next_u32();
        let locked = index >= locked_start;
        let unlock_at_ms = if locked {
            Some(
                world
                    .world_time_ms
                    .saturating_add(unlock_offsets[index - locked_start]),
            )
        } else {
            None
        };
        let exists = world.inventory.instances.values().any(|instance| {
            instance.owner_id == actor
                && instance.sku == sku
                && instance.float_micro == float_micro
                && instance.edition == edition
                && instance.wear == wear
                && instance.pattern_seed == Some(pattern_seed)
                && instance.unlock_at_ms == unlock_at_ms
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
            "trade_desk_assortment",
            unlock_at_ms,
            locked.then_some(LockKind::Purchase),
        )?;
        let (tier, label) = crate::vault::pricing::pattern_for(world, &sku, pattern_seed);
        let sticker_slots = if index % 2 == 0 && !sticker_skus.is_empty() {
            1 + (index / 2) % 4
        } else {
            0
        };
        let mut applied = Vec::with_capacity(sticker_slots);
        for slot in 0..sticker_slots {
            let pick = rng.below(u64::try_from(sticker_skus.len()).unwrap_or(1).max(1));
            let sticker_sku = sticker_skus
                .get(usize::try_from(pick).unwrap_or(0))
                .cloned()
                .unwrap_or_else(|| "sticker-34_stack".to_string());
            let sticker_cost = world
                .catalog
                .sku(&sticker_sku)
                .map_or(1, |sticker| sticker.seed_price_cents.max(1));
            applied.push(crate::inventory::AppliedSticker {
                slot: u8::try_from(slot).unwrap_or(0),
                sticker_sku,
                applied_at_ms: world.world_time_ms,
                cost_basis_cents: sticker_cost,
            });
        }
        if let Some(instance) = world.inventory.instances.get_mut(&id) {
            instance.pattern_seed = Some(pattern_seed);
            instance.pattern_tier = tier;
            instance.pattern_label = label;
            instance.stickers = applied;
        }
    }
    world.venue_accounts.trade_desk_assortment_seeded = true;
    Ok(())
}
