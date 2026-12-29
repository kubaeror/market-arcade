//! Deterministic, revision-neutral cleanup of legacy non-tradable trading
//! state during snapshot hydration, plus shared visibility helpers for read
//! models.
//!
//! Before non-tradables and sticker eligibility were enforced, snapshots could
//! contain open Market orders/icebergs/ladders, Vault promos, Exchange offers,
//! Quiet deals and indications, Wanted ads and live Lot House lots referencing
//! keys or the extended non-tradable classification (keys, collectibles and
//! souvenir-only stickers), plus illegal applied stickers on knives/gloves/
//! agents or out-of-range slots. Hydration cancels/refunds/strips that legacy
//! state through the standard escrow/refund helpers (never touching
//! profile-owned items), restoring the persisted `revision` so loading a
//! snapshot remains revision-neutral. The routine is idempotent: clean worlds
//! and second passes perform no mutations.

use crate::exchange::{ExchangeOffer, OfferStatus};
use crate::lots::{Lot, LotStatus};
use crate::quiet::{QuietDeal, QuietDealStatus};
use crate::venues::StackLine;
use crate::wanted::{WantedAd, WantedCriteria, WantedStatus};

/// Counts of legacy non-tradable records cleaned by
/// [`crate::world::World::sanitize_non_tradable_state`]. A clean world yields
/// the default (all zeros); a second call on the same world also yields zeros.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct NonTradableCleanup {
    /// Cancelled open Market orders (including iceberg tips).
    pub cancelled_orders: usize,
    /// Cancelled open iceberg groups.
    pub cancelled_icebergs: usize,
    /// Cancelled ladders.
    pub cancelled_ladders: usize,
    /// Removed Auto-Buy rules targeting non-tradables.
    pub removed_auto_buy_rules: usize,
    /// Removed Vault promo records on non-tradables.
    pub removed_promos: usize,
    /// Pruned hero campaigns (or removed campaign featured SKUs).
    pub pruned_campaign_skus: usize,
    /// Dropped hero campaigns left with no featured SKUs.
    pub dropped_campaigns: usize,
    /// Cancelled open Exchange offers containing non-tradables.
    pub cancelled_exchange_offers: usize,
    /// Removed legacy Quiet indications on non-tradables.
    pub removed_quiet_indications: usize,
    /// Cancelled open Quiet deals containing non-tradables.
    pub cancelled_quiet_deals: usize,
    /// Cancelled open Wanted ads targeting non-tradables.
    pub cancelled_wanted_ads: usize,
    /// Cancelled live Lot House lots containing non-tradables.
    pub cancelled_lots: usize,
    /// Removed legacy game favorite target SKUs that are souvenir-only.
    pub removed_game_favorite_targets: usize,
    /// Stripped legacy illegal sticker entries (out-of-range slots, duplicate
    /// slots, or any sticker on a knife/glove/agent/ineligible target).
    pub removed_illegal_stickers: usize,
    /// Failed Market cancel attempts during cleanup (normally 0). Recorded
    /// instead of silently swallowing cancel errors; a post-cleanup
    /// validation/test can assert this stays zero for valid legacy state.
    pub failed_market_cancels: usize,
}

impl NonTradableCleanup {
    /// Whether any legacy record was cleaned.
    #[must_use]
    pub fn total(&self) -> usize {
        self.cancelled_orders
            .saturating_add(self.cancelled_icebergs)
            .saturating_add(self.cancelled_ladders)
            .saturating_add(self.removed_auto_buy_rules)
            .saturating_add(self.removed_promos)
            .saturating_add(self.pruned_campaign_skus)
            .saturating_add(self.dropped_campaigns)
            .saturating_add(self.cancelled_exchange_offers)
            .saturating_add(self.removed_quiet_indications)
            .saturating_add(self.cancelled_quiet_deals)
            .saturating_add(self.cancelled_wanted_ads)
            .saturating_add(self.cancelled_lots)
            .saturating_add(self.removed_game_favorite_targets)
            .saturating_add(self.removed_illegal_stickers)
    }
}

impl crate::world::World {
    /// Whether an inventory instance exists and its SKU is tradable.
    #[must_use]
    pub(crate) fn instance_is_tradable(&self, instance_id: &str) -> bool {
        self.inventory
            .instances
            .get(instance_id)
            .is_some_and(|instance| self.is_sku_tradable(&instance.sku))
    }

    fn side_has_non_tradable(&self, instances: &[String], stacks: &[StackLine]) -> bool {
        instances.iter().any(|id| !self.instance_is_tradable(id))
            || stacks.iter().any(|line| !self.is_sku_tradable(&line.sku))
    }

