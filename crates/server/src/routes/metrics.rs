//! Public read-only `GET /api/metrics`.

use std::sync::atomic::Ordering;

use axum::Json;
use axum::extract::State;

use crate::dto::{MetricsResponse, PersistenceMetrics, ProjectionMetrics, WorldMetrics};
use crate::runtime::StoreMode;
use crate::state::{AppState, now_ms};

/// Bounded public metrics snapshot: process uptime/build version, world
/// scalars (no profile data), persistence counters, HTTP counters and SSE
/// hub stats. Reads world scalars under a short lock and releases it before
/// building the response.
pub async fn metrics(State(state): State<AppState>) -> Json<MetricsResponse> {
    let now = now_ms();
    let world = {
        let world = state.world.lock().await;
        let active_session = world.active_session.as_ref();
        WorldMetrics {
            revision: world.revision,
            world_time_ms: world.world_time_ms,
            ticks_processed: world.ticks_processed,
            active_session: active_session.is_some(),
            speed: active_session.map_or(1, |session| session.speed),
            catching_up: active_session.is_some_and(|session| session.catching_up),
            active_profiles: world.active_profile_count(),
            active_booms: world.world_events.active_booms.len(),
            active_campaigns: world
                .vault
                .promo_campaigns
                .iter()
                .filter(|campaign| campaign.window_active(world.world_time_ms))
                .count(),
            active_promos: world.vault_active_promo_count(world.world_time_ms),
            bots: world.bots.bots.len(),
        }
    };
    let store = match state.store_mode() {
        StoreMode::Postgres => "postgres",
        StoreMode::Memory => "memory",
    };
    let observability = &state.observability;
    let metrics = observability.metrics();
    let started_at_ms = observability.started_at_ms();
    let persist = state.persistence_metrics();
    Json(MetricsResponse {
        status: "ok",
        version: state.version,
        started_at_ms,
        uptime_ms: now.saturating_sub(started_at_ms),
        http: metrics.http_metrics(),
        world,
        persistence: PersistenceMetrics {
            store,
            last_saved_revision: state.last_saved_revision.load(Ordering::SeqCst),
            save_success_total: persist.save_succeeded,
            save_failure_total: persist.save_failed,
            last_save_duration_ms: persist.last_save_duration_ms,
            last_save_success_ms: (persist.last_save_success_ms > 0)
                .then_some(persist.last_save_success_ms),
            last_save_failure_ms: (persist.last_save_failure_ms > 0)
                .then_some(persist.last_save_failure_ms),
            world_lock_wait_ms_last: persist.last_world_lock_wait_ms,
            world_lock_wait_ms_max: persist.max_world_lock_wait_ms,
            save_attempted: persist.save_attempted,
            save_succeeded: persist.save_succeeded,
            save_failed: persist.save_failed,
            save_skipped_unchanged: persist.save_skipped_unchanged,
            save_skipped_stale: persist.save_skipped_stale,
            tick_persist_requests: persist.tick_persist_requests,
            tick_persist_coalesced: persist.tick_persist_coalesced,
            tick_persist_flushes: persist.tick_persist_flushes,
            last_serialize_ms: persist.last_serialize_ms,
            last_store_save_ms: persist.last_store_save_ms,
            last_serialized_bytes: persist.last_serialized_bytes,
            last_stored_bytes: persist.last_stored_bytes,
            last_save_lock_wait_ms: persist.last_save_lock_wait_ms,
            max_save_lock_wait_ms: persist.max_save_lock_wait_ms,
            last_world_lock_wait_ms: persist.last_world_lock_wait_ms,
            max_world_lock_wait_ms: persist.max_world_lock_wait_ms,
            last_world_lock_hold_ms: persist.last_world_lock_hold_ms,
            max_world_lock_hold_ms: persist.max_world_lock_hold_ms,
        },
        sse: metrics.sse_metrics(
            state.event_hub.subscriber_count(),
            state.event_hub.connections_total(),
            state.event_hub.resyncs_total(),
            state.event_hub.replayed_events_total(),
            state.event_hub.coalesced_events_total(),
        ),
        client_errors: metrics.client_error_metrics(),
        read_model_builds: state.read_model_builds.load(Ordering::Relaxed),
        projection: {
            let snapshot = state.projection_metrics();
            ProjectionMetrics {
                cache_hits: snapshot.hits,
                cache_misses: snapshot.misses,
                builds: snapshot.builds,
                evictions: snapshot.evictions,
                invalidations: snapshot.invalidations,
                serializations: snapshot.serializations,
                bytes_serialized: snapshot.bytes_serialized,
                entries: snapshot.entries,
                cached_bytes: snapshot.cached_bytes,
            }
        },
    })
}
