//! Task T29: bounded conserved agent lifecycle, archives/tombstones,
//! replenishment, alias indexes and inactive-actor guards.

#![allow(clippy::too_many_lines)]

mod common;

#[path = "agent_lifecycle/support.rs"]
mod support;

#[path = "agent_lifecycle/lifecycle_archives.rs"]
mod lifecycle_archives;

#[path = "agent_lifecycle/split_and_bankruptcy.rs"]
mod split_and_bankruptcy;

#[path = "agent_lifecycle/retire_obligations.rs"]
mod retire_obligations;

#[path = "agent_lifecycle/inactive_actors.rs"]
mod inactive_actors;
