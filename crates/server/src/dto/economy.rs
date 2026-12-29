//! Operator economy summary/metrics/control DTOs (Tasks T11/T50).

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::perf::PerfHistogramSnapshot;

/// Response for `GET /api/operator/economy/summary` (operator-auth read-only).
#[derive(Debug, Clone, Serialize)]
pub struct OperatorEconomySummaryResponse {
    /// World revision.
    pub revision: u64,
    /// Virtual world time in milliseconds.
    pub world_time_ms: i64,
    /// Real UTC server time in milliseconds.
    pub server_time_ms: i64,
    /// Whether total cash equals tracked external net inflow.
    pub conservation_ok: bool,
    /// Macro account mirrors (external sector and house Treasury reserve).
    pub macro_accounts: BTreeMap<String, i64>,
    /// Live money-supply snapshot fields flattened at the top level.
    #[serde(flatten)]
    pub supply: engine::economy::MoneySupplySnapshot,
}

/// Cache metadata for one operator economy metrics response.
#[derive(Debug, Clone, Serialize)]
pub struct EconomyMetricsCacheInfo {
    /// Revision/time cache key.
    pub key: String,
    /// Whether this response was served from the revision-keyed cache.
    pub hit: bool,
    /// Maximum retained revision snapshots.
    pub max_entries: usize,
}

/// Live operator control state (not cached; can change without a world tick).
#[allow(clippy::struct_excessive_bools)]
#[derive(Debug, Clone, Serialize)]
pub struct EconomyControlsState {
    /// Whether the operator pause flag freezes virtual-time advance.
    pub paused: bool,
    /// Configured tick length in game milliseconds.
    pub tick_ms: u64,
    /// Maximum ticks accepted by one operator step request.
    pub max_step_ticks: u64,
    /// Whether a player session is active.
    pub active_session: bool,
    /// Whether catch-up work is currently in progress.
    pub catching_up: bool,
    /// Whether a catch-up worker exited while catch-up remained pending.
    pub catchup_failed: bool,
    /// Whether this process currently owns a healthy writer guard.
    pub writer_lock_healthy: bool,
    /// Whether the latest persistence attempt failed.
    pub last_persistence_failed: bool,
}

/// Profile counts for the operator population section.
#[derive(Debug, Clone, Serialize)]
pub struct EconomyProfileCounts {
    /// Non-retired profiles.
    pub active: usize,
    /// Soft-deleted/retired profiles.
    pub retired: usize,
    /// Total profiles (active + retired).
    pub total: usize,
}

/// Autonomous-agent population counts by status/archetype and lifecycle totals.
#[derive(Debug, Clone, Serialize)]
pub struct EconomyAgentPopulation {
    /// Active agents across all archetypes.
    pub active: usize,
    /// Unique archived former/bankrupt/retired identities retained.
    pub archived: usize,
    /// Known agent identities (active + archived).
    pub known: usize,
    /// Counts keyed by canonical status (`active`, `former`, `bankrupt`, `retired`).
    pub by_status: BTreeMap<String, u64>,
    /// Active counts keyed by canonical archetype (all archetype keys present).
    pub by_archetype: BTreeMap<String, usize>,
    /// Cumulative lifecycle births since world creation.
    pub births_total: u64,
    /// Cumulative lifecycle deaths/retirements/bankruptcies.
    pub deaths_total: u64,
    /// Cumulative bankruptcies.
    pub bankruptcies_total: u64,
    /// Deferred replenishment slots waiting for their delay.
    pub pending_replenishes: usize,
}

/// Population metrics block.
#[derive(Debug, Clone, Serialize)]
pub struct EconomyPopulationMetrics {
    /// Player profile counts.
    pub profiles: EconomyProfileCounts,
    /// Autonomous-agent counts.
    pub agents: EconomyAgentPopulation,
}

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

/// One venue's retained public tape activity (plus aggregate settled Quiet value).
#[derive(Debug, Clone, Default, Serialize)]
pub struct EconomyVenueActivity {
    /// Number of fills/prints in the retained window.
    pub fills: u64,
    /// Total units traded.
    pub qty: u64,
    /// Gross notional in cents.
    pub volume_cents: i64,
    /// Fees in cents.
    pub fees_cents: i64,
}

