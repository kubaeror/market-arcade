//! Full-catalog builder: emits every source row, resolving duplicates by id.

use std::collections::{BTreeMap, BTreeSet};

use anyhow::{Context, Result, bail};

use crate::fetch::SOURCE_FILES;
use crate::model::{CATALOG_VERSION, Catalog, Category, Collection, SCHEMA_VERSION, SourceInfo};
use crate::selection::{CATEGORIES, EQUIPMENT_CATEGORY, container_kind};
use crate::source::{SourceBundle, SourceCrate, SourceVariant};

use super::items::build_skin_full;
use super::stackables::{
    build_agent, build_charm, build_collectible, build_container_base, build_graffiti, build_key,
    build_music_kit, build_patch, build_pin, build_sticker_full,
};
use super::{
    ATTRIBUTION, BuildState, BuiltCatalog, apply_collection_release_dates, build_rarity_defs,
    collections_by_crate, is_excluded_base_item, sort_base_items, sort_skus, validate_generated_at,
};

fn full_categories() -> Vec<Category> {
    CATEGORIES
        .iter()
        .chain(std::iter::once(&EQUIPMENT_CATEGORY))
        .map(|spec| Category {
            id: spec.id.to_owned(),
            name: spec.name.to_owned(),
            slug: spec.slug.to_owned(),
            order: spec.order,
        })
        .collect()
}

fn add_all_skins(source: &SourceBundle, state: &mut BuildState) -> Result<()> {
    let mut skin_ids: BTreeSet<&str> = BTreeSet::new();
    for skin in &source.skins {
        if !skin_ids.insert(skin.id.as_str()) {
            bail!("duplicate skin id `{}` in source data", skin.id);
        }
    }
    let mut variants_by_skin: BTreeMap<&str, Vec<&SourceVariant>> = BTreeMap::new();
    for variant in &source.variants {
        variants_by_skin
            .entry(variant.skin_id.as_str())
            .or_default()
            .push(variant);
    }
    for skin_id in variants_by_skin.keys() {
        if !skin_ids.contains(*skin_id) {
            bail!("variant references unknown skin id `{skin_id}`");
        }
    }
    for skin in &source.skins {
        let variants = variants_by_skin
            .get(skin.id.as_str())
            .map_or(&[][..], Vec::as_slice);
        let (base, skus, image_url) =
            build_skin_full(skin, variants, &mut state.rarities, &mut state.collections)
                .with_context(|| format!("building skin `{}`", skin.name))?;
        state.image_sources.insert(base.id.clone(), image_url);
        state.base_items.push(base);
        state.skus.extend(skus);
    }
    Ok(())
}

fn add_all_stickers(source: &SourceBundle, state: &mut BuildState) -> Result<()> {
    for sticker in &source.stickers {
        let (base, sku) = build_sticker_full(sticker, &mut state.rarities, &mut state.collections)?;
        state
            .image_sources
            .insert(base.id.clone(), sticker.image.clone());
        state.base_items.push(base);
        state.skus.push(sku);
    }
    Ok(())
}

fn add_all_collectibles(source: &SourceBundle, state: &mut BuildState) -> Result<()> {
    for item in &source.collectibles {
        let (base, sku) = if item.collectible_type.as_deref() == Some("Pin") {
            build_pin(item, &mut state.rarities)?
        } else {
            build_collectible(item, &mut state.rarities)?
        };
        state
            .image_sources
            .insert(base.id.clone(), item.image.clone());
        state.base_items.push(base);
        state.skus.push(sku);
    }
    Ok(())
}

fn add_all_keys(source: &SourceBundle, state: &mut BuildState) {
    for key in &source.keys {
        let (base, sku) = build_key(key, &mut state.rarities);
        state
            .image_sources
            .insert(base.id.clone(), key.image.clone());
        state.base_items.push(base);
        state.skus.push(sku);
    }
}

