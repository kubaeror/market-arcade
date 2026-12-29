//! Complete profile retirement cleanup, quiescence checks and bounded purge.
//!
//! Policy matrix (see `docs/ARCHITECTURE.md` and `docs/API.md`):
//! - Market: cancel all open orders, icebergs and ladders; return escrow.
//! - Exchange: cancel every open offer where the profile is either side
//!   (Exchange offers do not hold escrow; items/cash are validated only at
//!   settlement).
//! - Wanted: cancel open profile ads and refund remaining Vault escrow.
//! - Quiet Desk: cancel/expire every open private deal and release escrow;
//!   drop exposure/depth counters so no leak ticks can target the profile.
//!   Indications/books are platform-managed synthetic liquidity and have no
//!   profile ownership.
//! - Lot House: cancel live profile-owned lots (refunding any highest bidder
//!   and returning items), refund active bids the profile placed on other
//!   live lots and drop the profile from watchers.
//! - Predictions: remove all position rows; open/closed positions are paid
//!   at current CPMM mark from pool cash then reserved house bankroll without
//!   moving prices or charging fees.
//! - Credit: accrue interest, repay from available Vault Balance, release
//!   collateral back to the profile and close the loan; any unpaid secured
//!   debt is booked as bounded House bad debt (no liquidation/notification).
//! - Office / leagues / rivals / watchlist: remove office state, league
//!   membership, active rival assignments and expire open challenges; clear
//!   watchlist alert state. Historical journal/ledger/notifications remain
//!   until the optional retention purge.
//! - Residual cash/escrow is refunded and the profile is marked retired.
//!
//! `purge_retired_profiles(before_ms, limit)` then removes quiesced retired
//! profiles and their per-profile state deterministically; profiles with any
//! remaining open reference are skipped rather than purged unsafely.

use std::collections::BTreeSet;

use domain::enums::Wallet;

use crate::error::WorldError;
use crate::exchange::OfferStatus;
use crate::ledger::LedgerKind;
use crate::lots::LotStatus;
use crate::profile::Profile;
use crate::quiet::QuietDealStatus;
use crate::wanted::WantedStatus;

use super::World;

