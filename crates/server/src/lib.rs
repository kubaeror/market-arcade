//! VAULT730 API server.
//!
//! Axum transport layer for the game: REST under `/api/*`, SSE at
//! `/api/events`, static catalog images under `/images/*` and operator
//! endpoints under `/api/operator/*` (arriving in later tasks).
//!
//! The server is deliberately thin: it validates input, holds sessions and
//! delegates every state change to the pure [`engine`] crate. No game rules
//! live here.
//!
//! # Skeleton scope (Task 1)
//!
//! * `GET /api/health` — liveness plus database reachability.
//! * Structured JSON error envelope for every error response.
//! * `tracing` logging and graceful shutdown.

pub mod app;
pub mod dto;
pub mod error;
