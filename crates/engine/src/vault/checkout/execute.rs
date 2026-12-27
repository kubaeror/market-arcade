//! Atomic cart checkout execution with conflict rejection, balance debit,
//! stock transfer, cost basis allocation, purchase locks and ledger/tape
//! records.

use super::{CheckoutRequest, CheckoutResult, CheckoutStackResult};
use crate::error::WorldError;
use crate::ledger::LedgerKind;
use crate::market::OrderSide;
use crate::mib::MibSignal;
use crate::vault::offers::{
    VAULT_OFFER_SOURCE, VAULT_TREASURY_SOURCE, VaultCheckoutSelection, vault_offer_id_for_instance,
};
use crate::vault::state::{HOUSE_RETAIL_ACTOR, HOUSE_TREASURY_ACTOR};
use crate::vault::virtual_stock::parse_virtual_instance_id;
use domain::enums::{LockKind, TradePlatform, Venue, Wallet};
use domain::format_usd_cents;

struct StackPlan {
    takes: Vec<crate::inventory::StackTake>,
    virtual_qty: u64,
}

struct BulkPlan {
    offers: Vec<crate::inventory::ItemInstance>,
}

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
        self.execute_checkout_with_selection(
            profile_id,
            request,
            &VaultCheckoutSelection::default(),
            now_ms,
        )
    }

    /// Executes checkout with additive T36 offer selection/guards.
    ///
    /// # Errors
    ///
    /// Returns the same validation/conflict errors as [`World::execute_checkout`]
    /// plus `vault_offer_stale` selection conflicts.
    #[allow(clippy::too_many_lines)]
    pub fn execute_checkout_with_selection(
        &mut self,
        profile_id: &str,
        request: &CheckoutRequest,
        selection: &VaultCheckoutSelection,
        now_ms: i64,
    ) -> Result<CheckoutResult, WorldError> {
        self.ensure_actor_can_act(profile_id)?;
        let preview = self.preview_checkout_with_selection(profile_id, request, selection)?;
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
        {
            let mut skus = std::collections::BTreeSet::new();
            for line in &request.items {
                if let Some(sku) = &line.sku {
                    skus.insert(sku.clone());
                } else if let Some(instance_id) = &line.instance_id {
                    if let Some(instance) = self.inventory.instances.get(instance_id) {
                        skus.insert(instance.sku.clone());
                    } else if let Some((sku, _)) = parse_virtual_instance_id(instance_id) {
                        skus.insert(sku.to_string());
                    }
                }
            }
            for sku in skus {
                self.ensure_vault_house_supply(&sku)?;
            }
        }
        let reserved_instance_ids: std::collections::BTreeSet<String> = preview
            .lines
            .iter()
            .filter(|line| line.kind == "instance")
            .filter_map(|line| line.instance_id.clone())
            .collect();
        let mut used_offer_ids: std::collections::BTreeSet<String> =
            std::collections::BTreeSet::new();
        let mut stack_plans = std::collections::BTreeMap::new();
        let mut bulk_plans = std::collections::BTreeMap::new();
        let mut purchased_offer_ids: Vec<u32> = Vec::new();
        for line in &preview.lines {
            if line.kind == "stack" {
                let plan = if self.vault_virtual_stock_enabled() {
                    let (takes, virtual_qty) = self.vault_stack_supply_plan(&line.sku, line.qty)?;
                    StackPlan { takes, virtual_qty }
                } else {
                    let takes = match self.plan_sell_house(
                        HOUSE_RETAIL_ACTOR,
                        &line.sku,
                        true,
                        line.qty,
                        None,
                    )? {
                        crate::inventory::SellPlan::Stacks(takes) => takes,
                        crate::inventory::SellPlan::Instances(_) => Vec::new(),
                    };
                    StackPlan {
                        takes,
                        virtual_qty: 0,
                    }
                };
                stack_plans.insert(line.index, plan);
            } else if line.kind == "bulk" {
                let mut offers: Vec<_> = self
                    .vault_available_offer_instances_at(&line.sku, self.world_time_ms)
                    .into_iter()
                    .filter(|offer| {
                        !reserved_instance_ids.contains(&offer.id)
                            && !used_offer_ids.contains(&offer.id)
                    })
                    .collect();
                if line.selected_offer_ids.is_empty() {
                    // Default selection is cheapest-ask first.
                    offers.sort_by(|a, b| {
                        let price_a =
                            crate::vault::pricing::instance_quote(self, a, Some(profile_id))
                                .map_or(i64::MAX, |quote| quote.sale_cents);
                        let price_b =
                            crate::vault::pricing::instance_quote(self, b, Some(profile_id))
                                .map_or(i64::MAX, |quote| quote.sale_cents);
                        price_a.cmp(&price_b).then_with(|| a.id.cmp(&b.id))
                    });
                } else {
                    let mut selected = Vec::new();
                    for offer_id in &line.selected_offer_ids {
                        let Some(instance) = offers
                            .iter()
                            .find(|offer| vault_offer_id_for_instance(&offer.id) == *offer_id)
                            .cloned()
                        else {
                            return Err(WorldError::VaultOfferStale {
                                offer_id: *offer_id,
                                reason: "unknown_offer".to_string(),
                            });
                        };
                        selected.push(instance);
                    }
                    offers = selected;
                }
                let available = u64::try_from(offers.len()).unwrap_or(u64::MAX);
                if available < line.qty {
                    return Err(WorldError::VaultOutOfStock {
                        sku: line.sku.clone(),
                        requested: line.qty,
                        available,
                    });
                }
                let take = usize::try_from(line.qty).unwrap_or(usize::MAX);
                let selected: Vec<_> = offers.into_iter().take(take).collect();
                for offer in &selected {
                    used_offer_ids.insert(offer.id.clone());
                }
                bulk_plans.insert(line.index, BulkPlan { offers: selected });
            }
        }
        // Prevalidate every ledger transfer for all checkout lines on a ledger
        // clone before any balance/cash or inventory mutation starts, so a
        // ledger failure can never leave cash moved or stacks removed.
        {
            let mut next_ledger = self.supply_ledger.clone();
            let to_bucket = self.supply_owner_bucket(profile_id);
            let house_bucket = self.supply_owner_bucket(HOUSE_RETAIL_ACTOR);
            for line in &preview.lines {
                match line.kind.as_str() {
                    "instance" => {
                        let instance_id = line.instance_id.clone().ok_or_else(|| {
                            WorldError::InvalidQty("missing instance id".to_string())
                        })?;
                        if !self.inventory.instances.contains_key(&instance_id) {
                            return Err(WorldError::VaultOutOfStock {
                                sku: line.sku.clone(),
                                requested: 1,
                                available: 0,
                            });
                        }
                        let owner_id = self
                            .inventory
                            .instances
                            .get(&instance_id)
                            .map(|instance| instance.owner_id.clone())
                            .ok_or_else(|| WorldError::VaultOutOfStock {
                                sku: line.sku.clone(),
                                requested: 1,
                                available: 0,
                            })?;
                        let from_bucket = self.supply_owner_bucket(&owner_id);
                        next_ledger
                            .record_transfer(
                                &line.sku,
                                1,
                                from_bucket,
                                to_bucket,
                                Some(&instance_id),
                            )
                            .map_err(WorldError::from)?;
                    }
                    "bulk" => {
                        let plan = bulk_plans.get(&line.index).ok_or_else(|| {
                            WorldError::VaultOutOfStock {
                                sku: line.sku.clone(),
                                requested: line.qty,
                                available: 0,
                            }
                        })?;
                        for offer in &plan.offers {
                            if !self.inventory.instances.contains_key(&offer.id) {
                                return Err(WorldError::VaultOutOfStock {
                                    sku: line.sku.clone(),
                                    requested: line.qty,
                                    available: 0,
                                });
                            }
                            next_ledger
                                .record_transfer(
                                    &line.sku,
                                    1,
                                    house_bucket,
                                    to_bucket,
                                    Some(&offer.id),
                                )
                                .map_err(WorldError::from)?;
                        }
                    }
                    "stack" => {
                        let plan = stack_plans.get(&line.index).ok_or_else(|| {
                            WorldError::InsufficientItems {
                                sku: line.sku.clone(),
                                requested: line.qty,
                                available: 0,
                            }
                        })?;
                        if plan.virtual_qty > 0 {
                            return Err(WorldError::VaultOutOfStock {
                                sku: line.sku.clone(),
                                requested: line.qty,
                                available: 0,
                            });
                        }
                        let taken = plan
                            .takes
                            .iter()
                            .map(|take| take.qty)
                            .try_fold(0_u64, u64::checked_add)
                            .ok_or_else(|| {
                                WorldError::InvalidQty("stack plan quantity overflow".to_string())
                            })?;
                        if taken != line.qty {
                            return Err(WorldError::VaultOutOfStock {
                                sku: line.sku.clone(),
                                requested: line.qty,
                                available: taken,
                            });
                        }
                        next_ledger
                            .record_transfer(&line.sku, line.qty, house_bucket, to_bucket, None)
                            .map_err(WorldError::from)?;
                    }
                    _ => {}
                }
            }
        }
        let lock_until_ms = self.purchase_unlock_at_ms();
        if preview.total_cents > 0 {
            crate::economy::post_transfer(
                self,
                profile_id,
                crate::vault::state::HOUSE_TREASURY_ACTOR,
                Wallet::Vault,
                preview.total_cents,
                LedgerKind::VaultPurchase,
                Some("vault_checkout".to_string()),
                "VAULT730 checkout",
                now_ms,
            )?;
        }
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
                        WorldError::VaultOutOfStock {
                            sku: sku.clone(),
                            requested: 1,
                            available: 0,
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
                let baseline_slot = self
                    .inventory
                    .instances
                    .get(&instance_id)
                    .filter(|instance| self.vault_is_lazy_baseline_instance(instance))
                    .and_then(|_| parse_virtual_instance_id(&instance_id))
                    .map(|(_, slot)| slot);
                let old_owner = self
                    .inventory
                    .instances
                    .get(&instance_id)
                    .map(|instance| instance.owner_id.clone());
                if let Some(old_owner_id) = old_owner.as_deref() {
                    self.record_supply_transfer(
                        &sku,
                        1,
                        old_owner_id,
                        profile_id,
                        Some(&instance_id),
                    )?;
                }
                if let Some(instance) = self.inventory.instances.get_mut(&instance_id) {
                    instance.owner_id = profile_id.to_string();
                    instance.escrow_order_id = None;
                    instance.collateral_id = None;
                    instance.acquired_at_ms = self.world_time_ms;
                    instance.apply_trade_lock(
                        Some(lock_until_ms),
                        Some(LockKind::Purchase),
                        TradePlatform::NonMarket.acquisition_lock_scope(),
                    );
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
                self.vault_adjust_stock(&sku, -1);
                if let Some(slot) = baseline_slot {
                    self.vault_mark_offer_slot_sold(&sku, slot);
                }
                let purchased_id = instance_id;
                let _ = self.record_public_trade_pedigree(
                    &purchased_id,
                    Venue::VaultRetail,
                    line.unit_price_cents,
                    profile_id,
                    HOUSE_RETAIL_ACTOR,
                );
                self.auto_file_instance(profile_id, &purchased_id);
                if let Some(promo_id) = &line.promo_id {
                    self.consume_vault_promo(promo_id, 1);
                }
                let _ = self.record_venue_print_with_reference_impact(
                    &sku,
                    qty,
                    line.unit_price_cents,
                    line_total,
                    Venue::VaultRetail,
                    profile_id,
                    HOUSE_RETAIL_ACTOR,
                    OrderSide::Buy,
                    line.promo_id.clone().map_or_else(Vec::new, |id| vec![id]),
                    0,
                    line.promo_id.is_none(),
                    now_ms,
                )?;
                self.house_record_sale(line.unit_price_cents, house_basis.max(1), qty);
                self.emit_mib(MibSignal::SupplyChange {
                    sku: sku.clone(),
                    delta_qty: -i64::try_from(qty).unwrap_or(i64::MAX),
                    source: "vault_retail".to_string(),
                    related_id: Some(purchased_id.clone()),
                });
                self.record_vault_sale_sample(&sku, qty);
                self.record_vault_price_history(
                    &sku,
                    line.unit_price_cents,
                    None,
                    line.promo_id.clone(),
                );
                progress_lines.push((sku.clone(), line_total, line.promo_id.is_some()));
                purchased_offer_ids.extend(line.selected_offer_ids.iter().copied());
                purchased_instances.push(purchased_id);
            } else if line.kind == "bulk" {
                let plan =
                    bulk_plans
                        .remove(&line.index)
                        .ok_or_else(|| WorldError::VaultOutOfStock {
                            sku: sku.clone(),
                            requested: qty,
                            available: 0,
                        })?;
                let promo_purchase = line.promo_id.is_some();
                let mut house_basis = 0i64;
                let mut first_purchased_id: Option<String> = None;
                for offer in plan.offers {
                    let instance_id = offer.id.clone();
                    purchased_offer_ids.push(vault_offer_id_for_instance(&instance_id));
                    let baseline_slot = self
                        .inventory
                        .instances
                        .get(&instance_id)
                        .filter(|instance| {
                            instance.owner_id == HOUSE_RETAIL_ACTOR
                                && !instance.is_escrowed()
                                && !instance
                                    .is_locked_for(self.world_time_ms, TradePlatform::NonMarket)
                        })
                        .ok_or_else(|| WorldError::VaultOutOfStock {
                            sku: sku.clone(),
                            requested: qty,
                            available: 0,
                        })
                        .and_then(|instance| {
                            if self.vault_is_lazy_baseline_instance(instance) {
                                parse_virtual_instance_id(&instance_id)
                                    .map(|(_, slot)| Some(slot))
                                    .ok_or_else(|| WorldError::InstanceNotFound {
                                        instance_id: instance_id.clone(),
                                    })
                            } else {
                                Ok(None)
                            }
                        })?;
                    let basis = {
                        let instance =
                            self.inventory.instances.get(&instance_id).ok_or_else(|| {
                                WorldError::InstanceNotFound {
                                    instance_id: instance_id.clone(),
                                }
                            })?;
                        instance.cost_basis_cents
                    };
                    let old_owner = self
                        .inventory
                        .instances
                        .get(&instance_id)
                        .map(|instance| instance.owner_id.clone());
                    if let Some(old_owner_id) = old_owner.as_deref() {
                        self.record_supply_transfer(
                            &sku,
                            1,
                            old_owner_id,
                            profile_id,
                            Some(&instance_id),
                        )?;
                    }
                    if let Some(instance) = self.inventory.instances.get_mut(&instance_id) {
                        instance.owner_id = profile_id.to_string();
                        instance.escrow_order_id = None;
                        instance.collateral_id = None;
                        instance.acquired_at_ms = self.world_time_ms;
                        instance.apply_trade_lock(
                            Some(lock_until_ms),
                            Some(LockKind::Purchase),
                            TradePlatform::NonMarket.acquisition_lock_scope(),
                        );
                        instance.cost_basis_cents = line.unit_price_cents;
                        instance.preserve_origin_before_transfer();
                        instance.source = "vault".to_string();
                        instance.locker_id = None;
                        instance.promo_purchase = promo_purchase;
                    }
                    if let Some(old_owner) = old_owner {
                        self.inventory
                            .on_instance_owner_changed(&instance_id, &old_owner);
                    }
                    self.vault_adjust_stock(&sku, -1);
                    if let Some(slot) = baseline_slot {
                        self.vault_mark_offer_slot_sold(&sku, slot);
                    }
                    house_basis = house_basis.saturating_add(basis.max(0));
                    let purchased_id = instance_id;
                    let _ = self.record_public_trade_pedigree(
                        &purchased_id,
                        Venue::VaultRetail,
                        line.unit_price_cents,
                        profile_id,
                        HOUSE_RETAIL_ACTOR,
                    );
                    self.auto_file_instance(profile_id, &purchased_id);
                    if first_purchased_id.is_none() {
                        first_purchased_id = Some(purchased_id.clone());
                    }
                    purchased_instances.push(purchased_id);
                }
                if let Some(promo_id) = &line.promo_id {
                    self.consume_vault_promo(promo_id, qty);
                }
                let _ = self.record_venue_print_with_reference_impact(
                    &sku,
                    qty,
                    line.unit_price_cents,
                    line_total,
                    Venue::VaultRetail,
                    profile_id,
                    HOUSE_RETAIL_ACTOR,
                    OrderSide::Buy,
                    line.promo_id.clone().map_or_else(Vec::new, |id| vec![id]),
                    0,
                    line.promo_id.is_none(),
                    now_ms,
                )?;
                self.house_record_sale(line_total, house_basis.max(1), qty);
                self.emit_mib(MibSignal::SupplyChange {
                    sku: sku.clone(),
                    delta_qty: -i64::try_from(qty).unwrap_or(i64::MAX),
                    source: "vault_retail".to_string(),
                    related_id: first_purchased_id,
                });
                self.record_vault_sale_sample(&sku, qty);
                self.record_vault_price_history(
                    &sku,
                    line.unit_price_cents,
                    None,
                    line.promo_id.clone(),
                );
                progress_lines.push((sku.clone(), line_total, line.promo_id.is_some()));
            } else {
                let plan = stack_plans.remove(&line.index).ok_or_else(|| {
                    WorldError::InsufficientItems {
                        sku: sku.clone(),
                        requested: qty,
                        available: 0,
                    }
                })?;
                let takes = plan.takes;
                let virtual_qty = plan.virtual_qty;
                let baseline_qty = takes
                    .iter()
                    .filter_map(|take| {
                        self.inventory
                            .stacks
                            .get(&take.stack_id)
                            .map(|stack| (stack, take.qty))
                    })
                    .filter(|(stack, _)| self.vault_is_lazy_baseline_stack(stack))
                    .map(|(_, qty)| qty)
                    .fold(0u64, u64::saturating_add);
                let seed_price = self
                    .catalog
                    .sku(&sku)
                    .map_or(1, |meta| meta.seed_price_cents.max(1));
                let house_basis: i64 = takes
                    .iter()
                    .map(|take| take.cost_basis_cents)
                    .fold(0i64, i64::saturating_add)
                    .saturating_add(
                        i64::try_from(virtual_qty)
                            .unwrap_or(i64::MAX)
                            .saturating_mul(seed_price),
                    );
                let stack_origin = takes
                    .first()
                    .and_then(|take| self.inventory.stacks.get(&take.stack_id))
                    .map_or_else(
                        || {
                            if virtual_qty > 0 {
                                "vault_initial".to_string()
                            } else {
                                String::new()
                            }
                        },
                        |stack| stack.effective_origin_source().to_string(),
                    );
                let origin = if stack_origin.is_empty() {
                    "vault"
                } else {
                    stack_origin.as_str()
                };
                let locker_id = self.resolve_auto_file_stack_locker(profile_id, &sku, "vault");
                let (stack_id, _lots) = self.deliver_stack_sale_plan_with_metadata(
                    HOUSE_RETAIL_ACTOR,
                    &sku,
                    &takes,
                    crate::inventory::StackMintSpec {
                        owner_id: profile_id.to_string(),
                        sku: sku.clone(),
                        qty,
                        cost_basis_total_cents: line_total,
                        source: "vault".to_string(),
                        origin_source: origin.to_string(),
                        unlock_at_ms: Some(lock_until_ms),
                        lock_kind: Some(LockKind::Purchase),
                        lock_scope: TradePlatform::NonMarket.acquisition_lock_scope(),
                        locker_id,
                        promo_purchase: line.promo_id.is_some(),
                        ..crate::inventory::StackMintSpec::default()
                    },
                )?;
                self.vault_record_virtual_stack_sale(&sku, baseline_qty);
                self.vault_adjust_stock(&sku, -i64::try_from(qty).unwrap_or(i64::MAX));
                if let Some(promo_id) = &line.promo_id {
                    self.consume_vault_promo(promo_id, qty);
                }
                let _ = self.record_venue_print_with_reference_impact(
                    &sku,
                    qty,
                    line.unit_price_cents,
                    line_total,
                    Venue::VaultRetail,
                    profile_id,
                    HOUSE_RETAIL_ACTOR,
                    OrderSide::Buy,
                    line.promo_id.clone().map_or_else(Vec::new, |id| vec![id]),
                    0,
                    line.promo_id.is_none(),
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
                purchased_offer_ids.extend(line.selected_offer_ids.iter().copied());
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
                        "Paid {} for {} item(s); Vault Balance {}.",
                        format_usd_cents(preview.total_cents),
                        preview.item_count,
                        format_usd_cents(balance_after)
                    ),
                );
                profile.push_journal(
                    now_ms,
                    world_time_ms,
                    "vault_purchase",
                    &format!(
                        "VAULT730 checkout: {}",
                        format_usd_cents(preview.total_cents)
                    ),
                );
            }
        }
        self.revision = self.revision.saturating_add(1);
        let counterparty_label = crate::economy::public_actor_label(self, HOUSE_TREASURY_ACTOR);
        let offer_owner_label = crate::economy::public_actor_label(self, HOUSE_RETAIL_ACTOR);
        Ok(CheckoutResult {
            purchased_instances,
            purchased_stacks,
            total_cents: preview.total_cents,
            balance_before_cents: balance_before,
            balance_after_cents: balance_after,
            ledger_entry_id,
            lock_until_ms,
            item_count: preview.item_count,
            message: format!("Purchased {} item(s)", preview.item_count),
            counterparty_label: Some(counterparty_label),
            profile_balance_delta_cents: Some(preview.total_cents.saturating_neg()),
            counterparty_balance_delta_cents: Some(preview.total_cents),
            purchased_offer_ids,
            counterparty_actor_id: Some(HOUSE_TREASURY_ACTOR.to_string()),
            counterparty_source: Some(VAULT_TREASURY_SOURCE.to_string()),
            offer_owner_actor_id: Some(HOUSE_RETAIL_ACTOR.to_string()),
            offer_owner_label: Some(offer_owner_label),
            offer_source: Some(VAULT_OFFER_SOURCE.to_string()),
        })
    }
}
