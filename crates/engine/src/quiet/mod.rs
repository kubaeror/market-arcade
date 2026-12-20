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
pub use deals::lines_total_units;
pub use state::{
    QuietArchetype, QuietCounterparty, QuietDeal, QuietDealEscrow, QuietDealRequest,
    QuietDealSettlement, QuietDealStatus, QuietDecision, QuietExposureState, QuietExposureView,
    QuietHistoryFilter, QuietIndication, QuietIndicationRequest, QuietIndicationSide, QuietLeak,
    QuietLeakTier, QuietLedgerEntry, QuietQuotePreview, QuietState,
};

pub use crate::venues::StackLine;
