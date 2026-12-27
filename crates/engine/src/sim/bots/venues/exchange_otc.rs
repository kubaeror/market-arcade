#![allow(clippy::wildcard_imports)]

use super::super::fnv1a_local;
use super::super::scheduler::{BotActionOutcome, BotOpportunityQueues};
use super::*;
use crate::exchange::{OfferStatus, PartnerDecision};
use domain::enums::TradePlatform;

impl World {
    fn bot_exchange_peer_ids(
        &self,
        firm: &BotFirm,
        opp: &BotOpportunityQueues,
        tick_index: u64,
    ) -> Vec<String> {
        let mut peers: Vec<String> = opp
            .peer_actors
            .iter()
            .filter(|actor| *actor != &firm.actor_id)
            .cloned()
            .collect();
        peers.sort();
        peers.dedup();
        if peers.len() > 6 {
            let any_rivalry = peers
                .iter()
                .any(|actor| self.npc_rivalry_partner_bonus_bps(&firm.id, actor) > 0);
            if any_rivalry {
                peers.sort_by(|a, b| {
                    self.npc_rivalry_partner_bonus_bps(&firm.id, b)
                        .cmp(&self.npc_rivalry_partner_bonus_bps(&firm.id, a))
                        .then_with(|| a.cmp(b))
                });
            } else {
                let start =
                    usize::try_from(tick_index.wrapping_add(fnv1a_local(firm.id.as_bytes())))
                        .unwrap_or(0)
                        % peers.len();
                peers.rotate_left(start);
            }
            peers.truncate(6);
        }
        if peers.is_empty() {
            peers.push(crate::venues::TRADE_DESK_PARTNER_ID.to_string());
        }
        peers
    }

