use crate::world::World;

use super::math::{fnv1a, hash_u64};
use super::state::MandateQuoteState;

fn shard_for_sku(world: &World, sku: &str) -> usize {
    let shard_count = usize::try_from(world.rules.simulation.liquidity.desk_shards)
        .unwrap_or(1)
        .max(1);
    let hash = hash_u64(world.seed, "liquidity_shard", fnv1a(sku.as_bytes()));
    usize::try_from(hash % u64::try_from(shard_count).unwrap_or(1)).unwrap_or(0)
}

pub(super) fn eligible_desks(world: &World, sku: &str) -> Vec<usize> {
    let desks_len = world.liquidity.desks.len();
    if desks_len == 0 {
        return Vec::new();
    }
    let config = &world.rules.simulation.liquidity;
    let shard_count = usize::try_from(config.desk_shards).unwrap_or(1).max(1);
    let min_desks = usize::from(config.min_desks_per_sku).max(1).min(desks_len);
    let shard = shard_for_sku(world, sku);
    let start = (shard.saturating_mul(desks_len) / shard_count) % desks_len;
    let group = if desks_len >= shard_count {
        (desks_len / shard_count).max(min_desks)
    } else {
        min_desks
    };
    let count = group.min(desks_len);
    let mut out = Vec::with_capacity(count);
    for offset in 0..count {
        let index = (start + offset) % desks_len;
        if !out.contains(&index) {
            out.push(index);
        }
    }
    let mut fallback = 0usize;
    while out.len() < min_desks && fallback < desks_len {
        let index = (start + fallback) % desks_len;
        if !out.contains(&index) {
            out.push(index);
        }
        fallback += 1;
    }
    out
}

/// Default finite lazy ask capacity for one desk/SKU mandate.
pub(super) fn baseline_lazy_units(world: &World, sku: &str) -> u64 {
    let config = &world.rules.simulation.liquidity;
    let levels = u64::from(config.levels_per_side.max(1));
    let stackable = world.catalog.sku(sku).is_some_and(|meta| meta.stackable);
    if stackable {
        config.max_quote_units.clamp(levels, 100_000)
    } else {
        // Unique SKUs materialize one concrete instance per level; the lazy
        // capacity is the finite number of levels quoted by this desk.
        levels
    }
}

impl World {
    pub(super) fn effective_mandate_schedule(
        &self,
        mandate: Option<MandateQuoteState>,
        current_tick: u64,
    ) -> (u64, u64, u64, u64) {
        let ttl = self.rules.simulation.liquidity.quote_ttl_ticks.max(1);
        let window = (current_tick / ttl).saturating_mul(ttl);
        if let Some(mandate) = mandate
            && mandate.generation > 0
            && current_tick < mandate.expires_tick
            && mandate.issued_tick < mandate.expires_tick
        {
            return (
                mandate.generation,
                mandate.revision,
                mandate.issued_tick,
                mandate.expires_tick,
            );
        }
        let generation = window / ttl + 1;
        if let Some(mandate) = mandate {
            (
                mandate.generation.saturating_add(1).max(generation),
                mandate.revision.saturating_add(1),
                window,
                window.saturating_add(ttl),
            )
        } else {
            (generation, 0, window, window.saturating_add(ttl))
        }
    }

    pub(super) fn base_quote_units(&self, sku: &str, stackable: bool) -> u64 {
        if stackable {
            let tier = self
                .market
                .seed(sku)
                .map_or("medium", |seed| seed.liquidity_tier.as_str());
            match tier {
                "high" => 16_u64,
                "medium" => 8_u64,
                _ => 4_u64,
            }
        } else {
            1_u64
        }
    }
}
