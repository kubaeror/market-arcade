//! Compact full-catalog Screener query endpoint.
//!
//! Builds one viewer/revision-keyed cache of compact rows (market quote +
//! analyst consensus + Vault intake), then evaluates conditions, search,
//! sorting, pagination and optional saved-screen summaries against that cache.

use std::cmp::Ordering;
use std::collections::BTreeMap;
use std::sync::Arc;

use axum::Json;
use axum::extract::{Query, State};
use axum::http::HeaderMap;
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use engine::valuation::{TopOfBookSnapshot, mul_div_sat};
use engine::world::World;
use serde::Deserialize;
use serde_json::json;

use crate::dto::screener::{ScreenerResponse, ScreenerRow, ScreenerScreenResult};
use crate::error::ApiError;
use crate::http_cache::{CacheMeta, EtagBuilder, not_modified, with_cache_headers};
use crate::routes::market::optional_viewer;
use crate::routes::market::query_u64;
use crate::state::AppState;

/// Default page size used by the web Screener.
const DEFAULT_PER_PAGE: usize = 50;
/// Hard cap on one Screener page response.
const MAX_PER_PAGE: usize = 100;
/// Maximum conditions accepted for the current query (raw request list).
const MAX_CONDITIONS: usize = 32;
/// Maximum saved-screen queries aggregated in one request.
const MAX_SCREENS: usize = 8;
/// Maximum conditions accepted per saved-screen query.
const MAX_SCREEN_CONDITIONS: usize = 32;
/// Maximum SKU ids returned across all saved screens in one response.
const MAX_RETURNED_SCREEN_SKUS: usize = 5_000;
/// Maximum characters accepted for a condition value.
const MAX_CONDITION_VALUE_CHARS: usize = 128;
/// Maximum characters accepted for a saved-screen id.
const MAX_SCREEN_ID_CHARS: usize = 64;
/// Maximum raw bytes accepted in the `conditions` query parameter.
const MAX_CONDITIONS_QUERY_BYTES: usize = 16_384;
/// Maximum raw bytes accepted in the `screens` query parameter.
const MAX_SCREENS_QUERY_BYTES: usize = 32_768;

const TOP_VOLUME: &str = "top_volume";

