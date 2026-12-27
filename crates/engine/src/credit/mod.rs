//! Credit / Inventory Lombard (design §22.2): single active loan per actor,
//! collateral escrow integrated into inventory, integer daily interest,
//! LTV/margin call/grace, House Liquidation Desk with public prints and
//! Net Worth/League accounting helpers.

mod interbank;
mod liquidation;
mod operations;
mod state;
mod tick;
mod views;

pub use interbank::*;
pub use state::*;
pub use views::*;

/// Deterministic collateral/liquidation actor id.
pub const HOUSE_LIQUIDATION_ACTOR: &str = "vault_liquidation_desk";
/// Marker written to pledged instance/stack `collateral_id`.
pub const COLLATERAL_MARKER: &str = "credit";
/// Game day in milliseconds.
pub const DAY_MS: i64 = 86_400_000;