    #[allow(clippy::too_many_lines)]
    fn bot_exchange_create_offer(
        &mut self,
        firm: &BotFirm,
        partner_id: &str,
        mode: u64,
        now_ms: i64,
    ) -> BotActionOutcome {
        let request = if mode.is_multiple_of(2) {
            // Sell a bounded unlocked stack for partner Vault top-up.
            let Some((sku, qty)) = self.bot_unlocked_stack(&firm.actor_id, None) else {
                return BotActionOutcome::Skipped;
            };
            let give_qty = qty.clamp(1, 2);
            let mut request = ExchangeOfferRequest {
                partner_id: partner_id.to_string(),
                give_stacks: vec![StackLine { sku, qty: give_qty }],
                message: "agent exchange offer".to_string(),
                ..Default::default()
            };
            let Ok(first) = self.preview_actor_exchange_offer(&firm.actor_id, &request) else {
                return BotActionOutcome::Skipped;
            };
            if first.profile_gives_value_cents <= 0 {
                return BotActionOutcome::Skipped;
            }
            let margin = first.partner.model.margin_bps().max(0);
            let mut topup =
                mul_div_sat(first.profile_gives_value_cents, 10_000, 10_000 + margin).max(1);
            if mode.is_multiple_of(4) {
                // Every fourth cadence intentionally leaves a genuine partner
                // counteroffer (within the model's shortfall band) for the
                // accept path rather than always auto-accepting due rounding.
                topup = mul_div_sat(topup, 10_100, 10_000).max(1);
            }
            request.partner_topup_cents = topup;
            request
        } else {
            // Buy one cheap partner stack with a promo-safe profile top-up.
            let Ok(partner) =
                crate::exchange::resolve_partner(self, partner_id, Some(&firm.actor_id))
            else {
                return BotActionOutcome::Skipped;
            };
            let candidates: Vec<(String, u64)> = crate::exchange::partner_inventory(self, &partner)
                .into_iter()
                .filter(|item| item.kind == "stack" && item.qty > 0)
                .take(8)
                .map(|item| (item.sku, item.qty))
                .collect();
            if candidates.is_empty() {
                return BotActionOutcome::Skipped;
            }
            let mut chosen = None;
            for (sku, qty) in candidates {
                let mut request = ExchangeOfferRequest {
                    partner_id: partner_id.to_string(),
                    receive_stacks: vec![StackLine {
                        sku: sku.clone(),
                        qty: 1,
                    }],
                    message: "agent exchange bid".to_string(),
                    ..Default::default()
                };
                let Ok(first) = self.preview_actor_exchange_offer(&firm.actor_id, &request) else {
                    continue;
                };
                if first.partner_gives_value_cents <= 0 {
                    continue;
                }
                let margin = first.partner.model.margin_bps().max(0);
                let topup = mul_div_sat(first.partner_gives_value_cents, 10_000 + margin, 10_000)
                    .saturating_add(1);
                request.profile_topup_cents = topup;
                let Ok(preview) = self.preview_actor_exchange_offer(&firm.actor_id, &request)
                else {
                    continue;
                };
                if preview.decision != PartnerDecision::Accept
                    || !preview.profile_can_afford
                    || !preview.partner_can_afford
                {
                    continue;
                }
                let required = preview.profile_required_vault_cents.max(0);
                let remaining = self.bot_budget_remaining_fresh(&firm.id, now_ms);
                let balance = self.venue_balance(&firm.actor_id, Wallet::Vault);
                if required > remaining || balance < required {
                    continue;
                }
                chosen = Some((request, preview, qty));
                break;
            }
            let Some((request, preview, _qty)) = chosen else {
                return BotActionOutcome::Skipped;
            };
            let required = preview.profile_required_vault_cents.max(0);
            if required > 0 && !self.bot_charge_budget(&firm.id, required) {
                return BotActionOutcome::Failed;
            }
            return match self.create_actor_exchange_offer(&firm.actor_id, &request, now_ms) {
                Ok(offer) if offer.status == OfferStatus::Accepted => {
                    let spent = preview.profile_required_vault_cents.max(0).min(required);
                    self.bot_refund_budget(&firm.id, required.saturating_sub(spent));
                    let _ = crate::progression::armory::earn_armory_xp(
                        self,
                        &firm.actor_id,
                        "trade",
                        crate::progression::armory::XP_VAULT_TRADE,
                        now_ms,
                    );
                    BotActionOutcome::Success
                }
                Ok(offer) if offer.status == OfferStatus::Countered => {
                    self.bot_refund_budget(&firm.id, required);
                    BotActionOutcome::Skipped
                }
                Ok(_) | Err(_) => {
                    self.bot_refund_budget(&firm.id, required);
                    BotActionOutcome::Failed
                }
            };
        };
        let Ok(preview) = self.preview_actor_exchange_offer(&firm.actor_id, &request) else {
            return BotActionOutcome::Skipped;
        };
        if preview.decision == PartnerDecision::Counter && mode.is_multiple_of(4) {
            // Occasionally leave a real countered offer for the accept path.
            let _ = self.create_actor_exchange_offer(&firm.actor_id, &request, now_ms);
            return BotActionOutcome::Skipped;
        }
        if preview.decision != PartnerDecision::Accept
            || !preview.profile_can_afford
            || !preview.partner_can_afford
        {
            return BotActionOutcome::Skipped;
        }
        match self.create_actor_exchange_offer(&firm.actor_id, &request, now_ms) {
            Ok(offer) if offer.status == OfferStatus::Accepted => {
                let _ = crate::progression::armory::earn_armory_xp(
                    self,
                    &firm.actor_id,
                    "trade",
                    crate::progression::armory::XP_VAULT_TRADE,
                    now_ms,
                );
                BotActionOutcome::Success
            }
            Ok(offer) if offer.status == OfferStatus::Countered => BotActionOutcome::Skipped,
            Ok(_) | Err(_) => BotActionOutcome::Failed,
        }
    }

