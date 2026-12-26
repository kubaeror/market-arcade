//! Bounded, deterministic multi-venue agent action scheduler (Task T30).
//!
//! Replaces the legacy single global venue slot and per-tick full 1k-agent
//! orchestration loop with a bounded fair scheduler:
//! - active agents are bucketed by archetype in deterministic id order;
//! - a persistent per-archetype turn cursor advances by the bounded selection
//!   each tick, guaranteeing fairness within `fairness_window_ticks` while
//!   never looping more than `agent_actions_per_tick` agents per tick;
//! - every archetype executes its legacy primary strategy on its deterministic
//!   cadence (preserving existing behavior/tests) and additional real venue
//!   actions (Exchange/OTC/Quiet/Wanted/Lots/Predictions/Circle/Vault/Armory
//!   and the profile-gated Games hook) on cooldown-scoped turns;
//! - bounded opportunity queues are rebuilt once per tick from the T34 book
//!   index, owner index, venue maps and deterministic samples instead of
//!   scanning full order books/catalogs/inventories per action.
//!
//! Scheduler state is compact and deterministic: per-archetype cursors and
//! cumulative bounded metrics are persisted with serde defaults (omitted while
//! empty so legacy snapshots remain byte-identical); per-tick runtime stats and
//! last-turn timestamps are transient. The `SimulationSchedulerConfig` caps are
//! honored directly and exported so T48 can add deadline/catch-up handling on
//! top without changing the scheduler contract.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use super::{BotFirm, archetype_cadence, fnv1a_local};
use crate::market::OrderSide;
use crate::valuation::mul_div_sat;
use crate::wanted::{WantedAd, WantedStatus};
use crate::world::World;

/// Maximum bounded opportunity entries retained per queue.
const OPPORTUNITY_LIMIT: usize = 64;
/// Maximum bounded book-index SKUs inspected while building gap queues.
const BOOK_GAP_SKU_LIMIT: usize = 48;
/// Maximum distinct successful actors retained per venue in metrics.
const MAX_SUCCESS_ACTORS_PER_VENUE: usize = 64;

/// One scheduler venue/action family. Ordered canonically for metrics/tests.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BotVenue {
    /// Primary Market strategy actions (orders, trades, market liquidity).
    Market,
    /// VAULT730 retail checkout / buyback actions.
    Vault,
    /// Exchange offer create/counter/accept actions.
    Exchange,
    /// OTC negotiated block trades.
    Otc,
    /// Quiet Desk indications, deal creation, counter/accept lifecycle.
    Quiet,
    /// Wanted Board create/fulfill/cancel actions (expiry owned by venue tick).
    Wanted,
    /// Bundle/Auction/Liquidation lot create/buy/consign/bid actions.
    Lots,
    /// Prediction market participation across multiple archetypes.
    Predictions,
    /// Collector Circle certification.
    Circle,
    /// Profile-gated Games Arcade case/battle/upgrader hooks.
    Games,
    /// Unboxer containers, trade-ups, sticker craft and output listing.
    Craft,
    /// Armory Pass purchase and redemption.
    Armory,
}

impl BotVenue {
    /// All venue families in canonical deterministic order.
    pub const ALL: [Self; 12] = [
        Self::Market,
        Self::Vault,
        Self::Exchange,
        Self::Otc,
        Self::Quiet,
        Self::Wanted,
        Self::Lots,
        Self::Predictions,
        Self::Circle,
        Self::Games,
        Self::Craft,
        Self::Armory,
    ];

    /// Stable `snake_case` key used by metrics and reports.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Market => "market",
            Self::Vault => "vault",
            Self::Exchange => "exchange",
            Self::Otc => "otc",
            Self::Quiet => "quiet",
            Self::Wanted => "wanted",
            Self::Lots => "lots",
            Self::Predictions => "predictions",
            Self::Circle => "circle",
            Self::Games => "games",
            Self::Craft => "craft",
            Self::Armory => "armory",
        }
    }
}

/// Per venue/archetype activity counters.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct BotActivityCounters {
    /// Actions that produced a real engine mutation.
    #[serde(default)]
    pub successful: u64,
    /// Actions attempted but rejected/failed by the engine.
    #[serde(default)]
    pub failed: u64,
    /// Actions skipped due to eligibility, cooldown, inventory or opportunity gaps.
    #[serde(default)]
    pub skipped: u64,
    /// Fair-turn slots where no venue/opportunity could be served (starvation).
    #[serde(default)]
    pub starved: u64,
}

