//! Task T56 P1 realism systems: sponsor/ownership/league-prize contracts with
//! conserved ledger flows, public analyst forecast track records and bounded
//! rumor cycles consuming T44 metrics, negotiation/counteroffer depth on
//! Exchange/Quiet/Wanted, auction sniping/bid shading and prediction
//! participation/information scoring across agent archetypes.
//!
//! The module is config-gated (`simulation.realism.enabled = false` by
//! default). All state is sparse, capped and omitted from snapshots while
//! empty; disabled worlds behave exactly like legacy snapshots. No OS RNG,
//! wall clock, network or floats are used: everything is deterministic from
//! seed, persisted game time and existing ledger/account state.

mod auctions;
mod negotiations;
mod predictions;
mod rumors;
mod sponsors;
mod tick;
mod types;

pub use types::{
    AnalystTrackRecordView, AnalystTrackRecordsView, AuctionBidPlan, AuctionStrategyEvent,
    AuctionStrategyState, MAX_ANALYST_TRACK_RECORDS, MAX_AUCTION_EVENTS, MAX_NEGOTIATION_RECORDS,
    MAX_NEGOTIATION_THREADS, MAX_PREDICTION_PARTICIPATION_RECORDS, MAX_RUMOR_CYCLES,
    MAX_SPONSOR_CONTRACTS, MAX_SPONSOR_PAYMENTS, MAX_SPONSOR_STORIES, NegotiationRecord,
    NegotiationState, NegotiationView, PredictionDepthState, PredictionDepthView,
    PredictionParticipationRecord, PredictionParticipationView, RealismOverviewView, RealismState,
    RumorCycleRecord, RumorCycleState, SponsorContract, SponsorContractView, SponsorPayment,
    SponsorStory, SponsorStoryView, SponsorshipState, WantedNegotiationOutcome,
};

use domain::rng::splitmix64;

pub(super) fn truncate_chars(value: &str, max: usize) -> String {
    value.trim().chars().take(max).collect()
}

pub(super) fn fnv1a(bytes: &[u8]) -> u64 {
    let mut hash: u64 = 0xCBF2_9CE4_8422_2325;
    for byte in bytes {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01B3);
    }
    hash
}

pub(super) fn signed_bps(seed: u64, label: &str, key: &str, bound: i64) -> i64 {
    if bound <= 0 {
        return 0;
    }
    let mixed = splitmix64(seed ^ fnv1a(label.as_bytes()) ^ fnv1a(key.as_bytes()).rotate_left(17));
    let span = u64::try_from(bound.saturating_mul(2).saturating_add(1)).unwrap_or(1);
    i64::try_from(mixed % span.max(1)).unwrap_or(0) - bound
}
