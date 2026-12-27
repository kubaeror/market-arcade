//! House Liquidation Desk: forced collateral sales via public `LIQUIDATION`
//! prints, debt repayment (interest then principal), refunds, remaining
//! collateral release and house bad-debt accounting.

use domain::Wallet;
use domain::enums::{LockKind, TradePlatform, Venue};
use domain::format_usd_cents;

use super::HOUSE_LIQUIDATION_ACTOR;
use super::state::CreditHistoryEntry;
use crate::ledger::LedgerKind;
use crate::valuation::mul_div_sat;
use crate::world::World;

impl World {
    fn liquidation_price_cents(&self, sku: &str, market_value_cents: i64) -> i64 {
        let discount = i64::try_from(self.rules.credit.liquidation_discount_bps).unwrap_or(1_500);
        let discounted = mul_div_sat(
            market_value_cents.max(1),
            10_000 - discount.clamp(0, 9_999),
            10_000,
        )
        .max(1);
        let vault_quote = crate::vault::pricing::sku_quote(self, sku, None)
            .ok()
            .and_then(|quote| quote.buyback_cents)
            .unwrap_or(discounted);
        discounted.min(vault_quote.max(1)).max(1)
    }

    fn liquidation_print(
        &mut self,
        actor_id: &str,
        sku: &str,
        qty: u64,
        unit_price_cents: i64,
        instance_id: Option<&str>,
        now_ms: i64,
    ) {
        let gross = unit_price_cents.saturating_mul(i64::try_from(qty).unwrap_or(i64::MAX));
        let related = instance_id
            .map(|id| vec![id.to_string()])
            .unwrap_or_default();
        let _ = self.record_venue_print(
            sku,
            qty,
            unit_price_cents,
            gross,
            Venue::Liquidation,
            HOUSE_LIQUIDATION_ACTOR,
            actor_id,
            crate::market::OrderSide::Sell,
            related,
            0,
            now_ms,
        );
        self.emit_mib(crate::mib::MibSignal::SupplyChange {
            sku: sku.to_string(),
            delta_qty: i64::try_from(qty).unwrap_or(i64::MAX),
            source: "liquidation_desk".to_string(),
            related_id: Some(actor_id.to_string()),
        });
        self.emit_mib(crate::mib::MibSignal::DemandSignal {
            sku: Some(sku.to_string()),
            qty,
            gross_cents: gross,
            side: Some(crate::market::OrderSide::Sell),
            source: "liquidation".to_string(),
            strength_bps: 3_000,
        });
        self.emit_mib(crate::mib::MibSignal::AttentionSignal {
            sku: Some(sku.to_string()),
            score_bps: 3_500,
            reason: "liquidation".to_string(),
            related_id: Some(actor_id.to_string()),
        });
    }

    fn liquidate_instance(&mut self, actor_id: &str, instance_id: &str, now_ms: i64) -> i64 {
        let Some(instance) = self.inventory.instances.get(instance_id).cloned() else {
            return 0;
        };
        if instance.owner_id != actor_id || !self.is_sku_tradable(&instance.sku) {
            // Fail closed: legacy non-tradable collateral is never transferred
            // or liquidated; it can only be removed/repaid by the borrower.
            return 0;
        }
        let fvm = crate::vault::pricing::instance_cashout_value_cents(self, &instance).max(1);
        let mut price = self.liquidation_price_cents(&instance.sku, fvm);
        if instance.promo_purchase {
            price = price.min(self.promo_purchase_guard_cap(instance.cost_basis_cents));
        }
        if price <= 0 {
            return 0;
        }
        let old_owner = instance.owner_id.clone();
        let lock_until_ms = self.purchase_unlock_at_ms();
        let _ = self.record_supply_transfer(
            &instance.sku,
            1,
            &old_owner,
            HOUSE_LIQUIDATION_ACTOR,
            Some(instance_id),
        );
        if let Some(stored) = self.inventory.instances.get_mut(instance_id) {
            stored.preserve_origin_before_transfer();
            stored.owner_id = HOUSE_LIQUIDATION_ACTOR.to_string();
            stored.collateral_id = None;
            stored.escrow_order_id = None;
            stored.locker_id = None;
            stored.acquired_at_ms = self.world_time_ms;
            stored.apply_trade_lock(
                Some(lock_until_ms),
                Some(LockKind::Purchase),
                TradePlatform::NonMarket.acquisition_lock_scope(),
            );
            stored.cost_basis_cents = price;
            stored.source = "liquidation".to_string();
        }
        self.inventory
            .on_instance_owner_changed(instance_id, &old_owner);
        let _ = self.record_public_trade_pedigree(
            instance_id,
            Venue::Liquidation,
            price,
            HOUSE_LIQUIDATION_ACTOR,
            actor_id,
        );
        self.liquidation_print(actor_id, &instance.sku, 1, price, Some(instance_id), now_ms);
        price
    }

