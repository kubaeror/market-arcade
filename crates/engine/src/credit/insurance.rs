//! Config-gated credit insurance/guarantee pool (Task T15): deterministic
//! premium transfers into an explicit zero-balance pool account, bounded
//! claims/insolvency handling, policy lifecycle rules and defaulted-collateral
//! liquidation lots reusing the Lot House settlement machinery.

use std::collections::{BTreeMap, BTreeSet};

use domain::Wallet;
use serde::{Deserialize, Serialize};

use super::{DAY_MS, INTERBANK_COLLATERAL_MARKER};
use crate::economy::{
    EXTERNAL_SECTOR_ACTOR, ExternalFundingKind, fund_external_contribution, open_venue_account,
    post_transfer,
};
use crate::error::WorldError;
use crate::inventory::StackTake;
use crate::ledger::LedgerKind;
use crate::lots::{Lot, LotItem, LotKind, LotStatus};
use crate::valuation::mul_div_sat;
use crate::vault::state::{HOUSE_RETAIL_ACTOR, HOUSE_TRADE_DESK_ACTOR, HOUSE_TREASURY_ACTOR};
use crate::world::World;

/// Deterministic actor id of the explicit insurance/guarantee pool account.
pub const INSURANCE_POOL_ACTOR: &str = "credit_insurance_pool";
/// Maximum retained house-credit default loss records.
pub const MAX_HOUSE_DEFAULT_LOSS_RECORDS: usize = 1_024;

const fn serial_one() -> u64 {
    1
}

/// One persisted policy record.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InsurancePolicy {
    /// Deterministic policy id (`ins_000001`).
    pub id: String,
    /// Actor paying premiums.
    pub policyholder_actor: String,
    /// Actor receiving an approved claim payout.
    pub beneficiary_actor: String,
    /// Reference loan kind (`interbank` or `house`).
    pub reference_kind: String,
    /// Referenced loan id.
    pub reference_id: String,
    /// Maximum claim coverage in cents.
    pub covered_cents: i64,
    /// Latest charged term premium in cents.
    pub premium_cents: i64,
    /// Premium rate used at open in bps.
    #[serde(default)]
    pub premium_rate_bps: i64,
    /// Policy term in days.
    pub term_days: u32,
    /// Open time in game milliseconds.
    pub opened_at_ms: i64,
    /// Expiry time in game milliseconds.
    pub expires_at_ms: i64,
    /// `active`, `expired`, `cancelled` or `claimed`.
    #[serde(default = "default_active_status")]
    pub status: String,
    /// Close/cancel/claim time in game milliseconds.
    #[serde(default)]
    pub closed_at_ms: Option<i64>,
    /// Claim time in game milliseconds.
    #[serde(default)]
    pub claimed_at_ms: Option<i64>,
    /// Cumulative claim paid from the pool.
    #[serde(default)]
    pub paid_cents: i64,
    /// Uncovered eligible loss when the pool was insolvent.
    #[serde(default)]
    pub uncovered_cents: i64,
    /// Number of successful renewals.
    #[serde(default)]
    pub renewal_count: u32,
}

fn default_active_status() -> String {
    "active".to_string()
}

