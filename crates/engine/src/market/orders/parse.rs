//! Order request parsing, validation and book lookup helpers.

use domain::content::config::MarketConfig;

use crate::error::WorldError;
use crate::market::requests::{MarketOrderSelection, OrderRequest, RequestOrderKind};
use crate::market::state::{OrderKind, OrderSide, TriggerReference};

/// Parsed and basic-validated order request.
#[derive(Debug, Clone)]
pub(crate) struct ParsedOrder {
    pub(crate) kind: RequestOrderKind,
    pub(crate) side: OrderSide,
    pub(crate) sku: String,
    pub(crate) price_cents: Option<i64>,
    pub(crate) qty: u64,
    pub(crate) tip_qty: Option<u64>,
    pub(crate) instance_ids: Option<Vec<String>>,
    pub(crate) max_price_per_unit_cents: Option<i64>,
    pub(crate) min_price_per_unit_cents: Option<i64>,
    pub(crate) stackable: bool,
    pub(crate) quote_id: Option<String>,
    pub(crate) max_slippage_bps: Option<i64>,
    pub(crate) max_price_cents: Option<i64>,
    pub(crate) min_price_cents: Option<i64>,
    pub(crate) trigger_price_cents: Option<i64>,
    pub(crate) trigger_reference: TriggerReference,
    pub(crate) trail_offset_bps: Option<u32>,
    pub(crate) peg_offset_bps: Option<i64>,
    pub(crate) pegged_price_cents: Option<i64>,
}

/// Computes a pegged price in integer cents from the reference price and a
/// signed offset in bps, bounded by `max_offset_bps`.
#[must_use]
pub(crate) fn compute_pegged_price_cents(
    reference_cents: i64,
    offset_bps: i64,
    max_offset_bps: i64,
) -> i64 {
    let cap = max_offset_bps.abs().clamp(0, 10_000);
    let clamped = offset_bps.clamp(-cap, cap);
    let factor = 10_000i64.saturating_add(clamped).clamp(1, 20_000);
    crate::valuation::mul_div_sat(reference_cents.max(1), factor, 10_000).max(1)
}

/// Resolves the effective price limit incorporating optional selection caps.
///
/// # Errors
///
/// Returns [`WorldError::InvalidPrice`] for invalid/missing confirm prices.
pub(crate) fn order_price_limit_with_selection(
    parsed: &ParsedOrder,
    require_confirm: bool,
) -> Result<Option<i64>, WorldError> {
    let base = order_price_limit(parsed, require_confirm)?;
    match parsed.side {
        OrderSide::Buy => Ok(match (base, parsed.max_price_cents) {
            (Some(limit), Some(cap)) => Some(limit.min(cap)),
            (Some(limit), None) => Some(limit),
            (None, Some(cap)) => Some(cap),
            (None, None) => None,
        }),
        OrderSide::Sell => Ok(match (base, parsed.min_price_cents) {
            (Some(limit), Some(floor)) => Some(limit.max(floor)),
            (Some(limit), None) => Some(limit),
            (None, Some(floor)) => Some(floor),
            (None, None) => None,
        }),
    }
}

/// Resolves the effective price limit for a parsed order request.
///
/// # Errors
///
/// Returns [`WorldError::InvalidPrice`] when a market confirm price is
/// missing (with `require_confirm`) or non-positive.
pub(crate) fn order_price_limit(
    parsed: &ParsedOrder,
    require_confirm: bool,
) -> Result<Option<i64>, WorldError> {
    match parsed.kind {
        RequestOrderKind::Limit
        | RequestOrderKind::Iceberg
        | RequestOrderKind::StopLimit
        | RequestOrderKind::Pegged => Ok(parsed.price_cents),
        RequestOrderKind::Stop | RequestOrderKind::TrailingStop => Ok(None),
        RequestOrderKind::Market => {
            let (confirm, field) = match parsed.side {
                OrderSide::Buy => (parsed.max_price_per_unit_cents, "max_price_per_unit_cents"),
                OrderSide::Sell => (parsed.min_price_per_unit_cents, "min_price_per_unit_cents"),
            };
            match confirm {
                Some(value) if value <= 0 => Err(WorldError::InvalidPrice(format!(
                    "{field} must be positive"
                ))),
                Some(value) => Ok(Some(value)),
                None if require_confirm => Err(WorldError::InvalidPrice(format!(
                    "{field} is required for market {} orders",
                    parsed.side.as_str()
                ))),
                None => Ok(None),
            }
        }
    }
}

