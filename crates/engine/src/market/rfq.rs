//! Config-gated RFQ / dark-pool block trading (Task T39).
//!
//! Requests are visible to authenticated accounts, quotes remain dark (visible
//! only to the requester and quoting provider) until execution, and execution
//! settles atomically through the standard fill pipeline with OTC tape
//! attribution (`related_ids` carry `rfq_request:*` / `rfq_quote:*` /
//! `rfq_trade:*`) and explicit receipt fields. Disabled config (`rfq.enabled =
//! false`) rejects every operation and never creates state, snapshot fields or
//! API deltas.

use serde::{Deserialize, Serialize};

use domain::enums::{TradePlatform, Venue};

use crate::economy::public_actor_label;
use crate::error::WorldError;
use crate::market::OrderSide;
use crate::market::matching::{SoldUnits, consume_sell_escrow};
use crate::market::settlement::FillParams;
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

impl crate::world::World {
    fn ensure_rfq_enabled(&self) -> Result<(), WorldError> {
        if self.rules.simulation.rfq.enabled {
            Ok(())
        } else {
            Err(WorldError::RfqDisabled)
        }
    }

    fn rfq_request_view(&self, request: &RfqRequest, viewer_id: &str) -> RfqRequestView {
        let mine = request.requester_id == viewer_id;
        let quote_count = if mine {
            self.rfq
                .quotes
                .values()
                .filter(|quote| quote.request_id == request.id && quote.status == "open")
                .count()
        } else {
            0
        };
        RfqRequestView {
            id: request.id.clone(),
            sku: request.sku.clone(),
            side: request.side,
            qty: request.qty,
            price_cents: request.price_cents,
            status: request.status.clone(),
            requester_label: public_actor_label(self, &request.requester_id),
            mine,
            quote_count,
            created_at_ms: request.created_at_ms,
            expires_at_ms: request.expires_at_ms,
        }
    }

    fn rfq_quote_view(&self, quote: &RfqQuote, viewer_id: &str) -> RfqQuoteView {
        let requester = self
            .rfq
            .requests
            .get(&quote.request_id)
            .map_or("Requester", |request| request.requester_id.as_str());
        RfqQuoteView {
            id: quote.id.clone(),
            request_id: quote.request_id.clone(),
            sku: quote.sku.clone(),
            side: quote.side,
            qty: quote.qty,
            price_cents: quote.price_cents,
            status: quote.status.clone(),
            provider_label: public_actor_label(self, &quote.provider_id),
            requester_label: public_actor_label(self, requester),
            mine: quote.provider_id == viewer_id,
            created_at_ms: quote.created_at_ms,
            expires_at_ms: quote.expires_at_ms,
            escrow_cash_cents: quote.escrow.cash_cents,
            escrow_units: quote.escrow.units(),
        }
    }

    fn rfq_trade_view(&self, trade: &RfqTrade) -> RfqTradeView {
        RfqTradeView {
            id: trade.id.clone(),
            request_id: trade.request_id.clone(),
            quote_id: trade.quote_id.clone(),
            sku: trade.sku.clone(),
            qty: trade.qty,
            price_cents: trade.price_cents,
            gross_cents: trade.gross_cents,
            buyer_label: public_actor_label(self, &trade.buyer_id),
            seller_label: public_actor_label(self, &trade.seller_id),
            buyer_fee_cents: trade.buyer_fee_cents,
            seller_fee_cents: trade.seller_fee_cents,
            maker_rebate_cents: trade.maker_rebate_cents,
            tape_id: trade.tape_id,
            trade_id: trade.trade_id,
            executed_at_ms: trade.executed_at_ms,
            attribution: "otc_tape_rfq_receipt".to_string(),
        }
    }

