//! Agent operating costs, payroll, dividends, minimal ownership shares and
//! tracked external-investor contributions/buybacks (Task T14).
//!
//! All flows are config-gated, integer cents/bps, deterministic and conserved:
//! internal payments use [`crate::economy::post_transfer_cross`] between
//! existing wallets, while external investor capital enters through
//! [`crate::economy::fund_external_contribution_with_ledger`] and leaves through
//! [`remit_to_external_with_ledger`]. The minimal share register lives here,
//! separate from T32 firm career/ownership metadata, so T32/T56 can adopt or
//! extend it without touching `BotFirm`.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use domain::Wallet;

use crate::economy::transfers::{post_transfer_cross, public_actor_label, transfer_notes};
use crate::economy::treasury::{
    EXTERNAL_SECTOR_ACTOR, ExternalFundingKind, fund_external_contribution_with_ledger,
    remit_to_external_with_ledger,
};
use crate::error::WorldError;
use crate::ledger::LedgerKind;
use crate::valuation::mul_div_sat;
use crate::vault::state::HOUSE_TREASURY_ACTOR;
use crate::world::World;

/// Public prefix for external investor identifiers (for example
/// `investor:alpha`). These are external counterparties, not internal wallets.
pub const EXTERNAL_INVESTOR_PREFIX: &str = "investor:";
/// Maximum distinct business-state actors retained (deterministic pruning).
const MAX_BUSINESS_ACTORS: usize = 4_096;
/// Maximum retained investors/shareholders per actor in nested maps.
const MAX_BUSINESS_INVESTORS_PER_ACTOR: usize = 64;

/// One ownership/dividend share of an agent in bps.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OwnershipShare {
    /// Internal holder actor id or external `investor:` id.
    pub holder_id: String,
    /// Share in bps (`1..=10000`); total shares per agent must be <=10000.
    pub share_bps: u64,
}

/// Persisted agent business/ownership/investor ledger state (Task T14).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct BusinessState {
    /// Minimal shareholder register keyed by agent actor id.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub ownership: BTreeMap<String, Vec<OwnershipShare>>,
    /// Cumulative external investor contributions per agent and investor.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub investor_contributions: BTreeMap<String, BTreeMap<String, i64>>,
    /// Cumulative external investor buybacks per agent and investor.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub investor_buybacks: BTreeMap<String, BTreeMap<String, i64>>,
    /// Cumulative dividends paid per agent and holder.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub dividend_payouts: BTreeMap<String, BTreeMap<String, i64>>,
    /// Cumulative operating costs paid per actor.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub operating_costs: BTreeMap<String, i64>,
    /// Cumulative payroll paid per actor.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub payroll_paid: BTreeMap<String, i64>,
    /// Cumulative dividends paid per agent.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub dividends_paid: BTreeMap<String, i64>,
    /// Last tick index processed by the operating-cost hook.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_operating_tick: Option<u64>,
    /// Last tick index processed by the payroll hook.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_payroll_tick: Option<u64>,
    /// Last tick index processed by the dividend hook.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_dividend_tick: Option<u64>,
}

