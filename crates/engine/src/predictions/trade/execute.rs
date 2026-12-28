#![allow(clippy::wildcard_imports)]

use super::*;

impl crate::world::World {
    /// Executes a binary prediction trade. Deducts Vault Balance (plus fee)
    /// on buys, credits net proceeds on sells, records prediction tape,
    /// fee conservation to House Treasury and keeps net worth marks fresh.
    ///
    /// # Errors
    ///
    /// Returns structured market/validation/cap/funds errors; state unchanged
    /// on failure.
    #[allow(clippy::too_many_lines)]
    pub fn execute_prediction_trade(
        &mut self,
        actor_id: &str,
        request: &PredictionTradeRequest,
        now_ms: i64,
    ) -> Result<PredictionTradeResult, WorldError> {
        self.ensure_actor_can_act(actor_id)?;
        if let Some(profile) = self.profile(actor_id)
            && profile.retired
        {
            return Err(WorldError::ProfileRetired);
        }
        let effective_now = self.world_time_ms.max(now_ms);
        let preview = self.preview_prediction_trade_at(actor_id, request, effective_now)?;
        let market = self
            .predictions
            .markets
            .get(&preview.market_id)
            .cloned()
            .ok_or_else(|| WorldError::PredictionMarketNotFound(preview.market_id.clone()))?;
        let old_price = market.price_yes_cents;
        let realism_edge_bps =
            if self.realism_enabled() && self.rules.simulation.realism.prediction_depth_enabled {
                self.bots
                    .bots
                    .values()
                    .find(|bot| bot.actor_id == actor_id)
                    .and_then(|bot| self.agent_prediction_probability_bps(&bot.id, &market.id))
                    .map(|model_bps| (model_bps - market.price_yes_cents.saturating_mul(100)).abs())
            } else {
                None
            };
        let price_min = self.rules.predictions.price_min_cents.max(1);
        let price_max = self.rules.predictions.price_max_cents.max(price_min);
        let mut realized = 0i64;
        let mut position = market.positions.get(actor_id).cloned().unwrap_or_default();
        let mut tape_kind = "trade".to_string();
        let mut new_fee_total = market.total_fees_cents;
        let mut new_volume = market.total_volume_cents;
        if preview.action == "buy" {
            let amount = preview.amount_cents;
            let fee = preview.fee_cents;
            self.debit_venue_wallet(
                actor_id,
                Wallet::Vault,
                preview.total_debit_cents,
                LedgerKind::PredictionTrade,
                Some(market.id.clone()),
                "Prediction market buy",
                now_ms,
            )?;
            if fee > 0 {
                crate::economy::house_collect_fee(
                    self,
                    fee,
                    Some(market.id.clone()),
                    "Prediction market fee",
                    now_ms,
                )?;
                self.record_fee_paid(actor_id, fee);
            }
            let (shares, new_yes, new_no) = buy_quote(
                market.yes_reserve_micro,
                market.no_reserve_micro,
                preview.side,
                amount,
            );
            if let Some(stored) = self.predictions.markets.get_mut(&market.id) {
                stored.yes_reserve_micro = new_yes;
                stored.no_reserve_micro = new_no;
                stored.pool_cash_cents = stored.pool_cash_cents.saturating_add(amount);
                stored.total_volume_cents = stored.total_volume_cents.saturating_add(amount);
                stored.total_fees_cents = stored.total_fees_cents.saturating_add(fee);
                stored.trade_count = stored.trade_count.saturating_add(1);
            }
            match preview.side {
                OutcomeSide::Yes => {
                    position.yes_micro = position.yes_micro.saturating_add(shares);
                    position.yes_cost_cents = position
                        .yes_cost_cents
                        .saturating_add(preview.total_debit_cents);
                }
                OutcomeSide::No => {
                    position.no_micro = position.no_micro.saturating_add(shares);
                    position.no_cost_cents = position
                        .no_cost_cents
                        .saturating_add(preview.total_debit_cents);
                }
            }
            new_fee_total = new_fee_total.saturating_add(fee);
            new_volume = new_volume.saturating_add(amount);
        } else {
            let held = match preview.side {
                OutcomeSide::Yes => position.yes_micro,
                OutcomeSide::No => position.no_micro,
            };
            let Some((gross_raw, _retired_micro, new_yes, new_no)) = sell_quote(
                market.yes_reserve_micro,
                market.no_reserve_micro,
                preview.side,
                preview.shares_micro,
            ) else {
                return Err(WorldError::InvalidPrediction(
                    "sell cannot be quoted".to_string(),
                ));
            };
            let gross = gross_raw.min(market.pool_cash_cents).max(0);
            let fee = fee_cents(gross, market.fee_bps);
            let net = gross.saturating_sub(fee);
            let total_cost = match preview.side {
                OutcomeSide::Yes => position.yes_cost_cents,
                OutcomeSide::No => position.no_cost_cents,
            };
            let basis_removed = mul_div_sat(
                total_cost,
                i64::try_from(preview.shares_micro).unwrap_or(i64::MAX),
                i64::try_from(held).unwrap_or(1),
            );
            if net > 0 {
                self.credit_venue_wallet(
                    actor_id,
                    Wallet::Vault,
                    net,
                    LedgerKind::PredictionPayout,
                    Some(market.id.clone()),
                    "Prediction market sell",
                    now_ms,
                );
            }
            if fee > 0 {
                crate::economy::house_collect_fee(
                    self,
                    fee,
                    Some(market.id.clone()),
                    "Prediction market fee",
                    now_ms,
                )?;
                self.record_fee_paid(actor_id, fee);
            }
            realized = net.saturating_sub(basis_removed);
            if let Some(stored) = self.predictions.markets.get_mut(&market.id) {
                stored.yes_reserve_micro = new_yes;
                stored.no_reserve_micro = new_no;
                stored.pool_cash_cents = stored.pool_cash_cents.saturating_sub(gross);
                stored.total_volume_cents = stored.total_volume_cents.saturating_add(gross);
                stored.total_fees_cents = stored.total_fees_cents.saturating_add(fee);
                stored.trade_count = stored.trade_count.saturating_add(1);
            }
            match preview.side {
                OutcomeSide::Yes => {
                    position.yes_micro = position.yes_micro.saturating_sub(preview.shares_micro);
                    position.yes_cost_cents = position.yes_cost_cents.saturating_sub(basis_removed);
                }
                OutcomeSide::No => {
                    position.no_micro = position.no_micro.saturating_sub(preview.shares_micro);
                    position.no_cost_cents = position.no_cost_cents.saturating_sub(basis_removed);
                }
            }
            position.realized_pnl_cents = position.realized_pnl_cents.saturating_add(realized);
            new_fee_total = new_fee_total.saturating_add(fee);
            new_volume = new_volume.saturating_add(gross);
            tape_kind = "sell".to_string();
            if realized != 0 {
                self.record_prediction_realized(actor_id, &market, realized, now_ms);
            }
        }
        if position.is_empty() {
            if let Some(stored) = self.predictions.markets.get_mut(&market.id) {
                stored.positions.remove(actor_id);
            }
        } else {
            let stored_position = position.clone();
            if let Some(stored) = self.predictions.markets.get_mut(&market.id) {
                stored
                    .positions
                    .insert(actor_id.to_string(), stored_position);
            }
        }
        let price_after;
        {
            let Some(stored) = self.predictions.markets.get_mut(&market.id) else {
                return Err(WorldError::PredictionMarketNotFound(market.id.clone()));
            };
            refresh_market_price(stored, now_ms, price_min, price_max);
            price_after = stored.price_yes_cents;
            stored.total_volume_cents = new_volume;
            stored.total_fees_cents = new_fee_total;
        }
        let tape_id = self.predictions.next_tape_id;
        self.predictions.next_tape_id = tape_id.saturating_add(1);
        let tape = PredictionTapeEntry {
            id: tape_id,
            at_ms: now_ms,
            market_id: market.id.clone(),
            actor_id: actor_id.to_string(),
            kind: tape_kind,
            side: Some(preview.side),
            action: preview.action.clone(),
            shares_micro: preview.shares_micro,
            amount_cents: if preview.action == "buy" {
                preview.amount_cents
            } else {
                preview.net_credit_cents
            },
            fee_cents: preview.fee_cents,
            price_cents: price_after,
            price_yes_cents: price_after,
            outcome: None,
            note: format!(
                "{} {} at {}¢ (YES {}¢ -> {}¢)",
                preview.action,
                preview.side.as_str(),
                old_price,
                old_price,
                price_after
            ),
        };
        self.predictions.tape.push(tape.clone());
        if self.predictions.tape.len() > MAX_PREDICTION_TAPE {
            let overflow = self.predictions.tape.len() - MAX_PREDICTION_TAPE;
            self.predictions.tape.drain(0..overflow);
        }
        self.predictions.total_volume_cents =
            self.predictions
                .total_volume_cents
                .saturating_add(if preview.action == "buy" {
                    preview.amount_cents
                } else {
                    preview.net_credit_cents
                });
        self.predictions.total_fees_cents = self
            .predictions
            .total_fees_cents
            .saturating_add(preview.fee_cents);
        if preview.action == "buy" {
            // `record_prediction_trade` emits a progress event which records
            // the profile action exactly once.
            self.record_prediction_trade(actor_id, u64::from(preview.shares_micro > 0));
        } else if self.profile(actor_id).is_some() {
            self.record_profile_action(actor_id, "prediction_trade");
        }
        self.emit_mib(crate::mib::MibSignal::AttentionSignal {
            sku: market.params.sku.clone(),
            score_bps: 400,
            reason: "prediction_trade".to_string(),
            related_id: Some(market.id.clone()),
        });
        self.refresh_prediction_marks_for(actor_id);
        let tracked_volume = if preview.action == "buy" {
            preview.amount_cents
        } else {
            preview.net_credit_cents
        };
        self.record_prediction_participation(
            actor_id,
            &market.id,
            tracked_volume,
            realism_edge_bps,
            now_ms,
        );
        self.revision = self.revision.saturating_add(1);
        let market_after = self
            .predictions
            .markets
            .get(&market.id)
            .cloned()
            .ok_or_else(|| WorldError::PredictionMarketNotFound(market.id.clone()))?;
        let balance = self.venue_balance(actor_id, Wallet::Vault);
        let mut result_preview = preview;
        result_preview.new_price_yes_cents = price_after;
        result_preview.balance_after_cents = balance;
        result_preview.position_cost_after_cents = market_after
            .positions
            .get(actor_id)
            .map_or(0, |p| p.yes_cost_cents.saturating_add(p.no_cost_cents));
        Ok(PredictionTradeResult {
            preview: result_preview,
            tape,
            realized_pnl_cents: realized,
            position,
            balance_cents: balance,
            market: market_after,
        })
    }
}
