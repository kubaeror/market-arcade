#![allow(clippy::wildcard_imports)]

use super::super::fnv1a_local;
use super::super::scheduler::{BotActionOutcome, BotOpportunityQueues};
use super::*;
use crate::quiet::{QuietDealRequest, QuietDealStatus, QuietDecision};
use domain::enums::TradePlatform;

impl World {
    pub(crate) fn bot_circle_venue_action(
        &mut self,
        firm: &BotFirm,
        now_ms: i64,
    ) -> BotActionOutcome {
        if !firm.is_active() {
            return BotActionOutcome::Skipped;
        }
        if self.bot_circle_certify_activity(firm, now_ms) {
            BotActionOutcome::Success
        } else {
            BotActionOutcome::Skipped
        }
    }

    fn bot_quiet_take_indication(&mut self, firm: &BotFirm, round: u64, now_ms: i64) -> bool {
        let Ok(indications) = self.quiet_indications(&firm.actor_id) else {
            return false;
        };
        if indications.is_empty() {
            return false;
        }
        let start = usize::try_from(round).unwrap_or(0) % indications.len();
        for offset in 0..indications.len().min(6) {
            let indication = indications[(start + offset) % indications.len()].clone();
            if indication.qty_remaining == 0 || indication.expires_at_ms <= self.world_time_ms {
                continue;
            }
            let qty = 1u64.min(indication.qty_remaining);
            let mut request = QuietIndicationRequest {
                indication_id: indication.id.clone(),
                qty,
                ..Default::default()
            };
            if indication.side == crate::quiet::QuietIndicationSide::Bid {
                if indication.stackable {
                    let Some((sku, available)) =
                        self.bot_unlocked_stack(&firm.actor_id, Some(&indication.sku))
                    else {
                        continue;
                    };
                    if available < qty {
                        continue;
                    }
                    request.give_stacks = vec![StackLine { sku, qty }];
                } else {
                    let Some((id, _sku)) = self
                        .indexed_owned_instance_ids(&firm.actor_id)
                        .and_then(|ids| {
                            ids.take(64)
                                .filter_map(|id| self.inventory.instances.get(id))
                                .filter(|instance| {
                                    instance.owner_id == firm.actor_id
                                        && instance.sku == indication.sku
                                        && !instance.is_escrowed()
                                        && !instance.is_locked_for(
                                            self.world_time_ms,
                                            TradePlatform::NonMarket,
                                        )
                                })
                                .min_by(|a, b| a.id.cmp(&b.id))
                                .map(|instance| (instance.id.clone(), instance.sku.clone()))
                        })
                    else {
                        continue;
                    };
                    request.give_instances = vec![id];
                }
            }
            let Ok(preview) = self.preview_quiet_indication(&firm.actor_id, &request) else {
                continue;
            };
            let charge = preview.profile_required_vault_cents.max(0);
            if charge > 0 {
                let remaining = self.bot_budget_remaining_fresh(&firm.id, now_ms);
                let balance = self.venue_balance(&firm.actor_id, Wallet::Vault);
                if remaining < charge
                    || balance < charge
                    || !self.bot_charge_budget(&firm.id, charge)
                {
                    continue;
                }
            }
            match self.execute_quiet_indication(&firm.actor_id, &request, now_ms) {
                Ok(deal) => {
                    if deal.status == QuietDealStatus::Settled {
                        let _ = crate::progression::armory::earn_armory_xp(
                            self,
                            &firm.actor_id,
                            "trade",
                            crate::progression::armory::XP_VAULT_TRADE,
                            now_ms,
                        );
                        return true;
                    }
                    self.bot_refund_budget(&firm.id, charge);
                }
                Err(_) => self.bot_refund_budget(&firm.id, charge),
            }
        }
        false
    }