impl BotActivityCounters {
    #[must_use]
    pub const fn is_empty(self) -> bool {
        self.successful == 0 && self.failed == 0 && self.skipped == 0 && self.starved == 0
    }

    fn add(&mut self, other: Self) {
        self.successful = self.successful.saturating_add(other.successful);
        self.failed = self.failed.saturating_add(other.failed);
        self.skipped = self.skipped.saturating_add(other.skipped);
        self.starved = self.starved.saturating_add(other.starved);
    }

    fn record(&mut self, outcome: BotActionOutcome) {
        match outcome {
            BotActionOutcome::Success => {
                self.successful = self.successful.saturating_add(1);
            }
            BotActionOutcome::Failed => {
                self.failed = self.failed.saturating_add(1);
            }
            BotActionOutcome::Skipped => {
                self.skipped = self.skipped.saturating_add(1);
            }
            BotActionOutcome::Starved => {
                self.starved = self.starved.saturating_add(1);
            }
        }
    }
}

/// Bounded cumulative scheduler activity metrics keyed by venue/archetype.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct BotActivityMetrics {
    /// Venue key → archetype key → counters (fixed bounded key space).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub by_venue_archetype: BTreeMap<String, BTreeMap<String, BotActivityCounters>>,
    /// Bounded sample of distinct successful actor ids per venue.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub success_actors_by_venue: BTreeMap<String, Vec<String>>,
}

impl BotActivityMetrics {
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.by_venue_archetype.is_empty() && self.success_actors_by_venue.is_empty()
    }

    /// Counters for one venue/archetype pair.
    #[must_use]
    pub fn counters(&self, venue: BotVenue, archetype: &str) -> BotActivityCounters {
        self.by_venue_archetype
            .get(venue.as_str())
            .and_then(|by_arch| by_arch.get(archetype))
            .copied()
            .unwrap_or_default()
    }

    /// Summed counters across all archetypes for one venue.
    #[must_use]
    pub fn venue_totals(&self, venue: BotVenue) -> BotActivityCounters {
        let mut total = BotActivityCounters::default();
        if let Some(by_arch) = self.by_venue_archetype.get(venue.as_str()) {
            for counters in by_arch.values() {
                total.add(*counters);
            }
        }
        total
    }

    /// Summed counters across all venues for one archetype.
    #[must_use]
    pub fn archetype_totals(&self, archetype: &str) -> BotActivityCounters {
        let mut total = BotActivityCounters::default();
        for by_arch in self.by_venue_archetype.values() {
            if let Some(counters) = by_arch.get(archetype) {
                total.add(*counters);
            }
        }
        total
    }

    /// Deterministic bounded list of distinct actors with successes on `venue`.
    #[must_use]
    pub fn venue_success_actors(&self, venue: BotVenue) -> &[String] {
        self.success_actors_by_venue
            .get(venue.as_str())
            .map_or(&[], Vec::as_slice)
    }

    fn record(
        &mut self,
        venue: BotVenue,
        archetype: &str,
        outcome: BotActionOutcome,
        actor_id: &str,
    ) {
        let counters = self
            .by_venue_archetype
            .entry(venue.as_str().to_string())
            .or_default()
            .entry(archetype.to_string())
            .or_default();
        counters.record(outcome);
        if outcome == BotActionOutcome::Success {
            let actors = self
                .success_actors_by_venue
                .entry(venue.as_str().to_string())
                .or_default();
            if actors.len() < MAX_SUCCESS_ACTORS_PER_VENUE
                && !actors.iter().any(|existing| existing == actor_id)
            {
                actors.push(actor_id.to_string());
                actors.sort();
            }
        }
    }
}

/// Internal action outcome used for counters.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum BotActionOutcome {
    Success,
    Failed,
    Skipped,
    Starved,
}

/// Transient per-tick scheduler runtime stats (never serialized).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct BotSchedulerTickStats {
    /// Total fair-turn action slots processed this tick (bounded).
    pub total_actions: u32,
    /// Agent firm id → action slots processed this tick.
    pub agent_actions: BTreeMap<String, u32>,
    /// Archetype → action slots processed this tick.
    pub archetype_actions: BTreeMap<String, u32>,
    /// Venue key → action slots processed this tick.
    pub venue_actions: BTreeMap<String, u32>,
    /// Bounded book-index SKUs inspected while building opportunity queues.
    pub order_book_skus_visited: u32,
    /// Fairness window budget copied from `SimulationSchedulerConfig` (T48).
    pub fairness_window_ticks: u64,
    /// Per-agent action cap copied from `SimulationSchedulerConfig`.
    pub max_actions_per_agent_per_tick: u32,
    /// Deadline hook budget copied from `SimulationSchedulerConfig` (T48).
    pub tick_deadline_ms: u64,
}

