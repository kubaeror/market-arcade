//! Upgrader stake planning, validation, step pricing and consumption helpers.

use domain::enums::TradePlatform;
use std::collections::BTreeSet;

use domain::games::{
    ELIGIBLE_GAME_CATEGORIES, GAME_UPGRADER_HOUSE_EDGE_BPS, GAME_UPGRADER_MAX_CHANCE_BPS,
    GAME_UPGRADER_MAX_STAKE_UNITS, GAME_UPGRADER_MAX_STEPS, GAME_UPGRADER_MIN_RAW_CHANCE_BPS,
};
use domain::money::mul_div_half_up;

use crate::error::WorldError;
use crate::games::prizes::OutcomeKind;
use crate::games::upgrader::{UpgradeInputSummary, UpgradeRequest, UpgradeStepRequest};
use crate::games::value::{
    expected_intrinsic_value_cents_from_premiums, unique_authored_bounds,
    world_intrinsic_instance_value_cents, world_usable_reference_price_cents,
};
use crate::inventory::ItemStack;
use crate::mib::MibSignal;
use crate::world::World;

/// One stack-lot quantity take planned for stake consumption.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct PlannedStackTake {
    pub(crate) stack_id: String,
    pub(crate) qty: u64,
    pub(crate) cost_basis_cents: i64,
}

/// Validated Upgrader stake plan (inputs, value and exact cost basis).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct UpgradeStakePlan {
    pub(crate) total_units: u32,
    pub(crate) eligible_units: u32,
    pub(crate) instance_ids: Vec<String>,
    pub(crate) stack_takes: Vec<PlannedStackTake>,
    pub(crate) input_summaries: Vec<UpgradeInputSummary>,
    pub(crate) stake_value_cents: i64,
    pub(crate) consumed_basis_cents: i64,
}

/// Resolved, validated and priced Upgrader step.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ResolvedUpgradeStep {
    pub(crate) step: u8,
    pub(crate) target_sku: String,
    pub(crate) target_expected_value_cents: i64,
    pub(crate) stake_value_cents: i64,
    pub(crate) raw_chance_bps: i64,
    pub(crate) chance_bps: i64,
    pub(crate) capped: bool,
    pub(crate) expected_prize_value_cents: i64,
}

/// Whether a remaining stack lot is reserved by another subsystem.
///
/// Market/Vault/Exchange/Quiet/Lot escrow detaches units from `ItemStack`
/// records into escrow stack lots, so the remaining stack quantity is already
/// free of those reservations in the current model. This helper documents the
/// availability boundary and can grow a future reservation lookup without
/// changing stake planning call sites.
pub(crate) fn stack_lot_reserved(_world: &World, _profile_id: &str, _stack: &ItemStack) -> bool {
    false
}

fn checked_add_i64(acc: i128, delta: i64) -> Result<i128, WorldError> {
    acc.checked_add(i128::from(delta))
        .ok_or_else(|| WorldError::InvalidGameRequest("upgrade value overflow".to_string()))
}

