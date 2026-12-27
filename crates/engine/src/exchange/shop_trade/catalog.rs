//! Tradable Vault retail catalog query for the Vault Shop mode: filters,
//! search, sorting, pagination, facets and effective promo/stock availability.

use std::collections::BTreeMap;

use crate::error::WorldError;
use crate::vault::PromoView;
use crate::vault::pricing::{VaultListKey, sku_normal_sale_from_reference, vault_list_key};
use crate::vault::unique::{sku_bulk_purchasable, sku_is_floatless_unique};

use super::types::{
    ShopCatalogFacets, ShopCatalogItem, ShopCatalogPage, ShopCatalogQuery, ShopCatalogSort,
    ShopFacetCount,
};

const CATEGORY_ORDER: [&str; 10] = [
    "knives",
    "gloves",
    "pistols",
    "rifles",
    "smgs",
    "stickers",
    "cases_capsules",
    "heavy",
    "keys",
    "collectibles",
];
const WEAR_ORDER: [&str; 5] = ["fn", "mw", "ft", "ww", "bs"];
const EDITION_ORDER: [&str; 3] = ["normal", "stattrak", "souvenir"];
const RARITY_ORDER: [&str; 13] = [
    "rarity_common",
    "rarity_common_weapon",
    "rarity_uncommon_weapon",
    "rarity_rare",
    "rarity_rare_weapon",
    "rarity_mythical",
    "rarity_mythical_weapon",
    "rarity_legendary",
    "rarity_legendary_weapon",
    "rarity_ancient",
    "rarity_ancient_weapon",
    "rarity_contraband",
    "rarity_contraband_weapon",
];

fn wear_name(wear: &str) -> String {
    match wear {
        "fn" => "Factory New".to_string(),
        "mw" => "Minimal Wear".to_string(),
        "ft" => "Field-Tested".to_string(),
        "ww" => "Well-Worn".to_string(),
        "bs" => "Battle-Scarred".to_string(),
        other => other.to_string(),
    }
}

fn edition_name(edition: &str) -> String {
    match edition {
        "normal" => "Normal".to_string(),
        "stattrak" => "StatTrak™".to_string(),
        "souvenir" => "Souvenir".to_string(),
        other => other.to_string(),
    }
}

fn sorted_facets(map: BTreeMap<String, (String, usize)>, order: &[&str]) -> Vec<ShopFacetCount> {
    let mut entries: Vec<ShopFacetCount> = map
        .into_iter()
        .map(|(id, (name, count))| ShopFacetCount { id, name, count })
        .collect();
    entries.sort_by(|a, b| {
        let oa = order
            .iter()
            .position(|id| *id == a.id)
            .unwrap_or(usize::MAX);
        let ob = order
            .iter()
            .position(|id| *id == b.id)
            .unwrap_or(usize::MAX);
        oa.cmp(&ob)
            .then_with(|| a.name.cmp(&b.name))
            .then_with(|| a.id.cmp(&b.id))
    });
    entries
}

fn build_facets(world: &crate::world::World, skus: &[String]) -> ShopCatalogFacets {
    let mut categories: BTreeMap<String, (String, usize)> = BTreeMap::new();
    let mut rarities: BTreeMap<String, (String, usize)> = BTreeMap::new();
    let mut collections: BTreeMap<String, (String, usize)> = BTreeMap::new();
    let mut wears: BTreeMap<String, (String, usize)> = BTreeMap::new();
    let mut editions: BTreeMap<String, (String, usize)> = BTreeMap::new();
    for sku in skus {
        let Some(meta) = world.catalog.sku(sku) else {
            continue;
        };
        let category_name = world
            .catalog
            .category_names
            .get(&meta.category)
            .cloned()
            .unwrap_or_else(|| meta.category.clone());
        categories
            .entry(meta.category.clone())
            .or_insert_with(|| (category_name, 0))
            .1 += 1;
        let rarity_name = world
            .catalog
            .rarity_names
            .get(&meta.rarity)
            .cloned()
            .unwrap_or_else(|| meta.rarity.clone());
        rarities
            .entry(meta.rarity.clone())
            .or_insert_with(|| (rarity_name, 0))
            .1 += 1;
        let collection = meta.collection.clone().or_else(|| {
            world
                .catalog
                .base(&meta.base_id)
                .and_then(|base| base.collection.clone())
        });
        if let Some(collection) = collection {
            let name = world
                .catalog
                .collection_names
                .get(&collection)
                .cloned()
                .unwrap_or_else(|| collection.clone());
            collections.entry(collection).or_insert_with(|| (name, 0)).1 += 1;
        }
        if let Some(wear) = &meta.wear {
            wears
                .entry(wear.clone())
                .or_insert_with(|| (wear_name(wear), 0))
                .1 += 1;
        }
        if let Some(edition) = &meta.edition {
            editions
                .entry(edition.clone())
                .or_insert_with(|| (edition_name(edition), 0))
                .1 += 1;
        }
    }
    ShopCatalogFacets {
        categories: sorted_facets(categories, &CATEGORY_ORDER),
        rarities: sorted_facets(rarities, &RARITY_ORDER),
        collections: sorted_facets(collections, &[]),
        wears: sorted_facets(wears, &WEAR_ORDER),
        editions: sorted_facets(editions, &EDITION_ORDER),
    }
}