    #[allow(clippy::too_many_lines)]
    fn bot_quiet_build_request(
        &mut self,
        firm: &BotFirm,
        counter: bool,
    ) -> Option<QuietDealRequest> {
        struct QuietCandidate {
            counterparty_id: String,
            receive_instance: Option<String>,
            receive_stack: Option<(String, u64)>,
            fvm_cents: i64,
        }
        let (give_sku, _) = self.bot_unlocked_stack(&firm.actor_id, None)?;
        let give_qty = 1u64;
        let views = self.quiet_counterparty_inventories(&firm.actor_id).ok()?;
        let mut candidate: Option<QuietCandidate> = None;
        for view in &views {
            for item in &view.items {
                if item.qty == 0 || item.fvm_cents <= 0 {
                    continue;
                }
                if item.kind == "stack" {
                    if candidate
                        .as_ref()
                        .is_none_or(|current| item.fvm_cents < current.fvm_cents)
                    {
                        candidate = Some(QuietCandidate {
                            counterparty_id: view.id.clone(),
                            receive_instance: None,
                            receive_stack: Some((item.sku.clone(), 1u64)),
                            fvm_cents: item.fvm_cents,
                        });
                    }
                } else if candidate.is_none()
                    && let Some(instance_id) = item.instance_id.clone()
                {
                    candidate = Some(QuietCandidate {
                        counterparty_id: view.id.clone(),
                        receive_instance: Some(instance_id),
                        receive_stack: None,
                        fvm_cents: item.fvm_cents,
                    });
                }
            }
        }
        let QuietCandidate {
            counterparty_id,
            receive_instance,
            receive_stack,
            ..
        } = candidate?;
        let mut topup = 0i64;
        for _ in 0..6 {
            let request = QuietDealRequest {
                counterparty_id: Some(counterparty_id.clone()),
                give_stacks: vec![StackLine {
                    sku: give_sku.clone(),
                    qty: give_qty,
                }],
                receive_instances: receive_instance.iter().cloned().collect(),
                receive_stacks: receive_stack.as_ref().map_or_default(|(sku, qty)| {
                    vec![StackLine {
                        sku: sku.clone(),
                        qty: *qty,
                    }]
                }),
                profile_topup_cents: topup,
                ..Default::default()
            };
            let Ok(preview) = self.preview_quiet_deal(&firm.actor_id, &request) else {
                return None;
            };
            if matches!(
                preview.decision,
                QuietDecision::Accept | QuietDecision::Counter
            ) && (counter || preview.decision == QuietDecision::Accept)
            {
                let mut selected = request;
                if counter && preview.decision == QuietDecision::Accept {
                    // Leave a real countered deal to exercise the counter/accept path.
                    let lower = selected
                        .profile_topup_cents
                        .saturating_sub(preview.receive_value_cents / 6)
                        .max(0);
                    if lower != selected.profile_topup_cents {
                        selected.profile_topup_cents = lower;
                        return Some(selected);
                    }
                }
                return Some(selected);
            }
            if let Some(counter_topup) = preview.counter_profile_topup_cents
                && counter_topup > topup
            {
                topup = counter_topup;
            } else {
                let desired = preview
                    .receive_value_cents
                    .saturating_add(preview.receive_value_cents / 5)
                    .saturating_sub(preview.give_value_cents)
                    .max(1);
                let next = topup.saturating_add(desired.saturating_sub(topup).max(1));
                if next <= topup {
                    break;
                }
                topup = next;
            }
        }
        None
    }

