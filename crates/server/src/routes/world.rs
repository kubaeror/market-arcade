//! Bootstrap, world status, speed and `/api/me`.

use axum::Json;
use axum::extract::{Path, State};
use axum::http::HeaderMap;
use domain::Difficulty;
use serde::Deserialize;
use serde_json::json;

use crate::dto::{
    BootstrapResponse, CatchupProgressDto, ClockInfo, DifficultyInfo, FeeTierInfo,
    GamesAvailabilityDto, MarkNotificationsReadRequest, MarkNotificationsReadResponse, MeResponse,
    NotificationsResponse, SpeedRequest, SpeedResponse, WorldStatusResponse,
};
use crate::error::ApiError;
use crate::extract::{ApiJson, ApiQuery};
use crate::routes::pagination::{
    MAX_FILTER_QUERY_BYTES, QueryParamSource, paginate_query, parse_filter_query,
};
use crate::session::{require_claims, verify_session};
use crate::state::{AppState, now_ms};
use crate::views::{
    catchup_dto, lock_rules, me_response, notification_dto, session_info, value_or_null,
};

/// `GET /api/bootstrap` — public config subset for the frontend shell and
/// profile picker.
pub async fn bootstrap(State(state): State<AppState>) -> Json<BootstrapResponse> {
    let now = now_ms();
    let (active_session, campaign_summary, games) = {
        let world = state.world.lock().await;
        let effective_now = world.projected_world_time_ms(now);
        (
            session_info(&world),
            world.vault_campaign_summary_at(effective_now),
            GamesAvailabilityDto {
                available: world.games_catalog.is_available(),
                version: world.games_catalog.version().map(str::to_string),
                case_count: world.games_catalog.case_count(),
                season_count: world.games_catalog.seasons().len(),
            },
        )
    };
    let mut difficulties = Vec::with_capacity(Difficulty::ALL.len());
    for difficulty in Difficulty::ALL {
        if let Ok(profile) = state.config.difficulty_profile(difficulty) {
            difficulties.push(DifficultyInfo {
                id: difficulty,
                name: profile.name.clone(),
                description: profile.description.clone(),
                starting_market_cents: profile.starting_market_cents,
                starting_vault_cents: profile.starting_vault_cents,
                seller_fee_tiers: profile
                    .seller_fee_tiers
                    .iter()
                    .map(|tier| FeeTierInfo {
                        below_gross_cents: tier.below_gross_cents,
                        rate_bps: tier.rate_bps,
                    })
                    .collect(),
                vault_base_markup_bps: profile.vault_base_markup_bps,
                vault_base_buyback_margin_bps: profile.vault_base_buyback_margin_bps,
            });
        }
    }
    Json(BootstrapResponse {
        catalog_version: state.catalog.catalog_version.clone(),
        content_version: state.content.content_version.clone(),
        catalog_counts: state.catalog.counts(),
        content_counts: state.content.counts,
        categories: state.catalog.categories.clone(),
        difficulties,
        clock: ClockInfo {
            tick_ms: state.config.clock.tick_ms,
            speed_presets: state.config.clock.speed_presets.clone(),
            offline_catchup_speed: state.config.clock.offline_catchup_speed,
            heartbeat_seconds: state.config.session.heartbeat_seconds,
            inactive_end_seconds: state.config.session.inactive_end_seconds,
        },
        active_session,
        server_time_ms: now,
        campaign_summary,
        games,
    })
}

