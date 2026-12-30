//! Operator economy summary, metrics/alerts and controls (Tasks T11/T50).
//! All routes are protected by the operator bearer-token middleware in
//! `app::build_router`.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Instant;

use axum::extract::{Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::Response;
use axum::routing::{get, post};
use axum::{Json, Router};
use domain::enums::{Venue, Wallet};
use engine::ledger::{LedgerEntry, LedgerKind};
use engine::sim::bots::{BotActivityCounters, BotSchedulerCounters, BotVenue};
use engine::world::World;
use serde_json::json;
use tracing::info;

use crate::dto::{
    EconomyActivityMetrics, EconomyAgentPopulation, EconomyAlert, EconomyAlertThresholds,
    EconomyAlertsMetrics, EconomyControlsState, EconomyDeadlinesMetrics, EconomyFeesMetrics,
    EconomyLatencyHistograms, EconomyLatencyMetrics, EconomyLedgerEntryView, EconomyLedgerResponse,
    EconomyMarketQualityMetrics, EconomyMetricsCacheInfo, EconomyNewsActivity,
    EconomyNpcGamesActivity, EconomyPopulationMetrics, EconomyProfileCounts,
    EconomyRivalryActivity, EconomyRuntimeMetrics, EconomySchedulerMetrics,
    EconomySeasonalityMetrics, EconomySnapshotMetrics, EconomySupplyFloatMetrics,
    EconomyVenueActivity, EconomyVenueActivityMetrics, EconomyWealthMetrics,
    OperatorEconomyMetricsResponse, OperatorEconomyMetricsSnapshot, OperatorEconomySummaryResponse,
    PauseEconomyRequest, PauseEconomyResponse, PopulationControlRequest, PopulationControlResponse,
    StepEconomyRequest, StepEconomyResponse,
};
use crate::error::ApiError;
use crate::extract::ApiJson;
use crate::idempotency::{idempotency_key, into_http_response, request_hash, response_value};
use crate::routes::market::{mutation_claims, verified_read_owner};
use crate::routes::pagination::{MAX_FILTER_QUERY_BYTES, paginate_query, parse_filter_query};
use crate::runtime::{SNAPSHOT_FORMAT_VERSION, SNAPSHOT_HEADER_LEN, SNAPSHOT_SIZE_TARGET_BYTES};
use crate::state::{AppState, EconomyMetricsCache, now_ms};

/// Maximum ticks accepted by one operator step control request.
pub const MAX_OPERATOR_STEP_TICKS: u64 = 240;
/// Operator economy aggregate cache size (revision snapshots).
const METRICS_CACHE_MAX_ENTRIES: usize = EconomyMetricsCache::MAX_ENTRIES;

// Alert thresholds (documented in docs/API.md).
const ALERT_GINI_BPS_WARN: i64 = 6_500;
const ALERT_SNAPSHOT_STORED_BYTES_WARN: u64 = SNAPSHOT_SIZE_TARGET_BYTES;
const ALERT_SCHEDULER_STARVATION_BPS_WARN: i64 = 1_000;
const ALERT_SCHEDULER_MIN_ACTIONS: u64 = 100;
const ALERT_AVG_SPREAD_BPS_WARN: i64 = 1_500;
const ALERT_DEADLINE_SKIPS_WARN: u64 = 1;
const ALERT_SAVE_FAILURE_TOTAL_WARN: u64 = 1;

const POPULATION_WARNING: &str = "Seed initializes configured T28a population bands only once; to wipe and reseed an existing world use POST /api/operator/world/reset with confirm RESET (destructive full reset).";

/// Player/session economy sub-router (paths relative to `/api`).
pub fn router() -> Router<AppState> {
    Router::new().route("/me/economy/ledger", get(player_ledger))
}

/// Operator economy sub-router (paths relative to `/api`).
pub fn operator_router() -> Router<AppState> {
    Router::new()
        .route("/operator/economy/summary", get(summary))
        .route("/operator/economy/metrics", get(metrics))
        .route("/operator/economy/trace", get(event_trace))
        .route("/operator/economy/ledger", get(operator_ledger))
        .route("/operator/economy/pause", post(pause))
        .route("/operator/economy/step", post(step))
        .route("/operator/economy/population", post(population))
}

/// `GET /api/operator/economy/summary`
pub async fn summary(State(state): State<AppState>) -> Json<OperatorEconomySummaryResponse> {
    let world = state.world.lock().await;
    let supply = world.money_supply_snapshot();
    let macro_accounts = world
        .economy
        .macro_accounts(world.vault.house.treasury.reserve_cents);
    let conservation_ok = supply.conservation_residual_cents == 0;
    Json(OperatorEconomySummaryResponse {
        revision: world.revision,
        world_time_ms: world.world_time_ms,
        server_time_ms: now_ms(),
        conservation_ok,
        macro_accounts,
        supply,
    })
}

/// `GET /api/operator/economy/metrics` — revision-keyed cached aggregate
/// operator read model with alerts and runtime counters. No per-account IDs,
/// names, secrets or private profile data are returned.
pub async fn metrics(State(state): State<AppState>) -> Json<OperatorEconomyMetricsResponse> {
    let now = now_ms();
    let (revision, world_time_ms, snapshot, cache_hit, controls) = {
        let world = state.world.lock().await;
        let revision = world.revision;
        let world_time_ms = world.world_time_ms;
        let cached = state
            .economy_metrics_cache
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .get(revision, world_time_ms);
        let (snapshot, hit) = if let Some(snapshot) = cached {
            (snapshot, true)
        } else {
            state.record_read_model_build();
            let built = Arc::new(build_metrics(&state, &world));
            state
                .economy_metrics_cache
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .insert(revision, world_time_ms, Arc::clone(&built));
            (built, false)
        };
        let active_session = world.active_session.as_ref();
        let controls = EconomyControlsState {
            paused: world.operator_paused,
            tick_ms: u64::try_from(world.rules.tick_ms.max(1)).unwrap_or(1),
            max_step_ticks: MAX_OPERATOR_STEP_TICKS,
            active_session: active_session.is_some(),
            catching_up: world.catchup_in_progress(),
            catchup_failed: state
                .catchup_failed
                .load(std::sync::atomic::Ordering::SeqCst),
            writer_lock_healthy: state.writer_lock_healthy(),
            last_persistence_failed: state
                .last_persistence_failed
                .load(std::sync::atomic::Ordering::SeqCst),
        };
        (revision, world_time_ms, snapshot, hit, controls)
    };
    Json(OperatorEconomyMetricsResponse {
        revision,
        world_time_ms,
        server_time_ms: now,
        auth_class: "operator_bearer",
        redaction: "aggregate_only_no_pii",
        cache: EconomyMetricsCacheInfo {
            key: format!("economy:v1:rev={revision}:wt={world_time_ms}"),
            hit: cache_hit,
            max_entries: METRICS_CACHE_MAX_ENTRIES,
        },
        controls,
        metrics: (*snapshot).clone(),
    })
}

/// `GET /api/operator/economy/trace` — bounded read-only event/command trace
/// with account delta names, catalog names and formatted USD values. Supports
/// `revision`/`tick` reconstruction, `command`/`venue`/`profile_id` filters and
/// cursor pagination. No secrets, cookies, raw deltas or session material are
/// returned.
///
/// # Errors
///
/// Returns validation, unavailable revision/tick or invalid event log errors.
pub async fn event_trace(
    State(state): State<AppState>,
    Query(query): Query<BTreeMap<String, String>>,
) -> Result<Json<crate::event_trace::OperatorTraceResponse>, ApiError> {
    let world = state.world.lock().await;
    let log = state
        .event_log
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let response = crate::event_trace::build_operator_trace(&world, &log, &query, now_ms())?;
    Ok(Json(response))
}

#[allow(clippy::too_many_lines)]
fn build_metrics(state: &AppState, world: &World) -> OperatorEconomyMetricsSnapshot {
    let supply = world.money_supply_snapshot();
    let conservation_ok = supply.conservation_residual_cents == 0;

    // Population.
    let profile_total = world.profiles.len();
    let profile_active = world.active_profile_count();
    let profile_retired = profile_total.saturating_sub(profile_active);
    let mut archived_statuses: BTreeMap<String, engine::sim::bots::AgentStatus> = BTreeMap::new();
    for (id, former) in &world.bots.former_agents {
        archived_statuses.insert(id.clone(), former.status);
    }
    for (id, marker) in &world.bots.frozen_agents {
        archived_statuses.entry(id.clone()).or_insert(marker.status);
    }
    let mut by_status: BTreeMap<String, u64> = BTreeMap::new();
    for key in ["active", "former", "bankrupt", "retired"] {
        by_status.insert(key.to_string(), 0);
    }
    let active_agents = world.active_agent_count();
    *by_status.entry("active".to_string()).or_insert(0) =
        u64::try_from(active_agents).unwrap_or(u64::MAX);
    for status in archived_statuses.values() {
        *by_status.entry(status.as_str().to_string()).or_insert(0) = by_status
            .get(status.as_str())
            .copied()
            .unwrap_or(0)
            .saturating_add(1);
    }
    let archived_agents = archived_statuses.len();
    let population = EconomyPopulationMetrics {
        profiles: EconomyProfileCounts {
            active: profile_active,
            retired: profile_retired,
            total: profile_total,
        },
        agents: EconomyAgentPopulation {
            active: active_agents,
            archived: archived_agents,
            known: active_agents.saturating_add(archived_agents),
            by_status,
            by_archetype: world.active_agent_band_counts(),
            births_total: world.bots.lifecycle_births_total,
            deaths_total: world.bots.lifecycle_deaths_total,
            bankruptcies_total: world.bots.total_bankruptcies,
            pending_replenishes: world.bots.pending_replenishes.len(),
        },
    };

    // Fees.
    let profile_fees_cents = world
        .profiles
        .iter()
        .map(|profile| profile.fees_cents.max(0))
        .fold(0i64, i64::saturating_add);
    let agent_fees_cents = world
        .bots
        .bots
        .values()
        .map(|bot| bot.fees_cents.max(0))
        .fold(0i64, i64::saturating_add);
    let tape_seller_fees_cents = world
        .tape
        .entries
        .iter()
        .map(|entry| entry.fee_cents.max(0))
        .fold(0i64, i64::saturating_add);
    let fees = EconomyFeesMetrics {
        house_fees_cents: supply.house_fees_cents,
        profile_fees_cents,
        agent_fees_cents,
        predictions_fees_cents: world.predictions.total_fees_cents,
        tape_seller_fees_cents,
    };

    // Wealth/PnL distribution over non-retired profiles and active agents.
    let mut wealths: Vec<(i64, i64, i64)> = Vec::new();
    let mut profile_count = 0usize;
    for profile in world.profiles.iter().filter(|profile| !profile.retired) {
        if let Some(fin) = world.agent_financials(&profile.id) {
            profile_count += 1;
            wealths.push((
                fin.net_worth_cents,
                fin.realized_pnl_cents,
                fin.unrealized_pnl_cents,
            ));
        }
    }
    let mut agent_count = 0usize;
    for bot in world.bots.bots.values().filter(|bot| bot.is_active()) {
        if let Some(fin) = world.agent_financials(&bot.actor_id) {
            agent_count += 1;
            wealths.push((
                fin.net_worth_cents,
                fin.realized_pnl_cents,
                fin.unrealized_pnl_cents,
            ));
        }
    }
    let wealth = compute_wealth(profile_count, agent_count, &wealths);

    // Venue fills/volume from retained public tape + settled Quiet deals.
    let mut by_venue_map: BTreeMap<String, EconomyVenueActivity> = Venue::ALL
        .iter()
        .map(|venue| (venue.as_str().to_string(), EconomyVenueActivity::default()))
        .collect();
    for entry in &world.tape.entries {
        let bucket = by_venue_map
            .entry(entry.venue.as_str().to_string())
            .or_default();
        bucket.fills = bucket.fills.saturating_add(1);
        bucket.qty = bucket.qty.saturating_add(entry.qty);
        bucket.volume_cents = bucket.volume_cents.saturating_add(entry.gross_cents.max(0));
        bucket.fees_cents = bucket.fees_cents.saturating_add(entry.fee_cents.max(0));
    }
    let quiet_bucket = by_venue_map.entry("quiet".to_string()).or_default();
    for deal in world.quiet.deals.values() {
        let Some(settlement) = &deal.settlement else {
            continue;
        };
        if deal.status != engine::quiet::QuietDealStatus::Settled {
            continue;
        }
        quiet_bucket.fills = quiet_bucket.fills.saturating_add(1);
        quiet_bucket.qty = quiet_bucket.qty.saturating_add(1);
        quiet_bucket.volume_cents = quiet_bucket.volume_cents.saturating_add(
            settlement
                .give_value_cents
                .max(settlement.receive_value_cents)
                .max(0),
        );
        quiet_bucket.fees_cents = quiet_bucket
            .fees_cents
            .saturating_add(settlement.cut_cents.max(0));
    }
    let total_fills = by_venue_map
        .values()
        .map(|activity| activity.fills)
        .fold(0u64, u64::saturating_add);
    let total_volume_cents = by_venue_map
        .values()
        .map(|activity| activity.volume_cents)
        .fold(0i64, i64::saturating_add);
    let venues = EconomyVenueActivityMetrics {
        window: "retained_tape",
        total_fills,
        total_volume_cents,
        by_venue: by_venue_map,
    };

    // Market coverage/spread/depth/volatility.
    let catalog_skus = state.catalog.skus.len();
    let tradable_skus = state
        .catalog
        .skus
        .iter()
        .filter(|sku| world.is_sku_tradable(&sku.id))
        .count();
    let coverage_bps = if catalog_skus == 0 {
        0
    } else {
        mul_div_i64(
            i64::try_from(tradable_skus).unwrap_or(i64::MAX),
            10_000,
            i64::try_from(catalog_skus).unwrap_or(i64::MAX).max(1),
        )
    };
    let mut quoted_skus = 0usize;
    let mut executable_skus = 0usize;
    let mut order_count = 0usize;
    let mut bid_depth_units = 0u64;
    let mut ask_depth_units = 0u64;
    let mut spreads: Vec<i64> = Vec::new();
    for (sku, sku_state) in &world.market.skus {
        if sku_state.last_price_cents.is_some() {
            quoted_skus += 1;
        }
        if let Ok(depth) = world.market_depth_summary(sku, None) {
            if depth.executable {
                executable_skus += 1;
            }
            order_count = order_count
                .saturating_add(usize::try_from(depth.offer_count).unwrap_or(usize::MAX));
            bid_depth_units = bid_depth_units.saturating_add(depth.bid_depth_units);
            ask_depth_units = ask_depth_units.saturating_add(depth.ask_depth_units);
            if let Some(spread) = depth.spread_bps {
                spreads.push(spread);
            }
        }
    }
    spreads.sort_unstable();
    let median_spread_bps = spreads.get(spreads.len() / 2).copied().unwrap_or(0);
    let max_spread_bps = spreads.last().copied().unwrap_or(0);
    let regime = world.bots.regime.metrics.clone();
    let index = world.market_index_summary(world.world_time_ms);
    let market_quality = EconomyMarketQualityMetrics {
        catalog_skus,
        tradable_skus,
        coverage_bps,
        touched_skus: world.market.skus.len(),
        quoted_skus,
        executable_skus,
        order_count,
        bid_depth_units,
        ask_depth_units,
        avg_spread_bps: regime.avg_spread_bps,
        median_spread_bps,
        max_spread_bps,
        volatility_bps: regime.volatility_bps,
        depth_score_bps: regime.depth_score_bps,
        index_value_micros: index.index_value_micros,
        index_change_24h_bps: index.change_24h_bps,
        index_change_7d_bps: index.change_7d_bps,
        breadth_bps: index.breadth_bps,
        regime: index.regime,
    };

    // Supply/float summary.
    let ledger = world.supply_ledger_summary();
    let estimated_float_units = world
        .bots
        .float_estimates
        .values()
        .map(|estimate| estimate.estimated_float_units)
        .fold(0u64, u64::saturating_add);
    let supply_float = EconomySupplyFloatMetrics {
        ledger,
        float_estimate_skus: world.bots.float_estimates.len(),
        estimated_float_units,
    };

    // Activity.
    let npc = world.npc_rivalry_stats();
    let rivalry = EconomyRivalryActivity {
        npc_total_pairs: npc.total_pairs,
        npc_active_pairs: npc.active_pairs,
        npc_archived_pairs: npc.archived_pairs,
        npc_max_intensity_bps: npc.max_intensity_bps,
        npc_tracked_shared_skus: npc.tracked_shared_skus,
        rivalry_actions: world.leagues.rivalry_actions.len(),
        challenges_total: world.leagues.rival_challenges.len(),
        active_challenges: world
            .leagues
            .rival_challenges
            .iter()
            .filter(|challenge| challenge.status == "active")
            .count(),
        messages: world.leagues.rival_messages.len(),
        bankrupt_firms: world.leagues.bankrupt_firms.len(),
    };
    let news = EconomyNewsActivity {
        articles: world.world_events.articles.len(),
        wires: world.world_events.wires.len(),
        rumors: world.world_events.rumors.len(),
        gazette_issues: world.world_events.gazette_issues.len(),
        active_events: world.world_events.active_events(world.world_time_ms).len(),
        active_booms: world.world_events.active_booms.len(),
        pending_wire_events: world.world_events.pending_wire_events.len(),
        pending_bot_triggers: world.world_events.pending_bot_triggers.len(),
        daily_recaps: world.world_events.daily_recaps.len(),
        signals_retained: world.world_events.signals.signals.len(),
        signal_deliveries_pending: world.world_events.signals.deliveries.len(),
        signals_delivered_total: world.world_events.signals.delivered_count,
        signals_dropped_total: world.world_events.signals.dropped_count,
    };
    let game_demand = &world.bots.game_demand;
    let npc_games = EconomyNpcGamesActivity {
        last_tick: game_demand.last_tick,
        tick_actions: game_demand.tick_actions,
        metrics: game_demand.metrics.clone(),
    };
    let calendar = world.calendar_activity_view(world.world_time_ms);
    let seasonality = EconomySeasonalityMetrics {
        enabled: calendar.enabled,
        now_ms: calendar.now_ms,
        day_index: calendar.day_index,
        weekday_index: calendar.weekday_index,
        is_weekend: calendar.is_weekend,
        bucket_index: calendar.bucket_index,
        buckets_per_day: calendar.buckets_per_day,
        is_peak: calendar.is_peak,
        season_index: calendar.season_index,
        season_day: calendar.season_day,
        season_days: calendar.season_days,
        season_multiplier_bps: calendar.season_multiplier_bps,
        day_multiplier_bps: calendar.day_multiplier_bps,
        bucket_multiplier_bps: calendar.bucket_multiplier_bps,
        base_activity_multiplier_bps: calendar.base_activity_multiplier_bps,
        activity_multiplier_bps: calendar.activity_multiplier_bps,
        campaign_active: calendar.campaign_active,
        bursts_today: calendar.bursts_today,
        max_bursts_per_day: calendar.max_bursts_per_day,
        active_burst_reason: calendar.active_burst.as_ref().map(|b| b.reason.clone()),
        burst_actions_cap: calendar.burst_actions_cap,
        schedule_fingerprint: calendar.schedule_fingerprint.clone(),
    };
    let activity = EconomyActivityMetrics {
        rivalry,
        news,
        npc_games,
        seasonality,
    };

    // Runtime snapshot/latency/scheduler/deadlines.
    let persist = state.persistence_metrics();
    let compression_ratio_bps = if persist.last_serialized_bytes > 0 {
        i64::try_from(
            i128::from(persist.last_stored_bytes) * 10_000i128
                / i128::from(persist.last_serialized_bytes),
        )
        .unwrap_or(i64::MAX)
    } else {
        0
    };
    let snapshot = EconomySnapshotMetrics {
        schema_version: world.schema_version,
        codec_format_version: SNAPSHOT_FORMAT_VERSION,
        codec: "zstd",
        header_bytes: SNAPSHOT_HEADER_LEN,
        size_target_bytes: SNAPSHOT_SIZE_TARGET_BYTES,
        last_serialized_bytes: persist.last_serialized_bytes,
        last_stored_bytes: persist.last_stored_bytes,
        compression_ratio_bps,
        last_journal_delta_bytes: persist.last_journal_delta_bytes,
        last_journal_stored_bytes: persist.last_journal_stored_bytes,
        last_serialize_ms: persist.last_serialize_ms,
        last_store_save_ms: persist.last_store_save_ms,
        last_save_duration_ms: persist.last_save_duration_ms,
        full_snapshot_serializes: persist.full_snapshot_serializes,
        journal_attempted: persist.journal_attempted,
        journal_succeeded: persist.journal_succeeded,
        journal_failed: persist.journal_failed,
        journal_skipped_unchanged: persist.journal_skipped_unchanged,
        journal_delta_bytes_total: persist.journal_delta_bytes_total,
        save_attempted: persist.save_attempted,
        save_succeeded: persist.save_succeeded,
        save_failed: persist.save_failed,
        save_skipped_unchanged: persist.save_skipped_unchanged,
        save_skipped_stale: persist.save_skipped_stale,
        tick_persist_requests: persist.tick_persist_requests,
        tick_persist_coalesced: persist.tick_persist_coalesced,
        tick_persist_flushes: persist.tick_persist_flushes,
        last_save_success_ms: (persist.last_save_success_ms > 0)
            .then_some(persist.last_save_success_ms),
        last_save_failure_ms: (persist.last_save_failure_ms > 0)
            .then_some(persist.last_save_failure_ms),
    };
    let tick_perf = state.observability.metrics().tick_perf_metrics();
    let histograms = EconomyLatencyHistograms {
        tick_batch_total_ms: tick_perf.batch_total_ms,
        tick_wait_save_lock_ms: tick_perf.wait_save_lock_ms,
        tick_wait_world_lock_ms: tick_perf.wait_world_lock_ms,
        tick_work_ms: tick_perf.work_ms,
        ticks_per_batch: tick_perf.ticks_per_batch,
        tick_backlog_ticks: tick_perf.backlog_ticks,
        persist_save_lock_wait_ms: state.persistence_stats.save_lock_wait_histogram(),
        persist_serialize_ms: state.persistence_stats.serialize_histogram(),
        persist_store_save_ms: state.persistence_stats.store_save_histogram(),
        persist_total_ms: state.persistence_stats.save_total_histogram(),
    };
    let latency = EconomyLatencyMetrics {
        tick: state.observability.metrics().tick_latency_metrics(),
        commit_last_ms: persist.last_commit_latency_ms,
        commit_max_ms: persist.max_commit_latency_ms,
        save_last_ms: persist.last_save_duration_ms,
        serialize_last_ms: persist.last_serialize_ms,
        histograms,
    };
    let scheduler_counters: BotSchedulerCounters = world.bot_scheduler_counters();
    let scheduler_stats = world.bot_scheduler_last_tick_stats().clone();
    let scheduler_metrics = world.bot_scheduler_metrics();
    let by_venue = BotVenue::ALL
        .iter()
        .map(|venue| {
            (
                venue.as_str().to_string(),
                scheduler_metrics.venue_totals(*venue),
            )
        })
        .collect::<BTreeMap<String, BotActivityCounters>>();
    let scheduler = EconomySchedulerMetrics {
        counters: scheduler_counters,
        active_agents: world.bot_scheduler_active_count(),
        by_venue,
        last_tick: world.bots.last_tick_index,
        last_tick_total_actions: scheduler_stats.total_actions,
        last_tick_effective_actions_per_tick: scheduler_stats.effective_actions_per_tick,
        last_tick_fairness_overdue_agents: scheduler_stats.fairness_overdue_agents,
        last_tick_fairness_overdue_served: scheduler_stats.fairness_overdue_served,
        last_tick_fairness_window_violations: scheduler_stats.fairness_window_violations,
        last_tick_starvation_late_skips: scheduler_stats.starvation_late_skips,
        last_tick_calendar_activity_multiplier_bps: scheduler_stats
            .calendar_activity_multiplier_bps,
        last_tick_calendar_season_index: scheduler_stats.calendar_season_index,
        last_tick_calendar_burst_active: scheduler_stats.calendar_burst_active,
    };
    let deadline_state = world.deadline_metrics();
    let last_deadline_tick = world.deadline_last_tick_stats();
    let scheduler_config = &world.rules.simulation.scheduler;
    let deadlines = EconomyDeadlinesMetrics {
        ticks: deadline_state.ticks,
        stage_runs: deadline_state.stage_runs,
        late_skips: deadline_state.late_skips,
        missed_stage_ticks: deadline_state.missed_stage_ticks,
        last_tick_index: deadline_state.last_tick_index,
        stage_last_tick: deadline_state.stage_last_tick.clone(),
        last_tick_stages: last_deadline_tick.stages.clone(),
        last_tick_deadline_ms: last_deadline_tick.tick_deadline_ms,
        tick_deadline_ms: scheduler_config.tick_deadline_ms,
        catchup_deadline_ms: scheduler_config.catchup_deadline_ms,
        max_catchup_ticks_per_batch: scheduler_config.max_catchup_ticks_per_batch,
        fairness_window_ticks: scheduler_config.fairness_window_ticks,
    };
    let runtime = EconomyRuntimeMetrics {
        snapshot,
        latency,
        scheduler,
        deadlines,
    };

    // Alerts.
    let thresholds = EconomyAlertThresholds {
        conservation_residual_cents: 0,
        gini_bps_warn: ALERT_GINI_BPS_WARN,
        snapshot_stored_bytes_warn: ALERT_SNAPSHOT_STORED_BYTES_WARN,
        scheduler_starvation_bps_warn: ALERT_SCHEDULER_STARVATION_BPS_WARN,
        scheduler_min_actions: ALERT_SCHEDULER_MIN_ACTIONS,
        avg_spread_bps_warn: ALERT_AVG_SPREAD_BPS_WARN,
        deadline_skips_warn: ALERT_DEADLINE_SKIPS_WARN,
        save_failure_total_warn: ALERT_SAVE_FAILURE_TOTAL_WARN,
    };
    let mut alert_items: Vec<EconomyAlert> = Vec::new();
    if !conservation_ok {
        alert_items.push(EconomyAlert {
            code: "conservation_residual",
            severity: "critical",
            metric: "conservation_residual_cents",
            observed: supply.conservation_residual_cents,
            threshold: 0,
            message: "Total wallet cash differs from tracked external net inflow.",
        });
    }
    if wealth.gini_bps > ALERT_GINI_BPS_WARN {
        alert_items.push(EconomyAlert {
            code: "wealth_gini_high",
            severity: "warning",
            metric: "gini_bps",
            observed: wealth.gini_bps,
            threshold: ALERT_GINI_BPS_WARN,
            message: "Wealth concentration exceeds the configured Gini threshold.",
        });
    }
    if persist.last_stored_bytes > ALERT_SNAPSHOT_STORED_BYTES_WARN {
        alert_items.push(EconomyAlert {
            code: "snapshot_size_high",
            severity: "warning",
            metric: "last_stored_bytes",
            observed: i64::try_from(persist.last_stored_bytes).unwrap_or(i64::MAX),
            threshold: i64::try_from(ALERT_SNAPSHOT_STORED_BYTES_WARN).unwrap_or(i64::MAX),
            message: "Stored snapshot envelope exceeds the configured size target.",
        });
    }
    let starvation_bps = if scheduler_counters.total_actions >= ALERT_SCHEDULER_MIN_ACTIONS {
        mul_div_i64(
            i64::try_from(scheduler_counters.starved).unwrap_or(i64::MAX),
            10_000,
            i64::try_from(scheduler_counters.total_actions)
                .unwrap_or(i64::MAX)
                .max(1),
        )
    } else {
        0
    };
    if starvation_bps > ALERT_SCHEDULER_STARVATION_BPS_WARN {
        alert_items.push(EconomyAlert {
            code: "scheduler_starvation_high",
            severity: "warning",
            metric: "scheduler_starvation_bps",
            observed: starvation_bps,
            threshold: ALERT_SCHEDULER_STARVATION_BPS_WARN,
            message: "Scheduler starvation share exceeds the configured threshold.",
        });
    }
    if regime.avg_spread_bps > ALERT_AVG_SPREAD_BPS_WARN {
        alert_items.push(EconomyAlert {
            code: "market_spread_wide",
            severity: "warning",
            metric: "avg_spread_bps",
            observed: regime.avg_spread_bps,
            threshold: ALERT_AVG_SPREAD_BPS_WARN,
            message: "Market average spread exceeds the configured threshold.",
        });
    }
    let deadline_skips = deadline_state
        .late_skips
        .saturating_add(deadline_state.missed_stage_ticks);
    if deadline_skips >= ALERT_DEADLINE_SKIPS_WARN {
        alert_items.push(EconomyAlert {
            code: "deadline_pipeline_skips",
            severity: "warning",
            metric: "deadline_skips",
            observed: i64::try_from(deadline_skips).unwrap_or(i64::MAX),
            threshold: i64::try_from(ALERT_DEADLINE_SKIPS_WARN).unwrap_or(i64::MAX),
            message: "Deadline pipeline observed late or missed stage ticks.",
        });
    }
    let tick_latency = state.observability.metrics().tick_latency_metrics();
    if tick_latency.batches_total > 0 && tick_latency.max_ms > scheduler_config.tick_deadline_ms {
        alert_items.push(EconomyAlert {
            code: "tick_deadline_exceeded",
            severity: "warning",
            metric: "tick_latency_max_ms",
            observed: i64::try_from(tick_latency.max_ms).unwrap_or(i64::MAX),
            threshold: i64::try_from(scheduler_config.tick_deadline_ms).unwrap_or(i64::MAX),
            message: "Observed tick batch latency exceeded the configured soft deadline.",
        });
    }
    if persist.save_failed >= ALERT_SAVE_FAILURE_TOTAL_WARN {
        alert_items.push(EconomyAlert {
            code: "persistence_save_failed",
            severity: "warning",
            metric: "save_failed",
            observed: i64::try_from(persist.save_failed).unwrap_or(i64::MAX),
            threshold: i64::try_from(ALERT_SAVE_FAILURE_TOTAL_WARN).unwrap_or(i64::MAX),
            message: "Snapshot persistence recorded failed save attempts.",
        });
    }
    alert_items.sort_by_key(|alert| alert.code);
    let alerts = EconomyAlertsMetrics {
        thresholds,
        items: alert_items,
    };

    OperatorEconomyMetricsSnapshot {
        population,
        money: crate::dto::EconomyMoneyMetrics {
            conservation_ok,
            supply,
        },
        fees,
        wealth,
        venues,
        market_quality,
        supply: supply_float,
        activity,
        runtime,
        alerts,
    }
}

fn parse_ledger_filters(
    query: &BTreeMap<String, String>,
) -> Result<(Option<LedgerKind>, Option<Wallet>), ApiError> {
    let kind = match parse_filter_query(query, "kind", MAX_FILTER_QUERY_BYTES)? {
        Some(raw) => Some(LedgerKind::from_key(raw.trim()).ok_or_else(|| {
            ApiError::bad_request("invalid_request", "invalid `kind` ledger filter")
        })?),
        None => None,
    };
    let wallet = match parse_filter_query(query, "wallet", 16)? {
        Some(raw) => match raw.trim() {
            "market" => Some(Wallet::Market),
            "vault" => Some(Wallet::Vault),
            _ => {
                return Err(ApiError::bad_request(
                    "invalid_request",
                    "`wallet` must be `market` or `vault`",
                ));
            }
        },
        None => None,
    };
    Ok((kind, wallet))
}

fn ledger_entry_view(
    world: &World,
    entry: &LedgerEntry,
    include_profile: bool,
) -> EconomyLedgerEntryView {
    let (profile_id, profile_name) = if include_profile {
        (
            Some(entry.profile_id.clone()),
            world
                .profile(&entry.profile_id)
                .map(|profile| profile.name.clone()),
        )
    } else {
        (None, None)
    };
    EconomyLedgerEntryView {
        id: entry.id,
        at_ms: entry.at_ms,
        world_time_ms: entry.world_time_ms,
        wallet: entry.wallet,
        amount_cents: entry.amount_cents,
        balance_after_cents: entry.balance_after_cents,
        kind: serde_json::to_value(entry.kind)
            .ok()
            .and_then(|value| value.as_str().map(str::to_string))
            .unwrap_or_else(|| "other".to_string()),
        note: entry.note.clone(),
        counterparty: entry.counterparty_label.clone(),
        profile_id,
        profile_name,
    }
}

/// `GET /api/me/economy/ledger` — session-scoped, redacted own ledger entries
/// with cursor pagination and kind/wallet filters. Never exposes raw
/// references, other profiles' entries or session secrets.
///
/// # Errors
///
/// Returns authentication or validation API errors.
pub async fn player_ledger(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(query): Query<BTreeMap<String, String>>,
) -> Result<Json<EconomyLedgerResponse>, ApiError> {
    let claims = mutation_claims(&state, &headers)?;
    let (kind, wallet) = parse_ledger_filters(&query)?;
    let world = state.world.lock().await;
    let owner = verified_read_owner(&world, &claims)?;
    let mut entries: Vec<EconomyLedgerEntryView> = world
        .ledger
        .iter()
        .filter(|entry| entry.profile_id == owner)
        .filter(|entry| kind.is_none_or(|kind| entry.kind == kind))
        .filter(|entry| wallet.is_none_or(|wallet| entry.wallet == wallet))
        .map(|entry| ledger_entry_view(&world, entry, false))
        .collect();
    entries.sort_by_key(|entry| std::cmp::Reverse(entry.id));
    let page = paginate_query(entries, &query, 50, 200)?;
    let has_more = page.next_cursor.is_some();
    Ok(Json(EconomyLedgerResponse {
        revision: world.revision,
        world_time_ms: world.world_time_ms,
        profile_id: Some(owner),
        items: page.items,
        total: page.total,
        limit: page.limit,
        next_cursor: page.next_cursor,
        has_more,
    }))
}

/// `GET /api/operator/economy/ledger` — operator-only full ledger view with
/// profile-id filtering, kind/wallet filters and cursor pagination. No
/// session cookies, secrets or raw ledger references are returned.
///
/// # Errors
///
/// Returns validation API errors.
pub async fn operator_ledger(
    State(state): State<AppState>,
    Query(query): Query<BTreeMap<String, String>>,
) -> Result<Json<EconomyLedgerResponse>, ApiError> {
    let (kind, wallet) = parse_ledger_filters(&query)?;
    let profile_filter = parse_filter_query(&query, "profile_id", 64)?;
    let world = state.world.lock().await;
    let mut entries: Vec<EconomyLedgerEntryView> = world
        .ledger
        .iter()
        .filter(|entry| {
            profile_filter
                .as_deref()
                .is_none_or(|profile| entry.profile_id == profile)
        })
        .filter(|entry| kind.is_none_or(|kind| entry.kind == kind))
        .filter(|entry| wallet.is_none_or(|wallet| entry.wallet == wallet))
        .map(|entry| ledger_entry_view(&world, entry, true))
        .collect();
    entries.sort_by_key(|entry| std::cmp::Reverse(entry.id));
    let page = paginate_query(entries, &query, 50, 200)?;
    let has_more = page.next_cursor.is_some();
    Ok(Json(EconomyLedgerResponse {
        revision: world.revision,
        world_time_ms: world.world_time_ms,
        profile_id: None,
        items: page.items,
        total: page.total,
        limit: page.limit,
        next_cursor: page.next_cursor,
        has_more,
    }))
}

fn mul_div_i64(value: i64, scale: i64, divisor: i64) -> i64 {
    if divisor <= 0 {
        return 0;
    }
    i64::try_from(i128::from(value) * i128::from(scale) / i128::from(divisor)).unwrap_or(i64::MAX)
}

fn percentile(sorted: &[i64], pct: usize) -> i64 {
    if sorted.is_empty() {
        return 0;
    }
    let rank = (pct.saturating_mul(sorted.len())).div_ceil(100).max(1);
    sorted[(rank - 1).min(sorted.len() - 1)]
}

#[allow(clippy::too_many_lines, clippy::similar_names)]
fn compute_wealth(
    profiles: usize,
    agents: usize,
    rows: &[(i64, i64, i64)],
) -> EconomyWealthMetrics {
    let participants = rows.len();
    if participants == 0 {
        return EconomyWealthMetrics {
            participants: 0,
            profiles,
            agents,
            total_net_worth_cents: 0,
            mean_net_worth_cents: 0,
            min_net_worth_cents: 0,
            p10_net_worth_cents: 0,
            p25_net_worth_cents: 0,
            p50_net_worth_cents: 0,
            p75_net_worth_cents: 0,
            p90_net_worth_cents: 0,
            p99_net_worth_cents: 0,
            max_net_worth_cents: 0,
            gini_bps: 0,
            top_1_share_bps: 0,
            top_10_share_bps: 0,
            total_realized_pnl_cents: 0,
            total_unrealized_pnl_cents: 0,
            mean_realized_pnl_cents: 0,
            profitable_count: 0,
            losing_count: 0,
        };
    }
    let total_net_worth_cents = rows
        .iter()
        .map(|(worth, _, _)| *worth)
        .fold(0i64, i64::saturating_add);
    let total_realized_pnl_cents = rows
        .iter()
        .map(|(_, realized, _)| *realized)
        .fold(0i64, i64::saturating_add);
    let total_unrealized_pnl_cents = rows
        .iter()
        .map(|(_, _, unrealized)| *unrealized)
        .fold(0i64, i64::saturating_add);
    let n = i64::try_from(participants).unwrap_or(i64::MAX).max(1);
    let mean_net_worth_cents = total_net_worth_cents / n;
    let mean_realized_pnl_cents = total_realized_pnl_cents / n;
    let min_net_worth_cents = rows.iter().map(|(worth, _, _)| *worth).min().unwrap_or(0);
    let max_net_worth_cents = rows.iter().map(|(worth, _, _)| *worth).max().unwrap_or(0);
    let profitable_count = rows.iter().filter(|(_, realized, _)| *realized > 0).count();
    let losing_count = rows.iter().filter(|(_, realized, _)| *realized < 0).count();

    let mut sorted: Vec<i64> = rows.iter().map(|(worth, _, _)| (*worth).max(0)).collect();
    sorted.sort_unstable();
    let positive_sum = sorted.iter().map(|value| i128::from(*value)).sum::<i128>();
    let gini_bps = if positive_sum > 0 {
        let mut numerator = 0i128;
        let count = i128::try_from(sorted.len()).unwrap_or(i128::MAX);
        for (index, value) in sorted.iter().enumerate() {
            let i = i128::try_from(index).unwrap_or(0);
            let coefficient = 2 * i - count + 1;
            numerator = numerator.saturating_add(coefficient * i128::from(*value));
        }
        i64::try_from(numerator.saturating_mul(10_000) / (count * positive_sum))
            .unwrap_or(0)
            .clamp(0, 10_000)
    } else {
        0
    };
    let top_1_share_bps = share_bps(&sorted, 1, positive_sum);
    let top_count = sorted.len().div_ceil(10).max(1);
    let top_10_share_bps = share_bps(&sorted, top_count, positive_sum);

    EconomyWealthMetrics {
        participants,
        profiles,
        agents,
        total_net_worth_cents,
        mean_net_worth_cents,
        min_net_worth_cents,
        p10_net_worth_cents: percentile(&sorted, 10),
        p25_net_worth_cents: percentile(&sorted, 25),
        p50_net_worth_cents: percentile(&sorted, 50),
        p75_net_worth_cents: percentile(&sorted, 75),
        p90_net_worth_cents: percentile(&sorted, 90),
        p99_net_worth_cents: percentile(&sorted, 99),
        max_net_worth_cents,
        gini_bps,
        top_1_share_bps,
        top_10_share_bps,
        total_realized_pnl_cents,
        total_unrealized_pnl_cents,
        mean_realized_pnl_cents,
        profitable_count,
        losing_count,
    }
}

fn share_bps(sorted: &[i64], top_count: usize, total: i128) -> i64 {
    if total <= 0 || sorted.is_empty() {
        return 0;
    }
    let keep = top_count.clamp(1, sorted.len());
    let top_sum: i128 = sorted
        .iter()
        .rev()
        .take(keep)
        .map(|value| i128::from(*value))
        .sum();
    i64::try_from(top_sum.saturating_mul(10_000) / total)
        .unwrap_or(0)
        .clamp(0, 10_000)
}

/// `POST /api/operator/economy/pause` — operator pause/resume with typed
/// confirmation and idempotency. Paused worlds stop wall-clock tick advance,
/// offline catch-up and idle timeout while reads remain safe.
///
/// # Errors
///
/// Returns confirmation, conflict, persistence or validation API errors.
#[allow(clippy::too_many_lines)]
pub async fn pause(
    State(state): State<AppState>,
    headers: HeaderMap,
    ApiJson(request): ApiJson<PauseEconomyRequest>,
) -> Result<Response, ApiError> {
    let expected = if request.paused { "PAUSE" } else { "RESUME" };
    if request.confirm != expected {
        return Err(ApiError::bad_request(
            "confirmation_required",
            format!("Body must include {{\"confirm\":\"{expected}\"}}"),
        ));
    }
    let key = idempotency_key(&headers)?;
    let request_hash = request_hash(&request)?;
    let paused = request.paused;
    let commit = state
        .commit_idempotent_mutation(
            "operator",
            "operator.economy.pause",
            key.as_deref(),
            request_hash,
            StatusCode::OK,
            |_world| Ok(()),
            |world| {
                if world.catchup_in_progress() {
                    return Err(ApiError::new(
                        StatusCode::CONFLICT,
                        "catching_up",
                        "Cannot change economy pause while catch-up is in progress",
                    ));
                }
                let changed = world.operator_paused != paused;
                let now = now_ms();
                world.operator_paused = paused;
                world.last_clock_real_ms = world.last_clock_real_ms.max(now);
                if let Some(session) = world.active_session.as_mut() {
                    session.last_heartbeat_ms = now;
                }
                world.revision = world.revision.saturating_add(1);
                Ok((paused, changed))
            },
            |(paused, changed), revision, world_time_ms| {
                response_value(&PauseEconomyResponse {
                    revision,
                    world_time_ms,
                    paused,
                    changed,
                })
            },
        )
        .await?;
    let replayed = commit.replayed;
    let revision = commit.revision;
    let world_time_ms = commit.world_time_ms;
    let changed = commit.body["changed"].as_bool().unwrap_or(false);
    if !replayed {
        info!(
            paused,
            changed, revision, "operator economy pause control applied"
        );
        state.broadcast(json!({
            "type": "revision",
            "revision": revision,
            "world_time_ms": world_time_ms,
            "reason": "operator_economy_pause",
            "paused": paused,
            "changed": changed,
        }));
    }
    Ok(into_http_response(commit))
}

/// `POST /api/operator/economy/step` — bounded manual tick step while paused.
///
/// # Errors
///
/// Returns confirmation, validation, paused-required, catch-up, persistence
/// or validation API errors.
pub async fn step(
    State(state): State<AppState>,
    headers: HeaderMap,
    ApiJson(request): ApiJson<StepEconomyRequest>,
) -> Result<Response, ApiError> {
    if request.confirm != "STEP" {
        return Err(ApiError::bad_request(
            "confirmation_required",
            "Body must include {\"confirm\":\"STEP\"}",
        ));
    }
    if request.ticks == 0 || request.ticks > MAX_OPERATOR_STEP_TICKS {
        return Err(ApiError::bad_request(
            "invalid_ticks",
            format!("ticks must be between 1 and {MAX_OPERATOR_STEP_TICKS}"),
        ));
    }
    let key = idempotency_key(&headers)?;
    let request_hash = request_hash(&request)?;
    let ticks = request.ticks;
    let tick_stats: Arc<std::sync::Mutex<Option<(std::time::Duration, u64)>>> =
        Arc::new(std::sync::Mutex::new(None));
    let tick_stats_apply = Arc::clone(&tick_stats);
    let commit = state
        .commit_idempotent_mutation(
            "operator",
            "operator.economy.step",
            key.as_deref(),
            request_hash,
            StatusCode::OK,
            |_world| Ok(()),
            |world| {
                if world.catchup_in_progress() {
                    return Err(ApiError::new(
                        StatusCode::CONFLICT,
                        "catching_up",
                        "Cannot step ticks while catch-up is in progress",
                    ));
                }
                if !world.operator_paused {
                    return Err(ApiError::new(
                        StatusCode::CONFLICT,
                        "paused_required",
                        "Pause the world before stepping ticks",
                    ));
                }
                let now = now_ms();
                let tick_start = Instant::now();
                let summary = world.advance_ticks(ticks);
                let tick_elapsed = tick_start.elapsed();
                *tick_stats_apply
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner) =
                    Some((tick_elapsed, summary.ticks));
                world.last_clock_real_ms = world.last_clock_real_ms.max(now);
                if let Some(session) = world.active_session.as_mut() {
                    session.last_heartbeat_ms = now;
                }
                Ok((summary.ticks, world.ticks_processed, world.operator_paused))
            },
            |(advanced, ticks_processed, paused), revision, world_time_ms| {
                response_value(&StepEconomyResponse {
                    revision,
                    world_time_ms,
                    ticks: advanced,
                    ticks_processed,
                    paused,
                })
            },
        )
        .await?;
    if !commit.replayed {
        if let Some((elapsed, advanced)) = tick_stats
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .take()
        {
            state
                .observability
                .metrics()
                .record_tick_latency(elapsed, advanced);
        }
        let advanced = commit.body["ticks"].as_u64().unwrap_or(0);
        info!(
            ticks = advanced,
            revision = commit.revision,
            "operator economy step control applied"
        );
        state.broadcast(json!({
            "type": "tick",
            "revision": commit.revision,
            "world_time_ms": commit.world_time_ms,
            "ticks": advanced,
            "reason": "operator_economy_step",
            "paused": true,
        }));
    }
    Ok(into_http_response(commit))
}

