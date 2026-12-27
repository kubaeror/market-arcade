#![allow(clippy::wildcard_imports)]

use super::*;

impl World {
    /// Credit history for one actor (newest last as stored, bounded).
    #[must_use]
    pub fn credit_history(&self, actor_id: &str) -> Vec<CreditHistoryEntry> {
        self.credit
            .accounts
            .get(actor_id)
            .map(|account| account.history.clone())
            .unwrap_or_default()
    }

    /// Previews borrowing without mutating state.
    ///
    /// # Errors
    ///
    /// Returns structured collateral/ltv/budget/loan errors.
    pub fn preview_credit_borrow(
        &self,
        actor_id: &str,
        request: &CreditBorrowRequest,
    ) -> Result<CreditBorrowPreview, WorldError> {
        if request.principal_cents <= 0 {
            return Err(WorldError::InvalidCreditAmount(
                "principal must be positive".to_string(),
            ));
        }
        if self
            .credit
            .accounts
            .get(actor_id)
            .is_some_and(|account| account.loan.is_some())
        {
            return Err(WorldError::CreditLoanExists);
        }
        if self.has_active_interbank_loan(actor_id) {
            return Err(WorldError::InterbankRuleViolation(
                "borrower already has an active interbank loan".to_string(),
            ));
        }
        let existing_collateral = self.credit_account_collateral_values(actor_id).0;
        let extra_collateral = self.credit_validate_extra_collateral(
            actor_id,
            &request.instance_ids,
            &request.stacks,
        )?;
        let collateral_value = existing_collateral.saturating_add(extra_collateral);
        let (collateral_market, _) = self.credit_account_collateral_values(actor_id);
        let extra_market = self.credit_extra_collateral_market_value(
            actor_id,
            &request.instance_ids,
            &request.stacks,
        );
        let (max_ltv, rate, _) = self.credit_effective_params(actor_id);
        let config = &self.rules.credit;
        let fee = mul_div_sat(
            request.principal_cents,
            i64::try_from(config.origination_fee_bps).unwrap_or(100),
            10_000,
        );
        let credit_limit = mul_div_sat(collateral_value, max_ltv, 10_000);
        let house_available = self.credit_house_available_cents();
        let max_borrow = credit_limit.min(house_available);
        let ltv = Self::credit_ltv_bps(request.principal_cents, collateral_value);
        let balance = self.venue_balance(actor_id, Wallet::Vault);
        let mut executable = true;
        let mut reason = None;
        if request.principal_cents > credit_limit {
            executable = false;
            reason = Some(format!("exceeds LTV limit (max {max_ltv} bps)"));
        } else if request.principal_cents > house_available {
            executable = false;
            reason = Some("house credit budget exhausted".to_string());
        }
        Ok(CreditBorrowPreview {
            principal_cents: request.principal_cents,
            origination_fee_cents: fee,
            net_disbursement_cents: request.principal_cents.saturating_sub(fee),
            collateral_value_cents: collateral_value,
            collateral_market_value_cents: collateral_market.saturating_add(extra_market),
            credit_limit_cents: credit_limit,
            max_borrow_cents: max_borrow,
            ltv_bps: ltv,
            max_ltv_bps: max_ltv,
            daily_rate_bps: rate,
            house_budget_available_cents: house_available,
            balance_after_cents: balance
                .saturating_add(request.principal_cents)
                .saturating_sub(fee),
            executable,
            reason,
        })
    }

    /// Previews repayment without mutating state.
    ///
    /// # Errors
    ///
    /// Returns structured loan validation errors.
    pub fn preview_credit_repay(
        &self,
        actor_id: &str,
        request: &CreditRepayRequest,
    ) -> Result<CreditRepayPreview, WorldError> {
        self.preview_credit_repay_with_now(actor_id, request, self.world_time_ms)
    }