/// Public Screener sub-router (paths relative to `/api`).
pub fn router() -> axum::Router<AppState> {
    axum::Router::new().route("/screener", get(query))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Logic {
    And,
    Or,
}

impl Logic {
    fn parse(raw: &str, default: Self) -> Result<Self, ApiError> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "" => Ok(default),
            "and" => Ok(Self::And),
            "or" => Ok(Self::Or),
            _ => Err(ApiError::bad_request(
                "invalid_request",
                "invalid `logic` (expected `and` or `or`)",
            )),
        }
    }

    const fn as_str(self) -> &'static str {
        match self {
            Self::And => "and",
            Self::Or => "or",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Field {
    PriceCents,
    DiscountVsReferenceBps,
    SpreadBps,
    Change24hBps,
    Change7dBps,
    Volume24hGrossCents,
    DemandScoreBps,
    ConsensusExpectedChangeBps,
    ConsensusBullishBps,
    ConsensusConfidenceBps,
    ConfidenceBps,
    IntakeState,
    DemandLabel,
    Category,
    Rarity,
}

impl Field {
    fn parse(raw: &str) -> Result<Self, ApiError> {
        let parsed = match raw.trim() {
            "price_cents" => Self::PriceCents,
            "discount_vs_reference_bps" => Self::DiscountVsReferenceBps,
            "spread_bps" => Self::SpreadBps,
            "change_24h_bps" => Self::Change24hBps,
            "change_7d_bps" => Self::Change7dBps,
            "volume_24h_gross_cents" => Self::Volume24hGrossCents,
            "demand_score_bps" => Self::DemandScoreBps,
            "consensus_expected_change_bps" => Self::ConsensusExpectedChangeBps,
            "consensus_bullish_bps" => Self::ConsensusBullishBps,
            "consensus_confidence_bps" => Self::ConsensusConfidenceBps,
            "confidence_bps" => Self::ConfidenceBps,
            "intake_state" => Self::IntakeState,
            "demand_label" => Self::DemandLabel,
            "category" => Self::Category,
            "rarity" => Self::Rarity,
            _ => {
                return Err(ApiError::bad_request(
                    "invalid_request",
                    format!("unknown screener condition field `{raw}`"),
                ));
            }
        };
        Ok(parsed)
    }

    const fn as_str(self) -> &'static str {
        match self {
            Self::PriceCents => "price_cents",
            Self::DiscountVsReferenceBps => "discount_vs_reference_bps",
            Self::SpreadBps => "spread_bps",
            Self::Change24hBps => "change_24h_bps",
            Self::Change7dBps => "change_7d_bps",
            Self::Volume24hGrossCents => "volume_24h_gross_cents",
            Self::DemandScoreBps => "demand_score_bps",
            Self::ConsensusExpectedChangeBps => "consensus_expected_change_bps",
            Self::ConsensusBullishBps => "consensus_bullish_bps",
            Self::ConsensusConfidenceBps => "consensus_confidence_bps",
            Self::ConfidenceBps => "confidence_bps",
            Self::IntakeState => "intake_state",
            Self::DemandLabel => "demand_label",
            Self::Category => "category",
            Self::Rarity => "rarity",
        }
    }

    const fn is_text(self) -> bool {
        matches!(
            self,
            Self::IntakeState | Self::DemandLabel | Self::Category | Self::Rarity
        )
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Op {
    Gte,
    Lte,
    Eq,
    Neq,
    Contains,
}

impl Op {
    fn parse(raw: &str) -> Result<Self, ApiError> {
        let parsed = match raw.trim() {
            "gte" => Self::Gte,
            "lte" => Self::Lte,
            "eq" => Self::Eq,
            "neq" => Self::Neq,
            "contains" => Self::Contains,
            _ => {
                return Err(ApiError::bad_request(
                    "invalid_request",
                    format!("unknown screener condition operator `{raw}`"),
                ));
            }
        };
        Ok(parsed)
    }

    const fn as_str(self) -> &'static str {
        match self {
            Self::Gte => "gte",
            Self::Lte => "lte",
            Self::Eq => "eq",
            Self::Neq => "neq",
            Self::Contains => "contains",
        }
    }
}

#[derive(Debug, Clone)]
struct Condition {
    field: Field,
    op: Op,
    value: String,
}

impl Condition {
    fn canonical(&self) -> serde_json::Value {
        json!({
            "field": self.field.as_str(),
            "op": self.op.as_str(),
            "value": self.value,
        })
    }
}

#[derive(Debug, Clone)]
struct ScreenQuery {
    id: String,
    logic: Logic,
    conditions: Vec<Condition>,
    include_skus: bool,
}

impl ScreenQuery {
    fn canonical(&self) -> serde_json::Value {
        json!({
            "id": self.id,
            "logic": self.logic.as_str(),
            "conditions": self.conditions.iter().map(Condition::canonical).collect::<Vec<_>>(),
            "include_skus": self.include_skus,
        })
    }
}

#[derive(Debug)]
struct ParsedQuery {
    logic: Logic,
    conditions: Vec<Condition>,
    search: Option<String>,
    sort: String,
    page: usize,
    per_page: usize,
    screens: Vec<ScreenQuery>,
}

#[derive(Debug, Deserialize)]
struct RawCondition {
    field: String,
    op: String,
    value: String,
}

#[derive(Debug, Deserialize)]
struct RawScreen {
    id: String,
    #[serde(default)]
    logic: String,
    #[serde(default)]
    conditions: Vec<RawCondition>,
    #[serde(default)]
    include_skus: bool,
}

fn parse_conditions(
    raw: Vec<RawCondition>,
    max_conditions: usize,
) -> Result<Vec<Condition>, ApiError> {
    if raw.len() > max_conditions {
        return Err(ApiError::bad_request(
            "invalid_request",
            format!("at most {max_conditions} conditions are accepted"),
        ));
    }
    let mut out = Vec::with_capacity(raw.len());
    for item in raw {
        let field = Field::parse(&item.field)?;
        let op = Op::parse(&item.op)?;
        let value = item.value.trim().to_string();
        if value.chars().count() > MAX_CONDITION_VALUE_CHARS {
            return Err(ApiError::bad_request(
                "invalid_request",
                format!("condition value exceeds {MAX_CONDITION_VALUE_CHARS} characters"),
            ));
        }
        // Match the client evaluator: empty values are ignored.
        if value.is_empty() {
            continue;
        }
        out.push(Condition { field, op, value });
    }
    Ok(out)
}

fn parse_sort(query: &BTreeMap<String, String>) -> Result<String, ApiError> {
    let sort = query
        .get("sort")
        .map(|value| value.trim().to_ascii_lowercase())
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| TOP_VOLUME.to_string());
    let allowed = matches!(
        sort.as_str(),
        "best_price"
            | "price_asc"
            | "price_desc"
            | "biggest_discount"
            | "biggest_spread"
            | "newly_listed"
            | "top_volume"
            | "below_steam"
            | "price_to_steam_asc"
    );
    if !allowed {
        return Err(ApiError::bad_request(
            "invalid_sort",
            format!("unknown sort `{sort}`"),
        ));
    }
    Ok(sort)
}

