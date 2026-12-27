//! Sequential basket execution: ordered independent legs (`limit`, `market`,
//! `iceberg`, `ladder`, `cancel_order`, `cancel_ladder`) with preview,
//! per-leg results and optional `stop_on_failure`. Baskets are explicitly not
//! atomic across SKUs.

use crate::error::WorldError;
use crate::market::requests::{BasketLegRequest, BasketRequest, LadderRequest, OrderRequest};
use crate::market::views::{
    BasketExecuteResult, BasketLegPreview, BasketLegResult, BasketPreview, IcebergView,
    LadderPreview, LadderView, OrderPreview, OrderView, TradeView,
};

#[derive(Debug, Clone)]
enum LegIntent {
    Order(OrderRequest),
    Ladder(LadderRequest),
    CancelOrder(String),
    CancelLadder(String),
    Invalid(String),
}

#[derive(Debug, Clone)]
struct ParsedLeg {
    kind: String,
    sku: Option<String>,
    intent: LegIntent,
}

fn parse_leg(leg: &BasketLegRequest) -> ParsedLeg {
    let kind = leg.kind.trim().to_ascii_lowercase();
    let sku = if leg.sku.trim().is_empty() {
        leg.ladder
            .as_ref()
            .map(|ladder| ladder.sku.trim().to_string())
            .filter(|sku| !sku.is_empty())
    } else {
        Some(leg.sku.trim().to_string())
    };
    let intent = match kind.as_str() {
        "limit" | "market" | "iceberg" => {
            LegIntent::Order(OrderRequest::from_leg(leg, kind.as_str()))
        }
        "ladder" => match (&leg.ladder, &leg.ladder_id) {
            (Some(ladder), _) => LegIntent::Ladder(ladder.clone()),
            (None, _) => LegIntent::Invalid(
                "ladder leg requires a nested `ladder` request object".to_string(),
            ),
        },
        "cancel_order" => match leg.order_id.as_deref().map(str::trim) {
            Some(id) if !id.is_empty() => LegIntent::CancelOrder(id.to_string()),
            _ => LegIntent::Invalid("cancel_order leg requires `order_id`".to_string()),
        },
        "cancel_ladder" => match leg.ladder_id.as_deref().map(str::trim) {
            Some(id) if !id.is_empty() => LegIntent::CancelLadder(id.to_string()),
            _ => LegIntent::Invalid("cancel_ladder leg requires `ladder_id`".to_string()),
        },
        other => LegIntent::Invalid(format!("unknown basket leg kind `{other}`")),
    };
    ParsedLeg {
        kind: if kind.is_empty() {
            "unknown".to_string()
        } else {
            kind
        },
        sku,
        intent,
    }
}

struct LegExecution {
    order: Option<OrderView>,
    ladder: Option<LadderView>,
    iceberg: Option<IcebergView>,
    trades: Vec<TradeView>,
    released_cents: i64,
    released_units: u64,
}

struct LegPreviewData {
    order_preview: Option<OrderPreview>,
    ladder_preview: Option<LadderPreview>,
    cancel_target: Option<String>,
}

fn preview_leg(
    world: &crate::world::World,
    owner_id: &str,
    intent: &LegIntent,
) -> Result<LegPreviewData, WorldError> {
    match intent {
        LegIntent::Order(request) => {
            let preview = world.preview_order(owner_id, request)?;
            Ok(LegPreviewData {
                order_preview: Some(preview),
                ladder_preview: None,
                cancel_target: None,
            })
        }
        LegIntent::Ladder(request) => {
            let preview = world.preview_ladder(owner_id, request)?;
            Ok(LegPreviewData {
                order_preview: None,
                ladder_preview: Some(preview),
                cancel_target: None,
            })
        }
        LegIntent::CancelOrder(order_id) => {
            let Some(order) = world.market.orders.get(order_id) else {
                return Err(WorldError::OrderNotFound);
            };
            if order.owner_id != owner_id {
                return Err(WorldError::OrderNotFound);
            }
            if !order.status.is_open() {
                return Err(WorldError::OrderNotOpen);
            }
            Ok(LegPreviewData {
                order_preview: None,
                ladder_preview: None,
                cancel_target: Some(format!("order:{order_id}")),
            })
        }
        LegIntent::CancelLadder(ladder_id) => {
            let Some(ladder) = world.market.ladders.get(ladder_id) else {
                return Err(WorldError::LadderNotFound);
            };
            if ladder.owner_id != owner_id {
                return Err(WorldError::LadderNotFound);
            }
            if ladder.cancelled {
                return Err(WorldError::OrderNotOpen);
            }
            Ok(LegPreviewData {
                order_preview: None,
                ladder_preview: None,
                cancel_target: Some(format!("ladder:{ladder_id}")),
            })
        }
        LegIntent::Invalid(message) => Err(WorldError::InvalidBasket(message.clone())),
    }
}

