//! Exchange offer creation, preview and incoming partner offers.

use super::super::offer_quote::{validate_and_quote, validate_and_quote_actor};
use super::super::partners::partner_name;
use super::super::state::{
    ExchangeOffer, ExchangeOfferRequest, ExchangePreview, OfferInitiator, OfferStatus,
    PartnerDecision,
};
use crate::error::WorldError;

impl crate::world::World {
    /// Previews an Exchange offer with partner values, commission and the
    /// partner's automatic decision.
    ///
    /// # Errors
    ///
    /// Returns structured partner/contact/ownership/lock errors.
    pub fn preview_exchange_offer(
        &self,
        profile_id: &str,
        request: &ExchangeOfferRequest,
    ) -> Result<ExchangePreview, WorldError> {
        Ok(validate_and_quote(self, profile_id, request)?.preview)
    }

    /// Creates an Exchange offer. Non-profile partners evaluate immediately:
    /// acceptable offers settle atomically (`accepted`), acceptable-with-gap
    /// offers turn into a `countered` offer, and unreasonable offers are
    /// `declined`. Offers to local profiles stay `pending` in their inbox.
    ///
    /// # Errors
    ///
    /// Returns structured validation, funds, items or contact errors.
    pub fn create_exchange_offer(
        &mut self,
        profile_id: &str,
        request: &ExchangeOfferRequest,
        now_ms: i64,
    ) -> Result<ExchangeOffer, WorldError> {
        self.create_exchange_offer_inner(profile_id, request, now_ms, false)
    }

    /// Creates an Exchange offer from a non-profile bot actor using the same
    /// real partner valuation, decision, settlement, fees and finite accounts.
    ///
    /// # Errors
    ///
    /// Returns structured validation/funds/items/partner errors.
    pub fn create_actor_exchange_offer(
        &mut self,
        actor_id: &str,
        request: &ExchangeOfferRequest,
        now_ms: i64,
    ) -> Result<ExchangeOffer, WorldError> {
        self.create_exchange_offer_inner(actor_id, request, now_ms, true)
    }

    /// Preview an Exchange offer for a non-profile actor.
    ///
    /// # Errors
    ///
    /// Returns structured validation/funds/items/partner errors.
    pub fn preview_actor_exchange_offer(
        &self,
        actor_id: &str,
        request: &ExchangeOfferRequest,
    ) -> Result<ExchangePreview, WorldError> {
        Ok(validate_and_quote_actor(self, actor_id, request)?.preview)
    }