/// `GET /api/world/status` — clock, revision, active session/speed and data
/// versions. Public; polled by the frontend as an SSE fallback.
pub async fn world_status(State(state): State<AppState>) -> Json<WorldStatusResponse> {
    let world = state.world.lock().await;
    let now = now_ms();
    let effective_world_time_ms = world.projected_world_time_ms(now);
    let active_session = session_info(&world);
    let active_profile = world.active_profile();
    Json(WorldStatusResponse {
        world_time_ms: effective_world_time_ms,
        revision: world.revision,
        server_time_ms: now,
        active_session,
        active_profile_id: active_profile.map(|profile| profile.id.clone()),
        active_profile_name: active_profile.map(|profile| profile.name.clone()),
        speed: world
            .active_session
            .as_ref()
            .map_or(1, |session| session.speed),
        session_ended_at_ms: world.session_ended_at_ms,
        catching_up: world.catchup_in_progress(),
        ticks_processed: world.ticks_processed,
        catalog_version: world.catalog_version.clone(),
        content_version: world.content_version.clone(),
        last_catchup: catchup_dto(&world),
        week_index: engine::progression::time::week_index(effective_world_time_ms),
        day_index: engine::progression::time::day_index(effective_world_time_ms),
        active_event_kinds: world.current_active_event_kinds(effective_world_time_ms),
        active_boom_kinds: world.active_boom_kinds_at(effective_world_time_ms),
        active_booms: world.active_boom_views_at(effective_world_time_ms),
        active_events: world.active_event_instances(effective_world_time_ms),
        campaign_summary: world.vault_campaign_summary_at(effective_world_time_ms),
        macro_state: world.macro_state(),
        macro_modifiers: world.macro_modifiers(),
        catchup_progress: world
            .catchup_progress
            .as_ref()
            .map(|progress| CatchupProgressDto {
                profile_id: progress.profile_id.clone(),
                total_ticks: progress.total_ticks,
                processed_ticks: progress.processed_ticks,
                progress_bps: progress.progress_bps(),
                world_time_ms: world.world_time_ms,
                target_world_time_ms: progress.target_world_time_ms,
                elapsed_real_ms: progress.elapsed_real_ms,
                game_ms: progress.game_ms,
                start_real_ms: progress.start_real_ms,
                target_real_ms: progress.target_real_ms,
            }),
        regime: world.sim_regime_label(),
        regime_probabilities_bps: world.bots.regime.probabilities_bps.clone(),
        index_summary: world.market_index_summary(effective_world_time_ms),
    })
}

/// `POST /api/world/speed` — changes the active session speed preset.
///
/// # Errors
///
/// Returns structured authentication, validation or persistence API errors.
pub async fn set_speed(
    State(state): State<AppState>,
    headers: HeaderMap,
    ApiJson(request): ApiJson<SpeedRequest>,
) -> Result<Json<SpeedResponse>, ApiError> {
    let claims = require_claims(&state, &headers)?;
    let now = now_ms();
    let (session, revision, world_time_ms) = state
        .commit_mutation_command("session.speed", |world| {
            if world.restart_catchup_pending() {
                return Err(crate::error::catching_up_error());
            }
            verify_session(world, &claims)?;
            if world
                .active_session
                .as_ref()
                .is_some_and(|session| session.catching_up)
            {
                return Err(crate::error::catching_up_error());
            }
            world
                .set_speed(&claims.session_id, request.speed, now)
                .map_err(ApiError::from)?;
            session_info(world).ok_or_else(|| {
                ApiError::new(
                    axum::http::StatusCode::CONFLICT,
                    "no_active_session",
                    "No active session",
                )
            })
        })
        .await?;
    let speed = request.speed;
    state.broadcast(json!({
        "type": "session",
        "revision": revision,
        "reason": "speed_changed",
        "active": value_or_null(&session),
        "speed": speed,
        "world_time_ms": world_time_ms,
    }));
    Ok(Json(SpeedResponse {
        revision,
        speed,
        world_time_ms,
    }))
}