#[derive(Debug)]
struct PopulationOutcome {
    mode: String,
    stress: bool,
    before: usize,
    after: usize,
    by_archetype: BTreeMap<String, usize>,
}

/// `POST /api/operator/economy/population` — T28a-bounded seed/scale control.
///
/// # Errors
///
/// Returns confirmation, validation, population-state, catch-up, persistence
/// or validation API errors.
#[allow(clippy::too_many_lines)]
pub async fn population(
    State(state): State<AppState>,
    headers: HeaderMap,
    ApiJson(request): ApiJson<PopulationControlRequest>,
) -> Result<Response, ApiError> {
    let mode = request.mode.trim().to_ascii_lowercase();
    let expected = match mode.as_str() {
        "seed" => "SEED",
        "scale" => "SCALE",
        _ => {
            return Err(ApiError::bad_request(
                "invalid_request",
                "mode must be `seed` or `scale`",
            ));
        }
    };
    if request.confirm != expected {
        return Err(ApiError::bad_request(
            "confirmation_required",
            format!("Body must include {{\"confirm\":\"{expected}\"}}"),
        ));
    }
    if mode == "scale" && request.stress {
        return Err(ApiError::bad_request(
            "invalid_request",
            "stress scaling is only supported for seed mode",
        ));
    }
    let key = idempotency_key(&headers)?;
    let request_hash = request_hash(&request)?;
    let stress = request.stress;
    let commit = state
        .commit_idempotent_mutation(
            "operator",
            "operator.economy.population",
            key.as_deref(),
            request_hash,
            StatusCode::OK,
            |_world| Ok(()),
            |world| {
                if world.catchup_in_progress() {
                    return Err(ApiError::new(
                        StatusCode::CONFLICT,
                        "catching_up",
                        "Cannot change population while catch-up is in progress",
                    ));
                }
                let pop = &world.rules.simulation.population;
                if !pop.enabled {
                    return Err(ApiError::new(
                        StatusCode::CONFLICT,
                        "population_disabled",
                        "simulation.population.enabled is false for this world",
                    ));
                }
                if mode == "seed" && world.bots.initialized {
                    return Err(ApiError::new(
                        StatusCode::CONFLICT,
                        "population_already_initialized",
                        "Agent population is already initialized; use scale or guarded world reset",
                    ));
                }
                if mode == "scale" && !world.bots.initialized {
                    return Err(ApiError::new(
                        StatusCode::CONFLICT,
                        "population_not_initialized",
                        "Seed the agent population before scaling it",
                    ));
                }
                engine::sim::bots::try_population_targets(pop, mode == "seed" && stress).map_err(
                    |err| {
                        ApiError::bad_request(
                            "invalid_request",
                            format!("population configuration is invalid: {err}"),
                        )
                    },
                )?;
                let before = world.active_agent_count();
                let now = now_ms();
                if mode == "seed" {
                    if !world.initialize_agent_population(now, stress) {
                        return Err(ApiError::new(
                            StatusCode::CONFLICT,
                            "population_already_initialized",
                            "Agent population could not be seeded in its current state",
                        ));
                    }
                } else {
                    let _ = world.replenish_population(now);
                }
                world.revision = world.revision.saturating_add(1);
                let after = world.active_agent_count();
                Ok(PopulationOutcome {
                    mode: mode.clone(),
                    stress,
                    before,
                    after,
                    by_archetype: world.active_agent_band_counts(),
                })
            },
            |outcome, revision, world_time_ms| {
                response_value(&PopulationControlResponse {
                    revision,
                    world_time_ms,
                    mode: outcome.mode,
                    stress: outcome.stress,
                    active_agents_before: outcome.before,
                    active_agents_after: outcome.after,
                    active_delta: outcome.after.saturating_sub(outcome.before),
                    by_archetype: outcome.by_archetype,
                    warning: POPULATION_WARNING.to_string(),
                })
            },
        )
        .await?;
    if !commit.replayed {
        let delta = commit.body["active_delta"].as_u64().unwrap_or(0);
        info!(
            mode = %request.mode,
            stress,
            active_delta = delta,
            revision = commit.revision,
            "operator economy population control applied"
        );
        state.broadcast(json!({
            "type": "revision",
            "revision": commit.revision,
            "world_time_ms": commit.world_time_ms,
            "reason": "operator_economy_population",
            "mode": request.mode,
            "active_delta": delta,
        }));
    }
    Ok(into_http_response(commit))
}

