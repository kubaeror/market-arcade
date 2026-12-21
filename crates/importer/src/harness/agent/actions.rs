//! Scripted-agent setup and action helpers (Vault checkout, Market trade,
//! Quiet indication, loan/bundle, predictions and Armory) for the harness.

use std::collections::{BTreeMap, BTreeSet};

use domain::catalog::Catalog;

use crate::harness::HARNESS_SEED;
use domain::content::ContentBundle;
use domain::enums::{ContactId, Difficulty};
use engine::contacts::ContactTrustState;
use engine::credit::{CreditBorrowRequest, CreditCollateralRequest, CreditRepayRequest};
use engine::lots::CreateBundleRequest;
use engine::market::requests::OrderRequest;
use engine::predictions::{OutcomeSide, PredictionMarketStatus, PredictionTradeRequest};
use engine::progression::armory;
use engine::quiet::{QuietIndicationRequest, QuietIndicationSide};
use engine::vault::{CheckoutLineRequest, CheckoutRequest, IntakeState};
use engine::venues::StackLine;
use engine::world::{World, initialize_new_world};

const T0: i64 = 7 * 86_400_000 * 1000;
pub(super) const CHUNK_TICKS: u64 = 12;

#[allow(clippy::struct_excessive_bools)]
pub(super) struct ScriptProfile {
    pub(super) primary: String,
    pub(super) secondary: String,
    pub(super) stack_collateral: Option<String>,
    pub(super) stack_lot: Option<String>,
    pub(super) credit_attempted: bool,
    pub(super) credit_repay_attempted: bool,
    pub(super) credit_repaid: bool,
    pub(super) injected_external_inflow_cents: i64,
    pub(super) bundle_attempted: bool,
    pub(super) prediction_buys: u32,
    pub(super) quiet_deals_target: u32,
    pub(super) quiet_attempts: u32,
    pub(super) market_trades: u32,
    pub(super) armory_redeem_attempts: u32,
    pub(super) previous_states: BTreeMap<String, IntakeState>,
    pub(super) full_episodes: u64,
    pub(super) first_profit_tick: Option<u64>,
    pub(super) peak_credit_util: i64,
    pub(super) peak_credit_outstanding: i64,
    pub(super) peak_active_promos: u64,
    pub(super) theme_skus: BTreeSet<String>,
    pub(super) initial_theme_fvm: i64,
}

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

