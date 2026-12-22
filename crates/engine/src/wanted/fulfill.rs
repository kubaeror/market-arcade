//! Wanted Board fulfillment: atomic item verification/transfer, escrow
//! payout, 30-minute buyer locks, basis = price, tape prints and MIB signals.

use std::collections::{BTreeMap, BTreeSet};

use domain::enums::{LockKind, Venue, Wallet};

use super::ads::{instance_matches_criteria, sku_matches_criteria};
use super::state::{WantedFill, WantedFulfillRequest, WantedFulfillResult, WantedStatus};
use crate::error::WorldError;
use crate::ledger::LedgerKind;
use crate::market::OrderSide;
use crate::venues::StackLine;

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
        let profile = self
            .profile(profile_id)
            .ok_or(WorldError::ProfileNotFound)?;
        if profile.retired {
            return Err(WorldError::ProfileRetired);
        }
        self.fulfill_wanted_ad_as(profile_id, ad_id, request, now_ms)
    }

    /// Fulfills a Wanted ad from any actor's inventory (bot hook).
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
        if let Some(ad) = self.wanted.ads.get(ad_id)
            && ad.status == WantedStatus::Open
            && ad.expires_at_ms <= self.world_time_ms
        {
            self.expire_one_ad(ad_id, self.world_time_ms);
            return Err(WorldError::WantedAdClosed);
        }
        let mut trial = self.clone();
        let result = trial.fulfill_wanted_ad_as_inner(seller_id, ad_id, request, now_ms)?;
        *self = trial;
        Ok(result)
    }

    #[allow(clippy::too_many_lines)]
    fn fulfill_wanted_ad_as_inner(
        &mut self,
        seller_id: &str,
        ad_id: &str,
        request: &WantedFulfillRequest,
        now_ms: i64,
    ) -> Result<WantedFulfillResult, WorldError> {
        let ad = self
            .wanted
            .ads
            .get(ad_id)
            .cloned()
            .ok_or(WorldError::WantedAdNotFound)?;
        if ad.status != WantedStatus::Open {
            return Err(WorldError::WantedAdClosed);
        }
        if ad.expires_at_ms <= self.world_time_ms {
            self.expire_one_ad(ad_id, self.world_time_ms);
            return Err(WorldError::WantedAdClosed);
        }
        if ad.poster_id == seller_id || ad.poster_profile_id.as_deref() == Some(seller_id) {
            return Err(WorldError::InvalidWantedAd(
                "cannot fulfill your own wanted ad".to_string(),
            ));
        }
        let now = self.world_time_ms;
        let mut seen = BTreeSet::new();
        let mut total_qty = u64::try_from(request.instance_ids.len()).unwrap_or(u64::MAX);
        for id in &request.instance_ids {
            if !seen.insert(id.as_str()) {
                return Err(WorldError::InvalidWantedAd(format!(
                    "duplicate instance id `{id}`"
                )));
            }
            let Some(instance) = self.inventory.instances.get(id) else {
                return Err(WorldError::InstanceNotFound {
                    instance_id: id.clone(),
                });
            };
            if instance.owner_id == seller_id && instance.is_collateral() {
                return Err(WorldError::CollateralLocked {
                    item_id: id.clone(),
                });
            }
            if instance.owner_id != seller_id || instance.is_escrowed() {
                return Err(WorldError::WantedCriteriaMismatch(format!(
                    "instance `{id}` is not available from the seller"
                )));
            }
            if instance.is_locked(now) {
                return Err(WorldError::ItemLocked {
                    item_id: id.clone(),
                    unlock_at_ms: instance.unlock_at_ms.unwrap_or(now),
                });
            }
            if !instance_matches_criteria(self, instance, &ad.criteria) {
                return Err(WorldError::WantedCriteriaMismatch(format!(
                    "instance `{id}` does not match the ad criteria"
                )));
            }
        }
        let mut stack_totals = BTreeMap::<String, u64>::new();
        for line in &request.stacks {
            if line.qty == 0 {
                return Err(WorldError::InvalidQty(
                    "stack line quantity must be positive".to_string(),
                ));
            }
            if !sku_matches_criteria(self, &line.sku, &ad.criteria) {
                return Err(WorldError::WantedCriteriaMismatch(format!(
                    "stack `{}` does not match the ad criteria",
                    line.sku
                )));
            }
            *stack_totals.entry(line.sku.clone()).or_insert(0) += line.qty;
            total_qty = total_qty.saturating_add(line.qty);
        }
        for (sku, qty) in &stack_totals {
            let _ = self.plan_sell(seller_id, sku, true, *qty, None)?;
        }
        if total_qty == 0 {
            return Err(WorldError::InvalidQty(
                "fulfillment must include at least one unit".to_string(),
            ));
        }
        if total_qty > ad.remaining {
            return Err(WorldError::InvalidQty(format!(
                "fulfillment quantity {total_qty} exceeds remaining {}",
                ad.remaining
            )));
        }
        if !ad.partial_fill && total_qty != ad.remaining {
            return Err(WorldError::InvalidWantedAd(
                "ad does not allow partial fills; deliver the full remaining quantity".to_string(),
            ));
        }
        let payout = ad
            .price_per_unit_cents
            .checked_mul(i64::try_from(total_qty).unwrap_or(i64::MAX))
            .ok_or_else(|| WorldError::InvalidAmount("wanted payout overflow".to_string()))?;
        if ad.escrow_remaining_cents < payout {
            return Err(WorldError::WantedAdClosed);
        }
        let commission_bps = i64::try_from(self.rules.fees.wanted_commission_bps).unwrap_or(0);
        let commission_cents = crate::valuation::mul_div_sat(payout, commission_bps, 10_000).max(0);
        let net_payout = payout.saturating_sub(commission_cents);
        let unlock_at_ms = self.purchase_unlock_at_ms();
        let buyer_id = ad.poster_id.clone();
        let mut tape_ids = Vec::new();
        let mut basis_given = 0i64;
        let fill_serial = self.wanted.next_fill_serial;
        self.wanted.next_fill_serial = fill_serial.saturating_add(1);
        let fill_id = format!("wfill_{fill_serial:06}");

        // Pay the seller from the ad's escrow.
        if let Some(poster_profile) = &ad.poster_profile_id
            && poster_profile == &ad.poster_id
        {
            let _ = self.consume_profile_vault_escrow(poster_profile, payout);
        }
        if commission_cents > 0 {
            self.house_record_fee(commission_cents);
        }
        self.credit_venue_wallet(
            seller_id,
            Wallet::Vault,
            net_payout,
            LedgerKind::WantedSettlement,
            Some(ad.id.clone()),
            "Wanted ad fill",
            now_ms,
        );

        let mut delivered_instance_ids = Vec::new();
        let mut sold_sources: Vec<String> = Vec::new();
        for id in &request.instance_ids {
            let price = ad.price_per_unit_cents;
            let sku = {
                let instance = self.inventory.instances.get(id).ok_or_else(|| {
                    WorldError::InstanceNotFound {
                        instance_id: id.clone(),
                    }
                })?;
                basis_given = basis_given.saturating_add(instance.cost_basis_cents);
                let source = instance.effective_origin_source().to_string();
                if !source.is_empty() && !sold_sources.contains(&source) {
                    sold_sources.push(source);
                }
                instance.sku.clone()
            };
            let old_owner = self
                .inventory
                .instances
                .get(id)
                .map(|instance| instance.owner_id.clone());
            {
                let instance = self.inventory.instances.get_mut(id).ok_or_else(|| {
                    WorldError::InstanceNotFound {
                        instance_id: id.clone(),
                    }
                })?;
                instance.preserve_origin_before_transfer();
                instance.owner_id.clone_from(&buyer_id);
                instance.escrow_order_id = None;
                instance.acquired_at_ms = now;
                instance.unlock_at_ms = Some(unlock_at_ms);
                instance.lock_kind = Some(LockKind::Purchase);
                instance.cost_basis_cents = price;
                instance.source = "wanted".to_string();
                instance.promo_purchase = false;
                instance.locker_id = None;
            }
            if let Some(old_owner) = old_owner {
                self.inventory.on_instance_owner_changed(id, &old_owner);
            }
            let _ =
                self.record_public_trade_pedigree(id, Venue::Wanted, price, &buyer_id, seller_id);
            if self.profile(&buyer_id).is_some() {
                let _ = self.auto_file_instance(&buyer_id, id);
            }
            let entry = self.print_secondary_fill(
                &sku,
                1,
                price,
                Venue::Wanted,
                &buyer_id,
                seller_id,
                OrderSide::Sell,
                vec![ad.id.clone()],
                commission_cents,
                now_ms,
            )?;
            tape_ids.push(entry.id);
            delivered_instance_ids.push(id.clone());
        }
        for line in &request.stacks {
            let price = ad.price_per_unit_cents;
            let plan = self.plan_sell(seller_id, &line.sku, true, line.qty, None)?;
            let takes = match plan {
                crate::inventory::SellPlan::Stacks(takes) => takes,
                crate::inventory::SellPlan::Instances(_) => Vec::new(),
            };
            basis_given = basis_given
                .saturating_add(takes.iter().map(|take| take.cost_basis_cents).sum::<i64>());
            for take in &takes {
                if let Some(stack) = self.inventory.stacks.get(&take.stack_id) {
                    let source = stack.effective_origin_source().to_string();
                    if !source.is_empty() && !sold_sources.contains(&source) {
                        sold_sources.push(source);
                    }
                }
            }
            let lots = self.apply_stack_plan(seller_id, &line.sku, &takes)?;
            let origin = lots
                .first()
                .map(|lot| lot.origin_source.as_str())
                .filter(|origin| !origin.is_empty())
                .or_else(|| sold_sources.first().map(String::as_str))
                .unwrap_or("wanted");
            self.mint_stack_with_origin(
                &buyer_id,
                &line.sku,
                line.qty,
                price.saturating_mul(i64::try_from(line.qty).unwrap_or(i64::MAX)),
                "wanted",
                origin,
                Some(unlock_at_ms),
                Some(LockKind::Purchase),
            )?;
            let gross = price.saturating_mul(i64::try_from(line.qty).unwrap_or(i64::MAX));
            let entry = self.print_secondary_fill(
                &line.sku,
                line.qty,
                gross,
                Venue::Wanted,
                &buyer_id,
                seller_id,
                OrderSide::Sell,
                vec![ad.id.clone()],
                commission_cents,
                now_ms,
            )?;
            tape_ids.push(entry.id);
        }

        let realized_pnl_cents = net_payout.saturating_sub(basis_given);
        let fill = WantedFill {
            id: fill_id,
            seller_id: seller_id.to_string(),
            qty: total_qty,
            total_cents: payout,
            instance_ids: request.instance_ids.clone(),
            stacks: request
                .stacks
                .iter()
                .map(|line| StackLine {
                    sku: line.sku.clone(),
                    qty: line.qty,
                })
                .collect(),
            at_ms: now,
        };
        let stored = self
            .wanted
            .ads
            .get_mut(ad_id)
            .ok_or(WorldError::WantedAdNotFound)?;
        stored.remaining = stored.remaining.saturating_sub(total_qty);
        stored.filled_units = stored.filled_units.saturating_add(total_qty);
        stored.escrow_remaining_cents = stored.escrow_remaining_cents.saturating_sub(payout);
        stored.push_fill(fill);
        if stored.remaining == 0 {
            stored.status = WantedStatus::Filled;
        }
        let remaining_units = stored.remaining;
        let status = stored.status;
        let _ = self.refresh_profile_inventory_fvm(seller_id);
        if self.profile(&buyer_id).is_some() {
            let _ = self.refresh_profile_inventory_fvm(&buyer_id);
        }
        {
            use crate::progression::events::ProgressEvent;
            use domain::enums::ObjectiveKind;
            let contact_key = if ad.poster_kind == "contact" {
                ad.poster_id
                    .strip_prefix(crate::venues::CONTACT_PREFIX)
                    .map(str::to_string)
            } else {
                None
            };
            let mut fulfill = ProgressEvent::new(ObjectiveKind::WantedFulfill, 1);
            fulfill.sku.clone_from(&ad.criteria.sku);
            fulfill.venue = Some("wanted".to_string());
            fulfill.source = Some("wanted".to_string());
            fulfill.contact.clone_from(&contact_key);
            fulfill.value_cents = payout;
            fulfill.realized_cents = realized_pnl_cents;
            fulfill.at_ms = Some(now_ms);
            self.record_progress_event(seller_id, fulfill);
            let mut count = ProgressEvent::new(ObjectiveKind::TradeCount, 1);
            count.sku.clone_from(&ad.criteria.sku);
            count.venue = Some("wanted".to_string());
            count.source = Some("wanted".to_string());
            count.contact.clone_from(&contact_key);
            count.value_cents = payout;
            count.at_ms = Some(now_ms);
            self.record_progress_event(seller_id, count);
            let mut volume = ProgressEvent::new(ObjectiveKind::TradeVolume, 1);
            volume.sku.clone_from(&ad.criteria.sku);
            volume.venue = Some("wanted".to_string());
            volume.source = Some("wanted".to_string());
            volume.contact.clone_from(&contact_key);
            volume.value_cents = payout;
            volume.at_ms = Some(now_ms);
            self.record_progress_event(seller_id, volume);
            if sold_sources.is_empty() {
                sold_sources.push("wanted".to_string());
            }
            let mut profit = ProgressEvent::new(ObjectiveKind::RealizedProfit, 1);
            profit.venue = Some("wanted".to_string());
            profit.source = sold_sources.first().cloned();
            profit.sources.clone_from(&sold_sources);
            profit.realized_cents = realized_pnl_cents;
            profit.at_ms = Some(now_ms);
            self.record_progress_event(seller_id, profit);
            let _ = crate::progression::armory::earn_profile_xp(
                self,
                seller_id,
                "trade",
                crate::progression::armory::XP_VAULT_TRADE,
                now_ms,
            );
            if let Some(contact_raw) = contact_key
                && let Ok(contact) = domain::enums::ContactId::parse(&contact_raw)
            {
                crate::progression::contacts::grant_service_trust(
                    self,
                    seller_id,
                    contact,
                    crate::progression::contacts::TRUST_XP_WANTED_FULFILL,
                    "wanted_fulfill",
                    now_ms,
                );
            }
        }
        self.revision = self.revision.saturating_add(1);
        Ok(WantedFulfillResult {
            ad_id: ad.id.clone(),
            qty: total_qty,
            payout_cents: payout,
            commission_cents,
            realized_pnl_cents,
            buyer_id,
            seller_id: seller_id.to_string(),
            tape_ids,
            remaining_units,
            status,
            delivered_instance_ids,
            message: "Wanted ad fulfilled".to_string(),
        })
    }

    /// Deterministic bot fulfillment hook (called by the simulation pipeline):
    /// picks matching
    /// inventory from `actor_id` and fulfills the ad automatically.
    ///
    /// # Errors
    ///
    /// Returns structured ad/criteria/items errors (for example
    /// `wanted_no_match` when the actor has no matching units).
    pub fn bot_fulfill_wanted_ad(
        &mut self,
        ad_id: &str,
        actor_id: &str,
        now_ms: i64,
    ) -> Result<WantedFulfillResult, WorldError> {
        let ad = self
            .wanted
            .ads
            .get(ad_id)
            .cloned()
            .ok_or(WorldError::WantedAdNotFound)?;
        if ad.status != WantedStatus::Open {
            return Err(WorldError::WantedAdClosed);
        }
        if ad.poster_id == actor_id || ad.poster_profile_id.as_deref() == Some(actor_id) {
            return Err(WorldError::InvalidWantedAd(
                "cannot fulfill your own wanted ad".to_string(),
            ));
        }
        let matches = self.wanted_matches_for_profile(actor_id, &ad);
        let available: u64 = matches.iter().map(|item| item.qty).sum();
        if available == 0 {
            return Err(WorldError::WantedNoMatch);
        }
        let needed = if ad.partial_fill {
            ad.remaining.min(available)
        } else {
            if available < ad.remaining {
                return Err(WorldError::WantedNoMatch);
            }
            ad.remaining
        };
        let mut left = needed;
        let mut instance_ids = Vec::new();
        let mut stacks = Vec::new();
        for item in matches {
            if left == 0 {
                break;
            }
            match item.kind.as_str() {
                "instance" => {
                    if let Some(id) = item.instance_id {
                        instance_ids.push(id);
                        left -= 1;
                    }
                }
                "stack" => {
                    let take = left.min(item.qty);
                    if take > 0 {
                        stacks.push(StackLine {
                            sku: item.sku,
                            qty: take,
                        });
                        left -= take;
                    }
                }
                _ => {}
            }
        }
        if left > 0 {
            return Err(WorldError::WantedNoMatch);
        }
        let request = WantedFulfillRequest {
            instance_ids,
            stacks,
        };
        self.fulfill_wanted_ad_as(actor_id, ad_id, &request, now_ms)
    }

    pub(super) fn expire_one_ad(&mut self, ad_id: &str, now_ms: i64) {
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
            self.credit_venue_wallet(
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
    }
}
