//! Catalog schema re-exported from the `domain` crate.
//!
//! `crates/domain` owns the runtime schema documented in `docs/CATALOG.md`;
//! the importer builds and validates the very same types so the generated JSON
//! and the engine can never drift apart.

pub use domain::catalog::*;
