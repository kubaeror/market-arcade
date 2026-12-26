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
        self.preview_prediction_trade_at(actor_id, request, self.world_time_ms)
    }

    /// Previews a trade using an explicit effective operation time so close
    /// checks and execution agree between ticks.
    ///
    /// # Errors
    ///
    /// Returns structured market/validation/cap/funds errors.
    #[allow(clippy::too_many_lines)]
    pub fn preview_prediction_trade_at(
        &self,
        actor_id: &str,
        request: &PredictionTradeRequest,
        now_ms: i64,
    ) -> Result<PredictionTradePreview, WorldError> {
        if self.profile(actor_id).is_none() {
            // Non-profile actors/bots are allowed; validate non-empty id.
            if actor_id.trim().is_empty() {
                return Err(WorldError::ProfileNotFound);
            }
        }
        let effective_now = self.world_time_ms.max(now_ms);
        let market = self
            .predictions
            .markets
            .get(&request.market_id)
            .ok_or_else(|| WorldError::PredictionMarketNotFound(request.market_id.clone()))?;
        if !market.status.is_tradable() || effective_now >= market.close_at_ms {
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
                    "position cap is {}",
                    domain::format_usd_cents(cap)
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
            // House-backed solvency: worst-case payout (either side winning or
            // both sides paid on a void) must fit in pool cash + funded bankroll.
            let yes_out = Self::outstanding_shares_micro(market, OutcomeSide::Yes)
                .saturating_add(if side == OutcomeSide::Yes { shares } else { 0 });
            let no_out = Self::outstanding_shares_micro(market, OutcomeSide::No)
                .saturating_add(if side == OutcomeSide::No { shares } else { 0 });
            let yes_payout = super::cpmm::micro_to_cents(yes_out, 100);
            let no_payout = super::cpmm::micro_to_cents(no_out, 100);
            let void_payout = super::cpmm::micro_to_cents(
                yes_out.saturating_add(no_out),
                self.rules.predictions.void_payout_cents.max(0),
            );
            let max_liability = yes_payout.max(no_payout).max(void_payout);
            let backing = market
                .pool_cash_cents
                .saturating_add(amount)
                .saturating_add(market.house_bankroll_cents);
            if max_liability > backing {
                return Err(WorldError::PredictionCapExceeded(
                    "house bankroll solvency limit reached".to_string(),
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
}

mod execute;
mod positions;
