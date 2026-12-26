//! Serializable catalog schema written to `data/catalog.json`.
//!
//! Field names are part of the contract documented in `docs/CATALOG.md` and
//! consumed by the domain/engine/server crates. Money is integer USD cents,
//! probabilities are integer basis points summing to 10 000 per drop table,
//! and floats are integer micro-units (`1_000_000` = `1.0`).

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Version of the JSON schema described by this module.
pub const SCHEMA_VERSION: u32 = 1;
/// Semantic version of the curated catalog data set.
pub const CATALOG_VERSION: &str = "1.0.0";
/// Wear codes used in SKU ids, ordered from best to worst condition.
pub const WEAR_CODES: [&str; 5] = ["fn", "mw", "ft", "ww", "bs"];
/// Edition codes used in SKU ids, ordered Normal, `StatTrak`, Souvenir.
pub const EDITION_CODES: [&str; 3] = ["normal", "stattrak", "souvenir"];
/// Highest allowed float in micro-units.
pub const FLOAT_MICRO_MAX: i64 = 1_000_000;
/// Basis points denominator for probabilities and multipliers.
pub const BPS_DENOMINATOR: i64 = 10_000;
#[allow(clippy::trivially_copy_pass_by_ref)]
const fn is_false(value: &bool) -> bool {
    !*value
}

/// Whether a base item classification is a key (non-tradable, retail-sellable).
#[must_use]
pub fn is_key_classification(item_type: &str, category: &str) -> bool {
    item_type == "key" || category == "keys"
}

/// Whether a base item classification is a collectible (non-tradable,
/// non-retail-sellable regardless of `kind`). Pins are a separate type/category
/// and stay tradable.
#[must_use]
pub fn is_collectible_classification(item_type: &str, category: &str) -> bool {
    item_type == "collectible" || category == "collectibles"
}

/// Whether a base item with the given `(item_type, kind, category, souvenir_only)`
/// classification is tradable.
///
/// Keys, all collectibles, and souvenir-only stickers are never tradable; every
/// other item (pins, skins, stickers, containers, charms, agents, music kits,
/// patches, graffiti, …) stays tradable.
#[must_use]
pub fn is_tradable_classification(
    item_type: &str,
    _kind: Option<&str>,
    category: &str,
    souvenir_only: bool,
) -> bool {
    !(is_key_classification(item_type, category)
        || is_collectible_classification(item_type, category)
        || souvenir_only)
}

/// Whether a base item classification is sold by Vault retail. Keys remain
/// retail-sellable at normal price; collectibles and souvenir-only stickers are
/// hidden from retail, promos, intake and buyback.
#[must_use]
pub fn is_retail_sellable_classification(
    item_type: &str,
    _kind: Option<&str>,
    category: &str,
    souvenir_only: bool,
) -> bool {
    !(is_collectible_classification(item_type, category) || souvenir_only)
}

/// Whether `base` is tradable in any venue. See
/// [`is_tradable_classification`] for the exact rule set.
#[must_use]
pub fn is_base_item_tradable(base: &BaseItem) -> bool {
    is_tradable_classification(
        &base.item_type,
        base.kind.as_deref(),
        &base.category,
        base.souvenir_only,
    )
}

/// Global rarity sort tier; higher is rarer. Custom/unknown ids return `None`.
#[must_use]
pub fn rarity_tier(rarity_id: &str) -> Option<i64> {
    match rarity_id {
        "rarity_common" | "rarity_default" | "rarity_common_highlight" => Some(0),
        "rarity_common_weapon" => Some(1),
        "rarity_uncommon_weapon" => Some(2),
        "rarity_rare" | "rarity_rare_weapon" | "rarity_rare_character" => Some(3),
        "rarity_mythical" | "rarity_mythical_weapon" | "rarity_mythical_character" => Some(4),
        "rarity_legendary" | "rarity_legendary_weapon" | "rarity_legendary_character" => Some(5),
        "rarity_ancient" | "rarity_ancient_weapon" | "rarity_ancient_character" => Some(6),
        "rarity_contraband" | "rarity_contraband_weapon" => Some(7),
        _ => None,
    }
}

