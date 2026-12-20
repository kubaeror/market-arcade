//! Lot settlement: atomic payment, commission, item transfers, 30m locks,
//! FVM-allocated basis, one public print per lot position, pedigree and MIB.

use domain::enums::{LockKind, Wallet};

use super::state::{Lot, LotAllocation, LotBidStatus, LotKind, LotSettlement, LotStatus};
use crate::error::WorldError;
use crate::ledger::LedgerKind;
use crate::market::OrderSide;
use crate::venues::allocate_proportional;

/// How the buyer pays at settlement.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum LotPayment {
    /// Debit available Vault Balance (bundles and buy-now).
    DirectDebit,
    /// Consume the highest bidder's existing Vault escrow.
    BidEscrow,
}

impl crate::world::World {
    /// Refunds one bidder's escrowed bid.
    pub(super) fn refund_lot_bidder(
        &mut self,
        bidder_id: &str,
        amount_cents: i64,
        lot_id: &str,
        now_ms: i64,
    ) {
        if amount_cents <= 0 {
            return;
        }
        if self.profile(bidder_id).is_some() {
            self.release_profile_vault_escrow(
                bidder_id,
                amount_cents,
                LedgerKind::LotSettlement,
                Some(lot_id.to_string()),
                "Lot bid refund",
                now_ms,
            );
        } else {
            self.credit_venue_wallet(
                bidder_id,
                Wallet::Vault,
                amount_cents,
                LedgerKind::LotSettlement,
                Some(lot_id.to_string()),
                "Lot bid refund",
                now_ms,
            );
        }
    }

    /// Refunds and clears the current highest bid (used by buy-now and
    /// operator cancel).
    pub(super) fn refund_highest_bid(&mut self, lot_id: &str, now_ms: i64) {
        let Some(lot) = self.lots.lots.get(lot_id).cloned() else {
            return;
        };
        let Some(highest_id) = lot.highest_bid_id.clone() else {
            return;
        };
        let Some(bid) = lot.bids.iter().find(|bid| bid.id == highest_id).cloned() else {
            return;
        };
        if bid.status == LotBidStatus::Active {
            self.refund_lot_bidder(&bid.bidder_id, bid.amount_cents, lot_id, now_ms);
            if let Some(stored) = self.lots.lots.get_mut(lot_id) {
                if let Some(entry) = stored.bids.iter_mut().find(|b| b.id == highest_id) {
                    entry.status = LotBidStatus::Refunded;
                }
                stored.highest_bid_id = None;
                stored.highest_bidder_id = None;
                stored.highest_bid_cents = None;
            }
        }
    }

    /// Settles a live lot sale atomically via a transactional clone.
    ///
    /// # Errors
    ///
    /// Returns structured lot/funds/item errors.
    pub(super) fn settle_lot_internal(
        &mut self,
        lot_id: &str,
        buyer_id: &str,
        hammer_cents: i64,
        payment: LotPayment,
        now_ms: i64,
    ) -> Result<Lot, WorldError> {
        let mut trial = self.clone();
        let result = trial.settle_lot_inner(lot_id, buyer_id, hammer_cents, payment, now_ms)?;
        *self = trial;
        Ok(result)
    }

