//! Scripted-agent world setup, collateral fixtures and vault-state probes.

use std::collections::{BTreeMap, BTreeSet};

use domain::catalog::Catalog;
use domain::content::ContentBundle;
use domain::enums::{ContactId, Difficulty};
use engine::contacts::ContactTrustState;
use engine::progression::armory;
use engine::vault::{CheckoutLineRequest, CheckoutRequest, IntakeState};
use engine::world::{World, initialize_new_world};

use super::activity::prediction_buy;
use super::{ScriptProfile, T0};
use crate::harness::HARNESS_SEED;

pub(super) fn set_contact_level(
    world: &mut World,
    profile_id: &str,
    contact: ContactId,
    level: u8,
) {
    if let Some(profile) = world.profile_mut(profile_id)
        && let Some(entry) = profile.contacts.get_mut(&contact)
    {
        entry.unlocked = true;
        entry.level = level;
        if entry.xp <= 0 {
            entry.xp = 1;
        }
    } else if let Some(profile) = world.profile_mut(profile_id) {
        profile.contacts.insert(
            contact,
            ContactTrustState {
                xp: 1,
                level,
                unlocked: true,
            },
        );
    }
}

pub(super) fn cheapest_stacks(world: &World, profile: &str) -> Vec<(String, i64)> {
    let mut candidates: Vec<(i64, String)> = world
        .catalog
        .skus
        .iter()
        .filter(|(_, meta)| meta.stackable)
        .map(|(sku, meta)| (meta.seed_price_cents, sku.clone()))
        .collect();
    candidates.sort();
    let mut out = Vec::new();
    for (_, sku) in candidates.into_iter().take(40) {
        if world.vault_stock_units(&sku) == 0 {
            continue;
        }
        if let Ok(quote) = engine::vault::sku_quote(world, &sku, Some(profile))
            && quote.sale_cents > 0
        {
            out.push((sku, quote.sale_cents));
            if out.len() >= 2 {
                break;
            }
        }
    }
    out
}

/// Moderate-priced stackables suitable for a meaningful credit collateral
/// fixture (avoids the cheapest-stack 1-2c loan that rounds utilization to 0).
pub(super) fn collateral_stacks(world: &World, profile: &str) -> Vec<(String, i64)> {
    let mut candidates: Vec<(i64, String)> = world
        .catalog
        .skus
        .iter()
        .filter(|(_, meta)| meta.stackable && (200..=900).contains(&meta.seed_price_cents))
        .map(|(sku, meta)| (meta.seed_price_cents, sku.clone()))
        .collect();
    candidates.sort();
    let mut out = Vec::new();
    for (_, sku) in candidates {
        if world.vault_stock_units(&sku) < 4 {
            continue;
        }
        if let Ok(quote) = engine::vault::sku_quote(world, &sku, Some(profile))
            && quote.sale_cents > 0
        {
            out.push((sku, quote.sale_cents));
            if out.len() >= 2 {
                break;
            }
        }
    }
    if out.is_empty() {
        cheapest_stacks(world, profile)
    } else {
        out
    }
}

pub(super) fn buy_stack(
    world: &mut World,
    profile: &str,
    sku: &str,
    now_ms: i64,
) -> Result<String, engine::WorldError> {
    let quote = engine::vault::sku_quote(world, sku, Some(profile))?;
    let balance = world.profile(profile).map_or(0, |p| p.balances.vault_cents);
    if quote.sale_cents > balance {
        return Err(engine::WorldError::InvalidAmount(
            "harness balance too low".to_string(),
        ));
    }
    let request = CheckoutRequest {
        items: vec![CheckoutLineRequest {
            instance_id: None,
            sku: Some(sku.to_string()),
            qty: Some(1),
            expected_unit_price_cents: Some(quote.sale_cents),
        }],
        expected_total_cents: Some(quote.sale_cents),
        accept_changed: false,
    };
    let result = world.execute_checkout(profile, &request, now_ms)?;
    result
        .purchased_stacks
        .first()
        .map(|line| line.stack_id.clone())
        .ok_or_else(|| engine::WorldError::InvalidQty("no stack purchased".to_string()))
}

pub(in crate::harness::agent) fn theme_average_fvm(world: &World, skus: &BTreeSet<String>) -> i64 {
    if skus.is_empty() {
        return 0;
    }
    let mut total = 0i64;
    let mut count = 0i64;
    for sku in skus {
        if let Ok(quote) = world.quote(sku, None) {
            total = total.saturating_add(quote.fvm_cents);
            count += 1;
        }
    }
    if count == 0 { 0 } else { total / count }
}

pub(in crate::harness::agent) fn record_vault_states(
    world: &World,
    state: &mut ScriptProfile,
) -> u64 {
    let mut non_open = 0u64;
    for (sku, vault_state) in &world.vault.skus {
        let current = vault_state.intake_state;
        if current != IntakeState::Open {
            non_open += 1;
        }
        if let Some(previous) = state.previous_states.insert(sku.clone(), current)
            && previous != IntakeState::Full
            && current == IntakeState::Full
        {
            state.full_episodes += 1;
        }
    }
    non_open
}

