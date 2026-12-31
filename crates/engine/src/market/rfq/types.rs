use serde::{Deserialize, Serialize};

use crate::market::OrderSide;
use crate::market::state::OrderEscrow;
use crate::market::views::TradeView;

/// Maximum requests returned in one RFQ view payload.
pub const MAX_RFQ_VIEW_REQUESTS: usize = 100;
/// Maximum quotes returned in one RFQ view payload.
pub const MAX_RFQ_VIEW_QUOTES: usize = 100;
/// Maximum executed trades returned in one RFQ view payload.
pub const MAX_RFQ_VIEW_TRADES: usize = 100;
/// Retention cap on persisted RFQ requests (open requests are never pruned;
/// oldest terminal requests and their terminal quotes are evicted first).
pub const MAX_RFQ_REQUESTS: usize = 32;
/// Retention cap on persisted RFQ quotes (open/escrowed quotes preserved).
pub const MAX_RFQ_QUOTES: usize = 64;
/// Retention cap on persisted executed RFQ trade receipts (oldest evicted).
pub const MAX_RFQ_TRADES: usize = 32;

const fn serial_one() -> u64 {
    1
}

fn default_open() -> String {
    "open".to_string()
}

/// One persisted RFQ request.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RfqRequest {
    /// Deterministic request id (`rfq_000001`).
    pub id: String,
    /// Requesting account actor id.
    pub requester_id: String,
    /// Target SKU.
    pub sku: String,
    /// Requester side (`buy` or `sell`).
    pub side: OrderSide,
    /// Requested quantity in units.
    pub qty: u64,
    /// Requester limit price in cents (max buy / min sell).
    pub price_cents: i64,
    /// Optional caller idempotency key.
    #[serde(default)]
    pub client_request_id: Option<String>,
    /// Creation world time in game milliseconds.
    pub created_at_ms: i64,
    /// Expiry world time in game milliseconds.
    pub expires_at_ms: i64,
    /// `open`, `filled`, `cancelled` or `expired`.
    #[serde(default = "default_open")]
    pub status: String,
    /// Executed quote id when filled.
    #[serde(default)]
    pub accepted_quote_id: Option<String>,
    /// Executed trade id when filled.
    #[serde(default)]
    pub executed_trade_id: Option<String>,
}

/// One persisted dark RFQ quote with provider-side escrow.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RfqQuote {
    /// Deterministic quote id (`rfqq_000001`).
    pub id: String,
    /// Parent request id.
    pub request_id: String,
    /// Quoting provider actor id.
    pub provider_id: String,
    /// Target SKU.
    pub sku: String,
    /// Provider side (`buy` or `sell`, opposite the request side).
    pub side: OrderSide,
    /// Quoted quantity in units.
    pub qty: u64,
    /// Quoted unit price in cents.
    pub price_cents: i64,
    /// Optional caller idempotency key.
    #[serde(default)]
    pub client_quote_id: Option<String>,
    /// Creation world time in game milliseconds.
    pub created_at_ms: i64,
    /// Expiry world time in game milliseconds.
    pub expires_at_ms: i64,
    /// `open`, `executed`, `cancelled` or `expired`.
    #[serde(default = "default_open")]
    pub status: String,
    /// Provider-side escrow (items for sells, cash for buys).
    #[serde(default)]
    pub escrow: OrderEscrow,
    /// Executed trade id when executed.
    #[serde(default)]
    pub executed_trade_id: Option<String>,
}

/// One persisted executed RFQ trade record and receipt attribution.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RfqTrade {
    /// Deterministic RFQ trade id (`rfqt_000001`).
    pub id: String,
    /// Source request id.
    pub request_id: String,
    /// Executed quote id.
    pub quote_id: String,
    /// Target SKU.
    pub sku: String,
    /// Traded quantity in units.
    pub qty: u64,
    /// Unit price in cents.
    pub price_cents: i64,
    /// Gross notional in cents.
    pub gross_cents: i64,
    /// Buyer actor id.
    pub buyer_id: String,
    /// Seller actor id.
    pub seller_id: String,
    /// Buyer fee in cents.
    #[serde(default)]
    pub buyer_fee_cents: i64,
    /// Seller fee in cents.
    #[serde(default)]
    pub seller_fee_cents: i64,
    /// House-funded maker rebate in cents.
    #[serde(default)]
    pub maker_rebate_cents: i64,
    /// Global Tape entry id.
    pub tape_id: u64,
    /// Internal trade id.
    pub trade_id: u64,
    /// Execution world time in game milliseconds.
    pub executed_at_ms: i64,
}

/// Persisted RFQ state (omitted from snapshots while empty/disabled).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RfqState {
    /// Requests keyed by id.
    #[serde(default)]
    pub requests: std::collections::BTreeMap<String, RfqRequest>,
    /// Quotes keyed by id.
    #[serde(default)]
    pub quotes: std::collections::BTreeMap<String, RfqQuote>,
    /// Executed trades keyed by id.
    #[serde(default)]
    pub trades: std::collections::BTreeMap<String, RfqTrade>,
    /// Next request serial.
    #[serde(default = "serial_one")]
    pub next_request_serial: u64,
    /// Next quote serial.
    #[serde(default = "serial_one")]
    pub next_quote_serial: u64,
    /// Next trade serial.
    #[serde(default = "serial_one")]
    pub next_trade_serial: u64,
}

