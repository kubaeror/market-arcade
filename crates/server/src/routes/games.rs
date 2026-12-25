//! VAULT730 Games Arcade phase-B HTTP routes: public case catalog/detail/feed,
//! atomic case opening, session history/stats/preferences, read-only
//! progression and idempotent cosmetic claims, public derived leaderboards,
//! Upgrader target search/preview/execute, Case Battle quote/execute and
//! result-action preview/execute endpoints.

use axum::extract::{Path, RawQuery, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use engine::WorldError;
use engine::games::{
    BattleQuote, BattleRequest, BattleResult, ClaimGameProgressionRequest,
    ClaimGameProgressionResult, GameCaseQuery, GameFeedPage, GameHistoryPage, GameLeaderboardPage,
    GamePreferencesPatch, GameProgressionView, GameResultSellPreview, GameResultSellRequest,
    GameResultSellResult, GameStatsView, GamesPreferences, OpenGameCasesRequest,
    OpenGameCasesResult, UpgradePreviewResult, UpgradeRequest, UpgradeResult, UpgraderTargetPage,
    UpgraderTargetRequest,
};
use serde::Serialize;

use crate::dto::RevisionEnvelope;
use crate::dto::games::{
    BattleQuoteResponse, ClaimGameProgressionResponse, GameCaseDetailResponse, GameFeedResponse,
    GameHistoryResponse, GameLeaderboardResponse, GameOverviewResponse, GamePreferencesResponse,
    GameProgressionResponse, GameResultSellPreviewResponse, GameStatsResponse,
    UpgradePreviewResponse, UpgraderTargetResponse,
};
use crate::dto::games::{
    OpenCaseBody, case_sort_wire, leaderboard_board_wire, leaderboard_scope_wire, parse_case_query,
    parse_feed_limit, parse_history_query, parse_leaderboards_query, parse_query_map,
    sort_order_wire,
};
use crate::error::ApiError;
use crate::extract::ApiJson;
use crate::http_cache::{CacheMeta, EtagBuilder, not_modified, with_cache_headers};
use crate::idempotency::{
    into_http_response, request_hash, require_idempotency_key, response_value,
};
use crate::routes::market::{
    broadcast_market_revision, mutation_claims, optional_viewer, verified_owner,
    verified_read_owner,
};
use crate::state::{AppState, now_ms};

#[derive(Serialize)]
struct OpenCaseHash {
    case_id: String,
    qty: Option<u32>,
}

#[derive(Serialize)]
struct ResultSellHash<'a> {
    items: &'a [engine::games::GameResultItemRef],
    threshold_cents: Option<i64>,
}

/// Games Arcade sub-router (paths relative to `/api`).
pub fn router() -> Router<AppState> {
    Router::new()
        .route("/games/overview", get(overview))
        .route("/games/cases", get(overview))
        .route("/games/cases/{case_id}", get(case_detail))
        .route("/games/cases/{case_id}/open", post(open_case))
        .route("/games/history", get(history))
        .route("/games/stats", get(stats))
        .route(
            "/games/preferences",
            get(preferences).patch(patch_preferences),
        )
        .route("/games/feed", get(feed))
        .route("/games/progression", get(progression))
        .route("/games/progression/claim", post(progression_claim))
        .route("/games/leaderboards", get(leaderboards))
        .route("/games/upgrader/targets", post(upgrader_targets))
        .route("/games/upgrader/preview", post(upgrader_preview))
        .route("/games/upgrader/execute", post(upgrader_execute))
        .route("/games/battles/quote", post(battle_quote))
        .route("/games/battles", post(battle_execute))
        .route(
            "/games/result-actions/sell-to-vault/preview",
            post(result_action_preview),
        )
        .route(
            "/games/result-actions/sell-to-vault",
            post(result_action_execute),
        )
}

fn parse_query(raw: Option<&str>) -> Result<std::collections::BTreeMap<String, String>, ApiError> {
    parse_query_map(raw)
}

fn validate_season_in_world(
    world: &engine::world::World,
    query: &GameCaseQuery,
) -> Result<(), ApiError> {
    if let Some(season_id) = query.season_id.as_deref()
        && world.games_catalog.is_available()
        && world.games_catalog.season(season_id).is_none()
    {
        return Err(ApiError::bad_request(
            "invalid_request",
            format!("invalid `season` value `{season_id}`"),
        ));
    }
    Ok(())
}