/// One defaulted-collateral auction record linked to a liquidation lot.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DefaultAuction {
    /// Deterministic auction id (`defauction_000001`).
    pub id: String,
    /// Lot House liquidation lot id.
    pub lot_id: String,
    /// Defaulted interbank loan id.
    pub loan_id: String,
    /// Borrowing actor.
    pub borrower_actor: String,
    /// Lending/creditor actor (lot seller/owner).
    pub lender_actor: String,
    /// Unpaid debt at default in cents.
    pub debt_cents: i64,
    /// Guarded market value of collateral escrowed for this auction at
    /// creation in cents (used to avoid double recovery if returned/seized).
    #[serde(default)]
    pub collateral_value_cents: i64,
    /// Value of returned/seized collateral credited against defaulted debt
    /// when the auction closes without a sale (bounded by debt/value).
    #[serde(default)]
    pub returned_collateral_value_cents: i64,
    /// Auction surplus routed to the House Treasury fallback account when the
    /// borrower account was unavailable at settlement.
    #[serde(default)]
    pub surplus_fallback_cents: i64,
    /// `live`, `settled`, `unsold` or `cancelled`.
    #[serde(default = "default_live_status")]
    pub status: String,
    /// Creation time in game milliseconds.
    pub created_at_ms: i64,
    /// Close time in game milliseconds.
    #[serde(default)]
    pub closed_at_ms: Option<i64>,
    /// Auction seller proceeds applied to the lender/debt.
    #[serde(default)]
    pub recovered_cents: i64,
    /// Auction proceeds returned to the borrower above the debt.
    #[serde(default)]
    pub borrower_refund_cents: i64,
    /// Guarantee claim automatically paid after settlement.
    #[serde(default)]
    pub guarantee_paid_cents: i64,
}

fn default_live_status() -> String {
    "live".to_string()
}

/// Persisted credit insurance/guarantee state (omitted while empty).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InsuranceState {
    #[serde(default)]
    pub policies: BTreeMap<String, InsurancePolicy>,
    #[serde(default)]
    pub default_auctions: BTreeMap<String, DefaultAuction>,
    #[serde(default)]
    pub house_default_losses: BTreeMap<String, i64>,
    #[serde(default = "serial_one")]
    pub next_policy_serial: u64,
    #[serde(default = "serial_one")]
    pub next_auction_serial: u64,
    #[serde(default)]
    pub total_premiums_cents: i64,
    #[serde(default)]
    pub total_external_funding_cents: i64,
    #[serde(default)]
    pub total_claims_paid_cents: i64,
    #[serde(default)]
    pub total_claims_uncovered_cents: i64,
    #[serde(default)]
    pub total_default_auctions: u64,
    #[serde(default)]
    pub total_default_auction_recovered_cents: i64,
    #[serde(default)]
    pub total_default_auction_refunded_cents: i64,
    #[serde(default)]
    pub last_tick_index: Option<u64>,
}

impl Default for InsuranceState {
    fn default() -> Self {
        Self {
            policies: BTreeMap::new(),
            default_auctions: BTreeMap::new(),
            house_default_losses: BTreeMap::new(),
            next_policy_serial: 1,
            next_auction_serial: 1,
            total_premiums_cents: 0,
            total_external_funding_cents: 0,
            total_claims_paid_cents: 0,
            total_claims_uncovered_cents: 0,
            total_default_auctions: 0,
            total_default_auction_recovered_cents: 0,
            total_default_auction_refunded_cents: 0,
            last_tick_index: None,
        }
    }
}

impl InsuranceState {
    /// Whether no insurance state has ever been created.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.policies.is_empty()
            && self.default_auctions.is_empty()
            && self.house_default_losses.is_empty()
            && self.next_policy_serial == 1
            && self.next_auction_serial == 1
            && self.total_premiums_cents == 0
            && self.total_external_funding_cents == 0
            && self.total_claims_paid_cents == 0
            && self.total_claims_uncovered_cents == 0
            && self.total_default_auctions == 0
            && self.total_default_auction_recovered_cents == 0
            && self.total_default_auction_refunded_cents == 0
            && self.last_tick_index.is_none()
    }
}

/// Request to open one credit insurance policy.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InsurancePolicyRequest {
    /// `interbank` (default when empty) or `house`.
    #[serde(default)]
    pub reference_kind: String,
    /// Referenced loan id.
    pub reference_id: String,
    /// Coverage amount in cents.
    pub coverage_cents: i64,
    /// Optional override term in days.
    #[serde(default)]
    pub term_days: Option<u32>,
}

