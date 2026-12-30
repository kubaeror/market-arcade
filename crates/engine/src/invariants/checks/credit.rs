//! Credit and deadline state invariant check.

use std::collections::BTreeSet;

use crate::invariants::{InvariantOutcome, InvariantScope, InvariantViolation, fail};
use crate::world::World;

#[allow(clippy::too_many_lines)]
pub(crate) fn check_credit_and_deadlines(
    world: &World,
    _scope: &InvariantScope,
) -> Result<InvariantOutcome, InvariantViolation> {
    if world.credit.house_credit_outstanding_cents < 0
        || world.credit.house_credit_budget_cents < 0
        || world.credit.total_bad_debt_cents < 0
    {
        return Err(fail(
            "credit_and_deadline_state",
            "credit house counters are negative".to_string(),
        ));
    }
    let mut samples = 0u64;
    for (actor, account) in &world.credit.accounts {
        if let Some(loan) = &account.loan {
            if loan.principal_cents <= 0 || loan.accrued_interest_cents < 0 {
                return Err(fail(
                    "credit_and_deadline_state",
                    format!("credit account `{actor}` has invalid loan amounts"),
                ));
            }
            if let Some(profile) = world.profile(actor)
                && profile.debt_cents != loan.debt_cents()
            {
                return Err(fail(
                    "credit_and_deadline_state",
                    format!(
                        "profile `{actor}` debt {} != loan debt {}",
                        profile.debt_cents,
                        loan.debt_cents()
                    ),
                ));
            }
        } else if let Some(profile) = world.profile(actor)
            && profile.debt_cents != 0
        {
            return Err(fail(
                "credit_and_deadline_state",
                format!("profile `{actor}` debt {} without loan", profile.debt_cents),
            ));
        }
        samples = samples.saturating_add(1);
    }
    let insurance = &world.credit.insurance;
    if insurance.total_premiums_cents < 0
        || insurance.total_external_funding_cents < 0
        || insurance.total_claims_paid_cents < 0
        || insurance.total_claims_uncovered_cents < 0
        || insurance.total_default_auction_recovered_cents < 0
        || insurance.total_default_auction_refunded_cents < 0
        || insurance
            .house_default_losses
            .values()
            .any(|loss| *loss <= 0)
    {
        return Err(fail(
            "credit_and_deadline_state",
            "credit insurance counters or losses are invalid".to_string(),
        ));
    }
    for (id, policy) in &insurance.policies {
        if policy.id != *id
            || policy.covered_cents <= 0
            || policy.premium_cents < 0
            || policy.paid_cents < 0
            || policy.paid_cents > policy.covered_cents
            || policy.uncovered_cents < 0
            || policy.paid_cents.saturating_add(policy.uncovered_cents) > policy.covered_cents
            || !matches!(
                policy.status.as_str(),
                "active" | "expired" | "cancelled" | "claimed"
            )
            || policy.expires_at_ms <= policy.opened_at_ms
        {
            return Err(fail(
                "credit_and_deadline_state",
                format!("insurance policy `{id}` has invalid bounds/status"),
            ));
        }
        if policy.status == "claimed"
            && policy.reference_kind == "interbank"
            && let Some(loan) = world.credit.interbank.loans.get(&policy.reference_id)
            && policy.paid_cents > loan.written_off_cents
        {
            return Err(fail(
                "credit_and_deadline_state",
                format!(
                    "insurance policy `{id}` paid {} above unsecured shortfall {}",
                    policy.paid_cents, loan.written_off_cents
                ),
            ));
        }
        samples = samples.saturating_add(1);
    }
    for (id, auction) in &insurance.default_auctions {
        if auction.id != *id
            || auction.debt_cents <= 0
            || auction.collateral_value_cents < 0
            || auction.returned_collateral_value_cents < 0
            || auction.returned_collateral_value_cents > auction.collateral_value_cents
            || auction.returned_collateral_value_cents > auction.debt_cents
            || auction.surplus_fallback_cents < 0
            || auction.recovered_cents < 0
            || auction.borrower_refund_cents < 0
            || auction.guarantee_paid_cents < 0
            || !matches!(
                auction.status.as_str(),
                "live" | "settled" | "unsold" | "cancelled"
            )
        {
            return Err(fail(
                "credit_and_deadline_state",
                format!("default auction `{id}` has invalid amounts/status"),
            ));
        }
        if auction.status == "live" {
            let lot_ok = world.lots.lots.get(&auction.lot_id).is_some_and(|lot| {
                lot.status == crate::lots::LotStatus::Live && lot.owner_id == auction.lender_actor
            });
            if !lot_ok {
                return Err(fail(
                    "credit_and_deadline_state",
                    format!(
                        "live default auction `{id}` lot `{}` is missing/closed/foreign",
                        auction.lot_id
                    ),
                ));
            }
        }
        samples = samples.saturating_add(1);
    }
    let deadlines = &world.deadlines;
    let stage_count = crate::sim::deadlines::DeadlineStage::ALL.len() as u64;
    if deadlines.stage_last_tick.len() as u64 > stage_count {
        return Err(fail(
            "credit_and_deadline_state",
            "deadline stage map exceeds canonical stage count".to_string(),
        ));
    }
    let canonical_stages: BTreeSet<&str> = crate::sim::deadlines::DeadlineStage::ALL
        .iter()
        .map(|stage| stage.as_str())
        .collect();
    if deadlines
        .stage_last_tick
        .keys()
        .any(|key| !canonical_stages.contains(key.as_str()))
    {
        return Err(fail(
            "credit_and_deadline_state",
            "deadline stage map contains an unknown stage key".to_string(),
        ));
    }
    let max_tick = deadlines.last_tick_index.unwrap_or(0).saturating_add(1);
    if deadlines.stage_runs > deadlines.ticks.saturating_mul(stage_count)
        || deadlines.missed_stage_ticks > max_tick.saturating_mul(stage_count)
    {
        return Err(fail(
            "credit_and_deadline_state",
            "deadline stage counters exceed maximum possible".to_string(),
        ));
    }
    Ok(InvariantOutcome { samples })
}