fn overview_etag(state: &AppState, world: &engine::world::World, query: &GameCaseQuery) -> String {
    EtagBuilder::new("games.overview")
        .field("catalog_version", state.catalog.catalog_version.as_str())
        .field("content_version", state.content.content_version.as_str())
        .opt_field(
            "games_version",
            world.games_catalog.version().map(str::to_string),
        )
        .field("world_revision", world.revision.to_string())
        .field("world_time_ms", world.world_time_ms.to_string())
        .opt_field(
            "family",
            query.family.map(|family| family.as_str().to_string()),
        )
        .opt_field("season", query.season_id.clone())
        .opt_field("available", query.available.map(|value| value.to_string()))
        .opt_field(
            "rarity",
            query.rarity.map(|rarity| rarity.as_str().to_string()),
        )
        .opt_field(
            "pool_type",
            query.pool_type.map(|pool| pool.as_str().to_string()),
        )
        .opt_field("event_tag", query.event_tag.clone())
        .field("sort", case_sort_wire(query.sort))
        .field("order", sort_order_wire(query.order))
        .finish()
}

fn case_detail_etag(state: &AppState, world: &engine::world::World, case_id: &str) -> String {
    EtagBuilder::new("games.case_detail")
        .field("catalog_version", state.catalog.catalog_version.as_str())
        .field("content_version", state.content.content_version.as_str())
        .opt_field(
            "games_version",
            world.games_catalog.version().map(str::to_string),
        )
        .field("world_revision", world.revision.to_string())
        .field("world_time_ms", world.world_time_ms.to_string())
        .field("case_id", case_id.to_string())
        .finish()
}

fn feed_etag(state: &AppState, world: &engine::world::World, limit: usize) -> String {
    EtagBuilder::new("games.feed")
        .field("catalog_version", state.catalog.catalog_version.as_str())
        .field("content_version", state.content.content_version.as_str())
        .opt_field(
            "games_version",
            world.games_catalog.version().map(str::to_string),
        )
        .field("world_revision", world.revision.to_string())
        .field("world_time_ms", world.world_time_ms.to_string())
        .field("limit", limit.to_string())
        .finish()
}

fn leaderboards_etag(
    state: &AppState,
    world: &engine::world::World,
    query: &engine::games::GameLeaderboardQuery,
    limit: u32,
) -> String {
    EtagBuilder::new("games.leaderboards")
        .field("catalog_version", state.catalog.catalog_version.as_str())
        .field("content_version", state.content.content_version.as_str())
        .opt_field(
            "games_version",
            world.games_catalog.version().map(str::to_string),
        )
        .field("world_revision", world.revision.to_string())
        .field("world_time_ms", world.world_time_ms.to_string())
        .field("scope", leaderboard_scope_wire(query.scope))
        .field("board", leaderboard_board_wire(query.board))
        .field("limit", limit.to_string())
        .finish()
}

fn envelope<T: Serialize>(revision: u64, world_time_ms: i64, data: T) -> RevisionEnvelope<T> {
    RevisionEnvelope {
        revision,
        world_time_ms,
        data,
    }
}

/// `GET /api/games/overview` and alias `GET /api/games/cases` — public case
/// catalog with strict filters/sort, availability, Case of the Day and live
/// EV/RTP, plus strong ETag/304 caching.
///
/// # Errors
///
/// Returns `400 invalid_request` for unknown/invalid/duplicate query
/// parameters and fail-closed pricing errors.
#[allow(clippy::too_many_lines)]
pub async fn overview(
    State(state): State<AppState>,
    headers: HeaderMap,
    RawQuery(raw): RawQuery,
) -> Result<Response, ApiError> {
    let query = parse_case_query(&parse_query(raw.as_deref())?)?;
    let world = state.world.lock().await;
    validate_season_in_world(&world, &query)?;
    let overview: engine::games::GameCasesOverview =
        world.games_overview(&query).map_err(ApiError::from)?;
    let etag = overview_etag(&state, &world, &query);
    let cache = CacheMeta::public(etag);
    if let Some(response) = not_modified(&headers, &cache) {
        return Ok(response);
    }
    state.record_read_model_build();
    let body: GameOverviewResponse = envelope(world.revision, world.world_time_ms, overview);
    Ok(with_cache_headers(Json(body).into_response(), &cache))
}

