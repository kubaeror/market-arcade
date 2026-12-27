//! Quiet Desk escrow, atomic private settlement, cost basis §5.6, exposure
//! updates, deterministic leaks and private ledger recording. Never emits a
//! public `TapePrint`, pedigree entry or price-impacting MIB signal on
//! settlement; leaks are the only exception.

use std::collections::BTreeMap;

use domain::enums::{LockKind, TradePlatform, Wallet};

use super::state::{
    QuietDeal, QuietDealEscrow, QuietDealSettlement, QuietDealStatus, QuietLedgerEntry,
};
use crate::error::WorldError;
use crate::ledger::LedgerKind;
use crate::venues::allocate_proportional;

/// Computes the guarded cap for the profile-given side of a pending Quiet
/// deal using the actual escrowed stack lots (promo flag/cost basis) plus
/// live give instances. Returns `0` when no promo-aware/cost-basis cap applies.
fn guarded_give_value_cap(
    world: &crate::world::World,
    deal: &QuietDeal,
    escrow: &QuietDealEscrow,
) -> i64 {
    let pct_bps = deal.give_pct_bps.max(1);
    let mut components = 0i64;
    let mut any_capped = false;
    for id in &deal.give_instances {
        let Some(instance) = world.inventory.instances.get(id) else {
            continue;
        };
        let fvm = world.venue_unit_fvm_cents(&instance.sku, Some(id)).max(1);
        let desired = crate::valuation::mul_div_sat(fvm, pct_bps, 10_000).max(1);
        let mut cap = world.automated_max_buy_price(&instance.sku, desired);
        if instance.promo_purchase {
            cap = cap.min(world.promo_purchase_guard_cap(instance.cost_basis_cents));
        }
        if cap < desired {
            any_capped = true;
        }
        components = components.saturating_add(cap);
    }
    for lot in &escrow.stack_lots {
        let fvm = world.venue_unit_fvm_cents(&lot.sku, None).max(1);
        let desired = crate::valuation::mul_div_sat(fvm, pct_bps, 10_000).max(1);
        let cap = world.automated_max_buy_price(&lot.sku, desired);
        if cap < desired {
            any_capped = true;
        }
        let qty_i = i64::try_from(lot.qty.max(1)).unwrap_or(i64::MAX);
        let full = cap.saturating_mul(qty_i);
        let lot_value = if lot.promo_purchase {
            let guarded = full.min(world.promo_purchase_guard_cap(lot.cost_basis_cents));
            if guarded < full {
                any_capped = true;
            }
            guarded
        } else {
            full
        };
        components = components.saturating_add(lot_value);
    }
    if any_capped { components.max(1) } else { 0 }
}