    #[allow(clippy::too_many_lines)]
    fn create_exchange_offer_inner(
        &mut self,
        profile_id: &str,
        request: &ExchangeOfferRequest,
        now_ms: i64,
        actor_mode: bool,
    ) -> Result<ExchangeOffer, WorldError> {
        self.ensure_actor_can_act(profile_id)?;
        let validated = if actor_mode {
            validate_and_quote_actor(self, profile_id, request)?
        } else {
            validate_and_quote(self, profile_id, request)?
        };
        let preview = validated.preview;
        let serial = self.exchange.next_offer_serial;
        self.exchange.next_offer_serial = serial.saturating_add(1);
        let id = format!("xoff_{serial:06}");
        let mut offer = ExchangeOffer {
            id: id.clone(),
            profile_id: profile_id.to_string(),
            partner_id: preview.partner.id.clone(),
            partner_actor: preview.partner.actor_id.clone(),
            model: preview.partner.model,
            initiator: OfferInitiator::Profile,
            status: OfferStatus::Pending,
            profile_gives_instances: request.give_instances.clone(),
            profile_gives_stacks: request.give_stacks.clone(),
            profile_receives_instances: request.receive_instances.clone(),
            profile_receives_stacks: request.receive_stacks.clone(),
            profile_topup_cents: request.profile_topup_cents,
            partner_topup_cents: request.partner_topup_cents,
            commission_bps: preview.commission_bps,
            commission_cents: preview.commission_cents,
            profile_gives_value_cents: preview.profile_gives_value_cents,
            partner_gives_value_cents: preview.partner_gives_value_cents,
            message: request.message.trim().to_string(),
            decline_reason: None,
            counter_profile_topup_cents: None,
            counter_of: None,
            created_at_ms: self.world_time_ms,
            expires_at_ms: preview.expires_at_ms,
            settlement: None,
        };
        match preview.decision {
            PartnerDecision::Manual => {
                self.exchange.offers.insert(id, offer.clone());
                if let Some(recipient_id) = preview.partner.profile_id.clone() {
                    let sender_label = self
                        .profile(profile_id)
                        .map_or_else(|| profile_id.to_string(), |profile| profile.name.clone());
                    self.notify_exchange_offer_received(
                        &recipient_id,
                        &offer,
                        &sender_label,
                        now_ms,
                    );
                }
            }
            PartnerDecision::Decline => {
                offer.status = OfferStatus::Declined;
                offer.decline_reason = preview.reason;
                self.exchange.offers.insert(id, offer.clone());
            }
            PartnerDecision::Counter => {
                offer.status = OfferStatus::Countered;
                offer.counter_profile_topup_cents = preview.counter_profile_topup_cents;
                offer.decline_reason = preview.reason;
                self.exchange.offers.insert(id, offer.clone());
            }
            PartnerDecision::Accept => {
                self.exchange.offers.insert(id.clone(), offer.clone());
                match self.settle_exchange_offer_internal(&id, profile_id, now_ms) {
                    Ok(settled) => return Ok(settled),
                    Err(err) => {
                        self.exchange.offers.remove(&id);
                        return Err(err);
                    }
                }
            }
        }
        self.revision = self.revision.saturating_add(1);
        Ok(offer)
    }

    /// Creates an incoming offer from a contact/bot partner to `profile_id`
    /// for Task 11 hooks. Partner valuation/decision is still deterministic.
    ///
    /// # Errors
    ///
    /// Returns structured validation errors.
    pub fn create_incoming_exchange_offer(
        &mut self,
        profile_id: &str,
        request: &ExchangeOfferRequest,
        now_ms: i64,
    ) -> Result<ExchangeOffer, WorldError> {
        self.ensure_actor_can_act(profile_id)?;
        let validated = validate_and_quote(self, profile_id, request)?;
        let preview = validated.preview;
        if preview.partner.is_profile() {
            return Err(WorldError::InvalidOffer(
                "incoming partner offers require a non-profile partner".to_string(),
            ));
        }
        let counterpart_label = partner_name(self, &preview.partner);
        let serial = self.exchange.next_offer_serial;
        self.exchange.next_offer_serial = serial.saturating_add(1);
        let id = format!("xoff_{serial:06}");
        let offer = ExchangeOffer {
            id: id.clone(),
            profile_id: profile_id.to_string(),
            partner_id: preview.partner.id.clone(),
            partner_actor: preview.partner.actor_id.clone(),
            model: preview.partner.model,
            initiator: OfferInitiator::Partner,
            status: OfferStatus::Pending,
            profile_gives_instances: request.give_instances.clone(),
            profile_gives_stacks: request.give_stacks.clone(),
            profile_receives_instances: request.receive_instances.clone(),
            profile_receives_stacks: request.receive_stacks.clone(),
            profile_topup_cents: request.profile_topup_cents,
            partner_topup_cents: request.partner_topup_cents,
            commission_bps: preview.commission_bps,
            commission_cents: preview.commission_cents,
            profile_gives_value_cents: preview.profile_gives_value_cents,
            partner_gives_value_cents: preview.partner_gives_value_cents,
            message: request.message.trim().to_string(),
            decline_reason: None,
            counter_profile_topup_cents: None,
            counter_of: None,
            created_at_ms: self.world_time_ms,
            expires_at_ms: preview.expires_at_ms,
            settlement: None,
        };
        self.exchange.offers.insert(id, offer.clone());
        self.notify_exchange_offer_received(
            profile_id,
            &offer,
            &counterpart_label,
            now_ms.max(self.world_time_ms),
        );
        self.revision = self.revision.saturating_add(1);
        Ok(offer)
    }
}
