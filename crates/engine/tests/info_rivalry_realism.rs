//! Task T53: bounded heterogeneous information diffusion, real event hooks and
//! NPC-vs-NPC rivalry/competition realism.

#![allow(clippy::too_many_lines, clippy::len_zero, clippy::type_complexity)]

mod common;

#[path = "info_rivalry_realism/support.rs"]
mod support;

#[path = "info_rivalry_realism/signal_diffusion.rs"]
mod signal_diffusion;

#[path = "info_rivalry_realism/event_hooks.rs"]
mod event_hooks;

#[path = "info_rivalry_realism/npc_rivalry.rs"]
mod npc_rivalry;
