//! VAULT730 API server.
//!
//! Axum transport layer for the game: REST under `/api/*`, SSE at
//! `/api/events`, static catalog images under `/images/*` and operator
//! endpoints under `/api/operator/*`.
//!
//! The server is deliberately thin: it validates input, holds sessions and
//! delegates every state change to the pure [`engine`] crate. No game rules
//! live here.

pub mod admin;
pub mod app;
pub mod bootstrap;
mod catalog_index;
pub mod clock;
pub mod config;
pub mod dto;
pub mod error;
pub mod event_trace;
pub mod extract;
pub mod float_view;
pub mod games;
pub mod hardening;
pub mod http_cache;
pub mod idempotency;
pub mod media;
pub mod observability;
pub mod operator_auth;
pub mod perf;
pub mod pricebook;
pub mod projection;
pub mod routes;
pub mod runtime;
pub mod session;
pub mod snapshot;
pub mod sse;
pub mod state;
pub mod trace;
pub mod views;
