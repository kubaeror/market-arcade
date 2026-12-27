//! VAULT730 item list query parsing.

use std::collections::BTreeMap;

use crate::error::ApiError;
use crate::routes::market::{query_bool, query_i64};
use crate::routes::pagination::{MAX_FILTER_QUERY_BYTES, parse_filter_query, parse_page_request};

pub(super) struct ListFilters {
    pub(super) category: Option<String>,
    pub(super) categories: Option<Vec<String>>,
    pub(super) rarity: Option<String>,
    pub(super) collection: Option<String>,
    pub(super) wear: Option<String>,
    pub(super) edition: Option<String>,
    pub(super) search: Option<String>,
    pub(super) min_price: Option<i64>,
    pub(super) max_price: Option<i64>,
    pub(super) min_discount_bps: Option<i64>,
    pub(super) only_sale: bool,
    pub(super) below_steam: bool,
    pub(super) in_stock: bool,
    pub(super) intake_state: Option<String>,
    pub(super) sort: String,
    pub(super) page: usize,
    pub(super) per_page: usize,
    pub(super) offset: usize,
    pub(super) cursor: Option<String>,
}

pub(super) fn parse_filters(query: &BTreeMap<String, String>) -> Result<ListFilters, ApiError> {
    let sort = parse_filter_query(query, "sort", MAX_FILTER_QUERY_BYTES)?
        .unwrap_or_else(|| "name".to_string())
        .to_ascii_lowercase();
    if !matches!(
        sort.as_str(),
        "name"
            | "price_asc"
            | "price_desc"
            | "discount"
            | "demand"
            | "stock"
            | "buyback"
            | "promo"
            | "below_steam"
            | "price_to_steam_asc"
    ) {
        return Err(ApiError::bad_request(
            "invalid_sort",
            format!("unknown vault sort `{sort}`"),
        ));
    }
    let intake_state = parse_filter_query(query, "intake_state", MAX_FILTER_QUERY_BYTES)?
        .map(|value| value.to_ascii_lowercase());
    if let Some(state) = &intake_state
        && !matches!(state.as_str(), "open" | "limited" | "full" | "reopening")
    {
        return Err(ApiError::bad_request(
            "invalid_request",
            format!("unknown intake state `{state}`"),
        ));
    }
    let categories = match query.get("categories") {
        Some(raw) => {
            if raw.len() > 1_000 {
                return Err(ApiError::bad_request(
                    "invalid_request",
                    "categories must be at most 1000 bytes",
                ));
            }
            let trimmed = raw.trim();
            if trimmed.is_empty() {
                return Err(ApiError::bad_request(
                    "invalid_request",
                    "categories must not be empty",
                ));
            }
            let mut parsed: Vec<String> = Vec::new();
            for token in trimmed.split(',') {
                let value = token.trim();
                if value.is_empty() {
                    return Err(ApiError::bad_request(
                        "invalid_request",
                        "categories contains an empty category",
                    ));
                }
                if value.len() > MAX_FILTER_QUERY_BYTES {
                    return Err(ApiError::bad_request(
                        "invalid_request",
                        format!("categories values must be at most {MAX_FILTER_QUERY_BYTES} bytes"),
                    ));
                }
                if !parsed.iter().any(|existing| existing == value) {
                    parsed.push(value.to_string());
                }
            }
            Some(parsed)
        }
        None => None,
    };
    let page_request = parse_page_request(query, 24, 100)?;
    Ok(ListFilters {
        category: parse_filter_query(query, "category", MAX_FILTER_QUERY_BYTES)?,
        categories,
        rarity: parse_filter_query(query, "rarity", MAX_FILTER_QUERY_BYTES)?,
        collection: parse_filter_query(query, "collection", MAX_FILTER_QUERY_BYTES)?,
        wear: parse_filter_query(query, "wear", MAX_FILTER_QUERY_BYTES)?,
        edition: parse_filter_query(query, "edition", MAX_FILTER_QUERY_BYTES)?,
        search: parse_filter_query(query, "search", MAX_FILTER_QUERY_BYTES)?
            .map(|value| value.to_lowercase()),
        min_price: query_i64(query, "min_price_cents")?,
        max_price: query_i64(query, "max_price_cents")?,
        min_discount_bps: query_i64(query, "min_discount_bps")?,
        only_sale: query_bool(query, "only_sale")? || query_bool(query, "only_promo")?,
        below_steam: query_bool(query, "below_steam")? || query_bool(query, "only_below_steam")?,
        in_stock: query_bool(query, "in_stock")?,
        intake_state,
        sort,
        page: page_request.page,
        per_page: page_request.limit,
        offset: page_request.offset,
        cursor: page_request.cursor,
    })
}
