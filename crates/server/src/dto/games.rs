//! VAULT730 Games Arcade HTTP DTOs and strict query parsing contracts.

use std::collections::BTreeMap;

use domain::games::{GameCaseFamily, GameCaseRarity, PoolType};
use engine::games::{
    BattleQuote, BattleResult, ClaimGameProgressionResult, GameCaseDetail, GameCaseQuery,
    GameCaseSort, GameCasesOverview, GameFeedPage, GameHistoryPage, GameLeaderboardBoard,
    GameLeaderboardPage, GameLeaderboardQuery, GameLeaderboardScope, GameProgressionView,
    GameResultSellPreview, GameResultSellResult, GameStatsView, GamesPreferences,
    OpenGameCasesResult, SortOrder, UpgradePreviewResult, UpgradeResult, UpgraderTargetPage,
};
use serde::{Deserialize, Serialize};

use crate::dto::RevisionEnvelope;
use crate::error::ApiError;

/// Default/maximum page size for history and feed reads.
pub const GAMES_PAGE_MAX_LIMIT: usize = 50;
/// Default history page size when `limit` is omitted.
pub const GAMES_HISTORY_DEFAULT_LIMIT: usize = 20;
/// Fixed default and maximum leaderboard page size.
pub const GAMES_LEADERBOARD_MAX_LIMIT: u32 = 20;
/// Maximum length in characters of a season id query value.
const GAMES_SEASON_ID_MAX_CHARS: usize = 64;
/// Maximum length in characters of an event-tag kind component.
const GAMES_EVENT_KIND_MAX_CHARS: usize = 64;

/// Request body for `POST /api/games/cases/{case_id}/open`.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OpenCaseBody {
    /// Number of opens in `1..=100`; omitted/null defaults to 1.
    #[serde(default)]
    pub qty: Option<u32>,
}

/// Case Battle quote/execute request reuses the engine DTO
/// (`#[serde(deny_unknown_fields)]`: ordered `case_ids`, `opponents`, `mode`).
pub use engine::games::BattleRequest;
/// Progression claim request reuses the engine DTO (`#[serde(deny_unknown_fields)]`:
/// `season_index` plus internally tagged `pass_tier`/`mission` target).
pub use engine::games::ClaimGameProgressionRequest;
/// Bounded preferences patch reuses the canonical engine DTO distinguishing
/// absent fields from explicit `null`.
pub use engine::games::GamePreferencesPatch;
/// Result-action Sell-below-to-Vault request reuses the engine DTO
/// (`#[serde(deny_unknown_fields)]` with `items` and optional threshold).
pub use engine::games::GameResultSellRequest;
/// Upgrader preview/execute request reuses the engine DTO
/// (`#[serde(deny_unknown_fields)]`, no `stop_on_win` field).
pub use engine::games::UpgradeRequest;
/// Upgrader target search request reuses the engine DTO
/// (`#[serde(deny_unknown_fields)]`).
pub use engine::games::UpgraderTargetRequest;

/// Public case catalog overview envelope.
pub type GameOverviewResponse = RevisionEnvelope<GameCasesOverview>;
/// Public case detail envelope.
pub type GameCaseDetailResponse = RevisionEnvelope<GameCaseDetail>;
/// Session history page envelope.
pub type GameHistoryResponse = RevisionEnvelope<GameHistoryPage>;
/// Session stats envelope.
pub type GameStatsResponse = RevisionEnvelope<GameStatsView>;
/// Session preferences envelope.
pub type GamePreferencesResponse = RevisionEnvelope<GamesPreferences>;
/// Public live-feed page envelope.
pub type GameFeedResponse = RevisionEnvelope<GameFeedPage>;
/// Session progression view envelope.
pub type GameProgressionResponse = RevisionEnvelope<GameProgressionView>;
/// Session progression claim response envelope.
pub type ClaimGameProgressionResponse = RevisionEnvelope<ClaimGameProgressionResult>;
/// Public derived leaderboard page envelope.
pub type GameLeaderboardResponse = RevisionEnvelope<GameLeaderboardPage>;
/// Case-open mutation response envelope.
pub type OpenCaseResponse = RevisionEnvelope<OpenGameCasesResult>;
/// Result-action preview response envelope.
pub type GameResultSellPreviewResponse = RevisionEnvelope<GameResultSellPreview>;
/// Result-action execute response envelope.
pub type GameResultSellResultResponse = RevisionEnvelope<GameResultSellResult>;
/// Upgrader target search response envelope.
pub type UpgraderTargetResponse = RevisionEnvelope<UpgraderTargetPage>;
/// Upgrader preview response envelope.
pub type UpgradePreviewResponse = RevisionEnvelope<UpgradePreviewResult>;
/// Upgrader execute response envelope.
pub type UpgradeResultResponse = RevisionEnvelope<UpgradeResult>;
/// Case Battle quote response envelope.
pub type BattleQuoteResponse = RevisionEnvelope<BattleQuote>;
/// Case Battle execute response envelope.
pub type BattleResultResponse = RevisionEnvelope<BattleResult>;