/// `GET /api/games/cases/{case_id}` — public full case detail with explicit
/// drop table and strong ETag/304 caching.
///
/// # Errors
///
/// Returns `503 games_unavailable` without an artifact, `404
/// game_case_not_found` for unknown ids and fail-closed pricing errors.
pub async fn case_detail(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(case_id): Path<String>,
) -> Result<Response, ApiError> {
    let world = state.world.lock().await;
    if !world.games_catalog.is_available() {
        return Err(ApiError::from(WorldError::GamesUnavailable));
    }
    if world.games_catalog.case(&case_id).is_none() {
        return Err(ApiError::from(WorldError::GameCaseNotFound(case_id)));
    }
    let detail = world.game_case_detail(&case_id).map_err(ApiError::from)?;
    let etag = case_detail_etag(&state, &world, &case_id);
    let cache = CacheMeta::public(etag);
    if let Some(response) = not_modified(&headers, &cache) {
        return Ok(response);
    }
    state.record_read_model_build();
    let body: GameCaseDetailResponse = envelope(world.revision, world.world_time_ms, detail);
    Ok(with_cache_headers(Json(body).into_response(), &cache))
}

/// `POST /api/games/cases/{case_id}/open` — atomic single/bulk case open with
/// a required idempotency key and persisted replay cache.
///
/// # Errors
///
/// Returns structured auth/body/idempotency/funds/case-availability errors or
/// `503 games_unavailable`.
#[allow(clippy::too_many_lines)]
pub async fn open_case(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(case_id): Path<String>,
    ApiJson(body): ApiJson<OpenCaseBody>,
) -> Result<Response, ApiError> {
    let claims = mutation_claims(&state, &headers)?;
    let key = require_idempotency_key(&headers)?;
    let hash = request_hash(&OpenCaseHash {
        case_id: case_id.clone(),
        qty: body.qty,
    })?;
    let request = OpenGameCasesRequest { qty: body.qty };
    let now = now_ms();
    let commit = state
        .commit_idempotent_mutation(
            &claims.profile_id,
            "games.cases.open",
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
                    .open_game_cases(&owner, &case_id, &request, now)
                    .map_err(ApiError::from)
            },
            |outcome: OpenGameCasesResult, revision, world_time_ms| {
                response_value(&envelope::<OpenGameCasesResult>(
                    revision,
                    world_time_ms,
                    outcome,
                ))
            },
        )
        .await?;
    if !commit.replayed {
        let world = state.world.lock().await;
        broadcast_market_revision(&state, &world, "games_case_open");
    }
    Ok(into_http_response(commit))
}

/// `GET /api/games/history` — session-scoped bounded history page readable
/// even without a games artifact.
///
/// # Errors
///
/// Returns structured auth/query/profile errors.
pub async fn history(
    State(state): State<AppState>,
    headers: HeaderMap,
    RawQuery(raw): RawQuery,
) -> Result<Json<GameHistoryResponse>, ApiError> {
    let claims = mutation_claims(&state, &headers)?;
    let query = parse_history_query(&parse_query(raw.as_deref())?)?;
    let world = state.world.lock().await;
    let owner = verified_read_owner(&world, &claims)?;
    let page: GameHistoryPage = world
        .game_history(&owner, query.cursor.as_deref(), query.limit)
        .map_err(ApiError::from)?;
    Ok(Json(envelope(world.revision, world.world_time_ms, page)))
}

