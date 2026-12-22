//! Profile picker and creation DTOs.

use serde::{Deserialize, Serialize};

use domain::enums::Difficulty;

use super::SessionInfo;

/// Avatar initials and color.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AvatarDto {
    /// 1–2 uppercase initials.
    pub initials: String,
    /// `#rrggbb` color.
    pub color: String,
}

/// Picker summary of a profile.
#[derive(Debug, Clone, Serialize)]
pub struct ProfileSummary {
    /// Stable profile id.
    pub id: String,
    /// Display name.
    pub name: String,
    /// Avatar.
    pub avatar: AvatarDto,
    /// Difficulty chosen at creation.
    pub difficulty: Difficulty,
    /// Real UTC creation timestamp in milliseconds.
    pub created_at_ms: i64,
    /// Real UTC timestamp of the last session start/end.
    pub last_played_at_ms: Option<i64>,
    /// Basic net worth (wallets + escrow + inventory FVM + prediction value − debt).
    pub net_worth_cents: i64,
}

/// Compact active-profile summary embedded in `session_active` errors.
#[derive(Debug, Clone, Serialize)]
pub struct ActiveProfileSummary {
    /// Active profile id.
    pub id: String,
    /// Active profile display name.
    pub name: String,
    /// Active avatar.
    pub avatar: AvatarDto,
    /// Active profile difficulty.
    pub difficulty: Difficulty,
}

/// Response for `GET /api/profiles`.
#[derive(Debug, Serialize)]
pub struct ProfilesResponse {
    /// Non-retired profiles in creation order.
    pub items: Vec<ProfileSummary>,
    /// Number of returned profiles.
    pub total: usize,
    /// Current active session, if any.
    pub active_session: Option<SessionInfo>,
    /// World revision.
    pub revision: u64,
    /// Real UTC server time in milliseconds.
    pub server_time_ms: i64,
}

/// Request body for `POST /api/profiles`.
#[derive(Debug, Deserialize)]
pub struct CreateProfileRequest {
    /// Display name (trimmed, 1–24 characters).
    pub name: String,
    /// Difficulty key: `casual`, `standard`, `hardcore`.
    pub difficulty: String,
    /// Optional avatar; derived from the name when omitted.
    #[serde(default)]
    pub avatar: Option<AvatarDto>,
}

/// Response for `POST /api/profiles`.
#[derive(Debug, Serialize)]
pub struct CreateProfileResponse {
    /// World revision after creation.
    pub revision: u64,
    /// Created profile summary.
    pub profile: ProfileSummary,
}
