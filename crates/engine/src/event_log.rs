//! Bounded structured command/event log with deterministic checkpoint replay
//! (Task T51).
//!
//! The log stores a bounded, versioned tail of committed commands. Each entry
//! carries structured debug metadata (tick, command, optional agent/account/
//! venue, integer-cent amount, sanitized reference map, account deltas) and
//! the deterministic top-level [`WorldDelta`] patch that transitions the
//! previous revision to the entry revision. A checkpoint snapshot value plus
//! the retained entry chain replays to the exact same world state and
//! fingerprint (`World::state_fingerprint`).
//!
//! Privacy/secrets: command names, ids and references are sanitized before
//! insertion; sensitive reference keys (tokens, cookies, sessions, secrets,
//! passwords, keys) are replaced with `<redacted>` and never stored. The log
//! never stores request bodies or operator/session credentials. Entries and
//! serialized bytes are bounded by count and byte caps; when a cap is exceeded
//! the oldest entries are pruned deterministically and the checkpoint is
//! advanced by applying their deltas.

use std::collections::BTreeMap;

use domain::Wallet;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::error::WorldError;
use crate::ledger::LedgerKind;
use crate::world::{World, WorldDelta};

/// Current event log envelope format version.
pub const EVENT_LOG_FORMAT_VERSION: u16 = 1;
/// Default retained entry cap.
pub const DEFAULT_EVENT_LOG_MAX_ENTRIES: usize = 512;
/// Hard retained entry cap accepted by this build.
pub const MAX_EVENT_LOG_ENTRIES: usize = 4_096;
/// Default retained serialized entry-byte cap (checkpoint excluded).
pub const DEFAULT_EVENT_LOG_MAX_BYTES: usize = 24 * 1024 * 1024;
/// Hard retained entry-byte cap accepted by this build.
pub const MAX_EVENT_LOG_BYTES: usize = 64 * 1024 * 1024;
/// Hard cap for a serialized event log payload read from bytes.
pub const MAX_EVENT_LOG_ENCODED_BYTES: usize = 256 * 1024 * 1024;
/// Maximum characters stored in a command name.
pub const MAX_EVENT_LOG_COMMAND_CHARS: usize = 96;
/// Maximum sanitized reference fields stored per entry.
pub const MAX_EVENT_LOG_REF_FIELDS: usize = 16;
/// Maximum characters stored in a sanitized reference value.
pub const MAX_EVENT_LOG_REF_CHARS: usize = 160;
/// Maximum account-delta rows stored per entry.
pub const MAX_EVENT_LOG_ACCOUNT_DELTAS: usize = 32;
/// Maximum characters stored in identifiers/reference keys.
pub const MAX_EVENT_LOG_ID_CHARS: usize = 120;

const FNV_OFFSET: u64 = 0xCBF2_9CE4_8422_2325;
const FNV_PRIME: u64 = 0x0000_0100_0000_01B3;
const REDACTED: &str = "<redacted>";

/// One account cash movement attached to a logged command.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AccountDelta {
    /// Profile/account id the ledger entry belongs to.
    pub profile_id: String,
    /// Wallet the cash moved from/to.
    pub wallet: Wallet,
    /// Ledger movement kind.
    pub kind: LedgerKind,
    /// Signed integer-cent amount.
    pub amount_cents: i64,
    /// Wallet balance after the movement in integer cents.
    pub balance_after_cents: i64,
}

impl AccountDelta {
    /// Builds a sanitized account delta row from a ledger entry.
    #[must_use]
    pub fn new(
        profile_id: &str,
        wallet: Wallet,
        kind: LedgerKind,
        amount_cents: i64,
        balance_after_cents: i64,
    ) -> Self {
        Self {
            profile_id: sanitize_identifier(profile_id),
            wallet,
            kind,
            amount_cents,
            balance_after_cents,
        }
    }
}

/// Structured metadata for one logged command. Values are sanitized on record.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct CommandLogMeta {
    /// Command name (for example `profile.create`, `market.order.place`).
    pub command: String,
    /// Optional autonomous agent/firm id.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent_id: Option<String>,
    /// Optional account/profile id.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub account_id: Option<String>,
    /// Optional venue key (`market`, `vault`, `quiet`, …).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub venue: Option<String>,
    /// Optional signed integer-cent amount for the command.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub amount_cents: Option<i64>,
    /// Bounded sanitized references (ids, SKUs, kinds; never secrets).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub refs: BTreeMap<String, String>,
    /// Account cash deltas captured from the command's ledger entries.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub account_deltas: Vec<AccountDelta>,
}

impl CommandLogMeta {
    /// Creates command metadata with a command name and no extra fields.
    #[must_use]
    pub fn new(command: impl Into<String>) -> Self {
        Self {
            command: command.into(),
            ..Self::default()
        }
    }

    /// Adds a reference key/value pair (sanitized later).
    #[must_use]
    pub fn with_ref(mut self, key: impl Into<String>, value: impl Into<String>) -> Self {
        self.refs.insert(key.into(), value.into());
        self
    }

    /// Sets the venue key.
    #[must_use]
    pub fn with_venue(mut self, venue: impl Into<String>) -> Self {
        self.venue = Some(venue.into());
        self
    }

    /// Sets the account id.
    #[must_use]
    pub fn with_account(mut self, account_id: impl Into<String>) -> Self {
        self.account_id = Some(account_id.into());
        self
    }

    /// Sets the agent id.
    #[must_use]
    pub fn with_agent(mut self, agent_id: impl Into<String>) -> Self {
        self.agent_id = Some(agent_id.into());
        self
    }

    /// Sets the signed integer-cent amount.
    #[must_use]
    pub const fn with_amount_cents(mut self, amount_cents: i64) -> Self {
        self.amount_cents = Some(amount_cents);
        self
    }

    /// Appends one account delta row.
    #[must_use]
    pub fn with_account_delta(mut self, delta: AccountDelta) -> Self {
        self.account_deltas.push(delta);
        self
    }

