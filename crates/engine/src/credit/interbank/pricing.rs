use domain::Wallet;

use super::super::DAY_MS;
use crate::economy::{EXTERNAL_SECTOR_ACTOR, post_fee_to_house, post_transfer};
use crate::error::WorldError;
use crate::ledger::LedgerKind;
use crate::valuation::mul_div_sat;
use crate::vault::state::{HOUSE_RETAIL_ACTOR, HOUSE_TRADE_DESK_ACTOR, HOUSE_TREASURY_ACTOR};
use crate::world::World;

fn is_house_or_external(actor_id: &str) -> bool {
    actor_id == EXTERNAL_SECTOR_ACTOR
        || matches!(
            actor_id,
            HOUSE_TREASURY_ACTOR | HOUSE_RETAIL_ACTOR | HOUSE_TRADE_DESK_ACTOR
        )
}

pub(super) fn actor_is_eligible(world: &World, actor_id: &str) -> Result<(), WorldError> {
    if actor_id.trim().is_empty() || is_house_or_external(actor_id) {
        return Err(WorldError::InterbankRuleViolation(
            "actor is not eligible for interbank credit".to_string(),
        ));
    }
    world.ensure_actor_can_act(actor_id)?;
    if world.profile(actor_id).is_some()
        || world.venue_accounts.accounts.contains_key(actor_id)
        || world.is_registered_bot_actor(actor_id)
    {
        Ok(())
    } else {
        Err(WorldError::ProfileNotFound)
    }
}

impl World {
    /// Whether an actor has an active interbank loan as borrower.
    #[must_use]
    pub fn has_active_interbank_loan(&self, actor_id: &str) -> bool {
        self.credit
            .interbank
            .loans
            .values()
            .any(|loan| loan.is_active() && loan.borrower_actor == actor_id)
    }

    /// Whether an active interbank loan holds this instance as collateral.
    #[must_use]
    pub fn interbank_loan_holds_instance(&self, actor_id: &str, instance_id: &str) -> bool {
        self.credit.interbank.loans.values().any(|loan| {
            loan.is_active()
                && loan.borrower_actor == actor_id
                && loan.collateral_instances.iter().any(|id| id == instance_id)
        })
    }

    /// Outstanding active interbank debt for one borrower (used by
    /// [`crate::economy::AgentFinancials`] net worth).
    #[must_use]
    pub fn interbank_active_debt_cents(&self, actor_id: &str) -> i64 {
        self.credit
            .interbank
            .loans
            .values()
            .filter(|loan| loan.is_active() && loan.borrower_actor == actor_id)
            .map(|loan| loan.debt_cents().max(0))
            .fold(0i64, i64::saturating_add)
    }

    pub(super) fn interbank_risk_config(&self) -> &domain::content::config::InterbankConfig {
        &self.rules.credit.interbank
    }

    /// Deterministic risk-based daily rate for a borrower/principal/collateral
    /// combination, clamped to configured rate bounds. Inputs include T12
    /// live equity, LTV and T32-compatible reputation when present.
    #[must_use]
    pub fn interbank_quote_risk_rate(
        &self,
        lender_actor: &str,
        borrower_actor: &str,
        principal_cents: i64,
        collateral_value_cents: i64,
        base_rate_bps: i64,
    ) -> i64 {
        let cfg = self.interbank_risk_config();
        let min_rate = i64::try_from(cfg.min_daily_rate_bps).unwrap_or(10);
        let max_rate = i64::try_from(cfg.max_daily_rate_bps).unwrap_or(1_000);
        let max_premium = i64::try_from(cfg.max_risk_premium_bps).unwrap_or(0).max(0);
        let ltv_bps = Self::credit_ltv_bps(principal_cents.max(0), collateral_value_cents.max(0))
            .clamp(0, 10_000);
        let ltv_premium = mul_div_sat(max_premium, ltv_bps, 10_000) / 2;
        let net_worth = self
            .agent_financials(borrower_actor)
            .map_or(0, |fin| fin.net_worth_cents.max(0));
        let coverage_bps = if principal_cents <= 0 {
            10_000
        } else {
            mul_div_sat(net_worth, 10_000, principal_cents).clamp(0, 10_000)
        };
        let equity_premium = mul_div_sat(max_premium, 10_000 - coverage_bps, 10_000) / 4;
        let reputation = self
            .bot_firm_for_actor(borrower_actor)
            .map_or(0, |bot| bot.reputation.clamp(-1_000, 1_000));
        let trust_component = self.agent_trust_credit_component_bps(borrower_actor);
        let _ = lender_actor;
        let reputation_adjustment = mul_div_sat(reputation, max_premium, 8_000)
            .saturating_add(mul_div_sat(trust_component, max_premium, 10_000));
        let premium = (ltv_premium + equity_premium - reputation_adjustment)
            .clamp(0, max_premium)
            .max(0);
        base_rate_bps
            .clamp(min_rate, max_rate)
            .saturating_add(premium)
            .clamp(min_rate, max_rate)
    }