impl BusinessState {
    /// Whether no business state is persisted.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.ownership.is_empty()
            && self.investor_contributions.is_empty()
            && self.investor_buybacks.is_empty()
            && self.dividend_payouts.is_empty()
            && self.operating_costs.is_empty()
            && self.payroll_paid.is_empty()
            && self.dividends_paid.is_empty()
            && self.last_operating_tick.is_none()
            && self.last_payroll_tick.is_none()
            && self.last_dividend_tick.is_none()
    }

    /// Cumulative operating costs for one actor.
    #[must_use]
    pub fn operating_cost_cents(&self, actor_id: &str) -> i64 {
        self.operating_costs.get(actor_id).copied().unwrap_or(0)
    }

    /// Cumulative payroll for one actor.
    #[must_use]
    pub fn payroll_cents(&self, actor_id: &str) -> i64 {
        self.payroll_paid.get(actor_id).copied().unwrap_or(0)
    }

    /// Cumulative dividends for one actor.
    #[must_use]
    pub fn dividend_cents(&self, actor_id: &str) -> i64 {
        self.dividends_paid.get(actor_id).copied().unwrap_or(0)
    }

    /// Cumulative external investor contributions for one actor.
    #[must_use]
    pub fn investor_contribution_cents(&self, actor_id: &str) -> i64 {
        self.investor_contributions
            .get(actor_id)
            .map_or(0, |investors| {
                investors.values().copied().fold(0i64, i64::saturating_add)
            })
    }

    /// Cumulative external investor buybacks for one actor.
    #[must_use]
    pub fn investor_buyback_cents(&self, actor_id: &str) -> i64 {
        self.investor_buybacks.get(actor_id).map_or(0, |investors| {
            investors.values().copied().fold(0i64, i64::saturating_add)
        })
    }

    fn prune_actor_map<K: Ord + Clone, V>(map: &mut BTreeMap<K, V>) {
        while map.len() > MAX_BUSINESS_ACTORS {
            let Some(key) = map.keys().next().cloned() else {
                break;
            };
            map.remove(&key);
        }
    }

    fn prune_nested_map(map: &mut BTreeMap<String, BTreeMap<String, i64>>) {
        Self::prune_actor_map(map);
        for inner in map.values_mut() {
            while inner.len() > MAX_BUSINESS_INVESTORS_PER_ACTOR {
                let Some(key) = inner.keys().next().cloned() else {
                    break;
                };
                inner.remove(&key);
            }
        }
    }

    fn prune_bounded(&mut self) {
        Self::prune_actor_map(&mut self.ownership);
        Self::prune_nested_map(&mut self.investor_contributions);
        Self::prune_nested_map(&mut self.investor_buybacks);
        Self::prune_nested_map(&mut self.dividend_payouts);
        Self::prune_actor_map(&mut self.operating_costs);
        Self::prune_actor_map(&mut self.payroll_paid);
        Self::prune_actor_map(&mut self.dividends_paid);
    }
}

fn total_cash(world: &World, actor_id: &str) -> i64 {
    world
        .venue_balance(actor_id, Wallet::Vault)
        .saturating_add(world.venue_balance(actor_id, Wallet::Market))
        .max(0)
}

fn actor_exists(world: &World, actor_id: &str) -> bool {
    world.profile(actor_id).is_some()
        || world.venue_accounts.accounts.contains_key(actor_id)
        || world.is_registered_bot_actor(actor_id)
        || matches!(
            actor_id,
            HOUSE_TREASURY_ACTOR
                | crate::vault::state::HOUSE_RETAIL_ACTOR
                | crate::vault::state::HOUSE_TRADE_DESK_ACTOR
        )
}

fn is_external_holder(holder_id: &str) -> bool {
    holder_id == EXTERNAL_SECTOR_ACTOR || holder_id.starts_with(EXTERNAL_INVESTOR_PREFIX)
}

fn validate_investor_id(investor_id: &str) -> Result<(), WorldError> {
    let trimmed = investor_id.trim();
    if trimmed.is_empty() || trimmed.len() > 80 || !trimmed.is_ascii() {
        return Err(WorldError::BusinessRuleViolation(
            "investor id must be 1..=80 ASCII characters".to_string(),
        ));
    }
    Ok(())
}

fn adjust_actor_external_inflow(world: &mut World, actor_id: &str, delta: i64) {
    if let Some(profile) = world.profile_mut(actor_id) {
        profile.external_inflow_cents = profile.external_inflow_cents.saturating_add(delta);
    }
    world.adjust_bot_external_inflow(actor_id, delta);
}

/// Internal transfer from an actor's available cash (Vault first, then
/// Market) into an existing recipient account's Vault Balance.
#[allow(clippy::too_many_arguments, clippy::needless_pass_by_value)]
fn transfer_actor_cash(
    world: &mut World,
    from: &str,
    to: &str,
    amount_cents: i64,
    kind: LedgerKind,
    reference: Option<String>,
    note: &str,
    now_ms: i64,
) -> Result<i64, WorldError> {
    if amount_cents <= 0 {
        return Ok(0);
    }
    let available = total_cash(world, from);
    if available < amount_cents {
        return Err(WorldError::InsufficientFunds {
            required_cents: amount_cents,
            available_cents: available,
        });
    }
    let mut remaining = amount_cents;
    for wallet in [Wallet::Vault, Wallet::Market] {
        if remaining <= 0 {
            break;
        }
        let balance = world.venue_balance(from, wallet).max(0);
        let take = remaining.min(balance);
        if take <= 0 {
            continue;
        }
        post_transfer_cross(
            world,
            from,
            wallet,
            to,
            Wallet::Vault,
            take,
            kind,
            reference.clone(),
            note,
            now_ms,
        )?;
        remaining -= take;
    }
    if remaining > 0 {
        return Err(WorldError::InsufficientFunds {
            required_cents: amount_cents,
            available_cents: available,
        });
    }
    Ok(amount_cents)
}

