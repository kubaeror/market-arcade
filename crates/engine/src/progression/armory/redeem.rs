//! Armory offer redemption and reward minting.

use domain::enums::LockKind;
use domain::rng::StreamRng;

use super::super::events::ProgressEvent;
use super::super::state::ArmoryRedemption;
use super::current_rotation_index;
use super::offers::{ArmoryOffer, armory_offer_by_id};
use super::views::ArmoryRedeemResult;
use crate::error::WorldError;
use crate::mib::MibSignal;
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
    profile_id: &str,
    offer: &ArmoryOffer,
    redemption_serial: u64,
) -> Result<(Option<String>, Option<String>, i64, i64), WorldError> {
    let base_lock = i64::try_from(world.rules.armory.redeem_lock_ms).unwrap_or(21_600_000);
    let lock_ms =
        crate::valuation::mul_div_sat(base_lock, world.trade_lock_multiplier_bps(), 10_000);
    let unlock_at_ms = world.world_time_ms.saturating_add(lock_ms);
    if offer.stackable {
        let unit_fvm = world.sku_fvm_cents(&offer.sku).max(1);
        let basis = unit_fvm.saturating_mul(i64::try_from(offer.qty).unwrap_or(i64::MAX));
        let stack_id = world.mint_stack(
            profile_id,
            &offer.sku,
            offer.qty,
            basis,
            "armory",
            Some(unlock_at_ms),
            Some(LockKind::Armory),
        )?;
        let _ = world.auto_file_stack(profile_id, &stack_id);
        Ok((None, Some(stack_id), basis, unlock_at_ms))
    } else {
        let meta = world
            .catalog
            .sku(&offer.sku)
            .cloned()
            .ok_or_else(|| WorldError::InvalidSku(offer.sku.clone()))?;
        let salt = fnv1a(format!("{profile_id}|{}|{redemption_serial}", offer.id).as_bytes());
        let mut rng = StreamRng::derive(world.seed, "armory_redeem", salt);
        let min_float = meta.min_float_micro.unwrap_or(0).clamp(0, 1_000_000);
        let max_float = meta
            .max_float_micro
            .unwrap_or(1_000_000)
            .clamp(min_float, 1_000_000);
        let float_micro = rng
            .range_i64(min_float, max_float.saturating_add(1))
            .clamp(0, 1_000_000);
        let instance_id = world.mint_instance(
            profile_id,
            &offer.sku,
            float_micro,
            meta.wear.clone(),
            meta.edition.clone(),
            0,
            "armory",
            Some(unlock_at_ms),
            Some(LockKind::Armory),
        )?;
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
        let _ = world.auto_file_instance(profile_id, &instance_id);
        Ok((Some(instance_id), None, basis, unlock_at_ms))
    }
}

/// Redeems one Armory offer from the current rotation, spending credits and
/// minting a reward-locked item. Credits spent never refund.
///
/// # Errors
///
/// Returns [`WorldError::ArmoryOfferNotFound`],
/// [`WorldError::ArmoryOfferExpired`],
/// [`WorldError::ArmoryInsufficientCredits`],
/// [`WorldError::ArmoryRedeemLimit`] or profile errors.
#[allow(clippy::too_many_lines)]
pub fn redeem_armory_offer(
    world: &mut World,
    profile_id: &str,
    offer_id: &str,
    now_ms: i64,
) -> Result<ArmoryRedeemResult, WorldError> {
    let profile = world
        .profile(profile_id)
        .ok_or(WorldError::ProfileNotFound)?;
    if profile.retired {
        return Err(WorldError::ProfileRetired);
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
    let (credits_available, redeemed) = {
        let state = world
            .player_progression(profile_id)
            .ok_or(WorldError::ProfileNotFound)?;
        (
            state.armory.credits,
            state.armory.redemptions_for(&offer.id),
        )
    };
    if redeemed.saturating_add(offer.qty) > offer.profile_limit.max(1) {
        return Err(WorldError::ArmoryRedeemLimit {
            offer: offer.id.clone(),
            max: offer.profile_limit.max(1),
        });
    }
    let cost = offer.cost_credits;
    if credits_available < i64::try_from(cost).unwrap_or(i64::MAX) {
        return Err(WorldError::ArmoryInsufficientCredits {
            required: i64::try_from(cost).unwrap_or(i64::MAX),
            available: credits_available,
        });
    }
    let redemption_serial = world
        .player_progression(profile_id)
        .map_or(1, |state| state.armory.next_redemption_serial);
    let (instance_id, stack_id, cost_basis_cents, unlock_at_ms) =
        mint_offer_reward(world, profile_id, &offer, redemption_serial)?;
    let world_time_ms = world.world_time_ms;
    let redemption = {
        let state = world.ensure_progression_mut(profile_id)?;
        state.armory.credits = state
            .armory
            .credits
            .saturating_sub(i64::try_from(cost).unwrap_or(i64::MAX));
        let id = format!("ared_{redemption_serial:06}");
        state.armory.next_redemption_serial = redemption_serial.saturating_add(1);
        let redemption = ArmoryRedemption {
            id: id.clone(),
            offer_id: offer.id.clone(),
            rotation_index: rotation,
            sku: offer.sku.clone(),
            qty: offer.qty,
            cost_credits: cost,
            instance_id: instance_id.clone(),
            stack_id: stack_id.clone(),
            world_time_ms,
            unlock_at_ms,
        };
        state.armory.redemptions.push(redemption.clone());
        let rotation_stats = state.armory.rotation_stats.entry(rotation).or_default();
        rotation_stats.credits_spent = rotation_stats.credits_spent.saturating_add(cost);
        rotation_stats.redemptions = rotation_stats.redemptions.saturating_add(offer.qty.max(1));
        if state.armory.redemptions.len() > 500 {
            let overflow = state.armory.redemptions.len() - 500;
            state.armory.redemptions.drain(0..overflow);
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
    if let Some(profile) = world.profile_mut(profile_id) {
        profile.push_notification(
            now_ms,
            world_time_ms,
            "armory_redemption",
            "Armory offer redeemed",
            &format!(
                "Redeemed {} x {} for {cost} credits (locked until {}).",
                offer.qty, offer.sku, unlock_at_ms
            ),
        );
        profile.push_journal(
            now_ms,
            world_time_ms,
            "armory_redemption",
            &format!("Redeemed Armory offer {} for {cost} credits", offer.id),
        );
    }
    if let Some(state) = world.player_progression_mut(profile_id) {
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
    crate::progression::emit_progression_signal(
        world,
        MibSignal::SupplyChange {
            sku: offer.sku.clone(),
            delta_qty: i64::try_from(offer.qty).unwrap_or(i64::MAX),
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
            qty: offer.qty,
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
    let mut event = ProgressEvent::new(domain::enums::ObjectiveKind::ArmoryRedeem, 1);
    event.value_cents = i64::try_from(cost).unwrap_or(i64::MAX);
    event.source = Some("armory".to_string());
    event.sku = Some(offer.sku.clone());
    event.at_ms = Some(now_ms);
    world.record_progress_event(profile_id, event);
    let credits_after = world
        .player_progression(profile_id)
        .map_or(0, |state| state.armory.credits);
    world.revision = world.revision.saturating_add(1);
    Ok(ArmoryRedeemResult {
        offer,
        redemption,
        credits_after,
        cost_basis_cents,
    })
}