/// Top-level `data/catalog.json` document.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Catalog {
    /// Schema version; currently [`SCHEMA_VERSION`].
    pub schema_version: u32,
    /// Curated data version for cache busting / snapshot migration.
    pub catalog_version: String,
    /// RFC 3339 UTC timestamp supplied to the importer.
    pub generated_at: String,
    /// Game described by the catalog.
    pub game: String,
    /// Currency code; always `USD`.
    pub currency: String,
    /// Unit of price fields; always `usd_cents`.
    pub price_unit: String,
    /// Unit of probability fields; always `bps`.
    pub probability_unit: String,
    /// Unit of float fields; always `micro`.
    pub float_unit: String,
    /// Attribution and reproducibility metadata.
    pub source: SourceInfo,
    /// Navigation/grouping categories in display order.
    pub categories: Vec<Category>,
    /// Rarity definitions with colors and sortable tiers.
    pub rarities: Vec<Rarity>,
    /// Skin collections referenced by base items.
    pub collections: Vec<Collection>,
    /// One entry per real CS2 base item (skin, sticker, container, key, collectible).
    pub base_items: Vec<BaseItem>,
    /// Tradeable SKUs: unique skin variants and stackable items.
    pub skus: Vec<Sku>,
    /// Openable containers with key mapping and explicit drop tables.
    pub containers: Vec<Container>,
}

/// Where the item data and images came from.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SourceInfo {
    /// Source project name.
    pub name: String,
    /// Source repository URL.
    pub repository_url: String,
    /// Source license identifier.
    pub license: String,
    /// Base URL of the English datasets.
    pub data_base_url: String,
    /// Dataset files consumed by the importer.
    pub files: Vec<String>,
    /// SHA-256 over the consumed source file bytes (deterministic snapshot id).
    pub snapshot_sha256: String,
    /// Plain-text attribution and fan-project disclaimer.
    pub attribution: String,
}

/// A catalog category (Knives, Rifles, Cases & Capsules, …).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Category {
    /// Stable category id used by items and API filters.
    pub id: String,
    /// English display name.
    pub name: String,
    /// URL-safe slug.
    pub slug: String,
    /// Display order, starting at 1.
    pub order: u32,
}

/// A rarity definition with the source-provided color.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Rarity {
    /// Source rarity id (for example `rarity_legendary_weapon`).
    pub id: String,
    /// English display name.
    pub name: String,
    /// `#rrggbb` color from the source data.
    pub color: String,
    /// Global sort tier (higher is rarer); see `docs/CATALOG.md`.
    pub tier: i64,
}

/// Collection metadata referenced by base items.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Collection {
    /// Source collection id.
    pub id: String,
    /// English collection name.
    pub name: String,
    /// Source release date (`YYYY-MM-DD`) when known.
    pub release_date: Option<String>,
    /// Sorted, deduplicated base item ids in this collection (source
    /// `contains` items plus associated crates). Omitted when empty for
    /// backward compatibility with older catalogs.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub contains_base_ids: Vec<String>,
}

