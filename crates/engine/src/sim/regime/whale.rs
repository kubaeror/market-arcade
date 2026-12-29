#![allow(clippy::wildcard_imports)]

use super::*;

impl World {
    #[allow(clippy::too_many_lines)]
    pub(super) fn detect_whales(&mut self, now_ms: i64) {
        let day = now_ms.div_euclid(86_400_000);
        let cutoff = now_ms.saturating_sub(86_400_000);
        let big_threshold = self.rules.market.big_print_threshold_cents.max(1);
        let candidates = self.regime_whale_candidates(now_ms, cutoff, big_threshold);
        for (actor_id, sku, net_units, notional) in candidates {
            let float_units = self.supply_ledger.sku_supply(&sku).map_or(0, |supply| {
                supply.live_units().saturating_sub(supply.house_units)
            });
            let units = u64::try_from(net_units).unwrap_or(u64::MAX);
            let share_bps = mul_div_sat(
                i64::try_from(units).unwrap_or(i64::MAX),
                10_000,
                i64::try_from(float_units.max(1)).unwrap_or(1),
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

    pub(super) fn refresh_float_estimates(&mut self, now_ms: i64) {
        let selected: Vec<String> = {
            let mut skus: Vec<&str> = self
                .bots
                .float_estimates
                .keys()
                .map(String::as_str)
                .collect();
            skus.extend(
                self.bots
                    .bots
                    .values()
                    .flat_map(|bot| bot.focus_skus.iter().map(String::as_str)),
            );
            for market in self.tape.entries.iter().rev().take(30) {
                skus.push(market.sku.as_str());
            }
            skus.sort_unstable();
            skus.dedup();
            skus.into_iter()
                .take(MAX_FLOAT_ESTIMATES)
                .map(str::to_owned)
                .collect()
        };
        let views = self.supply_float_views_for_skus(&selected);
        let cutoff = self.world_time_ms.saturating_sub(86_400_000);
        let flows = self.regime_tape_sku_flows(self.world_time_ms, cutoff, &selected);
        for (sku, flow) in selected.into_iter().zip(flows) {
            let Some(supply) = views.get(&sku) else {
                continue;
            };
            let estimate = crate::sim::bots::FloatEstimate {
                sku: sku.clone(),
                estimated_float_units: supply.float_units,
                vault_stock_units: self.vault_stock_units(&sku),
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
                recent_buy_units: flow.0,
                recent_sell_units: flow.1,
                volume_24h_cents: flow.2,
                updated_at_ms: self.world_time_ms,
            };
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
}