#[cfg(test)]
mod tests {
    use super::{compute_wealth, percentile};

    #[test]
    fn wealth_gini_and_percentiles_are_deterministic_integer_bps() {
        let rows = [(0, 0, 0), (100, 10, -5), (200, 20, 5), (300, -1, 0)];
        let wealth = compute_wealth(2, 2, &rows);
        assert_eq!(wealth.participants, 4);
        assert_eq!(wealth.total_net_worth_cents, 600);
        assert_eq!(wealth.mean_net_worth_cents, 150);
        assert_eq!(wealth.p50_net_worth_cents, 100);
        assert_eq!(wealth.p99_net_worth_cents, 300);
        // Sorted [0,100,200,300]: Gini numerator = -3*0 -1*100 +1*200 +3*300 = 1000;
        // 1000 / (4 * 600) = 0.4166 -> 4166 bps.
        assert_eq!(wealth.gini_bps, 4166);
        assert_eq!(wealth.top_1_share_bps, 5000);
        assert_eq!(wealth.top_10_share_bps, 5000);
        assert_eq!(wealth.profitable_count, 2);
        assert_eq!(wealth.losing_count, 1);
        assert_eq!(percentile(&[], 50), 0);
        assert_eq!(percentile(&[5], 90), 5);
    }
}
