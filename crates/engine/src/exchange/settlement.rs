//! Atomic Exchange settlement: items, top-ups, commission, 30m locks, cost
//! basis per design §5.6, ledger, pedigree and public Exchange tape prints.

use domain::enums::{LockKind, TradePlatform, Venue, Wallet};

use super::offer_quote::{validate_and_quote, validate_and_quote_actor};
use super::state::{ExchangeOfferRequest, ExchangeSettlement, OfferStatus};
use crate::error::WorldError;
use crate::ledger::LedgerKind;
use crate::market::OrderSide;
use crate::venues::allocate_proportional;

fn stack_basis_from_plan(_world: &crate::world::World, plan: &crate::inventory::SellPlan) -> i64 {
    match plan {
        crate::inventory::SellPlan::Stacks(takes) => {
            takes.iter().map(|take| take.cost_basis_cents).sum()
        }
        crate::inventory::SellPlan::Instances(_) => 0,
    }
}

impl crate::world::World {
    /// Settles an open Exchange offer atomically via a transactional clone;
    /// any failure leaves the world unchanged.
    ///
    /// # Errors
    ///
    /// Returns structured validation/funds/items errors.
    pub(super) fn settle_exchange_offer_internal(
        &mut self,
        offer_id: &str,
        acting_profile: &str,
        now_ms: i64,
    ) -> Result<super::state::ExchangeOffer, WorldError> {
        self.settle_exchange_offer_inner(offer_id, acting_profile, now_ms)
    }

