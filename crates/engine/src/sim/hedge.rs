//! Task T44 cross-SKU risk/exposure hedging strategies (manual-only API).
//!
//! Hedging is explicit/manual engine API only: the simulation tick does not
//! auto-run hedges for agents/profiles; callers (operators, tests, future
//! T56 agent strategies) explicitly invoke `plan_portfolio_hedge` /
//! `execute_portfolio_hedge`. The planner aggregates an actor's available
//! inventory exposure across SKUs,
//! measures volatility-weighted risk from public derived market state, and
//! emits bounded sell legs that trim any SKU weight above the configured
//! retained-weight cap (`10_000 - max_hedge_ratio_bps`). Execution routes each
//! leg through the normal Market IOC sell path (real accounts, seller fees,
//! ledger and tape) and enforces the configured rebalance cadence. No lookahead,
//! minting or riskless loop is introduced: hedge legs only sell already-owned,
//! unlocked inventory into resting public bids.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

use domain::enums::TradePlatform;

use crate::error::WorldError;
use crate::market::requests::OrderRequest;
use crate::valuation::mul_div_sat;
use crate::world::World;

/// Maximum exposure rows considered by one hedge plan.
pub const MAX_HEDGE_EXPOSURES: usize = 32;
/// Maximum sell legs emitted by one hedge plan.
pub const MAX_HEDGE_LEGS: usize = 8;

/// One actor exposure row used by the hedge planner.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HedgeExposure {
    /// SKU id.
    pub sku: String,
    /// Available unlocked units on Market.
    pub available_units: u64,
    /// Public FVM in cents.
    pub fvm_cents: i64,
    /// Marked exposure in cents.
    pub exposure_cents: i64,
    /// Derived market volatility in bps (bounded).
    pub volatility_bps: i64,
    /// Share of total exposure in bps.
    pub weight_bps: i64,
}

/// One bounded hedge sell leg.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HedgeLeg {
    /// SKU id.
    pub sku: String,
    /// Order side (always `sell`).
    pub side: String,
    /// Units to sell (bounded by available inventory).
    pub qty: u64,
    /// Minimum fill price (best public bid at planning time).
    pub limit_price_cents: i64,
    /// Estimated gross proceeds in cents.
    pub estimated_gross_cents: i64,
    /// Estimated seller fee in cents.
    pub estimated_fee_cents: i64,
    /// Exposure before hedging in cents.
    pub exposure_before_cents: i64,
    /// Projected exposure after hedging in cents.
    pub exposure_after_cents: i64,
    /// Derived market volatility in bps.
    pub volatility_bps: i64,
}

/// Deterministic bounded hedge plan for one actor.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct HedgePlan {
    /// Actor id.
    pub actor_id: String,
    /// Planning timestamp.
    pub as_of_ms: i64,
    /// Total marked exposure across considered SKUs in cents.
    pub total_exposure_cents: i64,
    /// Configured maximum retained single-SKU weight in bps.
    pub max_weight_bps: i64,
    /// Volatility-weighted risk proxy before hedging.
    pub before_risk_cents: i64,
    /// Projected volatility-weighted risk proxy after hedging.
    pub projected_risk_cents: i64,
    /// Bounded exposure breakdown.
    pub exposures: Vec<HedgeExposure>,
    /// Bounded sell legs to execute.
    pub legs: Vec<HedgeLeg>,
}

/// Outcome of one hedge leg execution through the Market.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HedgeLegResult {
    /// SKU id.
    pub sku: String,
    /// Side (`sell`).
    pub side: String,
    /// Requested quantity.
    pub requested_qty: u64,
    /// Filled quantity.
    pub filled_qty: u64,
    /// Gross proceeds in cents.
    pub gross_cents: i64,
    /// Seller fee in cents.
    pub fee_cents: i64,
    /// Average fill price in cents (0 when unfilled).
    pub average_price_cents: i64,
    /// Market order id when an order was created/terminal.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub order_id: Option<String>,
    /// `filled`, `partial` or `skipped:<reason>`.
    pub status: String,
}

