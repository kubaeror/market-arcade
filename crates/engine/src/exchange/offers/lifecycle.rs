//! Profile-side Exchange offer transitions: accept, decline, cancel, counter.

use super::super::state::{ExchangeOffer, ExchangeOfferRequest, OfferInitiator, OfferStatus};
use crate::error::WorldError;

impl crate::world::World {
    /// Accepts an incoming/countered Exchange offer and settles atomically.
    ///
    /// # Errors
    ///
    /// Returns structured offer/ownership/funds errors.
    pub fn accept_exchange_offer(
        &mut self,
        profile_id: &str,
        offer_id: &str,
        now_ms: i64,
    ) -> Result<ExchangeOffer, WorldError> {
        self.ensure_actor_can_act(profile_id)?;
        let offer = self
            .exchange
            .offers
            .get(offer_id)
            .cloned()
            .ok_or(WorldError::OfferNotFound)?;
        if !offer.involves_profile(profile_id) {
            return Err(WorldError::OfferNotFound);
        }
        if !offer.status.is_open() {
            return Err(WorldError::OfferNotPending);
        }
        if offer.expires_at_ms <= self.world_time_ms {
            if let Some(stored) = self.exchange.offers.get_mut(offer_id) {
                stored.status = OfferStatus::Expired;
                stored.decline_reason = Some("offer expired".to_string());
            }
            self.revision = self.revision.saturating_add(1);
            return Err(WorldError::OfferNotPending);
        }
        let actor_profile = offer.profile_id != profile_id;
        match (offer.status, offer.initiator) {
            (OfferStatus::Pending, OfferInitiator::Profile) if !actor_profile => {
                return Err(WorldError::InvalidOffer(
                    "cannot accept your own outgoing offer".to_string(),
                ));
            }
            (OfferStatus::Pending, OfferInitiator::Partner) if actor_profile => {
                return Err(WorldError::InvalidOffer(
                    "only the profile side can accept this incoming offer".to_string(),
                ));
            }
            (OfferStatus::Pending, OfferInitiator::Partner | OfferInitiator::Profile)
            | (OfferStatus::Countered, _) => {}
            _ => return Err(WorldError::OfferNotPending),
        }
        if offer.status == OfferStatus::Countered && offer.profile_id != profile_id {
            return Err(WorldError::InvalidOffer(
                "only the profile side can accept a counteroffer".to_string(),
            ));
        }
        self.settle_exchange_offer_internal(offer_id, profile_id, now_ms)
    }

    /// Declines an incoming or countered Exchange offer.
    ///
    /// # Errors
    ///
    /// Returns structured offer errors.
    pub fn decline_exchange_offer(
        &mut self,
        profile_id: &str,
        offer_id: &str,
        reason: Option<&str>,
    ) -> Result<ExchangeOffer, WorldError> {
        self.ensure_actor_can_act(profile_id)?;
        let offer = self
            .exchange
            .offers
            .get(offer_id)
            .cloned()
            .ok_or(WorldError::OfferNotFound)?;
        if !offer.involves_profile(profile_id) || !offer.status.is_open() {
            return Err(WorldError::OfferNotFound);
        }
        if offer.profile_id == profile_id
            && offer.initiator == OfferInitiator::Profile
            && offer.status == OfferStatus::Pending
        {
            return Err(WorldError::InvalidOffer(
                "use cancel to withdraw your own outgoing offer".to_string(),
            ));
        }
        let stored = self
            .exchange
            .offers
            .get_mut(offer_id)
            .ok_or(WorldError::OfferNotFound)?;
        stored.status = OfferStatus::Declined;
        stored.decline_reason =
            Some(reason.map_or_else(|| "declined by profile".to_string(), str::to_string));
        let result = stored.clone();
        self.revision = self.revision.saturating_add(1);
        Ok(result)
    }

    /// Cancels the profile's own pending/countered offer.
    ///
    /// # Errors
    ///
    /// Returns structured offer errors.
    pub fn cancel_exchange_offer(
        &mut self,
        profile_id: &str,
        offer_id: &str,
    ) -> Result<ExchangeOffer, WorldError> {
        self.ensure_actor_can_act(profile_id)?;
        let offer = self
            .exchange
            .offers
            .get(offer_id)
            .cloned()
            .ok_or(WorldError::OfferNotFound)?;
        if offer.profile_id != profile_id || offer.initiator != OfferInitiator::Profile {
            return Err(WorldError::OfferNotFound);
        }
        if !offer.status.is_open() {
            return Err(WorldError::OfferNotPending);
        }
        let stored = self
            .exchange
            .offers
            .get_mut(offer_id)
            .ok_or(WorldError::OfferNotFound)?;
        stored.status = OfferStatus::Cancelled;
        let result = stored.clone();
        self.revision = self.revision.saturating_add(1);
        Ok(result)
    }

    /// Counters an incoming/countered offer by withdrawing it and sending a
    /// new offer built from `request`.
    ///
    /// # Errors
    ///
    /// Returns structured offer validation errors.
    pub fn counter_exchange_offer(
        &mut self,
        profile_id: &str,
        offer_id: &str,
        request: &ExchangeOfferRequest,
        now_ms: i64,
    ) -> Result<ExchangeOffer, WorldError> {
        self.ensure_actor_can_act(profile_id)?;
        let old = self
            .exchange
            .offers
            .get(offer_id)
            .cloned()
            .ok_or(WorldError::OfferNotFound)?;
        if !old.involves_profile(profile_id) || !old.status.is_open() {
            return Err(WorldError::OfferNotFound);
        }
        if old.profile_id == profile_id
            && old.initiator == OfferInitiator::Profile
            && old.status == OfferStatus::Pending
        {
            return Err(WorldError::InvalidOffer(
                "cannot counter your own outgoing offer".to_string(),
            ));
        }
        let max_rounds =
            if self.realism_enabled() && self.rules.simulation.realism.negotiation_depth_enabled {
                u32::from(self.rules.simulation.realism.max_negotiation_rounds.max(1))
            } else {
                u32::MAX
            };
        if self.exchange_negotiation_depth(offer_id).saturating_add(1) > max_rounds {
            return Err(WorldError::RealismRuleViolation(
                "negotiation round cap reached".to_string(),
            ));
        }
        let mut new_offer = self.create_exchange_offer(profile_id, request, now_ms)?;
        new_offer.counter_of = Some(offer_id.to_string());
        if let Some(stored) = self.exchange.offers.get_mut(&new_offer.id) {
            stored.counter_of = Some(offer_id.to_string());
        }
        if let Some(stored_old) = self.exchange.offers.get_mut(offer_id) {
            stored_old.status = OfferStatus::Declined;
            stored_old.decline_reason = Some("countered by profile".to_string());
        }
        self.note_exchange_negotiation(
            offer_id,
            &new_offer.id,
            profile_id,
            &old.partner_id,
            now_ms,
        )?;
        self.revision = self.revision.saturating_add(1);
        Ok(new_offer)
    }
}
