use crate::error::WorldError;
use crate::market::indicative::compute_quote_anchor;
use crate::market::state::OrderSide;
use crate::valuation::mul_div_sat;
use crate::world::World;

use super::math::{make_quote_id, mandate_key};
use super::planning::RetailAskOverride;
use super::routing::{baseline_lazy_units, eligible_desks};
use super::state::{LIQUIDITY_DESK_SOURCE, LiquidityBook, LiquidityQuoteLevel};

impl World {
    /// Returns the owner ids that contribute at least one executable quote
    /// level to [`Self::liquidity_book`] for `sku` without materializing quote
    /// ids or level structs. Empty when the book is not executable.
    #[must_use]
    pub(crate) fn liquidity_quote_owners(&self, sku: &str) -> Vec<&str> {
        if !self.liquidity_executable_enabled()
            || !self.is_sku_tradable(sku)
            || self.market.seeds.get(sku).is_none()
            || self.catalog.sku(sku).is_none()
        {
            return Vec::new();
        }
        let Some(anchor) = compute_quote_anchor(self, sku).ok().flatten() else {
            return Vec::new();
        };
        // Edge prices where normalization may clear one side are rare; use the
        // exact full scan path for them.
        if anchor.mid_cents <= 2 {
            let (best_bid, best_ask, owners) = self.scan_derived_ladders(sku, true);
            return if best_bid.is_some() && best_ask.is_some() {
                owners
            } else {
                Vec::new()
            };
        }
        let real_best_ask = self
            .market
            .book_index
            .best_level(sku, OrderSide::Sell)
            .map(|(price, _)| price);
        if real_best_ask.is_some_and(|price| price <= 1) {
            return Vec::new();
        }
        let indices = eligible_desks(self, sku);
        let mut valid: Vec<(usize, &str, bool)> = Vec::with_capacity(indices.len());
        for index in indices {
            let Some(desk) = self.liquidity.desks.get(index) else {
                continue;
            };
            if !self
                .firm_id_for_actor_alias_ref(&desk.actor_id)
                .and_then(|firm_id| self.bots.bots.get(firm_id))
                .is_some_and(crate::sim::bots::BotFirm::is_active)
            {
                continue;
            }
            let key = mandate_key(&desk.actor_id, sku);
            let mandate = self.liquidity.mandates.get(&key);
            let baseline = mandate
                .map_or_else(|| baseline_lazy_units(self, sku), |m| m.lazy_baseline_units)
                .max(1);
            let issued = mandate.map_or(0, |m| m.lazy_issued_units);
            valid.push((
                index,
                desk.actor_id.as_str(),
                baseline.saturating_sub(issued) > 0,
            ));
        }
        if valid.is_empty() {
            return Vec::new();
        }
        let needs_exact = valid.iter().any(|(_, _, ask_capacity)| !*ask_capacity);
        if needs_exact {
            let (best_bid, best_ask, owners) = self.scan_derived_ladders(sku, true);
            return if best_bid.is_some() && best_ask.is_some() {
                owners
            } else {
                Vec::new()
            };
        }
        // Every valid desk has lazy ask capacity, so each contributes an ask
        // level. Probe plans only until one desk demonstrates a live bid.
        let retail_ask = RetailAskOverride::Precomputed(
            crate::vault::pricing::effective_retail_ask_cents(self, sku),
        );
        let promo_cap = crate::vault::promos::PromoBuyCap::for_sku(self, sku, self.world_time_ms);
        let mut any_bid = false;
        for (rank, (index, _, _)) in valid.iter().enumerate() {
            let Some(desk) = self.liquidity.desks.get(*index) else {
                continue;
            };
            if let Some(plan) =
                self.build_desk_quote_plan(desk, sku, rank, &anchor, retail_ask, promo_cap)
                && !plan.bids.is_empty()
            {
                any_bid = true;
                break;
            }
        }
        if !any_bid {
            return Vec::new();
        }
        valid.into_iter().map(|(_, actor, _)| actor).collect()
    }