    #[allow(clippy::too_many_lines)]
    fn bot_quiet_create_or_counter(
        &mut self,
        firm: &BotFirm,
        opp: &BotOpportunityQueues,
        tick_index: u64,
        now_ms: i64,
    ) -> BotActionOutcome {
        let mut open_own: Vec<String> = Vec::new();
        for deal_id in opp.quiet_open_deal_ids.iter().take(16) {
            if let Some(deal) = self.quiet.deals.get(deal_id)
                && deal.profile_id == firm.actor_id
                && deal.status.is_open()
                && deal.expires_at_ms > self.world_time_ms
            {
                open_own.push(deal_id.clone());
            }
        }
        if !open_own.is_empty() {
            for deal_id in open_own {
                let Some(deal) = self.quiet.deals.get(&deal_id).cloned() else {
                    continue;
                };
                if deal.status != QuietDealStatus::Countered {
                    continue;
                }
                let counter_mode = tick_index
                    .wrapping_add(fnv1a_local(firm.id.as_bytes()))
                    .is_multiple_of(2);
                if !counter_mode {
                    // Accept the counterparty's counteroffer.
                    let request = QuietDealRequest {
                        counterparty_id: Some(deal.counterparty_id.clone()),
                        give_instances: deal.give_instances.clone(),
                        give_stacks: deal.give_stacks.clone(),
                        receive_instances: deal.receive_instances.clone(),
                        receive_stacks: deal.receive_stacks.clone(),
                        give_pct_bps: Some(deal.give_pct_bps),
                        receive_pct_bps: Some(deal.receive_pct_bps),
                        profile_topup_cents: deal.effective_profile_topup_cents(),
                        counterparty_topup_cents: deal.counterparty_topup_cents,
                        message: Some("agent accepts quiet counter".to_string()),
                    };
                    let Ok(preview) = self.preview_quiet_deal(&firm.actor_id, &request) else {
                        continue;
                    };
                    let charge = preview.profile_required_vault_cents.max(0);
                    let remaining = self.bot_budget_remaining_fresh(&firm.id, now_ms);
                    let balance = self.venue_balance(&firm.actor_id, Wallet::Vault);
                    if charge > remaining || balance < charge {
                        continue;
                    }
                    if charge > 0 && !self.bot_charge_budget(&firm.id, charge) {
                        continue;
                    }
                    return match self.accept_quiet_deal(&firm.actor_id, &deal_id, now_ms) {
                        Ok(settled) if settled.status == QuietDealStatus::Settled => {
                            let _ = crate::progression::armory::earn_armory_xp(
                                self,
                                &firm.actor_id,
                                "trade",
                                crate::progression::armory::XP_VAULT_TRADE,
                                now_ms,
                            );
                            BotActionOutcome::Success
                        }
                        Ok(_) | Err(_) => {
                            self.bot_refund_budget(&firm.id, charge);
                            BotActionOutcome::Failed
                        }
                    };
                }
                // Send a counter offer with an improved profile top-up.
                let improved_topup = deal
                    .effective_profile_topup_cents()
                    .saturating_add((deal.effective_profile_topup_cents() / 10).max(100));
                let request = QuietDealRequest {
                    counterparty_id: Some(deal.counterparty_id.clone()),
                    give_instances: deal.give_instances.clone(),
                    give_stacks: deal.give_stacks.clone(),
                    receive_instances: deal.receive_instances.clone(),
                    receive_stacks: deal.receive_stacks.clone(),
                    give_pct_bps: Some(deal.give_pct_bps),
                    receive_pct_bps: Some(deal.receive_pct_bps),
                    profile_topup_cents: improved_topup,
                    counterparty_topup_cents: deal.counterparty_topup_cents,
                    message: Some("agent quiet counter".to_string()),
                };
                let Ok(preview) = self.preview_quiet_deal(&firm.actor_id, &request) else {
                    continue;
                };
                if preview.decision == QuietDecision::Decline {
                    continue;
                }
                let charge = preview.profile_required_vault_cents.max(0);
                let remaining = self.bot_budget_remaining_fresh(&firm.id, now_ms);
                let balance = self.venue_balance(&firm.actor_id, Wallet::Vault);
                if charge > remaining || balance < charge {
                    continue;
                }
                if charge > 0 && !self.bot_charge_budget(&firm.id, charge) {
                    continue;
                }
                return match self.counter_quiet_deal(&firm.actor_id, &deal_id, &request, now_ms) {
                    Ok(new_deal)
                        if matches!(
                            new_deal.status,
                            QuietDealStatus::Settled | QuietDealStatus::Countered
                        ) =>
                    {
                        let _ = crate::progression::armory::earn_armory_xp(
                            self,
                            &firm.actor_id,
                            "trade",
                            crate::progression::armory::XP_VAULT_TRADE,
                            now_ms,
                        );
                        BotActionOutcome::Success
                    }
                    Ok(_) | Err(_) => {
                        self.bot_refund_budget(&firm.id, charge);
                        BotActionOutcome::Failed
                    }
                };
            }
            return BotActionOutcome::Skipped;
        }
        let counter_mode = (tick_index
            .wrapping_add(fnv1a_local(firm.id.as_bytes()))
            .wrapping_add(1))
        .is_multiple_of(3);
        let Some(request) = self.bot_quiet_build_request(firm, counter_mode) else {
            return BotActionOutcome::Skipped;
        };
        let Ok(preview) = self.preview_quiet_deal(&firm.actor_id, &request) else {
            return BotActionOutcome::Skipped;
        };
        if preview.decision == QuietDecision::Decline {
            return BotActionOutcome::Skipped;
        }
        let charge = preview.profile_required_vault_cents.max(0);
        let remaining = self.bot_budget_remaining_fresh(&firm.id, now_ms);
        let balance = self.venue_balance(&firm.actor_id, Wallet::Vault);
        if charge > remaining || balance < charge {
            return BotActionOutcome::Skipped;
        }
        if charge > 0 && !self.bot_charge_budget(&firm.id, charge) {
            return BotActionOutcome::Skipped;
        }
        match self.create_quiet_deal(&firm.actor_id, &request, now_ms) {
            Ok(deal)
                if matches!(
                    deal.status,
                    QuietDealStatus::Settled | QuietDealStatus::Countered
                ) =>
            {
                let _ = crate::progression::armory::earn_armory_xp(
                    self,
                    &firm.actor_id,
                    "trade",
                    crate::progression::armory::XP_VAULT_TRADE,
                    now_ms,
                );
                BotActionOutcome::Success
            }
            Ok(_) | Err(_) => {
                self.bot_refund_budget(&firm.id, charge);
                BotActionOutcome::Skipped
            }
        }
    }

