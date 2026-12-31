//! Compatibility re-export shim for the runtime snapshot module.
//!
//! Snapshot preparation, fingerprinting and persistence statistics now live in
//! the external [`runtime`] crate (`runtime::snapshot`). This temporary shim
//! keeps existing `server::snapshot::*` and `crate::snapshot::*` call sites
//! compiling until the post-B4 migration.

pub use runtime::snapshot::*;