fn parse_query(query: &BTreeMap<String, String>) -> Result<ParsedQuery, ApiError> {
    let logic = Logic::parse(query.get("logic").map_or("", String::as_str), Logic::And)?;
    let conditions = match query.get("conditions") {
        Some(raw) if !raw.trim().is_empty() => {
            if raw.len() > MAX_CONDITIONS_QUERY_BYTES {
                return Err(ApiError::bad_request(
                    "invalid_request",
                    format!("`conditions` exceeds {MAX_CONDITIONS_QUERY_BYTES} bytes"),
                ));
            }
            let raw_conditions: Vec<RawCondition> = serde_json::from_str(raw).map_err(|_| {
                ApiError::bad_request("invalid_request", "invalid `conditions` JSON")
            })?;
            parse_conditions(raw_conditions, MAX_CONDITIONS)?
        }
        _ => Vec::new(),
    };
    let screens = match query.get("screens") {
        Some(raw) if !raw.trim().is_empty() => {
            if raw.len() > MAX_SCREENS_QUERY_BYTES {
                return Err(ApiError::bad_request(
                    "invalid_request",
                    format!("`screens` exceeds {MAX_SCREENS_QUERY_BYTES} bytes"),
                ));
            }
            let raw_screens: Vec<RawScreen> = serde_json::from_str(raw)
                .map_err(|_| ApiError::bad_request("invalid_request", "invalid `screens` JSON"))?;
            if raw_screens.len() > MAX_SCREENS {
                return Err(ApiError::bad_request(
                    "invalid_request",
                    format!("at most {MAX_SCREENS} saved screens are accepted"),
                ));
            }
            let mut seen = std::collections::BTreeSet::new();
            let mut parsed = Vec::with_capacity(raw_screens.len());
            for raw_screen in raw_screens {
                let id = raw_screen.id.trim().to_string();
                if id.is_empty() || id.chars().count() > MAX_SCREEN_ID_CHARS {
                    return Err(ApiError::bad_request(
                        "invalid_request",
                        format!("saved screen id must be 1..={MAX_SCREEN_ID_CHARS} characters"),
                    ));
                }
                if !seen.insert(id.clone()) {
                    return Err(ApiError::bad_request(
                        "invalid_request",
                        format!("duplicate saved screen id `{id}`"),
                    ));
                }
                let screen_logic = Logic::parse(&raw_screen.logic, Logic::And)?;
                let screen_conditions =
                    parse_conditions(raw_screen.conditions, MAX_SCREEN_CONDITIONS)?;
                parsed.push(ScreenQuery {
                    id,
                    logic: screen_logic,
                    conditions: screen_conditions,
                    include_skus: raw_screen.include_skus,
                });
            }
            parsed
        }
        _ => Vec::new(),
    };
    let search = query
        .get("search")
        .map(|value| value.trim().to_lowercase())
        .filter(|value| !value.is_empty());
    let page = usize::try_from(query_u64(query, "page")?.unwrap_or(1).max(1)).unwrap_or(1);
    let per_page = usize::try_from(
        query_u64(query, "per_page")?
            .unwrap_or(DEFAULT_PER_PAGE as u64)
            .clamp(1, MAX_PER_PAGE as u64),
    )
    .unwrap_or(DEFAULT_PER_PAGE);
    Ok(ParsedQuery {
        logic,
        conditions,
        search,
        sort: parse_sort(query)?,
        page,
        per_page,
        screens,
    })
}