impl Default for RfqState {
    fn default() -> Self {
        Self {
            requests: std::collections::BTreeMap::new(),
            quotes: std::collections::BTreeMap::new(),
            trades: std::collections::BTreeMap::new(),
            next_request_serial: 1,
            next_quote_serial: 1,
            next_trade_serial: 1,
        }
    }
}

impl RfqState {
    /// Whether no RFQ state exists (disabled or never used).
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.requests.is_empty() && self.quotes.is_empty() && self.trades.is_empty()
    }
}

/// Request body for creating an RFQ request.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RfqRequestInput {
    /// Target SKU.
    #[serde(default)]
    pub sku: String,
    /// Requester side (`buy` or `sell`).
    #[serde(default)]
    pub side: String,
    /// Quantity in units.
    #[serde(default)]
    pub qty: i64,
    /// Limit price in cents (max buy / min sell).
    #[serde(default)]
    pub price_cents: Option<i64>,
    /// Optional idempotency key per requester.
    #[serde(default)]
    pub client_request_id: Option<String>,
}

/// Request body for submitting a dark RFQ quote.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RfqQuoteInput {
    /// Quoted unit price in cents.
    #[serde(default)]
    pub price_cents: Option<i64>,
    /// Optional quantity (must match the request quantity when supplied).
    #[serde(default)]
    pub qty: Option<i64>,
    /// Optional idempotency key per provider/request.
    #[serde(default)]
    pub client_quote_id: Option<String>,
}

/// Viewer-scoped RFQ request view.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RfqRequestView {
    /// Request id.
    pub id: String,
    /// SKU id.
    pub sku: String,
    /// Requester side.
    pub side: OrderSide,
    /// Quantity.
    pub qty: u64,
    /// Limit price in cents.
    pub price_cents: i64,
    /// Request status.
    pub status: String,
    /// Requester public label.
    pub requester_label: String,
    /// Whether the viewer owns this request.
    pub mine: bool,
    /// Visible quote count (only populated for the requester/participants).
    #[serde(default)]
    pub quote_count: usize,
    /// Creation world time.
    pub created_at_ms: i64,
    /// Expiry world time.
    pub expires_at_ms: i64,
}

/// Viewer-scoped dark RFQ quote view.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RfqQuoteView {
    /// Quote id.
    pub id: String,
    /// Parent request id.
    pub request_id: String,
    /// SKU id.
    pub sku: String,
    /// Provider side.
    pub side: OrderSide,
    /// Quantity.
    pub qty: u64,
    /// Unit price in cents.
    pub price_cents: i64,
    /// Quote status.
    pub status: String,
    /// Provider public label.
    pub provider_label: String,
    /// Requesting account public label.
    pub requester_label: String,
    /// Whether the viewer is the quoting provider.
    pub mine: bool,
    /// Creation world time.
    pub created_at_ms: i64,
    /// Expiry world time.
    pub expires_at_ms: i64,
    /// Escrowed cash in cents (for provider buy quotes).
    pub escrow_cash_cents: i64,
    /// Escrowed units (for provider sell quotes).
    pub escrow_units: u64,
}

/// Viewer-scoped executed RFQ trade receipt.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RfqTradeView {
    /// RFQ trade id.
    pub id: String,
    /// Source request id.
    pub request_id: String,
    /// Executed quote id.
    pub quote_id: String,
    /// SKU id.
    pub sku: String,
    /// Quantity.
    pub qty: u64,
    /// Unit price in cents.
    pub price_cents: i64,
    /// Gross notional in cents.
    pub gross_cents: i64,
    /// Buyer public label.
    pub buyer_label: String,
    /// Seller public label.
    pub seller_label: String,
    /// Buyer fee in cents.
    pub buyer_fee_cents: i64,
    /// Seller fee in cents.
    pub seller_fee_cents: i64,
    /// Maker rebate in cents.
    pub maker_rebate_cents: i64,
    /// Global Tape entry id.
    pub tape_id: u64,
    /// Internal trade id.
    pub trade_id: u64,
    /// Execution world time.
    pub executed_at_ms: i64,
    /// Public attribution policy tag.
    pub attribution: String,
}

/// Complete viewer-scoped RFQ view payload.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RfqView {
    /// Whether RFQ is enabled.
    pub enabled: bool,
    /// Visible requests (open board + viewer history, bounded).
    pub requests: Vec<RfqRequestView>,
    /// Visible quotes (viewer as requester or provider, bounded).
    pub quotes: Vec<RfqQuoteView>,
    /// Visible executed trade receipts for the viewer (bounded).
    pub trades: Vec<RfqTradeView>,
}

/// Result of accepting a dark quote.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RfqExecutionOutcome {
    /// Executed trade receipt view.
    pub trade: RfqTradeView,
    /// Public fill view (also recorded on the Global Tape under OTC venue).
    pub fill: TradeView,
}