/// Transient scheduler runtime state (cursors/metrics are persisted separately).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct BotSchedulerRuntime {
    /// Last processed tick stats.
    pub last_tick: Option<u64>,
    /// Last tick stats.
    pub stats: BotSchedulerTickStats,
    /// Last tick during which each agent received a fair turn.
    pub last_turn_tick: BTreeMap<String, u64>,
    /// Selected agents in the last tick.
    pub last_selected: BTreeSet<String>,
}

/// Compact persisted scheduler state stored in `BotsState`.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct BotSchedulerState {
    /// Persistent fair per-archetype turn cursors.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub cursors: BTreeMap<String, u64>,
    /// Bounded cumulative activity metrics.
    #[serde(default, skip_serializing_if = "BotActivityMetrics::is_empty")]
    pub metrics: BotActivityMetrics,
    /// Transient per-tick stats/turn tracking (never serialized).
    #[serde(skip, default)]
    pub runtime: BotSchedulerRuntime,
}

impl PartialEq for BotSchedulerState {
    fn eq(&self, other: &Self) -> bool {
        self.cursors == other.cursors && self.metrics == other.metrics
    }
}

impl Eq for BotSchedulerState {}

impl BotSchedulerState {
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.cursors.is_empty() && self.metrics.is_empty()
    }
}

/// Bounded per-tick opportunity queues built once and shared by all actions.
#[derive(Debug, Clone, Default)]
pub(crate) struct BotOpportunityQueues {
    pub(crate) hot_skus: Vec<String>,
    pub(crate) gap_skus: Vec<String>,
    pub(crate) exchange_offer_ids: Vec<String>,
    pub(crate) quiet_indication_ids: Vec<String>,
    pub(crate) quiet_open_deal_ids: Vec<String>,
    pub(crate) wanted_open_ads: Vec<WantedAd>,
    pub(crate) live_lot_ids: Vec<String>,
    pub(crate) prediction_market_ids: Vec<String>,
    pub(crate) peer_actors: Vec<String>,
}

impl World {
    /// Cumulative scheduler activity metrics (bounded per venue/archetype).
    #[must_use]
    pub fn bot_scheduler_metrics(&self) -> &BotActivityMetrics {
        &self.bots.scheduler.metrics
    }

    /// Last processed tick scheduler stats (transient test/future T50 hook).
    #[must_use]
    pub fn bot_scheduler_last_tick_stats(&self) -> &BotSchedulerTickStats {
        &self.bots.scheduler.runtime.stats
    }

    /// Last tick index when `firm_id` received a fair scheduler turn.
    #[must_use]
    pub fn bot_scheduler_last_turn_tick(&self, firm_id: &str) -> Option<u64> {
        self.bots
            .scheduler
            .runtime
            .last_turn_tick
            .get(firm_id)
            .copied()
    }

    /// Persistent per-archetype fair turn cursors (T48 extension hook).
    #[must_use]
    pub fn bot_scheduler_cursors(&self) -> &BTreeMap<String, u64> {
        &self.bots.scheduler.cursors
    }