fn numeric_value(row: &ScreenerRow, field: Field) -> Option<i64> {
    match field {
        Field::PriceCents => row.price_cents,
        Field::DiscountVsReferenceBps => row.discount_vs_reference_bps,
        Field::SpreadBps => row.spread_bps,
        Field::Change24hBps => row.change_24h_bps,
        Field::Change7dBps => row.change_7d_bps,
        Field::Volume24hGrossCents => Some(row.volume_24h_gross_cents),
        Field::DemandScoreBps => Some(row.demand_score_bps),
        Field::ConsensusExpectedChangeBps => row.consensus_expected_change_bps,
        Field::ConsensusBullishBps => row.consensus_bullish_bps,
        Field::ConsensusConfidenceBps => row.consensus_confidence_bps,
        Field::ConfidenceBps => Some(row.confidence_bps),
        Field::IntakeState | Field::DemandLabel | Field::Category | Field::Rarity => None,
    }
}

fn text_value(row: &ScreenerRow, field: Field) -> &str {
    match field {
        Field::IntakeState => row.intake_state.as_str(),
        Field::DemandLabel => row.demand_label.as_str(),
        Field::Category => row.category.as_str(),
        Field::Rarity => row.rarity.as_str(),
        _ => "",
    }
}

#[allow(clippy::cast_precision_loss)]
fn numeric_condition_matches(raw: Option<i64>, op: Op, value: &str) -> bool {
    let Some(raw) = raw else {
        return false;
    };
    let Ok(target) = value.parse::<f64>() else {
        return false;
    };
    if !target.is_finite() {
        return false;
    }
    let lhs = raw as f64;
    let ordering = lhs.total_cmp(&target);
    match op {
        Op::Gte => ordering != Ordering::Less,
        Op::Lte => ordering != Ordering::Greater,
        Op::Eq => ordering == Ordering::Equal,
        Op::Neq => ordering != Ordering::Equal,
        Op::Contains => raw.to_string().contains(value),
    }
}

fn text_condition_matches(raw: &str, op: Op, value: &str) -> bool {
    let text = raw.to_lowercase();
    let needle = value.to_lowercase();
    if needle.is_empty() {
        return true;
    }
    match op {
        Op::Eq => text == needle,
        Op::Neq => text != needle,
        Op::Contains => text.contains(&needle),
        Op::Gte | Op::Lte => false,
    }
}

fn condition_matches(row: &ScreenerRow, condition: &Condition) -> bool {
    if condition.field.is_text() {
        text_condition_matches(
            text_value(row, condition.field),
            condition.op,
            &condition.value,
        )
    } else {
        numeric_condition_matches(
            numeric_value(row, condition.field),
            condition.op,
            &condition.value,
        )
    }
}

fn conditions_match(row: &ScreenerRow, conditions: &[Condition], logic: Logic) -> bool {
    if conditions.is_empty() {
        return true;
    }
    match logic {
        Logic::And => conditions
            .iter()
            .all(|condition| condition_matches(row, condition)),
        Logic::Or => conditions
            .iter()
            .any(|condition| condition_matches(row, condition)),
    }
}

