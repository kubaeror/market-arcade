//! Vault pricing, offer book, promo cap and quote capacity invariant checks.

use std::collections::{BTreeMap, BTreeSet};

use super::market::active_automated_buy_cap;
use crate::invariants::{InvariantOutcome, InvariantScope, InvariantViolation, fail};
use crate::market::state::OrderSide;
use crate::vault::pricing::{buyback_guard_cap, sku_quote};
use crate::world::World;

pub(crate) fn check_vault_pricing(
    world: &World,
    scope: &InvariantScope,
) -> Result<InvariantOutcome, InvariantViolation> {
    let min_margin = i64::try_from(world.rules.vault.min_buyback_margin_bps)
        .unwrap_or(0)
        .clamp(0, 9_999);
    let mut samples = 0u64;
    for sku in &scope.liquidity_skus {
        if world.catalog.sku(sku).is_none() || !world.is_sku_retail_sellable(sku) {
            continue;
        }
        let quote = sku_quote(world, sku, None)
            .map_err(|err| fail("vault_pricing_guard", format!("`{sku}` quote: {err}")))?;
        if quote.sale_cents <= 0 {
            return Err(fail(
                "vault_pricing_guard",
                format!("`{sku}` non-positive sale {}", quote.sale_cents),
            ));
        }
        if let Some(buyback) = quote.buyback_cents {
            if buyback <= 0 {
                return Err(fail(
                    "vault_pricing_guard",
                    format!("`{sku}` non-positive buyback {buyback}"),
                ));
            }
            let cap = buyback_guard_cap(quote.sale_cents, min_margin);
            if buyback > cap {
                return Err(fail(
                    "vault_pricing_guard",
                    format!("`{sku}` buyback {buyback} exceeds guard cap {cap}"),
                ));
            }
        }
        if let Some(promo) = world.vault_active_promo(sku) {
            if promo.discount_bps == 0 || promo.discount_bps >= 10_000 || promo.remaining() == 0 {
                return Err(fail(
                    "vault_pricing_guard",
                    format!("`{sku}` active promo `{}` is invalid", promo.id),
                ));
            }
            let expected_available = world
                .vault_purchasable_stock_units(sku)
                .min(promo.remaining());
            if quote.promo_available_units != Some(expected_available) {
                return Err(fail(
                    "vault_pricing_guard",
                    format!(
                        "`{sku}` promo available {:?} != expected {expected_available}",
                        quote.promo_available_units
                    ),
                ));
            }
            if quote.promo.as_ref().map(|view| view.id.as_str()) != Some(promo.id.as_str()) {
                return Err(fail(
                    "vault_pricing_guard",
                    format!("`{sku}` quote does not expose active promo `{}`", promo.id),
                ));
            }
            let reference = world
                .market_reference_price(sku)
                .map_err(|err| fail("vault_pricing_guard", err.to_string()))?
                .max(1);
            let expected_sale = crate::vault::pricing::round_bps(
                reference,
                i64::try_from(10_000u64.saturating_sub(promo.discount_bps)).unwrap_or(1),
            )
            .max(world.rules.vault.pricing.min_sale_cents.max(1))
            // Container promos are additionally clamped by the current
            // preview-consistent EV acquisition floor in every quote path.
            .max(world.container_sale_floor_cents(sku).unwrap_or(0));
            if quote.sale_cents != expected_sale {
                return Err(fail(
                    "vault_pricing_guard",
                    format!(
                        "`{sku}` promo sale {} != expected discounted sale {expected_sale}",
                        quote.sale_cents
                    ),
                ));
            }
        }
        if let Some(buyback) = quote.buyback_cents
            && buyback > quote.sale_cents
        {
            return Err(fail(
                "vault_pricing_guard",
                format!(
                    "`{sku}` buyback {buyback} exceeds sale {}",
                    quote.sale_cents
                ),
            ));
        }
        samples = samples.saturating_add(1);
    }
    Ok(InvariantOutcome { samples })
}

