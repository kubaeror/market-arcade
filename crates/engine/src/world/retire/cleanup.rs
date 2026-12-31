use crate::error::WorldError;
use crate::exchange::OfferStatus;
use crate::ledger::LedgerKind;
use crate::lots::LotStatus;
use crate::profile::Profile;
use crate::quiet::QuietDealStatus;
use crate::wanted::WantedStatus;

use super::super::World;

impl World {
    /// Retires a profile atomically: ends its session, cleans every open
    /// venue/escrow/credit/prediction/office/league/rival reference, marks it
    /// retired and keeps bounded history under the stable id. The display
    /// name becomes reusable by a new profile.
    ///
    /// # Errors
    ///
    /// Returns [`WorldError::ProfileNotFound`] or
    /// [`WorldError::ProfileAlreadyRetired`].
    pub fn retire_profile(&mut self, profile_id: &str, now_ms: i64) -> Result<Profile, WorldError> {
        let retired = self
            .profile(profile_id)
            .ok_or(WorldError::ProfileNotFound)?
            .retired;
        if retired {
            return Err(WorldError::ProfileAlreadyRetired);
        }
        if let Some(active) = self
            .active_session
            .as_ref()
            .filter(|active| active.profile_id == profile_id)
            .cloned()
        {
            if active.catching_up {
                // Preserve every unprocessed deferred-catch-up tick for the
                // next session. The deferred session advanced `world_time_ms`
                // only through processed chunks while `last_clock_real_ms`
                // stayed at the original select timestamp; rebasing the real
                // clock anchor backward by the remaining game interval (at
                // the offline catch-up speed) makes the next session process
                // exactly the remaining ticks plus any later elapsed time,
                // with no double-processing and no synchronous catch-up loop
                // on the retire request.
                if let Some(progress) = self
                    .catchup_progress
                    .as_ref()
                    .filter(|progress| progress.profile_id == profile_id)
                    .cloned()
                {
                    let remaining_game_ms = progress
                        .target_world_time_ms
                        .saturating_sub(self.world_time_ms)
                        .max(0);
                    if remaining_game_ms > 0 {
                        let offline_speed =
                            i64::try_from(self.rules.offline_catchup_speed.max(1)).unwrap_or(1);
                        let remaining_real_ms = remaining_game_ms / offline_speed;
                        self.last_clock_real_ms =
                            self.last_clock_real_ms.saturating_sub(remaining_real_ms);
                    }
                }
                self.catchup_progress = None;
                self.end_active_session(now_ms);
            } else {
                self.advance_online_to(now_ms);
                self.end_active_session(now_ms);
            }
        }
        if self
            .catchup_progress
            .as_ref()
            .is_some_and(|progress| progress.profile_id == profile_id)
        {
            self.catchup_progress = None;
        }
        self.cleanup_profile_state_for_retirement(profile_id, now_ms);
        let profile = self
            .profile_mut(profile_id)
            .ok_or(WorldError::ProfileNotFound)?;
        profile.retired = true;
        profile.retired_at_ms = Some(now_ms);
        profile.last_played_at_ms = Some(now_ms);
        let snapshot = profile.clone();
        self.revision = self.revision.saturating_add(1);
        Ok(snapshot)
    }

