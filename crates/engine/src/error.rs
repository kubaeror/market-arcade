//! Structured engine errors mapped to API error codes by the server.

use domain::DomainError;
use serde::{Deserialize, Serialize};

/// Machine-readable error payload embedded in basket leg results.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EngineErrorInfo {
    /// Stable `snake_case` code (same as the API error envelope).
    pub code: String,
    /// Human-readable English message.
    pub message: String,
}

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
    /// Unknown SKU or market actor referenced by an order/query.
    #[error("unknown SKU `{0}`")]
    InvalidSku(String),
    /// Order/limit price is zero, negative, overflowed or missing.
    #[error("invalid price: {0}")]
    InvalidPrice(String),
    /// Quantity is zero, negative, above the cap or inconsistent.
    #[error("invalid quantity: {0}")]
    InvalidQty(String),
    /// Order kind is not `limit`, `market` or `iceberg`.
    #[error("invalid order kind `{0}`")]
    InvalidOrderKind(String),
    /// Side is not `buy` or `sell`.
    #[error("invalid order side `{0}`")]
    InvalidSide(String),
    /// Iceberg parameters are inconsistent (`tip_qty` bounds, minimum size).
    #[error("invalid iceberg: {0}")]
    InvalidIceberg(String),
    /// Ladder parameters are invalid (steps, prices, distribution, quantities).
    #[error("invalid ladder: {0}")]
    InvalidLadder(String),
    /// Basket request shape is invalid (empty, too many legs, unknown leg).
    #[error("invalid basket: {0}")]
    InvalidBasket(String),
    /// Ladder distribution mode is unknown.
    #[error("invalid ladder distribution `{0}`")]
    InvalidDistribution(String),
    /// Buyer lacks available Market Balance for the required cash.
    #[error("insufficient funds: {required_cents} cents required, {available_cents} available")]
    InsufficientFunds {
        /// Cash required in cents (immediate fills + resting escrow).
        required_cents: i64,
        /// Available Market Balance in cents.
        available_cents: i64,
    },
    /// Seller lacks enough unlocked, unescrowed units of the SKU.
    #[error("insufficient items for `{sku}`: {requested} requested, {available} available")]
    InsufficientItems {
        /// Requested SKU.
        sku: String,
        /// Requested units.
        requested: u64,
        /// Available unlocked units.
        available: u64,
    },
    /// A selected unit is locked by a trade lock.
    #[error("item `{item_id}` is locked until {unlock_at_ms}")]
    ItemLocked {
        /// Locked instance or stack id.
        item_id: String,
        /// Game-time unlock timestamp in milliseconds.
        unlock_at_ms: i64,
    },
    /// The incoming order would only match the same profile's resting orders.
    #[error("self-match is forbidden; the crossed orders belong to the same owner")]
    SelfMatch,
    /// No resting liquidity matches the market order's confirm price.
    #[error("no resting liquidity matches the order")]
    NoLiquidity,
    /// Order id does not exist or is not owned by the acting profile.
    #[error("order not found")]
    OrderNotFound,
    /// Order or ladder is already terminal.
    #[error("order is not open")]
    OrderNotOpen,
    /// Ladder id does not exist or is not owned by the acting profile.
    #[error("ladder not found")]
    LadderNotFound,
    /// Owner already has the maximum allowed number of pending orders.
    #[error("pending order limit reached (maximum {max})")]
    OrderLimit {
        /// Maximum pending orders.
        max: u64,
    },
    /// Underlying domain error.
    #[error(transparent)]
    Domain(#[from] DomainError),
}

impl WorldError {
    /// Stable `snake_case` error code matching the API error envelope.
    #[must_use]
    pub const fn code(&self) -> &'static str {
        match self {
            Self::InvalidName(_) => "invalid_name",
            Self::NameTaken(_) => "profile_name_taken",
            Self::InvalidAvatar(_) => "invalid_avatar",
            Self::InvalidDifficulty(_) => "invalid_difficulty",
            Self::ProfileLimit(_) => "profile_limit",
            Self::ProfileNotFound => "profile_not_found",
            Self::ProfileRetired => "profile_retired",
            Self::ProfileAlreadyRetired => "profile_already_retired",
            Self::SessionActive { .. } => "session_active",
            Self::NoActiveSession => "no_active_session",
            Self::SessionMismatch => "session_mismatch",
            Self::InvalidSpeed { .. } => "invalid_speed",
            Self::InvalidCode => "invalid",
            Self::CodeExpired => "expired",
            Self::CodeAlreadyRedeemed => "already_redeemed",
            Self::CodeLimitReached => "limit_reached",
            Self::CodeRevoked => "code_revoked",
            Self::CodeNotFound => "code_not_found",
            Self::CodeExists => "code_exists",
            Self::InvalidCodeDefinition(_) => "invalid_code_definition",
            Self::InvalidAmount(_) => "invalid_amount",
            Self::Snapshot(_) => "snapshot_error",
            Self::InvalidSku(_) => "sku_not_found",
            Self::InvalidPrice(_) => "invalid_price",
            Self::InvalidQty(_) => "invalid_qty",
            Self::InvalidOrderKind(_) => "invalid_order_kind",
            Self::InvalidSide(_) => "invalid_side",
            Self::InvalidIceberg(_) => "invalid_iceberg",
            Self::InvalidLadder(_) => "invalid_ladder",
            Self::InvalidBasket(_) => "invalid_basket",
            Self::InvalidDistribution(_) => "invalid_distribution",
            Self::InsufficientFunds { .. } => "insufficient_funds",
            Self::InsufficientItems { .. } => "insufficient_items",
            Self::ItemLocked { .. } => "item_locked",
            Self::SelfMatch => "self_match",
            Self::NoLiquidity => "no_liquidity",
            Self::OrderNotFound => "order_not_found",
            Self::OrderNotOpen => "order_not_open",
            Self::LadderNotFound => "ladder_not_found",
            Self::OrderLimit { .. } => "order_limit",
            Self::Domain(domain_err) => match domain_err {
                DomainError::InvalidName(_) => "invalid_name",
                DomainError::InvalidAvatar(_) => "invalid_avatar",
                DomainError::InvalidDifficulty(_) => "invalid_difficulty",
                DomainError::InvalidWallet(_) => "invalid_wallet",
                DomainError::Arithmetic { .. }
                | DomainError::InvalidConfig(_)
                | DomainError::Load { .. }
                | DomainError::UnsupportedSchema { .. } => "internal_error",
                DomainError::UnknownVocabulary { .. } | DomainError::Validation(_) => {
                    "invalid_request"
                }
            },
        }
    }

    /// Structured error payload for nested results such as basket legs.
    #[must_use]
    pub fn info(&self) -> EngineErrorInfo {
        EngineErrorInfo {
            code: self.code().to_string(),
            message: self.to_string(),
        }
    }
}
