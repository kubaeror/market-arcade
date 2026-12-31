//! Inventory query parsing and validation.

use serde::Deserialize;

use crate::error::ApiError;
use crate::routes::market::{query_bool, query_i64};
use crate::routes::pagination::QueryParamSource;

#[derive(Debug, Deserialize)]
pub struct InventoryListQuery {
    #[serde(default)]
    group_by: Option<String>,
    #[serde(default)]
    sort: Option<String>,
    #[serde(default)]
    sort_dir: Option<String>,
    #[serde(default)]
    category: Option<String>,
    #[serde(default)]
    rarity: Option<String>,
    #[serde(default)]
    collection: Option<String>,
    #[serde(default)]
    wear: Option<String>,
    #[serde(default)]
    edition: Option<String>,
    #[serde(default)]
    float_min_micro: Option<String>,
    #[serde(default)]
    float_max_micro: Option<String>,
    #[serde(default)]
    locker_id: Option<String>,
    #[serde(default)]
    status: Option<String>,
    #[serde(default)]
    source: Option<String>,
    #[serde(default)]
    kind: Option<String>,
    #[serde(default)]
    search: Option<String>,
    #[serde(default)]
    min_value_cents: Option<String>,
    #[serde(default)]
    max_value_cents: Option<String>,
    #[serde(default)]
    has_stickers: Option<String>,
}

impl QueryParamSource for InventoryListQuery {
    fn query_param(&self, key: &str) -> Option<&str> {
        match key {
            "group_by" => self.group_by.as_deref(),
            "sort" => self.sort.as_deref(),
            "sort_dir" => self.sort_dir.as_deref(),
            "category" => self.category.as_deref(),
            "rarity" => self.rarity.as_deref(),
            "collection" => self.collection.as_deref(),
            "wear" => self.wear.as_deref(),
            "edition" => self.edition.as_deref(),
            "float_min_micro" => self.float_min_micro.as_deref(),
            "float_max_micro" => self.float_max_micro.as_deref(),
            "locker_id" => self.locker_id.as_deref(),
            "status" => self.status.as_deref(),
            "source" => self.source.as_deref(),
            "kind" => self.kind.as_deref(),
            "search" => self.search.as_deref(),
            "min_value_cents" => self.min_value_cents.as_deref(),
            "max_value_cents" => self.max_value_cents.as_deref(),
            "has_stickers" => self.has_stickers.as_deref(),
            _ => None,
        }
    }
}

pub(super) struct InventoryQuery {
    pub(super) group_by: String,
    pub(super) sort: String,
    pub(super) sort_dir: String,
    pub(super) category: Option<String>,
    pub(super) rarity: Option<String>,
    pub(super) collection: Option<String>,
    pub(super) wear: Option<String>,
    pub(super) edition: Option<String>,
    pub(super) float_min: Option<i64>,
    pub(super) float_max: Option<i64>,
    pub(super) locker: Option<String>,
    pub(super) status: Option<String>,
    pub(super) source: Option<String>,
    pub(super) kind: Option<String>,
    pub(super) search: Option<String>,
    pub(super) min_value: Option<i64>,
    pub(super) max_value: Option<i64>,
    pub(super) has_stickers: bool,
}

pub(super) fn parse_query<Q: QueryParamSource + ?Sized>(
    query: &Q,
) -> Result<InventoryQuery, ApiError> {
    let get = |key: &str| {
        query
            .query_param(key)
            .map(|value| value.trim().to_string())
            .filter(|value| !value.is_empty())
    };
    let group_by = get("group_by")
        .unwrap_or_else(|| "stack".to_string())
        .to_ascii_lowercase();
    if !matches!(
        group_by.as_str(),
        "none"
            | "stack"
            | "base_skin"
            | "category"
            | "rarity"
            | "collection"
            | "locker"
            | "status"
            | "source"
    ) {
        return Err(ApiError::bad_request(
            "invalid_group_by",
            format!("unknown group_by `{group_by}`"),
        ));
    }
    let sort = get("sort")
        .unwrap_or_else(|| "name".to_string())
        .to_ascii_lowercase();
    if !matches!(
        sort.as_str(),
        "name"
            | "rarity"
            | "unit_fvm"
            | "value"
            | "stack_value"
            | "qty"
            | "float"
            | "wear"
            | "pnl"
            | "cost_basis"
            | "acquired"
            | "unlock_time"
            | "collection"
            | "container_opens"
            | "ev"
    ) {
        return Err(ApiError::bad_request(
            "invalid_sort",
            format!("unknown inventory sort `{sort}`"),
        ));
    }
    let sort_dir = get("sort_dir")
        .unwrap_or_else(|| "asc".to_string())
        .to_ascii_lowercase();
    if !matches!(sort_dir.as_str(), "asc" | "desc") {
        return Err(ApiError::bad_request(
            "invalid_sort_dir",
            format!("unknown sort direction `{sort_dir}`"),
        ));
    }
    let status = get("status").map(|value| value.to_ascii_lowercase());
    if let Some(status) = &status
        && !matches!(status.as_str(), "available" | "locked" | "listed")
    {
        return Err(ApiError::bad_request(
            "invalid_request",
            format!("unknown status filter `{status}`"),
        ));
    }
    let kind = get("kind").map(|value| value.to_ascii_lowercase());
    if let Some(kind) = &kind
        && !matches!(kind.as_str(), "instance" | "stack")
    {
        return Err(ApiError::bad_request(
            "invalid_request",
            format!("unknown kind filter `{kind}`"),
        ));
    }
    Ok(InventoryQuery {
        group_by,
        sort,
        sort_dir,
        category: get("category"),
        rarity: get("rarity"),
        collection: get("collection"),
        wear: get("wear"),
        edition: get("edition"),
        float_min: query_i64(query, "float_min_micro")?,
        float_max: query_i64(query, "float_max_micro")?,
        locker: get("locker_id"),
        status,
        source: get("source"),
        kind,
        search: get("search").map(|value| value.to_lowercase()),
        min_value: query_i64(query, "min_value_cents")?,
        max_value: query_i64(query, "max_value_cents")?,
        has_stickers: query_bool(query, "has_stickers")?,
    })
}
