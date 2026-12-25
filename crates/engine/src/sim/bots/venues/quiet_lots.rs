#![allow(clippy::wildcard_imports)]

use super::*;
use domain::enums::TradePlatform;

impl World {
    pub(super) fn bot_quiet_activity(&mut self, firm: &BotFirm, round: u64, now_ms: i64) -> bool {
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
                    let Some((id, sku)) = self
                        .inventory
                        .instances
                        .values()
                        .filter(|instance| {
                            instance.owner_id == firm.actor_id
                                && instance.sku == indication.sku
                                && !instance.is_escrowed()
                                && !instance
                                    .is_locked_for(self.world_time_ms, TradePlatform::NonMarket)
                        })
                        .min_by(|a, b| a.id.cmp(&b.id))
                        .map(|instance| (instance.id.clone(), instance.sku.clone()))
                    else {
                        continue;
                    };
                    let _ = sku;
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
                    if deal.status == crate::quiet::QuietDealStatus::Settled {
                        return true;
                    }
                    self.bot_refund_budget(&firm.id, charge);
                }
                Err(_) => self.bot_refund_budget(&firm.id, charge),
            }
        }
        false
    }

    pub(super) fn bot_bundle_create_activity(&mut self, firm: &BotFirm, now_ms: i64) -> bool {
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
                qty: qty.min(2),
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

    pub(super) fn bot_bundle_buy_activity(&mut self, firm: &BotFirm, now_ms: i64) -> bool {
        let lots: Vec<Lot> = self
            .lots
            .lots
            .values()
            .filter(|lot| {
                lot.kind == LotKind::BundleBuyNow
                    && lot.status == LotStatus::Live
                    && lot.owner_id != firm.actor_id
            })
            .cloned()
            .collect();
        for lot in lots {
            if lot
                .items
                .iter()
                .any(|item| !self.is_sku_tradable(&item.sku))
            {
                continue;
            }
            let Some(price) = lot.price_cents.or(lot.buy_now_cents) else {
                continue;
            };
            if price <= 0 {
                continue;
            }
            if self.lot_fvm_total(&lot) <= 0 || price > self.bot_lot_max_buy_price(&lot, 11_000) {
                continue;
            }
            let remaining = self.bot_budget_remaining_fresh(&firm.id, now_ms);
            let balance = self.venue_balance(&firm.actor_id, Wallet::Vault);
            if remaining < price || balance < price || !self.bot_charge_budget(&firm.id, price) {
                continue;
            }
            match self.buy_lot_now(&firm.actor_id, &lot.id, now_ms) {
                Ok(_) => return true,
                Err(_) => self.bot_refund_budget(&firm.id, price),
            }
        }
        false
    }

    pub(super) fn bot_auction_consign_activity(&mut self, firm: &BotFirm, now_ms: i64) -> bool {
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
            description: "Bot consigned collector auction lot".to_string(),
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

    pub(super) fn bot_auction_bid_activity(&mut self, firm: &BotFirm, now_ms: i64) -> bool {
        let lots: Vec<Lot> = self
            .lots
            .lots
            .values()
            .filter(|lot| {
                lot.kind == LotKind::CollectorAuction
                    && lot.status == LotStatus::Live
                    && lot.owner_id != firm.actor_id
            })
            .cloned()
            .collect();
        for lot in lots {
            if lot
                .items
                .iter()
                .any(|item| !self.is_sku_tradable(&item.sku))
            {
                continue;
            }
            let fvm = self.lot_fvm_total(&lot);
            if fvm <= 0 {
                continue;
            }
            let buy_now_cap = self.bot_lot_max_buy_price(&lot, 11_000);
            let bid_cap = self.bot_lot_max_buy_price(&lot, 9_500);
            if let Some(buy_now) = lot.buy_now_cents
                && buy_now <= buy_now_cap
            {
                let remaining = self.bot_budget_remaining_fresh(&firm.id, now_ms);
                let balance = self.venue_balance(&firm.actor_id, Wallet::Vault);
                if remaining >= buy_now
                    && balance >= buy_now
                    && self.bot_charge_budget(&firm.id, buy_now)
                {
                    match self.buy_lot_now(&firm.actor_id, &lot.id, now_ms) {
                        Ok(_) => return true,
                        Err(_) => self.bot_refund_budget(&firm.id, buy_now),
                    }
                }
                continue;
            }
            let next = self.lot_min_next_bid(&lot);
            if next > bid_cap {
                continue;
            }
            let remaining = self.bot_budget_remaining_fresh(&firm.id, now_ms);
            let balance = self.venue_balance(&firm.actor_id, Wallet::Vault);
            if remaining < next || balance < next || !self.bot_charge_budget(&firm.id, next) {
                continue;
            }
            match self.place_lot_bid(&firm.actor_id, &lot.id, next, now_ms) {
                Ok(_) => return true,
                Err(_) => self.bot_refund_budget(&firm.id, next),
            }
        }
        false
    }

    pub(super) fn bot_liquidation_bid_activity(&mut self, firm: &BotFirm, now_ms: i64) -> bool {
        let lots: Vec<Lot> = self
            .lots
            .lots
            .values()
            .filter(|lot| {
                lot.kind == LotKind::Liquidation
                    && lot.status == LotStatus::Live
                    && lot.owner_id != firm.actor_id
            })
            .cloned()
            .collect();
        for lot in lots {
            if lot
                .items
                .iter()
                .any(|item| !self.is_sku_tradable(&item.sku))
            {
                continue;
            }
            let fvm = self.lot_fvm_total(&lot);
            if fvm <= 0 {
                continue;
            }
            let buy_now_cap = self.bot_lot_max_buy_price(&lot, 9_000);
            let bid_cap = self.bot_lot_max_buy_price(&lot, 8_500);
            if let Some(buy_now) = lot.buy_now_cents
                && buy_now <= buy_now_cap
            {
                let remaining = self.bot_budget_remaining_fresh(&firm.id, now_ms);
                let balance = self.venue_balance(&firm.actor_id, Wallet::Vault);
                if remaining >= buy_now
                    && balance >= buy_now
                    && self.bot_charge_budget(&firm.id, buy_now)
                {
                    match self.buy_lot_now(&firm.actor_id, &lot.id, now_ms) {
                        Ok(_) => return true,
                        Err(_) => self.bot_refund_budget(&firm.id, buy_now),
                    }
                }
                continue;
            }
            let next = self.lot_min_next_bid(&lot);
            if next > bid_cap {
                continue;
            }
            let remaining = self.bot_budget_remaining_fresh(&firm.id, now_ms);
            let balance = self.venue_balance(&firm.actor_id, Wallet::Vault);
            if remaining < next || balance < next || !self.bot_charge_budget(&firm.id, next) {
                continue;
            }
            match self.place_lot_bid(&firm.actor_id, &lot.id, next, now_ms) {
                Ok(_) => return true,
                Err(_) => self.bot_refund_budget(&firm.id, next),
            }
        }
        false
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
