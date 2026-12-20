#![allow(clippy::wildcard_imports)]

use super::*;

impl crate::world::World {
    /// Mark-to-market value of `actor_id`'s open prediction positions.
    #[must_use]
    pub fn prediction_position_value_cents(&self, actor_id: &str) -> i64 {
        let mut total = 0i64;
        for market in self.predictions.markets.values() {
            if !matches!(
                market.status,
                PredictionMarketStatus::Open | PredictionMarketStatus::Closed
            ) {
                continue;
            }
            if let Some(position) = market.positions.get(actor_id) {
                total = total.saturating_add(position_value_cents(market, position));
            }
        }
        total
    }

    /// Refreshes cached `Profile.prediction_value_cents` for one profile.
    pub fn refresh_prediction_marks_for(&mut self, actor_id: &str) {
        if self.profile(actor_id).is_none() {
            return;
        }
        let value = self.prediction_position_value_cents(actor_id);
        if let Some(profile) = self.profile_mut(actor_id) {
            profile.prediction_value_cents = value;
        }
    }

    /// Refreshes cached marks for every profile (ticks, settlement, trades).
    pub fn refresh_all_prediction_marks(&mut self) {
        let values: Vec<(String, i64)> = self
            .profiles
            .iter()
            .map(|profile| {
                (
                    profile.id.clone(),
                    self.prediction_position_value_cents(&profile.id),
                )
            })
            .collect();
        for (profile_id, value) in values {
            if let Some(profile) = self.profile_mut(&profile_id) {
                profile.prediction_value_cents = value;
            }
        }
    }

    /// Lists open positions for an actor.
    #[must_use]
    pub fn prediction_positions(&self, actor_id: &str) -> Vec<PredictionPositionView> {
        let mut out = Vec::new();
        for market in self.predictions.markets.values() {
            let Some(position) = market.positions.get(actor_id) else {
                continue;
            };
            let price_min = self.rules.predictions.price_min_cents.max(1);
            let price_max = self.rules.predictions.price_max_cents.max(price_min);
            let yes_price = market.price_yes_cents.clamp(price_min, price_max);
            for (side, shares, cost) in [
                (
                    OutcomeSide::Yes,
                    position.yes_micro,
                    position.yes_cost_cents,
                ),
                (OutcomeSide::No, position.no_micro, position.no_cost_cents),
            ] {
                if shares == 0 {
                    continue;
                }
                let price_cents = match side {
                    OutcomeSide::Yes => yes_price,
                    OutcomeSide::No => (100 - yes_price).clamp(price_min, price_max),
                };
                let value = crate::predictions::cpmm::micro_to_cents(shares, price_cents);
                out.push(PredictionPositionView {
                    market_id: market.id.clone(),
                    question: market.question.clone(),
                    category: market.category.clone(),
                    status: market.status,
                    side,
                    shares_micro: shares,
                    cost_basis_cents: cost,
                    value_cents: value,
                    unrealized_pnl_cents: value.saturating_sub(cost),
                    price_cents,
                    close_at_ms: market.close_at_ms,
                    resolve_at_ms: market.resolve_at_ms,
                    resolved_outcome: market.resolved_outcome,
                });
            }
        }
        out
    }
}
