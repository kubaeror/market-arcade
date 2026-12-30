//! Armory offer redemption and reward minting (profiles and non-profile actors).

use std::collections::BTreeSet;

use domain::enums::{LockKind, TradePlatform};
use domain::rng::StreamRng;

use super::super::events::ProgressEvent;
use super::super::state::ArmoryRedemption;
use super::current_rotation_index;
use super::offers::{ArmoryOffer, armory_offer_by_id};
use super::views::ArmoryRedeemResult;
use crate::error::WorldError;
use crate::mib::MibSignal;
use crate::vault::floats::draw_unique_float_attributes;
use crate::world::World;

fn fnv1a(bytes: &[u8]) -> u64 {
    let mut hash: u64 = 0xCBF1_9CE4_8422_2325u64;
    for byte in bytes {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01B3);
    }
    hash
}

/// Mints the reward for an Armory offer (unique or stackable) with the
/// configured Armory reward lock, source `armory` and FVM-at-receipt basis.
fn mint_offer_reward(
    world: &mut World,
    actor_id: &str,
    offer: &ArmoryOffer,
    redemption_serial: u64,
) -> Result<(Option<String>, Option<String>, i64, i64), WorldError> {
    let base_lock = i64::try_from(world.rules.armory.redeem_lock_ms).unwrap_or(21_600_000);
    let lock_ms =
        crate::valuation::mul_div_sat(base_lock, world.trade_lock_multiplier_bps(), 10_000);
    let unlock_at_ms = world.world_time_ms.saturating_add(lock_ms);
    let is_profile = world.profile(actor_id).is_some();
    let minted_qty = offer.qty.max(1);
    if offer.stackable {
        let unit_fvm = world.sku_fvm_cents(&offer.sku).max(1);
        let basis = unit_fvm.saturating_mul(i64::try_from(minted_qty).unwrap_or(i64::MAX));
        let locker_id = if is_profile {
            world.resolve_auto_file_stack_locker(actor_id, &offer.sku, "armory")
        } else {
            None
        };
        let stack_id = world.mint_stack_with_metadata(crate::inventory::StackMintSpec {
            owner_id: actor_id.to_string(),
            sku: offer.sku.clone(),
            qty: minted_qty,
            cost_basis_total_cents: basis,
            source: "armory".to_string(),
            origin_source: "armory".to_string(),
            unlock_at_ms: Some(unlock_at_ms),
            lock_kind: Some(LockKind::Armory),
            lock_scope: TradePlatform::NonMarket.acquisition_lock_scope(),
            locker_id,
            ..crate::inventory::StackMintSpec::default()
        })?;
        Ok((None, Some(stack_id), basis, unlock_at_ms))
    } else {
        let meta = world
            .catalog
            .sku(&offer.sku)
            .cloned()
            .ok_or_else(|| WorldError::InvalidSku(offer.sku.clone()))?;
        let salt = fnv1a(format!("{actor_id}|{}|{redemption_serial}", offer.id).as_bytes());
        let mut rng = StreamRng::derive(world.seed, "armory_redeem", salt);
        let mut seen_attrs: BTreeSet<(i64, u32)> = world
            .inventory
            .instances
            .values()
            .filter(|instance| instance.sku == offer.sku)
            .filter_map(|instance| {
                instance
                    .pattern_seed
                    .map(|seed| (instance.float_micro, seed))
            })
            .collect();
        let (float_micro, pattern_seed) = draw_unique_float_attributes(
            &mut rng,
            meta.min_float_micro,
            meta.max_float_micro,
            meta.wear.as_deref(),
            |float, seed| seen_attrs.contains(&(float, seed)),
        );
        let (float_micro, pattern_seed) =
            crate::vault::unique::normalize_unique_attributes(&meta, float_micro, pattern_seed);
        seen_attrs.insert((float_micro, pattern_seed));
        let instance_id = world.mint_instance_scoped(
            actor_id,
            &offer.sku,
            float_micro,
            meta.wear.clone(),
            meta.edition.clone(),
            0,
            "armory",
            Some(unlock_at_ms),
            Some(LockKind::Armory),
            TradePlatform::NonMarket.acquisition_lock_scope(),
        )?;
        let (tier, label) = crate::vault::unique::unique_pattern_attributes(
            &world.catalog,
            &meta,
            &offer.sku,
            pattern_seed,
        );
        world.apply_instance_attributes(&instance_id, pattern_seed, tier, label);
        let basis = world
            .inventory
            .instances
            .get(&instance_id)
            .map_or(world.sku_fvm_cents(&offer.sku).max(1), |instance| {
                crate::vault::pricing::instance_value_cents(world, instance).max(1)
            });
        if let Some(instance) = world.inventory.instances.get_mut(&instance_id) {
            instance.cost_basis_cents = basis;
        }
        if is_profile {
            let _ = world.auto_file_instance(actor_id, &instance_id);
        }
        Ok((Some(instance_id), None, basis, unlock_at_ms))
    }
}