    /// Builds bounded opportunity queues once per tick.
    #[allow(clippy::too_many_lines)]
    pub(crate) fn bot_opportunities(
        &self,
        buckets: &BTreeMap<String, Vec<(String, String)>>,
        _tick_index: u64,
    ) -> (BotOpportunityQueues, u32) {
        let mut queues = BotOpportunityQueues::default();
        let now = self.world_time_ms;
        queues.hot_skus = self.bot_hot_skus(24);
        // Spread/volume gap queue from the indexed T34 book (bounded prefix).
        let mut gaps: Vec<(i64, String)> = Vec::new();
        let mut visited = 0_u32;
        for sku in self.market.book_index.indexed_skus() {
            if usize::try_from(visited).unwrap_or(usize::MAX) >= BOOK_GAP_SKU_LIMIT {
                break;
            }
            visited = visited.saturating_add(1);
            if sku.is_empty() || !self.is_sku_tradable(sku) {
                continue;
            }
            let Some((bid, _)) = self.market.book_index.best_level(sku, OrderSide::Buy) else {
                continue;
            };
            let Some((ask, _)) = self.market.book_index.best_level(sku, OrderSide::Sell) else {
                continue;
            };
            if bid <= 0 || ask <= bid {
                continue;
            }
            let mid = i64::midpoint(bid, ask);
            if mid <= 0 {
                continue;
            }
            let spread_bps = mul_div_sat(ask.saturating_sub(bid), 10_000, mid);
            if spread_bps >= 350 {
                gaps.push((spread_bps, sku.clone()));
            }
        }
        gaps.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
        gaps.truncate(8);
        queues.gap_skus = gaps.into_iter().map(|(_, sku)| sku).collect();

        for offer in self.exchange.offers.values().rev() {
            if queues.exchange_offer_ids.len() >= OPPORTUNITY_LIMIT {
                break;
            }
            if offer.status.is_open() && offer.expires_at_ms > now {
                queues.exchange_offer_ids.push(offer.id.clone());
            }
        }
        for indication in self.quiet.indications.values().rev() {
            if queues.quiet_indication_ids.len() >= OPPORTUNITY_LIMIT / 2 {
                break;
            }
            if indication.qty_remaining > 0 && indication.expires_at_ms > now {
                queues.quiet_indication_ids.push(indication.id.clone());
            }
        }
        for deal in self.quiet.deals.values().rev() {
            if queues.quiet_open_deal_ids.len() >= OPPORTUNITY_LIMIT / 2 {
                break;
            }
            if deal.status.is_open() && deal.expires_at_ms > now {
                queues.quiet_open_deal_ids.push(deal.id.clone());
            }
        }
        for ad in self.wanted.ads.values().rev() {
            if queues.wanted_open_ads.len() >= OPPORTUNITY_LIMIT {
                break;
            }
            if ad.status == WantedStatus::Open && ad.expires_at_ms > now {
                queues.wanted_open_ads.push(ad.clone());
            }
        }
        for lot in self.lots.lots.values().rev() {
            if queues.live_lot_ids.len() >= OPPORTUNITY_LIMIT {
                break;
            }
            if lot.status == crate::lots::LotStatus::Live && lot.end_at_ms > now {
                queues.live_lot_ids.push(lot.id.clone());
            }
        }
        for market in self.predictions.markets.values() {
            if queues.prediction_market_ids.len() >= OPPORTUNITY_LIMIT / 2 {
                break;
            }
            if market.status == crate::predictions::PredictionMarketStatus::Open
                && now < market.close_at_ms
            {
                queues.prediction_market_ids.push(market.id.clone());
            }
        }
        // Deterministic cross-archetype peer sample for Exchange counterparties.
        let archetypes: Vec<&String> = buckets.keys().collect();
        let mut offset = 0usize;
        while queues.peer_actors.len() < OPPORTUNITY_LIMIT && !archetypes.is_empty() {
            let mut added = false;
            for archetype in &archetypes {
                let Some(ids) = buckets.get(*archetype) else {
                    continue;
                };
                if let Some((_, actor)) = ids.get(offset) {
                    queues.peer_actors.push(actor.clone());
                    added = true;
                }
            }
            if !added {
                break;
            }
            offset = offset.saturating_add(1);
            if offset > OPPORTUNITY_LIMIT {
                break;
            }
        }
        (queues, visited)
    }

    fn primary_venue_for(archetype: &str) -> BotVenue {
        match archetype {
            "unboxer_alchemist" => BotVenue::Craft,
            "analyst" => BotVenue::Predictions,
            _ => BotVenue::Market,
        }
    }

