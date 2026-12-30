use domain::enums::Wallet;

use crate::error::WorldError;
use crate::ledger::LedgerKind;
use crate::world::World;

use super::truncate_chars;
use super::types::{
    MAX_NEGOTIATION_RECORDS, MAX_NEGOTIATION_THREADS, MAX_NOTE_CHARS, NegotiationRecord,
    WantedNegotiationOutcome,
};

impl World {
    #[allow(clippy::too_many_arguments)]
    fn record_negotiation_record(
        &mut self,
        venue: &str,
        root_id: &str,
        parent_id: Option<&str>,
        round: u32,
        actor_id: &str,
        counterparty_id: &str,
        price_per_unit_cents: Option<i64>,
        quantity: Option<u64>,
        status: &str,
        note: &str,
        now_ms: i64,
    ) -> NegotiationRecord {
        let cfg = self.rules.simulation.realism.clone();
        let serial = self.realism.negotiations.next_serial.max(1);
        let record = NegotiationRecord {
            id: format!("neg_{serial:06}"),
            venue: venue.to_string(),
            root_id: root_id.to_string(),
            parent_id: parent_id.map(str::to_string),
            round,
            actor_id: actor_id.to_string(),
            counterparty_id: counterparty_id.to_string(),
            price_per_unit_cents,
            quantity,
            status: status.to_string(),
            note: truncate_chars(note, MAX_NOTE_CHARS),
            created_at_ms: now_ms,
            updated_at_ms: now_ms,
        };
        self.realism.negotiations.next_serial = serial.saturating_add(1);
        self.realism.negotiations.total_rounds =
            self.realism.negotiations.total_rounds.saturating_add(1);
        self.realism.negotiations.records.push(record.clone());
        let cap = usize::try_from(cfg.max_negotiation_records)
            .unwrap_or(MAX_NEGOTIATION_RECORDS)
            .min(MAX_NEGOTIATION_RECORDS);
        if self.realism.negotiations.records.len() > cap {
            let overflow = self.realism.negotiations.records.len() - cap;
            self.realism.negotiations.records.drain(0..overflow);
        }
        record
    }

    fn update_negotiation_status(
        &mut self,
        id: &str,
        status: &str,
        now_ms: i64,
    ) -> Option<NegotiationRecord> {
        let record = self
            .realism
            .negotiations
            .records
            .iter_mut()
            .find(|record| record.id == id)?;
        record.status = status.to_string();
        record.updated_at_ms = now_ms;
        Some(record.clone())
    }

    /// Returns the current counteroffer chain depth for an Exchange offer.
    #[must_use]
    pub fn exchange_negotiation_depth(&self, offer_id: &str) -> u32 {
        let mut depth = 0u32;
        let mut cursor = self
            .exchange
            .offers
            .get(offer_id)
            .and_then(|offer| offer.counter_of.clone());
        let mut hops = 0u8;
        while let Some(id) = cursor {
            if hops >= 16 {
                break;
            }
            hops += 1;
            depth = depth.saturating_add(1);
            cursor = self
                .exchange
                .offers
                .get(&id)
                .and_then(|offer| offer.counter_of.clone());
        }
        depth
    }

    /// Returns the current counteroffer chain depth for a Quiet deal.
    #[must_use]
    pub fn quiet_negotiation_depth(&self, deal_id: &str) -> u32 {
        let mut depth = 0u32;
        let mut cursor = self
            .quiet
            .deals
            .get(deal_id)
            .and_then(|deal| deal.counter_of.clone());
        let mut hops = 0u8;
        while let Some(id) = cursor {
            if hops >= 16 {
                break;
            }
            hops += 1;
            depth = depth.saturating_add(1);
            cursor = self
                .quiet
                .deals
                .get(&id)
                .and_then(|deal| deal.counter_of.clone());
        }
        depth
    }

    /// Enforces the configured negotiation round cap and records an Exchange
    /// counteroffer round. Returns `Err` when the cap is exceeded.
    pub(crate) fn note_exchange_negotiation(
        &mut self,
        old_offer_id: &str,
        new_offer_id: &str,
        actor_id: &str,
        partner_id: &str,
        now_ms: i64,
    ) -> Result<(), WorldError> {
        if !self.realism_enabled() || !self.rules.simulation.realism.negotiation_depth_enabled {
            return Ok(());
        }
        let max_rounds = u32::from(self.rules.simulation.realism.max_negotiation_rounds.max(1));
        let depth = self.exchange_negotiation_depth(old_offer_id);
        let next_round = depth.saturating_add(1);
        if next_round > max_rounds {
            return Err(WorldError::RealismRuleViolation(
                "negotiation round cap reached".to_string(),
            ));
        }
        let _ = self.record_negotiation_record(
            "exchange",
            old_offer_id,
            Some(old_offer_id),
            next_round,
            actor_id,
            partner_id,
            None,
            None,
            "open",
            "exchange counteroffer",
            now_ms,
        );
        let _ = new_offer_id;
        Ok(())
    }

