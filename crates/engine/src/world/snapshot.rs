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
//! [`DomainError::UnsupportedSchema`]. A snapshot without a valid
//! `schema_version` is rejected with a [`WorldError::Snapshot`] error.
//!
//! Additive, backward-compatible fields still rely on `#[serde(default)]`
//! and post-load hydration and do not require a version bump. Bump
//! [`WORLD_SCHEMA_VERSION`] and add an ordered migration step whenever a
//! persisted field is renamed/removed, its semantics change in a way that
//! cannot be handled by hydration, or a non-optional field is added. See
//! `docs/ARCHITECTURE.md` ("Snapshot schema versioning and migrations") for
//! the full procedure and the golden fixture checklist.

use std::collections::BTreeSet;

use domain::DomainError;
use domain::catalog::Catalog;
use domain::content::config::GameConfig;
use domain::content::{CONTENT_FILES, CONTENT_SCHEMA_VERSION, ContentBundle};
use domain::enums::{ContactId, Difficulty, LockKind, LockScope};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::error::WorldError;

use super::World;

/// Current snapshot schema version written by this build.
pub const WORLD_SCHEMA_VERSION: u32 = 2;
/// Oldest snapshot schema version this build can migrate.
pub const OLDEST_SUPPORTED_SCHEMA_VERSION: u32 = 1;

/// One ordered snapshot schema migration step.
#[derive(Clone, Copy)]
pub struct SnapshotMigrationStep {
    /// Version the step accepts.
    pub from: u32,
    /// Version the step produces; must equal `from + 1`.
    pub to: u32,
    /// Short human-readable step name used in errors and docs.
    pub name: &'static str,
    /// In-place JSON object migration. Must be deterministic and idempotent
    /// with respect to its input for the given `from` version.
    pub migrate: fn(&mut Map<String, Value>) -> Result<(), WorldError>,
}

/// Ordered snapshot schema migrations from older versions to
/// [`WORLD_SCHEMA_VERSION`].
///
/// v1 -> v2 is the T46 compact snapshot schema bump: v1 snapshots that still
/// carried legacy derived maps (`catalog` index and `market.seeds`, both
/// ignored by serde and rebuilt by hydration) are normalized to the v2
/// canonical shape by dropping those fields; `schema_version` is then set to
/// `2` by the migration runner. The step is deterministic and idempotent.
pub const SNAPSHOT_MIGRATIONS: &[SnapshotMigrationStep] = &[SnapshotMigrationStep {
    from: 1,
    to: 2,
    name: "v1_to_v2",
    migrate: migrate_v1_to_v2,
}];

#[allow(clippy::unnecessary_wraps)]
fn migrate_v1_to_v2(object: &mut Map<String, Value>) -> Result<(), WorldError> {
    object.remove("catalog");
    if let Some(market) = object.get_mut("market").and_then(Value::as_object_mut) {
        market.remove("seeds");
    }
    Ok(())
}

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

/// Migrates a decoded snapshot JSON value to [`WORLD_SCHEMA_VERSION`].
///
/// The migration is deterministic, leaves the value untouched when already at
/// the current version, applies ordered per-version steps for older snapshots
/// and rejects future/missing/invalid versions with a clear error.
///
/// # Errors
///
/// Returns [`WorldError::Domain`] with [`DomainError::UnsupportedSchema`] for
/// future versions, or [`WorldError::Snapshot`] when the payload is not an
/// object, has no valid `schema_version` or has no migration path.
pub fn migrate_snapshot(value: Value) -> Result<Value, WorldError> {
    run_migration_steps(value, WORLD_SCHEMA_VERSION, SNAPSHOT_MIGRATIONS)
}