    fn secondary_venue_plan(archetype: &str) -> &'static [BotVenue] {
        match archetype {
            "market_maker" => &[
                BotVenue::Vault,
                BotVenue::Exchange,
                BotVenue::Otc,
                BotVenue::Quiet,
                BotVenue::Lots,
                BotVenue::Predictions,
                BotVenue::Armory,
            ],
            "flipper" => &[
                BotVenue::Vault,
                BotVenue::Exchange,
                BotVenue::Quiet,
                BotVenue::Wanted,
                BotVenue::Lots,
                BotVenue::Predictions,
                BotVenue::Circle,
                BotVenue::Armory,
            ],
            "sniper" => &[
                BotVenue::Vault,
                BotVenue::Exchange,
                BotVenue::Wanted,
                BotVenue::Lots,
                BotVenue::Predictions,
                BotVenue::Circle,
                BotVenue::Armory,
            ],
            "collector_fund" | "whale" => &[
                BotVenue::Exchange,
                BotVenue::Otc,
                BotVenue::Quiet,
                BotVenue::Wanted,
                BotVenue::Lots,
                BotVenue::Predictions,
                BotVenue::Circle,
                BotVenue::Armory,
            ],
            "casual_cohort" => &[
                BotVenue::Vault,
                BotVenue::Wanted,
                BotVenue::Lots,
                BotVenue::Armory,
            ],
            // Unboxer/alchemist primary Craft owns containers/trade-ups/stickers;
            // Circle lets eligible uncertified pulls be certified instead of
            // being dumped into market escrow. Analyst primary Predictions owns
            // prediction participation; other arms have no secondary venues.
            "unboxer_alchemist" => &[BotVenue::Circle],
            _ => &[],
        }
    }

    fn venue_cadence(venue: BotVenue) -> u64 {
        match venue {
            BotVenue::Market => 6,
            BotVenue::Vault | BotVenue::Predictions => 24,
            BotVenue::Exchange
            | BotVenue::Otc
            | BotVenue::Quiet
            | BotVenue::Wanted
            | BotVenue::Circle
            | BotVenue::Games => 48,
            BotVenue::Lots => 36,
            BotVenue::Craft => 20,
            BotVenue::Armory => 72,
        }
    }

    fn venue_due(firm_id: &str, venue: BotVenue, tick_index: u64) -> bool {
        let cadence = Self::venue_cadence(venue).max(1);
        let salt = fnv1a_local(firm_id.as_bytes()) ^ fnv1a_local(venue.as_str().as_bytes());
        tick_index.wrapping_add(salt).is_multiple_of(cadence)
    }

    fn primary_cadence_due(&self, firm_id: &str, archetype: &str, tick_index: u64) -> bool {
        let cadence = archetype_cadence(archetype).max(1);
        let offset = domain::rng::splitmix64(self.seed ^ fnv1a_local(firm_id.as_bytes())) % cadence;
        tick_index.wrapping_add(offset).is_multiple_of(cadence)
    }

    fn execute_primary_action(
        &mut self,
        firm: &BotFirm,
        hot: &[String],
        _tick_index: u64,
        now_ms: i64,
    ) -> BotActionOutcome {
        let revision_before = self.revision;
        match firm.archetype.as_str() {
            "market_maker" => self.bot_market_maker(firm, hot, now_ms),
            "flipper" => self.bot_flipper(firm, hot, now_ms),
            "sniper" => self.bot_sniper(firm, hot, now_ms),
            "collector_fund" => self.bot_collector(firm, hot, now_ms),
            "whale" => self.bot_whale(firm, hot, now_ms),
            "casual_cohort" => self.bot_casual(firm, hot, now_ms),
            "unboxer_alchemist" => self.bot_unboxer(firm, hot, now_ms),
            "analyst" => self.bot_analyst(firm, now_ms),
            _ => return BotActionOutcome::Skipped,
        }
        if self.revision == revision_before {
            BotActionOutcome::Skipped
        } else {
            BotActionOutcome::Success
        }
    }

    fn execute_secondary_action(
        &mut self,
        firm: &BotFirm,
        venue: BotVenue,
        opp: &BotOpportunityQueues,
        tick_index: u64,
        now_ms: i64,
    ) -> BotActionOutcome {
        match venue {
            BotVenue::Vault => self.bot_vault_venue_action(firm, opp, tick_index, now_ms),
            BotVenue::Exchange => self.bot_exchange_venue_action(firm, opp, tick_index, now_ms),
            BotVenue::Otc => self.bot_otc_venue_action(firm, opp, tick_index, now_ms),
            BotVenue::Quiet => self.bot_quiet_venue_action(firm, opp, tick_index, now_ms),
            BotVenue::Wanted => self.bot_wanted_venue_action(firm, opp, tick_index, now_ms),
            BotVenue::Lots => self.bot_lots_venue_action(firm, opp, tick_index, now_ms),
            BotVenue::Predictions => {
                self.bot_prediction_venue_action(firm, opp, tick_index, now_ms)
            }
            BotVenue::Circle => self.bot_circle_venue_action(firm, now_ms),
            BotVenue::Games => self.bot_games_venue_action(firm, tick_index, now_ms),
            BotVenue::Armory => {
                if self.bot_armory_activity(&firm.id, now_ms) {
                    BotActionOutcome::Success
                } else {
                    BotActionOutcome::Skipped
                }
            }
            BotVenue::Market | BotVenue::Craft => BotActionOutcome::Skipped,
        }
    }

    /// Deterministic active agent buckets keyed by archetype, id-sorted and
    /// skipping retired/bankrupt/inactive actors.
    pub(crate) fn bot_active_agent_buckets(&self) -> BTreeMap<String, Vec<(String, String)>> {
        let mut buckets: BTreeMap<String, Vec<(String, String)>> = BTreeMap::new();
        for (firm_id, bot) in &self.bots.bots {
            if !bot.is_active()
                || self.firm_actor_is_inactive(&bot.actor_id)
                || self.leagues.bankrupt_firms.contains(firm_id)
            {
                continue;
            }
            buckets
                .entry(bot.archetype.clone())
                .or_default()
                .push((firm_id.clone(), bot.actor_id.clone()));
        }
        for ids in buckets.values_mut() {
            ids.sort_by(|a, b| a.0.cmp(&b.0));
        }
        buckets
    }

    /// Runs one bounded fair scheduler tick. Called from `on_sim_bots_actions`
    /// after bot initialization and book-cache setup.
    #[allow(clippy::too_many_lines)]
    pub(crate) fn bot_run_scheduler_tick(
        &mut self,
        tick_index: u64,
        now_ms: i64,
        buckets: &BTreeMap<String, Vec<(String, String)>>,
        opp: &BotOpportunityQueues,
        visited_skus: u32,
    ) {
        let config = self.rules.simulation.scheduler.clone();
        let max_total = usize::try_from(config.agent_actions_per_tick).unwrap_or(usize::MAX);
        let max_arch =
            usize::try_from(config.max_actions_per_archetype_per_tick).unwrap_or(usize::MAX);
        let max_venue =
            usize::try_from(config.max_actions_per_venue_per_tick).unwrap_or(usize::MAX);
        let max_per_agent = config.max_actions_per_agent_per_tick.max(1);
        // T30 uses one fair action slot per selected agent per tick (well
        // inside max_actions_per_agent_per_tick); multiple sequential actions
        // per agent are intentionally left to T48/deadline-aware batching.

        let mut cursors = self.bots.scheduler.cursors.clone();
        let mut arch_dispatched: BTreeMap<String, usize> = BTreeMap::new();
        let mut arch_picks: BTreeMap<String, usize> = BTreeMap::new();
        let mut venue_dispatched: BTreeMap<BotVenue, usize> = BTreeMap::new();
        let mut stats = BotSchedulerTickStats {
            order_book_skus_visited: visited_skus,
            fairness_window_ticks: config.fairness_window_ticks,
            max_actions_per_agent_per_tick: config.max_actions_per_agent_per_tick,
            tick_deadline_ms: config.tick_deadline_ms,
            ..BotSchedulerTickStats::default()
        };
        let mut selected = BTreeSet::new();
        let mut turns: Vec<(String, String, u64)> = Vec::new(); // firm_id, archetype, tick
        let archetypes: Vec<String> = buckets.keys().cloned().collect();
        let arch_count = archetypes.len();
        if arch_count > 0 && max_total > 0 {
            let start_idx =
                usize::try_from(tick_index % u64::try_from(arch_count).unwrap_or(1)).unwrap_or(0);
            let warmed_up = self
                .bots
                .initialized_tick
                .is_none_or(|start| tick_index >= start.saturating_add(8));
            let mut slot = 0usize;
            let mut total = 0usize;
            let mut stale_checks = 0usize;
            while total < max_total && stale_checks < arch_count.saturating_mul(2).max(1) {
                let arch_idx = (start_idx + slot) % arch_count;
                slot = (slot + 1) % arch_count;
                let archetype = archetypes[arch_idx].clone();
                let Some(ids) = buckets.get(&archetype) else {
                    continue;
                };
                if ids.is_empty() {
                    stale_checks = stale_checks.saturating_add(1);
                    continue;
                }
                let picks = arch_picks.entry(archetype.clone()).or_insert(0);
                let dispatched_arch = arch_dispatched.entry(archetype.clone()).or_insert(0);
                if *picks >= ids.len() || *dispatched_arch >= max_arch {
                    stale_checks = stale_checks.saturating_add(1);
                    continue;
                }
                stale_checks = 0;
                let cursor = cursors.entry(archetype.clone()).or_insert(0);
                let agent_idx = usize::try_from(cursor.wrapping_rem(ids.len() as u64)).unwrap_or(0);
                let (firm_id, _) = ids[agent_idx].clone();
                *cursor = cursor.wrapping_add(1);
                *picks = picks.saturating_add(1);
                *dispatched_arch = dispatched_arch.saturating_add(1);
                if stats.agent_actions.get(&firm_id).copied().unwrap_or(0) >= max_per_agent {
                    continue;
                }
                let Some(firm) = self.bots.bots.get(&firm_id).cloned() else {
                    continue;
                };
                if !firm.is_active() || self.firm_actor_is_inactive(&firm.actor_id) {
                    continue;
                }
                self.bot_roll_week(&firm_id, now_ms);
                self.bot_maybe_repay_credit(&firm, now_ms);

                let primary_venue = Self::primary_venue_for(&firm.archetype);
                let primary_due = self.primary_cadence_due(&firm_id, &firm.archetype, tick_index);
                let mut chosen_venue: Option<BotVenue> = None;
                if primary_due
                    && venue_dispatched.get(&primary_venue).copied().unwrap_or(0) < max_venue
                {
                    chosen_venue = Some(primary_venue);
                } else if warmed_up {
                    let mut candidates: Vec<BotVenue> =
                        Self::secondary_venue_plan(&firm.archetype).to_vec();
                    if self.profile(&firm.actor_id).is_some() {
                        candidates.push(BotVenue::Games);
                    }
                    if !candidates.is_empty() {
                        let start = usize::try_from(
                            tick_index.wrapping_add(fnv1a_local(firm_id.as_bytes())),
                        )
                        .unwrap_or(0)
                            % candidates.len();
                        for step in 0..candidates.len() {
                            let venue = candidates[(start + step) % candidates.len()];
                            if venue_dispatched.get(&venue).copied().unwrap_or(0) >= max_venue {
                                continue;
                            }
                            if Self::venue_due(&firm_id, venue, tick_index) {
                                chosen_venue = Some(venue);
                                break;
                            }
                        }
                    }
                }

                let outcome = if let Some(venue) = chosen_venue {
                    *venue_dispatched.entry(venue).or_insert(0) += 1;
                    stats
                        .venue_actions
                        .entry(venue.as_str().to_string())
                        .and_modify(|count| *count = count.saturating_add(1))
                        .or_insert(1);
                    let outcome = if venue == primary_venue && primary_due {
                        self.execute_primary_action(&firm, &opp.hot_skus, tick_index, now_ms)
                    } else {
                        self.execute_secondary_action(&firm, venue, opp, tick_index, now_ms)
                    };
                    self.bots.scheduler.metrics.record(
                        venue,
                        &firm.archetype,
                        outcome,
                        &firm.actor_id,
                    );
                    outcome
                } else if primary_due {
                    BotActionOutcome::Starved
                } else {
                    BotActionOutcome::Skipped
                };
                if chosen_venue.is_none() {
                    self.bots.scheduler.metrics.record(
                        primary_venue,
                        &firm.archetype,
                        outcome,
                        &firm.actor_id,
                    );
                }
                if outcome == BotActionOutcome::Success {
                    self.bot_note_action(&firm_id, now_ms);
                    let regime = self.sim_regime_label();
                    if let Some(bot) = self.bots.bots.get_mut(&firm_id) {
                        bot.memory.last_regime = regime;
                    }
                }
                // Rival capital-war responses are bounded per selected agent
                // and cheap when the firm has no active rival assignment.
                self.bot_compete_rivals(&firm_id, now_ms);
                *stats.agent_actions.entry(firm_id.clone()).or_insert(0) += 1;
                *stats
                    .archetype_actions
                    .entry(firm.archetype.clone())
                    .or_insert(0) += 1;
                stats.total_actions = stats.total_actions.saturating_add(1);
                selected.insert(firm_id.clone());
                turns.push((firm_id, firm.archetype, tick_index));
                total = total.saturating_add(1);
            }
        }
        self.bots.scheduler.cursors = cursors;
        let runtime = &mut self.bots.scheduler.runtime;
        runtime.last_tick = Some(tick_index);
        runtime.stats = stats;
        runtime.last_selected = selected;
        for (firm_id, _arch, tick) in turns {
            runtime.last_turn_tick.insert(firm_id, tick);
        }
    }
}

