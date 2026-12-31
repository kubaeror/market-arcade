use domain::Wallet;

use super::super::DAY_MS;
use super::pricing::actor_is_eligible;
use super::types::{
    InterbankDrawRequest, InterbankLoan, InterbankOffer, InterbankRepayRequest, MAX_INTERBANK_LOANS,
};
use crate::economy::post_transfer;
use crate::error::WorldError;
use crate::ledger::LedgerKind;
use crate::valuation::mul_div_sat;
use crate::world::World;

impl World {
    /// Draws a loan from an offer. Principal is transferred lender -> borrower
    /// via [`post_transfer`]; collateral is pledged through the existing credit
    /// collateral escrow; interest is risk-priced.
    ///
    /// # Errors
    ///
    /// Returns disabled/offer/limits/collateral/LTV/funds errors atomically.
    #[allow(clippy::too_many_lines)]
    pub fn draw_interbank_loan(
        &mut self,
        borrower_actor: &str,
        request: &InterbankDrawRequest,
        now_ms: i64,
    ) -> Result<InterbankLoan, WorldError> {
        let mut trial = self.clone();
        let loan = trial.draw_interbank_loan_inner(borrower_actor, request, now_ms)?;
        *self = trial;
        Ok(loan)
    }

    #[allow(clippy::too_many_lines)]
    fn draw_interbank_loan_inner(
        &mut self,
        borrower_actor: &str,
        request: &InterbankDrawRequest,
        now_ms: i64,
    ) -> Result<InterbankLoan, WorldError> {
        let cfg = self.interbank_risk_config().clone();
        if !cfg.enabled {
            return Err(WorldError::InterbankDisabled);
        }
        actor_is_eligible(self, borrower_actor)?;
        let Some(offer) = self.credit.interbank.offers.get(&request.offer_id).cloned() else {
            return Err(WorldError::InterbankOfferNotFound);
        };
        if !offer.active
            || offer.remaining_cents <= 0
            || offer.remaining_cents < request.principal_cents
        {
            return Err(WorldError::InterbankRuleViolation(
                "offer is closed or has insufficient remaining principal".to_string(),
            ));
        }
        if offer.lender_actor == borrower_actor {
            return Err(WorldError::InterbankRuleViolation(
                "cannot borrow from own offer".to_string(),
            ));
        }
        actor_is_eligible(self, &offer.lender_actor)?;
        if request.principal_cents <= 0
            || request.principal_cents < cfg.min_principal_cents
            || request.principal_cents > cfg.max_principal_cents
        {
            return Err(WorldError::InterbankRuleViolation(format!(
                "draw principal must be within {}..={} cents",
                cfg.min_principal_cents, cfg.max_principal_cents
            )));
        }
        if self
            .credit
            .accounts
            .get(borrower_actor)
            .is_some_and(|account| account.loan.is_some())
        {
            return Err(WorldError::InterbankRuleViolation(
                "borrower already has an active house credit loan".to_string(),
            ));
        }
        let active_borrower_loans = self
            .credit
            .interbank
            .loans
            .values()
            .filter(|loan| loan.is_active() && loan.borrower_actor == borrower_actor)
            .count();
        if active_borrower_loans
            >= usize::try_from(cfg.max_open_loans_per_borrower).unwrap_or(usize::MAX)
        {
            return Err(WorldError::InterbankRuleViolation(
                "borrower open interbank loan limit reached".to_string(),
            ));
        }
        let active_lender_loans = self
            .credit
            .interbank
            .loans
            .values()
            .filter(|loan| loan.is_active() && loan.lender_actor == offer.lender_actor)
            .count();
        if active_lender_loans
            >= usize::try_from(cfg.max_open_loans_per_lender).unwrap_or(usize::MAX)
        {
            return Err(WorldError::InterbankRuleViolation(
                "lender open interbank loan limit reached".to_string(),
            ));
        }
        if self.venue_balance(&offer.lender_actor, Wallet::Vault) < request.principal_cents {
            return Err(WorldError::InsufficientFunds {
                required_cents: request.principal_cents,
                available_cents: self.venue_balance(&offer.lender_actor, Wallet::Vault),
            });
        }
        let added_collateral_value = if request.instance_ids.is_empty() && request.stacks.is_empty()
        {
            0
        } else {
            self.credit_validate_extra_collateral(
                borrower_actor,
                &request.instance_ids,
                &request.stacks,
            )?
        };
        if cfg.require_collateral && added_collateral_value <= 0 {
            return Err(WorldError::InvalidCollateral(
                "no collateral pledged".to_string(),
            ));
        }
        let max_ltv = offer
            .max_ltv_bps
            .min(i64::try_from(cfg.max_ltv_bps).unwrap_or(6_000));
        if added_collateral_value > 0 {
            let ltv = Self::credit_ltv_bps(request.principal_cents, added_collateral_value);
            if ltv > max_ltv {
                return Err(WorldError::LtvExceeded {
                    ltv_bps: ltv,
                    max_ltv_bps: max_ltv,
                });
            }
        }
        let (pledged_instances, pledged_stacks) = if request.instance_ids.is_empty()
            && request.stacks.is_empty()
        {
            (Vec::new(), Vec::new())
        } else {
            self.interbank_pledge_internal(borrower_actor, &request.instance_ids, &request.stacks)?
        };
        let rate = self.interbank_quote_risk_rate(
            &offer.lender_actor,
            borrower_actor,
            request.principal_cents,
            added_collateral_value,
            offer.daily_rate_bps,
        );
        let opened_at = self.credit_effective_now(now_ms);
        let due_at_ms =
            opened_at.saturating_add(i64::from(offer.tenor_days.max(1)).saturating_mul(DAY_MS));
        let serial = self.credit.interbank.next_loan_serial;
        self.credit.interbank.next_loan_serial = serial.saturating_add(1);
        let loan_id = format!("ib_loan_{serial:06}");
        post_transfer(
            self,
            &offer.lender_actor,
            borrower_actor,
            Wallet::Vault,
            request.principal_cents,
            LedgerKind::InterbankLending,
            Some(loan_id.clone()),
            "Interbank loan principal",
            now_ms,
        )?;
        if let Some(stored_offer) = self.credit.interbank.offers.get_mut(&offer.id) {
            stored_offer.remaining_cents = stored_offer
                .remaining_cents
                .saturating_sub(request.principal_cents)
                .max(0);
            if stored_offer.remaining_cents == 0 {
                stored_offer.active = false;
            }
        }
        let loan = InterbankLoan {
            id: loan_id,
            offer_id: Some(offer.id.clone()),
            lender_actor: offer.lender_actor.clone(),
            borrower_actor: borrower_actor.to_string(),
            principal_cents: request.principal_cents,
            accrued_interest_cents: 0,
            daily_rate_bps: rate,
            opened_at_ms: opened_at,
            last_accrual_ms: opened_at,
            due_at_ms,
            accrual_remainder: 0,
            total_interest_accrued_cents: 0,
            total_interest_paid_cents: 0,
            total_principal_repaid_cents: 0,
            collateral_instances: pledged_instances,
            collateral_stacks: pledged_stacks,
            status: "active".to_string(),
            closed_at_ms: None,
            written_off_cents: 0,
        };
        self.credit.interbank.total_principal_lent_cents = self
            .credit
            .interbank
            .total_principal_lent_cents
            .saturating_add(request.principal_cents);
        self.credit
            .interbank
            .loans
            .insert(loan.id.clone(), loan.clone());
        self.prune_interbank_loans();
        self.revision = self.revision.saturating_add(1);
        self.refresh_agent_accounting_if_bot(borrower_actor);
        self.refresh_agent_accounting_if_bot(&offer.lender_actor);
        Ok(loan)
    }