fn display_name(world: &crate::world::World, meta: &crate::catalog_index::SkuMeta) -> String {
    if !meta.display_name.is_empty() {
        return meta.display_name.clone();
    }
    world
        .catalog
        .base(&meta.base_id)
        .map_or_else(|| meta.base_id.clone(), |base| base.name.clone())
}

fn matches_metadata(
    world: &crate::world::World,
    sku: &str,
    meta: &crate::catalog_index::SkuMeta,
    query: &ShopCatalogQuery,
) -> bool {
    if !query.categories.is_empty()
        && !query
            .categories
            .iter()
            .any(|category| category.eq_ignore_ascii_case(&meta.category))
    {
        return false;
    }
    if let Some(rarity) = &query.rarity
        && !rarity.eq_ignore_ascii_case(&meta.rarity)
    {
        return false;
    }
    if let Some(wear) = &query.wear
        && !meta
            .wear
            .as_deref()
            .is_some_and(|value| wear.eq_ignore_ascii_case(value))
    {
        return false;
    }
    if let Some(edition) = &query.edition
        && !meta
            .edition
            .as_deref()
            .is_some_and(|value| edition.eq_ignore_ascii_case(value))
    {
        return false;
    }
    let base = world.catalog.base(&meta.base_id);
    let collection = meta
        .collection
        .as_deref()
        .or_else(|| base.and_then(|base| base.collection.as_deref()));
    if let Some(wanted) = &query.collection
        && !collection.is_some_and(|value| wanted.eq_ignore_ascii_case(value))
    {
        return false;
    }
    if let Some(search) = &query.search {
        let needle = search.trim().to_lowercase();
        if !needle.is_empty() {
            let name = display_name(world, meta).to_lowercase();
            let base_name = base
                .map_or_else(|| meta.base_id.clone(), |base| base.name.clone())
                .to_lowercase();
            let collection_name = collection
                .and_then(|id| world.catalog.collection_names.get(id))
                .map_or_else(String::new, |name| name.to_lowercase());
            let haystack = format!("{name} {base_name} {sku} {collection_name}");
            if !haystack.contains(&needle) {
                return false;
            }
        }
    }
    true
}

