//! Lot settlement payment mode.

/// How the buyer pays at settlement.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::lots) enum LotPayment {
    /// Debit available Vault Balance (bundles and buy-now).
    DirectDebit,
    /// Consume the highest bidder's existing Vault escrow.
    BidEscrow,
}
