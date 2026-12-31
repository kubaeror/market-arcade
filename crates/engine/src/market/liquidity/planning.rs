use crate::market::indicative::{QuoteAnchor, ladder_prices};
use crate::market::state::OrderSide;
use crate::valuation::{mul_div_sat, scale_bps};
use crate::world::World;

use super::math::{make_quote_id, mandate_key, quote_tick};
use super::routing::baseline_lazy_units;
use super::state::{LIQUIDITY_DESK_SOURCE, LiquidityDesk, LiquidityQuoteLevel, MandateQuoteState};

/// Optional precomputed effective Vault retail ask cap for desk pricing.
#[derive(Clone, Copy)]
pub(super) enum RetailAskOverride {
    Auto,
    Precomputed(Option<i64>),
}

#[derive(Clone, Copy)]
pub(super) struct DeskQuoteLevelPlan {
    pub(super) level: u8,
    pub(super) price_cents: i64,
    pub(super) qty: u64,
}

pub(super) struct DeskQuotePlan {
    pub(super) mid_cents: i64,
    pub(super) spread_bps: i64,
    pub(super) generation: u64,
    pub(super) revision: u64,
    pub(super) issued_tick: u64,
    pub(super) expires_tick: u64,
    pub(super) ttl_ticks: u64,
    pub(super) bids: Vec<DeskQuoteLevelPlan>,
    pub(super) asks: Vec<DeskQuoteLevelPlan>,
}

/// Fully resolved per-desk/SKU inputs for one quote-plan calculation.
#[derive(Clone, Copy)]
pub(super) struct DeskPlanInputs<'a> {
    pub(super) desk: &'a LiquidityDesk,
    pub(super) sku: &'a str,
    pub(super) rank: usize,
    pub(super) anchor_mid_cents: i64,
    pub(super) anchor_spread_bps: i64,
    pub(super) retail_ask: Option<i64>,
    pub(super) promo_cap: crate::vault::promos::PromoBuyCap,
    pub(super) current_tick: u64,
    pub(super) ttl_ticks: u64,
    pub(super) stackable: bool,
    pub(super) base_units: u64,
    pub(super) fundamental_pressure: i64,
    pub(super) rivalry_tightening: i64,
    pub(super) available_cash: i64,
    pub(super) mandate: Option<MandateQuoteState>,
}

impl World {
    /// Plans deterministic derived quote prices/quantities for one desk/SKU
    /// pair without allocating quote ids, labels or materialized levels.
    pub(super) fn build_desk_quote_plan(
        &self,
        desk: &LiquidityDesk,
        sku: &str,
        rank: usize,
        anchor: &QuoteAnchor,
        precomputed_retail_ask: RetailAskOverride,
        promo_cap: crate::vault::promos::PromoBuyCap,
    ) -> Option<DeskQuotePlan> {
        if !self.is_sku_tradable(sku) {
            return None;
        }
        if !self
            .firm_id_for_actor_alias_ref(&desk.actor_id)
            .and_then(|firm_id| self.bots.bots.get(firm_id))
            .is_some_and(crate::sim::bots::BotFirm::is_active)
        {
            return None;
        }
        let meta = self.catalog.sku(sku)?;
        let key = mandate_key(&desk.actor_id, sku);
        let mandate = self
            .liquidity
            .mandates
            .get(&key)
            .map(|mandate| MandateQuoteState::capture(mandate, mandate.lazy_issued_units));
        let current_tick = quote_tick(self, self.world_time_ms);
        let ttl_ticks = self.rules.simulation.liquidity.quote_ttl_ticks.max(1);
        let fundamental_pressure = self.fundamental_pressure_bps(sku).clamp(-1_000, 1_000);
        let rivalry_tightening = self.npc_rivalry_spread_tightening_for_actor(&desk.actor_id, sku);
        let available_cash = self.owner_available_cash(&desk.actor_id).max(0);
        let base_units = self.base_quote_units(sku, meta.stackable);
        let retail_ask = match precomputed_retail_ask {
            RetailAskOverride::Precomputed(ask) => ask,
            RetailAskOverride::Auto => crate::vault::pricing::effective_retail_ask_cents(self, sku),
        };
        Some(self.build_desk_quote_plan_core(DeskPlanInputs {
            desk,
            sku,
            rank,
            anchor_mid_cents: anchor.mid_cents,
            anchor_spread_bps: anchor.spread_bps,
            retail_ask,
            promo_cap,
            current_tick,
            ttl_ticks,
            stackable: meta.stackable,
            base_units,
            fundamental_pressure,
            rivalry_tightening,
            available_cash,
            mandate,
        }))
    }

