//! Public actor directory (`GET /api/actors`): resolves public actor ids
//! (`p_...`, `bot_*`, `contact_*`, house desks) to display names so public
//! feeds never have to render raw ids. Mirrors the Hall of Fame public-owner
//! allowlist: non-retired profiles, named/archived bot firms, contacts, the
//! Trade Desk, the house store/treasury/liquidation desks and the backed
//! market maker. Responses are bounded and paginated by stable id cursor.

use std::collections::BTreeMap;

use axum::Router;
use axum::body::Body;
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use engine::credit::HOUSE_LIQUIDATION_ACTOR;
use engine::vault::{HOUSE_RETAIL_ACTOR, HOUSE_TRADE_DESK_ACTOR, HOUSE_TREASURY_ACTOR};
use engine::venues::{TRADE_DESK_PARTNER_ID, contact_actor};
use engine::world::World;
use serde::{Deserialize, Serialize};

use crate::error::ApiError;
use crate::extract::ApiQuery;
use crate::http_cache::{CacheMeta, body_etag, not_modified, with_cache_headers};
use crate::routes::pagination::{
    MAX_CURSOR_BYTES, MAX_FILTER_QUERY_BYTES, QueryParamSource, parse_cursor, parse_filter_query,
    parse_limit,
};
use crate::state::AppState;

const LEGACY_VENUE_BOTS: [(&str, &str); 4] = [
    ("bot_collector", "Collector Fund Bot"),
    ("bot_flipper", "Flipper Bot"),
    ("bot_whale", "Whale Bot"),
    ("bot_sniper", "Sniper Bot"),
];

/// Default `/api/actors` page size.
pub const ACTORS_DEFAULT_LIMIT: usize = 100;
/// Maximum `/api/actors` page size.
pub const ACTORS_MAX_LIMIT: usize = 200;

/// One public actor id → display name mapping.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ActorDirectoryEntry {
    /// Actor/profile/venue id used by tape, offers and provenance entries.
    pub id: String,
    /// Player-facing display name.
    pub name: String,
    /// Actor kind (`profile`, `bot`, `contact`, `venue`).
    pub kind: String,
}

/// Response for `GET /api/actors`.
#[derive(Debug, Clone, Serialize)]
pub struct ActorDirectoryResponse {
    /// Actor entries on this page sorted by id.
    pub items: Vec<ActorDirectoryEntry>,
    /// Total matching entries ignoring the cursor.
    pub total: usize,
    /// Effective page limit.
    pub limit: usize,
    /// Exclusive id cursor for the next page, when more remain.
    pub next_cursor: Option<String>,
    /// World revision.
    pub revision: u64,
    /// World game time.
    pub world_time_ms: i64,
}

/// Actor directory sub-router (paths relative to `/api`).
pub fn router() -> Router<AppState> {
    Router::new().route("/actors", get(list_actors))
}

#[derive(Debug, Deserialize)]
struct ActorsQuery {
    #[serde(default)]
    limit: Option<String>,
    #[serde(default)]
    query: Option<String>,
    #[serde(default)]
    kind: Option<String>,
    #[serde(default)]
    cursor: Option<String>,
}

impl QueryParamSource for ActorsQuery {
    fn query_param(&self, key: &str) -> Option<&str> {
        match key {
            "limit" => self.limit.as_deref(),
            "query" => self.query.as_deref(),
            "kind" => self.kind.as_deref(),
            "cursor" => self.cursor.as_deref(),
            _ => None,
        }
    }
}

fn insert_actor(
    actors: &mut BTreeMap<String, ActorDirectoryEntry>,
    id: &str,
    name: &str,
    kind: &str,
) {
    let id = id.trim();
    let name = name.trim();
    if id.is_empty() || name.is_empty() || id == name {
        return;
    }
    actors
        .entry(id.to_string())
        .or_insert_with(|| ActorDirectoryEntry {
            id: id.to_string(),
            name: name.to_string(),
            kind: kind.to_string(),
        });
}