    #[allow(clippy::too_many_lines)]
    fn settle_exchange_offer_inner(
        &mut self,
        offer_id: &str,
        _acting_profile: &str,
        now_ms: i64,
    ) -> Result<super::state::ExchangeOffer, WorldError> {
        let offer = self
            .exchange
            .offers
            .get(offer_id)
            .cloned()
            .ok_or(WorldError::OfferNotFound)?;
        let effective_topup = offer.effective_profile_topup_cents();
        let request = ExchangeOfferRequest {
            partner_id: offer.partner_id.clone(),
            give_instances: offer.profile_gives_instances.clone(),
            give_stacks: offer.profile_gives_stacks.clone(),
            receive_instances: offer.profile_receives_instances.clone(),
            receive_stacks: offer.profile_receives_stacks.clone(),
            profile_topup_cents: effective_topup,
            partner_topup_cents: offer.partner_topup_cents,
            message: offer.message.clone(),
        };
        let actor_mode = self.profile(&offer.profile_id).is_none();
        let validated = if actor_mode {
            validate_and_quote_actor(self, &offer.profile_id, &request)?
        } else {
            validate_and_quote(self, &offer.profile_id, &request)?
        };
        let preview = validated.preview;
        let partner = preview.partner.clone();
        let profile_id = offer.profile_id.clone();
        let commission = preview.commission_cents;
        // Incoming partner top-up is credited first, so the profile only needs
        // to cover the net of its own top-up + commission minus that inflow.
        let profile_required = effective_topup
            .saturating_add(commission)
            .saturating_sub(offer.partner_topup_cents)
            .max(0);
        if preview.profile_vault_balance_cents < profile_required {
            return Err(WorldError::InsufficientFunds {
                required_cents: profile_required,
                available_cents: preview.profile_vault_balance_cents,
            });
        }
        if preview.partner_vault_balance_cents < offer.partner_topup_cents {
            return Err(WorldError::InsufficientFunds {
                required_cents: offer.partner_topup_cents,
                available_cents: preview.partner_vault_balance_cents,
            });
        }
        // Preflight every fallible post-mutation lookup so settlement can run
        // without cloning the whole world.
        for id in offer
            .profile_gives_instances
            .iter()
            .chain(offer.profile_receives_instances.iter())
        {
            let Some(instance) = self.inventory.instances.get(id) else {
                return Err(WorldError::InstanceNotFound {
                    instance_id: id.clone(),
                });
            };
            if !self.market.seeds.contains_key(&instance.sku) {
                return Err(WorldError::InvalidSku(instance.sku.clone()));
            }
            self.ensure_sku_tradable(&instance.sku)?;
        }
        for line in offer
            .profile_gives_stacks
            .iter()
            .chain(offer.profile_receives_stacks.iter())
        {
            if !self.market.seeds.contains_key(&line.sku) {
                return Err(WorldError::InvalidSku(line.sku.clone()));
            }
            self.ensure_sku_tradable(&line.sku)?;
        }
        for line in &offer.profile_gives_stacks {
            let _ = self.plan_sell_for(
                TradePlatform::NonMarket,
                &profile_id,
                &line.sku,
                true,
                line.qty,
                None,
            )?;
        }
        for line in &offer.profile_receives_stacks {
            let _ = self.plan_sell_for(
                TradePlatform::NonMarket,
                &partner.actor_id,
                &line.sku,
                true,
                line.qty,
                None,
            )?;
        }
        let give_value_total = preview.profile_gives_value_cents;
        let partner_gives_value_total = preview.partner_gives_value_cents;
        let cost_pool = give_value_total + effective_topup + commission - offer.partner_topup_cents;
        let (basis_pool, cash_income_cents) = if cost_pool < 0 {
            (0, -cost_pool)
        } else {
            (cost_pool, 0)
        };
        let receive_weights: Vec<i64> = preview
            .receive_lines
            .iter()
            .map(|line| line.partner_value_cents)
            .collect();
        let receive_allocations = allocate_proportional(basis_pool, &receive_weights);
        let instance_count = offer.profile_receives_instances.len();
        let start_ledger = self.next_ledger_id;
        let settlement_ref = Some(offer.id.clone());

        // Cash movements: incoming partner top-up first (validated above),
        // then profile top-up and commission, never negative.
        if offer.partner_topup_cents > 0 {
            crate::economy::post_transfer(
                self,
                &partner.actor_id,
                &profile_id,
                Wallet::Vault,
                offer.partner_topup_cents,
                LedgerKind::ExchangeSettlement,
                settlement_ref.clone(),
                "Exchange top-up",
                now_ms,
            )?;
        }
        if effective_topup > 0 {
            crate::economy::post_transfer(
                self,
                &profile_id,
                &partner.actor_id,
                Wallet::Vault,
                effective_topup,
                LedgerKind::ExchangeSettlement,
                settlement_ref.clone(),
                "Exchange top-up",
                now_ms,
            )?;
        }
        if commission > 0 {
            crate::economy::post_fee_to_house(
                self,
                &profile_id,
                Wallet::Vault,
                commission,
                settlement_ref.clone(),
                "Exchange commission",
                now_ms,
            )?;
        }

        let unlock_at_ms = self.purchase_unlock_at_ms();
        let mut tape_ids = Vec::new();
        let mut basis_given_total = 0i64;
        let mut sold_sources: Vec<String> = Vec::new();

        // Profile gives unique instances.
        for (index, id) in offer.profile_gives_instances.iter().enumerate() {
            let value = validated.give_instance_value[index];
            let (sku, basis) = {
                let instance = self.inventory.instances.get(id).ok_or_else(|| {
                    WorldError::InstanceNotFound {
                        instance_id: id.clone(),
                    }
                })?;
                let source = instance.effective_origin_source().to_string();
                if !source.is_empty() && !sold_sources.contains(&source) {
                    sold_sources.push(source);
                }
                (instance.sku.clone(), instance.cost_basis_cents)
            };
            basis_given_total = basis_given_total.saturating_add(basis);
            let old_owner = self
                .inventory
                .instances
                .get(id)
                .map(|instance| instance.owner_id.clone());
            if let Some(old_owner) = old_owner.as_deref()
                && old_owner != partner.actor_id
            {
                self.record_supply_transfer(&sku, 1, old_owner, &partner.actor_id, Some(id))?;
            }
            {
                let instance = self.inventory.instances.get_mut(id).ok_or_else(|| {
                    WorldError::InstanceNotFound {
                        instance_id: id.clone(),
                    }
                })?;
                instance.preserve_origin_before_transfer();
                instance.owner_id.clone_from(&partner.actor_id);
                instance.escrow_order_id = None;
                instance.acquired_at_ms = self.world_time_ms;
                instance.apply_trade_lock(
                    Some(unlock_at_ms),
                    Some(LockKind::Purchase),
                    TradePlatform::NonMarket.acquisition_lock_scope(),
                );
                instance.cost_basis_cents = value;
                instance.source = "exchange".to_string();
                instance.locker_id = None;
            }
            if let Some(old_owner) = old_owner {
                self.inventory.on_instance_owner_changed(id, &old_owner);
            }
            let _ = self.record_public_trade_pedigree(
                id,
                Venue::Exchange,
                value,
                &partner.actor_id,
                &profile_id,
            );
            let entry = self.print_secondary_fill(
                &sku,
                1,
                value,
                Venue::Exchange,
                &partner.actor_id,
                &profile_id,
                OrderSide::Sell,
                vec![offer.id.clone()],
                0,
                now_ms,
            )?;
            tape_ids.push(entry.id);
        }

        // Profile gives stack lines.
        for (index, line) in offer.profile_gives_stacks.iter().enumerate() {
            let value = validated.give_stack_values[index];
            let plan = self.plan_sell_for(
                TradePlatform::NonMarket,
                &profile_id,
                &line.sku,
                true,
                line.qty,
                None,
            )?;
            basis_given_total =
                basis_given_total.saturating_add(stack_basis_from_plan(self, &plan));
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
            for take in &takes {
                if let Some(stack) = self.inventory.stacks.get(&take.stack_id) {
                    let source = stack.effective_origin_source().to_string();
                    if !source.is_empty() && !sold_sources.contains(&source) {
                        sold_sources.push(source);
                    }
                }
            }
            let lots = self.apply_stack_plan(&profile_id, &line.sku, &takes)?;
            let origin = lots
                .first()
                .map(|lot| lot.origin_source.as_str())
                .filter(|origin| !origin.is_empty())
                .or_else(|| sold_sources.first().map(String::as_str))
                .unwrap_or("exchange");
            self.transfer_stack_with_metadata(
                &profile_id,
                crate::inventory::StackMintSpec {
                    owner_id: partner.actor_id.clone(),
                    sku: line.sku.clone(),
                    qty: line.qty,
                    cost_basis_total_cents: value,
                    source: "exchange".to_string(),
                    origin_source: origin.to_string(),
                    unlock_at_ms: Some(unlock_at_ms),
                    lock_kind: Some(LockKind::Purchase),
                    lock_scope: TradePlatform::NonMarket.acquisition_lock_scope(),
                    acquired_at_ms: Some(self.world_time_ms),
                    promo_purchase,
                    ..crate::inventory::StackMintSpec::default()
                },
            )?;
            let entry = self.print_secondary_fill(
                &line.sku,
                line.qty,
                value,
                Venue::Exchange,
                &partner.actor_id,
                &profile_id,
                OrderSide::Sell,
                vec![offer.id.clone()],
                0,
                now_ms,
            )?;
            tape_ids.push(entry.id);
        }

        // Profile receives unique instances from the partner.
        let mut allocated_basis_total = 0i64;
        for (index, id) in offer.profile_receives_instances.iter().enumerate() {
            let value = validated.receive_instance_value[index];
            let basis = receive_allocations.get(index).copied().unwrap_or(0);
            allocated_basis_total = allocated_basis_total.saturating_add(basis);
            let sku = {
                let instance = self.inventory.instances.get(id).ok_or_else(|| {
                    WorldError::InstanceNotFound {
                        instance_id: id.clone(),
                    }
                })?;
                instance.sku.clone()
            };
            let old_owner = self
                .inventory
                .instances
                .get(id)
                .map(|instance| instance.owner_id.clone());
            if let Some(old_owner) = old_owner.as_deref()
                && old_owner != profile_id
            {
                self.record_supply_transfer(&sku, 1, old_owner, &profile_id, Some(id))?;
            }
            {
                let instance = self.inventory.instances.get_mut(id).ok_or_else(|| {
                    WorldError::InstanceNotFound {
                        instance_id: id.clone(),
                    }
                })?;
                instance.preserve_origin_before_transfer();
                instance.owner_id.clone_from(&profile_id);
                instance.escrow_order_id = None;
                instance.acquired_at_ms = self.world_time_ms;
                instance.apply_trade_lock(
                    Some(unlock_at_ms),
                    Some(LockKind::Purchase),
                    TradePlatform::NonMarket.acquisition_lock_scope(),
                );
                instance.cost_basis_cents = basis;
                instance.source = "exchange".to_string();
                instance.locker_id = None;
            }
            if let Some(old_owner) = old_owner {
                self.inventory.on_instance_owner_changed(id, &old_owner);
            }
            let _ = self.record_public_trade_pedigree(
                id,
                Venue::Exchange,
                value,
                &profile_id,
                &partner.actor_id,
            );
            if self.profile(&profile_id).is_some() {
                let _ = self.auto_file_instance(&profile_id, id);
            }
            let entry = self.print_secondary_fill(
                &sku,
                1,
                value,
                Venue::Exchange,
                &profile_id,
                &partner.actor_id,
                OrderSide::Buy,
                vec![offer.id.clone()],
                0,
                now_ms,
            )?;
            tape_ids.push(entry.id);
        }

        // Profile receives stack lines from the partner.
        for (index, line) in offer.profile_receives_stacks.iter().enumerate() {
            let value = validated.receive_stack_values[index];
            let allocation_index = instance_count + index;
            let basis = receive_allocations
                .get(allocation_index)
                .copied()
                .unwrap_or(0);
            allocated_basis_total = allocated_basis_total.saturating_add(basis);
            let plan = self.plan_sell_for(
                TradePlatform::NonMarket,
                &partner.actor_id,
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
            let lots = self.apply_stack_plan(&partner.actor_id, &line.sku, &takes)?;
            let origin = lots
                .first()
                .map(|lot| lot.origin_source.as_str())
                .filter(|origin| !origin.is_empty())
                .unwrap_or("exchange");
            self.transfer_stack_with_metadata(
                &partner.actor_id,
                crate::inventory::StackMintSpec {
                    owner_id: profile_id.clone(),
                    sku: line.sku.clone(),
                    qty: line.qty,
                    cost_basis_total_cents: basis,
                    source: "exchange".to_string(),
                    origin_source: origin.to_string(),
                    unlock_at_ms: Some(unlock_at_ms),
                    lock_kind: Some(LockKind::Purchase),
                    lock_scope: TradePlatform::NonMarket.acquisition_lock_scope(),
                    acquired_at_ms: Some(self.world_time_ms),
                    promo_purchase,
                    ..crate::inventory::StackMintSpec::default()
                },
            )?;
            let entry = self.print_secondary_fill(
                &line.sku,
                line.qty,
                value,
                Venue::Exchange,
                &profile_id,
                &partner.actor_id,
                OrderSide::Buy,
                vec![offer.id.clone()],
                0,
                now_ms,
            )?;
            tape_ids.push(entry.id);
        }

        let realized_pnl_cents = give_value_total.saturating_sub(basis_given_total);
        let ledger_ids: Vec<u64> = (start_ledger..self.next_ledger_id).collect();
        let profile_label = crate::economy::public_actor_label(self, &profile_id);
        let counterparty_label = crate::economy::public_actor_label(self, &partner.actor_id);
        let profile_balance_delta_cents = offer
            .partner_topup_cents
            .saturating_sub(effective_topup)
            .saturating_sub(commission);
        let counterparty_balance_delta_cents =
            effective_topup.saturating_sub(offer.partner_topup_cents);
        let settlement = ExchangeSettlement {
            offer_id: offer.id.clone(),
            given_value_cents: give_value_total,
            partner_gives_value_cents: partner_gives_value_total,
            commission_cents: commission,
            profile_topup_cents: effective_topup,
            partner_topup_cents: offer.partner_topup_cents,
            realized_pnl_cents,
            cash_income_cents,
            received_cost_basis_cents: allocated_basis_total,
            tape_ids,
            ledger_ids,
            profile_label: Some(profile_label),
            counterparty_label: Some(counterparty_label),
            profile_balance_delta_cents: Some(profile_balance_delta_cents),
            counterparty_balance_delta_cents: Some(counterparty_balance_delta_cents),
            settled_at_ms: self.world_time_ms,
        };
        let stored = self
            .exchange
            .offers
            .get_mut(offer_id)
            .ok_or(WorldError::OfferNotFound)?;
        stored.status = OfferStatus::Accepted;
        stored.decline_reason = None;
        stored.profile_topup_cents = effective_topup;
        stored.counter_profile_topup_cents = None;
        stored.commission_cents = commission;
        stored.settlement = Some(settlement);
        let result = stored.clone();
        if self.profile(&profile_id).is_some() {
            let _ = self.refresh_profile_inventory_fvm(&profile_id);
        }
        if self.profile(&partner.actor_id).is_some() {
            let _ = self.refresh_profile_inventory_fvm(&partner.actor_id);
        }
        {
            use crate::progression::events::ProgressEvent;
            use domain::enums::ObjectiveKind;
            let contact_key = if let Some(contact) = partner.contact {
                Some(contact.as_str().to_string())
            } else if partner.id == crate::venues::TRADE_DESK_PARTNER_ID {
                Some("trade_desk".to_string())
            } else {
                None
            };
            let gross = give_value_total.saturating_add(partner_gives_value_total);
            let mut trade = ProgressEvent::new(ObjectiveKind::ExchangeTrade, 1);
            trade.venue = Some("exchange".to_string());
            trade.source = Some("exchange".to_string());
            trade.contact.clone_from(&contact_key);
            trade.value_cents = gross;
            trade.at_ms = Some(now_ms);
            self.record_progress_event(&profile_id, trade);
            let mut count = ProgressEvent::new(ObjectiveKind::TradeCount, 1);
            count.venue = Some("exchange".to_string());
            count.source = Some("exchange".to_string());
            count.contact.clone_from(&contact_key);
            count.value_cents = gross;
            count.at_ms = Some(now_ms);
            self.record_progress_event(&profile_id, count);
            let mut volume = ProgressEvent::new(ObjectiveKind::TradeVolume, 1);
            volume.venue = Some("exchange".to_string());
            volume.source = Some("exchange".to_string());
            volume.contact.clone_from(&contact_key);
            volume.value_cents = gross;
            volume.at_ms = Some(now_ms);
            self.record_progress_event(&profile_id, volume);
            if sold_sources.is_empty() {
                sold_sources.push("exchange".to_string());
            }
            let mut profit = ProgressEvent::new(ObjectiveKind::RealizedProfit, 1);
            profit.venue = Some("exchange".to_string());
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
            if self.profile(&profile_id).is_some()
                && let Some(contact) = partner.contact
            {
                crate::progression::contacts::grant_service_trust(
                    self,
                    &profile_id,
                    contact,
                    crate::progression::contacts::TRUST_XP_EXCHANGE_TRADE,
                    "exchange_trade",
                    now_ms,
                );
            }
        }
        self.revision = self.revision.saturating_add(1);
        Ok(result)
    }
}
