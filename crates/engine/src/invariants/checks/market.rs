//! Market escrow, book integrity, self-trade and tape/ledger attribution checks.

use std::collections::{BTreeMap, BTreeSet};

use crate::invariants::{InvariantOutcome, InvariantScope, InvariantViolation, fail};
use crate::market::state::OrderSide;
use crate::vault::pricing::sku_quote;
use crate::world::World;

#[allow(clippy::too_many_lines)]
pub(crate) fn check_escrow_and_locks(
    world: &World,
    _scope: &InvariantScope,
) -> Result<InvariantOutcome, InvariantViolation> {
    if !world.market.book_index_consistent() {
        return Err(fail(
            "escrow_and_lock_balance",
            "market book index is not consistent with raw orders".to_string(),
        ));
    }
    let mut samples = 0u64;
    let mut profile_market_escrow: BTreeMap<&str, i64> = BTreeMap::new();
    let mut profile_vault_escrow: BTreeMap<&str, i64> = BTreeMap::new();
    for order in world.market.orders.values() {
        if !order.status.is_open() {
            if order.remaining_qty != 0 {
                return Err(fail(
                    "escrow_and_lock_balance",
                    format!(
                        "terminal order `{}` still has remaining qty {}",
                        order.id, order.remaining_qty
                    ),
                ));
            }
            continue;
        }
        if order.remaining_qty == 0 {
            return Err(fail(
                "escrow_and_lock_balance",
                format!("open order `{}` has zero remaining qty", order.id),
            ));
        }
        if order.filled_qty.saturating_add(order.remaining_qty) != order.qty {
            return Err(fail(
                "escrow_and_lock_balance",
                format!(
                    "open order `{}` filled {} + remaining {} != qty {}",
                    order.id, order.filled_qty, order.remaining_qty, order.qty
                ),
            ));
        }
        if !matches!(
            order.kind,
            crate::market::OrderKind::Limit
                | crate::market::OrderKind::Stop
                | crate::market::OrderKind::StopLimit
                | crate::market::OrderKind::TrailingStop
                | crate::market::OrderKind::PendingLimit
        ) || order.price_cents.is_none()
        {
            return Err(fail(
                "escrow_and_lock_balance",
                format!("open order `{}` is not a priced supported order", order.id),
            ));
        }
        let price = order.price_cents.unwrap_or(0).max(0);
        let expected_cash =
            price.saturating_mul(i64::try_from(order.remaining_qty).unwrap_or(i64::MAX));
        match order.side {
            OrderSide::Buy => {
                if order.escrow.cash_cents != expected_cash
                    || !order.escrow.instance_ids.is_empty()
                    || !order.escrow.stack_lots.is_empty()
                {
                    return Err(fail(
                        "escrow_and_lock_balance",
                        format!(
                            "buy order `{}` escrow {} != price*qty {} or carries units",
                            order.id, order.escrow.cash_cents, expected_cash
                        ),
                    ));
                }
                if world.profile(&order.owner_id).is_some() {
                    *profile_market_escrow
                        .entry(order.owner_id.as_str())
                        .or_insert(0) += order.escrow.cash_cents;
                }
            }
            OrderSide::Sell => {
                if order.escrow.cash_cents != 0 || order.escrow.units() != order.remaining_qty {
                    return Err(fail(
                        "escrow_and_lock_balance",
                        format!(
                            "sell order `{}` escrow units {} != remaining {}",
                            order.id,
                            order.escrow.units(),
                            order.remaining_qty
                        ),
                    ));
                }
                for id in &order.escrow.instance_ids {
                    let Some(instance) = world.inventory.instances.get(id) else {
                        return Err(fail(
                            "escrow_and_lock_balance",
                            format!("order `{}` escrows missing instance `{id}`", order.id),
                        ));
                    };
                    if instance.owner_id != order.owner_id
                        || instance.escrow_order_id.as_deref() != Some(order.id.as_str())
                        || instance.sku != order.sku
                    {
                        return Err(fail(
                            "escrow_and_lock_balance",
                            format!("order `{}` escrow instance `{id}` mismatch", order.id),
                        ));
                    }
                }
                for lot in &order.escrow.stack_lots {
                    if lot.sku != order.sku {
                        return Err(fail(
                            "escrow_and_lock_balance",
                            format!("order `{}` escrow stack SKU mismatch", order.id),
                        ));
                    }
                }
            }
        }
        samples = samples.saturating_add(1);
    }
    for (id, iceberg) in &world.market.icebergs {
        if iceberg.status != crate::market::IcebergStatus::Open {
            if iceberg.hidden_qty != 0 {
                return Err(fail(
                    "escrow_and_lock_balance",
                    format!(
                        "terminal iceberg `{id}` retains hidden qty {}",
                        iceberg.hidden_qty
                    ),
                ));
            }
            continue;
        }
        let price = iceberg.price_cents.max(0);
        let expected_hidden_cash =
            price.saturating_mul(i64::try_from(iceberg.hidden_qty).unwrap_or(i64::MAX));
        match iceberg.side {
            OrderSide::Buy => {
                if iceberg.hidden_escrow.cash_cents != expected_hidden_cash {
                    return Err(fail(
                        "escrow_and_lock_balance",
                        format!(
                            "iceberg `{id}` hidden cash {} != {}",
                            iceberg.hidden_escrow.cash_cents, expected_hidden_cash
                        ),
                    ));
                }
                if world.profile(&iceberg.owner_id).is_some() {
                    *profile_market_escrow
                        .entry(iceberg.owner_id.as_str())
                        .or_insert(0) += iceberg.hidden_escrow.cash_cents;
                }
            }
            OrderSide::Sell => {
                if iceberg.hidden_escrow.units() != iceberg.hidden_qty {
                    return Err(fail(
                        "escrow_and_lock_balance",
                        format!(
                            "iceberg `{id}` hidden units {} != hidden qty {}",
                            iceberg.hidden_escrow.units(),
                            iceberg.hidden_qty
                        ),
                    ));
                }
            }
        }
        samples = samples.saturating_add(1);
    }
    // Open RFQ buy quotes lock provider Market cash outside the order book;
    // include that commitment in the profile escrow reconciliation.
    for quote in world.rfq.quotes.values() {
        if quote.status == "open"
            && quote.escrow.cash_cents > 0
            && world.profile(&quote.provider_id).is_some()
        {
            *profile_market_escrow
                .entry(quote.provider_id.as_str())
                .or_insert(0) += quote.escrow.cash_cents;
        }
    }
    // Profile market escrow must equal open buy order cash + hidden iceberg cash
    // + open RFQ buy-quote escrow.
    for profile in &world.profiles {
        let expected = profile_market_escrow
            .get(profile.id.as_str())
            .copied()
            .unwrap_or(0);
        if profile.escrow.market_cents != expected {
            return Err(fail(
                "escrow_and_lock_balance",
                format!(
                    "profile `{}` market escrow {} != open order/iceberg/rfq escrow {}",
                    profile.id, profile.escrow.market_cents, expected
                ),
            ));
        }
    }
    // Unique-instance escrow markers outside orders (lots / quiet deals).
    for (id, instance) in &world.inventory.instances {
        let Some(marker) = instance.escrow_order_id.as_deref() else {
            continue;
        };
        if let Some(lot_id) = marker.strip_prefix("lot:") {
            let live_ok = world.lots.lots.get(lot_id).is_some_and(|lot| {
                lot.is_live()
                    && lot.items.iter().any(|item| {
                        item.kind == "instance" && item.instance_id.as_deref() == Some(id.as_str())
                    })
            });
            if !live_ok {
                return Err(fail(
                    "escrow_and_lock_balance",
                    format!("instance `{id}` references missing/non-live lot `{lot_id}`"),
                ));
            }
        } else if let Some(deal_id) = marker.strip_prefix("quiet:") {
            let live_ok = world.quiet.deals.get(deal_id).is_some_and(|deal| {
                deal.status.is_open()
                    && deal
                        .escrow
                        .as_ref()
                        .is_some_and(|escrow| escrow.instance_ids.iter().any(|item| item == id))
            });
            if !live_ok {
                return Err(fail(
                    "escrow_and_lock_balance",
                    format!("instance `{id}` references missing/open-less quiet deal `{deal_id}`"),
                ));
            }
        } else if let Some(quote_id) = marker.strip_prefix("rfq:") {
            let live_ok = world.rfq.quotes.get(quote_id).is_some_and(|quote| {
                quote.status == "open"
                    && quote.provider_id
                        == world
                            .inventory
                            .instances
                            .get(id)
                            .map_or("", |instance| instance.owner_id.as_str())
                    && quote.escrow.instance_ids.iter().any(|item| item == id)
            });
            if !live_ok {
                return Err(fail(
                    "escrow_and_lock_balance",
                    format!("instance `{id}` references missing/open-less rfq quote `{quote_id}`"),
                ));
            }
        }
    }
    for deal in world.quiet.deals.values() {
        if let Some(escrow) = &deal.escrow {
            for id in &escrow.instance_ids {
                let ok = world.inventory.instances.get(id).is_some_and(|instance| {
                    instance.escrow_order_id.as_deref()
                        == Some(format!("quiet:{}", deal.id).as_str())
                });
                if !ok {
                    return Err(fail(
                        "escrow_and_lock_balance",
                        format!(
                            "quiet deal `{}` escrow instance `{id}` marker mismatch",
                            deal.id
                        ),
                    ));
                }
            }
            if !deal.profile_id.is_empty() {
                *profile_vault_escrow
                    .entry(deal.profile_id.as_str())
                    .or_insert(0) += escrow.locked_cash_cents.max(0);
            }
        }
    }
    for lot in world.lots.lots.values() {
        if !lot.is_live() {
            continue;
        }
        for bid in &lot.bids {
            if bid.status == crate::lots::LotBidStatus::Active
                && let Some(profile) = world.profile(&bid.bidder_id)
            {
                *profile_vault_escrow.entry(profile.id.as_str()).or_insert(0) +=
                    bid.amount_cents.max(0);
            }
        }
    }
    for ad in world.wanted.ads.values() {
        if ad.status == crate::wanted::WantedStatus::Open
            && let Some(profile_id) = &ad.poster_profile_id
        {
            *profile_vault_escrow.entry(profile_id.as_str()).or_insert(0) +=
                ad.escrow_remaining_cents.max(0);
        }
    }
    for profile in &world.profiles {
        let expected = profile_vault_escrow
            .get(profile.id.as_str())
            .copied()
            .unwrap_or(0);
        if profile.escrow.vault_cents != expected {
            return Err(fail(
                "escrow_and_lock_balance",
                format!(
                    "profile `{}` vault escrow {} != wanted/lot/quiet escrow {}",
                    profile.id, profile.escrow.vault_cents, expected
                ),
            ));
        }
        samples = samples.saturating_add(1);
    }
    // Collateral markers match either the house credit account registry or
    // the isolated active interbank loan registry (never both).
    let mut collateral_instances: BTreeMap<&str, (&str, &str)> = BTreeMap::new();
    let mut collateral_stacks: BTreeMap<&str, (&str, &str)> = BTreeMap::new();
    for (actor, account) in &world.credit.accounts {
        for id in &account.collateral_instances {
            if collateral_instances
                .insert(
                    id.as_str(),
                    (actor.as_str(), crate::credit::COLLATERAL_MARKER),
                )
                .is_some()
            {
                return Err(fail(
                    "escrow_and_lock_balance",
                    format!("instance `{id}` pledged twice across credit accounts"),
                ));
            }
            let ok = world.inventory.instances.get(id).is_some_and(|instance| {
                instance.owner_id == *actor
                    && instance.collateral_id.as_deref() == Some(crate::credit::COLLATERAL_MARKER)
            });
            if !ok {
                return Err(fail(
                    "escrow_and_lock_balance",
                    format!("credit account `{actor}` collateral instance `{id}` mismatch"),
                ));
            }
        }
        for id in &account.collateral_stacks {
            if collateral_stacks
                .insert(
                    id.as_str(),
                    (actor.as_str(), crate::credit::COLLATERAL_MARKER),
                )
                .is_some()
            {
                return Err(fail(
                    "escrow_and_lock_balance",
                    format!("stack `{id}` pledged twice across credit accounts"),
                ));
            }
            let ok = world.inventory.stacks.get(id).is_some_and(|stack| {
                stack.owner_id == *actor
                    && stack.collateral_id.as_deref() == Some(crate::credit::COLLATERAL_MARKER)
            });
            if !ok {
                return Err(fail(
                    "escrow_and_lock_balance",
                    format!("credit account `{actor}` collateral stack `{id}` mismatch"),
                ));
            }
        }
    }
    for loan in world
        .credit
        .interbank
        .loans
        .values()
        .filter(|loan| loan.is_active())
    {
        for id in &loan.collateral_instances {
            if collateral_instances
                .insert(
                    id.as_str(),
                    (
                        &loan.borrower_actor,
                        crate::credit::INTERBANK_COLLATERAL_MARKER,
                    ),
                )
                .is_some()
            {
                return Err(fail(
                    "escrow_and_lock_balance",
                    format!("instance `{id}` pledged twice across credit/interbank loans"),
                ));
            }
            let ok = world.inventory.instances.get(id).is_some_and(|instance| {
                instance.owner_id == loan.borrower_actor
                    && instance.collateral_id.as_deref()
                        == Some(crate::credit::INTERBANK_COLLATERAL_MARKER)
            });
            if !ok {
                return Err(fail(
                    "escrow_and_lock_balance",
                    format!(
                        "interbank loan `{}` collateral instance `{id}` mismatch",
                        loan.id
                    ),
                ));
            }
        }
        for id in &loan.collateral_stacks {
            if collateral_stacks
                .insert(
                    id.as_str(),
                    (
                        &loan.borrower_actor,
                        crate::credit::INTERBANK_COLLATERAL_MARKER,
                    ),
                )
                .is_some()
            {
                return Err(fail(
                    "escrow_and_lock_balance",
                    format!("stack `{id}` pledged twice across credit/interbank loans"),
                ));
            }
            let ok = world.inventory.stacks.get(id).is_some_and(|stack| {
                stack.owner_id == loan.borrower_actor
                    && stack.collateral_id.as_deref()
                        == Some(crate::credit::INTERBANK_COLLATERAL_MARKER)
            });
            if !ok {
                return Err(fail(
                    "escrow_and_lock_balance",
                    format!(
                        "interbank loan `{}` collateral stack `{id}` mismatch",
                        loan.id
                    ),
                ));
            }
        }
    }
    for (id, instance) in &world.inventory.instances {
        let Some(marker) = instance.collateral_id.as_deref() else {
            continue;
        };
        let Some((owner, expected_marker)) = collateral_instances.get(id.as_str()) else {
            return Err(fail(
                "escrow_and_lock_balance",
                format!("instance `{id}` has collateral marker without credit account reference"),
            ));
        };
        if *owner != instance.owner_id.as_str() || *expected_marker != marker {
            return Err(fail(
                "escrow_and_lock_balance",
                format!("instance `{id}` collateral owner/marker mismatch"),
            ));
        }
    }
    for (id, stack) in &world.inventory.stacks {
        let Some(marker) = stack.collateral_id.as_deref() else {
            continue;
        };
        let Some((owner, expected_marker)) = collateral_stacks.get(id.as_str()) else {
            return Err(fail(
                "escrow_and_lock_balance",
                format!("stack `{id}` has collateral marker without credit account reference"),
            ));
        };
        if *owner != stack.owner_id.as_str() || *expected_marker != marker {
            return Err(fail(
                "escrow_and_lock_balance",
                format!("stack `{id}` collateral owner/marker mismatch"),
            ));
        }
    }
    Ok(InvariantOutcome { samples })
}

