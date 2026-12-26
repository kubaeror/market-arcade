#![allow(clippy::wildcard_imports)]

use super::*;
use domain::format_usd_cents;

impl World {
    /// Opens a collateralized loan paying simple daily interest. Principal is
    /// credited to Vault Balance; origination fee is charged from Vault
    /// Balance to House Treasury. Loan disbursement is NOT an external inflow.
    ///
    /// # Errors
    ///
    /// Returns structured LTV/budget/collateral/loan errors; state unchanged
    /// on failure.
    pub fn borrow_credit(
        &mut self,
        actor_id: &str,
        request: &CreditBorrowRequest,
        now_ms: i64,
    ) -> Result<CreditBorrowResult, WorldError> {
        self.credit_validate_actor(actor_id)?;
        let mut trial = self.clone();
        let result = trial.borrow_credit_inner(actor_id, request, now_ms)?;
        *self = trial;
        Ok(result)
    }

    #[allow(clippy::too_many_lines)]
    fn borrow_credit_inner(
        &mut self,
        actor_id: &str,
        request: &CreditBorrowRequest,
        now_ms: i64,
    ) -> Result<CreditBorrowResult, WorldError> {
        self.credit_validate_actor(actor_id)?;
        self.credit_sync_actor(actor_id, now_ms);
        let effective_now = self.credit_effective_now(now_ms);
        let preview = self.preview_credit_borrow(actor_id, request)?;
        if !preview.executable {
            let (max_ltv, _, _) = self.credit_effective_params(actor_id);
            let house_available = self.credit_house_available_cents();
            if request.principal_cents > house_available {
                return Err(WorldError::HouseCreditBudgetExceeded {
                    requested_cents: request.principal_cents,
                    available_cents: house_available,
                });
            }
            return Err(WorldError::LtvExceeded {
                ltv_bps: preview.ltv_bps,
                max_ltv_bps: max_ltv,
            });
        }
        if !request.instance_ids.is_empty() || !request.stacks.is_empty() {
            let _ =
                self.credit_pledge_internal(actor_id, &request.instance_ids, &request.stacks)?;
        }
        let (collateral_value, _) = self.credit_account_collateral_values(actor_id);
        if collateral_value <= 0 {
            return Err(WorldError::InvalidCollateral(
                "no collateral pledged".to_string(),
            ));
        }
        let (max_ltv, rate, _) = self.credit_effective_params(actor_id);
        let config = self.rules.credit.clone();
        let credit_limit = mul_div_sat(collateral_value, max_ltv, 10_000);
        if request.principal_cents > credit_limit {
            let ltv = Self::credit_ltv_bps(request.principal_cents, collateral_value);
            return Err(WorldError::LtvExceeded {
                ltv_bps: ltv,
                max_ltv_bps: max_ltv,
            });
        }
        let house_available = self.credit_house_available_cents();
        if request.principal_cents > house_available {
            return Err(WorldError::HouseCreditBudgetExceeded {
                requested_cents: request.principal_cents,
                available_cents: house_available,
            });
        }
        let fee = mul_div_sat(
            request.principal_cents,
            i64::try_from(config.origination_fee_bps).unwrap_or(100),
            10_000,
        );
        self.credit_ensure_house_budget();
        let serial = self.credit.next_loan_serial;
        self.credit.next_loan_serial = serial.saturating_add(1);
        let loan_id = format!("loan_{serial:06}");
        crate::economy::fund_external_credit_issuance(
            self,
            actor_id,
            Wallet::Vault,
            request.principal_cents,
            LedgerKind::CreditDisbursement,
            Some(loan_id.clone()),
            "Credit principal disbursement",
            now_ms,
        )?;
        if fee > 0 {
            self.debit_venue_wallet(
                actor_id,
                Wallet::Vault,
                fee,
                LedgerKind::CreditFee,
                Some(loan_id.clone()),
                "Credit origination fee",
                now_ms,
            )?;
            crate::economy::house_collect_fee(
                self,
                fee,
                Some(loan_id.clone()),
                "Credit origination fee",
                now_ms,
            )?;
            self.record_fee_paid(actor_id, fee);
        }
        self.credit.house_credit_outstanding_cents = self
            .credit
            .house_credit_outstanding_cents
            .saturating_add(request.principal_cents);
        self.credit.total_fees_cents = self.credit.total_fees_cents.saturating_add(fee);
        let loan = CreditLoan {
            id: loan_id.clone(),
            principal_cents: request.principal_cents,
            accrued_interest_cents: 0,
            opened_at_ms: effective_now,
            last_accrual_ms: effective_now,
            daily_rate_bps: rate,
            origination_fee_cents: fee,
            margin_called_at_ms: None,
            margin_deadline_ms: None,
            accrual_remainder: 0,
            total_interest_accrued_cents: 0,
        };
        let ltv = Self::credit_ltv_bps(request.principal_cents, collateral_value);
        {
            let account = self.credit_account_mut(actor_id);
            account.loan = Some(loan.clone());
            account.total_fees_paid_cents = account.total_fees_paid_cents.saturating_add(fee);
            Self::credit_push_history(
                account,
                now_ms,
                "borrow",
                request.principal_cents,
                ltv,
                Some(loan_id),
                "Loan opened",
            );
        }
        let world_time_ms = self.world_time_ms;
        if let Some(profile) = self.profile_mut(actor_id) {
            profile.debt_cents = request.principal_cents;
            profile.push_notification(
                now_ms,
                world_time_ms,
                "credit_borrowed",
                "Loan disbursed",
                &format!(
                    "Borrowed {} to Vault Balance at {} bps/day (fee {}).",
                    format_usd_cents(request.principal_cents),
                    rate,
                    format_usd_cents(fee)
                ),
            );
            profile.push_journal(
                now_ms,
                world_time_ms,
                "credit_borrow",
                &format!(
                    "Opened credit loan {} for {}",
                    loan.id,
                    format_usd_cents(request.principal_cents)
                ),
            );
        }
        if self.profile(actor_id).is_some() {
            self.record_profile_action(actor_id, "credit_borrow");
        }
        self.revision = self.revision.saturating_add(1);
        let summary = self.credit_summary(actor_id);
        let balance_after = self.venue_balance(actor_id, Wallet::Vault);
        Ok(CreditBorrowResult {
            loan,
            principal_cents: request.principal_cents,
            origination_fee_cents: fee,
            net_disbursement_cents: request.principal_cents.saturating_sub(fee),
            balance_after_cents: balance_after,
            ltv_bps: ltv,
            max_ltv_bps: max_ltv,
            summary,
        })
    }

