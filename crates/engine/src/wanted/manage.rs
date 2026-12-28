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
        self.ensure_actor_can_act(profile_id)?;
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

    /// Cancels an open non-profile/bot wanted ad owned by `poster_id` and
    /// refunds remaining escrow to that actor's Vault venue account.
    ///
    /// # Errors
    ///
    /// Returns structured ad errors; state is unchanged on failure.
    pub fn cancel_actor_wanted_ad(
        &mut self,
        poster_id: &str,
        ad_id: &str,
        now_ms: i64,
    ) -> Result<WantedAd, WorldError> {
        self.ensure_actor_can_act(poster_id)?;
        let ad = self
            .wanted
            .ads
            .get(ad_id)
            .cloned()
            .ok_or(WorldError::WantedAdNotFound)?;
        if ad.poster_id != poster_id || ad.poster_profile_id.is_some() {
            return Err(WorldError::WantedAdNotFound);
        }
        if ad.status != WantedStatus::Open {
            return Err(WorldError::WantedAdClosed);
        }
        let refund = ad.escrow_remaining_cents;
        if refund > 0 {
            crate::economy::credit_existing_account(
                self,
                poster_id,
                Wallet::Vault,
                refund,
                LedgerKind::WantedSettlement,
                Some(ad.id.clone()),
                "Wanted ad cancelled refund",
                now_ms,
            )?;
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

    /// Cancels open bot wanted ads for `sku` priced above a newly active
    /// Vault promo sale price, refunding their escrow to the bot's venue
    /// wallet. Called on promo activation to keep promo→wanted arbitrage away.
    pub(crate) fn cancel_bot_wanted_ads_above_price(
        &mut self,
        sku: &str,
        max_price_cents: i64,
        now_ms: i64,
    ) {
        let ids: Vec<String> = self
            .wanted
            .ads
            .values()
            .filter(|ad| {
                ad.status == WantedStatus::Open
                    && ad.poster_kind == "bot"
                    && ad.criteria.sku.as_deref() == Some(sku)
                    && ad.price_per_unit_cents > max_price_cents
            })
            .map(|ad| ad.id.clone())
            .collect();
        for id in ids {
            let Some(ad) = self.wanted.ads.get(&id).cloned() else {
                continue;
            };
            let refund = ad.escrow_remaining_cents;
            if refund > 0 {
                let _ = crate::economy::credit_existing_account(
                    self,
                    &ad.poster_id,
                    Wallet::Vault,
                    refund,
                    LedgerKind::WantedSettlement,
                    Some(ad.id.clone()),
                    "Wanted ad cancelled for Vault promo",
                    now_ms,
                );
            }
            if let Some(stored) = self.wanted.ads.get_mut(&id) {
                stored.escrow_remaining_cents = 0;
                stored.status = WantedStatus::Cancelled;
            }
        }
    }

    /// Tick/trade sweep: cancels open automated Wanted ads (bot/contact actor
    /// posters) priced above the shared promo/retail automated cap, refunding
    /// their remaining escrow. `only_sku` bounds the sweep to one SKU after a
    /// trade print that can move the Vault retail ask.
    fn cancel_overpriced_automated_wanted_ads(&mut self, only_sku: Option<&str>, now_ms: i64) {
        let ids: Vec<String> = self
            .wanted
            .ads
            .values()
            .filter(|ad| {
                ad.status == WantedStatus::Open
                    && ad.poster_profile_id.is_none()
                    && ad.poster_kind != "profile"
                    && only_sku.is_none_or(|sku| ad.criteria.sku.as_deref() == Some(sku))
                    && ad.criteria.sku.as_deref().is_some_and(|sku| {
                        ad.price_per_unit_cents
                            > self.automated_max_buy_price(sku, ad.price_per_unit_cents)
                    })
            })
            .map(|ad| ad.id.clone())
            .collect();
        for id in ids {
            let Some(ad) = self.wanted.ads.get(&id).cloned() else {
                continue;
            };
            let refund = ad.escrow_remaining_cents;
            if refund > 0 {
                let _ = crate::economy::credit_existing_account(
                    self,
                    &ad.poster_id,
                    Wallet::Vault,
                    refund,
                    LedgerKind::WantedSettlement,
                    Some(ad.id.clone()),
                    "Wanted ad cancelled above automated buy cap",
                    now_ms,
                );
            }
            if let Some(stored) = self.wanted.ads.get_mut(&id) {
                stored.escrow_remaining_cents = 0;
                stored.status = WantedStatus::Cancelled;
            }
        }
    }

    /// Cancels all open automated Wanted ads above their current shared cap.
    pub(crate) fn cancel_overpriced_automated_wanted_ads_tick(&mut self, now_ms: i64) {
        self.cancel_overpriced_automated_wanted_ads(None, now_ms);
    }

    /// Cancels open automated Wanted ads above cap for one SKU after a trade.
    pub(crate) fn cancel_overpriced_automated_wanted_ads_for_sku(
        &mut self,
        sku: &str,
        now_ms: i64,
    ) {
        self.cancel_overpriced_automated_wanted_ads(Some(sku), now_ms);
    }

    /// Bulk promo tick sweep: cancels every open bot wanted ad whose SKU cap
    /// is exceeded, scanning the ad map once for all affected SKUs.
    pub(crate) fn cancel_bot_wanted_ads_above_caps(
        &mut self,
        caps: &std::collections::BTreeMap<String, i64>,
        now_ms: i64,
    ) {
        if caps.is_empty() {
            return;
        }
        let ids: Vec<String> = self
            .wanted
            .ads
            .values()
            .filter(|ad| {
                ad.status == WantedStatus::Open
                    && ad.poster_kind == "bot"
                    && ad
                        .criteria
                        .sku
                        .as_deref()
                        .and_then(|sku| caps.get(sku))
                        .is_some_and(|cap| ad.price_per_unit_cents > *cap)
            })
            .map(|ad| ad.id.clone())
            .collect();
        for id in ids {
            let Some(ad) = self.wanted.ads.get(&id).cloned() else {
                continue;
            };
            let refund = ad.escrow_remaining_cents;
            if refund > 0 {
                let _ = crate::economy::credit_existing_account(
                    self,
                    &ad.poster_id,
                    Wallet::Vault,
                    refund,
                    LedgerKind::WantedSettlement,
                    Some(ad.id.clone()),
                    "Wanted ad cancelled for Vault promo",
                    now_ms,
                );
            }
            if let Some(stored) = self.wanted.ads.get_mut(&id) {
                stored.escrow_remaining_cents = 0;
                stored.status = WantedStatus::Cancelled;
            }
        }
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
        let mut deferred_accounting = std::collections::BTreeSet::new();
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
            } else if refund > 0
                && self.credit_existing_account_deferred(
                    &ad.poster_id,
                    Wallet::Vault,
                    refund,
                    LedgerKind::WantedSettlement,
                    Some(ad.id.clone()),
                    "Wanted ad expired refund",
                    now,
                )
            {
                deferred_accounting.insert(ad.poster_id.clone());
            }
            if let Some(stored) = self.wanted.ads.get_mut(&id) {
                stored.escrow_remaining_cents = 0;
                stored.status = WantedStatus::Expired;
            }
        }
        for actor_id in deferred_accounting {
            self.refresh_agent_accounting_if_bot(&actor_id);
        }
        self.revision = self.revision.saturating_add(1);
    }
}