    /// Returns a sanitized, bounded copy of the metadata.
    #[must_use]
    pub fn sanitized(&self) -> Self {
        let refs = sanitize_refs(&self.refs);
        let account_deltas = self
            .account_deltas
            .iter()
            .take(MAX_EVENT_LOG_ACCOUNT_DELTAS)
            .map(|delta| AccountDelta {
                profile_id: sanitize_identifier(&delta.profile_id),
                ..delta.clone()
            })
            .collect::<Vec<_>>();
        let amount_cents = self.amount_cents.or_else(|| {
            if account_deltas.is_empty() {
                None
            } else {
                Some(
                    account_deltas
                        .iter()
                        .map(|delta| delta.amount_cents)
                        .fold(0i64, i64::saturating_add),
                )
            }
        });
        Self {
            command: sanitize_command(&self.command),
            agent_id: self.agent_id.as_deref().map(sanitize_optional_id),
            account_id: self.account_id.as_deref().map(sanitize_optional_id),
            venue: self.venue.as_deref().map(sanitize_venue),
            amount_cents,
            refs,
            account_deltas,
        }
    }
}

/// One bounded structured command/event log entry.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CommandLogEntry {
    /// Monotonic entry sequence (strictly increasing across retained entries).
    pub seq: u64,
    /// World revision after applying this entry.
    pub revision: u64,
    /// Ticks processed counter after applying this entry.
    pub tick: u64,
    /// Virtual world time after applying this entry.
    pub world_time_ms: i64,
    /// Sanitized command name.
    pub command: String,
    /// Optional agent/firm id.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent_id: Option<String>,
    /// Optional account/profile id.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub account_id: Option<String>,
    /// Optional venue key.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub venue: Option<String>,
    /// Optional signed integer-cent amount.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub amount_cents: Option<i64>,
    /// Sanitized reference map.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub refs: BTreeMap<String, String>,
    /// Account cash deltas recorded for this command.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub account_deltas: Vec<AccountDelta>,
    /// Deterministic entry fingerprint (including the delta patch).
    pub fingerprint: u64,
    /// Deterministic world patch from the previous revision to `revision`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub delta: Option<WorldDelta>,
}

impl CommandLogEntry {
    /// Returns the sanitized structured metadata view without the world patch.
    #[must_use]
    pub fn metadata(&self) -> CommandLogMeta {
        CommandLogMeta {
            command: self.command.clone(),
            agent_id: self.agent_id.clone(),
            account_id: self.account_id.clone(),
            venue: self.venue.clone(),
            amount_cents: self.amount_cents,
            refs: self.refs.clone(),
            account_deltas: self.account_deltas.clone(),
        }
    }
}

/// Outcome of recording one command log entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RecordOutcome {
    /// Entry appended without pruning.
    Recorded,
    /// Entry appended and oldest entries pruned deterministically.
    Pruned {
        /// Number of oldest entries dropped.
        dropped: usize,
    },
    /// Patch exceeded the byte cap; the checkpoint was rebased to the
    /// post-command world and the entry was not retained.
    RebasedOversize,
}

/// Result of replaying a checkpoint plus retained log entries.
#[derive(Debug, Clone)]
pub struct ReplayOutcome {
    /// Reconstructed world.
    pub world: World,
    /// Deterministic state fingerprint of `world`.
    pub state_fingerprint: u64,
    /// Final revision reconstructed.
    pub revision: u64,
    /// Final ticks-processed counter reconstructed.
    pub tick: u64,
    /// Number of retained log entries applied.
    pub entries_replayed: usize,
}

/// Structured event log/replay error. Every variant carries a stable code.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum EventLogError {
    /// Unsupported log envelope format version.
    #[error("unsupported event log format version {found}")]
    UnsupportedFormatVersion {
        /// Found format version.
        found: u16,
    },
    /// Invalid entry/byte caps.
    #[error("invalid event log caps: {message}")]
    InvalidCaps {
        /// Validation detail.
        message: String,
    },
    /// Checkpoint snapshot is corrupt or inconsistent.
    #[error("corrupt event log checkpoint: {message}")]
    CorruptCheckpoint {
        /// Validation detail.
        message: String,
    },
    /// Log payload/chain is corrupt or cannot be replayed.
    #[error("corrupt event log: {message}")]
    CorruptLog {
        /// Validation detail.
        message: String,
    },
    /// Entry sequence is not strictly monotonic.
    #[error("event log sequence is not monotonic: previous {previous}, current {current}")]
    NonMonotonicSeq {
        /// Previous entry sequence.
        previous: u64,
        /// Current entry sequence.
        current: u64,
    },
    /// Entry revision is not strictly monotonic.
    #[error("event log revision is not monotonic: previous {previous}, current {current}")]
    NonMonotonicRevision {
        /// Previous revision.
        previous: u64,
        /// Current revision.
        current: u64,
    },
    /// Entry tick is not monotonic relative to the checkpoint/previous entry.
    #[error("event log tick is not monotonic: previous {previous}, current {current}")]
    NonMonotonicTick {
        /// Previous tick/checkpoint tick.
        previous: u64,
        /// Current entry tick.
        current: u64,
    },
    /// Entry world time is not monotonic relative to the checkpoint/previous entry.
    #[error("event log world_time_ms is not monotonic: previous {previous}, current {current}")]
    NonMonotonicWorldTime {
        /// Previous world time/checkpoint world time.
        previous: i64,
        /// Current entry world time.
        current: i64,
    },
    /// Stored retained-entry byte total disagrees with recomputed bytes.
    #[error("event log total_bytes mismatch: stored {stored}, recomputed {recomputed}")]
    ByteTotalMismatch {
        /// Stored `total_bytes`.
        stored: usize,
        /// Recomputed serialized entry bytes.
        recomputed: usize,
    },
    /// Entry delta does not chain onto the previous revision.
    #[error("event log chain gap: expected base revision {expected}, got {actual}")]
    ChainGap {
        /// Expected base revision.
        expected: u64,
        /// Actual base revision.
        actual: u64,
    },
    /// Entry is missing its replay delta.
    #[error("event log entry {seq} is missing its replay delta")]
    MissingDelta {
        /// Entry sequence.
        seq: u64,
    },
    /// Entry fingerprint disagrees with the entry contents.
    #[error("event log entry {seq} fingerprint mismatch: expected {expected}, actual {actual}")]
    EntryFingerprintMismatch {
        /// Entry sequence.
        seq: u64,
        /// Stored fingerprint.
        expected: u64,
        /// Recomputed fingerprint.
        actual: u64,
    },
    /// Checkpoint fingerprint disagrees with the checkpoint value.
    #[error("event log checkpoint fingerprint mismatch: expected {expected}, actual {actual}")]
    CheckpointFingerprintMismatch {
        /// Stored fingerprint.
        expected: u64,
        /// Recomputed fingerprint.
        actual: u64,
    },
    /// Serialized log or entry payload exceeds a configured cap.
    #[error("event log payload too large: {bytes} bytes exceeds {maximum}")]
    TooLarge {
        /// Observed byte size.
        bytes: u64,
        /// Maximum allowed byte size.
        maximum: usize,
    },
    /// JSON (de)serialization failed.
    #[error("event log serialization failed: {0}")]
    Serialization(String),
    /// Requested revision is not reconstructable from the retained log.
    #[error("event log revision {revision} is unavailable")]
    RevisionUnavailable {
        /// Requested revision.
        revision: u64,
    },
    /// Requested tick is not reconstructable from the retained log.
    #[error("event log tick {tick} is unavailable")]
    TickUnavailable {
        /// Requested tick.
        tick: u64,
    },
    /// Underlying world operation failed.
    #[error("event log world error: {0}")]
    World(String),
}

