use std::collections::BTreeMap;

use super::super::state::{ConsensusSnapshot, GazetteAnalystDesk, SentimentPoll};
use super::consensus::{
    AnalystBulkContext, AnalystDeskAccumulator, analyst_thread_count, analyst_tradable_slices,
    partition_analyst_slices, prepare_analysts, sort_ranked, sort_ranked_reversed,
};
use crate::progression::time::day_index;
use crate::world::World;

impl World {
    /// Full consensus for one SKU including per-analyst estimates (computed
    /// on demand; persisted daily state stores compact aggregates only).
    #[must_use]
    pub fn analyst_consensus_for_sku(&self, sku: &str, now_ms: i64) -> Option<ConsensusSnapshot> {
        let day = day_index(now_ms);
        self.compute_analyst_consensus(sku, day, now_ms)
    }

    /// Compact consensus for one SKU (no per-analyst estimates).
    #[must_use]
    pub fn analyst_consensus_summary_for_sku(
        &self,
        sku: &str,
        now_ms: i64,
    ) -> Option<ConsensusSnapshot> {
        let day = day_index(now_ms);
        if let Some(stored) = self.leagues.analyst.consensus.get(sku)
            && stored.day == day
        {
            let mut snapshot = stored.clone();
            snapshot.estimates.clear();
            return Some(snapshot);
        }
        let analysts = self.active_analyst_personas();
        let prepared = prepare_analysts(&analysts);
        self.compute_analyst_consensus_prepared(sku, day, now_ms, &prepared, false)
    }

    /// Compact consensus rows for every tradable catalog SKU at `now_ms`.
    /// Used by list/screener/sentiment/gazette read models without materializing
    /// or cloning per-analyst estimates.
    #[must_use]
    pub fn analyst_consensus_summaries(&self, now_ms: i64) -> Vec<ConsensusSnapshot> {
        let day = day_index(now_ms);
        if self.leagues.analyst.consensus_day == day && !self.leagues.analyst.consensus.is_empty() {
            return self
                .leagues
                .analyst
                .consensus
                .values()
                .filter(|snapshot| self.is_sku_tradable(&snapshot.sku))
                .map(|snapshot| {
                    let mut compact = snapshot.clone();
                    compact.estimates.clear();
                    compact
                })
                .collect();
        }
        let analysts = self.active_analyst_personas();
        let prepared = prepare_analysts(&analysts);
        self.catalog
            .skus
            .keys()
            .filter(|sku| self.is_sku_tradable(sku))
            .filter_map(|sku| {
                self.compute_analyst_consensus_prepared(sku, day, now_ms, &prepared, false)
            })
            .collect()
    }

    /// Consensus for every tradable catalog SKU at `now_ms`, including
    /// per-analyst estimates (kept for engine/tests; server list endpoints use
    /// [`Self::analyst_consensus_summaries`]).
    #[must_use]
    pub fn analyst_consensus_list(&self, now_ms: i64) -> Vec<ConsensusSnapshot> {
        let day = day_index(now_ms);
        let analysts = self.active_analyst_personas();
        let prepared = prepare_analysts(&analysts);
        if self.leagues.analyst.consensus_day == day && !self.leagues.analyst.consensus.is_empty() {
            return self
                .leagues
                .analyst
                .consensus
                .keys()
                .filter(|sku| self.is_sku_tradable(sku))
                .filter_map(|sku| {
                    self.compute_analyst_consensus_prepared(sku, day, now_ms, &prepared, true)
                })
                .collect();
        }
        self.catalog
            .skus
            .keys()
            .filter(|sku| self.is_sku_tradable(sku))
            .filter_map(|sku| {
                self.compute_analyst_consensus_prepared(sku, day, now_ms, &prepared, true)
            })
            .collect()
    }

    /// Latest daily sentiment poll (stored or computed purely for the day).
    #[must_use]
    pub fn analyst_sentiment_poll(&self, now_ms: i64) -> SentimentPoll {
        let day = day_index(now_ms);
        if let Some(poll) = &self.leagues.analyst.sentiment
            && poll.day == day
        {
            return poll.clone();
        }
        let consensus: BTreeMap<String, ConsensusSnapshot> = self
            .analyst_consensus_summaries(now_ms)
            .into_iter()
            .map(|snapshot| (snapshot.sku.clone(), snapshot))
            .collect();
        self.compute_sentiment_poll(day, &consensus, now_ms)
    }