    /// Builds the complete derived executable liquidity book for `sku`.
    ///
    /// Pure and lazy: reads never mutate or materialize `market.skus`/orders.
    ///
    /// # Errors
    ///
    /// Returns [`WorldError::InvalidSku`] for unknown SKUs.
    pub fn liquidity_book(&self, sku: &str) -> Result<LiquidityBook, WorldError> {
        self.market.require_seed(sku)?;
        if !self.liquidity_executable_enabled() || !self.is_sku_tradable(sku) {
            return Ok(LiquidityBook::empty(sku));
        }
        let Some(anchor) = compute_quote_anchor(self, sku).ok().flatten() else {
            return Ok(LiquidityBook::empty(sku));
        };
        let indices = eligible_desks(self, sku);
        let retail_ask = RetailAskOverride::Precomputed(
            crate::vault::pricing::effective_retail_ask_cents(self, sku),
        );
        let promo_cap = crate::vault::promos::PromoBuyCap::for_sku(self, sku, self.world_time_ms);
        let mut bids = Vec::new();
        let mut asks = Vec::new();
        let mut mid_cents = 0_i64;
        let mut spread_bps = 0_i64;
        let mut generation = 0_u64;
        let mut revision = 0_u64;
        let mut owner_rank = 0usize;
        for index in indices {
            let Some(desk) = self.liquidity.desks.get(index) else {
                continue;
            };
            let Some((mid, spread, mut desk_bids, mut desk_asks)) =
                self.build_desk_quote_levels(desk, sku, owner_rank, &anchor, retail_ask, promo_cap)
            else {
                continue;
            };
            owner_rank = owner_rank.saturating_add(1);
            if mid_cents == 0 {
                mid_cents = mid;
                spread_bps = spread;
            }
            if let Some(level) = desk_bids.first() {
                generation = generation.max(level.generation);
                revision = revision.max(level.revision);
            }
            if let Some(level) = desk_asks.first() {
                generation = generation.max(level.generation);
                revision = revision.max(level.revision);
            }
            bids.append(&mut desk_bids);
            asks.append(&mut desk_asks);
        }
        bids.sort_by(|a, b| {
            b.price_cents
                .cmp(&a.price_cents)
                .then_with(|| a.owner_id.cmp(&b.owner_id))
                .then_with(|| a.level.cmp(&b.level))
        });
        asks.sort_by(|a, b| {
            a.price_cents
                .cmp(&b.price_cents)
                .then_with(|| a.owner_id.cmp(&b.owner_id))
                .then_with(|| a.level.cmp(&b.level))
        });
        let real_best_bid = self
            .market
            .book_index
            .best_level(sku, OrderSide::Buy)
            .map(|(price, _)| price);
        let real_best_ask = self
            .market
            .book_index
            .best_level(sku, OrderSide::Sell)
            .map(|(price, _)| price);
        normalize_derived_book(
            &mut bids,
            &mut asks,
            &mut mid_cents,
            &mut spread_bps,
            real_best_bid,
            real_best_ask,
        );
        let executable = !bids.is_empty() && !asks.is_empty();
        Ok(LiquidityBook {
            sku: sku.to_string(),
            executable,
            source: LIQUIDITY_DESK_SOURCE.to_string(),
            mid_cents,
            spread_bps,
            bids,
            asks,
            generation,
            revision,
        })
    }

    /// Single-pass derived desk scan returning aggregate best bid/ask and
    /// optionally the contributing owner ids (desk actor ids).
    fn scan_derived_ladders(
        &self,
        sku: &str,
        collect_owners: bool,
    ) -> (Option<i64>, Option<i64>, Vec<&str>) {
        if !self.liquidity_executable_enabled() || !self.is_sku_tradable(sku) {
            return (None, None, Vec::new());
        }
        let Some(anchor) = compute_quote_anchor(self, sku).ok().flatten() else {
            return (None, None, Vec::new());
        };
        let indices = eligible_desks(self, sku);
        let (retail_ask, promo_cap) =
            crate::vault::pricing::automated_buy_caps(self, sku, self.world_time_ms);
        let retail_ask = RetailAskOverride::Precomputed(retail_ask);
        let mut max_bid: Option<i64> = None;
        let mut min_ask: Option<i64> = None;
        let mut owners = Vec::new();
        let mut owner_rank = 0usize;
        for index in indices {
            let Some(desk) = self.liquidity.desks.get(index) else {
                continue;
            };
            let Some(plan) =
                self.build_desk_quote_plan(desk, sku, owner_rank, &anchor, retail_ask, promo_cap)
            else {
                continue;
            };
            owner_rank = owner_rank.saturating_add(1);
            let bid = plan.bids.first().map(|level| level.price_cents);
            let ask = plan.asks.first().map(|level| level.price_cents);
            if let Some(bid) = bid {
                max_bid = Some(max_bid.map_or(bid, |current| current.max(bid)));
            }
            if let Some(ask) = ask {
                min_ask = Some(min_ask.map_or(ask, |current| current.min(ask)));
            }
            if collect_owners && (bid.is_some() || ask.is_some()) {
                owners.push(desk.actor_id.as_str());
            }
        }
        let real_best_bid = self
            .market
            .book_index
            .best_level(sku, OrderSide::Buy)
            .map(|(price, _)| price);
        let real_best_ask = self
            .market
            .book_index
            .best_level(sku, OrderSide::Sell)
            .map(|(price, _)| price);
        let mut bid_cap: Option<i64> = None;
        if let Some(best_ask) = min_ask {
            bid_cap = Some(best_ask.saturating_sub(1));
        }
        if let Some(real_ask) = real_best_ask {
            bid_cap = Some(bid_cap.map_or(real_ask.saturating_sub(1), |cap| {
                cap.min(real_ask.saturating_sub(1))
            }));
        }
        if let Some(cap) = bid_cap {
            if cap < 1 {
                max_bid = None;
            } else if let Some(bid) = max_bid {
                max_bid = Some(bid.min(cap));
            }
        }
        let mut ask_floor: Option<i64> = None;
        if let Some(best_bid) = max_bid {
            ask_floor = Some(best_bid.saturating_add(1));
        }
        if let Some(real_bid) = real_best_bid {
            ask_floor = Some(ask_floor.map_or(real_bid.saturating_add(1), |floor| {
                floor.max(real_bid.saturating_add(1))
            }));
        }
        if let Some(floor) = ask_floor
            && let Some(ask) = min_ask
        {
            min_ask = Some(ask.max(floor));
        }
        if let (Some(bid), Some(ask)) = (max_bid, min_ask)
            && bid >= ask
        {
            let pivot = ((bid.saturating_add(ask)) / 2).max(1);
            max_bid = Some(bid.min(pivot).max(1));
            min_ask = Some(ask.max(pivot.saturating_add(1)).max(1));
        }
        (max_bid, min_ask, owners)
    }