/// Default retention window for retired profiles before operator purge.
pub const DEFAULT_RETIRED_PROFILE_RETENTION_MS: i64 = 30 * 24 * 60 * 60 * 1_000;
/// Default operator purge batch limit.
pub const DEFAULT_PURGE_LIMIT: usize = 100;
/// Maximum operator purge batch limit per request.
pub const MAX_PURGE_LIMIT: usize = 500;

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

    /// Number of retired profiles currently retained.
    #[must_use]
    pub fn retired_profile_count(&self) -> usize {
        self.profiles
            .iter()
            .filter(|profile| profile.retired)
            .count()
    }

    /// Removes up to `limit` retired profiles whose `retired_at_ms <=
    /// before_ms`, oldest retirement first (deterministic id tie-break).
    /// Only profiles with no remaining open references are purged; skipped
    /// profiles stay retained for a later retry. Returns purged profile ids.
    #[must_use]
    #[allow(clippy::too_many_lines)]
    pub fn purge_retired_profiles(&mut self, before_ms: i64, limit: usize) -> Vec<String> {
        if limit == 0 {
            return Vec::new();
        }
        let bot_stats_before = self.games.bot_stats.len();
        let npc_actors_before = self.games.npc_actors.len();
        self.games.prune_inactive_bot_stats(&self.bots);
        self.games.prune_inactive_npc_actors(&self.bots);
        if self.games.bot_stats.len() != bot_stats_before
            || self.games.npc_actors.len() != npc_actors_before
        {
            self.revision = self.revision.saturating_add(1);
        }
        let mut candidates: Vec<(i64, String)> = self
            .profiles
            .iter()
            .filter(|profile| {
                profile.retired
                    && profile.retired_at_ms.is_some_and(|at| at <= before_ms)
                    && self
                        .active_session
                        .as_ref()
                        .is_none_or(|session| session.profile_id != profile.id)
            })
            .map(|profile| {
                (
                    profile.retired_at_ms.unwrap_or(i64::MAX),
                    profile.id.clone(),
                )
            })
            .collect();
        candidates.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
        let mut purged = Vec::new();
        for (_, profile_id) in candidates {
            if purged.len() >= limit {
                break;
            }
            if self.purge_retired_profile_internal(&profile_id, before_ms) {
                purged.push(profile_id);
            }
        }
        purged
    }

    /// Purges one specific retired profile (used by explicit operator smoke
    /// cleanup) when quiesced. Returns `true` when the profile was removed,
    /// and `false` for a missing, active or non-quiesced profile.
    #[must_use]
    pub fn purge_retired_profile(&mut self, profile_id: &str) -> bool {
        let Some(profile) = self.profile(profile_id).cloned() else {
            return false;
        };
        if !profile.retired {
            return false;
        }
        let now_ms = profile.retired_at_ms.unwrap_or(self.world_time_ms);
        self.purge_retired_profile_internal(profile_id, now_ms)
    }

    fn purge_retired_profile_internal(&mut self, profile_id: &str, now_ms: i64) -> bool {
        let Some(profile) = self.profile(profile_id).cloned() else {
            return false;
        };
        if !profile.retired {
            return false;
        }
        let cleanup_now = self
            .world_time_ms
            .max(profile.retired_at_ms.unwrap_or(now_ms));
        self.cleanup_profile_state_for_retirement(profile_id, cleanup_now);
        self.games.cleanup_profile(profile_id);
        let bot_stats_before = self.games.bot_stats.len();
        let npc_actors_before = self.games.npc_actors.len();
        self.games.prune_inactive_bot_stats(&self.bots);
        self.games.prune_inactive_npc_actors(&self.bots);
        if self.games.bot_stats.len() != bot_stats_before
            || self.games.npc_actors.len() != npc_actors_before
        {
            self.revision = self.revision.saturating_add(1);
        }
        if self.profile_has_open_references(profile_id) {
            return false;
        }
        self.purge_profile_state(profile_id, cleanup_now);
        self.revision = self.revision.saturating_add(1);
        true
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

    /// Whether `profile_id` still has any open/actionable state that would
    /// make purging it unsafe.
    #[must_use]
    pub fn profile_has_open_references(&self, profile_id: &str) -> bool {
        !self.profile_purge_blockers(profile_id).is_empty()
    }

    /// Returns stable blocker tags for every open/actionable reference that
    /// would make purging `profile_id` unsafe. Empty when quiesced.
    #[must_use]
    #[allow(clippy::too_many_lines)]
    pub fn profile_purge_blockers(&self, profile_id: &str) -> Vec<&'static str> {
        let mut blockers = Vec::new();
        if self
            .active_session
            .as_ref()
            .is_some_and(|session| session.profile_id == profile_id)
        {
            blockers.push("active_session");
        }
        if self
            .market
            .book_index
            .open_order_count_for_owner(profile_id)
            > 0
            || self
                .market
                .ladders
                .values()
                .any(|ladder| ladder.owner_id == profile_id && !ladder.cancelled)
            || self.market.icebergs.values().any(|iceberg| {
                iceberg.owner_id == profile_id
                    && iceberg.status == crate::market::state::IcebergStatus::Open
            })
        {
            blockers.push("market_orders");
        }
        if self
            .exchange
            .offers
            .values()
            .any(|offer| offer.status.is_open() && offer.involves_profile(profile_id))
        {
            blockers.push("exchange_offers");
        }
        if self.wanted.ads.values().any(|ad| {
            ad.poster_profile_id.as_deref() == Some(profile_id)
                && (ad.status == WantedStatus::Open || ad.escrow_remaining_cents > 0)
        }) {
            blockers.push("wanted_ads");
        }
        if self.quiet.deals.values().any(|deal| {
            deal.profile_id == profile_id && (deal.status.is_open() || deal.escrow.is_some())
        }) {
            blockers.push("quiet_deals");
        }
        if self.lots.lots.values().any(|lot| {
            lot.is_live()
                && (lot.owner_id == profile_id
                    || lot.owner_profile_id.as_deref() == Some(profile_id)
                    || lot.highest_bidder_id.as_deref() == Some(profile_id)
                    || lot.bids.iter().any(|bid| {
                        bid.bidder_id == profile_id
                            && bid.status == crate::lots::LotBidStatus::Active
                    }))
        }) {
            blockers.push("live_lots_or_bids");
        }
        if self.credit.accounts.get(profile_id).is_some_and(|account| {
            account.loan.is_some()
                || !account.collateral_instances.is_empty()
                || !account.collateral_stacks.is_empty()
        }) {
            blockers.push("credit_account");
        }
        if self.predictions.markets.values().any(|market| {
            market
                .positions
                .get(profile_id)
                .is_some_and(|position| !position.is_empty())
        }) {
            blockers.push("prediction_positions");
        }
        if self.leagues.league.memberships.contains_key(profile_id)
            || self.leagues.rival_challenges.iter().any(|challenge| {
                challenge.profile_id == profile_id
                    && matches!(challenge.status.as_str(), "offered" | "active")
            })
        {
            blockers.push("league_membership");
        }
        if self
            .inventory
            .instances
            .values()
            .any(|instance| instance.owner_id == profile_id && instance.is_escrowed())
            || self
                .inventory
                .stacks
                .values()
                .any(|stack| stack.owner_id == profile_id && stack.is_collateral())
        {
            blockers.push("escrowed_inventory");
        }
        if self
            .profile(profile_id)
            .is_some_and(|profile| profile.escrow != crate::profile::Balances::default())
        {
            blockers.push("escrow_balance");
        }
        if self.has_open_rfq_for_profile(profile_id) {
            blockers.push("rfq_open");
        }
        blockers
    }

    /// Removes a quiesced retired profile and its private per-profile state.
    /// Terminal public history is retained by design: Global Tape prints,
    /// ledger records, public market recent trades, terminal Wanted ads and
    /// fills, Lot House records/bids/settlements, prediction tape entries,
    /// prediction subject references needed for active markets and terminal
    /// Exchange offers shared with another local profile. Private state
    /// (inventory, progression, credit, office, journal, Quiet history,
    /// vault intake quotas, idempotency entries, MIB signals and per-profile
    /// notifications) is removed.
    #[allow(clippy::too_many_lines)]
    fn purge_profile_state(&mut self, profile_id: &str, now_ms: i64) {
        // Deleting the wallet row removes its balances from the money supply;
        // return the residual to the external sector so conservation stays
        // exact (same tracked-remittance contract as retire/buyback flows).
        let (market_cents, vault_cents) = self.profile(profile_id).map_or((0, 0), |profile| {
            (
                profile.balances.market_cents.max(0),
                profile.balances.vault_cents.max(0),
            )
        });
        for (wallet, amount_cents) in [(Wallet::Market, market_cents), (Wallet::Vault, vault_cents)]
        {
            if amount_cents > 0 {
                let _ = crate::economy::remit_to_external(
                    self,
                    profile_id,
                    wallet,
                    amount_cents,
                    "profile purge residual balance remitted to external sector",
                    now_ms,
                );
            }
        }
        let mut removed_item_ids: BTreeSet<String> = BTreeSet::new();
        // Inventory owned by the purged profile.
        let instance_ids: Vec<String> = self
            .inventory
            .instances
            .iter()
            .filter(|(_, instance)| instance.owner_id == profile_id)
            .map(|(id, _)| id.clone())
            .collect();
        let stack_ids: Vec<String> = self
            .inventory
            .stacks
            .iter()
            .filter(|(_, stack)| stack.owner_id == profile_id)
            .map(|(id, _)| id.clone())
            .collect();
        // Validate and commit the complete burn ledger before removing items.
        let bucket = self.supply_owner_bucket(profile_id);
        let mut next_ledger = self.supply_ledger.clone();
        for id in &instance_ids {
            if let Some(instance) = self.inventory.instances.get(id)
                && let Err(_err) =
                    next_ledger.record_burn(&instance.sku, 1, bucket, Some(id), "profile_purge")
            {
                return;
            }
        }
        for id in &stack_ids {
            if let Some(stack) = self.inventory.stacks.get(id)
                && stack.qty > 0
                && let Err(_err) =
                    next_ledger.record_burn(&stack.sku, stack.qty, bucket, None, "profile_purge")
            {
                return;
            }
        }
        self.supply_ledger = next_ledger;
        for id in instance_ids {
            removed_item_ids.insert(id.clone());
            if let Some(removed) = self.inventory.instances.remove(&id) {
                self.inventory
                    .on_instance_removed(&removed.id, &removed.owner_id, &removed.sku);
            }
        }
        for id in stack_ids {
            removed_item_ids.insert(id.clone());
            if let Some(removed) = self.inventory.stacks.remove(&id) {
                self.inventory
                    .on_stack_removed(&removed.id, &removed.owner_id, &removed.sku);
            }
        }
        if !removed_item_ids.is_empty() {
            self.trade_lock_notified
                .retain(|key| !key.split(':').any(|token| removed_item_ids.contains(token)));
        }

        // Market records owned by the profile (terminal history).
        let market_order_ids: Vec<String> = self
            .market
            .book_index
            .all_ids_for_owner(profile_id)
            .cloned()
            .collect();
        for order_id in market_order_ids {
            self.market.remove_stored_order(&order_id);
        }
        self.market
            .ladders
            .retain(|_, ladder| ladder.owner_id != profile_id);
        self.market
            .icebergs
            .retain(|_, iceberg| iceberg.owner_id != profile_id);

        // Exchange: remove private desk offers owned by the deleted profile,
        // but keep terminal offers where another local profile is a
        // counterparty so that profile's trade history stays intact.
        let partner_ref = format!("{}{}", crate::venues::PROFILE_PREFIX, profile_id);
        self.exchange.offers.retain(|_, offer| {
            let deleted_is_player = offer.profile_id == profile_id;
            let deleted_is_partner = offer.partner_id == partner_ref;
            if !deleted_is_player && !deleted_is_partner {
                return true;
            }
            if deleted_is_partner && offer.profile_id != profile_id {
                return true;
            }
            deleted_is_player && offer.partner_id.starts_with(crate::venues::PROFILE_PREFIX)
        });
        self.otc
            .trades
            .retain(|trade| trade.profile_id != profile_id);

        // Wanted ads/fills are public terminal history after cleanup cancelled
        // any open ad (escrow refunded); preserve them.

        // Quiet Desk: remove private per-profile history and scrub leaks.
        let removed_deals: BTreeSet<String> = self
            .quiet
            .deals
            .values()
            .filter(|deal| deal.profile_id == profile_id)
            .map(|deal| deal.id.clone())
            .collect();
        self.quiet
            .deals
            .retain(|_, deal| deal.profile_id != profile_id);
        self.quiet
            .ledger
            .retain(|entry| entry.profile_id != profile_id);
        self.quiet.leaks.retain(|leak| {
            leak.profile_id.as_deref() != Some(profile_id) && !removed_deals.contains(&leak.deal_id)
        });
        self.quiet.exposures.remove(profile_id);
        let depth_prefix = format!("{profile_id}|");
        self.quiet
            .depth_usage
            .retain(|key, _| !key.starts_with(&depth_prefix));

        // Lot House: preserve terminal lots, bids and settlements as public
        // history; only drop watcher entries for the deleted profile.
        for lot in self.lots.lots.values_mut() {
            lot.watchers.remove(profile_id);
        }

        // Credit, vault intake quotas, progression, journal, offline report,
        // catch-up progress.
        self.credit.accounts.remove(profile_id);
        self.vault.quotas.remove(profile_id);
        self.progression.players.remove(profile_id);
        if self
            .catchup_progress
            .as_ref()
            .is_some_and(|progress| progress.profile_id == profile_id)
        {
            self.catchup_progress = None;
        }
        self.trade_journal.profiles.remove(profile_id);
        self.auto_buy.profiles.remove(profile_id);
        self.purge_rfq_profile_state(profile_id);
        self.offline_reports.remove(profile_id);
        for code in self.codes.values_mut() {
            code.redeemed_by.retain(|id| id != profile_id);
        }

        // Office state and guestbook notes authored by the profile.
        self.office.offices.remove(profile_id);
        for office in self.office.offices.values_mut() {
            office.guestbook.retain(|note| note.author_id != profile_id);
        }

        // Rivals / leagues history references.
        self.leagues.rival_assignments.remove(profile_id);
        self.leagues
            .rival_challenges
            .retain(|challenge| challenge.profile_id != profile_id);
        self.leagues
            .rival_messages
            .retain(|message| message.profile_id != profile_id);
        self.leagues
            .rivalry_actions
            .retain(|action| action.profile_id.as_deref() != Some(profile_id));
        self.leagues.league.memberships.remove(profile_id);
        self.leagues.league.trophies.remove(profile_id);
        for week in self.leagues.league.weeks.values_mut() {
            for division in week.divisions.values_mut() {
                division.rows.retain(|row| row.participant_id != profile_id);
                division.promotions.retain(|id| id != profile_id);
                division.demotions.retain(|id| id != profile_id);
                division.top_reward_ids.retain(|id| id != profile_id);
                for (index, row) in division.rows.iter_mut().enumerate() {
                    row.rank = u32::try_from(index + 1).unwrap_or(u32::MAX);
                }
            }
        }
        for season in &mut self.leagues.league.seasons {
            for standings in season.standings.values_mut() {
                standings.retain(|row| row.participant_id != profile_id);
            }
            season
                .champions
                .retain(|_, champion| champion.profile_id.as_deref() != Some(profile_id));
        }
        for issue in &mut self.world_events.gazette_issues {
            issue.rival_watch.retain(|row| row.profile_id != profile_id);
            for table in &mut issue.league_tables {
                table.rows.retain(|row| row.participant_id != profile_id);
            }
        }

        // Predictions: positions are already gone; scrub resolved/void subject
        // refs. Keep an active Open/Closed subject id so `profile_upper_half`
        // resolves NO (missing profile) rather than VOID (missing parameter),
        // and preserve prediction tape entries as public trade history.
        for market in self.predictions.markets.values_mut() {
            market.positions.remove(profile_id);
            let active = matches!(
                market.status,
                crate::predictions::PredictionMarketStatus::Open
                    | crate::predictions::PredictionMarketStatus::Closed
            );
            if !active && market.params.profile_id.as_deref() == Some(profile_id) {
                market.params.profile_id = None;
            }
        }

        // Games profile state/history/stats/preferences/progression, feed and
        // isolated NPC actor records for retired/inactive agents.
        self.games.cleanup_profile(profile_id);
        self.games.prune_inactive_bot_stats(&self.bots);
        self.games.prune_inactive_npc_actors(&self.bots);

        // Idempotency cache entries, MIB signals and private credentials are
        // removed; the append-only ledger is preserved as public history.
        self.idempotency
            .entries
            .retain(|_, entry| entry.profile_id != profile_id);
        self.mib
            .pending
            .retain(|signal| !mib_signal_references_profile(signal, profile_id));
        self.mib
            .collected
            .retain(|signal| !mib_signal_references_profile(signal, profile_id));

        // Finally remove the profile row itself.
        self.profiles.retain(|profile| profile.id != profile_id);
    }
}

fn mib_signal_references_profile(signal: &crate::mib::MibSignal, profile_id: &str) -> bool {
    use crate::mib::MibSignal;
    match signal {
        MibSignal::TapePrint {
            buyer_id,
            seller_id,
            ..
        } => buyer_id == profile_id || seller_id == profile_id,
        MibSignal::CapitalFlow { profile_id: id, .. }
        | MibSignal::LeakSignal { profile_id: id, .. }
        | MibSignal::ExternalFlow { profile_id: id, .. }
        | MibSignal::ReputationSignal { profile_id: id, .. } => id.as_deref() == Some(profile_id),
        MibSignal::SupplyChange { related_id, .. }
        | MibSignal::AttentionSignal { related_id, .. }
        | MibSignal::RumorSignal { related_id, .. } => related_id.as_deref() == Some(profile_id),
        MibSignal::DemandSignal { .. } => false,
    }
}
