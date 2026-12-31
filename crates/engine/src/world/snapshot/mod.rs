//! Versioned world snapshot schema: schema migrations, metadata fingerprints,
//! drift detection and lightweight runtime data validation.
//!
//! # Versioning policy
//!
//! `schema_version` is persisted on every snapshot and is checked before
//! deserialization. Derived `World::catalog` and `MarketState::seeds` are
//! skipped by serde, decode empty and are rebuilt by hydration from the
//! loaded catalog. Version [`WORLD_SCHEMA_VERSION`] is the only version this
//! build writes. Older versions are upgraded by applying the ordered entries
//! of [`SNAPSHOT_MIGRATIONS`] (`from -> from + 1`) until the current version
//! is reached; future versions are rejected with
//! [`DomainError::UnsupportedSchema`](domain::DomainError::UnsupportedSchema). A snapshot without a valid
//! `schema_version` is rejected with a [`WorldError::Snapshot`](crate::error::WorldError::Snapshot) error.
//!
//! Additive, backward-compatible fields still rely on `#[serde(default)]`
//! and post-load hydration and do not require a version bump. Bump
//! [`WORLD_SCHEMA_VERSION`] and add an ordered migration step whenever a
//! persisted field is renamed/removed, its semantics change in a way that
//! cannot be handled by hydration, or a non-optional field is added. See
//! `docs/ARCHITECTURE.md` ("Snapshot schema versioning and migrations") for
//! the full procedure and the golden fixture checklist.

mod meta;
mod migrate;
#[cfg(test)]
mod tests;
mod validate;

// Preserved crate-visible paths from the pre-split module.
pub use meta::{SnapshotDrift, SnapshotMetadata, snapshot_metadata_for};
#[allow(unused_imports)]
pub(crate) use meta::{catalog_fingerprint, catalog_structure_fingerprint};
pub use migrate::{
    OLDEST_SUPPORTED_SCHEMA_VERSION, SNAPSHOT_MIGRATIONS, SnapshotMigrationStep,
    WORLD_SCHEMA_VERSION, migrate_snapshot,
};
pub use validate::validate_runtime_data;