    /// Previews repayment at explicit operation time without mutating state.
    ///
    /// # Errors
    ///
    /// Returns structured loan validation errors.
    pub fn preview_credit_repay_with_now(
        &self,
        actor_id: &str,
        request: &CreditRepayRequest,
        now_ms: i64,
    ) -> Result<CreditRepayPreview, WorldError> {
        let loan = self
            .credit
            .accounts
            .get(actor_id)
            .and_then(|account| account.loan.as_ref())
            .ok_or(WorldError::CreditNoLoan)?;
        let effective_now = self.credit_effective_now(now_ms);
        let pending = Self::credit_pending_interest(loan, effective_now);
        let accrued = loan.accrued_interest_cents.saturating_add(pending);
        let payoff = loan.principal_cents.saturating_add(accrued);
        let requested = request.amount_cents.unwrap_or(payoff);
        if requested <= 0 {
            return Err(WorldError::InvalidCreditAmount(
                "repayment amount must be positive".to_string(),
            ));
        }
        let amount = requested.min(payoff);
        let interest_paid = amount.min(accrued);
        let principal_paid = amount.saturating_sub(interest_paid);
        let payoff_after = payoff.saturating_sub(amount);
        let balance = self.venue_balance(actor_id, Wallet::Vault);
        let executable = balance >= amount;
        Ok(CreditRepayPreview {
            payoff_cents: payoff,
            accrued_interest_cents: accrued,
            principal_cents: loan.principal_cents,
            amount_cents: amount,
            interest_paid_cents: interest_paid,
            principal_paid_cents: principal_paid,
            payoff_after_cents: payoff_after,
            loan_closed: payoff_after == 0,
            balance_after_cents: balance.saturating_sub(amount),
            executable,
            reason: if executable {
                None
            } else {
                Some("insufficient Vault Balance".to_string())
            },
        })
    }

    /// Syncs accrual to explicit operation time and previews repayment.
    ///
    /// # Errors
    ///
    /// Returns structured loan validation errors.
    pub fn preview_credit_repay_at(
        &self,
        actor_id: &str,
        request: &CreditRepayRequest,
        now_ms: i64,
    ) -> Result<CreditRepayPreview, WorldError> {
        self.preview_credit_repay_with_now(actor_id, request, now_ms)
    }

    /// Previews adding collateral.
    ///
    /// # Errors
    ///
    /// Returns structured collateral validation errors.
    pub fn preview_credit_collateral_add(
        &self,
        actor_id: &str,
        request: &CreditCollateralRequest,
    ) -> Result<CreditCollateralResult, WorldError> {
        self.preview_credit_collateral_add_at(actor_id, request, self.world_time_ms)
    }

    /// Previews adding collateral at an explicit operation time (matches
    /// execution empty-selection validation and post-add LTV/summary values).
    ///
    /// # Errors
    ///
    /// Returns structured collateral validation errors.
    pub fn preview_credit_collateral_add_at(
        &self,
        actor_id: &str,
        request: &CreditCollateralRequest,
        now_ms: i64,
    ) -> Result<CreditCollateralResult, WorldError> {
        if request.instance_ids.is_empty() && request.stacks.is_empty() {
            return Err(WorldError::InvalidCollateral(
                "no collateral selected".to_string(),
            ));
        }
        let extra = self.credit_validate_extra_collateral(
            actor_id,
            &request.instance_ids,
            &request.stacks,
        )?;
        let extra_market = self.credit_extra_collateral_market_value(
            actor_id,
            &request.instance_ids,
            &request.stacks,
        );
        let (collateral, market) = self.credit_account_collateral_values(actor_id);
        let new_collateral = collateral.saturating_add(extra);
        let new_market = market.saturating_add(extra_market);
        let mut summary = self.credit_summary_at(actor_id, now_ms);
        let debt = summary.loan.as_ref().map_or(0, |loan| loan.debt_cents);
        let ltv = Self::credit_ltv_bps(debt, new_collateral);
        let (max_ltv, _, _) = self.credit_effective_params(actor_id);
        let credit_limit = mul_div_sat(new_collateral, max_ltv, 10_000);
        summary.collateral_value_cents = new_collateral;
        summary.collateral_market_value_cents = new_market;
        summary.ltv_bps = ltv;
        summary.credit_limit_cents = credit_limit;
        if summary.loan.is_none() {
            summary.available_credit_cents =
                credit_limit.min(self.credit_house_available_cents()).max(0);
        }
        if let Some(loan) = summary.loan.as_mut() {
            loan.ltv_bps = ltv;
        }
        Ok(CreditCollateralResult {
            added_or_removed_instances: request.instance_ids.clone(),
            added_or_removed_stacks: request
                .stacks
                .iter()
                .map(|line| format!("{}:{}", line.sku, line.qty))
                .collect(),
            collateral_value_cents: new_collateral,
            collateral_market_value_cents: new_market,
            ltv_bps: ltv,
            summary,
        })
    }

