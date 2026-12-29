//! Lot House bids, anti-snipe, buy-now, watchers and expiry tick hook.

use super::settle::LotPayment;
use super::state::{Lot, LotBid, LotBidStatus, LotKind, LotStatus, LotView};
use crate::error::WorldError;
use crate::ledger::LedgerKind;

impl crate::world::World {
    /// Places a bid on a Collector Auction or Liquidation lot, escrowing the
    /// full amount in Vault Balance. Outbid bidders are refunded immediately.
    /// Bids in the final 5 game minutes extend the lot by 5 minutes (max 6).
    ///
    /// # Errors
    ///
    /// Returns structured lot/bid/access/funds errors.
    #[allow(clippy::too_many_lines)]
    pub fn place_lot_bid(
        &mut self,
        profile_id: &str,
        lot_id: &str,
        amount_cents: i64,
        now_ms: i64,
    ) -> Result<Lot, WorldError> {
        self.ensure_actor_can_act(profile_id)?;
        if let Some(profile) = self.profile(profile_id) {
            if profile.retired {
                return Err(WorldError::ProfileRetired);
            }
        } else if profile_id.trim().is_empty()
            || !self.venue_accounts.accounts.contains_key(profile_id)
        {
            return Err(WorldError::ProfileNotFound);
        }
        let lot = self
            .lots
            .lots
            .get(lot_id)
            .cloned()
            .ok_or(WorldError::LotNotFound)?;
        if !lot.is_live() {
            return Err(WorldError::LotNotOpen);
        }
        if self.world_time_ms >= lot.end_at_ms {
            // Expired buy-now attempts leave the world untouched (including
            // no implicit expiry settlement) and report the lot as closed.
            return Err(WorldError::LotNotOpen);
        }
        if lot.kind == LotKind::BundleBuyNow {
            return Err(WorldError::InvalidLot(
                "bundle lots are buy-now only".to_string(),
            ));
        }
        if let Some(item) = lot
            .items
            .iter()
            .find(|item| !self.is_sku_tradable(&item.sku))
        {
            return Err(WorldError::ItemNotTradable {
                sku: item.sku.clone(),
            });
        }
        self.require_lot_access(profile_id, &lot)?;
        if lot.owner_id == profile_id || lot.owner_profile_id.as_deref() == Some(profile_id) {
            return Err(WorldError::LotSelfBid);
        }
        let minimum = self.lot_min_next_bid(&lot);
        if amount_cents < minimum {
            return Err(WorldError::LotBidTooLow {
                minimum_cents: minimum,
            });
        }
        if self.profile(profile_id).is_none() && self.lot_has_promo_guard(&lot) {
            let max_price = self.bot_lot_max_buy_price(&lot, 9_500);
            if amount_cents > max_price {
                return Err(WorldError::InvalidPrice(
                    "automated bid exceeds promo purchase cost-basis guard".to_string(),
                ));
            }
        }
        let previous = lot
            .highest_bid_id
            .as_deref()
            .and_then(|id| lot.bids.iter().find(|bid| bid.id == id).cloned());
        let same_bidder = previous
            .as_ref()
            .is_some_and(|bid| bid.bidder_id == profile_id && bid.status == LotBidStatus::Active);
        let balance = self.venue_balance(profile_id, domain::enums::Wallet::Vault);
        if same_bidder {
            let prev_amount = previous.as_ref().map_or(0, |bid| bid.amount_cents);
            if balance.saturating_add(prev_amount) < amount_cents {
                return Err(WorldError::InsufficientFunds {
                    required_cents: amount_cents,
                    available_cents: balance.saturating_add(prev_amount),
                });
            }
            if let Some(prev) = &previous {
                self.refund_lot_bidder(profile_id, prev.amount_cents, lot_id, now_ms);
            }
            if self.profile(profile_id).is_some() {
                self.lock_profile_vault_escrow(
                    profile_id,
                    amount_cents,
                    LedgerKind::LotSettlement,
                    Some(lot.id.clone()),
                    "Lot bid escrow",
                    now_ms,
                )?;
            } else {
                self.debit_venue_wallet(
                    profile_id,
                    domain::enums::Wallet::Vault,
                    amount_cents,
                    LedgerKind::LotSettlement,
                    Some(lot.id.clone()),
                    "Lot bid escrow",
                    now_ms,
                )?;
            }
        } else {
            if balance < amount_cents {
                return Err(WorldError::InsufficientFunds {
                    required_cents: amount_cents,
                    available_cents: balance,
                });
            }
            if self.profile(profile_id).is_some() {
                self.lock_profile_vault_escrow(
                    profile_id,
                    amount_cents,
                    LedgerKind::LotSettlement,
                    Some(lot.id.clone()),
                    "Lot bid escrow",
                    now_ms,
                )?;
            } else {
                self.debit_venue_wallet(
                    profile_id,
                    domain::enums::Wallet::Vault,
                    amount_cents,
                    LedgerKind::LotSettlement,
                    Some(lot.id.clone()),
                    "Lot bid escrow",
                    now_ms,
                )?;
            }
            if let Some(prev) = &previous
                && prev.status == LotBidStatus::Active
            {
                self.refund_lot_bidder(&prev.bidder_id, prev.amount_cents, lot_id, now_ms);
            }
        }
        let bid_serial = self.lots.next_bid_serial;
        self.lots.next_bid_serial = bid_serial.saturating_add(1);
        let bid = LotBid {
            id: format!("bid_{bid_serial:06}"),
            bidder_id: profile_id.to_string(),
            amount_cents,
            at_ms: self.world_time_ms,
            status: LotBidStatus::Active,
        };
        let mut stored = self
            .lots
            .lots
            .get(lot_id)
            .cloned()
            .ok_or(WorldError::LotNotFound)?;
        if let Some(prev_id) = stored.highest_bid_id.clone()
            && let Some(prev) = stored.bids.iter_mut().find(|b| b.id == prev_id)
        {
            prev.status = LotBidStatus::Outbid;
        }
        stored.bids.push(bid.clone());
        stored.highest_bid_id = Some(bid.id.clone());
        stored.highest_bidder_id = Some(profile_id.to_string());
        stored.highest_bid_cents = Some(amount_cents);
        stored.current_price_cents = amount_cents;
        stored.min_increment_cents = self.lot_min_increment(amount_cents);
        let config = self.rules.lot_house.clone();
        let remaining_ms = stored.end_at_ms.saturating_sub(self.world_time_ms);
        if remaining_ms > 0
            && remaining_ms <= i64::try_from(config.anti_snipe_window_ms).unwrap_or(300_000)
            && stored.extensions < config.anti_snipe_max_extensions
        {
            stored.end_at_ms = stored
                .end_at_ms
                .saturating_add(i64::try_from(config.anti_snipe_window_ms).unwrap_or(300_000));
            stored.extensions = stored.extensions.saturating_add(1);
        }
        self.lots.lots.insert(lot_id.to_string(), stored.clone());
        if self.profile(profile_id).is_some() {
            self.record_profile_action(profile_id, "lot_bid");
        }
        self.revision = self.revision.saturating_add(1);
        Ok(stored)
    }

