//! Compact full-catalog Screener query endpoint.
//!
//! Builds one viewer/revision-keyed cache of compact rows (market quote +
//! analyst consensus + Vault intake), then evaluates conditions, search,
//! sorting, pagination and optional saved-screen summaries against that cache.

mod evaluate;
mod handler;
mod query;
mod snapshot;

use axum::routing::get;

use crate::state::AppState;

pub use handler::query;

/// Default page size used by the web Screener.
const DEFAULT_PER_PAGE: usize = 50;
/// Hard cap on one Screener page response.
const MAX_PER_PAGE: usize = 100;
/// Maximum conditions accepted for the current query (raw request list).
const MAX_CONDITIONS: usize = 32;
/// Maximum saved-screen queries aggregated in one request.
const MAX_SCREENS: usize = 8;
/// Maximum conditions accepted per saved-screen query.
const MAX_SCREEN_CONDITIONS: usize = 32;
/// Maximum SKU ids returned across all saved screens in one response.
const MAX_RETURNED_SCREEN_SKUS: usize = 5_000;
/// Maximum characters accepted for a condition value.
const MAX_CONDITION_VALUE_CHARS: usize = 128;
/// Maximum characters accepted for a saved-screen id.
const MAX_SCREEN_ID_CHARS: usize = 64;
/// Maximum raw bytes accepted in the `conditions` query parameter.
const MAX_CONDITIONS_QUERY_BYTES: usize = 16_384;
/// Maximum raw bytes accepted in the `screens` query parameter.
const MAX_SCREENS_QUERY_BYTES: usize = 32_768;

const TOP_VOLUME: &str = "top_volume";

/// Public Screener sub-router (paths relative to `/api`).
pub fn router() -> axum::Router<AppState> {
    axum::Router::new().route("/screener", get(query))
}
