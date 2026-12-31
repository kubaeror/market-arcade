//! Public Hall of Fame / Float Museum read route (`GET /api/hall-of-fame`).
//!
//! The read model is derived from concrete world inventory only (never from
//! virtual stock offers) and is strictly bounded by `limit`. Public owners are
//! an explicit allowlist: non-retired profiles, named bot firms, public
//! contacts/legacy partner bots and the VAULT730 Trade Desk showcase shelf.
//! Retired profiles, private/system house books (`vault_retail`,
//! `vault_treasury`) and unknown actor ids are skipped so future private
//! actors never leak by default.

mod actors;
mod assemble;
mod query;
mod snapshots;

use axum::Router;
use axum::routing::get;

use crate::state::AppState;

pub use query::get_hall_of_fame;

/// Default number of entries returned per board.
pub const DEFAULT_LIMIT: usize = 10;
/// Maximum number of entries returned per board.
pub const MAX_LIMIT: usize = 25;

/// Hall of Fame sub-router (paths relative to `/api`).
pub fn router() -> Router<AppState> {
    Router::new().route("/hall-of-fame", get(get_hall_of_fame))
}
