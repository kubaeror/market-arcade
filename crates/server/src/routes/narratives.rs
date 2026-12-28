//! Public config-gated narratives/factions and legacy hall routes (Task T33).
//!
//! Both routes are public read-only projections. When
//! `simulation.narratives_enabled` is false the engine returns empty disabled
//! views and no state/snapshot/API mutation occurs.

use axum::Json;
use axum::Router;
use axum::extract::State;
use axum::routing::get;
use engine::world_events::{LegacyHallView, NarrativesView};
use serde::Serialize;

use crate::state::AppState;

/// Response envelope for `/api/narratives`.
#[derive(Debug, Clone, Serialize)]
pub struct NarrativesResponse {
    /// Whether narrative/faction metadata is enabled.
    pub enabled: bool,
    pub factions: Vec<engine::world_events::FactionView>,
    pub inter_faction_flows: Vec<engine::world_events::InterFactionFlowView>,
    pub arcs: Vec<engine::world_events::NarrativeArcView>,
    pub legacy_entry_count: usize,
    pub revision: u64,
    pub world_time_ms: i64,
}

impl From<(NarrativesView, u64, i64)> for NarrativesResponse {
    fn from((view, revision, world_time_ms): (NarrativesView, u64, i64)) -> Self {
        Self {
            enabled: view.enabled,
            factions: view.factions,
            inter_faction_flows: view.inter_faction_flows,
            arcs: view.arcs,
            legacy_entry_count: view.legacy_entry_count,
            revision,
            world_time_ms,
        }
    }
}

/// Response envelope for `/api/legacy-hall`.
#[derive(Debug, Clone, Serialize)]
pub struct LegacyHallResponse {
    /// Whether narrative/legacy metadata is enabled.
    pub enabled: bool,
    pub entries: Vec<engine::world_events::LegacyHallEntryView>,
    pub obituaries: Vec<engine::world_events::state::ObituaryRecord>,
    pub seasonal_arcs: Vec<engine::world_events::NarrativeArcView>,
    pub season_champions: Vec<engine::world_events::SeasonChampionView>,
    pub narrative_event_history: Vec<engine::market_events::MarketEventView>,
    pub generated_at_ms: i64,
    pub revision: u64,
    pub world_time_ms: i64,
}

impl From<(LegacyHallView, u64, i64)> for LegacyHallResponse {
    fn from((view, revision, world_time_ms): (LegacyHallView, u64, i64)) -> Self {
        Self {
            enabled: view.enabled,
            entries: view.entries,
            obituaries: view.obituaries,
            seasonal_arcs: view.seasonal_arcs,
            season_champions: view.season_champions,
            narrative_event_history: view.narrative_event_history,
            generated_at_ms: view.generated_at_ms,
            revision,
            world_time_ms,
        }
    }
}

/// Narratives/legacy hall sub-router (paths relative to `/api`).
pub fn router() -> Router<AppState> {
    Router::new()
        .route("/narratives", get(narratives))
        .route("/legacy-hall", get(legacy_hall))
}

async fn narratives(State(state): State<AppState>) -> Json<NarrativesResponse> {
    let world = state.world.lock().await;
    let view = world.narratives_view();
    Json(NarrativesResponse::from((
        view,
        world.revision,
        world.world_time_ms,
    )))
}

async fn legacy_hall(State(state): State<AppState>) -> Json<LegacyHallResponse> {
    let world = state.world.lock().await;
    let now = world.world_time_ms;
    let view = world.legacy_hall_view(now);
    Json(LegacyHallResponse::from((
        view,
        world.revision,
        world.world_time_ms,
    )))
}