    /// Whether an Exchange offer references any non-tradable item.
    #[must_use]
    pub(crate) fn exchange_offer_has_non_tradable(&self, offer: &ExchangeOffer) -> bool {
        self.side_has_non_tradable(&offer.profile_gives_instances, &offer.profile_gives_stacks)
            || self.side_has_non_tradable(
                &offer.profile_receives_instances,
                &offer.profile_receives_stacks,
            )
    }

    /// Whether a Quiet deal references non-tradable items or a linked
    /// non-tradable indication.
    #[must_use]
    pub(crate) fn quiet_deal_has_non_tradable(&self, deal: &QuietDeal) -> bool {
        if self.side_has_non_tradable(&deal.give_instances, &deal.give_stacks)
            || self.side_has_non_tradable(&deal.receive_instances, &deal.receive_stacks)
        {
            return true;
        }
        deal.indication_id
            .as_deref()
            .and_then(|id| self.quiet.indications.get(id))
            .is_some_and(|indication| !self.is_sku_tradable(&indication.sku))
    }

    /// Whether a Lot House lot contains any non-tradable item.
    #[must_use]
    pub(crate) fn lot_has_non_tradable(&self, lot: &Lot) -> bool {
        lot.items.iter().any(|item| {
            !self.is_sku_tradable(&item.sku)
                || item.instance_id.as_deref().is_some_and(|id| {
                    self.inventory
                        .instances
                        .get(id)
                        .is_some_and(|instance| !self.is_sku_tradable(&instance.sku))
                })
        })
    }

    /// Whether Wanted criteria target a non-tradable SKU/base.
    #[must_use]
    pub(crate) fn wanted_criteria_targets_non_tradable(&self, criteria: &WantedCriteria) -> bool {
        criteria
            .sku
            .as_deref()
            .is_some_and(|sku| !self.is_sku_tradable(sku))
            || criteria
                .base_id
                .as_deref()
                .is_some_and(|base| !self.is_base_tradable(base))
    }

    /// Whether a Wanted ad targets a non-tradable SKU/base.
    #[must_use]
    pub(crate) fn wanted_ad_targets_non_tradable(&self, ad: &WantedAd) -> bool {
        self.wanted_criteria_targets_non_tradable(&ad.criteria)
    }

