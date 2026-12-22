//! Live meta: mean-reverting popularity per category/collection/family/weapon,
//! deterministic `demand_score(SKU)` tick updates, event hooks and clearance
//! candidate detection from overstock / days of supply.
//!
//! Split into state/constants (`state`), popularity keys and mutation (`keys`),
//! MIB event hooks (`events`), pure composite/smoothing math (`composite`),
//! tick updates (`tick`) and clearance candidates (`clearance`), with this
//! module re-exporting the public surface.

mod clearance;
mod composite;
mod events;
mod keys;
mod state;
mod tick;

pub use state::{ClearanceCandidate, MAX_POPULARITY_BPS, MIN_POPULARITY_BPS, NEUTRAL_BPS};
