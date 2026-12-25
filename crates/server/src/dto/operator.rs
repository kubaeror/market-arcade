//! Operator profile, world summary and reset DTOs.

use serde::{Deserialize, Serialize};

use domain::enums::Difficulty;

use super::{AvatarDto, BalancesDto, CatchupDto, SessionInfo};

/// Operator view of a profile (including retired profiles).
#[derive(Debug, Clone, Serialize)]
pub struct OperatorProfileView {
    /// Stable profile id.
    pub id: String,
    /// Display name.
    pub name: String,
    /// Avatar.
    pub avatar: AvatarDto,
    /// Difficulty.
    pub difficulty: Difficulty,
    /// Real UTC creation timestamp in milliseconds.
    pub created_at_ms: i64,
    /// Real UTC timestamp of last play.
    pub last_played_at_ms: Option<i64>,
    /// Soft-delete marker.
    pub retired: bool,
    /// Real UTC retirement timestamp.
    pub retired_at_ms: Option<i64>,
    /// Available balances.
    pub balances: BalancesDto,
    /// Escrow balances.
    pub escrow: BalancesDto,
    /// Basic net worth.
    pub net_worth_cents: i64,
    /// Whether this profile currently holds the active session.
    pub is_playing: bool,
}

/// Response for `GET /api/operator/profiles`.
#[derive(Debug, Serialize)]
pub struct OperatorProfilesResponse {
    /// All profiles in creation order.
    pub items: Vec<OperatorProfileView>,
    /// Number of returned profiles.
    pub total: usize,
    /// Current active session, if any.
    pub active_session: Option<SessionInfo>,
    /// World revision.
    pub revision: u64,
    /// Real UTC server time in milliseconds.
    pub server_time_ms: i64,
}

/// Response for `POST /api/operator/profiles/{id}/retire`.
#[derive(Debug, Serialize)]
pub struct RetireProfileResponse {
    /// World revision.
    pub revision: u64,
    /// Retired profile snapshot.
    pub profile: OperatorProfileView,
    /// Whether an active session was ended by the retirement.
    pub session_ended: bool,
}

/// Request body for `POST /api/operator/profiles/{id}/delete`.
#[derive(Debug, Deserialize)]
pub struct DeleteProfileRequest {
    /// Typed confirmation: must exactly match the profile display name
    /// (leading/trailing whitespace trimmed).
    pub confirm_name: String,
}

/// Response for `POST /api/operator/profiles/{id}/delete`.
#[derive(Debug, Serialize)]
pub struct DeleteProfileResponse {
    /// World revision after the atomic delete.
    pub revision: u64,
    /// Stable id of the permanently deleted profile.
    pub deleted_profile_id: String,
    /// Display name of the deleted profile (now reusable).
    pub deleted_profile_name: String,
    /// Whether an active session was ended by the delete.
    pub session_ended: bool,
    /// Whether terminal public history was preserved (always `true`).
    pub history_preserved: bool,
}

/// Request body for `POST /api/operator/world/reset`.
#[derive(Debug, Deserialize)]
pub struct ResetWorldRequest {
    /// Must equal `"RESET"`.
    pub confirm: String,
    /// Optional fixed seed for reproducible test worlds.
    #[serde(default)]
    pub seed: Option<u64>,
}

/// Response for `POST /api/operator/world/reset`.
#[derive(Debug, Serialize)]
pub struct ResetWorldResponse {
    /// New world revision (1).
    pub revision: u64,
    /// Seed of the new world.
    pub seed: u64,
    /// New world time.
    pub world_time_ms: i64,
    /// Real UTC server time in milliseconds.
    pub server_time_ms: i64,
}

/// Response for `GET /api/operator/world`.
#[derive(Debug, Serialize)]
pub struct OperatorWorldResponse {
    /// World revision.
    pub revision: u64,
    /// Snapshot schema version.
    pub schema_version: u32,
    /// Master world seed.
    pub seed: u64,
    /// Virtual world time.
    pub world_time_ms: i64,
    /// Real UTC world creation timestamp.
    pub created_at_ms: i64,
    /// Real UTC server time in milliseconds.
    pub server_time_ms: i64,
    /// Total ticks processed since world creation.
    pub ticks_processed: u64,
    /// Active session summary, if any.
    pub active_session: Option<SessionInfo>,
    /// Real UTC timestamp when the last session ended.
    pub session_ended_at_ms: Option<i64>,
    /// Total non-retired profiles.
    pub active_profile_count: usize,
    /// Total retired profiles.
    pub retired_profile_count: usize,
    /// Total profiles (active + retired).
    pub profile_count: usize,
    /// Number of voucher codes.
    pub code_count: usize,
    /// Number of currently redeemable codes.
    pub active_code_count: usize,
    /// Ledger entries retained in the snapshot.
    pub ledger_entries: usize,
    /// Catalog version at world creation/reset.
    pub catalog_version: String,
    /// Content version at world creation/reset.
    pub content_version: String,
    /// Most recent offline catch-up record.
    pub last_catchup: Option<CatchupDto>,
}

/// Request body for `POST /api/operator/profiles/purge`.
#[derive(Debug, Default, Deserialize)]
pub struct PurgeRetiredProfilesRequest {
    /// Purge retired profiles whose `retired_at_ms <= before_ms`. Defaults to
    /// `server_time_ms - DEFAULT_RETIRED_PROFILE_RETENTION_MS` (30 days).
    #[serde(default)]
    pub before_ms: Option<i64>,
    /// Maximum profiles to purge in this call (default 100, max 500).
    #[serde(default)]
    pub limit: Option<usize>,
    /// Optional explicit retired profile ids to purge (smoke cleanup). Each
    /// still must be retired and quiesced.
    #[serde(default)]
    pub profile_ids: Vec<String>,
}

/// Response for `POST /api/operator/profiles/purge`.
#[derive(Debug, Serialize)]
pub struct PurgeRetiredProfilesResponse {
    /// World revision after purge.
    pub revision: u64,
    /// Effective cutoff used (`retired_at_ms <= before_ms`).
    pub before_ms: i64,
    /// Effective batch limit.
    pub limit: usize,
    /// Purged profile ids in deterministic order.
    pub purged_profile_ids: Vec<String>,
    /// Number of profiles purged.
    pub purged_count: usize,
    /// Retired profiles remaining after purge.
    pub remaining_retired_profile_count: usize,
    /// Real UTC server time in milliseconds.
    pub server_time_ms: i64,
}