    /// Viewer-scoped RFQ state (requests board, dark quotes only for
    /// participants and executed receipts for participants).
    ///
    /// # Errors
    ///
    /// Returns [`WorldError::RfqDisabled`] when disabled.
    pub fn rfq_view(&self, viewer_id: &str, _now_ms: i64) -> Result<RfqView, WorldError> {
        self.ensure_rfq_enabled()?;
        let mut requests: Vec<&RfqRequest> = self.rfq.requests.values().collect();
        requests.sort_by(|a, b| {
            b.created_at_ms
                .cmp(&a.created_at_ms)
                .then_with(|| b.id.cmp(&a.id))
        });
        let requests = requests
            .into_iter()
            .filter(|request| request.status == "open" || request.requester_id == viewer_id)
            .take(MAX_RFQ_VIEW_REQUESTS)
            .map(|request| self.rfq_request_view(request, viewer_id))
            .collect();
        let mut quotes: Vec<&RfqQuote> = self
            .rfq
            .quotes
            .values()
            .filter(|quote| {
                quote.provider_id == viewer_id
                    || self
                        .rfq
                        .requests
                        .get(&quote.request_id)
                        .is_some_and(|request| request.requester_id == viewer_id)
            })
            .collect();
        quotes.sort_by(|a, b| {
            b.created_at_ms
                .cmp(&a.created_at_ms)
                .then_with(|| b.id.cmp(&a.id))
        });
        let quotes = quotes
            .into_iter()
            .take(MAX_RFQ_VIEW_QUOTES)
            .map(|quote| self.rfq_quote_view(quote, viewer_id))
            .collect();
        let mut trades: Vec<&RfqTrade> = self
            .rfq
            .trades
            .values()
            .filter(|trade| trade.buyer_id == viewer_id || trade.seller_id == viewer_id)
            .collect();
        trades.sort_by(|a, b| {
            b.executed_at_ms
                .cmp(&a.executed_at_ms)
                .then_with(|| b.id.cmp(&a.id))
        });
        let trades = trades
            .into_iter()
            .take(MAX_RFQ_VIEW_TRADES)
            .map(|trade| self.rfq_trade_view(trade))
            .collect();
        Ok(RfqView {
            enabled: true,
            requests,
            quotes,
            trades,
        })
    }

    /// Creates an RFQ request (idempotent per `client_request_id`).
    ///
    /// # Errors
    ///
    /// Returns structured disabled/validation/caps errors.
    #[allow(clippy::too_many_lines)]
    pub fn create_rfq_request(
        &mut self,
        requester_id: &str,
        input: &RfqRequestInput,
        now_ms: i64,
    ) -> Result<RfqRequestView, WorldError> {
        self.ensure_rfq_enabled()?;
        self.ensure_actor_can_act(requester_id)?;
        let client_key = input
            .client_request_id
            .as_deref()
            .map(str::trim)
            .filter(|key| !key.is_empty());
        self.expire_rfq(now_ms);
        // Idempotent replay is resolved before status/cap/market validation
        // so retries remain stable after state or market changes.
        if let Some(key) = client_key
            && let Some(existing) = self.rfq.requests.values().find(|request| {
                request.requester_id == requester_id
                    && request.client_request_id.as_deref() == Some(key)
            })
        {
            let same_sku = existing.sku == input.sku.trim();
            let same_side = OrderSide::parse(&input.side).is_ok_and(|side| side == existing.side);
            let same_qty = input.qty > 0 && u64::try_from(input.qty).ok() == Some(existing.qty);
            let same_price = input.price_cents == Some(existing.price_cents);
            if same_sku && same_side && same_qty && same_price {
                return Ok(self.rfq_request_view(existing, requester_id));
            }
            return Err(WorldError::RfqRuleViolation(
                "client_request_id reused with different request".to_string(),
            ));
        }
        let cfg = self.rules.simulation.rfq.clone();
        let sku = input.sku.trim().to_string();
        if sku.is_empty() {
            return Err(WorldError::InvalidSku(sku));
        }
        self.ensure_sku_tradable(&sku)?;
        let side = OrderSide::parse(&input.side)?;
        if input.qty <= 0 {
            return Err(WorldError::InvalidQty(
                "rfq quantity must be positive".to_string(),
            ));
        }
        let qty = u64::try_from(input.qty)
            .map_err(|_| WorldError::InvalidQty("rfq quantity out of range".to_string()))?;
        if qty < cfg.min_quote_size_units || qty > cfg.max_quote_size_units {
            return Err(WorldError::RfqRuleViolation(format!(
                "quantity must be within {}..={}",
                cfg.min_quote_size_units, cfg.max_quote_size_units
            )));
        }
        let price = input
            .price_cents
            .ok_or_else(|| WorldError::InvalidPrice("rfq price_cents is required".to_string()))?;
        if price <= 0 {
            return Err(WorldError::InvalidPrice(
                "rfq price_cents must be positive".to_string(),
            ));
        }
        let notional = price
            .checked_mul(i64::try_from(qty).unwrap_or(i64::MAX))
            .ok_or_else(|| WorldError::InvalidPrice("rfq notional overflows".to_string()))?;
        if notional > cfg.exposure_cap_cents {
            return Err(WorldError::RfqRuleViolation(format!(
                "notional exceeds exposure cap {}",
                cfg.exposure_cap_cents
            )));
        }
        let open_requests = self
            .rfq
            .requests
            .values()
            .filter(|request| request.requester_id == requester_id && request.status == "open")
            .count();
        if open_requests >= usize::from(cfg.max_open_requests_per_agent) {
            return Err(WorldError::RfqRuleViolation(format!(
                "open rfq request limit reached ({})",
                cfg.max_open_requests_per_agent
            )));
        }
        let id = loop {
            let serial = self.rfq.next_request_serial;
            self.rfq.next_request_serial = serial.saturating_add(1);
            let candidate = format!("rfq_{serial:06}");
            if !self.rfq.requests.contains_key(&candidate) {
                break candidate;
            }
        };
        let tick_ms = self.rules.tick_ms.max(1);
        let ttl_ms = i64::try_from(u64::from(cfg.request_ttl_ticks))
            .unwrap_or(i64::MAX)
            .saturating_mul(tick_ms);
        let created_at_ms = self.world_time_ms;
        let request = RfqRequest {
            id: id.clone(),
            requester_id: requester_id.to_string(),
            sku,
            side,
            qty,
            price_cents: price,
            client_request_id: client_key.map(str::to_string),
            created_at_ms,
            expires_at_ms: created_at_ms.saturating_add(ttl_ms),
            status: "open".to_string(),
            accepted_quote_id: None,
            executed_trade_id: None,
        };
        let view = self.rfq_request_view(&request, requester_id);
        self.rfq.requests.insert(id, request);
        self.prune_rfq_state();
        self.revision = self.revision.saturating_add(1);
        Ok(view)
    }

