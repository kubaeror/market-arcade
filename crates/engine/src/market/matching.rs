//! Price-time matching simulation and iceberg refill helpers.

use crate::error::WorldError;
use crate::inventory::StackLot;
use crate::market::state::{
    IcebergStatus, MarketState, Order, OrderEscrow, OrderKind, OrderSide, OrderStatus,
};

/// One simulated fill against a resting maker order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SimFill {
    /// Resting maker order id (synthetic refills reuse the parent order id).
    pub maker_order_id: String,
    /// Maker owner id.
    pub maker_owner_id: String,
    /// Execution price (resting price) in cents.
    pub price_cents: i64,
    /// Fill quantity.
    pub qty: u64,
}

/// Result of simulating a match against the current book without mutation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SimMatch {
    /// Simulated fills in execution order.
    pub fills: Vec<SimFill>,
    /// Total filled quantity.
    pub filled_qty: u64,
    /// Remaining taker quantity.
    pub remaining_qty: u64,
    /// Sum of fill notionals at resting prices.
    pub gross_cents: i64,
    /// Best opposite resting price before walking.
    pub best_price_cents: Option<i64>,
    /// Whether at least one crossed order was skipped because it belongs to
    /// the same owner.
    pub skipped_own: bool,
}

#[derive(Debug, Clone)]
struct VirtualOrder {
    order_id: String,
    owner_id: String,
    price_cents: i64,
    seq: u64,
    remaining_qty: u64,
    iceberg_id: Option<String>,
    hidden_qty: u64,
    tip_qty: u64,
}

fn price_allowed(taker_side: OrderSide, price_cents: i64, limit: Option<i64>) -> bool {
    match (taker_side, limit) {
        (_, None) => true,
        (OrderSide::Buy, Some(max)) => price_cents <= max,
        (OrderSide::Sell, Some(min)) => price_cents >= min,
    }
}

fn better_price(taker_side: OrderSide, candidate: i64, current: i64) -> bool {
    match taker_side {
        OrderSide::Buy => candidate < current,
        OrderSide::Sell => candidate > current,
    }
}

#[allow(clippy::too_many_arguments)]
fn collect_virtual_orders(
    market: &MarketState,
    world: Option<&crate::world::World>,
    sku: &str,
    taker_side: OrderSide,
    taker_owner: &str,
    price_limit: Option<i64>,
    taker_promo_sell: bool,
) -> (Vec<VirtualOrder>, bool) {
    let opposite = taker_side.opposite();
    let mut entries = Vec::new();
    let mut skipped_own = false;
    for order in market.orders.values() {
        if order.sku != sku
            || order.side != opposite
            || !order.status.is_open()
            || order.remaining_qty == 0
            || order.kind != OrderKind::Limit
        {
            continue;
        }
        let Some(price) = order.price_cents else {
            continue;
        };
        if !price_allowed(taker_side, price, price_limit) {
            continue;
        }
        if order.owner_id == taker_owner {
            skipped_own = true;
            continue;
        }
        // Backed MM buys never fill against promo-tagged taker lots/instances
        // (persistent marker, including after promo/overhang expiry), and an
        // overpriced automated bid above the current promo-aware cap is
        // skipped even if a promo was created without an immediate requote.
        if let Some(world) = world
            && opposite == OrderSide::Buy
            && world.is_automated_market_actor(&order.owner_id)
            && (taker_promo_sell || price > world.promo_aware_max_buy_price(&order.sku, price))
        {
            continue;
        }
        // A-1: automated taker buy orders also never lift a resting sell
        // whose escrow carries promo-purchased units.
        if let Some(world) = world
            && taker_side == OrderSide::Buy
            && world.is_automated_market_actor(taker_owner)
            && world.escrow_touches_promo(&order.escrow)
        {
            continue;
        }
        let (hidden_qty, tip_qty) = order
            .iceberg_id
            .as_deref()
            .and_then(|id| market.icebergs.get(id))
            .filter(|group| group.status == IcebergStatus::Open)
            .map_or((0, 0), |group| (group.hidden_qty, group.tip_qty));
        entries.push(VirtualOrder {
            order_id: order.id.clone(),
            owner_id: order.owner_id.clone(),
            price_cents: price,
            seq: order.seq,
            remaining_qty: order.remaining_qty,
            iceberg_id: order.iceberg_id.clone(),
            hidden_qty,
            tip_qty,
        });
    }
    (entries, skipped_own)
}

