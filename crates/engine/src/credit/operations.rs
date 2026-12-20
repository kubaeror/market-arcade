//! Credit operations: borrow, repay, collateral add/remove with transactional
//! clones, LTV/house-budget checks and ledger/notification records.

use std::collections::{BTreeMap, BTreeSet};

use domain::Wallet;

use super::COLLATERAL_MARKER;
use super::state::{
    CreditAccount, CreditBorrowRequest, CreditBorrowResult, CreditCollateralRequest,
    CreditCollateralResult, CreditHistoryEntry, CreditLoan, CreditRepayRequest, CreditRepayResult,
    MAX_CREDIT_HISTORY,
};
use crate::error::WorldError;
use crate::ledger::LedgerKind;
use crate::valuation::mul_div_sat;
use crate::venues::StackLine;
use crate::world::World;

impl World {
    fn credit_push_history(
        account: &mut CreditAccount,
        at_ms: i64,
        kind: &str,
        amount_cents: i64,
        ltv_bps: i64,
        loan_id: Option<String>,
        note: &str,
    ) {
        let id = account.next_history_id;
        account.next_history_id = id.saturating_add(1);
        account.history.push(CreditHistoryEntry {
            id,
            at_ms,
            kind: kind.to_string(),
            amount_cents,
            ltv_bps,
            loan_id,
            note: note.to_string(),
        });
        if account.history.len() > MAX_CREDIT_HISTORY {
            let overflow = account.history.len() - MAX_CREDIT_HISTORY;
            account.history.drain(0..overflow);
        }
    }

    fn credit_validate_actor(&self, actor_id: &str) -> Result<(), WorldError> {
        if let Some(profile) = self.profile(actor_id) {
            if profile.retired {
                return Err(WorldError::ProfileRetired);
            }
            return Ok(());
        }
        if actor_id.trim().is_empty() {
            return Err(WorldError::ProfileNotFound);
        }
        Ok(())
    }

    /// Validates extra collateral inputs without mutating and returns their
    /// haircut-adjusted collateral value.
    pub(crate) fn credit_validate_extra_collateral(
        &self,
        actor_id: &str,
        instance_ids: &[String],
        stacks: &[StackLine],
    ) -> Result<i64, WorldError> {
        let mut value = 0i64;
        let mut seen = BTreeSet::new();
        let now = self.world_time_ms;
        for id in instance_ids {
            if !seen.insert(id.as_str()) {
                return Err(WorldError::InvalidCollateral(format!(
                    "duplicate instance `{id}`"
                )));
            }
            let instance =
                self.inventory
                    .instances
                    .get(id)
                    .ok_or_else(|| WorldError::InstanceNotFound {
                        instance_id: id.clone(),
                    })?;
            if instance.owner_id != actor_id {
                return Err(WorldError::InstanceNotFound {
                    instance_id: id.clone(),
                });
            }
            if instance.is_collateral() {
                return Err(WorldError::InvalidCollateral(format!(
                    "instance `{id}` is already collateral"
                )));
            }
            if instance.is_escrowed() {
                return Err(WorldError::InvalidCollateral(format!(
                    "instance `{id}` is escrowed"
                )));
            }
            if instance.is_locked(now) {
                return Err(WorldError::ItemLocked {
                    item_id: id.clone(),
                    unlock_at_ms: instance.unlock_at_ms.unwrap_or(now),
                });
            }
            let fvm = crate::vault::pricing::instance_value_cents(self, instance).max(1);
            let (coll, _) = self.credit_collateral_value_for_sku(&instance.sku, fvm);
            value = value.saturating_add(coll);
        }
        let mut totals: BTreeMap<String, u64> = BTreeMap::new();
        for line in stacks {
            if line.qty == 0 {
                return Err(WorldError::InvalidCollateral(
                    "stack quantity must be positive".to_string(),
                ));
            }
            let Some(meta) = self.catalog.sku(&line.sku) else {
                return Err(WorldError::InvalidSku(line.sku.clone()));
            };
            if !meta.stackable {
                return Err(WorldError::InvalidCollateral(format!(
                    "`{}` is not stackable",
                    line.sku
                )));
            }
            *totals.entry(line.sku.clone()).or_insert(0) += line.qty;
        }
        for (sku, qty) in totals {
            let _ = self.plan_sell(actor_id, &sku, true, qty, None)?;
            let unit = crate::vault::pricing::stack_unit_value_cents(self, &sku).max(1);
            let market = unit.saturating_mul(i64::try_from(qty).unwrap_or(i64::MAX));
            let (coll, _) = self.credit_collateral_value_for_sku(&sku, market);
            value = value.saturating_add(coll);
        }
        Ok(value)
    }