fn validate_limit_price(price_cents: Option<i64>, qty: u64) -> Result<i64, WorldError> {
    let price = price_cents
        .ok_or_else(|| WorldError::InvalidPrice("price_cents is required".to_string()))?;
    if price <= 0 {
        return Err(WorldError::InvalidPrice(
            "price_cents must be positive".to_string(),
        ));
    }
    if price
        .checked_mul(i64::try_from(qty).unwrap_or(i64::MAX))
        .is_none()
    {
        return Err(WorldError::InvalidPrice(
            "price times quantity overflows".to_string(),
        ));
    }
    Ok(price)
}

fn parse_iceberg_tip(
    market: &MarketConfig,
    qty: u64,
    raw_tip: Option<i64>,
) -> Result<u64, WorldError> {
    if qty < 2 {
        return Err(WorldError::InvalidIceberg(
            "iceberg quantity must be at least 2".to_string(),
        ));
    }
    let tip = match raw_tip {
        Some(raw) if raw <= 0 => {
            return Err(WorldError::InvalidIceberg(
                "tip_qty must be positive".to_string(),
            ));
        }
        Some(raw) => u64::try_from(raw)
            .map_err(|_| WorldError::InvalidIceberg("tip_qty out of range".to_string()))?,
        None => {
            let bps = market.iceberg_default_tip_bps.max(1);
            let numerator = qty.saturating_mul(bps).saturating_add(9_999);
            (numerator / 10_000)
                .max(market.iceberg_min_tip_qty.max(1))
                .max(1)
        }
    };
    if tip == 0 || tip >= qty {
        return Err(WorldError::InvalidIceberg(
            "tip_qty must be at least 1 and smaller than the total quantity".to_string(),
        ));
    }
    Ok(tip)
}

impl crate::world::World {
    pub(crate) fn parse_order_request(
        &self,
        request: &OrderRequest,
    ) -> Result<ParsedOrder, WorldError> {
        self.parse_order_request_with_selection(request, &MarketOrderSelection::default())
    }

