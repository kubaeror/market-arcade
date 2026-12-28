//! Transient incoming-order state used during matching and finalization.

use crate::market::requests::RequestOrderKind;
use crate::market::state::{OrderEscrow, OrderSide};

pub(crate) struct TakerState {
    pub(crate) order_id: String,
    pub(crate) owner_id: String,
    pub(crate) sku: String,
    pub(crate) side: OrderSide,
    pub(crate) kind: RequestOrderKind,
    pub(crate) price_cents: Option<i64>,
    pub(crate) qty: u64,
    pub(crate) tip_qty: Option<u64>,
    pub(crate) iceberg_id: Option<String>,
    pub(crate) remaining_qty: u64,
    pub(crate) filled_qty: u64,
    pub(crate) filled_notional_cents: i64,
    pub(crate) escrow: OrderEscrow,
    pub(crate) peg_offset_bps: Option<i64>,
}
