//! Inventory query parsing and validation.

use std::collections::BTreeMap;

use crate::error::ApiError;
use crate::routes::market::{query_bool, query_i64};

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

pub(super) fn parse_query(query: &BTreeMap<String, String>) -> Result<InventoryQuery, ApiError> {
    let get = |key: &str| {
        query
            .get(key)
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
