//! Agent-to-agent interbank credit market (Task T13): deterministic
//! deposits/lending offers, risk-based secured/unsecured loans, collateral
//! pledge/release, deterministic interest accrual and bounded
//! default/liquidation hooks. Principal and interest are pure transfers
//! between existing accounts — the house credit faucet is never used.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use domain::Wallet;

use super::{DAY_MS, INTERBANK_COLLATERAL_MARKER};
use crate::economy::{EXTERNAL_SECTOR_ACTOR, post_fee_to_house, post_transfer};
use crate::error::WorldError;
use crate::ledger::LedgerKind;
use crate::valuation::mul_div_sat;
use crate::vault::state::{HOUSE_RETAIL_ACTOR, HOUSE_TRADE_DESK_ACTOR, HOUSE_TREASURY_ACTOR};
use crate::venues::StackLine;
use crate::world::World;

/// Maximum retained interbank offers (oldest inactive/terminal pruned).
pub const MAX_INTERBANK_OFFERS: usize = 512;
/// Maximum retained interbank loan records (oldest closed pruned).
pub const MAX_INTERBANK_LOANS: usize = 1_024;

/// One active lending/deposit offer in the interbank market.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InterbankOffer {
    /// Deterministic offer id (`ib_offer_000001`).
    pub id: String,
    /// Lender actor id (profile or venue/agent account).
    pub lender_actor: String,
    /// Original offered principal in cents.
    pub original_amount_cents: i64,
    /// Remaining undrawn principal in cents.
    pub remaining_cents: i64,
    /// Base daily rate in bps before borrower risk pricing.
    pub daily_rate_bps: i64,
    /// Maximum tenor in days.
    pub tenor_days: u32,
    /// Maximum origination LTV in bps.
    pub max_ltv_bps: i64,
    /// Creation time in game milliseconds.
    pub created_at_ms: i64,
    /// Whether new draws are still allowed.
    pub active: bool,
}

/// One interbank loan record (active or terminal).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InterbankLoan {
    /// Deterministic loan id (`ib_loan_000001`).
    pub id: String,
    /// Source offer id when drawn from an offer.
    #[serde(default)]
    pub offer_id: Option<String>,
    /// Lender actor id.
    pub lender_actor: String,
    /// Borrower actor id.
    pub borrower_actor: String,
    /// Outstanding principal in cents.
    pub principal_cents: i64,
    /// Unpaid accrued interest in cents.
    #[serde(default)]
    pub accrued_interest_cents: i64,
    /// Risk-adjusted daily simple rate in bps.
    pub daily_rate_bps: i64,
    /// Open time in game milliseconds.
    pub opened_at_ms: i64,
    /// Last accrual timestamp in game milliseconds.
    pub last_accrual_ms: i64,
    /// Due timestamp in game milliseconds.
    pub due_at_ms: i64,
    /// Interest remainder carry in numerator micro-units.
    #[serde(default)]
    pub accrual_remainder: i64,
    /// Cumulative accrued interest.
    #[serde(default)]
    pub total_interest_accrued_cents: i64,
    /// Cumulative paid interest (transferred to lender/house).
    #[serde(default)]
    pub total_interest_paid_cents: i64,
    /// Cumulative principal repaid.
    #[serde(default)]
    pub total_principal_repaid_cents: i64,
    /// Pledged instance collateral ids.
    #[serde(default)]
    pub collateral_instances: Vec<String>,
    /// Pledged stack collateral ids.
    #[serde(default)]
    pub collateral_stacks: Vec<String>,
    /// `active`, `repaid` or `defaulted`.
    #[serde(default = "default_loan_status")]
    pub status: String,
    /// Close timestamp when terminal.
    #[serde(default)]
    pub closed_at_ms: Option<i64>,
    /// Written-off shortfall on default.
    #[serde(default)]
    pub written_off_cents: i64,
}

fn default_loan_status() -> String {
    "active".to_string()
}

impl InterbankLoan {
    /// Whether the loan is still active.
    #[must_use]
    pub fn is_active(&self) -> bool {
        self.status == "active"
    }

    /// Total outstanding debt (principal + unpaid interest) in cents.
    #[must_use]
    pub fn debt_cents(&self) -> i64 {
        self.principal_cents
            .saturating_add(self.accrued_interest_cents)
    }
}

