//! Lot bid refund helpers shared by buy-now, expiry and operator cancel.

use domain::enums::Wallet;

use super::super::state::LotBidStatus;
use crate::ledger::LedgerKind;

impl crate::world::World {
    /// Refunds one bidder's escrowed bid.
    pub(crate) fn refund_lot_bidder(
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
            let _ = crate::economy::credit_existing_account(
                self,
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
    pub(crate) fn refund_highest_bid(&mut self, lot_id: &str, now_ms: i64) {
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
}
