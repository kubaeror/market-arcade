use std::collections::BTreeMap;

use super::super::state::{AnalystState, SignalStream};
use super::consensus::{
    AnalystBulkContext, AnalystConsensusBatch, analyst_thread_count, analyst_tradable_slices,
    partition_analyst_slices, prepare_analysts,
};
use crate::progression::time::day_index;
use crate::world::World;

impl World {
    /// Day boundary analyst computation: refreshes consensus for every catalog
    /// SKU, emits bounded consensus attention signals and updates sentiment.
    #[allow(clippy::too_many_lines)]
    pub fn on_analyst_day_boundary(&mut self, now_ms: i64) {
        let day = day_index(now_ms);
        if self.leagues.analyst.consensus_day == day
            && self
                .leagues
                .analyst
                .sentiment
                .as_ref()
                .is_some_and(|poll| poll.day == day)
        {
            return;
        }
        // Compact daily snapshots omit per-analyst estimates from persisted
        // world state (36k SKUs * 50 analysts would be ~1.8M strings). Public
        // reads hydrate estimates on demand for a single SKU, while lists and
        // screener reads use these compact aggregates.
        let analysts = self.active_analyst_personas();
        let prepared = prepare_analysts(&analysts);
        let (full_slices, total_tradable) = analyst_tradable_slices(self);
        let threads = analyst_thread_count(self, full_slices.len());
        let mut consensus = BTreeMap::new();
        let mut all_movers: Vec<(i64, String)> = Vec::new();
        let mut by_category: BTreeMap<String, (i64, i64)> = BTreeMap::new();
        let bulk = AnalystBulkContext::for_world(self);
        if threads <= 1 || full_slices.len() <= 1 {
            let (entries, movers, categories) =
                self.compute_analyst_consensus_chunk(day, now_ms, &prepared, &full_slices, &bulk);
            consensus.extend(entries);
            all_movers = movers;
            by_category = categories;
        } else {
            let chunks = partition_analyst_slices(&full_slices, total_tradable, threads);
            let batches: Vec<AnalystConsensusBatch> = std::thread::scope(|scope| {
                let handles: Vec<_> = chunks
                    .iter()
                    .filter(|chunk| !chunk.is_empty())
                    .map(|chunk| {
                        scope.spawn(|| {
                            self.compute_analyst_consensus_chunk(
                                day, now_ms, &prepared, chunk, &bulk,
                            )
                        })
                    })
                    .collect();
                handles
                    .into_iter()
                    .map(|handle| {
                        handle
                            .join()
                            .unwrap_or_else(|payload| std::panic::resume_unwind(payload))
                    })
                    .collect()
            });
            for (entries, movers, categories) in batches {
                consensus.extend(entries);
                all_movers.extend(movers);
                for (category, (sum, count)) in categories {
                    let entry = by_category.entry(category).or_insert((0, 0));
                    entry.0 = entry.0.saturating_add(sum);
                    entry.1 += count;
                }
            }
            all_movers.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
            all_movers.truncate(5);
        }
        let mut signals = Vec::new();
        for (_, sku) in all_movers.into_iter().take(5) {
            if let Some(snapshot) = consensus.get(&sku) {
                signals.push((
                    sku,
                    snapshot.expected_change_bps,
                    snapshot.confidence_bps,
                    self.catalog
                        .sku(&snapshot.sku)
                        .map(|meta| meta.category.clone()),
                ));
            }
        }
        let sentiment = self.compute_sentiment_poll_from_categories(day, &by_category, now_ms);
        self.leagues.analyst = AnalystState {
            consensus_day: day,
            consensus: consensus.into(),
            sentiment: Some(sentiment),
        };
        for (sku, expected_bps, confidence_bps, category) in signals {
            self.emit_mib(crate::mib::MibSignal::AttentionSignal {
                sku: Some(sku.clone()),
                score_bps: expected_bps.clamp(-5_000, 5_000),
                reason: "analyst_consensus".to_string(),
                related_id: Some(format!("day:{day}")),
            });
            if expected_bps != 0 {
                let _ = self.publish_world_signal_at(
                    now_ms,
                    SignalStream::Analyst,
                    &format!("analyst_day_{day}"),
                    Some(sku.as_str()),
                    category.as_deref(),
                    expected_bps.clamp(-2_000, 2_000),
                    6_000,
                    confidence_bps,
                    now_ms,
                    0,
                );
            }
        }
    }

    /// Tick hook keeps analyst state aligned with the current day lazily.
    pub fn analyst_tick(&mut self, now_ms: i64) {
        let day = day_index(now_ms);
        if self.leagues.analyst.consensus_day != day {
            self.on_analyst_day_boundary(now_ms);
        }
    }
}