fn execute_leg(
    world: &mut crate::world::World,
    owner_id: &str,
    intent: &LegIntent,
    now_ms: i64,
) -> Result<LegExecution, WorldError> {
    match intent {
        LegIntent::Order(request) => {
            let outcome = world.place_order(owner_id, request, now_ms)?;
            Ok(LegExecution {
                order: Some(outcome.order),
                ladder: None,
                iceberg: outcome.iceberg,
                trades: outcome.trades,
                released_cents: 0,
                released_units: 0,
            })
        }
        LegIntent::Ladder(request) => {
            let outcome = world.create_ladder(owner_id, request, now_ms)?;
            Ok(LegExecution {
                order: None,
                ladder: Some(outcome.ladder),
                iceberg: None,
                trades: outcome.trades,
                released_cents: 0,
                released_units: 0,
            })
        }
        LegIntent::CancelOrder(order_id) => {
            let outcome = world.cancel_order(owner_id, order_id, now_ms)?;
            Ok(LegExecution {
                order: Some(outcome.order),
                ladder: None,
                iceberg: outcome.iceberg,
                trades: Vec::new(),
                released_cents: outcome.released_cents,
                released_units: outcome.released_units,
            })
        }
        LegIntent::CancelLadder(ladder_id) => {
            let outcome = world.cancel_ladder(owner_id, ladder_id, now_ms)?;
            Ok(LegExecution {
                order: None,
                ladder: Some(outcome.ladder),
                iceberg: None,
                trades: Vec::new(),
                released_cents: outcome.released_cents,
                released_units: outcome.released_units,
            })
        }
        LegIntent::Invalid(message) => Err(WorldError::InvalidBasket(message.clone())),
    }
}

#[derive(Default)]
struct PreviewTotals {
    cost: i64,
    proceeds: i64,
    fees: i64,
}

fn accumulate_preview_totals(preview: &BasketLegPreview, totals: &mut PreviewTotals) {
    if let Some(order_preview) = &preview.order_preview {
        if order_preview.side == crate::market::OrderSide::Buy {
            totals.cost = totals
                .cost
                .saturating_add(order_preview.escrow_required_cents);
        } else {
            totals.proceeds = totals
                .proceeds
                .saturating_add(order_preview.net_proceeds_cents);
        }
        totals.fees = totals.fees.saturating_add(order_preview.fee_cents);
    }
    if let Some(ladder_preview) = &preview.ladder_preview {
        if ladder_preview.side == crate::market::OrderSide::Buy {
            totals.cost = totals
                .cost
                .saturating_add(ladder_preview.total_escrow_required_cents);
        } else {
            totals.proceeds = totals.proceeds.saturating_add(
                ladder_preview
                    .total_gross_cents
                    .saturating_sub(ladder_preview.total_fee_cents),
            );
        }
        totals.fees = totals.fees.saturating_add(ladder_preview.total_fee_cents);
    }
}

impl crate::world::World {
    fn parse_basket_legs(&self, request: &BasketRequest) -> Result<Vec<ParsedLeg>, WorldError> {
        let max_legs = usize::from(self.rules.max_basket_legs.max(1));
        if request.legs.is_empty() {
            return Err(WorldError::InvalidBasket(
                "basket must contain at least one leg".to_string(),
            ));
        }
        if request.legs.len() > max_legs {
            return Err(WorldError::InvalidBasket(format!(
                "basket has {} legs; maximum is {max_legs}",
                request.legs.len()
            )));
        }
        Ok(request.legs.iter().map(parse_leg).collect())
    }

