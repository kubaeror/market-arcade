//! Builds the curated catalog model from parsed source datasets.

mod containers;
mod full;
mod items;
mod stackables;

pub use full::build_full_catalog;

use std::collections::{BTreeMap, BTreeSet};

use anyhow::{Context, Result, bail};

use crate::fetch::SOURCE_FILES;
use crate::model::{
    BaseItem, CATALOG_VERSION, Catalog, Category, Collection, Rarity, SCHEMA_VERSION, Sku,
    SourceInfo, rarity_tier,
};
use crate::selection::{CATEGORIES, EQUIPMENT_CATEGORY, Selection, container_kind};
use crate::source::{SourceBundle, SourceCollection, SourceCrate};

use items::{build_skin, edition_order, select_unique, wear_order};
use stackables::{
    build_agent, build_charm, build_collectible, build_container_base, build_graffiti, build_key,
    build_music_kit, build_patch, build_pin, build_sticker,
};

/// Attribution text embedded in catalog metadata.
pub const ATTRIBUTION: &str = "CS2 item names, rarities, categories and images are the property of Valve Corporation. Catalog data by ByMykel/CSGO-API (MIT license). Private, non-commercial fan project; not affiliated with Valve or CS.MONEY. All prices, odds and balances are simulated.";

/// Base item ids explicitly excluded from the full catalog.
///
/// Unreleased capsule containers:
/// - IEM Cologne 2026: `crate-4040`, `crate-5316`, `crate-5329`,
///   `crate-5317`, `crate-5318`
/// - PGL Singapore 2026: `crate-5416`, `crate-5423`, `crate-5425`,
///   `crate-5417`, `crate-5418`
///
/// Since IEM Cologne 2026 Valve replaced Major sticker capsules with the
/// token-based Major Shop, and PGL Singapore 2026 uses the same shop with
/// fixed prices (Valve news 2026-05-21; HLTV; Dust2; Insider Gaming;
/// Skinscanner, checked 2026-12). The source container definitions have no
/// marketplace name and are not obtainable capsules. Stickers, autographs,
/// graffiti, collectibles, coins, passes and trophies of those events stay in
/// the catalog (collectibles remain non-tradable).
///
/// Non-tradable default/exclusive music kits (no market name and no in-game
/// equip system here):
/// - `music_kit-1` Valve, Counter-Strike 2
/// - `music_kit-2`, `music_kit-70` Valve, CS:GO
/// - `music_kit-40` Halo, The Master Chief Collection
/// - `music_kit-42` Half-Life: Alyx, Anti-Citizen
/// - `music_kit-51` Darren Korb, Hades Music Kit
pub const EXCLUDED_BASE_ITEM_IDS: [&str; 16] = [
    "crate-4040",
    "crate-5316",
    "crate-5329",
    "crate-5317",
    "crate-5318",
    "crate-5416",
    "crate-5423",
    "crate-5425",
    "crate-5417",
    "crate-5418",
    "music_kit-1",
    "music_kit-2",
    "music_kit-70",
    "music_kit-40",
    "music_kit-42",
    "music_kit-51",
];

/// Whether a source base item id is excluded from the full catalog.
#[must_use]
pub fn is_excluded_base_item(id: &str) -> bool {
    EXCLUDED_BASE_ITEM_IDS.contains(&id)
}

/// Built catalog plus source image URLs keyed by base item id.
#[derive(Debug, Clone)]
pub struct BuiltCatalog {
    /// Catalog model ready for image caching and validation.
    pub catalog: Catalog,
    /// Source image URL per base item id.
    pub image_sources: BTreeMap<String, String>,
}

pub(super) struct SelectedCrate<'a> {
    pub(super) krate: &'a SourceCrate,
    pub(super) kind: &'static str,
    pub(super) expected_collection: Option<String>,
}

