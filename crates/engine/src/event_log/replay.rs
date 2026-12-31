use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::error::WorldError;
use crate::world::{World, WorldDelta};

use super::record::{AccountDelta, CommandLogEntry, EventLogProjection};
use super::{
    DEFAULT_EVENT_LOG_MAX_BYTES, DEFAULT_EVENT_LOG_MAX_ENTRIES, EVENT_LOG_FORMAT_VERSION,
    MAX_EVENT_LOG_BYTES, MAX_EVENT_LOG_ENCODED_BYTES, MAX_EVENT_LOG_ENTRIES,
};

const FNV_OFFSET: u64 = 0xCBF2_9CE4_8422_2325;
const FNV_PRIME: u64 = 0x0000_0100_0000_01B3;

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

pub(super) fn value_fingerprint(value: &Value) -> Result<u64, EventLogError> {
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
pub(super) fn world_error(err: WorldError) -> EventLogError {
    EventLogError::World(err.to_string())
}

pub(super) fn entry_fingerprint(entry: &CommandLogEntry) -> Result<u64, EventLogError> {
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
