#![allow(clippy::wildcard_imports)]

use super::super::scheduler::{BotActionOutcome, BotOpportunityQueues};
use super::*;

impl World {
    pub(super) fn prediction_probability_bps(
        &self,
        firm: &BotFirm,
        market: &PredictionMarket,
        tick: u64,
    ) -> i64 {
        let bias = firm.memory.bias_bps;
        let p = match market.resolve_kind.as_str() {
            "reference_price_above" | "market_mid_above" => {
                let (Some(sku), Some(threshold)) =
                    (&market.params.sku, market.params.threshold_cents)
                else {
                    return 5_000;
                };
                let current = if market.resolve_kind == "market_mid_above" {
                    self.market
                        .skus
                        .get(sku)
                        .and_then(|state| state.last_price_cents)
                        .unwrap_or_else(|| self.sku_fvm_cents(sku))
                } else {
                    self.market.skus.get(sku).map_or_else(
                        || self.sku_fvm_cents(sku),
                        |state| state.reference_price_cents,
                    )
                }
                .max(1);
                let expected_bps = self
                    .analyst_consensus_for_sku(sku, self.world_time_ms)
                    .map_or(0, |snapshot| snapshot.expected_change_bps / 3)
                    .clamp(-1_500, 1_500);
                let target = mul_div_sat(current, 10_000 + expected_bps, 10_000).max(1);
                let diff_bps =
                    mul_div_sat(target.saturating_sub(threshold), 10_000, threshold.max(1));
                (5_000 + diff_bps / 2).clamp(300, 9_700)
            }
            "regime_equals" => {
                let expected = market.params.regime.as_deref().unwrap_or("calm");
                self.bots
                    .regime
                    .probabilities_bps
                    .get(expected)
                    .copied()
                    .unwrap_or(1_667)
            }
            "category_intake_state" => {
                let Some(category) = &market.params.category else {
                    return 5_000;
                };
                let state = self
                    .vault
                    .category_states
                    .get(category)
                    .copied()
                    .unwrap_or_else(|| self.vault_category_state(category));
                if state.as_str() == "full" || market.observed_yes {
                    8_000
                } else if state.as_str() == "limited" {
                    5_000
                } else {
                    2_000
                }
            }
            "intake_reopen_before" => {
                if market.observed_yes {
                    8_500
                } else if market.saw_full {
                    6_000
                } else {
                    1_500
                }
            }
            "event_resolved" => {
                if market.observed_yes {
                    8_500
                } else {
                    2_000
                }
            }
            "profile_upper_half" => 5_500,
            "league_rank_top" => 4_500,
            _ => 5_000,
        };
        let noise = i64::try_from(
            domain::rng::splitmix64(
                self.seed
                    ^ fnv1a_local(firm.id.as_bytes())
                    ^ tick.wrapping_mul(0x9E37_79B9_7F4A_7C15),
            ) % 401,
        )
        .unwrap_or(0)
            - 200;
        (p + bias / 4 + noise).clamp(200, 9_800)
    }

    pub(crate) fn bot_analyst(&mut self, firm: &BotFirm, now_ms: i64) {
        let market_ids: Vec<String> = self.predictions.markets.keys().cloned().collect();
        let _ = self.bot_prediction_trade_with_threshold(firm, &market_ids, now_ms, false, 150, 2);
    }

    pub(crate) fn bot_prediction_venue_action(
        &mut self,
        firm: &BotFirm,
        opp: &BotOpportunityQueues,
        _tick_index: u64,
        now_ms: i64,
    ) -> BotActionOutcome {
        if !firm.is_active() {
            return BotActionOutcome::Skipped;
        }
        let market_ids = if opp.prediction_market_ids.is_empty() {
            self.predictions.markets.keys().cloned().collect::<Vec<_>>()
        } else {
            opp.prediction_market_ids.clone()
        };
        let small = firm.archetype != "analyst";
        let traded =
            self.bot_prediction_trade_with_threshold(firm, &market_ids, now_ms, small, 150, 2);
        if traded {
            BotActionOutcome::Success
        } else {
            BotActionOutcome::Skipped
        }
    }

