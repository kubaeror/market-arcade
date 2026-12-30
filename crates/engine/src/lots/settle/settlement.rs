//! Atomic live lot settlement: payment, commission, item transfers, tape
//! prints, allocation rows and settlement record update.

use domain::enums::{LockKind, LockScope, TradePlatform, Wallet};

use super::super::state::{Lot, LotAllocation, LotBidStatus, LotKind, LotSettlement, LotStatus};
use super::types::LotPayment;
use crate::error::WorldError;
use crate::ledger::LedgerKind;
use crate::market::OrderSide;
use crate::venues::allocate_proportional;

impl crate::world::World {
    /// Settles a live lot sale atomically. All fallible checks run before the
    /// first mutation, avoiding a full-world clone per settlement.
    ///
    /// # Errors
    ///
    /// Returns structured lot/funds/item errors.
    #[allow(clippy::too_many_lines)]
    pub(in crate::lots) fn settle_lot_internal(
        &mut self,
        lot_id: &str,
        buyer_id: &str,
        hammer_cents: i64,
        payment: LotPayment,
        now_ms: i64,
    ) -> Result<Lot, WorldError> {
        let lot = self
            .lots
            .lots
            .get(lot_id)
            .cloned()
            .ok_or(WorldError::LotNotFound)?;
        if !lot.is_live() {
            return Err(WorldError::LotNotOpen);
        }
        if hammer_cents <= 0 {
            return Err(WorldError::InvalidAmount(
                "lot price must be positive".to_string(),
            ));
        }
        if buyer_id == lot.owner_id || lot.owner_profile_id.as_deref() == Some(buyer_id) {
            return Err(WorldError::LotSelfBid);
        }
        self.preflight_lot_settlement(&lot, buyer_id, hammer_cents, payment)?;
        let lot_ref = Some(lot.id.clone());
        if payment == LotPayment::DirectDebit {
            // Buyer pays below through explicit post_transfer legs.
        } else if self.profile(buyer_id).is_some() {
            let escrow_balance = self
                .profile(buyer_id)
                .map_or(0, |profile| profile.escrow.vault_cents);
            if escrow_balance < hammer_cents {
                return Err(WorldError::InsufficientFunds {
                    required_cents: hammer_cents,
                    available_cents: escrow_balance,
                });
            }
            self.release_profile_vault_escrow(
                buyer_id,
                hammer_cents,
                LedgerKind::LotSettlement,
                lot_ref.clone(),
                "Lot bid escrow release",
                now_ms,
            );
        } else {
            crate::economy::credit_existing_account(
                self,
                buyer_id,
                Wallet::Vault,
                hammer_cents,
                LedgerKind::LotSettlement,
                lot_ref.clone(),
                "Lot bid escrow release",
                now_ms,
            )?;
        }
        let config = &self.rules.lot_house;
        let commission_bps = match lot.kind {
            LotKind::BundleBuyNow => i64::try_from(config.bundle_commission_bps).unwrap_or(300),
            LotKind::CollectorAuction | LotKind::Liquidation => {
                i64::try_from(config.auction_seller_commission_bps).unwrap_or(500)
            }
        };
        let commission_cents =
            crate::valuation::mul_div_sat(hammer_cents, commission_bps, 10_000).max(0);
        let seller_proceeds = hammer_cents.saturating_sub(commission_cents);
        if seller_proceeds > 0 {
            crate::economy::post_transfer(
                self,
                buyer_id,
                &lot.owner_id,
                Wallet::Vault,
                seller_proceeds,
                LedgerKind::LotSettlement,
                lot_ref.clone(),
                "Lot sale proceeds",
                now_ms,
            )?;
        }
        if commission_cents > 0 {
            crate::economy::post_fee_to_house(
                self,
                buyer_id,
                Wallet::Vault,
                commission_cents,
                lot_ref,
                "Lot commission",
                now_ms,
            )?;
        }

        let weights: Vec<i64> = lot
            .items
            .iter()
            .map(|item| {
                if item.kind == "instance" {
                    self.venue_unit_fvm_cents(&item.sku, item.instance_id.as_deref())
                } else {
                    self.venue_unit_fvm_cents(&item.sku, None)
                        .saturating_mul(i64::try_from(item.qty).unwrap_or(i64::MAX))
                }
            })
            .collect();
        let allocations = allocate_proportional(hammer_cents, &weights);
        let unlock_at_ms = self.purchase_unlock_at_ms();
        // Liquidation lots are often struck below conservative Vault
        // buyback / Exchange cash-out values, so their buyers receive a
        // Both-scope purchase lock: no instant Market or NonMarket resale
        // arbitrage until the standard purchase lock expires.
        let acquisition_lock_scope = if lot.kind == LotKind::Liquidation {
            LockScope::Both
        } else {
            TradePlatform::NonMarket.acquisition_lock_scope()
        };
        let venue = lot.kind.venue();
        let source = lot.kind.source_label().to_string();
        let mut tape_ids = Vec::new();
        let mut allocation_rows = Vec::new();
        let mut lot_basis_cents = 0i64;
        let mut lot_sources: Vec<String> = Vec::new();
        for item in &lot.items {
            if item.kind == "instance" {
                if let Some(instance_id) = &item.instance_id
                    && let Some(instance) = self.inventory.instances.get(instance_id)
                {
                    lot_basis_cents = lot_basis_cents.saturating_add(instance.cost_basis_cents);
                    let origin = instance.effective_origin_source().to_string();
                    if !origin.is_empty() && !lot_sources.contains(&origin) {
                        lot_sources.push(origin);
                    }
                }
            } else {
                lot_basis_cents = lot_basis_cents.saturating_add(item.cost_basis_cents);
                let origin = if item.origin_source.is_empty() {
                    source.clone()
                } else {
                    item.origin_source.clone()
                };
                if !lot_sources.contains(&origin) {
                    lot_sources.push(origin);
                }
            }
        }
        for (index, item) in lot.items.iter().enumerate() {
            let price = allocations.get(index).copied().unwrap_or(0);
            if item.kind == "instance" {
                let Some(instance_id) = &item.instance_id else {
                    continue;
                };
                let old_owner = self
                    .inventory
                    .instances
                    .get(instance_id)
                    .map(|instance| instance.owner_id.clone());
                let instance_sku = self
                    .inventory
                    .instances
                    .get(instance_id)
                    .map_or_default(|instance| instance.sku.clone());
                if let Some(old_owner) = old_owner.as_deref()
                    && old_owner != buyer_id
                {
                    self.record_supply_transfer(
                        &instance_sku,
                        1,
                        old_owner,
                        buyer_id,
                        Some(instance_id),
                    )?;
                }
                let sku = {
                    let instance =
                        self.inventory
                            .instances
                            .get_mut(instance_id)
                            .ok_or_else(|| WorldError::InstanceNotFound {
                                instance_id: instance_id.clone(),
                            })?;
                    instance.preserve_origin_before_transfer();
                    if lot.kind == LotKind::Liquidation {
                        instance.origin_source = "liquidation".to_string();
                    }
                    instance.owner_id = buyer_id.to_string();
                    instance.escrow_order_id = None;
                    instance.acquired_at_ms = self.world_time_ms;
                    instance.apply_trade_lock(
                        Some(unlock_at_ms),
                        Some(LockKind::Purchase),
                        acquisition_lock_scope,
                    );
                    instance.cost_basis_cents = price;
                    instance.source.clone_from(&source);
                    instance.locker_id = None;
                    instance.sku.clone()
                };
                if let Some(old_owner) = old_owner {
                    self.inventory
                        .on_instance_owner_changed(instance_id, &old_owner);
                }
                if self.profile(buyer_id).is_some() {
                    let _ = self.auto_file_instance(buyer_id, instance_id);
                }
                let _ = self.record_public_trade_pedigree(
                    instance_id,
                    venue,
                    price,
                    buyer_id,
                    &lot.owner_id,
                );
                let entry = self.print_secondary_fill(
                    &sku,
                    1,
                    price,
                    venue,
                    buyer_id,
                    &lot.owner_id,
                    OrderSide::Buy,
                    vec![lot.id.clone()],
                    0,
                    now_ms,
                )?;
                tape_ids.push(entry.id);
                allocation_rows.push(LotAllocation {
                    instance_id: Some(instance_id.clone()),
                    sku,
                    qty: 1,
                    price_cents: price,
                });
            } else {
                let origin = if lot.kind == LotKind::Liquidation {
                    "liquidation"
                } else if item.origin_source.is_empty() {
                    source.as_str()
                } else {
                    item.origin_source.as_str()
                };
                self.transfer_stack_with_metadata(
                    &lot.owner_id,
                    crate::inventory::StackMintSpec {
                        owner_id: buyer_id.to_string(),
                        sku: item.sku.clone(),
                        qty: item.qty,
                        cost_basis_total_cents: price,
                        source: source.clone(),
                        origin_source: origin.to_string(),
                        unlock_at_ms: Some(unlock_at_ms),
                        lock_kind: Some(LockKind::Purchase),
                        lock_scope: acquisition_lock_scope,
                        acquired_at_ms: Some(self.world_time_ms),
                        promo_purchase: item.promo_purchase,
                        ..crate::inventory::StackMintSpec::default()
                    },
                )?;
                let entry = self.print_secondary_fill(
                    &item.sku,
                    item.qty,
                    price,
                    venue,
                    buyer_id,
                    &lot.owner_id,
                    OrderSide::Buy,
                    vec![lot.id.clone()],
                    0,
                    now_ms,
                )?;
                tape_ids.push(entry.id);
                allocation_rows.push(LotAllocation {
                    instance_id: None,
                    sku: item.sku.clone(),
                    qty: item.qty,
                    price_cents: price,
                });
            }
        }
        let buyer_label = crate::economy::public_actor_label(self, buyer_id);
        let seller_label = crate::economy::public_actor_label(self, &lot.owner_id);
        let settlement = LotSettlement {
            lot_id: lot.id.clone(),
            buyer_id: buyer_id.to_string(),
            seller_id: lot.owner_id.clone(),
            hammer_cents,
            commission_cents,
            seller_proceeds_cents: seller_proceeds,
            listing_fee_cents: lot.listing_fee_cents,
            allocations: allocation_rows,
            tape_ids,
            buyer_label: Some(buyer_label),
            seller_label: Some(seller_label),
            buyer_balance_delta_cents: Some(hammer_cents.saturating_neg()),
            seller_balance_delta_cents: Some(seller_proceeds),
            at_ms: self.world_time_ms,
        };
        let stored = self
            .lots
            .lots
            .get_mut(lot_id)
            .ok_or(WorldError::LotNotFound)?;
        stored.status = LotStatus::Settled;
        stored.current_price_cents = hammer_cents;
        stored.settlement = Some(settlement);
        stored.closed_at_ms = Some(self.world_time_ms);
        stored.reason = None;
        if let Some(highest_id) = stored.highest_bid_id.clone()
            && let Some(bid) = stored.bids.iter_mut().find(|bid| bid.id == highest_id)
        {
            bid.status = LotBidStatus::Won;
        }
        let result = stored.clone();
        self.route_default_auction_settlement(lot_id, seller_proceeds, now_ms);
        if self.profile(buyer_id).is_some() {
            let _ = self.refresh_profile_inventory_fvm(buyer_id);
        }
        if self.profile(&lot.owner_id).is_some() {
            let _ = self.refresh_profile_inventory_fvm(&lot.owner_id);
        }
        self.record_lot_settlement_progress(
            &lot,
            buyer_id,
            hammer_cents,
            seller_proceeds,
            lot_basis_cents,
            &mut lot_sources,
            now_ms,
        );
        self.revision = self.revision.saturating_add(1);
        Ok(result)
    }
}