impl crate::world::World {
    /// Settles an accepted Quiet deal privately.
    #[allow(clippy::too_many_lines)]
    pub(super) fn settle_quiet_deal_internal(
        &mut self,
        deal_id: &str,
        now_ms: i64,
    ) -> Result<QuietDeal, WorldError> {
        let mut deal = self
            .quiet
            .deals
            .get(deal_id)
            .cloned()
            .ok_or(WorldError::QuietDealNotFound)?;
        let profile_id = deal.profile_id.clone();
        let counterparty = self
            .quiet
            .counterparties
            .get(&deal.counterparty_id)
            .cloned()
            .ok_or_else(|| WorldError::InvalidQuietDeal("counterparty missing".to_string()))?;
        let counterparty_actor = counterparty.actor_id.clone();
        let escrow = deal.escrow.clone().ok_or_else(|| {
            WorldError::InvalidQuietDeal("deal has no escrow to settle".to_string())
        })?;
        let effective_topup = deal.effective_profile_topup_cents();
        let original_topup = deal.profile_topup_cents;
        let extra_topup = effective_topup.saturating_sub(original_topup).max(0);
        let profile_balance = self.venue_balance(&profile_id, Wallet::Vault);
        if profile_balance < extra_topup {
            return Err(WorldError::InsufficientFunds {
                required_cents: extra_topup,
                available_cents: profile_balance,
            });
        }
        let cut_paid_by_profile = deal.initiator != "counterparty";
        // Validate tradability of every transferred item (defense in depth
        // for legacy escrowed deals) before any mutation.
        for id in deal
            .give_instances
            .iter()
            .chain(deal.receive_instances.iter())
        {
            let Some(instance) = self.inventory.instances.get(id) else {
                return Err(WorldError::InstanceNotFound {
                    instance_id: id.clone(),
                });
            };
            self.ensure_sku_tradable(&instance.sku)?;
        }
        for line in deal.give_stacks.iter().chain(deal.receive_stacks.iter()) {
            self.ensure_sku_tradable(&line.sku)?;
        }
        // Validate received items from counterparty before mutation.
        for id in &deal.receive_instances {
            let instance =
                self.inventory
                    .instances
                    .get(id)
                    .ok_or_else(|| WorldError::InstanceNotFound {
                        instance_id: id.clone(),
                    })?;
            self.ensure_sku_tradable(&instance.sku)?;
            if instance.owner_id != counterparty_actor
                || instance.is_escrowed()
                || instance.is_locked_for(self.world_time_ms, TradePlatform::NonMarket)
            {
                return Err(WorldError::QuietLimit(format!(
                    "counterparty item `{id}` is unavailable"
                )));
            }
        }
        let mut receive_stack_totals = BTreeMap::<String, u64>::new();
        for line in &deal.receive_stacks {
            *receive_stack_totals.entry(line.sku.clone()).or_insert(0) += line.qty;
        }
        for (sku, qty) in &receive_stack_totals {
            let _ = self.plan_sell_for(
                TradePlatform::NonMarket,
                &counterparty_actor,
                sku,
                true,
                *qty,
                None,
            )?;
        }
        // Defense in depth for legacy pending deals: settlement must not trust
        // stored pre-guard values. Recompute the promo-aware/permament cost
        // basis guards for both sides, cap promo-purchased give payouts to the
        // guarded value, and reject legacy non-indication terms that no longer
        // meet the counterparty valuation.
        let stored_give_value = deal.give_value_cents;
        let give_guard = guarded_give_value_cap(self, &deal, &escrow);
        if give_guard > 0 {
            deal.give_value_cents = deal.give_value_cents.min(give_guard);
        }
        let receive_guard = super::plan_helpers::promo_aware_line_value_cents(
            self,
            &counterparty_actor,
            &deal.receive_instances,
            &deal.receive_stacks,
            deal.receive_pct_bps,
        );
        if receive_guard > 0 {
            deal.receive_value_cents = deal.receive_value_cents.min(receive_guard);
        }
        let give_value_delta = stored_give_value.saturating_sub(deal.give_value_cents);
        if deal.indication_id.is_some() {
            // Firm indication payouts (Bid counter-party top-up) are solely the
            // value of the given items, so a legacy stored top-up can never
            // exceed the guarded give value.
            deal.counterparty_topup_cents = deal
                .counterparty_topup_cents
                .min(deal.give_value_cents)
                .max(0);
        } else if give_value_delta > 0 {
            deal.counterparty_topup_cents = deal
                .counterparty_topup_cents
                .saturating_sub(give_value_delta)
                .max(0);
            let penalty = self.quiet_exposure_state(&profile_id).penalty_bps.max(0);
            let margin = counterparty.archetype.margin_bps().saturating_add(penalty);
            let gives = deal
                .receive_value_cents
                .saturating_add(deal.counterparty_topup_cents);
            let receives = deal.give_value_cents.saturating_add(effective_topup);
            let required = crate::valuation::mul_div_sat(gives, 10_000 + margin, 10_000);
            if receives < required {
                return Err(WorldError::QuietLimit(
                    "legacy quiet deal terms exceed promo purchase guard".to_string(),
                ));
            }
        }
        let counterparty_required =
            deal.counterparty_topup_cents
                .saturating_add(if cut_paid_by_profile {
                    0
                } else {
                    deal.cut_cents
                });
        let counterparty_balance = self.venue_balance(&counterparty_actor, Wallet::Vault);
        if counterparty_balance < counterparty_required {
            return Err(WorldError::QuietLimit(
                "counterparty liquidity is insufficient".to_string(),
            ));
        }
        let escrow_required = original_topup.saturating_add(if cut_paid_by_profile {
            deal.cut_cents
        } else {
            0
        });
        if escrow.locked_cash_cents < escrow_required {
            return Err(WorldError::InvalidQuietDeal(
                "escrowed cash does not cover the deal".to_string(),
            ));
        }
        let mut sku_units = Self::quiet_sku_units(&deal);
        for id in deal
            .give_instances
            .iter()
            .chain(deal.receive_instances.iter())
        {
            if let Some(instance) = self.inventory.instances.get(id) {
                *sku_units.entry(instance.sku.clone()).or_insert(0) += 1;
            }
        }

        // --- Cash ---------------------------------------------------------
        // Release the consumed escrow back to the payer, then move every cash
        // leg through explicit existing accounts so recipients are credited
        // immediately and the house receives only its explicit cut.
        let consume_amount = escrow_required;
        if self.profile(&profile_id).is_some() {
            let escrow_balance = self
                .profile(&profile_id)
                .map_or(0, |profile| profile.escrow.vault_cents);
            if escrow_balance < consume_amount {
                return Err(WorldError::InvalidQuietDeal(
                    "escrow cash mismatch".to_string(),
                ));
            }
            self.release_profile_vault_escrow(
                &profile_id,
                consume_amount,
                LedgerKind::QuietSettlement,
                Some(deal.id.clone()),
                "Quiet deal escrow release",
                now_ms,
            );
        } else {
            crate::economy::credit_existing_account(
                self,
                &profile_id,
                Wallet::Vault,
                consume_amount,
                LedgerKind::QuietSettlement,
                Some(deal.id.clone()),
                "Quiet deal escrow release",
                now_ms,
            )?;
        }
        let deal_ref = Some(deal.id.clone());
        if original_topup > 0 {
            crate::economy::post_transfer(
                self,
                &profile_id,
                &counterparty_actor,
                Wallet::Vault,
                original_topup,
                LedgerKind::QuietSettlement,
                deal_ref.clone(),
                "Quiet deal top-up",
                now_ms,
            )?;
        }
        if extra_topup > 0 {
            crate::economy::post_transfer(
                self,
                &profile_id,
                &counterparty_actor,
                Wallet::Vault,
                extra_topup,
                LedgerKind::QuietSettlement,
                deal_ref.clone(),
                "Quiet deal counter top-up",
                now_ms,
            )?;
        }
        if deal.cut_cents > 0 {
            let cut_payer = if cut_paid_by_profile {
                profile_id.as_str()
            } else {
                counterparty_actor.as_str()
            };
            crate::economy::post_fee_to_house(
                self,
                cut_payer,
                Wallet::Vault,
                deal.cut_cents,
                deal_ref.clone(),
                "Quiet Desk cut",
                now_ms,
            )?;
        }
        if deal.counterparty_topup_cents > 0 {
            crate::economy::post_transfer(
                self,
                &counterparty_actor,
                &profile_id,
                Wallet::Vault,
                deal.counterparty_topup_cents,
                LedgerKind::QuietSettlement,
                deal_ref,
                "Quiet deal top-up",
                now_ms,
            )?;
        }

        // --- Cost basis pools --------------------------------------------
        let give_value = deal.give_value_cents;
        let profile_cut = if cut_paid_by_profile {
            deal.cut_cents
        } else {
            0
        };
        let cost_pool = give_value
            .saturating_add(effective_topup)
            .saturating_add(profile_cut)
            .saturating_sub(deal.counterparty_topup_cents);
        let (basis_pool, cash_income_cents) = if cost_pool < 0 {
            (0, -cost_pool)
        } else {
            (cost_pool, 0)
        };

        // --- Transfer profile-given items to counterparty ----------------
        let mut give_weights = Vec::new();
        for id in &deal.give_instances {
            let sku = self
                .inventory
                .instances
                .get(id)
                .map_or_else(String::new, |instance| instance.sku.clone());
            give_weights.push(self.venue_unit_fvm_cents(&sku, Some(id)));
        }
        for line in &deal.give_stacks {
            give_weights.push(
                self.venue_unit_fvm_cents(&line.sku, None)
                    .saturating_mul(i64::try_from(line.qty).unwrap_or(i64::MAX)),
            );
        }
        let give_allocs = allocate_proportional(give_value, &give_weights);
        let unlock_at_ms = self.purchase_unlock_at_ms();
        let mut basis_given = 0i64;
        let mut sold_sources: Vec<String> = Vec::new();
        let marker = format!("quiet:{}", deal.id);
        let mut give_stack_promo_by_sku = BTreeMap::<String, bool>::new();
        for lot in &escrow.stack_lots {
            let entry = give_stack_promo_by_sku
                .entry(lot.sku.clone())
                .or_insert(false);
            *entry = *entry || lot.promo_purchase;
        }
        for (index, id) in deal.give_instances.iter().enumerate() {
            let alloc = give_allocs.get(index).copied().unwrap_or(0);
            let old_owner = self
                .inventory
                .instances
                .get(id)
                .map(|instance| instance.owner_id.clone());
            let give_sku = self
                .inventory
                .instances
                .get(id)
                .map_or_default(|instance| instance.sku.clone());
            if let Some(old_owner) = old_owner.as_deref()
                && old_owner != counterparty_actor
            {
                self.record_supply_transfer(
                    &give_sku,
                    1,
                    old_owner,
                    &counterparty_actor,
                    Some(id),
                )?;
            }
            let Some(instance) = self.inventory.instances.get_mut(id) else {
                return Err(WorldError::InstanceNotFound {
                    instance_id: id.clone(),
                });
            };
            if instance.escrow_order_id.as_deref() == Some(marker.as_str()) {
                instance.escrow_order_id = None;
            }
            let origin = instance.effective_origin_source().to_string();
            if !origin.is_empty() && !sold_sources.contains(&origin) {
                sold_sources.push(origin);
            }
            basis_given = basis_given.saturating_add(instance.cost_basis_cents);
            instance.preserve_origin_before_transfer();
            instance.owner_id.clone_from(&counterparty_actor);
            instance.acquired_at_ms = now_ms.max(self.world_time_ms);
            instance.apply_trade_lock(
                Some(unlock_at_ms),
                Some(LockKind::Purchase),
                TradePlatform::NonMarket.acquisition_lock_scope(),
            );
            instance.cost_basis_cents = alloc;
            instance.source = "quiet".to_string();
            instance.locker_id = None;
            if let Some(old_owner) = old_owner {
                self.inventory.on_instance_owner_changed(id, &old_owner);
            }
        }
        let instance_count = deal.give_instances.len();
        for (index, lot) in escrow.stack_lots.iter().enumerate() {
            let alloc = give_allocs
                .get(instance_count + index)
                .copied()
                .unwrap_or(0);
            basis_given = basis_given.saturating_add(lot.cost_basis_cents);
            let origin = if lot.origin_source.is_empty() {
                "quiet"
            } else {
                lot.origin_source.as_str()
            };
            if !sold_sources.iter().any(|source| source == origin) {
                sold_sources.push(origin.to_string());
            }
            if lot.qty > 0 {
                let promo_purchase = give_stack_promo_by_sku
                    .get(&lot.sku)
                    .copied()
                    .unwrap_or(lot.promo_purchase);
                self.transfer_stack_with_metadata(
                    &profile_id,
                    crate::inventory::StackMintSpec {
                        owner_id: counterparty_actor.clone(),
                        sku: lot.sku.clone(),
                        qty: lot.qty,
                        cost_basis_total_cents: alloc,
                        source: "quiet".to_string(),
                        origin_source: origin.to_string(),
                        unlock_at_ms: Some(unlock_at_ms),
                        lock_kind: Some(LockKind::Purchase),
                        lock_scope: TradePlatform::NonMarket.acquisition_lock_scope(),
                        acquired_at_ms: Some(self.world_time_ms),
                        promo_purchase,
                        ..crate::inventory::StackMintSpec::default()
                    },
                )?;
            }
        }

        // --- Transfer counterparty-given items to profile ----------------
        let mut receive_weights = Vec::new();
        for id in &deal.receive_instances {
            let sku = self
                .inventory
                .instances
                .get(id)
                .map_or_else(String::new, |instance| instance.sku.clone());
            receive_weights.push(self.venue_unit_fvm_cents(&sku, Some(id)));
        }
        for line in &deal.receive_stacks {
            receive_weights.push(
                self.venue_unit_fvm_cents(&line.sku, None)
                    .saturating_mul(i64::try_from(line.qty).unwrap_or(i64::MAX)),
            );
        }
        let receive_allocs = allocate_proportional(basis_pool, &receive_weights);
        let mut allocated_basis_total = 0i64;
        for (index, id) in deal.receive_instances.iter().enumerate() {
            let alloc = receive_allocs.get(index).copied().unwrap_or(0);
            allocated_basis_total = allocated_basis_total.saturating_add(alloc);
            let old_owner = self
                .inventory
                .instances
                .get(id)
                .map(|instance| instance.owner_id.clone());
            let receive_sku = self
                .inventory
                .instances
                .get(id)
                .map_or_default(|instance| instance.sku.clone());
            if let Some(old_owner) = old_owner.as_deref()
                && old_owner != profile_id
            {
                self.record_supply_transfer(&receive_sku, 1, old_owner, &profile_id, Some(id))?;
            }
            let Some(instance) = self.inventory.instances.get_mut(id) else {
                return Err(WorldError::InstanceNotFound {
                    instance_id: id.clone(),
                });
            };
            instance.preserve_origin_before_transfer();
            instance.owner_id.clone_from(&profile_id);
            instance.escrow_order_id = None;
            instance.acquired_at_ms = self.world_time_ms;
            instance.apply_trade_lock(
                Some(unlock_at_ms),
                Some(LockKind::Purchase),
                TradePlatform::NonMarket.acquisition_lock_scope(),
            );
            instance.cost_basis_cents = alloc;
            instance.source = "quiet".to_string();
            instance.locker_id = None;
            if let Some(old_owner) = old_owner {
                self.inventory.on_instance_owner_changed(id, &old_owner);
            }
            if self.profile(&profile_id).is_some() {
                let _ = self.auto_file_instance(&profile_id, id);
            }
        }
        let receive_instance_count = deal.receive_instances.len();
        for (index, line) in deal.receive_stacks.iter().enumerate() {
            let alloc = receive_allocs
                .get(receive_instance_count + index)
                .copied()
                .unwrap_or(0);
            allocated_basis_total = allocated_basis_total.saturating_add(alloc);
            let plan = self.plan_sell_for(
                TradePlatform::NonMarket,
                &counterparty_actor,
                &line.sku,
                true,
                line.qty,
                None,
            )?;
            let takes = match plan {
                crate::inventory::SellPlan::Stacks(takes) => takes,
                crate::inventory::SellPlan::Instances(_) => Vec::new(),
            };
            let promo_purchase = takes.iter().any(|take| {
                self.inventory
                    .stacks
                    .get(&take.stack_id)
                    .is_some_and(|stack| stack.promo_purchase)
            });
            let lots = self.apply_stack_plan(&counterparty_actor, &line.sku, &takes)?;
            let origin = lots
                .first()
                .map(|lot| lot.origin_source.as_str())
                .filter(|origin| !origin.is_empty())
                .unwrap_or("quiet");
            self.transfer_stack_with_metadata(
                &counterparty_actor,
                crate::inventory::StackMintSpec {
                    owner_id: profile_id.clone(),
                    sku: line.sku.clone(),
                    qty: line.qty,
                    cost_basis_total_cents: alloc,
                    source: "quiet".to_string(),
                    origin_source: origin.to_string(),
                    unlock_at_ms: Some(unlock_at_ms),
                    lock_kind: Some(LockKind::Purchase),
                    lock_scope: TradePlatform::NonMarket.acquisition_lock_scope(),
                    acquired_at_ms: Some(self.world_time_ms),
                    promo_purchase,
                    ..crate::inventory::StackMintSpec::default()
                },
            )?;
        }
        let realized_pnl_cents = give_value.saturating_sub(basis_given);

        // --- Depth usage --------------------------------------------------
        let day = u64::try_from(self.world_time_ms.div_euclid(86_400_000)).unwrap_or(0);
        for (sku, qty) in &sku_units {
            let key = format!("{}|{}|{sku}|{day}", deal.profile_id, deal.counterparty_id);
            let entry = self.quiet.depth_usage.entry(key).or_insert(0);
            *entry = entry.saturating_add(*qty);
        }
        // --- Indication depth --------------------------------------------
        if let Some(ind_id) = &deal.indication_id {
            let receive_qty = u64::try_from(deal.receive_instances.len())
                .unwrap_or(u64::MAX)
                .saturating_add(deal.receive_stacks.iter().map(|line| line.qty).sum::<u64>());
            let give_qty = u64::try_from(deal.give_instances.len())
                .unwrap_or(u64::MAX)
                .saturating_add(deal.give_stacks.iter().map(|line| line.qty).sum::<u64>());
            let qty = receive_qty.max(give_qty);
            if let Some(indication) = self.quiet.indications.get_mut(ind_id) {
                indication.qty_remaining = indication.qty_remaining.saturating_sub(qty);
            }
        }

        let (exposure_before, exposure_after, leak_id, leak_tier_key) =
            self.resolve_quiet_leak(&profile_id, &counterparty, &deal);
        let profile_cut = if cut_paid_by_profile {
            deal.cut_cents
        } else {
            0
        };
        let counterparty_cut = deal.cut_cents.saturating_sub(profile_cut);
        let profile_balance_delta_cents = deal
            .counterparty_topup_cents
            .saturating_sub(effective_topup)
            .saturating_sub(profile_cut);
        let counterparty_balance_delta_cents = effective_topup
            .saturating_sub(deal.counterparty_topup_cents)
            .saturating_sub(counterparty_cut);
        let counterparty_label = deal.label.clone();
        let settlement = QuietDealSettlement {
            deal_id: deal.id.clone(),
            give_fvm_cents: deal.give_fvm_cents,
            receive_fvm_cents: deal.receive_fvm_cents,
            give_value_cents: give_value,
            receive_value_cents: deal.receive_value_cents,
            cut_cents: deal.cut_cents,
            profile_topup_cents: effective_topup,
            counterparty_topup_cents: deal.counterparty_topup_cents,
            realized_pnl_cents,
            cash_income_cents,
            received_cost_basis_cents: allocated_basis_total,
            exposure_after,
            leak_id: leak_id.clone(),
            counterparty_label: Some(counterparty_label.clone()),
            profile_balance_delta_cents: Some(profile_balance_delta_cents),
            counterparty_balance_delta_cents: Some(counterparty_balance_delta_cents),
            settled_at_ms: self.world_time_ms,
        };
        let ledger_serial = self.quiet.next_ledger_serial;
        self.quiet.next_ledger_serial = ledger_serial.saturating_add(1);
        let give_instance_summaries = self.quiet_instance_summaries(&deal.give_instances);
        let receive_instance_summaries = self.quiet_instance_summaries(&deal.receive_instances);
        self.quiet.ledger.push(QuietLedgerEntry {
            id: format!("qled_{ledger_serial:06}"),
            deal_id: deal.id.clone(),
            profile_id: profile_id.clone(),
            counterparty_id: deal.counterparty_id.clone(),
            label: deal.label.clone(),
            archetype: deal.archetype,
            initiator: deal.initiator.clone(),
            give_instances: deal.give_instances.clone(),
            give_instance_summaries,
            give_stacks: deal.give_stacks.clone(),
            receive_instances: deal.receive_instances.clone(),
            receive_instance_summaries,
            receive_stacks: deal.receive_stacks.clone(),
            give_fvm_cents: deal.give_fvm_cents,
            receive_fvm_cents: deal.receive_fvm_cents,
            give_value_cents: deal.give_value_cents,
            receive_value_cents: deal.receive_value_cents,
            give_pct_bps: deal.give_pct_bps,
            receive_pct_bps: deal.receive_pct_bps,
            cut_bps: deal.cut_bps,
            cut_cents: deal.cut_cents,
            profile_topup_cents: effective_topup,
            counterparty_topup_cents: deal.counterparty_topup_cents,
            realized_pnl_cents,
            cash_income_cents,
            received_cost_basis_cents: allocated_basis_total,
            exposure_before,
            exposure_after,
            leaked: leak_id.is_some(),
            leak_tier: leak_tier_key,
            leaked_at_ms: if leak_id.is_some() {
                Some(self.world_time_ms)
            } else {
                None
            },
            counterparty_label: Some(counterparty_label),
            profile_balance_delta_cents: Some(profile_balance_delta_cents),
            counterparty_balance_delta_cents: Some(counterparty_balance_delta_cents),
            at_ms: self.world_time_ms,
        });
        if self.quiet.ledger.len() > 1_000 {
            let overflow = self.quiet.ledger.len() - 1_000;
            self.quiet.ledger.drain(0..overflow);
        }
        deal.status = QuietDealStatus::Settled;
        deal.escrow = None;
        deal.counter_profile_topup_cents = None;
        deal.decline_reason = None;
        deal.settlement = Some(settlement);
        self.quiet.deals.insert(deal.id.clone(), deal.clone());
        let previous_suppression = self.suppress_progression_mib;
        self.suppress_progression_mib = true;
        if self.profile(&profile_id).is_some() {
            use crate::progression::events::ProgressEvent;
            use domain::enums::ObjectiveKind;
            let leaked = leak_id.is_some();
            let total_value = give_value.saturating_add(deal.receive_value_cents);
            let mut quiet = ProgressEvent::new(ObjectiveKind::QuietTrade, 1);
            quiet.venue = Some("quiet".to_string());
            quiet.source = Some("quiet".to_string());
            quiet.contact = Some("cipher_nowak".to_string());
            quiet.leaked = leaked;
            quiet.value_cents = total_value;
            quiet.at_ms = Some(now_ms);
            self.record_progress_event(&profile_id, quiet);
            if sold_sources.is_empty() {
                sold_sources.push("quiet".to_string());
            }
            let mut profit = ProgressEvent::new(ObjectiveKind::RealizedProfit, 1);
            profit.venue = Some("quiet".to_string());
            profit.source = sold_sources.first().cloned();
            profit.sources.clone_from(&sold_sources);
            profit.realized_cents = realized_pnl_cents;
            profit.at_ms = Some(now_ms);
            self.record_progress_event(&profile_id, profit);
            let _ = crate::progression::armory::earn_profile_xp(
                self,
                &profile_id,
                "trade",
                crate::progression::armory::XP_VAULT_TRADE,
                now_ms,
            );
            crate::progression::contacts::grant_service_trust(
                self,
                &profile_id,
                domain::enums::ContactId::CipherNowak,
                crate::progression::contacts::TRUST_XP_QUIET_TRADE,
                "quiet_trade",
                now_ms,
            );
        }
        self.suppress_progression_mib = previous_suppression;
        if self.profile(&profile_id).is_some() {
            let _ = self.refresh_profile_inventory_fvm(&profile_id);
        }
        self.revision = self.revision.saturating_add(1);
        Ok(deal)
    }
}