impl EventLogError {
    /// Stable machine-readable error code.
    #[must_use]
    pub const fn code(&self) -> &'static str {
        match self {
            Self::TooLarge { .. } => "event_log_too_large",
            Self::RevisionUnavailable { .. } => "trace_revision_unavailable",
            Self::TickUnavailable { .. } => "trace_tick_unavailable",
            Self::UnsupportedFormatVersion { .. }
            | Self::InvalidCaps { .. }
            | Self::CorruptCheckpoint { .. }
            | Self::CorruptLog { .. }
            | Self::NonMonotonicSeq { .. }
            | Self::NonMonotonicRevision { .. }
            | Self::NonMonotonicTick { .. }
            | Self::NonMonotonicWorldTime { .. }
            | Self::ByteTotalMismatch { .. }
            | Self::ChainGap { .. }
            | Self::MissingDelta { .. }
            | Self::EntryFingerprintMismatch { .. }
            | Self::CheckpointFingerprintMismatch { .. }
            | Self::Serialization(_)
            | Self::World(_) => "invalid_event_log",
        }
    }
}

/// Incremental structured projection over the retained log entries.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct EventLogProjection {
    /// Retained entry count.
    pub entry_count: usize,
    /// Count per command key.
    pub by_command: BTreeMap<String, u64>,
    /// Count per venue key.
    pub by_venue: BTreeMap<String, u64>,
    /// Sum of entry amounts in integer cents.
    pub total_amount_cents: i64,
    /// Sum of account delta rows.
    pub account_delta_count: u64,
    /// Sum of account delta amounts in integer cents.
    pub account_delta_total_cents: i64,
    /// Newest retained entry sequence (0 when empty).
    pub last_seq: u64,
    /// Newest retained entry revision (0 when empty).
    pub last_revision: u64,
    /// Oldest retained entry revision, when any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub first_revision: Option<u64>,
}

impl EventLogProjection {
    /// Builds the projection from a bounded entry slice (used for tests and
    /// after decoding a serialized log).
    #[must_use]
    pub fn from_entries(entries: &[CommandLogEntry]) -> Self {
        let mut projection = Self::default();
        for entry in entries {
            projection.add_entry(entry);
        }
        projection
    }

    fn add_entry(&mut self, entry: &CommandLogEntry) {
        self.entry_count = self.entry_count.saturating_add(1);
        let next_command = self
            .by_command
            .get(&entry.command)
            .copied()
            .unwrap_or(0)
            .saturating_add(1);
        self.by_command.insert(entry.command.clone(), next_command);
        if let Some(venue) = &entry.venue {
            let next = self
                .by_venue
                .get(venue)
                .copied()
                .unwrap_or(0)
                .saturating_add(1);
            self.by_venue.insert(venue.clone(), next);
        }
        self.total_amount_cents = self
            .total_amount_cents
            .saturating_add(entry.amount_cents.unwrap_or(0));
        self.account_delta_count = self
            .account_delta_count
            .saturating_add(u64::try_from(entry.account_deltas.len()).unwrap_or(u64::MAX));
        for delta in &entry.account_deltas {
            self.account_delta_total_cents = self
                .account_delta_total_cents
                .saturating_add(delta.amount_cents);
        }
        if self.first_revision.is_none() {
            self.first_revision = Some(entry.revision);
        }
        self.last_seq = entry.seq;
        self.last_revision = entry.revision;
    }

    fn remove_entry(&mut self, entry: &CommandLogEntry) {
        self.entry_count = self.entry_count.saturating_sub(1);
        if let Some(count) = self.by_command.get_mut(&entry.command) {
            *count = count.saturating_sub(1);
            if *count == 0 {
                self.by_command.remove(&entry.command);
            }
        }
        if let Some(venue) = &entry.venue
            && let Some(count) = self.by_venue.get_mut(venue)
        {
            *count = count.saturating_sub(1);
            if *count == 0 {
                self.by_venue.remove(venue);
            }
        }
        self.total_amount_cents = self
            .total_amount_cents
            .saturating_sub(entry.amount_cents.unwrap_or(0));
        self.account_delta_count = self
            .account_delta_count
            .saturating_sub(u64::try_from(entry.account_deltas.len()).unwrap_or(u64::MAX));
        for delta in &entry.account_deltas {
            self.account_delta_total_cents = self
                .account_delta_total_cents
                .saturating_sub(delta.amount_cents);
        }
        if self.entry_count == 0 {
            self.last_seq = 0;
            self.last_revision = 0;
            self.first_revision = None;
        }
    }

