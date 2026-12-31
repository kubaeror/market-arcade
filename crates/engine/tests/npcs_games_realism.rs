//! NPC actor-generic game execution (T54a) and deterministic NPC game/container/
//! craft/armory demand simulation (T54).
#![allow(clippy::too_many_lines, clippy::ref_option)]

mod common;

#[path = "npcs_games_realism/support.rs"]
mod support;

#[path = "npcs_games_realism/npc_actor_generic.rs"]
mod npc_actor_generic;

#[path = "npcs_games_realism/demand_scoring.rs"]
mod demand_scoring;

#[path = "npcs_games_realism/demand_simulation.rs"]
mod demand_simulation;
