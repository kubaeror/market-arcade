//! Operator routes under `/api/operator/*` (Bearer `OPERATOR_KEY` required).

use std::sync::Arc;

use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use domain::Wallet;
use engine::WorldError;
use engine::codes::NewCode;
use engine::world::{
    DEFAULT_PURGE_LIMIT, DEFAULT_RETIRED_PROFILE_RETENTION_MS, MAX_PURGE_LIMIT,
    initialize_new_world_with_pricebook,
};
use serde_json::json;
use tracing::info;

use crate::bootstrap::random_world_seed;
use crate::dto::{
    CreateCodeRequest, CreateCodeResponse, DeleteProfileRequest, DeleteProfileResponse,
    OperatorCodesResponse, OperatorProfilesResponse, OperatorWorldResponse,
    PurgeRetiredProfilesRequest, PurgeRetiredProfilesResponse, ResetWorldRequest,
    ResetWorldResponse, RetireProfileResponse, RevokeCodeResponse,
};
use crate::error::ApiError;
use crate::extract::ApiJson;
use crate::state::{AppState, now_ms};
use crate::views::{catchup_dto, operator_code_view, operator_profile_view, session_info};

/// Builds the operator sub-router (paths relative to `/api`). The auth
/// middleware is attached in `app::build_router`.
pub fn router() -> Router<AppState> {
    Router::new()
        .route("/operator/codes", get(list_codes).post(create_code))
        .route("/operator/codes/{code}/revoke", post(revoke_code))
        .route("/operator/profiles", get(list_profiles))
        .route("/operator/profiles/purge", post(purge_retired_profiles))
        .route("/operator/profiles/{id}/retire", post(retire_profile))
        .route("/operator/profiles/{id}/delete", post(delete_profile))
        .route("/operator/world", get(world_summary))
        .route("/operator/world/reset", post(reset_world))
        .route(
            "/operator/lots/{id}/cancel",
            post(crate::routes::lots::operator_cancel_lot),
        )
        .route(
            "/operator/quiet/summary",
            get(crate::routes::quiet::operator_quiet_summary),
        )
}

/// `GET /api/operator/codes`
pub async fn list_codes(State(state): State<AppState>) -> Json<OperatorCodesResponse> {
    let now = now_ms();
    let (items, revision) = {
        let world = state.world.lock().await;
        let mut items: Vec<_> = world
            .codes
            .values()
            .map(|code| operator_code_view(code, now))
            .collect();
        items.sort_by(|a, b| {
            b.created_at_ms
                .cmp(&a.created_at_ms)
                .then_with(|| a.code.cmp(&b.code))
        });
        (items, world.revision)
    };
    Json(OperatorCodesResponse {
        total: items.len(),
        items,
        revision,
        server_time_ms: now,
    })
}

/// `POST /api/operator/codes` — create (and optionally generate) a voucher.
///
/// # Errors
///
/// Returns structured validation, conflict or persistence API errors.
pub async fn create_code(
    State(state): State<AppState>,
    ApiJson(request): ApiJson<CreateCodeRequest>,
) -> Result<Response, ApiError> {
    let wallet = Wallet::parse(&request.wallet).map_err(ApiError::from)?;
    let now = now_ms();
    let new_code = NewCode {
        code: request.code,
        wallet,
        amount_cents: request.amount_cents,
        max_redemptions: request.max_redemptions,
        per_profile_once: request.per_profile_once,
        expires_at_ms: request.expires_at_ms,
        note: request.note,
    };
    let (view, revision, _) = state
        .commit_mutation(|world| {
            let code = world.create_code(&new_code, now).map_err(ApiError::from)?;
            Ok(operator_code_view(&code, now))
        })
        .await?;
    info!(wallet = %view.wallet, amount_cents = view.amount_cents, "operator created code");
    state.broadcast(json!({
        "type": "revision",
        "revision": revision,
        "reason": "code_created",
    }));
    Ok((
        StatusCode::CREATED,
        Json(CreateCodeResponse {
            revision,
            code: view,
        }),
    )
        .into_response())
}

/// `POST /api/operator/codes/{code}/revoke`
///
/// # Errors
///
/// Returns structured not-found, validation or persistence API errors.
pub async fn revoke_code(
    State(state): State<AppState>,
    Path(raw_code): Path<String>,
) -> Result<Json<RevokeCodeResponse>, ApiError> {
    let now = now_ms();
    let (view, revision, _) = state
        .commit_mutation(|world| {
            let code = world.revoke_code(&raw_code, now).map_err(ApiError::from)?;
            Ok(operator_code_view(&code, now))
        })
        .await?;
    info!("operator revoked code");
    state.broadcast(json!({
        "type": "revision",
        "revision": revision,
        "reason": "code_revoked",
    }));
    Ok(Json(RevokeCodeResponse {
        revision,
        code: view,
    }))
}

