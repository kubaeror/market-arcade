use domain::Wallet;

use super::super::INTERBANK_COLLATERAL_MARKER;
use super::types::InterbankLoan;
use crate::economy::post_transfer;
use crate::ledger::LedgerKind;
use crate::world::World;

impl World {
    /// Current guarded collateral and market value of one interbank loan's
    /// pledged inventory.
    #[must_use]
    pub fn interbank_loan_collateral_value(&self, loan: &InterbankLoan) -> (i64, i64) {
        let mut collateral = 0i64;
        let mut market = 0i64;
        for id in &loan.collateral_instances {
            if let Some(instance) = self.inventory.instances.get(id)
                && instance.owner_id == loan.borrower_actor
                && instance.collateral_id.as_deref() == Some(INTERBANK_COLLATERAL_MARKER)
            {
                let value = self.credit_guarded_instance_market_value(instance);
                let (coll, _) = self.credit_collateral_value_for_sku(&instance.sku, value);
                market = market.saturating_add(value);
                collateral = collateral.saturating_add(coll);
            }
        }
        for id in &loan.collateral_stacks {
            if let Some(stack) = self.inventory.stacks.get(id)
                && stack.owner_id == loan.borrower_actor
                && stack.collateral_id.as_deref() == Some(INTERBANK_COLLATERAL_MARKER)
            {
                let value = self.credit_guarded_stack_units_market_value(stack, stack.qty);
                let (coll, _) = self.credit_collateral_value_for_sku(&stack.sku, value);
                market = market.saturating_add(value);
                collateral = collateral.saturating_add(coll);
            }
        }
        (collateral, market)
    }

    pub(super) fn release_interbank_loan_collateral(
        &mut self,
        borrower_actor: &str,
        instances: &[String],
        stacks: &[String],
        seize_to: Option<&str>,
    ) {
        for id in instances {
            let Some(instance) = self.inventory.instances.get(id).cloned() else {
                continue;
            };
            if instance.owner_id != borrower_actor
                || instance.collateral_id.as_deref() != Some(INTERBANK_COLLATERAL_MARKER)
            {
                continue;
            }
            if let Some(to) = seize_to {
                let _ = self.record_supply_transfer(&instance.sku, 1, borrower_actor, to, Some(id));
                if let Some(stored) = self.inventory.instances.get_mut(id) {
                    stored.owner_id = to.to_string();
                    stored.collateral_id = None;
                }
                self.inventory.on_instance_owner_changed(id, borrower_actor);
            } else if let Some(stored) = self.inventory.instances.get_mut(id) {
                stored.collateral_id = None;
            }
        }
        for id in stacks {
            let Some(stack) = self.inventory.stacks.get(id).cloned() else {
                continue;
            };
            if stack.owner_id != borrower_actor
                || stack.collateral_id.as_deref() != Some(INTERBANK_COLLATERAL_MARKER)
            {
                continue;
            }
            if let Some(to) = seize_to {
                let _ =
                    self.record_supply_transfer(&stack.sku, stack.qty, borrower_actor, to, None);
                if let Some(stored) = self.inventory.stacks.get_mut(id) {
                    stored.owner_id = to.to_string();
                    stored.collateral_id = None;
                }
                self.inventory
                    .on_stack_removed(id, borrower_actor, &stack.sku);
                self.inventory.on_stack_inserted(id, to, &stack.sku);
            } else if let Some(stored) = self.inventory.stacks.get_mut(id) {
                stored.collateral_id = None;
            }
        }
        if self.profile(borrower_actor).is_some() {
            let _ = self.refresh_profile_inventory_fvm(borrower_actor);
        }
        if let Some(to) = seize_to
            && self.profile(to).is_some()
        {
            let _ = self.refresh_profile_inventory_fvm(to);
        }
        self.refresh_agent_accounting_if_bot(borrower_actor);
        if let Some(to) = seize_to {
            self.refresh_agent_accounting_if_bot(to);
        }
    }

    #[allow(clippy::too_many_lines)]
    pub(super) fn liquidate_interbank_loan(&mut self, loan_id: &str, now_ms: i64) {
        self.accrue_interbank_loan_to(loan_id, now_ms);
        let Some(loan) = self.credit.interbank.loans.get(loan_id).cloned() else {
            return;
        };
        if !loan.is_active() {
            return;
        }
        let debt = loan.debt_cents().max(0);
        if debt <= 0 {
            self.close_interbank_loan(loan_id, "repaid", now_ms);
            return;
        }
        let available = self
            .venue_balance(&loan.borrower_actor, Wallet::Vault)
            .max(0);
        let cash_paid = available.min(debt).max(0);
        if cash_paid > 0 {
            let interest_part = cash_paid.min(loan.accrued_interest_cents.max(0));
            let principal_part = cash_paid.saturating_sub(interest_part);
            let mut fee_paid = 0i64;
            if interest_part > 0
                && let Ok(fee) = self.route_interbank_interest(
                    &loan.borrower_actor,
                    &loan.lender_actor,
                    loan_id,
                    interest_part,
                    now_ms,
                )
            {
                fee_paid = fee;
            }
            if principal_part > 0 {
                let _ = post_transfer(
                    self,
                    &loan.borrower_actor,
                    &loan.lender_actor,
                    Wallet::Vault,
                    principal_part,
                    LedgerKind::InterbankRepayment,
                    Some(loan_id.to_string()),
                    "Interbank default recovery",
                    now_ms,
                );
            }
            if let Some(stored) = self.credit.interbank.loans.get_mut(loan_id) {
                stored.accrued_interest_cents = stored
                    .accrued_interest_cents
                    .saturating_sub(interest_part)
                    .max(0);
                stored.principal_cents =
                    stored.principal_cents.saturating_sub(principal_part).max(0);
                stored.total_interest_paid_cents = stored
                    .total_interest_paid_cents
                    .saturating_add(interest_part);
                stored.total_principal_repaid_cents = stored
                    .total_principal_repaid_cents
                    .saturating_add(principal_part);
            }
            self.credit.interbank.total_repayments_cents = self
                .credit
                .interbank
                .total_repayments_cents
                .saturating_add(cash_paid);
            self.credit.interbank.total_interest_paid_cents = self
                .credit
                .interbank
                .total_interest_paid_cents
                .saturating_add(interest_part);
            self.credit.interbank.total_house_fees_cents = self
                .credit
                .interbank
                .total_house_fees_cents
                .saturating_add(fee_paid);
        }
        let remaining = debt.saturating_sub(cash_paid).max(0);
        if remaining > 0 {
            if let Some(stored) = self.credit.interbank.loans.get_mut(loan_id) {
                stored.principal_cents = 0;
                stored.accrued_interest_cents = 0;
                stored.written_off_cents = remaining;
            }
            self.credit.interbank.total_defaults =
                self.credit.interbank.total_defaults.saturating_add(1);
            self.credit.interbank.total_liquidations =
                self.credit.interbank.total_liquidations.saturating_add(1);
            self.credit.interbank.total_bad_debt_cents = self
                .credit
                .interbank
                .total_bad_debt_cents
                .saturating_add(remaining);
            let _ = self.insurance_create_default_auction_for_loan(&loan, remaining, now_ms);
            self.close_interbank_loan(loan_id, "defaulted", now_ms);
        } else {
            self.close_interbank_loan(loan_id, "repaid", now_ms);
        }
        self.revision = self.revision.saturating_add(1);
        self.refresh_agent_accounting_if_bot(&loan.borrower_actor);
        self.refresh_agent_accounting_if_bot(&loan.lender_actor);
    }
}