/// A real CS2 base item before wear/edition variants are expanded.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BaseItem {
    /// Source item id (`skin-…`, `sticker-…`, `crate-…`, `key-…`, `collectible-…`).
    pub id: String,
    /// English item name without variant suffix.
    pub name: String,
    /// One of `skin`, `sticker`, `container`, `key`, `collectible`, `charm`,
    /// `agent`, `music_kit`, `pin`, `patch`, `graffiti`.
    #[serde(rename = "type")]
    pub item_type: String,
    /// Weapon name for skins (`AK-47`, `Nomad Knife`, `Hand Wraps`), else `null`.
    pub weapon: Option<String>,
    /// Subtype: container kind (`case`, …), collectible kind (`pin`, `coin`),
    /// agent team id or stackable category marker, else `null`.
    pub kind: Option<String>,
    /// Category id matching [`Catalog::categories`].
    pub category: String,
    /// Rarity id matching [`Catalog::rarities`].
    pub rarity: String,
    /// Primary collection id matching [`Catalog::collections`], when applicable.
    pub collection: Option<String>,
    /// Sorted, deduplicated collection ids containing this base item; empty
    /// for older catalogs or items outside every collection.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub collections: Vec<String>,
    /// Image filename inside `data/images/` (or `placeholder-item.svg`).
    pub image: String,
    /// Plain-text description (HTML stripped, bounded length).
    pub description: Option<String>,
    /// Minimum source float in micro-units (skins only).
    pub min_float_micro: Option<i64>,
    /// Maximum source float in micro-units (skins only).
    pub max_float_micro: Option<i64>,
    /// Wear codes available in the source for this skin base, best first.
    pub wear_available: Vec<String>,
    /// Editions available in the source for this skin base.
    pub editions_available: Vec<String>,
    /// Whether the item is quantity-based (stickers, containers, keys, collectibles).
    pub stackable: bool,
    /// Provenance bucket: `none`, `rare`, or `premium`.
    pub provenance_class: String,
    /// Convenience flag: `provenance_class != "none"`.
    pub provenance_eligible: bool,
    /// Source finish/pattern display name for skins when present (for example
    /// `Doppler` or `Case Hardened`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pattern: Option<String>,
    /// Source-provided phase for phased finishes (`Ruby`, `Sapphire`,
    /// `Emerald`, `Black Pearl`, `Phase 1`–`Phase 4`), when present.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub phase: Option<String>,
    /// Whether this sticker only exists factory-applied on Souvenir package
    /// weapons (never sold in capsules). Omitted when false and defaulted for
    /// older catalogs/snapshots.
    #[serde(default, skip_serializing_if = "is_false")]
    pub souvenir_only: bool,
}

/// A tradeable SKU: one unique skin variant or one stackable base item.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Sku {
    /// Deterministic SKU id (`<base>_<wear>_<edition>` or `<base>_stack`).
    pub id: String,
    /// Base item id matching [`Catalog::base_items`].
    pub base_id: String,
    /// `unique_skin_variant` or `stackable`.
    pub kind: String,
    /// Category id (denormalized for fast filtering).
    pub category: String,
    /// Rarity id (denormalized for fast filtering).
    pub rarity: String,
    /// Wear code (`fn`, `mw`, `ft`, `ww`, `bs`) for unique variants, else `null`.
    pub wear: Option<String>,
    /// Wear display name (`Factory New`, …) for unique variants, else `null`.
    pub wear_name: Option<String>,
    /// Edition (`normal`, `stattrak`, `souvenir`) for unique variants, else `null`.
    pub edition: Option<String>,
    /// Source minimum float in micro-units (unique variants only).
    pub min_float_micro: Option<i64>,
    /// Source maximum float in micro-units (unique variants only).
    pub max_float_micro: Option<i64>,
    /// Full English display name including wear/edition.
    pub display_name: String,
    /// Steam market hash name from the source, when available.
    pub market_hash_name: Option<String>,
    /// Image filename inside `data/images/` (shared with the base item).
    pub image: String,
    /// Deterministic heuristic seed price in integer USD cents (always > 0).
    pub seed_price_cents: i64,
    /// Liquidity bucket: `high`, `medium`, or `low`.
    pub liquidity_tier: String,
    /// Free-form filter tags (category, rarity, wear/edition or `stackable`).
    pub tags: Vec<String>,
    /// Mirrors the base item stackability flag.
    pub stackable: bool,
    /// Provenance bucket copied from the base item.
    pub provenance_class: String,
    /// Provenance eligibility copied from the base item.
    pub provenance_eligible: bool,
    /// Source-provided phase for phased finishes, when present.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub phase: Option<String>,
}

