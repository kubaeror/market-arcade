//! VAULT730 persistence layer.
//!
//! Owns everything that talks to PostgreSQL: the versioned world snapshot
//! store, migrations and repository tables. The server keeps a single
//! [`db::Database`] handle and treats the database as optional — without a
//! `DATABASE_URL` the API still boots and `/api/health` reports the database
//! as `unavailable`, persisting the world in memory instead.

pub mod db;
pub mod error;
pub mod postgres;
pub mod store;

pub use error::StoreError;
pub use postgres::{PgWorldStore, run_migrations};
pub use sqlx;
pub use store::{MemoryWorldStore, StoredWorld, WorldStore};