fn add_all_charms(source: &SourceBundle, state: &mut BuildState) -> Result<()> {
    for item in &source.keychains {
        let (base, sku) = build_charm(item, &mut state.rarities, &mut state.collections)?;
        state
            .image_sources
            .insert(base.id.clone(), item.image.clone());
        state.base_items.push(base);
        state.skus.push(sku);
    }
    Ok(())
}

fn add_all_agents(source: &SourceBundle, state: &mut BuildState) -> Result<()> {
    for item in &source.agents {
        let (base, sku) = build_agent(item, &mut state.rarities, &mut state.collections)?;
        state
            .image_sources
            .insert(base.id.clone(), item.image.clone());
        state.base_items.push(base);
        state.skus.push(sku);
    }
    Ok(())
}

fn add_all_music_kits(source: &SourceBundle, state: &mut BuildState) -> Result<()> {
    for item in &source.music_kits {
        if is_excluded_base_item(&item.id) {
            continue;
        }
        let (base, sku) = build_music_kit(item, &mut state.rarities)?;
        state
            .image_sources
            .insert(base.id.clone(), item.image.clone());
        state.base_items.push(base);
        state.skus.push(sku);
    }
    Ok(())
}

fn add_all_patches(source: &SourceBundle, state: &mut BuildState) -> Result<()> {
    for item in &source.patches {
        let (base, sku) = build_patch(item, &mut state.rarities)?;
        state
            .image_sources
            .insert(base.id.clone(), item.image.clone());
        state.base_items.push(base);
        state.skus.push(sku);
    }
    Ok(())
}

fn add_all_graffiti(source: &SourceBundle, state: &mut BuildState) -> Result<()> {
    for item in &source.graffiti {
        let (base, sku) = build_graffiti(item, &mut state.rarities)?;
        state
            .image_sources
            .insert(base.id.clone(), item.image.clone());
        state.base_items.push(base);
        state.skus.push(sku);
    }
    Ok(())
}

fn add_all_crates<'a>(
    source: &'a SourceBundle,
    state: &mut BuildState,
) -> Result<Vec<&'a SourceCrate>> {
    let collection_for_crate = collections_by_crate(&source.collections);
    for krate in &source.crates {
        if is_excluded_base_item(&krate.id) {
            continue;
        }
        let kind = container_kind(krate.crate_type.as_deref()).with_context(|| {
            format!(
                "crate `{}` has unsupported type `{:?}`",
                krate.name, krate.crate_type
            )
        })?;
        let collection = collection_for_crate
            .get(krate.id.as_str())
            .map(|collection_id| (*collection_id).to_owned());
        let (base, sku) = build_container_base(krate, kind, collection, &mut state.rarities)?;
        state
            .image_sources
            .insert(base.id.clone(), krate.image.clone());
        state.base_items.push(base);
        state.skus.push(sku);
    }
    Ok(source
        .crates
        .iter()
        .filter(|krate| {
            !is_excluded_base_item(&krate.id)
                && (!krate.contains.is_empty() || !krate.contains_rare.is_empty())
        })
        .collect())
}

/// Applies complete source collection membership (both `contains` items and
/// associated `crates`) to collections and base items. Primary
/// `BaseItem.collection` values are preserved for engine/trade-up
/// compatibility; the complete membership lives in sorted deduplicated
/// `Collection.contains_base_ids` and `BaseItem.collections`.
fn apply_collection_membership(source: &SourceBundle, state: &mut BuildState) -> Result<()> {
    let base_ids: BTreeSet<&str> = state
        .base_items
        .iter()
        .map(|base| base.id.as_str())
        .collect();
    let mut by_base: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for collection in &source.collections {
        let mut member_ids: BTreeSet<String> = BTreeSet::new();
        for reference in collection.contains.iter().chain(collection.crates.iter()) {
            if is_excluded_base_item(&reference.id) {
                continue;
            }
            if !base_ids.contains(reference.id.as_str()) {
                bail!(
                    "collection `{}` references unknown base item `{}`",
                    collection.id,
                    reference.id
                );
            }
            member_ids.insert(reference.id.clone());
            by_base
                .entry(reference.id.clone())
                .or_default()
                .insert(collection.id.clone());
        }
        if let Some(entry) = state.collections.get_mut(&collection.id) {
            entry.contains_base_ids = member_ids.into_iter().collect();
        }
    }
    for base in &mut state.base_items {
        if let Some(memberships) = by_base.remove(&base.id) {
            base.collections = memberships.into_iter().collect();
        }
    }
    Ok(())
}

