//! World calendar helpers: known schedule, macro/regime summaries and the
//! deterministic V730 index snapshot used by the newsroom and Gazette.

mod queries;
mod state;

pub use queries::{format_time_ms, regime_for, world_week_number};
pub use state::{
    CalendarActivityView, CalendarBurstView, DIRECTOR_SLOT_MS, MAX_ACTIVITY_MULTIPLIER_BPS,
    SEASON_ROTATIONS, SeasonMetadataView, SeasonNarrativeView,
};
