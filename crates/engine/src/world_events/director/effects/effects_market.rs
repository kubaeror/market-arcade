//! Event-kind effect helpers for market/stock flash events (split from
//! `effects_kinds.rs` without behavior changes).

use domain::rng::StreamRng;

use super::super::super::content::{param_i64, param_range_i64};
use super::super::super::state::{EventEffects, WorldEvent};
use crate::mib::MibSignal;
use crate::vault::state::HOUSE_RETAIL_ACTOR;
use crate::world::World;

/// Remaining global promo slots for an event-created promo (bounded by the
/// live `promos.max_concurrent` cap and, for clearance promos, the live
/// `promos.max_clearance_concurrent` cap).
pub(super) fn event_promo_capacity(world: &World, now_ms: i64, clearance: bool) -> usize {
    let max_concurrent = usize::from(world.rules.promos.max_concurrent.max(1));
    let mut capacity = max_concurrent.saturating_sub(world.vault_live_promo_count(now_ms));
    if clearance {
        let max_clearance = usize::from(world.rules.promos.max_clearance_concurrent.max(1));
        let active_clearance = world
            .vault
            .promos
            .iter()
            .filter(|promo| {
                promo.is_active(now_ms)
                    && promo.kind == "clearance"
                    && world.is_sku_promo_eligible(&promo.sku)
            })
            .count();
        capacity = capacity.min(max_clearance.saturating_sub(active_clearance));
    }
    capacity
}

pub(super) fn vault_clearance_sale(
    world: &mut World,
    event: &WorldEvent,
    rng: &mut StreamRng,
    effects: &mut EventEffects,
    targets: &mut Vec<String>,
    summary: &mut String,
) {
    let params = event.params.clone();

    let range = param_range_i64(&params, "discount_range_bps").unwrap_or((1_500, 4_500));
    let duration = event
        .end_at_ms
        .saturating_sub(event.start_at_ms)
        .max(3_600_000);
    let capacity = event_promo_capacity(world, event.start_at_ms, true).min(3);
    let mut candidates: Vec<String> = world
        .vault_clearance_candidates()
        .into_iter()
        .map(|c| c.sku)
        .filter(|sku| world.is_sku_promo_eligible(sku))
        .collect();
    if candidates.is_empty() {
        let cats = vec!["cases_capsules".to_string(), "rifles".to_string()];
        candidates = world
            .pick_skus(rng, &cats, 5, None)
            .into_iter()
            .filter(|sku| {
                world.is_sku_promo_eligible(sku)
                    && !world.vault_finite_or_scarce_supply(sku)
                    && world.vault_purchasable_stock_units(sku) > 0
            })
            .collect();
    }
    for sku in candidates.into_iter().take(capacity) {
        if world.vault_finite_or_scarce_supply(&sku) {
            continue;
        }
        let purchasable = world.vault_purchasable_stock_units(&sku);
        if purchasable == 0 {
            continue;
        }
        let discount = rng
            .range_i64(range.0, range.1.saturating_add(1))
            .clamp(100, 9_000);
        let qty = purchasable.clamp(1, 200);
        if let Ok(promo) = world.create_vault_promo(
            &sku,
            "clearance",
            u64::try_from(discount).unwrap_or(1_500),
            qty,
            event.start_at_ms,
            event.start_at_ms.saturating_add(duration),
        ) {
            effects.promo_ids.push(promo.id.clone());
            targets.push(sku);
        }
    }
    effects.attention_bps = 4_000;
    effects.demand_bps = 2_500;
    effects.flags.push("vault_clearance_sale".to_string());
    *summary = format!(
        "VAULT730 cleared overstock across {} SKUs with deep discounts.",
        targets.len()
    );
}