    fn liquidate_stack_units(
        &mut self,
        actor_id: &str,
        stack_id: &str,
        units: u64,
        now_ms: i64,
    ) -> i64 {
        let Some(stack) = self.inventory.stacks.get(stack_id).cloned() else {
            return 0;
        };
        if stack.owner_id != actor_id
            || !stack.is_collateral()
            || stack.qty == 0
            || !self.is_sku_tradable(&stack.sku)
        {
            return 0;
        }
        let take = units.min(stack.qty);
        if take == 0 {
            return 0;
        }
        let fvm_unit = crate::vault::pricing::stack_unit_value_cents(self, &stack.sku).max(1);
        let mut price = self.liquidation_price_cents(&stack.sku, fvm_unit);
        let basis_total = stack.cost_basis_total_cents;
        if stack.promo_purchase {
            let basis_cap = self.promo_purchase_guard_cap(basis_total)
                / i64::try_from(stack.qty.max(1)).unwrap_or(1);
            price = price.min(basis_cap);
        }
        if price <= 0 {
            return 0;
        }
        let basis_take = mul_div_sat(
            basis_total,
            i64::try_from(take).unwrap_or(i64::MAX),
            i64::try_from(stack.qty).unwrap_or(1),
        );
        let origin = if stack.origin_source.is_empty() {
            "liquidation".to_string()
        } else {
            stack.origin_source.clone()
        };
        if take == stack.qty {
            if let Some(removed) = self.inventory.stacks.remove(stack_id) {
                self.inventory
                    .on_stack_removed(&removed.id, &removed.owner_id, &removed.sku);
            }
            if let Some(account) = self.credit.accounts.get_mut(actor_id) {
                account.collateral_stacks.retain(|id| id != stack_id);
            }
        } else if let Some(stored) = self.inventory.stacks.get_mut(stack_id) {
            stored.qty -= take;
            stored.cost_basis_total_cents = stored
                .cost_basis_total_cents
                .saturating_sub(basis_take)
                .max(0);
        }
        let lock_until_ms = self.purchase_unlock_at_ms();
        let _ =
            self.record_supply_transfer(&stack.sku, take, actor_id, HOUSE_LIQUIDATION_ACTOR, None);
        let _ = self.construct_stack_with_metadata(crate::inventory::StackMintSpec {
            owner_id: HOUSE_LIQUIDATION_ACTOR.to_string(),
            sku: stack.sku.clone(),
            qty: take,
            cost_basis_total_cents: basis_take,
            source: "liquidation".to_string(),
            origin_source: origin,
            unlock_at_ms: Some(lock_until_ms),
            lock_kind: Some(LockKind::Purchase),
            lock_scope: TradePlatform::NonMarket.acquisition_lock_scope(),
            promo_purchase: stack.promo_purchase,
            ..crate::inventory::StackMintSpec::default()
        });
        self.liquidation_print(actor_id, &stack.sku, take, price, None, now_ms);
        price.saturating_mul(i64::try_from(take).unwrap_or(i64::MAX))
    }