/// Venue fill/volume aggregate.
#[derive(Debug, Clone, Serialize)]
pub struct EconomyVenueActivityMetrics {
    /// Description of the retained tape window.
    pub window: &'static str,
    /// Total fills across all venues.
    pub total_fills: u64,
    /// Total volume across all venues in cents.
    pub total_volume_cents: i64,
    /// Per-venue activity keyed by canonical venue key.
    pub by_venue: BTreeMap<String, EconomyVenueActivity>,
}

/// Market coverage, spread, depth, volatility and index metrics.
#[derive(Debug, Clone, Serialize)]
pub struct EconomyMarketQualityMetrics {
    /// Catalog SKU count.
    pub catalog_skus: usize,
    /// Tradable SKU count.
    pub tradable_skus: usize,
    /// Tradable-share coverage in bps.
    pub coverage_bps: i64,
    /// Materialized/touched per-SKU market states.
    pub touched_skus: usize,
    /// Touched SKUs with a last traded price.
    pub quoted_skus: usize,
    /// Touched SKUs with executable depth.
    pub executable_skus: usize,
    /// Executable order count across touched SKUs.
    pub order_count: usize,
    /// Aggregate executable bid depth units.
    pub bid_depth_units: u64,
    /// Aggregate executable ask depth units.
    pub ask_depth_units: u64,
    /// Average spread bps (regime sample).
    pub avg_spread_bps: i64,
    /// Median spread bps across executable touched SKUs.
    pub median_spread_bps: i64,
    /// Maximum spread bps across executable touched SKUs.
    pub max_spread_bps: i64,
    /// T40 derived volatility sample in bps.
    pub volatility_bps: i64,
    /// Regime depth score in bps.
    pub depth_score_bps: i64,
    /// Index value in micros (base `1_000_000`).
    pub index_value_micros: i64,
    /// 24h index change in bps.
    pub index_change_24h_bps: i64,
    /// 7d index change in bps.
    pub index_change_7d_bps: i64,
    /// Index breadth in bps.
    pub breadth_bps: i64,
    /// Regime label.
    pub regime: String,
}

/// Supply/float ledger summary.
#[derive(Debug, Clone, Serialize)]
pub struct EconomySupplyFloatMetrics {
    /// Ledger aggregate counters flattened.
    #[serde(flatten)]
    pub ledger: engine::inventory::SupplyLedgerSummary,
    /// Public float estimates retained.
    pub float_estimate_skus: usize,
    /// Sum of retained estimated float units.
    pub estimated_float_units: u64,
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

/// Tick latency counters.
#[derive(Debug, Clone, Copy, Default, Serialize)]
pub struct EconomyTickLatencyMetrics {
    /// Tick batches processed.
    pub batches_total: u64,
    /// Ticks processed across whole ticker passes.
    pub ticks_total: u64,
    /// Last whole-pass duration in ms.
    pub last_ms: u64,
    /// Maximum whole-pass duration in ms.
    pub max_ms: u64,
    /// Sum of whole-pass durations in ms.
    pub latency_ms_sum: u64,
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

/// Static/config alert thresholds embedded in the metrics response.
#[derive(Debug, Clone, Serialize)]
pub struct EconomyAlertThresholds {
    /// Conservation residual must be zero.
    pub conservation_residual_cents: i64,
    /// Wealth Gini warning threshold in bps.
    pub gini_bps_warn: i64,
    /// Snapshot stored size warning threshold in bytes.
    pub snapshot_stored_bytes_warn: u64,
    /// Scheduler starvation ratio warning threshold in bps.
    pub scheduler_starvation_bps_warn: i64,
    /// Minimum scheduler actions before ratio alerts evaluate.
    pub scheduler_min_actions: u64,
    /// Regime average spread warning threshold in bps.
    pub avg_spread_bps_warn: i64,
    /// Deadline skip count warning threshold.
    pub deadline_skips_warn: u64,
    /// Cumulative save failure count warning threshold.
    pub save_failure_total_warn: u64,
}

/// One deterministic operator alert.
#[derive(Debug, Clone, Serialize)]
pub struct EconomyAlert {
    /// Stable alert code.
    pub code: &'static str,
    /// `critical` or `warning`.
    pub severity: &'static str,
    /// Metric identifier.
    pub metric: &'static str,
    /// Observed integer value.
    pub observed: i64,
    /// Threshold integer value.
    pub threshold: i64,
    /// Human-readable description (no PII).
    pub message: &'static str,
}

/// Alert thresholds and active alerts.
#[derive(Debug, Clone, Serialize)]
pub struct EconomyAlertsMetrics {
    /// Configured constant thresholds.
    pub thresholds: EconomyAlertThresholds,
    /// Active alerts sorted by code.
    pub items: Vec<EconomyAlert>,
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

/// Request for `POST /api/operator/economy/pause`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PauseEconomyRequest {
    /// Desired pause state.
    pub paused: bool,
    /// Typed confirmation: `PAUSE` when true, `RESUME` when false.
    pub confirm: String,
}

/// Response for `POST /api/operator/economy/pause`.
#[derive(Debug, Clone, Serialize)]
pub struct PauseEconomyResponse {
    /// World revision.
    pub revision: u64,
    /// Virtual world time.
    pub world_time_ms: i64,
    /// Resulting pause state.
    pub paused: bool,
    /// Whether the pause flag changed.
    pub changed: bool,
}

/// Request for `POST /api/operator/economy/step`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StepEconomyRequest {
    /// Bounded number of ticks to advance (1..=240).
    pub ticks: u64,
    /// Typed confirmation: must equal `STEP`.
    pub confirm: String,
}

/// Response for `POST /api/operator/economy/step`.
#[derive(Debug, Clone, Serialize)]
pub struct StepEconomyResponse {
    /// World revision.
    pub revision: u64,
    /// Virtual world time.
    pub world_time_ms: i64,
    /// Ticks advanced.
    pub ticks: u64,
    /// Cumulative ticks processed.
    pub ticks_processed: u64,
    /// Whether the world remains paused.
    pub paused: bool,
}

/// Request for `POST /api/operator/economy/population`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PopulationControlRequest {
    /// `seed` (initial population) or `scale` (bounded replenishment).
    pub mode: String,
    /// Stress band scaling (seed only).
    #[serde(default)]
    pub stress: bool,
    /// Typed confirmation: `SEED` for seed, `SCALE` for scale.
    pub confirm: String,
}

