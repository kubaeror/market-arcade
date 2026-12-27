//! Observability DTOs: `GET /api/metrics` and `POST /api/client-errors`.

use serde::{Deserialize, Serialize};

/// Bounded HTTP request counters/latency recorded by the access middleware.
#[derive(Debug, Clone, Serialize)]
pub struct HttpMetrics {
    /// Requests started since process start (includes the current scrape).
    pub requests_total: u64,
    /// Completed responses with a 4xx status.
    pub responses_4xx_total: u64,
    /// Completed responses with a 5xx status.
    pub responses_5xx_total: u64,
    /// Requests currently in flight (includes the current scrape while it runs).
    pub in_flight: u64,
    /// Sum of completed request latencies in milliseconds.
    pub latency_ms_sum: u64,
    /// Maximum completed request latency in milliseconds.
    pub latency_ms_max: u64,
}

/// Snapshot persistence and world-lock wait counters.
#[derive(Debug, Clone, Serialize)]
pub struct PersistenceMetrics {
    /// Store backend (`postgres` or `memory`).
    pub store: &'static str,
    /// Revision of the last persisted snapshot (bootstrap or save).
    pub last_saved_revision: u64,
    /// Successful snapshot saves since process start.
    pub save_success_total: u64,
    /// Failed snapshot saves since process start (`store.save` errors).
    pub save_failure_total: u64,
    /// Duration of the last save attempt in milliseconds.
    pub last_save_duration_ms: u64,
    /// Real UTC timestamp of the last successful save, if any.
    pub last_save_success_ms: Option<i64>,
    /// Real UTC timestamp of the last failed save, if any.
    pub last_save_failure_ms: Option<i64>,
    /// Duration of the last wait to acquire the world lock for persistence.
    pub world_lock_wait_ms_last: u64,
    /// Maximum wait to acquire the world lock for persistence.
    pub world_lock_wait_ms_max: u64,
    /// Snapshot save attempts that reached serialization.
    pub save_attempted: u64,
    /// Successful snapshot store writes (same count as `save_success_total`).
    pub save_succeeded: u64,
    /// Failed persistence attempts (serialization or store errors).
    pub save_failed: u64,
    /// Attempts skipped because the world matched the last saved fingerprint.
    pub save_skipped_unchanged: u64,
    /// Coalesced tick saves dropped because a newer revision is already stored.
    pub save_skipped_stale: u64,
    /// Tick-boundary coalesced persistence requests.
    pub tick_persist_requests: u64,
    /// Tick requests folded into an already-pending coalesced save.
    pub tick_persist_coalesced: u64,
    /// Coalesced tick save flushes actually attempted.
    pub tick_persist_flushes: u64,
    /// Snapshot serialization duration of the last attempt in milliseconds.
    pub last_serialize_ms: u64,
    /// Store save call duration of the last attempt in milliseconds.
    pub last_store_save_ms: u64,
    /// Serialized uncompressed JSON payload bytes of the last prepared snapshot.
    pub last_serialized_bytes: u64,
    /// Compressed stored envelope bytes of the last prepared snapshot.
    pub last_stored_bytes: u64,
    /// Last wait for the save/commit lock in milliseconds.
    pub last_save_lock_wait_ms: u64,
    /// Maximum observed wait for the save/commit lock in milliseconds.
    pub max_save_lock_wait_ms: u64,
    /// Last wait for the world mutex in persistence paths in milliseconds.
    pub last_world_lock_wait_ms: u64,
    /// Maximum observed wait for the world mutex in persistence paths.
    pub max_world_lock_wait_ms: u64,
    /// Last world mutex hold duration for clone/swap in milliseconds.
    pub last_world_lock_hold_ms: u64,
    /// Maximum observed world mutex hold duration for clone/swap.
    pub max_world_lock_hold_ms: u64,
}