struct BuildState {
    rarities: BTreeMap<String, (String, String)>,
    collections: BTreeMap<String, Collection>,
    base_items: Vec<BaseItem>,
    skus: Vec<Sku>,
    image_sources: BTreeMap<String, String>,
}

impl BuildState {
    fn new() -> Self {
        Self {
            rarities: BTreeMap::new(),
            collections: BTreeMap::new(),
            base_items: Vec::new(),
            skus: Vec::new(),
            image_sources: BTreeMap::new(),
        }
    }
}

fn collections_by_crate(collections: &[SourceCollection]) -> BTreeMap<&str, &str> {
    let mut map = BTreeMap::new();
    for collection in collections {
        for crate_ref in &collection.crates {
            map.entry(crate_ref.id.as_str())
                .or_insert(collection.id.as_str());
        }
    }
    map
}

fn select_crates<'a>(
    source: &'a SourceBundle,
    selection: &Selection,
    collections: &mut BTreeMap<String, Collection>,
) -> Result<Vec<SelectedCrate<'a>>> {
    let crate_collections = collections_by_crate(&source.collections);
    let groups: [(&str, &[&str]); 4] = [
        ("case", selection.case_names),
        ("sticker_capsule", selection.sticker_capsule_names),
        ("souvenir_package", selection.souvenir_package_names),
        ("pins_capsule", selection.pins_capsule_names),
    ];
    let mut selected = Vec::new();
    for (expected_kind, names) in groups {
        let crates = select_unique(&source.crates, |c| &c.name, names, "crate")?;
        for krate in crates {
            let mapped = container_kind(krate.crate_type.as_deref()).with_context(|| {
                format!(
                    "crate `{}` has unsupported type `{:?}`",
                    krate.name, krate.crate_type
                )
            })?;
            if mapped != expected_kind {
                bail!(
                    "crate `{}` is kind `{mapped}` but was selected as `{expected_kind}`",
                    krate.name
                );
            }
            let collection = crate_collections
                .get(krate.id.as_str())
                .and_then(|collection_id| {
                    source
                        .collections
                        .iter()
                        .find(|candidate| candidate.id.as_str() == *collection_id)
                })
                .map(|collection| {
                    collections
                        .entry(collection.id.clone())
                        .or_insert_with(|| Collection {
                            id: collection.id.clone(),
                            name: collection.name.clone(),
                            release_date: collection.release_date.clone(),
                            contains_base_ids: Vec::new(),
                        });
                    collection.id.clone()
                });
            selected.push(SelectedCrate {
                krate,
                kind: mapped,
                expected_collection: collection,
            });
        }
    }
    Ok(selected)
}

fn select_skins<'a>(
    source: &'a SourceBundle,
    selection: &Selection,
) -> Result<Vec<&'a crate::source::SourceSkin>> {
    let mut selected = select_unique(&source.skins, |s| &s.name, selection.skin_names, "skin")?;
    let mut by_id: BTreeMap<&str, &crate::source::SourceSkin> = BTreeMap::new();
    for skin in &source.skins {
        if by_id.insert(skin.id.as_str(), skin).is_some() {
            bail!("duplicate skin id `{}` in source data", skin.id);
        }
    }
    let mut seen: BTreeSet<&str> = selected.iter().map(|skin| skin.id.as_str()).collect();
    for &requested in selection.skin_ids {
        let skin = by_id
            .get(requested)
            .with_context(|| format!("skin id `{requested}` not found in source data"))?;
        if seen.insert(skin.id.as_str()) {
            selected.push(skin);
        }
    }
    Ok(selected)
}

