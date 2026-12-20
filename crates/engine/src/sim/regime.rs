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
    /// Public Supply/Float estimate for one SKU (deterministic proxy plus
    /// public vault stock and recent 24h tape flow).
    #[must_use]
    pub fn sim_float_estimate(&self, sku: &str) -> FloatEstimate {
        let estimated_float = self
            .catalog
            .sku(sku)
            .map_or(25, |meta| if meta.stackable { 500 } else { 25 });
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
            estimated_float_units: estimated_float,
            vault_stock_units: self.vault_stock_units(sku),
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
        let summary = self.market_index_summary(now_ms);
        let mut spread_sum = 0i64;
        let mut spread_count = 0i64;
        let mut depth_score = 0i64;
        let mut sku_ids: Vec<String> = self.market.skus.keys().cloned().collect();
        sku_ids.sort_by(|a, b| {
            let ta = self
                .catalog
                .sku(a)
                .map_or(2, |m| match m.liquidity_tier.as_str() {
                    "high" => 0,
                    "medium" => 1,
                    _ => 2,
                });
            let tb = self
                .catalog
                .sku(b)
                .map_or(2, |m| match m.liquidity_tier.as_str() {
                    "high" => 0,
                    "medium" => 1,
                    _ => 2,
                });
            ta.cmp(&tb).then_with(|| a.cmp(b))
        });
        for sku in sku_ids.iter().take(40) {
            let (bid, ask) = crate::valuation::top_of_book(&self.market, sku, None);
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
        let mut volatility = 0i64;
        let mut vol_count = 0i64;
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

    #[allow(clippy::too_many_lines)]
    fn detect_whales(&mut self, now_ms: i64) {
        let day = now_ms.div_euclid(86_400_000);
        let cutoff = now_ms.saturating_sub(86_400_000);
        let mut per_actor_sku: BTreeMap<(String, String), (i64, i64)> = BTreeMap::new();
        for entry in &self.tape.entries {
            if entry.world_time_ms < cutoff {
                continue;
            }
            if entry.buyer_id.starts_with("vault_") || entry.buyer_id.is_empty() {
                continue;
            }
            let is_buy = entry
                .side
                .is_some_and(|side| side == crate::market::OrderSide::Buy);
            let delta = if is_buy {
                i64::try_from(entry.qty).unwrap_or(i64::MAX)
            } else {
                -i64::try_from(entry.qty).unwrap_or(i64::MAX)
            };
            let slot = per_actor_sku
                .entry((entry.buyer_id.clone(), entry.sku.clone()))
                .or_insert((0, 0));
            slot.0 = slot.0.saturating_add(delta);
            slot.1 = slot.1.saturating_add(entry.gross_cents);
        }
        let big_threshold = self.rules.market.big_print_threshold_cents.max(1);
        for ((actor_id, sku), (net_units, notional)) in per_actor_sku {
            if net_units <= 0 || notional < big_threshold {
                continue;
            }
            let estimate = self.sim_float_estimate(&sku);
            let units = u64::try_from(net_units).unwrap_or(u64::MAX);
            let share_bps = mul_div_sat(
                i64::try_from(units).unwrap_or(i64::MAX),
                10_000,
                i64::try_from(estimate.estimated_float_units.max(1)).unwrap_or(1),
            )
            .clamp(0, 10_000);
            if share_bps < 2_000 && notional < big_threshold.saturating_mul(4) {
                continue;
            }
            let key = format!("{day}:{actor_id}:{sku}");
            if !self.bots.seen_whale_keys.insert(key) {
                continue;
            }
            let serial = self.bots.next_whale_id;
            self.bots.next_whale_id = serial.saturating_add(1);
            let note = format!(
                "{actor_id} accumulated {units} x {sku} on the public tape ({share_bps} bps of estimated float)."
            );
            self.bots.whale_alerts.push(WhaleAlert {
                id: serial,
                at_ms: now_ms,
                actor_id: actor_id.clone(),
                sku: sku.clone(),
                net_buy_units: units,
                notional_cents: notional,
                float_share_bps: share_bps,
                note: note.clone(),
            });
            if self.bots.whale_alerts.len() > MAX_WHALE_ALERTS {
                let overflow = self.bots.whale_alerts.len() - MAX_WHALE_ALERTS;
                self.bots.whale_alerts.drain(0..overflow);
            }
            if self.bots.seen_whale_keys.len() > 2_000 {
                let keys: Vec<String> = self
                    .bots
                    .seen_whale_keys
                    .iter()
                    .take(500)
                    .cloned()
                    .collect();
                for key in keys {
                    self.bots.seen_whale_keys.remove(&key);
                }
            }
            self.emit_mib(MibSignal::AttentionSignal {
                sku: Some(sku.clone()),
                score_bps: share_bps.max(2_500),
                reason: "whale_footprint".to_string(),
                related_id: Some(serial.to_string()),
            });
            self.emit_mib(MibSignal::ReputationSignal {
                profile_id: Some(actor_id),
                delta: 1,
                reason: "whale_watch".to_string(),
                source: "whale_detector".to_string(),
            });
            let draft = ArticleDraft {
                category: "whale_watch".to_string(),
                channel: "newsroom_headlines".to_string(),
                section: Some("whale_watch".to_string()),
                headline: format!(
                    "Whale Watch: heavy tape accumulation in {}",
                    self.item_display_name(&sku)
                ),
                lead: note.clone(),
                body: note,
                author_desk: "desk_whale".to_string(),
                related_skus: vec![sku.clone()],
                ..ArticleDraft::default()
            };
            let _ = self.insert_news_article(draft, now_ms);
        }
    }

    fn refresh_float_estimates(&mut self, now_ms: i64) {
        let mut skus: Vec<String> = self.bots.float_estimates.keys().cloned().collect();
        for brand in self
            .bots
            .bots
            .values()
            .flat_map(|bot| bot.focus_skus.clone())
        {
            if !skus.contains(&brand) {
                skus.push(brand);
            }
        }
        for market in self.tape.entries.iter().rev().take(30) {
            if !skus.contains(&market.sku) {
                skus.push(market.sku.clone());
            }
        }
        skus.sort();
        skus.dedup();
        for sku in skus.into_iter().take(MAX_FLOAT_ESTIMATES) {
            let estimate = self.sim_float_estimate(&sku);
            self.bots.float_estimates.insert(sku, estimate);
        }
        if self.bots.float_estimates.len() > MAX_FLOAT_ESTIMATES {
            let keys: Vec<String> = self.bots.float_estimates.keys().take(20).cloned().collect();
            for key in keys {
                self.bots.float_estimates.remove(&key);
            }
        }
        let _ = now_ms;
    }

    /// Regime/index/whale tick hook. Called once per tick after public state
    /// updates; deterministic and idempotent per tick index.
    #[allow(clippy::too_many_lines)]
    pub fn on_sim_regime_tick(&mut self, tick_end_ms: i64) {
        let tick_ms = self.rules.tick_ms.max(1);
        let tick_index = u64::try_from(tick_end_ms.div_euclid(tick_ms)).unwrap_or(0);
        if self.bots.regime.last_update_tick == Some(tick_index) {
            return;
        }
        let metrics = self.compute_regime_metrics(tick_end_ms);
        let targets = Self::regime_targets(&metrics);
        let previous = self.bots.regime.current.clone();
        let old_probs = self.bots.regime.probabilities_bps.clone();
        let mut probs = BTreeMap::new();
        let mut best = ("calm".to_string(), -1i64);
        for regime in REGIMES {
            let target = targets.get(regime).copied().unwrap_or(0);
            let old = old_probs.get(regime).copied().unwrap_or_else(|| {
                if previous.is_empty() {
                    target
                } else if previous == regime {
                    10_000
                } else {
                    0
                }
            });
            let value = if old_probs.is_empty() {
                target
            } else {
                old.saturating_add((target - old) / 4).clamp(0, 10_000)
            };
            probs.insert(regime.to_string(), value);
            if value > best.1 {
                best = (regime.to_string(), value);
            }
        }
        // Normalize to 10 000 bps exactly.
        let sum: i64 = probs.values().sum();
        if sum > 0 && sum != 10_000 {
            let diff = 10_000 - sum;
            if let Some(calm) = probs.get_mut(&best.0) {
                *calm = (*calm + diff).clamp(0, 10_000);
            }
        }
        let current = if previous.is_empty() {
            let label = self.market_regime_label().to_string();
            if probs.contains_key(&label) {
                label
            } else {
                best.0.clone()
            }
        } else if best.0 != previous && best.1 >= 4_000 {
            best.0.clone()
        } else {
            previous.clone()
        };
        let conviction = probs.get(&current).copied().unwrap_or(0);
        self.bots.regime.metrics = metrics.clone();
        self.bots.regime.target_probabilities_bps = targets;
        self.bots.regime.probabilities_bps = probs;
        self.bots.regime.current.clone_from(&current);
        self.bots.regime.conviction_bps = conviction;
        self.bots.regime.last_update_tick = Some(tick_index);
        let point = RegimePoint {
            at_ms: tick_end_ms,
            index_value_micros: metrics.index_value_micros,
            change_24h_bps: metrics.change_24h_bps,
            breadth_bps: metrics.breadth_bps,
            volume_gross_cents: metrics.volume_gross_cents,
            regime: current.clone(),
        };
        // Append at most one point per game hour to keep history bounded.
        let append = self
            .bots
            .index_history
            .last()
            .is_none_or(|last| tick_end_ms.saturating_sub(last.at_ms) >= 3_600_000);
        if append {
            self.bots.index_history.push(point);
            if self.bots.index_history.len() > MAX_REGIME_HISTORY {
                let overflow = self.bots.index_history.len() - MAX_REGIME_HISTORY;
                self.bots.index_history.drain(0..overflow);
            }
        }
        if !previous.is_empty() && previous != current {
            let change = RegimeChange {
                at_ms: tick_end_ms,
                from: previous.clone(),
                to: current.clone(),
                index_value_micros: metrics.index_value_micros,
                change_24h_bps: metrics.change_24h_bps,
                conviction_bps: conviction,
            };
            self.bots.regime.changes.push(change);
            if self.bots.regime.changes.len() > 100 {
                let overflow = self.bots.regime.changes.len() - 100;
                self.bots.regime.changes.drain(0..overflow);
            }
            self.bots.regime.last_change_ms = Some(tick_end_ms);
            self.bots.last_regime_news_ms = Some(tick_end_ms);
            self.emit_mib(MibSignal::AttentionSignal {
                sku: None,
                score_bps: 3_000,
                reason: format!("regime_shift_{current}"),
                related_id: Some(format!("regime:{tick_end_ms}")),
            });
            let draft = ArticleDraft {
                category: "market".to_string(),
                channel: "newsroom_headlines".to_string(),
                section: Some("market".to_string()),
                headline: format!("Market regime shifts from {previous} to {current}"),
                lead: format!(
                    "The V730 index moved {} bps over 24h with {} bps of breadth; the regime classifier now reads {current}.",
                    metrics.change_24h_bps, metrics.breadth_bps
                ),
                body: format!(
                    "Regime probabilities: {} . Spreads average {} bps and 24h tape volume is {} cents.",
                    REGIMES
                        .iter()
                        .map(|r| format!(
                            "{r} {} bps",
                            self.bots
                                .regime
                                .probabilities_bps
                                .get(*r)
                                .copied()
                                .unwrap_or(0)
                        ))
                        .collect::<Vec<_>>()
                        .join(", "),
                    metrics.avg_spread_bps,
                    metrics.volume_gross_cents
                ),
                author_desk: "desk_market".to_string(),
                related_skus: Vec::new(),
                ..ArticleDraft::default()
            };
            let _ = self.insert_news_article(draft, tick_end_ms);
            let active_profiles: Vec<String> = self
                .profiles
                .iter()
                .filter(|profile| !profile.retired)
                .map(|profile| profile.id.clone())
                .collect();
            let world_time_ms = self.world_time_ms;
            for profile_id in active_profiles {
                if let Some(profile) = self.profile_mut(&profile_id) {
                    profile.push_notification(
                        tick_end_ms,
                        world_time_ms,
                        "regime_change",
                        "Market regime changed",
                        &format!("Regime shifted from {previous} to {current}."),
                    );
                }
            }
        }
        self.detect_whales(tick_end_ms);
        self.refresh_float_estimates(tick_end_ms);
        let _ = TapeFilter::default();
    }
}
