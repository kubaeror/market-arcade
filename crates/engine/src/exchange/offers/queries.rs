//! Exchange offer visibility lookup and filtered listing.

use super::super::state::{ExchangeOffer, OfferInitiator};
use crate::error::WorldError;

impl crate::world::World {
    /// Returns one offer visible to `profile_id`.
    ///
    /// # Errors
    ///
    /// Returns `offer_not_found` when unknown or not visible.
    pub fn exchange_offer(
        &self,
        profile_id: &str,
        offer_id: &str,
    ) -> Result<ExchangeOffer, WorldError> {
        let offer = self
            .exchange
            .offers
            .get(offer_id)
            .cloned()
            .ok_or(WorldError::OfferNotFound)?;
        if !offer.involves_profile(profile_id) {
            return Err(WorldError::OfferNotFound);
        }
        if offer.status.is_open() && self.exchange_offer_has_non_tradable(&offer) {
            return Err(WorldError::OfferNotFound);
        }
        Ok(offer)
    }

    /// Lists offers visible to `profile_id`, newest first, optionally filtered.
    #[must_use]
    pub fn exchange_offers(
        &self,
        profile_id: &str,
        box_filter: Option<&str>,
    ) -> Vec<ExchangeOffer> {
        let mut offers: Vec<ExchangeOffer> = self
            .exchange
            .offers
            .values()
            .filter(|offer| offer.involves_profile(profile_id))
            .filter(|offer| {
                !(offer.status.is_open() && self.exchange_offer_has_non_tradable(offer))
            })
            .filter(|offer| match box_filter {
                Some("incoming") => {
                    offer.initiator == OfferInitiator::Partner && offer.profile_id == profile_id
                        || offer
                            .partner_id
                            .strip_prefix(crate::venues::PROFILE_PREFIX)
                            .is_some_and(|id| id == profile_id)
                }
                Some("outgoing") => {
                    offer.initiator == OfferInitiator::Profile && offer.profile_id == profile_id
                }
                Some("open") => offer.status.is_open(),
                _ => true,
            })
            .cloned()
            .collect();
        offers.sort_by(|a, b| {
            b.created_at_ms
                .cmp(&a.created_at_ms)
                .then_with(|| b.id.cmp(&a.id))
        });
        offers
    }
}