    #[allow(clippy::too_many_lines)]
    fn bot_prediction_trade_with_threshold(
        &mut self,
        firm: &BotFirm,
        market_ids: &[String],
        now_ms: i64,
        small: bool,
        edge_threshold_bps: i64,
        max_trades: usize,
    ) -> bool {
        if !firm.is_active() {
            return false;
        }
        let tick = u64::try_from(now_ms / self.rules.tick_ms.max(1)).unwrap_or(0);
        let mut trades = 0usize;
        let mut traded_any = false;
        for market_id in market_ids {
            if trades >= max_trades {
                break;
            }
            let market_id = market_id.clone();
            let Some(market) = self.predictions.markets.get(&market_id).cloned() else {
                continue;
            };
            if market.status != crate::predictions::PredictionMarketStatus::Open
                || now_ms >= market.close_at_ms
            {
                continue;
            }
            let model = self.prediction_probability_bps(firm, &market, tick);
            let yes_price_bps = market.price_yes_cents.saturating_mul(100);
            let edge_bps = model.saturating_sub(yes_price_bps);
            let position = market
                .positions
                .get(&firm.actor_id)
                .cloned()
                .unwrap_or_default();
            if position.yes_micro > 0 && edge_bps < -300 {
                let request = PredictionTradeRequest {
                    market_id: market_id.clone(),
                    side: "yes".to_string(),
                    action: "sell".to_string(),
                    sell_all: true,
                    ..Default::default()
                };
                if self
                    .execute_prediction_trade(&firm.actor_id, &request, now_ms)
                    .is_ok()
                {
                    self.bot_note_action(&firm.id, now_ms);
                    trades += 1;
                    traded_any = true;
                }
                continue;
            }
            if position.no_micro > 0 && edge_bps > 300 {
                let request = PredictionTradeRequest {
                    market_id: market_id.clone(),
                    side: "no".to_string(),
                    action: "sell".to_string(),
                    sell_all: true,
                    ..Default::default()
                };
                if self
                    .execute_prediction_trade(&firm.actor_id, &request, now_ms)
                    .is_ok()
                {
                    self.bot_note_action(&firm.id, now_ms);
                    trades += 1;
                    traded_any = true;
                }
                continue;
            }
            if edge_bps.abs() < edge_threshold_bps {
                continue;
            }
            let side = if edge_bps > 0 {
                OutcomeSide::Yes
            } else {
                OutcomeSide::No
            };
            let balance = self.venue_balance(&firm.actor_id, Wallet::Vault);
            let budget = self.bot_budget_remaining_fresh(&firm.id, now_ms);
            let mut amount = mul_div_sat(balance.max(0), 1_200, 10_000)
                .min(mul_div_sat(budget, 2_000, 10_000))
                .min(if small { 5_000 } else { 25_000 })
                .max(0);
            if amount < 100 {
                continue;
            }
            let mut did_trade = false;
            for _ in 0..3 {
                let budget = self.bot_budget_remaining_fresh(&firm.id, now_ms);
                let balance = self.venue_balance(&firm.actor_id, Wallet::Vault);
                let request = PredictionTradeRequest {
                    market_id: market_id.clone(),
                    side: side.as_str().to_string(),
                    action: "buy".to_string(),
                    amount_cents: Some(amount),
                    ..Default::default()
                };
                match self.preview_prediction_trade(&firm.actor_id, &request) {
                    Ok(preview) => {
                        if preview.total_debit_cents > budget || preview.total_debit_cents > balance
                        {
                            amount /= 2;
                            continue;
                        }
                        if !self.bot_charge_budget(&firm.id, preview.total_debit_cents) {
                            break;
                        }
                        match self.execute_prediction_trade(&firm.actor_id, &request, now_ms) {
                            Ok(_) => {
                                self.bot_note_action(&firm.id, now_ms);
                                trades += 1;
                                did_trade = true;
                                traded_any = true;
                            }
                            Err(_) => {
                                self.bot_refund_budget(&firm.id, preview.total_debit_cents);
                            }
                        }
                        break;
                    }
                    Err(WorldError::PredictionCapExceeded(_)) => {
                        amount /= 2;
                    }
                    Err(_) => break,
                }
            }
            if did_trade {
                break;
            }
        }
        traded_any
    }
}
