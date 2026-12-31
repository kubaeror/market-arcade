//! Operator economy metrics, activity, runtime and aggregate DTOs.

use std::collections::BTreeMap;

use serde::Serialize;

use crate::perf::PerfHistogramSnapshot;

use super::EconomyTickLatencyMetrics;
use super::alerts::EconomyAlertsMetrics;
use super::controls::EconomyControlsState;
use super::market_quality::{
    EconomyMarketQualityMetrics, EconomySupplyFloatMetrics, EconomyVenueActivityMetrics,
};
use super::population::EconomyPopulationMetrics;
use super::summary::EconomyMetricsCacheInfo;

/// Money-supply metrics with explicit conservation flag.
#[derive(Debug, Clone, Serialize)]
pub struct EconomyMoneyMetrics {
    /// Whether total cash equals tracked external net inflow.
    pub conservation_ok: bool,
    /// Live money-supply snapshot fields flattened.
    #[serde(flatten)]
    pub supply: engine::economy::MoneySupplySnapshot,
}

/// Fee counters across house/profile/agent/prediction/tape sources.
#[derive(Debug, Clone, Serialize)]
pub struct EconomyFeesMetrics {
    /// Cumulative house fees booked in the Treasury.
    pub house_fees_cents: i64,
    /// Cumulative fees paid by profiles.
    pub profile_fees_cents: i64,
    /// Cumulative fees paid by active agents.
    pub agent_fees_cents: i64,
    /// Cumulative prediction market fees.
    pub predictions_fees_cents: i64,
    /// Cumulative seller fees recorded on retained public tape prints.
    pub tape_seller_fees_cents: i64,
}

/// Wealth/PnL distribution across active profiles and active agents.
#[derive(Debug, Clone, Serialize)]
pub struct EconomyWealthMetrics {
    /// Number of participants included.
    pub participants: usize,
    /// Profile participants.
    pub profiles: usize,
    /// Agent participants.
    pub agents: usize,
    /// Sum of net worth in cents.
    pub total_net_worth_cents: i64,
    /// Mean net worth in cents.
    pub mean_net_worth_cents: i64,
    /// Minimum net worth in cents.
    pub min_net_worth_cents: i64,
    /// 10th percentile net worth in cents (nearest-rank on sorted nonnegative values).
    pub p10_net_worth_cents: i64,
    /// 25th percentile net worth in cents.
    pub p25_net_worth_cents: i64,
    /// 50th percentile (median) net worth in cents.
    pub p50_net_worth_cents: i64,
    /// 75th percentile net worth in cents.
    pub p75_net_worth_cents: i64,
    /// 90th percentile net worth in cents.
    pub p90_net_worth_cents: i64,
    /// 99th percentile net worth in cents.
    pub p99_net_worth_cents: i64,
    /// Maximum net worth in cents.
    pub max_net_worth_cents: i64,
    /// Gini coefficient in bps (`0..=10000`) over nonnegative net worth.
    pub gini_bps: i64,
    /// Share of total wealth held by the largest participant in bps.
    pub top_1_share_bps: i64,
    /// Share of total wealth held by the top 10% of participants in bps.
    pub top_10_share_bps: i64,
    /// Sum of realized `PnL` in cents.
    pub total_realized_pnl_cents: i64,
    /// Sum of unrealized `PnL` in cents.
    pub total_unrealized_pnl_cents: i64,
    /// Mean realized `PnL` in cents.
    pub mean_realized_pnl_cents: i64,
    /// Participants with positive realized `PnL`.
    pub profitable_count: usize,
    /// Participants with negative realized `PnL`.
    pub losing_count: usize,
}

/// Rivalry activity aggregates.
#[derive(Debug, Clone, Serialize)]
pub struct EconomyRivalryActivity {
    /// Total tracked NPC rivalry pairs.
    pub npc_total_pairs: usize,
    /// Active NPC rivalry pairs.
    pub npc_active_pairs: usize,
    /// Archived NPC rivalry pairs.
    pub npc_archived_pairs: usize,
    /// Maximum NPC rivalry intensity in bps.
    pub npc_max_intensity_bps: i64,
    /// Shared SKUs tracked across NPC rivalries.
    pub npc_tracked_shared_skus: usize,
    /// Bounded profile rivalry actions retained.
    pub rivalry_actions: usize,
    /// Rival challenges retained.
    pub challenges_total: usize,
    /// Active rival challenges.
    pub active_challenges: usize,
    /// Rival inbox messages retained.
    pub messages: usize,
    /// Bankrupt firm ids tracked.
    pub bankrupt_firms: usize,
}