fn catalog_item_from_key(
    world: &crate::world::World,
    sku: &str,
    viewer: Option<&str>,
    key: VaultListKey,
) -> Result<ShopCatalogItem, WorldError> {
    let meta = world
        .catalog
        .sku(sku)
        .ok_or_else(|| WorldError::InvalidSku(sku.to_string()))?;
    let base = world.catalog.base(&meta.base_id);
    let name = display_name(world, meta);
    let base_name = base.map_or_else(|| meta.base_id.clone(), |base| base.name.clone());
    let collection = meta
        .collection
        .clone()
        .or_else(|| base.and_then(|base| base.collection.clone()));
    let collection_name = collection
        .as_deref()
        .and_then(|id| world.catalog.collection_names.get(id))
        .cloned();
    let category_name = world
        .catalog
        .category_names
        .get(&meta.category)
        .cloned()
        .unwrap_or_else(|| meta.category.clone());
    let rarity_name = world
        .catalog
        .rarity_names
        .get(&meta.rarity)
        .cloned()
        .unwrap_or_else(|| meta.rarity.clone());
    let rarity_color = world
        .catalog
        .rarity_colors
        .get(&meta.rarity)
        .cloned()
        .unwrap_or_else(|| "#8b8b8b".to_string());
    let reference = key.reference_price_cents.max(1);
    let normal_sale = sku_normal_sale_from_reference(world, sku, viewer, reference)?;
    let sale = key.sale_cents.max(1);
    let discount_vs_reference_bps =
        crate::valuation::mul_div_sat(reference.saturating_sub(sale).max(0), 10_000, reference);
    let promo = world.vault_active_promo(sku);
    let purchasable = world.vault_purchasable_stock_units(sku);
    let promo_view = promo
        .as_ref()
        .map(|promo| PromoView::from_promo(promo, world.world_time_ms, purchasable));
    let promo_available_units = promo_view
        .as_ref()
        .and_then(|promo| promo.promo_available_units);
    let effective_available_units = promo_available_units.unwrap_or(purchasable);
    let fvm_cents = world
        .quote(sku, viewer)
        .map_or_else(|_| world.sku_fvm_cents(sku), |quote| quote.fvm_cents);
    let floatless = sku_is_floatless_unique(meta);
    let bulk_purchasable = sku_bulk_purchasable(meta);
    Ok(ShopCatalogItem {
        sku: sku.to_string(),
        base_id: meta.base_id.clone(),
        name,
        base_name,
        image: meta.image.clone(),
        category: meta.category.clone(),
        category_name,
        rarity: meta.rarity.clone(),
        rarity_name,
        rarity_color,
        collection,
        collection_name,
        wear: meta.wear.clone(),
        wear_name: meta.wear.as_deref().map(wear_name),
        edition: meta.edition.clone(),
        edition_name: meta.edition.as_deref().map(edition_name),
        stackable: meta.stackable,
        floatless,
        bulk_purchasable,
        kind: meta.kind.clone(),
        reference_price_cents: reference,
        fvm_cents,
        normal_sale_cents: normal_sale,
        sale_cents: sale,
        discount_vs_reference_bps,
        promo_savings_cents: normal_sale.saturating_sub(sale).max(0),
        promo_id: promo_view.as_ref().map(|promo| promo.id.clone()),
        promo_discount_bps: promo_view.as_ref().map(|promo| promo.discount_bps),
        promo_end_at_ms: promo_view.as_ref().map(|promo| promo.end_at_ms),
        promo_ends_in_ms: promo_view
            .as_ref()
            .map(|promo| promo.end_at_ms.saturating_sub(world.world_time_ms).max(0)),
        promo_remaining_qty: promo_view.as_ref().map(|promo| promo.remaining_qty),
        promo_qty_limit: promo_view.as_ref().map(|promo| promo.qty_limit),
        promo_available_units,
        promo: promo_view,
        stock_units: key.stock_units,
        purchasable_stock_units: purchasable,
        effective_available_units,
        in_stock: effective_available_units > 0,
        delivery_lock_ms: world.purchase_lock_ms(),
        tradable: true,
    })
}

/// Returns one shop catalog card for a tradable Vault retail SKU.
///
/// # Errors
///
/// Returns [`WorldError::InvalidSku`] for unknown/non-tradable SKUs.
pub fn shop_catalog_item(
    world: &crate::world::World,
    sku: &str,
    viewer: Option<&str>,
) -> Result<ShopCatalogItem, WorldError> {
    if !world.is_sku_tradable(sku) || !world.is_sku_retail_sellable(sku) {
        return Err(WorldError::InvalidSku(sku.to_string()));
    }
    let key = vault_list_key(world, sku, viewer)?;
    catalog_item_from_key(world, sku, viewer, key)
}

