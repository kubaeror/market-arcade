//! Profile and operator economy ledger routes.

use axum::Json;
use axum::extract::State;
use axum::http::HeaderMap;
use domain::enums::Wallet;
use engine::ledger::{LedgerEntry, LedgerKind};
use engine::world::World;
use serde::Deserialize;

use crate::dto::{EconomyLedgerEntryView, EconomyLedgerResponse};
use crate::error::ApiError;
use crate::extract::ApiQuery;
use crate::routes::market::{mutation_claims, verified_read_owner};
use crate::routes::pagination::{
    MAX_FILTER_QUERY_BYTES, QueryParamSource, paginate_query, parse_filter_query,
};
use crate::state::AppState;

#[derive(Debug, Deserialize)]
pub struct PlayerLedgerQuery {
    #[serde(default)]
    kind: Option<String>,
    #[serde(default)]
    wallet: Option<String>,
    #[serde(default)]
    limit: Option<String>,
    #[serde(default)]
    per_page: Option<String>,
    #[serde(default)]
    page: Option<String>,
    #[serde(default)]
    cursor: Option<String>,
}

impl QueryParamSource for PlayerLedgerQuery {
    fn query_param(&self, key: &str) -> Option<&str> {
        match key {
            "kind" => self.kind.as_deref(),
            "wallet" => self.wallet.as_deref(),
            "limit" => self.limit.as_deref(),
            "per_page" => self.per_page.as_deref(),
            "page" => self.page.as_deref(),
            "cursor" => self.cursor.as_deref(),
            _ => None,
        }
    }
}

#[derive(Debug, Deserialize)]
pub struct OperatorLedgerQuery {
    #[serde(default)]
    kind: Option<String>,
    #[serde(default)]
    wallet: Option<String>,
    #[serde(default)]
    profile_id: Option<String>,
    #[serde(default)]
    limit: Option<String>,
    #[serde(default)]
    per_page: Option<String>,
    #[serde(default)]
    page: Option<String>,
    #[serde(default)]
    cursor: Option<String>,
}

impl QueryParamSource for OperatorLedgerQuery {
    fn query_param(&self, key: &str) -> Option<&str> {
        match key {
            "kind" => self.kind.as_deref(),
            "wallet" => self.wallet.as_deref(),
            "profile_id" => self.profile_id.as_deref(),
            "limit" => self.limit.as_deref(),
            "per_page" => self.per_page.as_deref(),
            "page" => self.page.as_deref(),
            "cursor" => self.cursor.as_deref(),
            _ => None,
        }
    }
}

fn parse_ledger_filters<Q: QueryParamSource + ?Sized>(
    query: &Q,
) -> Result<(Option<LedgerKind>, Option<Wallet>), ApiError> {
    let kind = match parse_filter_query(query, "kind", MAX_FILTER_QUERY_BYTES)? {
        Some(raw) => Some(LedgerKind::from_key(raw.trim()).ok_or_else(|| {
            ApiError::bad_request("invalid_request", "invalid `kind` ledger filter")
        })?),
        None => None,
    };
    let wallet = match parse_filter_query(query, "wallet", 16)? {
        Some(raw) => match raw.trim() {
            "market" => Some(Wallet::Market),
            "vault" => Some(Wallet::Vault),
            _ => {
                return Err(ApiError::bad_request(
                    "invalid_request",
                    "`wallet` must be `market` or `vault`",
                ));
            }
        },
        None => None,
    };
    Ok((kind, wallet))
}

fn ledger_entry_view(
    world: &World,
    entry: &LedgerEntry,
    include_profile: bool,
) -> EconomyLedgerEntryView {
    let (profile_id, profile_name) = if include_profile {
        (
            Some(entry.profile_id.clone()),
            world
                .profile(&entry.profile_id)
                .map(|profile| profile.name.clone()),
        )
    } else {
        (None, None)
    };
    EconomyLedgerEntryView {
        id: entry.id,
        at_ms: entry.at_ms,
        world_time_ms: entry.world_time_ms,
        wallet: entry.wallet,
        amount_cents: entry.amount_cents,
        balance_after_cents: entry.balance_after_cents,
        kind: serde_json::to_value(entry.kind)
            .ok()
            .and_then(|value| value.as_str().map(str::to_string))
            .unwrap_or_else(|| "other".to_string()),
        note: entry.note.clone(),
        counterparty: entry.counterparty_label.clone(),
        profile_id,
        profile_name,
    }
}

/// `GET /api/me/economy/ledger` — session-scoped, redacted own ledger entries
/// with cursor pagination and kind/wallet filters. Never exposes raw
/// references, other profiles' entries or session secrets.
///
/// # Errors
///
/// Returns authentication or validation API errors.
pub async fn player_ledger(
    State(state): State<AppState>,
    headers: HeaderMap,
    ApiQuery(query): ApiQuery<PlayerLedgerQuery>,
) -> Result<Json<EconomyLedgerResponse>, ApiError> {
    let claims = mutation_claims(&state, &headers)?;
    let (kind, wallet) = parse_ledger_filters(&query)?;
    let world = state.world.lock().await;
    let owner = verified_read_owner(&world, &claims)?;
    let mut entries: Vec<EconomyLedgerEntryView> = world
        .ledger
        .iter()
        .filter(|entry| entry.profile_id == owner)
        .filter(|entry| kind.is_none_or(|kind| entry.kind == kind))
        .filter(|entry| wallet.is_none_or(|wallet| entry.wallet == wallet))
        .map(|entry| ledger_entry_view(&world, entry, false))
        .collect();
    entries.sort_by_key(|entry| std::cmp::Reverse(entry.id));
    let page = paginate_query(entries, &query, 50, 200)?;
    let has_more = page.next_cursor.is_some();
    Ok(Json(EconomyLedgerResponse {
        revision: world.revision,
        world_time_ms: world.world_time_ms,
        profile_id: Some(owner),
        items: page.items,
        total: page.total,
        limit: page.limit,
        next_cursor: page.next_cursor,
        has_more,
    }))
}

/// `GET /api/operator/economy/ledger` — operator-only full ledger view with
/// profile-id filtering, kind/wallet filters and cursor pagination. No
/// session cookies, secrets or raw ledger references are returned.
///
/// # Errors
///
/// Returns validation API errors.
pub async fn operator_ledger(
    State(state): State<AppState>,
    ApiQuery(query): ApiQuery<OperatorLedgerQuery>,
) -> Result<Json<EconomyLedgerResponse>, ApiError> {
    let (kind, wallet) = parse_ledger_filters(&query)?;
    let profile_filter = parse_filter_query(&query, "profile_id", 64)?;
    let world = state.world.lock().await;
    let mut entries: Vec<EconomyLedgerEntryView> = world
        .ledger
        .iter()
        .filter(|entry| {
            profile_filter
                .as_deref()
                .is_none_or(|profile| entry.profile_id == profile)
        })
        .filter(|entry| kind.is_none_or(|kind| entry.kind == kind))
        .filter(|entry| wallet.is_none_or(|wallet| entry.wallet == wallet))
        .map(|entry| ledger_entry_view(&world, entry, true))
        .collect();
    entries.sort_by_key(|entry| std::cmp::Reverse(entry.id));
    let page = paginate_query(entries, &query, 50, 200)?;
    let has_more = page.next_cursor.is_some();
    Ok(Json(EconomyLedgerResponse {
        revision: world.revision,
        world_time_ms: world.world_time_ms,
        profile_id: None,
        items: page.items,
        total: page.total,
        limit: page.limit,
        next_cursor: page.next_cursor,
        has_more,
    }))
}