/// Parsed history query parameters.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct GameHistoryQuery {
    /// Optional opaque history cursor (`o:<offset>`).
    pub cursor: Option<String>,
    /// Optional bounded page limit (`1..=50`).
    pub limit: Option<usize>,
}

fn decode_component(raw: &str) -> Result<String, ApiError> {
    let bytes = raw.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0usize;
    while index < bytes.len() {
        match bytes[index] {
            b'+' => {
                out.push(b' ');
                index += 1;
            }
            b'%' => {
                let high = bytes
                    .get(index + 1)
                    .copied()
                    .and_then(hex_value)
                    .ok_or_else(|| {
                        ApiError::bad_request(
                            "invalid_request",
                            "malformed percent-encoding in query",
                        )
                    })?;
                let low = bytes
                    .get(index + 2)
                    .copied()
                    .and_then(hex_value)
                    .ok_or_else(|| {
                        ApiError::bad_request(
                            "invalid_request",
                            "malformed percent-encoding in query",
                        )
                    })?;
                out.push((high << 4) | low);
                index += 3;
            }
            byte => {
                out.push(byte);
                index += 1;
            }
        }
    }
    String::from_utf8(out)
        .map_err(|_| ApiError::bad_request("invalid_request", "query is not valid UTF-8"))
}

