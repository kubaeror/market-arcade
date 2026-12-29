//! Quiet Desk shared validation, limits, exposure and evaluation helpers.

use std::collections::{BTreeMap, BTreeSet};

use super::state::{QuietCounterparty, QuietDecision};
use domain::enums::TradePlatform;

use crate::error::WorldError;
use crate::venues::StackLine;

pub(super) fn validate_instances(
    world: &crate::world::World,
    owner_id: &str,
    ids: &[String],
) -> Result<(), WorldError> {
    let now = world.world_time_ms;
    let mut seen = BTreeSet::new();
    for id in ids {
        if !seen.insert(id.as_str()) {
            return Err(WorldError::InvalidQuietDeal(format!(
                "duplicate instance id `{id}`"
            )));
        }
        let Some(instance) = world.inventory.instances.get(id) else {
            return Err(WorldError::InstanceNotFound {
                instance_id: id.clone(),
            });
        };
        if instance.owner_id == owner_id {
            world.ensure_sku_tradable(&instance.sku)?;
        }
        if instance.owner_id == owner_id && instance.is_collateral() {
            return Err(WorldError::CollateralLocked {
                item_id: id.clone(),
            });
        }
        if instance.owner_id != owner_id || instance.is_escrowed() {
            return Err(WorldError::InsufficientItems {
                sku: instance.sku.clone(),
                requested: 1,
                available: 0,
            });
        }
        if instance.is_locked_for(now, TradePlatform::NonMarket) {
            return Err(WorldError::ItemLocked {
                item_id: id.clone(),
                unlock_at_ms: instance.unlock_at_ms.unwrap_or(now),
                lock_scope: instance.lock_scope,
            });
        }
    }
    Ok(())
}

pub(super) fn validate_stacks(
    world: &crate::world::World,
    owner_id: &str,
    stacks: &[StackLine],
) -> Result<(), WorldError> {
    let mut totals = BTreeMap::<String, u64>::new();
    for line in stacks {
        if line.qty == 0 {
            return Err(WorldError::InvalidQty(
                "stack quantity must be positive".to_string(),
            ));
        }
        let Some(meta) = world.catalog.sku(&line.sku) else {
            return Err(WorldError::InvalidSku(line.sku.clone()));
        };
        world.ensure_sku_tradable(&line.sku)?;
        if !meta.stackable {
            return Err(WorldError::InvalidQuietDeal(format!(
                "`{}` is not stackable",
                line.sku
            )));
        }
        *totals.entry(line.sku.clone()).or_insert(0) += line.qty;
    }
    for (sku, qty) in totals {
        let plan =
            world.plan_sell_for(TradePlatform::NonMarket, owner_id, &sku, true, qty, None)?;
        if plan.qty() != qty {
            return Err(WorldError::InsufficientItems {
                sku,
                requested: qty,
                available: 0,
            });
        }
    }
    Ok(())
}

pub(super) fn validate_items(
    world: &crate::world::World,
    profile_id: &str,
    counterparty: &QuietCounterparty,
    give_instances: &[String],
    give_stacks: &[StackLine],
    receive_instances: &[String],
    receive_stacks: &[StackLine],
) -> Result<(), WorldError> {
    validate_instances(world, profile_id, give_instances)?;
    validate_stacks(world, profile_id, give_stacks)?;
    validate_instances(world, &counterparty.actor_id, receive_instances)?;
    validate_stacks(world, &counterparty.actor_id, receive_stacks)?;
    Ok(())
}

/// Computes line FVM totals for give and receive sides.
pub(super) fn line_fvm_totals(
    world: &crate::world::World,
    give_instances: &[String],
    give_stacks: &[StackLine],
    receive_instances: &[String],
    receive_stacks: &[StackLine],
) -> (i64, i64) {
    let give = world.venue_fvm_for_lines(give_instances, give_stacks);
    let receive = world.venue_fvm_for_lines(receive_instances, receive_stacks);
    (give, receive)
}