    /// Cancels an open RFQ request and every open quote beneath it.
    ///
    /// # Errors
    ///
    /// Returns disabled/not-found/not-open errors.
    pub fn cancel_rfq_request(
        &mut self,
        requester_id: &str,
        request_id: &str,
        now_ms: i64,
    ) -> Result<RfqRequestView, WorldError> {
        self.ensure_rfq_enabled()?;
        self.ensure_actor_can_act(requester_id)?;
        self.expire_rfq(now_ms);
        let Some(request) = self.rfq.requests.get(request_id).cloned() else {
            return Err(WorldError::RfqRequestNotFound);
        };
        if request.requester_id != requester_id {
            return Err(WorldError::RfqRequestNotFound);
        }
        if request.status != "open" {
            return Err(WorldError::RfqNotOpen);
        }
        let quote_ids: Vec<String> = self
            .rfq
            .quotes
            .values()
            .filter(|quote| quote.request_id == request_id && quote.status == "open")
            .map(|quote| quote.id.clone())
            .collect();
        for quote_id in quote_ids {
            self.release_rfq_quote(&quote_id, "cancelled", now_ms);
        }
        if let Some(stored) = self.rfq.requests.get_mut(request_id) {
            stored.status = "cancelled".to_string();
        }
        // Build the response view before pruning: the just-cancelled terminal
        // request may itself be evicted when terminal retention is over cap.
        let request = self
            .rfq
            .requests
            .get(request_id)
            .cloned()
            .ok_or(WorldError::RfqRequestNotFound)?;
        let view = self.rfq_request_view(&request, requester_id);
        self.prune_rfq_state();
        self.revision = self.revision.saturating_add(1);
        Ok(view)
    }

