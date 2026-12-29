//! Market regime classifier, V730 index enrichment, whale footprint detection
//! from public fills and public Supply/Float estimates.

use std::collections::BTreeMap;

use crate::mib::MibSignal;
use crate::tape::TapeFilter;
use crate::valuation::mul_div_sat;
use crate::world::World;
use crate::world_events::news::ArticleDraft;

use super::bots::{
    FloatEstimate, MAX_FLOAT_ESTIMATES, MAX_REGIME_HISTORY, MAX_WHALE_ALERTS, RegimeChange,
    RegimeMetrics, RegimePoint, WhaleAlert,
};

pub const REGIMES: [&str; 6] = ["calm", "bull", "euphoria", "fear", "crash", "recovery"];

impl World {
    /// Regime-driven editorial tone used by the newsroom. Reads the live
    /// simulation `RegimeState` classifier (falling back to the calendar
    /// label only before the simulation has initialized).
    #[must_use]
    pub fn sim_news_tone(&self) -> &'static str {
        match self.sim_regime_label().as_str() {
            "calm" => "measured",
            "bull" => "confident",
            "euphoria" => "euphoric",
            "fear" => "cautious",
            "crash" => "alarmed",
            "recovery" => "hopeful",
            _ => "neutral",
        }
    }

    /// Public Supply/Float estimate for one SKU: real ledger-derived supply
    /// counters/floats plus public 24h tape flow.
    #[must_use]
    pub fn sim_float_estimate(&self, sku: &str) -> FloatEstimate {
        let supply = self.supply_float_view(sku);
        let cutoff = self.world_time_ms.saturating_sub(86_400_000);
        let mut buy = 0u64;
        let mut sold = 0u64;
        let mut volume = 0i64;
        for entry in &self.tape.entries {
            if entry.sku == sku && entry.world_time_ms >= cutoff {
                volume = volume.saturating_add(entry.gross_cents);
                let is_buy = entry
                    .side
                    .is_some_and(|side| side == crate::market::OrderSide::Buy);
                if is_buy {
                    buy = buy.saturating_add(entry.qty);
                } else {
                    sold = sold.saturating_add(entry.qty);
                }
            }
        }
        FloatEstimate {
            sku: sku.to_string(),
            estimated_float_units: supply.float_units,
            vault_stock_units: self.vault_stock_units(sku),
            minted_units: supply.minted_units,
            burned_units: supply.burned_units,
            live_units: supply.live_units,
            player_units: supply.player_units,
            agent_units: supply.agent_units,
            house_units: supply.house_units,
            venue_units: supply.venue_units,
            unique_units: supply.unique_units,
            escrowed_units: supply.escrowed_units,
            locked_units: supply.locked_units,
            collateral_units: supply.collateral_units,
            float_units: supply.float_units,
            lazy_baseline_units: supply.lazy_baseline_units,
            recent_buy_units: buy,
            recent_sell_units: sold,
            volume_24h_cents: volume,
            updated_at_ms: self.world_time_ms,
        }
    }

    fn regime_targets(metrics: &RegimeMetrics) -> BTreeMap<String, i64> {
        let c = metrics.change_24h_bps;
        let b = metrics.breadth_bps;
        let vol = metrics.volatility_bps;
        let sent = metrics.sentiment_bullish_bps;
        let mut scores: BTreeMap<String, i64> = BTreeMap::new();
        let crash = if c <= -1_500 || b < 3_000 {
            (-c).max(0)
                .saturating_add((3_000 - b).max(0).saturating_mul(2))
        } else {
            0
        };
        let fear = if c < -200 || b < 4_800 {
            (-c).max(0).saturating_add((5_000 - b).max(0))
        } else {
            0
        };
        let euphoria = if c > 700 && b > 6_200 {
            c.saturating_add((b - 6_000).max(0).saturating_mul(2))
        } else {
            0
        };
        let bull = if c > 100 && b > 5_000 {
            c.saturating_mul(2).saturating_add((b - 5_000).max(0))
        } else {
            0
        };
        let recovery = if c > -50 && b > 4_200 && (c > 0 || b > 5_200) {
            (c + 200).max(0).saturating_add((b - 4_200).max(0))
        } else {
            0
        };
        let calm = 500_i64
            .saturating_add((500 - sent.abs()).max(0))
            .saturating_add((400 - vol / 4).max(0));
        scores.insert("calm".to_string(), calm.max(1));
        scores.insert("bull".to_string(), bull.max(0));
        scores.insert("euphoria".to_string(), euphoria.max(0));
        scores.insert("fear".to_string(), fear.max(0));
        scores.insert("crash".to_string(), crash.max(0));
        scores.insert("recovery".to_string(), recovery.max(0));
        let total: i64 = scores.values().map(|v| (*v).max(0)).sum::<i64>().max(1);
        let mut out = BTreeMap::new();
        let mut assigned = 0i64;
        let last_key = "recovery";
        for regime in REGIMES {
            let score = scores.get(regime).copied().unwrap_or(0).max(0);
            let share = if regime == last_key {
                (10_000 - assigned).max(0)
            } else {
                mul_div_sat(score, 10_000, total)
            };
            assigned = assigned.saturating_add(share);
            out.insert(regime.to_string(), share);
        }
        // Correct any rounding drift into calm.
        let sum: i64 = out.values().sum();
        if sum != 10_000
            && let Some(calm) = out.get_mut("calm")
        {
            *calm = (*calm + (10_000 - sum)).max(0);
        }
        out
    }

    fn compute_regime_metrics(&self, now_ms: i64) -> RegimeMetrics {
        let sku_ids = self.market_skus_by_liquidity_tier();
        let summary = self.market_index_summary_with_skus(now_ms, sku_ids.as_ref());
        let mut spread_sum = 0i64;
        let mut spread_count = 0i64;
        let mut depth_score = 0i64;
        let best_books = crate::valuation::top_of_book_for_skus(
            &self.market,
            sku_ids.iter().take(40).map(String::as_str),
        );
        for sku in sku_ids.iter().take(40) {
            let (bid, ask) = best_books.get(sku).copied().unwrap_or((None, None));
            match (bid, ask) {
                (Some((b, bq)), Some((a, aq))) => {
                    let mid = (b.saturating_add(a)) / 2;
                    if mid > 0 {
                        let spread_bps = mul_div_sat(a.saturating_sub(b).max(0), 10_000, mid);
                        spread_sum = spread_sum.saturating_add(spread_bps.clamp(0, 20_000));
                        spread_count += 1;
                    }
                    let depth = bq.saturating_add(aq).min(500);
                    depth_score = depth_score.saturating_add(i64::try_from(depth).unwrap_or(0));
                }
                (Some((_, q)), None) | (None, Some((_, q))) => {
                    depth_score =
                        depth_score.saturating_add(i64::try_from(q.min(500)).unwrap_or(0) / 2);
                }
                _ => {}
            }
        }
        let avg_spread = if spread_count > 0 {
            spread_sum / spread_count
        } else {
            0
        };
        let depth_bps = mul_div_sat(depth_score, 10_000, 20_000).clamp(0, 10_000);
        // Derived all-SKU volatility sample (bounded 64 SKUs) keeps regime and
        // agent risk/spread decisions coherent with T40 dynamics.
        let mut volatility = 0i64;
        let mut vol_count = 0i64;
        for sku in sku_ids.iter().take(64) {
            if let Ok(derived) = self.derived_market_state(sku) {
                volatility = volatility.saturating_add(derived.volatility_bps.clamp(0, 5_000));
                vol_count += 1;
            }
        }
        if vol_count == 0 {
            for state in self.market.skus.values() {
                if let (Some(first), Some(last)) =
                    (state.daily_candles.first(), state.daily_candles.last())
                    && first.close_cents > 0
                {
                    let range = mul_div_sat(
                        last.high_cents.saturating_sub(last.low_cents).max(0),
                        10_000,
                        first.close_cents.max(1),
                    );
                    volatility = volatility.saturating_add(range.clamp(0, 5_000));
                }
                vol_count += 1;
            }
        }
        if vol_count > 0 {
            volatility /= vol_count;
        }
        let sentiment = self.analyst_sentiment_poll(now_ms).bullish_bps;
        RegimeMetrics {
            index_value_micros: summary.index_value_micros,
            change_24h_bps: summary.change_24h_bps,
            change_7d_bps: summary.change_7d_bps,
            breadth_bps: summary.breadth_bps,
            volume_gross_cents: summary.volume_gross_cents,
            avg_spread_bps: avg_spread,
            depth_score_bps: depth_bps,
            volatility_bps: volatility,
            sentiment_bullish_bps: sentiment,
        }
    }
}

mod tick;
mod whale;
