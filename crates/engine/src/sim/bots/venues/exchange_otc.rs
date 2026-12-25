#![allow(clippy::wildcard_imports)]

use super::*;
use domain::enums::TradePlatform;

impl World {
    #[allow(clippy::too_many_lines)]
    pub(super) fn bot_exchange_activity(
        &mut self,
        firm: &BotFirm,
        round: u64,
        now_ms: i64,
    ) -> bool {
        let partner_id = if round.is_multiple_of(3) {
            let other = self
                .bots
                .bots
                .values()
                .filter(|bot| bot.is_active() && bot.actor_id != firm.actor_id)
                .find(|bot| {
                    self.inventory.stacks.values().any(|stack| {
                        stack.owner_id == bot.actor_id && stack.qty > 0 && !stack.is_collateral()
                    })
                })
                .map(|bot| bot.actor_id.clone());
            other.unwrap_or_else(|| crate::venues::TRADE_DESK_PARTNER_ID.to_string())
        } else {
            crate::venues::TRADE_DESK_PARTNER_ID.to_string()
        };
        let decide_sell = (round + u64::from(firm.capital_tier)).is_multiple_of(2);
        let request = if decide_sell {
            let Some((sku, qty)) = self.bot_unlocked_stack(&firm.actor_id, None) else {
                return false;
            };
            let give_qty = qty.min(2);
            let mut request = ExchangeOfferRequest {
                partner_id: partner_id.clone(),
                give_stacks: vec![StackLine { sku, qty: give_qty }],
                message: "bot inventory offer".to_string(),
                ..Default::default()
            };
            let Ok(preview) = self.preview_actor_exchange_offer(&firm.actor_id, &request) else {
                return false;
            };
            if preview.profile_gives_value_cents <= 0 {
                return false;
            }
            let required = mul_div_sat(
                preview.profile_gives_value_cents,
                10_000 + preview.partner.model.margin_bps().max(0),
                10_000,
            )
            .saturating_add(1);
            request.partner_topup_cents = required;
            request
        } else {
            let Ok(partner) = crate::exchange::resolve_partner(self, &partner_id, None) else {
                return false;
            };
            let Some(item) = crate::exchange::partner_inventory(self, &partner)
                .into_iter()
                .find(|item| item.kind == "stack" && item.qty > 0)
            else {
                return false;
            };
            let mut request = ExchangeOfferRequest {
                partner_id: partner_id.clone(),
                receive_stacks: vec![StackLine {
                    sku: item.sku.clone(),
                    qty: 1,
                }],
                message: "bot exchange bid".to_string(),
                ..Default::default()
            };
            let Ok(first) = self.preview_actor_exchange_offer(&firm.actor_id, &request) else {
                return false;
            };
            let topup = mul_div_sat(
                first.partner_gives_value_cents.max(1),
                10_000 + first.partner.model.margin_bps().max(0),
                10_000,
            )
            .saturating_add(1);
            request.profile_topup_cents = topup;
            let Ok(preview) = self.preview_actor_exchange_offer(&firm.actor_id, &request) else {
                return false;
            };
            if preview.decision != crate::exchange::PartnerDecision::Accept
                || !preview.profile_can_afford
                || !preview.partner_can_afford
            {
                return false;
            }
            let required = preview.profile_required_vault_cents.max(0);
            let remaining = self.bot_budget_remaining_fresh(&firm.id, now_ms);
            if required > 0 && (remaining < required || !self.bot_charge_budget(&firm.id, required))
            {
                return false;
            }
            match self.create_actor_exchange_offer(&firm.actor_id, &request, now_ms) {
                Ok(offer) if offer.status == crate::exchange::OfferStatus::Accepted => {
                    let spent = preview.profile_required_vault_cents.max(0).min(required);
                    self.bot_refund_budget(&firm.id, required.saturating_sub(spent));
                    return true;
                }
                _ => {
                    self.bot_refund_budget(&firm.id, required);
                    return false;
                }
            }
        };
        let Ok(preview) = self.preview_actor_exchange_offer(&firm.actor_id, &request) else {
            return false;
        };
        if preview.decision != crate::exchange::PartnerDecision::Accept
            || !preview.profile_can_afford
            || !preview.partner_can_afford
        {
            return false;
        }
        match self.create_actor_exchange_offer(&firm.actor_id, &request, now_ms) {
            Ok(offer) => offer.status == crate::exchange::OfferStatus::Accepted,
            Err(_) => false,
        }
    }

    #[allow(clippy::too_many_lines)]
    pub(super) fn bot_otc_activity(&mut self, firm: &BotFirm, round: u64, now_ms: i64) -> bool {
        let desk = match firm.archetype.as_str() {
            "whale" | "collector_fund" => "whale",
            _ => "liquidity",
        };
        let desk_actor = if desk == "whale" {
            crate::venues::contact_actor(domain::enums::ContactId::ViktorOrlov)
        } else {
            crate::venues::contact_actor(domain::enums::ContactId::MaraVoss)
        };
        let Some(desk_info) = self
            .otc_desks(Some(&firm.actor_id))
            .into_iter()
            .find(|info| info.desk == desk)
        else {
            return false;
        };
        let side = if (round + u64::from(firm.capital_tier)).is_multiple_of(2) {
            "buy"
        } else {
            "sell"
        };
        let mut skus: Vec<String> = if side == "buy" {
            self.inventory
                .stacks
                .values()
                .filter(|stack| {
                    stack.owner_id == desk_actor
                        && stack.qty > 0
                        && self.is_sku_tradable(&stack.sku)
                })
                .map(|stack| stack.sku.clone())
                .collect()
        } else {
            self.inventory
                .stacks
                .values()
                .filter(|stack| {
                    stack.owner_id == firm.actor_id
                        && stack.qty > 0
                        && !stack.is_collateral()
                        && self.is_sku_tradable(&stack.sku)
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
                desk_info
                    .min_ticket_cents
                    .saturating_add(unit - 1)
                    .saturating_div(unit)
                    .max(1),
            )
            .unwrap_or(1);
            let available = if side == "buy" {
                self.available_units_for(TradePlatform::NonMarket, &desk_actor, &sku, true)
            } else {
                self.available_units_for(TradePlatform::NonMarket, &firm.actor_id, &sku, true)
            };
            let max_qty = available.min(self.rules.max_order_units).max(1);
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
                    if remaining < charge || !self.bot_charge_budget(&firm.id, charge) {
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
}
