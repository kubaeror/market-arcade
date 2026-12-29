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
        // Preflight recipient accounts before any escrow/item mutation.
        if !self.venue_account_exists(crate::vault::state::HOUSE_TREASURY_ACTOR, Wallet::Vault)
            || !self.venue_account_exists(&buyer_id, Wallet::Vault)
        {
            return Err(WorldError::ProfileNotFound);
        }
        // Non-profile sellers receive a zero-balance venue account (never
        // funded) only after validation succeeded, so failed requests mutate
        // nothing. Mark in-place tick mutation start for safe-mode replay.
        if self.profile(seller_id).is_none()
            && !self.venue_accounts.accounts.contains_key(seller_id)
        {
            self.venue_accounts.accounts.insert(
                seller_id.to_string(),
                crate::venues::ActorVenueAccount::default(),
            );
        }
        self.order_mutation_started = true;
        let mut tape_ids = Vec::new();
        let mut basis_given = 0i64;
        let fill_serial = self.wanted.next_fill_serial;
        self.wanted.next_fill_serial = fill_serial.saturating_add(1);
        let fill_id = format!("wfill_{fill_serial:06}");

        // Pay the seller from the ad's escrow through explicit accounts:
        // release the consumed escrow to the buyer, then transfer the net
        // payout to the seller and the commission to the house Treasury.
        let poster_is_profile = ad
            .poster_profile_id
            .as_deref()
            .is_some_and(|poster| poster == ad.poster_id);
        if poster_is_profile {
            let escrow_balance = self
                .profile(&buyer_id)
                .map_or(0, |profile| profile.escrow.vault_cents);
            if escrow_balance < payout {
                return Err(WorldError::WantedAdClosed);
            }
            self.release_profile_vault_escrow(
                &buyer_id,
                payout,
                LedgerKind::WantedSettlement,
                Some(ad.id.clone()),
                "Wanted ad fill escrow release",
                now_ms,
            );
        } else {
            crate::economy::credit_existing_account_deferred(
                self,
                &buyer_id,
                Wallet::Vault,
                payout,
                LedgerKind::WantedSettlement,
                Some(ad.id.clone()),
                "Wanted ad fill escrow release",
                now_ms,
            )?;
        }
        if net_payout > 0 {
            crate::economy::post_transfer_deferred(
                self,
                &buyer_id,
                seller_id,
                Wallet::Vault,
                net_payout,
                LedgerKind::WantedSettlement,
                Some(ad.id.clone()),
                "Wanted ad fill",
                now_ms,
            )?;
        }
        if commission_cents > 0 {
            crate::economy::post_fee_to_house_deferred(
                self,
                &buyer_id,
                Wallet::Vault,
                commission_cents,
                Some(ad.id.clone()),
                "Wanted ad fill commission",
                now_ms,
            )?;
        }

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
            if let Some(old_owner) = old_owner.as_deref()
                && old_owner != buyer_id
            {
                self.record_supply_transfer(&sku, 1, old_owner, &buyer_id, Some(id))?;
            }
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
            let promo_purchase = takes.iter().any(|take| {
                self.inventory
                    .stacks
                    .get(&take.stack_id)
                    .is_some_and(|stack| stack.promo_purchase)
            });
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
            self.transfer_stack_with_metadata(
                seller_id,
                crate::inventory::StackMintSpec {
                    owner_id: buyer_id.clone(),
                    sku: line.sku.clone(),
                    qty: line.qty,
                    cost_basis_total_cents: price
                        .saturating_mul(i64::try_from(line.qty).unwrap_or(i64::MAX)),
                    source: "wanted".to_string(),
                    origin_source: origin.to_string(),
                    unlock_at_ms: Some(unlock_at_ms),
                    lock_kind: Some(LockKind::Purchase),
                    lock_scope: TradePlatform::NonMarket.acquisition_lock_scope(),
                    acquired_at_ms: Some(self.world_time_ms),
                    promo_purchase,
                    ..crate::inventory::StackMintSpec::default()
                },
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
        self.bump_wanted_cache_epoch();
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
        self.refresh_agent_accounting_if_bot(&buyer_id);
        self.refresh_agent_accounting_if_bot(seller_id);
        let counterparty_label = crate::economy::public_actor_label(self, &buyer_id);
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
            counterparty_label: Some(counterparty_label),
            profile_balance_delta_cents: Some(net_payout),
            counterparty_balance_delta_cents: Some(payout.saturating_neg()),
        })
    }
}