    /// Permanently deletes one profile atomically: ends any active session
    /// (preserving the deferred catch-up window semantics of
    /// [`World::retire_profile`]), runs the complete retirement cleanup, checks
    /// that no open references remain and purges the profile row plus private
    /// profile-scoped state. Terminal public history (Global Tape, ledger
    /// records, terminal Wanted ads/fills, Lot records/bids/settlements,
    /// prediction tape, shared Exchange offers and public recent trades) is
    /// preserved. If any open reference remains, returns
    /// [`WorldError::ProfileDeleteBlocked`] with blocker tags and leaves the
    /// world completely unchanged. Deleting an already-retired profile is
    /// supported; deleting a missing or already-deleted profile returns
    /// [`WorldError::ProfileNotFound`].
    ///
    /// # Errors
    ///
    /// Returns [`WorldError::ProfileNotFound`], [`WorldError::ProfileDeleteBlocked`]
    /// or errors propagated from retirement cleanup.
    pub fn delete_profile(&mut self, profile_id: &str, now_ms: i64) -> Result<Profile, WorldError> {
        let removed = self
            .profile(profile_id)
            .ok_or(WorldError::ProfileNotFound)?
            .clone();
        let mut trial = self.clone();
        if !trial
            .profile(profile_id)
            .is_some_and(|profile| profile.retired)
        {
            trial.retire_profile(profile_id, now_ms)?;
        }
        let cleanup_now = trial.world_time_ms.max(now_ms);
        trial.cleanup_profile_state_for_retirement(profile_id, cleanup_now);
        let blockers = trial.profile_purge_blockers(profile_id);
        if !blockers.is_empty() {
            return Err(WorldError::ProfileDeleteBlocked { blockers });
        }
        trial.purge_profile_state(profile_id, cleanup_now);
        trial.revision = trial.revision.saturating_add(1);
        *self = trial;
        Ok(removed)
    }