impl World {
    /// Realized Vault retail/buyback action (bounded indexed selection).
    pub(crate) fn bot_vault_venue_action(
        &mut self,
        firm: &BotFirm,
        opp: &BotOpportunityQueues,
        _tick_index: u64,
        now_ms: i64,
    ) -> BotActionOutcome {
        let mut attempted = false;
        let mut candidates: Vec<String> = firm
            .focus_skus
            .iter()
            .chain(opp.hot_skus.iter())
            .filter(|sku| {
                self.catalog.sku(sku).is_some_and(|meta| {
                    meta.stackable && !matches!(meta.category.as_str(), "cases_capsules" | "keys")
                }) && self.is_sku_tradable(sku)
            })
            .cloned()
            .collect();
        candidates.sort();
        candidates.dedup();
        for sku in candidates.into_iter().take(4) {
            attempted = true;
            if self.bot_buy_vault_sku(&firm.id, &sku, 1, now_ms) {
                return BotActionOutcome::Success;
            }
        }
        let allow_sell = matches!(
            firm.archetype.as_str(),
            "market_maker" | "flipper" | "sniper" | "casual_cohort"
        );
        if allow_sell && let Some((sku, qty)) = self.bot_unlocked_stack(&firm.actor_id, None) {
            let sell_qty = qty.clamp(1, 2);
            attempted = true;
            if self.bot_sell_vault_sku(&firm.id, &sku, sell_qty, now_ms) {
                return BotActionOutcome::Success;
            }
        }
        if attempted {
            BotActionOutcome::Failed
        } else {
            BotActionOutcome::Skipped
        }
    }