pub(crate) fn active_automated_buy_cap(world: &World, sku: &str, desired: i64) -> i64 {
    let desired = desired.max(0);
    if desired == 0 {
        return 0;
    }
    // The active-promo cap is desired-independent; the post-promo cooling
    // ramp is linear in the bidder's normal desired and therefore not
    // idempotent when re-applied to the already-capped price. Enforce the
    // active promo and retail-ask ceilings here; fixed-desired cooling-ramp
    // bounds are covered by the engine promo tests and harness promo probe.
    let promo_cap = if world.vault_active_promo(sku).is_some() {
        world.promo_aware_max_buy_price(sku, desired)
    } else {
        desired
    };
    if world.is_sku_retail_sellable(sku)
        && let Ok(quote) = sku_quote(world, sku, None)
    {
        return promo_cap.min(quote.sale_cents.max(1));
    }
    promo_cap
}

fn merge_level_owners(sets: &mut Vec<(i64, BTreeSet<String>)>, price: i64, owner: &str) {
    if let Some((_, owners)) = sets.iter_mut().find(|(p, _)| *p == price) {
        owners.insert(owner.to_string());
    } else {
        let mut owners = BTreeSet::new();
        owners.insert(owner.to_string());
        sets.push((price, owners));
    }
}

fn levels_cross_distinct_owners(
    bids: &[(i64, BTreeSet<String>)],
    asks: &[(i64, BTreeSet<String>)],
) -> Option<(i64, i64, String, String)> {
    let max_bid = bids.iter().map(|(price, _)| *price).max()?;
    let min_ask = asks.iter().map(|(price, _)| *price).min()?;
    if max_bid < min_ask {
        return None;
    }
    for (bid_price, bid_owners) in bids {
        for (ask_price, ask_owners) in asks {
            if *bid_price < *ask_price {
                continue;
            }
            for bid_owner in bid_owners {
                for ask_owner in ask_owners {
                    if bid_owner != ask_owner {
                        return Some((
                            *bid_price,
                            *ask_price,
                            bid_owner.clone(),
                            ask_owner.clone(),
                        ));
                    }
                }
            }
        }
    }
    None
}