/// `GET /api/operator/profiles`
pub async fn list_profiles(State(state): State<AppState>) -> Json<OperatorProfilesResponse> {
    let (items, active_session, revision) = {
        let world = state.world.lock().await;
        let items = world
            .profiles
            .iter()
            .map(|profile| operator_profile_view(&world, profile))
            .collect::<Vec<_>>();
        (items, session_info(&world), world.revision)
    };
    Json(OperatorProfilesResponse {
        total: items.len(),
        items,
        active_session,
        revision,
        server_time_ms: now_ms(),
    })
}

/// `POST /api/operator/profiles/{id}/retire` — soft delete. Ends the session
/// if active, cancels/refunds every open venue/escrow/credit/prediction
/// position, marks retired, keeps bounded history and frees the display name.
///
/// # Errors
///
/// Returns structured not-found, conflict or persistence API errors.
pub async fn retire_profile(
    State(state): State<AppState>,
    Path(profile_id): Path<String>,
) -> Result<Json<RetireProfileResponse>, ApiError> {
    let now = now_ms();
    let ((view, session_ended), revision, world_time_ms) = state
        .commit_mutation(|world| {
            let session_ended = world
                .active_session
                .as_ref()
                .is_some_and(|session| session.profile_id == profile_id);
            let retired = world
                .retire_profile(&profile_id, now)
                .map_err(ApiError::from)?;
            let view = operator_profile_view(world, &retired);
            Ok((view, session_ended))
        })
        .await?;
    info!(profile_id = %profile_id, session_ended, "operator retired profile");
    if session_ended {
        state.broadcast(json!({
            "type": "session",
            "revision": revision,
            "reason": "profile_retired",
            "active": null,
            "speed": 1,
            "world_time_ms": world_time_ms,
            "ended_profile_id": profile_id,
        }));
    } else {
        state.broadcast(json!({
            "type": "revision",
            "revision": revision,
            "world_time_ms": world_time_ms,
            "reason": "profile_retired",
            "profile_id": profile_id,
        }));
    }
    Ok(Json(RetireProfileResponse {
        revision,
        profile: view,
        session_ended,
    }))
}

/// `POST /api/operator/profiles/{id}/delete` — permanent atomic delete.
/// Requires `{"confirm_name":"<profile name>"}` matching the profile display
/// name exactly (after trimming surrounding whitespace). Ends any active
/// session, runs retirement cleanup, returns explicit blocker errors without
/// mutating state, then purges the profile row and private state while
/// preserving terminal public history.
///
/// # Errors
///
/// Returns structured not-found, confirmation mismatch, blocker or
/// persistence API errors.
pub async fn delete_profile(
    State(state): State<AppState>,
    Path(profile_id): Path<String>,
    ApiJson(request): ApiJson<DeleteProfileRequest>,
) -> Result<Json<DeleteProfileResponse>, ApiError> {
    let now = now_ms();
    let ((deleted, session_ended), revision, world_time_ms) = state
        .commit_mutation(|world| {
            let Some(profile_name) = world
                .profile(&profile_id)
                .map(|profile| profile.name.clone())
            else {
                return Err(ApiError::from(WorldError::ProfileNotFound));
            };
            if request.confirm_name.trim() != profile_name.trim() {
                return Err(ApiError::bad_request(
                    "profile_confirmation_mismatch",
                    "confirm_name must exactly match the profile display name",
                ));
            }
            let session_ended = world
                .active_session
                .as_ref()
                .is_some_and(|session| session.profile_id == profile_id);
            let deleted = world
                .delete_profile(&profile_id, now)
                .map_err(ApiError::from)?;
            Ok((deleted, session_ended))
        })
        .await?;
    info!(
        profile_id = %deleted.id,
        session_ended, "operator permanently deleted profile"
    );
    if session_ended {
        state.broadcast(json!({
            "type": "session",
            "revision": revision,
            "reason": "profile_deleted",
            "active": null,
            "speed": 1,
            "world_time_ms": world_time_ms,
            "ended_profile_id": profile_id,
        }));
    } else {
        state.broadcast(json!({
            "type": "revision",
            "revision": revision,
            "world_time_ms": world_time_ms,
            "reason": "profile_deleted",
            "profile_id": profile_id,
        }));
    }
    Ok(Json(DeleteProfileResponse {
        revision,
        deleted_profile_id: deleted.id,
        deleted_profile_name: deleted.name,
        session_ended,
        history_preserved: true,
    }))
}

