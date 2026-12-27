//! Portfolio history DTOs.

use serde::Serialize;

/// Response for `GET /api/portfolio/history`.
#[derive(Debug, Clone, Serialize)]
pub struct PortfolioHistoryResponse {
    /// Profile id.
    pub profile_id: String,
    /// Bounded net-worth history samples (oldest first, at most `limit`).
    pub items: Vec<engine::profile::NetWorthPoint>,
    /// Number of returned samples.
    pub count: usize,
    /// Total recorded samples before cursor pagination.
    pub total: usize,
    /// Requested sample limit (1..=90).
    pub limit: usize,
    /// Opaque cursor for the next older sample page, when more remain.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub next_cursor: Option<String>,
    /// Lifetime realized P&L in cents for the profile.
    pub realized_profit_cents: i64,
    /// Current inventory cost basis in cents.
    pub inventory_cost_basis_cents: i64,
    /// Live inventory FVM value in cents.
    pub inventory_value_cents: i64,
    /// Current unrealized inventory P&L in cents.
    pub unrealized_pnl_cents: i64,
    /// Live per-profile financial projection.
    pub financials: engine::economy::AgentFinancials,
    /// World revision.
    pub revision: u64,
    /// World game time.
    pub world_time_ms: i64,
}