/// An openable container entity with key mapping and drop odds.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Container {
    /// Container id (same as its base item id).
    pub id: String,
    /// Base item id (same as `id`; explicit for uniform references).
    pub base_id: String,
    /// Stackable SKU id used to own/open the container.
    pub sku: String,
    /// English container name.
    pub name: String,
    /// `case`, `sticker_capsule`, `souvenir_package`, or `pins_capsule`.
    pub kind: String,
    /// Rarity id of the container base item.
    pub rarity: String,
    /// Image filename inside `data/images/`.
    pub image: String,
    /// Whether opening consumes one matching key.
    pub requires_key: bool,
    /// Base item id of the matching key, when `requires_key` is true.
    pub key_base_id: Option<String>,
    /// Stackable SKU id of the matching key, when `requires_key` is true.
    pub key_sku: Option<String>,
    /// Display name of the matching key, when `requires_key` is true.
    pub key_name: Option<String>,
    /// `StatTrak` upgrade chance in bps applied by the case (1 000 = 10%).
    pub stat_trak_chance_bps: i64,
    /// Explicit outcome entries; `probability_bps` sums to exactly 10 000.
    pub drop_table: Vec<DropEntry>,
}

/// One explicit outcome row in a container drop table.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DropEntry {
    /// Base item id of the outcome.
    pub target_base_id: String,
    /// SKU id rolled by this entry (canonical normal variant or stackable SKU).
    pub target_sku: String,
    /// SKU kind: `unique_skin_variant` or `stackable`.
    pub target_kind: String,
    /// Base item type: `skin`, `sticker`, or `collectible`.
    pub target_type: String,
    /// Rarity id of the target.
    pub rarity: String,
    /// Rarity/outcome group (`rare_special` for rare case outcomes, else rarity id).
    pub group: String,
    /// Probability in basis points; all entries of a container sum to 10 000.
    pub probability_bps: i64,
    /// True for rare knife/glove outcomes in weapon cases.
    pub is_rare_special: bool,
    /// Chance in bps to upgrade the outcome to `stat_trak_sku` (0 or 1 000).
    pub stat_trak_chance_bps: i64,
    /// `StatTrak` SKU used when the upgrade rolls, if one exists.
    pub stat_trak_sku: Option<String>,
}

/// Parses `catalog.json` text into a [`Catalog`] without performing any I/O.
/// The parsed catalog is also checked for the lightweight runtime invariants
/// in [`Catalog::validate_runtime`].
///
/// # Errors
///
/// Returns [`crate::error::DomainError::Validation`] when the JSON is
/// malformed, does not match the catalog schema or violates a runtime
/// reference invariant.
pub fn parse_catalog(json: &str) -> Result<Catalog, crate::error::DomainError> {
    let value: Value = serde_json::from_str(json).map_err(|source| {
        crate::error::DomainError::Validation(format!("invalid catalog JSON: {source}"))
    })?;
    parse_catalog_value(value)
}

/// Parses a decoded JSON value into a [`Catalog`] without performing any I/O.
/// The parsed catalog is also checked for the lightweight runtime invariants
/// in [`Catalog::validate_runtime`].
///
/// # Errors
///
/// Returns [`crate::error::DomainError::Validation`] when the value does not
/// match the catalog schema or violates a runtime reference invariant.
pub fn parse_catalog_value(value: Value) -> Result<Catalog, crate::error::DomainError> {
    let catalog: Catalog = serde_json::from_value(value).map_err(|source| {
        crate::error::DomainError::Validation(format!("invalid catalog JSON: {source}"))
    })?;
    catalog.validate_runtime()?;
    Ok(catalog)
}

