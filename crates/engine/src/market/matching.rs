//! Price-time matching simulation and iceberg refill helpers.

use std::collections::btree_map::Iter as BTreeIter;
use std::collections::{BTreeMap, VecDeque};
use std::iter::Rev;

use crate::error::WorldError;
use crate::inventory::StackLot;
use crate::market::book_index::{BookQueryStats, SideLevel};
use crate::market::liquidity::LiquidityQuoteLevel;
use crate::market::state::{
    IcebergStatus, MarketState, Order, OrderEscrow, OrderKind, OrderSide, OrderStatus,
};
use crate::world::World;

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

enum OrderedLevels<'a> {
    Asc(BTreeIter<'a, i64, SideLevel>),
    Desc(Rev<BTreeIter<'a, i64, SideLevel>>),
}

impl<'a> Iterator for OrderedLevels<'a> {
    type Item = (&'a i64, &'a SideLevel);

    fn next(&mut self) -> Option<Self::Item> {
        match self {
            Self::Asc(iter) => iter.next(),
            Self::Desc(iter) => iter.next(),
        }
    }
}

fn ordered_levels(levels: &BTreeMap<i64, SideLevel>, maker_side: OrderSide) -> OrderedLevels<'_> {
    match maker_side {
        // Best ask is the lowest sell price; best bid is the highest buy price.
        OrderSide::Sell => OrderedLevels::Asc(levels.iter()),
        OrderSide::Buy => OrderedLevels::Desc(levels.iter().rev()),
    }
}

fn price_allowed(taker_side: OrderSide, price_cents: i64, limit: Option<i64>) -> bool {
    match (taker_side, limit) {
        (_, None) => true,
        (OrderSide::Buy, Some(max)) => price_cents <= max,
        (OrderSide::Sell, Some(min)) => price_cents >= min,
    }
}

fn guard_allows(
    world: Option<&World>,
    order: &Order,
    taker_side: OrderSide,
    taker_owner: &str,
    taker_promo_sell: bool,
    price_cents: i64,
) -> bool {
    let opposite = taker_side.opposite();
    if let Some(world) = world
        && opposite == OrderSide::Buy
        && world.is_automated_market_actor(&order.owner_id)
        && (taker_promo_sell
            || price_cents > world.promo_aware_max_buy_price(&order.sku, price_cents))
    {
        return false;
    }
    // A-1: automated taker buy orders never lift a resting sell whose escrow
    // carries promo-purchased units.
    !(world.is_some_and(|world| {
        taker_side == OrderSide::Buy
            && world.is_automated_market_actor(taker_owner)
            && world.escrow_touches_promo(&order.escrow)
    }))
}

struct RefillEntry {
    order_id: String,
    owner_id: String,
    price_cents: i64,
    remaining_qty: u64,
    hidden_qty: u64,
    tip_qty: u64,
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
        &[],
        None,
    )
    .0
}

/// Indexed matching simulation plus deterministic query-work counters.
#[must_use]
pub fn simulate_match_with_stats(
    market: &MarketState,
    sku: &str,
    taker_side: OrderSide,
    taker_owner: &str,
    price_limit: Option<i64>,
    qty: u64,
) -> (SimMatch, BookQueryStats) {
    simulate_match_inner(
        market,
        None,
        sku,
        taker_side,
        taker_owner,
        price_limit,
        qty,
        false,
        &[],
        None,
    )
}

/// World-aware matching simulation honoring the backed MM promo-aware buy
/// guard (used by preview and order execution; preview/execution parity).
#[must_use]
#[allow(clippy::too_many_arguments)]
pub(crate) fn simulate_match_for_world(
    world: &World,
    market: &MarketState,
    sku: &str,
    taker_side: OrderSide,
    taker_owner: &str,
    price_limit: Option<i64>,
    qty: u64,
    taker_promo_sell: bool,
    selected_quote_id: Option<&str>,
) -> SimMatch {
    simulate_match_for_world_with_stats(
        world,
        market,
        sku,
        taker_side,
        taker_owner,
        price_limit,
        qty,
        taker_promo_sell,
        selected_quote_id,
    )
    .0
}

