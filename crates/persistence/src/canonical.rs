//! World canonical JSON encoding — compatibility facade.
//!
//! The World field/filter descriptor table, parallel worker encoder and
//! canonical byte assembly moved to `engine::snapshot` in B4-3a. This module
//! keeps the legacy persistence public paths/types until B4-3b/B4-4 migrate
//! callers and remove the World-aware persistence API.

pub use engine::snapshot::{canonical_world_bytes, canonical_world_snapshot};
pub use snapshot_codec::{CanonicalError, CanonicalJson, canonical_json};