/// Remits cash out of an actor's available wallets to the external sector
/// with an explicit ledger kind, preserving money-supply conservation.
#[allow(clippy::too_many_arguments, clippy::needless_pass_by_value)]
fn remit_actor_cash(
    world: &mut World,
    from: &str,
    amount_cents: i64,
    kind: LedgerKind,
    reference: Option<String>,
    note: &str,
    holder_label: &str,
    now_ms: i64,
) -> Result<i64, WorldError> {
    if amount_cents <= 0 {
        return Ok(0);
    }
    let available = total_cash(world, from);
    if available < amount_cents {
        return Err(WorldError::InsufficientFunds {
            required_cents: amount_cents,
            available_cents: available,
        });
    }
    let mut remaining = amount_cents;
    for wallet in [Wallet::Vault, Wallet::Market] {
        if remaining <= 0 {
            break;
        }
        let balance = world.venue_balance(from, wallet).max(0);
        let take = remaining.min(balance);
        if take <= 0 {
            continue;
        }
        let (payer_note, _) = transfer_notes(world, from, EXTERNAL_SECTOR_ACTOR, take, note);
        remit_to_external_with_ledger(
            world,
            from,
            wallet,
            take,
            kind,
            reference.clone(),
            &payer_note,
            now_ms,
        )?;
        if world.profile(from).is_some() {
            world.set_latest_ledger_counterparty(from, holder_label);
        }
        remaining -= take;
    }
    if remaining > 0 {
        return Err(WorldError::InsufficientFunds {
            required_cents: amount_cents,
            available_cents: available,
        });
    }
    Ok(amount_cents)
}

impl World {
    /// Sets or replaces an agent's minimal dividend/ownership share register.
    ///
    /// # Errors
    ///
    /// Returns [`WorldError::BusinessDisabled`] when disabled or a structured
    /// validation error without mutating state.
    pub fn set_agent_ownership(
        &mut self,
        agent_actor: &str,
        shares: &[OwnershipShare],
        _now_ms: i64,
    ) -> Result<(), WorldError> {
        if !self.rules.simulation.agent_business.enabled {
            return Err(WorldError::BusinessDisabled);
        }
        if !actor_exists(self, agent_actor) || is_external_holder(agent_actor) {
            return Err(WorldError::ProfileNotFound);
        }
        let cfg = &self.rules.simulation.agent_business;
        if shares.is_empty()
            || shares.len() > usize::try_from(cfg.max_shareholders_per_agent).unwrap_or(0)
        {
            return Err(WorldError::BusinessRuleViolation(format!(
                "ownership must contain 1..={} distinct shareholders",
                cfg.max_shareholders_per_agent
            )));
        }
        let mut seen = std::collections::BTreeSet::new();
        let mut total_bps = 0u64;
        for share in shares {
            let holder = share.holder_id.trim();
            if holder.is_empty() || !seen.insert(holder.to_string()) {
                return Err(WorldError::BusinessRuleViolation(
                    "shareholder ids must be non-empty and unique".to_string(),
                ));
            }
            if share.share_bps == 0 || share.share_bps > 10_000 {
                return Err(WorldError::BusinessRuleViolation(
                    "share_bps must be within 1..=10000".to_string(),
                ));
            }
            total_bps = total_bps.saturating_add(share.share_bps);
            if total_bps > 10_000 {
                return Err(WorldError::BusinessRuleViolation(
                    "total ownership shares must not exceed 10000 bps".to_string(),
                ));
            }
            if !is_external_holder(holder) && !actor_exists(self, holder) {
                return Err(WorldError::ProfileNotFound);
            }
        }
        let mut normalized: Vec<OwnershipShare> = shares
            .iter()
            .map(|share| OwnershipShare {
                holder_id: share.holder_id.trim().to_string(),
                share_bps: share.share_bps,
            })
            .collect();
        normalized.sort_by(|a, b| a.holder_id.cmp(&b.holder_id));
        self.economy
            .business
            .ownership
            .insert(agent_actor.to_string(), normalized);
        self.economy.business.prune_bounded();
        self.revision = self.revision.saturating_add(1);
        Ok(())
    }

