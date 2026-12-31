//! Operator and profile economy ledger DTOs.

use serde::Serialize;

/// One redacted economy ledger row for profile/operator read models.
#[derive(Debug, Clone, Serialize)]
pub struct EconomyLedgerEntryView {
    /// Monotonic ledger entry id.
    pub id: u64,
    /// Real UTC timestamp in milliseconds.
    pub at_ms: i64,
    /// World virtual time in milliseconds.
    pub world_time_ms: i64,
    /// Wallet that moved.
    pub wallet: domain::enums::Wallet,
    /// Signed amount in cents.
    pub amount_cents: i64,
    /// Wallet balance after the movement in cents.
    pub balance_after_cents: i64,
    /// Stable `snake_case` movement kind.
    pub kind: String,
    /// Human-readable note (public labels/USD; never raw actor ids).
    pub note: String,
    /// Public counterparty label when known.
    pub counterparty: Option<String>,
    /// Operator-only profile id (omitted from profile-scoped responses).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub profile_id: Option<String>,
    /// Operator-only public profile name.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub profile_name: Option<String>,
}

/// Paginated economy ledger response envelope.
#[derive(Debug, Clone, Serialize)]
pub struct EconomyLedgerResponse {
    /// World revision.
    pub revision: u64,
    /// Virtual world time in milliseconds.
    pub world_time_ms: i64,
    /// Owning profile id for profile-scoped responses.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub profile_id: Option<String>,
    /// Ledger entries newest first.
    pub items: Vec<EconomyLedgerEntryView>,
    /// Total matching entries before pagination.
    pub total: usize,
    /// Effective page size.
    pub limit: usize,
    /// Opaque next cursor when more entries remain.
    pub next_cursor: Option<String>,
    /// Whether another page is available.
    pub has_more: bool,
}