/// Plans a validated Upgrader stake from unique instances and stack SKU
/// quantities without mutating the world.
///
/// # Errors
///
/// Returns [`WorldError::UpgradeTooManyItems`] for more than 20 units,
/// [`WorldError::InvalidGameRequest`] for malformed/duplicate/zero inputs,
/// [`WorldError::UpgradeItemUnavailable`] for missing, unowned, locked,
/// escrowed, collateral, promo or insufficient stack inputs, and
/// [`WorldError::GamesUnavailable`] when a stake SKU lacks usable pricing.
#[allow(clippy::too_many_lines)]
pub(crate) fn plan_upgrade_stake(
    world: &World,
    profile_id: &str,
    request: &UpgradeRequest,
) -> Result<UpgradeStakePlan, WorldError> {
    let profile = world
        .profile(profile_id)
        .ok_or(WorldError::ProfileNotFound)?;
    if profile.retired {
        return Err(WorldError::ProfileRetired);
    }

    let requested_units_u64 = request.instance_ids.len() as u64
        + request
            .stacks
            .iter()
            .map(|stack| u64::from(stack.qty))
            .sum::<u64>();
    if requested_units_u64 > GAME_UPGRADER_MAX_STAKE_UNITS as u64 {
        return Err(WorldError::UpgradeTooManyItems);
    }
    if requested_units_u64 == 0 {
        return Err(WorldError::InvalidGameRequest(
            "upgrade stake must contain 1..=20 item units".to_string(),
        ));
    }
    let requested_units =
        u32::try_from(requested_units_u64).map_err(|_| WorldError::UpgradeTooManyItems)?;

    let mut seen_instances: BTreeSet<&str> = BTreeSet::new();
    for instance_id in &request.instance_ids {
        if !seen_instances.insert(instance_id.as_str()) {
            return Err(WorldError::InvalidGameRequest(format!(
                "duplicate instance id `{instance_id}`"
            )));
        }
    }
    let mut seen_stack_skus: BTreeSet<&str> = BTreeSet::new();
    for stack in &request.stacks {
        if stack.qty == 0 {
            return Err(WorldError::InvalidGameRequest(format!(
                "stack input `{}` qty must be positive",
                stack.sku
            )));
        }
        if !seen_stack_skus.insert(stack.sku.as_str()) {
            return Err(WorldError::InvalidGameRequest(format!(
                "duplicate stack SKU `{}`",
                stack.sku
            )));
        }
        let meta = world.catalog.sku(&stack.sku).ok_or_else(|| {
            WorldError::InvalidGameRequest(format!("unknown stack SKU `{}`", stack.sku))
        })?;
        if !meta.stackable {
            return Err(WorldError::InvalidGameRequest(format!(
                "SKU `{}` is not stackable",
                stack.sku
            )));
        }
        if !world.is_sku_tradable(&stack.sku) {
            return Err(WorldError::ItemNotTradable {
                sku: stack.sku.clone(),
            });
        }
    }

    let now = world.world_time_ms;
    let mut instance_ids = Vec::with_capacity(request.instance_ids.len());
    let mut stack_takes = Vec::new();
    let mut input_summaries = Vec::new();
    let mut stake_value: i128 = 0;
    let mut consumed_basis: i128 = 0;
    let mut eligible_units: u32 = 0;

    for instance_id in &request.instance_ids {
        let instance = world.inventory.instances.get(instance_id).ok_or_else(|| {
            WorldError::UpgradeItemUnavailable(format!("instance `{instance_id}` was not found"))
        })?;
        if instance.owner_id != profile_id {
            return Err(WorldError::UpgradeItemUnavailable(format!(
                "instance `{instance_id}` is not owned by the profile"
            )));
        }
        if !world.is_sku_tradable(&instance.sku) {
            return Err(WorldError::ItemNotTradable {
                sku: instance.sku.clone(),
            });
        }
        if instance.is_locked_for(now, TradePlatform::NonMarket) {
            return Err(WorldError::UpgradeItemUnavailable(format!(
                "instance `{instance_id}` is locked"
            )));
        }
        if instance.escrow_order_id.is_some() {
            return Err(WorldError::UpgradeItemUnavailable(format!(
                "instance `{instance_id}` is escrowed"
            )));
        }
        if instance.is_collateral() {
            return Err(WorldError::UpgradeItemUnavailable(format!(
                "instance `{instance_id}` is pledged as collateral"
            )));
        }
        if instance.promo_purchase {
            return Err(WorldError::UpgradeItemUnavailable(format!(
                "instance `{instance_id}` is a promo purchase"
            )));
        }
        if world_usable_reference_price_cents(world, &instance.sku).is_none() {
            return Err(WorldError::GamesUnavailable);
        }
        let unit_value = world_intrinsic_instance_value_cents(world, instance);
        stake_value = checked_add_i64(stake_value, unit_value)?;
        consumed_basis = checked_add_i64(consumed_basis, instance.cost_basis_cents)?;
        eligible_units = eligible_units
            .checked_add(1)
            .ok_or(WorldError::UpgradeTooManyItems)?;
        instance_ids.push(instance_id.clone());
        input_summaries.push(UpgradeInputSummary {
            kind: OutcomeKind::Instance,
            item_id: Some(instance_id.clone()),
            stack_id: None,
            sku: instance.sku.clone(),
            qty: 1,
            unit_intrinsic_value_cents: unit_value,
            total_intrinsic_value_cents: unit_value,
            cost_basis_cents: instance.cost_basis_cents,
        });
    }

    for stack_request in &request.stacks {
        let reference = world_usable_reference_price_cents(world, &stack_request.sku)
            .ok_or(WorldError::GamesUnavailable)?;
        let mut lots: Vec<&ItemStack> = world
            .inventory
            .stacks
            .values()
            .filter(|stack| {
                stack.owner_id == profile_id
                    && stack.sku == stack_request.sku
                    && stack.qty > 0
                    && !stack.is_locked_for(now, TradePlatform::NonMarket)
                    && !stack.is_collateral()
                    && !stack.promo_purchase
                    && !stack_lot_reserved(world, profile_id, stack)
            })
            .collect();
        lots.sort_by(|left, right| {
            left.acquired_at_ms
                .cmp(&right.acquired_at_ms)
                .then_with(|| left.id.cmp(&right.id))
        });
        let available: u64 = lots.iter().map(|stack| stack.qty).sum();
        eligible_units =
            eligible_units.saturating_add(u32::try_from(available).unwrap_or(u32::MAX));
        if available < u64::from(stack_request.qty) {
            return Err(WorldError::UpgradeItemUnavailable(format!(
                "insufficient eligible units for `{}`: requested {}, available {}",
                stack_request.sku, stack_request.qty, available
            )));
        }
        let mut remaining = u64::from(stack_request.qty);
        for stack in lots {
            if remaining == 0 {
                break;
            }
            let take = remaining.min(stack.qty);
            let basis = if take == stack.qty {
                stack.cost_basis_total_cents
            } else {
                let take_i64 = i64::try_from(take).map_err(|_| {
                    WorldError::InvalidGameRequest("stack take qty overflow".to_string())
                })?;
                let qty_i64 = i64::try_from(stack.qty).map_err(|_| {
                    WorldError::InvalidGameRequest("stack lot qty overflow".to_string())
                })?;
                mul_div_half_up(stack.cost_basis_total_cents, take_i64, qty_i64).ok_or_else(
                    || WorldError::InvalidGameRequest("stack basis split overflow".to_string()),
                )?
            };
            let take_qty = u32::try_from(take).map_err(|_| WorldError::UpgradeTooManyItems)?;
            let total_value = i128::from(reference)
                .checked_mul(i128::from(take))
                .and_then(|value| i64::try_from(value).ok())
                .ok_or_else(|| {
                    WorldError::InvalidGameRequest("stack stake value overflow".to_string())
                })?;
            stake_value = checked_add_i64(stake_value, total_value)?;
            consumed_basis = checked_add_i64(consumed_basis, basis)?;
            stack_takes.push(PlannedStackTake {
                stack_id: stack.id.clone(),
                qty: take,
                cost_basis_cents: basis,
            });
            input_summaries.push(UpgradeInputSummary {
                kind: OutcomeKind::Stack,
                item_id: None,
                stack_id: Some(stack.id.clone()),
                sku: stack_request.sku.clone(),
                qty: take_qty,
                unit_intrinsic_value_cents: reference,
                total_intrinsic_value_cents: total_value,
                cost_basis_cents: basis,
            });
            remaining -= take;
        }
        if remaining > 0 {
            return Err(WorldError::UpgradeItemUnavailable(format!(
                "insufficient eligible units for `{}`",
                stack_request.sku
            )));
        }
    }

    Ok(UpgradeStakePlan {
        total_units: requested_units,
        eligible_units,
        instance_ids,
        stack_takes,
        input_summaries,
        stake_value_cents: i64::try_from(stake_value).map_err(|_| {
            WorldError::InvalidGameRequest("upgrade stake value overflow".to_string())
        })?,
        consumed_basis_cents: i64::try_from(consumed_basis).map_err(|_| {
            WorldError::InvalidGameRequest("upgrade stake basis overflow".to_string())
        })?,
    })
}

