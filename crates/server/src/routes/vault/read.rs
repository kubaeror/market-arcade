//! Public VAULT730 reads: item list/detail, intake and promos.

use std::collections::BTreeMap;

use axum::Json;
use axum::extract::{Path, Query, State};
use axum::http::HeaderMap;
use domain::catalog::Sku;
use engine::inventory::ItemInstance;
use engine::items::stickers::sticker_previews_for_instance;
use engine::tape::TapeFilter;
use engine::valuation::mul_div_sat;
use engine::vault::sku_quote;
use engine::world::World;

use crate::dto::vault::{
    VaultCategorySummary, VaultInstanceSummary, VaultIntakeResponse, VaultIntakeSkuSummary,
    VaultItemDetail, VaultItemSummary, VaultItemsResponse, VaultVariantSummary,
};
use crate::error::ApiError;
use crate::routes::market::{optional_viewer, sku_not_found};
use crate::state::AppState;

mod filters;
use filters::parse_filters;

fn summary_for(
    state: &AppState,
    world: &World,
    sku: &Sku,
    viewer: Option<&str>,
    preview_instance: Option<&ItemInstance>,
) -> Result<VaultItemSummary, ApiError> {
    let quote = world.quote(&sku.id, viewer).map_err(ApiError::from)?;
    let vault_quote = sku_quote(world, &sku.id, viewer).map_err(ApiError::from)?;
    let base = state.catalog.base_item(&sku.base_id);
    let category_name = state
        .catalog
        .categories
        .iter()
        .find(|category| category.id == sku.category)
        .map_or_else(|| sku.category.clone(), |category| category.name.clone());
    let rarity = state
        .catalog
        .rarities
        .iter()
        .find(|rarity| rarity.id == sku.rarity);
    let collection_id = base.and_then(|base| base.collection.clone());
    let collection_name = collection_id.as_deref().and_then(|id| {
        state
            .catalog
            .collections
            .iter()
            .find(|collection| collection.id == id)
            .map(|collection| collection.name.clone())
    });
    let reference = quote.reference_price_cents.max(1);
    let discount_vs_reference_bps = mul_div_sat(
        reference.saturating_sub(vault_quote.sale_cents),
        10_000,
        reference,
    );
    Ok(VaultItemSummary {
        sku: sku.id.clone(),
        base_id: sku.base_id.clone(),
        name: sku.display_name.clone(),
        base_name: base.map_or_else(|| sku.base_id.clone(), |item| item.name.clone()),
        category: sku.category.clone(),
        category_name,
        rarity: sku.rarity.clone(),
        rarity_name: rarity.map_or_else(|| sku.rarity.clone(), |r| r.name.clone()),
        rarity_color: rarity.map_or_else(|| "#8b8b8b".to_string(), |r| r.color.clone()),
        collection: collection_id,
        collection_name,
        wear: sku.wear.clone(),
        wear_name: sku.wear_name.clone(),
        edition: sku.edition.clone(),
        kind: sku.kind.clone(),
        stackable: sku.stackable,
        image: sku.image.clone(),
        liquidity_tier: sku.liquidity_tier.clone(),
        tags: sku.tags.clone(),
        provenance_class: sku.provenance_class.clone(),
        provenance_eligible: sku.provenance_eligible,
        reference_price_cents: quote.reference_price_cents,
        fvm_cents: quote.fvm_cents,
        sale_cents: vault_quote.sale_cents,
        buyback_cents: vault_quote.buyback_cents,
        buyback_available: vault_quote.buyback_cents.is_some(),
        stock_units: vault_quote.stock_units,
        soft_cap_units: vault_quote.soft_cap_units,
        hard_cap_units: vault_quote.hard_cap_units,
        target_units_micro: vault_quote.target_units_micro,
        stock_health_bps: vault_quote.stock_health_bps,
        days_of_supply: vault_quote.days_of_supply,
        intake_state: vault_quote.intake_state.as_str().to_string(),
        category_state: vault_quote.category_state.as_str().to_string(),
        demand_score_bps: vault_quote.demand_score_bps,
        demand_label: World::demand_label(vault_quote.demand_score_bps).to_string(),
        promo_purchase: vault_quote.promo.is_some(),
        promo: vault_quote.promo.clone(),
        discount_vs_reference_bps,
        preview_float_micro: preview_instance.map(|instance| instance.float_micro),
        preview_wear: preview_instance
            .and_then(|instance| instance.wear.clone())
            .or_else(|| sku.wear.clone()),
        preview_edition: preview_instance
            .and_then(|instance| instance.edition.clone())
            .or_else(|| sku.edition.clone()),
        preview_stickers: preview_instance
            .map(|instance| sticker_previews_for_instance(world, &instance.stickers))
            .unwrap_or_default(),
        delivery_lock_ms: world.purchase_lock_ms(),
    })
}