/// Counts of the entities in a catalog, used by `/api/bootstrap` and logs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct CatalogCounts {
    /// Number of navigation categories.
    pub categories: usize,
    /// Number of rarity definitions.
    pub rarities: usize,
    /// Number of collections.
    pub collections: usize,
    /// Number of base items.
    pub base_items: usize,
    /// Number of tradeable SKUs.
    pub skus: usize,
    /// Number of openable containers.
    pub containers: usize,
}

fn unique_catalog_ids<'a>(
    ids: impl IntoIterator<Item = &'a str>,
    what: &str,
) -> Result<std::collections::BTreeSet<&'a str>, crate::error::DomainError> {
    let mut seen = std::collections::BTreeSet::new();
    for id in ids {
        if id.trim().is_empty() {
            return Err(crate::error::DomainError::Validation(format!(
                "catalog {what} id must not be empty"
            )));
        }
        if !seen.insert(id) {
            return Err(crate::error::DomainError::Validation(format!(
                "duplicate catalog {what} id `{id}`"
            )));
        }
    }
    Ok(seen)
}

impl Catalog {
    /// Lightweight runtime data validation performed at startup and whenever
    /// a snapshot is validated against loaded data.
    ///
    /// Checks schema/version sanity, unique ids and the cross-entity
    /// references the engine relies on (SKU -> base/category/rarity,
    /// collection membership base/collection ids, container ->
    /// base/SKU/key/drop targets, key requirements, non-positive drop
    /// probabilities and drop-table probability sums).
    /// It intentionally does not duplicate the full importer validation
    /// (text hygiene, image files, curated minimum counts), which runs in CI
    /// and during the Docker build.
    ///
    /// # Errors
    ///
    /// Returns [`crate::error::DomainError::Validation`] with a specific
    /// message naming the offending entity/field.
    pub fn validate_runtime(&self) -> Result<(), crate::error::DomainError> {
        if self.schema_version != SCHEMA_VERSION {
            return Err(crate::error::DomainError::Validation(format!(
                "catalog schema_version is {}, expected {SCHEMA_VERSION}",
                self.schema_version
            )));
        }
        if self.catalog_version.trim().is_empty() {
            return Err(crate::error::DomainError::Validation(
                "catalog catalog_version must not be empty".to_string(),
            ));
        }
        if self.categories.is_empty()
            || self.rarities.is_empty()
            || self.base_items.is_empty()
            || self.skus.is_empty()
        {
            return Err(crate::error::DomainError::Validation(
                "catalog is missing core entities (categories/rarities/base_items/skus)"
                    .to_string(),
            ));
        }
        let category_ids = unique_catalog_ids(
            self.categories.iter().map(|entry| entry.id.as_str()),
            "category",
        )?;
        let rarity_ids = unique_catalog_ids(
            self.rarities.iter().map(|entry| entry.id.as_str()),
            "rarity",
        )?;
        let collection_ids = unique_catalog_ids(
            self.collections.iter().map(|entry| entry.id.as_str()),
            "collection",
        )?;
        let base_ids = unique_catalog_ids(
            self.base_items.iter().map(|item| item.id.as_str()),
            "base item",
        )?;
        let base_by_id: std::collections::BTreeMap<&str, &BaseItem> = self
            .base_items
            .iter()
            .map(|item| (item.id.as_str(), item))
            .collect();
        let sku_ids = unique_catalog_ids(self.skus.iter().map(|sku| sku.id.as_str()), "sku")?;
        let _container_ids = unique_catalog_ids(
            self.containers
                .iter()
                .map(|container| container.id.as_str()),
            "container",
        )?;

        for item in &self.base_items {
            if !category_ids.contains(item.category.as_str()) {
                return Err(crate::error::DomainError::Validation(format!(
                    "base item `{}` references unknown category `{}`",
                    item.id, item.category
                )));
            }
            if !rarity_ids.contains(item.rarity.as_str()) {
                return Err(crate::error::DomainError::Validation(format!(
                    "base item `{}` references unknown rarity `{}`",
                    item.id, item.rarity
                )));
            }
            if let Some(collection) = item.collection.as_deref()
                && !collection_ids.contains(collection)
            {
                return Err(crate::error::DomainError::Validation(format!(
                    "base item `{}` references unknown collection `{collection}`",
                    item.id
                )));
            }
        }
        self.validate_collection_membership_refs(&collection_ids, &base_ids)?;
        for sku in &self.skus {
            let Some(base) = base_by_id.get(sku.base_id.as_str()).copied() else {
                return Err(crate::error::DomainError::Validation(format!(
                    "sku `{}` references unknown base item `{}`",
                    sku.id, sku.base_id
                )));
            };
            if !category_ids.contains(sku.category.as_str())
                || sku.category != base.category
                || !rarity_ids.contains(sku.rarity.as_str())
                || sku.rarity != base.rarity
            {
                return Err(crate::error::DomainError::Validation(format!(
                    "sku `{}` category/rarity does not match its base item",
                    sku.id
                )));
            }
            if sku.seed_price_cents <= 0 {
                return Err(crate::error::DomainError::Validation(format!(
                    "sku `{}` has non-positive seed price",
                    sku.id
                )));
            }
        }
        self.validate_container_refs(&base_ids, &sku_ids)
    }