    /// Submits a dark quote for an open RFQ request, escrowing the provider's
    /// side atomically.
    ///
    /// # Errors
    ///
    /// Returns structured disabled/validation/caps/escrow errors.
    #[allow(clippy::too_many_lines)]
    pub fn submit_rfq_quote(
        &mut self,
        provider_id: &str,
        request_id: &str,
        input: &RfqQuoteInput,
        now_ms: i64,
    ) -> Result<RfqQuoteView, WorldError> {
        self.ensure_rfq_enabled()?;
        self.ensure_actor_can_act(provider_id)?;
        self.expire_rfq(now_ms);
        let Some(request) = self.rfq.requests.get(request_id).cloned() else {
            return Err(WorldError::RfqRequestNotFound);
        };
        let client_key = input
            .client_quote_id
            .as_deref()
            .map(str::trim)
            .filter(|key| !key.is_empty());
        // Idempotent replay resolves before request-status/market/cap checks
        // and accepts trimmed keys so retries remain stable after fills or
        // reference moves.
        if let Some(key) = client_key
            && let Some(existing) = self.rfq.quotes.values().find(|quote| {
                quote.request_id == request_id
                    && quote.provider_id == provider_id
                    && quote.client_quote_id.as_deref() == Some(key)
            })
        {
            let same_sku = existing.sku == request.sku;
            let same_side = existing.side == request.side.opposite();
            let same_qty = match input.qty {
                Some(raw) => raw > 0 && u64::try_from(raw).ok() == Some(existing.qty),
                None => existing.qty == request.qty,
            };
            let same_price = input.price_cents == Some(existing.price_cents);
            if same_sku && same_side && same_qty && same_price {
                return Ok(self.rfq_quote_view(existing, provider_id));
            }
            return Err(WorldError::RfqRuleViolation(
                "client_quote_id reused with different quote".to_string(),
            ));
        }
        let cfg = self.rules.simulation.rfq.clone();
        if request.status != "open" {
            return Err(WorldError::RfqNotOpen);
        }
        if request.requester_id == provider_id {
            return Err(WorldError::RfqRuleViolation(
                "self-trade quotes are forbidden".to_string(),
            ));
        }
        let quote_side = request.side.opposite();
        let price = input.price_cents.ok_or_else(|| {
            WorldError::InvalidPrice("rfq quote price_cents is required".to_string())
        })?;
        if price <= 0 {
            return Err(WorldError::InvalidPrice(
                "rfq quote price must be positive".to_string(),
            ));
        }
        let qty = match input.qty {
            Some(raw) if raw <= 0 => {
                return Err(WorldError::InvalidQty(
                    "rfq quote quantity must be positive".to_string(),
                ));
            }
            Some(raw) => {
                let raw = u64::try_from(raw)
                    .map_err(|_| WorldError::InvalidQty("rfq quantity out of range".to_string()))?;
                if raw != request.qty {
                    return Err(WorldError::RfqRuleViolation(
                        "quote quantity must equal request quantity".to_string(),
                    ));
                }
                raw
            }
            None => request.qty,
        };
        if qty < cfg.min_quote_size_units || qty > cfg.max_quote_size_units {
            return Err(WorldError::RfqRuleViolation(format!(
                "quantity must be within {}..={}",
                cfg.min_quote_size_units, cfg.max_quote_size_units
            )));
        }
        let gross = price
            .checked_mul(i64::try_from(qty).unwrap_or(i64::MAX))
            .ok_or_else(|| WorldError::InvalidPrice("rfq notional overflows".to_string()))?;
        if gross > cfg.exposure_cap_cents {
            return Err(WorldError::RfqRuleViolation(format!(
                "notional exceeds exposure cap {}",
                cfg.exposure_cap_cents
            )));
        }
        // Respect the request's limit price.
        let limit_ok = match request.side {
            OrderSide::Buy => price <= request.price_cents,
            OrderSide::Sell => price >= request.price_cents,
        };
        if !limit_ok {
            return Err(WorldError::RfqRuleViolation(
                "quote price violates request limit price".to_string(),
            ));
        }
        // Price improvement band around reference.
        let reference = self
            .derived_market_state(&request.sku)
            .map(|state| state.reference_cents.max(1))
            .map_err(|_| WorldError::InvalidSku(request.sku.clone()))?;
        let cap = i64::try_from(cfg.price_improvement_cap_bps).unwrap_or(0);
        let min_price = crate::valuation::mul_div_sat(reference, 10_000 - cap, 10_000).max(1);
        let max_price =
            crate::valuation::mul_div_sat(reference, 10_000 + cap, 10_000).max(min_price);
        if price < min_price || price > max_price {
            return Err(WorldError::RfqRuleViolation(format!(
                "quote price must stay within {min_price}..={max_price} cents around reference"
            )));
        }
        if self.rfq.quotes.values().any(|quote| {
            quote.request_id == request_id
                && quote.provider_id == provider_id
                && quote.status == "open"
        }) {
            return Err(WorldError::RfqRuleViolation(
                "provider already has an open quote for this request".to_string(),
            ));
        }
        let quote_count = self
            .rfq
            .quotes
            .values()
            .filter(|quote| quote.request_id == request_id && quote.status == "open")
            .count();
        if quote_count >= usize::from(cfg.max_quotes_per_request) {
            return Err(WorldError::RfqRuleViolation(format!(
                "quote limit reached ({})",
                cfg.max_quotes_per_request
            )));
        }
        let quote_id = loop {
            let serial = self.rfq.next_quote_serial;
            self.rfq.next_quote_serial = serial.saturating_add(1);
            let candidate = format!("rfqq_{serial:06}");
            if !self.rfq.quotes.contains_key(&candidate) {
                break candidate;
            }
        };
        let stackable = self
            .catalog
            .sku(&request.sku)
            .is_some_and(|meta| meta.stackable);
        let mut escrow = OrderEscrow::default();
        if quote_side == OrderSide::Sell {
            let plan = self.plan_sell_for(
                TradePlatform::NonMarket,
                provider_id,
                &request.sku,
                stackable,
                qty,
                None,
            )?;
            match plan {
                crate::inventory::SellPlan::Instances(ids) => {
                    let marker = format!("rfq:{quote_id}");
                    self.set_instances_escrow(&ids, Some(&marker));
                    escrow.instance_ids = ids;
                }
                crate::inventory::SellPlan::Stacks(takes) => {
                    let lots = self.apply_stack_plan(provider_id, &request.sku, &takes)?;
                    escrow.stack_lots = lots;
                }
            }
        } else {
            self.lock_cash_escrow(
                provider_id,
                gross,
                Some(quote_id.clone()),
                "RFQ quote escrow",
                now_ms,
            )?;
            escrow.cash_cents = gross;
        }
        let created_at_ms = self.world_time_ms;
        let quote = RfqQuote {
            id: quote_id.clone(),
            request_id: request_id.to_string(),
            provider_id: provider_id.to_string(),
            sku: request.sku.clone(),
            side: quote_side,
            qty,
            price_cents: price,
            client_quote_id: client_key.map(str::to_string),
            created_at_ms,
            expires_at_ms: request.expires_at_ms,
            status: "open".to_string(),
            escrow,
            executed_trade_id: None,
        };
        let view = self.rfq_quote_view(&quote, provider_id);
        self.rfq.quotes.insert(quote_id, quote);
        self.prune_rfq_state();
        self.revision = self.revision.saturating_add(1);
        Ok(view)
    }