#[allow(clippy::too_many_lines)]
pub(crate) fn check_market_book_integrity(
    world: &World,
    scope: &InvariantScope,
) -> Result<InvariantOutcome, InvariantViolation> {
    if !world.market.book_index_consistent() {
        return Err(fail(
            "market_book_integrity",
            "book index differs from raw orders".to_string(),
        ));
    }
    let tick = world.world_time_ms.div_euclid(world.rules.tick_ms.max(1));
    let current_tick = u64::try_from(tick).unwrap_or(0);
    let mut samples = 0u64;
    for sku in &scope.liquidity_skus {
        if world.catalog.sku(sku).is_none() {
            continue;
        }
        let mut real_bids: BTreeMap<i64, BTreeSet<String>> = BTreeMap::new();
        let mut real_asks: BTreeMap<i64, BTreeSet<String>> = BTreeMap::new();
        for order in world.market.orders.values().filter(|order| {
            order.sku == *sku
                && order.status.is_open()
                && order.kind == crate::market::OrderKind::Limit
                && order.remaining_qty > 0
        }) {
            if let Some(price) = order.price_cents {
                let map = match order.side {
                    OrderSide::Buy => &mut real_bids,
                    OrderSide::Sell => &mut real_asks,
                };
                map.entry(price).or_default().insert(order.owner_id.clone());
            }
        }
        // Indexed real levels must mirror raw open orders for this SKU.
        for (side, expected) in [(OrderSide::Buy, &real_bids), (OrderSide::Sell, &real_asks)] {
            let indexed: BTreeSet<(i64, String)> = world
                .market
                .book_index
                .side_levels(sku, side)
                .map_or_else(BTreeSet::new, |levels| {
                    levels
                        .iter()
                        .flat_map(|(price, level)| {
                            level
                                .owner_qty
                                .iter()
                                .filter(|(_, qty)| **qty > 0)
                                .map(move |(owner, _)| (*price, owner.clone()))
                        })
                        .collect()
                });
            let expected_set: BTreeSet<(i64, String)> = expected
                .iter()
                .flat_map(|(price, owners)| owners.iter().map(move |owner| (*price, owner.clone())))
                .collect();
            if indexed != expected_set {
                return Err(fail(
                    "market_book_integrity",
                    format!("`{sku}` indexed {side:?} levels do not match raw orders"),
                ));
            }
        }
        let mut bid_vec: Vec<(i64, BTreeSet<String>)> = Vec::new();
        let mut ask_vec: Vec<(i64, BTreeSet<String>)> = Vec::new();
        for (price, owners) in &real_bids {
            bid_vec.push((*price, owners.clone()));
        }
        for (price, owners) in &real_asks {
            ask_vec.push((*price, owners.clone()));
        }
        if let Some((bid, ask, bo, ao)) = levels_cross_distinct_owners(&bid_vec, &ask_vec) {
            return Err(fail(
                "market_book_integrity",
                format!(
                    "`{sku}` real book crosses distinct owners: bid {bid} ({bo}) >= ask {ask} ({ao})"
                ),
            ));
        }
        let book = world.liquidity_book(sku).map_err(|err| {
            fail(
                "market_book_integrity",
                format!("`{sku}` liquidity book: {err}"),
            )
        })?;
        let requires_executable =
            world.liquidity_executable_enabled() && world.is_sku_tradable(sku);
        if requires_executable {
            let has_executable_bid = book
                .bids
                .iter()
                .any(|level| level.executable && level.price_cents > 0 && level.remaining_qty > 0);
            let has_executable_ask = book
                .asks
                .iter()
                .any(|level| level.executable && level.price_cents > 0 && level.remaining_qty > 0);
            if !has_executable_bid || !has_executable_ask {
                let missing = match (has_executable_bid, has_executable_ask) {
                    (false, false) => "bid and ask sides",
                    (false, true) => "bid side",
                    (true, false) => "ask side",
                    (true, true) => "level",
                };
                return Err(fail(
                    "market_book_integrity",
                    format!("`{sku}` missing executable derived {missing}"),
                ));
            }
            if book
                .bids
                .iter()
                .chain(&book.asks)
                .any(|level| !level.executable)
            {
                return Err(fail(
                    "market_book_integrity",
                    format!("`{sku}` derived book exposes non-executable levels"),
                ));
            }
        }
        for pair in book.bids.windows(2) {
            if pair[0].price_cents < pair[1].price_cents {
                return Err(fail(
                    "market_book_integrity",
                    format!("`{sku}` derived bids are not best-first descending"),
                ));
            }
        }
        for pair in book.asks.windows(2) {
            if pair[0].price_cents > pair[1].price_cents {
                return Err(fail(
                    "market_book_integrity",
                    format!("`{sku}` derived asks are not best-first ascending"),
                ));
            }
        }
        for level in book.levels() {
            if level.price_cents <= 0
                || level.qty == 0
                || level.remaining_qty == 0
                || level.remaining_qty > level.qty
            {
                return Err(fail(
                    "market_book_integrity",
                    format!("`{sku}` derived level has invalid price/qty"),
                ));
            }
            if level.source != crate::market::LIQUIDITY_DESK_SOURCE
                || !crate::market::is_liquidity_quote_id(&level.quote_id)
            {
                return Err(fail(
                    "market_book_integrity",
                    format!("`{sku}` derived level has invalid source/quote id"),
                ));
            }
            if level.owner_id.trim().is_empty()
                || level.owner_label.trim().is_empty()
                || level.owner_label == level.owner_id
            {
                return Err(fail(
                    "market_book_integrity",
                    format!("`{sku}` derived level lacks a concrete public owner"),
                ));
            }
            if !world.is_automated_market_actor(&level.owner_id) {
                return Err(fail(
                    "market_book_integrity",
                    format!(
                        "`{sku}` derived quote owner `{}` is not a desk account",
                        level.owner_id
                    ),
                ));
            }
            if level.expires_tick <= level.issued_tick
                || level.issued_tick > current_tick
                || current_tick >= level.expires_tick
                || level.ttl_ticks == 0
            {
                return Err(fail(
                    "market_book_integrity",
                    format!("`{sku}` derived quote has invalid TTL/expiry"),
                ));
            }
            match level.side {
                OrderSide::Buy => {
                    if level.reserved_cash_cents
                        != level
                            .price_cents
                            .saturating_mul(i64::try_from(level.qty).unwrap_or(i64::MAX))
                        || level.reserved_units != 0
                    {
                        return Err(fail(
                            "market_book_integrity",
                            format!("`{sku}` derived bid reservation mismatch"),
                        ));
                    }
                }
                OrderSide::Sell => {
                    if level.reserved_cash_cents != 0 || level.reserved_units != level.qty {
                        return Err(fail(
                            "market_book_integrity",
                            format!("`{sku}` derived ask reservation mismatch"),
                        ));
                    }
                }
            }
            samples = samples.saturating_add(1);
        }
        // Derived book must be globally non-crossed and must not cross real
        // resting orders from another owner.
        let mut merged_bids: Vec<(i64, BTreeSet<String>)> = Vec::new();
        let mut merged_asks: Vec<(i64, BTreeSet<String>)> = Vec::new();
        for (price, owners) in &real_bids {
            merged_bids.push((*price, owners.clone()));
        }
        for (price, owners) in &real_asks {
            merged_asks.push((*price, owners.clone()));
        }
        for level in &book.bids {
            merge_level_owners(&mut merged_bids, level.price_cents, &level.owner_id);
        }
        for level in &book.asks {
            merge_level_owners(&mut merged_asks, level.price_cents, &level.owner_id);
        }
        if let Some((bid, ask, bo, ao)) = levels_cross_distinct_owners(&merged_bids, &merged_asks) {
            return Err(fail(
                "market_book_integrity",
                format!(
                    "`{sku}` merged book crosses distinct owners: bid {bid} ({bo}) >= ask {ask} ({ao})"
                ),
            ));
        }
        samples = samples.saturating_add(1);
    }
    Ok(InvariantOutcome { samples })
}