fn add_skins(source: &SourceBundle, selection: &Selection, state: &mut BuildState) -> Result<()> {
    let mut variants_by_skin: BTreeMap<&str, Vec<&crate::source::SourceVariant>> = BTreeMap::new();
    for variant in &source.variants {
        variants_by_skin
            .entry(variant.skin_id.as_str())
            .or_default()
            .push(variant);
    }
    let selected = select_skins(source, selection)?;
    for skin in selected {
        let variants = variants_by_skin
            .get(skin.id.as_str())
            .map_or(&[][..], Vec::as_slice);
        let (base, skus, image_url) =
            build_skin(skin, variants, &mut state.rarities, &mut state.collections)
                .with_context(|| format!("building skin `{}`", skin.name))?;
        state.image_sources.insert(base.id.clone(), image_url);
        state.base_items.push(base);
        state.skus.extend(skus);
    }
    Ok(())
}

fn add_stickers(
    source: &SourceBundle,
    selection: &Selection,
    state: &mut BuildState,
) -> Result<()> {
    let selected = select_unique(
        &source.stickers,
        |s| &s.name,
        selection.sticker_names,
        "sticker",
    )?;
    for sticker in selected {
        let (base, sku) = build_sticker(sticker, &mut state.rarities)?;
        state
            .image_sources
            .insert(base.id.clone(), sticker.image.clone());
        state.base_items.push(base);
        state.skus.push(sku);
    }
    Ok(())
}

fn add_collectibles(
    source: &SourceBundle,
    selection: &Selection,
    state: &mut BuildState,
) -> Result<()> {
    let selected = select_unique(
        &source.collectibles,
        |c| &c.name,
        selection.collectible_names,
        "collectible",
    )?;
    for item in selected {
        let (base, sku) = build_collectible(item, &mut state.rarities)?;
        state
            .image_sources
            .insert(base.id.clone(), item.image.clone());
        state.base_items.push(base);
        state.skus.push(sku);
    }
    Ok(())
}

fn add_keys(source: &SourceBundle, selection: &Selection, state: &mut BuildState) -> Result<()> {
    let selected = select_unique(&source.keys, |k| &k.name, selection.key_names, "key")?;
    for key in selected {
        let (base, sku) = build_key(key, &mut state.rarities);
        state
            .image_sources
            .insert(base.id.clone(), key.image.clone());
        state.base_items.push(base);
        state.skus.push(sku);
    }
    Ok(())
}

fn add_charms(source: &SourceBundle, selection: &Selection, state: &mut BuildState) -> Result<()> {
    let selected = select_unique(
        &source.keychains,
        |c| &c.name,
        selection.charm_names,
        "charm",
    )?;
    for item in selected {
        let (base, sku) = build_charm(item, &mut state.rarities, &mut state.collections)?;
        state
            .image_sources
            .insert(base.id.clone(), item.image.clone());
        state.base_items.push(base);
        state.skus.push(sku);
    }
    Ok(())
}

fn add_agents(source: &SourceBundle, selection: &Selection, state: &mut BuildState) -> Result<()> {
    let selected = select_unique(&source.agents, |a| &a.name, selection.agent_names, "agent")?;
    for item in selected {
        let (base, sku) = build_agent(item, &mut state.rarities, &mut state.collections)?;
        state
            .image_sources
            .insert(base.id.clone(), item.image.clone());
        state.base_items.push(base);
        state.skus.push(sku);
    }
    Ok(())
}

fn add_music_kits(
    source: &SourceBundle,
    selection: &Selection,
    state: &mut BuildState,
) -> Result<()> {
    let selected = select_unique(
        &source.music_kits,
        |m| &m.name,
        selection.music_kit_names,
        "music kit",
    )?;
    for item in selected {
        let (base, sku) = build_music_kit(item, &mut state.rarities)?;
        state
            .image_sources
            .insert(base.id.clone(), item.image.clone());
        state.base_items.push(base);
        state.skus.push(sku);
    }
    Ok(())
}

