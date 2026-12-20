//! Newsroom, The Vault Gazette and wire feed routes (Task 9).

use std::collections::BTreeMap;

use axum::Json;
use axum::extract::{Path, Query, State};
use axum::http::HeaderMap;
use serde_json::{Value, json};

use crate::dto::vault::RevisionEnvelope;
use crate::error::ApiError;
use crate::routes::market::{
    broadcast_market_revision, mutation_claims, query_bool, query_u64, verified_owner,
};
use crate::state::AppState;

pub fn router() -> axum::Router<AppState> {
    use axum::routing::{get, post};
    axum::Router::new()
        .route("/news", get(list_news))
        .route("/news/{id}", get(news_detail))
        .route("/news/{id}/read", post(mark_read))
        .route("/gazette", get(list_gazette))
        .route("/gazette/{issue}", get(gazette_detail))
        .route("/wires", get(list_wires))
}

fn query_string(query: &BTreeMap<String, String>, key: &str) -> Option<String> {
    query
        .get(key)
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
}

async fn list_news(
    State(state): State<AppState>,
    Query(query): Query<BTreeMap<String, String>>,
) -> Result<Json<Value>, ApiError> {
    let page = usize::try_from(query_u64(&query, "page")?.unwrap_or(1).max(1)).unwrap_or(1);
    let per_page = usize::try_from(
        query_u64(&query, "per_page")?
            .or(query_u64(&query, "limit")?)
            .unwrap_or(20)
            .clamp(1, 100),
    )
    .unwrap_or(20);
    let category = query_string(&query, "category").map(|value| value.to_ascii_lowercase());
    let channel = query_string(&query, "channel");
    let section = query_string(&query, "section");
    let sku = query_string(&query, "sku");
    let event_id = query_string(&query, "event_id");
    let search = query_string(&query, "q").map(|value| value.to_ascii_lowercase());
    let rumors_only = query_bool(&query, "rumor")?;
    let world = state.world.lock().await;
    let mut matches: Vec<_> = world
        .world_events
        .articles
        .iter()
        .filter(|article| {
            category
                .as_deref()
                .is_none_or(|value| article.category == value)
                && channel
                    .as_deref()
                    .is_none_or(|value| article.channel == value)
                && section
                    .as_deref()
                    .is_none_or(|value| article.section.as_deref() == Some(value))
                && sku
                    .as_deref()
                    .is_none_or(|value| article.related_skus.iter().any(|s| s == value))
                && event_id
                    .as_deref()
                    .is_none_or(|value| article.event_id.as_deref() == Some(value))
                && (!rumors_only || article.is_rumor)
                && search.as_deref().is_none_or(|needle| {
                    article.headline.to_ascii_lowercase().contains(needle)
                        || article.lead.to_ascii_lowercase().contains(needle)
                        || article.body.to_ascii_lowercase().contains(needle)
                })
        })
        .collect();
    matches.sort_by(|a, b| {
        b.world_time_ms
            .cmp(&a.world_time_ms)
            .then_with(|| b.id.cmp(&a.id))
    });
    let total = matches.len();
    let total_pages = total.div_ceil(per_page).max(1);
    let items: Vec<_> = matches
        .into_iter()
        .skip(page.saturating_sub(1).saturating_mul(per_page))
        .take(per_page)
        .cloned()
        .collect();
    Ok(Json(json!({
        "items": items,
        "total": total,
        "page": page,
        "per_page": per_page,
        "total_pages": total_pages,
        "revision": world.revision,
        "world_time_ms": world.world_time_ms,
    })))
}

