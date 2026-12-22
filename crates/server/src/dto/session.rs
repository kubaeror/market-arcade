//! Session, heartbeat, speed and SSE-related DTOs.

use serde::{Deserialize, Serialize};

use super::ProfileSummary;

/// Public summary of the single active session.
#[derive(Debug, Clone, Serialize)]
pub struct SessionInfo {
    /// Session id bound to the signed cookie.
    pub session_id: String,
    /// Playing profile id.
    pub profile_id: String,
    /// Playing profile display name.
    pub profile_name: String,
    /// Current online speed multiplier.
    pub speed: u64,
    /// Real UTC session start timestamp in milliseconds.
    pub started_at_ms: i64,
    /// Real UTC last heartbeat timestamp in milliseconds.
    pub last_heartbeat_ms: i64,
    /// Whether deferred offline catch-up is running for this session.
    pub catching_up: bool,
    /// Profile actions recorded during this session.
    #[serde(default)]
    pub action_count: u64,
}

/// Offline catch-up summary returned on session select.
#[derive(Debug, Clone, Copy, Serialize)]
pub struct OfflineCatchupDto {
    /// Real milliseconds since the last clock anchor.
    pub elapsed_real_ms: i64,
    /// Game milliseconds advanced at x1.
    pub game_ms: i64,
    /// Tick boundaries crossed.
    pub ticks: u64,
    /// World time after catch-up.
    pub world_time_ms: i64,
}

/// Request body for `POST /api/session/select`.
#[derive(Debug, Deserialize)]
pub struct SelectSessionRequest {
    /// Profile to play.
    pub profile_id: String,
    /// End another active session first when `true`.
    #[serde(default)]
    pub replace: bool,
}

/// Compact summary of an Offline Report embedded in session select.
#[derive(Debug, Clone, Serialize)]
pub struct OfflineReportSummary {
    pub profile_id: String,
    pub generated_at_ms: i64,
    pub elapsed_real_ms: i64,
    pub elapsed_game_ms: i64,
    pub ticks: u64,
    pub net_worth_before_cents: i64,
    pub net_worth_after_cents: i64,
    pub balances_after: super::BalancesDto,
    pub realized_pnl_delta_cents: i64,
    pub unrealized_pnl_delta_cents: i64,
    pub fills_count: usize,
    pub headlines_count: usize,
    pub watchlist_alert_count: usize,
    pub liquidation_count: usize,
    pub quiet_leak_count: usize,
    pub acknowledged: bool,
}

/// Response for `POST /api/session/select`.
#[derive(Debug, Serialize)]
pub struct SelectSessionResponse {
    /// World revision.
    pub revision: u64,
    /// Newly started session.
    pub session: SessionInfo,
    /// Playing profile summary.
    pub profile: ProfileSummary,
    /// Offline x1 catch-up applied before the session started.
    pub offline: OfflineCatchupDto,
    /// World time after catch-up.
    pub world_time_ms: i64,
    /// Compact Offline Report summary when catch-up completed synchronously.
    pub offline_report: Option<OfflineReportSummary>,
    /// Whether deferred catch-up still needs to run (poll status / offline-report).
    pub offline_report_pending: bool,
}

/// Response for `POST /api/session/leave`.
#[derive(Debug, Serialize)]
pub struct LeaveSessionResponse {
    /// World revision.
    pub revision: u64,
    /// Real UTC timestamp recorded as `session_ended_at_ms`.
    pub session_ended_at_ms: Option<i64>,
    /// World time when the session ended.
    pub world_time_ms: i64,
}

/// Response for `POST /api/session/heartbeat`.
#[derive(Debug, Serialize)]
pub struct HeartbeatResponse {
    /// Always `true` on success.
    pub ok: bool,
    /// World revision (unchanged by heartbeats).
    pub revision: u64,
    /// Current world time.
    pub world_time_ms: i64,
    /// Session metadata with the updated heartbeat timestamp.
    pub session: SessionInfo,
    /// Real UTC server time in milliseconds.
    pub server_time_ms: i64,
}

/// Request body for `POST /api/world/speed`.
#[derive(Debug, Deserialize)]
pub struct SpeedRequest {
    /// Requested speed preset (1, 5, 10, 25, 100, 250, 1000).
    pub speed: u64,
}

/// Response for `POST /api/world/speed`.
#[derive(Debug, Serialize)]
pub struct SpeedResponse {
    /// World revision after the speed change.
    pub revision: u64,
    /// Applied speed multiplier.
    pub speed: u64,
    /// World time.
    pub world_time_ms: i64,
}