/// `GET /api/games/stats` — session-scoped lifetime and current-season stats.
///
/// # Errors
///
/// Returns structured auth/profile errors.
pub async fn stats(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<GameStatsResponse>, ApiError> {
    let claims = mutation_claims(&state, &headers)?;
    let world = state.world.lock().await;
    let owner = verified_read_owner(&world, &claims)?;
    let view: GameStatsView = world.game_stats(&owner).map_err(ApiError::from)?;
    Ok(Json(envelope(world.revision, world.world_time_ms, view)))
}

/// `GET /api/games/preferences` — session-scoped preferences/favorites.
///
/// # Errors
///
/// Returns structured auth/profile errors.
pub async fn preferences(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<GamePreferencesResponse>, ApiError> {
    let claims = mutation_claims(&state, &headers)?;
    let world = state.world.lock().await;
    let owner = verified_read_owner(&world, &claims)?;
    let prefs: GamesPreferences = world.game_preferences(&owner).map_err(ApiError::from)?;
    Ok(Json(envelope(world.revision, world.world_time_ms, prefs)))
}

/// `PATCH /api/games/preferences` — bounded preferences update with a required
/// idempotency key and canonical absent-vs-null patch hashing.
///
/// # Errors
///
/// Returns structured body/auth/idempotency/preference errors.
pub async fn patch_preferences(
    State(state): State<AppState>,
    headers: HeaderMap,
    ApiJson(patch): ApiJson<GamePreferencesPatch>,
) -> Result<Response, ApiError> {
    let claims = mutation_claims(&state, &headers)?;
    let key = require_idempotency_key(&headers)?;
    let hash = request_hash(&patch)?;
    let commit = state
        .commit_idempotent_mutation(
            &claims.profile_id,
            "games.preferences.patch",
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
                    .update_game_preferences(&owner, &patch)
                    .map_err(ApiError::from)
            },
            |prefs: GamesPreferences, revision, world_time_ms| {
                response_value(&envelope::<GamesPreferences>(
                    revision,
                    world_time_ms,
                    prefs,
                ))
            },
        )
        .await?;
    if !commit.replayed {
        let world = state.world.lock().await;
        broadcast_market_revision(&state, &world, "games_preferences_patch");
    }
    Ok(into_http_response(commit))
}

/// `GET /api/games/feed` — public bounded live-drop feed with strong ETag/304
/// caching.
///
/// # Errors
///
/// Returns `400 invalid_request` for invalid/duplicate query parameters.
pub async fn feed(
    State(state): State<AppState>,
    headers: HeaderMap,
    RawQuery(raw): RawQuery,
) -> Result<Response, ApiError> {
    let limit = parse_feed_limit(&parse_query(raw.as_deref())?)?;
    let world = state.world.lock().await;
    let cache = CacheMeta::public(feed_etag(&state, &world, limit));
    if let Some(response) = not_modified(&headers, &cache) {
        return Ok(response);
    }
    state.record_read_model_build();
    let page: GameFeedPage = world.game_feed(Some(limit)).map_err(ApiError::from)?;
    let body: GameFeedResponse = envelope(world.revision, world.world_time_ms, page);
    Ok(with_cache_headers(Json(body).into_response(), &cache))
}

/// `GET /api/games/progression` — session-scoped read-only Arcade Pass,
/// season missions, achievements and earned titles with an effective
/// current-season view; never commits a mutation or resets stored state.
///
/// # Errors
///
/// Returns structured auth/profile errors or `503 games_unavailable` without
/// an attached games artifact.
pub async fn progression(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<GameProgressionResponse>, ApiError> {
    let claims = mutation_claims(&state, &headers)?;
    let world = state.world.lock().await;
    let owner = verified_read_owner(&world, &claims)?;
    let view: GameProgressionView = world.game_progression(&owner).map_err(ApiError::from)?;
    Ok(Json(envelope(world.revision, world.world_time_ms, view)))
}

/// `POST /api/games/progression/claim` — session-scoped atomic cosmetic claim
/// with a required idempotency key and persisted replay cache; canonical hash
/// covers the decoded request including expected `season_index`.
///
/// # Errors
///
/// Returns structured auth/body/idempotency/claim errors (`409
/// stale_season_claim`, `400 invalid_game_request`) or `503 games_unavailable`.
pub async fn progression_claim(
    State(state): State<AppState>,
    headers: HeaderMap,
    ApiJson(request): ApiJson<ClaimGameProgressionRequest>,
) -> Result<Response, ApiError> {
    let claims = mutation_claims(&state, &headers)?;
    let key = require_idempotency_key(&headers)?;
    let hash = request_hash(&request)?;
    let now = now_ms();
    let commit = state
        .commit_idempotent_mutation(
            &claims.profile_id,
            "games.progression.claim",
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
                    .claim_game_progression(&owner, &request, now)
                    .map_err(ApiError::from)
            },
            |result: ClaimGameProgressionResult, revision, world_time_ms| {
                let body: ClaimGameProgressionResponse = envelope(revision, world_time_ms, result);
                response_value(&body)
            },
        )
        .await?;
    if !commit.replayed {
        let world = state.world.lock().await;
        broadcast_market_revision(&state, &world, "games_progression_claim");
    }
    Ok(into_http_response(commit))
}

/// `GET /api/games/leaderboards` — public derived leaderboard page with a
/// strict whitelist query (`scope` and `board` required, optional `limit`
/// `1..=20`), strong public ETag/304 revalidation and no private profile data.
///
/// # Errors
///
/// Returns `400 invalid_request` for missing/invalid/duplicate query
/// parameters or `503 games_unavailable` without an attached games artifact.
pub async fn leaderboards(
    State(state): State<AppState>,
    headers: HeaderMap,
    RawQuery(raw): RawQuery,
) -> Result<Response, ApiError> {
    let query = parse_leaderboards_query(&parse_query(raw.as_deref())?)?;
    let world = state.world.lock().await;
    let page: GameLeaderboardPage = world.game_leaderboards(&query).map_err(ApiError::from)?;
    let cache = CacheMeta::public(leaderboards_etag(&state, &world, &query, page.limit));
    if let Some(response) = not_modified(&headers, &cache) {
        return Ok(response);
    }
    state.record_read_model_build();
    let body: GameLeaderboardResponse = envelope(world.revision, world.world_time_ms, page);
    Ok(with_cache_headers(Json(body).into_response(), &cache))
}

/// `POST /api/games/upgrader/targets` — public/optional-session read-only
/// Upgrader target search with presets, filters and profile favorites.
/// POST responses are not cached.
///
/// # Errors
///
/// Returns `401 unauthorized` for anonymous `favorites_only`, `400
/// invalid_game_request` for invalid bounds/cursors/categories/presets,
/// `422 invalid_request` for unknown fields/shapes and `503
/// games_unavailable` without an artifact.
pub async fn upgrader_targets(
    State(state): State<AppState>,
    headers: HeaderMap,
    ApiJson(request): ApiJson<UpgraderTargetRequest>,
) -> Result<Json<UpgraderTargetResponse>, ApiError> {
    let world = state.world.lock().await;
    let viewer = optional_viewer(&state, &headers, &world);
    if request.favorites_only == Some(true) && viewer.is_none() {
        return Err(ApiError::unauthorized(
            "favorites_only requires an active profile session",
        ));
    }
    let page: UpgraderTargetPage = world
        .upgrader_targets(viewer.as_deref(), &request)
        .map_err(ApiError::from)?;
    Ok(Json(envelope(world.revision, world.world_time_ms, page)))
}

/// `POST /api/games/upgrader/preview` — session-scoped read-only Upgrader
/// preview. Business-invalid requests return HTTP 200 with `valid: false` and
/// structured errors; never mutates, caches or consumes the serial/RNG.
///
/// # Errors
///
/// Returns structured auth/profile/request errors or `503 games_unavailable`.
pub async fn upgrader_preview(
    State(state): State<AppState>,
    headers: HeaderMap,
    ApiJson(request): ApiJson<UpgradeRequest>,
) -> Result<Json<UpgradePreviewResponse>, ApiError> {
    let claims = mutation_claims(&state, &headers)?;
    let world = state.world.lock().await;
    let owner = verified_read_owner(&world, &claims)?;
    let preview: UpgradePreviewResult = world
        .preview_upgrade(&owner, &request)
        .map_err(ApiError::from)?;
    Ok(Json(envelope(world.revision, world.world_time_ms, preview)))
}

/// `POST /api/games/upgrader/execute` — session-scoped atomic single/ladder
/// Upgrader execution with a required idempotency key and persisted replay
/// cache; validation failures are structured and never cached.
///
/// # Errors
///
/// Returns structured auth/body/idempotency/upgrade errors or `503
/// games_unavailable`.
#[allow(clippy::too_many_lines)]
pub async fn upgrader_execute(
    State(state): State<AppState>,
    headers: HeaderMap,
    ApiJson(request): ApiJson<UpgradeRequest>,
) -> Result<Response, ApiError> {
    let claims = mutation_claims(&state, &headers)?;
    let key = require_idempotency_key(&headers)?;
    let hash = request_hash(&request)?;
    let now = now_ms();
    let commit = state
        .commit_idempotent_mutation(
            &claims.profile_id,
            "games.upgrader.execute",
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
                    .execute_upgrade(&owner, &request, now)
                    .map_err(ApiError::from)
            },
            |result: UpgradeResult, revision, world_time_ms| {
                response_value(&envelope::<UpgradeResult>(revision, world_time_ms, result))
            },
        )
        .await?;
    if !commit.replayed {
        let world = state.world.lock().await;
        broadcast_market_revision(&state, &world, "games_upgrader_execute");
    }
    Ok(into_http_response(commit))
}