async fn news_detail(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<RevisionEnvelope<engine::world_events::NewsArticle>>, ApiError> {
    let world = state.world.lock().await;
    let article = world
        .world_events
        .articles
        .iter()
        .find(|article| article.id == id)
        .cloned()
        .ok_or_else(|| {
            ApiError::new(
                axum::http::StatusCode::NOT_FOUND,
                "news_not_found",
                "News article not found",
            )
        })?;
    Ok(Json(RevisionEnvelope {
        revision: world.revision,
        world_time_ms: world.world_time_ms,
        data: article,
    }))
}

async fn mark_read(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Result<Json<Value>, ApiError> {
    let claims = mutation_claims(&state, &headers)?;
    let (channel, rumor, revision, world_time_ms, owner) = {
        let mut world = state.world.lock().await;
        let owner = verified_owner(&mut world, &claims)?;
        let article = world
            .world_events
            .articles
            .iter()
            .find(|article| article.id == id)
            .cloned()
            .ok_or_else(|| {
                ApiError::new(
                    axum::http::StatusCode::NOT_FOUND,
                    "news_not_found",
                    "News article not found",
                )
            })?;
        world.record_article_read(&owner, &article.channel, article.is_rumor);
        let revision = world.revision;
        let world_time_ms = world.world_time_ms;
        (
            article.channel,
            article.is_rumor,
            revision,
            world_time_ms,
            owner,
        )
    };
    state.persist_world().await?;
    {
        let world = state.world.lock().await;
        broadcast_market_revision(&state, &world, "article_read");
    }
    Ok(Json(json!({
        "revision": revision,
        "world_time_ms": world_time_ms,
        "id": id,
        "profile_id": owner,
        "channel": channel,
        "rumor": rumor,
        "read": true,
    })))
}

async fn list_gazette(State(state): State<AppState>) -> Json<Value> {
    let world = state.world.lock().await;
    let now = world.world_time_ms;
    let items: Vec<Value> = world
        .gazette_archive()
        .into_iter()
        .map(|issue| {
            json!({
                "issue_number": issue.issue_number,
                "reported_week_index": issue.reported_week_index,
                "title": issue.title,
                "cover_headline": issue.cover_headline,
                "cover_lead": issue.cover_lead,
                "week_start_ms": issue.week_start_ms,
                "week_end_ms": issue.week_end_ms,
                "published_at_ms": issue.published_at_ms,
                "featured_items": issue.featured_items,
            })
        })
        .collect();
    let preview = world.current_gazette_preview(now);
    let current_preview = json!({
        "issue_number": preview.issue_number,
        "reported_week_index": preview.reported_week_index,
        "title": preview.title,
        "cover_headline": preview.cover_headline,
        "cover_lead": preview.cover_lead,
        "week_start_ms": preview.week_start_ms,
        "week_end_ms": preview.week_end_ms,
        "published": false,
    });
    Json(json!({
        "items": items,
        "total": items.len(),
        "current": current_preview,
        "revision": world.revision,
        "world_time_ms": now,
    }))
}

async fn gazette_detail(
    State(state): State<AppState>,
    Path(issue): Path<String>,
) -> Result<Json<RevisionEnvelope<engine::world_events::GazetteIssue>>, ApiError> {
    let issue_number = issue.trim().parse::<u64>().map_err(|_| {
        ApiError::bad_request("invalid_issue", "Gazette issue must be a positive integer")
    })?;
    if issue_number == 0 {
        return Err(ApiError::bad_request(
            "invalid_issue",
            "Gazette issue must be a positive integer",
        ));
    }
    let world = state.world.lock().await;
    let now = world.world_time_ms;
    let issue = world
        .gazette_issue_for_read(issue_number, now)
        .ok_or_else(|| {
            ApiError::new(
                axum::http::StatusCode::NOT_FOUND,
                "gazette_not_found",
                "Gazette issue not found",
            )
        })?;
    Ok(Json(RevisionEnvelope {
        revision: world.revision,
        world_time_ms: now,
        data: issue,
    }))
}

async fn list_wires(
    State(state): State<AppState>,
    Query(query): Query<BTreeMap<String, String>>,
) -> Result<Json<Value>, ApiError> {
    let channel = query_string(&query, "channel").map(|value| value.to_ascii_lowercase());
    if let Some(channel) = &channel
        && !matches!(
            channel.as_str(),
            "unboxing_wire" | "armory_wire" | "liquidation_wire" | "market_wire"
        )
    {
        return Err(ApiError::bad_request(
            "invalid_channel",
            "channel must be unboxing_wire, armory_wire, liquidation_wire or market_wire",
        ));
    }
    let limit = usize::try_from(
        query_u64(&query, "limit")?
            .or(query_u64(&query, "per_page")?)
            .unwrap_or(50)
            .clamp(1, 200),
    )
    .unwrap_or(50);
    let before_id = query_u64(&query, "before_id")?;
    let world = state.world.lock().await;
    let mut entries: Vec<_> = world
        .world_events
        .wires
        .iter()
        .filter(|entry| {
            channel
                .as_deref()
                .is_none_or(|value| entry.channel == value)
                && before_id.is_none_or(|before| entry.id < before)
        })
        .collect();
    entries.sort_by_key(|entry| std::cmp::Reverse(entry.id));
    let total = world
        .world_events
        .wires
        .iter()
        .filter(|entry| {
            channel
                .as_deref()
                .is_none_or(|value| entry.channel == value)
        })
        .count();
    let items: Vec<_> = entries.into_iter().take(limit).cloned().collect();
    let next_cursor = items
        .last()
        .map(|entry| entry.id)
        .filter(|_| items.len() == limit);
    let channels: Vec<_> = world
        .world_events
        .content
        .news
        .channels
        .iter()
        .filter(|channel| channel.id.ends_with("_wire"))
        .cloned()
        .collect();
    Ok(Json(json!({
        "items": items,
        "total": total,
        "next_cursor": next_cursor,
        "channels": channels,
        "revision": world.revision,
        "world_time_ms": world.world_time_ms,
    })))
}