fn hex_value(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

/// Parses a raw query string into a map while rejecting duplicate keys and
/// malformed percent-encoding.
///
/// # Errors
///
/// Returns `400 invalid_request` for duplicate or malformed query parameters.
pub fn parse_query_map(raw: Option<&str>) -> Result<BTreeMap<String, String>, ApiError> {
    let mut map = BTreeMap::new();
    let Some(raw) = raw else {
        return Ok(map);
    };
    if raw.is_empty() {
        return Ok(map);
    }
    for pair in raw.split('&') {
        if pair.is_empty() {
            continue;
        }
        let (key_raw, value_raw) = pair.split_once('=').unwrap_or((pair, ""));
        let key = decode_component(key_raw)?;
        let value = decode_component(value_raw)?;
        if key.is_empty() {
            return Err(ApiError::bad_request(
                "invalid_request",
                "query parameter key must not be empty",
            ));
        }
        if map.insert(key.clone(), value).is_some() {
            return Err(ApiError::bad_request(
                "invalid_request",
                format!("duplicate query parameter `{key}`"),
            ));
        }
    }
    Ok(map)
}

fn parse_family(raw: &str) -> Result<GameCaseFamily, ApiError> {
    match raw {
        "standard" => Ok(GameCaseFamily::Standard),
        "seasonal" => Ok(GameCaseFamily::Seasonal),
        "chance_1" => Ok(GameCaseFamily::Chance1),
        "chance_5" => Ok(GameCaseFamily::Chance5),
        "chance_10" => Ok(GameCaseFamily::Chance10),
        "coinflip_50_50" => Ok(GameCaseFamily::Coinflip50_50),
        "ultra_0_1" => Ok(GameCaseFamily::Ultra0_1),
        _ => Err(ApiError::bad_request(
            "invalid_request",
            format!("invalid `family` value `{raw}`"),
        )),
    }
}

fn parse_rarity(raw: &str) -> Result<GameCaseRarity, ApiError> {
    match raw {
        "common" => Ok(GameCaseRarity::Common),
        "uncommon" => Ok(GameCaseRarity::Uncommon),
        "rare" => Ok(GameCaseRarity::Rare),
        "epic" => Ok(GameCaseRarity::Epic),
        "legendary" => Ok(GameCaseRarity::Legendary),
        "mythic" => Ok(GameCaseRarity::Mythic),
        _ => Err(ApiError::bad_request(
            "invalid_request",
            format!("invalid `rarity` value `{raw}`"),
        )),
    }
}

fn parse_pool_type(raw: &str) -> Result<PoolType, ApiError> {
    match raw {
        "knife_only" => Ok(PoolType::KnifeOnly),
        "glove_only" => Ok(PoolType::GloveOnly),
        "sticker_only" => Ok(PoolType::StickerOnly),
        "agent_only" => Ok(PoolType::AgentOnly),
        "charm_only" => Ok(PoolType::CharmOnly),
        "weapon_only" => Ok(PoolType::WeaponOnly),
        "mixed" => Ok(PoolType::Mixed),
        _ => Err(ApiError::bad_request(
            "invalid_request",
            format!("invalid `pool_type` value `{raw}`"),
        )),
    }
}

fn parse_available(raw: &str) -> Result<bool, ApiError> {
    match raw {
        "true" => Ok(true),
        "false" => Ok(false),
        _ => Err(ApiError::bad_request(
            "invalid_request",
            format!("invalid `available` value `{raw}`"),
        )),
    }
}

fn parse_sort(raw: &str) -> Result<GameCaseSort, ApiError> {
    match raw {
        "rarity" => Ok(GameCaseSort::Rarity),
        "price" => Ok(GameCaseSort::Price),
        "family" => Ok(GameCaseSort::Family),
        "name" => Ok(GameCaseSort::Name),
        "top_chance" => Ok(GameCaseSort::TopChance),
        "season" => Ok(GameCaseSort::Season),
        _ => Err(ApiError::bad_request(
            "invalid_request",
            format!("invalid `sort` value `{raw}`"),
        )),
    }
}

fn parse_order(raw: &str) -> Result<SortOrder, ApiError> {
    match raw {
        "asc" => Ok(SortOrder::Asc),
        "desc" => Ok(SortOrder::Desc),
        _ => Err(ApiError::bad_request(
            "invalid_request",
            format!("invalid `order` value `{raw}`"),
        )),
    }
}

fn is_safe_token(value: &str, max_chars: usize) -> bool {
    !value.is_empty()
        && value.chars().count() <= max_chars
        && value
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || ch == '_' || ch == '-')
}

fn parse_season_id(raw: &str) -> Result<String, ApiError> {
    if !is_safe_token(raw, GAMES_SEASON_ID_MAX_CHARS) {
        return Err(ApiError::bad_request(
            "invalid_request",
            format!("invalid `season` value `{raw}`"),
        ));
    }
    Ok(raw.to_string())
}

fn parse_event_tag(raw: &str) -> Result<String, ApiError> {
    let kind = raw
        .strip_prefix("world_event:")
        .or_else(|| raw.strip_prefix("boom:"));
    let Some(kind) = kind else {
        return Err(ApiError::bad_request(
            "invalid_request",
            format!("invalid `event_tag` value `{raw}`"),
        ));
    };
    if !is_safe_token(kind, GAMES_EVENT_KIND_MAX_CHARS) {
        return Err(ApiError::bad_request(
            "invalid_request",
            format!("invalid `event_tag` value `{raw}`"),
        ));
    }
    Ok(raw.to_string())
}

fn ensure_query_keys(query: &BTreeMap<String, String>, allowed: &[&str]) -> Result<(), ApiError> {
    for key in query.keys() {
        if !allowed.contains(&key.as_str()) {
            return Err(ApiError::bad_request(
                "invalid_request",
                format!("unknown query parameter `{key}`"),
            ));
        }
    }
    Ok(())
}

