use std::collections::BTreeMap;

use domain::catalog::Sku;
use domain::enums::TradePlatform;
use engine::inventory::ItemInstance;
use engine::items::stickers::sticker_previews_for_legal_instance;
use engine::valuation::{TopOfBookSnapshot, mul_div_sat};
use engine::vault::{VaultListKey, sku_bulk_purchasable, sku_is_floatless_unique, sku_quote};
use engine::world::World;

use crate::catalog_index::CatalogIndex;
use crate::dto::vault::VaultItemSummary;
use crate::error::ApiError;
use crate::float_view::FloatViewFields;
use crate::http_cache::EtagBuilder;
use crate::state::AppState;

use super::filters::ListFilters;

pub(super) fn list_etag(
    state: &AppState,
    world: &World,
    viewer: Option<&str>,
    filters: &ListFilters,
) -> String {
    let categories = filters.categories.as_ref().map(|list| {
        let mut sorted = list.clone();
        sorted.sort();
        sorted.join(",")
    });
    EtagBuilder::new("vault.items")
        .field("catalog_version", state.catalog.catalog_version.as_str())
        .field("content_version", state.content.content_version.as_str())
        .field("world_revision", world.revision.to_string())
        .field("world_time_ms", world.world_time_ms.to_string())
        .opt_field("viewer", viewer)
        .opt_field("category", filters.category.clone())
        .opt_field("categories", categories)
        .opt_field("rarity", filters.rarity.clone())
        .opt_field("collection", filters.collection.clone())
        .opt_field("wear", filters.wear.clone())
        .opt_field("edition", filters.edition.clone())
        .opt_field("search", filters.search.clone())
        .opt_field("min_price", filters.min_price.map(|v| v.to_string()))
        .opt_field("max_price", filters.max_price.map(|v| v.to_string()))
        .opt_field(
            "min_discount_bps",
            filters.min_discount_bps.map(|v| v.to_string()),
        )
        .bool_field("only_sale", filters.only_sale)
        .bool_field("below_steam", filters.below_steam)
        .bool_field("in_stock", filters.in_stock)
        .opt_field("intake_state", filters.intake_state.clone())
        .field("sort", filters.sort.as_str())
        .field("page", filters.page.to_string())
        .field("per_page", filters.per_page.to_string())
        .field("offset", filters.offset.to_string())
        .opt_field("cursor", filters.cursor.clone())
        .finish()
}

pub(super) struct VaultListRow<'a> {
    pub(super) sku: &'a Sku,
    pub(super) key: VaultListKey,
    pub(super) discount_bps: i64,
}

pub(super) fn preview_instances_by_sku(world: &World) -> BTreeMap<&str, &ItemInstance> {
    let mut previews: BTreeMap<&str, &ItemInstance> = BTreeMap::new();
    for instance in world.inventory.instances.values() {
        if instance.owner_id != engine::vault::HOUSE_RETAIL_ACTOR
            || instance.is_locked_for(world.world_time_ms, TradePlatform::NonMarket)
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
    previews
}

pub(super) fn summary_for(
    index: &CatalogIndex,
    world: &World,
    sku: &Sku,
    viewer: Option<&str>,
    books: &TopOfBookSnapshot,
    preview_instance: Option<&ItemInstance>,
) -> Result<VaultItemSummary, ApiError> {
    let quote = world
        .quote_with_book(&sku.id, viewer, books)
        .map_err(ApiError::from)?;
    let vault_quote = sku_quote(world, &sku.id, viewer).map_err(ApiError::from)?;
    let offer_book = world
        .vault_offer_book(&sku.id, viewer)
        .map_err(ApiError::from)?;
    let base = index.base(sku.base_id.as_str());
    let category_name = index
        .category(sku.category.as_str())
        .map_or_else(|| sku.category.clone(), |category| category.name.clone());
    let rarity = index.rarity(sku.rarity.as_str());
    let collection_id = base.and_then(|base| base.collection.clone());
    let collection_name = collection_id
        .as_deref()
        .and_then(|id| index.collection_name(id))
        .map(str::to_string);
    let reference = quote.reference_price_cents.max(1);
    let discount_vs_reference_bps = mul_div_sat(
        reference.saturating_sub(vault_quote.sale_cents),
        10_000,
        reference,
    );
    let meta = world.catalog.sku(&sku.id);
    let floatless = meta.is_some_and(sku_is_floatless_unique);
    let bulk_purchasable = meta.is_some_and(sku_bulk_purchasable);
    let raw_preview_float = preview_instance.map(|instance| instance.float_micro);
    let preview_float = FloatViewFields::for_sku(
        raw_preview_float,
        meta,
        sku.min_float_micro,
        sku.max_float_micro,
    );
    let preview_float_micro = preview_float.display_float_micro(raw_preview_float);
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
        floatless,
        bulk_purchasable,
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
        promo_available_units: vault_quote.promo_available_units,
        promo: vault_quote.promo.clone(),
        discount_vs_reference_bps,
        preview_float_micro,
        preview_float_percentile_bps: preview_float.percentile_bps,
        preview_float_tier: preview_float.tier,
        preview_float_badges: preview_float.badges,
        preview_wear: preview_instance
            .and_then(|instance| instance.wear.clone())
            .or_else(|| sku.wear.clone()),
        preview_edition: preview_instance
            .and_then(|instance| instance.edition.clone())
            .or_else(|| sku.edition.clone()),
        preview_stickers: preview_instance
            .map(|instance| sticker_previews_for_legal_instance(world, instance))
            .unwrap_or_default(),
        delivery_lock_ms: world.purchase_lock_ms(),
        tradable: world.is_sku_tradable(&sku.id),
        offer_count: offer_book.offer_count,
        ask_min_cents: offer_book.ask_min_cents,
        ask_max_cents: offer_book.ask_max_cents,
        offer_depth_units: offer_book.offer_depth_units,
    })
}