/// News/world-event activity aggregates.
#[derive(Debug, Clone, Serialize)]
pub struct EconomyNewsActivity {
    /// Retained newsroom articles.
    pub articles: usize,
    /// Retained wire entries.
    pub wires: usize,
    /// Retained rumors.
    pub rumors: usize,
    /// Archived Gazette issues.
    pub gazette_issues: usize,
    /// Active world events at stored world time.
    pub active_events: usize,
    /// Active booms.
    pub active_booms: usize,
    /// Pending captured wire events.
    pub pending_wire_events: usize,
    /// Pending bot triggers.
    pub pending_bot_triggers: usize,
    /// Retained daily recap cards.
    pub daily_recaps: usize,
    /// Retained signal diffusion records.
    pub signals_retained: usize,
    /// Pending per-agent signal deliveries.
    pub signal_deliveries_pending: usize,
    /// Cumulative delivered signals.
    pub signals_delivered_total: u64,
    /// Cumulative dropped signals/deliveries.
    pub signals_dropped_total: u64,
}

/// NPC game demand activity (T54 counters flattened).
#[derive(Debug, Clone, Serialize)]
pub struct EconomyNpcGamesActivity {
    /// Last tick index processed by game demand budgets.
    pub last_tick: Option<u64>,
    /// Actions attempted in `last_tick`.
    pub tick_actions: u32,
    /// Cumulative demand-gated metrics flattened.
    #[serde(flatten)]
    pub metrics: engine::sim::bots::BotGameDemandMetrics,
}

/// Deterministic seasonality/calendar activity summary.
#[allow(clippy::struct_excessive_bools)]
#[derive(Debug, Clone, Serialize)]
pub struct EconomySeasonalityMetrics {
    /// Whether calendar seasonality is enabled.
    pub enabled: bool,
    /// Reference world time in milliseconds.
    pub now_ms: i64,
    /// Game day index.
    pub day_index: u64,
    /// Weekday index (Monday = 0).
    pub weekday_index: u8,
    /// Whether the day is a weekend.
    pub is_weekend: bool,
    /// Current bucket index.
    pub bucket_index: u8,
    /// Buckets per day.
    pub buckets_per_day: u8,
    /// Whether the peak bucket is active.
    pub is_peak: bool,
    /// Season index.
    pub season_index: u64,
    /// Day within the season.
    pub season_day: u64,
    /// Days per season.
    pub season_days: u64,
    /// Season multiplier in bps.
    pub season_multiplier_bps: i64,
    /// Day multiplier in bps.
    pub day_multiplier_bps: i64,
    /// Bucket multiplier in bps.
    pub bucket_multiplier_bps: i64,
    /// Base activity multiplier in bps.
    pub base_activity_multiplier_bps: i64,
    /// Effective activity multiplier in bps.
    pub activity_multiplier_bps: i64,
    /// Whether a campaign/window is active.
    pub campaign_active: bool,
    /// Bursts scheduled today.
    pub bursts_today: u8,
    /// Maximum bursts per day.
    pub max_bursts_per_day: u8,
    /// Active burst reason, if any.
    pub active_burst_reason: Option<String>,
    /// Burst actions cap (0 when no burst).
    pub burst_actions_cap: u32,
    /// Stable schedule fingerprint.
    pub schedule_fingerprint: String,
}

/// Activity block across rivalry/news/NPC games/seasonality.
#[derive(Debug, Clone, Serialize)]
pub struct EconomyActivityMetrics {
    /// Rivalry aggregates.
    pub rivalry: EconomyRivalryActivity,
    /// News/world-event aggregates.
    pub news: EconomyNewsActivity,
    /// NPC game demand aggregate.
    pub npc_games: EconomyNpcGamesActivity,
    /// Seasonality/calendar summary.
    pub seasonality: EconomySeasonalityMetrics,
}