    fn fix_first_revision(&mut self, entries: &[CommandLogEntry]) {
        self.first_revision = entries.first().map(|entry| entry.revision);
        if let Some(last) = entries.last() {
            self.last_seq = last.seq;
            self.last_revision = last.revision;
        }
    }
}

/// Bounded command/event log with an embedded checkpoint snapshot value.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ReplayLog {
    /// Envelope format version (`EVENT_LOG_FORMAT_VERSION`).
    pub format_version: u16,
    /// Revision of the embedded checkpoint snapshot.
    pub checkpoint_revision: u64,
    /// Snapshot schema version of the embedded checkpoint.
    pub checkpoint_schema_version: u32,
    /// Deterministic state fingerprint of the checkpoint snapshot.
    pub checkpoint_fingerprint: u64,
    /// Ticks processed at the checkpoint.
    pub checkpoint_tick: u64,
    /// Embedded checkpoint snapshot JSON value.
    pub checkpoint_value: Value,
    /// Next sequence number assigned to a future entry.
    pub next_seq: u64,
    /// Revision of the newest retained entry (or checkpoint when empty).
    pub head_revision: u64,
    /// Maximum retained entries.
    pub max_entries: usize,
    /// Maximum retained serialized entry bytes (checkpoint excluded).
    pub max_bytes: usize,
    /// Retained entries oldest-first.
    pub entries: Vec<CommandLogEntry>,
    /// Serialized byte size of retained entries.
    pub total_bytes: usize,
    /// Deterministic count of entries pruned by retention caps.
    #[serde(default)]
    pub pruned_entries: u64,
    /// Deterministic count of oversized patches rebased instead of retained.
    #[serde(default)]
    pub dropped_large_entries: u64,
    /// Incrementally maintained structured projection (rebuilt on decode).
    #[serde(skip)]
    pub projection: EventLogProjection,
}

impl ReplayLog {
    /// Creates a log anchored at `world` with the default caps.
    ///
    /// # Errors
    ///
    /// Returns a structured error when the world snapshot cannot be encoded.
    pub fn new(world: &World) -> Result<Self, EventLogError> {
        Self::with_caps(
            world,
            DEFAULT_EVENT_LOG_MAX_ENTRIES,
            DEFAULT_EVENT_LOG_MAX_BYTES,
        )
    }

    /// Creates a log anchored at `world` with explicit bounded caps.
    ///
    /// # Errors
    ///
    /// Returns a structured error for invalid caps or a snapshot failure.
    pub fn with_caps(
        world: &World,
        max_entries: usize,
        max_bytes: usize,
    ) -> Result<Self, EventLogError> {
        if max_entries == 0 || max_entries > MAX_EVENT_LOG_ENTRIES {
            return Err(EventLogError::InvalidCaps {
                message: format!("max_entries must be within 1..={MAX_EVENT_LOG_ENTRIES}"),
            });
        }
        if max_bytes == 0 || max_bytes > MAX_EVENT_LOG_BYTES {
            return Err(EventLogError::InvalidCaps {
                message: format!("max_bytes must be within 1..={MAX_EVENT_LOG_BYTES}"),
            });
        }
        let checkpoint_value = world.to_snapshot_value().map_err(world_error)?;
        let checkpoint_fingerprint = value_fingerprint(&checkpoint_value)?;
        Ok(Self {
            format_version: EVENT_LOG_FORMAT_VERSION,
            checkpoint_revision: world.revision,
            checkpoint_schema_version: world.schema_version,
            checkpoint_fingerprint,
            checkpoint_tick: world.ticks_processed,
            checkpoint_value,
            next_seq: 1,
            head_revision: world.revision,
            max_entries,
            max_bytes,
            entries: Vec::new(),
            total_bytes: 0,
            pruned_entries: 0,
            dropped_large_entries: 0,
            projection: EventLogProjection::default(),
        })
    }

    /// Number of retained entries.
    #[must_use]
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Whether no entries are retained.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Newest retained revision (or checkpoint revision when empty).
    #[must_use]
    pub const fn head_revision(&self) -> u64 {
        self.head_revision
    }

    /// Retained entries oldest-first.
    #[must_use]
    pub fn entries(&self) -> &[CommandLogEntry] {
        &self.entries
    }

    /// Current incremental structured projection.
    #[must_use]
    pub const fn projection(&self) -> &EventLogProjection {
        &self.projection
    }

    /// Rebases the checkpoint to `world`, clearing retained entries while
    /// keeping caps and monotonic sequence allocation.
    ///
    /// # Errors
    ///
    /// Returns a structured error when the world snapshot cannot be encoded.
    pub fn rebase_to_world(&mut self, world: &World) -> Result<(), EventLogError> {
        let value = world.to_snapshot_value().map_err(world_error)?;
        let fingerprint = value_fingerprint(&value)?;
        self.checkpoint_value = value;
        self.checkpoint_revision = world.revision;
        self.checkpoint_schema_version = world.schema_version;
        self.checkpoint_fingerprint = fingerprint;
        self.checkpoint_tick = world.ticks_processed;
        self.head_revision = world.revision;
        self.entries.clear();
        self.total_bytes = 0;
        self.projection = EventLogProjection::default();
        Ok(())
    }