fn choose_best_index(taker_side: OrderSide, entries: &[VirtualOrder]) -> Option<usize> {
    let mut best: Option<usize> = None;
    for (index, entry) in entries.iter().enumerate() {
        if entry.remaining_qty == 0 {
            continue;
        }
        best = Some(match best {
            None => index,
            Some(current_index) => {
                let current = &entries[current_index];
                if better_price(taker_side, entry.price_cents, current.price_cents)
                    || (entry.price_cents == current.price_cents
                        && (entry.seq < current.seq
                            || (entry.seq == current.seq && entry.order_id < current.order_id)))
                {
                    index
                } else {
                    current_index
                }
            }
        });
    }
    best
}

/// Simulates walking the opposite book for `qty`, honoring price-time
/// priority, self-match skipping and iceberg tip refills (refills lose time
/// priority via a new sequence number).
#[must_use]
pub fn simulate_match(
    market: &MarketState,
    sku: &str,
    taker_side: OrderSide,
    taker_owner: &str,
    price_limit: Option<i64>,
    qty: u64,
) -> SimMatch {
    simulate_match_inner(
        market,
        None,
        sku,
        taker_side,
        taker_owner,
        price_limit,
        qty,
        false,
    )
}

/// World-aware matching simulation honoring the backed MM promo-aware buy
/// guard (used by preview and order execution; preview/execution parity).
#[must_use]
#[allow(clippy::too_many_arguments)]
pub(crate) fn simulate_match_for_world(
    world: &crate::world::World,
    market: &MarketState,
    sku: &str,
    taker_side: OrderSide,
    taker_owner: &str,
    price_limit: Option<i64>,
    qty: u64,
    taker_promo_sell: bool,
) -> SimMatch {
    simulate_match_inner(
        market,
        Some(world),
        sku,
        taker_side,
        taker_owner,
        price_limit,
        qty,
        taker_promo_sell,
    )
}

#[allow(clippy::too_many_arguments)]
fn simulate_match_inner(
    market: &MarketState,
    world: Option<&crate::world::World>,
    sku: &str,
    taker_side: OrderSide,
    taker_owner: &str,
    price_limit: Option<i64>,
    qty: u64,
    taker_promo_sell: bool,
) -> SimMatch {
    let (mut entries, skipped_own) = collect_virtual_orders(
        market,
        world,
        sku,
        taker_side,
        taker_owner,
        price_limit,
        taker_promo_sell,
    );
    let best_price_cents = entries.iter().fold(None, |best: Option<i64>, entry| {
        Some(match best {
            Some(current) if better_price(taker_side, entry.price_cents, current) => {
                entry.price_cents
            }
            Some(current) => current,
            None => entry.price_cents,
        })
    });
    let max_seq = entries
        .iter()
        .map(|entry| entry.seq)
        .max()
        .unwrap_or_else(|| market.next_seq.saturating_sub(1));
    let mut synthetic_seq = max_seq.saturating_add(1).max(market.next_seq);
    let mut remaining = qty;
    let mut fills = Vec::new();
    let mut gross_cents = 0i64;
    while remaining > 0 {
        let Some(index) = choose_best_index(taker_side, &entries) else {
            break;
        };
        let (order_id, owner_id, price, fill_qty) = {
            let entry = &entries[index];
            (
                entry.order_id.clone(),
                entry.owner_id.clone(),
                entry.price_cents,
                remaining.min(entry.remaining_qty),
            )
        };
        fills.push(SimFill {
            maker_order_id: order_id,
            maker_owner_id: owner_id,
            price_cents: price,
            qty: fill_qty,
        });
        remaining -= fill_qty;
        gross_cents = gross_cents
            .saturating_add(price.saturating_mul(i64::try_from(fill_qty).unwrap_or(i64::MAX)));
        let next_tip = {
            let entry = &mut entries[index];
            entry.remaining_qty -= fill_qty;
            if entry.remaining_qty == 0 && entry.iceberg_id.is_some() && entry.hidden_qty > 0 {
                let tip = entry.tip_qty.min(entry.hidden_qty);
                entry.hidden_qty -= tip;
                entry.seq = synthetic_seq;
                synthetic_seq = synthetic_seq.saturating_add(1);
                Some(tip)
            } else {
                None
            }
        };
        if let Some(tip) = next_tip {
            entries[index].remaining_qty = tip;
        }
    }
    SimMatch {
        filled_qty: qty - remaining,
        remaining_qty: remaining,
        gross_cents,
        best_price_cents,
        fills,
        skipped_own,
    }
}

