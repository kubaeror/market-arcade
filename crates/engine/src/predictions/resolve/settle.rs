#![allow(clippy::wildcard_imports)]

use super::*;

impl World {
    /// Updates rolling window observations for a market at the current state.
    pub fn observe_prediction_market(&mut self, market_id: &str) {
        let Some(snapshot) = self.predictions.markets.get(market_id).cloned() else {
            return;
        };
        if !matches!(
            snapshot.status,
            PredictionMarketStatus::Open | PredictionMarketStatus::Closed
        ) {
            return;
        }
        let mut observed_yes = snapshot.observed_yes;
        let mut saw_full = snapshot.saw_full;
        match snapshot.resolve_kind.as_str() {
            "category_intake_state" => {
                if let Some(category) = &snapshot.params.category {
                    let state = self
                        .vault
                        .category_states
                        .get(category)
                        .copied()
                        .unwrap_or_else(|| self.vault_category_state(category));
                    let target = snapshot.params.target_state.as_deref().unwrap_or("full");
                    if state.as_str() == target {
                        observed_yes = true;
                    }
                }
            }
            "intake_reopen_before" => {
                if let Some(category) = &snapshot.params.category {
                    let state = self
                        .vault
                        .category_states
                        .get(category)
                        .copied()
                        .unwrap_or_else(|| self.vault_category_state(category));
                    if state.as_str() == "full" {
                        saw_full = true;
                    } else if saw_full {
                        observed_yes = true;
                    }
                }
            }
            "event_resolved" => {
                if let Some(kind) = &snapshot.params.event_kind
                    && self
                        .current_active_event_kinds(self.world_time_ms)
                        .iter()
                        .any(|value| value == kind)
                {
                    observed_yes = true;
                }
            }
            _ => {}
        }
        if let Some(market) = self.predictions.markets.get_mut(market_id) {
            market.observed_yes = observed_yes;
            market.saw_full = saw_full;
        }
    }

