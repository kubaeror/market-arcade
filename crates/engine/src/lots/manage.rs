//! Lot House seller/operator cancellation and return handling.

use super::state::{Lot, LotKind, LotStatus};
use crate::error::WorldError;

impl crate::world::World {
    /// Seller cancel: bundle lots anytime, auctions only with no bids.
    ///
    /// # Errors
    ///
    /// Returns structured lot/owner/bid errors.
    pub fn cancel_lot(
        &mut self,
        profile_id: &str,
        lot_id: &str,
        now_ms: i64,
    ) -> Result<Lot, WorldError> {
        self.ensure_actor_can_act(profile_id)?;
        let lot = self
            .lots
            .lots
            .get(lot_id)
            .cloned()
            .ok_or(WorldError::LotNotFound)?;
        if lot.owner_profile_id.as_deref() != Some(profile_id) {
            return Err(WorldError::LotNotFound);
        }
        if !lot.is_live() {
            return Err(WorldError::LotNotOpen);
        }
        if self.is_default_auction_lot(lot_id) {
            return Err(WorldError::InvalidLot(
                "default auction lots can only be cancelled by an operator".to_string(),
            ));
        }
        if lot.kind != LotKind::BundleBuyNow && !lot.bids.is_empty() {
            return Err(WorldError::LotHasBids);
        }
        self.return_lot_items(&lot, now_ms);
        let stored = self
            .lots
            .lots
            .get_mut(lot_id)
            .ok_or(WorldError::LotNotFound)?;
        stored.status = LotStatus::Cancelled;
        stored.reason = Some("cancelled by seller".to_string());
        stored.closed_at_ms = Some(self.world_time_ms);
        let result = stored.clone();
        self.revision = self.revision.saturating_add(1);
        Ok(result)
    }

    /// Operator service-mode cancel with audit reason (refunds bids, returns
    /// items, keeps listing fee).
    ///
    /// # Errors
    ///
    /// Returns structured lot errors.
    pub fn operator_cancel_lot(
        &mut self,
        lot_id: &str,
        reason: &str,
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
        self.refund_highest_bid(lot_id, now_ms);
        self.return_lot_items(&lot, now_ms);
        let stored = self
            .lots
            .lots
            .get_mut(lot_id)
            .ok_or(WorldError::LotNotFound)?;
        stored.status = LotStatus::Cancelled;
        stored.reason = Some(format!("operator cancel: {}", reason.trim()));
        stored.closed_at_ms = Some(self.world_time_ms);
        let result = stored.clone();
        self.route_default_auction_lot_closed(lot_id, "cancelled", now_ms);
        self.revision = self.revision.saturating_add(1);
        Ok(result)
    }
}
