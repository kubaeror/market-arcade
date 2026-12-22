//! Bounded idempotency cache for retried mutating HTTP commands.
//!
//! The cache lives inside the persisted world snapshot so a successful
//! mutation and its stored response commit atomically with the world state,
//! and retries after a lost response or restart replay the original result
//! instead of applying the command twice. Entries are bounded and evicted
//! oldest-first; keys are scoped by profile + operation scope so one profile
//! can never read another profile's response.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Maximum retained idempotency records before oldest entries are evicted.
pub const MAX_IDEMPOTENCY_ENTRIES: usize = 256;
/// Approximate maximum total serialized response bytes retained in the
/// idempotency cache. Large responses (for example a 500-container bulk open)
/// are bounded so the persisted snapshot cannot grow without limit.
pub const MAX_IDEMPOTENCY_BYTES: usize = 2_000_000;
/// Maximum accepted `X-Idempotency-Key` header length in bytes.
pub const MAX_IDEMPOTENCY_KEY_LEN: usize = 128;

/// One cached successful mutation response.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct IdempotencyEntry {
    /// Profile that issued the original request.
    pub profile_id: String,
    /// Operation scope (e.g. `market.order.create`).
    pub scope: String,
    /// Hash of the original request payload.
    pub request_hash: u64,
    /// HTTP status of the original response.
    pub status: u16,
    /// Original JSON response body (including its original `revision`).
    pub response: Value,
    /// Revision persisted by the original mutation.
    pub revision: u64,
    /// World time (game milliseconds) at the original mutation.
    pub world_time_ms: i64,
    /// Real UTC timestamp (milliseconds) when the entry was recorded.
    pub created_at_ms: i64,
}

/// Persisted, bounded idempotency cache keyed by profile + scope + key.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct IdempotencyState {
    /// Cached entries keyed by [`IdempotencyState::map_key`].
    #[serde(default)]
    pub entries: BTreeMap<String, IdempotencyEntry>,
}

impl IdempotencyState {
    /// Builds the internal composite map key.
    #[must_use]
    pub fn map_key(profile_id: &str, scope: &str, key: &str) -> String {
        format!("{profile_id}\u{1f}{scope}\u{1f}{key}")
    }

    /// Looks up a cached response for `profile_id`/`scope`/`key`.
    #[must_use]
    pub fn lookup(&self, profile_id: &str, scope: &str, key: &str) -> Option<&IdempotencyEntry> {
        self.entries.get(&Self::map_key(profile_id, scope, key))
    }

    /// Inserts a response, evicting oldest entries to stay within the bound.
    pub fn insert(&mut self, key: String, entry: IdempotencyEntry) {
        self.entries.insert(key, entry);
        while self.entries.len() > MAX_IDEMPOTENCY_ENTRIES
            || (self.entries.len() > 1 && self.response_bytes() > MAX_IDEMPOTENCY_BYTES)
        {
            let oldest = self
                .entries
                .iter()
                .min_by(|(left_key, left), (right_key, right)| {
                    left.created_at_ms
                        .cmp(&right.created_at_ms)
                        .then_with(|| left_key.cmp(right_key))
                })
                .map(|(key, _)| key.clone());
            let Some(oldest) = oldest else { break };
            self.entries.remove(&oldest);
        }
    }

    /// Approximate serialized response bytes currently retained.
    #[must_use]
    pub fn response_bytes(&self) -> usize {
        self.entries
            .values()
            .map(|entry| {
                serde_json::to_vec(&entry.response)
                    .map_or(0, |bytes| bytes.len())
                    .saturating_add(entry.scope.len())
                    .saturating_add(entry.profile_id.len())
            })
            .fold(0usize, usize::saturating_add)
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::{
        IdempotencyEntry, IdempotencyState, MAX_IDEMPOTENCY_BYTES, MAX_IDEMPOTENCY_ENTRIES,
    };

    fn entry(index: usize) -> IdempotencyEntry {
        IdempotencyEntry {
            profile_id: "p_0001".to_string(),
            scope: "test".to_string(),
            request_hash: 1,
            status: 200,
            response: json!({ "index": index }),
            revision: index as u64,
            world_time_ms: i64::try_from(index).unwrap_or(i64::MAX),
            created_at_ms: i64::try_from(index).unwrap_or(i64::MAX),
        }
    }

    #[test]
    fn lookup_is_scoped_by_profile_and_scope() {
        let mut state = IdempotencyState::default();
        state.insert(
            IdempotencyState::map_key("p_0001", "scope", "key"),
            entry(1),
        );
        assert!(state.lookup("p_0001", "scope", "key").is_some());
        assert!(state.lookup("p_0002", "scope", "key").is_none());
        assert!(state.lookup("p_0001", "other", "key").is_none());
    }

    #[test]
    fn entries_are_bounded_and_oldest_evicted() {
        let mut state = IdempotencyState::default();
        for index in 0..=MAX_IDEMPOTENCY_ENTRIES {
            state.insert(
                IdempotencyState::map_key("p_0001", "scope", &format!("k{index}")),
                entry(index),
            );
        }
        assert_eq!(state.entries.len(), MAX_IDEMPOTENCY_ENTRIES);
        assert!(state.lookup("p_0001", "scope", "k0").is_none());
        assert!(
            state
                .lookup("p_0001", "scope", &format!("k{MAX_IDEMPOTENCY_ENTRIES}"))
                .is_some()
        );
    }

    #[test]
    fn large_responses_are_byte_bounded_and_newest_entry_survives() {
        let mut state = IdempotencyState::default();
        for index in 0..8 {
            let mut e = entry(index);
            e.response = json!({ "blob": "x".repeat(600_000), "index": index });
            state.insert(
                IdempotencyState::map_key("p_0001", "bulk_open", &format!("k{index}")),
                e,
            );
        }
        assert!(state.entries.len() < 8);
        assert!(state.response_bytes() <= MAX_IDEMPOTENCY_BYTES);
        assert!(
            state.lookup("p_0001", "bulk_open", "k7").is_some(),
            "newest large response is retained"
        );
        assert!(state.lookup("p_0001", "bulk_open", "k0").is_none());
    }
}
