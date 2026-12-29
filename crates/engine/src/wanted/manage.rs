//! Wanted Board cancellation and expiry tick management.

use domain::enums::Wallet;

use super::state::{WantedAd, WantedStatus};
use crate::error::WorldError;
use crate::ledger::LedgerKind;

impl crate::world::World {
    pub(crate) fn wanted_cache_identity(&self) -> crate::cow::CowSlotIdentity {
        crate::cow::CowSlotIdentity {
            lineage: self.wanted.lineage(),
            generation: self.wanted.content_epoch.get(),
            ptr_id: 0,
        }
    }

    pub(crate) fn bump_wanted_cache_epoch(&mut self) {
        self.wanted.content_epoch.bump();
    }

    fn ensure_wanted_sku_index_cache(&mut self) {
        let identity = self.wanted_cache_identity();
        if self.wanted_sku_index_cache.is_for(&identity) {
            return;
        }
        let mut by_sku: std::collections::BTreeMap<String, Vec<String>> =
            std::collections::BTreeMap::new();
        let wanted_lower = self
            .venue_expiry_cursors
            .wanted_ads
            .as_deref()
            .map_or(std::ops::Bound::Unbounded, std::ops::Bound::Included);
        for (id, ad) in self
            .wanted
            .ads
            .range::<str, _>((wanted_lower, std::ops::Bound::Unbounded))
        {
            if ad.status == WantedStatus::Open
                && ad.poster_profile_id.is_none()
                && ad.poster_kind != "profile"
                && let Some(sku) = ad.criteria.sku.as_deref()
            {
                by_sku.entry(sku.to_string()).or_default().push(id.clone());
            }
        }
        self.wanted_sku_index_cache.replace(identity, by_sku);
    }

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
        self.bump_wanted_cache_epoch();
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
        self.ensure_wanted_sku_index_cache();
        let identity = self.wanted_cache_identity();
        let ids: Vec<String> = self
            .wanted_sku_index_cache
            .ids_for(&identity, sku)
            .unwrap_or(&[])
            .iter()
            .filter(|id| {
                self.wanted.ads.get(*id).is_some_and(|ad| {
                    ad.status == WantedStatus::Open
                        && ad.poster_kind == "bot"
                        && ad.criteria.sku.as_deref() == Some(sku)
                        && ad.price_per_unit_cents > max_price_cents
                })
            })
            .cloned()
            .collect();
        if !ids.is_empty() {
            self.bump_wanted_cache_epoch();
        }
        let mut deferred_accounting = std::collections::BTreeSet::new();
        for id in ids {
            let Some(ad) = self.wanted.ads.get(&id).cloned() else {
                continue;
            };
            let refund = ad.escrow_remaining_cents;
            if refund > 0
                && self.credit_existing_account_deferred(
                    &ad.poster_id,
                    Wallet::Vault,
                    refund,
                    LedgerKind::WantedSettlement,
                    Some(ad.id.clone()),
                    "Wanted ad cancelled for Vault promo",
                    now_ms,
                )
            {
                deferred_accounting.insert(ad.poster_id.clone());
            }
            if let Some(stored) = self.wanted.ads.get_mut(&id) {
                stored.escrow_remaining_cents = 0;
                stored.status = WantedStatus::Cancelled;
            }
        }
        for actor_id in deferred_accounting {
            self.refresh_agent_accounting_if_bot(&actor_id);
        }
    }

    /// Tick/trade sweep: cancels open automated Wanted ads (bot/contact actor
    /// posters) priced above the shared promo/retail automated cap, refunding
    /// their remaining escrow. `only_sku` bounds the sweep to one SKU after a
    /// trade print that can move the Vault retail ask.
    #[allow(clippy::too_many_lines)]
    fn cancel_overpriced_automated_wanted_ads(&mut self, only_sku: Option<&str>, now_ms: i64) {
        let ids: Vec<String> = if let Some(sku) = only_sku {
            self.ensure_wanted_sku_index_cache();
            let identity = self.wanted_cache_identity();
            let candidate_ids: Vec<String> = self
                .wanted_sku_index_cache
                .ids_for(&identity, sku)
                .unwrap_or(&[])
                .to_vec();
            if candidate_ids.is_empty() {
                return;
            }
            let retail = crate::vault::pricing::effective_retail_ask_cents(self, sku);
            let promo_cap = crate::vault::promos::PromoBuyCap::for_sku(self, sku, now_ms);
            candidate_ids
                .into_iter()
                .filter(|id| {
                    self.wanted.ads.get(id).is_some_and(|ad| {
                        ad.status == WantedStatus::Open
                            && ad.poster_profile_id.is_none()
                            && ad.poster_kind != "profile"
                            && ad.price_per_unit_cents
                                > Self::apply_retail_ask_cap(
                                    promo_cap.apply(ad.price_per_unit_cents),
                                    retail,
                                )
                    })
                })
                .collect()
        } else {
            let start = self.venue_expiry_cursors.wanted_ads.clone();
            let lower = start
                .as_deref()
                .map_or(std::ops::Bound::Unbounded, std::ops::Bound::Included);
            let mut retail_asks: std::collections::BTreeMap<String, Option<i64>> =
                std::collections::BTreeMap::new();
            let mut promo_caps: std::collections::BTreeMap<
                String,
                crate::vault::promos::PromoBuyCap,
            > = std::collections::BTreeMap::new();
            for (_, ad) in self
                .wanted
                .ads
                .range::<str, _>((lower, std::ops::Bound::Unbounded))
            {
                if ad.status == WantedStatus::Open
                    && ad.poster_profile_id.is_none()
                    && ad.poster_kind != "profile"
                    && let Some(sku) = ad.criteria.sku.as_deref()
                    && !retail_asks.contains_key(sku)
                {
                    let retail = crate::vault::pricing::effective_retail_ask_cents(self, sku);
                    retail_asks.insert(sku.to_string(), retail);
                    promo_caps.insert(
                        sku.to_string(),
                        crate::vault::promos::PromoBuyCap::for_sku(self, sku, now_ms),
                    );
                }
            }
            self.wanted
                .ads
                .range::<str, _>((lower, std::ops::Bound::Unbounded))
                .map(|(_, ad)| ad)
                .filter(|ad| {
                    ad.status == WantedStatus::Open
                        && ad.poster_profile_id.is_none()
                        && ad.poster_kind != "profile"
                        && ad.criteria.sku.as_deref().is_some_and(|sku| {
                            let retail = retail_asks.get(sku).copied().flatten();
                            let promo_capped =
                                promo_caps.get(sku).map_or(ad.price_per_unit_cents, |cap| {
                                    cap.apply(ad.price_per_unit_cents)
                                });
                            ad.price_per_unit_cents
                                > Self::apply_retail_ask_cap(promo_capped, retail)
                        })
                })
                .map(|ad| ad.id.clone())
                .collect()
        };
        if !ids.is_empty() {
            self.bump_wanted_cache_epoch();
        }
        let mut deferred_accounting = std::collections::BTreeSet::new();
        for id in ids {
            let Some(ad) = self.wanted.ads.get(&id).cloned() else {
                continue;
            };
            let refund = ad.escrow_remaining_cents;
            if refund > 0
                && self.credit_existing_account_deferred(
                    &ad.poster_id,
                    Wallet::Vault,
                    refund,
                    LedgerKind::WantedSettlement,
                    Some(ad.id.clone()),
                    "Wanted ad cancelled above automated buy cap",
                    now_ms,
                )
            {
                deferred_accounting.insert(ad.poster_id.clone());
            }
            if let Some(stored) = self.wanted.ads.get_mut(&id) {
                stored.escrow_remaining_cents = 0;
                stored.status = WantedStatus::Cancelled;
            }
        }
        for actor_id in deferred_accounting {
            self.refresh_agent_accounting_if_bot(&actor_id);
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
        let start = self.venue_expiry_cursors.wanted_ads.clone();
        let lower = start
            .as_deref()
            .map_or(std::ops::Bound::Unbounded, std::ops::Bound::Included);
        let ids: Vec<String> = self
            .wanted
            .ads
            .range::<str, _>((lower, std::ops::Bound::Unbounded))
            .map(|(_, ad)| ad)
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
        if !ids.is_empty() {
            self.bump_wanted_cache_epoch();
        }
        let mut deferred_accounting = std::collections::BTreeSet::new();
        for id in ids {
            let Some(ad) = self.wanted.ads.get(&id).cloned() else {
                continue;
            };
            let refund = ad.escrow_remaining_cents;
            if refund > 0
                && self.credit_existing_account_deferred(
                    &ad.poster_id,
                    Wallet::Vault,
                    refund,
                    LedgerKind::WantedSettlement,
                    Some(ad.id.clone()),
                    "Wanted ad cancelled for Vault promo",
                    now_ms,
                )
            {
                deferred_accounting.insert(ad.poster_id.clone());
            }
            if let Some(stored) = self.wanted.ads.get_mut(&id) {
                stored.escrow_remaining_cents = 0;
                stored.status = WantedStatus::Cancelled;
            }
        }
        for actor_id in deferred_accounting {
            self.refresh_agent_accounting_if_bot(&actor_id);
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
        let start = self.venue_expiry_cursors.wanted_ads.clone();
        let lower = start
            .as_deref()
            .map_or(std::ops::Bound::Unbounded, std::ops::Bound::Included);
        let mut ids: Vec<String> = Vec::new();
        let mut first_open: Option<String> = None;
        let mut last_seen: Option<String> = None;
        for (id, ad) in self
            .wanted
            .ads
            .range::<str, _>((lower, std::ops::Bound::Unbounded))
        {
            last_seen = Some(id.clone());
            if ad.status == WantedStatus::Open {
                if ad.expires_at_ms <= now {
                    ids.push(id.clone());
                } else if first_open.is_none() {
                    first_open = Some(id.clone());
                }
            }
        }
        self.venue_expiry_cursors.wanted_ads = first_open.or(last_seen);
        if ids.is_empty() {
            return;
        }
        self.bump_wanted_cache_epoch();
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