fn row_matches_search(row: &ScreenerRow, needle: &str) -> bool {
    format!(
        "{} {} {} {}",
        row.name, row.sku, row.category_name, row.rarity_name
    )
    .to_lowercase()
    .contains(needle)
}

fn compare_rows(a: &ScreenerRow, b: &ScreenerRow, sort: &str) -> Ordering {
    let ordering = match sort {
        "best_price" | "price_asc" => a
            .price_cents
            .unwrap_or(a.reference_price_cents)
            .cmp(&b.price_cents.unwrap_or(b.reference_price_cents)),
        "price_desc" => b
            .price_cents
            .unwrap_or(b.reference_price_cents)
            .cmp(&a.price_cents.unwrap_or(a.reference_price_cents)),
        "biggest_discount" => b
            .discount_vs_reference_bps
            .unwrap_or(i64::MIN)
            .cmp(&a.discount_vs_reference_bps.unwrap_or(i64::MIN)),
        "biggest_spread" => b
            .spread_bps
            .unwrap_or(i64::MIN)
            .cmp(&a.spread_bps.unwrap_or(i64::MIN)),
        "newly_listed" => b.newly_listed_at_ms.cmp(&a.newly_listed_at_ms),
        "top_volume" => b
            .volume_24h_gross_cents
            .cmp(&a.volume_24h_gross_cents)
            .then_with(|| b.volume_24h_qty.cmp(&a.volume_24h_qty)),
        "below_steam" => b
            .discount_vs_reference_bps
            .unwrap_or(i64::MIN)
            .cmp(&a.discount_vs_reference_bps.unwrap_or(i64::MIN))
            .then_with(|| b.best_ask_cents.is_some().cmp(&a.best_ask_cents.is_some())),
        "price_to_steam_asc" => {
            let a_price = i128::from(a.price_cents.unwrap_or(a.reference_price_cents));
            let b_price = i128::from(b.price_cents.unwrap_or(b.reference_price_cents));
            let lhs = a_price * i128::from(b.reference_price_cents.max(1));
            let rhs = b_price * i128::from(a.reference_price_cents.max(1));
            lhs.cmp(&rhs)
        }
        _ => Ordering::Equal,
    };
    ordering.then_with(|| a.sku.cmp(&b.sku))
}

