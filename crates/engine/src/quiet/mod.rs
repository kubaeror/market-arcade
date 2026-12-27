//! Quiet Desk: Cipher-gated private counterparties, indications, negotiated
//! deals, private ledger, exposure/cooling-off and deterministic leaks.
//! Quiet settlements never create public `TapePrint`s or public pedigree.

mod books;
mod books_state;
mod deals;
mod escrow;
mod leak;
mod plan;
mod plan_helpers;
mod settle;
mod state;
mod state_requests;
mod tick;

pub use books::{QUIET_CONTACT, QUIET_PERK};
pub use books_state::{QuietCounterpartyInventoryView, QuietCounterpartyItemView};
pub use state::{
    QuietArchetype, QuietCounterparty, QuietDeal, QuietDealEscrow, QuietDealRequest,
    QuietDealSettlement, QuietDealStatus, QuietDecision, QuietExposureState, QuietExposureView,
    QuietHistoryFilter, QuietIndication, QuietIndicationRequest, QuietIndicationSide,
    QuietInstanceSummary, QuietLeak, QuietLeakTier, QuietLedgerEntry, QuietQuotePreview,
    QuietState,
};

pub use crate::venues::StackLine;

impl crate::world::World {
    /// Public preview of the Quiet Desk leak chance in bps including active
    /// macro/exposé modifiers (used by tests and read previews).
    #[must_use]
    pub fn quiet_leak_preview_chance_bps(&self, exposure: i64, trust_level: u8) -> i64 {
        plan_helpers::leak_chance_bps(self, exposure, trust_level)
    }
}