    /// Previews removing collateral.
    ///
    /// # Errors
    ///
    /// Returns structured collateral/LTV errors.
    pub fn preview_credit_collateral_remove(
        &self,
        actor_id: &str,
        request: &CreditCollateralRequest,
    ) -> Result<CreditCollateralResult, WorldError> {
        self.preview_credit_collateral_remove_at(actor_id, request, self.world_time_ms)
    }

    /// Previews collateral removal at explicit operation time (matches
    /// execution grace/empty-selection validation).
    ///
    /// # Errors
    ///
    /// Returns structured collateral/LTV/grace errors.
    pub fn preview_credit_collateral_remove_at(
        &self,
        actor_id: &str,
        request: &CreditCollateralRequest,
        now_ms: i64,
    ) -> Result<CreditCollateralResult, WorldError> {
        if request.instance_ids.is_empty() && request.stacks.is_empty() {
            return Err(WorldError::InvalidCollateral(
                "no collateral selected".to_string(),
            ));
        }
        if let Some(account) = self.credit.accounts.get(actor_id)
            && let Some(loan) = &account.loan
            && let Some(deadline) = loan.margin_deadline_ms
            && self.credit_effective_now(now_ms) < deadline
        {
            return Err(WorldError::MarginGraceActive {
                deadline_ms: deadline,
            });
        }
        let removed_value = self.credit_validate_removable_collateral(
            actor_id,
            &request.instance_ids,
            &request.stacks,
        )?;
        let removed_market = self.credit_removed_collateral_market_value(
            actor_id,
            &request.instance_ids,
            &request.stacks,
        );
        let (collateral, market) = self.credit_account_collateral_values(actor_id);
        let remaining = collateral.saturating_sub(removed_value).max(0);
        let remaining_market = market.saturating_sub(removed_market).max(0);
        let mut summary = self.credit_summary_at(actor_id, now_ms);
        let debt = summary.loan.as_ref().map_or(0, |loan| loan.debt_cents);
        let ltv = Self::credit_ltv_bps(debt, remaining);
        let (max_ltv, _, _) = self.credit_effective_params(actor_id);
        if debt > 0 && ltv > max_ltv {
            return Err(WorldError::LtvExceeded {
                ltv_bps: ltv,
                max_ltv_bps: max_ltv,
            });
        }
        let credit_limit = mul_div_sat(remaining, max_ltv, 10_000);
        summary.collateral_value_cents = remaining;
        summary.collateral_market_value_cents = remaining_market;
        summary.ltv_bps = ltv;
        summary.credit_limit_cents = credit_limit;
        if summary.loan.is_none() {
            summary.available_credit_cents =
                credit_limit.min(self.credit_house_available_cents()).max(0);
        }
        if let Some(loan) = summary.loan.as_mut() {
            loan.ltv_bps = ltv;
        }
        Ok(CreditCollateralResult {
            added_or_removed_instances: request.instance_ids.clone(),
            added_or_removed_stacks: request.stacks.iter().map(|l| l.sku.clone()).collect(),
            collateral_value_cents: remaining,
            collateral_market_value_cents: remaining_market,
            ltv_bps: ltv,
            summary,
        })
    }
}