pub(in crate::harness::agent) fn setup_world(
    catalog: &Catalog,
    content: &ContentBundle,
    difficulty: Difficulty,
) -> Result<(World, ScriptProfile), engine::WorldError> {
    let config = content.config.clone();
    let mut world = initialize_new_world(catalog, content, &config, HARNESS_SEED, T0)?;
    let primary = world
        .create_profile("Harness Trader", difficulty, None, T0)?
        .id;
    let secondary = world
        .create_profile("Harness Collector", difficulty, None, T0)?
        .id;
    set_contact_level(&mut world, &primary, ContactId::CipherNowak, 2);
    set_contact_level(&mut world, &primary, ContactId::IrisChen, 3);
    set_contact_level(&mut world, &primary, ContactId::MiraOkafor, 4);
    let _ = world.join_league(&primary, T0);
    let _ = armory::buy_armory_pass(&mut world, &primary, T0);
    // Seed realistic pass XP (within the daily quest cap) so the scripted
    // profile completes the pass and can attempt Armory redemptions.
    let pass_xp = u64::from(world.rules.armory.credits_per_pass)
        .saturating_mul(world.rules.armory.xp_per_credit);
    let _ = armory::earn_profile_xp(&mut world, &primary, "quest", pass_xp, T0);
    let _ = world.ensure_prediction_markets(T0);
    let mut state = ScriptProfile {
        primary: primary.clone(),
        secondary,
        stack_collateral: None,
        stack_lot: None,
        credit_attempted: false,
        credit_repay_attempted: false,
        credit_repaid: false,
        injected_external_inflow_cents: 0,
        bundle_attempted: false,
        prediction_buys: 0,
        quiet_deals_target: 4,
        quiet_attempts: 0,
        market_trades: 0,
        armory_redeem_attempts: 0,
        previous_states: BTreeMap::new(),
        full_episodes: 0,
        first_profit_tick: None,
        peak_credit_util: 0,
        peak_credit_outstanding: 0,
        peak_active_promos: 0,
        theme_skus: BTreeSet::new(),
        initial_theme_fvm: 0,
    };
    let rotation = armory::current_rotation_index(&world);
    for offer in armory::armory_offers(&world, rotation) {
        state.theme_skus.insert(offer.sku);
    }
    state.initial_theme_fvm = theme_average_fvm(&world, &state.theme_skus);
    let stacks = collateral_stacks(&world, &primary);
    if let Some((first_sku, _)) = stacks.first() {
        // Hold moderate-priced units from the Vault as part of the scripted
        // purchases, and seed a larger collateral stack fixture (keys have the
        // lowest haircut) so the loan is meaningful against the $1M house
        // credit budget and utilization is non-zero even on hardcore.
        for _ in 0..2 {
            match buy_stack(&mut world, &primary, first_sku, T0) {
                Ok(id) => {
                    if state.stack_collateral.is_none() {
                        state.stack_collateral = Some(id);
                    }
                }
                Err(_) => break,
            }
        }
        // Keys are non-tradable and rejected as credit collateral; use a
        // deterministic tradable case stack as the large collateral fixture.
        let fixture_sku = world
            .catalog
            .skus
            .iter()
            .filter(|(sku, meta)| {
                meta.stackable && meta.category == "cases_capsules" && world.is_sku_tradable(sku)
            })
            .map(|(sku, _)| sku.clone())
            .min()
            .unwrap_or_else(|| first_sku.clone());
        let fixture_qty = 200u64;
        let basis = world.catalog.sku(&fixture_sku).map_or(10_000, |meta| {
            meta.seed_price_cents
                .max(1)
                .saturating_mul(i64::try_from(fixture_qty).unwrap_or(1))
        });
        if let Ok(id) = world.mint_stack(
            &primary,
            &fixture_sku,
            fixture_qty,
            basis,
            "harness_collateral",
            None,
            None,
        ) {
            // Explicitly book the injected fixture as external inflow so it is
            // excluded from league/trading performance metrics.
            if let Some(profile) = world.profile_mut(&primary) {
                profile.external_inflow_cents = profile.external_inflow_cents.saturating_add(basis);
            }
            state.injected_external_inflow_cents = basis;
            state.stack_collateral = Some(id);
        }
    }
    if let Some((second_sku, _)) = stacks.get(1)
        && let Ok(id) = buy_stack(&mut world, &primary, second_sku, T0)
    {
        state.stack_lot = Some(id);
    }
    // Second profile also holds a little Vault cash through normal starting balance.
    prediction_buy(&mut world, &primary, 0, T0);
    state.prediction_buys = 1;
    Ok((world, state))
}
