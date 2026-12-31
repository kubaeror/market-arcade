//! Task T43 heterogeneous agent models, attention, learning and read hooks.

#![allow(clippy::too_many_lines)]

mod common;

#[path = "agent_models/support.rs"]
mod support;

#[path = "agent_models/pure_models.rs"]
mod pure_models;

#[path = "agent_models/world_model_hooks.rs"]
mod world_model_hooks;

#[path = "agent_models/state_budgets_and_snapshots.rs"]
mod state_budgets_and_snapshots;
