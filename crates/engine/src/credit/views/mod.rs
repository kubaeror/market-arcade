//! Credit views, LTV/collateral valuation helpers, interest accrual math and
//! preview functions.

use domain::Wallet;
use serde::{Deserialize, Serialize};

use super::state::{
    CreditAccount, CreditBorrowPreview, CreditBorrowRequest, CreditCollateralRequest,
    CreditCollateralResult, CreditHistoryEntry, CreditLoan, CreditRepayPreview, CreditRepayRequest,
};
use crate::error::WorldError;
use crate::valuation::mul_div_sat;
use crate::world::World;

/// Credit rates / utilization view.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CreditRatesView {
    pub difficulty: String,
    pub base_daily_rate_bps: i64,
    pub effective_daily_rate_bps: i64,
    pub utilization_bps: i64,
    pub utilization_tighten_threshold_bps: i64,
    pub max_ltv_bps: i64,
    pub effective_max_ltv_bps: i64,
    pub margin_call_ltv_bps: i64,
    pub liquidation_ltv_bps: i64,
    pub grace_period_ms: i64,
    pub origination_fee_bps: i64,
    pub liquidation_discount_bps: i64,
    pub house_credit_budget_cents: i64,
    pub house_outstanding_cents: i64,
    pub house_available_cents: i64,
}

/// One collateral line view.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CreditCollateralItemView {
    pub kind: String,
    pub id: String,
    pub sku: String,
    pub qty: u64,
    pub market_value_cents: i64,
    pub haircut_bps: i64,
    pub collateral_value_cents: i64,
}

/// Loan view with live LTV and grace timer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CreditLoanView {
    pub id: String,
    pub principal_cents: i64,
    pub accrued_interest_cents: i64,
    pub debt_cents: i64,
    pub opened_at_ms: i64,
    pub daily_rate_bps: i64,
    pub origination_fee_cents: i64,
    pub ltv_bps: i64,
    pub margin_called_at_ms: Option<i64>,
    pub margin_deadline_ms: Option<i64>,
    pub grace_active: bool,
    pub margin_call_ltv_bps: i64,
    pub liquidation_ltv_bps: i64,
}

/// Complete credit summary for one actor.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CreditSummaryView {
    pub actor_id: String,
    pub loan: Option<CreditLoanView>,
    pub collateral: Vec<CreditCollateralItemView>,
    pub collateral_value_cents: i64,
    pub collateral_market_value_cents: i64,
    pub ltv_bps: i64,
    pub credit_limit_cents: i64,
    pub available_credit_cents: i64,
    pub balance_vault_cents: i64,
    pub rates: CreditRatesView,
}

impl World {
    /// Difficulty key used for credit rate pricing (profiles use their own,
    /// bots/other actors use standard).
    pub(crate) fn credit_difficulty(&self, actor_id: &str) -> String {
        self.profile(actor_id).map_or_else(
            || "standard".to_string(),
            |p| p.difficulty.as_str().to_string(),
        )
    }

    /// House credit budget initialized from config on first use.
    pub(crate) fn credit_ensure_house_budget(&mut self) {
        if self.credit.house_credit_budget_cents <= 0 {
            self.credit.house_credit_budget_cents =
                self.rules.credit.house_credit_budget_cents.max(0);
        }
    }

    #[must_use]
    pub fn credit_house_available_cents(&self) -> i64 {
        let budget = if self.credit.house_credit_budget_cents > 0 {
            self.credit.house_credit_budget_cents
        } else {
            self.rules.credit.house_credit_budget_cents
        };
        budget
            .saturating_sub(self.credit.house_credit_outstanding_cents)
            .max(0)
    }

    #[must_use]
    pub fn credit_utilization_bps(&self) -> i64 {
        let budget = if self.credit.house_credit_budget_cents > 0 {
            self.credit.house_credit_budget_cents
        } else {
            self.rules.credit.house_credit_budget_cents
        };
        if budget <= 0 {
            return 10_000;
        }
        mul_div_sat(
            self.credit.house_credit_outstanding_cents.max(0),
            10_000,
            budget,
        )
        .clamp(0, 100_000)
    }

