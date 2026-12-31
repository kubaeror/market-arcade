//! Operator economy summary and cache metadata DTOs.

use std::collections::BTreeMap;

use serde::Serialize;

/// Response for `GET /api/operator/economy/summary` (operator-auth read-only).
#[derive(Debug, Clone, Serialize)]
pub struct OperatorEconomySummaryResponse {
    /// World revision.
    pub revision: u64,
    /// Virtual world time in milliseconds.
    pub world_time_ms: i64,
    /// Real UTC server time in milliseconds.
    pub server_time_ms: i64,
    /// Whether total cash equals tracked external net inflow.
    pub conservation_ok: bool,
    /// Macro account mirrors (external sector and house Treasury reserve).
    pub macro_accounts: BTreeMap<String, i64>,
    /// Live money-supply snapshot fields flattened at the top level.
    #[serde(flatten)]
    pub supply: engine::economy::MoneySupplySnapshot,
}

/// Cache metadata for one operator economy metrics response.
#[derive(Debug, Clone, Serialize)]
pub struct EconomyMetricsCacheInfo {
    /// Revision/time cache key.
    pub key: String,
    /// Whether this response was served from the revision-keyed cache.
    pub hit: bool,
    /// Maximum retained revision snapshots.
    pub max_entries: usize,
}