    #[allow(clippy::too_many_lines)]
    pub(crate) fn parse_order_request_with_selection(
        &self,
        request: &OrderRequest,
        selection: &MarketOrderSelection,
    ) -> Result<ParsedOrder, WorldError> {
        if selection.max_price_cents.is_some_and(|value| value <= 0)
            || selection.min_price_cents.is_some_and(|value| value <= 0)
        {
            return Err(WorldError::InvalidPrice(
                "selection price cap must be positive".to_string(),
            ));
        }
        if selection.max_slippage_bps.is_some_and(|value| value < 0) {
            return Err(WorldError::InvalidPrice(
                "max_slippage_bps must not be negative".to_string(),
            ));
        }
        let kind = RequestOrderKind::parse(&request.kind)?;
        let side = OrderSide::parse(&request.side)?;
        let sku = request.sku.trim().to_string();
        if sku.is_empty() {
            return Err(WorldError::InvalidSku(String::new()));
        }
        let seed = self.market.require_seed(&sku)?;
        self.ensure_sku_tradable(&sku)?;
        let order_profile = &self.rules.simulation.order_profile;
        match kind {
            RequestOrderKind::Stop | RequestOrderKind::StopLimit => {
                if !(order_profile.advanced_orders_enabled && order_profile.stop_orders_enabled) {
                    return Err(WorldError::InvalidOrderKind(format!(
                        "{} (disabled)",
                        kind.as_str()
                    )));
                }
            }
            RequestOrderKind::TrailingStop => {
                if !(order_profile.advanced_orders_enabled
                    && order_profile.stop_orders_enabled
                    && order_profile.trailing_stop_enabled)
                {
                    return Err(WorldError::InvalidOrderKind(format!(
                        "{} (disabled)",
                        kind.as_str()
                    )));
                }
            }
            RequestOrderKind::Pegged => {
                if !(order_profile.advanced_orders_enabled && order_profile.pegged_orders_enabled) {
                    return Err(WorldError::InvalidOrderKind(format!(
                        "{} (disabled)",
                        kind.as_str()
                    )));
                }
            }
            RequestOrderKind::Limit | RequestOrderKind::Market | RequestOrderKind::Iceberg => {}
        }
        if request.qty <= 0 {
            return Err(WorldError::InvalidQty(
                "quantity must be positive".to_string(),
            ));
        }
        let qty = u64::try_from(request.qty)
            .map_err(|_| WorldError::InvalidQty("quantity out of range".to_string()))?;
        if qty > self.rules.max_order_units.max(1) {
            return Err(WorldError::InvalidQty(format!(
                "quantity exceeds the maximum of {} units per order",
                self.rules.max_order_units.max(1)
            )));
        }
        let price_cents = match kind {
            RequestOrderKind::Limit | RequestOrderKind::Iceberg | RequestOrderKind::StopLimit => {
                Some(validate_limit_price(request.price_cents, qty)?)
            }
            RequestOrderKind::Market | RequestOrderKind::Stop | RequestOrderKind::TrailingStop => {
                if request.price_cents.is_some_and(|price| price < 0) {
                    return Err(WorldError::InvalidPrice(
                        "price_cents must not be negative".to_string(),
                    ));
                }
                None
            }
            RequestOrderKind::Pegged => {
                if request.price_cents.is_some_and(|price| price < 0) {
                    return Err(WorldError::InvalidPrice(
                        "price_cents must not be negative".to_string(),
                    ));
                }
                None
            }
        };
        let trigger_reference =
            TriggerReference::parse(request.trigger_on.as_deref().unwrap_or(""))?;
        let trigger_price_cents = match kind {
            RequestOrderKind::Stop | RequestOrderKind::StopLimit => {
                let trigger = request.trigger_price_cents.ok_or_else(|| {
                    WorldError::InvalidPrice("trigger_price_cents is required".to_string())
                })?;
                if trigger <= 0 {
                    return Err(WorldError::InvalidPrice(
                        "trigger_price_cents must be positive".to_string(),
                    ));
                }
                if trigger
                    .checked_mul(i64::try_from(qty).unwrap_or(i64::MAX))
                    .is_none()
                {
                    return Err(WorldError::InvalidPrice(
                        "trigger price times quantity overflows".to_string(),
                    ));
                }
                Some(trigger)
            }
            _ => {
                if request.trigger_price_cents.is_some() {
                    return Err(WorldError::InvalidPrice(
                        "trigger_price_cents is only valid for stop orders".to_string(),
                    ));
                }
                None
            }
        };
        let trail_offset_bps = if kind == RequestOrderKind::TrailingStop {
            let raw = request.trail_offset_bps.ok_or_else(|| {
                WorldError::InvalidPrice("trail_offset_bps is required".to_string())
            })?;
            if !(1..=10_000).contains(&raw) {
                return Err(WorldError::InvalidPrice(
                    "trail_offset_bps must be within 1..=10000".to_string(),
                ));
            }
            Some(u32::try_from(raw).unwrap_or(10_000))
        } else {
            if request.trail_offset_bps.is_some() {
                return Err(WorldError::InvalidPrice(
                    "trail_offset_bps is only valid for trailing stops".to_string(),
                ));
            }
            None
        };
        let peg_offset_bps = if kind == RequestOrderKind::Pegged {
            let offset = request.peg_offset_bps.ok_or_else(|| {
                WorldError::InvalidPrice("peg_offset_bps is required".to_string())
            })?;
            let cap = i64::try_from(order_profile.max_pegged_offset_bps).unwrap_or(10_000);
            if offset.abs() > cap {
                return Err(WorldError::InvalidPrice(format!(
                    "peg_offset_bps must be within -{cap}..={cap}"
                )));
            }
            Some(offset)
        } else {
            if request.peg_offset_bps.is_some() {
                return Err(WorldError::InvalidPrice(
                    "peg_offset_bps is only valid for pegged orders".to_string(),
                ));
            }
            None
        };
        let pegged_price_cents = if kind == RequestOrderKind::Pegged {
            let reference = self
                .derived_market_state(&sku)
                .map_or(seed.seed_price_cents, |state| state.reference_cents);
            let price = self
                .bounded_pegged_price_cents(
                    &sku,
                    side,
                    reference,
                    peg_offset_bps.unwrap_or(0),
                    i64::try_from(order_profile.max_pegged_offset_bps).unwrap_or(10_000),
                )
                .ok_or_else(|| {
                    WorldError::InvalidPrice(
                        "pegged price cannot be placed within offset bounds without crossing the book"
                            .to_string(),
                    )
                })?;
            Some(price)
        } else {
            None
        };
        let price_cents = if kind == RequestOrderKind::Pegged {
            pegged_price_cents
        } else {
            price_cents
        };
        if request.max_price_per_unit_cents.is_some_and(|v| v <= 0)
            || request.min_price_per_unit_cents.is_some_and(|v| v <= 0)
        {
            return Err(WorldError::InvalidPrice(
                "confirm price must be positive".to_string(),
            ));
        }
        if side == OrderSide::Buy
            && request
                .instance_ids
                .as_ref()
                .is_some_and(|ids| !ids.is_empty())
        {
            return Err(WorldError::InvalidQty(
                "instance_ids are only valid for sell orders".to_string(),
            ));
        }
        let tip_qty = if kind == RequestOrderKind::Iceberg {
            Some(parse_iceberg_tip(&self.rules.market, qty, request.tip_qty)?)
        } else {
            None
        };
        let selected_quote = if let Some(quote_id) = request.quote_id.as_deref() {
            Some(self.validate_liquidity_quote_id(&sku, side, quote_id)?)
        } else {
            None
        };
        if let Some(expected_generation) = selection.expected_generation {
            if !self.liquidity_executable_enabled() {
                return Err(WorldError::MarketQuoteStale {
                    quote_id: request.quote_id.clone().unwrap_or_default(),
                    reason: "liquidity_disabled".to_string(),
                });
            }
            let book = self.liquidity_book(&sku)?;
            let generation = selected_quote
                .as_ref()
                .map_or(book.generation, |quote| quote.generation);
            if generation != expected_generation {
                return Err(WorldError::MarketQuoteStale {
                    quote_id: request.quote_id.clone().unwrap_or_default(),
                    reason: "generation_mismatch".to_string(),
                });
            }
        }
        if let Some(quote) = selected_quote.as_ref() {
            let outside_cap = match side {
                OrderSide::Buy => selection
                    .max_price_cents
                    .is_some_and(|cap| quote.price_cents > cap),
                OrderSide::Sell => selection
                    .min_price_cents
                    .is_some_and(|floor| quote.price_cents < floor),
            };
            if outside_cap {
                return Err(WorldError::MarketQuoteStale {
                    quote_id: quote.quote_id.clone(),
                    reason: "price_limit_exceeded".to_string(),
                });
            }
        }
        Ok(ParsedOrder {
            kind,
            side,
            sku,
            price_cents,
            qty,
            tip_qty,
            instance_ids: request.instance_ids.clone(),
            max_price_per_unit_cents: request.max_price_per_unit_cents,
            min_price_per_unit_cents: request.min_price_per_unit_cents,
            stackable: seed.stackable,
            quote_id: request.quote_id.clone(),
            max_slippage_bps: selection.max_slippage_bps,
            max_price_cents: selection.max_price_cents,
            min_price_cents: selection.min_price_cents,
            trigger_price_cents,
            trigger_reference,
            trail_offset_bps,
            peg_offset_bps,
            pegged_price_cents,
        })
    }