    /// Pays out every open position of `market_id` exactly once.
    #[allow(clippy::too_many_lines)]
    pub fn settle_prediction_market(&mut self, market_id: &str, now_ms: i64) {
        let Some(market) = self.predictions.markets.get(market_id).cloned() else {
            return;
        };
        if !matches!(
            market.status,
            PredictionMarketStatus::Open | PredictionMarketStatus::Closed
        ) {
            return;
        }
        let resolution = self.resolve_prediction_outcome(&market);
        let (status, outcome, detail) = match resolution {
            Resolution::Yes => (
                PredictionMarketStatus::Resolved,
                Some(true),
                "Resolved YES".to_string(),
            ),
            Resolution::No => (
                PredictionMarketStatus::Resolved,
                Some(false),
                "Resolved NO".to_string(),
            ),
            Resolution::Void(reason) => (
                PredictionMarketStatus::Void,
                None,
                format!("Void: {reason}"),
            ),
        };
        let void_payout = self.rules.predictions.void_payout_cents.max(0);
        let mut required_payouts: Vec<(String, PredictionPosition, i64)> = Vec::new();
        let mut total_required = 0i64;
        for (actor_id, position) in &market.positions {
            if position.is_empty() {
                continue;
            }
            let per_share = match outcome {
                Some(true) => {
                    if position.yes_micro > 0 {
                        100
                    } else {
                        0
                    }
                }
                Some(false) => {
                    if position.no_micro > 0 {
                        100
                    } else {
                        0
                    }
                }
                None => void_payout,
            };
            let shares = match outcome {
                Some(true) => position.yes_micro,
                Some(false) => position.no_micro,
                None => position.yes_micro.saturating_add(position.no_micro),
            };
            let raw_payout = crate::predictions::cpmm::micro_to_cents(shares, per_share);
            total_required = total_required.saturating_add(raw_payout);
            required_payouts.push((actor_id.clone(), position.clone(), raw_payout));
        }
        // The market's house bankroll was escrowed out of Treasury when the
        // market was created, so its full committed amount is always backed
        // and cannot be haircut by concurrent resolutions or Treasury spends.
        let actual_house_available = market.house_bankroll_cents.max(0);
        let available_funds = market
            .pool_cash_cents
            .saturating_add(actual_house_available)
            .max(0);
        let shortfall_scale = total_required > available_funds && total_required > 0;
        let mut total_payout = 0i64;
        let mut actor_entries: Vec<(String, PredictionPosition)> = Vec::new();
        for (actor_id, position, raw_payout) in required_payouts {
            let payout = if shortfall_scale {
                crate::valuation::mul_div_sat(raw_payout, available_funds, total_required)
            } else {
                raw_payout
            };
            let basis = position
                .yes_cost_cents
                .saturating_add(position.no_cost_cents);
            let realized = payout.saturating_sub(basis);
            total_payout = total_payout.saturating_add(payout);
            if payout > 0 {
                self.credit_venue_wallet(
                    &actor_id,
                    domain::enums::Wallet::Vault,
                    payout,
                    crate::ledger::LedgerKind::PredictionPayout,
                    Some(market_id.to_string()),
                    "Prediction settlement payout",
                    now_ms,
                );
            }
            if realized != 0 {
                self.record_prediction_realized(&actor_id, &market, realized, now_ms);
            }
            let position_after = PredictionPosition {
                yes_micro: 0,
                no_micro: 0,
                yes_cost_cents: 0,
                no_cost_cents: 0,
                realized_pnl_cents: position.realized_pnl_cents.saturating_add(realized),
            };
            actor_entries.push((actor_id, position_after));
        }
        let unpaid_shortfall = total_required.saturating_sub(total_payout);
        let tape_id = self.predictions.next_tape_id;
        self.predictions.next_tape_id = tape_id.saturating_add(1);
        let price_yes = match outcome {
            Some(true) => 100,
            Some(false) => 0,
            None => 50,
        };
        self.predictions
            .tape
            .push(crate::predictions::state::PredictionTapeEntry {
                id: tape_id,
                at_ms: now_ms,
                market_id: market_id.to_string(),
                actor_id: "house".to_string(),
                kind: "resolution".to_string(),
                side: None,
                action: status.as_str().to_string(),
                shares_micro: 0,
                amount_cents: total_payout,
                fee_cents: 0,
                price_cents: price_yes,
                price_yes_cents: price_yes,
                outcome,
                note: detail.clone(),
            });
        if self.predictions.tape.len() > crate::predictions::state::MAX_PREDICTION_TAPE {
            let overflow =
                self.predictions.tape.len() - crate::predictions::state::MAX_PREDICTION_TAPE;
            self.predictions.tape.drain(0..overflow);
        }
        if let Some(stored) = self.predictions.markets.get_mut(market_id) {
            stored.status = status;
            stored.resolved_outcome = outcome;
            stored.resolved_at_ms = Some(now_ms);
            stored.resolution_detail.clone_from(&detail);
            stored.total_payout_cents = stored.total_payout_cents.saturating_add(total_payout);
            stored.last_price_cents = price_yes;
            stored.price_yes_cents = price_yes.clamp(1, 99);
            for (actor_id, position) in actor_entries {
                stored.positions.insert(actor_id, position);
            }
        }
        // Update House outcomes using only actually funded pool cash and
        // reserved bankroll. Residual pool cash is booked to Treasury; unused
        // bankroll is released back to Treasury.
        let from_pool = total_payout.min(market.pool_cash_cents).max(0);
        let from_house = total_payout
            .saturating_sub(from_pool)
            .min(actual_house_available)
            .max(0);
        let pool_residual = market.pool_cash_cents.saturating_sub(from_pool).max(0);
        let bankroll_released = market
            .house_bankroll_cents
            .saturating_sub(from_house)
            .max(0);
        if let Some(stored) = self.predictions.markets.get_mut(market_id) {
            stored.pool_cash_cents = 0;
            stored.house_bankroll_cents = 0;
        }
        // Escrowed bankroll was already debited from Treasury at creation;
        // only unused bankroll and residual pool cash are returned now.
        let treasury = &mut self.vault.house.treasury;
        treasury.reserve_cents = treasury
            .reserve_cents
            .saturating_add(pool_residual)
            .saturating_add(bankroll_released);
        treasury.realized_pnl_cents = treasury
            .realized_pnl_cents
            .saturating_add(pool_residual.saturating_sub(from_house));
        self.predictions.total_house_payouts_cents = self
            .predictions
            .total_house_payouts_cents
            .saturating_add(from_house);
        self.predictions.total_pool_residual_cents = self
            .predictions
            .total_pool_residual_cents
            .saturating_add(pool_residual);
        self.predictions.total_bankroll_released_cents = self
            .predictions
            .total_bankroll_released_cents
            .saturating_add(bankroll_released);
        self.predictions.total_unpaid_cents = self
            .predictions
            .total_unpaid_cents
            .saturating_add(unpaid_shortfall);
        self.predictions.total_payouts_cents = self
            .predictions
            .total_payouts_cents
            .saturating_add(total_payout);
        self.predictions.resolved_markets = self.predictions.resolved_markets.saturating_add(1);
        if outcome.is_none() {
            self.predictions.void_markets = self.predictions.void_markets.saturating_add(1);
        }
        // Notify profile holders.
        let holders: Vec<String> = market
            .positions
            .keys()
            .filter(|actor| self.profile(actor).is_some())
            .cloned()
            .collect();
        let world_time_ms = self.world_time_ms;
        for profile_id in holders {
            if let Some(profile) = self.profile_mut(&profile_id) {
                profile.push_notification(
                    now_ms,
                    world_time_ms,
                    "prediction_resolved",
                    "Prediction market resolved",
                    &format!("{} — {}", market.question, detail),
                );
            }
        }
        self.refresh_all_prediction_marks();
        self.revision = self.revision.saturating_add(1);
    }

    pub(crate) fn record_prediction_realized(
        &mut self,
        actor_id: &str,
        market: &PredictionMarket,
        realized: i64,
        now_ms: i64,
    ) {
        if self.profile(actor_id).is_none() {
            return;
        }
        let mut event = ProgressEvent::new(ObjectiveKind::RealizedProfit, 1);
        event.venue = Some("prediction".to_string());
        event.source = Some("prediction".to_string());
        event.realized_cents = realized;
        event.value_cents = realized.abs();
        event.at_ms = Some(now_ms);
        let _ = market;
        self.record_progress_event(actor_id, event);
    }
}