    /// Records one committed command transition. The entry is appended with
    /// its deterministic delta patch; if the patch itself exceeds
    /// `max_bytes`, the checkpoint is rebased to `after_world` and the
    /// oversized transition is not retained (bounded storage invariant).
    ///
    /// # Errors
    ///
    /// Returns a structured error for non-monotonic revisions/sequence, a
    /// chain gap, serialization failure or snapshot failure while rebasing.
    pub fn record_command(
        &mut self,
        meta: &CommandLogMeta,
        delta: &WorldDelta,
        after_world: &World,
    ) -> Result<RecordOutcome, EventLogError> {
        if self.format_version != EVENT_LOG_FORMAT_VERSION {
            return Err(EventLogError::UnsupportedFormatVersion {
                found: self.format_version,
            });
        }
        if delta.base_revision != self.head_revision {
            return Err(EventLogError::ChainGap {
                expected: self.head_revision,
                actual: delta.base_revision,
            });
        }
        if delta.revision <= delta.base_revision {
            return Err(EventLogError::NonMonotonicRevision {
                previous: delta.base_revision,
                current: delta.revision,
            });
        }
        if delta.revision != after_world.revision {
            return Err(EventLogError::ChainGap {
                expected: delta.revision,
                actual: after_world.revision,
            });
        }
        let sanitized = meta.sanitized();
        let seq = self.next_seq;
        let mut entry = CommandLogEntry {
            seq,
            revision: delta.revision,
            tick: after_world.ticks_processed,
            world_time_ms: after_world.world_time_ms,
            command: sanitized.command,
            agent_id: sanitized.agent_id,
            account_id: sanitized.account_id,
            venue: sanitized.venue,
            amount_cents: sanitized.amount_cents,
            refs: sanitized.refs,
            account_deltas: sanitized.account_deltas,
            fingerprint: 0,
            delta: Some(delta.clone()),
        };
        entry.fingerprint = entry_fingerprint(&entry)?;
        let entry_bytes = serde_json::to_vec(&entry)
            .map_err(|err| EventLogError::Serialization(err.to_string()))?
            .len();
        if entry_bytes > self.max_bytes {
            self.rebase_to_world(after_world)?;
            self.dropped_large_entries = self.dropped_large_entries.saturating_add(1);
            return Ok(RecordOutcome::RebasedOversize);
        }
        self.next_seq = self.next_seq.saturating_add(1);
        self.total_bytes = self.total_bytes.saturating_add(entry_bytes);
        self.projection.add_entry(&entry);
        self.head_revision = entry.revision;
        self.entries.push(entry);
        let dropped = self.prune_to_caps()?;
        if dropped > 0 {
            self.pruned_entries = self
                .pruned_entries
                .saturating_add(u64::try_from(dropped).unwrap_or(u64::MAX));
            Ok(RecordOutcome::Pruned { dropped })
        } else {
            Ok(RecordOutcome::Recorded)
        }
    }

    fn prune_to_caps(&mut self) -> Result<usize, EventLogError> {
        if self.entries.len() <= self.max_entries && self.total_bytes <= self.max_bytes {
            return Ok(0);
        }
        let target_len = if self.entries.len() > self.max_entries {
            self.max_entries
                .saturating_mul(3)
                .div_ceil(4)
                .clamp(1, self.max_entries)
        } else {
            self.entries.len().saturating_sub(1).max(1)
        };
        let mut dropped = 0usize;
        while (self.entries.len() > self.max_entries || self.total_bytes > self.max_bytes)
            && self.entries.len() > 1
            && (self.entries.len() > target_len || self.total_bytes > self.max_bytes)
        {
            let entry = self.entries.remove(0);
            let bytes = serde_json::to_vec(&entry)
                .map_err(|err| EventLogError::Serialization(err.to_string()))?
                .len();
            self.total_bytes = self.total_bytes.saturating_sub(bytes);
            let delta = entry
                .delta
                .as_ref()
                .ok_or(EventLogError::MissingDelta { seq: entry.seq })?;
            if delta.base_revision != self.checkpoint_revision {
                return Err(EventLogError::ChainGap {
                    expected: self.checkpoint_revision,
                    actual: delta.base_revision,
                });
            }
            World::apply_delta_value(&mut self.checkpoint_value, delta).map_err(|err| {
                EventLogError::CorruptLog {
                    message: err.to_string(),
                }
            })?;
            self.checkpoint_revision = delta.revision;
            self.checkpoint_tick = entry.tick;
            self.projection.remove_entry(&entry);
            dropped = dropped.saturating_add(1);
        }
        if dropped > 0 {
            self.checkpoint_fingerprint = value_fingerprint(&self.checkpoint_value)?;
            self.projection.fix_first_revision(&self.entries);
        }
        Ok(dropped)
    }