    /// Buys a Bundle lot or exercises an auction/liquidation `Buy now`
    /// immediately, refunding any standing highest bidder. Transactional:
    /// leader refunds, payment and transfers roll back together on failure.
    ///
    /// # Errors
    ///
    /// Returns structured lot/access/funds errors.
    pub fn buy_lot_now(
        &mut self,
        profile_id: &str,
        lot_id: &str,
        now_ms: i64,
    ) -> Result<Lot, WorldError> {
        self.ensure_actor_can_act(profile_id)?;
        if let Some(profile) = self.profile(profile_id) {
            if profile.retired {
                return Err(WorldError::ProfileRetired);
            }
        } else if profile_id.trim().is_empty()
            || !self.venue_accounts.accounts.contains_key(profile_id)
        {
            return Err(WorldError::ProfileNotFound);
        }
        let lot = self
            .lots
            .lots
            .get(lot_id)
            .cloned()
            .ok_or(WorldError::LotNotFound)?;
        if !lot.is_live() {
            return Err(WorldError::LotNotOpen);
        }
        if self.world_time_ms >= lot.end_at_ms {
            // Expired buy-now attempts leave the world untouched (including
            // no implicit expiry settlement) and report the lot as closed.
            return Err(WorldError::LotNotOpen);
        }
        if lot.owner_id == profile_id || lot.owner_profile_id.as_deref() == Some(profile_id) {
            return Err(WorldError::LotSelfBid);
        }
        let (price_cents, refund_leader) = match lot.kind {
            LotKind::BundleBuyNow => (lot.price_cents.unwrap_or(lot.start_price_cents), false),
            LotKind::CollectorAuction => {
                let Some(price) = lot.buy_now_cents else {
                    return Err(WorldError::InvalidLot(
                        "this auction has no buy-now price".to_string(),
                    ));
                };
                (price, true)
            }
            LotKind::Liquidation => {
                self.require_lot_access(profile_id, &lot)?;
                let Some(price) = lot.buy_now_cents else {
                    return Err(WorldError::InvalidLot(
                        "this liquidation lot has no buy-now price".to_string(),
                    ));
                };
                (price, true)
            }
        };
        if let Some(item) = lot
            .items
            .iter()
            .find(|item| !self.is_sku_tradable(&item.sku))
        {
            return Err(WorldError::ItemNotTradable {
                sku: item.sku.clone(),
            });
        }
        if self.profile(profile_id).is_none() && self.lot_has_promo_guard(&lot) {
            let max_price = self.bot_lot_max_buy_price(&lot, 11_000);
            if price_cents > max_price {
                return Err(WorldError::InvalidPrice(
                    "automated buy exceeds promo purchase cost-basis guard".to_string(),
                ));
            }
        }
        let balance = self.venue_balance(profile_id, domain::enums::Wallet::Vault);
        if balance < price_cents {
            return Err(WorldError::InsufficientFunds {
                required_cents: price_cents,
                available_cents: balance,
            });
        }
        // Validate settlement preconditions before refunding a previous
        // leader so a failure cannot leave a partial state.
        self.preflight_lot_settlement_for_buy(
            &lot,
            profile_id,
            price_cents,
            LotPayment::DirectDebit,
        )?;
        if refund_leader {
            self.refund_highest_bid(lot_id, now_ms);
        }
        self.settle_lot_internal(
            lot_id,
            profile_id,
            price_cents,
            LotPayment::DirectDebit,
            now_ms,
        )
    }