/// Permanently consumes a validated stake plan on a trial world.
///
/// Emits negative `game_upgrade_consume` MIB supply signals. The plan has
/// already been validated, so this function performs no fallible lookups.
#[allow(clippy::unnecessary_wraps)]
pub(crate) fn apply_upgrade_stake_consumption(
    world: &mut World,
    profile_id: &str,
    plan: &UpgradeStakePlan,
) -> Result<(), WorldError> {
    let bucket = world.supply_owner_bucket(profile_id);
    let mut next_ledger = world.supply_ledger.clone();
    for instance_id in &plan.instance_ids {
        if let Some(instance) = world.inventory.instances.get(instance_id) {
            next_ledger
                .record_burn(
                    &instance.sku,
                    1,
                    bucket,
                    Some(&instance.id),
                    "game_upgrade_consume",
                )
                .map_err(WorldError::from)?;
        }
    }
    for take in &plan.stack_takes {
        if let Some(stack) = world.inventory.stacks.get(&take.stack_id) {
            next_ledger
                .record_burn(&stack.sku, take.qty, bucket, None, "game_upgrade_consume")
                .map_err(WorldError::from)?;
        }
    }
    world.supply_ledger = next_ledger;
    for instance_id in &plan.instance_ids {
        if let Some(sku) = world
            .inventory
            .instances
            .get(instance_id)
            .map(|instance| instance.sku.clone())
        {
            world.record_fundamental_flow(&sku, 0, 1, 0);
        }
    }
    for take in &plan.stack_takes {
        if let Some(sku) = world
            .inventory
            .stacks
            .get(&take.stack_id)
            .map(|stack| stack.sku.clone())
        {
            world.record_fundamental_flow(&sku, 0, take.qty, take.cost_basis_cents);
        }
    }
    for instance_id in &plan.instance_ids {
        if let Some(instance) = world.inventory.instances.remove(instance_id) {
            world
                .inventory
                .on_instance_removed(&instance.id, &instance.owner_id, &instance.sku);
            world.emit_mib(MibSignal::SupplyChange {
                sku: instance.sku,
                delta_qty: -1,
                source: "game_upgrade_consume".to_string(),
                related_id: Some(instance.id),
            });
        }
    }
    for take in &plan.stack_takes {
        let mut removed_owner_sku: Option<(String, String)> = None;
        let mut mib_sku: Option<String> = None;
        if let Some(stack) = world.inventory.stacks.get_mut(&take.stack_id) {
            stack.qty -= take.qty;
            stack.cost_basis_total_cents -= take.cost_basis_cents;
            mib_sku = Some(stack.sku.clone());
            if stack.qty == 0 {
                removed_owner_sku = Some((stack.owner_id.clone(), stack.sku.clone()));
            }
        }
        if let Some((owner_id, sku)) = removed_owner_sku {
            world.inventory.stacks.remove(&take.stack_id);
            world
                .inventory
                .on_stack_removed(&take.stack_id, &owner_id, &sku);
        }
        if let Some(sku) = mib_sku {
            world.emit_mib(MibSignal::SupplyChange {
                sku,
                delta_qty: -i64::try_from(take.qty).unwrap_or(i64::MAX),
                source: "game_upgrade_consume".to_string(),
                related_id: Some(take.stack_id.clone()),
            });
        }
    }
    Ok(())
}