    /// Assesses and pays one bounded operating cost assessment for an actor.
    /// Returns the amount actually charged (capped by config and available
    /// cash, never negative).
    ///
    /// # Errors
    ///
    /// Returns [`WorldError::BusinessDisabled`] when disabled.
    pub fn charge_agent_operating_cost(
        &mut self,
        actor_id: &str,
        now_ms: i64,
    ) -> Result<i64, WorldError> {
        if !self.rules.simulation.agent_business.enabled {
            return Err(WorldError::BusinessDisabled);
        }
        if !actor_exists(self, actor_id) || is_external_holder(actor_id) {
            return Err(WorldError::ProfileNotFound);
        }
        let cfg = self.rules.simulation.agent_business.clone();
        let net_worth = self
            .agent_financials(actor_id)
            .map_or(0, |fin| fin.net_worth_cents.max(0));
        let bps_cost = mul_div_sat(
            net_worth.max(0),
            i64::try_from(cfg.operating_cost_bps).unwrap_or(i64::MAX),
            10_000,
        );
        let gross = cfg.operating_cost_flat_cents.saturating_add(bps_cost);
        let cap = cfg.max_operating_cost_per_period_cents.max(0);
        let due = gross.max(0).min(cap);
        let charged = due.min(total_cash(self, actor_id)).max(0);
        if charged <= 0 {
            return Ok(0);
        }
        transfer_actor_cash(
            self,
            actor_id,
            HOUSE_TREASURY_ACTOR,
            charged,
            LedgerKind::OperatingCost,
            Some(format!("operating_cost:{actor_id}")),
            "Operating cost",
            now_ms,
        )?;
        let entry = self
            .economy
            .business
            .operating_costs
            .entry(actor_id.to_string())
            .or_insert(0);
        *entry = entry.saturating_add(charged);
        self.economy.business.prune_bounded();
        self.refresh_agent_accounting_if_bot(actor_id);
        self.revision = self.revision.saturating_add(1);
        Ok(charged)
    }

    /// Pays explicit payroll from an actor to an existing account or the
    /// external sector, bounded by `max_payroll_per_period_cents`.
    ///
    /// # Errors
    ///
    /// Returns disabled, cap, recipient or insufficient-funds errors without
    /// mutating state on validation failure.
    pub fn pay_agent_payroll(
        &mut self,
        actor_id: &str,
        payee_actor: &str,
        amount_cents: i64,
        now_ms: i64,
    ) -> Result<i64, WorldError> {
        if !self.rules.simulation.agent_business.enabled {
            return Err(WorldError::BusinessDisabled);
        }
        let cfg = &self.rules.simulation.agent_business;
        if amount_cents <= 0 || amount_cents > cfg.max_payroll_per_period_cents {
            return Err(WorldError::BusinessRuleViolation(format!(
                "payroll must be within 1..={} cents",
                cfg.max_payroll_per_period_cents
            )));
        }
        if actor_id == payee_actor || !actor_exists(self, actor_id) || is_external_holder(actor_id)
        {
            return Err(WorldError::BusinessRuleViolation(
                "invalid payroll payer/recipient".to_string(),
            ));
        }
        let external = is_external_holder(payee_actor);
        if !external && !actor_exists(self, payee_actor) {
            return Err(WorldError::ProfileNotFound);
        }
        if total_cash(self, actor_id) < amount_cents {
            return Err(WorldError::InsufficientFunds {
                required_cents: amount_cents,
                available_cents: total_cash(self, actor_id),
            });
        }
        let reference = Some(format!("payroll:{actor_id}"));
        if external {
            let label = public_actor_label(self, payee_actor);
            remit_actor_cash(
                self,
                actor_id,
                amount_cents,
                LedgerKind::Payroll,
                reference,
                "Payroll",
                &label,
                now_ms,
            )?;
        } else {
            transfer_actor_cash(
                self,
                actor_id,
                payee_actor,
                amount_cents,
                LedgerKind::Payroll,
                reference,
                "Payroll",
                now_ms,
            )?;
        }
        let entry = self
            .economy
            .business
            .payroll_paid
            .entry(actor_id.to_string())
            .or_insert(0);
        *entry = entry.saturating_add(amount_cents);
        self.economy.business.prune_bounded();
        self.refresh_agent_accounting_if_bot(actor_id);
        if !external {
            self.refresh_agent_accounting_if_bot(payee_actor);
        }
        self.revision = self.revision.saturating_add(1);
        Ok(amount_cents)
    }

