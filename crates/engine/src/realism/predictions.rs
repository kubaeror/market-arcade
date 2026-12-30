use std::collections::BTreeSet;

use crate::world::World;

use super::types::{
    MAX_PREDICTION_PARTICIPATION_RECORDS, PredictionDepthView, PredictionParticipationRecord,
    PredictionParticipationView,
};

impl World {
    /// Records prediction market participation and information scoring for one
    /// trade (called from `execute_prediction_trade` only when enabled).
    #[allow(clippy::too_many_lines)]
    pub(crate) fn record_prediction_participation(
        &mut self,
        actor_id: &str,
        market_id: &str,
        volume_cents: i64,
        edge_bps: Option<i64>,
        now_ms: i64,
    ) {
        if !self.realism_enabled() || !self.rules.simulation.realism.prediction_depth_enabled {
            return;
        }
        let Some((firm_id, archetype)) = self
            .bot_firm_for_actor(actor_id)
            .map(|bot| (bot.id.clone(), bot.archetype.clone()))
        else {
            return;
        };
        let _ = firm_id;
        let cfg = self.rules.simulation.realism.clone();
        let cap = usize::try_from(cfg.max_prediction_participation_records)
            .unwrap_or(MAX_PREDICTION_PARTICIPATION_RECORDS)
            .min(MAX_PREDICTION_PARTICIPATION_RECORDS);
        let index = self
            .realism
            .prediction_depth
            .records
            .iter()
            .position(|record| record.market_id == market_id && record.archetype == archetype);
        let index = if let Some(index) = index {
            index
        } else {
            while self.realism.prediction_depth.records.len() >= cap {
                self.realism.prediction_depth.records.remove(0);
            }
            self.realism
                .prediction_depth
                .records
                .push(PredictionParticipationRecord {
                    market_id: market_id.to_string(),
                    archetype: archetype.clone(),
                    ..PredictionParticipationRecord::default()
                });
            self.realism.prediction_depth.records.len() - 1
        };
        let bonus_cap =
            i64::try_from(cfg.prediction_information_bonus_cap_bps.min(10_000)).unwrap_or(500);
        let record = &mut self.realism.prediction_depth.records[index];
        record.trades = record.trades.saturating_add(1);
        record.volume_cents = record.volume_cents.saturating_add(volume_cents.max(0));
        record.last_trade_ms = now_ms;
        let abs_edge = edge_bps.unwrap_or(0).unsigned_abs().min(10_000);
        record.sum_abs_edge_bps = record.sum_abs_edge_bps.saturating_add(abs_edge);
        if record.actor_ids.len() < 32 && !record.actor_ids.iter().any(|id| id == actor_id) {
            record.actor_ids.push(actor_id.to_string());
            record.actor_ids.sort();
        }
        record.unique_actors = u32::try_from(record.actor_ids.len()).unwrap_or(u32::MAX);
        let avg_edge = record
            .sum_abs_edge_bps
            .checked_div(record.trades.max(1))
            .unwrap_or(0);
        let diversity_bonus =
            bonus_cap.saturating_mul(i64::from(record.unique_actors.saturating_sub(1)).min(3));
        record.information_score_bps = i64::try_from(avg_edge)
            .unwrap_or(10_000)
            .saturating_add(diversity_bonus)
            .clamp(0, 10_000);
        self.realism.prediction_depth.total_trades =
            self.realism.prediction_depth.total_trades.saturating_add(1);
        self.realism.prediction_depth.total_volume_cents = self
            .realism
            .prediction_depth
            .total_volume_cents
            .saturating_add(volume_cents.max(0));
    }

    /// Public prediction depth view.
    #[must_use]
    pub fn prediction_depth_view(&self) -> PredictionDepthView {
        if !self.realism_enabled() || !self.rules.simulation.realism.prediction_depth_enabled {
            return PredictionDepthView::default();
        }
        let mut archetypes = BTreeSet::new();
        let records = self
            .realism
            .prediction_depth
            .records
            .iter()
            .map(|record| {
                archetypes.insert(record.archetype.clone());
                PredictionParticipationView {
                    market_id: record.market_id.clone(),
                    archetype: record.archetype.clone(),
                    trades: record.trades,
                    volume_cents: record.volume_cents,
                    unique_actors: record.unique_actors,
                    information_score_bps: record.information_score_bps.clamp(0, 10_000),
                    last_trade_ms: record.last_trade_ms,
                }
            })
            .collect();
        PredictionDepthView {
            enabled: true,
            records,
            tracked_archetypes: archetypes.len(),
            total_trades: self.realism.prediction_depth.total_trades,
            total_volume_cents: self.realism.prediction_depth.total_volume_cents,
        }
    }
}