#[allow(clippy::too_many_lines)]
pub(crate) fn check_vault_offer_book(
    world: &World,
    scope: &InvariantScope,
) -> Result<InvariantOutcome, InvariantViolation> {
    let mut samples = 0u64;
    for sku in &scope.liquidity_skus {
        if world.catalog.sku(sku).is_none() {
            continue;
        }
        let book = world.vault_offer_book(sku, None).map_err(|err| {
            fail(
                "vault_offer_book_integrity",
                format!("`{sku}` offer book: {err}"),
            )
        })?;
        if !book.executable && (!book.offers.is_empty() || !book.ask_levels.is_empty()) {
            return Err(fail(
                "vault_offer_book_integrity",
                format!("`{sku}` non-executable offer book carries offers/levels"),
            ));
        }
        let mut offer_ids = BTreeSet::new();
        for offer in &book.offers {
            if !offer_ids.insert(offer.offer_id) {
                return Err(fail(
                    "vault_offer_book_integrity",
                    format!("`{sku}` duplicate offer id {}", offer.offer_id),
                ));
            }
            if offer.price_cents <= 0 || offer.available_qty == 0 || !offer.executable {
                return Err(fail(
                    "vault_offer_book_integrity",
                    format!(
                        "`{sku}` offer {} has invalid price/qty/executable",
                        offer.offer_id
                    ),
                ));
            }
            if offer.owner_actor_id.trim().is_empty()
                || offer.owner_label.trim().is_empty()
                || offer.owner_label == offer.owner_actor_id
                || offer.source.trim().is_empty()
            {
                return Err(fail(
                    "vault_offer_book_integrity",
                    format!(
                        "`{sku}` offer {} lacks owner/source attribution",
                        offer.offer_id
                    ),
                ));
            }
            if offer.expires_tick <= offer.issued_tick
                || offer.expires_tick <= book.issued_tick
                || offer.expires_at_ms <= world.world_time_ms
                || offer.ttl_ticks == 0
            {
                return Err(fail(
                    "vault_offer_book_integrity",
                    format!("`{sku}` offer {} has invalid TTL/expiry", offer.offer_id),
                ));
            }
            samples = samples.saturating_add(1);
        }
        let mut ask_levels = book.ask_levels.clone();
        ask_levels.sort_by_key(|level| level.level);
        for pair in ask_levels.windows(2) {
            if pair[0].level + 1 != pair[1].level || pair[0].price_cents > pair[1].price_cents {
                return Err(fail(
                    "vault_offer_book_integrity",
                    format!("`{sku}` ask levels are not contiguous/best-first"),
                ));
            }
        }
        let mut cumulative = 0u64;
        for level in &ask_levels {
            if level.price_cents <= 0 || level.qty == 0 || !level.executable {
                return Err(fail(
                    "vault_offer_book_integrity",
                    format!("`{sku}` ask level {} invalid", level.level),
                ));
            }
            cumulative = cumulative.saturating_add(level.qty);
            if level.cumulative_qty != cumulative {
                return Err(fail(
                    "vault_offer_book_integrity",
                    format!("`{sku}` ask cumulative qty mismatch"),
                ));
            }
            if level.owner_actor_id.trim().is_empty()
                || level.owner_label.trim().is_empty()
                || level.owner_label == level.owner_actor_id
            {
                return Err(fail(
                    "vault_offer_book_integrity",
                    format!("`{sku}` ask level lacks owner attribution"),
                ));
            }
            samples = samples.saturating_add(1);
        }
        let offers_min = book.offers.iter().map(|offer| offer.price_cents).min();
        let offers_max = book.offers.iter().map(|offer| offer.price_cents).max();
        if book.ask_min_cents.is_some() && book.ask_min_cents != offers_min {
            return Err(fail(
                "vault_offer_book_integrity",
                format!("`{sku}` ask_min does not match offers"),
            ));
        }
        if book.ask_max_cents.is_some() && book.ask_max_cents != offers_max {
            return Err(fail(
                "vault_offer_book_integrity",
                format!("`{sku}` ask_max does not match offers"),
            ));
        }
        let mut bid_levels = book.bid_levels.clone();
        bid_levels.sort_by_key(|level| level.level);
        cumulative = 0;
        for level in &bid_levels {
            if level.price_cents <= 0 || level.qty == 0 || !level.executable {
                return Err(fail(
                    "vault_offer_book_integrity",
                    format!("`{sku}` bid level {} invalid", level.level),
                ));
            }
            cumulative = cumulative.saturating_add(level.qty);
            if level.cumulative_qty != cumulative {
                return Err(fail(
                    "vault_offer_book_integrity",
                    format!("`{sku}` bid cumulative qty mismatch"),
                ));
            }
            if level.owner_label.trim().is_empty() || level.owner_label == level.owner_actor_id {
                return Err(fail(
                    "vault_offer_book_integrity",
                    format!("`{sku}` bid level lacks public owner attribution"),
                ));
            }
            samples = samples.saturating_add(1);
        }
        if let (Some(best_bid), Some(best_ask)) = (
            book.bid_levels.iter().map(|level| level.price_cents).max(),
            book.ask_levels.iter().map(|level| level.price_cents).min(),
        ) && best_bid >= best_ask
        {
            return Err(fail(
                "vault_offer_book_integrity",
                format!("`{sku}` Vault book crossed: bid {best_bid} >= ask {best_ask}"),
            ));
        }
        if book.executable && book.offer_depth_units == 0 {
            return Err(fail(
                "vault_offer_book_integrity",
                format!("`{sku}` executable offer book has zero depth"),
            ));
        }
    }
    Ok(InvariantOutcome { samples })
}