/// Result of executing one hedge plan.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct HedgeExecution {
    /// Actor id.
    pub actor_id: String,
    /// Execution timestamp.
    pub as_of_ms: i64,
    /// Plan that was executed.
    pub plan: HedgePlan,
    /// Per-leg execution results.
    pub legs: Vec<HedgeLegResult>,
    /// Total filled units.
    pub filled_units: u64,
    /// Total gross proceeds in cents.
    pub gross_cents: i64,
    /// Total seller fees in cents.
    pub fee_cents: i64,
}

impl World {
    fn hedge_available(&self, actor_id: &str) -> bool {
        self.profile(actor_id).is_some()
            || self.venue_accounts.accounts.contains_key(actor_id)
            || self.venue_account_exists(actor_id, domain::enums::Wallet::Market)
    }

    /// Plans a bounded cross-SKU exposure hedge for `actor_id` at `now_ms`.
    /// Returns `None` when hedging/fundamentals are disabled, the actor does
    /// not exist, or the rebalance interval has not elapsed yet.
    #[must_use]
    #[allow(clippy::too_many_lines)]
    pub fn plan_portfolio_hedge(&self, actor_id: &str, now_ms: i64) -> Option<HedgePlan> {
        let cfg = &self.rules.simulation.fundamentals;
        if !cfg.enabled || !cfg.hedging_enabled || !self.hedge_available(actor_id) {
            return None;
        }
        let tick_ms = self.rules.tick_ms.max(1);
        let tick = u64::try_from(now_ms.div_euclid(tick_ms).max(0)).unwrap_or(0);
        if let Some(last_tick) = self.fundamentals.hedge_ticks.get(actor_id)
            && tick < last_tick.saturating_add(cfg.hedge_rebalance_interval_ticks.max(1))
        {
            return None;
        }
        let max_weight_bps = 10_000_i64.saturating_sub(
            i64::try_from(cfg.max_hedge_ratio_bps)
                .unwrap_or(0)
                .clamp(0, 10_000),
        );
        let mut skus: BTreeSet<String> = BTreeSet::new();
        for stack in self.owned_stacks(actor_id) {
            if stack.qty > 0 {
                skus.insert(stack.sku.clone());
            }
        }
        for instance in self.owned_instances(actor_id) {
            if !instance.is_escrowed() {
                skus.insert(instance.sku.clone());
            }
        }
        let mut exposures: Vec<HedgeExposure> = Vec::new();
        for sku in skus {
            let Some(meta) = self.catalog.sku(&sku).cloned() else {
                continue;
            };
            if !self.is_sku_tradable(&sku) {
                continue;
            }
            let available =
                self.available_units_for(TradePlatform::Market, actor_id, &sku, meta.stackable);
            if available == 0 {
                continue;
            }
            let fvm = self.sku_fvm_cents(&sku).max(1);
            let exposure = fvm.saturating_mul(i64::try_from(available).unwrap_or(i64::MAX));
            // Baseline risk weight floor keeps the volatility-weighted proxy
            // meaningful before a SKU's first materialized volatility tick.
            let volatility = self
                .derived_market_state(&sku)
                .map_or(0, |state| state.volatility_bps.clamp(0, 20_000))
                .max(100);
            exposures.push(HedgeExposure {
                sku,
                available_units: available,
                fvm_cents: fvm,
                exposure_cents: exposure,
                volatility_bps: volatility,
                weight_bps: 0,
            });
        }
        exposures.sort_by(|left, right| {
            right
                .exposure_cents
                .cmp(&left.exposure_cents)
                .then_with(|| left.sku.cmp(&right.sku))
        });
        exposures.truncate(MAX_HEDGE_EXPOSURES);
        let total_exposure = exposures
            .iter()
            .fold(0i64, |sum, row| sum.saturating_add(row.exposure_cents));
        if total_exposure <= 0 {
            return Some(HedgePlan {
                actor_id: actor_id.to_string(),
                as_of_ms: now_ms,
                max_weight_bps,
                ..HedgePlan::default()
            });
        }
        for row in &mut exposures {
            row.weight_bps = mul_div_sat(row.exposure_cents, 10_000, total_exposure);
        }
        let before_risk = exposures.iter().fold(0i64, |sum, row| {
            sum.saturating_add(mul_div_sat(row.exposure_cents, row.volatility_bps, 10_000))
        });
        let target_exposure = mul_div_sat(total_exposure, max_weight_bps, 10_000);
        let mut candidates: Vec<(i64, usize)> = exposures
            .iter()
            .enumerate()
            .filter_map(|(index, row)| {
                let excess = row.exposure_cents.saturating_sub(target_exposure);
                (excess > 0 && row.fvm_cents > 0).then_some((excess, index))
            })
            .collect();
        candidates.sort_by(|(left_excess, left_index), (right_excess, right_index)| {
            right_excess
                .cmp(left_excess)
                .then_with(|| exposures[*left_index].sku.cmp(&exposures[*right_index].sku))
        });
        let mut legs = Vec::new();
        let mut projected_risk = before_risk;
        for (excess, index) in candidates.into_iter().take(MAX_HEDGE_LEGS) {
            let row = &exposures[index];
            let (best_bid, _) =
                crate::valuation_fvm::top_of_book(&self.market, &row.sku, Some(actor_id));
            let Some((bid_price, bid_qty)) = best_bid else {
                continue;
            };
            if bid_price <= 0 || bid_qty == 0 {
                continue;
            }
            let raw_qty = excess / row.fvm_cents.max(1);
            if raw_qty <= 0 {
                continue;
            }
            let qty = u64::try_from(raw_qty)
                .unwrap_or(u64::MAX)
                .min(row.available_units)
                .min(bid_qty);
            if qty == 0 {
                continue;
            }
            let qty_i64 = i64::try_from(qty).unwrap_or(i64::MAX);
            let hedged_exposure = row.fvm_cents.saturating_mul(qty_i64);
            let exposure_after = row.exposure_cents.saturating_sub(hedged_exposure).max(0);
            let estimated_gross = bid_price.saturating_mul(qty_i64);
            let estimated_fee = self.seller_fee_cents(actor_id, estimated_gross);
            let risk_before = mul_div_sat(row.exposure_cents, row.volatility_bps, 10_000);
            let risk_after = mul_div_sat(exposure_after, row.volatility_bps, 10_000);
            projected_risk = projected_risk.saturating_sub(risk_before.saturating_sub(risk_after));
            legs.push(HedgeLeg {
                sku: row.sku.clone(),
                side: "sell".to_string(),
                qty,
                limit_price_cents: bid_price,
                estimated_gross_cents: estimated_gross,
                estimated_fee_cents: estimated_fee,
                exposure_before_cents: row.exposure_cents,
                exposure_after_cents: exposure_after,
                volatility_bps: row.volatility_bps,
            });
        }
        Some(HedgePlan {
            actor_id: actor_id.to_string(),
            as_of_ms: now_ms,
            total_exposure_cents: total_exposure,
            max_weight_bps,
            before_risk_cents: before_risk,
            projected_risk_cents: projected_risk.max(0),
            exposures,
            legs,
        })
    }