/// Parses and validates the strict public case-overview query whitelist.
///
/// # Errors
///
/// Returns `400 invalid_request` for unknown keys or invalid values.
pub fn parse_case_query(query: &BTreeMap<String, String>) -> Result<GameCaseQuery, ApiError> {
    ensure_query_keys(
        query,
        &[
            "family",
            "season",
            "available",
            "rarity",
            "pool_type",
            "event_tag",
            "sort",
            "order",
        ],
    )?;
    let family = query
        .get("family")
        .map(|value| parse_family(value))
        .transpose()?;
    let season_id = query
        .get("season")
        .map(|value| parse_season_id(value))
        .transpose()?;
    let available = query
        .get("available")
        .map(|value| parse_available(value))
        .transpose()?;
    let rarity = query
        .get("rarity")
        .map(|value| parse_rarity(value))
        .transpose()?;
    let pool_type = query
        .get("pool_type")
        .map(|value| parse_pool_type(value))
        .transpose()?;
    let event_tag = query
        .get("event_tag")
        .map(|value| parse_event_tag(value))
        .transpose()?;
    let sort = query
        .get("sort")
        .map_or(Ok(GameCaseSort::Rarity), |value| parse_sort(value))?;
    let order = query
        .get("order")
        .map_or(Ok(SortOrder::Asc), |value| parse_order(value))?;
    Ok(GameCaseQuery {
        family,
        season_id,
        available,
        rarity,
        pool_type,
        event_tag,
        sort,
        order,
    })
}

fn parse_bounded_limit(raw: &str, key: &str) -> Result<usize, ApiError> {
    let parsed = raw.parse::<u64>().map_err(|_| {
        ApiError::bad_request("invalid_request", format!("invalid `{key}` value `{raw}`"))
    })?;
    let limit = usize::try_from(parsed).map_err(|_| {
        ApiError::bad_request("invalid_request", format!("invalid `{key}` value `{raw}`"))
    })?;
    if !(1..=GAMES_PAGE_MAX_LIMIT).contains(&limit) {
        return Err(ApiError::bad_request(
            "invalid_request",
            format!("`{key}` must be in 1..={GAMES_PAGE_MAX_LIMIT}, got {limit}"),
        ));
    }
    Ok(limit)
}

/// Parses and validates history pagination query parameters (`cursor`,
/// `limit`).
///
/// # Errors
///
/// Returns `400 invalid_request` for unknown keys, duplicate/unknown shapes,
/// malformed cursors or out-of-range limits.
pub fn parse_history_query(query: &BTreeMap<String, String>) -> Result<GameHistoryQuery, ApiError> {
    ensure_query_keys(query, &["cursor", "limit"])?;
    let limit = query
        .get("limit")
        .map(|raw| parse_bounded_limit(raw, "limit"))
        .transpose()?;
    let cursor = match query.get("cursor") {
        Some(raw) => {
            let Some(digits) = raw.strip_prefix("o:") else {
                return Err(ApiError::bad_request(
                    "invalid_request",
                    format!("history cursor must match o:<offset>, got `{raw}`"),
                ));
            };
            if digits.is_empty() || !digits.bytes().all(|byte| byte.is_ascii_digit()) {
                return Err(ApiError::bad_request(
                    "invalid_request",
                    format!("history cursor must match o:<offset>, got `{raw}`"),
                ));
            }
            if digits.len() > 20 || digits.parse::<u64>().is_err() {
                return Err(ApiError::bad_request(
                    "invalid_request",
                    format!("history cursor offset overflow: `{raw}`"),
                ));
            }
            Some(raw.clone())
        }
        None => None,
    };
    Ok(GameHistoryQuery { cursor, limit })
}

/// Parses and validates the public feed `limit` query (`1..=50`, default 50).
///
/// # Errors
///
/// Returns `400 invalid_request` for unknown keys or out-of-range limits.
pub fn parse_feed_limit(query: &BTreeMap<String, String>) -> Result<usize, ApiError> {
    ensure_query_keys(query, &["limit"])?;
    match query.get("limit") {
        Some(raw) => parse_bounded_limit(raw, "limit"),
        None => Ok(GAMES_PAGE_MAX_LIMIT),
    }
}

/// Normalized wire string for a leaderboard scope used in `ETag` inputs.
#[must_use]
pub const fn leaderboard_scope_wire(scope: GameLeaderboardScope) -> &'static str {
    match scope {
        GameLeaderboardScope::Lifetime => "lifetime",
        GameLeaderboardScope::Season => "season",
    }
}

