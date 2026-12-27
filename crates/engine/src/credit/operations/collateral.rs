#![allow(clippy::wildcard_imports)]

use super::*;

impl World {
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
        trial.credit_sync_actor(actor_id, now_ms);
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
        if trial.profile(actor_id).is_some() {
            trial.record_profile_action(actor_id, "credit_collateral");
        }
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
        let mut trial = self.clone();
        trial.credit_sync_actor(actor_id, now_ms);
        for id in &request.instance_ids {
            if trial.interbank_loan_holds_instance(actor_id, id) {
                return Err(WorldError::CollateralLocked {
                    item_id: id.clone(),
                });
            }
        }
        let Some(account) = trial.credit.accounts.get(actor_id) else {
            return Err(WorldError::CreditNoLoan);
        };
        if let Some(loan) = &account.loan
            && let Some(deadline) = loan.margin_deadline_ms
            && trial.credit_effective_now(now_ms) < deadline
        {
            return Err(WorldError::MarginGraceActive {
                deadline_ms: deadline,
            });
        }
        let removed_value = trial.credit_validate_removable_collateral(
            actor_id,
            &request.instance_ids,
            &request.stacks,
        )?;
        let removed_market = trial.credit_removed_collateral_market_value(
            actor_id,
            &request.instance_ids,
            &request.stacks,
        );
        let (coll, market) = trial.credit_account_collateral_values(actor_id);
        let remaining = coll.saturating_sub(removed_value).max(0);
        let debt = account.loan.as_ref().map_or(0, CreditLoan::debt_cents);
        let ltv = Self::credit_ltv_bps(debt, remaining);
        let (max_ltv, _, _) = trial.credit_effective_params(actor_id);
        if debt > 0 && ltv > max_ltv {
            return Err(WorldError::LtvExceeded {
                ltv_bps: ltv,
                max_ltv_bps: max_ltv,
            });
        }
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
                    let freed =
                        trial.construct_stack_with_metadata(crate::inventory::StackMintSpec {
                            owner_id: actor_id.to_string(),
                            sku: sku.clone(),
                            qty: take,
                            cost_basis_total_cents: basis_take,
                            source: stack.source.clone(),
                            origin_source: origin,
                            unlock_at_ms: stack.unlock_at_ms,
                            lock_kind: stack.lock_kind,
                            lock_scope: stack.lock_scope,
                            locker_id: stack.locker_id.clone(),
                            promo_purchase: stack.promo_purchase,
                            collateral_id: None,
                            acquired_at_ms: Some(stack.acquired_at_ms),
                        })?;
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
        if trial.profile(actor_id).is_some() {
            trial.record_profile_action(actor_id, "credit_collateral");
        }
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
}