/// Units extracted from a sell escrow for one fill.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SoldUnits {
    /// Unique instances transferred to the buyer.
    Instances(Vec<String>),
    /// Stackable lots transferred to the buyer.
    Lots(Vec<StackLot>),
}

/// Removes `qty` units from a sell order's escrow for one fill.
///
/// # Errors
///
/// Returns [`WorldError::InsufficientItems`] when escrow has fewer units.
pub fn consume_sell_escrow(escrow: &mut OrderEscrow, qty: u64) -> Result<SoldUnits, WorldError> {
    if escrow.instance_ids.is_empty() {
        let lots = crate::world::World::take_stack_lot_units(&mut escrow.stack_lots, qty)?;
        Ok(SoldUnits::Lots(lots))
    } else {
        let qty_usize = usize::try_from(qty).map_err(|_| WorldError::InsufficientItems {
            sku: String::new(),
            requested: qty,
            available: 0,
        })?;
        if escrow.instance_ids.len() < qty_usize {
            return Err(WorldError::InsufficientItems {
                sku: String::new(),
                requested: qty,
                available: u64::try_from(escrow.instance_ids.len()).unwrap_or(0),
            });
        }
        let ids: Vec<String> = escrow.instance_ids.drain(0..qty_usize).collect();
        Ok(SoldUnits::Instances(ids))
    }
}

/// Splits `qty` units of escrow out of `reserve` for a new iceberg child.
///
/// # Errors
///
/// Returns [`WorldError::InsufficientFunds`] or
/// [`WorldError::InsufficientItems`] when the reserve cannot cover `qty`.
pub fn split_escrow_for_qty(
    reserve: &mut OrderEscrow,
    side: OrderSide,
    qty: u64,
    price_cents: i64,
) -> Result<OrderEscrow, WorldError> {
    match side {
        OrderSide::Buy => {
            let amount = price_cents.saturating_mul(i64::try_from(qty).unwrap_or(i64::MAX));
            if reserve.cash_cents < amount {
                return Err(WorldError::InsufficientFunds {
                    required_cents: amount,
                    available_cents: reserve.cash_cents,
                });
            }
            reserve.cash_cents -= amount;
            Ok(OrderEscrow {
                cash_cents: amount,
                instance_ids: Vec::new(),
                stack_lots: Vec::new(),
            })
        }
        OrderSide::Sell => {
            let units = consume_sell_escrow(reserve, qty)?;
            match units {
                SoldUnits::Instances(ids) => Ok(OrderEscrow {
                    cash_cents: 0,
                    instance_ids: ids,
                    stack_lots: Vec::new(),
                }),
                SoldUnits::Lots(lots) => Ok(OrderEscrow {
                    cash_cents: 0,
                    instance_ids: Vec::new(),
                    stack_lots: lots,
                }),
            }
        }
    }
}