    fn bot_exchange_accept_countered(
        &mut self,
        firm: &BotFirm,
        opp: &BotOpportunityQueues,
        now_ms: i64,
    ) -> BotActionOutcome {
        for offer_id in opp.exchange_offer_ids.iter().take(16) {
            let Some(offer) = self.exchange.offers.get(offer_id).cloned() else {
                continue;
            };
            if offer.status != OfferStatus::Countered
                || offer.profile_id != firm.actor_id
                || offer.expires_at_ms <= self.world_time_ms
            {
                continue;
            }
            let request = ExchangeOfferRequest {
                partner_id: offer.partner_id.clone(),
                give_instances: offer.profile_gives_instances.clone(),
                give_stacks: offer.profile_gives_stacks.clone(),
                receive_instances: offer.profile_receives_instances.clone(),
                receive_stacks: offer.profile_receives_stacks.clone(),
                profile_topup_cents: offer.effective_profile_topup_cents(),
                partner_topup_cents: offer.partner_topup_cents,
                message: offer.message.clone(),
            };
            let Ok(preview) = self.preview_actor_exchange_offer(&firm.actor_id, &request) else {
                continue;
            };
            if preview.decision != PartnerDecision::Accept
                || !preview.profile_can_afford
                || !preview.partner_can_afford
            {
                continue;
            }
            let required = preview.profile_required_vault_cents.max(0);
            let remaining = self.bot_budget_remaining_fresh(&firm.id, now_ms);
            let balance = self.venue_balance(&firm.actor_id, Wallet::Vault);
            if required > remaining || balance < required {
                continue;
            }
            if required > 0 && !self.bot_charge_budget(&firm.id, required) {
                continue;
            }
            return match self.accept_exchange_offer(&firm.actor_id, offer_id, now_ms) {
                Ok(settled) if settled.status == OfferStatus::Accepted => {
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
                    self.bot_refund_budget(&firm.id, required);
                    BotActionOutcome::Failed
                }
            };
        }
        BotActionOutcome::Skipped
    }

    fn bot_exchange_counter_incoming(
        &mut self,
        firm: &BotFirm,
        opp: &BotOpportunityQueues,
        tick_index: u64,
        now_ms: i64,
    ) -> BotActionOutcome {
        for offer_id in opp.exchange_offer_ids.iter().take(16) {
            let Some(offer) = self.exchange.offers.get(offer_id).cloned() else {
                continue;
            };
            if offer.status != OfferStatus::Pending
                || offer.partner_actor != firm.actor_id
                || offer.profile_id == firm.actor_id
                || offer.expires_at_ms <= self.world_time_ms
            {
                continue;
            }
            let mut request = ExchangeOfferRequest {
                partner_id: offer.profile_id.clone(),
                give_instances: offer.profile_receives_instances.clone(),
                give_stacks: offer.profile_receives_stacks.clone(),
                receive_instances: offer.profile_gives_instances.clone(),
                receive_stacks: offer.profile_gives_stacks.clone(),
                profile_topup_cents: 0,
                partner_topup_cents: 0,
                message: format!("agent counter of {offer_id}"),
            };
            let Ok(first) = self.preview_actor_exchange_offer(&firm.actor_id, &request) else {
                continue;
            };
            if first.decision == PartnerDecision::Counter {
                request.profile_topup_cents = first
                    .counter_profile_topup_cents
                    .unwrap_or(first.profile_topup_cents);
            }
            let Ok(preview) = self.preview_actor_exchange_offer(&firm.actor_id, &request) else {
                continue;
            };
            if preview.decision != PartnerDecision::Accept
                || !preview.profile_can_afford
                || !preview.partner_can_afford
            {
                continue;
            }
            let required = preview.profile_required_vault_cents.max(0);
            let remaining = self.bot_budget_remaining_fresh(&firm.id, now_ms);
            let balance = self.venue_balance(&firm.actor_id, Wallet::Vault);
            if required > remaining || balance < required {
                continue;
            }
            if required > 0 && !self.bot_charge_budget(&firm.id, required) {
                continue;
            }
            return match self.create_actor_exchange_offer(&firm.actor_id, &request, now_ms) {
                Ok(created) if created.status == OfferStatus::Accepted => {
                    let _ = tick_index;
                    BotActionOutcome::Success
                }
                Ok(created) if created.status == OfferStatus::Countered => {
                    self.bot_refund_budget(&firm.id, required);
                    BotActionOutcome::Skipped
                }
                Ok(_) | Err(_) => {
                    self.bot_refund_budget(&firm.id, required);
                    BotActionOutcome::Failed
                }
            };
        }
        BotActionOutcome::Skipped
    }