/// `POST /api/games/battles/quote` — session-scoped read-only Case Battle
/// quote. Business-invalid requests return HTTP 200 with `valid: false` and
/// structured errors; never mutates, caches, consumes serial/RNG, broadcasts
/// or embeds favorite flags.
///
/// # Errors
///
/// Returns structured auth/profile errors or `503 games_unavailable`.
pub async fn battle_quote(
    State(state): State<AppState>,
    headers: HeaderMap,
    ApiJson(request): ApiJson<BattleRequest>,
) -> Result<Json<BattleQuoteResponse>, ApiError> {
    let claims = mutation_claims(&state, &headers)?;
    let world = state.world.lock().await;
    let owner = verified_read_owner(&world, &claims)?;
    let quote: BattleQuote = world
        .battle_quote(&owner, &request)
        .map_err(ApiError::from)?;
    Ok(Json(envelope(world.revision, world.world_time_ms, quote)))
}

/// `POST /api/games/battles` — session-scoped atomic Case Battle execution
/// with a required idempotency key and persisted replay cache; validation
/// failures are structured and never cached.
///
/// # Errors
///
/// Returns structured auth/body/idempotency/battle errors or `503
/// games_unavailable`.
#[allow(clippy::too_many_lines)]
pub async fn battle_execute(
    State(state): State<AppState>,
    headers: HeaderMap,
    ApiJson(request): ApiJson<BattleRequest>,
) -> Result<Response, ApiError> {
    let claims = mutation_claims(&state, &headers)?;
    let key = require_idempotency_key(&headers)?;
    let hash = request_hash(&request)?;
    let now = now_ms();
    let commit = state
        .commit_idempotent_mutation(
            &claims.profile_id,
            "games.battles.execute",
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
                    .execute_case_battle(&owner, &request, now)
                    .map_err(ApiError::from)
            },
            |result: BattleResult, revision, world_time_ms| {
                response_value(&envelope::<BattleResult>(revision, world_time_ms, result))
            },
        )
        .await?;
    if !commit.replayed {
        let world = state.world.lock().await;
        broadcast_market_revision(&state, &world, "games_battle_execute");
    }
    Ok(into_http_response(commit))
}