fn load_collections(source: &SourceBundle, state: &mut BuildState) -> Result<()> {
    for collection in &source.collections {
        if state.collections.contains_key(&collection.id) {
            bail!("duplicate collection id `{}` in source data", collection.id);
        }
        state.collections.insert(
            collection.id.clone(),
            Collection {
                id: collection.id.clone(),
                name: collection.name.clone(),
                release_date: collection.release_date.clone(),
                contains_base_ids: Vec::new(),
            },
        );
    }
    Ok(())
}

/// Builds the complete catalog from every source row.
///
/// Unlike [`super::build_catalog`], this mode performs no curated name
/// selection: duplicate display names are preserved, every lookup uses source
/// ids, empty crates remain catalog-only container base items without a
/// `Container` entity, and all source collections/categories are emitted.
///
/// # Errors
///
/// Fails on malformed source rows, unknown container kinds, missing outcome
/// ids, or invalid generated timestamps.
pub fn build_full_catalog(
    source: &SourceBundle,
    generated_at: &str,
    data_base_url: &str,
) -> Result<BuiltCatalog> {
    validate_generated_at(generated_at)?;
    let mut state = BuildState::new();
    load_collections(source, &mut state)?;
    add_all_skins(source, &mut state)?;
    add_all_stickers(source, &mut state)?;
    add_all_collectibles(source, &mut state)?;
    add_all_keys(source, &mut state);
    add_all_charms(source, &mut state)?;
    add_all_agents(source, &mut state)?;
    add_all_music_kits(source, &mut state)?;
    add_all_patches(source, &mut state)?;
    add_all_graffiti(source, &mut state)?;
    let openable_crates = add_all_crates(source, &mut state)?;
    apply_collection_membership(source, &mut state)?;
    apply_collection_release_dates(&mut state.collections, &source.collections);
    sort_base_items(&mut state.base_items);
    sort_skus(&mut state.skus, &state.base_items);
    let containers = super::containers::build_full_containers(
        source,
        &openable_crates,
        &state.base_items,
        &state.skus,
    )?;
    let rarity_defs = build_rarity_defs(state.rarities)?;
    let mut collection_defs: Vec<Collection> = state.collections.into_values().collect();
    collection_defs.sort_by(|a, b| a.id.cmp(&b.id));
    let catalog = Catalog {
        schema_version: SCHEMA_VERSION,
        catalog_version: CATALOG_VERSION.to_owned(),
        generated_at: generated_at.trim().to_owned(),
        game: "Counter-Strike 2".to_owned(),
        currency: "USD".to_owned(),
        price_unit: "usd_cents".to_owned(),
        probability_unit: "bps".to_owned(),
        float_unit: "micro".to_owned(),
        source: SourceInfo {
            name: "ByMykel/CSGO-API".to_owned(),
            repository_url: "https://github.com/ByMykel/CSGO-API".to_owned(),
            license: "MIT".to_owned(),
            data_base_url: data_base_url.to_owned(),
            files: SOURCE_FILES.iter().map(|file| (*file).to_owned()).collect(),
            snapshot_sha256: source.snapshot_sha256.clone(),
            attribution: ATTRIBUTION.to_owned(),
        },
        categories: full_categories(),
        rarities: rarity_defs,
        collections: collection_defs,
        base_items: state.base_items,
        skus: state.skus,
        containers,
    };
    Ok(BuiltCatalog {
        catalog,
        image_sources: state.image_sources,
    })
}
