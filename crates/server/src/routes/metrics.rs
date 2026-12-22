//! Public read-only `GET /api/metrics`.

use std::sync::atomic::Ordering;

use axum::Json;
use axum::extract::State;

use crate::dto::{MetricsResponse, WorldMetrics};
use crate::state::{AppState, now_ms};

/// Bounded public metrics snapshot: process uptime/build version, world
/// scalars (no profile data), persistence counters, HTTP counters and SSE
/// stats. Reads world scalars under a short lock and releases it before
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
    let store = if state.db.is_some() {
        "postgres"
    } else {
        "memory"
    };
    let observability = &state.observability;
    let metrics = observability.metrics();
    let started_at_ms = observability.started_at_ms();
    Json(MetricsResponse {
        status: "ok",
        version: state.version,
        started_at_ms,
        uptime_ms: now.saturating_sub(started_at_ms),
        http: metrics.http_metrics(),
        world,
        persistence: metrics
            .persistence_metrics(state.last_saved_revision.load(Ordering::SeqCst), store),
        sse: metrics.sse_metrics(state.events.receiver_count()),
        client_errors: metrics.client_error_metrics(),
    })
}
