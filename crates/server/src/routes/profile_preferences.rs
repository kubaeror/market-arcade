//! Profile-scoped bulk presets and basket template preferences (T25/T26).
//!
//! Session-authenticated, bounded, versioned and idempotent. Presets only
//! fill bulk modal fields and templates only pre-stage guarded legs; neither
//! endpoint executes any economic action.

use axum::Json;
use axum::Router;
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use axum::response::Response;
use axum::routing::get;

use engine::profile_preferences::{ProfilePreferences, ProfilePreferencesPatch};

use crate::dto::RevisionEnvelope;
use crate::error::ApiError;
use crate::extract::ApiJson;
use crate::idempotency::{
    into_http_response, request_hash, require_idempotency_key, response_value,
};
use crate::routes::market::{
    broadcast_market_revision, mutation_claims, verified_owner, verified_read_owner,
};
use crate::state::AppState;

/// Profile preferences response envelope.
pub type ProfilePreferencesResponse = RevisionEnvelope<ProfilePreferences>;

fn envelope<T: serde::Serialize>(
    revision: u64,
    world_time_ms: i64,
    data: T,
) -> RevisionEnvelope<T> {
    RevisionEnvelope {
        revision,
        world_time_ms,
        data,
    }
}

/// Profile preferences sub-router (paths relative to `/api`).
pub fn router() -> Router<AppState> {
    Router::new().route("/me/preferences", get(preferences).patch(patch_preferences))
}

/// `GET /api/me/preferences` — session-scoped bulk presets/templates.
///
/// # Errors
///
/// Returns structured auth/profile errors.
pub async fn preferences(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<ProfilePreferencesResponse>, ApiError> {
    let claims = mutation_claims(&state, &headers)?;
    let world = state.world.lock().await;
    let owner = verified_read_owner(&world, &claims)?;
    let prefs = world.profile_preferences(&owner).map_err(ApiError::from)?;
    Ok(Json(envelope(world.revision, world.world_time_ms, prefs)))
}

/// `PATCH /api/me/preferences` — bounded preferences update with a required
/// idempotency key.
///
/// # Errors
///
/// Returns structured body/auth/idempotency/preference errors.
pub async fn patch_preferences(
    State(state): State<AppState>,
    headers: HeaderMap,
    ApiJson(patch): ApiJson<ProfilePreferencesPatch>,
) -> Result<Response, ApiError> {
    let claims = mutation_claims(&state, &headers)?;
    let key = require_idempotency_key(&headers)?;
    let hash = request_hash(&patch)?;
    let commit = state
        .commit_idempotent_mutation(
            &claims.profile_id,
            "profile.preferences.patch",
            Some(&key),
            hash,
            StatusCode::OK,
            |world| {
                verified_owner(world, &claims)?;
                Ok(())
            },
            |world| {
                let owner = verified_owner(world, &claims)?;
                world
                    .update_profile_preferences(&owner, &patch)
                    .map_err(ApiError::from)
            },
            |prefs: ProfilePreferences, revision, world_time_ms| {
                response_value(&envelope::<ProfilePreferences>(
                    revision,
                    world_time_ms,
                    prefs,
                ))
            },
        )
        .await?;
    if !commit.replayed {
        let world = state.world.lock().await;
        broadcast_market_revision(&state, &world, "profile_preferences_patch");
    }
    Ok(into_http_response(commit))
}