/// Snapshot/codec/persistence byte and counter summary.
#[derive(Debug, Clone, Serialize)]
pub struct EconomySnapshotMetrics {
    /// Snapshot schema version.
    pub schema_version: u32,
    /// Envelope format version.
    pub codec_format_version: u16,
    /// Compression codec key.
    pub codec: &'static str,
    /// Fixed envelope header bytes.
    pub header_bytes: usize,
    /// Configured stored-snapshot size target in bytes.
    pub size_target_bytes: u64,
    /// Last uncompressed serialized snapshot bytes.
    pub last_serialized_bytes: u64,
    /// Last compressed stored envelope bytes.
    pub last_stored_bytes: u64,
    /// Stored/uncompressed byte ratio in bps.
    pub compression_ratio_bps: i64,
    /// Last journal delta payload bytes.
    pub last_journal_delta_bytes: u64,
    /// Last journal stored envelope bytes.
    pub last_journal_stored_bytes: u64,
    /// Last serialization duration in ms.
    pub last_serialize_ms: u64,
    /// Last store save duration in ms.
    pub last_store_save_ms: u64,
    /// Last save attempt duration in ms.
    pub last_save_duration_ms: u64,
    /// Full snapshot serializations started.
    pub full_snapshot_serializes: u64,
    /// Journal commit attempts.
    pub journal_attempted: u64,
    /// Journal commits succeeded.
    pub journal_succeeded: u64,
    /// Journal commits failed.
    pub journal_failed: u64,
    /// Journal commits skipped unchanged.
    pub journal_skipped_unchanged: u64,
    /// Cumulative journal delta bytes.
    pub journal_delta_bytes_total: u64,
    /// Snapshot save attempts.
    pub save_attempted: u64,
    /// Snapshot saves succeeded.
    pub save_succeeded: u64,
    /// Snapshot saves failed.
    pub save_failed: u64,
    /// Saves skipped unchanged.
    pub save_skipped_unchanged: u64,
    /// Coalesced saves skipped stale.
    pub save_skipped_stale: u64,
    /// Coalesced tick persist requests.
    pub tick_persist_requests: u64,
    /// Coalesced requests folded into pending save.
    pub tick_persist_coalesced: u64,
    /// Coalesced flushes attempted.
    pub tick_persist_flushes: u64,
    /// Last save success timestamp.
    pub last_save_success_ms: Option<i64>,
    /// Last save failure timestamp.
    pub last_save_failure_ms: Option<i64>,
}

/// Tick and persistence phase latency histogram snapshots (`count/sum/min/max/p50/p95/p99`).
#[derive(Debug, Clone, Copy, Default, Serialize)]
pub struct EconomyLatencyHistograms {
    /// Tick lock-slice batch duration histogram in ms.
    pub tick_batch_total_ms: PerfHistogramSnapshot,
    /// Tick wait for the tick/commit serialization lock histogram in ms
    /// (legacy field name `save_lock`; ticker no longer holds `save_lock`).
    pub tick_wait_save_lock_ms: PerfHistogramSnapshot,
    /// Tick wait for `world` mutex histogram in ms.
    pub tick_wait_world_lock_ms: PerfHistogramSnapshot,
    /// Tick world-advance work histogram in ms.
    pub tick_work_ms: PerfHistogramSnapshot,
    /// Ticks per tick lock slice histogram (count scale).
    pub ticks_per_batch: PerfHistogramSnapshot,
    /// Due ticks pending before each tick lock slice (count scale).
    pub tick_backlog_ticks: PerfHistogramSnapshot,
    /// Persistence wait for `save_lock` histogram in ms.
    pub persist_save_lock_wait_ms: PerfHistogramSnapshot,
    /// Snapshot serialization histogram in ms.
    pub persist_serialize_ms: PerfHistogramSnapshot,
    /// Persistence store save histogram in ms.
    pub persist_store_save_ms: PerfHistogramSnapshot,
    /// Persistence total save attempt (success/failure) histogram in ms.
    pub persist_total_ms: PerfHistogramSnapshot,
}

/// Latency counters for ticks and commits/saves.
#[derive(Debug, Clone, Serialize)]
pub struct EconomyLatencyMetrics {
    /// Tick batch latency counters.
    pub tick: EconomyTickLatencyMetrics,
    /// Last journal commit latency in ms.
    pub commit_last_ms: u64,
    /// Maximum journal commit latency in ms.
    pub commit_max_ms: u64,
    /// Last snapshot save duration in ms.
    pub save_last_ms: u64,
    /// Last serialization duration in ms.
    pub serialize_last_ms: u64,
    /// Additive tick/persistence phase latency histograms.
    pub histograms: EconomyLatencyHistograms,
}