fn build_snapshot(
    state: &AppState,
    world: &World,
    viewer: Option<&str>,
) -> Result<(Vec<ScreenerRow>, usize), ApiError> {
    let index = state.catalog_lookup();
    let books = TopOfBookSnapshot::new(&world.market, viewer);
    let newest_listed = crate::routes::market::read_list::newest_listed_by_sku(world);
    let consensus: Vec<_> = world
        .analyst_consensus_list(world.world_time_ms)
        .into_iter()
        .filter(|snapshot| world.is_sku_tradable(&snapshot.sku))
        .collect();
    let consensus_count = consensus.len();
    let consensus_by_sku: BTreeMap<&str, _> = consensus
        .iter()
        .map(|snapshot| (snapshot.sku.as_str(), snapshot))
        .collect();
    let mut rows = Vec::with_capacity(state.catalog.skus.len());
    for sku in &state.catalog.skus {
        if !world.is_sku_tradable(&sku.id) {
            continue;
        }
        let quote = world
            .quote_lite_with_book(&sku.id, viewer, &books)
            .map_err(ApiError::from)?;
        let discount_vs_reference_bps = quote.best_ask_cents.and_then(|ask| {
            if quote.reference_price_cents > 0 {
                Some(mul_div_sat(
                    quote.reference_price_cents.saturating_sub(ask),
                    10_000,
                    quote.reference_price_cents,
                ))
            } else {
                None
            }
        });
        let category = index.category(sku.category.as_str());
        let rarity = index.rarity(sku.rarity.as_str());
        let market_demand_bps = world
            .vault
            .skus
            .get(&sku.id)
            .map_or(10_000, |sku_state| sku_state.demand_bps);
        let vault_state = world.vault_effective_sku_state(&sku.id);
        let consensus_row = consensus_by_sku.get(sku.id.as_str()).copied();
        rows.push(ScreenerRow {
            sku: sku.id.clone(),
            name: sku.display_name.clone(),
            image: sku.image.clone(),
            category: sku.category.clone(),
            category_name: category
                .map_or_else(|| sku.category.clone(), |entry| entry.name.clone()),
            rarity: sku.rarity.clone(),
            rarity_name: rarity.map_or_else(|| sku.rarity.clone(), |entry| entry.name.clone()),
            rarity_color: rarity.map_or_else(|| "#8b8b8b".to_string(), |entry| entry.color.clone()),
            price_cents: Some(quote.best_ask_cents.unwrap_or(quote.reference_price_cents)),
            reference_price_cents: quote.reference_price_cents,
            fvm_cents: quote.fvm_cents,
            discount_vs_reference_bps,
            spread_bps: quote.spread_bps,
            change_24h_bps: quote.change_24h_bps,
            change_7d_bps: quote.change_7d_bps,
            volume_24h_gross_cents: quote.volume_24h_gross_cents,
            demand_label: World::demand_label(market_demand_bps).to_string(),
            demand_score_bps: market_demand_bps,
            confidence_bps: quote.confidence_bps,
            intake_state: vault_state.intake_state.as_str().to_string(),
            vault_demand_label: Some(World::demand_label(vault_state.demand_bps).to_string()),
            consensus_median_target_cents: consensus_row.map(|row| row.median_target_cents),
            consensus_expected_change_bps: consensus_row.map(|row| row.expected_change_bps),
            consensus_bullish_bps: consensus_row.map(|row| row.bullish_bps),
            consensus_confidence_bps: consensus_row.map(|row| row.confidence_bps),
            consensus_low_target_cents: consensus_row.map(|row| row.low_target_cents),
            consensus_high_target_cents: consensus_row.map(|row| row.high_target_cents),
            best_ask_cents: quote.best_ask_cents,
            volume_24h_qty: quote.volume_24h_qty,
            newly_listed_at_ms: newest_listed
                .get(sku.id.as_str())
                .copied()
                .unwrap_or(i64::MIN),
        });
    }
    rows.sort_by(|a, b| compare_rows(a, b, TOP_VOLUME));
    Ok((rows, consensus_count))
}

fn canonical_conditions(conditions: &[Condition]) -> String {
    serde_json::to_string(
        &conditions
            .iter()
            .map(Condition::canonical)
            .collect::<Vec<_>>(),
    )
    .unwrap_or_default()
}

fn canonical_screens(screens: &[ScreenQuery]) -> String {
    serde_json::to_string(
        &screens
            .iter()
            .map(ScreenQuery::canonical)
            .collect::<Vec<_>>(),
    )
    .unwrap_or_default()
}

fn screener_etag(
    state: &AppState,
    world: &World,
    viewer: Option<&str>,
    query: &ParsedQuery,
) -> String {
    EtagBuilder::new("screener")
        .field("catalog_version", state.catalog.catalog_version.as_str())
        .field("content_version", state.content.content_version.as_str())
        .field("world_revision", world.revision.to_string())
        .field("world_time_ms", world.world_time_ms.to_string())
        .opt_field("viewer", viewer.map(str::to_string))
        .field("logic", query.logic.as_str())
        .field("conditions", canonical_conditions(&query.conditions))
        .opt_field("search", query.search.clone())
        .field("sort", query.sort.clone())
        .field("page", query.page.to_string())
        .field("per_page", query.per_page.to_string())
        .field("screens", canonical_screens(&query.screens))
        .finish()
}

