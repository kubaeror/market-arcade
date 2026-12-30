use std::collections::BTreeMap;

use domain::Wallet;
use serde::{Deserialize, Serialize};

use crate::ledger::LedgerKind;
use crate::world::{World, WorldDelta};

use super::replay::{EventLogError, ReplayLog, entry_fingerprint, value_fingerprint, world_error};
use super::{
    EVENT_LOG_FORMAT_VERSION, MAX_EVENT_LOG_ACCOUNT_DELTAS, MAX_EVENT_LOG_COMMAND_CHARS,
    MAX_EVENT_LOG_ID_CHARS, MAX_EVENT_LOG_REF_CHARS, MAX_EVENT_LOG_REF_FIELDS,
};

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

    pub(super) fn add_entry(&mut self, entry: &CommandLogEntry) {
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

    pub(super) fn remove_entry(&mut self, entry: &CommandLogEntry) {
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

    pub(super) fn fix_first_revision(&mut self, entries: &[CommandLogEntry]) {
        self.first_revision = entries.first().map(|entry| entry.revision);
        if let Some(last) = entries.last() {
            self.last_seq = last.seq;
            self.last_revision = last.revision;
        }
    }
}

impl ReplayLog {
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

pub(super) fn sanitize_command(raw: &str) -> String {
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

pub(super) fn sanitize_refs(refs: &BTreeMap<String, String>) -> BTreeMap<String, String> {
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
