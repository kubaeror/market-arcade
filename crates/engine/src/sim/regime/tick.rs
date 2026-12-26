#![allow(clippy::wildcard_imports)]

use super::*;

impl World {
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
                    "Regime probabilities: {} . Spreads average {} bps and 24h tape volume is {}.",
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
                    domain::format_usd_cents(metrics.volume_gross_cents)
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
