//! Public T56 realism read routes: sponsorship/negotiation/auction/prediction
//! overview and public analyst forecast track records with rumor cycles.
//! Both routes are read-only and return disabled/empty views without mutating
//! state when `simulation.realism.enabled` is false.

use axum::Json;
use axum::Router;
use axum::extract::State;
use axum::routing::get;
use engine::market_events::MarketEventView;
use engine::realism::{
    AnalystTrackRecordView, AnalystTrackRecordsView, AuctionStrategyEvent, NegotiationView,
    PredictionDepthView, RumorCycleRecord, SponsorContractView, SponsorStoryView,
};
use engine::sim::forecast::ForecastMetrics;
use serde::Serialize;

use crate::state::AppState;

/// Response envelope for `GET /api/realism/overview`.
#[derive(Debug, Clone, Serialize)]
pub struct RealismOverviewResponse {
    pub enabled: bool,
    pub sponsor_contracts: Vec<SponsorContractView>,
    pub sponsor_stories: Vec<SponsorStoryView>,
    pub total_sponsor_paid_cents: i64,
    pub total_external_sponsor_cents: i64,
    pub track_records: AnalystTrackRecordsView,
    pub rumor_cycles: Vec<RumorCycleRecord>,
    pub negotiations: Vec<NegotiationView>,
    pub negotiation_rounds: u64,
    pub auction_events: Vec<AuctionStrategyEvent>,
    pub prediction_depth: PredictionDepthView,
    pub revision: u64,
    pub world_time_ms: i64,
}

/// Response envelope for `GET /api/analyst/track-records`.
#[derive(Debug, Clone, Serialize)]
pub struct AnalystTrackRecordsResponse {
    pub enabled: bool,
    pub records: Vec<AnalystTrackRecordView>,
    pub metrics: ForecastMetrics,
    pub rumor_cycles: Vec<RumorCycleRecord>,
    pub revision: u64,
    pub world_time_ms: i64,
}

/// Response envelope for `GET /api/event-markets`.
#[derive(Debug, Clone, Serialize)]
pub struct MarketEventsResponse {
    pub enabled: bool,
    pub scheduled: Vec<MarketEventView>,
    pub history: Vec<MarketEventView>,
    pub total_scheduled: u64,
    pub total_resolved: u64,
    pub total_yes: u64,
    pub total_no: u64,
    pub effects_applied_count: u64,
    pub revision: u64,
    pub world_time_ms: i64,
}

/// Realism/analyst/event-market sub-router (paths relative to `/api`).
pub fn router() -> Router<AppState> {
    Router::new()
        .route("/realism/overview", get(overview))
        .route("/analyst/track-records", get(track_records))
        .route("/event-markets", get(event_markets))
}

async fn overview(State(state): State<AppState>) -> Json<RealismOverviewResponse> {
    let world = state.world.lock().await;
    let view = world.realism_view();
    Json(RealismOverviewResponse {
        enabled: view.enabled,
        sponsor_contracts: view.sponsor_contracts,
        sponsor_stories: view.sponsor_stories,
        total_sponsor_paid_cents: view.total_sponsor_paid_cents,
        total_external_sponsor_cents: view.total_external_sponsor_cents,
        track_records: view.track_records,
        rumor_cycles: view.rumor_cycles,
        negotiations: view.negotiations,
        negotiation_rounds: view.negotiation_rounds,
        auction_events: view.auction_events,
        prediction_depth: view.prediction_depth,
        revision: world.revision,
        world_time_ms: world.world_time_ms,
    })
}

async fn track_records(State(state): State<AppState>) -> Json<AnalystTrackRecordsResponse> {
    let world = state.world.lock().await;
    let view = world.realism_view();
    Json(AnalystTrackRecordsResponse {
        enabled: view.enabled,
        records: view.track_records.records,
        metrics: view.track_records.metrics,
        rumor_cycles: view.rumor_cycles,
        revision: world.revision,
        world_time_ms: world.world_time_ms,
    })
}

async fn event_markets(State(state): State<AppState>) -> Json<MarketEventsResponse> {
    let world = state.world.lock().await;
    let view = world.market_events_view();
    Json(MarketEventsResponse {
        enabled: view.enabled,
        scheduled: view.scheduled,
        history: view.history,
        total_scheduled: view.total_scheduled,
        total_resolved: view.total_resolved,
        total_yes: view.total_yes,
        total_no: view.total_no,
        effects_applied_count: view.effects_applied_count,
        revision: world.revision,
        world_time_ms: world.world_time_ms,
    })
}
