//! Bounded heterogeneous public signal diffusion (T53).
//!
//! Public events, news articles, analyst updates, wires and rumors publish
//! structured signals into a bounded board. Signals carry a reveal tick;
//! recipients are selected deterministically from active agents, and each
//! agent receives its own delayed, attention-weighted and privately noisy
//! interpretation. Deliveries are written through the existing T43 bounded
//! per-agent signal queue (`AgentModelState`), so there is no global
//! agent-times-news scan and no future/secret outcome leakage before reveal.

use std::collections::{BTreeMap, BTreeSet};

use domain::rng::splitmix64;

use super::state::{
    MAX_SIGNAL_ATTENTION_PER_AGENT, MAX_SIGNAL_DELIVERIES, MAX_SIGNAL_RECIPIENTS_HARD,
    MAX_SIGNAL_RECORDS, MAX_SIGNAL_SOURCE_LEN, NewsArticle, SignalBoardOverview, SignalDelivery,
    SignalRecord, SignalStream, SignalView, WireEntry, WorldEvent,
};
use crate::sim::bots::{AgentSignalKind, AgentSignalMemory};
use crate::world::World;

const MAX_EVENT_SIGNAL_TARGETS: usize = 8;
const MAX_NEWS_SIGNAL_SKUS: usize = 4;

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
            .saturating_add(event.effects.demand_bps / 10)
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
        if article.rumor_id.is_some() || article.event_id.is_some() || article.is_rumor {
            return;
        }
        if article.related_skus.is_empty() {
            return;
        }
        let delta = match article.tone.as_str() {
            "bull" | "euphoria" => 220,
            "fear" | "crash" => -220,
            "recovery" => 120,
            _ => {
                let hash =
                    splitmix64(self.seed ^ fnv1a(b"article_signal") ^ fnv1a(article.id.as_bytes()));
                if hash.is_multiple_of(3) {
                    80
                } else if hash.is_multiple_of(3_000) {
                    -80
                } else {
                    0
                }
            }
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
        let max_per_tick = usize::try_from(config.max_signals_per_tick)
            .unwrap_or(500)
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

        // Active recipient snapshot (sorted by firm id).
        let recipients: Vec<(String, String)> = self
            .bots
            .bots
            .values()
            .filter(|bot| bot.is_active() && !self.leagues.bankrupt_firms.contains(&bot.id))
            .map(|bot| (bot.id.clone(), bot.archetype.clone()))
            .collect();
        let bots_ready = !recipients.is_empty() || self.bots.initialized;

        // Fan out signals whose reveal tick has arrived.
        let pending: Vec<SignalRecord> = self
            .world_events
            .signals
            .signals
            .iter()
            .filter(|signal| !signal.fanout_done && signal.reveal_tick <= tick)
            .cloned()
            .collect();
        let mut new_deliveries: Vec<SignalDelivery> = Vec::new();
        let mut fanout_ids: BTreeSet<u64> = BTreeSet::new();
        let mut dropped = 0u64;
        for signal in pending {
            if !bots_ready {
                // Wait for agent initialization; TTL/caps still bound this.
                if signal.expires_tick < tick {
                    fanout_ids.insert(signal.id);
                    dropped = dropped.saturating_add(1);
                }
                continue;
            }
            fanout_ids.insert(signal.id);
            let Some(sku) = signal.sku.clone() else {
                // Category-only signals do not have a concrete SKU target;
                // keep them recorded but do not inject zero-target model noise.
                continue;
            };
            if signal.delta_bps == 0 || recipients.is_empty() {
                continue;
            }
            let mut chosen: Vec<(String, String)> = recipients.clone();
            if chosen.len() > max_recipients {
                chosen.sort_by_key(|(firm_id, _)| {
                    (
                        splitmix64(
                            self.seed
                                ^ fnv1a(b"signal_recipient")
                                ^ splitmix64(signal.id)
                                ^ fnv1a(firm_id.as_bytes()),
                        ),
                        firm_id.clone(),
                    )
                });
                chosen.truncate(max_recipients);
            }
            for (firm_id, archetype) in chosen {
                if self
                    .world_events
                    .signals
                    .deliveries
                    .iter()
                    .any(|existing| existing.signal_id == signal.id && existing.firm_id == firm_id)
                    || new_deliveries.iter().any(|existing| {
                        existing.signal_id == signal.id && existing.firm_id == firm_id
                    })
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
                    archetype_attention_bps(&archetype),
                    10_000,
                )
                .clamp(1_000, 12_000);
                let scaled =
                    crate::valuation::mul_div_sat(signal.delta_bps, attention_component, 10_000)
                        .clamp(-2_000, 2_000);
                if scaled == 0 {
                    dropped = dropped.saturating_add(1);
                    continue;
                }
                let noise_bound = noise_cap.min((scaled.abs() / 2).max(1));
                let noise =
                    signed_hash_range(splitmix64(route_hash ^ 0x517C_C1B7_2722_0A95), noise_bound);
                let mut delta = scaled.saturating_add(noise).clamp(-2_000, 2_000);
                if delta.signum() != signal.delta_bps.signum() {
                    delta = signal.delta_bps.signum() * (scaled.abs() / 2).max(1);
                }
                // Credibility scales confidence but never zeroes a public signal.
                let credibility = signal.credibility_bps.clamp(0, 10_000);
                let delta =
                    crate::valuation::mul_div_sat(delta, 6_000 + credibility * 4 / 10, 10_000)
                        .clamp(-2_000, 2_000);
                if delta == 0 {
                    dropped = dropped.saturating_add(1);
                    continue;
                }
                new_deliveries.push(SignalDelivery {
                    signal_id: signal.id,
                    stream: signal.stream,
                    firm_id,
                    sku: sku.clone(),
                    delta_bps: delta,
                    attention_bps: signal.attention_bps,
                    deliver_tick,
                    expires_tick: signal.expires_tick,
                });
            }
        }
        for signal in &mut self.world_events.signals.signals {
            if fanout_ids.contains(&signal.id) {
                signal.fanout_done = true;
            }
        }
        // Per-recipient attention queue bound before insertion.
        new_deliveries.sort_by(|a, b| {
            b.attention_bps
                .cmp(&a.attention_bps)
                .then_with(|| b.delta_bps.abs().cmp(&a.delta_bps.abs()))
                .then_with(|| a.deliver_tick.cmp(&b.deliver_tick))
                .then_with(|| a.signal_id.cmp(&b.signal_id))
                .then_with(|| a.firm_id.cmp(&b.firm_id))
        });
        let mut per_recipient_counts: BTreeMap<String, usize> = BTreeMap::new();
        for delivery in &self.world_events.signals.deliveries {
            *per_recipient_counts
                .entry(delivery.firm_id.clone())
                .or_insert(0) += 1;
        }
        let mut accepted = Vec::with_capacity(new_deliveries.len());
        for delivery in new_deliveries {
            let count = per_recipient_counts
                .get(&delivery.firm_id)
                .copied()
                .unwrap_or(0);
            if count >= max_attention_queue {
                dropped = dropped.saturating_add(1);
                continue;
            }
            *per_recipient_counts
                .entry(delivery.firm_id.clone())
                .or_insert(0) += 1;
            accepted.push(delivery);
        }
        self.world_events.signals.deliveries.extend(accepted);
        // Canonical pending-delivery cap (keep earliest/highest-priority set).
        if self.world_events.signals.deliveries.len() > pending_cap {
            self.world_events.signals.deliveries.sort_by(|a, b| {
                a.deliver_tick
                    .cmp(&b.deliver_tick)
                    .then_with(|| b.attention_bps.cmp(&a.attention_bps))
                    .then_with(|| a.signal_id.cmp(&b.signal_id))
                    .then_with(|| a.firm_id.cmp(&b.firm_id))
            });
            let overflow = self.world_events.signals.deliveries.len() - pending_cap;
            self.world_events.signals.deliveries.drain(0..overflow);
            dropped = dropped.saturating_add(u64::try_from(overflow).unwrap_or(0));
        }
        self.world_events.signals.dropped_count = self
            .world_events
            .signals
            .dropped_count
            .saturating_add(dropped);

        // Collect due deliveries in deterministic order, then deliver.
        let mut due: Vec<(usize, SignalDelivery)> = self
            .world_events
            .signals
            .deliveries
            .iter()
            .enumerate()
            .filter(|(_, delivery)| delivery.deliver_tick <= tick)
            .map(|(index, delivery)| (index, delivery.clone()))
            .collect();
        due.sort_by(|(_, a), (_, b)| {
            a.deliver_tick
                .cmp(&b.deliver_tick)
                .then_with(|| b.attention_bps.cmp(&a.attention_bps))
                .then_with(|| a.signal_id.cmp(&b.signal_id))
                .then_with(|| a.firm_id.cmp(&b.firm_id))
        });
        let mut per_agent: BTreeMap<String, usize> = BTreeMap::new();
        let mut delivered_this_tick = 0usize;
        let mut remove_indices: BTreeSet<usize> = BTreeSet::new();
        let mut delivered_now = 0u64;
        let mut dropped_now = 0u64;
        let mut pending_tick_deliveries: Vec<SignalDelivery> = Vec::new();
        for (index, delivery) in due {
            remove_indices.insert(index);
            if delivery.expires_tick < tick || delivered_this_tick >= max_per_tick {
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
        for delivery in pending_tick_deliveries {
            if self.deliver_signal_to_agent(&delivery, tick) {
                delivered_now = delivered_now.saturating_add(1);
            } else {
                dropped_now = dropped_now.saturating_add(1);
            }
        }
        let board = &mut self.world_events.signals;
        for index in remove_indices.into_iter().rev() {
            if index < board.deliveries.len() {
                board.deliveries.remove(index);
            }
        }
        board.delivered_count = board.delivered_count.saturating_add(delivered_now);
        board.dropped_count = board.dropped_count.saturating_add(dropped_now);
    }

    fn deliver_signal_to_agent(&mut self, delivery: &SignalDelivery, current_tick: u64) -> bool {
        if !self.rules.simulation.agent_models.enabled {
            return false;
        }
        if delivery.deliver_tick > current_tick || delivery.sku.trim().is_empty() {
            return false;
        }
        let config = self.rules.simulation.agent_models.clone();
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
            &config,
        );
        bot.model_state.enforce_caps(&config, current_tick);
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

    /// Public event/news shock hook in bps for derived market pricing (T40/T53).
    /// Reads only active, already-started events; unrevealed future events never
    /// contribute.
    #[must_use]
    pub fn event_shock_bps_for_sku(&self, sku: &str) -> i64 {
        let now = self.world_time_ms;
        let mut total = 0i64;
        for event in &self.world_events.events {
            if !event.is_active(now) {
                continue;
            }
            if event.targets.iter().any(|target| target == sku) {
                total = total.saturating_add(
                    event
                        .effects
                        .reference_shock_bps
                        .saturating_add(event.effects.demand_bps / 10),
                );
            }
        }
        (total / 10).clamp(-500, 500)
    }
}