    /// Enforces the configured negotiation round cap and records a Quiet
    /// counteroffer round.
    pub(crate) fn note_quiet_negotiation(
        &mut self,
        old_deal_id: &str,
        actor_id: &str,
        counterparty_id: &str,
        now_ms: i64,
    ) -> Result<(), WorldError> {
        if !self.realism_enabled() || !self.rules.simulation.realism.negotiation_depth_enabled {
            return Ok(());
        }
        let max_rounds = u32::from(self.rules.simulation.realism.max_negotiation_rounds.max(1));
        let depth = self.quiet_negotiation_depth(old_deal_id);
        let next_round = depth.saturating_add(1);
        if next_round > max_rounds {
            return Err(WorldError::RealismRuleViolation(
                "negotiation round cap reached".to_string(),
            ));
        }
        let _ = self.record_negotiation_record(
            "quiet",
            old_deal_id,
            Some(old_deal_id),
            next_round,
            actor_id,
            counterparty_id,
            None,
            None,
            "open",
            "quiet counteroffer",
            now_ms,
        );
        Ok(())
    }

    /// Records a Wanted seller counteroffer against an open ad. The poster can
    /// accept/decline via [`Self::respond_wanted_counter`].
    ///
    /// # Errors
    ///
    /// Returns disabled/validation/round-cap/ad errors without mutation.
    pub fn counter_wanted_ad(
        &mut self,
        seller_id: &str,
        ad_id: &str,
        price_per_unit_cents: i64,
        now_ms: i64,
    ) -> Result<NegotiationRecord, WorldError> {
        if !self.realism_enabled() || !self.rules.simulation.realism.negotiation_depth_enabled {
            return Err(WorldError::RealismDisabled);
        }
        self.ensure_actor_can_act(seller_id)?;
        let ad = self
            .wanted
            .ads
            .get(ad_id)
            .cloned()
            .ok_or(WorldError::WantedAdNotFound)?;
        if ad.status != crate::wanted::WantedStatus::Open {
            return Err(WorldError::WantedAdClosed);
        }
        if ad.expires_at_ms <= self.world_time_ms.max(now_ms) {
            return Err(WorldError::WantedAdClosed);
        }
        if ad.poster_id == seller_id || ad.poster_profile_id.as_deref() == Some(seller_id) {
            return Err(WorldError::InvalidWantedAd(
                "cannot counter your own wanted ad".to_string(),
            ));
        }
        if price_per_unit_cents <= 0 || price_per_unit_cents > 1_000_000_000_000 {
            return Err(WorldError::RealismRuleViolation(
                "counter price must be positive and bounded".to_string(),
            ));
        }
        if self.profile(seller_id).is_none()
            && !self.venue_accounts.accounts.contains_key(seller_id)
            && self.firm_id_for_actor_alias(seller_id).is_none()
        {
            return Err(WorldError::ProfileNotFound);
        }
        let max_rounds = u32::from(self.rules.simulation.realism.max_negotiation_rounds.max(1));
        let prior_round = self
            .realism
            .negotiations
            .wanted_rounds
            .get(ad_id)
            .copied()
            .unwrap_or(0);
        let round = prior_round.saturating_add(1);
        if round > max_rounds {
            return Err(WorldError::RealismRuleViolation(
                "negotiation round cap reached".to_string(),
            ));
        }
        let parent_id = self
            .realism
            .negotiations
            .records
            .iter()
            .rev()
            .find(|record| record.venue == "wanted" && record.root_id == ad_id)
            .map(|record| record.id.clone());
        let counterparty = ad.poster_profile_id.as_deref().unwrap_or(&ad.poster_id);
        let record = self.record_negotiation_record(
            "wanted",
            ad_id,
            parent_id.as_deref(),
            round,
            seller_id,
            counterparty,
            Some(price_per_unit_cents),
            Some(ad.remaining),
            "open",
            "wanted price counteroffer",
            now_ms,
        );
        if !self.realism.negotiations.wanted_rounds.contains_key(ad_id) {
            while self.realism.negotiations.wanted_rounds.len() >= MAX_NEGOTIATION_THREADS {
                let Some(victim) = self
                    .realism
                    .negotiations
                    .wanted_rounds
                    .keys()
                    .next()
                    .cloned()
                else {
                    break;
                };
                self.realism.negotiations.wanted_rounds.remove(&victim);
            }
        }
        self.realism
            .negotiations
            .wanted_rounds
            .insert(ad_id.to_string(), round);
        self.revision = self.revision.saturating_add(1);
        Ok(record)
    }

