//! VAULT730 cart checkout preview/execute with atomic server-side
//! revalidation of stock, active promo prices and balance, plus explicit
//! structured conflict reporting.

use crate::vault::state::CheckoutChange;
use serde::{Deserialize, Serialize};

mod execute;
mod preview;

/// One requested cart line: a unique instance id or a stackable/floatless
/// unique SKU + qty.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CheckoutLineRequest {
    /// Unique instance id for unique skin purchases.
    #[serde(default)]
    pub instance_id: Option<String>,
    /// Stackable or floatless unique SKU id for quantity purchases.
    #[serde(default)]
    pub sku: Option<String>,
    /// Quantity for stackable/floatless bulk purchases (defaults to 1).
    #[serde(default)]
    pub qty: Option<u64>,
    /// Unit price the client last saw, if any (used for conflict detection).
    #[serde(default)]
    pub expected_unit_price_cents: Option<i64>,
}

/// Cart checkout preview/execute request.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CheckoutRequest {
    /// Cart lines in display order.
    pub items: Vec<CheckoutLineRequest>,
    /// Total the client last saw, if any (used for conflict detection).
    #[serde(default)]
    pub expected_total_cents: Option<i64>,
    /// Explicitly accept changed prices/stock/total and proceed atomically.
    #[serde(default)]
    pub accept_changed: bool,
}

/// One priced cart line.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[allow(clippy::struct_excessive_bools)]
pub struct CheckoutLineView {
    /// Zero-based request line index.
    pub index: usize,
    /// `instance`, `stack`, or `bulk` (floatless unique SKU + qty).
    pub kind: String,
    /// Unique instance id when applicable.
    pub instance_id: Option<String>,
    /// SKU id.
    pub sku: String,
    /// Quantity requested.
    pub qty: u64,
    /// Current unit price in cents.
    pub unit_price_cents: i64,
    /// Active promo id applied, if any.
    pub promo_id: Option<String>,
    /// Active promo discount in bps.
    pub promo_discount_bps: Option<u64>,
    /// Effective units available at the active promo price for this line
    /// (`min(purchasable stock, remaining)`); `None` when no active promo
    /// applies. `Some(0)` means sold out at the promo price.
    pub promo_available_units: Option<u64>,
    /// Raw promo allocation limit (`qty_limit`) when an active promo applies.
    pub promo_qty_limit: Option<u64>,
    /// Currently available units for this line.
    pub available: u64,
    /// Whether the line is valid and available.
    pub valid: bool,
    /// Line total in cents (`unit_price_cents × qty`).
    pub line_total_cents: i64,
    /// Reason code when invalid.
    pub reason: Option<String>,
    /// Deterministic offer/level ids selected for this line.
    #[serde(default)]
    pub selected_offer_ids: Vec<u32>,
    /// Offer generation used by the preview.
    #[serde(default)]
    pub offer_generation: u64,
    /// Tick when the offer generation expires.
    #[serde(default)]
    pub offer_expires_tick: u64,
    /// Game timestamp of offer expiry in milliseconds.
    #[serde(default)]
    pub offer_expires_at_ms: i64,
    /// Offer lifetime in ticks.
    #[serde(default)]
    pub offer_ttl_ticks: u64,
    /// Weighted average execution unit price in cents.
    #[serde(default)]
    pub weighted_average_price_cents: i64,
    /// Slippage versus the best ask in bps.
    #[serde(default)]
    pub slippage_bps: i64,
    /// Offer source tag (`vault_house_retail`).
    #[serde(default)]
    pub offer_source: String,
}

/// Checkout preview response.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[allow(clippy::struct_excessive_bools)]
pub struct CheckoutPreview {
    /// Priced lines.
    pub lines: Vec<CheckoutLineView>,
    /// Structured changes relative to client expectations.
    pub changed_lines: Vec<CheckoutChange>,
    /// Current total in cents.
    pub total_cents: i64,
    /// Expected total supplied by the client, if any.
    pub expected_total_cents: Option<i64>,
    /// Whether the total differs from `expected_total_cents`.
    pub total_changed: bool,
    /// Whether every line is currently available.
    pub all_available: bool,
    /// Buyer Vault Balance in cents.
    pub balance_cents: i64,
    /// Whether Vault Balance covers `total_cents`.
    pub sufficient: bool,
    /// Shortfall in cents when insufficient (0 otherwise).
    pub shortfall_cents: i64,
    /// Total item units requested.
    pub item_count: u64,
    /// Whether `accept_changed` is required before execution.
    pub requires_confirmation: bool,
    /// Offer generation used by the preview.
    #[serde(default)]
    pub offer_generation: u64,
    /// World revision when the offer book was read.
    #[serde(default)]
    pub offer_revision: u64,
    /// Tick when the offer generation expires.
    #[serde(default)]
    pub offer_expires_tick: u64,
    /// Game timestamp of offer expiry in milliseconds.
    #[serde(default)]
    pub offer_expires_at_ms: i64,
    /// Offer lifetime in ticks.
    #[serde(default)]
    pub offer_ttl_ticks: u64,
    /// Offer source tag (`vault_house_retail`).
    #[serde(default)]
    pub offer_source: String,
    /// Optional maximum weighted-average slippage cap in bps.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_slippage_bps: Option<i64>,
}

/// One purchased stack line result.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CheckoutStackResult {
    /// Newly minted buyer stack id.
    pub stack_id: String,
    /// SKU id.
    pub sku: String,
    /// Quantity bought.
    pub qty: u64,
    /// Unit price in cents.
    pub unit_price_cents: i64,
    /// Total line cost in cents.
    pub total_cents: i64,
}

/// Executed checkout result.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CheckoutResult {
    /// Purchased unique instance ids.
    pub purchased_instances: Vec<String>,
    /// Purchased stack lines.
    pub purchased_stacks: Vec<CheckoutStackResult>,
    /// Total charged in cents.
    pub total_cents: i64,
    /// Vault Balance before the purchase.
    #[serde(default)]
    pub balance_before_cents: i64,
    /// Vault Balance after the purchase.
    pub balance_after_cents: i64,
    /// Ledger entry id.
    pub ledger_entry_id: u64,
    /// Purchase unlock timestamp applied to all bought items.
    pub lock_until_ms: i64,
    /// Total units purchased.
    pub item_count: u64,
    /// Human-readable English message.
    pub message: String,
    /// Resolved public label of the counterparty (VAULT730 house).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub counterparty_label: Option<String>,
    /// Signed Vault Balance change for the profile (negative total paid).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub profile_balance_delta_cents: Option<i64>,
    /// Signed Vault Balance change for the house counterparty (positive total
    /// received).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub counterparty_balance_delta_cents: Option<i64>,
    /// Concrete u32 offer ids purchased (unique instances or stack levels).
    #[serde(default)]
    pub purchased_offer_ids: Vec<u32>,
    /// Cash-settlement counterparty account actor id (`vault_treasury`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub counterparty_actor_id: Option<String>,
    /// Cash-settlement counterparty source tag (`vault_house_treasury`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub counterparty_source: Option<String>,
    /// Inventory-offer owner actor id (`vault_retail`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub offer_owner_actor_id: Option<String>,
    /// Inventory-offer owner public label (`VAULT730 Store`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub offer_owner_label: Option<String>,
    /// Inventory-offer source tag (`vault_house_retail`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub offer_source: Option<String>,
}