/// World-aware matching simulation plus deterministic query-work counters.
#[must_use]
#[allow(clippy::too_many_arguments)]
pub(crate) fn simulate_match_for_world_with_stats(
    world: &World,
    market: &MarketState,
    sku: &str,
    taker_side: OrderSide,
    taker_owner: &str,
    price_limit: Option<i64>,
    qty: u64,
    taker_promo_sell: bool,
    selected_quote_id: Option<&str>,
) -> (SimMatch, BookQueryStats) {
    let derived: Vec<LiquidityQuoteLevel> = if world.liquidity_executable_enabled() {
        world.liquidity_book(sku).map_or_else(
            |_| Vec::new(),
            |book| match taker_side.opposite() {
                OrderSide::Buy => book.bids,
                OrderSide::Sell => book.asks,
            },
        )
    } else {
        Vec::new()
    };
    simulate_match_inner(
        market,
        Some(world),
        sku,
        taker_side,
        taker_owner,
        price_limit,
        qty,
        taker_promo_sell,
        &derived,
        selected_quote_id,
    )
}

#[allow(clippy::too_many_arguments, clippy::too_many_lines)]
fn simulate_match_inner(
    market: &MarketState,
    world: Option<&World>,
    sku: &str,
    taker_side: OrderSide,
    taker_owner: &str,
    price_limit: Option<i64>,
    qty: u64,
    taker_promo_sell: bool,
    derived: &[LiquidityQuoteLevel],
    selected_quote_id: Option<&str>,
) -> (SimMatch, BookQueryStats) {
    let opposite = taker_side.opposite();
    let mut stats = BookQueryStats::default();
    let empty = |skipped_own: bool| {
        (
            SimMatch {
                fills: Vec::new(),
                filled_qty: 0,
                remaining_qty: qty,
                gross_cents: 0,
                best_price_cents: None,
                skipped_own,
            },
            stats,
        )
    };
    let selected_derived: Vec<LiquidityQuoteLevel> =
        selected_quote_id.map_or_else(Vec::new, |quote_id| {
            derived
                .iter()
                .filter(|level| level.quote_id == quote_id)
                .cloned()
                .collect()
        });
    let derived: &[LiquidityQuoteLevel] = if selected_quote_id.is_some() {
        &selected_derived
    } else {
        derived
    };
    let real_levels = if selected_quote_id.is_some() {
        None
    } else {
        market.book_index.side_levels(sku, opposite)
    };
    if real_levels.is_none() && derived.is_empty() {
        return empty(false);
    }
    stats.visit_sku();

    // Self-trade detection only needs per-level owner metadata, never a scan
    // of every order on the side.
    let mut skipped_own = false;
    if let Some(levels) = real_levels {
        for (&price, level) in ordered_levels(levels, opposite) {
            if !price_allowed(taker_side, price, price_limit) {
                break;
            }
            if level.owner_qty(taker_owner) > 0 {
                skipped_own = true;
            }
        }
    }
    for level in derived {
        if price_allowed(taker_side, level.price_cents, price_limit)
            && level.owner_id == taker_owner
        {
            skipped_own = true;
        }
    }

    let mut remaining = qty;
    let mut fills = Vec::new();
    let mut gross_cents = 0i64;
    let mut best_price_cents: Option<i64> = None;
    let mut derived_idx = 0usize;
    let mut derived_remaining: Vec<u64> = derived.iter().map(|level| level.remaining_qty).collect();
    let mut real_iter = real_levels.map(|levels| ordered_levels(levels, opposite).peekable());

    loop {
        if remaining == 0 && best_price_cents.is_some() {
            break;
        }
        let next_real = real_iter.as_mut().and_then(|iter| {
            let (price, _) = iter.peek()?;
            let price = **price;
            price_allowed(taker_side, price, price_limit).then_some(price)
        });
        // Find the next eligible derived quote level.
        let mut next_derived: Option<(usize, i64)> = None;
        while derived_idx < derived.len() {
            let level = &derived[derived_idx];
            if !price_allowed(taker_side, level.price_cents, price_limit) {
                derived_idx = derived.len();
                break;
            }
            if derived_remaining[derived_idx] == 0
                || !level.executable
                || level.owner_id == taker_owner
            {
                derived_idx += 1;
                continue;
            }
            if opposite == OrderSide::Buy
                && world.is_some_and(|world| {
                    world.is_automated_market_actor(&level.owner_id)
                        && (taker_promo_sell
                            || level.price_cents
                                > world.promo_aware_max_buy_price(&level.sku, level.price_cents))
                })
            {
                derived_idx += 1;
                continue;
            }
            if opposite == OrderSide::Sell
                && world.is_some_and(|world| {
                    world.is_automated_market_actor(taker_owner)
                        && world.promo_aware_max_buy_price(&level.sku, level.price_cents) <= 0
                })
            {
                derived_idx += 1;
                continue;
            }
            next_derived = Some((derived_idx, level.price_cents));
            break;
        }
        let Some(pick_derived) = (match (next_real, next_derived) {
            (None, None) => None,
            (None, Some(_)) => Some(true),
            (Some(_), None) => Some(false),
            (Some(real), Some((_, derived_price))) => Some(match opposite {
                OrderSide::Buy => derived_price > real,
                OrderSide::Sell => derived_price < real,
            }),
        }) else {
            break;
        };
        if pick_derived {
            let (index, price) = next_derived.expect("derived candidate present");
            let level = &derived[index];
            stats.visit_level(1);
            stats.visit_order();
            if best_price_cents.is_none() {
                best_price_cents = Some(price);
            }
            if remaining == 0 {
                break;
            }
            let available = derived_remaining[index];
            let fill_qty = remaining.min(available);
            if fill_qty == 0 {
                derived_idx += 1;
                continue;
            }
            fills.push(SimFill {
                maker_order_id: level.quote_id.clone(),
                maker_owner_id: level.owner_id.clone(),
                price_cents: price,
                qty: fill_qty,
            });
            remaining -= fill_qty;
            derived_remaining[index] = available - fill_qty;
            gross_cents = gross_cents
                .saturating_add(price.saturating_mul(i64::try_from(fill_qty).unwrap_or(i64::MAX)));
            if derived_remaining[index] == 0 {
                derived_idx += 1;
            }
            continue;
        }
        let Some((&price, level)) = real_iter.as_mut().and_then(std::iter::Iterator::next) else {
            break;
        };
        stats.visit_level(1);
        let mut refills: VecDeque<RefillEntry> = VecDeque::new();

        for queued in &level.orders {
            if remaining == 0 && best_price_cents.is_some() {
                break;
            }
            let Some(order) = market.orders.get(&queued.order_id) else {
                continue;
            };
            if !order.status.is_open()
                || order.remaining_qty == 0
                || order.kind != OrderKind::Limit
                || order.price_cents != Some(price)
            {
                continue;
            }
            stats.visit_order();
            if order.owner_id == taker_owner {
                continue;
            }
            if !guard_allows(
                world,
                order,
                taker_side,
                taker_owner,
                taker_promo_sell,
                price,
            ) {
                continue;
            }
            if best_price_cents.is_none() {
                best_price_cents = Some(price);
            }
            if remaining == 0 {
                break;
            }
            let fill_qty = remaining.min(order.remaining_qty);
            fills.push(SimFill {
                maker_order_id: order.id.clone(),
                maker_owner_id: order.owner_id.clone(),
                price_cents: price,
                qty: fill_qty,
            });
            remaining -= fill_qty;
            gross_cents = gross_cents
                .saturating_add(price.saturating_mul(i64::try_from(fill_qty).unwrap_or(i64::MAX)));
            if order.remaining_qty > fill_qty {
                continue;
            }
            if let Some(iceberg_id) = order.iceberg_id.as_deref()
                && let Some(group) = market
                    .icebergs
                    .get(iceberg_id)
                    .filter(|group| group.status == IcebergStatus::Open)
                && group.hidden_qty > 0
            {
                let tip = group.tip_qty.min(group.hidden_qty);
                if tip > 0 {
                    refills.push_back(RefillEntry {
                        order_id: order.id.clone(),
                        owner_id: order.owner_id.clone(),
                        price_cents: price,
                        remaining_qty: tip,
                        hidden_qty: group.hidden_qty - tip,
                        tip_qty: group.tip_qty,
                    });
                }
            }
        }

        while remaining > 0 {
            let Some(mut entry) = refills.pop_front() else {
                break;
            };
            let fill_qty = remaining.min(entry.remaining_qty);
            if fill_qty == 0 {
                continue;
            }
            stats.visit_order();
            fills.push(SimFill {
                maker_order_id: entry.order_id.clone(),
                maker_owner_id: entry.owner_id.clone(),
                price_cents: entry.price_cents,
                qty: fill_qty,
            });
            remaining -= fill_qty;
            gross_cents = gross_cents.saturating_add(
                entry
                    .price_cents
                    .saturating_mul(i64::try_from(fill_qty).unwrap_or(i64::MAX)),
            );
            entry.remaining_qty -= fill_qty;
            if entry.remaining_qty == 0 && entry.hidden_qty > 0 {
                let tip = entry.tip_qty.min(entry.hidden_qty);
                entry.hidden_qty -= tip;
                if tip > 0 {
                    entry.remaining_qty = tip;
                    refills.push_back(entry);
                }
            }
        }
    }

    (
        SimMatch {
            filled_qty: qty - remaining,
            remaining_qty: remaining,
            gross_cents,
            best_price_cents,
            fills,
            skipped_own,
        },
        stats,
    )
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
    market.insert_stored_order(order);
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