    /// Repays an interbank loan (interest first, then principal), releases
    /// loan collateral on full repayment and remains bounded by available cash.
    ///
    /// # Errors
    ///
    /// Returns disabled/unknown/ownership/amount/funds errors atomically.
    pub fn repay_interbank_loan(
        &mut self,
        borrower_actor: &str,
        request: &InterbankRepayRequest,
        now_ms: i64,
    ) -> Result<InterbankLoan, WorldError> {
        let mut trial = self.clone();
        let loan = trial.repay_interbank_loan_inner(borrower_actor, request, now_ms)?;
        *self = trial;
        Ok(loan)
    }

    #[allow(clippy::too_many_lines)]
    fn repay_interbank_loan_inner(
        &mut self,
        borrower_actor: &str,
        request: &InterbankRepayRequest,
        now_ms: i64,
    ) -> Result<InterbankLoan, WorldError> {
        if !self.interbank_risk_config().enabled {
            return Err(WorldError::InterbankDisabled);
        }
        let Some(existing) = self.credit.interbank.loans.get(&request.loan_id).cloned() else {
            return Err(WorldError::InterbankLoanNotFound);
        };
        if existing.borrower_actor != borrower_actor {
            return Err(WorldError::InterbankRuleViolation(
                "loan does not belong to borrower".to_string(),
            ));
        }
        if !existing.is_active() {
            return Err(WorldError::InterbankRuleViolation(
                "loan is not active".to_string(),
            ));
        }
        self.accrue_interbank_loan_to(&request.loan_id, self.credit_effective_now(now_ms));
        let Some(loan) = self.credit.interbank.loans.get(&request.loan_id).cloned() else {
            return Err(WorldError::InterbankLoanNotFound);
        };
        let payoff = loan.debt_cents().max(0);
        if payoff <= 0 {
            self.close_interbank_loan(&request.loan_id, "repaid", now_ms);
            if let Some(closed) = self.credit.interbank.loans.get(&request.loan_id) {
                return Ok(closed.clone());
            }
            return Err(WorldError::InterbankLoanNotFound);
        }
        let requested = request.amount_cents.unwrap_or(payoff);
        if requested <= 0 {
            return Err(WorldError::InvalidCreditAmount(
                "repayment amount must be positive".to_string(),
            ));
        }
        let amount = requested.min(payoff);
        let available = self.venue_balance(borrower_actor, Wallet::Vault);
        if available < amount {
            return Err(WorldError::InsufficientFunds {
                required_cents: amount,
                available_cents: available,
            });
        }
        let interest_part = amount.min(loan.accrued_interest_cents.max(0));
        let principal_part = amount.saturating_sub(interest_part);
        let mut fee_paid = 0i64;
        if interest_part > 0 {
            fee_paid = self.route_interbank_interest(
                borrower_actor,
                &loan.lender_actor,
                &loan.id,
                interest_part,
                now_ms,
            )?;
        }
        if principal_part > 0 {
            post_transfer(
                self,
                borrower_actor,
                &loan.lender_actor,
                Wallet::Vault,
                principal_part,
                LedgerKind::InterbankRepayment,
                Some(loan.id.clone()),
                "Interbank loan principal repayment",
                now_ms,
            )?;
        }
        if let Some(stored) = self.credit.interbank.loans.get_mut(&loan.id) {
            stored.accrued_interest_cents = stored
                .accrued_interest_cents
                .saturating_sub(interest_part)
                .max(0);
            stored.principal_cents = stored.principal_cents.saturating_sub(principal_part).max(0);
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
            .saturating_add(amount);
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
        let closed = self
            .credit
            .interbank
            .loans
            .get(&loan.id)
            .is_some_and(|stored| stored.debt_cents() <= 0);
        if closed {
            self.close_interbank_loan(&loan.id, "repaid", now_ms);
        }
        self.revision = self.revision.saturating_add(1);
        self.refresh_agent_accounting_if_bot(borrower_actor);
        self.refresh_agent_accounting_if_bot(&loan.lender_actor);
        self.credit
            .interbank
            .loans
            .get(&loan.id)
            .cloned()
            .ok_or(WorldError::InterbankLoanNotFound)
    }

    pub(super) fn close_interbank_loan(&mut self, loan_id: &str, status: &str, now_ms: i64) {
        let Some(loan) = self.credit.interbank.loans.get(loan_id).cloned() else {
            return;
        };
        let seize_to = (status == "defaulted").then_some(loan.lender_actor.as_str());
        let seized_collateral_value =
            if status == "defaulted" && self.rules.credit.insurance.enabled {
                self.interbank_pledged_collateral_value(
                    &loan.borrower_actor,
                    &loan.collateral_instances,
                    &loan.collateral_stacks,
                )
            } else {
                0
            };
        self.release_interbank_loan_collateral(
            &loan.borrower_actor,
            &loan.collateral_instances,
            &loan.collateral_stacks,
            seize_to,
        );
        if seized_collateral_value > 0 {
            let _ = self.reduce_interbank_default_loss(loan_id, seized_collateral_value);
        }
        if let Some(stored) = self.credit.interbank.loans.get_mut(loan_id) {
            stored.status = status.to_string();
            stored.closed_at_ms = Some(now_ms);
            stored.collateral_instances.clear();
            stored.collateral_stacks.clear();
        }
    }

    /// Deterministic agent strategy hook: borrows from the cheapest eligible
    /// interbank offer within the borrower's risk-priced budget. Requires no
    /// collateral only when config disables collateral.
    ///
    /// # Errors
    ///
    /// Returns [`WorldError::InterbankDisabled`] when disabled.
    pub fn interbank_agent_borrow(
        &mut self,
        borrower_actor: &str,
        offer_id: Option<&str>,
        now_ms: i64,
    ) -> Result<Option<InterbankLoan>, WorldError> {
        let cfg = self.interbank_risk_config().clone();
        if !cfg.enabled {
            return Err(WorldError::InterbankDisabled);
        }
        if !cfg.agent_hooks_enabled
            || cfg.require_collateral
            || actor_is_eligible(self, borrower_actor).is_err()
        {
            return Ok(None);
        }
        let max_borrower_loans = usize::try_from(cfg.max_open_loans_per_borrower).unwrap_or(0);
        let current_loans = self
            .credit
            .interbank
            .loans
            .values()
            .filter(|loan| loan.is_active() && loan.borrower_actor == borrower_actor)
            .count();
        if current_loans >= max_borrower_loans {
            return Ok(None);
        }
        let net_worth = self
            .agent_financials(borrower_actor)
            .map_or(0, |fin| fin.net_worth_cents.max(0));
        let budget = mul_div_sat(net_worth.max(1), 1_000, 10_000)
            .max(cfg.min_principal_cents)
            .min(cfg.max_principal_cents);
        let mut candidates: Vec<InterbankOffer> = self
            .credit
            .interbank
            .offers
            .values()
            .filter(|offer| {
                offer.active
                    && offer.remaining_cents >= cfg.min_principal_cents
                    && offer.lender_actor != borrower_actor
            })
            .cloned()
            .collect();
        candidates.sort_by(|a, b| {
            let a_rate = self.interbank_quote_risk_rate(
                &a.lender_actor,
                borrower_actor,
                budget,
                0,
                a.daily_rate_bps,
            );
            let b_rate = self.interbank_quote_risk_rate(
                &b.lender_actor,
                borrower_actor,
                budget,
                0,
                b.daily_rate_bps,
            );
            a_rate.cmp(&b_rate).then_with(|| a.id.cmp(&b.id))
        });
        for offer in candidates {
            if let Some(requested_id) = offer_id
                && offer.id != requested_id
            {
                continue;
            }
            let principal = budget
                .min(offer.remaining_cents)
                .max(cfg.min_principal_cents);
            if principal > offer.remaining_cents || principal > cfg.max_principal_cents {
                continue;
            }
            let request = InterbankDrawRequest {
                offer_id: offer.id.clone(),
                principal_cents: principal,
                instance_ids: Vec::new(),
                stacks: Vec::new(),
            };
            if let Ok(loan) = self.draw_interbank_loan(borrower_actor, &request, now_ms) {
                return Ok(Some(loan));
            }
        }
        Ok(None)
    }

    /// Deterministic agent strategy hook: repays one or all active interbank
    /// loans of a borrower using available Vault cash.
    ///
    /// # Errors
    ///
    /// Returns [`WorldError::InterbankDisabled`] when disabled.
    pub fn interbank_agent_repay(
        &mut self,
        borrower_actor: &str,
        loan_id: Option<&str>,
        now_ms: i64,
    ) -> Result<bool, WorldError> {
        if !self.interbank_risk_config().enabled {
            return Err(WorldError::InterbankDisabled);
        }
        if !self.interbank_risk_config().agent_hooks_enabled {
            return Ok(false);
        }
        let mut ids: Vec<String> = self
            .credit
            .interbank
            .loans
            .values()
            .filter(|loan| {
                loan.is_active()
                    && loan.borrower_actor == borrower_actor
                    && loan_id.is_none_or(|id| id == loan.id)
            })
            .map(|loan| loan.id.clone())
            .collect();
        ids.sort();
        let mut repaid_any = false;
        let effective_now = self.credit_effective_now(now_ms);
        for id in ids {
            // Accrue first so the hook computes the repayment amount from the
            // post-accrual wallet balance and debt.
            self.accrue_interbank_loan_to(&id, effective_now);
            let Some(loan) = self.credit.interbank.loans.get(&id).cloned() else {
                continue;
            };
            let balance = self.venue_balance(borrower_actor, Wallet::Vault).max(0);
            let debt = loan.debt_cents().max(0);
            if balance <= 0 || debt <= 0 {
                continue;
            }
            let amount = if balance >= debt { None } else { Some(balance) };
            if self
                .repay_interbank_loan(
                    borrower_actor,
                    &InterbankRepayRequest {
                        loan_id: id,
                        amount_cents: amount,
                    },
                    now_ms,
                )
                .is_ok()
            {
                repaid_any = true;
            }
        }
        Ok(repaid_any)
    }

    fn prune_interbank_loans(&mut self) {
        while self.credit.interbank.loans.len() > MAX_INTERBANK_LOANS {
            let victim = self
                .credit
                .interbank
                .loans
                .iter()
                .filter(|(_, loan)| !loan.is_active())
                .min_by(|a, b| {
                    a.1.closed_at_ms
                        .unwrap_or(i64::MIN)
                        .cmp(&b.1.closed_at_ms.unwrap_or(i64::MIN))
                        .then_with(|| a.0.cmp(b.0))
                })
                .map(|(id, _)| id.clone());
            let Some(id) = victim else {
                break;
            };
            self.credit.interbank.loans.remove(&id);
        }
    }
}