    /// Repays accrued interest first, then principal. Full repayment releases
    /// all collateral. Early repayment has no penalty.
    ///
    /// # Errors
    ///
    /// Returns structured loan/funds errors; state unchanged on failure.
    #[allow(clippy::too_many_lines)]
    pub fn repay_credit(
        &mut self,
        actor_id: &str,
        request: &CreditRepayRequest,
        now_ms: i64,
    ) -> Result<CreditRepayResult, WorldError> {
        self.ensure_actor_can_act(actor_id)?;
        self.credit_validate_actor(actor_id)?;
        let exists = self
            .credit
            .accounts
            .get(actor_id)
            .is_some_and(|account| account.loan.is_some());
        if !exists {
            return Err(WorldError::CreditNoLoan);
        }
        let mut trial = self.clone();
        trial.credit_sync_actor(actor_id, now_ms);
        let loan = trial
            .credit
            .accounts
            .get(actor_id)
            .and_then(|account| account.loan.clone())
            .ok_or(WorldError::CreditNoLoan)?;
        let payoff = loan.debt_cents();
        if payoff <= 0 {
            return Err(WorldError::CreditNoLoan);
        }
        let requested = request.amount_cents.unwrap_or(payoff);
        if requested <= 0 {
            return Err(WorldError::InvalidCreditAmount(
                "repayment amount must be positive".to_string(),
            ));
        }
        let amount = requested.min(payoff);
        let balance = trial.venue_balance(actor_id, Wallet::Vault);
        if balance < amount {
            return Err(WorldError::InsufficientFunds {
                required_cents: amount,
                available_cents: balance,
            });
        }
        trial.debit_venue_wallet(
            actor_id,
            Wallet::Vault,
            amount,
            LedgerKind::CreditRepayment,
            Some(loan.id.clone()),
            "Credit repayment",
            now_ms,
        )?;
        let interest_paid = amount.min(loan.accrued_interest_cents.max(0));
        let principal_paid = amount.saturating_sub(interest_paid);
        crate::economy::repay_external_credit_principal(&mut trial, principal_paid);
        trial.credit.house_credit_outstanding_cents = trial
            .credit
            .house_credit_outstanding_cents
            .saturating_sub(principal_paid)
            .max(0);
        if interest_paid > 0 {
            crate::economy::house_collect_fee(
                &mut trial,
                interest_paid,
                Some(loan.id.clone()),
                "Credit interest",
                now_ms,
            )?;
            trial.record_fee_paid(actor_id, interest_paid);
            trial.credit.total_interest_collected_cents = trial
                .credit
                .total_interest_collected_cents
                .saturating_add(interest_paid);
        }
        let payoff_after = payoff.saturating_sub(amount);
        let loan_closed = payoff_after == 0;
        let released = if loan_closed {
            trial.credit_release_collateral(actor_id)
        } else {
            (Vec::new(), Vec::new())
        };
        let ltv_after = {
            let (coll, _) = trial.credit_account_collateral_values(actor_id);
            Self::credit_ltv_bps(payoff_after, coll)
        };
        let margin_ltv = i64::try_from(self.rules.credit.margin_call_ltv_bps).unwrap_or(6_500);
        let clears_margin = ltv_after < margin_ltv;
        {
            let account = trial.credit_account_mut(actor_id);
            account.total_interest_paid_cents = account
                .total_interest_paid_cents
                .saturating_add(interest_paid);
            account.total_principal_repaid_cents = account
                .total_principal_repaid_cents
                .saturating_add(principal_paid);
            if loan_closed {
                account.loan = None;
            } else if let Some(stored) = account.loan.as_mut() {
                stored.accrued_interest_cents =
                    stored.accrued_interest_cents.saturating_sub(interest_paid);
                stored.principal_cents = stored.principal_cents.saturating_sub(principal_paid);
                if clears_margin {
                    stored.margin_called_at_ms = None;
                    stored.margin_deadline_ms = None;
                }
            }
            Self::credit_push_history(
                account,
                now_ms,
                "repay",
                amount,
                ltv_after,
                Some(loan.id.clone()),
                if loan_closed {
                    "Loan repaid in full"
                } else {
                    "Partial repayment"
                },
            );
        }
        let world_time_ms = trial.world_time_ms;
        if let Some(profile) = trial.profile_mut(actor_id) {
            profile.debt_cents = payoff_after;
            profile.push_notification(
                now_ms,
                world_time_ms,
                "credit_repay",
                "Loan payment applied",
                &format!(
                    "Paid {} ({} interest, {} principal).",
                    format_usd_cents(amount),
                    format_usd_cents(interest_paid),
                    format_usd_cents(principal_paid)
                ),
            );
            if loan_closed {
                profile.push_journal(
                    now_ms,
                    world_time_ms,
                    "credit_repay",
                    &format!("Repaid credit loan {}", loan.id),
                );
            }
        }
        if trial.profile(actor_id).is_some() {
            trial.record_credit_repay(actor_id, 1);
        }
        trial.revision = trial.revision.saturating_add(1);
        let summary = trial.credit_summary(actor_id);
        let balance_after = trial.venue_balance(actor_id, Wallet::Vault);
        *self = trial;
        Ok(CreditRepayResult {
            amount_paid_cents: amount,
            interest_paid_cents: interest_paid,
            principal_paid_cents: principal_paid,
            payoff_before_cents: payoff,
            payoff_after_cents: payoff_after,
            loan_closed,
            collateral_released_instances: released.0,
            collateral_released_stacks: released.1,
            balance_after_cents: balance_after,
            summary,
        })
    }
}
