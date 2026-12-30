//! Bounded heterogeneous public signal diffusion (T53).
//!
//! Public events, news articles, analyst updates, wires and rumors publish
//! structured signals into a bounded board. Signals carry a reveal tick;
//! recipients are selected deterministically from active agents, and each
//! agent receives its own delayed, attention-weighted and privately noisy
//! interpretation. Deliveries are written through the existing T43 bounded
//! per-agent signal queue (`AgentModelState`), so there is no global
//! agent-times-news scan and no future/secret outcome leakage before reveal.

use std::collections::BTreeSet;

use domain::rng::splitmix64;

use super::state::{
    MAX_SIGNAL_ATTENTION_PER_AGENT, MAX_SIGNAL_DELIVERIES, MAX_SIGNAL_RECIPIENTS_HARD,
    MAX_SIGNAL_RECORDS, MAX_SIGNAL_SOURCE_LEN, NewsArticle, SignalBoardOverview, SignalDelivery,
    SignalRecord, SignalStream, SignalView, WireEntry, WorldEvent,
};
use crate::sim::bots::{AgentSignalKind, AgentSignalMemory};
use crate::util::{FastHashMap, FastHashSet};
use crate::world::World;

const MAX_EVENT_SIGNAL_TARGETS: usize = 8;
const MAX_NEWS_SIGNAL_SKUS: usize = 4;
/// Deterministic subscriber shard count used for bounded recipient routing.
pub const SIGNAL_SUBSCRIBER_BUCKETS: usize = 64;
/// Demand component divisor when projecting event demand into bps shocks.
pub const EVENT_SHOCK_DEMAND_DIVISOR: i64 = 10;
/// Separate derived-pricing attenuation divisor for public event shocks.
pub const EVENT_SHOCK_DERIVED_SCALE_DIVISOR: i64 = 10;
/// Hard bound on the derived-pricing event shock hook in bps.
pub const EVENT_SHOCK_DERIVED_CAP_BPS: i64 = 500;
/// Minimum credibility scaling factor in bps (60% of the interpreted delta).
pub const SIGNAL_CREDIBILITY_FLOOR_BPS: i64 = 6_000;
/// Maximum credibility scaling factor in bps (100% of the interpreted delta).
pub const SIGNAL_CREDIBILITY_CEILING_BPS: i64 = 10_000;

/// Deterministic neutral-tone newsroom article signal delta. Both positive
/// and negative outcomes are reachable from distinct hash slices.
#[must_use]
pub fn neutral_news_signal_delta_bps(seed: u64, article_id: &str) -> i64 {
    let hash = splitmix64(seed ^ fnv1a(b"article_signal") ^ fnv1a(article_id.as_bytes()));
    match hash % 6_000 {
        0..=1_999 => 80,
        2_000..=2_099 => -80,
        _ => 0,
    }
}

/// Scales a summed public event shock into derived-pricing bps: small nonzero
/// totals preserve their sign at ±1 bps, larger totals are attenuated by the
/// documented derived scale divisor and clamped by the derived shock cap.
#[must_use]
pub fn scale_event_shock_bps(total: i64) -> i64 {
    let scaled = total / EVENT_SHOCK_DERIVED_SCALE_DIVISOR;
    let scaled = if total != 0 && scaled == 0 {
        total.signum()
    } else {
        scaled
    };
    scaled.clamp(-EVENT_SHOCK_DERIVED_CAP_BPS, EVENT_SHOCK_DERIVED_CAP_BPS)
}

fn delivery_priority_less(a: &SignalDelivery, b: &SignalDelivery) -> std::cmp::Ordering {
    a.deliver_tick
        .cmp(&b.deliver_tick)
        .then_with(|| b.attention_bps.cmp(&a.attention_bps))
        .then_with(|| b.delta_bps.abs().cmp(&a.delta_bps.abs()))
        .then_with(|| a.signal_id.cmp(&b.signal_id))
        .then_with(|| a.firm_id.cmp(&b.firm_id))
}

fn fnv1a(bytes: &[u8]) -> u64 {
    let mut hash = 0xCBF2_9CE4_8422_2325u64;
    for byte in bytes {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01B3);
    }
    hash
}

fn truncate_chars(value: &str, max: usize) -> String {
    value.trim().chars().take(max).collect()
}