    /// Dynamic credit hooks: effective max LTV, rate and utilization.
    #[must_use]
    pub fn credit_effective_params(&self, actor_id: &str) -> (i64, i64, i64) {
        let config = &self.rules.credit;
        let utilization = self.credit_utilization_bps();
        let threshold = i64::try_from(config.utilization_tighten_threshold_bps).unwrap_or(7_000);
        let tightened = utilization >= threshold;
        let base_ltv = i64::try_from(config.max_ltv_bps).unwrap_or(5_000).max(0);
        let max_ltv = if tightened {
            (base_ltv - 500).max(1_000)
        } else {
            base_ltv
        };
        let base_rate = config
            .daily_rate_bps(&self.credit_difficulty(actor_id))
            .max(0);
        let rate = if tightened {
            mul_div_sat(base_rate, 12_500, 10_000).max(1)
        } else {
            base_rate
        };
        (max_ltv, rate, utilization)
    }

    #[must_use]
    pub fn credit_rates_view(&self, actor_id: &str) -> CreditRatesView {
        let config = &self.rules.credit;
        let (max_ltv, rate, utilization) = self.credit_effective_params(actor_id);
        let difficulty = self.credit_difficulty(actor_id);
        CreditRatesView {
            base_daily_rate_bps: config.daily_rate_bps(&difficulty),
            effective_daily_rate_bps: rate,
            difficulty,
            utilization_bps: utilization,
            utilization_tighten_threshold_bps: i64::try_from(
                config.utilization_tighten_threshold_bps,
            )
            .unwrap_or(7_000),
            max_ltv_bps: i64::try_from(config.max_ltv_bps).unwrap_or(5_000),
            effective_max_ltv_bps: max_ltv,
            margin_call_ltv_bps: i64::try_from(config.margin_call_ltv_bps).unwrap_or(6_500),
            liquidation_ltv_bps: i64::try_from(config.liquidation_ltv_bps).unwrap_or(8_000),
            grace_period_ms: i64::try_from(config.grace_period_ms).unwrap_or(21_600_000),
            origination_fee_bps: i64::try_from(config.origination_fee_bps).unwrap_or(100),
            liquidation_discount_bps: i64::try_from(config.liquidation_discount_bps)
                .unwrap_or(1_500),
            house_credit_budget_cents: if self.credit.house_credit_budget_cents > 0 {
                self.credit.house_credit_budget_cents
            } else {
                config.house_credit_budget_cents
            },
            house_outstanding_cents: self.credit.house_credit_outstanding_cents,
            house_available_cents: self.credit_house_available_cents(),
        }
    }

    /// Guarded market value for a pledged/offered unique instance. Promo
    /// purchase collateral is capped at the same permanent cost-basis guard
    /// used by liquidation so origination/LTV cannot exceed liquidation
    /// recovery.
    #[must_use]
    pub(crate) fn credit_guarded_instance_market_value(
        &self,
        instance: &crate::inventory::ItemInstance,
    ) -> i64 {
        let value = crate::vault::pricing::instance_cashout_value_cents(self, instance).max(1);
        if instance.promo_purchase {
            value.min(self.promo_purchase_guard_cap(instance.cost_basis_cents))
        } else {
            value
        }
    }

    /// Guarded market value for `take` units from one owned/collateral stack.
    /// Promo-purchased stack lots are capped at their proportional permanent
    /// cost-basis guard; non-promo lots keep full stack unit value.
    #[must_use]
    pub(crate) fn credit_guarded_stack_units_market_value(
        &self,
        stack: &crate::inventory::ItemStack,
        take: u64,
    ) -> i64 {
        if take == 0 || stack.qty == 0 {
            return 0;
        }
        let take = take.min(stack.qty);
        let unit = crate::vault::pricing::stack_unit_value_cents(self, &stack.sku).max(1);
        let value = unit.saturating_mul(i64::try_from(take).unwrap_or(i64::MAX));
        if stack.promo_purchase {
            let basis_take = mul_div_sat(
                stack.cost_basis_total_cents,
                i64::try_from(take).unwrap_or(i64::MAX),
                i64::try_from(stack.qty).unwrap_or(1),
            );
            value.min(self.promo_purchase_guard_cap(basis_take))
        } else {
            value
        }
    }