    pub(crate) fn credit_extra_collateral_market_value(
        &self,
        actor_id: &str,
        instance_ids: &[String],
        stacks: &[StackLine],
    ) -> i64 {
        let mut value = 0i64;
        for id in instance_ids {
            let _ = actor_id;
            if let Some(instance) = self.inventory.instances.get(id) {
                value = value.saturating_add(
                    crate::vault::pricing::instance_value_cents(self, instance).max(1),
                );
            }
        }
        for line in stacks {
            let unit = crate::vault::pricing::stack_unit_value_cents(self, &line.sku).max(1);
            value = value
                .saturating_add(unit.saturating_mul(i64::try_from(line.qty).unwrap_or(i64::MAX)));
        }
        value
    }

    pub(crate) fn credit_validate_removable_collateral(
        &self,
        actor_id: &str,
        instance_ids: &[String],
        stacks: &[StackLine],
    ) -> Result<i64, WorldError> {
        let Some(account) = self.credit.accounts.get(actor_id) else {
            return Err(WorldError::CreditNoLoan);
        };
        let mut value = 0i64;
        let mut seen = BTreeSet::new();
        for id in instance_ids {
            if !seen.insert(id.as_str()) {
                return Err(WorldError::InvalidCollateral(format!(
                    "duplicate instance `{id}`"
                )));
            }
            if !account.collateral_instances.iter().any(|item| item == id) {
                return Err(WorldError::InvalidCollateral(format!(
                    "instance `{id}` is not pledged"
                )));
            }
            if let Some(instance) = self.inventory.instances.get(id) {
                let fvm = crate::vault::pricing::instance_value_cents(self, instance).max(1);
                let (coll, _) = self.credit_collateral_value_for_sku(&instance.sku, fvm);
                value = value.saturating_add(coll);
            }
        }
        let mut demanded: BTreeMap<String, u64> = BTreeMap::new();
        for line in stacks {
            if line.qty == 0 {
                return Err(WorldError::InvalidCollateral(
                    "stack quantity must be positive".to_string(),
                ));
            }
            *demanded.entry(line.sku.clone()).or_insert(0) += line.qty;
        }
        for (sku, qty) in demanded {
            let mut available = 0u64;
            for id in &account.collateral_stacks {
                if let Some(stack) = self.inventory.stacks.get(id)
                    && stack.sku == sku
                {
                    available = available.saturating_add(stack.qty);
                }
            }
            if available < qty {
                return Err(WorldError::InvalidCollateral(format!(
                    "not enough pledged stack units of `{sku}`"
                )));
            }
            let unit = crate::vault::pricing::stack_unit_value_cents(self, &sku).max(1);
            let market = unit.saturating_mul(i64::try_from(qty).unwrap_or(i64::MAX));
            let (coll, _) = self.credit_collateral_value_for_sku(&sku, market);
            value = value.saturating_add(coll);
        }
        Ok(value)
    }

    pub(crate) fn credit_removed_collateral_market_value(
        &self,
        actor_id: &str,
        instance_ids: &[String],
        stacks: &[StackLine],
    ) -> i64 {
        let Some(_account) = self.credit.accounts.get(actor_id) else {
            return 0;
        };
        let mut value = 0i64;
        for id in instance_ids {
            if let Some(instance) = self.inventory.instances.get(id) {
                value = value.saturating_add(
                    crate::vault::pricing::instance_value_cents(self, instance).max(1),
                );
            }
        }
        for line in stacks {
            let unit = crate::vault::pricing::stack_unit_value_cents(self, &line.sku).max(1);
            value = value
                .saturating_add(unit.saturating_mul(i64::try_from(line.qty).unwrap_or(i64::MAX)));
        }
        value
    }