    #[allow(clippy::too_many_lines)]
    fn settle_lot_inner(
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
        if payment == LotPayment::DirectDebit {
            self.debit_venue_wallet(
                buyer_id,
                Wallet::Vault,
                hammer_cents,
                LedgerKind::LotSettlement,
                Some(lot.id.clone()),
                "Lot purchase",
                now_ms,
            )?;
        } else if self.profile(buyer_id).is_some() {
            let consumed = self.consume_profile_vault_escrow(buyer_id, hammer_cents);
            if consumed != hammer_cents {
                return Err(WorldError::InsufficientFunds {
                    required_cents: hammer_cents,
                    available_cents: consumed,
                });
            }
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
        if commission_cents > 0 {
            self.house_record_fee(commission_cents);
        }
        self.credit_venue_wallet(
            &lot.owner_id,
            Wallet::Vault,
            seller_proceeds,
            LedgerKind::LotSettlement,
            Some(lot.id.clone()),
            "Lot sale proceeds",
            now_ms,
        );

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
        let venue = lot.kind.venue();
        let source = lot.kind.source_label().to_string();
        let mut tape_ids = Vec::new();
        let mut allocation_rows = Vec::new();
        for (index, item) in lot.items.iter().enumerate() {
            let price = allocations.get(index).copied().unwrap_or(0);
            if item.kind == "instance" {
                let Some(instance_id) = &item.instance_id else {
                    continue;
                };
                let sku = {
                    let instance =
                        self.inventory
                            .instances
                            .get_mut(instance_id)
                            .ok_or_else(|| WorldError::InstanceNotFound {
                                instance_id: instance_id.clone(),
                            })?;
                    instance.owner_id = buyer_id.to_string();
                    instance.escrow_order_id = None;
                    instance.acquired_at_ms = self.world_time_ms;
                    instance.unlock_at_ms = Some(unlock_at_ms);
                    instance.lock_kind = Some(LockKind::Purchase);
                    instance.cost_basis_cents = price;
                    instance.source.clone_from(&source);
                    instance.locker_id = None;
                    instance.sku.clone()
                };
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
                self.mint_stack(
                    buyer_id,
                    &item.sku,
                    item.qty,
                    price,
                    &source,
                    Some(unlock_at_ms),
                    Some(LockKind::Purchase),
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
        let _ = self.refresh_profile_inventory_fvm(buyer_id);
        if self.profile(&lot.owner_id).is_some() {
            let _ = self.refresh_profile_inventory_fvm(&lot.owner_id);
        }
        {
            use crate::progression::events::ProgressEvent;
            use domain::enums::ObjectiveKind;
            let (source, venue_key) = match lot.kind {
                LotKind::BundleBuyNow => ("lot", "bundle"),
                LotKind::CollectorAuction => ("auction", "auction"),
                LotKind::Liquidation => ("liquidation", "liquidation"),
            };
            let first_sku = lot.items.first().map(|item| item.sku.clone());
            let mut buy = ProgressEvent::new(ObjectiveKind::LotBuy, 1);
            buy.sku.clone_from(&first_sku);
            buy.venue = Some(venue_key.to_string());
            buy.source = Some(source.to_string());
            buy.value_cents = hammer_cents;
            buy.at_ms = Some(now_ms);
            self.record_progress_event(buyer_id, buy);
            if lot.kind != LotKind::BundleBuyNow {
                let mut win = ProgressEvent::new(ObjectiveKind::AuctionWin, 1);
                win.sku = first_sku;
                win.venue = Some(venue_key.to_string());
                win.source = Some(source.to_string());
                win.value_cents = hammer_cents;
                win.at_ms = Some(now_ms);
                self.record_progress_event(buyer_id, win);
            }
        }
        self.revision = self.revision.saturating_add(1);
        Ok(result)
    }

    /// Processes expiry of one live lot (tick/settlement logic).
    pub(super) fn settle_due_lot(&mut self, lot_id: &str, now_ms: i64) -> Result<bool, WorldError> {
        let lot = self
            .lots
            .lots
            .get(lot_id)
            .cloned()
            .ok_or(WorldError::LotNotFound)?;
        if !lot.is_live() || lot.end_at_ms > now_ms {
            return Ok(false);
        }
        match lot.kind {
            LotKind::BundleBuyNow => {
                self.return_lot_items(&lot, now_ms);
                if let Some(stored) = self.lots.lots.get_mut(lot_id) {
                    stored.status = LotStatus::Unsold;
                    stored.reason = Some("bundle expired without a buyer".to_string());
                    stored.closed_at_ms = Some(self.world_time_ms);
                }
                self.revision = self.revision.saturating_add(1);
                Ok(true)
            }
            LotKind::CollectorAuction | LotKind::Liquidation => {
                if let (Some(bidder), Some(hammer)) =
                    (lot.highest_bidder_id.clone(), lot.highest_bid_cents)
                {
                    let reserve_met = lot
                        .reserve_price_cents
                        .is_none_or(|reserve| hammer >= reserve);
                    if reserve_met {
                        self.settle_lot_internal(
                            lot_id,
                            &bidder,
                            hammer,
                            LotPayment::BidEscrow,
                            now_ms,
                        )?;
                        return Ok(true);
                    }
                    self.refund_highest_bid(lot_id, now_ms);
                    let fresh = self.lots.lots.get(lot_id).cloned().unwrap_or(lot.clone());
                    self.return_lot_items(&fresh, now_ms);
                    if let Some(stored) = self.lots.lots.get_mut(lot_id) {
                        stored.status = LotStatus::Unsold;
                        stored.reason = Some("reserve price was not met".to_string());
                        stored.closed_at_ms = Some(self.world_time_ms);
                    }
                    self.revision = self.revision.saturating_add(1);
                    Ok(true)
                } else {
                    self.return_lot_items(&lot, now_ms);
                    if let Some(stored) = self.lots.lots.get_mut(lot_id) {
                        stored.status = LotStatus::Unsold;
                        stored.reason = Some("no bids were placed".to_string());
                        stored.closed_at_ms = Some(self.world_time_ms);
                    }
                    self.revision = self.revision.saturating_add(1);
                    Ok(true)
                }
            }
        }
    }
}