/// Scheduler action/fairness/starvation stats.
#[derive(Debug, Clone, Serialize)]
pub struct EconomySchedulerMetrics {
    /// Cumulative scheduler counters flattened.
    #[serde(flatten)]
    pub counters: engine::sim::bots::BotSchedulerCounters,
    /// Active agents tracked by the persistent scheduler index.
    pub active_agents: usize,
    /// Per-venue activity counters (all venues present).
    pub by_venue: BTreeMap<String, engine::sim::bots::BotActivityCounters>,
    /// Last processed tick index.
    pub last_tick: Option<u64>,
    /// Last tick action slots processed.
    pub last_tick_total_actions: u32,
    /// Last tick effective action budget.
    pub last_tick_effective_actions_per_tick: u32,
    /// Last tick overdue agents.
    pub last_tick_fairness_overdue_agents: u32,
    /// Last tick overdue agents served.
    pub last_tick_fairness_overdue_served: u32,
    /// Last tick fairness window violations.
    pub last_tick_fairness_window_violations: u32,
    /// Last tick starvation late skips.
    pub last_tick_starvation_late_skips: u32,
    /// Last tick calendar activity multiplier in bps.
    pub last_tick_calendar_activity_multiplier_bps: i64,
    /// Last tick calendar season index.
    pub last_tick_calendar_season_index: u64,
    /// Last tick calendar burst active flag.
    pub last_tick_calendar_burst_active: bool,
}

/// Deadline pipeline counters/stats.
#[derive(Debug, Clone, Serialize)]
pub struct EconomyDeadlinesMetrics {
    /// Tick boundaries processed through the deadline pipeline.
    pub ticks: u64,
    /// Cumulative stage executions.
    pub stage_runs: u64,
    /// Duplicate/out-of-order stage skips.
    pub late_skips: u64,
    /// Skipped tick gaps observed before a stage ran.
    pub missed_stage_ticks: u64,
    /// Last fully processed tick index.
    pub last_tick_index: Option<u64>,
    /// Last processed tick per stage key.
    pub stage_last_tick: BTreeMap<String, u64>,
    /// Stages executed on the last tick.
    pub last_tick_stages: Vec<String>,
    /// Last tick soft deadline budget in ms.
    pub last_tick_deadline_ms: u64,
    /// Configured live tick deadline in ms.
    pub tick_deadline_ms: u64,
    /// Configured catch-up deadline in ms.
    pub catchup_deadline_ms: u64,
    /// Configured max catch-up ticks per batch.
    pub max_catchup_ticks_per_batch: u32,
    /// Configured scheduler fairness window in ticks.
    pub fairness_window_ticks: u64,
}

/// Runtime observability block.
#[derive(Debug, Clone, Serialize)]
pub struct EconomyRuntimeMetrics {
    /// Snapshot/codec/persistence counters.
    pub snapshot: EconomySnapshotMetrics,
    /// Tick/commit latency counters.
    pub latency: EconomyLatencyMetrics,
    /// Scheduler/fairness/starvation counters.
    pub scheduler: EconomySchedulerMetrics,
    /// Deadline pipeline counters.
    pub deadlines: EconomyDeadlinesMetrics,
}

/// Cached aggregate operator economy metrics snapshot (revision-keyed).
#[derive(Debug, Clone, Serialize)]
pub struct OperatorEconomyMetricsSnapshot {
    /// Population block.
    pub population: EconomyPopulationMetrics,
    /// Money-supply block.
    pub money: EconomyMoneyMetrics,
    /// Fee counters.
    pub fees: EconomyFeesMetrics,
    /// Wealth/PnL distribution.
    pub wealth: EconomyWealthMetrics,
    /// Venue fills/volume.
    pub venues: EconomyVenueActivityMetrics,
    /// SKU coverage/spread/depth/volatility.
    pub market_quality: EconomyMarketQualityMetrics,
    /// Supply/float summary.
    pub supply: EconomySupplyFloatMetrics,
    /// Rivalry/news/NPC games/seasonality activity.
    pub activity: EconomyActivityMetrics,
    /// Snapshot/latency/scheduler/deadline runtime stats.
    pub runtime: EconomyRuntimeMetrics,
    /// Alerts and thresholds.
    pub alerts: EconomyAlertsMetrics,
}

/// Response for `GET /api/operator/economy/metrics`.
#[derive(Debug, Clone, Serialize)]
pub struct OperatorEconomyMetricsResponse {
    /// World revision.
    pub revision: u64,
    /// Virtual world time in milliseconds.
    pub world_time_ms: i64,
    /// Real UTC server time in milliseconds.
    pub server_time_ms: i64,
    /// Explicit auth class for this endpoint.
    pub auth_class: &'static str,
    /// Explicit redaction contract.
    pub redaction: &'static str,
    /// Revision cache metadata.
    pub cache: EconomyMetricsCacheInfo,
    /// Fresh operator control state.
    pub controls: EconomyControlsState,
    /// Cached aggregate metrics fields flattened.
    #[serde(flatten)]
    pub metrics: OperatorEconomyMetricsSnapshot,
}
