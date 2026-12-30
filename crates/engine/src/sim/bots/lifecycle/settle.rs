use domain::Wallet;

use super::super::BotFirm;
use crate::ledger::LedgerKind;
use crate::world::World;

impl World {
    #[allow(clippy::too_many_lines)]
    pub(super) fn settle_agent_obligations(&mut self, firm_id: &str, actor_id: &str, now_ms: i64) {
        // Market orders, icebergs and ladders (cash/items/stack escrow).
        let _ = self.bot_cancel_all_orders(firm_id, now_ms);
        self.cancel_all_orders_for_owner(actor_id, now_ms);

        // Wanted ads: release remaining Vault escrow.
        let wanted_ids: Vec<(String, i64)> = self
            .wanted
            .ads
            .values()
            .filter(|ad| ad.poster_id == actor_id && ad.status == crate::wanted::WantedStatus::Open)
            .map(|ad| (ad.id.clone(), ad.escrow_remaining_cents))
            .collect();
        let had_wanted_ads = !wanted_ids.is_empty();
        if had_wanted_ads {
            self.bump_wanted_cache_epoch();
        }
        for (id, refund) in wanted_ids {
            if refund > 0 {
                let _ = crate::economy::credit_existing_account(
                    self,
                    actor_id,
                    Wallet::Vault,
                    refund,
                    LedgerKind::WantedSettlement,
                    Some(id.clone()),
                    "Wanted ad cancelled on agent lifecycle transition",
                    now_ms,
                );
            }
            if let Some(ad) = self.wanted.ads.get_mut(&id) {
                ad.escrow_remaining_cents = 0;
                ad.status = crate::wanted::WantedStatus::Cancelled;
            }
        }
        // Credit refreshes may regenerate transient accounting/index views
        // while an ad still carries its old escrow; invalidate again after the
        // mutations so no intermediate view survives.
        if had_wanted_ads {
            self.bump_wanted_cache_epoch();
        }

        // Owned live lots: operator cancel returns items and refunds bids.
        let owned_lot_ids: Vec<String> = self
            .lots
            .lots
            .values()
            .filter(|lot| {
                lot.is_live()
                    && (lot.owner_id == actor_id
                        || lot.owner_profile_id.as_deref() == Some(actor_id))
            })
            .map(|lot| lot.id.clone())
            .collect();
        for lot_id in owned_lot_ids {
            let _ = self.operator_cancel_lot(&lot_id, "agent lifecycle transition", now_ms);
        }

        // Active bids on other lots: refund escrow and clear highest.
        let lot_bids: Vec<(String, Vec<(String, i64)>)> = self
            .lots
            .lots
            .values()
            .filter_map(|lot| {
                let bids: Vec<(String, i64)> = lot
                    .bids
                    .iter()
                    .filter(|bid| {
                        bid.bidder_id == actor_id && bid.status == crate::lots::LotBidStatus::Active
                    })
                    .map(|bid| (bid.id.clone(), bid.amount_cents))
                    .collect();
                (!bids.is_empty()).then(|| (lot.id.clone(), bids))
            })
            .collect();
        for (lot_id, bids) in lot_bids {
            for (bid_id, amount_cents) in bids {
                self.refund_lot_bidder(actor_id, amount_cents, &lot_id, now_ms);
                if let Some(lot) = self.lots.lots.get_mut(&lot_id) {
                    if let Some(bid) = lot.bids.iter_mut().find(|bid| bid.id == bid_id) {
                        bid.status = crate::lots::LotBidStatus::Refunded;
                    }
                    if lot.highest_bid_id.as_deref() == Some(bid_id.as_str()) {
                        lot.highest_bid_id = None;
                        lot.highest_bidder_id = None;
                        lot.highest_bid_cents = None;
                    }
                }
            }
        }

        // Open Quiet deals owned by this actor: release private escrow.
        let quiet_ids: Vec<String> = self
            .quiet
            .deals
            .values()
            .filter(|deal| deal.profile_id == actor_id && deal.status.is_open())
            .map(|deal| deal.id.clone())
            .collect();
        for deal_id in quiet_ids {
            if let Some(mut deal) = self.quiet.deals.get(&deal_id).cloned() {
                self.release_quiet_escrow(&mut deal, now_ms);
                deal.status = crate::quiet::QuietDealStatus::Cancelled;
                deal.decline_reason = Some("agent lifecycle transition".to_string());
                self.quiet.deals.insert(deal_id, deal);
            }
        }

        // Open Exchange offers involving the actor cannot remain actionable.
        for offer in self.exchange.offers.values_mut() {
            if (offer.profile_id == actor_id || offer.partner_actor == actor_id)
                && offer.status.is_open()
            {
                offer.status = crate::exchange::OfferStatus::Cancelled;
                offer.decline_reason = Some("agent lifecycle transition".to_string());
            }
        }

        // Credit: liquidate/close any open loan and release collateral through
        // the canonical conservation-safe path.
        let has_loan = self
            .credit
            .accounts
            .get(actor_id)
            .is_some_and(|account| account.loan.is_some());
        if has_loan {
            self.credit_liquidate_actor(actor_id, now_ms);
        }
        self.settle_interbank_for_actor(actor_id, now_ms);
    }

    /// Whether retiring/bankrupting `bot` would drop active market-maker desks
    /// below the configured minimum coverage floor.
    pub(super) fn market_maker_retirement_breaks_coverage(&self, bot: &BotFirm) -> bool {
        if bot.archetype != "market_maker"
            || !self.rules.simulation.population.enabled
            || !self.liquidity.enabled
        {
            return false;
        }
        let active_mm = self
            .bots
            .bots
            .values()
            .filter(|candidate| candidate.is_active() && candidate.archetype == "market_maker")
            .count();
        let min_desks = usize::from(self.rules.simulation.liquidity.min_desks_per_sku).max(2);
        active_mm == min_desks
    }
}