    #[allow(clippy::too_many_lines)]
    pub(super) fn build_desk_quote_plan_core(&self, inputs: DeskPlanInputs<'_>) -> DeskQuotePlan {
        let DeskPlanInputs {
            desk,
            sku,
            rank,
            anchor_mid_cents,
            anchor_spread_bps,
            retail_ask,
            promo_cap,
            current_tick,
            ttl_ticks,
            stackable,
            base_units,
            fundamental_pressure,
            rivalry_tightening,
            available_cash,
            mandate,
        } = inputs;
        let config = &self.rules.simulation.liquidity;
        let (generation, revision, issued_tick, expires_tick) =
            self.effective_mandate_schedule(mandate, current_tick);
        let levels_count = usize::from(config.levels_per_side.clamp(1, 5));
        let inventory_delta = mandate.map_or(0, |m| m.inventory_delta_units);
        let regime = self.bots.regime.current.as_str();
        let regime_premium = match regime {
            "crash" | "fear" => 150_i64,
            "euphoria" => 100_i64,
            _ => 0_i64,
        };
        let spread_cap = i64::try_from(self.rules.market_maker.max_spread_bps)
            .unwrap_or(1_200)
            .max(1);
        let spread_floor = i64::try_from(self.rules.market_maker.min_spread_bps)
            .unwrap_or(60)
            .max(1);
        let base_spread = anchor_spread_bps
            .saturating_add(fundamental_pressure.abs() / 4)
            .saturating_add(regime_premium)
            .clamp(spread_floor, spread_cap);
        let max_skew = i64::try_from(self.rules.market_maker.inventory_skew_max_bps)
            .unwrap_or(450)
            .max(0);
        let inventory_skew = (inventory_delta
            .saturating_mul(-25)
            .saturating_add(fundamental_pressure / 2))
        .clamp(-max_skew, max_skew);
        let mid_cents = scale_bps(
            anchor_mid_cents.max(1),
            10_000_i64.saturating_add(inventory_skew),
        )
        .max(1);
        let step_bps = i64::try_from(self.rules.market_maker.level_step_bps)
            .unwrap_or(80)
            .max(0);
        let (mut bid_prices, mut ask_prices) =
            ladder_prices(mid_cents, base_spread, levels_count, step_bps);
        if rivalry_tightening > 0 {
            let bid_step = scale_bps(mid_cents, rivalry_tightening).max(1);
            for price in &mut bid_prices {
                *price = price.saturating_add(bid_step).max(1);
            }
        }
        // Rank widens each additional desk outward so multiple owners provide
        // distinct levels without crossing the anchor ladder.
        let rank_i64 = i64::try_from(rank).unwrap_or(i64::MAX).min(4);
        for price in &mut bid_prices {
            *price = price.saturating_sub(rank_i64).max(1);
        }
        for price in &mut ask_prices {
            *price = price.saturating_add(rank_i64).max(1);
        }
        // Promo/clearance guard: never rest a desk bid above the promo-aware
        // maximum buy price. The retail ask cap is independent of the desk,
        // level and desired bid, so callers that build multiple desks for one
        // SKU precompute it once instead of recomputing Vault state per level.
        bid_prices = bid_prices
            .into_iter()
            .filter_map(|price| {
                let promo_capped = promo_cap.apply(price);
                let capped = if promo_capped <= 0 {
                    0
                } else {
                    match retail_ask {
                        Some(sale) if sale > 0 => promo_capped.min(sale),
                        _ => promo_capped,
                    }
                };
                (capped > 0).then_some(price.min(capped))
            })
            .collect();
        for index in 1..bid_prices.len() {
            let previous = bid_prices[index - 1];
            bid_prices[index] = bid_prices[index].min(previous.saturating_sub(1)).max(1);
        }
        bid_prices.dedup();
        // Never let a desk bid cross its own ask (or the global best ask from
        // the anchor ladder). Ask side stays strictly ascending.
        for index in 1..ask_prices.len() {
            let previous = ask_prices[index - 1];
            ask_prices[index] = ask_prices[index]
                .max(previous.saturating_add(1))
                .max(bid_prices.first().copied().unwrap_or(1).saturating_add(1));
        }
        if let (Some(best_bid), Some(best_ask)) =
            (bid_prices.first().copied(), ask_prices.first().copied())
            && best_bid >= best_ask
        {
            if best_ask > 1 {
                bid_prices[0] = best_ask - 1;
                for index in 1..bid_prices.len() {
                    let previous = bid_prices[index - 1];
                    bid_prices[index] = bid_prices[index].min(previous.saturating_sub(1)).max(1);
                }
                bid_prices.retain(|price| *price > 0);
                bid_prices.sort_unstable_by(|a, b| b.cmp(a));
                bid_prices.dedup();
            } else {
                bid_prices.clear();
            }
        }
        let weights = &self.rules.market_maker.level_qty_weights_bps;
        let max_quote_units = config.max_quote_units.max(1);
        let max_quote_notional = config.max_quote_notional_cents.max(1);

        // Finite per-desk/SKU cash budget: desk available cash above a bounded
        // reserve partitioned across assigned SKUs.
        let reserve = self
            .rules
            .market_maker
            .min_reserve_cents
            .max(0)
            .min(available_cash / 4);
        let spendable = available_cash.saturating_sub(reserve).max(0);
        let per_sku_budget = (spendable
            / i64::try_from(desk.assigned_sku_count.max(1)).unwrap_or(1))
        .clamp(0, max_quote_notional);
        if per_sku_budget <= 0 {
            bid_prices.clear();
        } else {
            // Fit at least one unit on every level inside the per-SKU budget by
            // scaling bid prices down deterministically when needed.
            let max_levels = bid_prices.len().min(levels_count);
            bid_prices.truncate(max_levels);
            let affordable_levels = usize::try_from(per_sku_budget).unwrap_or(0).max(1);
            bid_prices.truncate(affordable_levels);
            let sum_prices: i64 = bid_prices.iter().copied().fold(0_i64, i64::saturating_add);
            if sum_prices > per_sku_budget && sum_prices > 0 {
                for price in &mut bid_prices {
                    let scaled = mul_div_sat(*price, per_sku_budget, sum_prices);
                    *price = scaled.max(1);
                }
                bid_prices.sort_unstable_by(|a, b| b.cmp(a));
                bid_prices.dedup();
                for index in 1..bid_prices.len() {
                    let previous = bid_prices[index - 1];
                    bid_prices[index] = bid_prices[index].min(previous.saturating_sub(1)).max(1);
                }
                bid_prices.dedup();
            }
        }
        let mut bids = Vec::with_capacity(bid_prices.len());
        let mut remaining_budget = per_sku_budget;
        for (index, price) in bid_prices.iter().copied().enumerate() {
            if price <= 0 || remaining_budget < price {
                continue;
            }
            let weight = weights
                .get(index)
                .or_else(|| weights.last())
                .copied()
                .unwrap_or(10_000);
            let desired = mul_div_sat(
                i64::try_from(base_units).unwrap_or(1),
                i64::try_from(weight).unwrap_or(10_000),
                10_000,
            )
            .max(1);
            let mut qty = u64::try_from(desired)
                .unwrap_or(1)
                .max(1)
                .min(max_quote_units);
            let notional_cap = u64::try_from(max_quote_notional / price)
                .unwrap_or(0)
                .max(1);
            qty = qty.min(notional_cap);
            let budget_qty = u64::try_from(remaining_budget / price).unwrap_or(0);
            if budget_qty == 0 {
                continue;
            }
            qty = qty.min(budget_qty).max(1);
            let notional = price.saturating_mul(i64::try_from(qty).unwrap_or(i64::MAX));
            if notional <= 0 || notional > remaining_budget {
                continue;
            }
            remaining_budget = remaining_budget.saturating_sub(notional);
            let level = u8::try_from(index + 1).unwrap_or(u8::MAX);
            bids.push(DeskQuoteLevelPlan {
                level,
                price_cents: price,
                qty,
            });
        }

        // Finite lazy ask capacity backed by T41 supply issuance on fill.
        let baseline = mandate
            .map_or_else(|| baseline_lazy_units(self, sku), |m| m.lazy_baseline_units)
            .max(1);
        let issued = mandate.map_or(0, |m| m.lazy_issued_units);
        let remaining_capacity = baseline.saturating_sub(issued);
        let mut asks = Vec::new();
        if remaining_capacity > 0 && !ask_prices.is_empty() {
            let per_level_cap = if stackable { max_quote_units } else { 1 };
            let total_capacity = remaining_capacity
                .min(max_quote_units.saturating_mul(u64::try_from(ask_prices.len()).unwrap_or(1)));
            let mut left = total_capacity;
            let mut remaining_ask_notional = max_quote_notional;
            for (index, price) in ask_prices.iter().copied().enumerate() {
                if left == 0 || price <= 0 {
                    break;
                }
                let reserve_levels =
                    u64::try_from(ask_prices.len().saturating_sub(index + 1)).unwrap_or(0);
                let weight = weights
                    .get(index)
                    .or_else(|| weights.last())
                    .copied()
                    .unwrap_or(10_000);
                let desired = if stackable {
                    mul_div_sat(
                        i64::try_from(total_capacity).unwrap_or(1),
                        i64::try_from(weight).unwrap_or(10_000),
                        10_000,
                    )
                    .max(1)
                } else {
                    1
                };
                let max_qty = u64::try_from(desired)
                    .unwrap_or(1)
                    .max(1)
                    .min(per_level_cap)
                    .min(left.saturating_sub(reserve_levels).max(1));
                let notional_cap =
                    u64::try_from((remaining_ask_notional / price).max(0)).unwrap_or(0);
                let notional_cap = if notional_cap == 0 && index == 0 {
                    1
                } else {
                    notional_cap
                };
                if notional_cap == 0 {
                    break;
                }
                let qty = max_qty.min(notional_cap).max(1).min(left);
                if qty == 0 {
                    continue;
                }
                left = left.saturating_sub(qty);
                let level_notional = price.saturating_mul(i64::try_from(qty).unwrap_or(i64::MAX));
                remaining_ask_notional =
                    remaining_ask_notional.saturating_sub(level_notional).max(0);
                let level = u8::try_from(index + 1).unwrap_or(u8::MAX);
                asks.push(DeskQuoteLevelPlan {
                    level,
                    price_cents: price,
                    qty,
                });
            }
        }
        DeskQuotePlan {
            mid_cents,
            spread_bps: base_spread,
            generation,
            revision,
            issued_tick,
            expires_tick,
            ttl_ticks,
            bids,
            asks,
        }
    }