    /// Cancels an open quote and releases the provider's escrow.
    ///
    /// # Errors
    ///
    /// Returns disabled/not-found/not-open errors.
    pub fn cancel_rfq_quote(
        &mut self,
        provider_id: &str,
        quote_id: &str,
        now_ms: i64,
    ) -> Result<RfqQuoteView, WorldError> {
        self.ensure_rfq_enabled()?;
        self.ensure_actor_can_act(provider_id)?;
        self.expire_rfq(now_ms);
        let Some(quote) = self.rfq.quotes.get(quote_id).cloned() else {
            return Err(WorldError::RfqQuoteNotFound);
        };
        if quote.provider_id != provider_id {
            return Err(WorldError::RfqQuoteNotFound);
        }
        if quote.status != "open" {
            return Err(WorldError::RfqNotOpen);
        }
        self.release_rfq_quote(quote_id, "cancelled", now_ms);
        // Build the response view before pruning: the just-cancelled terminal
        // quote may itself be evicted when terminal retention is over cap.
        let quote = self
            .rfq
            .quotes
            .get(quote_id)
            .cloned()
            .ok_or(WorldError::RfqQuoteNotFound)?;
        let view = self.rfq_quote_view(&quote, provider_id);
        self.prune_rfq_state();
        self.revision = self.revision.saturating_add(1);
        Ok(view)
    }