fn run_migration_steps(
    mut value: Value,
    target_version: u32,
    steps: &[SnapshotMigrationStep],
) -> Result<Value, WorldError> {
    let Some(object) = value.as_object() else {
        return Err(WorldError::Snapshot(
            "snapshot must be a JSON object".to_string(),
        ));
    };
    let raw_version = object
        .get("schema_version")
        .ok_or_else(|| WorldError::Snapshot("snapshot is missing schema_version".to_string()))?;
    let version = raw_version
        .as_u64()
        .and_then(|value| u32::try_from(value).ok())
        .ok_or_else(|| {
            WorldError::Snapshot(format!(
                "snapshot has invalid schema_version {raw_version} (expected a non-negative integer)"
            ))
        })?;
    if version == 0 {
        return Err(WorldError::Snapshot(
            "snapshot schema_version 0 is invalid (oldest supported is 1)".to_string(),
        ));
    }
    if version > target_version {
        return Err(WorldError::Domain(DomainError::UnsupportedSchema {
            found: version,
            supported: target_version,
        }));
    }
    if version < OLDEST_SUPPORTED_SCHEMA_VERSION {
        return Err(WorldError::Snapshot(format!(
            "snapshot schema version {version} is older than supported minimum {OLDEST_SUPPORTED_SCHEMA_VERSION}"
        )));
    }
    let mut current = version;
    while current < target_version {
        let expected_to = current
            .checked_add(1)
            .ok_or_else(|| WorldError::Snapshot("schema version overflow".to_string()))?;
        let step = steps
            .iter()
            .find(|step| step.from == current)
            .ok_or_else(|| {
                WorldError::Snapshot(format!(
                    "no migration path from schema version {current} to {target_version}"
                ))
            })?;
        if step.to != expected_to {
            return Err(WorldError::Snapshot(format!(
                "invalid migration step `{}`: expected {current} -> {expected_to}, got {}",
                step.name, step.to
            )));
        }
        let Some(object) = value.as_object_mut() else {
            return Err(WorldError::Snapshot(
                "snapshot must be a JSON object".to_string(),
            ));
        };
        (step.migrate)(object)?;
        object.insert("schema_version".to_string(), Value::from(step.to));
        current = step.to;
    }
    Ok(value)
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

/// Lightweight runtime validation of loaded catalog/content/config data.
///
/// Runs before world initialization and snapshot loading so corrupted or
/// badly merged data fails fast with a clear error instead of surfacing later
/// at quote/market time. Full semantic validation remains in the importer
/// (`validate` / `validate-content`, enforced in CI and the Docker build).
///
/// # Errors
///
/// Returns [`WorldError::Domain`] with a specific validation/config error.
pub fn validate_runtime_data(
    catalog: &Catalog,
    content: &ContentBundle,
    config: &GameConfig,
) -> Result<(), WorldError> {
    catalog.validate_runtime()?;
    config.validate()?;
    if content.schema_version != CONTENT_SCHEMA_VERSION {
        return Err(DomainError::Validation(format!(
            "unsupported content schema_version {} (expected {CONTENT_SCHEMA_VERSION})",
            content.schema_version
        ))
        .into());
    }
    if content.content_version.trim().is_empty() {
        return Err(
            DomainError::Validation("content_version must not be empty".to_string()).into(),
        );
    }
    if content.config != *config {
        return Err(DomainError::InvalidConfig(
            "loaded config does not match the content bundle config".to_string(),
        )
        .into());
    }
    for difficulty in Difficulty::ALL {
        if !config.difficulty.contains_key(difficulty.as_str()) {
            return Err(DomainError::InvalidConfig(format!(
                "difficulty `{difficulty}` missing from loaded config"
            ))
            .into());
        }
    }
    for contact in ContactId::ALL {
        if content.contact(contact.as_str()).is_none() {
            return Err(DomainError::Validation(format!(
                "contacts.json is missing required contact `{contact}`"
            ))
            .into());
        }
    }
    if content.quests.quests.is_empty() {
        return Err(DomainError::Validation(
            "quests.json must contain at least one quest".to_string(),
        )
        .into());
    }
    let mut quest_ids = BTreeSet::new();
    for quest in &content.quests.quests {
        if quest.id.trim().is_empty() {
            return Err(DomainError::Validation(
                "quests.json contains a quest with an empty id".to_string(),
            )
            .into());
        }
        if !quest_ids.insert(quest.id.as_str()) {
            return Err(DomainError::Validation(format!(
                "quests.json contains duplicate quest id `{}`",
                quest.id
            ))
            .into());
        }
    }
    Ok(())
}

fn validate_lock_record(
    location: impl FnOnce() -> String,
    lock_scope: LockScope,
    unlock_at_ms: Option<i64>,
    lock_kind: Option<LockKind>,
) -> Result<(), WorldError> {
    if !lock_scope.is_both() && (unlock_at_ms.is_none() || lock_kind.is_none()) {
        let location = location();
        return Err(WorldError::Snapshot(format!(
            "snapshot {location} has lock_scope `{lock_scope}` without a complete lock record"
        )));
    }
    Ok(())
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

    /// Validates intrinsic snapshot invariants that must hold for any world
    /// state without consulting external data files.
    ///
    /// # Errors
    ///
    /// Returns [`WorldError::Snapshot`] with a clear description when the
    /// snapshot is internally inconsistent.
    pub fn validate_invariants(&self) -> Result<(), WorldError> {
        if self.schema_version != WORLD_SCHEMA_VERSION {
            return Err(WorldError::Snapshot(format!(
                "snapshot schema_version {} does not match supported version {WORLD_SCHEMA_VERSION}",
                self.schema_version
            )));
        }
        if self.revision == 0 {
            return Err(WorldError::Snapshot(
                "snapshot revision must be >= 1".to_string(),
            ));
        }
        if self.rules.tick_ms <= 0 {
            return Err(WorldError::Snapshot(
                "snapshot rules.tick_ms must be positive".to_string(),
            ));
        }
        if self.rules.speed_presets.is_empty()
            || !self.rules.speed_presets.contains(&1)
            || self
                .rules
                .speed_presets
                .windows(2)
                .any(|pair| pair[0] >= pair[1])
        {
            return Err(WorldError::Snapshot(
                "snapshot rules.speed_presets must be strictly ascending and include 1".to_string(),
            ));
        }
        if !self.rules.speed_presets.contains(&self.rules.default_speed) {
            return Err(WorldError::Snapshot(format!(
                "snapshot rules.default_speed {} is not in speed_presets",
                self.rules.default_speed
            )));
        }
        if self.rules.offline_catchup_speed != 1 {
            return Err(WorldError::Snapshot(
                "snapshot rules.offline_catchup_speed must be 1".to_string(),
            ));
        }
        if self.rules.heartbeat_seconds == 0
            || self.rules.inactive_end_seconds < self.rules.heartbeat_seconds
        {
            return Err(WorldError::Snapshot(
                "snapshot session heartbeat/inactive anchors are invalid".to_string(),
            ));
        }
        if self.rules.max_profiles == 0 {
            return Err(WorldError::Snapshot(
                "snapshot rules.max_profiles must be positive".to_string(),
            ));
        }
        if self.rules.purchase_lock_ms == 0
            || self.rules.reward_lock_ms == 0
            || self.rules.offer_expiry_ms == 0
        {
            return Err(WorldError::Snapshot(
                "snapshot lock/offer durations must be positive".to_string(),
            ));
        }
        let order_profile = &self.rules.simulation.order_profile;
        if order_profile.active_trade_hold_ms() == 0 {
            return Err(WorldError::Snapshot(
                "snapshot active trade-hold duration must be positive".to_string(),
            ));
        }
        if order_profile.trade_hold_profile == "game_30m"
            && order_profile.trade_hold_ms != self.rules.purchase_lock_ms
        {
            return Err(WorldError::Snapshot(
                "snapshot game_30m trade_hold_ms must equal rules.purchase_lock_ms".to_string(),
            ));
        }
        if order_profile.trade_hold_profile == "realism_7d"
            && order_profile.realism_trade_hold_ms <= self.rules.purchase_lock_ms
        {
            return Err(WorldError::Snapshot(
                "snapshot realism_7d duration must exceed rules.purchase_lock_ms".to_string(),
            ));
        }
        for difficulty in Difficulty::ALL {
            if !self.rules.difficulties.contains_key(difficulty.as_str()) {
                return Err(WorldError::Snapshot(format!(
                    "snapshot rules.difficulties is missing `{difficulty}`"
                )));
            }
        }
        self.validate_profiles_and_session()?;
        self.validate_lock_scopes()?;
        self.validate_auto_buy_invariants()?;
        self.supply_ledger
            .validate()
            .map_err(|err| WorldError::Snapshot(format!("supply ledger invalid: {err}")))?;
        self.games.validate_invariants()?;
        self.validate_market_maker_invariants()?;
        self.validate_liquidity_invariants()
    }

    /// Validates tracked money conservation for hydrated snapshots.
    ///
    /// Current-schema snapshots with any activity must conserve exact cash
    /// (`money_supply` total == tracked external net inflow). The only allowed
    /// exception is a pristine legacy/synthetic empty snapshot (no profiles,
    /// agents, inventory, orders, tape, wanted/quiet/lots/predictions activity
    /// and no tracked external counters) whose sole balance is the default
    /// untracked house reserve from pre-external-ledger fixtures; that explicit
    /// exemption keeps legacy golden fixtures hydrating while rejecting
    /// corrupted/mutated state on populated worlds.
    ///
    /// # Errors
    ///
    /// Returns [`WorldError::Snapshot`] when a non-legacy snapshot has a
    /// nonzero money conservation residual.
    pub(crate) fn validate_hydrated_money_conservation(&self) -> Result<(), WorldError> {
        let money = crate::economy::money_supply(self);
        if money.conservation_residual_cents == 0 {
            return Ok(());
        }
        if self.legacy_untracked_house_reserve_exemption(&money) {
            return Ok(());
        }
        Err(WorldError::Snapshot(format!(
            "snapshot money conservation residual {} cents (total {} vs tracked external net inflow {})",
            money.conservation_residual_cents, money.total_cents, money.external_net_inflow_cents
        )))
    }

    fn legacy_untracked_house_reserve_exemption(
        &self,
        money: &crate::economy::MoneySupplySnapshot,
    ) -> bool {
        money.external_net_inflow_cents == 0
            && money.external_issuance_cents == 0
            && money.external_remittance_cents == 0
            && money.agents_cents == 0
            && money.escrow_cents == 0
            && money.prediction_pools_cents == 0
            && money.house_cents == money.total_cents
            && self.profiles.is_empty()
            && self.bots.bots.is_empty()
            && self.inventory.instances.is_empty()
            && self.inventory.stacks.is_empty()
            && self.market.orders.is_empty()
            && self.tape.entries.is_empty()
            && self.wanted.ads.is_empty()
            && self.quiet.deals.is_empty()
            && self.lots.lots.is_empty()
            && self.predictions.markets.is_empty()
    }

    /// Validates lock platform scope consistency across inventory and escrow
    /// records. A concrete `Market`/`NonMarket` scope must belong to a
    /// complete lock record (expiry timestamp and lock kind present).
    /// Legacy/generic records without the field decode as `Both` and remain
    /// valid.
    fn validate_lock_scopes(&self) -> Result<(), WorldError> {
        for (id, instance) in &self.inventory.instances {
            validate_lock_record(
                || format!("instance `{id}`"),
                instance.lock_scope,
                instance.unlock_at_ms,
                instance.lock_kind,
            )?;
        }
        for (id, stack) in &self.inventory.stacks {
            validate_lock_record(
                || format!("stack `{id}`"),
                stack.lock_scope,
                stack.unlock_at_ms,
                stack.lock_kind,
            )?;
        }
        for order in self.market.orders.values() {
            for (index, lot) in order.escrow.stack_lots.iter().enumerate() {
                validate_lock_record(
                    || format!("order `{}` stack_lot[{index}] `{}`", order.id, lot.sku),
                    lot.lock_scope,
                    lot.unlock_at_ms,
                    lot.lock_kind,
                )?;
            }
        }
        for iceberg in self.market.icebergs.values() {
            for (index, lot) in iceberg.hidden_escrow.stack_lots.iter().enumerate() {
                validate_lock_record(
                    || {
                        format!(
                            "iceberg `{}` hidden_escrow stack_lot[{index}] `{}`",
                            iceberg.id, lot.sku
                        )
                    },
                    lot.lock_scope,
                    lot.unlock_at_ms,
                    lot.lock_kind,
                )?;
            }
        }
        for deal in self.quiet.deals.values() {
            let Some(escrow) = &deal.escrow else {
                continue;
            };
            for (index, lot) in escrow.stack_lots.iter().enumerate() {
                validate_lock_record(
                    || format!("quiet deal `{}` stack_lot[{index}] `{}`", deal.id, lot.sku),
                    lot.lock_scope,
                    lot.unlock_at_ms,
                    lot.lock_kind,
                )?;
            }
        }
        for lot in self.lots.lots.values() {
            for (index, item) in lot.items.iter().enumerate() {
                validate_lock_record(
                    || format!("lot `{}` item[{index}] `{}`", lot.id, item.sku),
                    item.lock_scope,
                    item.unlock_at_ms,
                    item.lock_kind,
                )?;
            }
        }
        Ok(())
    }

    fn validate_profiles_and_session(&self) -> Result<(), WorldError> {
        let mut profile_ids = BTreeSet::new();
        for profile in &self.profiles {
            if profile.id.trim().is_empty() {
                return Err(WorldError::Snapshot(
                    "snapshot contains a profile with an empty id".to_string(),
                ));
            }
            if !profile_ids.insert(profile.id.as_str()) {
                return Err(WorldError::Snapshot(format!(
                    "snapshot contains duplicate profile id `{}`",
                    profile.id
                )));
            }
            crate::profile_preferences::validate_profile_preferences(&profile.preferences)
                .map_err(|err| {
                    WorldError::Snapshot(format!(
                        "snapshot profile `{}` preferences invalid: {err}",
                        profile.id
                    ))
                })?;
        }
        if let Some(session) = &self.active_session {
            let Some(profile) = self.profile(&session.profile_id) else {
                return Err(WorldError::Snapshot(format!(
                    "active session references unknown profile `{}`",
                    session.profile_id
                )));
            };
            if profile.retired {
                return Err(WorldError::Snapshot(format!(
                    "active session references retired profile `{}`",
                    session.profile_id
                )));
            }
            if !self.is_allowed_speed(session.speed) {
                return Err(WorldError::Snapshot(format!(
                    "active session speed x{} is not an allowed preset",
                    session.speed
                )));
            }
        }
        Ok(())
    }

    /// Validates persisted `PriceBook` supply-tier metadata against the
    /// loaded catalog index and applied summary.
    fn validate_supply_tier_metadata(&self) -> Result<(), WorldError> {
        if !self.market.supply_tiers.is_empty() && self.applied_pricebook.is_none() {
            return Err(WorldError::Snapshot(
                "snapshot market supply tiers exist without applied pricebook metadata".to_string(),
            ));
        }
        for (sku, state) in &self.vault.skus {
            if state.virtual_sold_units.is_some()
                && self
                    .catalog
                    .skus
                    .get(sku)
                    .is_some_and(|meta| !meta.stackable)
            {
                return Err(WorldError::Snapshot(format!(
                    "snapshot virtual sold units exist for non-stackable SKU `{sku}`"
                )));
            }
        }
        let mut actual_tier_counts = [0_u64; crate::vault::SUPPLY_TIER_COUNT];
        for (sku, tier) in &self.market.supply_tiers {
            if !self.catalog.skus.contains_key(sku) {
                return Err(WorldError::Snapshot(format!(
                    "snapshot supply tier references unknown SKU `{sku}`"
                )));
            }
            if let Some(count) = actual_tier_counts.get_mut(usize::from(tier.number())) {
                *count = count.saturating_add(1);
            }
        }
        if let Some(applied) = &*self.applied_pricebook {
            if applied.supply_tier_format == 0 {
                if !self.market.supply_tiers.is_empty() {
                    return Err(WorldError::Snapshot(
                        "snapshot market supply tiers exist with legacy supply tier metadata"
                            .to_string(),
                    ));
                }
            } else if applied.supply_tier_format == crate::vault::SUPPLY_TIER_FORMAT_VERSION {
                if applied.supply_tier_mapped
                    != u64::try_from(self.market.supply_tiers.len()).unwrap_or(u64::MAX)
                    || applied.supply_tier_counts != actual_tier_counts
                {
                    return Err(WorldError::Snapshot(
                        "snapshot supply tier metadata counts do not match persisted tiers"
                            .to_string(),
                    ));
                }
            } else {
                return Err(WorldError::Snapshot(format!(
                    "snapshot has unsupported supply tier format {}",
                    applied.supply_tier_format
                )));
            }
        }
        Ok(())
    }

    /// Validates the hydrated world against the full catalog loaded at
    /// startup (catalog index completeness and version consistency).
    ///
    /// # Errors
    ///
    /// Returns [`WorldError::Snapshot`] when the snapshot's derived catalog
    /// index is out of sync with the loaded catalog.
    pub fn validate_against_catalog(&self, catalog: &Catalog) -> Result<(), WorldError> {
        self.validate_invariants()?;
        if self.catalog_version != catalog.catalog_version {
            return Err(WorldError::Snapshot(format!(
                "snapshot catalog_version `{}` does not match loaded catalog `{}`",
                self.catalog_version, catalog.catalog_version
            )));
        }
        if self.catalog_schema_version != catalog.schema_version {
            return Err(WorldError::Snapshot(format!(
                "snapshot catalog_schema_version {} does not match loaded catalog schema {}",
                self.catalog_schema_version, catalog.schema_version
            )));
        }
        if self.catalog.skus.len() != catalog.skus.len()
            || self.catalog.bases.len() != catalog.base_items.len()
        {
            return Err(WorldError::Snapshot(format!(
                "snapshot catalog index out of sync: snapshot has {}/{} SKUs/bases, loaded catalog has {}/{}",
                self.catalog.skus.len(),
                self.catalog.bases.len(),
                catalog.skus.len(),
                catalog.base_items.len()
            )));
        }
        for sku in &catalog.skus {
            if !self.catalog.skus.contains_key(&sku.id) {
                return Err(WorldError::Snapshot(format!(
                    "snapshot catalog index is missing loaded SKU `{}`",
                    sku.id
                )));
            }
            if !self.market.seeds.contains_key(&sku.id) {
                return Err(WorldError::Snapshot(format!(
                    "snapshot market seeds are missing loaded SKU `{}`",
                    sku.id
                )));
            }
        }
        for base in &catalog.base_items {
            if !self.catalog.bases.contains_key(&base.id) {
                return Err(WorldError::Snapshot(format!(
                    "snapshot catalog index is missing loaded base item `{}`",
                    base.id
                )));
            }
        }
        let mut expected_seeds = crate::market::MarketState::from_catalog(catalog).seeds;
        if !self.market.pricebook_references.is_empty() {
            if self.applied_pricebook.is_none() {
                return Err(WorldError::Snapshot(
                    "snapshot market pricebook references exist without applied pricebook metadata"
                        .to_string(),
                ));
            }
            for (sku, price) in &self.market.pricebook_references {
                if *price <= 0 || *price > domain::pricebook::MAX_PRICE_CENTS {
                    return Err(WorldError::Snapshot(format!(
                        "snapshot pricebook reference for `{sku}` is invalid ({price})"
                    )));
                }
                let Some(seed) = expected_seeds.get_mut(sku) else {
                    return Err(WorldError::Snapshot(format!(
                        "snapshot pricebook reference references unknown SKU `{sku}`"
                    )));
                };
                seed.seed_price_cents = *price;
            }
        }
        self.validate_supply_tier_metadata()?;
        self.validate_auto_buy_against_catalog()?;
        if self.market.seeds.len() != expected_seeds.len() {
            return Err(WorldError::Snapshot(format!(
                "snapshot market seeds out of sync: snapshot has {} seeds, loaded catalog has {} SKUs",
                self.market.seeds.len(),
                expected_seeds.len()
            )));
        }
        if self.market.seeds != expected_seeds {
            return Err(WorldError::Snapshot(
                "snapshot market seeds do not match loaded catalog".to_string(),
            ));
        }
        let expected_catalog = crate::catalog_index::CatalogIndex::from_catalog(catalog);
        if self.catalog.as_ref() != &expected_catalog {
            return Err(WorldError::Snapshot(
                "snapshot catalog index does not match loaded catalog".to_string(),
            ));
        }
        self.validate_stored_game_refs(catalog)?;
        Ok(())
    }

    /// Validates stored game preferences/titles/achievements against the
    /// loaded catalog and attached games artifact where present.
    ///
    /// Denormalized history/feed SKU and case references are intentionally
    /// exempt so artifact drift never makes past readable history invalid;
    /// missing games artifacts skip catalog-reference checks entirely.
    fn validate_stored_game_refs(&self, catalog: &Catalog) -> Result<(), WorldError> {
        let Some(artifact) = self.games_catalog.artifact() else {
            return Ok(());
        };
        let title_ids: BTreeSet<&str> = artifact
            .game_titles
            .iter()
            .map(|title| title.id.as_str())
            .collect();
        let achievement_ids: BTreeSet<&str> = artifact
            .achievements
            .iter()
            .map(|achievement| achievement.id.as_str())
            .collect();
        for (profile_id, profile) in &self.games.profiles {
            for case_id in &profile.preferences.favorite_case_ids {
                if self.games_catalog.case(case_id).is_none() {
                    return Err(WorldError::Snapshot(format!(
                        "profile `{profile_id}` favorite game case `{case_id}` does not exist in attached games artifact"
                    )));
                }
            }
            for sku_id in &profile.preferences.favorite_target_skus {
                let Some(sku) = catalog.skus.iter().find(|sku| sku.id == *sku_id) else {
                    return Err(WorldError::Snapshot(format!(
                        "profile `{profile_id}` favorite game target SKU `{sku_id}` does not exist in loaded catalog"
                    )));
                };
                let base = catalog
                    .base_items
                    .iter()
                    .find(|base| base.id == sku.base_id);
                let vanilla_unique = !sku.stackable
                    && (sku.min_float_micro.is_none() || sku.max_float_micro.is_none());
                let souvenir_only = base.is_some_and(|base| base.souvenir_only)
                    || sku.tags.iter().any(|tag| tag == "souvenir_only");
                let tradable = match base {
                    Some(base) => domain::catalog::is_tradable_classification(
                        &base.item_type,
                        base.kind.as_deref(),
                        &base.category,
                        souvenir_only || base.souvenir_only,
                    ),
                    None => domain::catalog::is_tradable_classification(
                        "",
                        None,
                        &sku.category,
                        souvenir_only,
                    ),
                };
                if !domain::games::ELIGIBLE_GAME_CATEGORIES.contains(&sku.category.as_str())
                    || vanilla_unique
                    || souvenir_only
                    || !tradable
                {
                    return Err(WorldError::Snapshot(format!(
                        "profile `{profile_id}` favorite game target SKU `{sku_id}` is not an eligible game target"
                    )));
                }
            }
            for title_id in profile.titles.keys() {
                if !title_ids.contains(title_id.as_str()) {
                    return Err(WorldError::Snapshot(format!(
                        "profile `{profile_id}` game title `{title_id}` does not exist in attached games artifact"
                    )));
                }
            }
            for achievement_id in profile.achievements.keys() {
                if !achievement_ids.contains(achievement_id.as_str()) {
                    return Err(WorldError::Snapshot(format!(
                        "profile `{profile_id}` game achievement `{achievement_id}` does not exist in attached games artifact"
                    )));
                }
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::{
        OLDEST_SUPPORTED_SCHEMA_VERSION, SNAPSHOT_MIGRATIONS, SnapshotMetadata,
        SnapshotMigrationStep, WORLD_SCHEMA_VERSION, migrate_snapshot, run_migration_steps,
    };
    use crate::error::WorldError;

    fn add_v2_field(object: &mut serde_json::Map<String, Value>) -> Result<(), WorldError> {
        if object.contains_key("legacy_marker") {
            return Err(WorldError::Snapshot("v1_to_v2 applied twice".to_string()));
        }
        object.insert("legacy_marker".to_string(), json!("v1"));
        Ok(())
    }

    fn drop_legacy_marker(object: &mut serde_json::Map<String, Value>) -> Result<(), WorldError> {
        if object.remove("legacy_marker").is_none() {
            return Err(WorldError::Snapshot(
                "v2_to_v3 requires legacy_marker".to_string(),
            ));
        }
        Ok(())
    }

    #[test]
    fn migration_rejects_newer_and_missing_versions() {
        let newer = json!({ "schema_version": WORLD_SCHEMA_VERSION + 1 });
        let err = migrate_snapshot(newer).unwrap_err();
        assert!(matches!(
            err,
            WorldError::Domain(domain::DomainError::UnsupportedSchema { .. })
        ));
        let missing = json!({});
        let err = migrate_snapshot(missing).unwrap_err();
        assert!(err.to_string().contains("schema_version"));
        let current = json!({ "schema_version": WORLD_SCHEMA_VERSION });
        assert!(migrate_snapshot(current).is_ok());
    }

    #[test]
    fn migration_rejects_malformed_versions_and_non_objects() {
        for value in [
            json!([]),
            json!({"schema_version": 0}),
            json!({"schema_version": -1}),
            json!({"schema_version": "1"}),
            json!({"schema_version": 1.5}),
        ] {
            let err = migrate_snapshot(value).unwrap_err();
            assert!(matches!(err, WorldError::Snapshot(_)), "{err:?}");
        }
    }

    #[test]
    fn ordered_migration_steps_run_deterministically() {
        const STEPS: &[SnapshotMigrationStep] = &[
            SnapshotMigrationStep {
                from: 1,
                to: 2,
                name: "v1_to_v2",
                migrate: add_v2_field,
            },
            SnapshotMigrationStep {
                from: 2,
                to: 3,
                name: "v2_to_v3",
                migrate: drop_legacy_marker,
            },
        ];
        let input = json!({"schema_version": 1, "revision": 7});
        let first = run_migration_steps(input.clone(), 3, STEPS).expect("migrates");
        let second = run_migration_steps(input, 3, STEPS).expect("migrates again");
        assert_eq!(first, second);
        assert_eq!(first, json!({"schema_version": 3, "revision": 7}));
        let rerun =
            run_migration_steps(first.clone(), 3, STEPS).expect("already-migrated is a no-op");
        assert_eq!(rerun, first);
        assert_eq!(WORLD_SCHEMA_VERSION, 2);
        assert_eq!(OLDEST_SUPPORTED_SCHEMA_VERSION, 1);
        assert_eq!(SNAPSHOT_MIGRATIONS.len(), 1);
        assert_eq!(SNAPSHOT_MIGRATIONS[0].from, 1);
        assert_eq!(SNAPSHOT_MIGRATIONS[0].to, 2);
        assert_eq!(SNAPSHOT_MIGRATIONS[0].name, "v1_to_v2");
    }

    #[test]
    fn v1_to_v2_migration_drops_legacy_derived_maps_deterministically() {
        let input = json!({
            "schema_version": 1,
            "revision": 7,
            "catalog": {"skus": {"k": {}}, "bases": {}},
            "market": {"seeds": {"k": {"seed_price_cents": 1}}, "orders": {}},
            "unrelated": true
        });
        let first = migrate_snapshot(input.clone()).expect("migrates");
        let second = migrate_snapshot(input).expect("migrates deterministically");
        assert_eq!(first, second);
        assert_eq!(
            first,
            json!({
                "schema_version": 2,
                "revision": 7,
                "market": {"orders": {}},
                "unrelated": true
            })
        );
        let rerun = migrate_snapshot(first.clone()).expect("already migrated is no-op");
        assert_eq!(rerun, first);
    }

    #[test]
    fn migration_reports_missing_or_invalid_step_paths() {
        let gap = migrate_snapshot(json!({"schema_version": 0})).unwrap_err();
        assert!(matches!(gap, WorldError::Snapshot(_)));
        let err = run_migration_steps(
            json!({"schema_version": 1}),
            3,
            &[SnapshotMigrationStep {
                from: 1,
                to: 3,
                name: "skips_v2",
                migrate: add_v2_field,
            }],
        )
        .unwrap_err();
        assert!(err.to_string().contains("invalid migration step"));
        let err = run_migration_steps(
            json!({"schema_version": 1}),
            3,
            &[SnapshotMigrationStep {
                from: 1,
                to: 2,
                name: "v1_to_v2",
                migrate: add_v2_field,
            }],
        )
        .unwrap_err();
        assert!(
            err.to_string()
                .contains("no migration path from schema version 2 to 3"),
            "{err}"
        );
        let err = run_migration_steps(json!({"schema_version": 1}), 3, &[]).unwrap_err();
        assert!(err.to_string().contains("no migration path"));
    }

    #[test]
    fn migration_preserves_metadata_and_roundtrips_current() {
        let current = json!({
            "schema_version": WORLD_SCHEMA_VERSION,
            "revision": 1,
            "snapshot_meta": SnapshotMetadata {
                catalog_version: "1.0.0".to_string(),
                ..SnapshotMetadata::default()
            }
        });
        assert_eq!(migrate_snapshot(current.clone()).expect("current"), current);
    }
}