    pub(crate) fn allocate_order_id(&mut self) -> String {
        loop {
            let serial = self.market.next_order_serial;
            self.market.next_order_serial = serial.saturating_add(1);
            let candidate = format!("ord_{serial:08}");
            if !self.market.orders.contains_key(&candidate) {
                return candidate;
            }
        }
    }

    pub(crate) fn open_order_count(&self, owner_id: &str) -> u64 {
        self.market.book_index.open_order_count_for_owner(owner_id)
    }

    pub(crate) fn find_best_maker(
        &self,
        sku: &str,
        opposite_side: OrderSide,
        taker_owner: &str,
        price_limit: Option<i64>,
        taker_promo_sell: bool,
    ) -> Option<String> {
        let levels = self.market.book_index.side_levels(sku, opposite_side)?;
        match opposite_side {
            OrderSide::Sell => {
                for (&price, level) in levels {
                    if price_limit.is_some_and(|limit| price > limit) {
                        break;
                    }
                    if let Some(id) = best_maker_in_level(
                        self,
                        sku,
                        opposite_side,
                        price,
                        level,
                        taker_owner,
                        price_limit,
                        taker_promo_sell,
                    ) {
                        return Some(id);
                    }
                }
            }
            OrderSide::Buy => {
                for (&price, level) in levels.iter().rev() {
                    if price_limit.is_some_and(|limit| price < limit) {
                        break;
                    }
                    if let Some(id) = best_maker_in_level(
                        self,
                        sku,
                        opposite_side,
                        price,
                        level,
                        taker_owner,
                        price_limit,
                        taker_promo_sell,
                    ) {
                        return Some(id);
                    }
                }
            }
        }
        None
    }
}