/// `GET /api/vault/items` — public storefront list with filters, sorting and
/// pagination. An optional session cookie selects viewer difficulty prices.
///
/// # Errors
///
/// Returns `400 invalid_sort`/`invalid_request` for malformed query params.
#[allow(clippy::too_many_lines)]
pub async fn list_items(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(query): Query<BTreeMap<String, String>>,
) -> Result<Json<VaultItemsResponse>, ApiError> {
    let filters = parse_filters(&query)?;
    if let Some(categories) = &filters.categories {
        for category in categories {
            if !state
                .catalog
                .categories
                .iter()
                .any(|entry| &entry.id == category)
            {
                return Err(ApiError::bad_request(
                    "invalid_request",
                    format!("unknown category `{category}`"),
                ));
            }
        }
    }
    let world = state.world.lock().await;
    let viewer = optional_viewer(&state, &headers, &world);
    let mut previews: BTreeMap<&str, &ItemInstance> = BTreeMap::new();
    for instance in world.inventory.instances.values() {
        if instance.owner_id != engine::vault::HOUSE_RETAIL_ACTOR
            || instance.is_locked(world.world_time_ms)
            || instance.is_escrowed()
        {
            continue;
        }
        previews
            .entry(instance.sku.as_str())
            .and_modify(|current| {
                if instance.id < current.id {
                    *current = instance;
                }
            })
            .or_insert(instance);
    }
    let mut items = Vec::new();
    for sku in &state.catalog.skus {
        if let Some(category) = &filters.category
            && &sku.category != category
        {
            continue;
        }
        if let Some(categories) = &filters.categories
            && !categories.iter().any(|category| category == &sku.category)
        {
            continue;
        }
        if let Some(rarity) = &filters.rarity
            && &sku.rarity != rarity
        {
            continue;
        }
        if let Some(wear) = &filters.wear
            && sku.wear.as_deref() != Some(wear.as_str())
        {
            continue;
        }
        if let Some(edition) = &filters.edition
            && sku.edition.as_deref() != Some(edition.as_str())
        {
            continue;
        }
        let base = state.catalog.base_item(&sku.base_id);
        if let Some(collection) = &filters.collection
            && base.and_then(|b| b.collection.as_deref()) != Some(collection.as_str())
        {
            continue;
        }
        if let Some(search) = &filters.search {
            let name = sku.display_name.to_lowercase();
            let base_name = base
                .map_or_else(|| sku.base_id.clone(), |b| b.name.clone())
                .to_lowercase();
            if !name.contains(search)
                && !base_name.contains(search)
                && !sku.id.to_lowercase().contains(search)
            {
                continue;
            }
        }
        let summary = summary_for(
            &state,
            &world,
            sku,
            viewer.as_deref(),
            previews.get(sku.id.as_str()).copied(),
        )?;
        if filters.in_stock && summary.stock_units == 0 {
            continue;
        }
        if filters.only_sale && summary.promo.is_none() {
            continue;
        }
        if filters.below_steam && summary.discount_vs_reference_bps <= 0 {
            continue;
        }
        if let Some(min_price) = filters.min_price
            && summary.sale_cents < min_price
        {
            continue;
        }
        if let Some(max_price) = filters.max_price
            && summary.sale_cents > max_price
        {
            continue;
        }
        if let Some(min_discount) = filters.min_discount_bps
            && summary.discount_vs_reference_bps < min_discount
        {
            continue;
        }
        if let Some(intake_state) = &filters.intake_state
            && &summary.intake_state != intake_state
        {
            continue;
        }
        items.push(summary);
    }
    match filters.sort.as_str() {
        "price_asc" => items.sort_by(|a, b| {
            a.sale_cents
                .cmp(&b.sale_cents)
                .then_with(|| a.sku.cmp(&b.sku))
        }),
        "price_desc" => items.sort_by(|a, b| {
            b.sale_cents
                .cmp(&a.sale_cents)
                .then_with(|| a.sku.cmp(&b.sku))
        }),
        "discount" => items.sort_by(|a, b| {
            b.discount_vs_reference_bps
                .cmp(&a.discount_vs_reference_bps)
                .then_with(|| a.sku.cmp(&b.sku))
        }),
        "demand" => items.sort_by(|a, b| {
            b.demand_score_bps
                .cmp(&a.demand_score_bps)
                .then_with(|| a.sku.cmp(&b.sku))
        }),
        "stock" => items.sort_by(|a, b| {
            b.stock_units
                .cmp(&a.stock_units)
                .then_with(|| a.sku.cmp(&b.sku))
        }),
        "buyback" => items.sort_by(|a, b| {
            b.buyback_cents
                .cmp(&a.buyback_cents)
                .then_with(|| a.sku.cmp(&b.sku))
        }),
        "promo" => items.sort_by(|a, b| {
            b.promo
                .is_some()
                .cmp(&a.promo.is_some())
                .then_with(|| {
                    b.discount_vs_reference_bps
                        .cmp(&a.discount_vs_reference_bps)
                })
                .then_with(|| a.sku.cmp(&b.sku))
        }),
        "below_steam" => items.sort_by(|a, b| {
            b.discount_vs_reference_bps
                .cmp(&a.discount_vs_reference_bps)
                .then_with(|| a.sku.cmp(&b.sku))
        }),
        "price_to_steam_asc" => items.sort_by(|a, b| {
            let lhs = i128::from(a.sale_cents) * i128::from(b.reference_price_cents.max(1));
            let rhs = i128::from(b.sale_cents) * i128::from(a.reference_price_cents.max(1));
            lhs.cmp(&rhs).then_with(|| a.sku.cmp(&b.sku))
        }),
        _ => items.sort_by(|a, b| a.name.cmp(&b.name).then_with(|| a.sku.cmp(&b.sku))),
    }
    let total = items.len();
    let total_pages = total.div_ceil(filters.per_page).max(1);
    let start = (filters.page - 1).saturating_mul(filters.per_page);
    let page_items = items
        .into_iter()
        .skip(start)
        .take(filters.per_page)
        .collect::<Vec<_>>();
    Ok(Json(VaultItemsResponse {
        items: page_items,
        total,
        page: filters.page,
        per_page: filters.per_page,
        total_pages,
        revision: world.revision,
        world_time_ms: world.world_time_ms,
    }))
}

