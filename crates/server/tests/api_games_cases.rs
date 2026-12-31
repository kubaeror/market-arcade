//! Phase-B games HTTP tests: public case overview/detail + ETags, atomic
//! idempotent case opens (single/bulk/restart), history/stats/feed and
//! bounded game preferences.
#![allow(clippy::doc_markdown, clippy::similar_names, clippy::too_many_lines)]

mod common;

#[path = "api_games_cases/support.rs"]
mod support;

#[path = "api_games_cases/public.rs"]
mod public;

#[path = "api_games_cases/open.rs"]
mod open;

#[path = "api_games_cases/player.rs"]
mod player;
