//! Prediction market trading: preview, execute buy/sell, caps, fees, cost
//! basis, Prediction Tape and mark-to-market net worth tracking.

use domain::Wallet;

use super::cpmm::{
    buy_quote, fee_cents, position_value_cents, price_yes_cents, refresh_market_price, sell_quote,
};
use super::state::{
    MAX_PREDICTION_TAPE, OutcomeSide, PredictionMarket, PredictionMarketStatus,
    PredictionPositionView, PredictionTapeEntry, PredictionTradePreview, PredictionTradeRequest,
    PredictionTradeResult,
};
use crate::error::WorldError;
use crate::ledger::LedgerKind;
use crate::valuation::mul_div_sat;

impl crate::world::World {
    fn prediction_cap_for(&self, actor_id: &str, market: &PredictionMarket) -> i64 {
        let config = &self.rules.predictions;
        let base = config.max_profile_position_cents.max(1);
        if market.resolve_kind == "profile_upper_half"
            && market.params.profile_id.as_deref() == Some(actor_id)
        {
            mul_div_sat(
                base,
                i64::try_from(config.profile_self_market_cap_bps).unwrap_or(5_000),
                10_000,
            )
            .max(1)
        } else {
            base
        }
    }

    /// Total outstanding user-held shares per side; used for payout caps.
    fn outstanding_shares_micro(market: &PredictionMarket, side: OutcomeSide) -> u64 {
        market
            .positions
            .values()
            .map(|position| match side {
                OutcomeSide::Yes => position.yes_micro,
                OutcomeSide::No => position.no_micro,
            })
            .fold(0u64, u64::saturating_add)
    }

    fn market_payout_cap_shares(&self) -> u64 {
        let cap_cents = self.rules.predictions.max_market_payout_cents.max(1);
        u64::try_from(cap_cents)
            .unwrap_or(u64::MAX)
            .saturating_mul(10_000)
    }