/// `GET /api/vault/items/{sku}` — public detail with variants, available
/// unique instances, full quote, viewer quota, price history and recent prints.
///
/// # Errors
///
/// Returns `404 sku_not_found` for unknown SKUs.
pub async fn item_detail(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(sku_id): Path<String>,
) -> Result<Json<VaultItemDetail>, ApiError> {
    let Some(sku) = state.catalog.sku(&sku_id) else {
        return Err(sku_not_found(&sku_id));
    };
    let world = state.world.lock().await;
    let viewer = optional_viewer(&state, &headers, &world);
    let preview_instance = world
        .inventory
        .instances
        .values()
        .filter(|instance| {
            instance.sku == sku.id
                && instance.owner_id == engine::vault::HOUSE_RETAIL_ACTOR
                && !instance.is_locked(world.world_time_ms)
                && !instance.is_escrowed()
        })
        .min_by(|a, b| a.id.cmp(&b.id));
    let item = summary_for(&state, &world, sku, viewer.as_deref(), preview_instance)?;
    let quote = sku_quote(&world, &sku.id, viewer.as_deref()).map_err(ApiError::from)?;
    let description = state
        .catalog
        .base_item(&sku.base_id)
        .and_then(|base| base.description.clone());
    let mut variants = Vec::new();
    for variant in state
        .catalog
        .skus
        .iter()
        .filter(|v| v.base_id == sku.base_id)
    {
        let vq = sku_quote(&world, &variant.id, viewer.as_deref()).map_err(ApiError::from)?;
        variants.push(VaultVariantSummary {
            sku: variant.id.clone(),
            name: variant.display_name.clone(),
            wear: variant.wear.clone(),
            edition: variant.edition.clone(),
            image: variant.image.clone(),
            sale_cents: vq.sale_cents,
            buyback_cents: vq.buyback_cents,
            stock_units: vq.stock_units,
            intake_state: vq.intake_state.as_str().to_string(),
        });
    }
    variants.sort_by(|a, b| a.sku.cmp(&b.sku));
    let mut instances = Vec::new();
    for instance in world.inventory.instances.values() {
        if instance.sku != sku.id || instance.owner_id != engine::vault::HOUSE_RETAIL_ACTOR {
            continue;
        }
        if instance.is_locked(world.world_time_ms) || instance.is_escrowed() {
            continue;
        }
        let iq = engine::vault::instance_quote(&world, instance, viewer.as_deref())
            .map_err(ApiError::from)?;
        instances.push(VaultInstanceSummary {
            id: instance.id.clone(),
            float_micro: instance.float_micro,
            wear: instance.wear.clone(),
            edition: instance.edition.clone(),
            pattern_seed: instance.pattern_seed,
            pattern_label: instance.pattern_label.clone(),
            pattern_tier: instance.pattern_tier.clone(),
            stickers: instance.stickers.clone(),
            provenance: instance.provenance.clone(),
            sale_cents: iq.sale_cents,
            buyback_cents: iq.buyback_cents,
            promo_id: iq.promo_id,
        });
    }
    instances.sort_by(|a, b| a.id.cmp(&b.id));
    let viewer_quota = viewer.as_ref().map(|id| world.vault_quota_limits(id));
    let history = world
        .vault
        .skus
        .get(&sku.id)
        .map(|state| state.price_history.clone())
        .unwrap_or_default();
    let recent_trades = world
        .tape_query(&TapeFilter {
            sku: Some(sku.id.clone()),
            limit: 10,
            ..TapeFilter::default()
        })
        .items;
    Ok(Json(VaultItemDetail {
        item,
        description,
        variants,
        instances,
        quote,
        quota: viewer_quota,
        history,
        recent_trades,
        revision: world.revision,
        world_time_ms: world.world_time_ms,
    }))
}