pub(crate) fn check_self_trade_and_fees(
    world: &World,
    _scope: &InvariantScope,
) -> Result<InvariantOutcome, InvariantViolation> {
    for entry in &world.tape.entries {
        if entry.buyer_id == entry.seller_id {
            return Err(fail(
                "self_trade_and_fill_bounds",
                format!(
                    "tape entry {} is a self-trade by `{}`",
                    entry.id, entry.buyer_id
                ),
            ));
        }
        if entry.qty == 0 || entry.unit_price_cents <= 0 || entry.gross_cents < 0 {
            return Err(fail(
                "self_trade_and_fill_bounds",
                format!("tape entry {} has invalid qty/price/gross", entry.id),
            ));
        }
        let expected_gross = entry
            .unit_price_cents
            .saturating_mul(i64::try_from(entry.qty).unwrap_or(i64::MAX));
        let qty_i64 = i64::try_from(entry.qty).unwrap_or(i64::MAX);
        if entry.gross_cents < expected_gross.saturating_sub(qty_i64)
            || entry.gross_cents > expected_gross.saturating_add(qty_i64)
        {
            return Err(fail(
                "self_trade_and_fill_bounds",
                format!(
                    "tape entry {} gross {} inconsistent with {} x {}",
                    entry.id, entry.gross_cents, entry.qty, entry.unit_price_cents
                ),
            ));
        }
        if entry.fee_cents < 0 || entry.fee_cents > entry.gross_cents {
            return Err(fail(
                "self_trade_and_fill_bounds",
                format!(
                    "tape entry {} has invalid fee {}",
                    entry.id, entry.fee_cents
                ),
            ));
        }
    }
    for market in world.market.skus.values() {
        for trade in &market.recent_trades {
            if trade.buyer_id == trade.seller_id {
                return Err(fail(
                    "self_trade_and_fill_bounds",
                    format!("recent trade {} is a self-trade", trade.trade_id),
                ));
            }
            if trade.qty == 0 || trade.unit_price_cents <= 0 || trade.gross_cents <= 0 {
                return Err(fail(
                    "self_trade_and_fill_bounds",
                    format!("recent trade {} has invalid qty/price", trade.trade_id),
                ));
            }
        }
    }
    for lot in world.lots.lots.values() {
        if let Some(settlement) = &lot.settlement
            && settlement.buyer_id == settlement.seller_id
        {
            return Err(fail(
                "self_trade_and_fill_bounds",
                format!("lot `{}` settled as a self-trade", lot.id),
            ));
        }
    }
    for ad in world.wanted.ads.values() {
        for fill in &ad.fills {
            if fill.seller_id == ad.poster_id
                || Some(&fill.seller_id) == ad.poster_profile_id.as_ref()
            {
                return Err(fail(
                    "self_trade_and_fill_bounds",
                    format!("wanted ad `{}` fill is a self-trade", ad.id),
                ));
            }
        }
    }
    for deal in world.quiet.deals.values() {
        if let Some(counterparty) = world
            .quiet
            .counterparties
            .values()
            .find(|cp| cp.id == deal.counterparty_id)
            && counterparty.actor_id == deal.profile_id
        {
            return Err(fail(
                "self_trade_and_fill_bounds",
                format!("quiet deal `{}` targets the same actor", deal.id),
            ));
        }
    }
    let samples = world.tape.entries.len() as u64
        + world.lots.lots.len() as u64
        + world.wanted.ads.len() as u64;
    Ok(InvariantOutcome { samples })
}