pub(crate) fn check_promo_aware_caps(
    world: &World,
    scope: &InvariantScope,
) -> Result<InvariantOutcome, InvariantViolation> {
    let mut samples = 0u64;
    for sku in &scope.liquidity_skus {
        if world.catalog.sku(sku).is_none() {
            continue;
        }
        if world.is_sku_retail_sellable(sku) {
            let whole = sku_quote(world, sku, None)
                .map_err(|err| fail("promo_aware_buy_caps", err.to_string()))?;
            let fixture_auto = active_automated_buy_cap(world, sku, whole.sale_cents);
            if fixture_auto <= 0 {
                return Err(fail(
                    "promo_aware_buy_caps",
                    format!("`{sku}` automated buy cap is non-positive"),
                ));
            }
        }
        let book = world
            .liquidity_book(sku)
            .map_err(|err| fail("promo_aware_buy_caps", err.to_string()))?;
        for level in &book.bids {
            let cap = active_automated_buy_cap(world, sku, level.price_cents);
            if level.price_cents > cap {
                return Err(fail(
                    "promo_aware_buy_caps",
                    format!(
                        "`{sku}` desk bid {} at {} exceeds promo/retail-aware cap {cap}",
                        level.owner_id, level.price_cents
                    ),
                ));
            }
            samples = samples.saturating_add(1);
        }
    }
    for order in world.market.orders.values() {
        if !order.status.is_open()
            || order.side != OrderSide::Buy
            || !world.is_automated_market_actor(&order.owner_id)
        {
            continue;
        }
        let Some(price) = order.price_cents else {
            continue;
        };
        if !world.catalog.skus.contains_key(&order.sku) {
            continue;
        }
        let cap = active_automated_buy_cap(world, &order.sku, price);
        if price > cap {
            return Err(fail(
                "promo_aware_buy_caps",
                format!(
                    "automated buy order `{}` (owner `{}`) on `{}` at {price} exceeds cap {cap}",
                    order.id, order.owner_id, order.sku
                ),
            ));
        }
        samples = samples.saturating_add(1);
    }
    // Open automated wanted ads must not exceed the shared buy cap.
    for ad in world.wanted.ads.values() {
        if ad.status != crate::wanted::WantedStatus::Open
            || ad.poster_profile_id.is_some()
            || ad.poster_kind == "profile"
        {
            continue;
        }
        let Some(sku) = ad.criteria.sku.as_deref() else {
            continue;
        };
        let cap = active_automated_buy_cap(world, sku, ad.price_per_unit_cents);
        if ad.price_per_unit_cents > cap {
            return Err(fail(
                "promo_aware_buy_caps",
                format!(
                    "automated wanted ad `{}` on `{sku}` at {} exceeds cap {cap}",
                    ad.id, ad.price_per_unit_cents
                ),
            ));
        }
        samples = samples.saturating_add(1);
    }
    Ok(InvariantOutcome { samples })
}