    /// Materializes deterministic derived quote levels from a desk quote plan.
    fn materialize_desk_quote_levels(
        desk: &LiquidityDesk,
        sku: &str,
        plan: &DeskQuotePlan,
    ) -> (Vec<LiquidityQuoteLevel>, Vec<LiquidityQuoteLevel>) {
        let make_level =
            |side: OrderSide, level: u8, price_cents: i64, qty: u64| LiquidityQuoteLevel {
                quote_id: make_quote_id(
                    sku,
                    &desk.actor_id,
                    side,
                    level,
                    price_cents,
                    qty,
                    plan.generation,
                    plan.revision,
                    plan.issued_tick,
                    plan.expires_tick,
                ),
                sku: sku.to_string(),
                owner_id: desk.actor_id.clone(),
                owner_label: desk.public_label.clone(),
                source: LIQUIDITY_DESK_SOURCE.to_string(),
                side,
                level,
                price_cents,
                qty,
                remaining_qty: qty,
                executable: true,
                generation: plan.generation,
                revision: plan.revision,
                issued_tick: plan.issued_tick,
                expires_tick: plan.expires_tick,
                ttl_ticks: plan.ttl_ticks,
                reserved_cash_cents: if side == OrderSide::Buy {
                    price_cents.saturating_mul(i64::try_from(qty).unwrap_or(i64::MAX))
                } else {
                    0
                },
                reserved_units: if side == OrderSide::Sell { qty } else { 0 },
            };
        let bids = plan
            .bids
            .iter()
            .map(|level| make_level(OrderSide::Buy, level.level, level.price_cents, level.qty))
            .collect();
        let asks = plan
            .asks
            .iter()
            .map(|level| make_level(OrderSide::Sell, level.level, level.price_cents, level.qty))
            .collect();
        (bids, asks)
    }

    /// Builds deterministic derived quote levels for one desk/SKU pair.
    pub(super) fn build_desk_quote_levels(
        &self,
        desk: &LiquidityDesk,
        sku: &str,
        rank: usize,
        anchor: &QuoteAnchor,
        precomputed_retail_ask: RetailAskOverride,
        promo_cap: crate::vault::promos::PromoBuyCap,
    ) -> Option<(i64, i64, Vec<LiquidityQuoteLevel>, Vec<LiquidityQuoteLevel>)> {
        let plan =
            self.build_desk_quote_plan(desk, sku, rank, anchor, precomputed_retail_ask, promo_cap)?;
        let (bids, asks) = Self::materialize_desk_quote_levels(desk, sku, &plan);
        Some((plan.mid_cents, plan.spread_bps, bids, asks))
    }
}