    /// Cancels/refunds legacy non-tradable trading state after the derived
    /// catalog index has been rebuilt during hydration.
    ///
    /// Deterministic, idempotent and revision-neutral: existing cancel/refund
    /// helpers release escrow cash/items/stack lots to their owners while the
    /// persisted `revision` is restored at the end. Profile-owned items are
    /// never removed; legacy non-tradable items keep their ownership until a
    /// reset. Credit collateral remains fail-closed/removable/repayable and is
    /// not touched here.
    #[must_use]
    #[allow(clippy::too_many_lines)]
    pub fn sanitize_non_tradable_state(&mut self) -> NonTradableCleanup {
        let revision = self.revision;
        let now = self.world_time_ms;
        let mut stats = NonTradableCleanup::default();

        // 1. Open Market iceberg groups, ladders and orders on non-tradables.
        let icebergs: Vec<(String, String)> = self
            .market
            .icebergs
            .values()
            .filter(|group| {
                group.status == crate::market::state::IcebergStatus::Open
                    && !self.is_sku_tradable(&group.sku)
            })
            .map(|group| (group.owner_id.clone(), group.id.clone()))
            .collect();
        for (owner_id, iceberg_id) in icebergs {
            match self.cancel_iceberg_group(&owner_id, &iceberg_id, None, now) {
                Ok(_) => {
                    stats.cancelled_icebergs = stats.cancelled_icebergs.saturating_add(1);
                }
                Err(_) => {
                    stats.failed_market_cancels = stats.failed_market_cancels.saturating_add(1);
                }
            }
        }
        let ladders: Vec<(String, String)> = self
            .market
            .ladders
            .values()
            .filter(|ladder| !ladder.cancelled && !self.is_sku_tradable(&ladder.sku))
            .map(|ladder| (ladder.owner_id.clone(), ladder.id.clone()))
            .collect();
        for (owner_id, ladder_id) in ladders {
            match self.cancel_ladder_internal(&owner_id, &ladder_id, now) {
                Ok(_) => {
                    stats.cancelled_ladders = stats.cancelled_ladders.saturating_add(1);
                }
                Err(_) => {
                    stats.failed_market_cancels = stats.failed_market_cancels.saturating_add(1);
                }
            }
        }
        let mut orders: Vec<(String, String)> = self
            .market
            .book_index
            .all_open_ids()
            .filter_map(|id| self.market.orders.get(id))
            .filter(|order| order.status.is_open() && !self.is_sku_tradable(&order.sku))
            .map(|order| (order.owner_id.clone(), order.id.clone()))
            .collect();
        orders.sort_by(|left, right| left.1.cmp(&right.1));
        for (owner_id, order_id) in orders {
            match self.cancel_order(&owner_id, &order_id, now) {
                Ok(_) => {
                    stats.cancelled_orders = stats.cancelled_orders.saturating_add(1);
                }
                Err(_) => {
                    stats.failed_market_cancels = stats.failed_market_cancels.saturating_add(1);
                }
            }
        }

        // 2. Auto-Buy rules whose selector targets a non-tradable SKU/base.
        let mut stale_rules: Vec<(String, String)> = Vec::new();
        for (profile_id, rules) in &self.auto_buy.profiles {
            for (rule_id, rule) in rules {
                let sku_stale = rule
                    .sku
                    .as_deref()
                    .is_some_and(|sku| !self.is_sku_tradable(sku));
                let base_stale = rule
                    .base_id
                    .as_deref()
                    .is_some_and(|base| !self.is_base_tradable(base));
                if sku_stale || base_stale {
                    stale_rules.push((profile_id.clone(), rule_id.clone()));
                }
            }
        }
        for (profile_id, rule_id) in stale_rules {
            let removed = self
                .auto_buy
                .profiles
                .get_mut(&profile_id)
                .is_some_and(|rules| rules.remove(&rule_id).is_some());
            if removed {
                stats.removed_auto_buy_rules = stats.removed_auto_buy_rules.saturating_add(1);
            }
            if self
                .auto_buy
                .profiles
                .get(&profile_id)
                .is_some_and(std::collections::BTreeMap::is_empty)
            {
                self.auto_buy.profiles.remove(&profile_id);
            }
        }
        if stats.removed_auto_buy_rules > 0 && self.auto_buy.profiles.is_empty() {
            self.auto_buy.last_tick_index = None;
        }

        // 3. Legacy Vault promos/campaigns/overhangs on non-tradables.
        let catalog = std::sync::Arc::clone(&self.catalog);
        let promo_before = self.vault.promos.len();
        self.vault
            .promos
            .retain(|promo| catalog.sku_is_tradable(&promo.sku));
        stats.removed_promos = promo_before.saturating_sub(self.vault.promos.len());
        self.vault
            .promo_overhangs
            .retain(|sku, _| catalog.sku_is_tradable(sku));
        let mut campaigns_to_drop: Vec<String> = Vec::new();
        for campaign in &mut self.vault.promo_campaigns {
            let before = campaign.featured_skus.len();
            campaign
                .featured_skus
                .retain(|sku| catalog.sku_is_tradable(sku));
            stats.pruned_campaign_skus = stats
                .pruned_campaign_skus
                .saturating_add(before.saturating_sub(campaign.featured_skus.len()));
            if before > 0 && campaign.featured_skus.is_empty() {
                campaigns_to_drop.push(campaign.id.clone());
            }
        }
        if !campaigns_to_drop.is_empty() {
            self.vault
                .promo_campaigns
                .retain(|campaign| !campaigns_to_drop.contains(&campaign.id));
            stats.dropped_campaigns = campaigns_to_drop.len();
        }

        // 3b. Legacy game favorite targets on non-tradables (souvenir-only
        // stickers, non-tradable collectibles, keys) are dropped so favorites
        // stay consistent with Upgrader target eligibility.
        for profile in self.games.profiles.values_mut() {
            let before = profile.preferences.favorite_target_skus.len();
            profile
                .preferences
                .favorite_target_skus
                .retain(|sku| catalog.sku_is_tradable(sku));
            stats.removed_game_favorite_targets =
                stats.removed_game_favorite_targets.saturating_add(
                    before.saturating_sub(profile.preferences.favorite_target_skus.len()),
                );
        }

        // 4. Open Exchange offers referencing non-tradables (no escrow held).
        let offer_ids: Vec<String> = self
            .exchange
            .offers
            .values()
            .filter(|offer| offer.status.is_open() && self.exchange_offer_has_non_tradable(offer))
            .map(|offer| offer.id.clone())
            .collect();
        for id in offer_ids {
            if let Some(offer) = self.exchange.offers.get_mut(&id) {
                offer.status = OfferStatus::Cancelled;
                offer.decline_reason = Some("non-tradable item cleanup".to_string());
                stats.cancelled_exchange_offers = stats.cancelled_exchange_offers.saturating_add(1);
            }
        }

        // 5. Quiet indications and open deals on non-tradables.
        let indication_ids: Vec<String> = self
            .quiet
            .indications
            .values()
            .filter(|indication| !self.is_sku_tradable(&indication.sku))
            .map(|indication| indication.id.clone())
            .collect();
        for id in indication_ids {
            if self.quiet.indications.remove(&id).is_some() {
                stats.removed_quiet_indications = stats.removed_quiet_indications.saturating_add(1);
            }
        }
        let deal_ids: Vec<String> = self
            .quiet
            .deals
            .values()
            .filter(|deal| deal.status.is_open() && self.quiet_deal_has_non_tradable(deal))
            .map(|deal| deal.id.clone())
            .collect();
        for id in deal_ids {
            let Some(mut deal) = self.quiet.deals.get(&id).cloned() else {
                continue;
            };
            self.release_quiet_escrow(&mut deal, now);
            deal.status = QuietDealStatus::Cancelled;
            deal.decline_reason = Some("non-tradable item cleanup".to_string());
            self.quiet.deals.insert(id, deal);
            stats.cancelled_quiet_deals = stats.cancelled_quiet_deals.saturating_add(1);
        }

        // 6. Open Wanted ads targeting non-tradables (refund remaining escrow).
        let ad_ids: Vec<String> = self
            .wanted
            .ads
            .values()
            .filter(|ad| ad.status == WantedStatus::Open && self.wanted_ad_targets_non_tradable(ad))
            .map(|ad| ad.id.clone())
            .collect();
        let had_wanted_ads = !ad_ids.is_empty();
        if had_wanted_ads {
            self.bump_wanted_cache_epoch();
        }
        for id in ad_ids {
            let Some(ad) = self.wanted.ads.get(&id).cloned() else {
                continue;
            };
            let refund = ad.escrow_remaining_cents;
            if refund > 0 {
                if let Some(profile_id) = &ad.poster_profile_id {
                    self.release_profile_vault_escrow(
                        profile_id,
                        refund,
                        crate::ledger::LedgerKind::WantedSettlement,
                        Some(ad.id.clone()),
                        "Wanted ad cancelled: non-tradable item cleanup",
                        now,
                    );
                } else {
                    self.credit_venue_wallet(
                        &ad.poster_id,
                        domain::enums::Wallet::Vault,
                        refund,
                        crate::ledger::LedgerKind::WantedSettlement,
                        Some(ad.id.clone()),
                        "Wanted ad cancelled: non-tradable item cleanup",
                        now,
                    );
                }
            }
            if let Some(stored) = self.wanted.ads.get_mut(&id) {
                stored.escrow_remaining_cents = 0;
                stored.status = WantedStatus::Cancelled;
                stats.cancelled_wanted_ads = stats.cancelled_wanted_ads.saturating_add(1);
            }
        }
        if had_wanted_ads {
            self.bump_wanted_cache_epoch();
        }

        // 7. Live Lot House lots containing non-tradables (refund bids/return).
        let lot_ids: Vec<String> = self
            .lots
            .lots
            .values()
            .filter(|lot| lot.is_live() && self.lot_has_non_tradable(lot))
            .map(|lot| lot.id.clone())
            .collect();
        for id in lot_ids {
            let Some(lot) = self.lots.lots.get(&id).cloned() else {
                continue;
            };
            self.refund_highest_bid(&id, now);
            self.return_lot_items(&lot, now);
            if let Some(stored) = self.lots.lots.get_mut(&id) {
                stored.status = LotStatus::Cancelled;
                stored.reason = Some("non-tradable item cleanup".to_string());
                stored.closed_at_ms = Some(now);
                stats.cancelled_lots = stats.cancelled_lots.saturating_add(1);
            }
        }

        // 8. Illegal applied stickers (legacy knife/glove/agent stickers,
        // out-of-range slots or duplicate slots). Cost basis is deliberately
        // left unchanged, matching scrape semantics (cleanup never refunds or
        // rewards). Deterministic and idempotent.
        let catalog = std::sync::Arc::clone(&self.catalog);
        for instance in self.inventory.instances.values_mut() {
            let max_slots = usize::from(crate::items::stickers::sticker_slots_for_sku(
                &catalog,
                &instance.sku,
            ));
            let before = instance.stickers.len();
            if max_slots == 0 {
                instance.stickers.clear();
            } else {
                let mut seen = std::collections::BTreeSet::new();
                instance.stickers.retain(|sticker| {
                    usize::from(sticker.slot) < max_slots && seen.insert(sticker.slot)
                });
            }
            stats.removed_illegal_stickers = stats
                .removed_illegal_stickers
                .saturating_add(before.saturating_sub(instance.stickers.len()));
        }

        // Hydration remains revision-neutral; helpers may bump internally.
        self.revision = revision;
        stats
    }
}
