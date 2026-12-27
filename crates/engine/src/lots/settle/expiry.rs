//! Due-lot expiry handling for bundles and auctions.

use super::super::state::{LotKind, LotStatus};
use super::types::LotPayment;
use crate::error::WorldError;

impl crate::world::World {
    /// Processes expiry of one live lot (tick/settlement logic).
    pub(in crate::lots) fn settle_due_lot(
        &mut self,
        lot_id: &str,
        now_ms: i64,
    ) -> Result<bool, WorldError> {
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
                    self.route_default_auction_lot_closed(lot_id, "unsold", now_ms);
                    self.revision = self.revision.saturating_add(1);
                    Ok(true)
                } else {
                    self.return_lot_items(&lot, now_ms);
                    if let Some(stored) = self.lots.lots.get_mut(lot_id) {
                        stored.status = LotStatus::Unsold;
                        stored.reason = Some("no bids were placed".to_string());
                        stored.closed_at_ms = Some(self.world_time_ms);
                    }
                    self.route_default_auction_lot_closed(lot_id, "unsold", now_ms);
                    self.revision = self.revision.saturating_add(1);
                    Ok(true)
                }
            }
        }
    }
}
