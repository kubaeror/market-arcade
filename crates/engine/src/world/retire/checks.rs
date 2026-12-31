use crate::wanted::WantedStatus;

use super::super::World;

impl World {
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
}
