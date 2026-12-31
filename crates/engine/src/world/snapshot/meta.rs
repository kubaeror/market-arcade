use domain::catalog::Catalog;
use domain::content::config::GameConfig;
use domain::content::{CONTENT_FILES, ContentBundle};
use serde::{Deserialize, Serialize};

use crate::error::WorldError;

use super::super::World;

/// Optional snapshot provenance metadata stored alongside the world state.
///
/// Legacy snapshots that predate this field decode with `None`; bootstrap
/// accepts them and attaches current metadata in memory after hydration
/// (persisted on the next snapshot write).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct SnapshotMetadata {
    /// Catalog semantic version at the time the snapshot was written.
    #[serde(default)]
    pub catalog_version: String,
    /// Stable fingerprint of the serialized catalog used to create/update it.
    #[serde(default)]
    pub catalog_fingerprint: String,
    /// Stable fingerprint of the catalog structural IDs (sorted SKU and base
    /// item ID sets) used for safe structural-only backfill decisions.
    #[serde(default)]
    pub catalog_structure_fingerprint: String,
    /// Content semantic version at the time the snapshot was written.
    #[serde(default)]
    pub content_version: String,
    /// Stable fingerprint of the raw content pack documents.
    #[serde(default)]
    pub content_fingerprint: String,
    /// Stable fingerprint of the snapshotted `GameConfig` rules source.
    #[serde(default)]
    pub config_fingerprint: String,
}

/// Differences between a snapshot's recorded metadata and the currently
/// loaded catalog/content/config data.
#[allow(clippy::struct_excessive_bools)]
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SnapshotDrift {
    /// Snapshot has no `snapshot_meta` block (legacy format).
    pub legacy_missing_metadata: bool,
    /// Semantic `catalog_version` changed.
    pub catalog_version_changed: bool,
    /// Catalog contents changed under the same or a different version.
    pub catalog_fingerprint_changed: bool,
    /// Semantic `content_version` changed.
    pub content_version_changed: bool,
    /// Content pack contents changed under the same or a different version.
    pub content_fingerprint_changed: bool,
    /// Config rules source changed.
    pub config_fingerprint_changed: bool,
}

impl SnapshotDrift {
    /// Whether any drift or missing metadata was detected.
    #[must_use]
    pub fn has_drift(&self) -> bool {
        self.legacy_missing_metadata
            || self.catalog_version_changed
            || self.catalog_fingerprint_changed
            || self.content_version_changed
            || self.content_fingerprint_changed
            || self.config_fingerprint_changed
    }

    /// Whether the snapshot metadata exactly matches the loaded data.
    #[must_use]
    pub fn is_clean(&self) -> bool {
        !self.has_drift()
    }

    /// Comma-separated description of all detected differences.
    #[must_use]
    pub fn describe(&self) -> String {
        let mut parts = Vec::new();
        if self.legacy_missing_metadata {
            parts.push("metadata missing (legacy snapshot)".to_string());
        }
        if self.catalog_version_changed {
            parts.push("catalog_version".to_string());
        }
        if self.catalog_fingerprint_changed {
            parts.push("catalog_fingerprint".to_string());
        }
        if self.content_version_changed {
            parts.push("content_version".to_string());
        }
        if self.content_fingerprint_changed {
            parts.push("content_fingerprint".to_string());
        }
        if self.config_fingerprint_changed {
            parts.push("config_fingerprint".to_string());
        }
        if parts.is_empty() {
            "none".to_string()
        } else {
            parts.join(", ")
        }
    }
}

const FNV_OFFSET: u64 = 0xCBF2_9CE4_8422_2325;
const FNV_PRIME: u64 = 0x0000_0100_0000_01B3;

fn fnv1a_update(mut hash: u64, bytes: &[u8]) -> u64 {
    for byte in bytes {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(FNV_PRIME);
    }
    hash
}

fn fingerprint_serialized<T: Serialize>(value: &T) -> Result<String, WorldError> {
    let bytes = serde_json::to_vec(value)
        .map_err(|err| WorldError::Snapshot(format!("metadata serialization failed: {err}")))?;
    Ok(format!("{:016x}", fnv1a_update(FNV_OFFSET, &bytes)))
}

/// Stable fingerprint of the loaded catalog used for metadata drift and
/// hydration backfill detection.
///
/// # Errors
///
/// Returns [`WorldError::Snapshot`] when catalog serialization fails.
pub(crate) fn catalog_fingerprint(catalog: &Catalog) -> Result<String, WorldError> {
    fingerprint_serialized(catalog)
}

