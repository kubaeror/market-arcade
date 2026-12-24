//! Public actor directory (`GET /api/actors`): resolves public actor ids
//! (`p_...`, `bot_*`, `contact_*`, house desks) to display names so public
//! feeds never have to render raw ids. Mirrors the Hall of Fame public-owner
//! allowlist: non-retired profiles, named bot firms, contacts, the Trade Desk,
//! the house store/treasury/liquidation desks and the backed market maker.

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
use serde::Serialize;

use crate::http_cache::{CacheMeta, body_etag, not_modified, with_cache_headers};
use crate::state::AppState;

const LEGACY_VENUE_BOTS: [(&str, &str); 4] = [
    ("bot_collector", "Collector Fund Bot"),
    ("bot_flipper", "Flipper Bot"),
    ("bot_whale", "Whale Bot"),
    ("bot_sniper", "Sniper Bot"),
];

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
    /// Actor entries sorted by id.
    pub items: Vec<ActorDirectoryEntry>,
    /// Total entries.
    pub total: usize,
    /// World revision.
    pub revision: u64,
    /// World game time.
    pub world_time_ms: i64,
}

/// Actor directory sub-router (paths relative to `/api`).
pub fn router() -> Router<AppState> {
    Router::new().route("/actors", get(list_actors))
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

/// `GET /api/actors` — public actor directory with public ETag/cache headers.
async fn list_actors(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let world = state.world.lock().await;
    let items = public_actor_directory(&world);
    let body = ActorDirectoryResponse {
        total: items.len(),
        items,
        revision: world.revision,
        world_time_ms: world.world_time_ms,
    };
    let encoded = match serde_json::to_vec(&body) {
        Ok(encoded) => encoded,
        Err(err) => {
            tracing::error!(?err, "failed to encode actor directory");
            return StatusCode::INTERNAL_SERVER_ERROR.into_response();
        }
    };
    let cache = CacheMeta::public(body_etag(&encoded));
    if let Some(response) = not_modified(&headers, &cache) {
        return response;
    }
    let response = Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(encoded))
        .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response());
    with_cache_headers(response, &cache)
}
