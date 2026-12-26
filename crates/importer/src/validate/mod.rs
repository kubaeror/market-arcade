//! Catalog integrity validator used by `vault730-importer validate` and tests.
//!
//! Every invariant is checked against the committed `data/catalog.json` and
//! `data/images/`. The negative tests in `tests/catalog_validation.rs` mutate
//! a valid catalog and assert structural/reference failures are rejected.
//! Expanded quality checks (container availability/odds, names/images,
//! non-tradable policy) live in [`lint::validate_catalog_quality`].

mod commerce;
mod drop_tables;
mod items;
mod lint;
mod media;
mod pricebook;

pub(crate) use lint::ensure_catalog_quality;
pub use lint::{LintIssue, NON_TRADABLE_CATEGORY_POLICIES, validate_catalog_quality};
pub use pricebook::{
    PriceBookValidationSummary, load_pricebook_file, validate_pricebook, validate_pricebook_dir,
    validate_pricebook_file,
};

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use anyhow::{Context, Result, bail};
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;

use crate::builder::is_excluded_base_item;
use crate::model::{Catalog, SCHEMA_VERSION, rarity_tier};
use crate::selection::{CATEGORIES, EQUIPMENT_CATEGORY};

/// Minimum required base items in the curated catalog.
pub const MIN_BASE_ITEMS: usize = 350;
/// Maximum allowed base items in the curated catalog.
pub const MAX_BASE_ITEMS: usize = 100_000;
/// Minimum base item counts per category.
pub const MIN_CATEGORY_COUNTS: &[(&str, usize)] = &[
    ("knives", 10),
    ("gloves", 6),
    ("rifles", 20),
    ("pistols", 12),
    ("smgs", 10),
    ("heavy", 8),
    ("stickers", 15),
    ("cases_capsules", 8),
    ("keys", 5),
    ("collectibles", 5),
    ("charms", 12),
    ("agents", 10),
    ("music_kits", 10),
    ("pins", 12),
    ("patches", 10),
    ("graffiti", 10),
];
pub(super) const CATEGORY_TYPES: &[(&str, &str)] = &[
    ("knives", "skin"),
    ("gloves", "skin"),
    ("rifles", "skin"),
    ("pistols", "skin"),
    ("smgs", "skin"),
    ("heavy", "skin"),
    ("equipment", "skin"),
    ("stickers", "sticker"),
    ("cases_capsules", "container"),
    ("keys", "key"),
    ("collectibles", "collectible"),
    ("charms", "charm"),
    ("agents", "agent"),
    ("music_kits", "music_kit"),
    ("pins", "pin"),
    ("patches", "patch"),
    ("graffiti", "graffiti"),
];
pub(super) const CONTAINER_KINDS: [&str; 10] = [
    "case",
    "sticker_capsule",
    "autograph_capsule",
    "souvenir_package",
    "souvenir_highlight",
    "pins_capsule",
    "patch_capsule",
    "music_kit_box",
    "graffiti_box",
    "source_pack",
];

/// Summary printed by `validate` and embedded in CI logs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ValidationSummary {
    /// Total base items.
    pub base_items: usize,
    /// Total SKUs.
    pub skus: usize,
    /// Total containers.
    pub containers: usize,
    /// Base item counts per category.
    pub category_counts: BTreeMap<String, usize>,
    /// SKU counts per SKU kind.
    pub sku_kinds: BTreeMap<String, usize>,
    /// Container counts per container kind.
    pub container_kinds: BTreeMap<String, usize>,
    /// Containers that open without a key.
    pub keyless_containers: usize,
    /// Weapon cases requiring a key.
    pub key_required_cases: usize,
    /// Distinct image filenames referenced by base items.
    pub images_referenced: usize,
}

/// Loads `catalog.json` from a data directory.
///
/// # Errors
///
pub fn load_catalog(data_dir: &Path) -> Result<Catalog> {
    let path = data_dir.join("catalog.json");
    let raw = std::fs::read(&path)
        .with_context(|| format!("failed to read catalog `{}`", path.display()))?;
    serde_json::from_slice(&raw)
        .with_context(|| format!("failed to decode catalog `{}`", path.display()))
}

/// Loads and validates `catalog.json` plus `images/` inside `data_dir`.
///
/// # Errors
///
/// Returns an error when loading or any catalog invariant fails.
pub fn validate_data_dir(data_dir: &Path) -> Result<ValidationSummary> {
    let catalog = load_catalog(data_dir)?;
    validate_catalog(&catalog, &data_dir.join("images"))
}