    /// Guarded market value for a planned sale of `qty` units of `sku` owned
    /// by `owner_id`, applying the permanent promo guard only to promo-
    /// purchased stack lots.
    #[must_use]
    pub(crate) fn credit_guarded_stack_line_market_value(
        &self,
        owner_id: &str,
        sku: &str,
        qty: u64,
    ) -> i64 {
        if qty == 0 {
            return 0;
        }
        let unit = crate::vault::pricing::stack_unit_value_cents(self, sku).max(1);
        if let Some(line) = self.promo_purchase_stack_guard_line(owner_id, sku, qty, unit) {
            return line.total_cents;
        }
        unit.saturating_mul(i64::try_from(qty).unwrap_or(i64::MAX))
    }

    /// Haircut bps and collateralized/market values for one SKU's FVM value.
    #[must_use]
    pub fn credit_collateral_value_for_sku(
        &self,
        sku: &str,
        market_value_cents: i64,
    ) -> (i64, i64) {
        let category = self
            .catalog
            .sku(sku)
            .map_or("", |meta| meta.category.as_str());
        let haircut = self.rules.credit.haircut_bps_for(category).clamp(0, 9_900);
        let value = mul_div_sat(market_value_cents.max(0), 10_000 - haircut, 10_000);
        (value, haircut)
    }

    /// Collateral value and market value for an actor's currently pledged
    /// collateral at current FVM.
    #[must_use]
    pub fn credit_account_collateral_values(&self, actor_id: &str) -> (i64, i64) {
        let Some(account) = self.credit.accounts.get(actor_id) else {
            return (0, 0);
        };
        let mut collateral = 0i64;
        let mut market = 0i64;
        for id in &account.collateral_instances {
            if let Some(instance) = self.inventory.instances.get(id)
                && instance.owner_id == actor_id
            {
                let value = self.credit_guarded_instance_market_value(instance);
                let (coll, _) = self.credit_collateral_value_for_sku(&instance.sku, value);
                market = market.saturating_add(value);
                collateral = collateral.saturating_add(coll);
            }
        }
        for id in &account.collateral_stacks {
            if let Some(stack) = self.inventory.stacks.get(id)
                && stack.owner_id == actor_id
            {
                let value = self.credit_guarded_stack_units_market_value(stack, stack.qty);
                let (coll, _) = self.credit_collateral_value_for_sku(&stack.sku, value);
                market = market.saturating_add(value);
                collateral = collateral.saturating_add(coll);
            }
        }
        (collateral, market)
    }

    /// LTV in bps for debt over collateral value.
    #[must_use]
    pub fn credit_ltv_bps(debt_cents: i64, collateral_value_cents: i64) -> i64 {
        if debt_cents <= 0 {
            0
        } else if collateral_value_cents <= 0 {
            100_000
        } else {
            mul_div_sat(debt_cents, 10_000, collateral_value_cents).clamp(0, 100_000)
        }
    }

    /// Effective game time for credit accrual: never moves backwards from
    /// the stored world clock, but honours a later explicit operation time.
    #[must_use]
    pub fn credit_effective_now(&self, now_ms: i64) -> i64 {
        self.world_time_ms.max(now_ms)
    }

