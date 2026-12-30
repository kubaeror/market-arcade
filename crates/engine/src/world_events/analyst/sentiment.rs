use std::collections::BTreeMap;

use super::super::state::{ConsensusSnapshot, SentimentPoll};
use super::consensus::{fnv1a, signed_noise};
use crate::world::World;

impl World {
    pub(super) fn compute_sentiment_poll(
        &self,
        day: u64,
        consensus: &BTreeMap<String, ConsensusSnapshot>,
        now_ms: i64,
    ) -> SentimentPoll {
        // Aggregate per category once instead of scanning 36k SKU snapshots
        // for every active firm.
        let mut by_category: BTreeMap<String, (i64, i64)> = BTreeMap::new();
        for (sku, snapshot) in consensus {
            let Some(meta) = self.catalog.sku(sku) else {
                continue;
            };
            let entry = by_category.entry(meta.category.clone()).or_insert((0, 0));
            entry.0 = entry.0.saturating_add(snapshot.expected_change_bps);
            entry.1 += 1;
        }
        self.compute_sentiment_poll_from_categories(day, &by_category, now_ms)
    }

    pub(super) fn compute_sentiment_poll_from_categories(
        &self,
        day: u64,
        by_category: &BTreeMap<String, (i64, i64)>,
        now_ms: i64,
    ) -> SentimentPoll {
        let mut firms: Vec<(&str, &[String])> = Vec::new();
        if self.bots.bots.is_empty() && self.bots.former_agents.is_empty() && !self.bots.initialized
        {
            let mut content_firms: Vec<&super::super::content::FirmProfile> = self
                .leagues
                .content
                .firms
                .iter()
                .filter(|firm| !self.leagues.bankrupt_firms.contains(&firm.id))
                .collect();
            content_firms.sort_by(|a, b| a.id.cmp(&b.id));
            firms.extend(
                content_firms
                    .into_iter()
                    .map(|firm| (firm.id.as_str(), firm.home_categories.as_slice())),
            );
        } else {
            firms.extend(
                self.bots
                    .bots
                    .values()
                    .filter(|bot| {
                        bot.agent_status().is_active()
                            && !self.leagues.bankrupt_firms.contains(&bot.id)
                    })
                    .map(|bot| (bot.id.as_str(), bot.home_categories.as_slice())),
            );
        }
        if firms.is_empty() {
            return SentimentPoll {
                day,
                bullish_bps: 3_333,
                bearish_bps: 3_333,
                neutral_bps: 3_334,
                sample_size: 0,
                updated_at_ms: now_ms,
            };
        }
        let mut bullish = 0u32;
        let mut bearish = 0u32;
        let all_categories =
            by_category
                .values()
                .fold((0i64, 0i64), |(sum, count), (part_sum, part_count)| {
                    (sum.saturating_add(*part_sum), count + *part_count)
                });
        for &(firm_id, home_categories) in &firms {
            let (sum, count) = if home_categories.is_empty() {
                all_categories
            } else {
                let mut sum = 0i64;
                let mut count = 0i64;
                let mut seen: Vec<&str> = Vec::with_capacity(home_categories.len());
                for category in home_categories {
                    if seen.contains(&category.as_str()) {
                        continue;
                    }
                    seen.push(category.as_str());
                    if let Some((part_sum, part_count)) = by_category.get(category.as_str()) {
                        sum = sum.saturating_add(*part_sum);
                        count += *part_count;
                    }
                }
                (sum, count)
            };
            let base = if count > 0 { sum / count } else { 0 };
            let noise = signed_noise(
                self.seed,
                "sentiment_poll",
                day.wrapping_mul(131)
                    .wrapping_add(fnv1a(firm_id.as_bytes())),
                70,
            );
            let view = base + noise;
            if view >= 40 {
                bullish += 1;
            } else if view <= -40 {
                bearish += 1;
            }
        }
        let total = u32::try_from(firms.len().max(1)).unwrap_or(u32::MAX);
        let to_bps = |part: u32| i64::from(part) * 10_000 / i64::from(total);
        let bullish_bps = to_bps(bullish);
        let bearish_bps = to_bps(bearish);
        let neutral_bps = (10_000 - bullish_bps - bearish_bps).max(0);
        SentimentPoll {
            day,
            bullish_bps,
            bearish_bps,
            neutral_bps,
            sample_size: u32::try_from(firms.len()).unwrap_or(u32::MAX),
            updated_at_ms: now_ms,
        }
    }
}