/// `GET /api/me` — full summary of the profile in the active session.
///
/// # Errors
///
/// Returns structured authentication or session API errors.
pub async fn me(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<MeResponse>, ApiError> {
    let claims = require_claims(&state, &headers)?;
    let body = {
        let world = state.world.lock().await;
        let profile = verify_session(&world, &claims)?.clone();
        me_response(&world, &profile, lock_rules(&world))
    };
    Ok(Json(body))
}

/// `GET /api/me/notifications` — session-scoped bounded notifications page
/// (newest first) with `limit`, opaque `cursor`, `query` and `unread` filters.
///
/// # Errors
///
/// Returns structured authentication/session or query validation errors.
#[derive(Debug, Deserialize)]
pub struct NotificationsQuery {
    #[serde(default)]
    query: Option<String>,
    #[serde(default)]
    unread: Option<String>,
    #[serde(default)]
    kind: Option<String>,
    #[serde(default)]
    limit: Option<String>,
    #[serde(default)]
    per_page: Option<String>,
    #[serde(default)]
    page: Option<String>,
    #[serde(default)]
    cursor: Option<String>,
}

impl QueryParamSource for NotificationsQuery {
    fn query_param(&self, key: &str) -> Option<&str> {
        match key {
            "query" => self.query.as_deref(),
            "unread" => self.unread.as_deref(),
            "kind" => self.kind.as_deref(),
            "limit" => self.limit.as_deref(),
            "per_page" => self.per_page.as_deref(),
            "page" => self.page.as_deref(),
            "cursor" => self.cursor.as_deref(),
            _ => None,
        }
    }
}

/// Lists the authenticated profile's notifications with optional filters.
///
/// # Errors
///
/// Returns an [`ApiError`] when the session is invalid or query filters are
/// malformed.
pub async fn notifications(
    State(state): State<AppState>,
    headers: HeaderMap,
    ApiQuery(query): ApiQuery<NotificationsQuery>,
) -> Result<Json<NotificationsResponse>, ApiError> {
    let claims = require_claims(&state, &headers)?;
    let search = parse_filter_query(&query, "query", MAX_FILTER_QUERY_BYTES)?
        .map(|value| value.to_ascii_lowercase());
    let unread_only = crate::routes::market::query_bool(&query, "unread")?;
    let kind = parse_filter_query(&query, "kind", MAX_FILTER_QUERY_BYTES)?;
    let world = state.world.lock().await;
    let profile = verify_session(&world, &claims)?;
    let unread_count = profile.unread_notification_count();
    let items: Vec<_> = profile
        .notifications
        .iter()
        .rev()
        .filter(|notification| {
            (!unread_only || !notification.read)
                && kind.as_deref().is_none_or(|kind| notification.kind == kind)
                && search.as_deref().is_none_or(|needle| {
                    notification.title.to_ascii_lowercase().contains(needle)
                        || notification.message.to_ascii_lowercase().contains(needle)
                        || notification.kind.to_ascii_lowercase().contains(needle)
                })
        })
        .map(notification_dto)
        .collect();
    let page = paginate_query(items, &query, 20, 100)?;
    Ok(Json(NotificationsResponse {
        items: page.items,
        total: page.total,
        limit: page.limit,
        next_cursor: page.next_cursor,
        unread_count,
        revision: world.revision,
        world_time_ms: world.world_time_ms,
    }))
}

/// `POST /api/me/notifications/read` — marks notifications read (all or ids).
///
/// # Errors
///
/// Returns structured validation, authentication, conflict or persistence
/// API errors.
pub async fn mark_notifications_read(
    State(state): State<AppState>,
    headers: HeaderMap,
    ApiJson(request): ApiJson<MarkNotificationsReadRequest>,
) -> Result<Json<MarkNotificationsReadResponse>, ApiError> {
    mark_read_inner(&state, &headers, request.all, &request.ids).await
}

/// `POST /api/me/notifications/{id}/read` — marks one notification read.
///
/// # Errors
///
/// Returns structured authentication, conflict or persistence API errors.
pub async fn mark_notification_read(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(raw_id): Path<String>,
) -> Result<Json<MarkNotificationsReadResponse>, ApiError> {
    let id = raw_id.trim().parse::<u64>().map_err(|_| {
        ApiError::bad_request(
            "invalid_request",
            format!("notification id must be a non-negative integer, got `{raw_id}`"),
        )
    })?;
    mark_read_inner(&state, &headers, false, &[id]).await
}

async fn mark_read_inner(
    state: &AppState,
    headers: &HeaderMap,
    all: bool,
    ids: &[u64],
) -> Result<Json<MarkNotificationsReadResponse>, ApiError> {
    if !all {
        if ids.is_empty() {
            return Err(ApiError::bad_request(
                "invalid_request",
                "provide `ids` or set `all: true`",
            ));
        }
        if ids.len() > 100 {
            return Err(ApiError::bad_request(
                "invalid_request",
                "at most 100 notification ids may be marked per request",
            ));
        }
    }
    let claims = crate::routes::market::mutation_claims(state, headers)?;
    let now = now_ms();
    let noop = {
        let world = state.world.lock().await;
        let owner = crate::routes::market::verified_owner(&world, &claims)?;
        let profile = world
            .profile(&owner)
            .ok_or(engine::WorldError::ProfileNotFound)?;
        let has_unread = profile
            .notifications
            .iter()
            .any(|notification| !notification.read && (all || ids.contains(&notification.id)));
        if has_unread {
            None
        } else {
            Some((
                profile.unread_notification_count(),
                world.revision,
                world.world_time_ms,
            ))
        }
    };
    if let Some((unread_count, revision, world_time_ms)) = noop {
        return Ok(Json(MarkNotificationsReadResponse {
            revision,
            world_time_ms,
            marked_read: 0,
            unread_count,
        }));
    }
    let ((marked_read, unread_count, mutated), revision, world_time_ms) = state
        .commit_mutation_if(|world| {
            let owner = crate::routes::market::verified_owner(world, &claims)?;
            let before = world.revision;
            let (marked, unread) = world
                .mark_notifications_read(&owner, all, ids, now)
                .map_err(ApiError::from)?;
            let mutated = world.revision != before;
            Ok(((marked, unread, mutated), mutated))
        })
        .await?;
    if mutated {
        let world = state.world.lock().await;
        crate::routes::market::broadcast_market_revision(state, &world, "notifications_read");
    }
    Ok(Json(MarkNotificationsReadResponse {
        revision,
        world_time_ms,
        marked_read,
        unread_count,
    }))
}
