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

impl crate::world::World {
    /// Removes a profile's open prediction positions when it retires.
    ///
    /// Open/closed markets are settled at the current CPMM mark-to-market
    /// value (paid from pool cash first, then the market's reserved house
    /// bankroll) without moving prices or charging a fee. Resolved/void
    /// markets only drop any stored position row. Never emits notifications
    /// or progression events for the retired profile.
    #[allow(clippy::too_many_lines)]
    pub(crate) fn liquidate_prediction_positions_for_retirement(
        &mut self,
        profile_id: &str,
        now_ms: i64,
    ) -> usize {
        use crate::ledger::LedgerKind;
        use domain::Wallet;

        let market_ids: Vec<String> = self.predictions.markets.keys().cloned().collect();
        let mut settled_positions = 0usize;
        let mut changed = false;
        for market_id in market_ids {
            let Some(market) = self.predictions.markets.get(&market_id).cloned() else {
                continue;
            };
            let Some(position) = market.positions.get(profile_id).cloned() else {
                continue;
            };
            let active = matches!(
                market.status,
                PredictionMarketStatus::Open | PredictionMarketStatus::Closed
            );
            if !active || position.is_empty() {
                if let Some(stored) = self.predictions.markets.get_mut(&market_id) {
                    stored.positions.remove(profile_id);
                }
                changed = true;
                continue;
            }
            let fair = crate::predictions::cpmm::position_value_cents(&market, &position).max(0);
            let actual_house_available = self
                .vault
                .house
                .treasury
                .reserve_cents
                .max(0)
                .min(market.house_bankroll_cents.max(0));
            let available = market
                .pool_cash_cents
                .max(0)
                .saturating_add(actual_house_available);
            let payout = fair.min(available).max(0);
            let from_pool = payout.min(market.pool_cash_cents.max(0));
            let from_house = payout.saturating_sub(from_pool).min(actual_house_available);
            if payout > 0 {
                self.credit_venue_wallet(
                    profile_id,
                    Wallet::Vault,
                    payout,
                    LedgerKind::PredictionPayout,
                    Some(market_id.clone()),
                    "Prediction position settled on retirement",
                    now_ms,
                );
            }
            if from_house > 0 {
                let treasury = &mut self.vault.house.treasury;
                treasury.reserve_cents = treasury.reserve_cents.saturating_sub(from_house);
                treasury.realized_pnl_cents =
                    treasury.realized_pnl_cents.saturating_sub(from_house);
            }
            if let Some(stored) = self.predictions.markets.get_mut(&market_id) {
                stored.pool_cash_cents = stored.pool_cash_cents.saturating_sub(from_pool);
                stored.house_bankroll_cents =
                    stored.house_bankroll_cents.saturating_sub(from_house);
                stored.total_payout_cents = stored.total_payout_cents.saturating_add(payout);
                stored.positions.remove(profile_id);
            }
            self.predictions.total_house_payouts_cents = self
                .predictions
                .total_house_payouts_cents
                .saturating_add(from_house);
            self.predictions.total_payouts_cents =
                self.predictions.total_payouts_cents.saturating_add(payout);
            self.predictions.total_unpaid_cents = self
                .predictions
                .total_unpaid_cents
                .saturating_add(fair.saturating_sub(payout));
            settled_positions = settled_positions.saturating_add(1);
            changed = true;
        }
        if changed {
            if let Some(profile) = self.profile_mut(profile_id) {
                profile.prediction_value_cents = 0;
            }
            self.revision = self.revision.saturating_add(1);
        }
        settled_positions
    }
}
