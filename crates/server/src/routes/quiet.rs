//! Task 7 Quiet Desk routes: Cipher-gated, own-profile only. No public SSE
//! broadcasts are emitted for Quiet reads or mutations.

use axum::Json;
use axum::extract::{Path, State};
use axum::http::HeaderMap;
use engine::quiet::{QuietDealRequest, QuietHistoryFilter, QuietIndicationRequest};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::dto::vault::RevisionEnvelope;
use crate::error::ApiError;
use crate::extract::{ApiJson, ApiQuery};
use crate::routes::market::{mutation_claims, verified_owner, verified_read_owner};
use crate::routes::pagination::{QueryParamSource, paginate_query};
use crate::state::AppState;

#[derive(Debug, Deserialize)]
pub struct DeclineBody {
    #[serde(default)]
    pub reason: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct QuietQuery {
    #[serde(default)]
    pub profile_id: Option<String>,
    #[serde(default)]
    pub status: Option<String>,
    #[serde(default)]
    pub limit: Option<String>,
    #[serde(default)]
    pub per_page: Option<String>,
    #[serde(default)]
    pub page: Option<String>,
    #[serde(default)]
    pub cursor: Option<String>,
}

impl QueryParamSource for QuietQuery {
    fn query_param(&self, key: &str) -> Option<&str> {
        match key {
            "profile_id" => self.profile_id.as_deref(),
            "status" => self.status.as_deref(),
            "limit" => self.limit.as_deref(),
            "per_page" => self.per_page.as_deref(),
            "page" => self.page.as_deref(),
            "cursor" => self.cursor.as_deref(),
            _ => None,
        }
    }
}

pub fn router() -> axum::Router<AppState> {
    use axum::routing::{get, post};
    axum::Router::new()
        .route("/quiet/indications", get(indications))
        .route("/quiet/counterparties", get(counterparties))
        .route("/quiet/exposure", get(exposure))
        .route("/quiet/history", get(history))
        .route("/quiet/deals", get(deals))
        .route("/quiet/deals/{id}", get(deal_detail))
        .route("/quiet/quote", post(quote))
        .route("/quiet/preview", post(quote))
        .route("/quiet/execute", post(execute))
        .route("/quiet/offers", post(create_offer))
        .route("/quiet/deals/{id}/accept", post(accept_deal))
        .route("/quiet/deals/{id}/decline", post(decline_deal))
        .route("/quiet/deals/{id}/cancel", post(cancel_deal))
        .route("/quiet/deals/{id}/counter", post(counter_deal))
}

fn check_foreign_query(query: &QuietQuery, owner: &str) -> Result<(), ApiError> {
    if let Some(profile_id) = query.profile_id.as_deref().map(str::trim)
        && !profile_id.is_empty()
        && profile_id != owner
    {
        return Err(ApiError::forbidden(
            "Quiet Desk data is restricted to the active profile",
        ));
    }
    Ok(())
}

fn parse_indication_or_deal(body: &Value) -> Result<QuietAction, ApiError> {
    let has_indication = body
        .get("indication_id")
        .and_then(Value::as_str)
        .is_some_and(|value| !value.trim().is_empty());
    if has_indication {
        let request: QuietIndicationRequest =
            serde_json::from_value(body.clone()).map_err(|err| {
                ApiError::bad_request("invalid_request", format!("invalid quiet request: {err}"))
            })?;
        Ok(QuietAction::Indication(request))
    } else {
        let request: QuietDealRequest = serde_json::from_value(body.clone()).map_err(|err| {
            ApiError::bad_request("invalid_request", format!("invalid quiet request: {err}"))
        })?;
        Ok(QuietAction::Deal(request))
    }
}

enum QuietAction {
    Indication(QuietIndicationRequest),
    Deal(QuietDealRequest),
}

async fn counterparties(
    State(state): State<AppState>,
    headers: HeaderMap,
    ApiQuery(query): ApiQuery<QuietQuery>,
) -> Result<Json<Value>, ApiError> {
    let claims = mutation_claims(&state, &headers)?;
    let world = state.world.lock().await;
    let owner = verified_read_owner(&world, &claims)?;
    check_foreign_query(&query, &owner)?;
    let items = world
        .quiet_counterparty_inventories(&owner)
        .map_err(ApiError::from)?;
    let page = paginate_query(items, &query, 50, 200)?;
    Ok(Json(json!({
        "items": page.items,
        "total": page.total,
        "limit": page.limit,
        "next_cursor": page.next_cursor,
        "revision": world.revision,
        "world_time_ms": world.world_time_ms,
    })))
}

async fn indications(
    State(state): State<AppState>,
    headers: HeaderMap,
    ApiQuery(query): ApiQuery<QuietQuery>,
) -> Result<Json<Value>, ApiError> {
    let claims = mutation_claims(&state, &headers)?;
    let world = state.world.lock().await;
    let owner = verified_read_owner(&world, &claims)?;
    check_foreign_query(&query, &owner)?;
    let items = world.quiet_indications(&owner).map_err(ApiError::from)?;
    let page = paginate_query(items, &query, 50, 200)?;
    Ok(Json(json!({
        "items": page.items,
        "total": page.total,
        "limit": page.limit,
        "next_cursor": page.next_cursor,
        "revision": world.revision,
        "world_time_ms": world.world_time_ms,
    })))
}

async fn exposure(
    State(state): State<AppState>,
    headers: HeaderMap,
    ApiQuery(query): ApiQuery<QuietQuery>,
) -> Result<Json<RevisionEnvelope<engine::quiet::QuietExposureView>>, ApiError> {
    let claims = mutation_claims(&state, &headers)?;
    let world = state.world.lock().await;
    let owner = verified_read_owner(&world, &claims)?;
    check_foreign_query(&query, &owner)?;
    let view = world.quiet_exposure(&owner).map_err(ApiError::from)?;
    Ok(Json(RevisionEnvelope {
        revision: world.revision,
        world_time_ms: world.world_time_ms,
        data: view,
    }))
}

async fn history(
    State(state): State<AppState>,
    headers: HeaderMap,
    ApiQuery(query): ApiQuery<QuietQuery>,
) -> Result<Json<Value>, ApiError> {
    let claims = mutation_claims(&state, &headers)?;
    let world = state.world.lock().await;
    let owner = verified_read_owner(&world, &claims)?;
    check_foreign_query(&query, &owner)?;
    let items = world.quiet_history(&owner).map_err(ApiError::from)?;
    let page = paginate_query(items, &query, 50, 200)?;
    Ok(Json(json!({
        "items": page.items,
        "total": page.total,
        "limit": page.limit,
        "next_cursor": page.next_cursor,
        "revision": world.revision,
        "world_time_ms": world.world_time_ms,
    })))
}

async fn deals(
    State(state): State<AppState>,
    headers: HeaderMap,
    ApiQuery(query): ApiQuery<QuietQuery>,
) -> Result<Json<Value>, ApiError> {
    let claims = mutation_claims(&state, &headers)?;
    let world = state.world.lock().await;
    let owner = verified_read_owner(&world, &claims)?;
    check_foreign_query(&query, &owner)?;
    let status = query
        .status
        .as_deref()
        .map(|value| value.trim().to_ascii_lowercase())
        .filter(|value| !value.is_empty());
    let filter = QuietHistoryFilter { status };
    let items = world.quiet_deals(&owner, &filter).map_err(ApiError::from)?;
    let page = paginate_query(items, &query, 50, 200)?;
    Ok(Json(json!({
        "items": page.items,
        "total": page.total,
        "limit": page.limit,
        "next_cursor": page.next_cursor,
        "revision": world.revision,
        "world_time_ms": world.world_time_ms,
    })))
}

async fn deal_detail(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
    ApiQuery(query): ApiQuery<QuietQuery>,
) -> Result<Json<RevisionEnvelope<engine::quiet::QuietDeal>>, ApiError> {
    let claims = mutation_claims(&state, &headers)?;
    let world = state.world.lock().await;
    let owner = verified_read_owner(&world, &claims)?;
    check_foreign_query(&query, &owner)?;
    let deal = world.quiet_deal(&owner, &id).map_err(ApiError::from)?;
    Ok(Json(RevisionEnvelope {
        revision: world.revision,
        world_time_ms: world.world_time_ms,
        data: deal,
    }))
}

async fn quote(
    State(state): State<AppState>,
    headers: HeaderMap,
    ApiJson(body): ApiJson<Value>,
) -> Result<Json<RevisionEnvelope<engine::quiet::QuietQuotePreview>>, ApiError> {
    let claims = mutation_claims(&state, &headers)?;
    let action = parse_indication_or_deal(&body)?;
    let world = state.world.lock().await;
    let owner = verified_owner(&world, &claims)?;
    let preview = match action {
        QuietAction::Indication(request) => world
            .preview_quiet_indication(&owner, &request)
            .map_err(ApiError::from)?,
        QuietAction::Deal(request) => world
            .preview_quiet_deal(&owner, &request)
            .map_err(ApiError::from)?,
    };
    Ok(Json(RevisionEnvelope {
        revision: world.revision,
        world_time_ms: world.world_time_ms,
        data: preview,
    }))
}

async fn execute(
    State(state): State<AppState>,
    headers: HeaderMap,
    ApiJson(body): ApiJson<Value>,
) -> Result<Json<RevisionEnvelope<engine::quiet::QuietDeal>>, ApiError> {
    let claims = mutation_claims(&state, &headers)?;
    let action = parse_indication_or_deal(&body)?;
    let now = crate::state::now_ms();
    let (result, revision, world_time_ms) = state
        .commit_mutation(|world| {
            let owner = verified_owner(world, &claims)?;
            match action {
                QuietAction::Indication(request) => world
                    .execute_quiet_indication(&owner, &request, now)
                    .map_err(ApiError::from),
                QuietAction::Deal(request) => world
                    .create_quiet_deal(&owner, &request, now)
                    .map_err(ApiError::from),
            }
        })
        .await?;
    // Quiet mutations are intentionally persisted without a public SSE event.
    Ok(Json(RevisionEnvelope {
        revision,
        world_time_ms,
        data: result,
    }))
}

async fn create_offer(
    State(state): State<AppState>,
    headers: HeaderMap,
    ApiJson(request): ApiJson<QuietDealRequest>,
) -> Result<Json<RevisionEnvelope<engine::quiet::QuietDeal>>, ApiError> {
    let claims = mutation_claims(&state, &headers)?;
    let now = crate::state::now_ms();
    let (result, revision, world_time_ms) = state
        .commit_mutation(|world| {
            let owner = verified_owner(world, &claims)?;
            let result = world
                .create_quiet_deal(&owner, &request, now)
                .map_err(ApiError::from)?;
            Ok(result)
        })
        .await?;
    Ok(Json(RevisionEnvelope {
        revision,
        world_time_ms,
        data: result,
    }))
}

async fn accept_deal(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Result<Json<RevisionEnvelope<engine::quiet::QuietDeal>>, ApiError> {
    let claims = mutation_claims(&state, &headers)?;
    let now = crate::state::now_ms();
    let (result, revision, world_time_ms) = state
        .commit_mutation(|world| {
            let owner = verified_owner(world, &claims)?;
            let result = world
                .accept_quiet_deal(&owner, &id, now)
                .map_err(ApiError::from)?;
            Ok(result)
        })
        .await?;
    Ok(Json(RevisionEnvelope {
        revision,
        world_time_ms,
        data: result,
    }))
}

async fn decline_deal(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
    ApiJson(body): ApiJson<DeclineBody>,
) -> Result<Json<RevisionEnvelope<engine::quiet::QuietDeal>>, ApiError> {
    let claims = mutation_claims(&state, &headers)?;
    let now = crate::state::now_ms();
    let (result, revision, world_time_ms) = state
        .commit_mutation(|world| {
            let owner = verified_owner(world, &claims)?;
            let result = world
                .decline_quiet_deal(&owner, &id, body.reason.as_deref(), now)
                .map_err(ApiError::from)?;
            Ok(result)
        })
        .await?;
    Ok(Json(RevisionEnvelope {
        revision,
        world_time_ms,
        data: result,
    }))
}

async fn cancel_deal(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Result<Json<RevisionEnvelope<engine::quiet::QuietDeal>>, ApiError> {
    let claims = mutation_claims(&state, &headers)?;
    let now = crate::state::now_ms();
    let (result, revision, world_time_ms) = state
        .commit_mutation(|world| {
            let owner = verified_owner(world, &claims)?;
            let result = world
                .cancel_quiet_deal(&owner, &id, now)
                .map_err(ApiError::from)?;
            Ok(result)
        })
        .await?;
    Ok(Json(RevisionEnvelope {
        revision,
        world_time_ms,
        data: result,
    }))
}

async fn counter_deal(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
    ApiJson(request): ApiJson<QuietDealRequest>,
) -> Result<Json<RevisionEnvelope<engine::quiet::QuietDeal>>, ApiError> {
    let claims = mutation_claims(&state, &headers)?;
    let now = crate::state::now_ms();
    let (result, revision, world_time_ms) = state
        .commit_mutation(|world| {
            let owner = verified_owner(world, &claims)?;
            let result = world
                .counter_quiet_deal(&owner, &id, &request, now)
                .map_err(ApiError::from)?;
            Ok(result)
        })
        .await?;
    Ok(Json(RevisionEnvelope {
        revision,
        world_time_ms,
        data: result,
    }))
}

/// Operator aggregate audit (no per-profile trade details): totals only.
pub async fn operator_quiet_summary(State(state): State<AppState>) -> Json<Value> {
    let world = state.world.lock().await;
    let ledger = &world.quiet.ledger;
    let total_trades = ledger.len();
    let total_cut_cents: i64 = ledger.iter().map(|entry| entry.cut_cents).sum();
    let total_fvm_cents: i64 = ledger
        .iter()
        .map(|entry| entry.give_fvm_cents.saturating_add(entry.receive_fvm_cents))
        .sum();
    let profiles_with_exposure = world
        .quiet
        .exposures
        .values()
        .filter(|state| state.exposure > 0)
        .count();
    let cooling_off_profiles = world
        .quiet
        .exposures
        .values()
        .filter(|state| state.cooling_off)
        .count();
    Json(json!({
        "total_trades": total_trades,
        "total_cut_cents": total_cut_cents,
        "total_fvm_cents": total_fvm_cents,
        "leak_count": world.quiet.leaks.len(),
        "profiles_with_exposure": profiles_with_exposure,
        "cooling_off_profiles": cooling_off_profiles,
        "revision": world.revision,
        "world_time_ms": world.world_time_ms,
    }))
}