    /// Gazette Analyst Desk summary from real consensus values.
    #[must_use]
    #[allow(clippy::too_many_lines)]
    pub fn analyst_gazette_desk(&self, now_ms: i64) -> GazetteAnalystDesk {
        let day = day_index(now_ms);
        let stored_consensus_current =
            self.leagues.analyst.consensus_day == day && !self.leagues.analyst.consensus.is_empty();
        let acc = if stored_consensus_current {
            let mut acc = AnalystDeskAccumulator::default();
            let consensus = &self.leagues.analyst.consensus;
            acc.expected_changes.reserve(consensus.len());
            for snapshot in consensus.values() {
                let category = self
                    .is_sku_tradable(&snapshot.sku)
                    .then(|| self.catalog.sku(&snapshot.sku))
                    .flatten()
                    .map(|meta| meta.category.as_str());
                acc.push(snapshot.expected_change_bps, &snapshot.sku, category);
            }
            acc
        } else {
            let analysts = self.active_analyst_personas();
            let prepared = prepare_analysts(&analysts);
            if prepared.is_empty() {
                return GazetteAnalystDesk::default();
            }
            let (full_slices, total_tradable) = analyst_tradable_slices(self);
            if full_slices.is_empty() {
                return GazetteAnalystDesk::default();
            }
            let threads = analyst_thread_count(self, full_slices.len());
            let bulk = AnalystBulkContext::for_world(self);
            if threads <= 1 || full_slices.len() <= 1 {
                self.compute_analyst_desk_chunk(day, &prepared, &full_slices, &bulk)
            } else {
                let chunks = partition_analyst_slices(&full_slices, total_tradable, threads);
                let parts: Vec<AnalystDeskAccumulator> = std::thread::scope(|scope| {
                    let handles: Vec<_> = chunks
                        .iter()
                        .filter(|chunk| !chunk.is_empty())
                        .map(|chunk| {
                            scope.spawn(|| {
                                self.compute_analyst_desk_chunk(day, &prepared, chunk, &bulk)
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
                let mut merged = AnalystDeskAccumulator::default();
                for part in parts {
                    merged.merge(part);
                }
                merged
            }
        };
        if acc.expected_changes.is_empty() {
            return GazetteAnalystDesk::default();
        }
        let mut expected_changes = acc.expected_changes;
        let sample_size = expected_changes.len();
        expected_changes.sort_unstable();
        let median_change_bps = expected_changes.get(sample_size / 2).copied().unwrap_or(0);
        let mut ranked = acc.top;
        sort_ranked(&mut ranked);
        ranked.truncate(5);
        let bullish_symbols: Vec<String> = ranked
            .iter()
            .filter(|(change, _)| *change > 0)
            .map(|(_, sku)| sku.clone())
            .collect();
        let mut reversed = acc.bottom;
        sort_ranked_reversed(&mut reversed);
        reversed.truncate(5);
        let bearish_symbols: Vec<String> = reversed
            .iter()
            .filter(|(change, _)| *change < 0)
            .map(|(_, sku)| sku.clone())
            .collect();
        let poll = if let Some(poll) = &self.leagues.analyst.sentiment
            && poll.day == day
        {
            poll.clone()
        } else {
            self.compute_sentiment_poll_from_categories(day, &acc.by_category, now_ms)
        };
        GazetteAnalystDesk {
            sample_size,
            median_change_bps,
            bullish_symbols,
            bearish_symbols,
            summary: format!(
                "Across {} covered SKUs the median 7-day expected change is {} versus current reference. Bot sentiment: {} bullish, {} bearish, {} neutral ({} firms polled). No target is guaranteed; models carry noise and lag.",
                sample_size,
                super::super::news::format_pct_bps(median_change_bps),
                super::super::news::format_pct_bps(poll.bullish_bps),
                super::super::news::format_pct_bps(poll.bearish_bps),
                super::super::news::format_pct_bps(poll.neutral_bps),
                poll.sample_size
            ),
        }
    }
}