    pub(crate) fn bot_exchange_venue_action(
        &mut self,
        firm: &BotFirm,
        opp: &BotOpportunityQueues,
        tick_index: u64,
        now_ms: i64,
    ) -> BotActionOutcome {
        if !firm.is_active() {
            return BotActionOutcome::Skipped;
        }
        let open_offers = opp
            .exchange_offer_ids
            .iter()
            .filter(|id| {
                self.exchange.offers.get(*id).is_some_and(|offer| {
                    offer.status.is_open()
                        && (offer.profile_id == firm.actor_id
                            || offer.partner_actor == firm.actor_id)
                })
            })
            .count();
        if open_offers >= 3 {
            // Prefer accepting/countering existing open offers before creating more.
            let accept = self.bot_exchange_accept_countered(firm, opp, now_ms);
            if accept != BotActionOutcome::Skipped {
                return accept;
            }
            return BotActionOutcome::Skipped;
        }
        let phase = tick_index
            .wrapping_add(fnv1a_local(firm.id.as_bytes()))
            .wrapping_rem(5);
        if phase == 0 {
            let accepted = self.bot_exchange_accept_countered(firm, opp, now_ms);
            if accepted != BotActionOutcome::Skipped {
                return accepted;
            }
        }
        if phase == 1 {
            let countered = self.bot_exchange_counter_incoming(firm, opp, tick_index, now_ms);
            if countered != BotActionOutcome::Skipped {
                return countered;
            }
        }
        let peers = self.bot_exchange_peer_ids(firm, opp, tick_index);
        for (index, partner_id) in peers.iter().take(3).enumerate() {
            let mode = tick_index
                .wrapping_add(fnv1a_local(firm.id.as_bytes()))
                .wrapping_add(index as u64);
            let outcome = self.bot_exchange_create_offer(firm, partner_id, mode, now_ms);
            if outcome != BotActionOutcome::Skipped {
                return outcome;
            }
        }
        BotActionOutcome::Skipped
    }