fn signed_hash_range(hash: u64, bound: i64) -> i64 {
    if bound <= 0 {
        return 0;
    }
    let span = u64::try_from(bound.saturating_mul(2).saturating_add(1)).unwrap_or(u64::MAX);
    i64::try_from(hash % span).unwrap_or(0) - bound
}

fn stream_kind(stream: SignalStream) -> AgentSignalKind {
    match stream {
        SignalStream::Analyst => AgentSignalKind::Analyst,
        SignalStream::Rumor => AgentSignalKind::Private,
        SignalStream::Event | SignalStream::News | SignalStream::Wire => AgentSignalKind::News,
    }
}

fn archetype_attention_bps(archetype: &str) -> i64 {
    match archetype {
        "analyst" => 11_000,
        "whale" => 10_000,
        "flipper" => 9_500,
        "sniper" => 9_000,
        "market_maker" => 8_500,
        "unboxer_alchemist" => 7_500,
        "casual_cohort" => 5_500,
        _ => 8_000,
    }
}

impl World {
    fn diffusion_tick_for_ms(&self, now_ms: i64) -> u64 {
        let tick_ms = self.rules.tick_ms.max(1);
        u64::try_from(now_ms.div_euclid(tick_ms).max(0)).unwrap_or(0)
    }

    /// Publishes one bounded signal at the current world time.
    #[allow(clippy::too_many_arguments)]
    pub fn publish_world_signal(
        &mut self,
        stream: SignalStream,
        source_id: &str,
        sku: Option<&str>,
        category: Option<&str>,
        delta_bps: i64,
        attention_bps: i64,
        credibility_bps: i64,
        reveal_at_ms: i64,
        ttl_ticks: u32,
    ) -> Option<u64> {
        let now_ms = self.world_time_ms;
        self.publish_world_signal_at(
            now_ms,
            stream,
            source_id,
            sku,
            category,
            delta_bps,
            attention_bps,
            credibility_bps,
            reveal_at_ms,
            ttl_ticks,
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn publish_world_signal_at(
        &mut self,
        now_ms: i64,
        stream: SignalStream,
        source_id: &str,
        sku: Option<&str>,
        category: Option<&str>,
        delta_bps: i64,
        attention_bps: i64,
        credibility_bps: i64,
        reveal_at_ms: i64,
        ttl_ticks: u32,
    ) -> Option<u64> {
        let config = &self.rules.simulation.news_diffusion;
        if !config.enabled {
            return None;
        }
        let delta = delta_bps.clamp(-2_000, 2_000);
        if delta == 0 {
            return None;
        }
        let source_id = truncate_chars(source_id, MAX_SIGNAL_SOURCE_LEN);
        if source_id.is_empty() {
            return None;
        }
        let sku = sku
            .map(|value| truncate_chars(value, 64))
            .filter(|value| !value.is_empty());
        let category = category
            .map(|value| truncate_chars(value, 64))
            .filter(|value| !value.is_empty());
        let published_tick = self.diffusion_tick_for_ms(now_ms);
        let reveal_tick = self.diffusion_tick_for_ms(reveal_at_ms);
        let max_per_tick = usize::try_from(config.max_signals_per_tick)
            .unwrap_or(500)
            .max(1);
        let published_this_tick = self
            .world_events
            .signals
            .signals
            .iter()
            .filter(|signal| signal.published_tick == published_tick)
            .count();
        if published_this_tick >= max_per_tick {
            self.world_events.signals.dropped_count =
                self.world_events.signals.dropped_count.saturating_add(1);
            return None;
        }
        let ttl = if ttl_ticks == 0 {
            config.signal_ttl_ticks.max(1)
        } else {
            ttl_ticks.max(1)
        };
        let expires_tick = reveal_tick
            .max(published_tick)
            .saturating_add(u64::from(ttl));
        let attention = attention_bps.clamp(0, 10_000).max(1);
        let credibility = credibility_bps.clamp(0, 10_000);
        let id = self.world_events.signals.next_signal_id.max(1);
        self.world_events.signals.next_signal_id = id.saturating_add(1);
        self.world_events.signals.signals.push(SignalRecord {
            id,
            stream,
            source_id,
            sku,
            category,
            delta_bps: delta,
            attention_bps: attention,
            credibility_bps: credibility,
            published_tick,
            reveal_tick,
            expires_tick,
            fanout_done: false,
        });
        while self.world_events.signals.signals.len() > MAX_SIGNAL_RECORDS {
            let remove_index = self
                .world_events
                .signals
                .signals
                .iter()
                .position(|signal| signal.fanout_done)
                .unwrap_or(0);
            self.world_events.signals.signals.remove(remove_index);
            self.world_events.signals.dropped_count =
                self.world_events.signals.dropped_count.saturating_add(1);
        }
        Some(id)
    }

    /// Publishes one event reveal signal for an applied event's real targets.
    pub(crate) fn publish_event_signal(&mut self, event: &WorldEvent) {
        let delta = event
            .effects
            .reference_shock_bps
            .saturating_add(event.effects.demand_bps / EVENT_SHOCK_DEMAND_DIVISOR)
            .clamp(-2_000, 2_000);
        if delta == 0 {
            return;
        }
        let attention = event.effects.attention_bps.max(1_000);
        let category = event.categories.first().map(String::as_str);
        let mut published = BTreeSet::new();
        for sku in event.targets.iter().take(MAX_EVENT_SIGNAL_TARGETS) {
            if !published.insert(sku.clone()) {
                continue;
            }
            let sku_category = self
                .catalog
                .sku(sku)
                .map(|meta| meta.category.clone())
                .or_else(|| category.map(str::to_string));
            let _ = self.publish_world_signal_at(
                self.world_time_ms,
                SignalStream::Event,
                &event.id,
                Some(sku.as_str()),
                sku_category.as_deref(),
                delta,
                attention,
                8_500,
                event.start_at_ms,
                0,
            );
        }
    }

    /// Publishes a bounded news signal for a non-event, non-rumor article.
    pub(crate) fn publish_article_signal(&mut self, article: &NewsArticle) {
        if article.rumor_id.is_some()
            || article.event_id.is_some()
            || article.is_rumor
            || article.section.as_deref() == Some("rivalry_watch")
        {
            return;
        }
        if article.related_skus.is_empty() {
            return;
        }
        let delta = match article.tone.as_str() {
            "bull" | "euphoria" => 220,
            "fear" | "crash" => -220,
            "recovery" => 120,
            _ => neutral_news_signal_delta_bps(self.seed, &article.id),
        };
        if delta == 0 {
            return;
        }
        let credibility = article.credibility_bps.unwrap_or(5_000).clamp(0, 10_000);
        let mut seen = BTreeSet::new();
        for sku in article.related_skus.iter().take(MAX_NEWS_SIGNAL_SKUS) {
            if !seen.insert(sku.clone()) {
                continue;
            }
            let category = self.catalog.sku(sku).map(|meta| meta.category.clone());
            let _ = self.publish_world_signal_at(
                self.world_time_ms,
                SignalStream::News,
                &article.id,
                Some(sku.as_str()),
                category.as_deref(),
                delta,
                1_800,
                credibility,
                article.world_time_ms,
                0,
            );
        }
    }

    /// Publishes a small bounded wire signal for related SKUs.
    pub(crate) fn publish_wire_signal(&mut self, entry: &WireEntry, now_ms: i64) {
        if entry.event_id.is_some() || entry.related_skus.is_empty() {
            return;
        }
        let delta = match entry.channel.as_str() {
            "unboxing_wire" => -60,
            "liquidation_wire" => -80,
            "armory_wire" => -40,
            "market_wire" => 60,
            _ => 0,
        };
        if delta == 0 {
            return;
        }
        let mut seen = BTreeSet::new();
        for sku in entry.related_skus.iter().take(MAX_NEWS_SIGNAL_SKUS) {
            if !seen.insert(sku.clone()) {
                continue;
            }
            let category = self.catalog.sku(sku).map(|meta| meta.category.clone());
            let _ = self.publish_world_signal_at(
                now_ms,
                SignalStream::Wire,
                &format!("wire_{}", entry.id),
                Some(sku.as_str()),
                category.as_deref(),
                delta,
                1_400,
                5_000,
                now_ms,
                0,
            );
        }
    }

    /// Publishes a rumor signal with signed credibility-scaled magnitude.
    pub(crate) fn publish_rumor_signal(
        &mut self,
        rumor_id: &str,
        sku: Option<&str>,
        category: Option<&str>,
        credibility_bps: i64,
        direction_sign: i64,
        now_ms: i64,
    ) {
        let magnitude = (credibility_bps.clamp(0, 10_000) / 12).clamp(40, 600);
        let delta = if direction_sign < 0 {
            -magnitude
        } else {
            magnitude
        };
        let _ = self.publish_world_signal_at(
            now_ms,
            SignalStream::Rumor,
            rumor_id,
            sku,
            category,
            delta,
            3_500,
            credibility_bps,
            now_ms,
            0,
        );
    }

    /// Advances deterministic bounded signal fan-out and delivery to the
    /// current tick. Idempotent per tick index; never delivers future signals
    /// before their reveal tick and never exceeds configured caps.
    #[allow(clippy::too_many_lines)]
    pub fn signal_diffusion_tick(&mut self, now_ms: i64) {
        let config = self.rules.simulation.news_diffusion.clone();
        let tick = self.diffusion_tick_for_ms(now_ms);
        if self.world_events.signals.last_tick == Some(tick) {
            return;
        }
        self.world_events.signals.last_tick = Some(tick);
        self.world_events.signals.last_tick_route_visits = 0;
        self.world_events.signals.last_tick_deliveries_created = 0;
        self.world_events.signals.last_tick_deliveries_delivered = 0;
        if !config.enabled {
            return;
        }
        let min_delay = u64::from(config.min_delay_ticks);
        let max_delay = u64::from(config.max_delay_ticks.max(config.min_delay_ticks));
        let delay_span = max_delay.saturating_sub(min_delay).saturating_add(1).max(1);
        let noise_cap = i64::try_from(config.noise_bps)
            .unwrap_or(1_500)
            .clamp(0, 2_000);
        let max_recipients =
            usize::from(config.max_recipients_per_signal).clamp(1, MAX_SIGNAL_RECIPIENTS_HARD);
        let max_per_agent = usize::from(config.max_signals_per_agent_per_tick).max(1);
        let max_attention_queue =
            usize::from(config.attention_budget_per_agent).clamp(1, MAX_SIGNAL_ATTENTION_PER_AGENT);
        let max_deliveries_per_tick = usize::try_from(config.max_deliveries_per_tick)
            .unwrap_or(2_000)
            .max(1);
        let pending_cap = usize::try_from(config.max_pending_signals)
            .unwrap_or(4_000)
            .clamp(1, MAX_SIGNAL_DELIVERIES);

        // Expire stale deliveries deterministically.
        let mut expired = 0u64;
        self.world_events.signals.deliveries.retain(|delivery| {
            if delivery.expires_tick < tick {
                expired = expired.saturating_add(1);
                false
            } else {
                true
            }
        });
        self.world_events.signals.dropped_count = self
            .world_events
            .signals
            .dropped_count
            .saturating_add(expired);

        let pending: Vec<SignalRecord> = self
            .world_events
            .signals
            .signals
            .iter()
            .filter(|signal| !signal.fanout_done && signal.reveal_tick <= tick)
            .cloned()
            .collect();
        // Build the bounded subscriber shard index only when a signal is
        // actually ready for fan-out. Bots are iterated in ascending firm-id
        // order, so each bucket is already sorted without a per-bucket sort.
        let (subscriber_buckets, active_recipient_count) = if pending.is_empty() {
            (Vec::new(), 0usize)
        } else {
            let mut subscriber_buckets: Vec<Vec<(&str, &str)>> =
                vec![Vec::new(); SIGNAL_SUBSCRIBER_BUCKETS];
            let mut active_recipient_count = 0usize;
            for bot in self.bots.bots.values() {
                if !bot.is_active() || self.leagues.bankrupt_firms.contains(&bot.id) {
                    continue;
                }
                let bucket = usize::try_from(
                    fnv1a(bot.id.as_bytes())
                        % u64::try_from(SIGNAL_SUBSCRIBER_BUCKETS).unwrap_or(1),
                )
                .unwrap_or(0)
                    % SIGNAL_SUBSCRIBER_BUCKETS;
                subscriber_buckets[bucket].push((bot.id.as_str(), bot.archetype.as_str()));
                active_recipient_count = active_recipient_count.saturating_add(1);
            }
            (subscriber_buckets, active_recipient_count)
        };
        let bots_ready = active_recipient_count > 0 || self.bots.initialized;
        let mut new_deliveries: Vec<SignalDelivery> = Vec::new();
        let mut fanout_ids: FastHashSet<u64> = FastHashSet::default();
        let mut route_visits = 0u64;
        let mut dropped = 0u64;
        let mut fanout_work = 0usize;
        let pending_keys: FastHashSet<(u64, &str)> = if pending.is_empty() {
            FastHashSet::default()
        } else {
            let pending_signal_ids: FastHashSet<u64> =
                pending.iter().map(|signal| signal.id).collect();
            self.world_events
                .signals
                .deliveries
                .iter()
                .filter(|delivery| pending_signal_ids.contains(&delivery.signal_id))
                .map(|delivery| (delivery.signal_id, delivery.firm_id.as_str()))
                .collect()
        };
        let mut new_pairs: FastHashMap<u64, FastHashSet<String>> = FastHashMap::default();
        let visit_budget = max_recipients
            .saturating_mul(4)
            .saturating_add(SIGNAL_SUBSCRIBER_BUCKETS);
        for signal in pending {
            if signal.expires_tick < tick {
                fanout_ids.insert(signal.id);
                dropped = dropped.saturating_add(1);
                continue;
            }
            if !bots_ready {
                // Wait for agent initialization; TTL/caps still bound this.
                continue;
            }
            let Some(sku) = signal.sku.clone() else {
                fanout_ids.insert(signal.id);
                continue;
            };
            if signal.delta_bps == 0 || active_recipient_count == 0 {
                fanout_ids.insert(signal.id);
                continue;
            }
            if fanout_work >= max_deliveries_per_tick {
                // Dedicated delivery budget exhausted; leave remaining
                // revealed signals pending for the next tick.
                break;
            }
            let start_bucket = usize::try_from(
                splitmix64(self.seed ^ fnv1a(b"signal_recipient_bucket") ^ splitmix64(signal.id))
                    % u64::try_from(SIGNAL_SUBSCRIBER_BUCKETS).unwrap_or(1),
            )
            .unwrap_or(0)
                % SIGNAL_SUBSCRIBER_BUCKETS;
            let mut chosen: Vec<(&str, &str)> =
                Vec::with_capacity(max_recipients.min(active_recipient_count));
            let mut local_visits = 0usize;
            'buckets: for offset in 0..SIGNAL_SUBSCRIBER_BUCKETS {
                let bucket =
                    &subscriber_buckets[(start_bucket + offset) % SIGNAL_SUBSCRIBER_BUCKETS];
                for &(firm_id, archetype) in bucket {
                    if chosen.len() >= max_recipients || local_visits >= visit_budget {
                        break 'buckets;
                    }
                    local_visits = local_visits.saturating_add(1);
                    chosen.push((firm_id, archetype));
                }
                if chosen.len() >= max_recipients || local_visits >= visit_budget {
                    break;
                }
            }
            route_visits =
                route_visits.saturating_add(u64::try_from(local_visits).unwrap_or(u64::MAX));
            fanout_ids.insert(signal.id);
            let total_chosen = chosen.len();
            let mut processed = 0usize;
            for (firm_id, archetype) in chosen {
                if fanout_work >= max_deliveries_per_tick {
                    break;
                }
                processed = processed.saturating_add(1);
                fanout_work = fanout_work.saturating_add(1);
                if pending_keys.contains(&(signal.id, firm_id))
                    || new_pairs
                        .get(&signal.id)
                        .is_some_and(|pairs| pairs.contains(firm_id))
                {
                    continue;
                }
                let route_hash = splitmix64(
                    self.seed
                        ^ fnv1a(b"signal_route")
                        ^ splitmix64(signal.id)
                        ^ fnv1a(firm_id.as_bytes())
                        ^ fnv1a(signal.stream.as_str().as_bytes()),
                );
                let delay = min_delay.saturating_add(splitmix64(route_hash) % delay_span);
                let base_tick = signal.reveal_tick.max(signal.published_tick);
                let deliver_tick = base_tick.saturating_add(delay);
                if deliver_tick > signal.expires_tick {
                    dropped = dropped.saturating_add(1);
                    continue;
                }
                let attention_component = crate::valuation::mul_div_sat(
                    signal.attention_bps.clamp(1_000, 10_000),
                    archetype_attention_bps(archetype),
                    10_000,
                )
                .clamp(1_000, 12_000);
                let scaled =
                    crate::valuation::mul_div_sat(signal.delta_bps, attention_component, 10_000)
                        .clamp(-2_000, 2_000);
                let scaled = if scaled == 0 {
                    signal.delta_bps.signum()
                } else {
                    scaled
                };
                let noise_bound = noise_cap.min((scaled.abs() / 2).max(1));
                let noise =
                    signed_hash_range(splitmix64(route_hash ^ 0x517C_C1B7_2722_0A95), noise_bound);
                let mut delta = scaled.saturating_add(noise).clamp(-2_000, 2_000);
                if delta.signum() != signal.delta_bps.signum() {
                    delta = signal.delta_bps.signum() * (scaled.abs() / 2).max(1);
                }
                // Credibility scales confidence between 60% and 100% but
                // integer rounding must never zero or flip a public signal.
                let credibility = signal.credibility_bps.clamp(0, 10_000);
                let credibility_factor = SIGNAL_CREDIBILITY_FLOOR_BPS
                    + (SIGNAL_CREDIBILITY_CEILING_BPS - SIGNAL_CREDIBILITY_FLOOR_BPS) * credibility
                        / 10_000;
                let scaled_credibility =
                    crate::valuation::mul_div_sat(delta, credibility_factor, 10_000)
                        .clamp(-2_000, 2_000);
                let delta = if scaled_credibility == 0 && delta != 0 {
                    delta.signum()
                } else {
                    scaled_credibility
                };
                if delta == 0 {
                    dropped = dropped.saturating_add(1);
                    continue;
                }
                new_pairs
                    .entry(signal.id)
                    .or_default()
                    .insert(firm_id.to_string());
                new_deliveries.push(SignalDelivery {
                    signal_id: signal.id,
                    stream: signal.stream,
                    firm_id: firm_id.to_string(),
                    sku: sku.clone(),
                    delta_bps: delta,
                    attention_bps: signal.attention_bps,
                    deliver_tick,
                    expires_tick: signal.expires_tick,
                });
            }
            if processed < total_chosen {
                dropped =
                    dropped.saturating_add(u64::try_from(total_chosen - processed).unwrap_or(0));
            }
        }
        drop(subscriber_buckets);
        drop(pending_keys);
        drop(new_pairs);
        if !fanout_ids.is_empty() {
            for signal in &mut self.world_events.signals.signals {
                if fanout_ids.contains(&signal.id) {
                    signal.fanout_done = true;
                }
            }
        }
        let existing_counts: FastHashMap<&str, usize> = {
            let mut counts: FastHashMap<&str, usize> = FastHashMap::default();
            for delivery in &self.world_events.signals.deliveries {
                *counts.entry(delivery.firm_id.as_str()).or_insert(0) += 1;
            }
            counts
        };
        let mut accepted = Vec::new();
        if !new_deliveries.is_empty() {
            // Per-recipient attention queue bound before insertion: prefer higher
            // attention, then stronger signal, then earlier delivery.
            new_deliveries.sort_unstable_by(|a, b| {
                b.attention_bps
                    .cmp(&a.attention_bps)
                    .then_with(|| b.delta_bps.abs().cmp(&a.delta_bps.abs()))
                    .then_with(|| a.deliver_tick.cmp(&b.deliver_tick))
                    .then_with(|| a.signal_id.cmp(&b.signal_id))
                    .then_with(|| a.firm_id.cmp(&b.firm_id))
            });
            accepted = Vec::with_capacity(new_deliveries.len());
            let mut added_counts: FastHashMap<String, usize> = FastHashMap::default();
            for delivery in new_deliveries {
                let existing = existing_counts
                    .get(delivery.firm_id.as_str())
                    .copied()
                    .unwrap_or(0);
                let added = added_counts
                    .get(delivery.firm_id.as_str())
                    .copied()
                    .unwrap_or(0);
                if existing.saturating_add(added) >= max_attention_queue {
                    dropped = dropped.saturating_add(1);
                    continue;
                }
                *added_counts.entry(delivery.firm_id.clone()).or_insert(0) += 1;
                accepted.push(delivery);
            }
        }
        drop(existing_counts);
        let created_now = u64::try_from(accepted.len()).unwrap_or(0);
        if !accepted.is_empty() || self.world_events.signals.deliveries.len() > pending_cap {
            self.world_events.signals.deliveries.extend(accepted);
            // Pending-delivery cap retains the earliest-due, highest-attention
            // prefix and prunes the newest/lowest-priority tail.
            self.world_events
                .signals
                .deliveries
                .sort_by(delivery_priority_less);
            if self.world_events.signals.deliveries.len() > pending_cap {
                let overflow = self.world_events.signals.deliveries.len() - pending_cap;
                self.world_events.signals.deliveries.truncate(pending_cap);
                dropped = dropped.saturating_add(u64::try_from(overflow).unwrap_or(0));
            }
        }
        self.world_events.signals.dropped_count = self
            .world_events
            .signals
            .dropped_count
            .saturating_add(dropped);

        // Collect due deliveries in priority order, then deliver within the
        // dedicated per-tick delivery cap and per-agent caps.
        let mut due: Vec<(usize, SignalDelivery)> = self
            .world_events
            .signals
            .deliveries
            .iter()
            .enumerate()
            .filter(|(_, delivery)| delivery.deliver_tick <= tick)
            .map(|(index, delivery)| (index, delivery.clone()))
            .collect();
        due.sort_unstable_by(|(_, a), (_, b)| delivery_priority_less(a, b));
        let mut per_agent: FastHashMap<String, usize> = FastHashMap::default();
        let mut delivered_this_tick = 0usize;
        let mut remove_indices: FastHashSet<usize> = FastHashSet::default();
        let mut delivered_now = 0u64;
        let mut dropped_now = 0u64;
        let mut pending_tick_deliveries: Vec<SignalDelivery> = Vec::new();
        for (index, delivery) in due {
            remove_indices.insert(index);
            if delivery.expires_tick < tick || delivered_this_tick >= max_deliveries_per_tick {
                dropped_now = dropped_now.saturating_add(1);
                continue;
            }
            let count = per_agent.get(&delivery.firm_id).copied().unwrap_or(0);
            if count >= max_per_agent {
                dropped_now = dropped_now.saturating_add(1);
                continue;
            }
            per_agent.insert(delivery.firm_id.clone(), count + 1);
            pending_tick_deliveries.push(delivery);
            delivered_this_tick += 1;
        }
        let agent_models = self.rules.simulation.agent_models.clone();
        for delivery in pending_tick_deliveries {
            if self.deliver_signal_to_agent(&delivery, tick, &agent_models) {
                delivered_now = delivered_now.saturating_add(1);
            } else {
                dropped_now = dropped_now.saturating_add(1);
            }
        }
        let board = &mut self.world_events.signals;
        if !remove_indices.is_empty() {
            let mut index = 0usize;
            board.deliveries.retain(|_| {
                let keep = !remove_indices.contains(&index);
                index += 1;
                keep
            });
        }
        board.delivered_count = board.delivered_count.saturating_add(delivered_now);
        board.dropped_count = board.dropped_count.saturating_add(dropped_now);
        board.last_tick_route_visits = route_visits;
        board.last_tick_deliveries_created = created_now;
        board.last_tick_deliveries_delivered = delivered_now;
    }

    fn deliver_signal_to_agent(
        &mut self,
        delivery: &SignalDelivery,
        current_tick: u64,
        config: &domain::content::config::SimulationAgentModelsConfig,
    ) -> bool {
        if !config.enabled {
            return false;
        }
        if delivery.deliver_tick > current_tick || delivery.sku.trim().is_empty() {
            return false;
        }
        let Some(bot) = self.bots.bots.get_mut(&delivery.firm_id) else {
            return false;
        };
        if !bot.is_active() {
            return false;
        }
        bot.model_state.push_signal(
            &delivery.sku,
            delivery.delta_bps,
            stream_kind(delivery.stream),
            delivery.deliver_tick,
            config,
        );
        bot.model_state.enforce_caps(config, current_tick);
        true
    }

    /// Returns the public bounded diffusion overview at current world time.
    #[must_use]
    pub fn signal_board_overview(&self) -> SignalBoardOverview {
        let tick = self.diffusion_tick_for_ms(self.world_time_ms);
        let board = &self.world_events.signals;
        let revealed: Vec<&SignalRecord> = board
            .signals
            .iter()
            .filter(|signal| signal.reveal_tick <= tick && signal.published_tick <= tick)
            .collect();
        let mut recent: Vec<SignalView> = revealed
            .iter()
            .rev()
            .take(16)
            .map(|signal| SignalView {
                id: signal.id,
                stream: signal.stream,
                source_id: signal.source_id.clone(),
                sku: signal.sku.clone(),
                category: signal.category.clone(),
                delta_bps: signal.delta_bps,
                attention_bps: signal.attention_bps,
                credibility_bps: signal.credibility_bps,
                published_tick: signal.published_tick,
                reveal_tick: signal.reveal_tick,
                expires_tick: signal.expires_tick,
            })
            .collect();
        recent.sort_by_key(|signal| std::cmp::Reverse(signal.id));
        let revealed_signals_count = revealed.len();
        SignalBoardOverview {
            retained_signals: board.signals.len(),
            revealed_signals_count,
            pending_deliveries: board.deliveries.len(),
            delivered_count: board.delivered_count,
            dropped_count: board.dropped_count,
            last_tick: board.last_tick,
            last_tick_route_visits: board.last_tick_route_visits,
            last_tick_deliveries_created: board.last_tick_deliveries_created,
            last_tick_deliveries_delivered: board.last_tick_deliveries_delivered,
            recent_signals: recent,
        }
    }

    /// Public revealed signal records newest-first (never unrevealed signals).
    #[must_use]
    pub fn revealed_signals(&self, limit: usize) -> Vec<SignalRecord> {
        let tick = self.diffusion_tick_for_ms(self.world_time_ms);
        self.world_events
            .signals
            .signals
            .iter()
            .filter(|signal| signal.reveal_tick <= tick && signal.published_tick <= tick)
            .rev()
            .take(limit.clamp(1, MAX_SIGNAL_RECORDS))
            .cloned()
            .collect()
    }

    /// Returns one agent's bounded delivered signal memory.
    #[must_use]
    pub fn agent_signal_memory(&self, firm_id: &str) -> Vec<AgentSignalMemory> {
        self.bots
            .bots
            .get(firm_id.trim())
            .map_or_else(Vec::new, |bot| bot.model_state.signal_memory.clone())
    }

    fn refresh_event_shock_cache(&self, cache: &mut crate::transient_cache::EventShockCache) {
        let now = self.world_time_ms;
        let epoch = (
            now,
            self.world_events.lineage(),
            self.world_events.generation(),
        );
        if cache.epoch == Some(epoch) {
            return;
        }
        cache.by_sku.clear();
        cache.epoch = Some(epoch);
        for event in &self.world_events.events {
            if !event.is_active(now) {
                continue;
            }
            let contribution = event
                .effects
                .reference_shock_bps
                .saturating_add(event.effects.demand_bps / EVENT_SHOCK_DEMAND_DIVISOR);
            if contribution == 0 {
                continue;
            }
            for (index, target) in event.targets.iter().enumerate() {
                if event.targets[..index].iter().any(|seen| seen == target) {
                    continue;
                }
                let entry = cache.by_sku.entry(target.clone()).or_insert(0);
                *entry = entry.saturating_add(contribution);
            }
        }
        for value in cache.by_sku.values_mut() {
            *value = scale_event_shock_bps(*value);
        }
    }

    /// Public event/news shock hook in bps for derived market pricing (T40/T53).
    /// Reads only active, already-started events; unrevealed future events never
    /// contribute.
    #[must_use]
    pub fn event_shock_bps_for_sku(&self, sku: &str) -> i64 {
        let mut cache = self
            .transient_caches
            .event_shock
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        self.refresh_event_shock_cache(&mut cache);
        cache.by_sku.get(sku).copied().unwrap_or(0)
    }

    /// Snapshot of the current active-event shock map for lock-free bulk reads
    /// (analyst consensus passes). Values match `event_shock_bps_for_sku`.
    pub(crate) fn event_shock_bps_map(&self) -> FastHashMap<String, i64> {
        let mut cache = self
            .transient_caches
            .event_shock
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        self.refresh_event_shock_cache(&mut cache);
        cache.by_sku.clone()
    }
}
