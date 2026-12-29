//! Public wanted fulfillment entry points and ad expiry refund.

use domain::enums::Wallet;

use super::super::state::{WantedFulfillRequest, WantedFulfillResult, WantedStatus};
use crate::error::WorldError;
use crate::ledger::LedgerKind;

impl crate::world::World {
    /// Fulfills a Wanted ad from the acting profile's inventory.
    ///
    /// # Errors
    ///
    /// Returns structured ad/criteria/lock/funds errors; state is unchanged
    /// on failure.
    pub fn fulfill_wanted_ad(
        &mut self,
        profile_id: &str,
        ad_id: &str,
        request: &WantedFulfillRequest,
        now_ms: i64,
    ) -> Result<WantedFulfillResult, WorldError> {
        self.ensure_actor_can_act(profile_id)?;
        let profile = self
            .profile(profile_id)
            .ok_or(WorldError::ProfileNotFound)?;
        if profile.retired {
            return Err(WorldError::ProfileRetired);
        }
        self.fulfill_wanted_ad_as(profile_id, ad_id, request, now_ms)
    }

    /// Fulfills a Wanted ad from any actor's inventory (Task 11 bot hook).
    /// Runs transactionally on a clone; any failure leaves state unchanged.
    ///
    /// # Errors
    ///
    /// Returns structured ad/criteria/lock/funds errors.
    pub fn fulfill_wanted_ad_as(
        &mut self,
        seller_id: &str,
        ad_id: &str,
        request: &WantedFulfillRequest,
        now_ms: i64,
    ) -> Result<WantedFulfillResult, WorldError> {
        self.ensure_actor_can_act(seller_id)?;
        if let Some(ad) = self.wanted.ads.get(ad_id)
            && ad.status == WantedStatus::Open
            && ad.expires_at_ms <= self.world_time_ms
        {
            self.expire_one_ad(ad_id, self.world_time_ms);
            return Err(WorldError::WantedAdClosed);
        }
        if self.tick_in_progress && !self.tick_safe_mode {
            // Bot-tick path: execute in place; a mutation failure unwinds to
            // run_one_tick, which restores the tick backup and replays in safe
            // mode (same contract as in-place Market order placement).
            self.order_mutation_started = false;
            let result = self.fulfill_wanted_ad_as_inner(seller_id, ad_id, request, now_ms);
            let mutated = self.order_mutation_started;
            self.order_mutation_started = false;
            if result.is_err() && mutated {
                std::panic::resume_unwind(Box::new(crate::market::orders::OrderAtomicityAbort));
            }
            return result;
        }
        let mut trial = self.clone();
        let result = trial.fulfill_wanted_ad_as_inner(seller_id, ad_id, request, now_ms)?;
        trial.order_mutation_started = false;
        *self = trial;
        Ok(result)
    }

    pub(in crate::wanted) fn expire_one_ad(&mut self, ad_id: &str, now_ms: i64) {
        let Some(ad) = self.wanted.ads.get(ad_id).cloned() else {
            return;
        };
        if ad.status != WantedStatus::Open {
            return;
        }
        let refund = ad.escrow_remaining_cents;
        if let Some(profile_id) = &ad.poster_profile_id {
            if refund > 0 {
                self.release_profile_vault_escrow(
                    profile_id,
                    refund,
                    LedgerKind::WantedSettlement,
                    Some(ad.id.clone()),
                    "Wanted ad expired refund",
                    now_ms,
                );
            }
        } else if refund > 0 {
            let _ = crate::economy::credit_existing_account(
                self,
                &ad.poster_id,
                Wallet::Vault,
                refund,
                LedgerKind::WantedSettlement,
                Some(ad.id.clone()),
                "Wanted ad expired refund",
                now_ms,
            );
        }
        if let Some(stored) = self.wanted.ads.get_mut(ad_id) {
            stored.escrow_remaining_cents = 0;
            stored.status = WantedStatus::Expired;
        }
        self.bump_wanted_cache_epoch();
    }
}
