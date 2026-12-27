//! OTC execution, history and tape printing.

use domain::enums::{LockKind, TradePlatform, Venue};

use super::{OtcExecution, OtcQuoteRequest, OtcTradeRecord, available_instances};
use crate::error::WorldError;
use crate::ledger::LedgerKind;
use crate::market::OrderSide;
use crate::venues::allocate_proportional;

impl crate::world::World {
    /// Executes an OTC block trade atomically via a transactional clone;
    /// emits public `OTC` tape prints. Any failure leaves state unchanged.
    ///
    /// # Errors
    ///
    /// Returns structured contact/limit/funds/items errors.
    pub fn execute_otc(
        &mut self,
        profile_id: &str,
        request: &OtcQuoteRequest,
        now_ms: i64,
    ) -> Result<OtcExecution, WorldError> {
        self.ensure_actor_can_act(profile_id)?;
        self.execute_otc_inner(profile_id, request, now_ms)
    }

    #[allow(clippy::too_many_lines)]
    fn execute_otc_inner(
        &mut self,
        profile_id: &str,
        request: &OtcQuoteRequest,
        now_ms: i64,
    ) -> Result<OtcExecution, WorldError> {
        let (resolved, quote) = self.compute_otc_quote(profile_id, request)?;
        if let Some(reason) = &quote.reason {
            if reason.contains("outside negotiated band") {
                return Err(WorldError::OtcPriceOutOfRange);
            }
            if reason.contains("below minimum") || reason.contains("above maximum") {
                return Err(WorldError::OtcMinTicket);
            }
            if reason.contains("desk has only") || reason.contains("profile has only") {
                return Err(WorldError::OtcLimit(reason.clone()));
            }
            if reason.contains("insufficient funds") {
                return Err(WorldError::InsufficientFunds {
                    required_cents: quote.buy_debit_cents,
                    available_cents: quote.wallet_balance_cents,
                });
            }
            return Err(WorldError::OtcLimit(reason.clone()));
        }
        self.ensure_sku_tradable(&request.sku)?;
        let meta = self
            .catalog
            .sku(&request.sku)
            .cloned()
            .ok_or_else(|| WorldError::InvalidSku(request.sku.clone()))?;
        let wallet = resolved.wallet;
        let desk_actor = resolved.info.actor_id.clone();
        let side = quote.side.clone();
        if !self.market.seeds.contains_key(&request.sku) {
            return Err(WorldError::InvalidSku(request.sku.clone()));
        }
        let item_owner = if side == "buy" {
            desk_actor.as_str()
        } else {
            profile_id
        };
        if meta.stackable {
            let _ = self.plan_sell_for(
                TradePlatform::NonMarket,
                item_owner,
                &request.sku,
                true,
                request.qty,
                None,
            )?;
        } else {
            let available = available_instances(self, item_owner, &request.sku).len();
            let qty = usize::try_from(request.qty).unwrap_or(usize::MAX);
            if available < qty {
                return Err(WorldError::InsufficientItems {
                    sku: request.sku.clone(),
                    requested: request.qty,
                    available: u64::try_from(available).unwrap_or(u64::MAX),
                });
            }
        }
        let trade_serial = self.otc.next_trade_serial;
        self.otc.next_trade_serial = trade_serial.saturating_add(1);
        let trade_id = format!("otc_{trade_serial:06}");
        let unlock_at_ms = self.purchase_unlock_at_ms();
        let mut tape_ids = Vec::new();
        let mut received_instance_ids = Vec::new();
        let mut realized_pnl_cents = 0i64;
        let mut sold_sources: Vec<String> = Vec::new();
        let gross = quote.gross_cents;
        let fee = quote.fee_cents;

        if side == "buy" {
            // Profile buys from the desk; desk gives items, profile pays.
            self.debit_venue_wallet(
                profile_id,
                wallet,
                gross,
                LedgerKind::OtcSettlement,
                Some(trade_id.clone()),
                "OTC block purchase",
                now_ms,
            )?;
            if fee > 0 {
                self.debit_venue_wallet(
                    profile_id,
                    wallet,
                    fee,
                    LedgerKind::Fee,
                    Some(trade_id.clone()),
                    "OTC commission",
                    now_ms,
                )?;
                crate::economy::house_collect_fee(
                    self,
                    fee,
                    Some(trade_id.clone()),
                    "OTC commission",
                    now_ms,
                )?;
                self.record_fee_paid(profile_id, fee);
            }
            self.credit_venue_wallet(
                &desk_actor,
                wallet,
                gross,
                LedgerKind::OtcSettlement,
                Some(trade_id.clone()),
                "OTC block sale",
                now_ms,
            );
            if meta.stackable {
                let plan = self.plan_sell_for(
                    TradePlatform::NonMarket,
                    &desk_actor,
                    &request.sku,
                    true,
                    request.qty,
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
                let lots = self.apply_stack_plan(&desk_actor, &request.sku, &takes)?;
                let origin = lots
                    .first()
                    .map(|lot| lot.origin_source.as_str())
                    .filter(|origin| !origin.is_empty())
                    .unwrap_or("otc");
                self.transfer_stack_with_metadata(
                    &desk_actor,
                    crate::inventory::StackMintSpec {
                        owner_id: profile_id.to_string(),
                        sku: request.sku.clone(),
                        qty: request.qty,
                        cost_basis_total_cents: gross.saturating_add(fee),
                        source: "otc".to_string(),
                        origin_source: origin.to_string(),
                        unlock_at_ms: Some(unlock_at_ms),
                        lock_kind: Some(LockKind::Purchase),
                        lock_scope: TradePlatform::NonMarket.acquisition_lock_scope(),
                        acquired_at_ms: Some(self.world_time_ms),
                        promo_purchase,
                        ..crate::inventory::StackMintSpec::default()
                    },
                )?;
            } else {
                let ids = available_instances(self, &desk_actor, &request.sku);
                let qty = usize::try_from(request.qty).unwrap_or(usize::MAX);
                let selected: Vec<String> = ids.into_iter().take(qty).collect();
                if selected.len() != qty {
                    return Err(WorldError::InsufficientItems {
                        sku: request.sku.clone(),
                        requested: request.qty,
                        available: u64::try_from(selected.len()).unwrap_or(0),
                    });
                }
                let weights = selected
                    .iter()
                    .map(|id| self.venue_unit_fvm_cents(&request.sku, Some(id)))
                    .collect::<Vec<_>>();
                let allocations = allocate_proportional(gross.saturating_add(fee), &weights);
                for (index, id) in selected.iter().enumerate() {
                    let basis = allocations.get(index).copied().unwrap_or(0);
                    let old_owner = self
                        .inventory
                        .instances
                        .get(id)
                        .map(|instance| instance.owner_id.clone());
                    if let Some(old_owner) = old_owner.as_deref()
                        && old_owner != profile_id
                    {
                        self.record_supply_transfer(
                            &request.sku,
                            1,
                            old_owner,
                            profile_id,
                            Some(id),
                        )?;
                    }
                    {
                        let instance = self.inventory.instances.get_mut(id).ok_or_else(|| {
                            WorldError::InstanceNotFound {
                                instance_id: id.clone(),
                            }
                        })?;
                        instance.preserve_origin_before_transfer();
                        instance.owner_id = profile_id.to_string();
                        instance.escrow_order_id = None;
                        instance.acquired_at_ms = self.world_time_ms;
                        instance.apply_trade_lock(
                            Some(unlock_at_ms),
                            Some(LockKind::Purchase),
                            TradePlatform::NonMarket.acquisition_lock_scope(),
                        );
                        instance.cost_basis_cents = basis;
                        instance.source = "otc".to_string();
                        instance.locker_id = None;
                    }
                    if let Some(old_owner) = old_owner {
                        self.inventory.on_instance_owner_changed(id, &old_owner);
                    }
                    let _ = self.record_public_trade_pedigree(
                        id,
                        Venue::Otc,
                        quote.unit_price_cents,
                        profile_id,
                        &desk_actor,
                    );
                    let _ = self.auto_file_instance(profile_id, id);
                    received_instance_ids.push(id.clone());
                }
            }
            let entry = self.print_secondary_fill(
                &request.sku,
                request.qty,
                gross,
                Venue::Otc,
                profile_id,
                &desk_actor,
                OrderSide::Buy,
                vec![trade_id.clone()],
                fee,
                now_ms,
            )?;
            tape_ids.push(entry.id);
        } else {
            // Profile sells to the desk; desk pays gross, profile pays fee.
            let mut basis_given = 0i64;
            if meta.stackable {
                let plan = self.plan_sell_for(
                    TradePlatform::NonMarket,
                    profile_id,
                    &request.sku,
                    true,
                    request.qty,
                    None,
                )?;
                if let crate::inventory::SellPlan::Stacks(takes) = &plan {
                    basis_given = takes.iter().map(|take| take.cost_basis_cents).sum();
                }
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
                let lots = self.apply_stack_plan(profile_id, &request.sku, &takes)?;
                let origin = lots
                    .first()
                    .map(|lot| lot.origin_source.as_str())
                    .filter(|origin| !origin.is_empty())
                    .or_else(|| sold_sources.first().map(String::as_str))
                    .unwrap_or("otc");
                self.transfer_stack_with_metadata(
                    profile_id,
                    crate::inventory::StackMintSpec {
                        owner_id: desk_actor.clone(),
                        sku: request.sku.clone(),
                        qty: request.qty,
                        cost_basis_total_cents: gross,
                        source: "otc".to_string(),
                        origin_source: origin.to_string(),
                        unlock_at_ms: Some(unlock_at_ms),
                        lock_kind: Some(LockKind::Purchase),
                        lock_scope: TradePlatform::NonMarket.acquisition_lock_scope(),
                        acquired_at_ms: Some(self.world_time_ms),
                        promo_purchase,
                        ..crate::inventory::StackMintSpec::default()
                    },
                )?;
            } else {
                let ids = available_instances(self, profile_id, &request.sku);
                let qty = usize::try_from(request.qty).unwrap_or(usize::MAX);
                let selected: Vec<String> = ids.into_iter().take(qty).collect();
                if selected.len() != qty {
                    return Err(WorldError::InsufficientItems {
                        sku: request.sku.clone(),
                        requested: request.qty,
                        available: u64::try_from(selected.len()).unwrap_or(0),
                    });
                }
                if let Some(cap) = self.promo_purchase_unit_cap_for_instances(&selected)
                    && quote.unit_price_cents > cap
                {
                    return Err(WorldError::OtcPriceOutOfRange);
                }
                for id in &selected {
                    let basis = self
                        .inventory
                        .instances
                        .get(id)
                        .map_or(0, |instance| instance.cost_basis_cents);
                    if let Some(instance) = self.inventory.instances.get(id) {
                        let source = instance.effective_origin_source().to_string();
                        if !source.is_empty() && !sold_sources.contains(&source) {
                            sold_sources.push(source);
                        }
                    }
                    basis_given = basis_given.saturating_add(basis);
                    let old_owner = self
                        .inventory
                        .instances
                        .get(id)
                        .map(|instance| instance.owner_id.clone());
                    if let Some(old_owner) = old_owner.as_deref()
                        && old_owner != desk_actor
                    {
                        self.record_supply_transfer(
                            &request.sku,
                            1,
                            old_owner,
                            &desk_actor,
                            Some(id),
                        )?;
                    }
                    {
                        let instance = self.inventory.instances.get_mut(id).ok_or_else(|| {
                            WorldError::InstanceNotFound {
                                instance_id: id.clone(),
                            }
                        })?;
                        instance.preserve_origin_before_transfer();
                        instance.owner_id.clone_from(&desk_actor);
                        instance.escrow_order_id = None;
                        instance.acquired_at_ms = self.world_time_ms;
                        instance.apply_trade_lock(
                            Some(unlock_at_ms),
                            Some(LockKind::Purchase),
                            TradePlatform::NonMarket.acquisition_lock_scope(),
                        );
                        instance.cost_basis_cents = quote.unit_price_cents;
                        instance.source = "otc".to_string();
                        instance.locker_id = None;
                    }
                    if let Some(old_owner) = old_owner {
                        self.inventory.on_instance_owner_changed(id, &old_owner);
                    }
                    let _ = self.record_public_trade_pedigree(
                        id,
                        Venue::Otc,
                        quote.unit_price_cents,
                        &desk_actor,
                        profile_id,
                    );
                }
            }
            self.debit_venue_wallet(
                &desk_actor,
                wallet,
                gross,
                LedgerKind::OtcSettlement,
                Some(trade_id.clone()),
                "OTC block purchase",
                now_ms,
            )?;
            self.credit_venue_wallet(
                profile_id,
                wallet,
                gross,
                LedgerKind::OtcSettlement,
                Some(trade_id.clone()),
                "OTC block sale",
                now_ms,
            );
            if fee > 0 {
                self.debit_venue_wallet(
                    profile_id,
                    wallet,
                    fee,
                    LedgerKind::Fee,
                    Some(trade_id.clone()),
                    "OTC commission",
                    now_ms,
                )?;
                crate::economy::house_collect_fee(
                    self,
                    fee,
                    Some(trade_id.clone()),
                    "OTC commission",
                    now_ms,
                )?;
                self.record_fee_paid(profile_id, fee);
            }
            realized_pnl_cents = gross.saturating_sub(fee).saturating_sub(basis_given);
            let entry = self.print_secondary_fill(
                &request.sku,
                request.qty,
                gross,
                Venue::Otc,
                &desk_actor,
                profile_id,
                OrderSide::Sell,
                vec![trade_id.clone()],
                fee,
                now_ms,
            )?;
            tape_ids.push(entry.id);
        }
        {
            use crate::progression::events::ProgressEvent;
            use domain::enums::ObjectiveKind;
            let contact_key = quote.desk.contact.clone();
            let mut count = ProgressEvent::new(ObjectiveKind::TradeCount, 1);
            count.sku = Some(request.sku.clone());
            count.venue = Some("otc".to_string());
            count.source = Some("otc".to_string());
            count.contact = Some(contact_key.clone());
            count.value_cents = gross;
            count.at_ms = Some(now_ms);
            self.record_progress_event(profile_id, count);
            let mut volume = ProgressEvent::new(ObjectiveKind::TradeVolume, 1);
            volume.sku = Some(request.sku.clone());
            volume.venue = Some("otc".to_string());
            volume.source = Some("otc".to_string());
            volume.contact = Some(contact_key.clone());
            volume.value_cents = gross;
            volume.at_ms = Some(now_ms);
            self.record_progress_event(profile_id, volume);
            if side == "sell" {
                if sold_sources.is_empty() {
                    sold_sources.push("otc".to_string());
                }
                let mut profit = ProgressEvent::new(ObjectiveKind::RealizedProfit, 1);
                profit.sku = Some(request.sku.clone());
                profit.venue = Some("otc".to_string());
                profit.source = sold_sources.first().cloned();
                profit.sources.clone_from(&sold_sources);
                profit.contact = Some(contact_key);
                profit.realized_cents = realized_pnl_cents;
                profit.at_ms = Some(now_ms);
                self.record_progress_event(profile_id, profit);
            }
            let _ = crate::progression::armory::earn_profile_xp(
                self,
                profile_id,
                "trade",
                crate::progression::armory::XP_VAULT_TRADE,
                now_ms,
            );
            if self.profile(profile_id).is_some()
                && let Ok(contact) = domain::enums::ContactId::parse(&quote.desk.contact)
            {
                crate::progression::contacts::grant_service_trust(
                    self,
                    profile_id,
                    contact,
                    crate::progression::contacts::TRUST_XP_OTC_TRADE,
                    "otc_trade",
                    now_ms,
                );
            }
        }
        let balance_after = self.venue_balance(profile_id, wallet);
        let desk_after = self.venue_balance(&desk_actor, wallet);
        let record = OtcTradeRecord {
            id: trade_id,
            profile_id: profile_id.to_string(),
            desk: quote.desk.desk.clone(),
            desk_actor,
            side: quote.side.clone(),
            sku: request.sku.clone(),
            qty: request.qty,
            unit_price_cents: quote.unit_price_cents,
            gross_cents: gross,
            fee_bps: quote.fee_bps,
            fee_cents: fee,
            wallet: quote.desk.wallet.clone(),
            tape_ids,
            at_ms: self.world_time_ms,
        };
        self.otc.trades.push(record.clone());
        if self.otc.trades.len() > 500 {
            let overflow = self.otc.trades.len() - 500;
            self.otc.trades.drain(0..overflow);
        }
        if self.profile(profile_id).is_some() {
            let _ = self.refresh_profile_inventory_fvm(profile_id);
        }
        self.revision = self.revision.saturating_add(1);
        Ok(OtcExecution {
            trade: record,
            realized_pnl_cents,
            balance_after_cents: balance_after,
            desk_balance_after_cents: desk_after,
            received_instance_ids,
            message: "OTC block trade settled".to_string(),
        })
    }

    /// OTC trade history for one profile, newest first.
    #[must_use]
    pub fn otc_history(&self, profile_id: &str) -> Vec<OtcTradeRecord> {
        let mut items: Vec<OtcTradeRecord> = self
            .otc
            .trades
            .iter()
            .filter(|trade| trade.profile_id == profile_id)
            .cloned()
            .collect();
        items.reverse();
        items
    }
}