    /// Validates caps, checkpoint revision/fingerprint, entry monotonicity,
    /// delta chain and entry fingerprints without decoding the final world.
    ///
    /// # Errors
    ///
    /// Returns a structured error for any corrupt/non-monotonic logic.
    #[allow(clippy::too_many_lines)]
    pub fn validate_structure(&self) -> Result<(), EventLogError> {
        if self.format_version != EVENT_LOG_FORMAT_VERSION {
            return Err(EventLogError::UnsupportedFormatVersion {
                found: self.format_version,
            });
        }
        if self.max_entries == 0 || self.max_entries > MAX_EVENT_LOG_ENTRIES {
            return Err(EventLogError::InvalidCaps {
                message: format!("max_entries must be within 1..={MAX_EVENT_LOG_ENTRIES}"),
            });
        }
        if self.max_bytes == 0 || self.max_bytes > MAX_EVENT_LOG_BYTES {
            return Err(EventLogError::InvalidCaps {
                message: format!("max_bytes must be within 1..={MAX_EVENT_LOG_BYTES}"),
            });
        }
        if self.entries.len() > self.max_entries {
            return Err(EventLogError::TooLarge {
                bytes: u64::try_from(self.entries.len()).unwrap_or(u64::MAX),
                maximum: self.max_entries,
            });
        }
        if self.checkpoint_revision == 0 || self.checkpoint_schema_version == 0 {
            return Err(EventLogError::CorruptCheckpoint {
                message: "checkpoint revision and schema version must be positive".to_string(),
            });
        }
        let Some(object) = self.checkpoint_value.as_object() else {
            return Err(EventLogError::CorruptCheckpoint {
                message: "checkpoint snapshot is not a JSON object".to_string(),
            });
        };
        if object.get("revision").and_then(Value::as_u64) != Some(self.checkpoint_revision) {
            return Err(EventLogError::CorruptCheckpoint {
                message: "checkpoint revision disagrees with embedded snapshot".to_string(),
            });
        }
        if object.get("schema_version").and_then(Value::as_u64)
            != Some(u64::from(self.checkpoint_schema_version))
        {
            return Err(EventLogError::CorruptCheckpoint {
                message: "checkpoint schema_version disagrees with embedded snapshot".to_string(),
            });
        }
        let embedded_tick = object
            .get("ticks_processed")
            .and_then(Value::as_u64)
            .ok_or_else(|| EventLogError::CorruptCheckpoint {
                message: "checkpoint snapshot is missing integer ticks_processed".to_string(),
            })?;
        if embedded_tick != self.checkpoint_tick {
            return Err(EventLogError::CorruptCheckpoint {
                message: format!(
                    "checkpoint tick {} disagrees with embedded snapshot ticks_processed {embedded_tick}",
                    self.checkpoint_tick
                ),
            });
        }
        let embedded_world_time = object
            .get("world_time_ms")
            .and_then(Value::as_i64)
            .ok_or_else(|| EventLogError::CorruptCheckpoint {
                message: "checkpoint snapshot is missing integer world_time_ms".to_string(),
            })?;
        let actual_checkpoint = value_fingerprint(&self.checkpoint_value)?;
        if actual_checkpoint != self.checkpoint_fingerprint {
            return Err(EventLogError::CheckpointFingerprintMismatch {
                expected: self.checkpoint_fingerprint,
                actual: actual_checkpoint,
            });
        }
        let checkpoint_world =
            World::from_snapshot_value(self.checkpoint_value.clone()).map_err(|err| {
                EventLogError::CorruptCheckpoint {
                    message: format!("checkpoint hydration failed: {err}"),
                }
            })?;
        if checkpoint_world.revision != self.checkpoint_revision
            || checkpoint_world.schema_version != self.checkpoint_schema_version
            || checkpoint_world.ticks_processed != self.checkpoint_tick
            || checkpoint_world.world_time_ms != embedded_world_time
        {
            return Err(EventLogError::CorruptCheckpoint {
                message: "hydrated checkpoint metadata disagrees with log header".to_string(),
            });
        }
        let hydrated_checkpoint_fingerprint = world_fingerprint(&checkpoint_world)?;
        if hydrated_checkpoint_fingerprint != self.checkpoint_fingerprint {
            return Err(EventLogError::CheckpointFingerprintMismatch {
                expected: self.checkpoint_fingerprint,
                actual: hydrated_checkpoint_fingerprint,
            });
        }
        let mut previous_seq = 0u64;
        let mut expected_base = self.checkpoint_revision;
        let mut previous_tick = self.checkpoint_tick;
        let mut previous_world_time = embedded_world_time;
        for entry in &self.entries {
            if entry.seq == 0 || (previous_seq != 0 && entry.seq <= previous_seq) {
                return Err(EventLogError::NonMonotonicSeq {
                    previous: previous_seq,
                    current: entry.seq,
                });
            }
            previous_seq = entry.seq;
            if entry.revision <= expected_base {
                return Err(EventLogError::NonMonotonicRevision {
                    previous: expected_base,
                    current: entry.revision,
                });
            }
            if entry.tick < previous_tick {
                return Err(EventLogError::NonMonotonicTick {
                    previous: previous_tick,
                    current: entry.tick,
                });
            }
            previous_tick = entry.tick;
            if entry.world_time_ms < previous_world_time {
                return Err(EventLogError::NonMonotonicWorldTime {
                    previous: previous_world_time,
                    current: entry.world_time_ms,
                });
            }
            previous_world_time = entry.world_time_ms;
            let delta = entry
                .delta
                .as_ref()
                .ok_or(EventLogError::MissingDelta { seq: entry.seq })?;
            if delta.base_revision != expected_base || delta.revision != entry.revision {
                return Err(EventLogError::ChainGap {
                    expected: expected_base,
                    actual: delta.base_revision,
                });
            }
            expected_base = entry.revision;
        }
        let mut total_bytes = 0usize;
        for entry in &self.entries {
            let actual_fingerprint = entry_fingerprint(entry)?;
            if actual_fingerprint != entry.fingerprint {
                return Err(EventLogError::EntryFingerprintMismatch {
                    seq: entry.seq,
                    expected: entry.fingerprint,
                    actual: actual_fingerprint,
                });
            }
            let bytes = serde_json::to_vec(entry)
                .map_err(|err| EventLogError::Serialization(err.to_string()))?
                .len();
            total_bytes = total_bytes.saturating_add(bytes);
            if total_bytes > self.max_bytes {
                return Err(EventLogError::TooLarge {
                    bytes: u64::try_from(total_bytes).unwrap_or(u64::MAX),
                    maximum: self.max_bytes,
                });
            }
        }
        if total_bytes != self.total_bytes {
            return Err(EventLogError::ByteTotalMismatch {
                stored: self.total_bytes,
                recomputed: total_bytes,
            });
        }
        if expected_base != self.head_revision {
            return Err(EventLogError::ChainGap {
                expected: expected_base,
                actual: self.head_revision,
            });
        }
        if let Some(last) = self.entries.last()
            && self.next_seq <= last.seq
        {
            return Err(EventLogError::NonMonotonicSeq {
                previous: last.seq,
                current: self.next_seq,
            });
        }
        Ok(())
    }

    /// Replays the checkpoint plus all retained entries into the final world.
    ///
    /// # Errors
    ///
    /// Returns a structured error when the log is invalid, corrupt or the
    /// replay world fails hydration/invariants.
    pub fn replay(&self) -> Result<ReplayOutcome, EventLogError> {
        self.replay_until(self.entries.len())
    }

    /// Replays up to and including retained entries whose revision is `<=
    /// target_revision`. The checkpoint revision itself is always available.
    ///
    /// # Errors
    ///
    /// Returns [`EventLogError::RevisionUnavailable`] when no prefix ends at
    /// `target_revision`, or any structured validation/replay error.
    pub fn replay_to_revision(&self, target_revision: u64) -> Result<ReplayOutcome, EventLogError> {
        if target_revision == self.checkpoint_revision {
            return self.replay_until(0);
        }
        let Some(index) = self
            .entries
            .iter()
            .position(|entry| entry.revision == target_revision)
        else {
            return Err(EventLogError::RevisionUnavailable {
                revision: target_revision,
            });
        };
        self.replay_until(index + 1)
    }