    /// Previews a basket leg by leg, simulating sequential execution on a
    /// cloned world so earlier legs affect later previews without mutating
    /// the real world.
    ///
    /// # Errors
    ///
    /// Returns [`WorldError::InvalidBasket`] for malformed shape (empty or
    /// too many legs).
    pub fn preview_basket(
        &self,
        owner_id: &str,
        request: &BasketRequest,
        now_ms: i64,
    ) -> Result<BasketPreview, WorldError> {
        let legs = self.parse_basket_legs(request)?;
        let mut simulation = self.clone();
        let mut previews = Vec::with_capacity(legs.len());
        let mut totals = PreviewTotals::default();
        let mut failure_count = 0usize;
        let mut halted = false;
        for (index, leg) in legs.iter().enumerate() {
            if halted {
                previews.push(BasketLegPreview {
                    index,
                    kind: leg.kind.clone(),
                    sku: leg.sku.clone(),
                    ok: false,
                    skipped: true,
                    error: None,
                    order_preview: None,
                    ladder_preview: None,
                    cancel_target: None,
                });
                continue;
            }
            match preview_leg(&simulation, owner_id, &leg.intent) {
                Ok(data) => {
                    let mut preview = BasketLegPreview {
                        index,
                        kind: leg.kind.clone(),
                        sku: leg.sku.clone(),
                        ok: true,
                        skipped: false,
                        error: None,
                        order_preview: data.order_preview,
                        ladder_preview: data.ladder_preview,
                        cancel_target: data.cancel_target,
                    };
                    // Execute on the clone so later legs see updated cash,
                    // inventory, book and order ids.
                    if let Err(err) = execute_leg(&mut simulation, owner_id, &leg.intent, now_ms) {
                        preview.ok = false;
                        preview.error = Some(err.info());
                        preview.order_preview = None;
                        preview.ladder_preview = None;
                        failure_count += 1;
                        if request.stop_on_failure {
                            halted = true;
                        }
                    } else {
                        accumulate_preview_totals(&preview, &mut totals);
                    }
                    previews.push(preview);
                }
                Err(err) => {
                    failure_count += 1;
                    previews.push(BasketLegPreview {
                        index,
                        kind: leg.kind.clone(),
                        sku: leg.sku.clone(),
                        ok: false,
                        skipped: false,
                        error: Some(err.info()),
                        order_preview: None,
                        ladder_preview: None,
                        cancel_target: None,
                    });
                    if request.stop_on_failure {
                        halted = true;
                    }
                }
            }
        }
        Ok(BasketPreview {
            stop_on_failure: request.stop_on_failure,
            legs: previews,
            total_estimated_cost_cents: totals.cost,
            total_estimated_proceeds_cents: totals.proceeds,
            total_fees_cents: totals.fees,
            failure_count,
            all_ok: failure_count == 0,
        })
    }

    /// Executes a basket sequentially in controller order. Each leg is its own
    /// atomic engine command; previous legs stay committed if a later leg
    /// fails, and `stop_on_failure` controls whether remaining legs are skipped.
    ///
    /// # Errors
    ///
    /// Returns [`WorldError::InvalidBasket`] for malformed shape (empty or
    /// too many legs). Leg failures are reported in `legs`.
    pub fn execute_basket(
        &mut self,
        owner_id: &str,
        request: &BasketRequest,
        now_ms: i64,
    ) -> Result<BasketExecuteResult, WorldError> {
        self.ensure_actor_can_act(owner_id)?;
        let legs = self.parse_basket_legs(request)?;
        let mut results = Vec::with_capacity(legs.len());
        let mut executed = 0usize;
        let mut failed = 0usize;
        let mut skipped = 0usize;
        let mut halted = false;
        for (index, leg) in legs.iter().enumerate() {
            if halted {
                skipped += 1;
                results.push(BasketLegResult {
                    index,
                    kind: leg.kind.clone(),
                    sku: leg.sku.clone(),
                    status: "skipped".to_string(),
                    error: None,
                    order: None,
                    ladder: None,
                    iceberg: None,
                    released_cents: 0,
                    released_units: 0,
                    trades: Vec::new(),
                });
                continue;
            }
            match execute_leg(self, owner_id, &leg.intent, now_ms) {
                Ok(execution) => {
                    executed += 1;
                    results.push(BasketLegResult {
                        index,
                        kind: leg.kind.clone(),
                        sku: leg.sku.clone(),
                        status: "executed".to_string(),
                        error: None,
                        order: execution.order,
                        ladder: execution.ladder,
                        iceberg: execution.iceberg,
                        released_cents: execution.released_cents,
                        released_units: execution.released_units,
                        trades: execution.trades,
                    });
                }
                Err(err) => {
                    failed += 1;
                    results.push(BasketLegResult {
                        index,
                        kind: leg.kind.clone(),
                        sku: leg.sku.clone(),
                        status: "failed".to_string(),
                        error: Some(err.info()),
                        order: None,
                        ladder: None,
                        iceberg: None,
                        released_cents: 0,
                        released_units: 0,
                        trades: Vec::new(),
                    });
                    if request.stop_on_failure {
                        halted = true;
                    }
                }
            }
        }
        Ok(BasketExecuteResult {
            stop_on_failure: request.stop_on_failure,
            legs: results,
            executed,
            failed,
            skipped,
        })
    }
}
