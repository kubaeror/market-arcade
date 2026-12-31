//! Phase-B Case Battle HTTP tests: read-only quote, idempotent execute,
//! revalidation, weekly budget exhaustion, route validation, error mapping
//! and docs route parity.
#![allow(clippy::doc_markdown, clippy::similar_names, clippy::too_many_lines)]

mod common;

#[path = "api_games_battles/support.rs"]
mod support;

#[path = "api_games_battles/quote_execute.rs"]
mod quote_execute;

#[path = "api_games_battles/revalidate_budget.rs"]
mod revalidate_budget;

#[path = "api_games_battles/validation_errors.rs"]
mod validation_errors;