/// `GET /api/vault/intake` — public category/SKU intake summaries plus the
/// viewer's rolling quota reset time when authenticated.
pub async fn intake(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Json<VaultIntakeResponse> {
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
    let mut items = Vec::new();
    for sku in &state.catalog.skus {
        let stock = world.vault_stock_units(&sku.id);
        let mut sku_state = world.vault.skus.get(&sku.id).cloned().unwrap_or_default();
        let days = world.vault_days_of_supply(&sku.id, &mut sku_state);
        let category_state = status_map
            .get(&sku.category)
            .map_or(engine::vault::IntakeState::Open, |status| status.state);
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
    items.sort_by(|a, b| a.sku.cmp(&b.sku));
    let user_quota = viewer
        .as_ref()
        .map(|profile| world.vault_quota_limits(profile));
    let quota_reset_at_ms = user_quota.as_ref().and_then(|quota| quota.reset_at_ms);
    let window_ms = i64::try_from(world.rules.vault.intake.quota.window_ms)
        .unwrap_or(86_400_000)
        .max(1);
    let total = items.len();
    Json(VaultIntakeResponse {
        categories,
        items,
        total,
        user_quota,
        quota_reset_at_ms,
        window_ms,
        revision: world.revision,
        world_time_ms: world.world_time_ms,
    })
}
