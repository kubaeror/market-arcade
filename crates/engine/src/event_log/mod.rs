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

mod prune;
mod record;
mod replay;
#[cfg(test)]
mod tests;

pub use record::{
    AccountDelta, CommandLogEntry, CommandLogMeta, EventLogProjection, RecordOutcome,
};
pub use replay::{EventLogError, ReplayLog, ReplayOutcome, world_fingerprint};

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