/// Normalized wire string for a leaderboard board used in `ETag` inputs.
#[must_use]
pub const fn leaderboard_board_wire(board: GameLeaderboardBoard) -> &'static str {
    match board {
        GameLeaderboardBoard::LargestPull => "largest_pull",
        GameLeaderboardBoard::UpgraderValue => "upgrader_value",
        GameLeaderboardBoard::UpgraderMultiplier => "upgrader_multiplier",
        GameLeaderboardBoard::BattleWins => "battle_wins",
        GameLeaderboardBoard::UnderdogWins => "underdog_wins",
        GameLeaderboardBoard::SeasonXp => "season_xp",
    }
}

fn parse_leaderboard_scope(raw: &str) -> Result<GameLeaderboardScope, ApiError> {
    match raw {
        "lifetime" => Ok(GameLeaderboardScope::Lifetime),
        "season" => Ok(GameLeaderboardScope::Season),
        _ => Err(ApiError::bad_request(
            "invalid_request",
            format!("invalid `scope` value `{raw}`"),
        )),
    }
}

fn parse_leaderboard_board(raw: &str) -> Result<GameLeaderboardBoard, ApiError> {
    match raw {
        "largest_pull" => Ok(GameLeaderboardBoard::LargestPull),
        "upgrader_value" => Ok(GameLeaderboardBoard::UpgraderValue),
        "upgrader_multiplier" => Ok(GameLeaderboardBoard::UpgraderMultiplier),
        "battle_wins" => Ok(GameLeaderboardBoard::BattleWins),
        "underdog_wins" => Ok(GameLeaderboardBoard::UnderdogWins),
        "season_xp" => Ok(GameLeaderboardBoard::SeasonXp),
        _ => Err(ApiError::bad_request(
            "invalid_request",
            format!("invalid `board` value `{raw}`"),
        )),
    }
}

/// Parses and validates the strict public leaderboard query whitelist
/// (`scope` and `board` required, optional `limit` in `1..=20`).
///
/// # Errors
///
/// Returns `400 invalid_request` for missing/unknown/duplicate keys, invalid
/// scope/board values or out-of-range limits.
pub fn parse_leaderboards_query(
    query: &BTreeMap<String, String>,
) -> Result<GameLeaderboardQuery, ApiError> {
    ensure_query_keys(query, &["scope", "board", "limit"])?;
    let scope_raw = query.get("scope").ok_or_else(|| {
        ApiError::bad_request(
            "invalid_request",
            "missing required query parameter `scope`",
        )
    })?;
    let board_raw = query.get("board").ok_or_else(|| {
        ApiError::bad_request(
            "invalid_request",
            "missing required query parameter `board`",
        )
    })?;
    let scope = parse_leaderboard_scope(scope_raw)?;
    let board = parse_leaderboard_board(board_raw)?;
    let limit = match query.get("limit") {
        Some(raw) => {
            let parsed = raw.parse::<u32>().map_err(|_| {
                ApiError::bad_request("invalid_request", format!("invalid `limit` value `{raw}`"))
            })?;
            if !(1..=GAMES_LEADERBOARD_MAX_LIMIT).contains(&parsed) {
                return Err(ApiError::bad_request(
                    "invalid_request",
                    format!("`limit` must be in 1..={GAMES_LEADERBOARD_MAX_LIMIT}, got {parsed}"),
                ));
            }
            Some(parsed)
        }
        None => None,
    };
    Ok(GameLeaderboardQuery {
        scope,
        board,
        limit,
    })
}

/// Normalized wire string for a case sort key used in `ETag` inputs.
#[must_use]
pub const fn case_sort_wire(sort: GameCaseSort) -> &'static str {
    match sort {
        GameCaseSort::Rarity => "rarity",
        GameCaseSort::Price => "price",
        GameCaseSort::Family => "family",
        GameCaseSort::Name => "name",
        GameCaseSort::TopChance => "top_chance",
        GameCaseSort::Season => "season",
    }
}

/// Normalized wire string for a sort direction used in `ETag` inputs.
#[must_use]
pub const fn sort_order_wire(order: SortOrder) -> &'static str {
    match order {
        SortOrder::Asc => "asc",
        SortOrder::Desc => "desc",
    }
}

/// Default history page size constant exposed for tests/clients.
#[must_use]
pub const fn history_default_limit() -> usize {
    GAMES_HISTORY_DEFAULT_LIMIT
}