fn cached_snapshot(
    state: &AppState,
    world: &World,
    revision: u64,
    world_time_ms: i64,
    viewer: Option<&str>,
) -> Result<(Arc<Vec<ScreenerRow>>, usize), ApiError> {
    {
        let cache = state
            .screener_cache
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(hit) = cache.get(revision, world_time_ms, viewer) {
            return Ok(hit);
        }
    }
    state.record_read_model_build();
    let (rows, consensus_count) = build_snapshot(state, world, viewer)?;
    let rows = Arc::new(rows);
    state
        .screener_cache
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .insert(
            revision,
            world_time_ms,
            viewer,
            Arc::clone(&rows),
            consensus_count,
        );
    Ok((rows, consensus_count))
}

/// `GET /api/screener` — public compact full-catalog Screener query.
///
/// Optional session cookie applies own-quote-excluded FVM like the market
/// summary routes. The compact row snapshot is cached per world
/// revision/time/viewer (`ScreenerCache`), while conditions, search, sorting,
/// pagination and saved-screen summaries evaluate against the cache outside
/// the world lock.
///
/// # Errors
///
/// Returns structured `400 invalid_request` / `invalid_sort` for bad query
/// parameters and `500 internal_error` on read-model failures.
#[allow(clippy::too_many_lines)]
pub async fn query(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(raw_query): Query<BTreeMap<String, String>>,
) -> Result<Response, ApiError> {
    let parsed = parse_query(&raw_query)?;
    let (rows, consensus_count, revision, world_time_ms, cache) = {
        let world = state.world.lock().await;
        let viewer = optional_viewer(&state, &headers, &world);
        let revision = world.revision;
        let world_time_ms = world.world_time_ms;
        let etag = screener_etag(&state, &world, viewer.as_deref(), &parsed);
        let cache = CacheMeta::optional_viewer(etag, viewer.is_some());
        if let Some(response) = not_modified(&headers, &cache) {
            return Ok(response);
        }
        let (rows, consensus_count) =
            cached_snapshot(&state, &world, revision, world_time_ms, viewer.as_deref())?;
        (rows, consensus_count, revision, world_time_ms, cache)
    };

    let mut matching: Vec<&ScreenerRow> = rows
        .iter()
        .filter(|row| conditions_match(row, &parsed.conditions, parsed.logic))
        .filter(|row| {
            parsed
                .search
                .as_deref()
                .is_none_or(|needle| row_matches_search(row, needle))
        })
        .collect();
    if matches!(parsed.sort.as_str(), "biggest_discount" | "below_steam") {
        matching.retain(|row| {
            row.discount_vs_reference_bps
                .is_some_and(|discount| discount > 0)
        });
    }
    if parsed.sort != TOP_VOLUME {
        matching.sort_by(|a, b| compare_rows(a, b, &parsed.sort));
    }
    let total = matching.len();
    let total_pages = total.div_ceil(parsed.per_page).max(1);
    let start = parsed
        .page
        .saturating_sub(1)
        .saturating_mul(parsed.per_page);
    let items = matching
        .into_iter()
        .skip(start)
        .take(parsed.per_page)
        .cloned()
        .collect();

    let mut sku_budget = MAX_RETURNED_SCREEN_SKUS;
    let mut screens = Vec::with_capacity(parsed.screens.len());
    for screen in &parsed.screens {
        let mut matching_count = 0usize;
        let mut skus = screen.include_skus.then(Vec::new);
        for row in rows.iter() {
            if conditions_match(row, &screen.conditions, screen.logic) {
                matching_count += 1;
                if let Some(skus) = &mut skus
                    && sku_budget > 0
                {
                    skus.push(row.sku.clone());
                    sku_budget -= 1;
                }
            }
        }
        let skus_truncated = skus
            .as_ref()
            .is_some_and(|skus| skus.len() < matching_count);
        screens.push(ScreenerScreenResult {
            id: screen.id.clone(),
            total: matching_count,
            skus,
            skus_truncated,
        });
    }

    Ok(with_cache_headers(
        Json(ScreenerResponse {
            items,
            total,
            page: parsed.page,
            per_page: parsed.per_page,
            total_pages,
            market_count: rows.len(),
            consensus_count,
            screens,
            revision,
            world_time_ms,
        })
        .into_response(),
        &cache,
    ))
}
