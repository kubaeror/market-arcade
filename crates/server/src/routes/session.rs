//! Session routes: select, leave and heartbeat.

use axum::Json;
use axum::extract::{OriginalUri, State};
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
    OriginalUri(uri): OriginalUri,
    headers: HeaderMap,
    ApiJson(request): ApiJson<SelectSessionRequest>,
) -> Result<Response, ApiError> {
    let now = now_ms();
    let ((start, report, profile), revision, world_time_ms) = state
        .commit_mutation_command("session.select", |world| {
            match world.select_session_deferred(&request.profile_id, request.replace, now) {
                Ok((start, report)) => {
                    let profile = world
                        .profile(&request.profile_id)
                        .map(|profile| profile_summary(world, profile))
                        .ok_or(WorldError::ProfileNotFound)?;
                    Ok((start, report, profile))
                }
                Err(WorldError::SessionActive { profile_name, .. }) => {
                    let extra = world
                        .active_profile()
                        .map_or(serde_json::Value::Null, |profile| {
                            value_or_null(&active_profile_summary(profile))
                        });
                    Err(ApiError::new(
                        StatusCode::CONFLICT,
                        "session_active",
                        format!("This world is already being played by {profile_name}"),
                    )
                    .with_extra("active_profile", extra))
                }
                Err(err) => Err(err.into()),
            }
        })
        .await?;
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
    let secure = is_secure_request(state.hardening.config.trust_proxy_headers, &headers, &uri);
    let cookie = session_cookie_header(
        &cookie_value,
        secure,
        state.hardening.config.session_max_age_secs,
    );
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
    OriginalUri(uri): OriginalUri,
    headers: HeaderMap,
) -> Result<Response, ApiError> {
    let claims = require_claims(&state, &headers)?;
    let now = now_ms();
    let (session_ended_at_ms, revision, world_time_ms) = state
        .commit_mutation_command("session.leave", |world| {
            if world.restart_catchup_pending() {
                return Err(crate::routes::market::catching_up_error());
            }
            verify_session(world, &claims)?;
            world
                .leave_session(Some(&claims.session_id), now)
                .map_err(ApiError::from)?;
            Ok(world.session_ended_at_ms)
        })
        .await?;
    state.broadcast(json!({
        "type": "session",
        "revision": revision,
        "reason": "session_left",
        "active": null,
        "speed": 1,
        "world_time_ms": world_time_ms,
    }));
    let secure = is_secure_request(state.hardening.config.trust_proxy_headers, &headers, &uri);
    let cookie = clear_cookie_header(secure);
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
    OriginalUri(uri): OriginalUri,
    headers: HeaderMap,
) -> Result<Response, ApiError> {
    let claims = require_claims(&state, &headers)?;
    let now = now_ms();
    let (revision, world_time_ms, session) = {
        // Heartbeat mutates volatile session state without saving immediately;
        // serialize it with commits/saves so an in-flight mutation snapshot
        // cannot swap over a concurrent heartbeat update.
        let _save_guard = state.save_lock.lock().await;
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
    let body = HeartbeatResponse {
        ok: true,
        revision,
        world_time_ms,
        session,
        server_time_ms: now,
    };
    let mut response = Json(body).into_response();
    let max_age_ms = i64::try_from(state.hardening.config.session_max_age_secs)
        .unwrap_or(i64::MAX)
        .saturating_mul(1_000);
    let refresh_threshold = (max_age_ms / 2).max(1);
    if now.saturating_sub(claims.issued_at_ms) >= refresh_threshold {
        let refreshed = SessionClaims {
            profile_id: claims.profile_id,
            session_id: claims.session_id,
            issued_at_ms: now,
        };
        let cookie_value = encode_cookie(&state.session_secret, &refreshed)?;
        let secure = is_secure_request(state.hardening.config.trust_proxy_headers, &headers, &uri);
        let cookie = session_cookie_header(
            &cookie_value,
            secure,
            state.hardening.config.session_max_age_secs,
        );
        let header_value = HeaderValue::from_str(&cookie).map_err(|_| {
            ApiError::new(
                StatusCode::INTERNAL_SERVER_ERROR,
                "cookie_error",
                "invalid cookie header",
            )
        })?;
        response
            .headers_mut()
            .insert(header::SET_COOKIE, header_value);
    }
    Ok(response)
}