/// Response for `POST /api/operator/economy/population`.
#[derive(Debug, Clone, Serialize)]
pub struct PopulationControlResponse {
    /// World revision.
    pub revision: u64,
    /// Virtual world time.
    pub world_time_ms: i64,
    /// Applied mode (`seed` or `scale`).
    pub mode: String,
    /// Stress scaling request flag.
    pub stress: bool,
    /// Active agents before the control.
    pub active_agents_before: usize,
    /// Active agents after the control.
    pub active_agents_after: usize,
    /// Active agents added.
    pub active_delta: usize,
    /// Active counts by canonical archetype after the control.
    pub by_archetype: BTreeMap<String, usize>,
    /// Warning text about destructive full-wipe reset semantics.
    pub warning: String,
}

/// One redacted economy ledger row for profile/operator read models.
#[derive(Debug, Clone, Serialize)]
pub struct EconomyLedgerEntryView {
    /// Monotonic ledger entry id.
    pub id: u64,
    /// Real UTC timestamp in milliseconds.
    pub at_ms: i64,
    /// World virtual time in milliseconds.
    pub world_time_ms: i64,
    /// Wallet that moved.
    pub wallet: domain::enums::Wallet,
    /// Signed amount in cents.
    pub amount_cents: i64,
    /// Wallet balance after the movement in cents.
    pub balance_after_cents: i64,
    /// Stable `snake_case` movement kind.
    pub kind: String,
    /// Human-readable note (public labels/USD; never raw actor ids).
    pub note: String,
    /// Public counterparty label when known.
    pub counterparty: Option<String>,
    /// Operator-only profile id (omitted from profile-scoped responses).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub profile_id: Option<String>,
    /// Operator-only public profile name.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub profile_name: Option<String>,
}

/// Paginated economy ledger response envelope.
#[derive(Debug, Clone, Serialize)]
pub struct EconomyLedgerResponse {
    /// World revision.
    pub revision: u64,
    /// Virtual world time in milliseconds.
    pub world_time_ms: i64,
    /// Owning profile id for profile-scoped responses.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub profile_id: Option<String>,
    /// Ledger entries newest first.
    pub items: Vec<EconomyLedgerEntryView>,
    /// Total matching entries before pagination.
    pub total: usize,
    /// Effective page size.
    pub limit: usize,
    /// Opaque next cursor when more entries remain.
    pub next_cursor: Option<String>,
    /// Whether another page is available.
    pub has_more: bool,
}