/// SSE connection/broadcast counters.
#[derive(Debug, Clone, Serialize)]
pub struct SseMetrics {
    /// Currently connected `/api/events` receivers (from the SSE hub).
    pub subscribers: usize,
    /// Total `/api/events` connections accepted since process start (from the SSE hub).
    pub connections_total: u64,
    /// Total `resync_required` events emitted (eviction/lag/epoch mismatch).
    pub resyncs_total: u64,
    /// Total replayed events sent to reconnecting clients.
    pub replayed_events_total: u64,
    /// Buffered coalescible events merged for live subscribers.
    pub coalesced_events_total: u64,
    /// Broadcast events emitted since process start.
    pub events_broadcast_total: u64,
}

/// Client error report endpoint counters.
#[derive(Debug, Clone, Serialize)]
pub struct ClientErrorMetrics {
    /// Accepted `POST /api/client-errors` reports.
    pub accepted_total: u64,
    /// Reports rejected by the per-process rate limit.
    pub rate_limited_total: u64,
}

/// Projection cache and read-model build counters.
#[derive(Debug, Clone, Copy, Serialize, Default)]
pub struct ProjectionMetrics {
    /// Cached projection bodies served without rebuilding.
    pub cache_hits: u64,
    /// Projection lookups that required a build.
    pub cache_misses: u64,
    /// Serialized projection bodies built.
    pub builds: u64,
    /// Cache entries evicted by the bounded cap.
    pub evictions: u64,
    /// Whole-cache invalidations after revision/time changes.
    pub invalidations: u64,
    /// JSON serializations performed for projection bodies.
    pub serializations: u64,
    /// Total serialized projection bytes.
    pub bytes_serialized: u64,
    /// Cached projection entries for the current revision.
    pub entries: usize,
    /// Cached projection bytes for the current revision.
    pub cached_bytes: usize,
}

/// Public scalar snapshot of the world (no profile names/ids or secrets).
#[derive(Debug, Clone, Serialize)]
pub struct WorldMetrics {
    /// Current world revision.
    pub revision: u64,
    /// Current virtual world time in milliseconds.
    pub world_time_ms: i64,
    /// Total ticks processed since world creation.
    pub ticks_processed: u64,
    /// Whether a session is currently active.
    pub active_session: bool,
    /// Current effective speed (`1` when no session is active).
    pub speed: u64,
    /// Whether an active session is still catching up offline time.
    pub catching_up: bool,
    /// Non-retired profile count.
    pub active_profiles: usize,
    /// Active world-event booms.
    pub active_booms: usize,
    /// Active promotion campaigns at the stored world time.
    pub active_campaigns: usize,
    /// Active SKU promotions at the stored world time.
    pub active_promos: usize,
    /// Persisted bot firm count.
    pub bots: usize,
}

/// Response body for public read-only `GET /api/metrics`.
#[derive(Debug, Clone, Serialize)]
pub struct MetricsResponse {
    /// Always `"ok"` while the process serves requests.
    pub status: &'static str,
    /// Running server crate version.
    pub version: &'static str,
    /// Process start timestamp (UTC milliseconds) for uptime calculation.
    pub started_at_ms: i64,
    /// Process uptime in milliseconds.
    pub uptime_ms: i64,
    /// HTTP request counters/latency.
    pub http: HttpMetrics,
    /// World scalars copied under a short lock.
    pub world: WorldMetrics,
    /// Snapshot persistence counters.
    pub persistence: PersistenceMetrics,
    /// SSE counters.
    pub sse: SseMetrics,
    /// Client error endpoint counters.
    pub client_errors: ClientErrorMetrics,
    /// Count of expensive read-model builds after conditional-GET misses.
    pub read_model_builds: u64,
    /// Bounded projection cache / read-model counters.
    pub projection: ProjectionMetrics,
}

/// Sanitized request body for `POST /api/client-errors`.
#[derive(Debug, Clone, Deserialize)]
pub struct ClientErrorReport {
    /// Error message (required; truncated server-side).
    pub message: String,
    /// Optional stack trace (truncated server-side).
    #[serde(default)]
    pub stack: Option<String>,
    /// Optional React component stack (truncated server-side).
    #[serde(default, alias = "componentStack")]
    pub component_stack: Option<String>,
    /// Optional page path (query/fragment stripped server-side).
    #[serde(default)]
    pub path: Option<String>,
}