pub(super) fn sku_units(
    world: &crate::world::World,
    instances: &[String],
    stacks: &[StackLine],
    out: &mut BTreeMap<String, u64>,
) {
    for id in instances {
        if let Some(instance) = world.inventory.instances.get(id) {
            *out.entry(instance.sku.clone()).or_insert(0) += 1;
        }
    }
    for line in stacks {
        *out.entry(line.sku.clone()).or_insert(0) += line.qty;
    }
}

pub(super) fn trust_slot(values: &[i64], trust_level: u8, fallback: i64) -> i64 {
    let index = usize::from(trust_level.saturating_sub(1));
    values.get(index).copied().unwrap_or(fallback)
}

pub(super) fn trust_slot_u64(values: &[u64], trust_level: u8, fallback: u64) -> u64 {
    let index = usize::from(trust_level.saturating_sub(1));
    values.get(index).copied().unwrap_or(fallback)
}

pub(super) fn estimated_float_units(world: &crate::world::World, sku: &str) -> u64 {
    world
        .supply_ledger
        .sku_supply(sku)
        .map_or(0, crate::inventory::SkuSupply::live_units)
        .max(1)
}

/// Daily depth and single-ticket limits per trust level.
#[allow(clippy::too_many_arguments)]
pub(super) fn check_limits(
    world: &crate::world::World,
    profile_id: &str,
    counterparty_id: &str,
    trust_level: u8,
    give_instances: &[String],
    give_stacks: &[StackLine],
    receive_instances: &[String],
    receive_stacks: &[StackLine],
) -> Result<(u64, u64), WorldError> {
    let config = &world.rules.quiet_desk;
    let depth_limit = trust_slot_u64(&config.depth.max_units_per_sku_per_day, trust_level, 20);
    let share_bps = trust_slot_u64(&config.depth.max_ticket_float_share_bps, trust_level, 2_000);
    let day = u64::try_from(world.world_time_ms.div_euclid(86_400_000)).unwrap_or(0);
    let mut units = BTreeMap::<String, u64>::new();
    sku_units(world, give_instances, give_stacks, &mut units);
    sku_units(world, receive_instances, receive_stacks, &mut units);
    let mut ticket_limit_min = u64::MAX;
    for (sku, qty) in units {
        let key = format!("{profile_id}|{counterparty_id}|{sku}|{day}");
        let used = world.quiet.depth_usage.get(&key).copied().unwrap_or(0);
        if used.saturating_add(qty) > depth_limit {
            return Err(WorldError::QuietLimit(format!(
                "daily depth limit {depth_limit} for `{sku}` would be exceeded"
            )));
        }
        let float_units = estimated_float_units(world, &sku);
        let ticket_limit = crate::valuation::mul_div_sat(
            i64::try_from(float_units).unwrap_or(25),
            i64::try_from(share_bps).unwrap_or(2_000),
            10_000,
        )
        .max(1);
        let ticket_limit = u64::try_from(ticket_limit).unwrap_or(1).max(1);
        if qty > ticket_limit {
            return Err(WorldError::QuietLimit(format!(
                "ticket size {qty} exceeds trust limit {ticket_limit} for `{sku}`"
            )));
        }
        ticket_limit_min = ticket_limit_min.min(ticket_limit);
    }
    if ticket_limit_min == u64::MAX {
        ticket_limit_min = 0;
    }
    Ok((depth_limit, ticket_limit_min))
}

pub(super) fn leak_chance_bps(world: &crate::world::World, exposure: i64, trust_level: u8) -> i64 {
    let config = &world.rules.quiet_desk.leak;
    let base = config.base_chance_bps.max(0);
    let over = (exposure - 50).max(0);
    let raw = base.saturating_add(over.saturating_mul(config.chance_per_exposure_point_bps.max(0)));
    let reduction = trust_slot(&config.trust_chance_reduction_bps, trust_level, 0);
    let reduced = crate::valuation::mul_div_sat(raw, 10_000 - reduction.clamp(0, 9_500), 10_000);
    let macro_multiplier = world.quiet_leak_chance_multiplier_bps();
    crate::valuation::mul_div_sat(reduced, macro_multiplier.max(0), 10_000).clamp(0, 10_000)
}