    /// Accrues an actor's loan up to effective operation time and persists the
    /// resulting `Profile.debt_cents` for net worth/league snapshots.
    pub fn credit_sync_actor(&mut self, actor_id: &str, now_ms: i64) {
        let at = self.credit_effective_now(now_ms);
        self.credit_accrue_actor(actor_id, at);
        let debt = self
            .credit
            .accounts
            .get(actor_id)
            .and_then(|account| account.loan.as_ref())
            .map_or(0, CreditLoan::debt_cents);
        if let Some(profile) = self.profile_mut(actor_id) {
            profile.debt_cents = debt;
        }
    }

    /// Pending interest that would accrue from `last_accrual_ms` to `at_ms`.
    #[must_use]
    pub(crate) fn credit_pending_interest(loan: &CreditLoan, at_ms: i64) -> i64 {
        let elapsed = at_ms.saturating_sub(loan.last_accrual_ms).max(0);
        if elapsed == 0 || loan.principal_cents <= 0 {
            return 0;
        }
        let denom = i128::from(10_000i64) * i128::from(super::DAY_MS);
        if denom <= 0 {
            return 0;
        }
        let numer = i128::from(loan.principal_cents)
            .saturating_mul(i128::from(loan.daily_rate_bps.max(0)))
            .saturating_mul(i128::from(elapsed))
            .saturating_add(i128::from(loan.accrual_remainder.max(0)));
        i64::try_from(numer / denom).unwrap_or(i64::MAX)
    }

    /// Accrues deterministic simple interest on an actor's loan up to game
    /// time `at_ms` (integer arithmetic, residual carry, exact under
    /// catch-up because accrual is linear in elapsed time).
    pub(crate) fn credit_accrue_actor(&mut self, actor_id: &str, at_ms: i64) -> bool {
        let Some(account) = self.credit.accounts.get(actor_id) else {
            return false;
        };
        let Some(loan) = account.loan.clone() else {
            return false;
        };
        let elapsed = at_ms.saturating_sub(loan.last_accrual_ms);
        if elapsed <= 0 {
            if let Some(profile) = self.profile_mut(actor_id) {
                profile.debt_cents = loan.debt_cents();
            }
            return false;
        }
        let denom = i128::from(10_000i64) * i128::from(super::DAY_MS);
        let numer = i128::from(loan.principal_cents.max(0))
            .saturating_mul(i128::from(loan.daily_rate_bps.max(0)))
            .saturating_mul(i128::from(elapsed))
            .saturating_add(i128::from(loan.accrual_remainder.max(0)));
        let delta = i64::try_from(numer / denom).unwrap_or(i64::MAX);
        let remainder = i64::try_from(numer % denom).unwrap_or(0);
        if let Some(account) = self.credit.accounts.get_mut(actor_id)
            && let Some(stored) = account.loan.as_mut()
        {
            stored.accrued_interest_cents = stored.accrued_interest_cents.saturating_add(delta);
            stored.total_interest_accrued_cents =
                stored.total_interest_accrued_cents.saturating_add(delta);
            stored.accrual_remainder = remainder;
            stored.last_accrual_ms = at_ms;
            let debt = stored.debt_cents();
            if let Some(profile) = self.profile_mut(actor_id) {
                profile.debt_cents = debt;
            }
        }
        true
    }

    /// Ensures the actor's account exists (with house budget initialized).
    pub(crate) fn credit_account_mut(&mut self, actor_id: &str) -> &mut CreditAccount {
        self.credit_ensure_house_budget();
        self.credit
            .accounts
            .entry(actor_id.to_string())
            .or_default()
    }

    /// Complete credit summary for one actor at the current world clock.
    #[must_use]
    pub fn credit_summary(&self, actor_id: &str) -> CreditSummaryView {
        self.credit_summary_at(actor_id, self.world_time_ms)
    }

