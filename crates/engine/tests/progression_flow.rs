#![allow(clippy::too_many_lines)]

//! Task 8 progression integration tests: contacts/trust/perks, quest engine,
//! campaign chapter flow, choices, reset boundaries, Armory Pass lifecycle.

mod common;

#[path = "progression_flow/support.rs"]
mod support;

#[path = "progression_flow/objectives_quests.rs"]
mod objectives_quests;

#[path = "progression_flow/paths_legacy.rs"]
mod paths_legacy;

#[path = "progression_flow/rewards_loot.rs"]
mod rewards_loot;

#[path = "progression_flow/armory_events.rs"]
mod armory_events;

#[path = "progression_flow/engine_campaign.rs"]
mod engine_campaign;