/// Result of a successful insurance claim.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InsuranceClaimResult {
    /// Updated policy snapshot.
    pub policy: InsurancePolicy,
    /// Cash paid from the pool to the beneficiary.
    pub paid_cents: i64,
    /// Eligible loss left unpaid because the pool was insolvent.
    pub uncovered_cents: i64,
    /// Pool Vault balance after payout.
    pub pool_balance_after_cents: i64,
}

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
        || world.bots.bots.values().any(|bot| bot.actor_id == actor_id)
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
            .is_some_and(super::InterbankLoan::is_active)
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

    /// Whether a lot id belongs to a still-live default-auction record.
    #[must_use]
    pub(crate) fn is_default_auction_lot(&self, lot_id: &str) -> bool {
        self.credit
            .insurance
            .default_auctions
            .values()
            .any(|auction| auction.lot_id == lot_id && auction.status == "live")
    }

    /// Creates a liquidation lot from a defaulting interbank loan's eligible
    /// collateral and records the linked default auction. Returns `false` when
    /// disabled, full, or no eligible tradable collateral exists (caller then
    /// falls back to the existing direct-seizure path).
    pub(crate) fn insurance_create_default_auction_for_loan(
        &mut self,
        loan: &super::InterbankLoan,
        debt_cents: i64,
        now_ms: i64,
    ) -> bool {
        let cfg = self.rules.credit.insurance.clone();
        if !cfg.enabled || debt_cents <= 0 {
            return false;
        }
        if self.credit.insurance.default_auctions.len()
            >= usize::try_from(cfg.max_default_auctions).unwrap_or(usize::MAX)
        {
            return false;
        }
        if self
            .credit
            .insurance
            .default_auctions
            .values()
            .any(|auction| auction.loan_id == loan.id)
        {
            return false;
        }
        let mut trial = self.clone();
        if trial
            .create_default_auction_inner(loan, debt_cents, now_ms, &cfg)
            .unwrap_or(false)
        {
            *self = trial;
            true
        } else {
            false
        }
    }

    #[allow(clippy::too_many_lines)]
    fn create_default_auction_inner(
        &mut self,
        loan: &super::InterbankLoan,
        debt_cents: i64,
        now_ms: i64,
        cfg: &domain::content::config::InsuranceConfig,
    ) -> Result<bool, WorldError> {
        let borrower = loan.borrower_actor.as_str();
        let lender = loan.lender_actor.as_str();
        let instance_ids: Vec<String> = loan
            .collateral_instances
            .iter()
            .filter(|id| {
                self.inventory.instances.get(*id).is_some_and(|instance| {
                    instance.owner_id == borrower
                        && instance.collateral_id.as_deref() == Some(INTERBANK_COLLATERAL_MARKER)
                        && self.is_sku_tradable(&instance.sku)
                })
            })
            .cloned()
            .collect();
        let stack_ids: Vec<String> = loan
            .collateral_stacks
            .iter()
            .filter(|id| {
                self.inventory.stacks.get(*id).is_some_and(|stack| {
                    stack.owner_id == borrower
                        && stack.collateral_id.as_deref() == Some(INTERBANK_COLLATERAL_MARKER)
                        && stack.qty > 0
                        && self.is_sku_tradable(&stack.sku)
                })
            })
            .cloned()
            .collect();
        if instance_ids.is_empty() && stack_ids.is_empty() {
            return Ok(false);
        }
        let mut market_total = 0i64;
        for id in &instance_ids {
            if let Some(instance) = self.inventory.instances.get(id) {
                market_total = market_total
                    .saturating_add(self.credit_guarded_instance_market_value(instance));
            }
        }
        for id in &stack_ids {
            if let Some(stack) = self.inventory.stacks.get(id) {
                market_total = market_total
                    .saturating_add(self.credit_guarded_stack_units_market_value(stack, stack.qty));
            }
        }
        let discount = i64::try_from(cfg.default_auction_discount_bps)
            .unwrap_or(1_500)
            .clamp(0, 9_999);
        let start_price = mul_div_sat(market_total.max(1), 10_000 - discount, 10_000).max(1);
        let increment = self.lot_min_increment(start_price).max(1);
        let buy_now = start_price
            .saturating_add(increment)
            .max(start_price.saturating_add(1));

        let serial = self.lots.next_lot_serial;
        self.lots.next_lot_serial = serial.saturating_add(1);
        let lot_id = format!("lot_{serial:06}");
        let escrow_marker = format!("lot:{lot_id}");
        let mut items = Vec::new();
        for id in &instance_ids {
            let Some(instance) = self.inventory.instances.get(id).cloned() else {
                continue;
            };
            self.record_supply_transfer(&instance.sku, 1, borrower, lender, Some(id))?;
            let origin = instance.effective_origin_source().to_string();
            let item = LotItem {
                kind: "instance".to_string(),
                instance_id: Some(id.clone()),
                sku: instance.sku.clone(),
                qty: 1,
                cost_basis_cents: instance.cost_basis_cents,
                origin_source: origin,
                promo_purchase: instance.promo_purchase,
                unlock_at_ms: instance.unlock_at_ms,
                lock_kind: instance.lock_kind,
                lock_scope: instance.lock_scope,
                source: instance.source.clone(),
                locker_id: instance.locker_id.clone(),
                collateral_id: None,
                acquired_at_ms: Some(instance.acquired_at_ms),
            };
            if let Some(stored) = self.inventory.instances.get_mut(id) {
                stored.preserve_origin_before_transfer();
                stored.owner_id = lender.to_string();
                stored.collateral_id = None;
                stored.escrow_order_id = Some(escrow_marker.clone());
                stored.acquired_at_ms = self.world_time_ms;
                stored.source = "liquidation".to_string();
            }
            self.inventory.on_instance_owner_changed(id, borrower);
            items.push(item);
        }
        for id in &stack_ids {
            let Some(stack) = self.inventory.stacks.get(id).cloned() else {
                continue;
            };
            let take = StackTake {
                stack_id: id.clone(),
                qty: stack.qty,
                cost_basis_cents: stack.cost_basis_total_cents,
            };
            let Ok(lots) = self.apply_stack_plan(borrower, &stack.sku, &[take]) else {
                continue;
            };
            for lot in lots {
                if lot.qty == 0 {
                    continue;
                }
                self.record_supply_transfer(&lot.sku, lot.qty, borrower, lender, None)?;
                items.push(LotItem {
                    kind: "stack".to_string(),
                    instance_id: None,
                    sku: lot.sku,
                    qty: lot.qty,
                    cost_basis_cents: lot.cost_basis_cents,
                    origin_source: lot.origin_source,
                    promo_purchase: lot.promo_purchase,
                    unlock_at_ms: lot.unlock_at_ms,
                    lock_kind: lot.lock_kind,
                    lock_scope: lot.lock_scope,
                    source: lot.source,
                    locker_id: lot.locker_id,
                    collateral_id: None,
                    acquired_at_ms: lot.acquired_at_ms,
                });
            }
        }
        if items.is_empty() {
            return Ok(false);
        }
        let duration_ms = i64::try_from(cfg.default_auction_duration_ms.max(1))
            .unwrap_or(21_600_000)
            .max(1);
        let lot = Lot {
            id: lot_id.clone(),
            kind: LotKind::Liquidation,
            status: LotStatus::Live,
            owner_id: lender.to_string(),
            owner_profile_id: self.profile(lender).map(|profile| profile.id.clone()),
            title: "Defaulted collateral auction".to_string(),
            description: format!(
                "Defaulted interbank loan {} collateral liquidation",
                loan.id
            ),
            items,
            price_cents: None,
            start_price_cents: start_price,
            reserve_price_cents: None,
            buy_now_cents: Some(buy_now),
            current_price_cents: start_price,
            min_increment_cents: increment,
            highest_bid_id: None,
            highest_bidder_id: None,
            highest_bid_cents: None,
            created_at_ms: self.world_time_ms,
            end_at_ms: self.world_time_ms.saturating_add(duration_ms),
            extensions: 0,
            bids: Vec::new(),
            watchers: BTreeSet::new(),
            listing_fee_cents: 0,
            source: format!("default_auction:{}", loan.id),
            reason: None,
            settlement: None,
            closed_at_ms: None,
        };
        self.lots.lots.insert(lot_id.clone(), lot);
        let auction_serial = self.credit.insurance.next_auction_serial.max(1);
        self.credit.insurance.next_auction_serial = auction_serial.saturating_add(1);
        let auction = DefaultAuction {
            id: format!("defauction_{auction_serial:06}"),
            lot_id,
            loan_id: loan.id.clone(),
            borrower_actor: borrower.to_string(),
            lender_actor: lender.to_string(),
            debt_cents,
            collateral_value_cents: market_total.max(0),
            returned_collateral_value_cents: 0,
            surplus_fallback_cents: 0,
            status: "live".to_string(),
            created_at_ms: now_ms.max(self.world_time_ms),
            closed_at_ms: None,
            recovered_cents: 0,
            borrower_refund_cents: 0,
            guarantee_paid_cents: 0,
        };
        self.credit
            .insurance
            .default_auctions
            .insert(auction.id.clone(), auction);
        self.credit.insurance.total_default_auctions = self
            .credit
            .insurance
            .total_default_auctions
            .saturating_add(1);
        if self.profile(borrower).is_some() {
            let _ = self.refresh_profile_inventory_fvm(borrower);
        }
        if self.profile(lender).is_some() {
            let _ = self.refresh_profile_inventory_fvm(lender);
        }
        Ok(true)
    }

    /// Preflights a default-auction settlement's surplus routing before any
    /// lot settlement mutation: the lender owner and (when a refund is due) the
    /// borrower recipient must have valid Vault accounts.
    pub(crate) fn preflight_default_auction_settlement(
        &self,
        lot: &Lot,
        hammer_cents: i64,
    ) -> Result<(), WorldError> {
        let Some(auction) = self
            .credit
            .insurance
            .default_auctions
            .values()
            .find(|auction| auction.lot_id == lot.id && auction.status == "live")
        else {
            return Ok(());
        };
        if !self.venue_account_exists(&auction.lender_actor, Wallet::Vault) {
            return Err(WorldError::InvalidLot(
                "default auction lender account is unavailable".to_string(),
            ));
        }
        let config = &self.rules.lot_house;
        let commission_bps = match lot.kind {
            LotKind::BundleBuyNow => i64::try_from(config.bundle_commission_bps).unwrap_or(300),
            LotKind::CollectorAuction | LotKind::Liquidation => {
                i64::try_from(config.auction_seller_commission_bps).unwrap_or(500)
            }
        };
        let commission = mul_div_sat(hammer_cents.max(0), commission_bps, 10_000).max(0);
        let seller_proceeds = hammer_cents.max(0).saturating_sub(commission);
        if seller_proceeds > auction.debt_cents.max(0)
            && !self.venue_account_exists(&auction.borrower_actor, Wallet::Vault)
        {
            return Err(WorldError::InvalidLot(
                "default auction surplus recipient account is unavailable".to_string(),
            ));
        }
        Ok(())
    }

    /// Reduces defaulted interbank bad debt by verified recovery (cash sale
    /// proceeds or retained/seized collateral value), bounded by outstanding
    /// `written_off_cents`. Returns the amount actually applied.
    pub(crate) fn reduce_interbank_default_loss(
        &mut self,
        loan_id: &str,
        recovery_cents: i64,
    ) -> i64 {
        if recovery_cents <= 0 {
            return 0;
        }
        let reduction = if let Some(loan) = self.credit.interbank.loans.get_mut(loan_id) {
            let reduction = recovery_cents.min(loan.written_off_cents.max(0));
            loan.written_off_cents = loan.written_off_cents.saturating_sub(reduction).max(0);
            reduction
        } else {
            0
        };
        if reduction > 0 {
            self.credit.interbank.total_bad_debt_cents = self
                .credit
                .interbank
                .total_bad_debt_cents
                .saturating_sub(reduction)
                .max(0);
        }
        reduction
    }

    /// Guarded value of interbank-pledged collateral still owned by the
    /// borrower (used when a defaulted loan falls back to direct seizure).
    #[must_use]
    pub(crate) fn interbank_pledged_collateral_value(
        &self,
        borrower_actor: &str,
        instance_ids: &[String],
        stack_ids: &[String],
    ) -> i64 {
        let mut value = 0i64;
        for id in instance_ids {
            if let Some(instance) = self.inventory.instances.get(id)
                && instance.owner_id == borrower_actor
                && instance.collateral_id.as_deref() == Some(INTERBANK_COLLATERAL_MARKER)
            {
                value = value.saturating_add(self.credit_guarded_instance_market_value(instance));
            }
        }
        for id in stack_ids {
            if let Some(stack) = self.inventory.stacks.get(id)
                && stack.owner_id == borrower_actor
                && stack.collateral_id.as_deref() == Some(INTERBANK_COLLATERAL_MARKER)
            {
                value = value
                    .saturating_add(self.credit_guarded_stack_units_market_value(stack, stack.qty));
            }
        }
        value
    }

    /// Routes a settled default-auction lot's seller proceeds: the lender
    /// already received `seller_proceeds` via lot settlement, so proceeds above
    /// the defaulted debt are refunded to the borrower, booked bad debt is
    /// reduced, and any matching active guarantee policy pays the remaining
    /// shortfall from the pool (bounded by coverage and pool balance).
    #[allow(clippy::too_many_lines)]
    pub(crate) fn route_default_auction_settlement(
        &mut self,
        lot_id: &str,
        seller_proceeds: i64,
        now_ms: i64,
    ) {
        let Some(auction) = self
            .credit
            .insurance
            .default_auctions
            .values()
            .find(|auction| auction.lot_id == lot_id && auction.status == "live")
            .cloned()
        else {
            return;
        };
        let proceeds = seller_proceeds.max(0);
        let debt = auction.debt_cents.max(0);
        let lender_repaid = proceeds.min(debt);
        let refund = proceeds.saturating_sub(lender_repaid).max(0);
        let mut borrower_refund = 0i64;
        let mut fallback_refund = 0i64;
        if refund > 0 {
            match post_transfer(
                self,
                &auction.lender_actor,
                &auction.borrower_actor,
                Wallet::Vault,
                refund,
                LedgerKind::DefaultAuctionProceeds,
                Some(auction.id.clone()),
                "Default auction collateral surplus",
                now_ms,
            ) {
                Ok(()) => borrower_refund = refund,
                Err(_) => {
                    if post_transfer(
                        self,
                        &auction.lender_actor,
                        HOUSE_TREASURY_ACTOR,
                        Wallet::Vault,
                        refund,
                        LedgerKind::DefaultAuctionProceeds,
                        Some(auction.id.clone()),
                        "Default auction collateral surplus fallback",
                        now_ms,
                    )
                    .is_ok()
                    {
                        fallback_refund = refund;
                    } else {
                        return;
                    }
                }
            }
        }
        if lender_repaid > 0 {
            let _ = self.reduce_interbank_default_loss(&auction.loan_id, lender_repaid);
        }
        let mut guarantee_paid = 0i64;
        if let Some(policy) = self
            .credit
            .insurance
            .policies
            .values()
            .filter(|policy| {
                policy.reference_kind == "interbank"
                    && policy.reference_id == auction.loan_id
                    && policy.status == "active"
                    && policy.beneficiary_actor == auction.lender_actor
            })
            .min_by(|a, b| a.id.cmp(&b.id))
            .cloned()
        {
            let effective_now = self.credit_effective_now(now_ms);
            if effective_now < policy.expires_at_ms {
                let written_off = self
                    .credit
                    .interbank
                    .loans
                    .get(&auction.loan_id)
                    .map_or(0, |loan| loan.written_off_cents.max(0));
                let eligible = policy.covered_cents.min(written_off).max(0);
                let pool_balance = self.insurance_pool_balance_cents();
                let paid = eligible.min(pool_balance);
                if paid > 0
                    && post_transfer(
                        self,
                        INSURANCE_POOL_ACTOR,
                        &policy.beneficiary_actor,
                        Wallet::Vault,
                        paid,
                        LedgerKind::InsuranceClaim,
                        Some(policy.id.clone()),
                        "Credit insurance claim payout",
                        now_ms,
                    )
                    .is_ok()
                {
                    guarantee_paid = paid;
                    let uncovered = eligible.saturating_sub(paid).max(0);
                    if let Some(stored) = self.credit.insurance.policies.get_mut(&policy.id) {
                        stored.status = "claimed".to_string();
                        stored.claimed_at_ms = Some(effective_now);
                        stored.closed_at_ms = Some(effective_now);
                        stored.paid_cents = paid;
                        stored.uncovered_cents = uncovered;
                    }
                    self.credit.insurance.total_claims_paid_cents = self
                        .credit
                        .insurance
                        .total_claims_paid_cents
                        .saturating_add(paid);
                    self.credit.insurance.total_claims_uncovered_cents = self
                        .credit
                        .insurance
                        .total_claims_uncovered_cents
                        .saturating_add(uncovered);
                }
            }
        }
        if let Some(stored) = self.credit.insurance.default_auctions.get_mut(&auction.id) {
            stored.status = "settled".to_string();
            stored.closed_at_ms = Some(now_ms);
            stored.recovered_cents = lender_repaid;
            stored.borrower_refund_cents = borrower_refund;
            stored.surplus_fallback_cents = fallback_refund;
            stored.guarantee_paid_cents = guarantee_paid;
        }
        self.credit.insurance.total_default_auction_recovered_cents = self
            .credit
            .insurance
            .total_default_auction_recovered_cents
            .saturating_add(lender_repaid);
        self.credit.insurance.total_default_auction_refunded_cents = self
            .credit
            .insurance
            .total_default_auction_refunded_cents
            .saturating_add(borrower_refund.saturating_add(fallback_refund));
        self.refresh_agent_accounting_if_bot(&auction.borrower_actor);
        self.refresh_agent_accounting_if_bot(&auction.lender_actor);
    }

    /// Marks a live default-auction record closed when its lot expires unsold
    /// or is cancelled/returned by the operator, and credits the retained
    /// collateral value against the defaulted debt so guarantee claims only
    /// cover the unsecured shortfall (no double recovery).
    pub(crate) fn route_default_auction_lot_closed(
        &mut self,
        lot_id: &str,
        status: &str,
        now_ms: i64,
    ) {
        let Some(auction) = self
            .credit
            .insurance
            .default_auctions
            .values()
            .find(|auction| auction.lot_id == lot_id && auction.status == "live")
            .cloned()
        else {
            return;
        };
        let reduction = self
            .reduce_interbank_default_loss(&auction.loan_id, auction.collateral_value_cents.max(0));
        if let Some(stored) = self.credit.insurance.default_auctions.get_mut(&auction.id) {
            stored.status = status.to_string();
            stored.closed_at_ms = Some(now_ms);
            stored.returned_collateral_value_cents = reduction;
        }
        self.refresh_agent_accounting_if_bot(&auction.borrower_actor);
        self.refresh_agent_accounting_if_bot(&auction.lender_actor);
    }
}