    /// Forces liquidation of an actor's collateral when margin thresholds or
    /// grace expiry require it. Closes the loan, refunds excess proceeds,
    /// returns remaining collateral and records any uncovered shortfall as
    /// house bad debt (player balances never go negative).
    #[allow(clippy::too_many_lines)]
    pub(crate) fn credit_liquidate_actor(&mut self, actor_id: &str, now_ms: i64) {
        self.credit_accrue_actor(actor_id, self.world_time_ms);
        let Some(account) = self.credit.accounts.get(actor_id).cloned() else {
            return;
        };
        let Some(loan) = account.loan.clone() else {
            return;
        };
        let debt = loan.debt_cents();
        if debt <= 0 {
            let _ = self.credit_release_collateral(actor_id);
            if let Some(acc) = self.credit.accounts.get_mut(actor_id) {
                acc.loan = None;
            }
            if let Some(profile) = self.profile_mut(actor_id) {
                profile.debt_cents = 0;
            }
            return;
        }
        let mut proceeds = 0i64;
        let mut sold_instance_count = 0u64;
        let mut instance_ids = account.collateral_instances.clone();
        instance_ids.sort();
        for id in instance_ids {
            if proceeds >= debt {
                break;
            }
            let value = self.liquidate_instance(actor_id, &id, now_ms);
            if value > 0 {
                proceeds = proceeds.saturating_add(value);
                sold_instance_count = sold_instance_count.saturating_add(1);
                if let Some(acc) = self.credit.accounts.get_mut(actor_id) {
                    acc.collateral_instances.retain(|item| item != &id);
                }
            }
        }
        let mut stack_ids = account.collateral_stacks.clone();
        stack_ids.sort();
        for id in stack_ids {
            if proceeds >= debt {
                break;
            }
            let Some(stack) = self.inventory.stacks.get(&id).cloned() else {
                continue;
            };
            let unit_fvm = crate::vault::pricing::stack_unit_value_cents(self, &stack.sku).max(1);
            let price = self.liquidation_price_cents(&stack.sku, unit_fvm).max(1);
            let remaining = debt.saturating_sub(proceeds);
            let units_needed = u64::try_from(
                remaining
                    .saturating_add(price - 1)
                    .saturating_div(price)
                    .max(1),
            )
            .unwrap_or(u64::MAX);
            let take = units_needed.min(stack.qty);
            if take > 0 {
                let value = self.liquidate_stack_units(actor_id, &id, take, now_ms);
                proceeds = proceeds.saturating_add(value);
            }
        }
        // Credit proceeds into the wallet (refund stays) from tracked external
        // liquidation issuance, then repay debt; principal repayment returns
        // the principal to external investors so money supply stays conserved.
        if proceeds > 0 {
            let _ = crate::economy::fund_external_credit_issuance(
                self,
                actor_id,
                Wallet::Vault,
                proceeds,
                LedgerKind::LiquidationProceeds,
                Some(loan.id.clone()),
                "House Liquidation Desk proceeds",
                now_ms,
            );
        }
        let repaid = proceeds.min(debt);
        if repaid > 0 {
            let _ = self.debit_venue_wallet(
                actor_id,
                Wallet::Vault,
                repaid,
                LedgerKind::CreditRepayment,
                Some(loan.id.clone()),
                "Liquidation debt repayment",
                now_ms,
            );
        }
        let shortfall = debt.saturating_sub(repaid).max(0);
        let interest_paid = repaid.min(loan.accrued_interest_cents.max(0));
        let principal_paid = repaid.saturating_sub(interest_paid);
        crate::economy::repay_external_credit_principal(self, principal_paid);
        self.credit.house_credit_outstanding_cents = self
            .credit
            .house_credit_outstanding_cents
            .saturating_sub(principal_paid)
            .max(0);
        if interest_paid > 0 {
            crate::economy::house_collect_fee(
                self,
                interest_paid,
                Some(loan.id.clone()),
                "Credit interest",
                now_ms,
            )
            .ok();
            self.record_fee_paid(actor_id, interest_paid);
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
        self.credit.total_liquidations = self.credit.total_liquidations.saturating_add(1);
        let released = self.credit_release_collateral(actor_id);
        let account_mut = self.credit_account_mut(actor_id);
        account_mut.loan = None;
        account_mut.total_interest_paid_cents = account_mut
            .total_interest_paid_cents
            .saturating_add(interest_paid);
        account_mut.total_principal_repaid_cents = account_mut
            .total_principal_repaid_cents
            .saturating_add(principal_paid);
        account_mut.liquidation_count = account_mut.liquidation_count.saturating_add(1);
        let id = account_mut.next_history_id;
        account_mut.next_history_id = id.saturating_add(1);
        account_mut.history.push(CreditHistoryEntry {
            id,
            at_ms: now_ms,
            kind: "liquidation".to_string(),
            amount_cents: proceeds,
            ltv_bps: 0,
            loan_id: Some(loan.id.clone()),
            note: if shortfall > 0 {
                format!(
                    "Collateral liquidated; repaid {} of {}; house absorbed {} shortfall",
                    format_usd_cents(repaid),
                    format_usd_cents(debt),
                    format_usd_cents(shortfall)
                )
            } else {
                format!(
                    "Collateral liquidated; repaid {} of {}; refund {}",
                    format_usd_cents(repaid),
                    format_usd_cents(debt),
                    format_usd_cents(proceeds.saturating_sub(repaid))
                )
            },
        });
        let world_time_ms = self.world_time_ms;
        if let Some(profile) = self.profile_mut(actor_id) {
            profile.debt_cents = 0;
            profile.push_notification(
                now_ms,
                world_time_ms,
                "margin_liquidation",
                "Collateral liquidated",
                &format!(
                    "Lombard liquidated collateral to cover {} of debt (proceeds {}).",
                    format_usd_cents(debt),
                    format_usd_cents(proceeds)
                ),
            );
            profile.push_journal(
                now_ms,
                world_time_ms,
                "credit_liquidation",
                &format!("Loan {} liquidated by the House Liquidation Desk", loan.id),
            );
        }
        let _ = sold_instance_count;
        let _ = released;
        let _ = self.refresh_profile_inventory_fvm(actor_id);
        self.emit_mib(crate::mib::MibSignal::AttentionSignal {
            sku: None,
            score_bps: 4_500,
            reason: "margin_liquidation".to_string(),
            related_id: Some(actor_id.to_string()),
        });
        self.revision = self.revision.saturating_add(1);
    }
}
