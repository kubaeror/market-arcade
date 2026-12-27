//! Credit operations: borrow, repay, collateral add/remove with transactional
//! clones, LTV/house-budget checks and ledger/notification records.

use std::collections::{BTreeMap, BTreeSet};

use domain::Wallet;
use domain::enums::TradePlatform;
use domain::format_usd_cents;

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
        self.ensure_actor_can_act(actor_id)?;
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
            self.ensure_sku_tradable(&instance.sku)?;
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
            if instance.is_locked_for(now, TradePlatform::NonMarket) {
                return Err(WorldError::ItemLocked {
                    item_id: id.clone(),
                    unlock_at_ms: instance.unlock_at_ms.unwrap_or(now),
                    lock_scope: instance.lock_scope,
                });
            }
            let fvm = self.credit_guarded_instance_market_value(instance);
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
            self.ensure_sku_tradable(&line.sku)?;
            if !meta.stackable {
                return Err(WorldError::InvalidCollateral(format!(
                    "`{}` is not stackable",
                    line.sku
                )));
            }
            *totals.entry(line.sku.clone()).or_insert(0) += line.qty;
        }
        for (sku, qty) in totals {
            let _ =
                self.plan_sell_for(TradePlatform::NonMarket, actor_id, &sku, true, qty, None)?;
            let market = self.credit_guarded_stack_line_market_value(actor_id, &sku, qty);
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
            if let Some(instance) = self.inventory.instances.get(id) {
                value = value.saturating_add(self.credit_guarded_instance_market_value(instance));
            }
        }
        for line in stacks {
            value = value.saturating_add(
                self.credit_guarded_stack_line_market_value(actor_id, &line.sku, line.qty),
            );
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
                let fvm = self.credit_guarded_instance_market_value(instance);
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
            let market = self.credit_guarded_collateral_stack_units_value(actor_id, &sku, qty);
            let (coll, _) = self.credit_collateral_value_for_sku(&sku, market);
            value = value.saturating_add(coll);
        }
        Ok(value)
    }

    /// Guarded market value for `qty` units from an actor's pledged collateral
    /// stacks of `sku` (used by collateral removal/LTV checks).
    pub(crate) fn credit_guarded_collateral_stack_units_value(
        &self,
        actor_id: &str,
        sku: &str,
        qty: u64,
    ) -> i64 {
        let Some(account) = self.credit.accounts.get(actor_id) else {
            return 0;
        };
        let mut ids = account.collateral_stacks.clone();
        ids.sort();
        let mut left = qty;
        let mut total = 0i64;
        for id in ids {
            if left == 0 {
                break;
            }
            let Some(stack) = self.inventory.stacks.get(&id) else {
                continue;
            };
            if stack.sku != sku {
                continue;
            }
            let take = left.min(stack.qty);
            total = total.saturating_add(self.credit_guarded_stack_units_market_value(stack, take));
            left -= take;
        }
        total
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
                value = value.saturating_add(self.credit_guarded_instance_market_value(instance));
            }
        }
        for line in stacks {
            value = value.saturating_add(
                self.credit_guarded_collateral_stack_units_value(actor_id, &line.sku, line.qty),
            );
        }
        value
    }

    /// Moves validated items into the house-credit collateral registry on
    /// `actor_id` with the house marker.
    pub(crate) fn credit_pledge_internal(
        &mut self,
        actor_id: &str,
        instance_ids: &[String],
        stacks: &[StackLine],
    ) -> Result<(Vec<String>, Vec<String>), WorldError> {
        self.credit_pledge_with_marker(actor_id, instance_ids, stacks, COLLATERAL_MARKER, true)
    }

    /// Moves validated items into the isolated interbank collateral registry
    /// (never added to the house-credit account lists) with the interbank
    /// marker.
    pub(crate) fn interbank_pledge_internal(
        &mut self,
        actor_id: &str,
        instance_ids: &[String],
        stacks: &[StackLine],
    ) -> Result<(Vec<String>, Vec<String>), WorldError> {
        self.credit_pledge_with_marker(
            actor_id,
            instance_ids,
            stacks,
            super::INTERBANK_COLLATERAL_MARKER,
            false,
        )
    }

    fn credit_pledge_with_marker(
        &mut self,
        actor_id: &str,
        instance_ids: &[String],
        stacks: &[StackLine],
        marker: &str,
        record_in_account: bool,
    ) -> Result<(Vec<String>, Vec<String>), WorldError> {
        let _ = self.credit_validate_extra_collateral(actor_id, instance_ids, stacks)?;
        let mut new_instances = Vec::new();
        for id in instance_ids {
            if let Some(instance) = self.inventory.instances.get_mut(id) {
                instance.collateral_id = Some(marker.to_string());
                new_instances.push(id.clone());
            }
        }
        let mut new_stacks = Vec::new();
        let source = if record_in_account {
            "credit_collateral"
        } else {
            "interbank_collateral"
        };
        for line in stacks {
            let plan = self.plan_sell_for(
                TradePlatform::NonMarket,
                actor_id,
                &line.sku,
                true,
                line.qty,
                None,
            )?;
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
                    marker.to_string()
                } else {
                    lot.origin_source
                };
                // Each take/lot carries its own source stack lock record; never
                // copy one stack's lock metadata across a mixed multi-stack line.
                let id = self.construct_stack_with_metadata(crate::inventory::StackMintSpec {
                    owner_id: actor_id.to_string(),
                    sku: lot.sku.clone(),
                    qty: lot.qty,
                    cost_basis_total_cents: lot.cost_basis_cents,
                    source: source.to_string(),
                    origin_source: origin.clone(),
                    unlock_at_ms: lot.unlock_at_ms,
                    lock_kind: lot.lock_kind,
                    lock_scope: lot.lock_scope,
                    locker_id: lot.locker_id.clone(),
                    promo_purchase: lot.promo_purchase,
                    collateral_id: Some(marker.to_string()),
                    acquired_at_ms: lot.acquired_at_ms,
                })?;
                if !new_stacks.iter().any(|item| item == &id) {
                    new_stacks.push(id);
                }
            }
        }
        if record_in_account {
            let account = self.credit_account_mut(actor_id);
            for id in &new_instances {
                if !account.collateral_instances.iter().any(|item| item == id) {
                    account.collateral_instances.push(id.clone());
                }
            }
            for id in &new_stacks {
                if !account.collateral_stacks.iter().any(|item| item == id) {
                    account.collateral_stacks.push(id.clone());
                }
            }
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
            if let Some(instance) = self.inventory.instances.get_mut(id)
                && instance.collateral_id.as_deref() == Some(COLLATERAL_MARKER)
            {
                instance.collateral_id = None;
            }
        }
        for id in &stacks {
            if let Some(stack) = self.inventory.stacks.get_mut(id)
                && stack.collateral_id.as_deref() == Some(COLLATERAL_MARKER)
            {
                stack.collateral_id = None;
            }
        }
        (instances, stacks)
    }
}