    /// Best derived bid/ask prices excluding one owner (self-trade aware).
    #[must_use]
    pub(crate) fn derived_best_bid_ask(
        &self,
        sku: &str,
        excluded_owner: Option<&str>,
    ) -> (Option<i64>, Option<i64>) {
        if !self.liquidity_executable_enabled() || !self.is_sku_tradable(sku) {
            return (None, None);
        }
        // Desk owners are bot actors; profile viewers never collide, so the
        // fast best-price path is exact for the common public/profile reads.
        // Fall back to the full level book when an excluded owner is a desk.
        if excluded_owner.is_some_and(|owner| {
            self.liquidity
                .desks
                .iter()
                .any(|desk| desk.actor_id == owner)
        }) {
            let Ok(book) = self.liquidity_book(sku) else {
                return (None, None);
            };
            let bid = book
                .bids
                .iter()
                .find(|level| excluded_owner.is_none_or(|owner| level.owner_id != owner))
                .map(|level| level.price_cents);
            let ask = book
                .asks
                .iter()
                .find(|level| excluded_owner.is_none_or(|owner| level.owner_id != owner))
                .map(|level| level.price_cents);
            return (bid, ask);
        }
        let (max_bid, min_ask, _) = self.scan_derived_ladders(sku, false);
        (max_bid, min_ask)
    }

    /// Finds the best executable derived quote from a frozen side ladder,
    /// crossing `price_limit` for a taker and respecting self-trade/promo guards.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn best_derived_maker_quote_from_levels(
        &self,
        sku: &str,
        maker_side: OrderSide,
        levels: &[LiquidityQuoteLevel],
        taker_owner: &str,
        price_limit: Option<i64>,
        taker_promo_sell: bool,
    ) -> Option<LiquidityQuoteLevel> {
        if !self.liquidity_executable_enabled() {
            return None;
        }
        for level in levels {
            if level.side != maker_side
                || level.owner_id == taker_owner
                || !level.executable
                || level.remaining_qty == 0
            {
                continue;
            }
            let allowed = match (maker_side, price_limit) {
                (_, None) => true,
                (OrderSide::Sell, Some(limit)) => level.price_cents <= limit,
                (OrderSide::Buy, Some(limit)) => level.price_cents >= limit,
            };
            if !allowed {
                continue;
            }
            if maker_side == OrderSide::Buy
                && self.is_automated_market_actor(&level.owner_id)
                && (taker_promo_sell
                    || level.price_cents > self.automated_max_buy_price(sku, level.price_cents))
            {
                continue;
            }
            if maker_side == OrderSide::Sell
                && self.is_automated_market_actor(taker_owner)
                && self.promo_aware_max_buy_price(sku, level.price_cents) <= 0
            {
                continue;
            }
            return Some(level.clone());
        }
        None
    }
}

