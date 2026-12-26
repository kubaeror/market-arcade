//! Armory Pass purchase and activation (profiles and non-profile actors).

use domain::enums::Wallet;

use super::super::events::ProgressEvent;
use super::super::state::{ArmoryPass, PlayerArmoryState};
use super::current_rotation_index;
use crate::error::WorldError;
use crate::ledger::LedgerKind;
use crate::mib::MibSignal;
use crate::world::World;

/// Buys and activates one Armory Pass from Vault Balance ($9.99). Works for
/// profiles and non-profile venue-account actors/bots (Task 11 hook).
/// Requires a free slot (max 5 concurrent active passes).
///
/// # Errors
///
/// Returns [`WorldError::ArmoryPassLimit`], [`WorldError::InsufficientFunds`]
/// or profile errors.
#[allow(clippy::too_many_lines)]
pub fn buy_armory_pass(
    world: &mut World,
    actor_id: &str,
    now_ms: i64,
) -> Result<ArmoryPass, WorldError> {
    if actor_id.trim().is_empty() {
        return Err(WorldError::Domain(domain::DomainError::Validation(
            "actor id must not be empty".to_string(),
        )));
    }
    let is_profile = world.profile(actor_id).is_some();
    if is_profile {
        let profile = world.profile(actor_id).ok_or(WorldError::ProfileNotFound)?;
        if profile.retired {
            return Err(WorldError::ProfileRetired);
        }
    } else {
        world.ensure_venue_account(actor_id)?;
    }
    let max_active = world.rules.armory.max_active_passes;
    let active = world
        .armory_state_for(actor_id)
        .map_or(0, PlayerArmoryState::active_pass_count);
    if active >= usize::from(max_active) {
        return Err(WorldError::ArmoryPassLimit { max: max_active });
    }
    let price = world.rules.armory.pass_price_cents.max(1);
    let balance = world.venue_balance(actor_id, Wallet::Vault);
    if balance < price {
        return Err(WorldError::InsufficientFunds {
            required_cents: price,
            available_cents: balance,
        });
    }
    let world_time_ms = world.world_time_ms;
    let rotation = current_rotation_index(world);
    world.debit_venue_wallet(
        actor_id,
        Wallet::Vault,
        price,
        LedgerKind::ArmoryPass,
        Some("armory_pass".to_string()),
        "Armory Pass purchase",
        now_ms,
    )?;
    crate::economy::house_collect_fee(
        world,
        price,
        Some("armory_pass".to_string()),
        "Armory Pass purchase",
        now_ms,
    )?;
    world.record_fee_paid(actor_id, price);
    let pass = {
        let state = world.ensure_armory_state_mut(actor_id)?;
        let serial = state.next_pass_serial;
        state.next_pass_serial = serial.saturating_add(1);
        let pass = ArmoryPass {
            id: format!("apass_{serial:06}"),
            activated_at_ms: world_time_ms,
            xp_credit_progress: 0,
            completed: false,
            completed_at_ms: None,
            rotation_index: rotation,
            credits_earned: 0,
        };
        state.passes.push(pass.clone());
        pass
    };
    world.progression.armory.total_passes_bought = world
        .progression
        .armory
        .total_passes_bought
        .saturating_add(1);
    if is_profile {
        if let Some(profile) = world.profile_mut(actor_id) {
            profile.push_notification(
                now_ms,
                world_time_ms,
                "armory_pass_activated",
                "Armory Pass activated",
                &format!(
                    "{} activated for {} from Vault Balance.",
                    pass.id,
                    domain::format_usd_cents(price)
                ),
            );
            profile.push_journal(
                now_ms,
                world_time_ms,
                "armory_pass",
                &format!("Activated Armory Pass {}", pass.id),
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
                "Activated an Armory Pass.",
            );
        }
    }
    crate::progression::emit_progression_signal(
        world,
        MibSignal::CapitalFlow {
            profile_id: Some(actor_id.to_string()),
            wallet: Wallet::Vault,
            amount_cents: price,
            direction: "outflow".to_string(),
            source: "armory_pass".to_string(),
        },
    );
    crate::progression::emit_progression_signal(
        world,
        MibSignal::AttentionSignal {
            sku: None,
            score_bps: 2_000,
            reason: "armory_pass_activated".to_string(),
            related_id: Some(pass.id.clone()),
        },
    );
    if is_profile {
        let mut event = ProgressEvent::new(domain::enums::ObjectiveKind::ArmoryPass, 1);
        event.source = Some("armory".to_string());
        event.at_ms = Some(now_ms);
        // Pass activation precedes any XP accrual.
        world.record_progress_event(actor_id, event);
    }
    world.revision = world.revision.saturating_add(1);
    Ok(pass)
}
