//! Wanted Board cancellation and expiry tick management.

use domain::enums::Wallet;

use super::state::{WantedAd, WantedStatus};
use crate::error::WorldError;
use crate::ledger::LedgerKind;

impl crate::world::World {
    /// Cancels an open profile-owned ad and returns its remaining escrow.
    ///
    /// # Errors
    ///
    /// Returns structured ad errors.
    pub fn cancel_wanted_ad(
        &mut self,
        profile_id: &str,
        ad_id: &str,
        now_ms: i64,
    ) -> Result<WantedAd, WorldError> {
        let ad = self
            .wanted
            .ads
            .get(ad_id)
            .cloned()
            .ok_or(WorldError::WantedAdNotFound)?;
        if ad.poster_profile_id.as_deref() != Some(profile_id) {
            return Err(WorldError::WantedAdNotFound);
        }
        if ad.status != WantedStatus::Open {
            return Err(WorldError::WantedAdClosed);
        }
        let refund = ad.escrow_remaining_cents;
        if refund > 0 {
            self.release_profile_vault_escrow(
                profile_id,
                refund,
                LedgerKind::WantedSettlement,
                Some(ad.id.clone()),
                "Wanted ad cancelled refund",
                now_ms,
            );
        }
        let stored = self
            .wanted
            .ads
            .get_mut(ad_id)
            .ok_or(WorldError::WantedAdNotFound)?;
        stored.escrow_remaining_cents = 0;
        stored.status = WantedStatus::Cancelled;
        let result = stored.clone();
        self.revision = self.revision.saturating_add(1);
        Ok(result)
    }

    /// Tick hook: expires open ads and refunds remaining escrow.
    pub(crate) fn expire_wanted_ads(&mut self, tick_end_ms: i64) {
        let tick_ms = self.rules.tick_ms.max(1);
        let tick_index = u64::try_from(tick_end_ms.div_euclid(tick_ms)).unwrap_or(0);
        if self.wanted.last_tick_index == Some(tick_index) {
            return;
        }
        self.wanted.last_tick_index = Some(tick_index);
        let now = self.world_time_ms.max(tick_end_ms);
        let ids: Vec<String> = self
            .wanted
            .ads
            .values()
            .filter(|ad| ad.status == WantedStatus::Open && ad.expires_at_ms <= now)
            .map(|ad| ad.id.clone())
            .collect();
        if ids.is_empty() {
            return;
        }
        for id in ids {
            let Some(ad) = self.wanted.ads.get(&id).cloned() else {
                continue;
            };
            let refund = ad.escrow_remaining_cents;
            if let Some(profile_id) = &ad.poster_profile_id {
                if refund > 0 {
                    self.release_profile_vault_escrow(
                        profile_id,
                        refund,
                        LedgerKind::WantedSettlement,
                        Some(ad.id.clone()),
                        "Wanted ad expired refund",
                        now,
                    );
                }
            } else if refund > 0 {
                self.credit_venue_wallet(
                    &ad.poster_id,
                    Wallet::Vault,
                    refund,
                    LedgerKind::WantedSettlement,
                    Some(ad.id.clone()),
                    "Wanted ad expired refund",
                    now,
                );
            }
            if let Some(stored) = self.wanted.ads.get_mut(&id) {
                stored.escrow_remaining_cents = 0;
                stored.status = WantedStatus::Expired;
            }
        }
        self.revision = self.revision.saturating_add(1);
    }
}