/// Persisted interbank market state.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct InterbankState {
    #[serde(default)]
    pub offers: BTreeMap<String, InterbankOffer>,
    #[serde(default)]
    pub loans: BTreeMap<String, InterbankLoan>,
    #[serde(default = "one")]
    pub next_offer_serial: u64,
    #[serde(default = "one")]
    pub next_loan_serial: u64,
    #[serde(default)]
    pub total_principal_lent_cents: i64,
    #[serde(default)]
    pub total_interest_paid_cents: i64,
    #[serde(default)]
    pub total_house_fees_cents: i64,
    #[serde(default)]
    pub total_repayments_cents: i64,
    #[serde(default)]
    pub total_defaults: u64,
    #[serde(default)]
    pub total_liquidations: u64,
    #[serde(default)]
    pub total_bad_debt_cents: i64,
    #[serde(default)]
    pub last_tick_index: Option<u64>,
}

const fn one() -> u64 {
    1
}

impl InterbankState {
    /// Whether no interbank market state has ever been created.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.offers.is_empty()
            && self.loans.is_empty()
            && self.total_principal_lent_cents == 0
            && self.total_interest_paid_cents == 0
            && self.total_house_fees_cents == 0
            && self.total_repayments_cents == 0
            && self.total_defaults == 0
            && self.total_liquidations == 0
            && self.total_bad_debt_cents == 0
            && self.last_tick_index.is_none()
    }
}

/// Request to open a lending/deposit offer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InterbankOfferRequest {
    pub amount_cents: i64,
    #[serde(default)]
    pub daily_rate_bps: u64,
    #[serde(default)]
    pub tenor_days: u32,
    #[serde(default)]
    pub max_ltv_bps: Option<u64>,
}

/// Request to draw a loan from an offer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InterbankDrawRequest {
    pub offer_id: String,
    pub principal_cents: i64,
    #[serde(default)]
    pub instance_ids: Vec<String>,
    #[serde(default)]
    pub stacks: Vec<StackLine>,
}

/// Request to repay an interbank loan.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InterbankRepayRequest {
    pub loan_id: String,
    #[serde(default)]
    pub amount_cents: Option<i64>,
}

fn is_house_or_external(actor_id: &str) -> bool {
    actor_id == EXTERNAL_SECTOR_ACTOR
        || matches!(
            actor_id,
            HOUSE_TREASURY_ACTOR | HOUSE_RETAIL_ACTOR | HOUSE_TRADE_DESK_ACTOR
        )
}

