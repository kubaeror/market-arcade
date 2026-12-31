use domain::Wallet;

use super::{INSURANCE_POOL_ACTOR, InsuranceClaimResult, MAX_HOUSE_DEFAULT_LOSS_RECORDS};
use crate::economy::post_transfer;
use crate::error::WorldError;
use crate::ledger::LedgerKind;
use crate::world::World;

impl World {
    /// Pays a verified default loss claim to the policy beneficiary, bounded
    /// by coverage, recorded loss, active term and available pool balance.
    ///
    /// # Errors
    ///
    /// Returns disabled/not-found/eligibility/state/insolvency errors without
    /// mutation.
    #[allow(clippy::too_many_lines)]
    pub fn claim_insurance_policy(
        &mut self,
        claimant: &str,
        policy_id: &str,
        now_ms: i64,
    ) -> Result<InsuranceClaimResult, WorldError> {
        if !self.rules.credit.insurance.enabled {
            return Err(WorldError::InsuranceDisabled);
        }
        let mut trial = self.clone();
        let Some(policy) = trial.credit.insurance.policies.get(policy_id).cloned() else {
            return Err(WorldError::InsurancePolicyNotFound);
        };
        if policy.status != "active" {
            return Err(WorldError::InsuranceRuleViolation(
                "policy is not active".to_string(),
            ));
        }
        let effective_now = trial.credit_effective_now(now_ms);
        if effective_now >= policy.expires_at_ms {
            return Err(WorldError::InsuranceRuleViolation(
                "policy has expired".to_string(),
            ));
        }
        if claimant != policy.beneficiary_actor {
            return Err(WorldError::InsuranceRuleViolation(
                "claimant is not the policy beneficiary".to_string(),
            ));
        }
        let loss_cents = if policy.reference_kind == "interbank" {
            let Some(loan) = trial.credit.interbank.loans.get(&policy.reference_id) else {
                return Err(WorldError::InsuranceRuleViolation(
                    "reference interbank loan not found".to_string(),
                ));
            };
            if loan.status != "defaulted" || loan.written_off_cents <= 0 {
                return Err(WorldError::InsuranceRuleViolation(
                    "reference interbank loan is not in default".to_string(),
                ));
            }
            if trial
                .credit
                .insurance
                .default_auctions
                .values()
                .any(|auction| auction.loan_id == policy.reference_id && auction.status == "live")
            {
                return Err(WorldError::InsuranceRuleViolation(
                    "default collateral auction is still live".to_string(),
                ));
            }
            loan.written_off_cents
        } else {
            trial
                .credit
                .insurance
                .house_default_losses
                .get(&policy.reference_id)
                .copied()
                .unwrap_or(0)
        };
        let eligible = policy.covered_cents.min(loss_cents.max(0)).max(0);
        if eligible <= 0 {
            return Err(WorldError::InsuranceRuleViolation(
                "policy has no eligible default loss".to_string(),
            ));
        }
        let pool_balance = trial.insurance_pool_balance_cents();
        if pool_balance <= 0 {
            return Err(WorldError::InsuranceInsolvent);
        }
        let paid = eligible.min(pool_balance);
        if paid <= 0 {
            return Err(WorldError::InsuranceInsolvent);
        }
        post_transfer(
            &mut trial,
            INSURANCE_POOL_ACTOR,
            &policy.beneficiary_actor,
            Wallet::Vault,
            paid,
            LedgerKind::InsuranceClaim,
            Some(policy.id.clone()),
            "Credit insurance claim payout",
            now_ms,
        )?;
        let uncovered = eligible.saturating_sub(paid).max(0);
        let stored = trial
            .credit
            .insurance
            .policies
            .get_mut(policy_id)
            .ok_or(WorldError::InsurancePolicyNotFound)?;
        stored.status = "claimed".to_string();
        stored.claimed_at_ms = Some(effective_now);
        stored.closed_at_ms = Some(effective_now);
        stored.paid_cents = paid;
        stored.uncovered_cents = uncovered;
        let updated = stored.clone();
        trial.credit.insurance.total_claims_paid_cents = trial
            .credit
            .insurance
            .total_claims_paid_cents
            .saturating_add(paid);
        trial.credit.insurance.total_claims_uncovered_cents = trial
            .credit
            .insurance
            .total_claims_uncovered_cents
            .saturating_add(uncovered);
        trial.revision = trial.revision.saturating_add(1);
        trial.refresh_agent_accounting_if_bot(&policy.beneficiary_actor);
        let pool_balance_after_cents = trial.insurance_pool_balance_cents();
        *self = trial;
        Ok(InsuranceClaimResult {
            policy: updated,
            paid_cents: paid,
            uncovered_cents: uncovered,
            pool_balance_after_cents,
        })
    }

    /// Deterministic insurance tick hook: expires policies whose term ended.
    /// Idempotent per tick and a no-op while disabled.
    pub fn on_insurance_tick(&mut self, tick_end_ms: i64) {
        if !self.rules.credit.insurance.enabled {
            return;
        }
        let tick_ms = self.rules.tick_ms.max(1);
        let tick_index = u64::try_from(tick_end_ms.div_euclid(tick_ms)).unwrap_or(0);
        if self.credit.insurance.last_tick_index == Some(tick_index) {
            return;
        }
        self.credit.insurance.last_tick_index = Some(tick_index);
        let at = tick_end_ms.max(self.world_time_ms);
        let mut expired_ids: Vec<String> = self
            .credit
            .insurance
            .policies
            .values()
            .filter(|policy| policy.status == "active" && policy.expires_at_ms <= at)
            .map(|policy| policy.id.clone())
            .collect();
        expired_ids.sort();
        if expired_ids.is_empty() {
            return;
        }
        for id in expired_ids {
            if let Some(policy) = self.credit.insurance.policies.get_mut(&id) {
                policy.status = "expired".to_string();
                policy.closed_at_ms = Some(at);
            }
        }
        self.revision = self.revision.saturating_add(1);
    }

    /// Records a house-credit default loss for policy claim verification; only
    /// mutates state when insurance is enabled and bounded to 1024 records.
    pub(crate) fn record_house_credit_default_loss(&mut self, loan_id: &str, shortfall_cents: i64) {
        if !self.rules.credit.insurance.enabled || shortfall_cents <= 0 || loan_id.trim().is_empty()
        {
            return;
        }
        let losses = &mut self.credit.insurance.house_default_losses;
        if !losses.contains_key(loan_id)
            && losses.len() >= MAX_HOUSE_DEFAULT_LOSS_RECORDS
            && let Some(first) = losses.keys().next().cloned()
        {
            losses.remove(&first);
        }
        losses.insert(loan_id.to_string(), shortfall_cents.max(0));
    }
}
