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
                    stack.promo_purchase = lot.promo_purchase;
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
}

mod collateral;
mod financing;