    pub(super) fn route_interbank_interest(
        &mut self,
        borrower_actor: &str,
        lender_actor: &str,
        loan_id: &str,
        interest_cents: i64,
        now_ms: i64,
    ) -> Result<i64, WorldError> {
        if interest_cents <= 0 {
            return Ok(0);
        }
        let fee_bps = i64::try_from(self.rules.credit.interbank.house_fee_bps).unwrap_or(0);
        let fee = mul_div_sat(interest_cents, fee_bps, 10_000).clamp(0, interest_cents);
        if fee > 0 {
            post_fee_to_house(
                self,
                borrower_actor,
                Wallet::Vault,
                fee,
                Some(loan_id.to_string()),
                "Interbank interest fee",
                now_ms,
            )?;
        }
        let lender_share = interest_cents.saturating_sub(fee);
        if lender_share > 0 {
            post_transfer(
                self,
                borrower_actor,
                lender_actor,
                Wallet::Vault,
                lender_share,
                LedgerKind::InterbankInterest,
                Some(loan_id.to_string()),
                "Interbank loan interest",
                now_ms,
            )?;
        }
        Ok(fee)
    }

    pub(super) fn accrue_interbank_loan_to(&mut self, loan_id: &str, at_ms: i64) {
        let Some(loan) = self.credit.interbank.loans.get(loan_id).cloned() else {
            return;
        };
        if !loan.is_active() || loan.principal_cents <= 0 {
            return;
        }
        let at = at_ms.max(self.world_time_ms).max(loan.last_accrual_ms);
        let elapsed = at.saturating_sub(loan.last_accrual_ms);
        if elapsed <= 0 {
            return;
        }
        let denom = i128::from(10_000i64).saturating_mul(i128::from(DAY_MS));
        let numer = i128::from(loan.principal_cents.max(0))
            .saturating_mul(i128::from(loan.daily_rate_bps.max(0)))
            .saturating_mul(i128::from(elapsed))
            .saturating_add(i128::from(loan.accrual_remainder.max(0)));
        let delta = i64::try_from(numer / denom).unwrap_or(i64::MAX);
        let remainder = i64::try_from(numer % denom).unwrap_or(0);
        if let Some(stored) = self.credit.interbank.loans.get_mut(loan_id) {
            stored.last_accrual_ms = at;
            stored.accrual_remainder = remainder;
            stored.total_interest_accrued_cents =
                stored.total_interest_accrued_cents.saturating_add(delta);
            if delta <= 0 {
                return;
            }
        }
        let available = self
            .venue_balance(&loan.borrower_actor, Wallet::Vault)
            .max(0);
        let paid_now = delta.min(available).max(0);
        let mut fee_paid = 0i64;
        let mut actually_paid = paid_now;
        if paid_now > 0 {
            match self.route_interbank_interest(
                &loan.borrower_actor,
                &loan.lender_actor,
                loan_id,
                paid_now,
                at,
            ) {
                Ok(fee) => fee_paid = fee,
                Err(_) => actually_paid = 0,
            }
        }
        if let Some(stored) = self.credit.interbank.loans.get_mut(loan_id) {
            stored.accrued_interest_cents = stored
                .accrued_interest_cents
                .saturating_add(delta.saturating_sub(actually_paid))
                .max(0);
            stored.total_interest_paid_cents = stored
                .total_interest_paid_cents
                .saturating_add(actually_paid);
        }
        self.credit.interbank.total_interest_paid_cents = self
            .credit
            .interbank
            .total_interest_paid_cents
            .saturating_add(actually_paid);
        self.credit.interbank.total_house_fees_cents = self
            .credit
            .interbank
            .total_house_fees_cents
            .saturating_add(fee_paid);
    }
}