pub(super) fn estimate_exposure_after(
    world: &crate::world::World,
    profile_id: &str,
    trust_level: u8,
    risk_points: i64,
    total_fvm_cents: i64,
) -> (i64, i64) {
    let state = world.quiet_exposure_state(profile_id);
    let config = &world.rules.quiet_desk.exposure;
    let size_points = (total_fvm_cents / 10_000).clamp(0, 20);
    let raw = config
        .base_increment_per_trade
        .max(0)
        .saturating_add(config.counterparty_risk_increment.max(0))
        .saturating_add(risk_points.max(0))
        .saturating_add(size_points);
    let reduction = trust_slot(&config.trust_increment_reduction_bps, trust_level, 0);
    let increment =
        crate::valuation::mul_div_sat(raw, 10_000 - reduction.clamp(0, 9_000), 10_000).max(1);
    let after = state
        .exposure
        .saturating_add(increment)
        .clamp(0, config.max.max(1));
    (state.exposure, after)
}

#[allow(clippy::too_many_arguments)]
pub(super) fn promo_aware_line_value_cents(
    world: &crate::world::World,
    owner_id: &str,
    instances: &[String],
    stacks: &[StackLine],
    pct_bps: i64,
) -> i64 {
    let mut components = 0i64;
    let mut any_capped = false;
    for id in instances {
        let Some(instance) = world.inventory.instances.get(id) else {
            continue;
        };
        let fvm = world.venue_unit_fvm_cents(&instance.sku, Some(id)).max(1);
        let desired = crate::valuation::mul_div_sat(fvm, pct_bps.max(1), 10_000).max(1);
        let mut cap = world.automated_max_buy_price(&instance.sku, desired);
        if instance.promo_purchase {
            cap = cap.min(world.promo_purchase_guard_cap(instance.cost_basis_cents));
        }
        if cap < desired {
            any_capped = true;
        }
        components = components.saturating_add(cap);
    }
    for line in stacks {
        let fvm = world.venue_unit_fvm_cents(&line.sku, None).max(1);
        let desired = crate::valuation::mul_div_sat(fvm, pct_bps.max(1), 10_000).max(1);
        let cap = world.automated_max_buy_price(&line.sku, desired);
        if cap < desired {
            any_capped = true;
        }
        let line_total = if let Some(guarded) =
            world.promo_purchase_stack_guard_line(owner_id, &line.sku, line.qty, cap)
        {
            if guarded.any_promo
                && guarded.total_cents
                    < cap.saturating_mul(i64::try_from(line.qty).unwrap_or(i64::MAX))
            {
                any_capped = true;
            }
            guarded.total_cents
        } else {
            cap.saturating_mul(i64::try_from(line.qty).unwrap_or(i64::MAX))
        };
        components = components.saturating_add(line_total);
    }
    if any_capped { components.max(1) } else { 0 }
}

pub(super) fn counter_config(
    world: &crate::world::World,
    profile_id: &str,
    counterparty: &QuietCounterparty,
    give_value: i64,
    receive_value: i64,
    profile_topup: i64,
    counterparty_topup: i64,
) -> (QuietDecision, Option<i64>, Option<String>) {
    let give_value = give_value.max(1);
    let receive_value = receive_value.max(1);
    let penalty = world.quiet_exposure_state(profile_id).penalty_bps.max(0);
    let margin = counterparty.archetype.margin_bps().saturating_add(penalty);
    let gives = receive_value.saturating_add(counterparty_topup);
    let receives = give_value.saturating_add(profile_topup);
    let required = crate::valuation::mul_div_sat(gives, 10_000 + margin, 10_000);
    if receives >= required {
        return (QuietDecision::Accept, None, None);
    }
    let shortfall = required.saturating_sub(receives);
    let tolerance = crate::valuation::mul_div_sat(gives, 2_500, 10_000);
    if gives > 0 && shortfall <= tolerance {
        return (
            QuietDecision::Counter,
            Some(profile_topup.saturating_add(shortfall)),
            Some(format!(
                "Counterparty counters: add {} Vault Balance",
                domain::format_usd_cents(shortfall)
            )),
        );
    }
    (
        QuietDecision::Decline,
        None,
        Some("Counterparty declines: terms are below their private valuation".to_string()),
    )
}