    /// Moves validated items into collateral escrow on `actor_id`.
    fn credit_pledge_internal(
        &mut self,
        actor_id: &str,
        instance_ids: &[String],
        stacks: &[StackLine],
    ) -> Result<(Vec<String>, Vec<String>), WorldError> {
        let _ = self.credit_validate_extra_collateral(actor_id, instance_ids, stacks)?;
        let mut new_instances = Vec::new();
        for id in instance_ids {
            if let Some(instance) = self.inventory.instances.get_mut(id) {
                instance.collateral_id = Some(COLLATERAL_MARKER.to_string());
                new_instances.push(id.clone());
            }
        }
        let mut new_stacks = Vec::new();
        for line in stacks {
            let plan = self.plan_sell(actor_id, &line.sku, true, line.qty, None)?;
            let takes = match plan {
                crate::inventory::SellPlan::Stacks(takes) => takes,
                crate::inventory::SellPlan::Instances(_) => Vec::new(),
            };
            let lots = self.apply_stack_plan(actor_id, &line.sku, &takes)?;
            for lot in lots {
                if lot.qty == 0 {
                    continue;
                }
                let origin = if lot.origin_source.is_empty() {
                    "credit".to_string()
                } else {
                    lot.origin_source
                };
                let id = self.mint_stack_with_origin(
                    actor_id,
                    &lot.sku,
                    lot.qty,
                    lot.cost_basis_cents,
                    "credit_collateral",
                    &origin,
                    None,
                    None,
                )?;
                if let Some(stack) = self.inventory.stacks.get_mut(&id) {
                    stack.collateral_id = Some(COLLATERAL_MARKER.to_string());
                    stack.acquired_at_ms = self.world_time_ms;
                }
                new_stacks.push(id);
            }
        }
        let account = self.credit_account_mut(actor_id);
        for id in &new_instances {
            if !account.collateral_instances.iter().any(|item| item == id) {
                account.collateral_instances.push(id.clone());
            }
        }
        for id in &new_stacks {
            account.collateral_stacks.push(id.clone());
        }
        Ok((new_instances, new_stacks))
    }

    pub(crate) fn credit_release_collateral(
        &mut self,
        actor_id: &str,
    ) -> (Vec<String>, Vec<String>) {
        let Some(account) = self.credit.accounts.get_mut(actor_id) else {
            return (Vec::new(), Vec::new());
        };
        let instances = std::mem::take(&mut account.collateral_instances);
        let stacks = std::mem::take(&mut account.collateral_stacks);
        for id in &instances {
            if let Some(instance) = self.inventory.instances.get_mut(id) {
                instance.collateral_id = None;
            }
        }
        for id in &stacks {
            if let Some(stack) = self.inventory.stacks.get_mut(id) {
                stack.collateral_id = None;
            }
        }
        (instances, stacks)
    }