    /// Cancels/releases every open RFQ request or quote involving `profile_id`
    /// before retirement/purge so escrow cannot be double-released or stranded.
    pub(crate) fn cleanup_rfq_for_profile(&mut self, profile_id: &str, now_ms: i64) -> bool {
        let mut changed = false;
        let provider_quotes: Vec<String> = self
            .rfq
            .quotes
            .values()
            .filter(|quote| quote.provider_id == profile_id && quote.status == "open")
            .map(|quote| quote.id.clone())
            .collect();
        for quote_id in provider_quotes {
            self.release_rfq_quote(&quote_id, "cancelled", now_ms);
            changed = true;
        }
        let request_ids: Vec<String> = self
            .rfq
            .requests
            .values()
            .filter(|request| request.requester_id == profile_id && request.status == "open")
            .map(|request| request.id.clone())
            .collect();
        for request_id in request_ids {
            let quote_ids: Vec<String> = self
                .rfq
                .quotes
                .values()
                .filter(|quote| quote.request_id == request_id && quote.status == "open")
                .map(|quote| quote.id.clone())
                .collect();
            for quote_id in quote_ids {
                self.release_rfq_quote(&quote_id, "cancelled", now_ms);
            }
            if let Some(request) = self.rfq.requests.get_mut(&request_id) {
                request.status = "cancelled".to_string();
            }
            changed = true;
        }
        changed
    }

    /// Whether any open RFQ request/quote still references `profile_id`.
    #[must_use]
    pub(crate) fn has_open_rfq_for_profile(&self, profile_id: &str) -> bool {
        self.rfq
            .requests
            .values()
            .any(|request| request.requester_id == profile_id && request.status == "open")
            || self.rfq.quotes.values().any(|quote| {
                quote.status == "open"
                    && (quote.provider_id == profile_id
                        || self
                            .rfq
                            .requests
                            .get(&quote.request_id)
                            .is_some_and(|request| request.requester_id == profile_id))
            })
    }

    /// Removes private RFQ records referencing a purged profile while keeping
    /// unrelated participants' state intact.
    pub(crate) fn purge_rfq_profile_state(&mut self, profile_id: &str) {
        let request_ids: std::collections::BTreeSet<String> = self
            .rfq
            .requests
            .values()
            .filter(|request| request.requester_id == profile_id)
            .map(|request| request.id.clone())
            .collect();
        self.rfq.quotes.retain(|_, quote| {
            quote.provider_id != profile_id && !request_ids.contains(&quote.request_id)
        });
        self.rfq
            .requests
            .retain(|_, request| request.requester_id != profile_id);
        self.rfq
            .trades
            .retain(|_, trade| trade.buyer_id != profile_id && trade.seller_id != profile_id);
    }

    pub(crate) fn release_rfq_quote(&mut self, quote_id: &str, status: &str, now_ms: i64) {
        let Some(mut quote) = self.rfq.quotes.get(quote_id).cloned() else {
            return;
        };
        let mut escrow = std::mem::take(&mut quote.escrow);
        if !escrow.instance_ids.is_empty() {
            let ids = std::mem::take(&mut escrow.instance_ids);
            self.set_instances_escrow(&ids, None);
        }
        if !escrow.stack_lots.is_empty() {
            let lots = std::mem::take(&mut escrow.stack_lots);
            self.return_stack_lots(&quote.provider_id, &lots, "rfq");
        }
        if escrow.cash_cents > 0 {
            let amount = escrow.cash_cents;
            self.release_cash_escrow(
                &quote.provider_id,
                amount,
                Some(quote_id.to_string()),
                "RFQ quote escrow refund",
                now_ms,
            );
        }
        if let Some(stored) = self.rfq.quotes.get_mut(quote_id) {
            stored.status = status.to_string();
            stored.escrow = OrderEscrow::default();
        }
    }

    /// Expires open requests/quotes past TTL, releasing escrow atomically.
    pub fn expire_rfq(&mut self, now_ms: i64) {
        if !self.rules.simulation.rfq.enabled {
            return;
        }
        if self.rfq.requests.is_empty() && self.rfq.quotes.is_empty() {
            return;
        }
        let now = self.world_time_ms;
        let expired_requests: Vec<String> = self
            .rfq
            .requests
            .values()
            .filter(|request| request.status == "open" && now >= request.expires_at_ms)
            .map(|request| request.id.clone())
            .collect();
        for request_id in expired_requests {
            let quote_ids: Vec<String> = self
                .rfq
                .quotes
                .values()
                .filter(|quote| quote.request_id == request_id && quote.status == "open")
                .map(|quote| quote.id.clone())
                .collect();
            for quote_id in quote_ids {
                self.release_rfq_quote(&quote_id, "expired", now_ms);
            }
            if let Some(stored) = self.rfq.requests.get_mut(&request_id) {
                stored.status = "expired".to_string();
            }
        }
        let expired_quotes: Vec<String> = self
            .rfq
            .quotes
            .values()
            .filter(|quote| quote.status == "open" && now >= quote.expires_at_ms)
            .map(|quote| quote.id.clone())
            .collect();
        for quote_id in expired_quotes {
            self.release_rfq_quote(&quote_id, "expired", now_ms);
        }
        self.prune_rfq_state();
    }