fn add_pins(source: &SourceBundle, selection: &Selection, state: &mut BuildState) -> Result<()> {
    let selected = select_unique(
        &source.collectibles,
        |c| &c.name,
        selection.pin_names,
        "pin",
    )?;
    for item in selected {
        if item.collectible_type.as_deref() != Some("Pin") {
            bail!(
                "collectible `{}` selected as pin is not type Pin",
                item.name
            );
        }
        let (base, sku) = build_pin(item, &mut state.rarities)?;
        state
            .image_sources
            .insert(base.id.clone(), item.image.clone());
        state.base_items.push(base);
        state.skus.push(sku);
    }
    Ok(())
}

fn add_patches(source: &SourceBundle, selection: &Selection, state: &mut BuildState) -> Result<()> {
    let selected = select_unique(&source.patches, |p| &p.name, selection.patch_names, "patch")?;
    for item in selected {
        let (base, sku) = build_patch(item, &mut state.rarities)?;
        state
            .image_sources
            .insert(base.id.clone(), item.image.clone());
        state.base_items.push(base);
        state.skus.push(sku);
    }
    Ok(())
}

fn add_graffiti(
    source: &SourceBundle,
    selection: &Selection,
    state: &mut BuildState,
) -> Result<()> {
    let selected = select_unique(
        &source.graffiti,
        |g| &g.name,
        selection.graffiti_names,
        "graffiti",
    )?;
    for item in selected {
        let (base, sku) = build_graffiti(item, &mut state.rarities)?;
        state
            .image_sources
            .insert(base.id.clone(), item.image.clone());
        state.base_items.push(base);
        state.skus.push(sku);
    }
    Ok(())
}

fn add_container_bases(selected_crates: &[SelectedCrate], state: &mut BuildState) -> Result<()> {
    for selected in selected_crates {
        let (base, sku) = build_container_base(
            selected.krate,
            selected.kind,
            selected.expected_collection.clone(),
            &mut state.rarities,
        )?;
        state
            .image_sources
            .insert(base.id.clone(), selected.krate.image.clone());
        state.base_items.push(base);
        state.skus.push(sku);
    }
    Ok(())
}

fn category_order(category_id: &str) -> u32 {
    if category_id == EQUIPMENT_CATEGORY.id {
        return EQUIPMENT_CATEGORY.order;
    }
    CATEGORIES
        .iter()
        .find(|spec| spec.id == category_id)
        .map_or(u32::MAX, |spec| spec.order)
}

fn sort_base_items(base_items: &mut [BaseItem]) {
    base_items.sort_by(|a, b| {
        (category_order(&a.category), a.name.as_str(), a.id.as_str()).cmp(&(
            category_order(&b.category),
            b.name.as_str(),
            b.id.as_str(),
        ))
    });
}

fn sort_skus(skus: &mut [Sku], base_items: &[BaseItem]) {
    let base_order: BTreeMap<&str, usize> = base_items
        .iter()
        .enumerate()
        .map(|(idx, base)| (base.id.as_str(), idx))
        .collect();
    skus.sort_by(|a, b| {
        let order_a = base_order
            .get(a.base_id.as_str())
            .copied()
            .unwrap_or(usize::MAX);
        let order_b = base_order
            .get(b.base_id.as_str())
            .copied()
            .unwrap_or(usize::MAX);
        order_a
            .cmp(&order_b)
            .then_with(|| {
                wear_order(a.wear.as_deref().unwrap_or_default())
                    .cmp(&wear_order(b.wear.as_deref().unwrap_or_default()))
            })
            .then_with(|| {
                edition_order(a.edition.as_deref().unwrap_or_default())
                    .cmp(&edition_order(b.edition.as_deref().unwrap_or_default()))
            })
            .then_with(|| a.id.cmp(&b.id))
    });
}

fn unique_base_lookup(base_items: &[BaseItem]) -> Result<BTreeMap<&str, &BaseItem>> {
    let mut ids: BTreeSet<&str> = BTreeSet::new();
    let mut counts: BTreeMap<&str, usize> = BTreeMap::new();
    for base in base_items {
        if !ids.insert(base.id.as_str()) {
            bail!("duplicate base item id `{}`", base.id);
        }
        *counts.entry(base.name.as_str()).or_insert(0) += 1;
    }
    let names = base_items
        .iter()
        .filter(|base| counts.get(base.name.as_str()) == Some(&1))
        .map(|base| (base.name.as_str(), base))
        .collect();
    Ok(names)
}