    /// Poster response to a Wanted counteroffer. Accepting adjusts the ad price
    /// and escrow for the remaining quantity and settles one or more matching
    /// units from the seller's real inventory at the negotiated price.
    ///
    /// # Errors
    ///
    /// Returns disabled, ad/negotiation or funds/inventory errors; state is
    /// unchanged on failure.
    #[allow(clippy::too_many_lines)]
    pub fn respond_wanted_counter(
        &mut self,
        poster_id: &str,
        negotiation_id: &str,
        accept: bool,
        now_ms: i64,
    ) -> Result<WantedNegotiationOutcome, WorldError> {
        if !self.realism_enabled() || !self.rules.simulation.realism.negotiation_depth_enabled {
            return Err(WorldError::RealismDisabled);
        }
        self.ensure_actor_can_act(poster_id)?;
        let record = self
            .realism
            .negotiations
            .records
            .iter()
            .find(|record| record.id == negotiation_id)
            .cloned()
            .ok_or(WorldError::InvalidWantedAd(
                "negotiation record not found".to_string(),
            ))?;
        if record.venue != "wanted" || record.status != "open" {
            return Err(WorldError::RealismRuleViolation(
                "negotiation is not an open wanted counteroffer".to_string(),
            ));
        }
        let ad = self
            .wanted
            .ads
            .get(&record.root_id)
            .cloned()
            .ok_or(WorldError::WantedAdNotFound)?;
        let poster_matches = ad.poster_id == poster_id
            || ad.poster_profile_id.as_deref() == Some(poster_id)
            || record.counterparty_id == poster_id;
        if !poster_matches {
            return Err(WorldError::InvalidWantedAd(
                "only the ad poster can respond to this counteroffer".to_string(),
            ));
        }
        if ad.status != crate::wanted::WantedStatus::Open {
            return Err(WorldError::WantedAdClosed);
        }
        if !accept {
            let updated = self
                .update_negotiation_status(negotiation_id, "declined", now_ms)
                .unwrap_or(record);
            self.revision = self.revision.saturating_add(1);
            return Ok(WantedNegotiationOutcome {
                negotiation_id: updated.id,
                ad_id: ad.id,
                status: "declined".to_string(),
                paid_cents: 0,
                filled_units: 0,
            });
        }
        let new_price = record
            .price_per_unit_cents
            .filter(|price| *price > 0)
            .ok_or_else(|| {
                WorldError::RealismRuleViolation("counteroffer price missing".to_string())
            })?;
        let seller_id = record.actor_id.clone();
        let mut trial = self.clone();
        let old_escrow = ad.escrow_remaining_cents.max(0);
        let remaining_i64 = i64::try_from(ad.remaining).unwrap_or(i64::MAX);
        let new_escrow = new_price
            .checked_mul(remaining_i64)
            .ok_or_else(|| WorldError::InvalidAmount("wanted escrow overflow".to_string()))?;
        let diff = new_escrow.saturating_sub(old_escrow);
        let poster_is_profile = ad
            .poster_profile_id
            .as_deref()
            .is_some_and(|poster| poster == ad.poster_id);
        if diff > 0 {
            if poster_is_profile {
                trial.lock_profile_vault_escrow(
                    &ad.poster_id,
                    diff,
                    LedgerKind::WantedSettlement,
                    Some(ad.id.clone()),
                    "Wanted counteroffer top-up",
                    now_ms,
                )?;
            } else {
                trial.debit_venue_wallet(
                    &ad.poster_id,
                    Wallet::Vault,
                    diff,
                    LedgerKind::WantedSettlement,
                    Some(ad.id.clone()),
                    "Wanted counteroffer top-up",
                    now_ms,
                )?;
            }
        } else if diff < 0 {
            let release = -diff;
            if poster_is_profile {
                trial.release_profile_vault_escrow(
                    &ad.poster_id,
                    release,
                    LedgerKind::WantedSettlement,
                    Some(ad.id.clone()),
                    "Wanted counteroffer escrow reduction",
                    now_ms,
                );
            } else {
                crate::economy::credit_existing_account(
                    &mut trial,
                    &ad.poster_id,
                    Wallet::Vault,
                    release,
                    LedgerKind::WantedSettlement,
                    Some(ad.id.clone()),
                    "Wanted counteroffer escrow reduction",
                    now_ms,
                )?;
            }
        }
        if let Some(stored) = trial.wanted.ads.get_mut(&ad.id) {
            stored.price_per_unit_cents = new_price;
            stored.escrow_remaining_cents = new_escrow;
        }
        trial.bump_wanted_cache_epoch();
        let fill = trial.bot_fulfill_wanted_ad(&ad.id, &seller_id, now_ms)?;
        let paid_cents = fill.payout_cents;
        let filled_units = fill.qty;
        if let Some(stored) = trial
            .realism
            .negotiations
            .records
            .iter_mut()
            .find(|item| item.id == negotiation_id)
        {
            stored.status = "settled".to_string();
            stored.updated_at_ms = now_ms;
        }
        trial.revision = trial.revision.saturating_add(1);
        *self = trial;
        Ok(WantedNegotiationOutcome {
            negotiation_id: negotiation_id.to_string(),
            ad_id: ad.id,
            status: "settled".to_string(),
            paid_cents,
            filled_units,
        })
    }
}