pub(super) fn theme_average_fvm(world: &World, skus: &BTreeSet<String>) -> i64 {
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

pub(super) fn record_vault_states(world: &World, state: &mut ScriptProfile) -> u64 {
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

pub(super) fn prediction_buy(world: &mut World, profile: &str, index: u32, now_ms: i64) {
    let market_id = world
        .predictions
        .markets
        .values()
        .filter(|market| market.status == PredictionMarketStatus::Open)
        .map(|market| market.id.clone())
        .min();
    let Some(market_id) = market_id else {
        return;
    };
    let side = if index.is_multiple_of(2) {
        OutcomeSide::Yes
    } else {
        OutcomeSide::No
    };
    let _ = world.execute_prediction_trade(
        profile,
        &PredictionTradeRequest {
            market_id,
            side: side.as_str().to_string(),
            action: "buy".to_string(),
            amount_cents: Some(200),
            ..PredictionTradeRequest::default()
        },
        now_ms,
    );
}

pub(super) fn quiet_buy_indication(world: &mut World, profile: &str, now_ms: i64) -> bool {
    let Ok(indications) = world.quiet_indications(profile) else {
        return false;
    };
    let balance = world.profile(profile).map_or(0, |p| p.balances.vault_cents);
    let mut best: Option<(QuietIndicationRequest, (i64, i64))> = None;
    for indication in indications {
        if indication.side != QuietIndicationSide::Ask || indication.qty_remaining == 0 {
            continue;
        }
        // Use the existing indication/counterparty pricing as-is (never
        // rewrite market marks in the harness); verify the mark is positive
        // and bounded by the live catalog price ceiling.
        let fvm_cents = world
            .quote(&indication.sku, Some(profile))
            .map_or(0, |quote| quote.fvm_cents);
        let max_seed_price = world
            .catalog
            .skus
            .values()
            .map(|meta| meta.seed_price_cents)
            .max()
            .unwrap_or(0)
            .max(1);
        assert!(
            fvm_cents > 0 && fvm_cents <= max_seed_price.saturating_mul(2),
            "quiet indication `{}` FVM {fvm_cents} outside catalog-backed range (<= {})",
            indication.id,
            max_seed_price.saturating_mul(2)
        );
        let request = QuietIndicationRequest {
            indication_id: indication.id.clone(),
            qty: 1,
            give_instances: Vec::new(),
            give_stacks: Vec::new(),
        };
        let Ok(preview) = world.preview_quiet_indication(profile, &request) else {
            continue;
        };
        if preview.cut_cents <= 0
            || preview.profile_required_vault_cents <= 0
            || preview.profile_required_vault_cents > balance.saturating_sub(500)
        {
            continue;
        }
        let score = (preview.receive_fvm_cents, preview.cut_cents);
        let replace = best
            .as_ref()
            .is_none_or(|(existing_request, existing_score)| {
                let _ = existing_request;
                score > *existing_score
            });
        if replace {
            best = Some((request, score));
        }
    }
    let Some((request, _score)) = best else {
        return false;
    };
    let tape_before = world.tape.entries.len();
    if world
        .execute_quiet_indication(profile, &request, now_ms)
        .is_ok()
    {
        // Quiet Ledger privacy invariant: no public tape entry appears.
        assert_eq!(
            world.tape.entries.len(),
            tape_before,
            "quiet settlement must not append public tape entries"
        );
        return true;
    }
    false
}

pub(super) fn market_trade(world: &mut World, profile: &str, now_ms: i64) {
    let mut candidates: Vec<String> = world.bots.hot_skus.clone();
    if candidates.is_empty() {
        candidates = world
            .catalog
            .skus
            .keys()
            .filter(|sku| !world.catalog.sku(sku).is_some_and(|m| m.stackable))
            .take(24)
            .cloned()
            .collect();
    }
    for sku in candidates {
        let Ok(book) = world.order_book(&sku, Some(profile), 5) else {
            continue;
        };
        if book.asks.is_empty() {
            continue;
        }
        let preview_request = OrderRequest {
            kind: "market".to_string(),
            side: "buy".to_string(),
            sku: sku.clone(),
            qty: 1,
            ..OrderRequest::default()
        };
        let Ok(preview) = world.preview_order(profile, &preview_request) else {
            continue;
        };
        let Some(confirm) = preview.confirm_price_cents else {
            continue;
        };
        if preview.escrow_required_cents > world.owner_available_cash(profile) {
            continue;
        }
        let request = OrderRequest {
            max_price_per_unit_cents: Some(confirm),
            ..preview_request
        };
        let _ = world.place_order(profile, &request, now_ms);
        return;
    }
}

pub(super) fn market_sell_if_unlocked(world: &mut World, profile: &str, now_ms: i64) {
    let mut candidates: Vec<String> = world.bots.hot_skus.clone();
    candidates.extend(world.catalog.skus.keys().cloned());
    for sku in candidates {
        let stackable = world.catalog.sku(&sku).is_some_and(|meta| meta.stackable);
        if world.available_units(profile, &sku, stackable) == 0 {
            continue;
        }
        let preview_request = OrderRequest {
            kind: "market".to_string(),
            side: "sell".to_string(),
            sku: sku.clone(),
            qty: 1,
            ..OrderRequest::default()
        };
        let Ok(preview) = world.preview_order(profile, &preview_request) else {
            continue;
        };
        let Some(confirm) = preview.confirm_price_cents else {
            continue;
        };
        if preview.immediate_fill_qty == 0 {
            continue;
        }
        let request = OrderRequest {
            min_price_per_unit_cents: Some(confirm),
            ..preview_request
        };
        if world.place_order(profile, &request, now_ms).is_ok() {
            return;
        }
    }
}

pub(super) fn setup_world(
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
        let fixture_sku = "key-1385_stack";
        let fixture_qty = 200u64;
        let basis = world.catalog.sku(fixture_sku).map_or(10_000, |meta| {
            meta.seed_price_cents
                .max(1)
                .saturating_mul(i64::try_from(fixture_qty).unwrap_or(1))
        });
        if let Ok(id) = world.mint_stack(
            &primary,
            fixture_sku,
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

#[allow(clippy::too_many_lines)]
pub(super) fn attempt_credit_and_bundle(
    world: &mut World,
    state: &mut ScriptProfile,
) -> Result<(), String> {
    let now = world.world_time_ms;
    if !state.credit_attempted {
        state.credit_attempted = true;
        let candidate = state
            .stack_collateral
            .as_ref()
            .and_then(|id| world.inventory.stacks.get(id).cloned());
        if let Some(stack) = candidate
            && world.available_units(&state.primary, &stack.sku, true) > 0
        {
            let available = world
                .available_units(&state.primary, &stack.sku, true)
                .max(1);
            let request = CreditCollateralRequest {
                instance_ids: Vec::new(),
                stacks: vec![StackLine {
                    sku: stack.sku.clone(),
                    qty: available,
                }],
            };
            if world
                .add_credit_collateral(&state.primary, &request, now)
                .is_ok()
            {
                let summary = world.credit_summary(&state.primary);
                let principal = (summary.credit_limit_cents / 2).max(0);
                if principal >= 1
                    && world
                        .borrow_credit(
                            &state.primary,
                            &CreditBorrowRequest {
                                principal_cents: principal,
                                ..CreditBorrowRequest::default()
                            },
                            now,
                        )
                        .is_ok()
                {
                    state.peak_credit_util =
                        state.peak_credit_util.max(world.credit_utilization_bps());
                    state.peak_credit_outstanding = state
                        .peak_credit_outstanding
                        .max(world.credit.house_credit_outstanding_cents);
                }
            }
        }
    }
    if state.credit_attempted && !state.credit_repay_attempted {
        let summary = world.credit_summary(&state.primary);
        if summary.loan.is_some() && world.world_time_ms >= T0 + 20 * 3_600_000 {
            state.credit_repay_attempted = true;
            let debt_before = summary.loan.as_ref().map_or(0, |loan| loan.debt_cents);
            if debt_before <= 0 {
                return Err("scripted loan has non-positive debt before repayment".to_string());
            }
            let outstanding_before = world.credit.house_credit_outstanding_cents;
            let repaid = world
                .repay_credit(
                    &state.primary,
                    &CreditRepayRequest { amount_cents: None },
                    now,
                )
                .map_err(|err| format!("scripted credit repayment failed: {err}"))?;
            let after = world.credit_summary(&state.primary);
            let debt_after = world
                .profile(&state.primary)
                .map_or(i64::MAX, |profile| profile.debt_cents);
            if repaid.amount_paid_cents <= 0
                || repaid.payoff_after_cents != 0
                || !repaid.loan_closed
                || after.loan.is_some()
                || debt_after >= debt_before
                || debt_after != 0
                || world.credit.house_credit_outstanding_cents >= outstanding_before
            {
                return Err(format!(
                    "scripted credit repayment did not close and zero debt (before {debt_before}, after {debt_after}, closed {})",
                    repaid.loan_closed
                ));
            }
            state.credit_repaid = true;
        }
    }
    if !state.bundle_attempted {
        state.bundle_attempted = true;
        let candidate = state
            .stack_lot
            .as_ref()
            .and_then(|id| world.inventory.stacks.get(id).cloned());
        if let Some(stack) = candidate
            && world.available_units(&state.primary, &stack.sku, true) > 0
        {
            let request = CreateBundleRequest {
                stacks: vec![StackLine {
                    sku: stack.sku.clone(),
                    qty: 1,
                }],
                duration_days: 2,
                title: "Harness bundle".to_string(),
                ..CreateBundleRequest::default()
            };
            if let Ok(preview) = world.preview_bundle_lot(&request) {
                let secondary_balance = world
                    .profile(&state.secondary)
                    .map_or(0, |p| p.balances.vault_cents);
                let price = preview
                    .suggested_price_cents
                    .max(1)
                    .min(secondary_balance.max(1));
                let request = CreateBundleRequest {
                    price_cents: price,
                    ..request
                };
                if let Ok(lot) = world.create_bundle_lot(&state.primary, &request, now) {
                    let _ = world.buy_lot_now(&state.secondary, &lot.id, now);
                }
            }
        }
    }
    Ok(())
}

pub(super) fn reachable_armory_offer(world: &World, profile: &str) -> Option<String> {
    let credits = world.armory_credits_for(profile);
    let rotation = armory::current_rotation_index(world);
    armory::armory_offers(world, rotation)
        .into_iter()
        .filter(|offer| i64::try_from(offer.cost_credits).unwrap_or(i64::MAX) <= credits)
        .min_by_key(|offer| offer.cost_credits)
        .map(|offer| offer.id)
}

#[cfg(test)]
mod tests {
    use super::{T0, attempt_credit_and_bundle, quiet_buy_indication, setup_world};
    use domain::enums::Difficulty;
    use std::path::{Path, PathBuf};

    fn data_dir() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data")
    }

    #[test]
    fn quiet_fixture_uses_existing_prices_without_rewriting_market_marks() {
        let (catalog, content) = crate::harness::load_data(&data_dir()).expect("data");
        let (mut world, state) =
            setup_world(&catalog, &content, Difficulty::Standard).expect("world");
        // Advance past the first indication expiry so a second deterministic
        // Quiet round includes a meaningfully priced stackable ask.
        world.advance_ticks(145);
        let markets_before = world.market.skus.clone();
        let now = world.world_time_ms;
        assert!(quiet_buy_indication(&mut world, &state.primary, now));
        assert_eq!(
            world.market.skus, markets_before,
            "quiet harness must not rewrite market valuation fields"
        );
        let entry = world
            .quiet
            .ledger
            .iter()
            .rev()
            .find(|entry| entry.profile_id == state.primary)
            .expect("quiet ledger entry");
        assert!(entry.cut_cents > 0, "selected Quiet trade must have a cut");
        assert!(entry.receive_value_cents > 0);
    }

    #[test]
    fn credit_fixture_books_external_inflow_and_repays_loan() {
        let (catalog, content) = crate::harness::load_data(&data_dir()).expect("data");
        let (mut world, mut state) =
            setup_world(&catalog, &content, Difficulty::Standard).expect("world");
        assert!(state.injected_external_inflow_cents > 0);
        assert!(
            world
                .profile(&state.primary)
                .expect("profile")
                .external_inflow_cents
                >= state.injected_external_inflow_cents
        );
        // Borrow at T0, then advance into the repayment window so the test
        // exercises a real elapsed-time lifecycle rather than borrowing and
        // repaying at the same instant.
        attempt_credit_and_bundle(&mut world, &mut state).expect("credit borrow");
        assert!(state.credit_attempted);
        assert!(!state.credit_repaid, "repayment must wait for its window");
        let opened = world.credit_summary(&state.primary);
        assert!(opened.loan.is_some(), "scripted loan must open at T0");
        let outstanding_opened = world.credit.house_credit_outstanding_cents;
        assert!(outstanding_opened > 0);
        world.world_time_ms = T0 + 20 * 3_600_000;
        attempt_credit_and_bundle(&mut world, &mut state).expect("credit lifecycle");
        assert!(state.credit_repaid, "scripted repayment must execute");
        let summary = world.credit_summary(&state.primary);
        assert!(
            summary.loan.is_none(),
            "loan must be closed after repayment"
        );
        assert_eq!(
            world.profile(&state.primary).expect("profile").debt_cents,
            0
        );
        assert!(
            world.credit.house_credit_outstanding_cents < outstanding_opened,
            "house outstanding must fall after repayment"
        );
        assert_eq!(world.credit.house_credit_outstanding_cents, 0);
    }
}