/// Queries the tradable Vault retail shop catalog with filters, search,
/// deterministic sorting, facets and pagination.
///
/// # Errors
///
/// Returns pricing/quoting errors for catalog SKUs.
#[allow(clippy::too_many_lines)]
pub fn query_shop_catalog(
    world: &crate::world::World,
    viewer: Option<&str>,
    query: &ShopCatalogQuery,
) -> Result<ShopCatalogPage, WorldError> {
    let all_tradable: Vec<String> = world
        .catalog
        .skus
        .keys()
        .filter(|sku| world.is_sku_tradable(sku) && world.is_sku_retail_sellable(sku))
        .cloned()
        .collect();
    let facets = build_facets(world, &all_tradable);
    let active_promos: BTreeMap<String, crate::vault::Promo> = if query.only_promo {
        world
            .vault_active_promos()
            .into_iter()
            .map(|promo| (promo.sku.clone(), promo))
            .collect()
    } else {
        BTreeMap::new()
    };
    let mut candidates: Vec<String> = Vec::new();
    for sku in all_tradable {
        let Some(meta) = world.catalog.sku(&sku) else {
            continue;
        };
        if !matches_metadata(world, &sku, meta, query) {
            continue;
        }
        if query.only_promo && !active_promos.contains_key(&sku) {
            continue;
        }
        if query.in_stock {
            let effective = world
                .vault_effective_promo_available_units(&sku)
                .unwrap_or_else(|| world.vault_purchasable_stock_units(&sku));
            if effective == 0 {
                continue;
            }
        }
        candidates.push(sku);
    }
    let per_page = query.per_page.clamp(1, 60);
    let start = query
        .offset
        .unwrap_or_else(|| query.page.max(1).saturating_sub(1).saturating_mul(per_page));
    let page = start / per_page + 1;
    let needs_price = query.min_price_cents.is_some()
        || query.max_price_cents.is_some()
        || query.min_discount_bps.is_some()
        || matches!(
            query.sort,
            ShopCatalogSort::PriceAsc | ShopCatalogSort::PriceDesc | ShopCatalogSort::DiscountDesc
        );
    let (items, total) = if needs_price {
        let mut rows: Vec<(String, VaultListKey, i64)> = Vec::with_capacity(candidates.len());
        for sku in candidates {
            let key = vault_list_key(world, &sku, viewer)?;
            let reference = key.reference_price_cents.max(1);
            let discount = crate::valuation::mul_div_sat(
                reference.saturating_sub(key.sale_cents).max(0),
                10_000,
                reference,
            );
            if let Some(min_price) = query.min_price_cents
                && key.sale_cents < min_price
            {
                continue;
            }
            if let Some(max_price) = query.max_price_cents
                && key.sale_cents > max_price
            {
                continue;
            }
            if let Some(min_discount) = query.min_discount_bps
                && discount < min_discount
            {
                continue;
            }
            rows.push((sku, key, discount));
        }
        rows.sort_by(|a, b| {
            let ordering = match query.sort {
                ShopCatalogSort::PriceAsc => a.1.sale_cents.cmp(&b.1.sale_cents),
                ShopCatalogSort::PriceDesc => b.1.sale_cents.cmp(&a.1.sale_cents),
                ShopCatalogSort::DiscountDesc => b.2.cmp(&a.2),
                ShopCatalogSort::NameAsc => {
                    let a_name = world
                        .catalog
                        .sku(&a.0)
                        .map_or_else(|| a.0.clone(), |meta| display_name(world, meta));
                    let b_name = world
                        .catalog
                        .sku(&b.0)
                        .map_or_else(|| b.0.clone(), |meta| display_name(world, meta));
                    a_name.cmp(&b_name)
                }
                ShopCatalogSort::NameDesc => {
                    let a_name = world
                        .catalog
                        .sku(&a.0)
                        .map_or_else(|| a.0.clone(), |meta| display_name(world, meta));
                    let b_name = world
                        .catalog
                        .sku(&b.0)
                        .map_or_else(|| b.0.clone(), |meta| display_name(world, meta));
                    b_name.cmp(&a_name)
                }
            };
            ordering.then_with(|| a.0.cmp(&b.0))
        });
        let total = rows.len();
        let mut items = Vec::with_capacity(total.saturating_sub(start).min(per_page));
        for (sku, key, _) in rows.into_iter().skip(start).take(per_page) {
            items.push(catalog_item_from_key(world, &sku, viewer, key)?);
        }
        (items, total)
    } else {
        let mut named: Vec<(String, String)> = candidates
            .into_iter()
            .map(|sku| {
                let name = world
                    .catalog
                    .sku(&sku)
                    .map_or_else(|| sku.clone(), |meta| display_name(world, meta));
                (sku, name)
            })
            .collect();
        named.sort_by(|a, b| {
            let ordering = match query.sort {
                ShopCatalogSort::NameDesc => b.1.cmp(&a.1),
                _ => a.1.cmp(&b.1),
            };
            ordering.then_with(|| a.0.cmp(&b.0))
        });
        let total = named.len();
        let mut items = Vec::with_capacity(total.saturating_sub(start).min(per_page));
        for (sku, _) in named.into_iter().skip(start).take(per_page) {
            items.push(shop_catalog_item(world, &sku, viewer)?);
        }
        (items, total)
    };
    Ok(ShopCatalogPage {
        items,
        total,
        page,
        per_page,
        total_pages: total.div_ceil(per_page).max(1),
        facets,
    })
}