/// Stable fingerprint of the catalog's structural identity: sorted base item
/// and SKU ID sets. Display/metadata-only edits do not change this value, so
/// Trade Desk structural backfill is not triggered by renames, images,
/// prices or tags.
pub(crate) fn catalog_structure_fingerprint(catalog: &Catalog) -> String {
    let mut base_ids: Vec<&str> = catalog
        .base_items
        .iter()
        .map(|base| base.id.as_str())
        .collect();
    let mut sku_ids: Vec<&str> = catalog.skus.iter().map(|sku| sku.id.as_str()).collect();
    base_ids.sort_unstable();
    sku_ids.sort_unstable();
    let mut hash = FNV_OFFSET;
    for (label, ids) in [
        (b"bases".as_slice(), base_ids),
        (b"skus".as_slice(), sku_ids),
    ] {
        hash = fnv1a_update(hash, label);
        hash = fnv1a_update(
            hash,
            &u64::try_from(ids.len()).unwrap_or(u64::MAX).to_le_bytes(),
        );
        for id in ids {
            hash = fnv1a_update(
                hash,
                &u64::try_from(id.len()).unwrap_or(u64::MAX).to_le_bytes(),
            );
            hash = fnv1a_update(hash, id.as_bytes());
        }
    }
    format!("{hash:016x}")
}

/// Builds the snapshot metadata for the currently loaded catalog, content
/// pack and config.
///
/// Fingerprints are stable FNV-1a 64-bit hashes over deterministic JSON
/// serialization (sorted maps) and the ordered content file stem list.
///
/// # Errors
///
/// Returns [`WorldError::Snapshot`] when content is missing a document or
/// serialization fails.
pub fn snapshot_metadata_for(
    catalog: &Catalog,
    content: &ContentBundle,
    config: &GameConfig,
) -> Result<SnapshotMetadata, WorldError> {
    let catalog_fp = catalog_fingerprint(catalog)?;
    let catalog_structure_fp = catalog_structure_fingerprint(catalog);
    let config_fingerprint = fingerprint_serialized(config)?;
    let mut content_hash = fnv1a_update(FNV_OFFSET, &content.schema_version.to_le_bytes());
    content_hash = fnv1a_update(content_hash, content.content_version.as_bytes());
    for stem in CONTENT_FILES {
        let value = content.raw(stem).ok_or_else(|| {
            WorldError::Snapshot(format!("content bundle is missing `{stem}.json`"))
        })?;
        let bytes = serde_json::to_vec(value)
            .map_err(|err| WorldError::Snapshot(format!("content hash failed: {err}")))?;
        content_hash = fnv1a_update(content_hash, stem.as_bytes());
        content_hash = fnv1a_update(
            content_hash,
            &u64::try_from(bytes.len()).unwrap_or(u64::MAX).to_le_bytes(),
        );
        content_hash = fnv1a_update(content_hash, &bytes);
    }
    Ok(SnapshotMetadata {
        catalog_version: catalog.catalog_version.clone(),
        catalog_fingerprint: catalog_fp,
        catalog_structure_fingerprint: catalog_structure_fp,
        content_version: content.content_version.clone(),
        content_fingerprint: format!("{content_hash:016x}"),
        config_fingerprint,
    })
}

impl World {
    /// Compares this snapshot's recorded metadata with `expected`.
    #[must_use]
    pub fn snapshot_drift(&self, expected: &SnapshotMetadata) -> SnapshotDrift {
        let Some(actual) = &self.snapshot_meta else {
            return SnapshotDrift {
                legacy_missing_metadata: true,
                ..SnapshotDrift::default()
            };
        };
        SnapshotDrift {
            legacy_missing_metadata: false,
            catalog_version_changed: actual.catalog_version != expected.catalog_version,
            catalog_fingerprint_changed: actual.catalog_fingerprint != expected.catalog_fingerprint,
            content_version_changed: actual.content_version != expected.content_version,
            content_fingerprint_changed: actual.content_fingerprint != expected.content_fingerprint,
            config_fingerprint_changed: actual.config_fingerprint != expected.config_fingerprint,
        }
    }

    /// Attaches current runtime metadata in memory (used for new worlds and
    /// for legacy snapshots after successful hydration); it is persisted with
    /// the next snapshot write.
    pub fn attach_snapshot_metadata(&mut self, metadata: SnapshotMetadata) {
        self.snapshot_meta = Some(metadata);
    }
}