    /// Pays a bounded dividend from an agent to its registered shareholders
    /// (internal accounts or external `investor:` holders). Returns total
    /// distributed cents.
    ///
    /// # Errors
    ///
    /// Returns disabled, cap, ownership, recipient or insufficient-funds
    /// errors without mutating state on validation failure.
    #[allow(clippy::too_many_lines)]
    pub fn pay_agent_dividend(
        &mut self,
        agent_actor: &str,
        amount_cents: i64,
        now_ms: i64,
    ) -> Result<i64, WorldError> {
        if !self.rules.simulation.agent_business.enabled {
            return Err(WorldError::BusinessDisabled);
        }
        let cfg = &self.rules.simulation.agent_business;
        if amount_cents <= 0 || amount_cents > cfg.max_dividend_per_period_cents {
            return Err(WorldError::BusinessRuleViolation(format!(
                "dividend must be within 1..={} cents",
                cfg.max_dividend_per_period_cents
            )));
        }
        if !actor_exists(self, agent_actor) || is_external_holder(agent_actor) {
            return Err(WorldError::ProfileNotFound);
        }
        let shares = self
            .economy
            .business
            .ownership
            .get(agent_actor)
            .cloned()
            .unwrap_or_default();
        if shares.is_empty() {
            return Err(WorldError::BusinessRuleViolation(
                "agent has no ownership shares configured".to_string(),
            ));
        }
        let mut payouts: Vec<(String, i64, bool)> = Vec::with_capacity(shares.len());
        let mut total = 0i64;
        for share in &shares {
            // Self-held shares are retained automatically; never create fake
            // self-transfer ledger rows.
            if share.holder_id == agent_actor {
                continue;
            }
            let payout = mul_div_sat(
                amount_cents,
                i64::try_from(share.share_bps).unwrap_or(10_000),
                10_000,
            )
            .max(0);
            if payout <= 0 {
                continue;
            }
            let external = is_external_holder(&share.holder_id);
            if !external && !actor_exists(self, &share.holder_id) {
                return Err(WorldError::ProfileNotFound);
            }
            total = total.saturating_add(payout);
            payouts.push((share.holder_id.clone(), payout, external));
        }
        if total > total_cash(self, agent_actor) {
            return Err(WorldError::InsufficientFunds {
                required_cents: total,
                available_cents: total_cash(self, agent_actor),
            });
        }
        let reference = Some(format!("dividend:{agent_actor}"));
        for (holder, payout, external) in &payouts {
            if *external {
                let label = if *holder == EXTERNAL_SECTOR_ACTOR {
                    "External sector".to_string()
                } else {
                    "External investor".to_string()
                };
                remit_actor_cash(
                    self,
                    agent_actor,
                    *payout,
                    LedgerKind::Dividend,
                    reference.clone(),
                    "Dividend",
                    &label,
                    now_ms,
                )?;
            } else {
                transfer_actor_cash(
                    self,
                    agent_actor,
                    holder,
                    *payout,
                    LedgerKind::Dividend,
                    reference.clone(),
                    "Dividend",
                    now_ms,
                )?;
            }
        }
        let total = total.max(0);
        if total > 0 {
            let paid = self
                .economy
                .business
                .dividends_paid
                .entry(agent_actor.to_string())
                .or_insert(0);
            *paid = paid.saturating_add(total);
            let per_holder = self
                .economy
                .business
                .dividend_payouts
                .entry(agent_actor.to_string())
                .or_default();
            for (holder, payout, _) in &payouts {
                let entry = per_holder.entry(holder.clone()).or_insert(0);
                *entry = entry.saturating_add(*payout);
            }
            self.economy.business.prune_bounded();
            self.refresh_agent_accounting_if_bot(agent_actor);
            for (holder, _, external) in &payouts {
                if !*external {
                    self.refresh_agent_accounting_if_bot(holder);
                }
            }
            self.revision = self.revision.saturating_add(1);
        }
        Ok(total)
    }

