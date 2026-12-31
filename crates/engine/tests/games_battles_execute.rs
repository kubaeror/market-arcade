//! Engine Case Battle atomic execution, winner/tie rules, basis allocation,
//! bot-safe minting, stats/history and revalidation tests.
#![allow(clippy::too_many_lines)]

mod common;

#[path = "games_battles_execute/support.rs"]
mod support;

#[path = "games_battles_execute/rules.rs"]
mod rules;

#[path = "games_battles_execute/execution.rs"]
mod execution;