    /// Executes one bounded hedge plan for `actor_id` through real Market IOC
    /// sell orders. Returns `None` when disabled/cooldown/invalid actor.
    ///
    /// # Errors
    ///
    /// Returns [`WorldError::ProfileNotFound`] if the actor has no account;
    /// individual unfillable legs are reported as skipped in the result.
    #[allow(clippy::too_many_lines)]
    pub fn execute_portfolio_hedge(
        &mut self,
        actor_id: &str,
        now_ms: i64,
    ) -> Result<Option<HedgeExecution>, WorldError> {
        let Some(plan) = self.plan_portfolio_hedge(actor_id, now_ms) else {
            return Ok(None);
        };
        if plan.legs.is_empty() {
            return Ok(Some(HedgeExecution {
                actor_id: actor_id.to_string(),
                as_of_ms: now_ms,
                plan,
                ..HedgeExecution::default()
            }));
        }
        let mut results = Vec::with_capacity(plan.legs.len());
        let mut filled_units = 0u64;
        let mut gross_cents = 0i64;
        let mut fee_cents = 0i64;
        for leg in &plan.legs {
            let request = OrderRequest {
                kind: "market".to_string(),
                side: "sell".to_string(),
                sku: leg.sku.clone(),
                qty: i64::try_from(leg.qty).unwrap_or(i64::MAX),
                min_price_per_unit_cents: Some(leg.limit_price_cents.max(1)),
                ..OrderRequest::default()
            };
            match self.place_order(actor_id, &request, now_ms) {
                Ok(outcome) => {
                    let filled: u64 = outcome.trades.iter().map(|trade| trade.qty).sum();
                    let gross: i64 = outcome
                        .trades
                        .iter()
                        .fold(0i64, |sum, trade| sum.saturating_add(trade.gross_cents));
                    let fee: i64 = outcome
                        .trades
                        .iter()
                        .fold(0i64, |sum, trade| sum.saturating_add(trade.fee_cents));
                    let status = if filled == 0 {
                        "skipped:no_fill".to_string()
                    } else if filled >= leg.qty {
                        "filled".to_string()
                    } else {
                        "partial".to_string()
                    };
                    filled_units = filled_units.saturating_add(filled);
                    gross_cents = gross_cents.saturating_add(gross);
                    fee_cents = fee_cents.saturating_add(fee);
                    results.push(HedgeLegResult {
                        sku: leg.sku.clone(),
                        side: "sell".to_string(),
                        requested_qty: leg.qty,
                        filled_qty: filled,
                        gross_cents: gross,
                        fee_cents: fee,
                        average_price_cents: if filled > 0 {
                            gross / i64::try_from(filled).unwrap_or(1).max(1)
                        } else {
                            0
                        },
                        order_id: Some(outcome.order.id),
                        status,
                    });
                }
                Err(err) => {
                    results.push(HedgeLegResult {
                        sku: leg.sku.clone(),
                        side: "sell".to_string(),
                        requested_qty: leg.qty,
                        filled_qty: 0,
                        gross_cents: 0,
                        fee_cents: 0,
                        average_price_cents: 0,
                        order_id: None,
                        status: format!("skipped:{}", err.code()),
                    });
                }
            }
        }
        if !plan.legs.is_empty() {
            let tick_ms = self.rules.tick_ms.max(1);
            let tick = u64::try_from(now_ms.div_euclid(tick_ms).max(0)).unwrap_or(0);
            if !self.fundamentals.hedge_ticks.contains_key(actor_id)
                && self.fundamentals.hedge_ticks.len() >= crate::valuation::MAX_HEDGE_ACTORS
            {
                let victim = self
                    .fundamentals
                    .hedge_ticks
                    .iter()
                    .min_by(|(left_id, left_tick), (right_id, right_tick)| {
                        left_tick
                            .cmp(right_tick)
                            .then_with(|| left_id.cmp(right_id))
                    })
                    .map(|(id, _)| id.clone());
                if let Some(victim) = victim {
                    self.fundamentals.hedge_ticks.remove(&victim);
                }
            }
            self.fundamentals
                .hedge_ticks
                .insert(actor_id.to_string(), tick);
            if filled_units > 0 {
                self.revision = self.revision.saturating_add(1);
            }
        }
        Ok(Some(HedgeExecution {
            actor_id: actor_id.to_string(),
            as_of_ms: now_ms,
            plan,
            legs: results,
            filled_units,
            gross_cents,
            fee_cents,
        }))
    }
}
