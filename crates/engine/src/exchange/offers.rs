//! Exchange offer lifecycle: inbox, create/auto-decision, accept, decline,
//! counter, cancel and expiry.

use super::offer_quote::{validate_and_quote, validate_and_quote_actor};
use super::partners::{
    PartnerItemSide, list_partners, partner_inventory, partner_line_value_cents, partner_name,
};
use super::state::{
    ExchangeOffer, ExchangeOfferRequest, ExchangePreview, OfferInitiator, OfferStatus,
    PartnerDecision,
};
use crate::error::WorldError;
use crate::progression::time::day_index;
use crate::util::fnv1a;
use crate::venues::{StackLine, TRADE_DESK_PARTNER_ID};
use domain::Wallet;
use domain::rng::StreamRng;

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
        let mut new_offer = self.create_exchange_offer(profile_id, request, now_ms)?;
        new_offer.counter_of = Some(offer_id.to_string());
        if let Some(stored) = self.exchange.offers.get_mut(&new_offer.id) {
            stored.counter_of = Some(offer_id.to_string());
        }
        if let Some(stored_old) = self.exchange.offers.get_mut(offer_id) {
            stored_old.status = OfferStatus::Declined;
            stored_old.decline_reason = Some("countered by profile".to_string());
        }
        self.revision = self.revision.saturating_add(1);
        Ok(new_offer)
    }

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

    /// Creates an incoming offer from a contact/bot partner to `profile_id`
    /// for counterparty/bot event hooks. Partner valuation/decision is still
    /// deterministic.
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

    /// Pushes one bounded `exchange_offer_received` notification (and journal
    /// entry) to the recipient profile. Idempotent per offer id.
    pub(super) fn notify_exchange_offer_received(
        &mut self,
        recipient_id: &str,
        offer: &ExchangeOffer,
        counterpart_label: &str,
        at_ms: i64,
    ) {
        let world_time_ms = self.world_time_ms;
        let Some(profile) = self.profile_mut(recipient_id) else {
            return;
        };
        let marker = format!("offer {}", offer.id);
        if profile
            .notifications
            .iter()
            .rev()
            .take(20)
            .any(|note| note.kind == "exchange_offer_received" && note.message.contains(&marker))
        {
            return;
        }
        profile.push_notification(
            at_ms,
            world_time_ms,
            "exchange_offer_received",
            "New Exchange offer",
            &format!(
                "Incoming {marker} from {counterpart_label} awaits your decision; it expires at game time {}.",
                super::super::world_events::calendar::format_time_ms(offer.expires_at_ms)
            ),
        );
        profile.push_journal(
            at_ms,
            world_time_ms,
            "exchange_offer_received",
            &format!("New incoming Exchange {marker}"),
        );
    }

    /// Deterministic autonomous incoming-offer hook: once per game day at
    /// midday, a bounded set of non-retired profiles with Vault balance and no
    /// recent incoming offer receives one valid partner offer (partner gives a
    /// stack, profile pays the Vault top-up). Bounded to one per profile/day,
    /// at most 8 offers per tick and idempotent per tick index; the profile
    /// scan starts at a day-rotated offset so all profiles are served fairly
    /// over time. Safe on catch-up and legacy hydration.
    #[allow(clippy::too_many_lines)]
    pub(crate) fn autonomous_incoming_offers_tick(&mut self, tick_end_ms: i64) {
        let tick_ms = self.rules.tick_ms.max(1);
        let tick_index = u64::try_from(tick_end_ms.div_euclid(tick_ms)).unwrap_or(0);
        if tick_index % 288 != 144
            || self.exchange.last_incoming_offer_tick_index == Some(tick_index)
        {
            return;
        }
        self.exchange.last_incoming_offer_tick_index = Some(tick_index);
        let now = self.world_time_ms.max(tick_end_ms);
        let day = day_index(now);
        let mut profile_ids: Vec<String> = self
            .profiles
            .iter()
            .filter(|profile| !profile.retired)
            .map(|profile| profile.id.clone())
            .collect();
        profile_ids.sort();
        if profile_ids.is_empty() {
            return;
        }
        let profile_count = u64::try_from(profile_ids.len()).unwrap_or(1).max(1);
        let start = usize::try_from(day.wrapping_mul(8) % profile_count).unwrap_or(0);
        profile_ids.rotate_left(start);
        let mut created_total = 0usize;
        for profile_id in profile_ids {
            if created_total >= 8 {
                break;
            }
            let recent_offer = self.exchange.offers.values().any(|offer| {
                offer.profile_id == profile_id
                    && offer.initiator == OfferInitiator::Partner
                    && (offer.status.is_open()
                        || offer.created_at_ms.saturating_add(43_200_000) > now)
            });
            if recent_offer {
                continue;
            }
            let vault_balance = self.venue_balance(&profile_id, Wallet::Vault).max(0);
            if vault_balance < 100 {
                continue;
            }
            let mut partners: Vec<_> = list_partners(self, Some(&profile_id))
                .into_iter()
                .filter(|info| {
                    !info.partner.is_profile()
                        && info.partner.unlocked
                        && info.partner.id != TRADE_DESK_PARTNER_ID
                        && info.inventory_positions > 0
                })
                .collect();
            partners.sort_by(|a, b| a.partner.id.cmp(&b.partner.id));
            if partners.is_empty() {
                continue;
            }
            let salt = day
                .wrapping_mul(0x9E37_79B9_7F4A_7C15)
                .wrapping_add(fnv1a(profile_id.as_bytes()));
            let mut rng = StreamRng::derive(self.seed, "exchange_incoming_offer", salt);
            rng.shuffle(&mut partners);
            for info in partners.into_iter().take(4) {
                let mut options: Vec<(i64, String)> = partner_inventory(self, &info.partner)
                    .into_iter()
                    .filter(|item| item.kind == "stack" && item.qty > 0)
                    .map(|item| {
                        (
                            partner_line_value_cents(
                                self,
                                info.partner.model,
                                &item.sku,
                                None,
                                1,
                                PartnerItemSide::PartnerGives,
                            )
                            .max(1),
                            item.sku,
                        )
                    })
                    .collect();
                options.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
                let margin = info.partner.model.margin_bps().max(0);
                let commission_bps = self.exchange_commission_bps();
                let chosen = options.into_iter().find_map(|(unit_value, sku)| {
                    let topup =
                        crate::valuation::mul_div_sat(unit_value, 10_000 + margin, 10_000).max(1);
                    let commission =
                        crate::valuation::mul_div_sat(unit_value, commission_bps, 10_000).max(0);
                    (topup.saturating_add(commission) <= vault_balance).then_some((sku, topup))
                });
                let Some((sku, topup)) = chosen else {
                    continue;
                };
                let request = ExchangeOfferRequest {
                    partner_id: info.partner.id.clone(),
                    receive_stacks: vec![StackLine { sku, qty: 1 }],
                    profile_topup_cents: topup,
                    message: "Unsolicited Exchange offer".to_string(),
                    ..ExchangeOfferRequest::default()
                };
                if let Ok(offer) = self.create_incoming_exchange_offer(&profile_id, &request, now)
                    && offer.status.is_open()
                {
                    created_total += 1;
                    break;
                }
            }
        }
    }

    /// Tick hook: expires open Exchange offers past their 12 game-hour window
    /// and recapitalizes the Trade Desk sub-wallet from the House Treasury
    /// when it drops below its operating floor (internal transfer, no money
    /// creation).
    pub(crate) fn expire_exchange_offers(&mut self, tick_end_ms: i64) {
        let tick_ms = self.rules.tick_ms.max(1);
        let tick_index = u64::try_from(tick_end_ms.div_euclid(tick_ms)).unwrap_or(0);
        if self.exchange.last_tick_index == Some(tick_index) {
            return;
        }
        self.exchange.last_tick_index = Some(tick_index);
        let now = self.world_time_ms.max(tick_end_ms);
        let mut changed = false;
        for offer in self.exchange.offers.values_mut() {
            if offer.status.is_open() && offer.expires_at_ms <= now {
                offer.status = OfferStatus::Expired;
                offer.decline_reason = Some("offer expired".to_string());
                changed = true;
            }
        }
        let target = self.vault.house.treasury.target_cents.max(0);
        let floor = target / 25;
        let treasury = &self.vault.house.treasury;
        if self.vault.house.trade_desk.cash_cents < floor
            && treasury.reserve_cents > treasury.min_operating_cents
        {
            let shortfall = floor - self.vault.house.trade_desk.cash_cents;
            let spare = treasury.reserve_cents - treasury.min_operating_cents;
            let transfer = shortfall.min(spare).max(0);
            if transfer > 0 {
                self.vault.house.treasury.reserve_cents -= transfer;
                self.vault.house.trade_desk.cash_cents += transfer;
                self.vault.house.trade_desk.pnl_cents =
                    self.vault.house.trade_desk.pnl_cents.saturating_sub(0);
                changed = true;
            }
        }
        if changed {
            self.revision = self.revision.saturating_add(1);
        }
    }
}