/// `POST /api/operator/profiles/purge` — bounded retention purge for retired
/// profiles. Defaults to retired profiles older than 30 days; each profile is
/// re-quiesced and purged only when no open references remain.
///
/// # Errors
///
/// Returns structured validation or persistence API errors.
pub async fn purge_retired_profiles(
    State(state): State<AppState>,
    ApiJson(request): ApiJson<PurgeRetiredProfilesRequest>,
) -> Result<Json<PurgeRetiredProfilesResponse>, ApiError> {
    let now = now_ms();
    let before_ms = request
        .before_ms
        .unwrap_or_else(|| now.saturating_sub(DEFAULT_RETIRED_PROFILE_RETENTION_MS));
    let limit = request
        .limit
        .unwrap_or(DEFAULT_PURGE_LIMIT)
        .min(MAX_PURGE_LIMIT);
    let ((purged_profile_ids, remaining, changed), revision, _world_time_ms) = state
        .commit_mutation_if(|world| {
            let starting_revision = world.revision;
            let purged_profile_ids = if request.profile_ids.is_empty() {
                world.purge_retired_profiles(before_ms, limit)
            } else {
                let mut ids = request.profile_ids;
                ids.sort();
                ids.dedup();
                let mut purged = Vec::new();
                for id in ids {
                    if purged.len() >= limit {
                        break;
                    }
                    if world.purge_retired_profile(&id) {
                        purged.push(id);
                    }
                }
                purged
            };
            let remaining = world.retired_profile_count();
            let changed = !purged_profile_ids.is_empty() || world.revision != starting_revision;
            Ok(((purged_profile_ids, remaining, changed), changed))
        })
        .await?;
    let purged_count = purged_profile_ids.len();
    if changed {
        if purged_count > 0 {
            info!(
                purged_count,
                ?purged_profile_ids,
                "operator purged retired profiles"
            );
        }
        state.broadcast(json!({
            "type": "revision",
            "revision": revision,
            "reason": "profiles_purged",
            "purged_count": purged_count,
        }));
    }
    Ok(Json(PurgeRetiredProfilesResponse {
        revision,
        before_ms,
        limit,
        purged_profile_ids,
        purged_count,
        remaining_retired_profile_count: remaining,
        server_time_ms: now,
    }))
}

/// `GET /api/operator/world`
pub async fn world_summary(State(state): State<AppState>) -> Json<OperatorWorldResponse> {
    let now = now_ms();
    let world = state.world.lock().await;
    let active_session = session_info(&world);
    let retired_profile_count = world
        .profiles
        .iter()
        .filter(|profile| profile.retired)
        .count();
    let code_count = world.codes.len();
    let active_code_count = world
        .codes
        .values()
        .filter(|code| code.status(now) == "active")
        .count();
    Json(OperatorWorldResponse {
        revision: world.revision,
        schema_version: world.schema_version,
        seed: world.seed,
        world_time_ms: world.projected_world_time_ms(now),
        created_at_ms: world.created_at_ms,
        server_time_ms: now,
        ticks_processed: world.ticks_processed,
        active_session,
        session_ended_at_ms: world.session_ended_at_ms,
        active_profile_count: world.active_profile_count(),
        retired_profile_count,
        profile_count: world.profiles.len(),
        code_count,
        active_code_count,
        ledger_entries: world.ledger.len(),
        catalog_version: world.catalog_version.clone(),
        content_version: world.content_version.clone(),
        last_catchup: catchup_dto(&world),
    })
}

/// `POST /api/operator/world/reset` — dangerous dev/test reset. Requires
/// `{"confirm":"RESET"}`; replaces the world with a fresh seed, clears the
/// stored snapshot and broadcasts the reset.
///
/// # Errors
///
/// Returns structured confirmation, initialization or persistence API errors.
pub async fn reset_world(
    State(state): State<AppState>,
    ApiJson(request): ApiJson<ResetWorldRequest>,
) -> Result<Json<ResetWorldResponse>, ApiError> {
    if request.confirm != "RESET" {
        return Err(ApiError::bad_request(
            "confirmation_required",
            "Body must include {\"confirm\":\"RESET\"}",
        ));
    }
    let now = now_ms();
    let seed = request.seed.unwrap_or_else(random_world_seed);
    let (mut new_world, _) = initialize_new_world_with_pricebook(
        &state.catalog,
        &state.content,
        &state.config,
        seed,
        now,
        state
            .pricebook
            .as_ref()
            .map(|loaded| (&loaded.book, loaded.sha256.as_str())),
    )
    .map_err(ApiError::from)?;
    if let Some(games_catalog) = &state.games_catalog {
        new_world
            .attach_games_catalog_arc(Arc::clone(games_catalog))
            .map_err(ApiError::from)?;
    }
    let revision = state.replace_world(new_world).await?;
    info!(seed, revision, "operator reset world");
    state.broadcast(json!({
        "type": "session",
        "revision": revision,
        "reason": "world_reset",
        "active": null,
        "speed": 1,
        "world_time_ms": now,
    }));
    Ok(Json(ResetWorldResponse {
        revision,
        seed,
        world_time_ms: now,
        server_time_ms: now,
    }))
}