    /// Adds free inventory to credit collateral.
    ///
    /// # Errors
    ///
    /// Returns structured collateral validation errors; state unchanged on
    /// failure.
    pub fn add_credit_collateral(
        &mut self,
        actor_id: &str,
        request: &CreditCollateralRequest,
        now_ms: i64,
    ) -> Result<CreditCollateralResult, WorldError> {
        self.credit_validate_actor(actor_id)?;
        if request.instance_ids.is_empty() && request.stacks.is_empty() {
            return Err(WorldError::InvalidCollateral(
                "no collateral selected".to_string(),
            ));
        }
        let mut trial = self.clone();
        let (instances, stacks) =
            trial.credit_pledge_internal(actor_id, &request.instance_ids, &request.stacks)?;
        let (coll, market) = trial.credit_account_collateral_values(actor_id);
        let debt = trial
            .credit
            .accounts
            .get(actor_id)
            .and_then(|a| a.loan.as_ref())
            .map_or(0, CreditLoan::debt_cents);
        let ltv = Self::credit_ltv_bps(debt, coll);
        let account = trial.credit_account_mut(actor_id);
        Self::credit_push_history(
            account,
            now_ms,
            "collateral_add",
            coll,
            ltv,
            account.loan.as_ref().map(|loan| loan.id.clone()),
            "Collateral added",
        );
        trial.revision = trial.revision.saturating_add(1);
        let summary = trial.credit_summary(actor_id);
        *self = trial;
        let world_time_ms = self.world_time_ms;
        if let Some(profile) = self.profile_mut(actor_id) {
            profile.push_notification(
                now_ms,
                world_time_ms,
                "credit_collateral_added",
                "Collateral added",
                "Inventory items moved to Lombard collateral escrow.",
            );
        }
        Ok(CreditCollateralResult {
            added_or_removed_instances: instances,
            added_or_removed_stacks: stacks,
            collateral_value_cents: coll,
            collateral_market_value_cents: market,
            ltv_bps: ltv,
            summary,
        })
    }

    /// Removes pledged collateral when the remaining LTV stays within limit.
    ///
    /// # Errors
    ///
    /// Returns structured collateral/LTV/grace errors; state unchanged on
    /// failure.
    #[allow(clippy::too_many_lines)]
    pub fn remove_credit_collateral(
        &mut self,
        actor_id: &str,
        request: &CreditCollateralRequest,
        now_ms: i64,
    ) -> Result<CreditCollateralResult, WorldError> {
        self.credit_validate_actor(actor_id)?;
        if request.instance_ids.is_empty() && request.stacks.is_empty() {
            return Err(WorldError::InvalidCollateral(
                "no collateral selected".to_string(),
            ));
        }
        let Some(account) = self.credit.accounts.get(actor_id) else {
            return Err(WorldError::CreditNoLoan);
        };
        if let Some(loan) = &account.loan
            && let Some(deadline) = loan.margin_deadline_ms
            && self.world_time_ms < deadline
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
        let (coll, market) = self.credit_account_collateral_values(actor_id);
        let remaining = coll.saturating_sub(removed_value).max(0);
        let debt = account.loan.as_ref().map_or(0, CreditLoan::debt_cents);
        let ltv = Self::credit_ltv_bps(debt, remaining);
        let (max_ltv, _, _) = self.credit_effective_params(actor_id);
        if debt > 0 && ltv > max_ltv {
            return Err(WorldError::LtvExceeded {
                ltv_bps: ltv,
                max_ltv_bps: max_ltv,
            });
        }
        let mut trial = self.clone();
        let removed_instances = request.instance_ids.clone();
        for id in &removed_instances {
            if let Some(instance) = trial.inventory.instances.get_mut(id) {
                instance.collateral_id = None;
            }
            if let Some(account) = trial.credit.accounts.get_mut(actor_id) {
                account.collateral_instances.retain(|item| item != id);
            }
        }
        let mut removed_stacks = Vec::new();
        let mut demanded: BTreeMap<String, u64> = BTreeMap::new();
        for line in &request.stacks {
            *demanded.entry(line.sku.clone()).or_insert(0) += line.qty;
        }
        for (sku, mut qty) in demanded {
            let ids: Vec<String> = trial
                .credit
                .accounts
                .get(actor_id)
                .map(|account| account.collateral_stacks.clone())
                .unwrap_or_default();
            for id in ids {
                if qty == 0 {
                    break;
                }
                let Some(stack) = trial.inventory.stacks.get(&id).cloned() else {
                    continue;
                };
                if stack.sku != sku || !stack.is_collateral() {
                    continue;
                }
                let take = qty.min(stack.qty);
                if take == stack.qty {
                    if let Some(stored) = trial.inventory.stacks.get_mut(&id) {
                        stored.collateral_id = None;
                    }
                    if let Some(account) = trial.credit.accounts.get_mut(actor_id) {
                        account.collateral_stacks.retain(|item| item != &id);
                    }
                    removed_stacks.push(id);
                } else {
                    let basis_take = mul_div_sat(
                        stack.cost_basis_total_cents,
                        i64::try_from(take).unwrap_or(i64::MAX),
                        i64::try_from(stack.qty).unwrap_or(1),
                    );
                    if let Some(stored) = trial.inventory.stacks.get_mut(&id) {
                        stored.qty -= take;
                        stored.cost_basis_total_cents = stored
                            .cost_basis_total_cents
                            .saturating_sub(basis_take)
                            .max(0);
                    }
                    let origin = if stack.origin_source.is_empty() {
                        "credit".to_string()
                    } else {
                        stack.origin_source.clone()
                    };
                    let freed = trial.mint_stack_with_origin(
                        actor_id,
                        &sku,
                        take,
                        basis_take,
                        &stack.source,
                        &origin,
                        stack.unlock_at_ms,
                        stack.lock_kind,
                    )?;
                    removed_stacks.push(freed);
                }
                qty -= take;
            }
        }
        let account = trial.credit_account_mut(actor_id);
        Self::credit_push_history(
            account,
            now_ms,
            "collateral_remove",
            remaining,
            ltv,
            account.loan.as_ref().map(|loan| loan.id.clone()),
            "Collateral removed",
        );
        trial.revision = trial.revision.saturating_add(1);
        let summary = trial.credit_summary(actor_id);
        *self = trial;
        let world_time_ms = self.world_time_ms;
        if let Some(profile) = self.profile_mut(actor_id) {
            profile.push_notification(
                now_ms,
                world_time_ms,
                "credit_collateral_removed",
                "Collateral released",
                "Pledged inventory returned to free inventory.",
            );
        }
        Ok(CreditCollateralResult {
            added_or_removed_instances: removed_instances,
            added_or_removed_stacks: removed_stacks,
            collateral_value_cents: remaining,
            collateral_market_value_cents: market.saturating_sub(removed_market).max(0),
            ltv_bps: ltv,
            summary,
        })
    }