/// Redeems one Armory offer from the current rotation for a profile or a
/// non-profile bot/venue actor, spending credits and minting a reward-locked
/// item. Credits spent never refund. Bot actors additionally obey
/// `armory.bot_redemption_limit_per_offer` and
/// `armory.bot_redemption_limit_per_rotation`.
///
/// # Errors
///
/// Returns [`WorldError::ArmoryOfferNotFound`],
/// [`WorldError::ArmoryOfferExpired`],
/// [`WorldError::ArmoryInsufficientCredits`],
/// [`WorldError::ArmoryRedeemLimit`],
/// [`WorldError::ArmoryOfferValueLimit`] or actor/profile errors.
#[allow(clippy::too_many_lines)]
pub fn redeem_armory_offer(
    world: &mut World,
    actor_id: &str,
    offer_id: &str,
    now_ms: i64,
) -> Result<ArmoryRedeemResult, WorldError> {
    if actor_id.trim().is_empty() {
        return Err(WorldError::Domain(domain::DomainError::Validation(
            "actor id must not be empty".to_string(),
        )));
    }
    world.ensure_actor_can_act(actor_id)?;
    let is_profile = world.profile(actor_id).is_some();
    if is_profile {
        let profile = world.profile(actor_id).ok_or(WorldError::ProfileNotFound)?;
        if profile.retired {
            return Err(WorldError::ProfileRetired);
        }
    }
    let rotation = current_rotation_index(world);
    let Some(offer) = armory_offer_by_id(world, rotation, offer_id) else {
        if let Some(previous) = super::offers::rotation_from_offer_id(offer_id)
            && previous != rotation
        {
            return Err(WorldError::ArmoryOfferExpired(offer_id.to_string()));
        }
        return Err(WorldError::ArmoryOfferNotFound(offer_id.to_string()));
    };
    if !world.is_sku_retail_sellable(&offer.sku) {
        return Err(WorldError::ItemNotTradable {
            sku: offer.sku.clone(),
        });
    }
    let (credits_available, redeemed, rotation_redeemed) =
        world.armory_state_for(actor_id).map_or((0, 0, 0), |state| {
            let rotation_redeemed: u64 = state
                .redemptions
                .iter()
                .filter(|redemption| redemption.rotation_index == rotation)
                .map(|redemption| redemption.qty.max(1))
                .sum();
            (
                state.credits,
                state.redemptions_for(&offer.id),
                rotation_redeemed,
            )
        });
    let offer_limit = super::actor_offer_limit(world, &offer, is_profile);
    if redeemed.saturating_add(offer.qty) > offer_limit {
        return Err(WorldError::ArmoryRedeemLimit {
            offer: offer.id.clone(),
            max: offer_limit,
        });
    }
    if !is_profile {
        let rotation_limit = world.rules.armory.bot_redemption_limit_per_rotation.max(1);
        if rotation_redeemed.saturating_add(offer.qty) > rotation_limit {
            return Err(WorldError::ArmoryRedeemLimit {
                offer: format!("rotation:{rotation}"),
                max: rotation_limit,
            });
        }
    }
    let cost = offer.cost_credits;
    if credits_available < i64::try_from(cost).unwrap_or(i64::MAX) {
        return Err(WorldError::ArmoryInsufficientCredits {
            required: i64::try_from(cost).unwrap_or(i64::MAX),
            available: credits_available,
        });
    }
    if let Err((fvm_cents, max_fvm_cents)) = super::offers::check_offer_current_value(world, &offer)
    {
        return Err(WorldError::ArmoryOfferValueLimit {
            offer: offer.id.clone(),
            fvm_cents,
            max_fvm_cents,
        });
    }
    let redemption_serial = world
        .armory_state_for(actor_id)
        .map_or(1, |state| state.next_redemption_serial);
    let minted_qty = offer.qty.max(1);
    // Validate actor state is mutable before minting; mint_offer_reward either
    // fails before any ledger/inventory mutation or completes infallibly, so
    // no full-inventory rollback snapshot is required.
    world.ensure_armory_state_mut(actor_id)?;
    let (instance_id, stack_id, cost_basis_cents, unlock_at_ms) =
        mint_offer_reward(world, actor_id, &offer, redemption_serial)?;
    world.record_fundamental_flow(&offer.sku, minted_qty, 0, cost_basis_cents);
    let world_time_ms = world.world_time_ms;
    let redemption = {
        let state = world.ensure_armory_state_mut(actor_id)?;
        state.credits = state
            .credits
            .saturating_sub(i64::try_from(cost).unwrap_or(i64::MAX));
        let id = format!("ared_{redemption_serial:06}");
        state.next_redemption_serial = redemption_serial.saturating_add(1);
        let redemption = ArmoryRedemption {
            id: id.clone(),
            offer_id: offer.id.clone(),
            rotation_index: rotation,
            sku: offer.sku.clone(),
            qty: minted_qty,
            cost_credits: cost,
            instance_id: instance_id.clone(),
            stack_id: stack_id.clone(),
            world_time_ms,
            unlock_at_ms,
        };
        state.redemptions.push(redemption.clone());
        let rotation_stats = state.rotation_stats.entry(rotation).or_default();
        rotation_stats.credits_spent = rotation_stats.credits_spent.saturating_add(cost);
        rotation_stats.redemptions = rotation_stats.redemptions.saturating_add(minted_qty);
        if state.redemptions.len() > 500 {
            let overflow = state.redemptions.len() - 500;
            state.redemptions.drain(0..overflow);
        }
        // Track lifetime spending in stats through the armory_redeem event.
        redemption
    };
    world.progression.armory.total_redemptions =
        world.progression.armory.total_redemptions.saturating_add(1);
    world.progression.armory.total_credits_spent = world
        .progression
        .armory
        .total_credits_spent
        .saturating_add(cost);
    if is_profile {
        if let Some(profile) = world.profile_mut(actor_id) {
            profile.push_notification(
                now_ms,
                world_time_ms,
                "armory_redemption",
                "Armory offer redeemed",
                &format!(
                    "Redeemed {} x {} for {cost} credits (locked until {}).",
                    minted_qty, offer.sku, unlock_at_ms
                ),
            );
            profile.push_journal(
                now_ms,
                world_time_ms,
                "armory_redemption",
                &format!("Redeemed Armory offer {} for {cost} credits", offer.id),
            );
        }
        if let Some(state) = world.player_progression_mut(actor_id) {
            state.push_story(
                now_ms,
                world_time_ms,
                "armory",
                None,
                None,
                None,
                None,
                &format!("Redeemed Armory offer {} ({} credits).", offer.id, cost),
            );
        }
    }
    crate::progression::emit_progression_signal(
        world,
        MibSignal::SupplyChange {
            sku: offer.sku.clone(),
            delta_qty: i64::try_from(minted_qty).unwrap_or(i64::MAX),
            source: "armory".to_string(),
            related_id: redemption
                .instance_id
                .clone()
                .or_else(|| redemption.stack_id.clone()),
        },
    );
    crate::progression::emit_progression_signal(
        world,
        MibSignal::DemandSignal {
            sku: Some(offer.sku.clone()),
            qty: minted_qty,
            gross_cents: cost_basis_cents,
            side: None,
            source: "armory".to_string(),
            strength_bps: 2_500,
        },
    );
    crate::progression::emit_progression_signal(
        world,
        MibSignal::AttentionSignal {
            sku: Some(offer.sku.clone()),
            score_bps: 3_000,
            reason: "armory_redeem".to_string(),
            related_id: Some(offer.id.clone()),
        },
    );
    if is_profile {
        let mut event = ProgressEvent::new(domain::enums::ObjectiveKind::ArmoryRedeem, 1);
        event.value_cents = i64::try_from(cost).unwrap_or(i64::MAX);
        event.source = Some("armory".to_string());
        event.sku = Some(offer.sku.clone());
        event.at_ms = Some(now_ms);
        world.record_progress_event(actor_id, event);
    }
    let credits_after = world.armory_credits_for(actor_id);
    world.revision = world.revision.saturating_add(1);
    Ok(ArmoryRedeemResult {
        offer,
        redemption,
        credits_after,
        cost_basis_cents,
    })
}