    fn validate_collection_membership_refs(
        &self,
        collection_ids: &std::collections::BTreeSet<&str>,
        base_ids: &std::collections::BTreeSet<&str>,
    ) -> Result<(), crate::error::DomainError> {
        for item in &self.base_items {
            for collection in &item.collections {
                if !collection_ids.contains(collection.as_str()) {
                    return Err(crate::error::DomainError::Validation(format!(
                        "base item `{}` references unknown collection `{collection}` in collections",
                        item.id
                    )));
                }
            }
        }
        for collection in &self.collections {
            for base_id in &collection.contains_base_ids {
                if !base_ids.contains(base_id.as_str()) {
                    return Err(crate::error::DomainError::Validation(format!(
                        "collection `{}` references unknown base item `{base_id}`",
                        collection.id
                    )));
                }
            }
        }
        Ok(())
    }

    fn validate_container_refs(
        &self,
        base_ids: &std::collections::BTreeSet<&str>,
        sku_ids: &std::collections::BTreeSet<&str>,
    ) -> Result<(), crate::error::DomainError> {
        for container in &self.containers {
            if !base_ids.contains(container.base_id.as_str()) {
                return Err(crate::error::DomainError::Validation(format!(
                    "container `{}` references unknown base item `{}`",
                    container.id, container.base_id
                )));
            }
            if !sku_ids.contains(container.sku.as_str()) {
                return Err(crate::error::DomainError::Validation(format!(
                    "container `{}` references unknown sku `{}`",
                    container.id, container.sku
                )));
            }
            if container.requires_key {
                let Some(key_base) = container
                    .key_base_id
                    .as_deref()
                    .filter(|value| !value.trim().is_empty())
                else {
                    return Err(crate::error::DomainError::Validation(format!(
                        "container `{}` requires_key but has no key_base_id",
                        container.id
                    )));
                };
                if !base_ids.contains(key_base) {
                    return Err(crate::error::DomainError::Validation(format!(
                        "container `{}` references unknown key base `{key_base}`",
                        container.id
                    )));
                }
                let Some(key_sku) = container
                    .key_sku
                    .as_deref()
                    .filter(|value| !value.trim().is_empty())
                else {
                    return Err(crate::error::DomainError::Validation(format!(
                        "container `{}` requires_key but has no key_sku",
                        container.id
                    )));
                };
                if !sku_ids.contains(key_sku) {
                    return Err(crate::error::DomainError::Validation(format!(
                        "container `{}` references unknown key sku `{key_sku}`",
                        container.id
                    )));
                }
            } else if container.key_base_id.is_some() || container.key_sku.is_some() {
                return Err(crate::error::DomainError::Validation(format!(
                    "container `{}` declares key fields but requires_key is false",
                    container.id
                )));
            }
            let mut probability_sum = 0_i64;
            for entry in &container.drop_table {
                if entry.probability_bps <= 0 {
                    return Err(crate::error::DomainError::Validation(format!(
                        "container `{}` has non-positive drop probability {} bps",
                        container.id, entry.probability_bps
                    )));
                }
                if !(0..=BPS_DENOMINATOR).contains(&entry.stat_trak_chance_bps) {
                    return Err(crate::error::DomainError::Validation(format!(
                        "container `{}` has invalid StatTrak chance {} bps",
                        container.id, entry.stat_trak_chance_bps
                    )));
                }
                if !base_ids.contains(entry.target_base_id.as_str()) {
                    return Err(crate::error::DomainError::Validation(format!(
                        "container `{}` drop entry references unknown base `{}`",
                        container.id, entry.target_base_id
                    )));
                }
                if !sku_ids.contains(entry.target_sku.as_str()) {
                    return Err(crate::error::DomainError::Validation(format!(
                        "container `{}` drop entry references unknown sku `{}`",
                        container.id, entry.target_sku
                    )));
                }
                if let Some(stat_trak) = entry.stat_trak_sku.as_deref()
                    && !sku_ids.contains(stat_trak)
                {
                    return Err(crate::error::DomainError::Validation(format!(
                        "container `{}` drop entry references unknown StatTrak sku `{stat_trak}`",
                        container.id
                    )));
                }
                probability_sum = probability_sum.saturating_add(entry.probability_bps);
            }
            if probability_sum != BPS_DENOMINATOR {
                return Err(crate::error::DomainError::Validation(format!(
                    "container `{}` drop table sums to {probability_sum} bps, expected {BPS_DENOMINATOR}",
                    container.id
                )));
            }
        }
        Ok(())
    }