/// Validates catalog schema, references, prices, drop tables, and images.
///
/// # Errors
///
/// Returns the first violated invariant with a descriptive message.
pub fn validate_catalog(catalog: &Catalog, images_dir: &Path) -> Result<ValidationSummary> {
    validate_top_level(catalog)?;
    validate_exclusions(catalog)?;
    let category_ids: BTreeSet<&str> = validate_categories(catalog)?;
    let rarity_ids: BTreeSet<&str> = validate_rarities(catalog)?;
    let collection_ids: BTreeSet<&str> = validate_collections(catalog)?;
    let bases = items::validate_base_items(catalog, &category_ids, &rarity_ids, &collection_ids)?;
    validate_collection_memberships(catalog, &bases, &collection_ids)?;
    items::validate_category_minimums(catalog)?;
    commerce::validate_skus(catalog, &bases)?;
    let container_stats = commerce::validate_containers(catalog, &bases)?;
    lint::ensure_catalog_quality(catalog)?;
    let images_referenced = media::validate_images(catalog, images_dir)?;

    let mut category_counts = BTreeMap::new();
    for base in &catalog.base_items {
        *category_counts.entry(base.category.clone()).or_insert(0) += 1;
    }
    let mut sku_kinds = BTreeMap::new();
    for sku in &catalog.skus {
        *sku_kinds.entry(sku.kind.clone()).or_insert(0) += 1;
    }
    let mut container_kinds = BTreeMap::new();
    for container in &catalog.containers {
        *container_kinds.entry(container.kind.clone()).or_insert(0) += 1;
    }
    Ok(ValidationSummary {
        base_items: catalog.base_items.len(),
        skus: catalog.skus.len(),
        containers: catalog.containers.len(),
        category_counts,
        sku_kinds,
        container_kinds,
        keyless_containers: container_stats.keyless,
        key_required_cases: container_stats.key_required_cases,
        images_referenced,
    })
}

pub(super) fn is_safe_id(id: &str) -> bool {
    !id.is_empty()
        && id
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || ch == '-' || ch == '_')
}

pub(super) fn is_safe_filename(name: &str) -> bool {
    !name.is_empty()
        && !name.contains("..")
        && name
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '.' | '-' | '_'))
}

pub(super) fn validate_rfc3339(value: &str, label: &str) -> Result<()> {
    validate_nonempty(value, label)?;
    OffsetDateTime::parse(value.trim(), &Rfc3339)
        .map_err(|err| anyhow::anyhow!("{label} must be an RFC 3339 timestamp: {err}"))?;
    Ok(())
}

pub(super) fn validate_nonempty(value: &str, label: &str) -> Result<()> {
    if value.trim().is_empty() {
        bail!("{label} must not be empty");
    }
    Ok(())
}

fn validate_top_level(catalog: &Catalog) -> Result<()> {
    if catalog.schema_version != SCHEMA_VERSION {
        bail!(
            "catalog schema_version is {}, expected {SCHEMA_VERSION}",
            catalog.schema_version
        );
    }
    validate_nonempty(&catalog.catalog_version, "catalog_version")?;
    validate_rfc3339(&catalog.generated_at, "generated_at")?;
    validate_nonempty(&catalog.game, "game")?;
    if catalog.currency != "USD" {
        bail!("currency must be USD, got `{}`", catalog.currency);
    }
    if catalog.price_unit != "usd_cents" {
        bail!("price_unit must be usd_cents");
    }
    if catalog.probability_unit != "bps" {
        bail!("probability_unit must be bps");
    }
    if catalog.float_unit != "micro" {
        bail!("float_unit must be micro");
    }
    validate_nonempty(&catalog.source.name, "source.name")?;
    validate_nonempty(&catalog.source.repository_url, "source.repository_url")?;
    if catalog.source.license != "MIT" {
        bail!("source.license must be MIT");
    }
    validate_nonempty(&catalog.source.data_base_url, "source.data_base_url")?;
    validate_nonempty(&catalog.source.attribution, "source.attribution")?;
    if catalog.source.files.is_empty() {
        bail!("source.files must not be empty");
    }
    if catalog.source.snapshot_sha256.len() != 64
        || !catalog
            .source
            .snapshot_sha256
            .chars()
            .all(|ch| ch.is_ascii_hexdigit())
    {
        bail!("source.snapshot_sha256 must be 64 hex characters");
    }
    Ok(())
}

fn validate_exclusions(catalog: &Catalog) -> Result<()> {
    if let Some(base) = catalog
        .base_items
        .iter()
        .find(|base| is_excluded_base_item(&base.id))
    {
        bail!("excluded base item `{}` is present in the catalog", base.id);
    }
    if let Some(container) = catalog
        .containers
        .iter()
        .find(|container| is_excluded_base_item(&container.id))
    {
        bail!(
            "excluded container `{}` is present in the catalog",
            container.id
        );
    }
    if let Some(collection) = catalog.collections.iter().find(|collection| {
        collection
            .contains_base_ids
            .iter()
            .any(|base_id| is_excluded_base_item(base_id))
    }) {
        bail!(
            "collection `{}` references an excluded base item",
            collection.id
        );
    }
    Ok(())
}

