//! VAULT730 persistence layer.
//!
//! Owns everything that talks to PostgreSQL: the versioned world snapshot
//! store, migrations and repository tables. This crate exposes both a
//! PostgreSQL store (`PgWorldStore`, the production backend) and an explicit
//! in-memory store (`MemoryWorldStore`, tests/E2E only). Server bootstrap in
//! `crates/server` is fail-closed: a configured `DATABASE_URL` must connect
//! and migrate or startup aborts; the in-memory store is used only without
//! `DATABASE_URL` and with explicit `ALLOW_MEMORY_STORE=1` for local
//! development/E2E.

pub mod db;
pub mod error;
pub mod postgres;
pub mod store;
pub mod writer_lock;

pub use error::StoreError;
pub use postgres::{PgWorldStore, run_migrations};
pub use sqlx;
pub use store::{MemoryWorldStore, StoredWorld, WorldStore};
pub use writer_lock::{PgWriterLock, WRITER_ADVISORY_LOCK_KEY, WRITER_HEALTH_TIMEOUT, WriterGuard};
