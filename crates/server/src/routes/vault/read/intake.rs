use axum::Json;
use axum::extract::State;
use axum::http::HeaderMap;
use domain::catalog::Sku;
use engine::vault::IntakeState;
use engine::world::World;
use serde::Deserialize;

use crate::dto::vault::{VaultCategorySummary, VaultIntakeResponse, VaultIntakeSkuSummary};
use crate::error::ApiError;
use crate::extract::ApiQuery;
use crate::routes::market::optional_viewer;
use crate::routes::pagination::QueryParamSource;
use crate::state::AppState;

#[derive(Debug, Deserialize)]
pub struct VaultIntakeQuery {
    #[serde(default)]
    category: Option<String>,
    #[serde(default)]
    skus: Option<String>,
    #[serde(default)]
    limit: Option<String>,
    #[serde(default)]
    per_page: Option<String>,
    #[serde(default)]
    page: Option<String>,
    #[serde(default)]
    cursor: Option<String>,
}

impl QueryParamSource for VaultIntakeQuery {
    fn query_param(&self, key: &str) -> Option<&str> {
        match key {
            "category" => self.category.as_deref(),
            "skus" => self.skus.as_deref(),
            "limit" => self.limit.as_deref(),
            "per_page" => self.per_page.as_deref(),
            "page" => self.page.as_deref(),
            "cursor" => self.cursor.as_deref(),
            _ => None,
        }
    }
}

/// `GET /api/vault/intake` — public category/SKU intake summaries plus the
/// viewer's rolling quota reset time when authenticated. SKU rows are
/// paginated (`page`, `per_page` default 100, max 500) and can be filtered by
/// `category` or a bounded comma-separated `skus` list (max 100).
///
/// # Errors
///
/// Returns `400 invalid_request` for malformed query parameters or an invalid
/// `skus` list.
#[allow(clippy::too_many_lines)]
pub async fn intake(
    State(state): State<AppState>,
    headers: HeaderMap,
    ApiQuery(query): ApiQuery<VaultIntakeQuery>,
) -> Result<Json<VaultIntakeResponse>, ApiError> {
    let page_request = crate::routes::pagination::parse_page_request(&query, 100, 500)?;
    let page = page_request.page;
    let per_page = page_request.limit;
    let category = query
        .category
        .as_deref()
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty());
    let sku_filter = match query.skus.as_deref() {
        Some(raw) => Some(
            crate::routes::catalog::parse_sku_list(raw)?
                .into_iter()
                .collect::<std::collections::BTreeSet<_>>(),
        ),
        None => None,
    };
    let world = state.world.lock().await;
    let viewer = optional_viewer(&state, &headers, &world);
    let status_map = world.vault_all_category_statuses();
    let categories = status_map
        .values()
        .cloned()
        .map(|status| {
            let name = state
                .catalog
                .categories
                .iter()
                .find(|category| category.id == status.category)
                .map_or_else(|| status.category.clone(), |category| category.name.clone());
            VaultCategorySummary { name, status }
        })
        .collect::<Vec<_>>();
    let mut matching: Vec<&Sku> = state
        .catalog
        .skus
        .iter()
        .filter(|sku| {
            world.is_sku_tradable(&sku.id)
                && category
                    .as_ref()
                    .is_none_or(|category| &sku.category == category)
                && sku_filter
                    .as_ref()
                    .is_none_or(|filter| filter.contains(sku.id.as_str()))
        })
        .collect();
    matching.sort_by(|a, b| a.id.cmp(&b.id));
    let total = matching.len();
    let total_pages = total.div_ceil(per_page).max(1);
    let start = page_request.offset.min(total);
    let end = start.saturating_add(per_page).min(total);
    let next_cursor = (end < total).then(|| crate::routes::pagination::encode_offset_cursor(end));
    let mut items = Vec::with_capacity(end.saturating_sub(start));
    for sku in matching.into_iter().skip(start).take(end - start) {
        let stock = world.vault_stock_units(&sku.id);
        let sku_state = world.vault_effective_sku_state(&sku.id);
        let days = world.vault_days_of_supply_ref(&sku.id, &sku_state);
        let category_state = status_map
            .get(&sku.category)
            .map_or(IntakeState::Open, |status| status.state);
        items.push(VaultIntakeSkuSummary {
            sku: sku.id.clone(),
            category: sku.category.clone(),
            stock_units: stock,
            target_units_micro: world.vault_target_units_micro(&sku.id),
            soft_cap_units: world.vault_soft_cap_units(&sku.id),
            hard_cap_units: world.vault_hard_cap_units(&sku.id),
            intake_state: sku_state.intake_state.as_str().to_string(),
            category_state: category_state.as_str().to_string(),
            demand_score_bps: sku_state.demand_bps,
            demand_label: World::demand_label(sku_state.demand_bps).to_string(),
            days_of_supply: days,
        });
    }
    let user_quota = viewer
        .as_ref()
        .map(|profile| world.vault_quota_limits(profile));
    let quota_reset_at_ms = user_quota.as_ref().and_then(|quota| quota.reset_at_ms);
    let window_ms = i64::try_from(world.rules.vault.intake.quota.window_ms)
        .unwrap_or(86_400_000)
        .max(1);
    Ok(Json(VaultIntakeResponse {
        categories,
        items,
        total,
        page,
        per_page,
        total_pages,
        next_cursor,
        user_quota,
        quota_reset_at_ms,
        window_ms,
        revision: world.revision,
        world_time_ms: world.world_time_ms,
    }))
}