/// Resolves the request into a 1..=5-step plan.
///
/// Exactly one of `target_sku` (single step) or `steps` (1..=5 steps) must be
/// provided.
///
/// # Errors
///
/// Returns [`WorldError::InvalidUpgradePlan`] for both/neither/empty/too many.
pub(crate) fn resolve_upgrade_steps(
    _world: &World,
    request: &UpgradeRequest,
) -> Result<Vec<UpgradeStepRequest>, WorldError> {
    match (&request.target_sku, &request.steps) {
        (Some(_), Some(_)) | (None, None) => Err(WorldError::InvalidUpgradePlan(
            "provide exactly one of target_sku or steps".to_string(),
        )),
        (Some(target_sku), None) => Ok(vec![UpgradeStepRequest {
            target_sku: target_sku.clone(),
        }]),
        (None, Some(steps)) => {
            if steps.is_empty() || steps.len() > GAME_UPGRADER_MAX_STEPS {
                return Err(WorldError::InvalidUpgradePlan(format!(
                    "upgrade plan must contain 1..={GAME_UPGRADER_MAX_STEPS} steps, got {}",
                    steps.len()
                )));
            }
            Ok(steps.clone())
        }
    }
}

/// Validates an Upgrader target SKU and returns its expected intrinsic prize
/// value in cents using the cached exact expected-premium helper.
///
/// # Errors
///
/// Returns [`WorldError::GamesUnavailable`] without an attached artifact,
/// [`WorldError::UpgradeTargetInvalid`] for unknown/excluded/vanilla/unpriced
/// targets, and valuation errors for malformed catalog metadata.
pub(crate) fn validate_upgrade_target_sku(world: &World, sku: &str) -> Result<i64, WorldError> {
    if !world.games_catalog.is_available() {
        return Err(WorldError::GamesUnavailable);
    }
    let meta = world
        .catalog
        .sku(sku)
        .ok_or_else(|| WorldError::UpgradeTargetInvalid("unknown upgrade target".to_string()))?;
    if !world.is_sku_tradable(sku) {
        return Err(WorldError::ItemNotTradable {
            sku: sku.to_string(),
        });
    }
    if !ELIGIBLE_GAME_CATEGORIES.contains(&meta.category.as_str()) {
        return Err(WorldError::UpgradeTargetInvalid(format!(
            "category `{}` is not an eligible target category",
            meta.category
        )));
    }
    if !meta.stackable && unique_authored_bounds(meta).is_err() {
        return Err(WorldError::UpgradeTargetInvalid(
            "target item is a vanilla/no-float unique".to_string(),
        ));
    }
    let reference = world_usable_reference_price_cents(world, sku).ok_or_else(|| {
        WorldError::UpgradeTargetInvalid("target item has no usable reference price".to_string())
    })?;
    if meta.stackable {
        return Ok(reference);
    }
    let (float_num, float_den, pattern_num, pattern_den) = world
        .games_catalog
        .cached_expected_premiums_bps_exact(&world.rules.crafting, sku)?;
    expected_intrinsic_value_cents_from_premiums(
        &world.rules.crafting,
        reference,
        (float_num, float_den),
        (pattern_num, pattern_den),
    )
}

