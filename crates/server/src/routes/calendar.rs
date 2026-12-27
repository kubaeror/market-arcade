//! World calendar and macro-policy read routes (Task 9).

use axum::Json;
use axum::Router;
use axum::extract::State;
use axum::routing::get;
use serde_json::json;

use crate::state::AppState;

/// Calendar sub-router (paths relative to `/api`).
pub fn router() -> Router<AppState> {
    Router::new().route("/calendar", get(calendar))
}

/// `GET /api/calendar` — world week/day/rotation indices, known scheduled
/// events, active flash/macro events, macro modifiers, rumors and
/// prediction-relevant schedules. Public read; never mutates state.
pub async fn calendar(State(state): State<AppState>) -> Json<serde_json::Value> {
    let world = state.world.lock().await;
    let now = world.world_time_ms;
    let known = world.known_world_events(now);
    let active_events = world.active_event_instances(now);
    let rumors: Vec<_> = world
        .world_events
        .rumors
        .iter()
        .rev()
        .take(30)
        .cloned()
        .collect();
    let week = engine::progression::time::week_index(now);
    let seasonality = world.calendar_activity_view(now);
    let season = world.calendar_season_metadata(seasonality.season_index);
    Json(json!({
        "revision": world.revision,
        "world_time_ms": now,
        "current_week_index": week,
        "current_week_number": engine::world_events::world_week_number(&world.world_events, week),
        "current_day_index": engine::progression::time::day_index(now),
        "day_of_week": engine::progression::time::day_index(now) % 7 + 1,
        "seasonality": seasonality,
        "season": season,
        "armory_rotation_index": world.current_armory_rotation_index(now),
        "next_day_ms": world.next_day_boundary_ms(now),
        "next_week_ms": world.next_week_boundary_ms(now),
        "next_armory_rotation_ms": world.current_armory_rotation_end_ms(now),
        "next_operation_ms": world.next_operation_start_ms(now),
        "next_major_ms": world.next_major_start_ms(now),
        "known_events": known,
        "active_events": active_events,
        "active_event_kinds": world.current_active_event_kinds(now),
        "macro_state": world.macro_state(),
        "macro_modifiers": world.macro_modifiers(),
        "rumors": rumors,
        "daily_recaps": world.daily_recaps(),
        "prediction_schedules": {
            "next_day_ms": world.next_day_boundary_ms(now),
            "next_week_ms": world.next_week_boundary_ms(now),
            "next_armory_rotation_ms": world.current_armory_rotation_end_ms(now),
            "next_operation_ms": world.next_operation_start_ms(now),
            "next_major_ms": world.next_major_start_ms(now),
            "events": world.known_world_events(now),
        },
    }))
}