fn actor_is_eligible(world: &World, actor_id: &str) -> Result<(), WorldError> {
    if actor_id.trim().is_empty() || is_house_or_external(actor_id) {
        return Err(WorldError::InterbankRuleViolation(
            "actor is not eligible for interbank credit".to_string(),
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

    fn interbank_risk_config(&self) -> &domain::content::config::InterbankConfig {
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
            .bots
            .bots
            .values()
            .find(|bot| bot.actor_id == borrower_actor)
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

    /// Opens a deterministic interbank lending/deposit offer.
    ///
    /// # Errors
    ///
    /// Returns disabled, actor or bound-validation errors without mutation.
    pub fn open_interbank_offer(
        &mut self,
        lender_actor: &str,
        request: &InterbankOfferRequest,
        now_ms: i64,
    ) -> Result<InterbankOffer, WorldError> {
        let cfg = self.interbank_risk_config().clone();
        if !cfg.enabled {
            return Err(WorldError::InterbankDisabled);
        }
        actor_is_eligible(self, lender_actor)?;
        if request.amount_cents <= 0
            || request.amount_cents < cfg.min_principal_cents
            || request.amount_cents > cfg.max_principal_cents
        {
            return Err(WorldError::InterbankRuleViolation(format!(
                "offer amount must be within {}..={} cents",
                cfg.min_principal_cents, cfg.max_principal_cents
            )));
        }
        if request.daily_rate_bps < cfg.min_daily_rate_bps
            || request.daily_rate_bps > cfg.max_daily_rate_bps
        {
            return Err(WorldError::InterbankRuleViolation(format!(
                "offer daily rate must be within {}..={} bps",
                cfg.min_daily_rate_bps, cfg.max_daily_rate_bps
            )));
        }
        if request.tenor_days == 0 || request.tenor_days > cfg.max_tenor_days {
            return Err(WorldError::InterbankRuleViolation(format!(
                "offer tenor must be within 1..={} days",
                cfg.max_tenor_days
            )));
        }
        let max_ltv_bps = request.max_ltv_bps.unwrap_or(cfg.max_ltv_bps);
        if max_ltv_bps == 0 || max_ltv_bps > cfg.max_ltv_bps {
            return Err(WorldError::InterbankRuleViolation(format!(
                "offer max_ltv_bps must be within 1..={}",
                cfg.max_ltv_bps
            )));
        }
        let active_offers = self
            .credit
            .interbank
            .offers
            .values()
            .filter(|offer| offer.active && offer.lender_actor == lender_actor)
            .count();
        if active_offers >= usize::try_from(cfg.max_offers_per_lender).unwrap_or(usize::MAX) {
            return Err(WorldError::InterbankRuleViolation(
                "lender active offer limit reached".to_string(),
            ));
        }
        let available = self.venue_balance(lender_actor, Wallet::Vault);
        if available < request.amount_cents {
            return Err(WorldError::InsufficientFunds {
                required_cents: request.amount_cents,
                available_cents: available,
            });
        }
        let serial = self.credit.interbank.next_offer_serial;
        self.credit.interbank.next_offer_serial = serial.saturating_add(1);
        let offer = InterbankOffer {
            id: format!("ib_offer_{serial:06}"),
            lender_actor: lender_actor.to_string(),
            original_amount_cents: request.amount_cents,
            remaining_cents: request.amount_cents,
            daily_rate_bps: i64::try_from(request.daily_rate_bps).unwrap_or(1_000),
            tenor_days: request.tenor_days,
            max_ltv_bps: i64::try_from(max_ltv_bps).unwrap_or(6_000),
            created_at_ms: self.credit_effective_now(now_ms),
            active: true,
        };
        self.credit
            .interbank
            .offers
            .insert(offer.id.clone(), offer.clone());
        self.prune_interbank_offers();
        self.revision = self.revision.saturating_add(1);
        Ok(offer)
    }

    /// Cancels an active offer owned by `lender_actor`.
    ///
    /// # Errors
    ///
    /// Returns disabled/offer-not-found/ownership errors.
    pub fn cancel_interbank_offer(
        &mut self,
        lender_actor: &str,
        offer_id: &str,
        _now_ms: i64,
    ) -> Result<(), WorldError> {
        if !self.interbank_risk_config().enabled {
            return Err(WorldError::InterbankDisabled);
        }
        let Some(offer) = self.credit.interbank.offers.get_mut(offer_id) else {
            return Err(WorldError::InterbankOfferNotFound);
        };
        if offer.lender_actor != lender_actor {
            return Err(WorldError::InterbankRuleViolation(
                "offer does not belong to lender".to_string(),
            ));
        }
        offer.active = false;
        self.revision = self.revision.saturating_add(1);
        Ok(())
    }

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

    fn route_interbank_interest(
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

    fn accrue_interbank_loan_to(&mut self, loan_id: &str, at_ms: i64) {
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

    fn release_interbank_loan_collateral(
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

    fn close_interbank_loan(&mut self, loan_id: &str, status: &str, now_ms: i64) {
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

    #[allow(clippy::too_many_lines)]
    fn liquidate_interbank_loan(&mut self, loan_id: &str, now_ms: i64) {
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

    /// Deterministic interbank tick hook: accrues interest and triggers
    /// bounded liquidation on due/liquidation-LTV loans. Idempotent per tick.
    pub fn on_interbank_tick(&mut self, tick_end_ms: i64) {
        if !self.interbank_risk_config().enabled {
            return;
        }
        let tick_ms = self.rules.tick_ms.max(1);
        let tick_index = u64::try_from(tick_end_ms.div_euclid(tick_ms)).unwrap_or(0);
        if self.credit.interbank.last_tick_index == Some(tick_index) {
            return;
        }
        self.credit.interbank.last_tick_index = Some(tick_index);
        let liquidation_ltv =
            i64::try_from(self.rules.credit.interbank.liquidation_ltv_bps).unwrap_or(8_000);
        let mut ids: Vec<String> = self
            .credit
            .interbank
            .loans
            .values()
            .filter(|loan| loan.is_active())
            .map(|loan| loan.id.clone())
            .collect();
        ids.sort();
        for loan_id in ids {
            let at = tick_end_ms.max(self.world_time_ms);
            self.accrue_interbank_loan_to(&loan_id, at);
            let Some(loan) = self.credit.interbank.loans.get(&loan_id).cloned() else {
                continue;
            };
            if !loan.is_active() {
                continue;
            }
            let has_collateral =
                !loan.collateral_instances.is_empty() || !loan.collateral_stacks.is_empty();
            let (collateral_value, _) = self.interbank_loan_collateral_value(&loan);
            let ltv_breached = has_collateral
                && collateral_value > 0
                && loan.debt_cents() > 0
                && Self::credit_ltv_bps(loan.debt_cents(), collateral_value) >= liquidation_ltv;
            let due = loan.due_at_ms <= at;
            if due || ltv_breached {
                // Unsecured credit lines have no LTV trigger and run to
                // maturity; secured loans liquidate on collateral LTV breach.
                self.liquidate_interbank_loan(&loan_id, at);
            }
        }
    }

    /// Settles an actor's interbank obligations before retirement/bankruptcy:
    /// cancels active offers and liquidates active loans where the actor is
    /// borrower or lender, preserving conservation and supply ownership.
    /// Safe to call from T29 lifecycle hooks; no-op while disabled.
    pub fn settle_interbank_for_actor(&mut self, actor_id: &str, now_ms: i64) {
        if !self.interbank_risk_config().enabled {
            return;
        }
        for offer in self.credit.interbank.offers.values_mut() {
            if offer.lender_actor == actor_id {
                offer.active = false;
            }
        }
        let mut loan_ids: Vec<String> = self
            .credit
            .interbank
            .loans
            .values()
            .filter(|loan| {
                loan.is_active()
                    && (loan.borrower_actor == actor_id || loan.lender_actor == actor_id)
            })
            .map(|loan| loan.id.clone())
            .collect();
        loan_ids.sort();
        for loan_id in loan_ids {
            self.liquidate_interbank_loan(&loan_id, now_ms);
        }
    }

    /// Deterministic agent strategy hook: creates (or returns existing)
    /// lending offer from an agent's live equity/cash. Independent of T29/T30
    /// scheduler; callers may invoke directly.
    ///
    /// # Errors
    ///
    /// Returns [`WorldError::InterbankDisabled`] when disabled.
    pub fn interbank_agent_offer(
        &mut self,
        lender_actor: &str,
        now_ms: i64,
    ) -> Result<Option<InterbankOffer>, WorldError> {
        let cfg = self.interbank_risk_config().clone();
        if !cfg.enabled {
            return Err(WorldError::InterbankDisabled);
        }
        if !cfg.agent_hooks_enabled || actor_is_eligible(self, lender_actor).is_err() {
            return Ok(None);
        }
        if let Some(existing) = self
            .credit
            .interbank
            .offers
            .values()
            .filter(|offer| {
                offer.active && offer.lender_actor == lender_actor && offer.remaining_cents > 0
            })
            .min_by(|a, b| a.id.cmp(&b.id))
            .cloned()
        {
            return Ok(Some(existing));
        }
        let available = self.venue_balance(lender_actor, Wallet::Vault).max(0);
        let net_worth = self
            .agent_financials(lender_actor)
            .map_or(available, |fin| fin.net_worth_cents.max(0));
        let risk_share = mul_div_sat(net_worth.max(1), 2_000, 10_000)
            .max(cfg.min_principal_cents)
            .min(cfg.max_principal_cents);
        let amount = available.min(risk_share).max(0);
        if amount < cfg.min_principal_cents {
            return Ok(None);
        }
        let span = cfg
            .max_daily_rate_bps
            .saturating_sub(cfg.min_daily_rate_bps);
        let base = cfg
            .min_daily_rate_bps
            .saturating_add(span / 4)
            .clamp(cfg.min_daily_rate_bps, cfg.max_daily_rate_bps);
        let tenor = cfg.max_tenor_days.clamp(1, 7);
        let offer = self.open_interbank_offer(
            lender_actor,
            &InterbankOfferRequest {
                amount_cents: amount,
                daily_rate_bps: base,
                tenor_days: tenor,
                max_ltv_bps: Some(cfg.max_ltv_bps),
            },
            now_ms,
        )?;
        Ok(Some(offer))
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

    fn prune_interbank_offers(&mut self) {
        while self.credit.interbank.offers.len() > MAX_INTERBANK_OFFERS {
            let victim = self
                .credit
                .interbank
                .offers
                .iter()
                .filter(|(_, offer)| !offer.active)
                .min_by(|a, b| {
                    a.1.created_at_ms
                        .cmp(&b.1.created_at_ms)
                        .then_with(|| a.0.cmp(b.0))
                })
                .map(|(id, _)| id.clone())
                .or_else(|| self.credit.interbank.offers.keys().next().cloned());
            let Some(id) = victim else {
                break;
            };
            self.credit.interbank.offers.remove(&id);
        }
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