    /// Returns whether `profile_id` currently watches `lot_id` (read-only
    /// no-op precheck helper).
    ///
    /// # Errors
    ///
    /// Returns structured profile/lot errors.
    pub fn lot_watch_value(&self, profile_id: &str, lot_id: &str) -> Result<bool, WorldError> {
        if self.profile(profile_id).is_none() {
            return Err(WorldError::ProfileNotFound);
        }
        let lot = self.lots.lots.get(lot_id).ok_or(WorldError::LotNotFound)?;
        Ok(lot.watchers.contains(profile_id))
    }

    /// Adds or removes a lot watcher for a profile.
    ///
    /// # Errors
    ///
    /// Returns structured profile/lot errors.
    pub fn set_lot_watch(
        &mut self,
        profile_id: &str,
        lot_id: &str,
        watching: bool,
    ) -> Result<LotView, WorldError> {
        if self.profile(profile_id).is_none() {
            return Err(WorldError::ProfileNotFound);
        }
        let exists = self.lots.lots.contains_key(lot_id);
        if !exists {
            return Err(WorldError::LotNotFound);
        }
        let changed = {
            let lot = self
                .lots
                .lots
                .get_mut(lot_id)
                .ok_or(WorldError::LotNotFound)?;
            if watching {
                lot.watchers.insert(profile_id.to_string())
            } else {
                lot.watchers.remove(profile_id)
            }
        };
        if changed {
            self.revision = self.revision.saturating_add(1);
        }
        self.lot_detail(Some(profile_id), lot_id)
    }

    /// Tick hook: deterministic lot expiry, ending-soon alerts and
    /// auction/liquidation settlement.
    pub(crate) fn tick_lots(&mut self, tick_end_ms: i64) {
        let tick_ms = self.rules.tick_ms.max(1);
        let tick_index = u64::try_from(tick_end_ms.div_euclid(tick_ms)).unwrap_or(0);
        if self.lots.last_tick_index == Some(tick_index) {
            return;
        }
        self.lots.last_tick_index = Some(tick_index);
        let now = self.world_time_ms.max(tick_end_ms);
        let mut due = self.sweep_lot_ending_alerts(now);
        due.sort();
        for lot_id in due {
            let _ = self.settle_due_lot(&lot_id, now);
        }

        // Keep the idempotency set bounded to currently live lots.
        let lots = &mut *self.lots;
        lots.ending_notified.retain(|id| {
            lots.lots
                .get(id)
                .is_some_and(|lot| lot.status == LotStatus::Live)
        });
    }

