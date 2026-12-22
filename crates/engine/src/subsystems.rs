//! Re-exported serializable subsystem state structs stored in the world
//! snapshot. Every struct uses `#[serde(default)]` so older snapshots keep
//! loading as fields are added.

pub use crate::sim::bots::BotsState;

pub use crate::vault::state::VaultState;

pub use crate::progression::state::ProgressionState;

pub use crate::world_events::state::{LeaguesState, WorldEventsState};

pub use crate::predictions::PredictionsState;

pub use crate::credit::CreditState;

pub use crate::office::OfficeState;
