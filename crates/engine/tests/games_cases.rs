//! Engine game case read models, seasons, event availability, Case of the Day
//! and live EV/RTP.
#![allow(clippy::too_many_lines)]

mod common;

#[path = "games_cases/support.rs"]
mod support;

#[path = "games_cases/seasons_and_events.rs"]
mod seasons_and_events;

#[path = "games_cases/overview_and_economics.rs"]
mod overview_and_economics;

#[path = "games_cases/opening_and_guards.rs"]
mod opening_and_guards;
