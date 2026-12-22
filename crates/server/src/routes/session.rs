//! Session routes: select, leave and heartbeat.

use axum::Json;
use axum::extract::State;
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use engine::WorldError;
use serde_json::json;

use crate::dto::{
    HeartbeatResponse, LeaveSessionResponse, OfflineCatchupDto, SelectSessionRequest,
    SelectSessionResponse, SessionInfo,
};
use crate::error::ApiError;
use crate::extract::ApiJson;
use crate::session::{
    SessionClaims, clear_cookie_header, encode_cookie, is_secure_request, require_claims,
    session_cookie_header, verify_session,
};
use crate::state::{AppState, now_ms};
use crate::views::{
    active_profile_summary, offline_report_summary, profile_summary, session_info, value_or_null,
};

/// `POST /api/session/select` — starts the single active session, enforces
/// `409 session_active` unless `replace: true`, applies offline x1 catch-up
/// and sets the signed `vault_session` cookie.
///
/// # Errors
///
/// Returns structured conflict, validation or persistence API errors.
#[allow(clippy::too_many_lines)]
pub async fn select_session(
    State(state): State<AppState>,
    headers: HeaderMap,
    ApiJson(request): ApiJson<SelectSessionRequest>,
) -> Result<Response, ApiError> {
    let now = now_ms();
    let (start, report, revision, world_time_ms, profile) = {
        let mut world = state.world.lock().await;
        match world.select_session_deferred(&request.profile_id, request.replace, now) {
            Ok((start, report)) => {
                let revision = world.revision;
                let world_time_ms = world.world_time_ms;
                let profile = world
                    .profile(&request.profile_id)
                    .map(profile_summary)
                    .ok_or(WorldError::ProfileNotFound)?;
                (start, report, revision, world_time_ms, profile)
            }
            Err(WorldError::SessionActive { profile_name, .. }) => {
                let extra = world
                    .active_profile()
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
            Err(err) => return Err(err.into()),
        }
    };
    let session = SessionInfo {
        session_id: start.session.id.clone(),
        profile_id: start.session.profile_id.clone(),
        profile_name: profile.name.clone(),
        speed: start.session.speed,
        started_at_ms: start.session.started_at_ms,
        last_heartbeat_ms: start.session.last_heartbeat_ms,
        catching_up: start.session.catching_up,
        action_count: start.session.action_count,
    };
    state.persist_world().await?;
    let pending_catchup = session.catching_up;
    state.broadcast(json!({
        "type": "session",
        "revision": revision,
        "reason": "session_started",
        "active": value_or_null(&session),
        "speed": session.speed,
        "world_time_ms": world_time_ms,
        "catching_up": pending_catchup,
        "offline_ticks": start.offline.ticks,
    }));
    if pending_catchup {
        let session_id = session.session_id.clone();
        let handle = crate::clock::spawn_catchup_task(state.clone(), session_id.clone());
        *state.catchup_task.lock().await = Some((session_id, handle));
    }
    let offline_report = report.as_ref().map(offline_report_summary);
    let report_world_time = report
        .as_ref()
        .map_or(world_time_ms, |report| report.end_world_ms);
    let claims = SessionClaims {
        profile_id: session.profile_id.clone(),
        session_id: session.session_id.clone(),
        issued_at_ms: now,
    };
    let cookie_value = encode_cookie(&state.session_secret, &claims)?;
    let cookie = session_cookie_header(&cookie_value, is_secure_request(&headers));
    let header_value = HeaderValue::from_str(&cookie).map_err(|_| {
        ApiError::new(
            StatusCode::INTERNAL_SERVER_ERROR,
            "cookie_error",
            "invalid cookie header",
        )
    })?;
    let body = SelectSessionResponse {
        revision,
        session,
        profile,
        offline: OfflineCatchupDto {
            elapsed_real_ms: start.offline.elapsed_real_ms,
            game_ms: start.offline.game_ms,
            ticks: start.offline.ticks,
            world_time_ms: start.offline.world_time_ms,
        },
        world_time_ms: if pending_catchup {
            world_time_ms
        } else {
            report_world_time
        },
        offline_report,
        offline_report_pending: pending_catchup,
    };
    let mut response = Json(body).into_response();
    response
        .headers_mut()
        .insert(header::SET_COOKIE, header_value);
    Ok(response)
}

/// `POST /api/session/leave` — ends the active session, returns the world to
/// x1 and clears the cookie.
///
/// # Errors
///
/// Returns structured authentication, session or persistence API errors.
pub async fn leave_session(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Response, ApiError> {
    let claims = require_claims(&state, &headers)?;
    let now = now_ms();
    let (revision, session_ended_at_ms, world_time_ms) = {
        let mut world = state.world.lock().await;
        if world.restart_catchup_pending() {
            return Err(crate::routes::market::catching_up_error());
        }
        verify_session(&world, &claims)?;
        match world.leave_session(Some(&claims.session_id), now) {
            Ok(_) => (
                world.revision,
                world.session_ended_at_ms,
                world.world_time_ms,
            ),
            Err(err) => return Err(err.into()),
        }
    };
    state.persist_world().await?;
    state.broadcast(json!({
        "type": "session",
        "revision": revision,
        "reason": "session_left",
        "active": null,
        "speed": 1,
        "world_time_ms": world_time_ms,
    }));
    let cookie = clear_cookie_header(is_secure_request(&headers));
    let header_value = HeaderValue::from_str(&cookie).map_err(|_| {
        ApiError::new(
            StatusCode::INTERNAL_SERVER_ERROR,
            "cookie_error",
            "invalid cookie header",
        )
    })?;
    let mut response = Json(LeaveSessionResponse {
        revision,
        session_ended_at_ms,
        world_time_ms,
    })
    .into_response();
    response
        .headers_mut()
        .insert(header::SET_COOKIE, header_value);
    Ok(response)
}

/// `POST /api/session/heartbeat` — records a heartbeat for the active session.
///
/// # Errors
///
/// Returns structured authentication or session API errors.
pub async fn heartbeat(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<HeartbeatResponse>, ApiError> {
    let claims = require_claims(&state, &headers)?;
    let now = now_ms();
    let (revision, world_time_ms, session) = {
        let mut world = state.world.lock().await;
        if world.restart_catchup_pending() {
            return Err(crate::routes::market::catching_up_error());
        }
        verify_session(&world, &claims)?;
        world
            .heartbeat(&claims.session_id, now)
            .map_err(ApiError::from)?;
        let session = session_info(&world).ok_or_else(|| {
            ApiError::new(
                StatusCode::CONFLICT,
                "no_active_session",
                "No active session",
            )
        })?;
        (world.revision, world.world_time_ms, session)
    };
    Ok(Json(HeartbeatResponse {
        ok: true,
        revision,
        world_time_ms,
        session,
        server_time_ms: now,
    }))
}
