//! Atomic Wanted fulfillment settlement: escrow payout, item delivery, tape
//! prints, ad state update and progress hooks.

use domain::enums::{LockKind, TradePlatform, Venue, Wallet};

use super::super::state::{WantedFill, WantedFulfillRequest, WantedFulfillResult, WantedStatus};
use super::validation::{ValidatedFill, validate_fulfill_request};
use crate::error::WorldError;
use crate::ledger::LedgerKind;
use crate::market::OrderSide;
use crate::venues::StackLine;

impl crate::world::World {
    #[allow(clippy::too_many_lines)]
    pub(super) fn fulfill_wanted_ad_as_inner(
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
        let ValidatedFill {
            total_qty,
            payout,
            commission_cents,
            net_payout,
            unlock_at_ms,
        } = validate_fulfill_request(self, seller_id, &ad, request, now)?;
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
                instance.apply_trade_lock(
                    Some(unlock_at_ms),
                    Some(LockKind::Purchase),
                    TradePlatform::NonMarket.acquisition_lock_scope(),
                );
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
            let plan = self.plan_sell_for(
                TradePlatform::NonMarket,
                seller_id,
                &line.sku,
                true,
                line.qty,
                None,
            )?;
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
            self.mint_stack_with_origin_scoped(
                &buyer_id,
                &line.sku,
                line.qty,
                price.saturating_mul(i64::try_from(line.qty).unwrap_or(i64::MAX)),
                "wanted",
                origin,
                Some(unlock_at_ms),
                Some(LockKind::Purchase),
                TradePlatform::NonMarket.acquisition_lock_scope(),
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
        self.record_wanted_fill_progress(
            seller_id,
            &ad,
            payout,
            realized_pnl_cents,
            &mut sold_sources,
            now_ms,
        );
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
}
