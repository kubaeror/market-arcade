//! Placeholder state structs for subsystems that arrive in later tasks.
//!
//! Every struct is serialized into the world snapshot with `#[serde(default)]`
//! so older snapshots keep loading after later tasks add fields. Task 4 keeps
//! them empty on purpose: the world skeleton, clock, profiles, sessions,
//! codes and operator flows are the only state owned here.

pub use crate::sim::bots::BotsState;

pub use crate::vault::state::VaultState;

pub use crate::progression::state::ProgressionState;

pub use crate::world_events::state::{LeaguesState, WorldEventsState};

pub use crate::predictions::PredictionsState;

pub use crate::credit::CreditState;

pub use crate::office::OfficeState;
