//! VAULT730 persistence layer.
//!
//! Owns everything that talks to PostgreSQL: the versioned world snapshot
//! store, migrations and repository tables. The server keeps a single
//! [`db::Database`] handle and treats the database as optional — without a
//! `DATABASE_URL` the API still boots and `/api/health` reports the database
//! as `unavailable`.
//!
//! Snapshot-store tables and migrations arrive in Task 4; for now this crate
//! provides the connection bootstrap and liveness probe the server needs.

pub mod db;

pub use sqlx;