pub(super) fn capsule_flood(
    world: &mut World,
    event: &WorldEvent,
    event_id: &str,
    rng: &mut StreamRng,
    effects: &mut EventEffects,
    targets: &mut Vec<String>,
    summary: &mut String,
) {
    let params = event.params.clone();

    let multiplier = param_i64(&params, "drop_rate_multiplier_micro").unwrap_or(3_000_000);
    let cats = vec!["cases_capsules".to_string()];
    let mut picked = world.pick_skus(rng, &cats, 4, None);
    picked.retain(|sku| {
        world.is_sku_tradable(sku) && world.catalog.sku(sku).is_some_and(|m| m.stackable)
    });
    picked.truncate(3);
    let base_qty = (multiplier / 1_000_000).clamp(1, 6).saturating_mul(30);
    let now = event.start_at_ms;
    for sku in picked {
        if world.vault_finite_or_scarce_supply(&sku) {
            // Finite/scarce/price-capped and limited supplies must not be
            // restocked by events.
            continue;
        }
        let Some(meta) = world.catalog.sku(&sku).cloned() else {
            continue;
        };
        let current_stock = world.vault_stock_units(&sku);
        let hard_cap = world.vault_hard_cap_units(&sku);
        let sku_room = hard_cap.saturating_sub(current_stock).saturating_sub(1);
        if sku_room == 0 {
            continue;
        }
        let unit_value = world.sku_fvm_cents(&sku).max(1);
        let category_room = world.vault_category_supply_headroom_units(&meta.category, unit_value);
        if category_room == 0 {
            continue;
        }
        let qty = u64::try_from(base_qty)
            .unwrap_or(30)
            .clamp(1, 120)
            .min(sku_room)
            .min(category_room);
        if qty == 0 {
            continue;
        }
        let basis = meta
            .seed_price_cents
            .max(1)
            .saturating_mul(i64::try_from(qty).unwrap_or(1));
        if world
            .mint_stack(
                HOUSE_RETAIL_ACTOR,
                &sku,
                qty,
                basis,
                "event_capsule_flood",
                None,
                None,
            )
            .is_ok()
        {
            world.vault_adjust_stock(&sku, i64::try_from(qty).unwrap_or(0));
            let _ = world.refresh_vault_intake_sku(&sku, now);
            if let Some(meta_inner) = world.catalog.sku(&sku).cloned() {
                let _ = world.refresh_vault_category_state(&meta_inner.category);
            }
            effects.supply_injected_qty = effects.supply_injected_qty.saturating_add(qty);
            world.record_fundamental_flow(&sku, qty, 0, basis);
            world.emit_mib(MibSignal::SupplyChange {
                sku: sku.clone(),
                delta_qty: i64::try_from(qty).unwrap_or(0),
                source: "capsule_flood".to_string(),
                related_id: Some(event_id.to_string()),
            });
            targets.push(sku);
        }
    }
    effects.demand_bps = 2_500;
    effects.attention_bps = 2_200;
    effects.flags.push("capsule_flood".to_string());
    *summary = format!(
        "A cheap capsule flooded the drop pool: {} units entered VAULT730 stock.",
        effects.supply_injected_qty
    );
}

pub(super) fn bankruptcy_wave(
    world: &mut World,
    event: &WorldEvent,
    rng: &mut StreamRng,
    effects: &mut EventEffects,
    summary: &mut String,
) {
    let params = event.params.clone();

    let range = param_range_i64(&params, "firms_affected_range").unwrap_or((2, 5));
    let n = rng
        .range_i64(range.0.max(1), range.1.max(range.0).saturating_add(1))
        .clamp(1, 10);
    let mut pool: Vec<String> = world.active_agent_ids_by_archetypes(&[
        "flipper",
        "whale",
        "sniper",
        "collector_fund",
        "unboxer_alchemist",
    ]);
    rng.shuffle(&mut pool);
    pool.truncate(usize::try_from(n).unwrap_or(2));
    effects.reference_shock_bps = -300;
    effects.demand_bps = -1_500;
    effects.attention_bps = 3_000;
    effects.flags.push("bankruptcy_wave".to_string());
    effects.extra_ints.insert("firms_affected".to_string(), n);
    let trigger = world.new_bot_trigger(
        "bankruptcy_wave",
        Some(event.id.clone()),
        event.start_at_ms,
        serde_json::json!({ "firms_affected": n, "firm_ids": pool }),
    );
    world.world_events.pending_bot_triggers.push(trigger);
    *summary = format!("A bankruptcy wave hit {n} firms; forced sales hit the tape.");
}