fn public_actor_directory(world: &World) -> Vec<ActorDirectoryEntry> {
    let mut actors: BTreeMap<String, ActorDirectoryEntry> = BTreeMap::new();
    for profile in &world.profiles {
        if profile.retired {
            continue;
        }
        insert_actor(&mut actors, &profile.id, &profile.name, "profile");
    }
    for firm in world.bots.bots.values() {
        insert_actor(&mut actors, &firm.actor_id, &firm.name, "bot");
    }
    for former in world.bots.former_agents.values() {
        insert_actor(&mut actors, &former.actor_id, &former.name, "bot");
    }
    for contact in world.contacts.values() {
        insert_actor(
            &mut actors,
            &contact_actor(contact.id),
            &contact.name,
            "contact",
        );
    }
    insert_actor(
        &mut actors,
        HOUSE_TRADE_DESK_ACTOR,
        "VAULT730 Trade Desk",
        "venue",
    );
    insert_actor(
        &mut actors,
        TRADE_DESK_PARTNER_ID,
        "VAULT730 Trade Desk",
        "venue",
    );
    insert_actor(&mut actors, HOUSE_RETAIL_ACTOR, "VAULT730 Store", "venue");
    insert_actor(&mut actors, "vault_buyback", "VAULT730 Buyback", "venue");
    insert_actor(
        &mut actors,
        HOUSE_TREASURY_ACTOR,
        "VAULT730 Treasury",
        "venue",
    );
    insert_actor(
        &mut actors,
        HOUSE_LIQUIDATION_ACTOR,
        "VAULT730 Liquidation Desk",
        "venue",
    );
    if world.market_maker.seeded {
        let actor_id = world.market_maker.actor_id.clone();
        insert_actor(&mut actors, &actor_id, "Backed Market Maker", "venue");
    }
    // Legacy Exchange desk bots are addressable partner actors even before
    // the simulation bot ecosystem initializes named firm entries.
    for (actor_id, handle) in LEGACY_VENUE_BOTS {
        insert_actor(&mut actors, actor_id, handle, "bot");
    }
    actors.into_values().collect()
}

/// `GET /api/actors` — bounded public actor directory with public ETag/cache
/// headers.
async fn list_actors(
    State(state): State<AppState>,
    headers: HeaderMap,
    ApiQuery(query): ApiQuery<ActorsQuery>,
) -> Result<Response, ApiError> {
    let limit = parse_limit(&query, "limit", ACTORS_DEFAULT_LIMIT, ACTORS_MAX_LIMIT)?;
    let search = parse_filter_query(&query, "query", MAX_FILTER_QUERY_BYTES)?
        .map(|value| value.to_ascii_lowercase());
    let kind = query
        .kind
        .as_deref()
        .map(|value| value.trim().to_ascii_lowercase())
        .filter(|value| !value.is_empty());
    if let Some(kind) = &kind
        && !matches!(kind.as_str(), "profile" | "bot" | "contact" | "venue")
    {
        return Err(ApiError::bad_request(
            "invalid_request",
            "kind must be profile, bot, contact or venue",
        ));
    }
    let cursor = parse_cursor(&query, "cursor", MAX_CURSOR_BYTES)?;
    let key = format!(
        "actors:limit={limit}:kind={}:query={}:cursor={}",
        kind.as_deref().unwrap_or(""),
        search.as_deref().unwrap_or(""),
        cursor.as_deref().unwrap_or("")
    );
    let (revision, world_time_ms, fingerprint) = {
        let world = state.world.lock().await;
        (
            world.revision,
            world.world_time_ms,
            world.projection_fingerprint(),
        )
    };
    let encoded = if let Some(cached) = state.projection_get(&key, fingerprint, world_time_ms) {
        cached
    } else {
        let world = state.world.lock().await;
        let all: Vec<ActorDirectoryEntry> = public_actor_directory(&world)
            .into_iter()
            .filter(|entry| {
                kind.as_deref().is_none_or(|kind| entry.kind == kind)
                    && search.as_deref().is_none_or(|needle| {
                        entry.id.to_ascii_lowercase().contains(needle)
                            || entry.name.to_ascii_lowercase().contains(needle)
                    })
            })
            .collect();
        let total = all.len();
        let remaining: Vec<ActorDirectoryEntry> = all
            .into_iter()
            .filter(|entry| {
                cursor
                    .as_deref()
                    .is_none_or(|cursor| entry.id.as_str() > cursor)
            })
            .collect();
        let has_more = remaining.len() > limit;
        let mut items: Vec<ActorDirectoryEntry> = remaining.into_iter().take(limit).collect();
        let next_cursor = if has_more {
            items.last().map(|entry| entry.id.clone())
        } else {
            None
        };
        items.shrink_to_fit();
        let body = ActorDirectoryResponse {
            items,
            total,
            limit,
            next_cursor,
            revision,
            world_time_ms,
        };
        drop(world);
        state.record_read_model_build();
        state.projection_put(&key, fingerprint, world_time_ms, &body)?
    };
    let cache = CacheMeta::public(body_etag(&encoded));
    if let Some(response) = not_modified(&headers, &cache) {
        return Ok(response);
    }
    let response = Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(encoded.to_vec()))
        .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response());
    Ok(with_cache_headers(response, &cache))
}