#[allow(clippy::too_many_lines)]
pub(crate) fn check_quote_capacity(
    world: &World,
    scope: &InvariantScope,
) -> Result<InvariantOutcome, InvariantViolation> {
    let desk_ids: BTreeSet<&str> = world
        .liquidity
        .desks
        .iter()
        .map(|desk| desk.actor_id.as_str())
        .collect();
    for mandate in world.liquidity.mandates.values() {
        if !desk_ids.contains(mandate.desk_actor.as_str()) {
            return Err(fail(
                "quote_capacity_reservations",
                format!(
                    "mandate `{}|{}` references a desk not in the active roster",
                    mandate.desk_actor, mandate.sku
                ),
            ));
        }
        if mandate.lazy_baseline_units == 0
            || mandate.lazy_issued_units > mandate.lazy_baseline_units
            || mandate.bid_reserved_cash_cents < 0
        {
            return Err(fail(
                "quote_capacity_reservations",
                format!(
                    "mandate `{}|{}` has invalid baseline/issued/reserved counters",
                    mandate.desk_actor, mandate.sku
                ),
            ));
        }
        let available = world.owner_available_cash(&mandate.desk_actor).max(0);
        if mandate.bid_reserved_cash_cents > available {
            return Err(fail(
                "quote_capacity_reservations",
                format!(
                    "mandate `{}|{}` reserves {} cash above available {available}",
                    mandate.desk_actor, mandate.sku, mandate.bid_reserved_cash_cents
                ),
            ));
        }
        let ask_available = mandate
            .lazy_baseline_units
            .saturating_sub(mandate.lazy_issued_units);
        if mandate.ask_reserved_units > ask_available {
            return Err(fail(
                "quote_capacity_reservations",
                format!(
                    "mandate `{}|{}` reserves {} ask units above remaining capacity {ask_available}",
                    mandate.desk_actor, mandate.sku, mandate.ask_reserved_units
                ),
            ));
        }
    }
    let mut samples = world.liquidity.mandates.len() as u64;
    for sku in &scope.liquidity_skus {
        if world.catalog.sku(sku).is_none() {
            continue;
        }
        let book = world
            .liquidity_book(sku)
            .map_err(|err| fail("quote_capacity_reservations", err.to_string()))?;
        let mut bid_cash: BTreeMap<&str, i64> = BTreeMap::new();
        let mut ask_units: BTreeMap<(&str, &str), u64> = BTreeMap::new();
        for level in &book.bids {
            *bid_cash.entry(level.owner_id.as_str()).or_insert(0) +=
                level.reserved_cash_cents.max(0);
        }
        for level in &book.asks {
            *ask_units
                .entry((level.owner_id.as_str(), level.sku.as_str()))
                .or_insert(0) += level.reserved_units;
        }
        for (owner, reserved) in bid_cash {
            let cash = world.owner_available_cash(owner).max(0);
            if reserved > cash {
                return Err(fail(
                    "quote_capacity_reservations",
                    format!(
                        "`{sku}` desk `{owner}` bid reservations {reserved} exceed cash {cash}"
                    ),
                ));
            }
            samples = samples.saturating_add(1);
        }
        for ((owner, sku), reserved) in ask_units {
            let key = format!("{owner}|{sku}");
            let (baseline, issued) = world.liquidity.mandates.get(&key).map_or_else(
                || {
                    (
                        world.catalog.sku(sku).map_or(1, |meta| {
                            if meta.stackable {
                                world
                                    .rules
                                    .simulation
                                    .liquidity
                                    .max_quote_units
                                    .clamp(1, 100_000)
                            } else {
                                u64::from(
                                    world.rules.simulation.liquidity.levels_per_side.clamp(1, 5),
                                )
                            }
                        }),
                        0,
                    )
                },
                |mandate| {
                    (
                        mandate.lazy_baseline_units.max(1),
                        mandate.lazy_issued_units,
                    )
                },
            );
            let remaining = baseline.saturating_sub(issued);
            if reserved > remaining {
                return Err(fail(
                    "quote_capacity_reservations",
                    format!(
                        "`{sku}` desk `{owner}` ask reservations {reserved} exceed remaining capacity {remaining}"
                    ),
                ));
            }
            samples = samples.saturating_add(1);
        }
        // Active derived level reservations are checked against desk cash and
        // remaining ask capacity above; persisted mandate counters are checked
        // against the same finite capacity without requiring an exact snapshot
        // match (other-SKU desk cash flows may shift active reservations).
    }
    Ok(InvariantOutcome { samples })
}
