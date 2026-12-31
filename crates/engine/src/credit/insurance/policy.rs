use domain::Wallet;

use super::super::DAY_MS;
use super::{INSURANCE_POOL_ACTOR, InsurancePolicy, InsurancePolicyRequest};
use crate::economy::{
    EXTERNAL_SECTOR_ACTOR, ExternalFundingKind, fund_external_contribution, open_venue_account,
    post_transfer,
};
use crate::error::WorldError;
use crate::ledger::LedgerKind;
use crate::valuation::mul_div_sat;
use crate::vault::state::{HOUSE_RETAIL_ACTOR, HOUSE_TRADE_DESK_ACTOR, HOUSE_TREASURY_ACTOR};
use crate::world::World;

fn is_excluded_policy_actor(actor_id: &str) -> bool {
    actor_id.trim().is_empty()
        || actor_id == EXTERNAL_SECTOR_ACTOR
        || actor_id == INSURANCE_POOL_ACTOR
        || matches!(
            actor_id,
            HOUSE_TREASURY_ACTOR | HOUSE_RETAIL_ACTOR | HOUSE_TRADE_DESK_ACTOR
        )
}

fn validate_policyholder(world: &World, actor_id: &str) -> Result<(), WorldError> {
    if is_excluded_policy_actor(actor_id) {
        return Err(WorldError::InsuranceRuleViolation(
            "actor is not eligible for insurance".to_string(),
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

fn quote_premium(
    cfg: &domain::content::config::InsuranceConfig,
    coverage: i64,
    term_days: u32,
) -> i64 {
    // `mul_div_sat` rounds half-up; documented in InsuranceConfig.
    let rate = i64::try_from(cfg.premium_rate_bps)
        .unwrap_or(500)
        .clamp(0, 10_000);
    let base = mul_div_sat(coverage.max(0), rate, 10_000);
    let term = i64::from(term_days.max(1));
    let prorated = mul_div_sat(base, term, 30);
    prorated.max(cfg.min_premium_cents.max(1))
}

fn policy_reference_is_active(world: &World, policy: &InsurancePolicy) -> bool {
    if policy.reference_kind == "interbank" {
        world
            .credit
            .interbank
            .loans
            .get(&policy.reference_id)
            .is_some_and(super::super::InterbankLoan::is_active)
    } else {
        world
            .credit
            .accounts
            .get(&policy.policyholder_actor)
            .and_then(|account| account.loan.as_ref())
            .is_some_and(|loan| loan.id == policy.reference_id && loan.debt_cents() > 0)
    }
}

fn ensure_pool_account(world: &mut World) -> Result<(), WorldError> {
    if !world
        .venue_accounts
        .accounts
        .contains_key(INSURANCE_POOL_ACTOR)
    {
        open_venue_account(world, INSURANCE_POOL_ACTOR)?;
    }
    Ok(())
}

impl World {
    /// Deterministic premium quote for a coverage/term combination in cents.
    #[must_use]
    pub fn insurance_quote_premium(&self, coverage_cents: i64, term_days: u32) -> i64 {
        quote_premium(&self.rules.credit.insurance, coverage_cents, term_days)
    }

    /// Explicit insurance pool Vault balance (zero when no account exists).
    #[must_use]
    pub fn insurance_pool_balance_cents(&self) -> i64 {
        self.venue_balance(INSURANCE_POOL_ACTOR, Wallet::Vault)
            .max(0)
    }

    /// Funds the pool through tracked external issuance (no faucet). Opens the
    /// zero-balance pool account if needed; disabled config rejects first.
    ///
    /// # Errors
    ///
    /// Returns disabled/validation/account errors atomically.
    pub fn fund_insurance_pool_external(
        &mut self,
        amount_cents: i64,
        now_ms: i64,
    ) -> Result<i64, WorldError> {
        if !self.rules.credit.insurance.enabled {
            return Err(WorldError::InsuranceDisabled);
        }
        if amount_cents <= 0 {
            return Err(WorldError::InvalidAmount(
                "insurance pool funding must be positive".to_string(),
            ));
        }
        let mut trial = self.clone();
        ensure_pool_account(&mut trial)?;
        fund_external_contribution(
            &mut trial,
            INSURANCE_POOL_ACTOR,
            Wallet::Vault,
            amount_cents,
            ExternalFundingKind::Other,
            Some("insurance_pool_external".to_string()),
            "External credit insurance pool funding",
            now_ms,
        )?;
        trial.credit.insurance.total_external_funding_cents = trial
            .credit
            .insurance
            .total_external_funding_cents
            .saturating_add(amount_cents);
        trial.revision = trial.revision.saturating_add(1);
        let balance = trial.insurance_pool_balance_cents();
        *self = trial;
        Ok(balance)
    }

    /// Opens a bounded credit insurance policy and transfers its premium from
    /// the policyholder to the explicit pool account via `post_transfer`.
    ///
    /// # Errors
    ///
    /// Returns disabled/eligibility/bounds/funds errors without mutation.
    #[allow(clippy::too_many_lines)]
    pub fn open_insurance_policy(
        &mut self,
        policyholder: &str,
        request: &InsurancePolicyRequest,
        now_ms: i64,
    ) -> Result<InsurancePolicy, WorldError> {
        let cfg = self.rules.credit.insurance.clone();
        if !cfg.enabled {
            return Err(WorldError::InsuranceDisabled);
        }
        let mut trial = self.clone();
        validate_policyholder(&trial, policyholder)?;
        let kind = match request.reference_kind.trim().to_ascii_lowercase().as_str() {
            "" | "interbank" | "interbank_loan" => "interbank",
            "house" | "house_credit" => "house",
            other => {
                return Err(WorldError::InsuranceRuleViolation(format!(
                    "unsupported insurance reference kind `{other}`"
                )));
            }
        };
        let (beneficiary, debt_cents) = if kind == "interbank" {
            let Some(loan) = trial.credit.interbank.loans.get(&request.reference_id) else {
                return Err(WorldError::InsuranceRuleViolation(
                    "reference interbank loan not found".to_string(),
                ));
            };
            if !loan.is_active() {
                return Err(WorldError::InsuranceRuleViolation(
                    "reference interbank loan is not active".to_string(),
                ));
            }
            if policyholder != loan.borrower_actor && policyholder != loan.lender_actor {
                return Err(WorldError::InsuranceRuleViolation(
                    "policyholder must be the loan borrower or lender".to_string(),
                ));
            }
            (loan.lender_actor.clone(), loan.debt_cents())
        } else {
            let Some(account) = trial.credit.accounts.get(policyholder) else {
                return Err(WorldError::InsuranceRuleViolation(
                    "reference house credit loan not found".to_string(),
                ));
            };
            let Some(loan) = account
                .loan
                .as_ref()
                .filter(|loan| loan.id == request.reference_id)
            else {
                return Err(WorldError::InsuranceRuleViolation(
                    "reference house credit loan not found".to_string(),
                ));
            };
            (HOUSE_TREASURY_ACTOR.to_string(), loan.debt_cents())
        };
        if request.coverage_cents < cfg.min_coverage_cents
            || request.coverage_cents > cfg.max_coverage_cents
            || request.coverage_cents > debt_cents.max(0)
        {
            return Err(WorldError::InsuranceRuleViolation(format!(
                "coverage must be within {}..={} cents and not exceed loan debt",
                cfg.min_coverage_cents, cfg.max_coverage_cents
            )));
        }
        if trial.credit.insurance.policies.values().any(|policy| {
            policy.reference_kind == kind && policy.reference_id == request.reference_id
        }) {
            return Err(WorldError::InsuranceRuleViolation(
                "loan already has an insurance policy".to_string(),
            ));
        }
        let active_for_actor = trial
            .credit
            .insurance
            .policies
            .values()
            .filter(|policy| policy.status == "active" && policy.policyholder_actor == policyholder)
            .count();
        if active_for_actor
            >= usize::try_from(cfg.max_active_policies_per_actor).unwrap_or(usize::MAX)
        {
            return Err(WorldError::InsuranceRuleViolation(
                "active insurance policy limit reached".to_string(),
            ));
        }
        if trial.credit.insurance.policies.len()
            >= usize::try_from(cfg.max_policies).unwrap_or(usize::MAX)
        {
            return Err(WorldError::InsuranceRuleViolation(
                "global insurance policy limit reached".to_string(),
            ));
        }
        let term_days = request.term_days.unwrap_or(cfg.default_term_days);
        if term_days == 0 || term_days > cfg.max_term_days {
            return Err(WorldError::InsuranceRuleViolation(format!(
                "policy term must be within 1..={} days",
                cfg.max_term_days
            )));
        }
        let rate_bps = i64::try_from(cfg.premium_rate_bps).unwrap_or(500);
        let premium_cents = quote_premium(&cfg, request.coverage_cents, term_days);
        let serial = trial.credit.insurance.next_policy_serial.max(1);
        trial.credit.insurance.next_policy_serial = serial.saturating_add(1);
        let policy_id = format!("ins_{serial:06}");
        ensure_pool_account(&mut trial)?;
        post_transfer(
            &mut trial,
            policyholder,
            INSURANCE_POOL_ACTOR,
            Wallet::Vault,
            premium_cents,
            LedgerKind::InsurancePremium,
            Some(policy_id.clone()),
            "Credit insurance premium",
            now_ms,
        )?;
        let effective_now = trial.credit_effective_now(now_ms);
        let expires_at_ms =
            effective_now.saturating_add(i64::from(term_days).saturating_mul(DAY_MS));
        let policy = InsurancePolicy {
            id: policy_id.clone(),
            policyholder_actor: policyholder.to_string(),
            beneficiary_actor: beneficiary,
            reference_kind: kind.to_string(),
            reference_id: request.reference_id.clone(),
            covered_cents: request.coverage_cents,
            premium_cents,
            premium_rate_bps: rate_bps,
            term_days,
            opened_at_ms: effective_now,
            expires_at_ms,
            status: "active".to_string(),
            closed_at_ms: None,
            claimed_at_ms: None,
            paid_cents: 0,
            uncovered_cents: 0,
            renewal_count: 0,
        };
        trial
            .credit
            .insurance
            .policies
            .insert(policy.id.clone(), policy.clone());
        trial.credit.insurance.total_premiums_cents = trial
            .credit
            .insurance
            .total_premiums_cents
            .saturating_add(premium_cents);
        trial.revision = trial.revision.saturating_add(1);
        trial.refresh_agent_accounting_if_bot(policyholder);
        *self = trial;
        Ok(policy)
    }

    /// Cancels an active policy owned by its policyholder. Premiums are not
    /// refunded and cancelled policies cannot be renewed or claimed.
    ///
    /// # Errors
    ///
    /// Returns disabled/not-found/ownership/state errors without mutation.
    pub fn cancel_insurance_policy(
        &mut self,
        actor_id: &str,
        policy_id: &str,
        now_ms: i64,
    ) -> Result<InsurancePolicy, WorldError> {
        if !self.rules.credit.insurance.enabled {
            return Err(WorldError::InsuranceDisabled);
        }
        let Some(existing) = self.credit.insurance.policies.get(policy_id).cloned() else {
            return Err(WorldError::InsurancePolicyNotFound);
        };
        if existing.policyholder_actor != actor_id {
            return Err(WorldError::InsuranceRuleViolation(
                "policy does not belong to policyholder".to_string(),
            ));
        }
        if existing.status != "active" {
            return Err(WorldError::InsuranceRuleViolation(
                "policy is not active".to_string(),
            ));
        }
        let effective_now = self.credit_effective_now(now_ms);
        if effective_now >= existing.expires_at_ms {
            return Err(WorldError::InsuranceRuleViolation(
                "policy has expired".to_string(),
            ));
        }
        let stored = self
            .credit
            .insurance
            .policies
            .get_mut(policy_id)
            .ok_or(WorldError::InsurancePolicyNotFound)?;
        stored.status = "cancelled".to_string();
        stored.closed_at_ms = Some(effective_now);
        let result = stored.clone();
        self.revision = self.revision.saturating_add(1);
        self.refresh_agent_accounting_if_bot(actor_id);
        Ok(result)
    }

    /// Renews an active or expired policy for another full term, charging the
    /// deterministic premium again via `post_transfer` into the pool.
    ///
    /// # Errors
    ///
    /// Returns disabled/not-found/ownership/state/funds errors atomically.
    pub fn renew_insurance_policy(
        &mut self,
        actor_id: &str,
        policy_id: &str,
        now_ms: i64,
    ) -> Result<InsurancePolicy, WorldError> {
        let cfg = self.rules.credit.insurance.clone();
        if !cfg.enabled {
            return Err(WorldError::InsuranceDisabled);
        }
        let mut trial = self.clone();
        let Some(existing) = trial.credit.insurance.policies.get(policy_id).cloned() else {
            return Err(WorldError::InsurancePolicyNotFound);
        };
        if existing.policyholder_actor != actor_id {
            return Err(WorldError::InsuranceRuleViolation(
                "policy does not belong to policyholder".to_string(),
            ));
        }
        if !matches!(existing.status.as_str(), "active" | "expired") {
            return Err(WorldError::InsuranceRuleViolation(
                "policy cannot be renewed in its current state".to_string(),
            ));
        }
        if !policy_reference_is_active(&trial, &existing) {
            return Err(WorldError::InsuranceRuleViolation(
                "referenced loan is not active for renewal".to_string(),
            ));
        }
        let premium_cents = quote_premium(&cfg, existing.covered_cents, existing.term_days);
        ensure_pool_account(&mut trial)?;
        post_transfer(
            &mut trial,
            actor_id,
            INSURANCE_POOL_ACTOR,
            Wallet::Vault,
            premium_cents,
            LedgerKind::InsurancePremium,
            Some(policy_id.to_string()),
            "Credit insurance renewal premium",
            now_ms,
        )?;
        let effective_now = trial.credit_effective_now(now_ms);
        let base = effective_now.max(existing.expires_at_ms);
        let expires_at_ms =
            base.saturating_add(i64::from(existing.term_days.max(1)).saturating_mul(DAY_MS));
        let stored = trial
            .credit
            .insurance
            .policies
            .get_mut(policy_id)
            .ok_or(WorldError::InsurancePolicyNotFound)?;
        stored.status = "active".to_string();
        stored.expires_at_ms = expires_at_ms;
        stored.closed_at_ms = None;
        stored.premium_cents = premium_cents;
        stored.renewal_count = stored.renewal_count.saturating_add(1);
        let result = stored.clone();
        trial.credit.insurance.total_premiums_cents = trial
            .credit
            .insurance
            .total_premiums_cents
            .saturating_add(premium_cents);
        trial.revision = trial.revision.saturating_add(1);
        trial.refresh_agent_accounting_if_bot(actor_id);
        *self = trial;
        Ok(result)
    }
}