    pub(crate) fn bot_quiet_venue_action(
        &mut self,
        firm: &BotFirm,
        opp: &BotOpportunityQueues,
        tick_index: u64,
        now_ms: i64,
    ) -> BotActionOutcome {
        if !firm.is_active() {
            return BotActionOutcome::Skipped;
        }
        let phase = tick_index
            .wrapping_add(fnv1a_local(firm.id.as_bytes()))
            .wrapping_rem(5);
        if matches!(phase, 2 | 3) {
            let out = self.bot_quiet_create_or_counter(firm, opp, tick_index, now_ms);
            if out != BotActionOutcome::Skipped {
                return out;
            }
        }
        if matches!(phase, 0 | 1 | 4)
            && self.bot_quiet_take_indication(
                firm,
                tick_index.wrapping_add(fnv1a_local(firm.id.as_bytes())),
                now_ms,
            )
        {
            return BotActionOutcome::Success;
        }
        self.bot_quiet_create_or_counter(firm, opp, tick_index, now_ms)
    }

    pub(crate) fn bot_bundle_create_activity(&mut self, firm: &BotFirm, now_ms: i64) -> bool {
        let mut request = CreateBundleRequest {
            price_cents: 0,
            duration_days: 1,
            title: "Bot bundle".to_string(),
            description: "Deterministic bundle lot".to_string(),
            ..Default::default()
        };
        if let Some((sku, qty)) = self.bot_unlocked_stack(&firm.actor_id, None) {
            request.stacks = vec![StackLine {
                sku,
                qty: qty.clamp(1, 2),
            }];
        } else if let Some((id, _)) = self.bot_unlocked_instance(&firm.actor_id) {
            request.instances = vec![id];
        } else {
            return false;
        }
        let fvm = self.bundle_fvm_total(&request.instances, &request.stacks);
        if fvm <= 0 {
            return false;
        }
        request.price_cents = mul_div_sat(fvm, 9_000, 10_000).max(1);
        self.create_bundle_lot(&firm.actor_id, &request, now_ms)
            .is_ok()
    }

