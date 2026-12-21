//! Atomic cart checkout execution with conflict rejection, balance debit,
//! stock transfer, cost basis allocation, purchase locks and ledger/tape
//! records.

use super::{CheckoutRequest, CheckoutResult, CheckoutStackResult};
use crate::error::WorldError;
use crate::ledger::LedgerKind;
use crate::market::OrderSide;
use crate::mib::MibSignal;
use crate::vault::state::HOUSE_RETAIL_ACTOR;
use domain::enums::{LockKind, Venue, Wallet};

impl crate::world::World {
    /// Executes a checkout atomically: validates current stock/prices/promos/
    /// balance, rejects structured conflicts unless `accept_changed` is true,
    /// debits Vault Balance, transfers stock, allocates cost basis, applies
    /// purchase locks, records ledger/tape/MIB and auto-files acquisitions.
    ///
    /// # Errors
    ///
    /// Returns structured conflict, out-of-stock, funds or validation errors;
    /// state is unchanged on failure.
    #[allow(clippy::too_many_lines)]
    pub fn execute_checkout(
        &mut self,
        profile_id: &str,
        request: &CheckoutRequest,
        now_ms: i64,
    ) -> Result<CheckoutResult, WorldError> {
        let preview = self.preview_checkout(profile_id, request)?;
        if !preview.changed_lines.is_empty() && !request.accept_changed {
            return Err(WorldError::VaultCheckoutConflict {
                changed_lines: preview.changed_lines,
                new_total_cents: preview.total_cents,
            });
        }
        if !preview.all_available
            && let Some(line) = preview.lines.iter().find(|line| !line.valid)
        {
            return Err(WorldError::VaultOutOfStock {
                sku: line.sku.clone(),
                requested: line.qty,
                available: line.available,
            });
        }
        if preview.total_cents <= 0 && !preview.lines.is_empty() {
            return Err(WorldError::InvalidAmount(
                "checkout total must be positive".to_string(),
            ));
        }
        let balance_before = self.venue_balance(profile_id, domain::Wallet::Vault);
        if balance_before < preview.total_cents {
            return Err(WorldError::InsufficientFunds {
                required_cents: preview.total_cents,
                available_cents: balance_before,
            });
        }
        let mut stack_plans = std::collections::BTreeMap::new();
        for line in &preview.lines {
            if line.kind == "stack" {
                let plan = self.plan_sell(HOUSE_RETAIL_ACTOR, &line.sku, true, line.qty, None)?;
                stack_plans.insert(line.index, plan);
            }
        }
        let lock_until_ms = self.purchase_unlock_at_ms();
        self.debit_venue_wallet(
            profile_id,
            Wallet::Vault,
            preview.total_cents,
            LedgerKind::VaultPurchase,
            Some("vault_checkout".to_string()),
            "VAULT730 checkout",
            now_ms,
        )?;
        let balance_after = self.venue_balance(profile_id, Wallet::Vault);
        let ledger_entry_id = if self.profile(profile_id).is_some() {
            self.next_ledger_id.saturating_sub(1)
        } else {
            0
        };
        let mut purchased_instances = Vec::new();
        let mut purchased_stacks = Vec::new();
        let mut mutated_skus = std::collections::BTreeSet::new();
        let mut progress_lines: Vec<(String, i64, bool)> = Vec::new();
        for line in &preview.lines {
            let sku = line.sku.clone();
            mutated_skus.insert(sku.clone());
            let qty = line.qty;
            let line_total = line.line_total_cents;
            if line.kind == "instance" {
                let instance_id = line
                    .instance_id
                    .clone()
                    .ok_or_else(|| WorldError::InvalidQty("missing instance id".to_string()))?;
                let house_basis = {
                    let instance = self.inventory.instances.get(&instance_id).ok_or_else(|| {
                        WorldError::InstanceNotFound {
                            instance_id: instance_id.clone(),
                        }
                    })?;
                    if instance.owner_id != HOUSE_RETAIL_ACTOR {
                        return Err(WorldError::VaultOutOfStock {
                            sku: sku.clone(),
                            requested: 1,
                            available: 0,
                        });
                    }
                    instance.cost_basis_cents
                };
                let old_owner = self
                    .inventory
                    .instances
                    .get(&instance_id)
                    .map(|instance| instance.owner_id.clone());
                if let Some(instance) = self.inventory.instances.get_mut(&instance_id) {
                    instance.owner_id = profile_id.to_string();
                    instance.escrow_order_id = None;
                    instance.acquired_at_ms = self.world_time_ms;
                    instance.unlock_at_ms = Some(lock_until_ms);
                    instance.lock_kind = Some(LockKind::Purchase);
                    instance.cost_basis_cents = line.unit_price_cents;
                    instance.preserve_origin_before_transfer();
                    instance.source = "vault".to_string();
                    instance.locker_id = None;
                    instance.promo_purchase = line.promo_id.is_some();
                }
                if let Some(old_owner) = old_owner {
                    self.inventory
                        .on_instance_owner_changed(&instance_id, &old_owner);
                }
                let _ = self.record_public_trade_pedigree(
                    &instance_id,
                    Venue::VaultRetail,
                    line.unit_price_cents,
                    profile_id,
                    HOUSE_RETAIL_ACTOR,
                );
                self.auto_file_instance(profile_id, &instance_id);
                self.vault_adjust_stock(&sku, -1);
                if let Some(promo_id) = &line.promo_id {
                    self.consume_vault_promo(promo_id, 1);
                }
                let _ = self.record_venue_print(
                    &sku,
                    qty,
                    line.unit_price_cents,
                    line_total,
                    Venue::VaultRetail,
                    profile_id,
                    HOUSE_RETAIL_ACTOR,
                    OrderSide::Buy,
                    line.promo_id.clone().map(|id| vec![id]).unwrap_or_default(),
                    0,
                    now_ms,
                )?;
                self.house_record_sale(line.unit_price_cents, house_basis, qty);
                self.emit_mib(MibSignal::SupplyChange {
                    sku: sku.clone(),
                    delta_qty: -i64::try_from(qty).unwrap_or(i64::MAX),
                    source: "vault_retail".to_string(),
                    related_id: Some(instance_id.clone()),
                });
                self.record_vault_sale_sample(&sku, qty);
                self.record_vault_price_history(
                    &sku,
                    line.unit_price_cents,
                    None,
                    line.promo_id.clone(),
                );
                progress_lines.push((sku.clone(), line_total, line.promo_id.is_some()));
                purchased_instances.push(instance_id);
            } else {
                let plan = stack_plans.remove(&line.index).ok_or_else(|| {
                    WorldError::InsufficientItems {
                        sku: sku.clone(),
                        requested: qty,
                        available: 0,
                    }
                })?;
                let takes = match &plan {
                    crate::inventory::SellPlan::Stacks(takes) => takes.clone(),
                    crate::inventory::SellPlan::Instances(_) => Vec::new(),
                };
                let house_basis: i64 = takes
                    .iter()
                    .map(|take| take.cost_basis_cents)
                    .fold(0i64, i64::saturating_add);
                let stack_origin = takes
                    .first()
                    .and_then(|take| self.inventory.stacks.get(&take.stack_id))
                    .map_or_else(String::new, |stack| {
                        stack.effective_origin_source().to_string()
                    });
                self.apply_stack_plan(HOUSE_RETAIL_ACTOR, &sku, &takes)?;
                let origin = if stack_origin.is_empty() {
                    "vault"
                } else {
                    stack_origin.as_str()
                };
                let stack_id = self.mint_stack_with_origin(
                    profile_id,
                    &sku,
                    qty,
                    line_total,
                    "vault",
                    origin,
                    Some(lock_until_ms),
                    Some(LockKind::Purchase),
                )?;
                if line.promo_id.is_some()
                    && let Some(stack) = self.inventory.stacks.get_mut(&stack_id)
                {
                    stack.promo_purchase = true;
                }
                self.auto_file_stack(profile_id, &stack_id);
                self.vault_adjust_stock(&sku, -i64::try_from(qty).unwrap_or(i64::MAX));
                if let Some(promo_id) = &line.promo_id {
                    self.consume_vault_promo(promo_id, qty);
                }
                let _ = self.record_venue_print(
                    &sku,
                    qty,
                    line.unit_price_cents,
                    line_total,
                    Venue::VaultRetail,
                    profile_id,
                    HOUSE_RETAIL_ACTOR,
                    OrderSide::Buy,
                    line.promo_id.clone().map(|id| vec![id]).unwrap_or_default(),
                    0,
                    now_ms,
                )?;
                self.house_record_sale(line_total, house_basis, qty);
                self.emit_mib(MibSignal::SupplyChange {
                    sku: sku.clone(),
                    delta_qty: -i64::try_from(qty).unwrap_or(i64::MAX),
                    source: "vault_retail".to_string(),
                    related_id: Some(stack_id.clone()),
                });
                self.record_vault_sale_sample(&sku, qty);
                self.record_vault_price_history(
                    &sku,
                    line.unit_price_cents,
                    None,
                    line.promo_id.clone(),
                );
                progress_lines.push((sku.clone(), line_total, line.promo_id.is_some()));
                purchased_stacks.push(CheckoutStackResult {
                    stack_id,
                    sku,
                    qty,
                    unit_price_cents: line.unit_price_cents,
                    total_cents: line_total,
                });
            }
        }
        {
            use crate::progression::events::ProgressEvent;
            use domain::enums::ObjectiveKind;
            for (sku, total_cents, promo) in &progress_lines {
                let mut purchase = ProgressEvent::new(ObjectiveKind::VaultPurchase, 1);
                purchase.sku = Some(sku.clone());
                purchase.venue = Some("vault_retail".to_string());
                purchase.source = Some("vault".to_string());
                purchase.promo = *promo;
                purchase.value_cents = *total_cents;
                purchase.at_ms = Some(now_ms);
                self.record_progress_event(profile_id, purchase);
                let mut trade = ProgressEvent::new(ObjectiveKind::TradeCount, 1);
                trade.sku = Some(sku.clone());
                trade.venue = Some("vault_retail".to_string());
                trade.source = Some("vault".to_string());
                trade.value_cents = *total_cents;
                trade.at_ms = Some(now_ms);
                self.record_progress_event(profile_id, trade);
                let mut volume = ProgressEvent::new(ObjectiveKind::TradeVolume, 1);
                volume.sku = Some(sku.clone());
                volume.venue = Some("vault_retail".to_string());
                volume.source = Some("vault".to_string());
                volume.value_cents = *total_cents;
                volume.at_ms = Some(now_ms);
                self.record_progress_event(profile_id, volume);
            }
            let _ = crate::progression::armory::earn_profile_xp(
                self,
                profile_id,
                "trade",
                crate::progression::armory::XP_VAULT_TRADE,
                now_ms,
            );
            crate::progression::contacts::grant_service_trust(
                self,
                profile_id,
                domain::enums::ContactId::MinaPark,
                crate::progression::contacts::TRUST_XP_VAULT_TRADE,
                "vault_checkout",
                now_ms,
            );
        }
        let mut mutated_categories = std::collections::BTreeSet::new();
        for sku in mutated_skus {
            self.refresh_vault_intake_sku(&sku, self.world_time_ms);
            if let Some(meta) = self.catalog.sku(&sku) {
                mutated_categories.insert(meta.category.clone());
            }
        }
        for category in mutated_categories {
            let _ = self.refresh_vault_category_state(&category);
        }
        let _ = self.refresh_profile_inventory_fvm(profile_id);
        {
            let world_time_ms = self.world_time_ms;
            if let Some(profile) = self.profile_mut(profile_id) {
                profile.push_notification(
                    now_ms,
                    world_time_ms,
                    "vault_purchase",
                    "VAULT730 purchase complete",
                    &format!(
                        "Paid {} cents for {} item(s); Vault Balance {} cents.",
                        preview.total_cents, preview.item_count, balance_after
                    ),
                );
                profile.push_journal(
                    now_ms,
                    world_time_ms,
                    "vault_purchase",
                    &format!("VAULT730 checkout: {} cents", preview.total_cents),
                );
            }
        }
        self.revision = self.revision.saturating_add(1);
        Ok(CheckoutResult {
            purchased_instances,
            purchased_stacks,
            total_cents: preview.total_cents,
            balance_after_cents: balance_after,
            ledger_entry_id,
            lock_until_ms,
            item_count: preview.item_count,
            message: format!("Purchased {} item(s)", preview.item_count),
        })
    }
}