mod collateral;
mod financing;

impl World {
    /// Closes a profile's credit account at retirement: accrues pending
    /// interest, repays as much as the available Vault Balance covers,
    /// releases all collateral back to the profile and books any remaining
    /// debt as bounded House bad debt. Never sends notifications or triggers
    /// liquidations.
    #[allow(clippy::too_many_lines)]
    pub(crate) fn close_credit_for_retirement(&mut self, profile_id: &str, now_ms: i64) {
        let Some(account_before) = self.credit.accounts.get(profile_id).cloned() else {
            if let Some(profile) = self.profile_mut(profile_id) {
                profile.debt_cents = 0;
            }
            return;
        };
        let mut changed = false;
        let mut released_any = false;
        if account_before.loan.is_some() {
            self.credit_sync_actor(profile_id, now_ms);
            let loan = self
                .credit
                .accounts
                .get(profile_id)
                .and_then(|account| account.loan.clone());
            if let Some(loan) = loan {
                let debt = loan.debt_cents().max(0);
                let available = self.venue_balance(profile_id, Wallet::Vault);
                let amount = available.min(debt).max(0);
                if amount > 0 {
                    let _ = self.debit_venue_wallet(
                        profile_id,
                        Wallet::Vault,
                        amount,
                        LedgerKind::CreditRepayment,
                        Some(loan.id.clone()),
                        "Credit loan settled on profile retirement",
                        now_ms,
                    );
                }
                let interest_paid = amount.min(loan.accrued_interest_cents.max(0));
                let principal_paid = amount.saturating_sub(interest_paid).max(0);
                crate::economy::repay_external_credit_principal(self, principal_paid);
                let shortfall = debt.saturating_sub(amount).max(0);
                self.credit.house_credit_outstanding_cents = self
                    .credit
                    .house_credit_outstanding_cents
                    .saturating_sub(loan.principal_cents.max(0))
                    .max(0);
                if interest_paid > 0 {
                    let _ = crate::economy::house_collect_fee(
                        self,
                        interest_paid,
                        Some(loan.id.clone()),
                        "Credit interest",
                        now_ms,
                    );
                    self.record_fee_paid(profile_id, interest_paid);
                    self.credit.total_interest_collected_cents = self
                        .credit
                        .total_interest_collected_cents
                        .saturating_add(interest_paid);
                }
                self.credit.total_bad_debt_cents =
                    self.credit.total_bad_debt_cents.saturating_add(shortfall);
                if shortfall > 0 {
                    self.record_house_credit_default_loss(&loan.id, shortfall);
                }
                let released = self.credit_release_collateral(profile_id);
                released_any = !released.0.is_empty() || !released.1.is_empty();
                let account = self.credit_account_mut(profile_id);
                account.loan = None;
                account.total_interest_paid_cents = account
                    .total_interest_paid_cents
                    .saturating_add(interest_paid);
                account.total_principal_repaid_cents = account
                    .total_principal_repaid_cents
                    .saturating_add(principal_paid);
                let id = account.next_history_id;
                account.next_history_id = id.saturating_add(1);
                account.history.push(CreditHistoryEntry {
                    id,
                    at_ms: now_ms,
                    kind: "retirement_close".to_string(),
                    amount_cents: amount,
                    ltv_bps: 0,
                    loan_id: Some(loan.id.clone()),
                    note: format!(
                        "Loan closed on profile retirement; paid {} of {}; house absorbed {} shortfall",
                        format_usd_cents(amount),
                        format_usd_cents(debt),
                        format_usd_cents(shortfall)
                    ),
                });
                if account.history.len() > MAX_CREDIT_HISTORY {
                    let overflow = account.history.len() - MAX_CREDIT_HISTORY;
                    account.history.drain(0..overflow);
                }
                changed = true;
            }
        }
        let has_collateral = self.credit.accounts.get(profile_id).is_some_and(|account| {
            !account.collateral_instances.is_empty() || !account.collateral_stacks.is_empty()
        });
        if has_collateral {
            let released = self.credit_release_collateral(profile_id);
            released_any = released_any || !released.0.is_empty() || !released.1.is_empty();
            changed = true;
        }
        if let Some(profile) = self.profile_mut(profile_id) {
            if profile.debt_cents != 0 {
                changed = true;
            }
            profile.debt_cents = 0;
        }
        if released_any {
            let _ = self.refresh_profile_inventory_fvm(profile_id);
        }
        if changed {
            self.revision = self.revision.saturating_add(1);
        }
    }
}
