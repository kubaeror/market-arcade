//! Deterministic category/collection booms: scheduling, gradual multi-hour
//! meta/reference/FVM climb, bot FOMO helpers, promo tie-ins, bounded supply
//! waves and natural unwind/correction events.

mod lifecycle;
mod schedule;
mod start;
mod supply;
mod views;

pub use views::{BoomMoverView, BoomUpcomingView, BoomView, BoomsOverview};

/// Maximum retained boom history records.
pub const MAX_BOOM_HISTORY: usize = 64;
/// Maximum reference/FOMO target SKUs per boom (bounds tick work).
pub(crate) const MAX_BOOM_TARGETS: usize = 24;