    /// Credits an agent from an external investor with tracked capital
    /// accounting and ledger kind [`LedgerKind::InvestorContribution`].
    ///
    /// # Errors
    ///
    /// Returns disabled, cap, investor, wallet or missing-account errors.
    pub fn external_investor_contribute(
        &mut self,
        investor_id: &str,
        agent_actor: &str,
        wallet: Wallet,
        amount_cents: i64,
        now_ms: i64,
    ) -> Result<(), WorldError> {
        if !self.rules.simulation.agent_business.enabled {
            return Err(WorldError::BusinessDisabled);
        }
        validate_investor_id(investor_id)?;
        if amount_cents <= 0
            || amount_cents
                > self
                    .rules
                    .simulation
                    .agent_business
                    .investor_contribution_max_cents
        {
            return Err(WorldError::BusinessRuleViolation(format!(
                "investor contribution must be within 1..={} cents",
                self.rules
                    .simulation
                    .agent_business
                    .investor_contribution_max_cents
            )));
        }
        if !actor_exists(self, agent_actor) || is_external_holder(agent_actor) {
            return Err(WorldError::ProfileNotFound);
        }
        let reference = Some(format!("investor_contribution:{agent_actor}"));
        let ledger_id = fund_external_contribution_with_ledger(
            self,
            agent_actor,
            wallet,
            amount_cents,
            ExternalFundingKind::InvestorContribution,
            LedgerKind::InvestorContribution,
            reference,
            "External investor contribution",
            now_ms,
        )?;
        if world_profile_is(self, agent_actor) {
            self.set_latest_ledger_counterparty(agent_actor, "External investor");
        }
        let _ = ledger_id;
        let entry = self
            .economy
            .business
            .investor_contributions
            .entry(agent_actor.to_string())
            .or_default()
            .entry(investor_id.trim().to_string())
            .or_insert(0);
        *entry = entry.saturating_add(amount_cents);
        self.economy.business.prune_bounded();
        self.refresh_agent_accounting_if_bot(agent_actor);
        self.revision = self.revision.saturating_add(1);
        Ok(())
    }

    /// Returns contributed capital from an agent to an external investor,
    /// bounded by remaining investor capital, cap and available wallet cash.
    ///
    /// # Errors
    ///
    /// Returns disabled, cap, investor-capital, missing-account or
    /// insufficient-funds errors without mutating state on validation failure.
    pub fn external_investor_buyback(
        &mut self,
        investor_id: &str,
        agent_actor: &str,
        wallet: Wallet,
        amount_cents: i64,
        now_ms: i64,
    ) -> Result<(), WorldError> {
        if !self.rules.simulation.agent_business.enabled {
            return Err(WorldError::BusinessDisabled);
        }
        validate_investor_id(investor_id)?;
        let max_buyback = self
            .rules
            .simulation
            .agent_business
            .investor_buyback_max_cents;
        if amount_cents <= 0 || amount_cents > max_buyback {
            return Err(WorldError::BusinessRuleViolation(format!(
                "investor buyback must be within 1..={max_buyback} cents"
            )));
        }
        if !actor_exists(self, agent_actor) || is_external_holder(agent_actor) {
            return Err(WorldError::ProfileNotFound);
        }
        let investor_key = investor_id.trim().to_string();
        let contributed = self
            .economy
            .business
            .investor_contributions
            .get(agent_actor)
            .and_then(|investors| investors.get(&investor_key))
            .copied()
            .unwrap_or(0);
        let bought_back = self
            .economy
            .business
            .investor_buybacks
            .get(agent_actor)
            .and_then(|investors| investors.get(&investor_key))
            .copied()
            .unwrap_or(0);
        let remaining_capital = contributed.saturating_sub(bought_back).max(0);
        if amount_cents > remaining_capital {
            return Err(WorldError::BusinessRuleViolation(format!(
                "buyback exceeds remaining investor capital ({remaining_capital} cents)"
            )));
        }
        let available = self.venue_balance(agent_actor, wallet).max(0);
        if available < amount_cents {
            return Err(WorldError::InsufficientFunds {
                required_cents: amount_cents,
                available_cents: available,
            });
        }
        let reference = Some(format!("investor_buyback:{agent_actor}"));
        let (note, _) = transfer_notes(
            self,
            agent_actor,
            EXTERNAL_SECTOR_ACTOR,
            amount_cents,
            "Investor buyback",
        );
        remit_to_external_with_ledger(
            self,
            agent_actor,
            wallet,
            amount_cents,
            LedgerKind::InvestorBuyback,
            reference,
            &note,
            now_ms,
        )?;
        if self.profile(agent_actor).is_some() {
            self.set_latest_ledger_counterparty(agent_actor, "External investor");
        }
        adjust_actor_external_inflow(self, agent_actor, -amount_cents);
        self.economy.investor_buybacks_cents = self
            .economy
            .investor_buybacks_cents
            .saturating_add(amount_cents);
        let entry = self
            .economy
            .business
            .investor_buybacks
            .entry(agent_actor.to_string())
            .or_default()
            .entry(investor_key)
            .or_insert(0);
        *entry = entry.saturating_add(amount_cents);
        self.economy.business.prune_bounded();
        self.refresh_agent_accounting_if_bot(agent_actor);
        self.revision = self.revision.saturating_add(1);
        Ok(())
    }

