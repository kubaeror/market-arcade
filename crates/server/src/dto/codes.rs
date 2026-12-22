//! Voucher code DTOs (player redemption and operator management).

use serde::{Deserialize, Serialize};

use domain::Wallet;

/// Request body for `POST /api/codes/redeem`.
#[derive(Debug, Serialize, Deserialize)]
pub struct RedeemCodeRequest {
    /// Code string (trimmed and uppercased server-side).
    pub code: String,
}

/// Response for `POST /api/codes/redeem`.
#[derive(Debug, Serialize)]
pub struct RedeemCodeResponse {
    /// World revision.
    pub revision: u64,
    /// Normalized code.
    pub code: String,
    /// Credited wallet.
    pub wallet: Wallet,
    /// Credited amount in cents.
    pub amount_cents: i64,
    /// Balance of the credited wallet after redemption.
    pub balance_cents: i64,
    /// Basic net worth after redemption.
    pub net_worth_cents: i64,
    /// Remaining global redemptions.
    pub remaining_redemptions: u32,
    /// Ledger entry id.
    pub ledger_entry_id: u64,
    /// Notification id.
    pub notification_id: u64,
}

/// Request body for `POST /api/operator/codes`.
#[derive(Debug, Deserialize)]
pub struct CreateCodeRequest {
    /// Optional custom code; generated `VAULT-XXXX-XXXX` when omitted.
    #[serde(default)]
    pub code: Option<String>,
    /// Wallet credited on redemption: `market` or `vault`.
    pub wallet: String,
    /// Face value in cents (`> 0`).
    pub amount_cents: i64,
    /// Global redemption limit (default 1).
    #[serde(default)]
    pub max_redemptions: Option<u32>,
    /// Whether each profile may redeem once (default `true`).
    #[serde(default)]
    pub per_profile_once: Option<bool>,
    /// Optional real UTC expiry timestamp in milliseconds (must be future).
    #[serde(default)]
    pub expires_at_ms: Option<i64>,
    /// Optional operator note (≤200 chars).
    #[serde(default)]
    pub note: Option<String>,
}

/// Operator view of a voucher code.
#[derive(Debug, Clone, Serialize)]
pub struct OperatorCodeView {
    /// Normalized code.
    pub code: String,
    /// Credited wallet.
    pub wallet: Wallet,
    /// Face value in cents.
    pub amount_cents: i64,
    /// Global redemption limit.
    pub max_redemptions: u32,
    /// Redemptions so far.
    pub redemptions: u32,
    /// Remaining global redemptions.
    pub remaining_redemptions: u32,
    /// Whether each profile may redeem once.
    pub per_profile_once: bool,
    /// Profile ids that redeemed the code.
    pub redeemed_by: Vec<String>,
    /// Real UTC expiry timestamp in milliseconds.
    pub expires_at_ms: Option<i64>,
    /// Operator note.
    pub note: String,
    /// Real UTC creation timestamp in milliseconds.
    pub created_at_ms: i64,
    /// Revoked marker.
    pub revoked: bool,
    /// Real UTC revocation timestamp in milliseconds.
    pub revoked_at_ms: Option<i64>,
    /// Derived status: `active`, `expired`, `exhausted`, `revoked`.
    pub status: String,
}

/// Response for `GET /api/operator/codes`.
#[derive(Debug, Serialize)]
pub struct OperatorCodesResponse {
    /// Codes (newest first).
    pub items: Vec<OperatorCodeView>,
    /// Number of returned codes.
    pub total: usize,
    /// World revision.
    pub revision: u64,
    /// Real UTC server time in milliseconds.
    pub server_time_ms: i64,
}

/// Response for `POST /api/operator/codes`.
#[derive(Debug, Serialize)]
pub struct CreateCodeResponse {
    /// World revision.
    pub revision: u64,
    /// Created code.
    pub code: OperatorCodeView,
}

/// Response for `POST /api/operator/codes/{code}/revoke`.
#[derive(Debug, Serialize)]
pub struct RevokeCodeResponse {
    /// World revision.
    pub revision: u64,
    /// Revoked code.
    pub code: OperatorCodeView,
}