    /// Deterministically prunes oldest terminal RFQ records to bounded
    /// retention caps while preserving open requests/quotes and escrow refs.
    pub fn prune_rfq_state(&mut self) {
        let excess_requests = self.rfq.requests.len().saturating_sub(MAX_RFQ_REQUESTS);
        if excess_requests > 0 {
            let open_quote_requests: std::collections::BTreeSet<String> = self
                .rfq
                .quotes
                .values()
                .filter(|quote| quote.status == "open")
                .map(|quote| quote.request_id.clone())
                .collect();
            let mut terminal: Vec<(i64, String)> = self
                .rfq
                .requests
                .values()
                .filter(|request| {
                    request.status != "open" && !open_quote_requests.contains(&request.id)
                })
                .map(|request| (request.created_at_ms, request.id.clone()))
                .collect();
            terminal.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
            let mut removed_requests = Vec::new();
            for (_, id) in terminal.into_iter().take(excess_requests) {
                if self.rfq.requests.remove(&id).is_some() {
                    removed_requests.push(id);
                }
            }
            if !removed_requests.is_empty() {
                let removable_quotes: Vec<String> = self
                    .rfq
                    .quotes
                    .values()
                    .filter(|quote| {
                        removed_requests.contains(&quote.request_id)
                            && quote.status != "open"
                            && quote.escrow.is_empty()
                    })
                    .map(|quote| quote.id.clone())
                    .collect();
                for quote_id in removable_quotes {
                    self.rfq.quotes.remove(&quote_id);
                }
            }
        }
        let excess_quotes = self.rfq.quotes.len().saturating_sub(MAX_RFQ_QUOTES);
        if excess_quotes > 0 {
            let mut terminal: Vec<(i64, String)> = self
                .rfq
                .quotes
                .values()
                .filter(|quote| quote.status != "open" && quote.escrow.is_empty())
                .map(|quote| (quote.created_at_ms, quote.id.clone()))
                .collect();
            terminal.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
            for (_, id) in terminal.into_iter().take(excess_quotes) {
                self.rfq.quotes.remove(&id);
            }
        }
        let excess_trades = self.rfq.trades.len().saturating_sub(MAX_RFQ_TRADES);
        if excess_trades > 0 {
            let mut oldest: Vec<(i64, String)> = self
                .rfq
                .trades
                .values()
                .map(|trade| (trade.executed_at_ms, trade.id.clone()))
                .collect();
            oldest.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
            for (_, id) in oldest.into_iter().take(excess_trades) {
                self.rfq.trades.remove(&id);
            }
        }
    }

    /// Accepts a dark quote by the request's requester and settles atomically
    /// through the public fill pipeline with OTC venue tape attribution.
    ///
    /// # Errors
    ///
    /// Returns structured disabled/not-found/not-open/escrow errors.
    #[allow(clippy::too_many_lines)]
    pub fn accept_rfq_quote(
        &mut self,
        requester_id: &str,
        quote_id: &str,
        now_ms: i64,
    ) -> Result<RfqExecutionOutcome, WorldError> {
        self.ensure_rfq_enabled()?;
        self.ensure_actor_can_act(requester_id)?;
        self.expire_rfq(now_ms);
        let mut trial = self.clone();
        trial.tick_in_progress = false;
        trial.tick_safe_mode = false;
        let outcome = trial.accept_rfq_quote_inner(requester_id, quote_id, now_ms)?;
        *self = trial;
        self.revision = self.revision.saturating_add(1);
        Ok(outcome)
    }