    /// Summarises entity counts for the bootstrap payload.
    #[must_use]
    pub fn counts(&self) -> CatalogCounts {
        CatalogCounts {
            categories: self.categories.len(),
            rarities: self.rarities.len(),
            collections: self.collections.len(),
            base_items: self.base_items.len(),
            skus: self.skus.len(),
            containers: self.containers.len(),
        }
    }

    /// Looks up a base item by id.
    #[must_use]
    pub fn base_item(&self, id: &str) -> Option<&BaseItem> {
        self.base_items.iter().find(|item| item.id == id)
    }

    /// Looks up a SKU by id.
    #[must_use]
    pub fn sku(&self, id: &str) -> Option<&Sku> {
        self.skus.iter().find(|sku| sku.id == id)
    }

    /// Looks up a container by id.
    #[must_use]
    pub fn container(&self, id: &str) -> Option<&Container> {
        self.containers.iter().find(|container| container.id == id)
    }

    /// Every image filename referenced by the catalog, deduplicated and sorted.
    ///
    /// The static media route only serves files from this allowlist, so a
    /// request can never escape `DATA_DIR/images`.
    #[must_use]
    pub fn image_files(&self) -> Vec<String> {
        let mut files: Vec<String> = self
            .base_items
            .iter()
            .map(|item| item.image.clone())
            .chain(self.skus.iter().map(|sku| sku.image.clone()))
            .chain(
                self.containers
                    .iter()
                    .map(|container| container.image.clone()),
            )
            .collect();
        files.sort();
        files.dedup();
        files
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::{
        BaseItem, is_collectible_classification, is_retail_sellable_classification,
        is_tradable_classification,
    };

    #[test]
    fn base_item_souvenir_only_is_additive_serde_default() {
        let legacy = json!({
            "id": "sticker-test",
            "name": "Sticker | Test",
            "type": "sticker",
            "weapon": null,
            "kind": null,
            "category": "stickers",
            "rarity": "rarity_rare",
            "collection": null,
            "collections": [],
            "image": "placeholder-item.svg",
            "description": null,
            "min_float_micro": null,
            "max_float_micro": null,
            "wear_available": [],
            "editions_available": [],
            "stackable": true,
            "provenance_class": "none",
            "provenance_eligible": false,
            "pattern": null,
            "phase": null
        });
        let base: BaseItem = serde_json::from_value(legacy).expect("legacy base decodes");
        assert!(!base.souvenir_only);
        let serialized = serde_json::to_value(&base).expect("base serializes");
        assert!(
            serialized.get("souvenir_only").is_none(),
            "false souvenir_only must be omitted"
        );

        let mut flagged = serialized;
        flagged["souvenir_only"] = json!(true);
        let base: BaseItem = serde_json::from_value(flagged).expect("flagged base decodes");
        assert!(base.souvenir_only);
        assert_eq!(
            serde_json::to_value(&base).expect("flagged base serializes")["souvenir_only"],
            json!(true)
        );
    }

    #[test]
    fn tradable_classification_boundaries_cover_keys_collectibles_and_souvenir_only() {
        // Every collectible classification is non-tradable regardless of kind,
        // including coins, passes, tokens, medals, trophies and null-kind badges.
        for kind in [
            None,
            Some("service_medal"),
            Some("premier_season_coin"),
            Some("tournament_finalist_trophy"),
            Some("old_pick_em_trophy"),
            Some("fantasy_trophy"),
            Some("coin"),
            Some("pick_em_coin"),
            Some("map_contributor_coin"),
            Some("operation_coin"),
            Some("tournament_pass"),
            Some("operation_pass"),
            Some("stars_for_operation"),
            Some("souvenir_token"),
            Some("badge"),
        ] {
            assert!(is_collectible_classification("collectible", "collectibles"));
            assert!(!is_tradable_classification(
                "collectible",
                kind,
                "collectibles",
                false
            ));
            // Category/type alone is enough even when the other field is odd.
            assert!(!is_tradable_classification(
                "skin",
                kind,
                "collectibles",
                false
            ));
            assert!(!is_tradable_classification(
                "collectible",
                kind,
                "other",
                false
            ));
            assert!(!is_tradable_classification(
                "collectible",
                kind,
                "collectibles",
                true
            ));
            assert!(!is_retail_sellable_classification(
                "collectible",
                kind,
                "collectibles",
                false
            ));
        }
        // Keys are non-tradable but remain retail-sellable at normal price.
        assert!(!is_tradable_classification("key", None, "keys", false));
        assert!(!is_tradable_classification(
            "key",
            Some("key"),
            "keys",
            false
        ));
        assert!(!is_tradable_classification("sticker", None, "keys", false));
        assert!(is_retail_sellable_classification(
            "key", None, "keys", false
        ));
        assert!(is_retail_sellable_classification(
            "key",
            Some("key"),
            "keys",
            false
        ));
        // Pins are a separate type/category and remain tradable and sellable.
        assert!(!is_collectible_classification("pin", "pins"));
        assert!(is_tradable_classification("pin", None, "pins", false));
        assert!(is_retail_sellable_classification(
            "pin", None, "pins", false
        ));
        // Souvenir-only stickers are completely hidden.
        assert!(!is_tradable_classification(
            "sticker", None, "stickers", true
        ));
        assert!(!is_retail_sellable_classification(
            "sticker", None, "stickers", true
        ));
        // Ordinary tradables stay tradable and retail-sellable.
        assert!(is_tradable_classification("skin", None, "rifles", false));
        assert!(is_retail_sellable_classification(
            "skin", None, "rifles", false
        ));
        assert!(is_tradable_classification(
            "container",
            Some("case"),
            "cases_capsules",
            false
        ));
        assert!(is_tradable_classification(
            "sticker", None, "stickers", false
        ));
        assert!(is_retail_sellable_classification(
            "sticker", None, "stickers", false
        ));
    }
}