/// `POST /api/games/result-actions/sell-to-vault/preview` — session-scoped
/// read-only batch preview. Business-invalid items return HTTP 200 per-item
/// errors with `can_execute: false`; never mutates, caches or broadcasts.
///
/// # Errors
///
/// Returns structured auth/profile/request/games-unavailable errors.
pub async fn result_action_preview(
    State(state): State<AppState>,
    headers: HeaderMap,
    ApiJson(request): ApiJson<GameResultSellRequest>,
) -> Result<Json<GameResultSellPreviewResponse>, ApiError> {
    let claims = mutation_claims(&state, &headers)?;
    let world = state.world.lock().await;
    let owner = verified_read_owner(&world, &claims)?;
    let preview: GameResultSellPreview = world
        .sell_game_results_preview(&owner, &request)
        .map_err(ApiError::from)?;
    Ok(Json(envelope(world.revision, world.world_time_ms, preview)))
}

/// `POST /api/games/result-actions/sell-to-vault` — all-or-nothing atomic
/// batch sale delegating to exact-lot VAULT buyback with a required
/// idempotency key and persisted replay cache.
///
/// # Errors
///
/// Returns structured auth/body/idempotency/result-action errors or `503
/// games_unavailable`.
#[allow(clippy::too_many_lines)]
pub async fn result_action_execute(
    State(state): State<AppState>,
    headers: HeaderMap,
    ApiJson(request): ApiJson<GameResultSellRequest>,
) -> Result<Response, ApiError> {
    let claims = mutation_claims(&state, &headers)?;
    let key = require_idempotency_key(&headers)?;
    let hash = request_hash(&ResultSellHash {
        items: &request.items,
        threshold_cents: request.threshold_cents,
    })?;
    let now = now_ms();
    let commit = state
        .commit_idempotent_mutation(
            &claims.profile_id,
            "games.result_actions.sell_to_vault",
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
                    .sell_game_results_to_vault(&owner, &request, now)
                    .map_err(ApiError::from)
            },
            |result: GameResultSellResult, revision, world_time_ms| {
                response_value(&envelope::<GameResultSellResult>(
                    revision,
                    world_time_ms,
                    result,
                ))
            },
        )
        .await?;
    if !commit.replayed {
        let world = state.world.lock().await;
        broadcast_market_revision(&state, &world, "games_result_sell_to_vault");
    }
    Ok(into_http_response(commit))
}
