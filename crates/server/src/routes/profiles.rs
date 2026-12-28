//! `GET /api/profiles` and `POST /api/profiles`.

use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use engine::WorldError;
use engine::profile::Avatar;
use serde_json::json;

use crate::dto::vault::RevisionEnvelope;
use crate::dto::{CreateProfileRequest, CreateProfileResponse, ProfilesResponse};
use crate::error::ApiError;
use crate::extract::ApiJson;
use crate::state::{AppState, now_ms};
use crate::views::{active_profile_summary, profile_summary, session_info, value_or_null};

/// `GET /api/profiles/{id}/public` — public profile/showcase read model.
///
/// # Errors
///
/// Returns `404 profile_not_found` for unknown profiles.
pub async fn public_profile(
    State(state): State<AppState>,
    axum::extract::Path(profile_id): axum::extract::Path<String>,
) -> Result<Json<RevisionEnvelope<engine::world::PublicProfileView>>, ApiError> {
    let world = state.world.lock().await;
    let view = world
        .public_profile_view(&profile_id)
        .map_err(ApiError::from)?;
    Ok(Json(RevisionEnvelope {
        revision: world.revision,
        world_time_ms: world.world_time_ms,
        data: view,
    }))
}

/// `GET /api/profiles` — list non-retired profiles for the picker.
pub async fn list_profiles(State(state): State<AppState>) -> Json<ProfilesResponse> {
    let (items, active_session, revision) = {
        let world = state.world.lock().await;
        let items = world
            .profiles
            .iter()
            .filter(|profile| !profile.retired)
            .map(|profile| profile_summary(&world, profile))
            .collect::<Vec<_>>();
        (items, session_info(&world), world.revision)
    };
    Json(ProfilesResponse {
        total: items.len(),
        items,
        active_session,
        revision,
        server_time_ms: now_ms(),
    })
}

/// `POST /api/profiles` — create a profile. Only allowed when no session is
/// active; rejects with `409 session_active` (plus `active_profile`) otherwise.
///
/// # Errors
///
/// Returns structured validation, conflict or persistence API errors.
pub async fn create_profile(
    State(state): State<AppState>,
    ApiJson(request): ApiJson<CreateProfileRequest>,
) -> Result<Response, ApiError> {
    let difficulty = domain::Difficulty::parse(&request.difficulty).map_err(ApiError::from)?;
    let avatar = request.avatar.map(|avatar| Avatar {
        initials: avatar.initials,
        color: avatar.color,
    });
    let now = now_ms();
    let ((profile_id, profile), revision, world_time_ms) = state
        .commit_mutation_command("profile.create", |world| {
            if world.restart_catchup_pending() {
                return Err(crate::routes::market::catching_up_error());
            }
            if let Some(active) = &world.active_session {
                let profile_name = world
                    .profile(&active.profile_id)
                    .map_or_else(|| active.profile_id.clone(), |profile| profile.name.clone());
                let extra = world
                    .profile(&active.profile_id)
                    .map_or(serde_json::Value::Null, |profile| {
                        value_or_null(&active_profile_summary(profile))
                    });
                return Err(ApiError::new(
                    StatusCode::CONFLICT,
                    "session_active",
                    format!("This world is already being played by {profile_name}"),
                )
                .with_extra("active_profile", extra));
            }
            let profile = match world.create_profile(&request.name, difficulty, avatar, now) {
                Ok(profile) => profile,
                Err(WorldError::SessionActive { profile_name, .. }) => {
                    let extra = world.active_profile().map_or(serde_json::Value::Null, |p| {
                        value_or_null(&active_profile_summary(p))
                    });
                    return Err(ApiError::new(
                        StatusCode::CONFLICT,
                        "session_active",
                        format!("This world is already being played by {profile_name}"),
                    )
                    .with_extra("active_profile", extra));
                }
                Err(err) => return Err(err.into()),
            };
            let (profile_id, profile) = {
                let view = profile_summary(world, &profile);
                (profile.id.clone(), view)
            };
            Ok((profile_id, profile))
        })
        .await?;
    state.broadcast(json!({
        "type": "revision",
        "revision": revision,
        "world_time_ms": world_time_ms,
        "reason": "profile_created",
        "profile_id": profile_id,
    }));
    let body = Json(CreateProfileResponse { revision, profile });
    Ok((StatusCode::CREATED, body).into_response())
}
