//! Structured engine errors mapped to API error codes by the server.

use domain::DomainError;

/// Errors returned by pure world operations.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum WorldError {
    /// Profile name failed validation (1–24 trimmed characters, no control
    /// characters).
    #[error("invalid profile name: {0}")]
    InvalidName(String),
    /// An active (non-retired) profile already uses this name.
    #[error("profile name `{0}` is already taken")]
    NameTaken(String),
    /// Avatar initials or color are malformed.
    #[error("invalid avatar: {0}")]
    InvalidAvatar(String),
    /// Unknown difficulty key.
    #[error("invalid difficulty `{0}`")]
    InvalidDifficulty(String),
    /// The active profile limit has been reached.
    #[error("profile limit reached (maximum {0})")]
    ProfileLimit(usize),
    /// No profile with this id exists.
    #[error("profile not found")]
    ProfileNotFound,
    /// The profile has been retired and cannot act.
    #[error("profile is retired")]
    ProfileRetired,
    /// The profile was already retired.
    #[error("profile is already retired")]
    ProfileAlreadyRetired,
    /// Another profile holds the single active session.
    #[error("world is already being played by {profile_name}")]
    SessionActive {
        /// Active profile id.
        profile_id: String,
        /// Active profile display name.
        profile_name: String,
    },
    /// No session is active.
    #[error("no active session")]
    NoActiveSession,
    /// The presented session id does not match the active session.
    #[error("session does not match the active session")]
    SessionMismatch,
    /// The requested speed is not an allowed preset.
    #[error("speed x{speed} is not allowed")]
    InvalidSpeed {
        /// Rejected speed multiplier.
        speed: u64,
    },
    /// The code is unknown or malformed.
    #[error("invalid code")]
    InvalidCode,
    /// The code has expired in real UTC time.
    #[error("code has expired")]
    CodeExpired,
    /// This profile already redeemed a per-profile-once code.
    #[error("code was already redeemed by this profile")]
    CodeAlreadyRedeemed,
    /// The global redemption limit was reached.
    #[error("code redemption limit reached")]
    CodeLimitReached,
    /// The code was revoked by the operator.
    #[error("code was revoked")]
    CodeRevoked,
    /// The code is not in the world.
    #[error("code not found")]
    CodeNotFound,
    /// A code with the same normalized string already exists.
    #[error("code already exists")]
    CodeExists,
    /// Code definition failed validation.
    #[error("invalid code definition: {0}")]
    InvalidCodeDefinition(String),
    /// Amount is zero, negative or above the allowed cap.
    #[error("invalid amount: {0}")]
    InvalidAmount(String),
    /// A snapshot could not be decoded or migrated.
    #[error("snapshot error: {0}")]
    Snapshot(String),
    /// Underlying domain error.
    #[error(transparent)]
    Domain(#[from] DomainError),
}