fn update_level_price(level: &mut LiquidityQuoteLevel, price_cents: i64) {
    level.price_cents = price_cents;
    if level.side == OrderSide::Buy {
        level.reserved_cash_cents =
            price_cents.saturating_mul(i64::try_from(level.qty).unwrap_or(i64::MAX));
    }
    level.quote_id = make_quote_id(
        &level.sku,
        &level.owner_id,
        level.side,
        level.level,
        price_cents,
        level.qty,
        level.generation,
        level.revision,
        level.issued_tick,
        level.expires_tick,
    );
}

/// Enforces a globally non-crossing merged derived book across all desks and
/// owners (and against resting real opposite orders), updating quote
/// ids/cash reservations for any repriced level.
#[allow(clippy::too_many_lines)]
fn normalize_derived_book(
    bids: &mut Vec<LiquidityQuoteLevel>,
    asks: &mut Vec<LiquidityQuoteLevel>,
    mid_cents: &mut i64,
    spread_bps: &mut i64,
    real_best_bid: Option<i64>,
    real_best_ask: Option<i64>,
) {
    let sort_bids = |levels: &mut Vec<LiquidityQuoteLevel>| {
        levels.sort_by(|a, b| {
            b.price_cents
                .cmp(&a.price_cents)
                .then_with(|| a.owner_id.cmp(&b.owner_id))
                .then_with(|| a.level.cmp(&b.level))
        });
    };
    let sort_asks = |levels: &mut Vec<LiquidityQuoteLevel>| {
        levels.sort_by(|a, b| {
            a.price_cents
                .cmp(&b.price_cents)
                .then_with(|| a.owner_id.cmp(&b.owner_id))
                .then_with(|| a.level.cmp(&b.level))
        });
    };
    // Cap derived bids below both the derived best ask and any resting real
    // ask so a fast upward move can never create a cross/riskless loop.
    let mut bid_cap: Option<i64> = None;
    if let Some(best_ask) = asks.iter().map(|level| level.price_cents).min() {
        bid_cap = Some(bid_cap.map_or(best_ask.saturating_sub(1), |cap| {
            cap.min(best_ask.saturating_sub(1))
        }));
    }
    if let Some(real_ask) = real_best_ask {
        bid_cap = Some(bid_cap.map_or(real_ask.saturating_sub(1), |cap| {
            cap.min(real_ask.saturating_sub(1))
        }));
    }
    if let Some(cap) = bid_cap {
        if cap < 1 {
            bids.clear();
        } else {
            for level in bids.iter_mut() {
                if level.price_cents > cap {
                    update_level_price(level, cap);
                }
            }
        }
    }
    // Floor derived asks above both the derived best bid and any resting real
    // bid so a fast downward move can never create a cross/riskless loop.
    let mut ask_floor: Option<i64> = None;
    if let Some(best_bid) = bids.iter().map(|level| level.price_cents).max() {
        ask_floor = Some(ask_floor.map_or(best_bid.saturating_add(1), |floor| {
            floor.max(best_bid.saturating_add(1))
        }));
    }
    if let Some(real_bid) = real_best_bid {
        ask_floor = Some(ask_floor.map_or(real_bid.saturating_add(1), |floor| {
            floor.max(real_bid.saturating_add(1))
        }));
    }
    if let Some(floor) = ask_floor {
        for level in asks.iter_mut() {
            if level.price_cents < floor {
                update_level_price(level, floor);
            }
        }
    }
    sort_bids(bids);
    sort_asks(asks);
    if let (Some(best_bid), Some(best_ask)) = (
        bids.first().map(|level| level.price_cents),
        asks.first().map(|level| level.price_cents),
    ) && best_bid >= best_ask
    {
        let pivot = ((best_bid.saturating_add(best_ask)) / 2).max(1);
        for level in bids.iter_mut() {
            let clamped = level.price_cents.min(pivot).max(1);
            if clamped != level.price_cents {
                update_level_price(level, clamped);
            }
        }
        let ask_floor = pivot.saturating_add(1).max(1);
        for level in asks.iter_mut() {
            let clamped = level.price_cents.max(ask_floor);
            if clamped != level.price_cents {
                update_level_price(level, clamped);
            }
        }
        sort_bids(bids);
        sort_asks(asks);
    }
    if let (Some(best_bid), Some(best_ask)) = (
        bids.first().map(|level| level.price_cents),
        asks.first().map(|level| level.price_cents),
    ) && best_bid > 0
        && best_ask > best_bid
    {
        *mid_cents = best_bid.saturating_add(best_ask) / 2;
        *spread_bps = mul_div_sat(
            best_ask.saturating_sub(best_bid),
            10_000,
            (*mid_cents).max(1),
        )
        .max(0);
    }
}