    /// Deterministic scheduled business hook (operating costs, payroll and
    /// dividends) honoring configured tick intervals and idempotent per tick.
    /// Scheduled dividends distribute `dividend_payout_bps` of the current
    /// positive realized `PnL` at each interval (a fraction of remaining
    /// cumulative `PnL`, since prior dividends reduce net worth/`PnL`). Called from
    /// bot maintenance and safe to call independently from the scheduler
    /// (T29/T30/T43).
    #[allow(clippy::too_many_lines)]
    pub fn on_agent_business_tick(&mut self, tick_end_ms: i64) {
        if !self.rules.simulation.agent_business.enabled {
            return;
        }
        let tick_ms = self.rules.tick_ms.max(1);
        let tick_index = u64::try_from(tick_end_ms.div_euclid(tick_ms)).unwrap_or(0);
        if tick_index == 0 {
            return;
        }
        let cfg = self.rules.simulation.agent_business.clone();
        let operating_due = cfg.operating_cost_interval_ticks > 0
            && tick_index.is_multiple_of(cfg.operating_cost_interval_ticks)
            && self.economy.business.last_operating_tick != Some(tick_index);
        let payroll_due = cfg.payroll_cents_per_period > 0
            && cfg.payroll_interval_ticks > 0
            && tick_index.is_multiple_of(cfg.payroll_interval_ticks)
            && self.economy.business.last_payroll_tick != Some(tick_index);
        let dividend_due = cfg.dividend_interval_ticks > 0
            && tick_index.is_multiple_of(cfg.dividend_interval_ticks)
            && self.economy.business.last_dividend_tick != Some(tick_index);
        if !(operating_due || payroll_due || dividend_due) {
            return;
        }
        let mut actors: Vec<String> = self
            .bots
            .bots
            .values()
            .filter(|bot| bot.is_active())
            .map(|bot| bot.actor_id.clone())
            .collect();
        actors.sort();
        actors.dedup();
        if operating_due {
            self.economy.business.last_operating_tick = Some(tick_index);
            for actor in &actors {
                let _ = self.charge_agent_operating_cost(actor, tick_end_ms);
            }
        }
        if payroll_due {
            self.economy.business.last_payroll_tick = Some(tick_index);
            let due = cfg
                .payroll_cents_per_period
                .min(cfg.max_payroll_per_period_cents)
                .max(0);
            for actor in &actors {
                let amount = due.min(total_cash(self, actor));
                if amount > 0 {
                    let _ =
                        self.pay_agent_payroll(actor, HOUSE_TREASURY_ACTOR, amount, tick_end_ms);
                }
            }
        }
        if dividend_due {
            self.economy.business.last_dividend_tick = Some(tick_index);
            for actor in &actors {
                if self
                    .economy
                    .business
                    .ownership
                    .get(actor)
                    .is_none_or(Vec::is_empty)
                {
                    continue;
                }
                let Some(fin) = self.agent_financials(actor) else {
                    continue;
                };
                let profit = fin.realized_pnl_cents.max(0);
                if profit <= 0 {
                    continue;
                }
                let share_bps = i64::try_from(cfg.dividend_payout_bps).unwrap_or(0);
                let raw = mul_div_sat(profit, share_bps, 10_000)
                    .min(cfg.max_dividend_per_period_cents)
                    .max(0);
                let amount = raw.min(total_cash(self, actor));
                if amount > 0 {
                    let _ = self.pay_agent_dividend(actor, amount, tick_end_ms);
                }
            }
        }
    }
}

fn world_profile_is(world: &World, actor_id: &str) -> bool {
    world.profile(actor_id).is_some()
}
