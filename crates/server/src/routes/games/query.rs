use engine::games::GameCaseQuery;
use serde::Serialize;

use crate::dto::RevisionEnvelope;
use crate::dto::games::{
    case_sort_wire, leaderboard_board_wire, leaderboard_scope_wire, parse_query_map,
    sort_order_wire,
};
use crate::error::ApiError;
use crate::http_cache::EtagBuilder;
use crate::state::AppState;

pub(super) fn parse_query(
    raw: Option<&str>,
) -> Result<std::collections::BTreeMap<String, String>, ApiError> {
    parse_query_map(raw)
}

pub(super) fn validate_season_in_world(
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

pub(super) fn overview_etag(
    state: &AppState,
    world: &engine::world::World,
    query: &GameCaseQuery,
) -> String {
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

pub(super) fn case_detail_etag(
    state: &AppState,
    world: &engine::world::World,
    case_id: &str,
) -> String {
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

pub(super) fn feed_etag(state: &AppState, world: &engine::world::World, limit: usize) -> String {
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

pub(super) fn leaderboards_etag(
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

pub(super) fn envelope<T: Serialize>(
    revision: u64,
    world_time_ms: i64,
    data: T,
) -> RevisionEnvelope<T> {
    RevisionEnvelope {
        revision,
        world_time_ms,
        data,
    }
}