    #[allow(clippy::too_many_lines)]
    fn bot_otc_activity_for_side(
        &mut self,
        firm: &BotFirm,
        desk: &str,
        desk_actor: &str,
        min_ticket_cents: i64,
        side: &str,
        now_ms: i64,
    ) -> bool {
        let mut skus: Vec<String> = if side == "buy" {
            let stacks: Vec<&crate::inventory::ItemStack> =
                if let Some(ids) = self.indexed_owned_stack_ids(desk_actor) {
                    ids.take(32)
                        .filter_map(|id| self.inventory.stacks.get(id))
                        .collect()
                } else {
                    self.inventory
                        .stacks
                        .values()
                        .filter(|stack| stack.owner_id == desk_actor)
                        .take(32)
                        .collect()
                };
            stacks
                .into_iter()
                .filter(|stack| {
                    stack.qty > 0
                        && self.is_sku_tradable(&stack.sku)
                        && self
                            .catalog
                            .sku(&stack.sku)
                            .is_some_and(|meta| meta.stackable)
                })
                .map(|stack| stack.sku.clone())
                .collect()
        } else {
            let stacks: Vec<&crate::inventory::ItemStack> =
                if let Some(ids) = self.indexed_owned_stack_ids(&firm.actor_id) {
                    ids.take(32)
                        .filter_map(|id| self.inventory.stacks.get(id))
                        .collect()
                } else {
                    self.inventory
                        .stacks
                        .values()
                        .filter(|stack| stack.owner_id == firm.actor_id)
                        .take(32)
                        .collect()
                };
            stacks
                .into_iter()
                .filter(|stack| {
                    stack.qty > 0
                        && !stack.is_collateral()
                        && self.is_sku_tradable(&stack.sku)
                        && self
                            .catalog
                            .sku(&stack.sku)
                            .is_some_and(|meta| meta.stackable)
                })
                .map(|stack| stack.sku.clone())
                .collect()
        };
        skus.sort();
        skus.dedup();
        for sku in skus.into_iter().take(8) {
            let probe = OtcQuoteRequest {
                desk: desk.to_string(),
                side: side.to_string(),
                sku: sku.clone(),
                qty: 1,
                unit_price_cents: None,
            };
            let Ok(probe_quote) = self.quote_otc(&firm.actor_id, &probe) else {
                continue;
            };
            let unit = probe_quote.unit_price_cents.max(1);
            let needed = u64::try_from(
                min_ticket_cents
                    .saturating_add(unit - 1)
                    .saturating_div(unit)
                    .max(1),
            )
            .unwrap_or(1);
            let available = if side == "buy" {
                self.available_units_for(TradePlatform::NonMarket, desk_actor, &sku, true)
            } else {
                self.available_units_for(TradePlatform::NonMarket, &firm.actor_id, &sku, true)
            };
            let max_qty = available.min(self.rules.max_order_units).max(1);
            if needed > max_qty {
                continue;
            }
            for qty in needed..=needed.saturating_add(3).min(max_qty) {
                let request = OtcQuoteRequest {
                    desk: desk.to_string(),
                    side: side.to_string(),
                    sku: sku.clone(),
                    qty,
                    unit_price_cents: None,
                };
                let Ok(quote) = self.quote_otc(&firm.actor_id, &request) else {
                    continue;
                };
                if !quote.executable {
                    continue;
                }
                let charge = if side == "buy" {
                    quote.buy_debit_cents.max(0)
                } else {
                    0
                };
                if charge > 0 {
                    let remaining = self.bot_budget_remaining_fresh(&firm.id, now_ms);
                    let balance = self.venue_balance(&firm.actor_id, Wallet::Vault);
                    if remaining < charge
                        || balance < charge
                        || !self.bot_charge_budget(&firm.id, charge)
                    {
                        return false;
                    }
                }
                match self.execute_otc(&firm.actor_id, &request, now_ms) {
                    Ok(result) => {
                        if side == "buy" {
                            let actual = result
                                .trade
                                .gross_cents
                                .saturating_add(result.trade.fee_cents)
                                .max(0);
                            self.bot_refund_budget(&firm.id, charge.saturating_sub(actual));
                        }
                        let _ = crate::progression::armory::earn_armory_xp(
                            self,
                            &firm.actor_id,
                            "trade",
                            crate::progression::armory::XP_VAULT_TRADE,
                            now_ms,
                        );
                        return true;
                    }
                    Err(_) => {
                        self.bot_refund_budget(&firm.id, charge);
                    }
                }
            }
        }
        false
    }

    pub(crate) fn bot_otc_venue_action(
        &mut self,
        firm: &BotFirm,
        _opp: &BotOpportunityQueues,
        tick_index: u64,
        now_ms: i64,
    ) -> BotActionOutcome {
        if !firm.is_active() {
            return BotActionOutcome::Skipped;
        }
        let (desk, min_ticket) = match firm.archetype.as_str() {
            "whale" | "collector_fund" => ("whale", 50_000),
            _ => ("liquidity", 20_000),
        };
        let desk_actor = if desk == "whale" {
            crate::venues::contact_actor(domain::enums::ContactId::ViktorOrlov)
        } else {
            crate::venues::contact_actor(domain::enums::ContactId::MaraVoss)
        };
        let desks = self.otc_desks(Some(&firm.actor_id));
        if !desks.iter().any(|info| info.desk == desk) {
            return BotActionOutcome::Skipped;
        }
        let base = tick_index.wrapping_add(fnv1a_local(firm.id.as_bytes()));
        let preferred_sell = (base + u64::from(firm.capital_tier)).is_multiple_of(2);
        let sides = if preferred_sell {
            ["sell", "buy"]
        } else {
            ["buy", "sell"]
        };
        for side in sides {
            if self.bot_otc_activity_for_side(firm, desk, &desk_actor, min_ticket, side, now_ms) {
                return BotActionOutcome::Success;
            }
        }
        BotActionOutcome::Skipped
    }
}