    /// Opens a collateralized loan paying simple daily interest. Principal is
    /// credited to Vault Balance; origination fee is charged from Vault
    /// Balance to House Treasury. Loan disbursement is NOT an external inflow.
    ///
    /// # Errors
    ///
    /// Returns structured LTV/budget/collateral/loan errors; state unchanged
    /// on failure.
    #[allow(clippy::too_many_lines)]
    pub fn borrow_credit(
        &mut self,
        actor_id: &str,
        request: &CreditBorrowRequest,
        now_ms: i64,
    ) -> Result<CreditBorrowResult, WorldError> {
        self.credit_validate_actor(actor_id)?;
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
        self.credit_venue_wallet(
            actor_id,
            Wallet::Vault,
            request.principal_cents,
            LedgerKind::CreditDisbursement,
            Some(loan_id.clone()),
            "Credit principal disbursement",
            now_ms,
        );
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
            self.house_record_fee(fee);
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
            opened_at_ms: self.world_time_ms,
            last_accrual_ms: self.world_time_ms,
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
                    "Borrowed {} cents to Vault Balance at {} bps/day (fee {} cents).",
                    request.principal_cents, rate, fee
                ),
            );
            profile.push_journal(
                now_ms,
                world_time_ms,
                "credit_borrow",
                &format!(
                    "Opened credit loan {} for {} cents",
                    loan.id, request.principal_cents
                ),
            );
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
        trial.credit_accrue_actor(actor_id, trial.world_time_ms);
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
        let interest_paid = amount.min(loan.accrued_interest_cents);
        let principal_paid = amount.saturating_sub(interest_paid);
        trial.credit.house_credit_outstanding_cents = trial
            .credit
            .house_credit_outstanding_cents
            .saturating_sub(principal_paid)
            .max(0);
        if interest_paid > 0 {
            trial.house_record_fee(interest_paid);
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
                stored.margin_called_at_ms = None;
                stored.margin_deadline_ms = None;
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
                    "Paid {amount} cents ({interest_paid} interest, {principal_paid} principal)."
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