    #[allow(clippy::too_many_lines)]
    fn accept_rfq_quote_inner(
        &mut self,
        requester_id: &str,
        quote_id: &str,
        now_ms: i64,
    ) -> Result<RfqExecutionOutcome, WorldError> {
        let quote = self
            .rfq
            .quotes
            .get(quote_id)
            .cloned()
            .ok_or(WorldError::RfqQuoteNotFound)?;
        let request = self
            .rfq
            .requests
            .get(&quote.request_id)
            .cloned()
            .ok_or(WorldError::RfqRequestNotFound)?;
        if request.requester_id != requester_id {
            return Err(WorldError::RfqQuoteNotFound);
        }
        if quote.status != "open" || request.status != "open" {
            return Err(WorldError::RfqNotOpen);
        }
        if self.world_time_ms >= request.expires_at_ms || self.world_time_ms >= quote.expires_at_ms
        {
            return Err(WorldError::RfqNotOpen);
        }
        let trade_serial = self.rfq.next_trade_serial;
        let rfq_trade_id = format!("rfqt_{trade_serial:06}");
        let qty = quote.qty;
        let price = quote.price_cents;
        let gross = price.saturating_mul(i64::try_from(qty).unwrap_or(i64::MAX));
        let (buyer_id, seller_id, maker_buy) = match request.side {
            OrderSide::Buy => (requester_id.to_string(), quote.provider_id.clone(), false),
            OrderSide::Sell => (quote.provider_id.clone(), requester_id.to_string(), true),
        };
        let sold_units = if maker_buy {
            // Requester sells; plan and detach their units now (atomic trial).
            let stackable = self
                .catalog
                .sku(&request.sku)
                .is_some_and(|meta| meta.stackable);
            let plan = self.plan_sell_for(
                TradePlatform::NonMarket,
                requester_id,
                &request.sku,
                stackable,
                qty,
                None,
            )?;
            match plan {
                crate::inventory::SellPlan::Instances(ids) => SoldUnits::Instances(ids),
                crate::inventory::SellPlan::Stacks(takes) => {
                    let lots = self.apply_stack_plan(requester_id, &request.sku, &takes)?;
                    SoldUnits::Lots(lots)
                }
            }
        } else {
            let mut escrow = quote.escrow.clone();
            consume_sell_escrow(&mut escrow, qty)?
        };
        let related_ids = vec![
            format!("rfq_request:{}", request.id),
            format!("rfq_quote:{}", quote.id),
            format!("rfq_trade:{rfq_trade_id}"),
        ];
        let fill = self.settle_fill(
            &FillParams {
                buyer_id: &buyer_id,
                seller_id: &seller_id,
                sku: &request.sku,
                qty,
                unit_price_cents: price,
                gross_cents: gross,
                side: request.side,
                order_id: None,
                maker_order_id: None,
                maker_buy,
                related_ids,
                now_ms,
                venue: Venue::Otc,
            },
            sold_units,
        )?;
        // Release every sibling open quote for this request atomically so its
        // provider escrow cannot remain stranded after another quote fills.
        let sibling_quote_ids: Vec<String> = self
            .rfq
            .quotes
            .values()
            .filter(|quote| {
                quote.request_id == request.id && quote.id != quote_id && quote.status == "open"
            })
            .map(|quote| quote.id.clone())
            .collect();
        for sibling_id in sibling_quote_ids {
            self.release_rfq_quote(&sibling_id, "cancelled", now_ms);
        }
        // Mark request/quote terminal and clear escrow bookkeeping.
        if let Some(stored_request) = self.rfq.requests.get_mut(&request.id) {
            stored_request.status = "filled".to_string();
            stored_request.accepted_quote_id = Some(quote.id.clone());
            stored_request.executed_trade_id = Some(rfq_trade_id.clone());
        }
        if let Some(stored_quote) = self.rfq.quotes.get_mut(quote_id) {
            stored_quote.status = "executed".to_string();
            stored_quote.executed_trade_id = Some(rfq_trade_id.clone());
            stored_quote.escrow = OrderEscrow::default();
        }
        self.rfq.next_trade_serial = trade_serial.saturating_add(1);
        let trade = RfqTrade {
            id: rfq_trade_id.clone(),
            request_id: request.id.clone(),
            quote_id: quote.id.clone(),
            sku: request.sku.clone(),
            qty,
            price_cents: price,
            gross_cents: gross,
            buyer_id,
            seller_id,
            buyer_fee_cents: fill.buyer_fee_cents,
            seller_fee_cents: fill.seller_fee_cents,
            maker_rebate_cents: fill.maker_rebate_cents,
            tape_id: fill.tape_id,
            trade_id: fill.trade_id,
            executed_at_ms: self.world_time_ms,
        };
        let trade_view = self.rfq_trade_view(&trade);
        self.rfq.trades.insert(rfq_trade_id, trade);
        self.prune_rfq_state();
        Ok(RfqExecutionOutcome {
            trade: trade_view,
            fill,
        })
    }
}