    /// Replays through the last retained entry with `tick <= target_tick`.
    ///
    /// # Errors
    ///
    /// Returns [`EventLogError::TickUnavailable`] when no retained entry or
    /// checkpoint matches the requested tick, or any replay error.
    pub fn replay_to_tick(&self, target_tick: u64) -> Result<ReplayOutcome, EventLogError> {
        if let Some(index) = self
            .entries
            .iter()
            .rposition(|entry| entry.tick <= target_tick)
        {
            return self.replay_until(index + 1);
        }
        if self.checkpoint_tick == target_tick {
            return self.replay_until(0);
        }
        Err(EventLogError::TickUnavailable { tick: target_tick })
    }

    fn replay_until(&self, count: usize) -> Result<ReplayOutcome, EventLogError> {
        self.validate_structure()?;
        let checkpoint =
            World::from_snapshot_value(self.checkpoint_value.clone()).map_err(|err| {
                EventLogError::CorruptCheckpoint {
                    message: err.to_string(),
                }
            })?;
        let checkpoint_fingerprint = world_fingerprint(&checkpoint)?;
        if checkpoint_fingerprint != self.checkpoint_fingerprint {
            return Err(EventLogError::CheckpointFingerprintMismatch {
                expected: self.checkpoint_fingerprint,
                actual: checkpoint_fingerprint,
            });
        }
        let mut value = self.checkpoint_value.clone();
        let mut revision = self.checkpoint_revision;
        for entry in self.entries.iter().take(count) {
            let delta = entry
                .delta
                .as_ref()
                .ok_or(EventLogError::MissingDelta { seq: entry.seq })?;
            if delta.base_revision != revision {
                return Err(EventLogError::ChainGap {
                    expected: revision,
                    actual: delta.base_revision,
                });
            }
            World::apply_delta_value(&mut value, delta).map_err(|err| {
                EventLogError::CorruptLog {
                    message: err.to_string(),
                }
            })?;
            revision = delta.revision;
        }
        let world = World::from_snapshot_value(value).map_err(|err| EventLogError::CorruptLog {
            message: err.to_string(),
        })?;
        let state_fingerprint = world_fingerprint(&world)?;
        Ok(ReplayOutcome {
            revision: world.revision,
            tick: world.ticks_processed,
            state_fingerprint,
            entries_replayed: count,
            world,
        })
    }

    /// Serializes the log as compact deterministic JSON bytes.
    ///
    /// # Errors
    ///
    /// Returns a structured error when serialization or validation fails.
    pub fn to_json_bytes(&self) -> Result<Vec<u8>, EventLogError> {
        self.validate_structure()?;
        serde_json::to_vec(self).map_err(|err| EventLogError::Serialization(err.to_string()))
    }

    /// Decodes and validates a log from JSON bytes. Non-monotonic, corrupt or
    /// oversized payloads are rejected with structured errors.
    ///
    /// # Errors
    ///
    /// Returns a structured error for oversized, malformed, corrupt or
    /// non-monotonic logs.
    pub fn from_json_bytes(bytes: &[u8]) -> Result<Self, EventLogError> {
        if bytes.len() > MAX_EVENT_LOG_ENCODED_BYTES {
            return Err(EventLogError::TooLarge {
                bytes: u64::try_from(bytes.len()).unwrap_or(u64::MAX),
                maximum: MAX_EVENT_LOG_ENCODED_BYTES,
            });
        }
        let mut log: Self = serde_json::from_slice(bytes)
            .map_err(|err| EventLogError::Serialization(err.to_string()))?;
        log.validate_structure()?;
        log.projection = EventLogProjection::from_entries(&log.entries);
        Ok(log)
    }
}

/// Deterministic state fingerprint of a world (FNV-1a 64-bit over canonical
/// snapshot JSON bytes; identical to the server snapshot fingerprint).
///
/// # Errors
///
/// Returns a structured error when the world snapshot cannot be serialized.
pub fn world_fingerprint(world: &World) -> Result<u64, EventLogError> {
    let value = world.to_snapshot_value().map_err(world_error)?;
    value_fingerprint(&value)
}

fn value_fingerprint(value: &Value) -> Result<u64, EventLogError> {
    let bytes =
        serde_json::to_vec(value).map_err(|err| EventLogError::Serialization(err.to_string()))?;
    Ok(fnv1a(&bytes))
}

fn fnv1a(bytes: &[u8]) -> u64 {
    let mut hash = FNV_OFFSET;
    for &byte in bytes {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(FNV_PRIME);
    }
    hash
}

#[allow(clippy::needless_pass_by_value)]
fn world_error(err: WorldError) -> EventLogError {
    EventLogError::World(err.to_string())
}

fn entry_fingerprint(entry: &CommandLogEntry) -> Result<u64, EventLogError> {
    #[derive(Serialize)]
    struct FingerprintBody<'a> {
        seq: u64,
        revision: u64,
        tick: u64,
        world_time_ms: i64,
        command: &'a str,
        agent_id: Option<&'a str>,
        account_id: Option<&'a str>,
        venue: Option<&'a str>,
        amount_cents: Option<i64>,
        refs: &'a BTreeMap<String, String>,
        account_deltas: &'a [AccountDelta],
        delta: Option<&'a WorldDelta>,
    }
    let body = FingerprintBody {
        seq: entry.seq,
        revision: entry.revision,
        tick: entry.tick,
        world_time_ms: entry.world_time_ms,
        command: &entry.command,
        agent_id: entry.agent_id.as_deref(),
        account_id: entry.account_id.as_deref(),
        venue: entry.venue.as_deref(),
        amount_cents: entry.amount_cents,
        refs: &entry.refs,
        account_deltas: &entry.account_deltas,
        delta: entry.delta.as_ref(),
    };
    let bytes =
        serde_json::to_vec(&body).map_err(|err| EventLogError::Serialization(err.to_string()))?;
    Ok(fnv1a(&bytes))
}