fn apply_collection_release_dates(
    collections: &mut BTreeMap<String, Collection>,
    source_collections: &[SourceCollection],
) {
    for collection in collections.values_mut() {
        if collection.release_date.is_none()
            && let Some(source_collection) = source_collections
                .iter()
                .find(|candidate| candidate.id == collection.id)
        {
            collection
                .release_date
                .clone_from(&source_collection.release_date);
        }
    }
}

fn build_rarity_defs(rarities: BTreeMap<String, (String, String)>) -> Result<Vec<Rarity>> {
    let mut defs: Vec<Rarity> = rarities
        .into_iter()
        .map(|(id, (name, color))| {
            let tier = rarity_tier(&id)
                .with_context(|| format!("rarity `{id}` has no global tier mapping"))?;
            Ok(Rarity {
                id,
                name,
                color,
                tier,
            })
        })
        .collect::<Result<Vec<_>>>()?;
    defs.sort_by(|a, b| (a.tier, a.id.as_str()).cmp(&(b.tier, b.id.as_str())));
    Ok(defs)
}

fn build_categories() -> Vec<Category> {
    CATEGORIES
        .iter()
        .map(|spec| Category {
            id: spec.id.to_owned(),
            name: spec.name.to_owned(),
            slug: spec.slug.to_owned(),
            order: spec.order,
        })
        .collect()
}

/// Validates the RFC 3339 `generated_at` timestamp parameter.
///
/// # Errors
///
/// Fails when the timestamp is empty or not valid RFC 3339.
pub(super) fn validate_generated_at(generated_at: &str) -> Result<()> {
    if generated_at.trim().is_empty() {
        bail!("generated_at must not be empty");
    }
    if time::OffsetDateTime::parse(
        generated_at.trim(),
        &time::format_description::well_known::Rfc3339,
    )
    .is_err()
    {
        bail!("generated_at must be an RFC 3339 timestamp");
    }
    Ok(())
}

/// Builds the complete catalog model from source data and curated selection.
///
/// Image fields remain `placeholder-item.svg` until `images::ensure_images`
/// fills them in. Deterministic for identical inputs and `generated_at`.
///
/// # Errors
///
/// Fails when selected names are missing/ambiguous in the source, categories
/// or rarities are unsupported, variants are malformed, or container drop
/// tables cannot reference valid curated SKUs.
pub fn build_catalog(
    source: &SourceBundle,
    selection: &Selection,
    generated_at: &str,
    data_base_url: &str,
) -> Result<BuiltCatalog> {
    validate_generated_at(generated_at)?;
    let mut state = BuildState::new();
    let selected_crates = select_crates(source, selection, &mut state.collections)?;
    add_skins(source, selection, &mut state)?;
    add_stickers(source, selection, &mut state)?;
    add_collectibles(source, selection, &mut state)?;
    add_keys(source, selection, &mut state)?;
    add_charms(source, selection, &mut state)?;
    add_agents(source, selection, &mut state)?;
    add_music_kits(source, selection, &mut state)?;
    add_pins(source, selection, &mut state)?;
    add_patches(source, selection, &mut state)?;
    add_graffiti(source, selection, &mut state)?;
    add_container_bases(&selected_crates, &mut state)?;
    apply_collection_release_dates(&mut state.collections, &source.collections);
    sort_base_items(&mut state.base_items);
    sort_skus(&mut state.skus, &state.base_items);
    let bases_by_name = unique_base_lookup(&state.base_items)?;
    let containers = containers::build_containers(
        source,
        &selected_crates,
        &state.base_items,
        &state.skus,
        &bases_by_name,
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
        categories: build_categories(),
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