    /// Previews a binary prediction trade without mutating state.
    ///
    /// # Errors
    ///
    /// Returns structured market/validation/cap/funds errors.
    #[allow(clippy::too_many_lines)]
    pub fn preview_prediction_trade(
        &self,
        actor_id: &str,
        request: &PredictionTradeRequest,
    ) -> Result<PredictionTradePreview, WorldError> {
        if self.profile(actor_id).is_none() {
            // Non-profile actors/bots are allowed; validate non-empty id.
            if actor_id.trim().is_empty() {
                return Err(WorldError::ProfileNotFound);
            }
        }
        let market = self
            .predictions
            .markets
            .get(&request.market_id)
            .ok_or_else(|| WorldError::PredictionMarketNotFound(request.market_id.clone()))?;
        if !market.status.is_tradable() || self.world_time_ms >= market.close_at_ms {
            return Err(WorldError::MarketClosed);
        }
        let side = OutcomeSide::parse(&request.side)
            .ok_or_else(|| WorldError::InvalidPrediction("side must be yes or no".to_string()))?;
        let action = request.action.trim().to_ascii_lowercase();
        if action != "buy" && action != "sell" {
            return Err(WorldError::InvalidPrediction(
                "action must be buy or sell".to_string(),
            ));
        }
        let position = market.positions.get(actor_id).cloned().unwrap_or_default();
        let cap = self.prediction_cap_for(actor_id, market);
        let balance = self.venue_balance(actor_id, Wallet::Vault);
        let price_min = self.rules.predictions.price_min_cents.max(1);
        let price_max = self.rules.predictions.price_max_cents.max(price_min);
        if action == "buy" {
            let amount = request.amount_cents.unwrap_or(0);
            if amount <= 0 {
                return Err(WorldError::InvalidPrediction(
                    "amount_cents must be positive".to_string(),
                ));
            }
            let fee = fee_cents(amount, market.fee_bps);
            let total = amount.saturating_add(fee);
            let cost_after = position
                .yes_cost_cents
                .saturating_add(position.no_cost_cents)
                .saturating_add(total);
            if cost_after > cap {
                return Err(WorldError::PredictionCapExceeded(format!(
                    "position cap is {cap} cents"
                )));
            }
            if balance < total {
                return Err(WorldError::InsufficientFunds {
                    required_cents: total,
                    available_cents: balance,
                });
            }
            let (shares, new_yes, new_no) = buy_quote(
                market.yes_reserve_micro,
                market.no_reserve_micro,
                side,
                amount,
            );
            if shares == 0 {
                return Err(WorldError::InvalidPrediction(
                    "amount too small to mint shares".to_string(),
                ));
            }
            let cap_shares = self.market_payout_cap_shares();
            let outstanding = Self::outstanding_shares_micro(market, side).saturating_add(shares);
            if outstanding > cap_shares {
                return Err(WorldError::PredictionCapExceeded(
                    "market payout cap reached".to_string(),
                ));
            }
            let new_price = price_yes_cents(new_yes, new_no, price_min, price_max);
            let avg_price = if shares > 0 {
                amount.saturating_mul(1_000_000) / i64::try_from(shares).unwrap_or(1).max(1)
            } else {
                0
            };
            let max_payout = super::cpmm::micro_to_cents(shares, 100);
            Ok(PredictionTradePreview {
                market_id: market.id.clone(),
                side,
                action,
                amount_cents: amount,
                shares_micro: shares,
                avg_price_cents: avg_price,
                fee_cents: fee,
                total_debit_cents: total,
                net_credit_cents: 0,
                new_price_yes_cents: new_price,
                max_payout_cents: max_payout,
                balance_after_cents: balance.saturating_sub(total),
                position_cost_after_cents: cost_after,
                cap_cents: cap,
            })
        } else {
            let held = match side {
                OutcomeSide::Yes => position.yes_micro,
                OutcomeSide::No => position.no_micro,
            };
            let shares = if request.sell_all {
                held
            } else {
                request.shares_micro.unwrap_or(0)
            };
            if shares == 0 || shares > held {
                return Err(WorldError::InsufficientShares {
                    requested: shares,
                    available: held,
                });
            }
            let Some((gross, _m, new_yes, new_no)) = sell_quote(
                market.yes_reserve_micro,
                market.no_reserve_micro,
                side,
                shares,
            ) else {
                return Err(WorldError::InvalidPrediction(
                    "sell cannot be quoted".to_string(),
                ));
            };
            let gross = gross.min(market.pool_cash_cents).max(0);
            let fee = fee_cents(gross, market.fee_bps);
            let net = gross.saturating_sub(fee);
            let total_cost = match side {
                OutcomeSide::Yes => position.yes_cost_cents,
                OutcomeSide::No => position.no_cost_cents,
            };
            let basis_removed = mul_div_sat(
                total_cost,
                i64::try_from(shares).unwrap_or(i64::MAX),
                i64::try_from(held).unwrap_or(1),
            );
            let cost_after = position
                .yes_cost_cents
                .saturating_add(position.no_cost_cents)
                .saturating_sub(basis_removed);
            let new_price = price_yes_cents(new_yes, new_no, price_min, price_max);
            Ok(PredictionTradePreview {
                market_id: market.id.clone(),
                side,
                action,
                amount_cents: 0,
                shares_micro: shares,
                avg_price_cents: if shares > 0 {
                    (gross.saturating_mul(1_000_000) / i64::try_from(shares).unwrap_or(1).max(1))
                        .max(0)
                } else {
                    0
                },
                fee_cents: fee,
                total_debit_cents: 0,
                net_credit_cents: net,
                new_price_yes_cents: new_price,
                max_payout_cents: 0,
                balance_after_cents: balance.saturating_add(net),
                position_cost_after_cents: cost_after,
                cap_cents: cap,
            })
        }
    }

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
        if let Some(profile) = self.profile(actor_id)
            && profile.retired
        {
            return Err(WorldError::ProfileRetired);
        }
        let preview = self.preview_prediction_trade(actor_id, request)?;
        let market = self
            .predictions
            .markets
            .get(&preview.market_id)
            .cloned()
            .ok_or_else(|| WorldError::PredictionMarketNotFound(preview.market_id.clone()))?;
        let old_price = market.price_yes_cents;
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
                self.house_record_fee(fee);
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
                self.house_record_fee(fee);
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
            self.record_prediction_trade(actor_id, u64::from(preview.shares_micro > 0));
        }
        self.emit_mib(crate::mib::MibSignal::AttentionSignal {
            sku: market.params.sku.clone(),
            score_bps: 400,
            reason: "prediction_trade".to_string(),
            related_id: Some(market.id.clone()),
        });
        self.refresh_prediction_marks_for(actor_id);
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
                let value = super::cpmm::micro_to_cents(shares, price_cents);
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
