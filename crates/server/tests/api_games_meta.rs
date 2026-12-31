//! Phase-B games meta HTTP tests: read-only progression, idempotent cosmetic
//! claims (replay/restart/stale season), public derived leaderboards with
//! ETag/304, exclusions, curated unavailable behavior and docs route parity.
#![allow(clippy::doc_markdown, clippy::similar_names, clippy::too_many_lines)]

mod common;

#[path = "api_games_meta/support.rs"]
mod support;

#[path = "api_games_meta/progression.rs"]
mod progression;

#[path = "api_games_meta/leaderboards.rs"]
mod leaderboards;