    /// Idempotent cleanup of all open state owned by or referencing
    /// `profile_id`. Safe to call on an already-retired profile.
    #[allow(clippy::too_many_lines)]
    pub(crate) fn cleanup_profile_state_for_retirement(&mut self, profile_id: &str, now_ms: i64) {
        if self.profile(profile_id).is_none() {
            return;
        }
        let mut changed = false;

        // 1. Market orders, icebergs and ladders.
        self.cancel_all_orders_for_owner(profile_id, now_ms);

        // 2. Exchange offers (no escrow; open offers must not remain actionable).
        let mut offers_changed = false;
        for offer in self.exchange.offers.values_mut() {
            if offer.status.is_open() && offer.involves_profile(profile_id) {
                offer.status = OfferStatus::Cancelled;
                offer.decline_reason = Some("profile retired".to_string());
                offers_changed = true;
            }
        }
        if offers_changed {
            changed = true;
        }

        // 3. Wanted ads: cancel open ads and refund remaining Vault escrow.
        let ad_ids: Vec<String> = self
            .wanted
            .ads
            .values()
            .filter(|ad| {
                ad.poster_profile_id.as_deref() == Some(profile_id)
                    && (ad.status == WantedStatus::Open || ad.escrow_remaining_cents > 0)
            })
            .map(|ad| ad.id.clone())
            .collect();
        let had_wanted_ads = !ad_ids.is_empty();
        if had_wanted_ads {
            self.bump_wanted_cache_epoch();
        }
        for ad_id in ad_ids {
            let Some(ad) = self.wanted.ads.get(&ad_id).cloned() else {
                continue;
            };
            let refund = ad.escrow_remaining_cents.max(0);
            if refund > 0 {
                self.release_profile_vault_escrow(
                    profile_id,
                    refund,
                    LedgerKind::WantedSettlement,
                    Some(ad.id.clone()),
                    "Wanted ad cancelled on profile retirement",
                    now_ms,
                );
            }
            if let Some(stored) = self.wanted.ads.get_mut(&ad_id) {
                stored.escrow_remaining_cents = 0;
                if stored.status == WantedStatus::Open {
                    stored.status = WantedStatus::Cancelled;
                }
            }
            changed = true;
        }
        if had_wanted_ads {
            self.bump_wanted_cache_epoch();
        }

        // 4. Quiet Desk deals: release escrow, cancel open deals, clear
        // risk counters. Indications are platform-managed and untouched.
        let quiet_ids: Vec<String> = self
            .quiet
            .deals
            .values()
            .filter(|deal| {
                deal.profile_id == profile_id && (deal.status.is_open() || deal.escrow.is_some())
            })
            .map(|deal| deal.id.clone())
            .collect();
        for deal_id in quiet_ids {
            let Some(mut deal) = self.quiet.deals.get(&deal_id).cloned() else {
                continue;
            };
            self.release_quiet_escrow(&mut deal, now_ms);
            if deal.status.is_open() {
                deal.status = QuietDealStatus::Cancelled;
                deal.decline_reason = Some("profile retired".to_string());
            }
            self.quiet.deals.insert(deal_id, deal);
            changed = true;
        }
        if self.quiet.exposures.remove(profile_id).is_some() {
            changed = true;
        }
        let depth_prefix = format!("{profile_id}|");
        let before_depth = self.quiet.depth_usage.len();
        self.quiet
            .depth_usage
            .retain(|key, _| !key.starts_with(&depth_prefix));
        if self.quiet.depth_usage.len() != before_depth {
            changed = true;
        }

        // 5. Lot House: cancel live profile-owned lots, refund their highest
        // bidder, return items; refund active bids by the profile elsewhere.
        let owned_lot_ids: Vec<String> = self
            .lots
            .lots
            .values()
            .filter(|lot| {
                lot.is_live()
                    && (lot.owner_id == profile_id
                        || lot.owner_profile_id.as_deref() == Some(profile_id))
            })
            .map(|lot| lot.id.clone())
            .collect();
        for lot_id in owned_lot_ids {
            let Some(lot) = self.lots.lots.get(&lot_id).cloned() else {
                continue;
            };
            self.refund_highest_bid(&lot_id, now_ms);
            self.return_lot_items(&lot, now_ms);
            if let Some(stored) = self.lots.lots.get_mut(&lot_id) {
                stored.status = LotStatus::Cancelled;
                stored.reason = Some("owner profile retired".to_string());
                stored.closed_at_ms = Some(self.world_time_ms);
            }
            self.route_default_auction_lot_closed(&lot_id, "cancelled", now_ms);
            self.revision = self.revision.saturating_add(1);
            changed = true;
        }
        let bid_lot_ids: Vec<String> = self
            .lots
            .lots
            .values()
            .filter(|lot| {
                lot.is_live()
                    && (lot.highest_bidder_id.as_deref() == Some(profile_id)
                        || lot.bids.iter().any(|bid| {
                            bid.bidder_id == profile_id
                                && bid.status == crate::lots::LotBidStatus::Active
                        }))
            })
            .map(|lot| lot.id.clone())
            .collect();
        for lot_id in bid_lot_ids {
            let Some(lot) = self.lots.lots.get(&lot_id).cloned() else {
                continue;
            };
            let mut refunded = false;
            if lot.highest_bidder_id.as_deref() == Some(profile_id) {
                self.refund_highest_bid(&lot_id, now_ms);
                refunded = true;
            }
            let active_bids: Vec<(String, i64)> = lot
                .bids
                .iter()
                .filter(|bid| {
                    bid.bidder_id == profile_id
                        && bid.status == crate::lots::LotBidStatus::Active
                        && lot.highest_bid_id.as_deref() != Some(bid.id.as_str())
                })
                .map(|bid| (bid.id.clone(), bid.amount_cents))
                .collect();
            for (bid_id, amount) in active_bids {
                self.refund_lot_bidder(profile_id, amount, &lot_id, now_ms);
                if let Some(stored) = self.lots.lots.get_mut(&lot_id)
                    && let Some(bid) = stored.bids.iter_mut().find(|bid| bid.id == bid_id)
                {
                    bid.status = crate::lots::LotBidStatus::Refunded;
                }
                refunded = true;
            }
            if refunded {
                let reset = self
                    .lots
                    .lots
                    .get(&lot_id)
                    .is_some_and(|stored| stored.highest_bid_id.is_none());
                if reset {
                    let start_price = self
                        .lots
                        .lots
                        .get(&lot_id)
                        .map_or(0, |stored| stored.start_price_cents);
                    let increment = self.lot_min_increment(start_price);
                    if let Some(stored) = self.lots.lots.get_mut(&lot_id) {
                        stored.current_price_cents = start_price;
                        stored.min_increment_cents = increment;
                    }
                }
                self.revision = self.revision.saturating_add(1);
                changed = true;
            }
        }
        let mut watchers_changed = false;
        for lot in self.lots.lots.values_mut() {
            if lot.watchers.remove(profile_id) {
                watchers_changed = true;
            }
        }
        if watchers_changed {
            changed = true;
        }

        // 6. Predictions: remove every position row, settling active marks.
        if self.liquidate_prediction_positions_for_retirement(profile_id, now_ms) > 0 {
            changed = true;
        }
        // Also drop any empty/resolved position rows (helper handles all, but
        // this guards legacy snapshots where the row exists with zero shares).
        for market in self.predictions.markets.values_mut() {
            if market.positions.remove(profile_id).is_some() {
                changed = true;
            }
        }

        // 7. Credit: close house loans, repay from available balance, release
        // house collateral, book bounded bad debt; never liquidate/notify.
        self.close_credit_for_retirement(profile_id, now_ms);
        // Settle isolated interbank offers/loans before retirement finalizes.
        self.settle_interbank_for_actor(profile_id, now_ms);

        // 8. Office.
        if self.office.offices.remove(profile_id).is_some() {
            changed = true;
        }
        for office in self.office.offices.values_mut() {
            let before = office.guestbook.len();
            office.guestbook.retain(|note| note.author_id != profile_id);
            if office.guestbook.len() != before {
                changed = true;
            }
        }

        // 9. Leagues and rivals: stop active participation/actions.
        if self.leagues.league.memberships.remove(profile_id).is_some() {
            changed = true;
        }
        if self.leagues.rival_assignments.remove(profile_id).is_some() {
            changed = true;
        }
        for challenge in &mut self.leagues.rival_challenges {
            if challenge.profile_id == profile_id
                && matches!(challenge.status.as_str(), "offered" | "active")
            {
                challenge.status = "expired".to_string();
                changed = true;
            }
        }
        if self.offline_reports.remove(profile_id).is_some() {
            changed = true;
        }

        // 9b. RFQ requests/quotes: cancel/release every open obligation so
        // withdrawal/refund is never double-counted later by expiry/accept.
        if self.cleanup_rfq_for_profile(profile_id, now_ms) {
            changed = true;
        }

        // 10. Profile-scoped transient state and residual escrow safety.
        if let Some(profile) = self.profile_mut(profile_id) {
            if !profile.watchlist.is_empty()
                || !profile.watchlist_last_price_cents.is_empty()
                || !profile.watchlist_seen_promos.is_empty()
                || !profile.price_alerts.is_empty()
                || !profile.trade_favorites.is_empty()
                || profile.prediction_value_cents != 0
                || profile.debt_cents != 0
            {
                changed = true;
            }
            profile.watchlist.clear();
            profile.watchlist_last_price_cents.clear();
            profile.watchlist_seen_promos.clear();
            profile.price_alerts.clear();
            profile.trade_favorites.clear();
            profile.prediction_value_cents = 0;
            profile.debt_cents = 0;
        }
        if self.remove_auto_buy_rules_for_profile(profile_id) {
            changed = true;
        }
        let (market_escrow, vault_escrow) = self.profile(profile_id).map_or((0, 0), |profile| {
            (
                profile.escrow.market_cents.max(0),
                profile.escrow.vault_cents.max(0),
            )
        });
        if market_escrow > 0 {
            self.release_cash_escrow(
                profile_id,
                market_escrow,
                None,
                "Retirement residual escrow refund",
                now_ms,
            );
            changed = true;
        }
        if vault_escrow > 0 {
            self.release_profile_vault_escrow(
                profile_id,
                vault_escrow,
                LedgerKind::Adjustment,
                None,
                "Retirement residual escrow refund",
                now_ms,
            );
            changed = true;
        }
        let games_profiles_before = self.games.profiles.len();
        let games_feed_before = self.games.feed.len();
        let bot_stats_before = self.games.bot_stats.len();
        let npc_actors_before = self.games.npc_actors.len();
        self.games.cleanup_profile(profile_id);
        self.games.prune_inactive_bot_stats(&self.bots);
        self.games.prune_inactive_npc_actors(&self.bots);
        if self.games.profiles.len() != games_profiles_before
            || self.games.feed.len() != games_feed_before
            || self.games.bot_stats.len() != bot_stats_before
            || self.games.npc_actors.len() != npc_actors_before
        {
            changed = true;
        }
        if changed {
            self.revision = self.revision.saturating_add(1);
        }
    }
}