/// Refills an iceberg's next tip after its active child fully filled.
///
/// The new child order gets a fresh id, `created_at_ms` and priority `seq`
/// (losing time priority), while its escrow is carved from the hidden reserve.
///
/// # Errors
///
/// Returns [`WorldError::InsufficientFunds`] or
/// [`WorldError::InsufficientItems`] if the hidden escrow cannot cover the
/// next tip.
pub fn refill_iceberg(
    market: &mut MarketState,
    iceberg_id: &str,
    world_time_ms: i64,
) -> Result<Option<String>, WorldError> {
    let Some(group) = market.icebergs.get(iceberg_id).cloned() else {
        return Ok(None);
    };
    if group.status != IcebergStatus::Open || group.hidden_qty == 0 {
        if let Some(stored) = market.icebergs.get_mut(iceberg_id) {
            stored.current_order_id = None;
            stored.status = IcebergStatus::Filled;
        }
        return Ok(None);
    }
    let next_tip = group.tip_qty.min(group.hidden_qty);
    if next_tip == 0 {
        return Ok(None);
    }
    let mut hidden_escrow = group.hidden_escrow.clone();
    let child_escrow =
        split_escrow_for_qty(&mut hidden_escrow, group.side, next_tip, group.price_cents)?;
    let order_id = loop {
        let serial = market.next_order_serial;
        market.next_order_serial = serial.saturating_add(1);
        let candidate = format!("ord_{serial:08}");
        if !market.orders.contains_key(&candidate) {
            break candidate;
        }
    };
    let seq = market.allocate_seq();
    let order = Order {
        id: order_id.clone(),
        owner_id: group.owner_id.clone(),
        sku: group.sku.clone(),
        side: group.side,
        kind: OrderKind::Limit,
        price_cents: Some(group.price_cents),
        qty: next_tip,
        remaining_qty: next_tip,
        filled_qty: 0,
        filled_notional_cents: 0,
        status: OrderStatus::Open,
        created_at_ms: world_time_ms,
        updated_at_ms: world_time_ms,
        seq,
        ladder_id: None,
        iceberg_id: Some(iceberg_id.to_string()),
        escrow: child_escrow,
        budget_charged_cents: 0,
        budget_week: 0,
    };
    market.orders.insert(order_id.clone(), order);
    if let Some(group) = market.icebergs.get_mut(iceberg_id) {
        group.hidden_qty -= next_tip;
        group.hidden_escrow = hidden_escrow;
        group.current_order_id = Some(order_id.clone());
    }
    Ok(Some(order_id))
}

/// Handles a fully filled iceberg child: marks the group filled when no
/// hidden reserve remains, otherwise creates the next refilled tip.
///
/// # Errors
///
/// Returns [`WorldError`] when the hidden escrow cannot be split.
pub fn on_iceberg_child_filled(
    market: &mut MarketState,
    order: &Order,
    world_time_ms: i64,
) -> Result<bool, WorldError> {
    let Some(iceberg_id) = order.iceberg_id.as_deref() else {
        return Ok(false);
    };
    let Some(group) = market.icebergs.get_mut(iceberg_id) else {
        return Ok(false);
    };
    if group.status != IcebergStatus::Open {
        return Ok(false);
    }
    group.current_order_id = None;
    if group.hidden_qty == 0 {
        group.status = IcebergStatus::Filled;
        return Ok(false);
    }
    Ok(refill_iceberg(market, iceberg_id, world_time_ms)?.is_some())
}

/// Applies one fill to an order's progress fields.
pub fn order_add_fill(order: &mut Order, qty: u64, price_cents: i64, world_time_ms: i64) {
    order.filled_qty = order.filled_qty.saturating_add(qty);
    order.remaining_qty = order.remaining_qty.saturating_sub(qty);
    order.filled_notional_cents = order
        .filled_notional_cents
        .saturating_add(price_cents.saturating_mul(i64::try_from(qty).unwrap_or(i64::MAX)));
    order.updated_at_ms = world_time_ms;
    if order.remaining_qty == 0 {
        order.status = OrderStatus::Filled;
    } else if order.filled_qty > 0 {
        order.status = OrderStatus::PartiallyFilled;
    }
}
