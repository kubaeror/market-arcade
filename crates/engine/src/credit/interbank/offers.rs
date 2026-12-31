use domain::Wallet;

use super::pricing::actor_is_eligible;
use super::types::{InterbankOffer, InterbankOfferRequest, MAX_INTERBANK_OFFERS};
use crate::error::WorldError;
use crate::valuation::mul_div_sat;
use crate::world::World;

impl World {
    /// Opens a deterministic interbank lending/deposit offer.
    ///
    /// # Errors
    ///
    /// Returns disabled, actor or bound-validation errors without mutation.
    pub fn open_interbank_offer(
        &mut self,
        lender_actor: &str,
        request: &InterbankOfferRequest,
        now_ms: i64,
    ) -> Result<InterbankOffer, WorldError> {
        let cfg = self.interbank_risk_config().clone();
        if !cfg.enabled {
            return Err(WorldError::InterbankDisabled);
        }
        actor_is_eligible(self, lender_actor)?;
        if request.amount_cents <= 0
            || request.amount_cents < cfg.min_principal_cents
            || request.amount_cents > cfg.max_principal_cents
        {
            return Err(WorldError::InterbankRuleViolation(format!(
                "offer amount must be within {}..={} cents",
                cfg.min_principal_cents, cfg.max_principal_cents
            )));
        }
        if request.daily_rate_bps < cfg.min_daily_rate_bps
            || request.daily_rate_bps > cfg.max_daily_rate_bps
        {
            return Err(WorldError::InterbankRuleViolation(format!(
                "offer daily rate must be within {}..={} bps",
                cfg.min_daily_rate_bps, cfg.max_daily_rate_bps
            )));
        }
        if request.tenor_days == 0 || request.tenor_days > cfg.max_tenor_days {
            return Err(WorldError::InterbankRuleViolation(format!(
                "offer tenor must be within 1..={} days",
                cfg.max_tenor_days
            )));
        }
        let max_ltv_bps = request.max_ltv_bps.unwrap_or(cfg.max_ltv_bps);
        if max_ltv_bps == 0 || max_ltv_bps > cfg.max_ltv_bps {
            return Err(WorldError::InterbankRuleViolation(format!(
                "offer max_ltv_bps must be within 1..={}",
                cfg.max_ltv_bps
            )));
        }
        let active_offers = self
            .credit
            .interbank
            .offers
            .values()
            .filter(|offer| offer.active && offer.lender_actor == lender_actor)
            .count();
        if active_offers >= usize::try_from(cfg.max_offers_per_lender).unwrap_or(usize::MAX) {
            return Err(WorldError::InterbankRuleViolation(
                "lender active offer limit reached".to_string(),
            ));
        }
        let available = self.venue_balance(lender_actor, Wallet::Vault);
        if available < request.amount_cents {
            return Err(WorldError::InsufficientFunds {
                required_cents: request.amount_cents,
                available_cents: available,
            });
        }
        let serial = self.credit.interbank.next_offer_serial;
        self.credit.interbank.next_offer_serial = serial.saturating_add(1);
        let offer = InterbankOffer {
            id: format!("ib_offer_{serial:06}"),
            lender_actor: lender_actor.to_string(),
            original_amount_cents: request.amount_cents,
            remaining_cents: request.amount_cents,
            daily_rate_bps: i64::try_from(request.daily_rate_bps).unwrap_or(1_000),
            tenor_days: request.tenor_days,
            max_ltv_bps: i64::try_from(max_ltv_bps).unwrap_or(6_000),
            created_at_ms: self.credit_effective_now(now_ms),
            active: true,
        };
        self.credit
            .interbank
            .offers
            .insert(offer.id.clone(), offer.clone());
        self.prune_interbank_offers();
        self.revision = self.revision.saturating_add(1);
        Ok(offer)
    }

    /// Cancels an active offer owned by `lender_actor`.
    ///
    /// # Errors
    ///
    /// Returns disabled/offer-not-found/ownership errors.
    pub fn cancel_interbank_offer(
        &mut self,
        lender_actor: &str,
        offer_id: &str,
        _now_ms: i64,
    ) -> Result<(), WorldError> {
        if !self.interbank_risk_config().enabled {
            return Err(WorldError::InterbankDisabled);
        }
        let Some(offer) = self.credit.interbank.offers.get_mut(offer_id) else {
            return Err(WorldError::InterbankOfferNotFound);
        };
        if offer.lender_actor != lender_actor {
            return Err(WorldError::InterbankRuleViolation(
                "offer does not belong to lender".to_string(),
            ));
        }
        offer.active = false;
        self.revision = self.revision.saturating_add(1);
        Ok(())
    }

    /// Deterministic agent strategy hook: creates (or returns existing)
    /// lending offer from an agent's live equity/cash. Independent of T29/T30
    /// scheduler; callers may invoke directly.
    ///
    /// # Errors
    ///
    /// Returns [`WorldError::InterbankDisabled`] when disabled.
    pub fn interbank_agent_offer(
        &mut self,
        lender_actor: &str,
        now_ms: i64,
    ) -> Result<Option<InterbankOffer>, WorldError> {
        let cfg = self.interbank_risk_config().clone();
        if !cfg.enabled {
            return Err(WorldError::InterbankDisabled);
        }
        if !cfg.agent_hooks_enabled || actor_is_eligible(self, lender_actor).is_err() {
            return Ok(None);
        }
        if let Some(existing) = self
            .credit
            .interbank
            .offers
            .values()
            .filter(|offer| {
                offer.active && offer.lender_actor == lender_actor && offer.remaining_cents > 0
            })
            .min_by(|a, b| a.id.cmp(&b.id))
            .cloned()
        {
            return Ok(Some(existing));
        }
        let available = self.venue_balance(lender_actor, Wallet::Vault).max(0);
        let net_worth = self
            .agent_financials(lender_actor)
            .map_or(available, |fin| fin.net_worth_cents.max(0));
        let risk_share = mul_div_sat(net_worth.max(1), 2_000, 10_000)
            .max(cfg.min_principal_cents)
            .min(cfg.max_principal_cents);
        let amount = available.min(risk_share).max(0);
        if amount < cfg.min_principal_cents {
            return Ok(None);
        }
        let span = cfg
            .max_daily_rate_bps
            .saturating_sub(cfg.min_daily_rate_bps);
        let base = cfg
            .min_daily_rate_bps
            .saturating_add(span / 4)
            .clamp(cfg.min_daily_rate_bps, cfg.max_daily_rate_bps);
        let tenor = cfg.max_tenor_days.clamp(1, 7);
        let offer = self.open_interbank_offer(
            lender_actor,
            &InterbankOfferRequest {
                amount_cents: amount,
                daily_rate_bps: base,
                tenor_days: tenor,
                max_ltv_bps: Some(cfg.max_ltv_bps),
            },
            now_ms,
        )?;
        Ok(Some(offer))
    }

    fn prune_interbank_offers(&mut self) {
        while self.credit.interbank.offers.len() > MAX_INTERBANK_OFFERS {
            let victim = self
                .credit
                .interbank
                .offers
                .iter()
                .filter(|(_, offer)| !offer.active)
                .min_by(|a, b| {
                    a.1.created_at_ms
                        .cmp(&b.1.created_at_ms)
                        .then_with(|| a.0.cmp(b.0))
                })
                .map(|(id, _)| id.clone())
                .or_else(|| self.credit.interbank.offers.keys().next().cloned());
            let Some(id) = victim else {
                break;
            };
            self.credit.interbank.offers.remove(&id);
        }
    }
}