    fn bot_lot_buy_now(
        &mut self,
        firm: &BotFirm,
        lot: &Lot,
        max_multiplier_bps: i64,
        now_ms: i64,
    ) -> bool {
        if lot.owner_id == firm.actor_id
            || lot
                .items
                .iter()
                .any(|item| !self.is_sku_tradable(&item.sku))
        {
            return false;
        }
        let Some(price) = lot.price_cents.or(lot.buy_now_cents) else {
            return false;
        };
        if price <= 0 || self.bot_lot_max_buy_price(lot, max_multiplier_bps) < price {
            return false;
        }
        let remaining = self.bot_budget_remaining_fresh(&firm.id, now_ms);
        let balance = self.venue_balance(&firm.actor_id, Wallet::Vault);
        if remaining < price || balance < price || !self.bot_charge_budget(&firm.id, price) {
            return false;
        }
        if self.buy_lot_now(&firm.actor_id, &lot.id, now_ms).is_ok() {
            true
        } else {
            self.bot_refund_budget(&firm.id, price);
            false
        }
    }

    fn bot_lot_bid_or_buy(
        &mut self,
        firm: &BotFirm,
        lot: &Lot,
        bid_cap_bps: i64,
        buy_cap_bps: i64,
        now_ms: i64,
    ) -> bool {
        if lot.owner_id == firm.actor_id
            || !lot.is_live()
            || lot
                .items
                .iter()
                .any(|item| !self.is_sku_tradable(&item.sku))
        {
            return false;
        }
        let fvm = self.lot_fvm_total(lot);
        if fvm <= 0 {
            return false;
        }
        if let Some(buy_now) = lot.buy_now_cents
            && buy_now <= self.bot_lot_max_buy_price(lot, buy_cap_bps)
            && self.bot_lot_buy_now(firm, lot, buy_cap_bps, now_ms)
        {
            return true;
        }
        let next = self.lot_min_next_bid(lot);
        if next > self.bot_lot_max_buy_price(lot, bid_cap_bps) {
            return false;
        }
        let remaining = self.bot_budget_remaining_fresh(&firm.id, now_ms);
        let balance = self.venue_balance(&firm.actor_id, Wallet::Vault);
        if remaining < next || balance < next || !self.bot_charge_budget(&firm.id, next) {
            return false;
        }
        if self
            .place_lot_bid(&firm.actor_id, &lot.id, next, now_ms)
            .is_ok()
        {
            true
        } else {
            self.bot_refund_budget(&firm.id, next);
            false
        }
    }

    fn bot_auction_consign_activity(&mut self, firm: &BotFirm, now_ms: i64) -> bool {
        let Some((id, sku)) = self.bot_unlocked_instance(&firm.actor_id) else {
            return false;
        };
        let fvm = self.venue_unit_fvm_cents(&sku, Some(&id)).max(1);
        let duration_ms = self
            .rules
            .lot_house
            .auction_durations_ms
            .first()
            .copied()
            .and_then(|value| i64::try_from(value).ok())
            .unwrap_or(21_600_000);
        let fee = self.rules.lot_house.auction_listing_fee_cents.max(0);
        let remaining = self.bot_budget_remaining_fresh(&firm.id, now_ms);
        if fee > 0 && (remaining < fee || !self.bot_charge_budget(&firm.id, fee)) {
            return false;
        }
        let request = CreateAuctionRequest {
            title: "Collector consignment".to_string(),
            description: "Agent consigned collector auction lot".to_string(),
            instances: vec![id],
            stacks: Vec::new(),
            start_price_cents: mul_div_sat(fvm, 8_000, 10_000).max(1),
            reserve_price_cents: None,
            buy_now_cents: Some(mul_div_sat(fvm, 12_500, 10_000).max(2)),
            duration_ms,
        };
        if self
            .create_auction_lot(&firm.actor_id, &request, now_ms)
            .is_ok()
        {
            true
        } else {
            self.bot_refund_budget(&firm.id, fee);
            false
        }
    }