#[allow(clippy::too_many_arguments)]
fn best_maker_in_level(
    world: &crate::world::World,
    sku: &str,
    opposite_side: OrderSide,
    level_price: i64,
    level: &crate::market::book_index::SideLevel,
    taker_owner: &str,
    price_limit: Option<i64>,
    taker_promo_sell: bool,
) -> Option<String> {
    for queued in &level.orders {
        let Some(order) = world.market.orders.get(&queued.order_id) else {
            continue;
        };
        if order.sku != sku
            || order.side != opposite_side
            || !order.status.is_open()
            || order.remaining_qty == 0
            || order.kind != OrderKind::Limit
            || order.owner_id == taker_owner
        {
            continue;
        }
        let Some(price) = order.price_cents.filter(|price| *price == level_price) else {
            continue;
        };
        let allowed = match (opposite_side, price_limit) {
            (_, None) => true,
            (OrderSide::Sell, Some(limit)) => price <= limit,
            (OrderSide::Buy, Some(limit)) => price >= limit,
        };
        if !allowed {
            continue;
        }
        if opposite_side == OrderSide::Buy
            && world.is_automated_market_actor(&order.owner_id)
            && (taker_promo_sell || price > world.automated_max_buy_price(&order.sku, price))
        {
            continue;
        }
        if opposite_side == OrderSide::Sell
            && world.is_automated_market_actor(taker_owner)
            && world.escrow_touches_promo(&order.escrow)
        {
            continue;
        }
        return Some(order.id.clone());
    }
    None
}
