//! Scripted credit collateral, borrowing, repayment and bundle lifecycle.

use domain::enums::TradePlatform;
use engine::credit::{CreditBorrowRequest, CreditCollateralRequest, CreditRepayRequest};
use engine::lots::CreateBundleRequest;
use engine::venues::StackLine;
use engine::world::World;

use super::{ScriptProfile, T0};

#[allow(clippy::too_many_lines)]
pub(in crate::harness::agent) fn attempt_credit_and_bundle(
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
            && world.available_units_for(TradePlatform::NonMarket, &state.primary, &stack.sku, true)
                > 0
        {
            let available = world
                .available_units_for(TradePlatform::NonMarket, &state.primary, &stack.sku, true)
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
            && world.available_units_for(TradePlatform::NonMarket, &state.primary, &stack.sku, true)
                > 0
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