    /// Notifies owners, watchers and active bidders once per lot when an
    /// auction/liquidation lot enters its final 30 game minutes, returning the
    /// live lots due for settlement in the scanned window.
    #[allow(clippy::too_many_lines)]
    fn sweep_lot_ending_alerts(&mut self, now_ms: i64) -> Vec<String> {
        const ENDING_SOON_MS: i64 = 1_800_000;
        let start = self.venue_expiry_cursors.lots_live.clone();
        let lower = start
            .as_deref()
            .map_or(std::ops::Bound::Unbounded, std::ops::Bound::Included);
        let mut candidates: Vec<(String, String, String, i64, Vec<String>)> = Vec::new();
        let mut due: Vec<String> = Vec::new();
        let mut first_live: Option<String> = None;
        let mut last_seen: Option<&str> = None;
        let mut scanned_any = false;
        for (id, lot) in self
            .lots
            .lots
            .range::<str, _>((lower, std::ops::Bound::Unbounded))
        {
            scanned_any = true;
            last_seen = Some(id.as_str());
            if lot.status != LotStatus::Live {
                continue;
            }
            if first_live.is_none() {
                first_live = Some(id.clone());
            }
            if lot.end_at_ms <= now_ms {
                due.push(id.clone());
                continue;
            }
            if !matches!(lot.kind, LotKind::CollectorAuction | LotKind::Liquidation)
                || lot.end_at_ms.saturating_sub(now_ms) > ENDING_SOON_MS
                || self.lots.ending_notified.contains(&lot.id)
            {
                continue;
            }
            let mut recipients: Vec<String> = Vec::new();
            if let Some(owner) = &lot.owner_profile_id {
                recipients.push(owner.clone());
            }
            recipients.extend(lot.watchers.iter().cloned());
            recipients.extend(
                lot.bids
                    .iter()
                    .filter(|bid| bid.status == LotBidStatus::Active)
                    .map(|bid| bid.bidder_id.clone()),
            );
            recipients.retain(|id| self.profile(id).is_some_and(|profile| !profile.retired));
            recipients.sort();
            recipients.dedup();
            if recipients.is_empty() {
                continue;
            }
            candidates.push((
                lot.id.clone(),
                lot.kind.as_str().to_string(),
                lot.title.clone(),
                lot.end_at_ms,
                recipients,
            ));
        }
        self.venue_expiry_cursors.lots_live = first_live.or_else(|| last_seen.map(str::to_owned));
        if !scanned_any {
            // Preserve the historical fallback when an empty scanned window
            // reset the cursor to None: the following due scan covered all lots.
            due = self
                .lots
                .lots
                .values()
                .filter(|lot| lot.status == LotStatus::Live && lot.end_at_ms <= now_ms)
                .map(|lot| lot.id.clone())
                .collect();
        }
        candidates.sort_by(|a, b| a.0.cmp(&b.0));
        let world_time_ms = self.world_time_ms;
        let mut created = 0usize;
        let mut per_profile: std::collections::BTreeMap<String, usize> =
            std::collections::BTreeMap::new();
        for (lot_id, kind_label, title, end_at_ms, recipients) in candidates {
            if created >= 24 {
                break;
            }
            if !self.lots.ending_notified.insert(lot_id.clone()) {
                continue;
            }
            let minutes = (end_at_ms.saturating_sub(now_ms).max(0) / 60_000).max(1);
            let kind = if kind_label == "liquidation" {
                "liquidation_ending_soon"
            } else {
                "auction_ending_soon"
            };
            let message = format!(
                "{title} ends in about {minutes} game minute(s). Review your bid or watchlist before settlement."
            );
            for profile_id in recipients {
                if created >= 24 {
                    break;
                }
                let count = per_profile.entry(profile_id.clone()).or_insert(0);
                if *count >= 3 {
                    continue;
                }
                if let Some(profile) = self.profile_mut(&profile_id) {
                    profile.push_notification(
                        now_ms,
                        world_time_ms,
                        kind,
                        "Auction ending soon",
                        &message,
                    );
                    *count += 1;
                    created += 1;
                }
            }
        }
        if created > 0 {
            self.revision = self.revision.saturating_add(1);
        }
        due
    }

    /// Convenience helper to list active lots for a profile (used by tests).
    #[must_use]
    pub fn lot_snapshot(&self, lot_id: &str) -> Option<Lot> {
        self.lots.lots.get(lot_id).cloned()
    }
}