    /// Profile-gated Games Arcade hooks (cases/battle/upgrader). Generated
    /// agents have no profile and are deterministically skipped; profile-backed
    /// actors exercise real engine operations when the games catalog is loaded.
    #[allow(clippy::too_many_lines)]
    pub(crate) fn bot_games_venue_action(
        &mut self,
        firm: &BotFirm,
        tick_index: u64,
        now_ms: i64,
    ) -> BotActionOutcome {
        if self.profile(&firm.actor_id).is_none() {
            return BotActionOutcome::Skipped;
        }
        if !self.games_catalog.is_available() {
            return BotActionOutcome::Skipped;
        }
        let phase = tick_index
            .wrapping_add(fnv1a_local(firm.id.as_bytes()))
            .wrapping_rem(3);
        let cases: Vec<String> = self
            .games_catalog
            .cases()
            .iter()
            .filter(|case| self.games_catalog.case_availability(self, case).available)
            .map(|case| case.id.clone())
            .collect();
        let Some(case_id) = cases
            .get(usize::try_from(phase).unwrap_or(0) % cases.len().max(1))
            .cloned()
        else {
            return BotActionOutcome::Skipped;
        };
        let revision_before = self.revision;
        match phase {
            0 => {
                let Ok(result) = self.open_game_cases(
                    &firm.actor_id,
                    &case_id,
                    &crate::games::OpenGameCasesRequest { qty: Some(1) },
                    now_ms,
                ) else {
                    return BotActionOutcome::Skipped;
                };
                let _ = result;
            }
            1 => {
                let quote = self.battle_quote(
                    &firm.actor_id,
                    &crate::games::BattleRequest {
                        case_ids: vec![case_id.clone()],
                        opponents: 1,
                        mode: crate::games::BattleMode::default(),
                    },
                );
                let Ok(quote) = quote else {
                    return BotActionOutcome::Skipped;
                };
                if !quote.can_execute
                    || quote.entry_fee_cents.is_none_or(|fee| {
                        self.venue_balance(&firm.actor_id, domain::enums::Wallet::Vault) < fee
                    })
                {
                    return BotActionOutcome::Skipped;
                }
                let Ok(result) = self.execute_case_battle(
                    &firm.actor_id,
                    &crate::games::BattleRequest {
                        case_ids: vec![case_id],
                        opponents: 1,
                        mode: crate::games::BattleMode::default(),
                    },
                    now_ms,
                ) else {
                    return BotActionOutcome::Skipped;
                };
                let _ = result;
            }
            _ => {
                let input = self
                    .bot_owned_skus_bounded(&firm.actor_id, 8)
                    .into_iter()
                    .find(|sku| {
                        self.catalog.sku(sku).is_some_and(|meta| meta.stackable)
                            && crate::games::is_games_eligible_sku(self, sku)
                    });
                let Some(input_sku) = input else {
                    return BotActionOutcome::Skipped;
                };
                let Ok(page) = self.upgrader_targets(
                    Some(&firm.actor_id),
                    &crate::games::UpgraderTargetRequest {
                        limit: Some(5),
                        ..Default::default()
                    },
                ) else {
                    return BotActionOutcome::Skipped;
                };
                for target in page.items.into_iter().take(5) {
                    if target.sku == input_sku {
                        continue;
                    }
                    let request = crate::games::UpgradeRequest {
                        stacks: vec![crate::games::UpgradeStackInput {
                            sku: input_sku.clone(),
                            qty: 1,
                        }],
                        target_sku: Some(target.sku),
                        ..Default::default()
                    };
                    let Ok(preview) = self.preview_upgrade(&firm.actor_id, &request) else {
                        continue;
                    };
                    if !preview.valid {
                        continue;
                    }
                    if self
                        .execute_upgrade(&firm.actor_id, &request, now_ms)
                        .is_ok()
                    {
                        break;
                    }
                }
            }
        }
        if self.revision == revision_before {
            BotActionOutcome::Skipped
        } else {
            BotActionOutcome::Success
        }
    }
}