    /// Pure credit summary at an explicit operation time (includes pending
    /// interest without mutating stored loan/profile state).
    #[must_use]
    pub fn credit_summary_at(&self, actor_id: &str, now_ms: i64) -> CreditSummaryView {
        let account = self.credit.accounts.get(actor_id);
        let (collateral_value, collateral_market) = self.credit_account_collateral_values(actor_id);
        let now = self.credit_effective_now(now_ms);
        let pending = account
            .and_then(|a| a.loan.as_ref())
            .map_or(0, |loan| Self::credit_pending_interest(loan, now));
        let debt = account
            .and_then(|a| a.loan.as_ref())
            .map_or(0, |loan| loan.debt_cents().saturating_add(pending));
        let ltv = Self::credit_ltv_bps(debt, collateral_value);
        let (max_ltv, _, _) = self.credit_effective_params(actor_id);
        let credit_limit = mul_div_sat(collateral_value, max_ltv, 10_000);
        let available_credit = if account.is_some_and(|a| a.loan.is_some()) {
            0
        } else {
            credit_limit.min(self.credit_house_available_cents()).max(0)
        };
        let config = &self.rules.credit;
        let loan_view = account.and_then(|a| a.loan.as_ref()).map(|loan| {
            let debt = loan.debt_cents().saturating_add(pending);
            let ltv = Self::credit_ltv_bps(debt, collateral_value);
            CreditLoanView {
                id: loan.id.clone(),
                principal_cents: loan.principal_cents,
                accrued_interest_cents: loan.accrued_interest_cents.saturating_add(pending),
                debt_cents: debt,
                opened_at_ms: loan.opened_at_ms,
                daily_rate_bps: loan.daily_rate_bps,
                origination_fee_cents: loan.origination_fee_cents,
                ltv_bps: ltv,
                margin_called_at_ms: loan.margin_called_at_ms,
                margin_deadline_ms: loan.margin_deadline_ms,
                grace_active: loan
                    .margin_deadline_ms
                    .is_some_and(|deadline| now < deadline),
                margin_call_ltv_bps: i64::try_from(config.margin_call_ltv_bps).unwrap_or(6_500),
                liquidation_ltv_bps: i64::try_from(config.liquidation_ltv_bps).unwrap_or(8_000),
            }
        });
        let mut collateral = Vec::new();
        if let Some(account) = account {
            for id in &account.collateral_instances {
                if let Some(instance) = self.inventory.instances.get(id)
                    && instance.owner_id == actor_id
                {
                    let value =
                        crate::vault::pricing::instance_cashout_value_cents(self, instance).max(1);
                    let (coll, haircut) =
                        self.credit_collateral_value_for_sku(&instance.sku, value);
                    collateral.push(CreditCollateralItemView {
                        kind: "instance".to_string(),
                        id: id.clone(),
                        sku: instance.sku.clone(),
                        qty: 1,
                        market_value_cents: value,
                        haircut_bps: haircut,
                        collateral_value_cents: coll,
                    });
                }
            }
            for id in &account.collateral_stacks {
                if let Some(stack) = self.inventory.stacks.get(id)
                    && stack.owner_id == actor_id
                {
                    let unit =
                        crate::vault::pricing::stack_unit_value_cents(self, &stack.sku).max(1);
                    let value = unit.saturating_mul(i64::try_from(stack.qty).unwrap_or(i64::MAX));
                    let (coll, haircut) = self.credit_collateral_value_for_sku(&stack.sku, value);
                    collateral.push(CreditCollateralItemView {
                        kind: "stack".to_string(),
                        id: id.clone(),
                        sku: stack.sku.clone(),
                        qty: stack.qty,
                        market_value_cents: value,
                        haircut_bps: haircut,
                        collateral_value_cents: coll,
                    });
                }
            }
        }
        CreditSummaryView {
            actor_id: actor_id.to_string(),
            loan: loan_view,
            collateral,
            collateral_value_cents: collateral_value,
            collateral_market_value_cents: collateral_market,
            ltv_bps: ltv,
            credit_limit_cents: credit_limit,
            available_credit_cents: available_credit,
            balance_vault_cents: self.venue_balance(actor_id, Wallet::Vault),
            rates: self.credit_rates_view(actor_id),
        }
    }
}

mod previews;