    pub(crate) fn bot_lots_venue_action(
        &mut self,
        firm: &BotFirm,
        opp: &BotOpportunityQueues,
        tick_index: u64,
        now_ms: i64,
    ) -> BotActionOutcome {
        if !firm.is_active() {
            return BotActionOutcome::Skipped;
        }
        let phase = tick_index
            .wrapping_add(fnv1a_local(firm.id.as_bytes()))
            .wrapping_rem(5);
        let mut saw_candidate = false;
        let result = match phase {
            0 => self.bot_bundle_create_activity(firm, now_ms),
            1 => {
                let mut acted = false;
                for lot_id in opp.live_lot_ids.iter().take(16) {
                    let Some(lot) = self.lots.lots.get(lot_id).cloned() else {
                        continue;
                    };
                    if lot.kind == LotKind::BundleBuyNow && lot.status == LotStatus::Live {
                        saw_candidate = true;
                        if self.bot_lot_buy_now(firm, &lot, 11_000, now_ms) {
                            acted = true;
                            break;
                        }
                    }
                }
                acted
            }
            2 => self.bot_auction_consign_activity(firm, now_ms),
            3 => {
                let mut acted = false;
                for lot_id in opp.live_lot_ids.iter().take(16) {
                    let Some(lot) = self.lots.lots.get(lot_id).cloned() else {
                        continue;
                    };
                    if lot.kind == LotKind::CollectorAuction && lot.is_live() {
                        saw_candidate = true;
                        if self.bot_lot_bid_or_buy(firm, &lot, 9_500, 11_000, now_ms) {
                            acted = true;
                            break;
                        }
                    }
                }
                acted
            }
            _ => {
                let mut acted = false;
                for lot_id in opp.live_lot_ids.iter().take(16) {
                    let Some(lot) = self.lots.lots.get(lot_id).cloned() else {
                        continue;
                    };
                    if lot.kind == LotKind::Liquidation && lot.is_live() {
                        saw_candidate = true;
                        if self.bot_lot_bid_or_buy(firm, &lot, 8_500, 9_000, now_ms) {
                            acted = true;
                            break;
                        }
                    }
                }
                acted
            }
        };
        if result {
            BotActionOutcome::Success
        } else if saw_candidate || matches!(phase, 0..=3) {
            BotActionOutcome::Skipped
        } else {
            BotActionOutcome::Failed
        }
    }

    pub(super) fn bot_circle_certify_activity(&mut self, firm: &BotFirm, now_ms: i64) -> bool {
        let day = crate::progression::time::day_index(now_ms);
        let today = if firm.memory.cert_day == day {
            firm.memory.cert_today
        } else {
            0
        };
        let limit = u32::from(self.rules.provenance.certifications_per_day.max(1));
        if today >= limit {
            return false;
        }
        let Some(instance_id) = self.bot_curatable_instance(&firm.actor_id) else {
            return false;
        };
        let sku = self
            .inventory
            .instances
            .get(&instance_id)
            .map_or_else(String::new, |instance| instance.sku.clone());
        let fee = self.certification_fee_cents(self.sku_fvm_cents(&sku));
        let remaining = self.bot_budget_remaining_fresh(&firm.id, now_ms);
        if fee > 0 && (remaining < fee || !self.bot_charge_budget(&firm.id, fee)) {
            return false;
        }
        if self
            .curator_certify_actor(&firm.actor_id, &instance_id, now_ms)
            .is_ok()
        {
            if let Some(bot) = self.bots.bots.get_mut(&firm.id) {
                bot.memory.cert_day = day;
                bot.memory.cert_today = today.saturating_add(1);
                bot.reputation = bot.reputation.saturating_add(1);
            }
            true
        } else {
            self.bot_refund_budget(&firm.id, fee);
            false
        }
    }
}