fn clean_chars(raw: &str, max_chars: usize, allow_space: bool) -> String {
    let mut out = String::new();
    for ch in raw.trim().chars() {
        if out.chars().count() >= max_chars {
            break;
        }
        let keep = if allow_space {
            ch.is_ascii_graphic() || ch == ' '
        } else {
            ch.is_ascii_alphanumeric() || matches!(ch, '_' | '-' | '.' | ':')
        };
        if keep {
            out.push(ch);
        }
    }
    out
}

fn sanitize_command(raw: &str) -> String {
    let cleaned = clean_chars(raw, MAX_EVENT_LOG_COMMAND_CHARS, false);
    if cleaned.is_empty() {
        "command".to_string()
    } else {
        cleaned
    }
}

fn sanitize_identifier(raw: &str) -> String {
    let cleaned = clean_chars(raw, MAX_EVENT_LOG_ID_CHARS, false);
    if cleaned.is_empty() {
        "unknown".to_string()
    } else {
        cleaned
    }
}

fn sanitize_optional_id(raw: &str) -> String {
    let cleaned = clean_chars(raw, MAX_EVENT_LOG_ID_CHARS, false);
    if cleaned.is_empty() {
        REDACTED.to_string()
    } else {
        cleaned
    }
}

fn sanitize_venue(raw: &str) -> String {
    let cleaned = clean_chars(raw, 32, false).to_ascii_lowercase();
    if cleaned.is_empty() {
        "unknown".to_string()
    } else {
        cleaned
    }
}

fn is_sensitive_ref_key(key: &str) -> bool {
    let lower = key.to_ascii_lowercase();
    [
        "secret",
        "token",
        "cookie",
        "password",
        "passwd",
        "auth",
        "bearer",
        "private",
        "session",
        "operator_key",
        "api_key",
    ]
    .iter()
    .any(|needle| lower.contains(needle))
}

fn sanitize_refs(refs: &BTreeMap<String, String>) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    for (key, value) in refs {
        if out.len() >= MAX_EVENT_LOG_REF_FIELDS {
            break;
        }
        let key_clean = clean_chars(key, 48, false);
        if key_clean.is_empty() {
            continue;
        }
        let value_clean = if is_sensitive_ref_key(&key_clean) {
            REDACTED.to_string()
        } else {
            let cleaned = clean_chars(value, MAX_EVENT_LOG_REF_CHARS, true);
            if cleaned.is_empty() {
                REDACTED.to_string()
            } else {
                cleaned
            }
        };
        out.insert(key_clean, value_clean);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::{
        CommandLogMeta, EventLogError, MAX_EVENT_LOG_REF_FIELDS, ReplayLog, sanitize_command,
        sanitize_refs, value_fingerprint,
    };
    use crate::world::World;
    use serde_json::Value;

    #[test]
    fn from_json_bytes_rejects_corrupt_checkpoint_hydration_even_with_matching_fingerprint() {
        let value: Value =
            serde_json::from_str(include_str!("../tests/fixtures/snapshots/v2_current.json"))
                .expect("fixture JSON");
        let world = World::from_snapshot_value(value).expect("fixture world");
        let mut log = ReplayLog::new(&world).expect("replay log");
        log.checkpoint_value["profiles"] = serde_json::json!("not-an-array");
        log.checkpoint_fingerprint = value_fingerprint(&log.checkpoint_value).expect("fingerprint");
        let bytes = serde_json::to_vec(&log).expect("serialize corrupt log");
        let err = ReplayLog::from_json_bytes(&bytes).expect_err("corrupt hydration rejected");
        assert!(
            matches!(err, EventLogError::CorruptCheckpoint { .. }),
            "{err:?}"
        );
    }

    #[test]
    fn metadata_sanitization_redacts_secrets_and_bounds_fields() {
        let mut meta = CommandLogMeta::new(" profile.create ");
        meta.agent_id = Some("agent_1".to_string());
        meta.account_id = Some("p_0001".to_string());
        meta.venue = Some("Market".to_string());
        meta.refs
            .insert("session_token".to_string(), "SECRET-COOKIE".to_string());
        meta.refs
            .insert("profile_id".to_string(), "p_0001".to_string());
        meta.refs
            .insert("cookie".to_string(), "SECRET-SESSION".to_string());
        meta.refs.insert("sku".to_string(), "sku-1".to_string());
        let sanitized = meta.sanitized();
        assert_eq!(sanitized.command, "profile.create");
        assert_eq!(sanitized.venue.as_deref(), Some("market"));
        assert_eq!(
            sanitized.refs.get("session_token").map(String::as_str),
            Some("<redacted>")
        );
        assert_eq!(
            sanitized.refs.get("cookie").map(String::as_str),
            Some("<redacted>")
        );
        assert_eq!(
            sanitized.refs.get("profile_id").map(String::as_str),
            Some("p_0001")
        );
        let rendered = serde_json::to_string(&sanitized).expect("serialize");
        assert!(!rendered.contains("SECRET"));
    }

    #[test]
    fn reference_map_and_command_are_bounded() {
        let mut refs = std::collections::BTreeMap::new();
        for index in 0..(MAX_EVENT_LOG_REF_FIELDS + 8) {
            refs.insert(format!("k{index:02}"), "x".repeat(400));
        }
        let sanitized = sanitize_refs(&refs);
        assert_eq!(sanitized.len(), MAX_EVENT_LOG_REF_FIELDS);
        assert!(
            sanitized
                .values()
                .all(|value| value.len() <= super::MAX_EVENT_LOG_REF_CHARS)
        );
        assert_eq!(
            sanitize_command(&"a".repeat(400)).len(),
            super::MAX_EVENT_LOG_COMMAND_CHARS
        );
        assert_eq!(sanitize_command("!!!"), "command");
    }
}