pub(crate) fn check_tape_and_ledger_attribution(
    world: &World,
    _scope: &InvariantScope,
) -> Result<InvariantOutcome, InvariantViolation> {
    let mut samples = 0u64;
    for entry in &world.tape.entries {
        if entry.buyer_id.trim().is_empty() || entry.seller_id.trim().is_empty() {
            return Err(fail(
                "tape_and_ledger_attribution",
                format!("tape entry {} lacks buyer/seller attribution", entry.id),
            ));
        }
        if entry.buyer_id == entry.seller_id {
            return Err(fail(
                "tape_and_ledger_attribution",
                format!(
                    "tape entry {} self-attributes actor `{}`",
                    entry.id, entry.buyer_id
                ),
            ));
        }
        for actor in [&entry.buyer_id, &entry.seller_id] {
            if actor.starts_with("p_") && world.profile(actor).is_none() {
                return Err(fail(
                    "tape_and_ledger_attribution",
                    format!(
                        "tape entry {} references missing profile `{actor}`",
                        entry.id
                    ),
                ));
            }
        }
        samples = samples.saturating_add(1);
    }
    for entry in &world.ledger {
        if entry.profile_id.trim().is_empty() || world.profile(&entry.profile_id).is_none() {
            return Err(fail(
                "tape_and_ledger_attribution",
                format!(
                    "ledger entry {} references missing profile `{}`",
                    entry.id, entry.profile_id
                ),
            ));
        }
        samples = samples.saturating_add(1);
    }
    for (profile_id, journal) in &world.trade_journal.profiles {
        if profile_id.trim().is_empty() || world.profile(profile_id).is_none() {
            return Err(fail(
                "tape_and_ledger_attribution",
                format!("trade journal references missing profile `{profile_id}`"),
            ));
        }
        samples = samples.saturating_add(journal.len() as u64);
    }
    Ok(InvariantOutcome { samples })
}
