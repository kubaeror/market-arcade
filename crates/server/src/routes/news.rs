//! Newsroom, The Vault Gazette and wire feed routes (Task 9).

use axum::Json;
use axum::extract::{Path, State};
use axum::http::HeaderMap;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::dto::vault::RevisionEnvelope;
use crate::error::ApiError;
use crate::extract::ApiQuery;
use crate::routes::market::{
    broadcast_market_revision, mutation_claims, query_bool, query_u64, verified_owner,
};
use crate::routes::pagination::{
    MAX_CURSOR_BYTES, MAX_FILTER_QUERY_BYTES, PaginationQuery, QueryParamSource, parse_cursor,
    parse_filter_query, parse_limit_aliases, parse_page_request,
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

#[derive(Debug, Deserialize)]
struct NewsListQuery {
    #[serde(default)]
    category: Option<String>,
    #[serde(default)]
    channel: Option<String>,
    #[serde(default)]
    section: Option<String>,
    #[serde(default)]
    sku: Option<String>,
    #[serde(default)]
    event_id: Option<String>,
    #[serde(default)]
    q: Option<String>,
    #[serde(default)]
    rumor: Option<String>,
    #[serde(default)]
    limit: Option<String>,
    #[serde(default)]
    per_page: Option<String>,
    #[serde(default)]
    page: Option<String>,
    #[serde(default)]
    cursor: Option<String>,
}

impl QueryParamSource for NewsListQuery {
    fn query_param(&self, key: &str) -> Option<&str> {
        match key {
            "category" => self.category.as_deref(),
            "channel" => self.channel.as_deref(),
            "section" => self.section.as_deref(),
            "sku" => self.sku.as_deref(),
            "event_id" => self.event_id.as_deref(),
            "q" => self.q.as_deref(),
            "rumor" => self.rumor.as_deref(),
            "limit" => self.limit.as_deref(),
            "per_page" => self.per_page.as_deref(),
            "page" => self.page.as_deref(),
            "cursor" => self.cursor.as_deref(),
            _ => None,
        }
    }
}

#[derive(Debug, Deserialize)]
struct WireListQuery {
    #[serde(default)]
    channel: Option<String>,
    #[serde(default)]
    limit: Option<String>,
    #[serde(default)]
    per_page: Option<String>,
    #[serde(default)]
    before_id: Option<String>,
    #[serde(default)]
    cursor: Option<String>,
}

impl QueryParamSource for WireListQuery {
    fn query_param(&self, key: &str) -> Option<&str> {
        match key {
            "channel" => self.channel.as_deref(),
            "limit" => self.limit.as_deref(),
            "per_page" => self.per_page.as_deref(),
            "before_id" => self.before_id.as_deref(),
            "cursor" => self.cursor.as_deref(),
            _ => None,
        }
    }
}

async fn list_news(
    State(state): State<AppState>,
    ApiQuery(query): ApiQuery<NewsListQuery>,
) -> Result<Json<Value>, ApiError> {
    let page_request = parse_page_request(&query, 20, 100)?;
    let page = page_request.page;
    let per_page = page_request.limit;
    let category = parse_filter_query(&query, "category", MAX_FILTER_QUERY_BYTES)?
        .map(|value| value.to_ascii_lowercase());
    let channel = parse_filter_query(&query, "channel", MAX_FILTER_QUERY_BYTES)?;
    let section = parse_filter_query(&query, "section", MAX_FILTER_QUERY_BYTES)?;
    let sku = parse_filter_query(&query, "sku", MAX_FILTER_QUERY_BYTES)?;
    let event_id = parse_filter_query(&query, "event_id", MAX_FILTER_QUERY_BYTES)?;
    let search = parse_filter_query(&query, "q", MAX_FILTER_QUERY_BYTES)?
        .map(|value| value.to_ascii_lowercase());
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
    let start = page_request.offset.min(total);
    let end = start.saturating_add(per_page).min(total);
    let next_cursor = (end < total).then(|| crate::routes::pagination::encode_offset_cursor(end));
    let items: Vec<_> = matches
        .into_iter()
        .skip(start)
        .take(end - start)
        .cloned()
        .collect();
    Ok(Json(json!({
        "items": items,
        "total": total,
        "limit": per_page,
        "page": page,
        "per_page": per_page,
        "total_pages": total_pages,
        "next_cursor": next_cursor,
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
    let ((owner, channel, rumor), revision, world_time_ms) = state
        .commit_mutation(|world| {
            let owner = verified_owner(world, &claims)?;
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
            Ok((owner, article.channel, article.is_rumor))
        })
        .await?;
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

async fn list_gazette(
    State(state): State<AppState>,
    ApiQuery(query): ApiQuery<PaginationQuery>,
) -> Result<Json<Value>, ApiError> {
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
    let page = crate::routes::pagination::paginate_query(items, &query, 50, 200)?;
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
    Ok(Json(json!({
        "items": page.items,
        "total": page.total,
        "limit": page.limit,
        "next_cursor": page.next_cursor,
        "current": current_preview,
        "revision": world.revision,
        "world_time_ms": now,
    })))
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
    ApiQuery(query): ApiQuery<WireListQuery>,
) -> Result<Json<Value>, ApiError> {
    let channel = parse_filter_query(&query, "channel", MAX_FILTER_QUERY_BYTES)?
        .map(|value| value.to_ascii_lowercase());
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
    let limit = parse_limit_aliases(&query, &["limit", "per_page"], 50, 200)?;
    let legacy_before = query_u64(&query, "before_id")?;
    let cursor_before = parse_cursor(&query, "cursor", MAX_CURSOR_BYTES)?
        .map(|raw| {
            let digits = raw.strip_prefix("w:").unwrap_or(&raw);
            if digits.is_empty()
                || digits.len() > 20
                || !digits.bytes().all(|byte| byte.is_ascii_digit())
            {
                return Err(ApiError::bad_request("invalid_request", "invalid cursor"));
            }
            digits
                .parse::<u64>()
                .map_err(|_| ApiError::bad_request("invalid_request", "invalid cursor"))
        })
        .transpose()?;
    if let (Some(legacy), Some(cursor)) = (legacy_before, cursor_before)
        && legacy != cursor
    {
        return Err(ApiError::bad_request(
            "invalid_request",
            "`before_id` and `cursor` disagree",
        ));
    }
    let before_id = cursor_before.or(legacy_before);
    let world = state.world.lock().await;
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
    let remaining = entries.len();
    let items: Vec<_> = entries.into_iter().take(limit).cloned().collect();
    let next_cursor = items
        .last()
        .map(|entry| entry.id)
        .filter(|_| remaining > items.len());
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
        "limit": limit,
        "next_cursor": next_cursor,
        "channels": channels,
        "revision": world.revision,
        "world_time_ms": world.world_time_ms,
    })))
}