fn validate_categories(catalog: &Catalog) -> Result<BTreeSet<&str>> {
    let mut ids = BTreeSet::new();
    let mut orders = BTreeSet::new();
    for category in &catalog.categories {
        if !is_safe_id(&category.id) {
            bail!("category id `{}` is not safe", category.id);
        }
        if !ids.insert(category.id.as_str()) {
            bail!("duplicate category id `{}`", category.id);
        }
        validate_nonempty(&category.name, "category name")?;
        validate_nonempty(&category.slug, "category slug")?;
        if category.order == 0 || !orders.insert(category.order) {
            bail!("category `{}` has invalid/duplicate order", category.id);
        }
    }
    for spec in CATEGORIES {
        let found = catalog
            .categories
            .iter()
            .find(|category| category.id == spec.id)
            .with_context(|| format!("missing required category `{}`", spec.id))?;
        if found.name != spec.name || found.order != spec.order || found.slug != spec.slug {
            bail!(
                "category `{}` metadata does not match the catalog contract",
                spec.id
            );
        }
    }
    if let Some(found) = catalog
        .categories
        .iter()
        .find(|category| category.id == EQUIPMENT_CATEGORY.id)
        && (found.name != EQUIPMENT_CATEGORY.name
            || found.order != EQUIPMENT_CATEGORY.order
            || found.slug != EQUIPMENT_CATEGORY.slug)
    {
        bail!(
            "category `{}` metadata does not match the full-catalog contract",
            EQUIPMENT_CATEGORY.id
        );
    }
    Ok(ids)
}

fn validate_rarities(catalog: &Catalog) -> Result<BTreeSet<&str>> {
    let mut ids = BTreeSet::new();
    for rarity in &catalog.rarities {
        if !is_safe_id(&rarity.id) {
            bail!("rarity id `{}` is not safe", rarity.id);
        }
        if !ids.insert(rarity.id.as_str()) {
            bail!("duplicate rarity id `{}`", rarity.id);
        }
        validate_nonempty(&rarity.name, "rarity name")?;
        let color_ok = rarity
            .color
            .strip_prefix('#')
            .is_some_and(|hex| hex.len() == 6 && hex.chars().all(|ch| ch.is_ascii_hexdigit()));
        if !color_ok {
            bail!(
                "rarity `{}` has invalid color `{}`",
                rarity.id,
                rarity.color
            );
        }
        let expected_tier = rarity_tier(&rarity.id)
            .with_context(|| format!("rarity `{}` has no known tier", rarity.id))?;
        if rarity.tier != expected_tier {
            bail!(
                "rarity `{}` tier {} does not match expected {expected_tier}",
                rarity.id,
                rarity.tier
            );
        }
    }
    Ok(ids)
}

fn validate_collection_memberships(
    catalog: &Catalog,
    bases: &BTreeMap<&str, &crate::model::BaseItem>,
    collection_ids: &BTreeSet<&str>,
) -> Result<()> {
    let collections_by_id: BTreeMap<&str, &crate::model::Collection> = catalog
        .collections
        .iter()
        .map(|collection| (collection.id.as_str(), collection))
        .collect();
    for collection in &catalog.collections {
        let mut seen = BTreeSet::new();
        for base_id in &collection.contains_base_ids {
            if !seen.insert(base_id.as_str()) {
                bail!(
                    "collection `{}` lists duplicate base item `{base_id}`",
                    collection.id
                );
            }
            let Some(base) = bases.get(base_id.as_str()) else {
                bail!(
                    "collection `{}` contains unknown base item `{base_id}`",
                    collection.id
                );
            };
            if !base
                .collections
                .iter()
                .any(|collection_id| collection_id == &collection.id)
            {
                bail!(
                    "collection `{}` contains base `{base_id}` but the base does not list that collection",
                    collection.id
                );
            }
        }
    }
    for base in &catalog.base_items {
        let mut seen = BTreeSet::new();
        for collection_id in &base.collections {
            if !seen.insert(collection_id.as_str()) {
                bail!(
                    "base `{}` lists duplicate collection `{collection_id}`",
                    base.id
                );
            }
            if !collection_ids.contains(collection_id.as_str()) {
                bail!(
                    "base `{}` references unknown collection `{collection_id}` in collections",
                    base.id
                );
            }
            let Some(collection) = collections_by_id.get(collection_id.as_str()) else {
                bail!(
                    "base `{}` references unknown collection `{collection_id}`",
                    base.id
                );
            };
            if !collection
                .contains_base_ids
                .iter()
                .any(|base_id| base_id == &base.id)
            {
                bail!(
                    "base `{}` lists collection `{collection_id}` but the collection does not contain that base",
                    base.id
                );
            }
        }
        if let Some(primary) = &base.collection
            && !base.collections.is_empty()
            && !base.collections.iter().any(|id| id == primary)
        {
            bail!(
                "base `{}` primary collection `{primary}` is missing from collections",
                base.id
            );
        }
    }
    Ok(())
}

fn validate_collections(catalog: &Catalog) -> Result<BTreeSet<&str>> {
    let mut ids = BTreeSet::new();
    for collection in &catalog.collections {
        if !is_safe_id(&collection.id) {
            bail!("collection id `{}` is not safe", collection.id);
        }
        if !ids.insert(collection.id.as_str()) {
            bail!("duplicate collection id `{}`", collection.id);
        }
        validate_nonempty(&collection.name, "collection name")?;
    }
    Ok(ids)
}