/// Validates and prices 1..=5 consecutive Upgrader steps.
///
/// Each step uses the previous target's expected value as its stake. Any step
/// failure rejects the whole plan.
///
/// # Errors
///
/// Returns [`WorldError::InvalidUpgradePlan`] for empty/too many steps,
/// target validation/too-cheap/chance-floor errors for any step and
/// arithmetic overflow errors.
pub(crate) fn validate_and_price_upgrade_steps(
    world: &World,
    initial_stake_value: i64,
    steps: &[UpgradeStepRequest],
) -> Result<Vec<ResolvedUpgradeStep>, WorldError> {
    if steps.is_empty() || steps.len() > GAME_UPGRADER_MAX_STEPS {
        return Err(WorldError::InvalidUpgradePlan(format!(
            "upgrade plan must contain 1..={GAME_UPGRADER_MAX_STEPS} steps, got {}",
            steps.len()
        )));
    }
    let house_scale = 10_000 - GAME_UPGRADER_HOUSE_EDGE_BPS;
    let mut resolved = Vec::with_capacity(steps.len());
    let mut stake_value_cents = initial_stake_value;
    for (index, step) in steps.iter().enumerate() {
        let target_expected_value_cents = validate_upgrade_target_sku(world, &step.target_sku)?;
        if target_expected_value_cents <= stake_value_cents {
            return Err(WorldError::UpgradeTargetTooCheap);
        }
        let raw = i128::from(stake_value_cents)
            .checked_mul(i128::from(house_scale))
            .and_then(|value| value.checked_div(i128::from(target_expected_value_cents)))
            .ok_or_else(|| {
                WorldError::InvalidGameRequest("upgrade chance arithmetic overflow".to_string())
            })?;
        let raw_chance_bps = i64::try_from(raw)
            .map_err(|_| WorldError::InvalidGameRequest("upgrade chance overflow".to_string()))?;
        if raw_chance_bps < GAME_UPGRADER_MIN_RAW_CHANCE_BPS {
            return Err(WorldError::UpgradeChanceTooLow);
        }
        let chance_bps = raw_chance_bps.min(GAME_UPGRADER_MAX_CHANCE_BPS);
        let capped = raw_chance_bps > GAME_UPGRADER_MAX_CHANCE_BPS;
        let expected_prize_value_cents = i128::from(chance_bps)
            .checked_mul(i128::from(target_expected_value_cents))
            .map(|value| value / 10_000)
            .and_then(|value| i64::try_from(value).ok())
            .ok_or_else(|| {
                WorldError::InvalidGameRequest("upgrade expected prize overflow".to_string())
            })?;
        let step_number = u8::try_from(index + 1).map_err(|_| {
            WorldError::InvalidUpgradePlan("upgrade step number overflow".to_string())
        })?;
        resolved.push(ResolvedUpgradeStep {
            step: step_number,
            target_sku: step.target_sku.clone(),
            target_expected_value_cents,
            stake_value_cents,
            raw_chance_bps,
            chance_bps,
            capped,
            expected_prize_value_cents,
        });
        stake_value_cents = target_expected_value_cents;
    }
    Ok(resolved)
}
